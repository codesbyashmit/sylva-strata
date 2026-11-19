use std::sync::Arc;

use tauri::State;

use crate::core::agent_types::AgentState;
use crate::core::reflection::{run_reflection, LocalOllamaReflectionModel};
use crate::db::{DbState, ForgetTarget, MemoryExport, MemorySearchHit, TaskMetric, UserPreference};

#[tauri::command]
pub fn memory_search(
    db: State<'_, Arc<DbState>>,
    query: String,
    workspace_id: Option<String>,
    limit: Option<usize>,
) -> Result<Vec<MemorySearchHit>, String> {
    let ws = workspace_id.as_deref().filter(|s| !s.trim().is_empty());
    if !query.trim().is_empty() {
        let _ = db.log_search(&query, ws.unwrap_or("all"));
    }
    db.memory_search(&query, ws, limit.unwrap_or(20))
}

#[tauri::command]
pub fn memory_forget(
    db: State<'_, Arc<DbState>>,
    kind: String,
    value: Option<String>,
) -> Result<usize, String> {
    match kind.as_str() {
        "id" => {
            let id_str = value.ok_or_else(|| "Missing id value".to_string())?;
            let id = id_str
                .parse::<i64>()
                .map_err(|_| format!("Invalid id '{}'", id_str))?;
            db.memory_forget(ForgetTarget::Id(id))
        }
        "domain" => {
            let domain = value.ok_or_else(|| "Missing domain value".to_string())?;
            db.memory_forget(ForgetTarget::Domain(domain))
        }
        "action" => {
            let id_str = value.ok_or_else(|| "Missing action id value".to_string())?;
            let id = id_str
                .parse::<i64>()
                .map_err(|_| format!("Invalid action id '{}'", id_str))?;
            db.prune_action_and_dependent_evidence(id)?;
            Ok(1)
        }
        "all" => db.memory_forget(ForgetTarget::All),
        other => Err(format!("Unknown forget kind '{}'", other)),
    }
}

#[tauri::command]
pub fn memory_export(db: State<'_, Arc<DbState>>) -> Result<MemoryExport, String> {
    db.memory_export()
}

#[tauri::command]
pub fn memory_index_page(
    db: State<'_, Arc<DbState>>,
    agent_state: State<'_, Arc<AgentState>>,
    url: String,
    title: String,
    workspace_id: String,
    content_text: String,
    summary: String,
) -> Result<bool, String> {
    let allow_index = !agent_state
        .local_only
        .load(std::sync::atomic::Ordering::Relaxed);
    db.index_page(&url, &title, &workspace_id, &content_text, &summary, allow_index)
}

#[tauri::command]
pub fn preferences_list(db: State<'_, Arc<DbState>>) -> Result<Vec<UserPreference>, String> {
    db.list_user_preferences()
}

#[tauri::command]
pub fn preference_toggle(
    db: State<'_, Arc<DbState>>,
    id: i64,
    enabled: bool,
) -> Result<(), String> {
    db.toggle_user_preference(id, enabled)
}

#[tauri::command]
pub fn preference_upsert(
    db: State<'_, Arc<DbState>>,
    key: String,
    value: String,
) -> Result<(), String> {
    db.set_user_preference(&key, &value)
}

#[tauri::command]
pub fn preference_delete(db: State<'_, Arc<DbState>>, id: i64) -> Result<(), String> {
    db.delete_user_preference(id)
}

#[tauri::command]
pub async fn reflect_preferences(db: State<'_, Arc<DbState>>) -> Result<Vec<UserPreference>, String> {
    run_reflection(db.inner().as_ref(), &LocalOllamaReflectionModel).await
}

#[tauri::command]
pub fn get_task_metrics(
    db: State<'_, Arc<DbState>>,
    limit: Option<usize>,
) -> Result<Vec<TaskMetric>, String> {
    db.get_task_metrics(limit.unwrap_or(20))
}

