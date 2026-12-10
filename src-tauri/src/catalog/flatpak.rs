use super::model::*;

pub async fn resolve_commits(
    mut apps: Vec<AppRecord>,
    options: &super::ScanOptions<'_>,
) -> Result<Vec<AppRecord>, String> {
    for app in &mut apps {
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
        let text = super::runner::run(
            options.flatpak,
            &[
                "info",
                "--show-commit",
                &installation,
                &arch,
                "--",
                app.application_id
                    .as_deref()
                    .ok_or("ID приложения неизвестен")?,
                app.branch.as_deref().ok_or("Ветка неизвестна")?,
            ],
            options.timeout,
            options.output_limit,
        )
        .await?;
        let commit = text.trim();
        if commit.len() != 64 || !commit.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(format!("Не удалось прочитать полный commit {}", app.name));
        }
        let commit = commit.to_ascii_lowercase();
        if !app
            .commit
            .as_ref()
            .is_some_and(|listed| commit.starts_with(&listed.to_ascii_lowercase()))
        {
            return Err(format!(
                "Ревизия {} изменилась во время сканирования. Повторите сканирование",
                app.name
            ));
        }
        app.commit = Some(commit);
    }
    Ok(apps)
}

pub fn parse_flatpak(input: &str) -> Result<Vec<AppRecord>, String> {
    input
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            let f: Vec<_> = line.split('\t').collect();
            if f.len() != 7 || [0, 1, 2, 4, 5, 6].iter().any(|i| f[*i].is_empty()) {
                return Err("Некорректная строка flatpak list".into());
            }
            Ok(AppRecord {
                id: format!("flatpak:{}:{}:{}:{}", f[4], f[2], f[6], f[0]),
                name: f[1].into(),
                source: Source::Flatpak,
                installed_version: if f[3].is_empty() {
                    None
                } else {
                    Some(f[3].into())
                },
                version_kind: if f[3].is_empty() {
                    VersionKind::Commit
                } else {
                    VersionKind::Application
                },
                package_origin: None,
                config_support: ConfigSupport::None,
                application_id: Some(f[0].into()),
                scope: Some(f[4].into()),
                branch: Some(f[2].into()),
                arch: Some(f[6].into()),
                commit: Some(f[5].into()),
            })
        })
        .collect()
}
