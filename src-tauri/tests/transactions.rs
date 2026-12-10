use app_config_manager::{
    catalog::{model::InventoryReport, pacman},
    configs::transaction::{FileEdit, RecoveryReport},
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
            "transactions-{}-{}",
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
fn external_change_between_preview_and_apply_is_rejected() {
    let fixture = Fixture::new();
    let mut store = fixture.store();
    let objects = fixture.objects();
    let path = fixture.file("settings.json", "{\"enabled\":false}\n");
    store.register_config(APP, &path).unwrap();

    let preview = store
        .prepare_changes(&objects, vec![FileEdit::new(&path, "{\"enabled\":true}\n")])
        .unwrap();
    fs::write(&path, "{\"enabled\":\"changed outside\"}\n").unwrap();

    let error = store.apply_changes(&objects, &preview.id).unwrap_err();
    assert!(error.to_string().contains("изменён вне менеджера"));
    assert_eq!(
        fs::read_to_string(path).unwrap(),
        "{\"enabled\":\"changed outside\"}\n"
    );
}

#[test]
fn mode_change_between_preview_and_apply_is_rejected() {
    let fixture = Fixture::new();
    let mut store = fixture.store();
    let objects = fixture.objects();
    let path = fixture.file("settings.conf", "enabled=false\n");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();
    store.register_config(APP, &path).unwrap();

    let preview = store
        .prepare_changes(&objects, vec![FileEdit::new(&path, "enabled=true\n")])
        .unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();

    let error = store.apply_changes(&objects, &preview.id).unwrap_err();
    assert!(error.to_string().contains("изменён вне менеджера"));
    assert_eq!(fs::read_to_string(&path).unwrap(), "enabled=false\n");
    assert_eq!(
        fs::metadata(path).unwrap().permissions().mode() & 0o777,
        0o600
    );
}

#[test]
fn atomic_apply_preserves_the_original_file_mode() {
    let fixture = Fixture::new();
    let mut store = fixture.store();
    let objects = fixture.objects();
    let path = fixture.file("settings.ini", "enabled=false\n");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();
    store.register_config(APP, &path).unwrap();

    let preview = store
        .prepare_changes(&objects, vec![FileEdit::new(&path, "enabled=true\n")])
        .unwrap();
    store.apply_changes(&objects, &preview.id).unwrap();

    assert_eq!(fs::read_to_string(&path).unwrap(), "enabled=true\n");
    assert_eq!(
        fs::metadata(path).unwrap().permissions().mode() & 0o777,
        0o640
    );
}

#[test]
fn invalid_json_is_rejected_before_preview_is_created() {
    let fixture = Fixture::new();
    let mut store = fixture.store();
    let objects = fixture.objects();
    let path = fixture.file("settings.json", "{}\n");
    store.register_config(APP, &path).unwrap();

    let error = store
        .prepare_changes(&objects, vec![FileEdit::new(&path, "{broken\n")])
        .unwrap_err();
    assert!(error.to_string().contains("JSON"));
    assert_eq!(fs::read_to_string(path).unwrap(), "{}\n");
}

#[test]
fn generic_conf_text_is_not_assumed_to_be_ini() {
    let fixture = Fixture::new();
    let mut store = fixture.store();
    let objects = fixture.objects();
    let path = fixture.file("settings.conf", "#!/bin/sh\necho enabled\n");
    store.register_config(APP, &path).unwrap();

    let preview = store
        .prepare_changes(
            &objects,
            vec![FileEdit::new(&path, "#!/bin/sh\necho changed\n")],
        )
        .unwrap();

    assert_eq!(preview.files.len(), 1);
}

#[test]
fn recreated_registered_file_uses_private_default_permissions() {
    let fixture = Fixture::new();
    let mut store = fixture.store();
    let objects = fixture.objects();
    let path = fixture.file("credentials.json", "{\"token\":\"old\"}\n");
    store.register_config(APP, &path).unwrap();
    fs::remove_file(&path).unwrap();

    let preview = store
        .prepare_changes(
            &objects,
            vec![FileEdit::new(&path, "{\"token\":\"new\"}\n")],
        )
        .unwrap();

    assert_eq!(preview.files[0].new_mode, 0o600);
    store.apply_changes(&objects, &preview.id).unwrap();
    assert_eq!(
        fs::metadata(path).unwrap().permissions().mode() & 0o777,
        0o600
    );
}

#[test]
fn second_file_failure_rolls_back_the_first_file() {
    let fixture = Fixture::new();
    let mut store = fixture.store();
    let objects = fixture.objects();
    let first = fixture.file("a.conf", "first=old\n");
    let second = fixture.file("b.conf", "second=old\n");
    store.register_config(APP, &first).unwrap();
    store.register_config(APP, &second).unwrap();

    let preview = store
        .prepare_changes(
            &objects,
            vec![
                FileEdit::new(&first, "first=new\n"),
                FileEdit::new(&second, "second=new\n"),
            ],
        )
        .unwrap();
    let result = store.apply_changes_with_failure_after_for_test(&objects, &preview.id, 1);
    assert!(result.is_err());
    assert_eq!(fs::read_to_string(first).unwrap(), "first=old\n");
    assert_eq!(fs::read_to_string(second).unwrap(), "second=old\n");
}

#[test]
fn rollback_attempts_every_changed_file_after_a_conflict() {
    let fixture = Fixture::new();
    let mut store = fixture.store();
    let objects = fixture.objects();
    let first = fixture.file("a.conf", "first=old\n");
    let second = fixture.file("b.conf", "second=old\n");
    let third = fixture.file("c.conf", "third=old\n");
    for path in [&first, &second, &third] {
        store.register_config(APP, path).unwrap();
    }
    let preview = store
        .prepare_changes(
            &objects,
            vec![
                FileEdit::new(&first, "first=new\n"),
                FileEdit::new(&second, "second=new\n"),
                FileEdit::new(&third, "third=new\n"),
            ],
        )
        .unwrap();
    let connection = rusqlite::Connection::open(fixture.root.join("history.sqlite3")).unwrap();
    let error = store
        .apply_changes_with_conflict_after_for_test(&objects, &preview.id, 2, &second)
        .unwrap_err();
    assert!(error.to_string().contains("отката") || error.to_string().contains("внешне"));
    assert_eq!(fs::read_to_string(&first).unwrap(), "first=old\n");
    assert_eq!(fs::read_to_string(&second).unwrap(), "second=external\n");
    assert_eq!(fs::read_to_string(&third).unwrap(), "third=old\n");
    assert_eq!(
        connection
            .query_row(
                "SELECT status FROM config_transactions WHERE id=?1",
                [&preview.id],
                |row| row.get::<_, String>(0)
            )
            .unwrap(),
        "applying"
    );
}

#[test]
fn recovery_restores_files_after_interrupted_apply() {
    let fixture = Fixture::new();
    let mut store = fixture.store();
    let objects = fixture.objects();
    let path = fixture.file("settings.toml", "enabled = false\n");
    store.register_config(APP, &path).unwrap();

    let preview = store
        .prepare_changes(&objects, vec![FileEdit::new(&path, "enabled = true\n")])
        .unwrap();
    drop(store);
    let connection = rusqlite::Connection::open(fixture.root.join("history.sqlite3")).unwrap();
    connection
        .execute(
            "UPDATE config_transactions SET status='applying' WHERE id=?1",
            [&preview.id],
        )
        .unwrap();
    assert_eq!(
        connection
            .query_row(
                "SELECT status FROM config_transactions WHERE id=?1",
                [&preview.id],
                |row| row.get::<_, String>(0),
            )
            .unwrap(),
        "applying"
    );
    fs::write(&path, "enabled = true\n").unwrap();

    let mut reopened = Store::open(fixture.root.join("history.sqlite3")).unwrap();
    let report: RecoveryReport = reopened.recover_transactions(&objects).unwrap();
    assert_eq!(report.recovered, 1);
    assert_eq!(fs::read_to_string(path).unwrap(), "enabled = false\n");
}

#[test]
fn pending_recovery_blocks_overlapping_previews() {
    let fixture = Fixture::new();
    let mut store = fixture.store();
    let objects = fixture.objects();
    let path = fixture.file("settings.ini", "enabled=false\n");
    store.register_config(APP, &path).unwrap();
    let preview = store
        .prepare_changes(&objects, vec![FileEdit::new(&path, "enabled=true\n")])
        .unwrap();
    let connection = rusqlite::Connection::open(fixture.root.join("history.sqlite3")).unwrap();
    connection
        .execute(
            "UPDATE config_transactions SET status='applying' WHERE id=?1",
            [&preview.id],
        )
        .unwrap();
    fs::write(&path, "external=change\n").unwrap();
    assert_eq!(
        store
            .recover_transactions(&objects)
            .unwrap()
            .conflicts
            .len(),
        1
    );
    let error = store
        .prepare_changes(&objects, vec![FileEdit::new(&path, "enabled=true\n")])
        .unwrap_err();
    assert!(error.to_string().contains("восстановление"));
    assert_eq!(fs::read_to_string(path).unwrap(), "external=change\n");
}

#[test]
fn another_process_lock_prevents_recovery_and_apply() {
    use std::os::fd::AsRawFd;
    let fixture = Fixture::new();
    let mut store = fixture.store();
    let objects = fixture.objects();
    let path = fixture.file("settings.ini", "enabled=false\n");
    store.register_config(APP, &path).unwrap();
    let preview = store
        .prepare_changes(&objects, vec![FileEdit::new(&path, "enabled=true\n")])
        .unwrap();
    let lock = fs::File::create(fixture.root.join("history.sqlite3.transactions.lock")).unwrap();
    assert_eq!(
        unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) },
        0
    );
    assert!(store.apply_changes(&objects, &preview.id).is_err());
    assert!(store.recover_transactions(&objects).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "enabled=false\n");
    drop(lock);
    store.apply_changes(&objects, &preview.id).unwrap();
}
