use app_config_manager::{
    catalog::{model::InventoryReport, pacman},
    snapshots::ObjectStore,
    storage::Store,
};
use std::os::unix::fs::PermissionsExt;
use std::{fs, path::PathBuf};

struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "watch-integration-{}-{}",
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
fn full_rescan_matches_the_newest_snapshot() {
    let f = Fixture::new();
    let mut store = f.store();
    let objects = f.objects();
    let path = f.root.join("Mon.qml");
    fs::write(&path, "interval: 1000\n").unwrap();
    store.register_config(APP, &path).unwrap();
    assert!(store.scan_config_changes(APP).unwrap().is_empty());
    let snapshot = store.create_snapshot(&objects, APP, "База").unwrap();
    assert!(store.scan_config_changes(APP).unwrap().is_empty());

    fs::write(&path, "interval: 1200\n").unwrap();
    let changes = store.scan_config_changes(APP).unwrap();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].kind, "modified");
    assert_eq!(changes[0].path, path.to_str().unwrap());

    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    fs::write(&path, "interval: 1000\n").unwrap();
    assert_eq!(
        store.scan_config_changes(APP).unwrap()[0].kind,
        "permissions"
    );

    fs::remove_file(&path).unwrap();
    assert_eq!(store.scan_config_changes(APP).unwrap()[0].kind, "removed");

    fs::write(&path, "interval: 700\n").unwrap();
    assert_eq!(store.scan_config_changes(APP).unwrap()[0].kind, "modified");

    let added = f.root.join("extra.conf");
    fs::write(&added, "new\n").unwrap();
    store.register_config(APP, &added).unwrap();
    let changes = store.scan_config_changes(APP).unwrap();
    assert!(
        changes
            .iter()
            .any(|change| change.kind == "added" && change.path == added.to_str().unwrap())
    );

    // A newer snapshot becomes the baseline for the next rescan.
    let later = store.create_snapshot(&objects, APP, "После").unwrap();
    assert!(later > snapshot);
    assert!(store.scan_config_changes(APP).unwrap().is_empty());
}

#[test]
fn atomic_replacement_is_reported_as_one_change() {
    let f = Fixture::new();
    let mut store = f.store();
    let objects = f.objects();
    let path = f.root.join("Mon.qml");
    fs::write(&path, "interval: 1000\n").unwrap();
    store.register_config(APP, &path).unwrap();
    store.create_snapshot(&objects, APP, "База").unwrap();

    let temp = f.root.join(".Mon.qml.tmp");
    fs::write(&temp, "interval: 800\n").unwrap();
    fs::rename(&temp, &path).unwrap();
    let changes = store.scan_config_changes(APP).unwrap();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].kind, "modified");
    assert_eq!(fs::read_to_string(&path).unwrap(), "interval: 800\n");
}

#[test]
fn application_without_snapshots_reports_nothing() {
    let f = Fixture::new();
    let mut store = f.store();
    let path = f.root.join("Mon.qml");
    fs::write(&path, "interval: 1000\n").unwrap();
    store.register_config(APP, &path).unwrap();
    assert!(store.scan_config_changes(APP).unwrap().is_empty());
}

#[test]
fn symlinked_config_is_visible_and_never_read_through() {
    let f = Fixture::new();
    let mut store = f.store();
    let objects = f.objects();
    let path = f.root.join("Mon.qml");
    let secret = f.root.join("secret");
    fs::write(&path, "interval: 1000\n").unwrap();
    fs::write(&secret, "secret\n").unwrap();
    store.register_config(APP, &path).unwrap();
    store.create_snapshot(&objects, APP, "База").unwrap();
    fs::remove_file(&path).unwrap();
    std::os::unix::fs::symlink(&secret, &path).unwrap();
    let changes = store.scan_config_changes(APP).unwrap();
    assert_eq!(changes[0].kind, "symlink");
    assert!(changes[0].message.is_some());
    assert_eq!(fs::read_to_string(&secret).unwrap(), "secret\n");
}
