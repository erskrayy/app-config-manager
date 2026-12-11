use crate::{
    configs::{reader::FileState, transaction::FileEdit},
    snapshots::{ObjectStore, Result},
    storage::Store,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};
use ts_rs::TS;

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum DarkShadowFileKind {
    Version,
    Screens,
    Bar,
    Desktop,
    MonQml,
    UserLua,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum DarkShadowFormat {
    Version,
    Json,
    Qml,
    Lua,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum DarkShadowFieldType {
    Text,
    Boolean,
    Integer,
    Number,
    Select,
}

#[derive(Clone, Debug, Deserialize, Serialize, TS)]
pub struct DarkShadowFieldSpec {
    pub path: String,
    pub label: String,
    pub kind: DarkShadowFieldType,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub options: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, TS)]
pub struct DarkShadowSchema {
    pub kind: DarkShadowFileKind,
    pub fields: Vec<DarkShadowFieldSpec>,
}

#[derive(Clone, Debug, Deserialize, Serialize, TS)]
pub struct DarkShadowCapabilities {
    pub version: bool,
    pub known_configs: bool,
    pub schema_supported: bool,
    pub json_forms: bool,
    pub reload: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize, TS)]
pub struct DarkShadowDetection {
    pub version: Option<String>,
    pub capabilities: DarkShadowCapabilities,
    pub errors: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, TS)]
pub struct DarkShadowFile {
    pub kind: DarkShadowFileKind,
    pub format: DarkShadowFormat,
    pub path: String,
    pub exists: bool,
    pub editable: bool,
    pub contents: Option<String>,
    pub hash: Option<String>,
    pub mode: Option<u32>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, TS)]
pub struct DarkShadowSettings {
    pub detection: DarkShadowDetection,
    pub files: Vec<DarkShadowFile>,
    pub schemas: Vec<DarkShadowSchema>,
}

#[derive(Clone, Debug, Deserialize, Serialize, TS)]
pub struct DarkShadowEdit {
    pub kind: DarkShadowFileKind,
    pub contents: String,
    pub expected_hash: String,
    pub expected_mode: u32,
}

#[derive(Clone, Debug)]
pub struct DarkShadowAdapter {
    home: PathBuf,
}

#[derive(Clone, Copy)]
struct Entry {
    kind: DarkShadowFileKind,
    format: DarkShadowFormat,
    relative: &'static str,
    editable: bool,
}

const ENTRIES: [Entry; 6] = [
    Entry {
        kind: DarkShadowFileKind::Version,
        format: DarkShadowFormat::Version,
        relative: ".config/rice/version",
        editable: false,
    },
    Entry {
        kind: DarkShadowFileKind::Screens,
        format: DarkShadowFormat::Json,
        relative: ".config/rice/screens.json",
        editable: true,
    },
    Entry {
        kind: DarkShadowFileKind::Bar,
        format: DarkShadowFormat::Json,
        relative: ".config/rice/bar.json",
        editable: true,
    },
    Entry {
        kind: DarkShadowFileKind::Desktop,
        format: DarkShadowFormat::Json,
        relative: ".config/rice/desktop.json",
        editable: true,
    },
    Entry {
        kind: DarkShadowFileKind::MonQml,
        format: DarkShadowFormat::Qml,
        relative: ".config/quickshell/rice-desktop/Mon.qml",
        editable: false,
    },
    Entry {
        kind: DarkShadowFileKind::UserLua,
        format: DarkShadowFormat::Lua,
        relative: ".config/hypr/user.lua",
        editable: false,
    },
];

impl DarkShadowAdapter {
    pub fn from_home(home: impl AsRef<Path>) -> Self {
        Self {
            home: home.as_ref().to_path_buf(),
        }
    }

    pub fn from_environment() -> Self {
        Self::from_home(
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_default(),
        )
    }

