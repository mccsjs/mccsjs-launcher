use tauri::State;

use crate::{
    error::Result,
    gc::{GcLaunchReport, GcPreview},
    state::AppState,
};

#[tauri::command]
#[tracing::instrument(skip_all, err)]
pub async fn get_gc_preview(
    state: State<'_, AppState>,
    instance_id: Option<String>,
) -> Result<GcPreview> {
    crate::gc::preview(&state, instance_id.as_deref()).await
}

#[tauri::command]
pub fn get_last_gc_report(state: State<'_, AppState>) -> Option<GcLaunchReport> {
    state.gc_report.lock().unwrap().clone()
}
