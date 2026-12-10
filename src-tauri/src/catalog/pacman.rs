use super::model::*;
use std::collections::HashSet;

pub fn parse_pacman(input: &str) -> Result<Vec<(String, String)>, String> {
    input
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            let fields: Vec<_> = line.split_whitespace().collect();
            if fields.len() != 2 {
                return Err("Некорректная строка pacman -Q".into());
            }
            Ok((fields[0].to_owned(), fields[1].to_owned()))
        })
        .collect()
}

pub fn records(
    packages: Vec<(String, String)>,
    foreign: Option<&HashSet<String>>,
) -> Vec<AppRecord> {
    packages
        .into_iter()
        .map(|(name, version)| AppRecord {
            id: format!("pacman:{name}"),
            name: name.clone(),
            source: Source::Pacman,
            installed_version: Some(version),
            version_kind: VersionKind::Package,
            package_origin: foreign.map(|names| {
                if names.contains(&name) {
                    PackageOrigin::Foreign
                } else {
                    PackageOrigin::Repository
                }
            }),
            config_support: ConfigSupport::None,
            application_id: None,
            scope: None,
            branch: None,
            arch: None,
            commit: None,
        })
        .collect()
}
