use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, Runtime, State};
use tokio_util::sync::CancellationToken;

use crate::bridge::cdp::CdpDriver;
use crate::bridge::models::GatewayModelClient;
use crate::bridge::page_driver::{FallbackPageDriver, PageDriver, ScopedPageDriver, ScraperDriver};
use crate::core::agent_runtime::{run_agent_loop, DEFAULT_CONFIRM_TIMEOUT};
use crate::core::agent_types::{
    AgentEvent, AgentSession, AgentState, AgentStatus, WorkspaceContext,
};
use crate::core::orchestrator::{
    run_orchestrator, LlmOrchestratorPlanner, OrchestratorEvent, WorkerRunner,
};
use crate::db::DbState;

#[tauri::command]
pub fn set_local_only(state: State<'_, Arc<AgentState>>, enabled: bool) {
    state.local_only.store(enabled, Ordering::Relaxed);
    println!("SYLVA: local_only mode set to {}", enabled);
}

#[tauri::command]
pub fn get_local_only(state: State<'_, Arc<AgentState>>) -> bool {
    state.local_only.load(Ordering::Relaxed)
}

#[tauri::command]
pub fn get_workspace_statuses(state: State<'_, Arc<AgentState>>) -> HashMap<String, AgentStatus> {
    let mut out = HashMap::new();
    let Ok(ws_map) = state.workspace_sessions.lock() else {
        return out;
    };
    let Ok(sessions) = state.sessions.lock() else {
        return out;
    };
    for (ws, sid) in ws_map.iter() {
        if let Some(sess) = sessions.get(sid) {
            out.insert(ws.clone(), sess.status.clone());
        }
    }
    out
}

#[tauri::command]
pub async fn agent_start<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, Arc<AgentState>>,
    db: State<'_, Arc<DbState>>,
    workspace_id: String,
    tab_id: String,
    workspace_tab_ids: Option<Vec<String>>,
    goal: String,
    on_event: Channel<AgentEvent>,
) -> Result<String, String> {
    let tab_ids = workspace_tab_ids.unwrap_or_else(|| vec![tab_id.clone()]);
    let workspace_ctx = WorkspaceContext::new(workspace_id.clone(), tab_ids);
    if !workspace_ctx.owns_tab(&tab_id) {
        return Err(format!(
            "Workspace '{}' does not own tab '{}'",
            workspace_id, tab_id
        ));
    }

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let session_id = format!("session-{}", nanos);
    let cancel = CancellationToken::new();

    // Cancel any prior running session in this workspace before starting the new one
    let prev_session_id = {
        let mut ws_map = state
            .workspace_sessions
            .lock()
            .map_err(|_| "AgentState lock poisoned".to_string())?;
        ws_map.insert(workspace_id.clone(), session_id.clone())
    };
    {
        let mut sessions = state
            .sessions
            .lock()
            .map_err(|_| "AgentState lock poisoned".to_string())?;
        if let Some(prev_id) = prev_session_id {
            if let Some(prev) = sessions.get_mut(&prev_id) {
                if prev.status == AgentStatus::Running || prev.status == AgentStatus::WaitingConfirm
                {
                    prev.status = AgentStatus::Cancelled;
                    prev.cancel.cancel();
                }
            }
        }
        sessions.insert(
            session_id.clone(),
            AgentSession {
                id: session_id.clone(),
                workspace_id: workspace_id.clone(),
                goal: goal.clone(),
                status: AgentStatus::Running,
                cancel: cancel.clone(),
            },
        );
    }

    let initial_url = app
        .get_webview(&tab_id)
        .and_then(|w| w.url().ok())
        .map(|u| u.to_string())
        .unwrap_or_default();

    let state_arc = Arc::clone(state.inner());
    let db_arc = Arc::clone(db.inner());
    let app_for_nav = app.clone();
    let tab_for_nav = tab_id.clone();
    let nav_hook: crate::bridge::page_driver::WebviewNavHook = Arc::new(move |url: &str| {
        let webview = app_for_nav
            .get_webview(&tab_for_nav)
            .ok_or_else(|| "Tab not found".to_string())?;
        let json_url = serde_json::to_string(url).map_err(|e| e.to_string())?;
        webview
            .eval(format!("window.location.assign({});", json_url))
            .map_err(|e| e.to_string())
    });
    let cdp_driver = CdpDriver::new(app, tab_id.clone(), Arc::clone(&state_arc.cdp_registry));
    let fallback = FallbackPageDriver::with_navigator(cdp_driver, initial_url, Some(nav_hook));
    let driver = Arc::new(ScopedPageDriver::new(
        fallback,
        tab_id,
        workspace_ctx.clone(),
    ));
    let model = Arc::new(GatewayModelClient::from_env(Arc::new(AtomicBool::new(
        state.local_only.load(Ordering::Relaxed),
    ))));
    let sid = session_id.clone();

    tauri::async_runtime::spawn(async move {
        run_agent_loop(
            sid,
            workspace_ctx,
            goal,
            driver,
            model,
            state_arc,
            Some(db_arc),
            cancel,
            DEFAULT_CONFIRM_TIMEOUT,
            move |ev| {
                let _ = on_event.send(ev);
            },
        )
        .await;
    });

    Ok(session_id)
}

