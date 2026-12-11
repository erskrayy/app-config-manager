pub mod adapters;
pub mod catalog;
pub mod configs;
pub mod merge;
pub mod snapshots;
pub mod storage;

#[cfg(feature = "desktop")]
mod commands;

#[cfg(feature = "desktop")]
pub fn run() {
    use tauri::Manager;
    tauri::Builder::default()
        .setup(|app| {
            let directory = app.path().app_data_dir()?;
            std::fs::create_dir_all(&directory)?;
            let store = storage::Store::open(directory.join("history.sqlite3"))
                .map_err(std::io::Error::other)?;
            let objects = snapshots::ObjectStore::open(directory.join("objects"))
                .map_err(std::io::Error::other)?;
            let mut store = store;
            store
                .recover_transactions(&objects)
                .map_err(std::io::Error::other)?;
            app.manage(commands::AppState {
                store: std::sync::Arc::new(std::sync::Mutex::new(store)),
                scan_lock: tokio::sync::Mutex::new(()),
                objects: std::sync::Arc::new(objects),
                darkshadow: std::sync::Arc::new(
                    adapters::darkshadow::DarkShadowAdapter::from_environment(),
                ),
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::scan_inventory,
            commands::list_app_history,
            commands::describe_app,
            commands::register_config,
            commands::list_configs,
            commands::create_snapshot,
            commands::list_snapshots,
            commands::diff_snapshot,
            commands::read_config,
            commands::prepare_changes,
            commands::apply_changes,
            commands::recover_transactions,
            commands::darkshadow_settings,
            commands::darkshadow_monitors,
            commands::prepare_darkshadow_changes,
            commands::merge_config_snapshots,
            commands::prepare_merge_changes
        ])
        .run(tauri::generate_context!())
        .expect("Не удалось запустить менеджер программ");
}