    /// Returns the DarkShadow desktop launcher only when this really is a
    /// DarkShadow home and the launcher is executable. The caller runs it with
    /// `restart` after an explicit confirmation; nothing is reloaded silently.
    pub fn shell_restart_script(&self) -> Result<PathBuf> {
        if self.home.as_os_str().is_empty() {
            return Err("HOME не задан, оболочку перезапустить нельзя".into());
        }
        let shell = self.home.join(".config/quickshell/rice-desktop/shell.qml");
        if !shell.is_file() {
            return Err("Оболочка DarkShadow не найдена в этом профиле".into());
        }
        let script = self.home.join(".local/bin/rice-desktop");
        let metadata = fs::metadata(&script)
            .map_err(|_| format!("Не найден запускатор оболочки: {}", script.display()))?;
        if !metadata.is_file() || metadata.permissions().mode() & 0o111 == 0 {
            return Err(format!(
                "Запускатор оболочки не является исполняемым файлом: {}",
                script.display()
            )
            .into());
        }
        Ok(script)
    }

    pub fn app_record(&self) -> Result<Option<crate::catalog::model::AppRecord>> {
        Ok(Self::record_from_detection(self.detect()?))
    }

    pub fn record_from_detection(
        detection: DarkShadowDetection,
    ) -> Option<crate::catalog::model::AppRecord> {
        use crate::catalog::model::*;
        if !detection.capabilities.version && !detection.capabilities.known_configs {
            return None;
        }
        Some(AppRecord {
            id: "manual:darkshadow".into(),
            name: "DarkShadow Desktop".into(),
            source: Source::Manual,
            version_kind: if detection.version.is_some() {
                VersionKind::Application
            } else {
                VersionKind::Unknown
            },
            installed_version: detection.version,
            config_support: if detection.capabilities.known_configs {
                ConfigSupport::Darkshadow
            } else {
                ConfigSupport::None
            },
            package_origin: None,
            application_id: None,
            scope: None,
            branch: None,
            arch: None,
            commit: None,
        })
    }

    pub fn detect(&self) -> Result<DarkShadowDetection> {
        Ok(detection_from_files(&self.read_files(true)?))
    }

    pub fn settings(&self) -> Result<DarkShadowSettings> {
        let files = self.read_files(true)?;
        Ok(DarkShadowSettings {
            detection: detection_from_files(&files),
            files,
            schemas: schemas(),
        })
    }

    pub fn validate_edit(&self, kind: DarkShadowFileKind, contents: &str) -> Result<()> {
        let entry = entry(kind).ok_or("Неизвестный файл DarkShadow")?;
        if !entry.editable {
            return Err("Этот файл доступен только текстовым редактором".into());
        }
        if !self.detect()?.capabilities.schema_supported {
            return Err(
                "Версия схемы DarkShadow не поддерживается формами; используйте текстовый редактор"
                    .into(),
            );
        }
        let value: serde_json::Value = serde_json::from_str(contents)
            .map_err(|error| format!("Неверный JSON DarkShadow: {error}"))?;
        if !value.is_object() {
            return Err("Конфиг DarkShadow должен быть JSON-объектом".into());
        }
        if let Some(schema) = schemas().into_iter().find(|schema| schema.kind == kind) {
            for field in schema.fields {
                if let Some(value) = value_at(&value, &field.path) {
                    validate_field(&field, value)?;
                }
            }
        }
        Ok(())
    }

    pub fn prepare_changes(
        &self,
        store: &mut Store,
        objects: &ObjectStore,
        edits: Vec<DarkShadowEdit>,
    ) -> Result<crate::configs::transaction::ChangePreview> {
        let mut kinds = HashSet::new();
        let file_edits = edits
            .into_iter()
            .map(|edit| {
                if !kinds.insert(edit.kind) {
                    return Err("Один файл DarkShadow указан несколько раз".into());
                }
                self.validate_edit(edit.kind, &edit.contents)?;
                let path = self
                    .path_for(edit.kind)
                    .ok_or("Неизвестный файл DarkShadow")?;
                Ok(FileEdit::new(path, edit.contents)
                    .with_expected_state(edit.expected_hash, edit.expected_mode))
            })
            .collect::<Result<Vec<_>>>()?;
        store.prepare_changes(objects, file_edits)
    }

