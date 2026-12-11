pub mod adapters;
pub mod catalog;
pub mod configs;
pub mod merge;
pub mod snapshots;
pub mod storage;
pub mod watch;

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
            let store = std::sync::Arc::new(std::sync::Mutex::new(store));
            let watcher = watch::start(
                app.handle().clone(),
                store.clone(),
                std::time::Duration::from_secs(1),
                std::time::Duration::from_millis(500),
            );
            app.manage(watcher);
            app.manage(commands::AppState {
                store,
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
            commands::list_snapshot_files,
            commands::diff_snapshot,
            commands::read_config,
            commands::prepare_changes,
            commands::apply_changes,
            commands::recover_transactions,
            commands::darkshadow_settings,
            commands::darkshadow_monitors,
            commands::restart_darkshadow_shell,
            commands::prepare_darkshadow_changes,
            commands::merge_config_snapshots,
            commands::prepare_merge_changes,
            commands::scan_config_changes,
            commands::create_profile,
            commands::list_profiles,
            commands::rename_profile,
            commands::preview_profile
        ])
        .run(tauri::generate_context!())
        .expect("Не удалось запустить менеджер программ");
}
