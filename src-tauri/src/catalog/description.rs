use super::{model::Source, runner, scan_inventory};
use std::time::Duration;

pub fn pacman_description(text: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        (key.trim() == "Description" && !value.trim().is_empty()).then(|| value.trim().to_owned())
    })
}

pub fn flatpak_description(text: &str) -> Option<String> {
    let first = text.lines().find(|line| !line.trim().is_empty())?;
    let (_, summary) = first.split_once(" - ")?;
    (!summary.trim().is_empty()).then(|| summary.trim().to_owned())
}

pub async fn describe_app(app_id: &str) -> Result<Option<String>, String> {
    // Resolve an inventory ID. The UI never supplies commands or arbitrary argv.
    let app = scan_inventory()
        .await
        .apps
        .into_iter()
        .find(|app| app.id == app_id)
        .ok_or("Пакет больше не установлен")?;
    let timeout = Duration::from_secs(5);
    match app.source {
        Source::Pacman => {
            let text =
                runner::run("pacman", &["-Qi", "--", &app.name], timeout, 256 * 1024).await?;
            Ok(pacman_description(&text))
        }
        Source::Flatpak => {
            let scope = app.scope.as_deref().ok_or("Область установки неизвестна")?;
            let installation = match scope {
                "user" => "--user".to_owned(),
                "system" => "--system".to_owned(),
                other => format!("--installation={other}"),
            };
            let arch = format!(
                "--arch={}",
                app.arch.as_deref().ok_or("Архитектура неизвестна")?
            );
            let id = app
                .application_id
                .as_deref()
                .ok_or("ID приложения неизвестен")?;
            let branch = app.branch.as_deref().ok_or("Ветка неизвестна")?;
            let text = runner::run(
                "flatpak",
                &["info", &installation, &arch, "--", id, branch],
                timeout,
                256 * 1024,
            )
            .await?;
            Ok(flatpak_description(&text))
        }
        Source::Manual => Ok(None),
    }
}
