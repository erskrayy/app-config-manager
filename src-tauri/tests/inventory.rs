use app_config_manager::catalog::model::{PackageOrigin, VersionKind};
use app_config_manager::catalog::{ScanOptions, pacman, parse_flatpak, scan_with};
use std::{fs, os::unix::fs::PermissionsExt, time::Duration};

struct Fixture {
    path: std::path::PathBuf,
}
impl Fixture {
    fn new(script: &str, suffix: &str) -> Self {
        let path = std::env::temp_dir().join(format!("inventory-{}-{suffix}", std::process::id()));
        fs::write(&path, script).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        Self { path }
    }
    fn path(&self) -> &str {
        self.path.to_str().unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

#[tokio::test]
async fn timed_out_source_keeps_other_sources_available() {
    let pacman = Fixture::new(
        "#!/bin/sh\nif [ \"$1\" = '-Qm' ]; then printf 'git 1:2-1\\n'; else printf 'git 1:2-1\\nbash 5-1\\n'; fi\n",
        "pacman",
    );
    let slow = Fixture::new("#!/bin/sh\nexec /usr/bin/sleep 10\n", "slow");
    let report = scan_with(ScanOptions {
        pacman: pacman.path(),
        flatpak: slow.path(),
        timeout: Duration::from_millis(100),
        output_limit: 4096,
    })
    .await;
    assert_eq!(report.apps.len(), 2);
    assert_eq!(
        report
            .apps
            .iter()
            .find(|a| a.name == "git")
            .unwrap()
            .package_origin,
        Some(PackageOrigin::Foreign)
    );
    assert_eq!(report.source_errors.len(), 1);
    assert_eq!(report.source_errors[0].source, "flatpak");
    assert!(report.source_errors[0].message.contains("Таймаут"));
}

#[tokio::test]
async fn flatpak_scan_resolves_full_commit_for_the_exact_installation() {
    let flatpak = Fixture::new(
        "#!/bin/sh\nif [ \"$1\" = list ]; then printf 'org.example.App\\tExample\\tstable\\t1\\tuser\\tabcdef\\tx86_64\\n'; elif [ \"$*\" = 'info --show-commit --user --arch=x86_64 -- org.example.App stable' ]; then printf 'abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789\\n'; else exit 1; fi\n",
        "full-commit",
    );
    let report = scan_with(ScanOptions {
        pacman: "/missing/pacman",
        flatpak: flatpak.path(),
        ..Default::default()
    })
    .await;
    assert_eq!(
        report.apps[0].commit.as_deref(),
        Some("abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789")
    );
}

#[tokio::test]
async fn deployment_change_during_flatpak_scan_does_not_mix_versions_and_commits() {
    let flatpak = Fixture::new(
        "#!/bin/sh\nif [ \"$1\" = list ]; then printf 'org.example.App\\tExample\\tstable\\t1\\tuser\\taaaaaa\\tx86_64\\n'; else printf 'bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb\\n'; fi\n",
        "changed-deployment",
    );
    let report = scan_with(ScanOptions {
        pacman: "/missing/pacman",
        flatpak: flatpak.path(),
        ..Default::default()
    })
    .await;
    assert!(report.apps.is_empty());
    assert!(report.source_errors.iter().any(|e| e.source == "flatpak"));
}

#[tokio::test]
async fn unresolved_flatpak_commit_is_a_source_error_not_an_exact_revision() {
    let flatpak = Fixture::new(
        "#!/bin/sh\nif [ \"$1\" = list ]; then printf 'org.example.App\\tExample\\tstable\\t1\\tuser\\tabc123\\tx86_64\\n'; else printf 'abc123\\n'; fi\n",
        "short-commit",
    );
    let report = scan_with(ScanOptions {
        pacman: "/missing/pacman",
        flatpak: flatpak.path(),
        ..Default::default()
    })
    .await;
    assert!(report.apps.is_empty());
    assert!(report.source_errors.iter().any(|e| e.source == "flatpak"));
}

#[tokio::test]
async fn missing_sources_are_reported_separately() {
    let report = scan_with(ScanOptions {
        pacman: "/missing/pacman",
        flatpak: "/missing/flatpak",
        ..Default::default()
    })
    .await;
    assert!(report.apps.is_empty());
    assert_eq!(report.source_errors.len(), 2);
}

#[test]
fn identical_display_names_do_not_collapse_installations_or_branches() {
    let rows = "org.example.App\tExample\tstable\t1.0\tuser\taaa\tx86_64\norg.example.App\tExample\tstable\t1.0\tsystem\tbbb\tx86_64\norg.example.App\tExample\tbeta\t\tuser\tccc\tx86_64\n";
    let apps = parse_flatpak(rows).unwrap();
    assert_eq!(apps.len(), 3);
    let ids: std::collections::HashSet<_> = apps.iter().map(|a| &a.id).collect();
    assert_eq!(ids.len(), 3);
    assert_eq!(apps[2].installed_version, None);
    assert_eq!(apps[2].version_kind, VersionKind::Commit);
    assert_eq!(apps[2].commit.as_deref(), Some("ccc"));
    assert_ne!(
        apps[0].id,
        pacman::records(vec![("Example".into(), "1".into())], None)[0].id
    );
}
