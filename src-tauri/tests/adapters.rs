use app_config_manager::{
    adapters::darkshadow::{
        DarkShadowAdapter, DarkShadowEdit, DarkShadowFieldType, DarkShadowFileKind,
    },
    snapshots::ObjectStore,
    storage::Store,
};
use std::fs;
use tempfile::TempDir;

struct Fixture {
    home: TempDir,
}

impl Fixture {
    fn new() -> Self {
        Self {
            home: tempfile::tempdir().unwrap(),
        }
    }

    fn write(&self, relative: &str, contents: &str) {
        let path = self.home.path().join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }

    fn adapter(&self) -> DarkShadowAdapter {
        DarkShadowAdapter::from_home(self.home.path())
    }
}

#[test]
fn detects_version_known_files_and_text_only_configs() {
    let fixture = Fixture::new();
    fixture.write(".config/rice/version", "5.06\n");
    fixture.write(
        ".config/rice/screens.json",
        r#"{"main":"DP-2","bar_all":true}"#,
    );
    fixture.write(".config/rice/bar.json", r#"{"height":32,"opacity":0.6}"#);
    fixture.write(".config/quickshell/rice-desktop/Mon.qml", "Singleton { }");
    fixture.write(".config/hypr/user.lua", "return {}");

    let settings = fixture.adapter().settings().unwrap();

    assert_eq!(settings.detection.version.as_deref(), Some("5.06"));
    let app = fixture.adapter().app_record().unwrap().unwrap();
    assert_eq!(app.id, "manual:darkshadow");
    assert_eq!(app.installed_version.as_deref(), Some("5.06"));
    let screens = settings
        .files
        .iter()
        .find(|file| file.kind == DarkShadowFileKind::Screens)
        .unwrap();
    assert!(screens.editable);
    assert!(screens.exists);
    assert!(
        settings
            .files
            .iter()
            .any(|file| file.kind == DarkShadowFileKind::MonQml && !file.editable)
    );
    assert!(
        settings
            .files
            .iter()
            .any(|file| file.kind == DarkShadowFileKind::UserLua && !file.editable)
    );
    let bar_schema = settings
        .schemas
        .iter()
        .find(|schema| schema.kind == DarkShadowFileKind::Bar)
        .unwrap();
    assert!(
        bar_schema
            .fields
            .iter()
            .any(|field| field.path == "height" && field.kind == DarkShadowFieldType::Integer)
    );
}

#[test]
fn absent_installation_has_no_catalog_record() {
    assert!(Fixture::new().adapter().app_record().unwrap().is_none());
}

#[test]
fn darkshadow_config_can_be_catalogued_without_version_file() {
    let fixture = Fixture::new();
    fixture.write(".config/hypr/user.lua", "return {}");
    let app = fixture.adapter().app_record().unwrap().unwrap();
    assert_eq!(
        app.config_support,
        app_config_manager::catalog::model::ConfigSupport::Darkshadow
    );
    assert_eq!(app.installed_version, None);
}

#[test]
fn removed_darkshadow_files_remove_adapter_record_from_inventory() {
    use app_config_manager::catalog::model::InventoryReport;
    let fixture = Fixture::new();
    fixture.write(".config/rice/version", "5.06\n");
    fixture.write(".config/rice/screens.json", r#"{"main":"DP-2"}"#);
    let mut store = Store::open(fixture.home.path().join("history.sqlite3")).unwrap();
    let app = fixture.adapter().app_record().unwrap().unwrap();
    store
        .reconcile_inventory(&InventoryReport {
            apps: vec![app],
            source_errors: vec![],
        })
        .unwrap();
    assert_eq!(store.installed_apps().unwrap().len(), 1);
    store
        .reconcile_inventory(&InventoryReport {
            apps: vec![],
            source_errors: vec![app_config_manager::catalog::model::SourceError {
                source: "darkshadow".into(),
                message: "temporary read error".into(),
            }],
        })
        .unwrap();
    assert_eq!(store.installed_apps().unwrap().len(), 1);
    fs::remove_file(fixture.home.path().join(".config/rice/version")).unwrap();
    fs::remove_file(fixture.home.path().join(".config/rice/screens.json")).unwrap();
    store
        .reconcile_inventory(&InventoryReport {
            apps: vec![],
            source_errors: vec![app_config_manager::catalog::model::SourceError {
                source: "pacman".into(),
                message: "unrelated source error".into(),
            }],
        })
        .unwrap();
    assert!(store.installed_apps().unwrap().is_empty());
}

#[test]
fn stale_form_and_symlink_paths_cannot_write() {
    use std::os::unix::fs::symlink;
    let fixture = Fixture::new();
    fixture.write(".config/rice/screens.json", r#"{"main":"DP-1"}"#);
    fixture.write(".config/rice/version", "5.06\n");
    let adapter = fixture.adapter();
    let file = adapter
        .settings()
        .unwrap()
        .files
        .into_iter()
        .find(|f| f.kind == DarkShadowFileKind::Screens)
        .unwrap();
    let mut store = Store::open(fixture.home.path().join("history.sqlite3")).unwrap();
    let objects = ObjectStore::open(fixture.home.path().join("objects")).unwrap();
    let make_edit = || {
        vec![DarkShadowEdit {
            kind: DarkShadowFileKind::Screens,
            contents: r#"{"main":"DP-2"}"#.into(),
            expected_hash: file.hash.clone().unwrap(),
            expected_mode: file.mode.unwrap(),
        }]
    };
    fixture.write(".config/rice/screens.json", r#"{"main":"DP-3"}"#);
    assert!(
        adapter
            .prepare_changes(&mut store, &objects, make_edit())
            .is_err()
    );
    let path = fixture.home.path().join(".config/rice/screens.json");
    let target = fixture.home.path().join("target.json");
    fs::write(&target, r#"{"main":"DP-1"}"#).unwrap();
    fs::remove_file(&path).unwrap();
    symlink(&target, &path).unwrap();
    assert!(
        adapter
            .prepare_changes(&mut store, &objects, make_edit())
            .is_err()
    );
    let detected = adapter.detect().unwrap();
    assert_eq!(detected.version.as_deref(), Some("5.06"));
    assert!(!detected.errors.is_empty());
    assert!(adapter.app_record().unwrap().is_some());
    assert_eq!(fs::read_to_string(target).unwrap(), r#"{"main":"DP-1"}"#);
}

#[test]
fn validates_known_fields_without_rejecting_unknown_keys() {
    let fixture = Fixture::new();
    fixture.write(".config/rice/version", "5.06\n");
    fixture.write(
        ".config/rice/screens.json",
        r#"{"main":"DP-2","bar_all":true,"future":42}"#,
    );
    let adapter = fixture.adapter();
    let current = adapter.settings().unwrap().files;
    let screens = current
        .iter()
        .find(|file| file.kind == DarkShadowFileKind::Screens)
        .unwrap();

    adapter
        .validate_edit(
            DarkShadowFileKind::Screens,
            screens.contents.as_ref().unwrap(),
        )
        .unwrap();
    let error = adapter
        .validate_edit(
            DarkShadowFileKind::Screens,
            r#"{"main":"DP-2","bar_all":"yes"}"#,
        )
        .unwrap_err();
    assert!(error.to_string().contains("bar_all"));
    let null_error = adapter
        .validate_edit(
            DarkShadowFileKind::Screens,
            r#"{"main":"DP-2","bar_all":null}"#,
        )
        .unwrap_err();
    assert!(null_error.to_string().contains("bar_all"));
}

#[test]
fn applying_form_edit_preserves_unknown_json_keys() {
    let fixture = Fixture::new();
    fixture.write(".config/rice/version", "5.06\n");
    fixture.write(
        ".config/rice/screens.json",
        r#"{
  "main": "DP-1",
  "bar_all": false,
  "future_setting": {"enabled": true}
}
"#,
    );
    let adapter = fixture.adapter();
    let file = adapter
        .settings()
        .unwrap()
        .files
        .into_iter()
        .find(|file| file.kind == DarkShadowFileKind::Screens)
        .unwrap();
    let mut edited: serde_json::Value =
        serde_json::from_str(file.contents.as_ref().unwrap()).unwrap();
    edited["main"] = serde_json::Value::String("DP-2".into());
    let contents = serde_json::to_string_pretty(&edited).unwrap() + "\n";

    let db = fixture.home.path().join("history.sqlite3");
    let objects = ObjectStore::open(fixture.home.path().join("objects")).unwrap();
    let mut store = Store::open(&db).unwrap();
    let preview = adapter
        .prepare_changes(
            &mut store,
            &objects,
            vec![DarkShadowEdit {
                kind: DarkShadowFileKind::Screens,
                contents,
                expected_hash: file.hash.unwrap(),
                expected_mode: file.mode.unwrap(),
            }],
        )
        .unwrap();
    store.apply_changes(&objects, &preview.id).unwrap();

    let result: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(fixture.home.path().join(".config/rice/screens.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(result["main"], "DP-2");
    assert_eq!(result["future_setting"]["enabled"], true);
}

#[test]
fn unknown_version_keeps_configs_text_only() {
    let fixture = Fixture::new();
    fixture.write(".config/rice/version", "5.07\n");
    fixture.write(".config/rice/screens.json", r#"{"main":"DP-2"}"#);
    let adapter = fixture.adapter();
    let settings = adapter.settings().unwrap();
    assert!(!settings.detection.capabilities.schema_supported);
    assert!(!settings.detection.capabilities.json_forms);
    assert!(
        adapter
            .validate_edit(DarkShadowFileKind::Screens, r#"{"main":"DP-1"}"#)
            .unwrap_err()
            .to_string()
            .contains("Версия схемы")
    );
}

#[test]
fn monitor_list_parser_returns_unique_names_and_rejects_malformed_entries() {
    let names = app_config_manager::adapters::darkshadow::parse_monitor_names(
        r#"[{"name":"DP-2"},{"name":"HDMI-A-1"},{"name":"DP-2"}]"#,
    )
    .unwrap();
    assert_eq!(names, ["DP-2", "HDMI-A-1"]);
    assert!(
        app_config_manager::adapters::darkshadow::parse_monitor_names(r#"[{"id":1}]"#).is_err()
    );
}

#[test]
fn qml_and_lua_are_not_editable_through_adapter() {
    let fixture = Fixture::new();
    fixture.write(".config/quickshell/rice-desktop/Mon.qml", "Singleton { }");
    fixture.write(".config/hypr/user.lua", "return {}");
    let adapter = fixture.adapter();
    let error = adapter
        .prepare_changes(
            &mut Store::open(fixture.home.path().join("history.sqlite3")).unwrap(),
            &ObjectStore::open(fixture.home.path().join("objects")).unwrap(),
            vec![DarkShadowEdit {
                kind: DarkShadowFileKind::MonQml,
                contents: "changed".into(),
                expected_hash: "0".into(),
                expected_mode: 0o644,
            }],
        )
        .unwrap_err();
    assert!(error.to_string().contains("текстовым редактором"));
}

#[test]
fn shell_restart_requires_a_executable_launcher_and_shell() {
    use std::os::unix::fs::PermissionsExt;

    let fixture = Fixture::new();
    assert!(fixture.adapter().shell_restart_script().is_err());
    fixture.write(".config/quickshell/rice-desktop/shell.qml", "ShellRoot { }");
    assert!(fixture.adapter().shell_restart_script().is_err());

    fixture.write(".local/bin/rice-desktop", "#!/bin/sh\nexit 0\n");
    let script = fixture.home.path().join(".local/bin/rice-desktop");
    fs::set_permissions(&script, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(fixture.adapter().shell_restart_script().is_err());

    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(fixture.adapter().shell_restart_script().unwrap(), script);
}
