use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Clone, Debug, Deserialize, Serialize, TS, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Pacman,
    Flatpak,
    Manual,
}

#[derive(Clone, Debug, Deserialize, Serialize, TS, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum VersionKind {
    Package,
    Application,
    Commit,
    Unknown,
}

#[derive(Clone, Debug, Deserialize, Serialize, TS, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum PackageOrigin {
    Repository,
    Foreign,
}

#[derive(Clone, Debug, Deserialize, Serialize, TS, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum ConfigSupport {
    None,
    Darkshadow,
}

#[derive(Clone, Debug, Deserialize, Serialize, TS)]
pub struct AppRecord {
    pub id: String,
    pub name: String,
    pub source: Source,
    pub installed_version: Option<String>,
    pub version_kind: VersionKind,
    pub package_origin: Option<PackageOrigin>,
    pub config_support: ConfigSupport,
    pub application_id: Option<String>,
    pub scope: Option<String>,
    pub branch: Option<String>,
    pub arch: Option<String>,
    pub commit: Option<String>,
}

#[derive(Clone, Debug, Serialize, TS)]
pub struct SourceError {
    pub source: String,
    pub message: String,
}

#[derive(Clone, Debug, Default, Serialize, TS)]
pub struct InventoryReport {
    pub apps: Vec<AppRecord>,
    pub source_errors: Vec<SourceError>,
}
