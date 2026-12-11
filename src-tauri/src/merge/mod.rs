use crate::{
    configs::reader::{FileState, read_file},
    snapshots::{ObjectStore, Result, SnapshotFile},
    storage::Store,
};
use serde::{Deserialize, Serialize};
use similar::{Algorithm, DiffOp, capture_diff_slices};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use ts_rs::TS;

/// Text merge is intentionally limited to small configuration files. Larger or
/// binary files remain available only as a plain comparison.
const MAX_MERGE_BYTES: usize = 4 * 1024 * 1024;
const MAX_DIFF_BYTES: usize = 1024 * 1024;

pub const STATUS_READY: &str = "ready";
pub const STATUS_CONFLICT: &str = "conflict";
pub const STATUS_UNCHANGED: &str = "unchanged";
pub const STATUS_COMPARE: &str = "compare";
pub const STATUS_UPDATED_REMOVED: &str = "updated_removed";

#[derive(Clone, Debug, Serialize, TS)]
pub struct MergeReport {
    pub base_snapshot_id: i32,
    pub updated_snapshot_id: i32,
    pub files: Vec<MergeFile>,
}

#[derive(Clone, Debug, Serialize, TS)]
pub struct MergeFile {
    pub path: String,
    pub status: String,
    pub message: Option<String>,
    pub diff: Option<String>,
    pub binary: bool,
    pub conflicts: Vec<MergeConflict>,
}

#[derive(Clone, Debug, Serialize, TS)]
pub struct MergeConflict {
    pub id: usize,
    pub base: String,
    pub personal: String,
    pub updated: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum MergeChoice {
    Personal,
    Updated,
    Base,
}

#[derive(Clone, Debug, Deserialize, TS)]
pub struct MergeResolution {
    pub path: String,
    pub choices: Vec<MergeChoice>,
}

#[derive(Clone, Debug)]
pub enum Block {
    Text(String),
    Conflict {
        id: usize,
        base: String,
        personal: String,
        updated: String,
    },
}

#[derive(Clone, Debug, Default)]
pub struct MergeText {
    pub blocks: Vec<Block>,
}

impl MergeText {
    pub fn conflicts(&self) -> usize {
        self.blocks
            .iter()
            .filter(|block| matches!(block, Block::Conflict { .. }))
            .count()
    }

    pub fn conflicts_list(&self) -> Vec<MergeConflict> {
        self.blocks
            .iter()
            .filter_map(|block| match block {
                Block::Conflict {
                    id,
                    base,
                    personal,
                    updated,
                } => Some(MergeConflict {
                    id: *id,
                    base: base.clone(),
                    personal: personal.clone(),
                    updated: updated.clone(),
                }),
                Block::Text(_) => None,
            })
            .collect()
    }

