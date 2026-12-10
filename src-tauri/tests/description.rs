use app_config_manager::catalog::description::{flatpak_description, pacman_description};

#[test]
fn reads_package_description_without_dependencies_or_other_fields() {
    let info = "Name            : git\nVersion         : 2.56.1-1\nDescription     : the fast distributed version control system\nArchitecture    : x86_64\n";
    assert_eq!(
        pacman_description(info).as_deref(),
        Some("the fast distributed version control system")
    );
    assert_eq!(pacman_description("Name : git\n"), None);
}

#[test]
fn reads_flatpak_summary_without_inventing_missing_descriptions() {
    assert_eq!(
        flatpak_description(
            "\nFirefox - Fast, Private & Safe Web Browser\n\n ID: org.mozilla.firefox\n"
        )
        .as_deref(),
        Some("Fast, Private & Safe Web Browser")
    );
    assert_eq!(flatpak_description("\n  ID: org.example.App\n"), None);
}
