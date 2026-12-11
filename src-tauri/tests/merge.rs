use app_config_manager::{
    catalog::{model::InventoryReport, pacman},
    merge::{
        MergeChoice, MergeResolution, STATUS_COMPARE, STATUS_CONFLICT, STATUS_READY,
        STATUS_UNCHANGED, STATUS_UPDATED_REMOVED,
    },
    snapshots::ObjectStore,
    storage::Store,
};
use std::{fs, path::PathBuf};

struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "merge-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        Self { root }
    }

    fn file(&self, name: &str, content: &str) -> PathBuf {
        let path = self.root.join(name);
        fs::write(&path, content).unwrap();
        path
    }

    fn store(&self) -> Store {
        let mut store = Store::open(self.root.join("history.sqlite3")).unwrap();
        store
            .reconcile_inventory(&InventoryReport {
                apps: pacman::records(vec![("test-app".into(), "1".into())], None),
                source_errors: vec![],
            })
            .unwrap();
        store
    }

    fn objects(&self) -> ObjectStore {
        ObjectStore::open(self.root.join("objects")).unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

const APP: &str = "pacman:test-app";

#[test]
fn personal_fix_is_transferred_onto_the_updated_configuration() {
    let f = Fixture::new();
    let mut store = f.store();
    let objects = f.objects();
    let path = f.file(
        "Mon.qml",
        "Item {\n    Timer { interval: 1000 }\n    screen: \"DP-2\"\n}\n",
    );
    store.register_config(APP, &path).unwrap();
    let base = store.create_snapshot(&objects, APP, "База").unwrap();
    fs::write(
        &path,
        "Item {\n    Timer { interval: 1000 }\n    screen: \"DP-3\"\n}\n",
    )
    .unwrap();
    let updated = store.create_snapshot(&objects, APP, "Обновление").unwrap();
    fs::write(
        &path,
        "Item {\n    Timer { interval: 1200 }\n    screen: \"DP-2\"\n}\n",
    )
    .unwrap();

    let report = store.merge_report(&objects, base, updated).unwrap();
    assert_eq!(report.files.len(), 1);
    assert_eq!(report.files[0].status, STATUS_READY);
    let patch = report.files[0].diff.as_deref().unwrap();
    assert!(patch.contains("+    screen: \"DP-3\""), "{patch}");

    let preview = store
        .prepare_merge_changes(&objects, base, updated, vec![])
        .unwrap();
    assert_eq!(preview.files.len(), 1);
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "Item {\n    Timer { interval: 1200 }\n    screen: \"DP-2\"\n}\n"
    );
    store.apply_changes(&objects, &preview.id).unwrap();
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "Item {\n    Timer { interval: 1200 }\n    screen: \"DP-3\"\n}\n"
    );
}

#[test]
fn conflicting_line_requires_an_explicit_choice_before_apply() {
    let f = Fixture::new();
    let mut store = f.store();
    let objects = f.objects();
    let path = f.file("Mon.qml", "interval: 1000\n");
    store.register_config(APP, &path).unwrap();
    let base = store.create_snapshot(&objects, APP, "База").unwrap();
    fs::write(&path, "interval: 800\n").unwrap();
    let updated = store.create_snapshot(&objects, APP, "Обновление").unwrap();
    fs::write(&path, "interval: 1200\n").unwrap();

    let report = store.merge_report(&objects, base, updated).unwrap();
    assert_eq!(report.files[0].status, STATUS_CONFLICT);
    assert!(report.files[0].diff.is_none());
    assert_eq!(report.files[0].conflicts.len(), 1);
    let conflict = &report.files[0].conflicts[0];
    assert_eq!(conflict.base, "interval: 1000\n");
    assert_eq!(conflict.personal, "interval: 1200\n");
    assert_eq!(conflict.updated, "interval: 800\n");

    let error = store
        .prepare_merge_changes(&objects, base, updated, vec![])
        .unwrap_err()
        .to_string();
    assert!(error.contains("Выберите вариант"), "{error}");
    assert_eq!(fs::read_to_string(&path).unwrap(), "interval: 1200\n");

    let preview = store
        .prepare_merge_changes(
            &objects,
            base,
            updated,
            vec![MergeResolution {
                path: path.to_str().unwrap().into(),
                choices: vec![MergeChoice::Updated],
            }],
        )
        .unwrap();
    assert!(
        preview.files[0]
            .diff
            .as_deref()
            .unwrap()
            .contains("+interval: 800")
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), "interval: 1200\n");
    store.apply_changes(&objects, &preview.id).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "interval: 800\n");
}