    fn path_for(&self, kind: DarkShadowFileKind) -> Option<PathBuf> {
        entry(kind).map(|entry| self.home.join(entry.relative))
    }

    fn read_files(&self, include_contents: bool) -> Result<Vec<DarkShadowFile>> {
        ENTRIES
            .iter()
            .map(|entry| {
                let path = self.home.join(entry.relative);
                let mut file = DarkShadowFile {
                    kind: entry.kind,
                    format: entry.format,
                    path: path.to_string_lossy().into_owned(),
                    exists: false,
                    editable: entry.editable,
                    contents: None,
                    hash: None,
                    mode: None,
                    error: None,
                };
                match crate::configs::reader::read_file(&path) {
                    Ok(FileState::Missing) => {}
                    Ok(FileState::Symlink) => {
                        file.exists = true;
                        file.error = Some("Симлинк запрещён".into());
                    }
                    Ok(FileState::File { bytes, mode }) => {
                        file.exists = true;
                        file.hash = Some(format!("{:x}", Sha256::digest(&bytes)));
                        file.mode = Some(mode);
                        if include_contents {
                            match String::from_utf8(bytes) {
                                Ok(contents) => file.contents = Some(contents),
                                Err(_) => {
                                    file.error = Some("Файл не является UTF-8 текстом".into())
                                }
                            }
                        }
                    }
                    Err(error) => file.error = Some(error.to_string()),
                }
                Ok(file)
            })
            .collect()
    }
}

pub fn parse_monitor_names(contents: &str) -> Result<Vec<String>> {
    let monitors: Vec<serde_json::Value> = serde_json::from_str(contents)
        .map_err(|error| format!("hyprctl вернул неверный JSON: {error}"))?;
    let mut names = Vec::with_capacity(monitors.len());
    for monitor in monitors {
        let name = monitor
            .get("name")
            .and_then(serde_json::Value::as_str)
            .filter(|name| !name.trim().is_empty())
            .ok_or("В выводе hyprctl у монитора отсутствует имя")?;
        if !names.iter().any(|existing| existing == name) {
            names.push(name.to_owned());
        }
    }
    Ok(names)
}

fn detection_from_files(files: &[DarkShadowFile]) -> DarkShadowDetection {
    let version = files
        .iter()
        .find(|file| file.kind == DarkShadowFileKind::Version)
        .and_then(|file| file.contents.clone())
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    let known_configs = files
        .iter()
        .any(|file| file.kind != DarkShadowFileKind::Version && file.exists);
    // The adapter's form schema was verified against this fixture-backed release only.
    let schema_supported = version.as_deref() == Some("5.06");
    let errors = files
        .iter()
        .filter_map(|file| {
            file.error
                .as_ref()
                .map(|error| format!("{}: {error}", file.path))
        })
        .collect();
    DarkShadowDetection {
        version,
        capabilities: DarkShadowCapabilities {
            version: files
                .iter()
                .any(|file| file.kind == DarkShadowFileKind::Version && file.exists),
            known_configs,
            schema_supported,
            json_forms: schema_supported && files.iter().any(|file| file.editable && file.exists),
            // Explicit, user-confirmed restart through the DarkShadow launcher.
            reload: true,
        },
        errors,
    }
}

fn entry(kind: DarkShadowFileKind) -> Option<Entry> {
    ENTRIES.into_iter().find(|entry| entry.kind == kind)
}

fn field(path: &str, label: &str, kind: DarkShadowFieldType) -> DarkShadowFieldSpec {
    DarkShadowFieldSpec {
        path: path.into(),
        label: label.into(),
        kind,
        min: None,
        max: None,
        options: vec![],
    }
}

fn bounded(mut field: DarkShadowFieldSpec, min: f64, max: f64) -> DarkShadowFieldSpec {
    field.min = Some(min);
    field.max = Some(max);
    field
}

