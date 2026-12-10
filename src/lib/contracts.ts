// Generated from Rust models by npm run contracts. Do not edit.
export type Source = "pacman" | "flatpak" | "manual";
export type VersionKind = "package" | "application" | "commit" | "unknown";
export type PackageOrigin = "repository" | "foreign";
export type ConfigSupport = "none";
export type AppRecord = { id: string, name: string, source: Source, installed_version: string | null, version_kind: VersionKind, package_origin: PackageOrigin | null, config_support: ConfigSupport, application_id: string | null, scope: string | null, branch: string | null, arch: string | null, commit: string | null, };
export type SourceError = { source: string, message: string, };
export type InventoryReport = { apps: Array<AppRecord>, source_errors: Array<SourceError>, };
export type HistoryEvent = { app_id: string, kind: string, detected_at: string, installed_version: string | null, previous_version: string | null, commit: string | null, previous_commit: string | null, };
export type ConfigRecord = { id: number, app_id: string, path: string, };
export type SnapshotRecord = { id: number, app_id: string, label: string, created_at: string, installed_version: string | null, commit: string | null, };
export type SnapshotFile = { path: string, object_hash: string | null, mode: number | null, };
export type FileDiff = { path: string, status: string, diff: string | null, before_mode: number | null, after_mode: number | null, binary: boolean, message: string | null, };