#[test]
fn incident_without_a_common_base_is_compare_only() {
    let f = Fixture::new();
    let mut store = f.store();
    let objects = f.objects();
    let path = f.file("Mon.qml", "interval: 1000\n");
    store.register_config(APP, &path).unwrap();
    fs::remove_file(&path).unwrap();
    let base = store.create_snapshot(&objects, APP, "База").unwrap();
    fs::write(&path, "interval: 1200\n").unwrap();
    let updated = store.create_snapshot(&objects, APP, "Обновление").unwrap();

    let report = store.merge_report(&objects, base, updated).unwrap();
    assert_eq!(report.files[0].status, STATUS_COMPARE);
    assert!(
        report.files[0]
            .message
            .as_deref()
            .unwrap()
            .contains("Нет общей базы")
    );
    assert!(
        store
            .prepare_merge_changes(&objects, base, updated, vec![])
            .is_err()
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), "interval: 1200\n");
}

#[test]
fn deletion_by_the_update_is_visible_and_not_applied() {
    let f = Fixture::new();
    let mut store = f.store();
    let objects = f.objects();
    let path = f.file("Mon.qml", "interval: 1000\n");
    store.register_config(APP, &path).unwrap();
    let base = store.create_snapshot(&objects, APP, "База").unwrap();
    fs::remove_file(&path).unwrap();
    let updated = store.create_snapshot(&objects, APP, "Обновление").unwrap();
    fs::write(&path, "interval: 1000\n").unwrap();

    let report = store.merge_report(&objects, base, updated).unwrap();
    assert_eq!(report.files[0].status, STATUS_UPDATED_REMOVED);
    assert!(
        report.files[0]
            .message
            .as_deref()
            .unwrap()
            .contains("Автоматическое удаление не выполняется")
    );
    let error = store
        .prepare_merge_changes(&objects, base, updated, vec![])
        .unwrap_err()
        .to_string();
    assert!(error.contains("Нет изменений"), "{error}");
    assert_eq!(fs::read_to_string(&path).unwrap(), "interval: 1000\n");
}

#[test]
fn identical_personal_and_updated_content_needs_no_transfer() {
    let f = Fixture::new();
    let mut store = f.store();
    let objects = f.objects();
    let path = f.file("Mon.qml", "interval: 1000\n");
    store.register_config(APP, &path).unwrap();
    let base = store.create_snapshot(&objects, APP, "База").unwrap();
    fs::write(&path, "interval: 1200\n").unwrap();
    let updated = store.create_snapshot(&objects, APP, "Обновление").unwrap();

    let report = store.merge_report(&objects, base, updated).unwrap();
    assert_eq!(report.files[0].status, STATUS_UNCHANGED);
    assert!(
        store
            .prepare_merge_changes(&objects, base, updated, vec![])
            .is_err()
    );
}

#[test]
fn snapshots_from_different_applications_are_rejected() {
    let f = Fixture::new();
    let mut store = f.store();
    store
        .reconcile_inventory(&InventoryReport {
            apps: pacman::records(vec![("other-app".into(), "1".into())], None),
            source_errors: vec![],
        })
        .unwrap();
    let objects = f.objects();
    let first = f.file("a", "one\n");
    let second = f.file("b", "two\n");
    store.register_config(APP, &first).unwrap();
    let base = store.create_snapshot(&objects, APP, "База").unwrap();
    store.register_config("pacman:other-app", &second).unwrap();
    let updated = store
        .create_snapshot(&objects, "pacman:other-app", "Обновление")
        .unwrap();
    assert!(store.merge_report(&objects, base, updated).is_err());
    assert!(store.merge_report(&objects, base, base).is_err());
}
