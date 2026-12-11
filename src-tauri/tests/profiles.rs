use app_config_manager::{
    catalog::{model::InventoryReport, pacman},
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
            "profiles-{}-{}",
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
fn partial_profile_restores_only_selected_files() {
    let f = Fixture::new();
    let mut store = f.store();
    let objects = f.objects();
    let first = f.root.join("a.json");
    let second = f.root.join("b.json");
    fs::write(&first, "{\"first\": 1}\n").unwrap();
    fs::write(&second, "{\"second\": 1}\n").unwrap();
    store.register_config(APP, &first).unwrap();
    store.register_config(APP, &second).unwrap();
    let snapshot = store.create_snapshot(&objects, APP, "База").unwrap();
    fs::write(&first, "{\"first\": 2}\n").unwrap();
    fs::write(&second, "{\"second\": 2}\n").unwrap();

    let profile = store
        .create_profile(
            APP,
            snapshot,
            "Только первый",
            &[first.to_str().unwrap().into()],
        )
        .unwrap();
    let records = store.list_profiles(APP).unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].file_count, 1);
    assert_eq!(records[0].snapshot_id, snapshot);

    let preview = store.preview_profile(&objects, profile).unwrap();
    assert_eq!(preview.files.len(), 1);
    assert_eq!(preview.files[0].path, first.to_str().unwrap());
    assert_eq!(fs::read_to_string(&first).unwrap(), "{\"first\": 2}\n");
    store.apply_changes(&objects, &preview.id).unwrap();
    assert_eq!(fs::read_to_string(&first).unwrap(), "{\"first\": 1}\n");
    assert_eq!(fs::read_to_string(&second).unwrap(), "{\"second\": 2}\n");
}

#[test]
fn profile_creation_validates_snapshot_paths_names_and_duplicates() {
    let f = Fixture::new();
    let mut store = f.store();
    let objects = f.objects();
    store
        .reconcile_inventory(&InventoryReport {
            apps: pacman::records(vec![("other-app".into(), "1".into())], None),
            source_errors: vec![],
        })
        .unwrap();
    let path = f.root.join("a.json");
    fs::write(&path, "a: 1\n").unwrap();
    store.register_config(APP, &path).unwrap();
    let snapshot = store.create_snapshot(&objects, APP, "База").unwrap();
    let other_path = f.root.join("b.json");
    fs::write(&other_path, "b: 1\n").unwrap();
    store
        .register_config("pacman:other-app", &other_path)
        .unwrap();
    let other_snapshot = store
        .create_snapshot(&objects, "pacman:other-app", "Другая")
        .unwrap();

    assert!(store.create_profile(APP, snapshot, " ", &[]).is_err());
    assert!(
        store
            .create_profile(APP, other_snapshot, "Чужой", &[])
            .is_err()
    );
    assert!(
        store
            .create_profile(
                APP,
                snapshot,
                "Нет файла",
                &[f.root.join("missing").to_str().unwrap().into()]
            )
            .is_err()
    );
    assert!(store.create_profile(APP, snapshot, "База", &[]).is_ok());
    assert!(store.create_profile(APP, snapshot, "База", &[]).is_err());
    assert_eq!(store.list_profiles(APP).unwrap().len(), 1);
    assert!(store.list_profiles("pacman:other-app").unwrap().is_empty());
}

#[test]
fn profile_can_be_renamed_without_losing_its_files() {
    let f = Fixture::new();
    let mut store = f.store();
    let objects = f.objects();
    let path = f.root.join("a.json");
    fs::write(&path, "a: 1\n").unwrap();
    store.register_config(APP, &path).unwrap();
    let snapshot = store.create_snapshot(&objects, APP, "База").unwrap();
    let profile = store.create_profile(APP, snapshot, "Рабочий", &[]).unwrap();
    store.rename_profile(profile, "  Эксперимент  ").unwrap();
    let records = store.list_profiles(APP).unwrap();
    assert_eq!(records[0].name, "Эксперимент");
    assert_eq!(records[0].file_count, 1);
    assert!(store.rename_profile(profile, "").is_err());
    assert!(store.rename_profile(999, "Нет").is_err());
    assert!(store.rename_profile(profile, "Рабочий").is_ok());
}

#[test]
fn profile_preview_is_read_only_until_apply() {
    let f = Fixture::new();
    let mut store = f.store();
    let objects = f.objects();
    let path = f.root.join("Mon.qml");
    fs::write(&path, "interval: 1000\n").unwrap();
    store.register_config(APP, &path).unwrap();
    let snapshot = store.create_snapshot(&objects, APP, "База").unwrap();
    let profile = store.create_profile(APP, snapshot, "Рабочий", &[]).unwrap();
    fs::write(&path, "interval: 1200\n").unwrap();

    assert!(store.preview_profile(&objects, 999).is_err());
    let preview = store.preview_profile(&objects, profile).unwrap();
    assert_eq!(preview.files.len(), 1);
    assert!(
        preview.files[0]
            .diff
            .as_deref()
            .unwrap()
            .contains("-interval: 1200")
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), "interval: 1200\n");
    store.apply_changes(&objects, &preview.id).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "interval: 1000\n");
}

