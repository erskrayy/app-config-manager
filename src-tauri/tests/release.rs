use app_config_manager::{
    catalog::{
        model::{InventoryReport, SourceError},
        pacman,
    },
    configs::transaction::FileEdit,
    merge::{MergeChoice, MergeResolution, STATUS_CONFLICT},
    snapshots::ObjectStore,
    storage::Store,
};
use std::os::unix::fs::symlink;
use std::{fs, path::PathBuf};

struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "release-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        Self { root }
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
fn full_update_conflict_apply_restart_and_rollback_scenario() {
    let f = Fixture::new();
    let mut store = f.store();
    let objects = f.objects();
    // Paths with spaces and Cyrillic must survive every stage.
    let configs = f.root.join("Мои настройки");
    fs::create_dir(&configs).unwrap();
    let mon = configs.join("Мон экран.qml");
    let bar = configs.join("панель.json");
    fs::write(
        &mon,
        "Item {\n    Timer { interval: 1000 }\n    color: \"red\"\n\n    screen: \"DP-1\"\n}\n",
    )
    .unwrap();
    fs::write(&bar, "{\"height\": 28}\n").unwrap();
    store.register_config(APP, &mon).unwrap();
    store.register_config(APP, &bar).unwrap();
    let base = store.create_snapshot(&objects, APP, "База").unwrap();

    // Personal edit goes through the normal editor pipeline.
    let config = store
        .list_configs(APP)
        .unwrap()
        .into_iter()
        .find(|record| record.path == mon.to_str().unwrap())
        .unwrap();
    let current = store.read_config(config.id).unwrap();
    let personal = current.contents.replace("interval: 1000", "interval: 1200");
    let preview = store
        .prepare_changes(
            &objects,
            vec![
                FileEdit::new(&mon, &personal)
                    .with_expected_state(current.hash.clone(), current.mode),
            ],
        )
        .unwrap();
    store.apply_changes(&objects, &preview.id).unwrap();
    assert!(fs::read_to_string(&mon).unwrap().contains("interval: 1200"));

    // The package update rewrites the interval line, changes another file and
    // moves the screen. The provider version is snapshotted, then the live
    // files are restored so the comparison is base/current/provider.
    fs::write(
        &mon,
        "Item {\n    Timer { interval: 800 }\n    color: \"red\"\n\n    screen: \"DP-2\"\n}\n",
    )
    .unwrap();
    fs::write(&bar, "{\"height\": 34}\n").unwrap();
    let updated = store.create_snapshot(&objects, APP, "Обновление").unwrap();
    assert!(updated > base);
    fs::write(&mon, &personal).unwrap();
    fs::write(&bar, "{\"height\": 28}\n").unwrap();

    // The overlapping line is an explicit conflict, the bar file is ready.
    let report = store.merge_report(&objects, base, updated).unwrap();
    let mon_file = report
        .files
        .iter()
        .find(|file| file.path == mon.to_str().unwrap())
        .unwrap();
    assert_eq!(mon_file.status, STATUS_CONFLICT);
    assert_eq!(mon_file.conflicts.len(), 1);
    let bar_file = report
        .files
        .iter()
        .find(|file| file.path == bar.to_str().unwrap())
        .unwrap();
    assert!(bar_file.conflicts.is_empty());

    // Applying without a resolution is rejected and writes nothing.
    assert!(
        store
            .prepare_merge_changes(&objects, base, updated, vec![])
            .is_err()
    );
    assert!(fs::read_to_string(&mon).unwrap().contains("interval: 1200"));

    // Keep the personal line, take the provider's new screen.
    let preview = store
        .prepare_merge_changes(
            &objects,
            base,
            updated,
            vec![MergeResolution {
                path: mon.to_str().unwrap().into(),
                choices: vec![MergeChoice::Personal],
            }],
        )
        .unwrap();
    assert_eq!(preview.files.len(), 2);
    store.apply_changes(&objects, &preview.id).unwrap();
    let merged = fs::read_to_string(&mon).unwrap();
    assert!(merged.contains("interval: 1200"));
    assert!(merged.contains("\"DP-2\""));
    assert_eq!(fs::read_to_string(&bar).unwrap(), "{\"height\": 34}\n");

    // Restart: reopen the store and read the same state back.
    drop(store);
    let mut store = Store::open(f.root.join("history.sqlite3")).unwrap();
    store.recover_transactions(&objects).unwrap();
    assert_eq!(fs::read_to_string(&mon).unwrap(), merged);
    assert_eq!(store.list_snapshots(APP).unwrap().len(), 2);

    // Roll back to the base snapshot through a profile preview.
    store.register_config(APP, &mon).unwrap();
    let rollback = store.create_profile(APP, base, "Откат", &[]).unwrap();
    let preview = store.preview_profile(&objects, rollback).unwrap();
    store.apply_changes(&objects, &preview.id).unwrap();
    assert_eq!(
        fs::read_to_string(&mon).unwrap(),
        "Item {\n    Timer { interval: 1000 }\n    color: \"red\"\n\n    screen: \"DP-1\"\n}\n"
    );
    assert_eq!(fs::read_to_string(&bar).unwrap(), "{\"height\": 28}\n");
}

#[test]
fn invalid_json_is_rejected_and_the_file_stays_unchanged() {
    let f = Fixture::new();
    let mut store = f.store();
    let objects = f.objects();
    let path = f.root.join("bar with space.json");
    fs::write(&path, "{\"height\": 28}\n").unwrap();
    store.register_config(APP, &path).unwrap();
    let error = store
        .prepare_changes(&objects, vec![FileEdit::new(&path, "{not json")])
        .unwrap_err()
        .to_string();
    assert!(error.contains("JSON"), "{error}");
    assert_eq!(fs::read_to_string(&path).unwrap(), "{\"height\": 28}\n");
}

#[test]
fn symlink_blocks_reading_and_merge_never_follows_it() {
    let f = Fixture::new();
    let mut store = f.store();
    let objects = f.objects();
    let path = f.root.join("Мон экран.qml");
    let secret = f.root.join("секрет.qml");
    fs::write(&path, "interval: 1000\n").unwrap();
    fs::write(&secret, "secret\n").unwrap();
    store.register_config(APP, &path).unwrap();
    let base = store.create_snapshot(&objects, APP, "База").unwrap();
    fs::write(&path, "interval: 800\n").unwrap();
    let updated = store.create_snapshot(&objects, APP, "Обновление").unwrap();
    fs::remove_file(&path).unwrap();
    symlink(&secret, &path).unwrap();

    let config = store.list_configs(APP).unwrap().into_iter().next().unwrap();
    assert!(store.read_config(config.id).is_err());

    let report = store.merge_report(&objects, base, updated).unwrap();
    assert!(
        report
            .files
            .iter()
            .all(|file| file.status != STATUS_CONFLICT)
    );
    assert!(
        store
            .prepare_merge_changes(&objects, base, updated, vec![])
            .is_err()
    );
    assert_eq!(fs::read_to_string(&secret).unwrap(), "secret\n");
}

#[test]
fn missing_sources_do_not_look_like_an_empty_up_to_date_machine() {
    let f = Fixture::new();
    let mut store = Store::open(f.root.join("history.sqlite3")).unwrap();
    let events = store
        .reconcile_inventory(&InventoryReport {
            apps: vec![],
            source_errors: vec![SourceError {
                source: "pacman".into(),
                message: "Команда pacman недоступна".into(),
            }],
        })
        .unwrap();
    assert!(events.is_empty());
    assert!(store.installed_apps().unwrap().is_empty());
}