    pub fn assemble(&self, choices: &[MergeChoice]) -> std::result::Result<String, String> {
        if choices.len() != self.conflicts() {
            return Err(format!(
                "Нужно выбрать вариант для каждого конфликта: ожидалось {}, получено {}",
                self.conflicts(),
                choices.len()
            ));
        }
        let mut result = String::new();
        let mut conflict = 0;
        for block in &self.blocks {
            match block {
                Block::Text(text) => result.push_str(text),
                Block::Conflict {
                    base,
                    personal,
                    updated,
                    ..
                } => {
                    let text = match choices[conflict] {
                        MergeChoice::Personal => personal,
                        MergeChoice::Updated => updated,
                        MergeChoice::Base => base,
                    };
                    result.push_str(text);
                    conflict += 1;
                }
            }
        }
        Ok(result)
    }
}

#[derive(Clone, Debug)]
struct Hunk {
    base_start: usize,
    base_end: usize,
    side_start: usize,
    side_end: usize,
}

fn split_lines(text: &str) -> Vec<&str> {
    text.split_inclusive('\n').collect()
}

fn hunks(base: &[&str], side: &[&str]) -> Vec<Hunk> {
    let mut result = Vec::new();
    let mut current: Option<Hunk> = None;
    for op in capture_diff_slices(Algorithm::Myers, base, side) {
        match op {
            DiffOp::Equal { .. } => {
                if let Some(hunk) = current.take() {
                    result.push(hunk);
                }
            }
            DiffOp::Delete {
                old_index,
                old_len,
                new_index,
            } => {
                let hunk = current.get_or_insert(Hunk {
                    base_start: old_index,
                    base_end: old_index,
                    side_start: new_index,
                    side_end: new_index,
                });
                hunk.base_end = old_index + old_len;
                hunk.side_end = new_index;
            }
            DiffOp::Insert {
                old_index,
                new_index,
                new_len,
            } => {
                let hunk = current.get_or_insert(Hunk {
                    base_start: old_index,
                    base_end: old_index,
                    side_start: new_index,
                    side_end: new_index,
                });
                hunk.base_end = old_index;
                hunk.side_end = new_index + new_len;
            }
            DiffOp::Replace {
                old_index,
                old_len,
                new_index,
                new_len,
            } => {
                let hunk = current.get_or_insert(Hunk {
                    base_start: old_index,
                    base_end: old_index,
                    side_start: new_index,
                    side_end: new_index,
                });
                hunk.base_end = old_index + old_len;
                hunk.side_end = new_index + new_len;
            }
        }
    }
    if let Some(hunk) = current {
        result.push(hunk);
    }
    result
}

fn overlaps(a: &Hunk, b: &Hunk) -> bool {
    let a_point = a.base_start == a.base_end;
    let b_point = b.base_start == b.base_end;
    if a_point && b_point {
        a.base_start == b.base_start
    } else if a_point {
        a.base_start >= b.base_start && a.base_start < b.base_end
    } else if b_point {
        b.base_start >= a.base_start && b.base_start < a.base_end
    } else {
        a.base_start < b.base_end && b.base_start < a.base_end
    }
}

fn overlaps_cluster(hunk: &Hunk, cluster: &Cluster) -> bool {
    overlaps(
        hunk,
        &Hunk {
            base_start: cluster.start,
            base_end: cluster.end,
            side_start: 0,
            side_end: 0,
        },
    )
}

#[derive(Clone, Debug)]
struct TaggedHunk {
    side: Side,
    hunk: Hunk,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    Personal,
    Updated,
}

#[derive(Clone, Debug)]
struct Cluster {
    start: usize,
    end: usize,
    personal: Vec<Hunk>,
    updated: Vec<Hunk>,
}

fn cluster_hunks(base: &[&str], personal: &[&str], updated: &[&str]) -> Vec<Cluster> {
    let mut tagged: Vec<TaggedHunk> = hunks(base, personal)
        .into_iter()
        .map(|hunk| TaggedHunk {
            side: Side::Personal,
            hunk,
        })
        .chain(hunks(base, updated).into_iter().map(|hunk| TaggedHunk {
            side: Side::Updated,
            hunk,
        }))
        .collect();
    tagged.sort_by_key(|item| (item.hunk.base_start, item.hunk.base_end));

    let mut clusters: Vec<Cluster> = Vec::new();
    for item in tagged {
        let merge_with_last = clusters
            .last()
            .is_some_and(|cluster| overlaps_cluster(&item.hunk, cluster));
        if merge_with_last {
            let cluster = clusters.last_mut().expect("cluster exists");
            cluster.start = cluster.start.min(item.hunk.base_start);
            cluster.end = cluster.end.max(item.hunk.base_end);
            match item.side {
                Side::Personal => cluster.personal.push(item.hunk),
                Side::Updated => cluster.updated.push(item.hunk),
            }
        } else {
            let mut cluster = Cluster {
                start: item.hunk.base_start,
                end: item.hunk.base_end,
                personal: Vec::new(),
                updated: Vec::new(),
            };
            match item.side {
                Side::Personal => cluster.personal.push(item.hunk),
                Side::Updated => cluster.updated.push(item.hunk),
            }
            clusters.push(cluster);
        }
    }
    clusters
}

fn side_text(base: &[&str], side: &[&str], cluster: &Cluster, hunks: &[Hunk]) -> String {
    if hunks.is_empty() {
        return base[cluster.start..cluster.end].concat();
    }
    let mut text = String::new();
    let mut cursor = cluster.start;
    for hunk in hunks {
        text.push_str(&base[cursor..hunk.base_start].concat());
        text.push_str(&side[hunk.side_start..hunk.side_end].concat());
        cursor = hunk.base_end;
    }
    text.push_str(&base[cursor..cluster.end].concat());
    text
}

/// Line-based three-way merge. The base is the shared ancestor, personal is the
/// current local file and updated is the vendor version after the update.
pub fn merge_text(base: &str, personal: &str, updated: &str) -> MergeText {
    let base_lines = split_lines(base);
    let personal_lines = split_lines(personal);
    let updated_lines = split_lines(updated);
    let clusters = cluster_hunks(&base_lines, &personal_lines, &updated_lines);
    let mut blocks = Vec::new();
    let mut cursor = 0;
    let mut next_conflict = 0;
    for cluster in &clusters {
        if cursor < cluster.start {
            blocks.push(Block::Text(base_lines[cursor..cluster.start].concat()));
        }
        let personal_text = side_text(&base_lines, &personal_lines, cluster, &cluster.personal);
        let updated_text = side_text(&base_lines, &updated_lines, cluster, &cluster.updated);
        if !cluster.personal.is_empty() && !cluster.updated.is_empty() {
            if personal_text == updated_text {
                if !personal_text.is_empty() {
                    blocks.push(Block::Text(personal_text));
                }
            } else {
                blocks.push(Block::Conflict {
                    id: next_conflict,
                    base: base_lines[cluster.start..cluster.end].concat(),
                    personal: personal_text,
                    updated: updated_text,
                });
                next_conflict += 1;
            }
        } else {
            let text = if cluster.personal.is_empty() {
                updated_text
            } else {
                personal_text
            };
            if !text.is_empty() {
                blocks.push(Block::Text(text));
            }
        }
        cursor = cluster.end;
    }
    if cursor < base_lines.len() {
        blocks.push(Block::Text(base_lines[cursor..].concat()));
    }
    MergeText { blocks }
}

fn text(bytes: &[u8]) -> Option<&str> {
    if bytes.contains(&0) {
        return None;
    }
    std::str::from_utf8(bytes).ok()
}

fn compare_diff(before: &str, after: &str) -> Option<String> {
    if before.len() + after.len() > MAX_DIFF_BYTES {
        return None;
    }
    Some(
        similar::TextDiff::configure()
            .timeout(std::time::Duration::from_millis(200))
            .diff_lines(before, after)
            .unified_diff()
            .context_radius(3)
            .header("current", "updated")
            .to_string(),
    )
}

fn merge_diff(before: &str, after: &str) -> Option<String> {
    if before.len() + after.len() > MAX_DIFF_BYTES {
        return None;
    }
    Some(
        similar::TextDiff::configure()
            .timeout(std::time::Duration::from_millis(200))
            .diff_lines(before, after)
            .unified_diff()
            .context_radius(3)
            .header("current", "merged")
            .to_string(),
    )
}

struct PlannedFile {
    path: String,
    status: &'static str,
    message: Option<String>,
    diff: Option<String>,
    binary: bool,
    merge: Option<MergeText>,
}

impl Store {
    fn snapshot_app(&self, snapshot_id: i32) -> Result<String> {
        Ok(self.connection.query_row(
            "SELECT app_id FROM snapshots WHERE id=?1",
            [snapshot_id],
            |row| row.get(0),
        )?)
    }

