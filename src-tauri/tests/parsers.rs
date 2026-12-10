use app_config_manager::catalog::{parse_flatpak, parse_pacman};

#[test]
fn pacman_preserves_package_versions_without_semver_assumptions() {
    assert_eq!(
        parse_pacman("git 2.50.1-1\n64gram-desktop-bin 1:1.2.10-1\n").unwrap(),
        vec![
            ("git".into(), "2.50.1-1".into()),
            ("64gram-desktop-bin".into(), "1:1.2.10-1".into())
        ]
    );
}

#[test]
fn malformed_pacman_output_is_not_a_successful_empty_catalog() {
    assert!(parse_pacman("git\n").is_err());
    assert!(parse_pacman("git 1 extra\n").is_err());
    assert!(parse_pacman("").unwrap().is_empty());
}

#[test]
fn flatpak_preserves_empty_version_columns_and_rejects_incomplete_rows() {
    assert_eq!(
        parse_flatpak("org.example.App\tExample App\tstable\t\tuser\t123abc\tx86_64\n")
            .unwrap()
            .len(),
        1
    );
    assert!(parse_flatpak("org.example.App\tExample App\n").is_err());
    assert!(parse_flatpak("").unwrap().is_empty());
}
