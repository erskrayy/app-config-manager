use crate::{
    adapters::darkshadow::{DarkShadowAdapter, DarkShadowEdit, DarkShadowSettings},
    catalog::{self, history::HistoryEvent, model::InventoryReport},
    configs::transaction::{ApplyResult, ChangePreview, ConfigContent, ConfigEdit, RecoveryReport},
    merge::{MergeReport, MergeResolution},
    snapshots::{ConfigRecord, FileDiff, ObjectStore, SnapshotRecord, profiles::ProfileRecord},
    storage::Store,
    watch::ConfigChange,
};
use std::sync::{Arc, Mutex};

pub struct AppState {
    pub store: Arc<Mutex<Store>>,
    pub scan_lock: tokio::sync::Mutex<()>,
    pub objects: Arc<ObjectStore>,
    pub darkshadow: Arc<DarkShadowAdapter>,
}

#[tauri::command]
pub async fn darkshadow_settings(
    state: tauri::State<'_, AppState>,
) -> Result<DarkShadowSettings, String> {
    let adapter = state.darkshadow.clone();
    tokio::task::spawn_blocking(move || adapter.settings().map_err(|error| error.to_string()))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn darkshadow_monitors() -> Result<Vec<String>, String> {
    let output = catalog::runner::run(
        "hyprctl",
        &["monitors", "-j"],
        std::time::Duration::from_secs(3),
        256 * 1024,
    )
    .await?;
    crate::adapters::darkshadow::parse_monitor_names(&output).map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn restart_darkshadow_shell(state: tauri::State<'_, AppState>) -> Result<String, String> {
    let adapter = state.darkshadow.clone();
    let script = tokio::task::spawn_blocking(move || {
        adapter
            .shell_restart_script()
            .map_err(|error| error.to_string())
    })
    .await
    .map_err(|error| error.to_string())??;
    let program = script
        .to_str()
        .ok_or_else(|| "Путь к оболочке не в UTF-8".to_string())?;
    catalog::runner::run(
        program,
        &["restart"],
        std::time::Duration::from_secs(20),
        64 * 1024,
    )
    .await?;
    Ok("Оболочка перезапущена. Меню и панели закроются и появятся снова.".into())
}

#[tauri::command]
pub async fn prepare_darkshadow_changes(
    edits: Vec<DarkShadowEdit>,
    state: tauri::State<'_, AppState>,
) -> Result<ChangePreview, String> {
    let adapter = state.darkshadow.clone();
    let objects = state.objects.clone();
    snapshot_task(&state, move |store| {
        adapter.prepare_changes(store, &objects, edits)
    })
    .await
}

async fn snapshot_task<T, F>(state: &AppState, operation: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce(&mut Store) -> crate::snapshots::Result<T> + Send + 'static,
{
    let database = state.store.clone();
    tokio::task::spawn_blocking(move || {
        let mut store = database.lock().map_err(|e| e.to_string())?;
        operation(&mut store).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn register_config(
    app_id: String,
    path: String,
    state: tauri::State<'_, AppState>,
) -> Result<i32, String> {
    snapshot_task(&state, move |store| store.register_config(&app_id, path)).await
}

#[tauri::command]
pub async fn list_configs(
    app_id: String,
    state: tauri::State<'_, AppState>,
) -> Result<Vec<ConfigRecord>, String> {
    snapshot_task(&state, move |store| store.list_configs(&app_id)).await
}

#[tauri::command]
pub async fn scan_config_changes(
    app_id: String,
    state: tauri::State<'_, AppState>,
) -> Result<Vec<ConfigChange>, String> {
    snapshot_task(&state, move |store| store.scan_config_changes(&app_id)).await
}

#[tauri::command]
pub async fn create_profile(
    app_id: String,
    snapshot_id: i32,
    name: String,
    paths: Option<Vec<String>>,
    state: tauri::State<'_, AppState>,
) -> Result<i32, String> {
    let paths = paths.unwrap_or_default();
    snapshot_task(&state, move |store| {
        store.create_profile(&app_id, snapshot_id, &name, &paths)
    })
    .await
}

#[tauri::command]
pub async fn list_profiles(
    app_id: String,
    state: tauri::State<'_, AppState>,
) -> Result<Vec<ProfileRecord>, String> {
    snapshot_task(&state, move |store| store.list_profiles(&app_id)).await
}

#[tauri::command]
pub async fn rename_profile(
    profile_id: i32,
    name: String,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    snapshot_task(&state, move |store| store.rename_profile(profile_id, &name)).await
}

#[tauri::command]
pub async fn preview_profile(
    profile_id: i32,
    state: tauri::State<'_, AppState>,
) -> Result<ChangePreview, String> {
    let objects = state.objects.clone();
    snapshot_task(&state, move |store| {
        store.preview_profile(&objects, profile_id)
    })
    .await
}

#[tauri::command]
pub async fn create_snapshot(
    app_id: String,
    label: String,
    state: tauri::State<'_, AppState>,
) -> Result<i32, String> {
    let objects = state.objects.clone();
    snapshot_task(&state, move |store| {
        store.create_snapshot(&objects, &app_id, &label)
    })
    .await
}

#[tauri::command]
pub async fn list_snapshots(
    app_id: String,
    state: tauri::State<'_, AppState>,
) -> Result<Vec<SnapshotRecord>, String> {
    snapshot_task(&state, move |store| store.list_snapshots(&app_id)).await
}

#[tauri::command]
pub async fn list_snapshot_files(
    snapshot_id: i32,
    state: tauri::State<'_, AppState>,
) -> Result<Vec<crate::snapshots::SnapshotFile>, String> {
    snapshot_task(&state, move |store| store.snapshot_files(snapshot_id)).await
}

#[tauri::command]
pub async fn diff_snapshot(
    snapshot_id: i32,
    state: tauri::State<'_, AppState>,
) -> Result<Vec<FileDiff>, String> {
    let objects = state.objects.clone();
    snapshot_task(&state, move |store| {
        store.diff_snapshot(&objects, snapshot_id)
    })
    .await
}

#[tauri::command]
pub async fn merge_config_snapshots(
    base_snapshot_id: i32,
    updated_snapshot_id: i32,
    state: tauri::State<'_, AppState>,
) -> Result<MergeReport, String> {
    let objects = state.objects.clone();
    snapshot_task(&state, move |store| {
        store.merge_report(&objects, base_snapshot_id, updated_snapshot_id)
    })
    .await
}

#[tauri::command]
pub async fn prepare_merge_changes(
    base_snapshot_id: i32,
    updated_snapshot_id: i32,
    resolutions: Vec<MergeResolution>,
    state: tauri::State<'_, AppState>,
) -> Result<ChangePreview, String> {
    let objects = state.objects.clone();
    snapshot_task(&state, move |store| {
        store.prepare_merge_changes(&objects, base_snapshot_id, updated_snapshot_id, resolutions)
    })
    .await
}

#[tauri::command]
pub async fn read_config(
    config_id: i32,
    state: tauri::State<'_, AppState>,
) -> Result<ConfigContent, String> {
    snapshot_task(&state, move |store| store.read_config(config_id)).await
}

#[tauri::command]
pub async fn prepare_changes(
    edits: Vec<ConfigEdit>,
    state: tauri::State<'_, AppState>,
) -> Result<ChangePreview, String> {
    let objects = state.objects.clone();
    snapshot_task(&state, move |store| {
        let file_edits = edits
            .into_iter()
            .map(|edit| {
                let path = store.config_path(edit.config_id)?;
                Ok(
                    crate::configs::transaction::FileEdit::new(path, edit.contents)
                        .with_expected_state(edit.expected_hash, edit.expected_mode),
                )
            })
            .collect::<crate::snapshots::Result<Vec<_>>>()?;
        store.prepare_changes(&objects, file_edits)
    })
    .await
}

#[tauri::command]
pub async fn apply_changes(
    preview_id: String,
    state: tauri::State<'_, AppState>,
) -> Result<ApplyResult, String> {
    let objects = state.objects.clone();
    snapshot_task(&state, move |store| {
        store.apply_changes(&objects, &preview_id)
    })
    .await
}

#[tauri::command]
pub async fn recover_transactions(
    state: tauri::State<'_, AppState>,
) -> Result<RecoveryReport, String> {
    let objects = state.objects.clone();
    snapshot_task(&state, move |store| store.recover_transactions(&objects)).await
}

#[tauri::command]
pub async fn scan_inventory(state: tauri::State<'_, AppState>) -> Result<InventoryReport, String> {
    let _scan = state.scan_lock.lock().await;
    let mut report = catalog::scan_inventory().await;
    let database = state.store.clone();
    let adapter = state.darkshadow.clone();
    tokio::task::spawn_blocking(move || {
        match adapter.detect() {
            Ok(detection) => {
                report
                    .source_errors
                    .extend(detection.errors.iter().cloned().map(|message| {
                        crate::catalog::model::SourceError {
                            source: "darkshadow".into(),
                            message,
                        }
                    }));
                if let Some(app) = DarkShadowAdapter::record_from_detection(detection) {
                    report.apps.push(app);
                }
            }
            Err(error) => report
                .source_errors
                .push(crate::catalog::model::SourceError {
                    source: "darkshadow".into(),
                    message: error.to_string(),
                }),
        }
        let mut store = database.lock().map_err(|e| e.to_string())?;
        store
            .reconcile_inventory(&report)
            .map_err(|e| e.to_string())?;
        Ok(InventoryReport {
            apps: store.installed_apps().map_err(|e| e.to_string())?,
            source_errors: report.source_errors,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn list_app_history(
    app_id: String,
    state: tauri::State<'_, AppState>,
) -> Result<Vec<HistoryEvent>, String> {
    let database = state.store.clone();
    tokio::task::spawn_blocking(move || {
        database
            .lock()
            .map_err(|e| e.to_string())?
            .list_app_history(&app_id)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn describe_app(
    app_id: String,
    state: tauri::State<'_, AppState>,
) -> Result<Option<String>, String> {
    // Resolve IDs from our catalog. The UI never supplies commands or arbitrary argv.
    let database = state.store.clone();
    let app = tokio::task::spawn_blocking(move || {
        database
            .lock()
            .map_err(|e| e.to_string())?
            .installed_apps()
            .map_err(|e| e.to_string())?
            .into_iter()
            .find(|app| app.id == app_id)
            .ok_or_else(|| "Пакет больше не обнаруживается".to_owned())
    })
    .await
    .map_err(|e| e.to_string())??;
    if app.id == "manual:darkshadow" {
        return Ok(Some("DarkShadow Desktop — локальная оболочка. JSON-формы используют проверку изменений; Mon.qml и user.lua доступны через текстовый редактор. Перезапуск оболочки выполняется вручную.".into()));
    }
    catalog::description::describe_record(
        &app,
        catalog::ScanOptions {
            timeout: std::time::Duration::from_secs(5),
            output_limit: 256 * 1024,
            ..Default::default()
        },
    )
    .await
}
