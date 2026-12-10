use app_config_manager::{
    catalog::{model::*, pacman, parse_flatpak},
    storage::Store,
};

fn report(version: &str) -> InventoryReport {
    InventoryReport {
        apps: pacman::records(vec![("git".into(), version.into())], None),
        source_errors: vec![],
    }
}

#[test]
fn repeated_scans_do_not_duplicate_events_and_version_changes_keep_both_values() {
    let mut store = Store::open(":memory:").unwrap();
    assert_eq!(
        store.reconcile_inventory(&report("1:2-1")).unwrap().len(),
        1
    );
    assert!(
        store
            .reconcile_inventory(&report("1:2-1"))
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        store.reconcile_inventory(&report("1:2-2")).unwrap().len(),
        1
    );
    let events = store.list_app_history("pacman:git").unwrap();
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].kind, "version_changed");
    assert_eq!(events[0].previous_version.as_deref(), Some("1:2-1"));
    assert_eq!(events[0].installed_version.as_deref(), Some("1:2-2"));
    assert_eq!(events[1].kind, "first_seen");
    assert!(!events[1].detected_at.is_empty());
}

#[test]
fn source_failure_preserves_packages_but_successful_absence_records_removal_once() {
    let mut store = Store::open(":memory:").unwrap();
    store.reconcile_inventory(&report("1")).unwrap();
    let failed = InventoryReport {
        apps: vec![],
        source_errors: vec![SourceError {
            source: "pacman".into(),
            message: "timeout".into(),
        }],
    };
    assert!(store.reconcile_inventory(&failed).unwrap().is_empty());
    assert_eq!(store.installed_apps().unwrap().len(), 1);
    let empty = InventoryReport::default();
    assert_eq!(
        store.reconcile_inventory(&empty).unwrap()[0].kind,
        "removed"
    );
    assert!(store.reconcile_inventory(&empty).unwrap().is_empty());
    assert!(store.installed_apps().unwrap().is_empty());
    assert_eq!(
        store.reconcile_inventory(&report("1")).unwrap()[0].kind,
        "reappeared"
    );
    assert_eq!(store.list_app_history("pacman:git").unwrap().len(), 3);
}

#[test]
fn foreign_metadata_failure_does_not_hide_real_pacman_removals() {
    let mut store = Store::open(":memory:").unwrap();
    store.reconcile_inventory(&report("1")).unwrap();
    let empty = InventoryReport {
        apps: vec![],
        source_errors: vec![SourceError {
            source: "pacman:foreign".into(),
            message: "failed".into(),
        }],
    };
    assert_eq!(
        store.reconcile_inventory(&empty).unwrap()[0].kind,
        "removed"
    );
}

#[test]
fn flatpak_commit_change_counts_even_when_display_version_is_unchanged() {
    let mut store = Store::open(":memory:").unwrap();
    let mut scan = InventoryReport {
        apps: parse_flatpak(&format!(
            "org.example.App\tExample\tstable\t1\tuser\t{}\tx86_64\n",
            "a".repeat(64)
        ))
        .unwrap(),
        source_errors: vec![],
    };
    let id = scan.apps[0].id.clone();
    store.reconcile_inventory(&scan).unwrap();
    scan.apps[0].commit = Some("b".repeat(64));
    assert_eq!(store.reconcile_inventory(&scan).unwrap().len(), 1);
    let events = store.list_app_history(&id).unwrap();
    assert_eq!(events[0].previous_commit, Some("a".repeat(64)));
    assert_eq!(events[0].commit, Some("b".repeat(64)));
    scan.apps[0].name = "New display name".into();
    assert!(store.reconcile_inventory(&scan).unwrap().is_empty());
}

#[test]
fn history_and_inventory_survive_reopening_the_database() {
    let path = std::env::temp_dir().join(format!(
        "app-history-{}-{}.sqlite3",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    {
        let mut store = Store::open(&path).unwrap();
        store.reconcile_inventory(&report("1")).unwrap();
    }
    {
        let mut store = Store::open(&path).unwrap();
        assert_eq!(store.list_app_history("pacman:git").unwrap().len(), 1);
        assert_eq!(
            store.installed_apps().unwrap()[0]
                .installed_version
                .as_deref(),
            Some("1")
        );
        assert!(store.reconcile_inventory(&report("1")).unwrap().is_empty());
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn invalid_inventory_rolls_back_every_app_and_event() {
    let mut store = Store::open(":memory:").unwrap();
    store.reconcile_inventory(&report("1")).unwrap();
    let mut invalid = report("2");
    invalid.apps.extend(
        parse_flatpak("org.example.App\tExample\tstable\t1\tuser\tabc123\tx86_64\n").unwrap(),
    );
    assert!(store.reconcile_inventory(&invalid).is_err());
    assert_eq!(store.list_app_history("pacman:git").unwrap().len(), 1);
    assert_eq!(
        store.installed_apps().unwrap()[0]
            .installed_version
            .as_deref(),
        Some("1")
    );
}

#[test]
fn failed_flatpak_source_preserves_its_history_while_pacman_changes() {
    let mut store = Store::open(":memory:").unwrap();
    let mut initial = report("1");
    initial.apps.extend(
        parse_flatpak(&format!(
            "org.example.App\tExample\tstable\t1\tuser\t{}\tx86_64\n",
            "a".repeat(64)
        ))
        .unwrap(),
    );
    let flatpak_id = initial.apps[1].id.clone();
    store.reconcile_inventory(&initial).unwrap();
    let mut failed = report("2");
    failed.source_errors.push(SourceError {
        source: "flatpak".into(),
        message: "timeout".into(),
    });
    let events = store.reconcile_inventory(&failed).unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].app_id, "pacman:git");
    assert_eq!(store.installed_apps().unwrap().len(), 2);
    assert_eq!(store.list_app_history(&flatpak_id).unwrap().len(), 1);
}
