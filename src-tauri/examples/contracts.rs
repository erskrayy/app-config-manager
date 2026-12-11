use app_config_manager::adapters::darkshadow::*;
use app_config_manager::catalog::history::HistoryEvent;
use app_config_manager::catalog::model::*;
use app_config_manager::configs::transaction::{
    ApplyResult, ChangePreview, ConfigContent, ConfigEdit, PreviewFile, RecoveryReport,
};
use app_config_manager::merge::{
    MergeChoice, MergeConflict, MergeFile, MergeReport, MergeResolution,
};
use app_config_manager::snapshots::profiles::ProfileRecord;
use app_config_manager::snapshots::{ConfigRecord, FileDiff, SnapshotFile, SnapshotRecord};
use app_config_manager::watch::ConfigChange;
use ts_rs::TS;

fn main() {
    let config = ts_rs::Config::default();
    let types = [
        DarkShadowFileKind::decl(&config),
        DarkShadowFormat::decl(&config),
        DarkShadowFieldType::decl(&config),
        DarkShadowFieldSpec::decl(&config),
        DarkShadowSchema::decl(&config),
        DarkShadowCapabilities::decl(&config),
        DarkShadowDetection::decl(&config),
        DarkShadowFile::decl(&config),
        DarkShadowSettings::decl(&config),
        DarkShadowEdit::decl(&config),
        Source::decl(&config),
        VersionKind::decl(&config),
        PackageOrigin::decl(&config),
        ConfigSupport::decl(&config),
        AppRecord::decl(&config),
        SourceError::decl(&config),
        InventoryReport::decl(&config),
        HistoryEvent::decl(&config),
        ConfigRecord::decl(&config),
        SnapshotRecord::decl(&config),
        SnapshotFile::decl(&config),
        FileDiff::decl(&config),
        ConfigContent::decl(&config),
        ConfigEdit::decl(&config),
        ChangePreview::decl(&config),
        PreviewFile::decl(&config),
        ApplyResult::decl(&config),
        RecoveryReport::decl(&config),
        MergeChoice::decl(&config),
        MergeConflict::decl(&config),
        MergeFile::decl(&config),
        MergeReport::decl(&config),
        MergeResolution::decl(&config),
        ConfigChange::decl(&config),
        ProfileRecord::decl(&config),
    ];
    let output = format!(
        "// Generated from Rust models by npm run contracts. Do not edit.\n{}\n",
        types
            .iter()
            .map(|s| format!("export {s}"))
            .collect::<Vec<_>>()
            .join("\n")
    );
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../src/lib/contracts.ts");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, output).unwrap();
}
