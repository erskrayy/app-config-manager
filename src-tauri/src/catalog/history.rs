use serde::Serialize;
use ts_rs::TS;

#[derive(Clone, Debug, Serialize, TS)]
pub struct HistoryEvent {
    pub app_id: String,
    pub kind: String,
    pub detected_at: String,
    pub installed_version: Option<String>,
    pub previous_version: Option<String>,
    pub commit: Option<String>,
    pub previous_commit: Option<String>,
}