#[tauri::command]
pub fn agent_confirm(
    state: State<'_, Arc<AgentState>>,
    id: String,
    approve: bool,
) -> Result<(), String> {
    let sender = {
        let mut pending = state
            .pending_confirms
            .lock()
            .map_err(|_| "AgentState lock poisoned".to_string())?;
        pending.remove(&id)
    };
    if let Some(tx) = sender {
        let _ = tx.send(approve);
        Ok(())
    } else {
        Err(format!("No pending confirmation for id '{}'", id))
    }
}

#[tauri::command]
pub fn agent_stop(state: State<'_, Arc<AgentState>>, session_id: String) -> Result<(), String> {
    let mut sessions = state
        .sessions
        .lock()
        .map_err(|_| "AgentState lock poisoned".to_string())?;
    let session = sessions
        .get_mut(&session_id)
        .ok_or_else(|| format!("Session '{}' not found", session_id))?;
    session.status = AgentStatus::Cancelled;
    session.cancel.cancel();
    Ok(())
}

#[tauri::command]
pub fn agent_stop_workspace(
    state: State<'_, Arc<AgentState>>,
    workspace_id: String,
) -> Result<(), String> {
    let sid = {
        let ws_map = state
            .workspace_sessions
            .lock()
            .map_err(|_| "AgentState lock poisoned".to_string())?;
        ws_map
            .get(&workspace_id)
            .cloned()
            .ok_or_else(|| format!("No active session for workspace '{}'", workspace_id))?
    };
    agent_stop(state, sid)
}

struct TauriWorkerRunner<R: Runtime> {
    app: AppHandle<R>,
    state: Arc<AgentState>,
    db: Arc<DbState>,
    workspace_tabs: HashMap<String, Vec<String>>,
    agent_channel: Channel<AgentEvent>,
}

