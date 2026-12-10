use app_config_manager::{
    catalog::{model::InventoryReport, pacman},
    snapshots::ObjectStore,
    storage::Store,
};
use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
};

struct Fixture {
    root: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "snapshots-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        Self { root }
    }
    fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let p = self.root.join(name);
        fs::write(&p, bytes).unwrap();
        p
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
fn object_directory_only_requires_traversal_permission_for_ancestors() {
    let f = Fixture::new();
    let parent = f.root.join("traverse-only");
    fs::create_dir(&parent).unwrap();
    fs::create_dir(parent.join("objects")).unwrap();
    fs::set_permissions(&parent, fs::Permissions::from_mode(0o111)).unwrap();
    let result = ObjectStore::open(parent.join("objects"));
    fs::set_permissions(&parent, fs::Permissions::from_mode(0o700)).unwrap();
    assert!(result.is_ok(), "{}", result.err().unwrap());
}

#[test]
fn object_store_rejects_symlink_directories_without_chmod_or_redirected_writes() {
    let f = Fixture::new();
    let target = f.root.join("target");
    fs::create_dir(&target).unwrap();
    fs::set_permissions(&target, fs::Permissions::from_mode(0o755)).unwrap();
    let alias = f.root.join("alias");
    symlink(&target, &alias).unwrap();
    assert!(ObjectStore::open(&alias).is_err());
    assert!(ObjectStore::open(alias.join("nested")).is_err());
    assert_eq!(
        fs::metadata(&target).unwrap().permissions().mode() & 0o777,
        0o755
    );
    assert_eq!(fs::read_dir(&target).unwrap().count(), 0);
}

#[test]
fn object_store_keeps_verified_directory_when_path_is_replaced() {
    let f = Fixture::new();
    let mut store = f.store();
    let objects = f.objects();
    let moved = f.root.join("original-objects");
    fs::rename(f.root.join("objects"), &moved).unwrap();
    let target = f.root.join("elsewhere");
    fs::create_dir(&target).unwrap();
    symlink(&target, f.root.join("objects")).unwrap();
    store
        .register_config(APP, f.file("config", b"private"))
        .unwrap();
    let snapshot = store.create_snapshot(&objects, APP, "Pinned").unwrap();
    let hash = store.snapshot_files(snapshot).unwrap()[0]
        .object_hash
        .clone()
        .unwrap();
    assert_eq!(objects.read(&hash).unwrap(), b"private");
    assert!(moved.join(hash).is_file());
    assert_eq!(fs::read_dir(target).unwrap().count(), 0);
}

#[test]
fn large_text_is_stored_exactly_but_comparison_preview_is_bounded() {
    let f = Fixture::new();
    let mut store = f.store();
    let objects = f.objects();
    let path = f.file("large.txt", &vec![b'a'; 600_000]);
    store.register_config(APP, &path).unwrap();
    let snapshot = store.create_snapshot(&objects, APP, "Large").unwrap();
    fs::write(&path, vec![b'b'; 600_000]).unwrap();
    let diffs = store.diff_snapshot(&objects, snapshot).unwrap();
    assert_eq!(diffs[0].status, "modified");
    assert!(diffs[0].diff.is_none());
    assert!(diffs[0].message.is_some());
    assert_eq!(
        objects
            .read(
                store.snapshot_files(snapshot).unwrap()[0]
                    .object_hash
                    .as_deref()
                    .unwrap()
            )
            .unwrap()
            .len(),
        600_000
    );
}

#[test]
fn corrupted_objects_are_reported_and_newly_registered_files_are_added() {
    let f = Fixture::new();
    let mut store = f.store();
    let objects = f.objects();
    let path = f.file("one", b"one\n");
    store.register_config(APP, &path).unwrap();
    let snapshot = store.create_snapshot(&objects, APP, "One").unwrap();
    let second = f.file("two", b"two\n");
    store.register_config(APP, &second).unwrap();
    assert!(
        store
            .diff_snapshot(&objects, snapshot)
            .unwrap()
            .iter()
            .any(|d| d.path == second.to_str().unwrap() && d.status == "added")
    );
    let hash = store.snapshot_files(snapshot).unwrap()[0]
        .object_hash
        .clone()
        .unwrap();
    fs::write(f.root.join("objects").join(&hash), b"tampered").unwrap();
    assert!(objects.read(&hash).is_err());
    assert!(store.diff_snapshot(&objects, snapshot).is_err());
    assert!(objects.read("../../outside").is_err());
}

#[test]
fn migration_preserves_version_history_and_future_schema_is_rejected() {
    let f = Fixture::new();
    let path = f.root.join("v1.sqlite3");
    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch(include_str!("../src/storage/001_history.sql"))
            .unwrap();
        let app = pacman::records(vec![("test-app".into(), "1".into())], None).remove(0);
        conn.execute(
            "INSERT INTO apps VALUES (?1,?2,1,'2026-12-01T00:00:00Z','2026-12-01T00:00:00Z')",
            rusqlite::params![APP, serde_json::to_string(&app).unwrap()],
        )
        .unwrap();
        conn.execute("INSERT INTO version_events(app_id,kind,detected_at,installed_version) VALUES (?1,'first_seen','2026-12-01T00:00:00Z','1')", [APP]).unwrap();
    }
    let mut store = Store::open(&path).unwrap();
    assert_eq!(
        store.list_app_history(APP).unwrap()[0].detected_at,
        "2026-12-01T00:00:00Z"
    );
    store
        .register_config(APP, f.file("config", b"config"))
        .unwrap();
    store
        .create_snapshot(&f.objects(), APP, "After migration")
        .unwrap();
    drop(store);
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.pragma_update(None, "user_version", 999).unwrap();
    assert!(Store::open(&path).is_err());
    assert_eq!(
        conn.query_row("SELECT count(*) FROM version_events", [], |r| r
            .get::<_, i32>(0))
            .unwrap(),
        1
    );
}

