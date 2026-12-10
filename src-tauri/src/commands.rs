use crate::catalog::{self, model::InventoryReport};

#[tauri::command]
pub async fn scan_inventory() -> InventoryReport {
    catalog::scan_inventory().await
}

#[tauri::command]
pub async fn describe_app(app_id: String) -> Result<Option<String>, String> {
    catalog::description::describe_app(&app_id).await
}
