use crate::catalog::{self, model::InventoryReport};

#[tauri::command]
pub async fn scan_inventory() -> InventoryReport {
    catalog::scan_inventory().await
}
