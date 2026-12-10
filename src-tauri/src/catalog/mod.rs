pub mod description;
pub mod flatpak;
pub mod history;
pub mod model;
pub mod pacman;
pub mod runner;
pub use flatpak::parse_flatpak;
pub use pacman::parse_pacman;

use model::*;
use std::time::Duration;

pub struct ScanOptions<'a> {
    pub pacman: &'a str,
    pub flatpak: &'a str,
    pub timeout: Duration,
    pub output_limit: usize,
}

impl Default for ScanOptions<'_> {
    fn default() -> Self {
        Self {
            pacman: "pacman",
            flatpak: "flatpak",
            timeout: Duration::from_secs(8),
            output_limit: 8 * 1024 * 1024,
        }
    }
}

pub async fn scan_with(options: ScanOptions<'_>) -> InventoryReport {
    let (packages, foreign, flatpaks) = tokio::join!(
        runner::run_query(
            options.pacman,
            &["-Q"],
            options.timeout,
            options.output_limit
        ),
        runner::run_query(
            options.pacman,
            &["-Qm"],
            options.timeout,
            options.output_limit
        ),
        runner::run(
            options.flatpak,
            &[
                "list",
                "--app",
                "--columns=application,name,branch,version,installation,active,arch"
            ],
            options.timeout,
            options.output_limit
        )
    );
    let mut report = InventoryReport::default();
    match packages.and_then(|text| parse_pacman(&text)) {
        Ok(packages) => {
            let foreign = match foreign.and_then(|text| parse_pacman(&text)) {
                Ok(rows) => Some(rows.into_iter().map(|(name, _)| name).collect()),
                Err(message) => {
                    report.source_errors.push(SourceError {
                        source: "pacman:foreign".into(),
                        message,
                    });
                    None
                }
            };
            report
                .apps
                .extend(pacman::records(packages, foreign.as_ref()));
        }
        Err(message) => report.source_errors.push(SourceError {
            source: "pacman".into(),
            message,
        }),
    }
    let flatpaks = match flatpaks.and_then(|text| parse_flatpak(&text)) {
        Ok(apps) => {
            match tokio::time::timeout(options.timeout, flatpak::resolve_commits(apps, &options))
                .await
            {
                Ok(result) => result,
                Err(_) => Err("Таймаут чтения ревизий Flatpak".into()),
            }
        }
        Err(error) => Err(error),
    };
    match flatpaks {
        Ok(apps) => report.apps.extend(apps),
        Err(message) => report.source_errors.push(SourceError {
            source: "flatpak".into(),
            message,
        }),
    }
    report
        .apps
        .sort_by_cached_key(|app| (app.name.to_lowercase(), app.id.clone()));
    report
}

pub async fn scan_inventory() -> InventoryReport {
    scan_with(ScanOptions::default()).await
}