    fn plan_merge(
        &self,
        objects: &ObjectStore,
        base_snapshot_id: i32,
        updated_snapshot_id: i32,
    ) -> Result<Vec<PlannedFile>> {
        if base_snapshot_id == updated_snapshot_id {
            return Err("Выберите два разных снимка".into());
        }
        let base_app = self.snapshot_app(base_snapshot_id)?;
        let updated_app = self.snapshot_app(updated_snapshot_id)?;
        if base_app != updated_app {
            return Err("Снимки относятся к разным программам".into());
        }
        let base_files: BTreeMap<String, SnapshotFile> = self
            .snapshot_files(base_snapshot_id)?
            .into_iter()
            .map(|file| (file.path.clone(), file))
            .collect();
        let updated_files: BTreeMap<String, SnapshotFile> = self
            .snapshot_files(updated_snapshot_id)?
            .into_iter()
            .map(|file| (file.path.clone(), file))
            .collect();
        let configs: BTreeMap<String, i32> = self
            .list_configs(&base_app)?
            .into_iter()
            .map(|config| (config.path, config.id))
            .collect();
        let paths: BTreeSet<&String> = base_files.keys().chain(updated_files.keys()).collect();
        let mut planned = Vec::with_capacity(paths.len());

        for path in paths {
            let base_hash = base_files
                .get(path)
                .and_then(|file| file.object_hash.as_deref());
            let updated_hash = updated_files
                .get(path)
                .and_then(|file| file.object_hash.as_deref());
            if !base_files.contains_key(path) || base_hash.is_none() {
                planned.push(PlannedFile {
                    path: path.clone(),
                    status: STATUS_COMPARE,
                    message: Some(
                        "Нет общей базы: файл отсутствует в базовом снимке. Доступно только сравнение."
                            .into(),
                    ),
                    diff: None,
                    binary: false,
                    merge: None,
                });
                continue;
            }
            if !updated_files.contains_key(path) {
                planned.push(PlannedFile {
                    path: path.clone(),
                    status: STATUS_COMPARE,
                    message: Some(
                        "Файл отсутствует в снимке новой версии. Доступно только сравнение.".into(),
                    ),
                    diff: None,
                    binary: false,
                    merge: None,
                });
                continue;
            }
            if updated_hash.is_none() {
                planned.push(PlannedFile {
                    path: path.clone(),
                    status: STATUS_UPDATED_REMOVED,
                    message: Some(
                        "Новая версия больше не содержит этот файл. Автоматическое удаление не выполняется."
                            .into(),
                    ),
                    diff: None,
                    binary: false,
                    merge: None,
                });
                continue;
            }
            if !configs.contains_key(path) {
                planned.push(PlannedFile {
                    path: path.clone(),
                    status: STATUS_COMPARE,
                    message: Some(
                        "Файл больше не зарегистрирован. Доступно только сравнение.".into(),
                    ),
                    diff: None,
                    binary: false,
                    merge: None,
                });
                continue;
            }
            let current = match read_file(Path::new(path)) {
                Ok(FileState::File { bytes, .. }) => bytes,
                Ok(FileState::Missing) => {
                    planned.push(PlannedFile {
                        path: path.clone(),
                        status: STATUS_COMPARE,
                        message: Some(
                            "Текущий файл отсутствует. Перенос недоступен, доступно только сравнение."
                                .into(),
                        ),
                        diff: None,
                        binary: false,
                        merge: None,
                    });
                    continue;
                }
                Ok(FileState::Symlink) => {
                    planned.push(PlannedFile {
                        path: path.clone(),
                        status: STATUS_COMPARE,
                        message: Some(
                            "Текущий файл стал симлинком. Содержимое не читается.".into(),
                        ),
                        diff: None,
                        binary: false,
                        merge: None,
                    });
                    continue;
                }
                Err(error) => {
                    planned.push(PlannedFile {
                        path: path.clone(),
                        status: STATUS_COMPARE,
                        message: Some(format!("Не удалось прочитать файл: {error}")),
                        diff: None,
                        binary: false,
                        merge: None,
                    });
                    continue;
                }
            };
            let base_bytes = objects.read(base_hash.expect("base hash checked"))?;
            let updated_bytes = objects.read(updated_hash.expect("updated hash checked"))?;
            let binary = [&current, &base_bytes, &updated_bytes]
                .into_iter()
                .any(|bytes| text(bytes).is_none());
            let too_large =
                current.len() + base_bytes.len() + updated_bytes.len() > MAX_MERGE_BYTES;
            if binary || too_large {
                let diff = if binary {
                    None
                } else {
                    compare_diff(
                        text(&current).expect("not binary"),
                        text(&updated_bytes).expect("not binary"),
                    )
                };
                planned.push(PlannedFile {
                    path: path.clone(),
                    status: STATUS_COMPARE,
                    message: Some(if binary {
                        "Двоичный файл. Автоматическое слияние недоступно.".into()
                    } else {
                        "Файлы слишком велики для автоматического слияния. Доступно только сравнение."
                            .into()
                    }),
                    diff,
                    binary,
                    merge: None,
                });
                continue;
            }
            let base_text = text(&base_bytes).expect("not binary");
            let personal_text = text(&current).expect("not binary");
            let updated_text = text(&updated_bytes).expect("not binary");
            let merge = merge_text(base_text, personal_text, updated_text);
            if merge.conflicts() > 0 {
                planned.push(PlannedFile {
                    path: path.clone(),
                    status: STATUS_CONFLICT,
                    message: Some(format!(
                        "Конфликтов: {}. Выберите вариант для каждого конфликта.",
                        merge.conflicts()
                    )),
                    diff: None,
                    binary: false,
                    merge: Some(merge),
                });
                continue;
            }
            let merged = merge.assemble(&[])?;
            if merged == personal_text {
                planned.push(PlannedFile {
                    path: path.clone(),
                    status: STATUS_UNCHANGED,
                    message: Some("Нет личных правок для переноса.".into()),
                    diff: None,
                    binary: false,
                    merge: Some(merge),
                });
            } else {
                planned.push(PlannedFile {
                    path: path.clone(),
                    status: STATUS_READY,
                    message: None,
                    diff: merge_diff(personal_text, &merged),
                    binary: false,
                    merge: Some(merge),
                });
            }
        }
        Ok(planned)
    }