#[test]
fn unavailable_profile_file_blocks_the_whole_preview() {
    let f = Fixture::new();
    let mut store = f.store();
    let objects = f.objects();
    let first = f.root.join("a.json");
    let second = f.root.join("b.json");
    fs::write(&first, "a: 1\n").unwrap();
    fs::write(&second, "b: 1\n").unwrap();
    store.register_config(APP, &first).unwrap();
    store.register_config(APP, &second).unwrap();
    let snapshot = store.create_snapshot(&objects, APP, "База").unwrap();
    let profile = store.create_profile(APP, snapshot, "Оба", &[]).unwrap();
    fs::write(&first, "a: 2\n").unwrap();
    fs::remove_file(&second).unwrap();
    symlink(&first, &second).unwrap();

    assert!(store.preview_profile(&objects, profile).is_err());
    assert_eq!(fs::read_to_string(&first).unwrap(), "a: 2\n");
    assert_eq!(fs::read_link(&second).unwrap(), first);
}

#[test]
fn profile_skips_files_that_match_the_current_state() {
    let f = Fixture::new();
    let mut store = f.store();
    let objects = f.objects();
    let path = f.root.join("a.json");
    fs::write(&path, "a: 1\n").unwrap();
    store.register_config(APP, &path).unwrap();
    let snapshot = store.create_snapshot(&objects, APP, "База").unwrap();
    let profile = store.create_profile(APP, snapshot, "Текущий", &[]).unwrap();
    let error = store
        .preview_profile(&objects, profile)
        .unwrap_err()
        .to_string();
    assert!(error.contains("совпадает"), "{error}");
}

#[test]
fn work_look_experiment_and_return_round_trip() {
    let f = Fixture::new();
    let mut store = f.store();
    let objects = f.objects();
    let mon = f.root.join("Mon.qml");
    let bar = f.root.join("bar.json");
    fs::write(&mon, "interval: 1000\n").unwrap();
    fs::write(&bar, "{\"height\": 28}\n").unwrap();
    store.register_config(APP, &mon).unwrap();
    store.register_config(APP, &bar).unwrap();
    let work = store.create_snapshot(&objects, APP, "Рабочий вид").unwrap();
    let work_profile = store.create_profile(APP, work, "Рабочий", &[]).unwrap();

    // Experiment: change only Mon.qml, then save it as a partial profile.
    fs::write(&mon, "interval: 1500\n").unwrap();
    let experiment = store.create_snapshot(&objects, APP, "Эксперимент").unwrap();
    let experiment_profile = store
        .create_profile(
            APP,
            experiment,
            "Эксперимент",
            &[mon.to_str().unwrap().into()],
        )
        .unwrap();
    assert_eq!(store.list_profiles(APP).unwrap().len(), 2);

    // Change another file that the experiment profile must not touch.
    fs::write(&bar, "{\"height\": 40}\n").unwrap();

    // Return to the working look.
    let preview = store.preview_profile(&objects, work_profile).unwrap();
    assert_eq!(preview.files.len(), 2);
    store.apply_changes(&objects, &preview.id).unwrap();
    assert_eq!(fs::read_to_string(&mon).unwrap(), "interval: 1000\n");
    assert_eq!(fs::read_to_string(&bar).unwrap(), "{\"height\": 28}\n");

    // Re-apply the partial experiment profile: only Mon.qml changes.
    let preview = store.preview_profile(&objects, experiment_profile).unwrap();
    assert_eq!(preview.files.len(), 1);
    assert_eq!(preview.files[0].path, mon.to_str().unwrap());
    store.apply_changes(&objects, &preview.id).unwrap();
    assert_eq!(fs::read_to_string(&mon).unwrap(), "interval: 1500\n");
    assert_eq!(fs::read_to_string(&bar).unwrap(), "{\"height\": 28}\n");
}

#[test]
fn profile_rows_are_scoped_to_one_application() {
    let f = Fixture::new();
    let mut store = f.store();
    let objects = f.objects();
    let path = f.root.join("a.json");
    fs::write(&path, "a: 1\n").unwrap();
    store.register_config(APP, &path).unwrap();
    let snapshot = store.create_snapshot(&objects, APP, "База").unwrap();
    let profile = store.create_profile(APP, snapshot, "Мой", &[]).unwrap();
    assert_eq!(store.list_profiles(APP).unwrap()[0].id, profile);
    assert!(store.list_profiles("pacman:missing").unwrap().is_empty());
}

#[test]
fn schema_three_database_upgrades_to_profiles_without_losing_history() {
    let f = Fixture::new();
    let objects = f.objects();
    let database = f.root.join("history.sqlite3");
    let path = f.root.join("a.json");
    fs::write(&path, "a: 1\n").unwrap();
    let snapshot;
    {
        let mut store = f.store();
        store.register_config(APP, &path).unwrap();
        snapshot = store.create_snapshot(&objects, APP, "База").unwrap();
    }

    // Simulate a database written by the previous manager version.
    let connection = rusqlite::Connection::open(&database).unwrap();
    connection
        .execute_batch("DROP TABLE profile_files; DROP TABLE profiles; PRAGMA user_version = 3;")
        .unwrap();
    drop(connection);

    let mut store = Store::open(&database).unwrap();
    assert_eq!(store.list_snapshots(APP).unwrap().len(), 1);
    assert_eq!(
        store.snapshot_files(snapshot).unwrap()[0].path,
        path.to_str().unwrap()
    );
    let profile = store
        .create_profile(APP, snapshot, "После обновления", &[])
        .unwrap();
    assert_eq!(store.list_profiles(APP).unwrap()[0].id, profile);
}