#[test]
fn snapshots_preserve_exact_bytes_and_mode_and_reuse_content_objects() {
    let f = Fixture::new();
    let mut store = f.store();
    let objects = f.objects();
    let path = f.file("конфиг с пробелом.bin", &[0, 255, 13, 10, 65]);
    fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();
    store.register_config(APP, &path).unwrap();
    let first = store.create_snapshot(&objects, APP, "База").unwrap();
    let second = store.create_snapshot(&objects, APP, "Повтор").unwrap();
    let entries = store.snapshot_files(first).unwrap();
    assert_eq!(entries[0].mode, Some(0o640));
    assert_eq!(
        objects
            .read(entries[0].object_hash.as_deref().unwrap())
            .unwrap(),
        [0, 255, 13, 10, 65]
    );
    assert_eq!(
        entries[0].object_hash,
        store.snapshot_files(second).unwrap()[0].object_hash
    );
    assert_eq!(fs::read_dir(f.root.join("objects")).unwrap().count(), 1);
    let snapshots = store.list_snapshots(APP).unwrap();
    assert_eq!(snapshots.len(), 2);
    assert_eq!(snapshots[1].installed_version.as_deref(), Some("1"));
    drop(store);
    let reopened = Store::open(f.root.join("history.sqlite3")).unwrap();
    assert_eq!(reopened.list_configs(APP).unwrap().len(), 1);
    assert_eq!(
        reopened.snapshot_files(first).unwrap()[0].object_hash,
        entries[0].object_hash
    );
}

#[test]
fn comparison_reports_exact_text_changes_deletion_addition_and_permissions() {
    let f = Fixture::new();
    let mut store = f.store();
    let objects = f.objects();
    let path = f.file("Mon.qml", b"Item {\n    interval: 1000\n}\n");
    store.register_config(APP, &path).unwrap();
    let first = store.create_snapshot(&objects, APP, "Before").unwrap();
    fs::write(&path, "Item {\n    interval: 1200\n}\n").unwrap();
    let diff = store.diff_snapshot(&objects, first).unwrap();
    assert_eq!(diff[0].status, "modified");
    let patch = diff[0].diff.as_deref().unwrap();
    assert!(
        patch.contains("-    interval: 1000\n+    interval: 1200\n"),
        "{patch}"
    );
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "Item {\n    interval: 1200\n}\n"
    );
    fs::remove_file(&path).unwrap();
    assert_eq!(
        store.diff_snapshot(&objects, first).unwrap()[0].status,
        "removed"
    );
    let missing = store.create_snapshot(&objects, APP, "Missing").unwrap();
    assert!(
        store.snapshot_files(missing).unwrap()[0]
            .object_hash
            .is_none()
    );
    fs::write(&path, "Item {\n    interval: 1000\n}\n").unwrap();
    assert_eq!(
        store.diff_snapshot(&objects, missing).unwrap()[0].status,
        "added"
    );
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(
        store.diff_snapshot(&objects, first).unwrap()[0].status,
        "permissions"
    );
}

#[test]
fn symlinks_are_never_followed_at_registration_snapshot_or_comparison() {
    let f = Fixture::new();
    let mut store = f.store();
    let objects = f.objects();
    let target = f.file("secret", b"never silently read this");
    let link = f.root.join("link");
    symlink(&target, &link).unwrap();
    assert!(store.register_config(APP, &link).is_err());
    let parent = f.root.join("alias");
    symlink(&f.root, &parent).unwrap();
    assert!(store.register_config(APP, parent.join("secret")).is_err());
    let path = f.file("chosen", b"chosen bytes");
    store.register_config(APP, &path).unwrap();
    let first = store.create_snapshot(&objects, APP, "Before").unwrap();
    fs::remove_file(&path).unwrap();
    symlink(&target, &path).unwrap();
    let changes = store.diff_snapshot(&objects, first).unwrap();
    assert_eq!(changes[0].status, "symlink");
    assert!(changes[0].diff.is_none());
    assert!(store.create_snapshot(&objects, APP, "Unsafe").is_err());
    assert_eq!(store.list_snapshots(APP).unwrap().len(), 1);
    assert_eq!(fs::read(&target).unwrap(), b"never silently read this");
}

#[test]
fn registration_is_explicit_and_invalid_or_large_files_leave_no_partial_snapshot() {
    let f = Fixture::new();
    let mut store = f.store();
    let objects = f.objects();
    assert!(
        store
            .register_config(APP, Path::new("relative.json"))
            .is_err()
    );
    assert!(store.register_config(APP, &f.root).is_err());
    let path = f.file("config", b"hello\n");
    assert!(store.register_config("pacman:unknown", &path).is_err());
    let id = store.register_config(APP, &path).unwrap();
    assert_eq!(store.register_config(APP, &path).unwrap(), id);
    assert!(store.create_snapshot(&objects, APP, " ").is_err());
    fs::OpenOptions::new()
        .write(true)
        .open(&path)
        .unwrap()
        .set_len(8 * 1024 * 1024 + 1)
        .unwrap();
    assert!(store.create_snapshot(&objects, APP, "Too big").is_err());
    assert!(store.list_snapshots(APP).unwrap().is_empty());
}
