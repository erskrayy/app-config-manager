use super::model::*;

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