impl<R: Runtime> WorkerRunner for TauriWorkerRunner<R> {
    fn run_worker<'a>(
        &'a self,
        workspace_id: &'a str,
        task: &'a str,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<String, String>> + Send + 'a>>
    {
        Box::pin(async move {
            let tab_ids = self
                .workspace_tabs
                .get(workspace_id)
                .cloned()
                .unwrap_or_default();
            let primary_tab = tab_ids
                .first()
                .cloned()
                .unwrap_or_else(|| format!("memory-only-{}", workspace_id));
            let ctx_tabs = if tab_ids.is_empty() {
                vec![primary_tab.clone()]
            } else {
                tab_ids
            };
            let workspace_ctx = WorkspaceContext::new(workspace_id.to_string(), ctx_tabs);
            let cancel = CancellationToken::new();
            let sid = format!(
                "orch-{}-{}",
                workspace_id,
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_nanos())
                    .unwrap_or(0)
            );

            {
                let mut sessions = self
                    .state
                    .sessions
                    .lock()
                    .map_err(|_| "AgentState lock poisoned".to_string())?;
                sessions.insert(
                    sid.clone(),
                    AgentSession {
                        id: sid.clone(),
                        workspace_id: workspace_id.to_string(),
                        goal: task.to_string(),
                        status: AgentStatus::Running,
                        cancel: cancel.clone(),
                    },
                );
            }

            let driver: Arc<dyn PageDriver> = if primary_tab.starts_with("memory-only-") {
                let scraper = ScraperDriver::new("https://example.com".to_string());
                Arc::new(ScopedPageDriver::new(scraper, primary_tab, workspace_ctx.clone()))
            } else {
                let initial_url = self
                    .app
                    .get_webview(&primary_tab)
                    .and_then(|w| w.url().ok())
                    .map(|u| u.to_string())
                    .unwrap_or_default();
                let cdp = CdpDriver::new(
                    self.app.clone(),
                    primary_tab.clone(),
                    Arc::clone(&self.state.cdp_registry),
                );
                let fallback = FallbackPageDriver::new(cdp, initial_url);
                Arc::new(ScopedPageDriver::new(
                    fallback,
                    primary_tab,
                    workspace_ctx.clone(),
                ))
            };

            let model = Arc::new(GatewayModelClient::from_env(Arc::new(AtomicBool::new(
                self.state.local_only.load(Ordering::Relaxed),
            ))));

            let final_summary = Arc::new(std::sync::Mutex::new(None::<String>));
            let last_error = Arc::new(std::sync::Mutex::new(None::<String>));
            let sum_clone = Arc::clone(&final_summary);
            let err_clone = Arc::clone(&last_error);
            let ch = self.agent_channel.clone();

            run_agent_loop(
                sid,
                workspace_ctx,
                task.to_string(),
                driver,
                model,
                Arc::clone(&self.state),
                Some(Arc::clone(&self.db)),
                cancel,
                DEFAULT_CONFIRM_TIMEOUT,
                move |ev| {
                    match &ev {
                        AgentEvent::Done { summary } => {
                            if let Ok(mut g) = sum_clone.lock() {
                                *g = Some(summary.clone());
                            }
                        }
                        AgentEvent::Error { msg } => {
                            if let Ok(mut g) = err_clone.lock() {
                                *g = Some(msg.clone());
                            }
                        }
                        _ => {}
                    }
                    let _ = ch.send(ev);
                },
            )
            .await;

            if let Some(summary) = final_summary.lock().ok().and_then(|g| g.clone()) {
                Ok(summary)
            } else if let Some(err) = last_error.lock().ok().and_then(|g| g.clone()) {
                Err(err)
            } else {
                Err("Worker finished without summary".to_string())
            }
        })
    }
}

#[tauri::command]
pub async fn orchestrate_request<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, Arc<AgentState>>,
    db: State<'_, Arc<DbState>>,
    active_workspace: String,
    workspace_tabs: HashMap<String, Vec<String>>,
    request: String,
    on_event: Channel<OrchestratorEvent>,
    on_agent_event: Channel<AgentEvent>,
) -> Result<String, String> {
    let planner = LlmOrchestratorPlanner;
    let worker = TauriWorkerRunner {
        app,
        state: Arc::clone(state.inner()),
        db: Arc::clone(db.inner()),
        workspace_tabs,
        agent_channel: on_agent_event,
    };

    run_orchestrator(
        request,
        active_workspace,
        Some(db.inner().as_ref()),
        &planner,
        &worker,
        move |ev| {
            let _ = on_event.send(ev);
        },
    )
    .await
}