fn select(path: &str, label: &str, options: &[&str]) -> DarkShadowFieldSpec {
    DarkShadowFieldSpec {
        path: path.into(),
        label: label.into(),
        kind: DarkShadowFieldType::Select,
        min: None,
        max: None,
        options: options.iter().map(|option| (*option).into()).collect(),
    }
}

fn schemas() -> Vec<DarkShadowSchema> {
    let mut widgets = vec![
        "weather",
        "media",
        "resources",
        "usercard",
        "calendar",
        "visualizer",
        "battery",
        "todo",
        "focus",
        "notes",
        "gauge",
        "date",
        "sky",
        "nowring",
    ];
    widgets.sort_unstable();
    let mut desktop_fields = vec![
        field("autoHide", "Автоскрытие", DarkShadowFieldType::Boolean),
        field(
            "widgetBlur",
            "Размытие виджетов",
            DarkShadowFieldType::Boolean,
        ),
        field("widgetTheme", "Тема виджетов", DarkShadowFieldType::Text),
        field("dock.enabled", "Док включён", DarkShadowFieldType::Boolean),
        select(
            "dock.position",
            "Положение дока",
            &["bottom", "top", "left", "right"],
        ),
        bounded(
            field(
                "dock.opacity",
                "Прозрачность дока",
                DarkShadowFieldType::Number,
            ),
            0.0,
            1.0,
        ),
        bounded(
            field(
                "dock.iconSize",
                "Размер иконок дока",
                DarkShadowFieldType::Integer,
            ),
            16.0,
            96.0,
        ),
    ];
    desktop_fields.extend(widgets.into_iter().map(|widget| {
        field(
            &format!("widgets.{widget}.enabled"),
            &format!("Виджет {widget}"),
            DarkShadowFieldType::Boolean,
        )
    }));
    vec![
        DarkShadowSchema {
            kind: DarkShadowFileKind::Screens,
            fields: vec![
                field("main", "Главный монитор", DarkShadowFieldType::Text),
                field(
                    "bar_all",
                    "Панель на всех экранах",
                    DarkShadowFieldType::Boolean,
                ),
            ],
        },
        DarkShadowSchema {
            kind: DarkShadowFileKind::Bar,
            fields: vec![
                field("enabled", "Панель включена", DarkShadowFieldType::Boolean),
                select(
                    "position",
                    "Положение панели",
                    &["top", "bottom", "left", "right"],
                ),
                bounded(
                    field("height", "Высота панели", DarkShadowFieldType::Integer),
                    16.0,
                    128.0,
                ),
                bounded(
                    field(
                        "opacity",
                        "Прозрачность панели",
                        DarkShadowFieldType::Number,
                    ),
                    0.0,
                    1.0,
                ),
                field(
                    "autohide",
                    "Автоскрытие панели",
                    DarkShadowFieldType::Boolean,
                ),
            ],
        },
        DarkShadowSchema {
            kind: DarkShadowFileKind::Desktop,
            fields: desktop_fields,
        },
    ]
}

fn value_at<'a>(value: &'a serde_json::Value, path: &str) -> Option<&'a serde_json::Value> {
    path.split('.')
        .try_fold(value, |current, key| current.get(key))
}

fn validate_field(field: &DarkShadowFieldSpec, value: &serde_json::Value) -> Result<()> {
    let valid = match field.kind {
        DarkShadowFieldType::Text => value.is_string(),
        DarkShadowFieldType::Boolean => value.is_boolean(),
        DarkShadowFieldType::Integer => value.as_i64().is_some_and(|number| {
            field.min.is_none_or(|min| number as f64 >= min)
                && field.max.is_none_or(|max| number as f64 <= max)
        }),
        DarkShadowFieldType::Number => value.as_f64().is_some_and(|number| {
            number.is_finite()
                && field.min.is_none_or(|min| number >= min)
                && field.max.is_none_or(|max| number <= max)
        }),
        DarkShadowFieldType::Select => value
            .as_str()
            .is_some_and(|value| field.options.iter().any(|option| option == value)),
    };
    if valid {
        Ok(())
    } else {
        Err(format!("Недопустимое значение поля {}", field.path).into())
    }
}
