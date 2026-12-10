use app_config_manager::catalog::{ScanOptions, description::describe_record, parse_flatpak};
use std::{fs, os::unix::fs::PermissionsExt};

#[tokio::test]
async fn selected_flatpak_description_does_not_depend_on_other_apps_or_commit_queries() {
    let path = std::env::temp_dir().join(format!("description-lookup-{}", std::process::id()));
    fs::write(&path, "#!/bin/sh\nif [ \"$*\" = 'info --installation=extra --arch=aarch64 -- org.example.Healthy beta' ]; then printf 'Healthy - Selected package description\\n'; else exit 1; fi\n").unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
    let app = parse_flatpak("org.example.Healthy\tHealthy\tbeta\t1\textra\tabcdef\taarch64\n")
        .unwrap()
        .remove(0);
    let result = describe_record(
        &app,
        ScanOptions {
            pacman: "/missing/pacman",
            flatpak: path.to_str().unwrap(),
            ..Default::default()
        },
    )
    .await;
    fs::remove_file(&path).unwrap();
    assert_eq!(
        result.unwrap().as_deref(),
        Some("Selected package description")
    );
}
