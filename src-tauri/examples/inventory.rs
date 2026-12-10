#[tokio::main]
async fn main() {
    let report = app_config_manager::catalog::scan_inventory().await;
    println!("{}", serde_json::to_string_pretty(&report).unwrap());
}
