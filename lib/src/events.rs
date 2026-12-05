use serde::Serialize;

/// 进度事件载荷
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskProgress {
    pub id: String,
    pub stage: String,
    pub current: u64,
    pub total: u64,
}

/// 进度事件名
pub const EVENT_TASK_PROGRESS: &str = "task://progress";
