use crate::{
    catalog::{self, history::HistoryEvent, model::InventoryReport},
    storage::Store,
};
use std::sync::{Arc, Mutex};

pub struct AppState {
    pub store: Arc<Mutex<Store>>,
    pub scan_lock: tokio::sync::Mutex<()>,
}

#[tauri::command]
pub async fn scan_inventory(state: tauri::State<'_, AppState>) -> Result<InventoryReport, String> {
    let _scan = state.scan_lock.lock().await;
    let report = catalog::scan_inventory().await;
    let database = state.store.clone();
    tokio::task::spawn_blocking(move || {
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