    pub fn merge_report(
        &self,
        objects: &ObjectStore,
        base_snapshot_id: i32,
        updated_snapshot_id: i32,
    ) -> Result<MergeReport> {
        let planned = self.plan_merge(objects, base_snapshot_id, updated_snapshot_id)?;
        Ok(MergeReport {
            base_snapshot_id,
            updated_snapshot_id,
            files: planned
                .into_iter()
                .map(|file| MergeFile {
                    path: file.path,
                    status: file.status.into(),
                    message: file.message,
                    diff: file.diff,
                    binary: file.binary,
                    conflicts: file
                        .merge
                        .as_ref()
                        .map(MergeText::conflicts_list)
                        .unwrap_or_default(),
                })
                .collect(),
        })
    }

    /// Builds a normal transaction preview from the merged result. Nothing is
    /// written until the user confirms the preview through `apply_changes`.
    pub fn prepare_merge_changes(
        &mut self,
        objects: &ObjectStore,
        base_snapshot_id: i32,
        updated_snapshot_id: i32,
        resolutions: Vec<MergeResolution>,
    ) -> Result<crate::configs::transaction::ChangePreview> {
        let planned = self.plan_merge(objects, base_snapshot_id, updated_snapshot_id)?;
        let unique: std::collections::HashSet<&str> =
            resolutions.iter().map(|r| r.path.as_str()).collect();
        if unique.len() != resolutions.len() {
            return Err("Путь указан в разрешениях несколько раз".into());
        }
        let by_path: BTreeMap<&str, &MergeResolution> = resolutions
            .iter()
            .map(|resolution| (resolution.path.as_str(), resolution))
            .collect();
        let mut edits = Vec::new();
        let mut missing_choices = Vec::new();
        for file in &planned {
            let Some(merge) = &file.merge else {
                if by_path.contains_key(file.path.as_str()) {
                    return Err(
                        format!("Файл нельзя перенести автоматически: {}", file.path).into(),
                    );
                }
                continue;
            };
            if merge.conflicts() == 0 && file.status != STATUS_READY {
                continue;
            }
            let choices = match by_path.get(file.path.as_str()) {
                Some(resolution) => resolution.choices.clone(),
                None if merge.conflicts() > 0 => {
                    missing_choices.push(file.path.clone());
                    continue;
                }
                None => Vec::new(),
            };
            let merged = merge.assemble(&choices)?;
            let current = match read_file(Path::new(&file.path))? {
                FileState::File { bytes, .. } => bytes,
                _ => {
                    return Err(format!("Файл больше не доступен: {}", file.path).into());
                }
            };
            if merged.as_bytes() == current {
                continue;
            }
            edits.push(crate::configs::transaction::FileEdit::new(
                &file.path, merged,
            ));
        }
        for path in by_path.keys() {
            if !planned.iter().any(|file| file.path == *path) {
                return Err(format!("Файл отсутствует в выбранных снимках: {path}").into());
            }
        }
        if !missing_choices.is_empty() {
            return Err(format!(
                "Выберите вариант для конфликтов: {}",
                missing_choices.join(", ")
            )
            .into());
        }
        if edits.is_empty() {
            return Err("Нет изменений для переноса".into());
        }
        self.prepare_changes(objects, edits)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_overlapping_edits_are_merged() {
        let base = "header\ninterval: 1000\nscreen: DP-2\nfooter\n";
        let personal = "header\ninterval: 1200\nscreen: DP-2\nfooter\n";
        let updated = "header\ninterval: 1000\nscreen: DP-3\nfooter\n";
        let merge = merge_text(base, personal, updated);
        assert_eq!(merge.conflicts(), 0);
        assert_eq!(
            merge.assemble(&[]).unwrap(),
            "header\ninterval: 1200\nscreen: DP-3\nfooter\n"
        );
    }

    #[test]
    fn same_line_change_requires_an_explicit_choice() {
        let base = "interval: 1000\n";
        let personal = "interval: 1200\n";
        let updated = "interval: 800\n";
        let merge = merge_text(base, personal, updated);
        assert_eq!(merge.conflicts(), 1);
        let conflicts = merge.conflicts_list();
        assert_eq!(conflicts[0].base, "interval: 1000\n");
        assert_eq!(conflicts[0].personal, "interval: 1200\n");
        assert_eq!(conflicts[0].updated, "interval: 800\n");
        assert_eq!(
            merge.assemble(&[MergeChoice::Personal]).unwrap(),
            "interval: 1200\n"
        );
        assert_eq!(
            merge.assemble(&[MergeChoice::Updated]).unwrap(),
            "interval: 800\n"
        );
        assert_eq!(
            merge.assemble(&[MergeChoice::Base]).unwrap(),
            "interval: 1000\n"
        );
    }

    #[test]
    fn identical_edits_are_merged_without_conflict() {
        let merge = merge_text("a\n", "b\n", "b\n");
        assert_eq!(merge.conflicts(), 0);
        assert_eq!(merge.assemble(&[]).unwrap(), "b\n");
    }

    #[test]
    fn adjacent_edits_do_not_conflict() {
        let base = "one\ntwo\nthree\nfour\n";
        let personal = "ONE\ntwo\nthree\nfour\n";
        let updated = "one\ntwo\nthree\nFOUR\n";
        let merge = merge_text(base, personal, updated);
        assert_eq!(merge.conflicts(), 0);
        assert_eq!(merge.assemble(&[]).unwrap(), "ONE\ntwo\nthree\nFOUR\n");
    }

    #[test]
    fn different_insertions_at_the_same_point_conflict() {
        let merge = merge_text("a\nb\n", "a\npersonal\nb\n", "a\nupdated\nb\n");
        assert_eq!(merge.conflicts(), 1);
        assert_eq!(
            merge.assemble(&[MergeChoice::Personal]).unwrap(),
            "a\npersonal\nb\n"
        );
    }

    #[test]
    fn missing_choices_and_invalid_count_are_rejected() {
        let merge = merge_text("a\n", "b\n", "c\n");
        assert!(merge.assemble(&[]).is_err());
        assert!(
            merge
                .assemble(&[MergeChoice::Personal, MergeChoice::Base])
                .is_err()
        );
    }

    #[test]
    fn missing_final_newline_is_preserved() {
        let merge = merge_text("a\nb", "A\nb", "a\nb\n");
        assert_eq!(merge.conflicts(), 0);
        assert_eq!(merge.assemble(&[]).unwrap(), "A\nb\n");
    }

    #[test]
    fn deletions_and_insertions_merge() {
        let base = "keep\nremove\nkeep2\n";
        let personal = "keep\nkeep2\n"; // personal deletes "remove"
        let updated = "new\nkeep\nremove\nkeep2\n"; // update inserts before
        let merge = merge_text(base, personal, updated);
        assert_eq!(merge.conflicts(), 0);
        assert_eq!(merge.assemble(&[]).unwrap(), "new\nkeep\nkeep2\n");
    }
}
