pub mod catalog;

#[cfg(feature = "desktop")]
mod commands;

#[cfg(feature = "desktop")]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            commands::scan_inventory,
            commands::describe_app
        ])
        .run(tauri::generate_context!())
        .expect("Не удалось запустить менеджер программ");
}
