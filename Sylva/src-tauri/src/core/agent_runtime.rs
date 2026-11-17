use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

use crate::bridge::models::{summarize_workspace_task, ModelClient};
use crate::bridge::page_driver::PageDriver;
use crate::core::agent_types::{AgentEvent, AgentState, AgentStatus, Tool, WorkspaceContext};
use crate::core::gate::{classify, registrable_domain, GateDecision, PageContext};
use crate::core::prompts::{build_system_prompt_with_context, build_user_prompt};
use crate::core::reflection::{run_reflection, LocalOllamaReflectionModel, REFLECT_EVERY_N_TASKS};
use crate::db::DbState;

static COMPLETED_TASKS: AtomicU64 = AtomicU64::new(0);

pub const MAX_STEPS: u32 = 20;
pub const STEP_TIMEOUT: Duration = Duration::from_secs(60);
pub const DEFAULT_CONFIRM_TIMEOUT: Duration = Duration::from_secs(120);

fn next_confirm_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("gate-{}", nanos)
}

fn set_session_status(state: &AgentState, session_id: &str, status: AgentStatus) {
    if let Ok(mut sessions) = state.sessions.lock() {
        if let Some(s) = sessions.get_mut(session_id) {
            s.status = status;
        }
    }
}

fn get_domain_mutex(state: &AgentState, domain: &str) -> Arc<tokio::sync::Mutex<()>> {
    let mut map = state.domain_locks.lock().unwrap();
    map.entry(domain.to_string())
        .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
        .clone()
}

async fn acquire_domain_guard<F>(
    state: &AgentState,
    domain: &str,
    cancel: &CancellationToken,
    emit: &F,
) -> Option<tokio::sync::OwnedMutexGuard<()>>
where
    F: Fn(AgentEvent) + Send + Sync,
{
    let mutex = get_domain_mutex(state, domain);
    if let Ok(guard) = mutex.clone().try_lock_owned() {
        return Some(guard);
    }
    emit(AgentEvent::Notice {
        msg: format!("Domain '{}' is busy with another workspace; waiting...", domain),
    });
    tokio::select! {
        _ = cancel.cancelled() => None,
        guard = mutex.lock_owned() => Some(guard),
    }
}

fn log_step_action(
    db: Option<&DbState>,
    session_id: &str,
    workspace_id: &str,
    tool: &Tool,
    outcome: &str,
    user_decision: &str,
) {
    let Some(db) = db else { return };
    let tool_val = serde_json::to_value(tool).unwrap_or_default();
    let tool_name = tool_val["name"].as_str().unwrap_or("unknown");
    let args_json = serde_json::to_string(&tool_val).unwrap_or_else(|_| "{}".to_string());
    let _ = db.log_action(
        session_id,
        workspace_id,
        tool_name,
        &args_json,
        outcome,
        user_decision,
    );
}

async fn run_step<F>(
    session_id: &str,
    workspace_ctx: &WorkspaceContext,
    step: u32,
    goal: &str,
    past_actions: &mut Vec<String>,
    driver: &dyn PageDriver,
    model: &dyn ModelClient,
    state: &AgentState,
    db: Option<&DbState>,
    cancel: &CancellationToken,
    confirm_timeout: Duration,
    emit: &F,
) -> Result<(bool, Option<String>), String>
where
    F: Fn(AgentEvent) + Send + Sync,
{
    // 1. Observe
    let obs = tokio::select! {
        _ = cancel.cancelled() => return Ok((false, None)),
        res = tokio::time::timeout(STEP_TIMEOUT, driver.observe()) => {
            res.map_err(|_| "Observe timed out".to_string())??
        }
    };
    if let Some(db) = db {
        let allow_index = !state.local_only.load(Ordering::Relaxed);
        let _ = db.index_page(
            &obs.url,
            &obs.url,
            &workspace_ctx.memory_partition,
            &obs.text_summary,
            &obs.summary,
            allow_index,
        );
    }
    emit(AgentEvent::Observation {
        summary: obs.summary.clone(),
    });

    // 2. Plan
    let ws_summary = db.and_then(|d| d.get_workspace_summary(&workspace_ctx.workspace_id).ok().flatten());
    let prefs = db
        .and_then(|d| d.get_user_preferences().ok())
        .unwrap_or_default();
    let system_prompt = build_system_prompt_with_context(
        &workspace_ctx.system_prompt_extra,
        ws_summary.as_deref(),
        &prefs,
    );
    let user_prompt = build_user_prompt(goal, past_actions, &obs);

    let outcome = tokio::select! {
        _ = cancel.cancelled() => return Ok((false, None)),
        res = tokio::time::timeout(
            STEP_TIMEOUT,
            model.plan(&system_prompt, &user_prompt, &obs.url, obs.screenshot_b64.as_deref())
        ) => {
            res.map_err(|_| "Model call timed out".to_string())??
        }
    };

    if let Some(notice) = outcome.notice {
        emit(AgentEvent::Notice { msg: notice });
    }

    let plan = outcome.plan;
    if !workspace_ctx.allows_tool(&plan.tool) {
        let msg = format!(
            "Tool not allowed in workspace '{}'",
            workspace_ctx.workspace_id
        );
        log_step_action(
            db,
            session_id,
            &workspace_ctx.workspace_id,
            &plan.tool,
            &msg,
            "denied",
        );
        emit(AgentEvent::Error { msg });
        return Ok((true, None));
    }

    emit(AgentEvent::Step {
        n: step,
        thought: plan.thought.clone(),
        tool: plan.tool.clone(),
    });

    // 3. Gate
    let page_ctx = PageContext {
        current_url: obs.url.clone(),
        elements: obs.elements.clone(),
    };
    let mut user_decision = "none";
    match classify(&plan.tool, &page_ctx) {
        GateDecision::Deny(reason) => {
            log_step_action(
                db,
                session_id,
                &workspace_ctx.workspace_id,
                &plan.tool,
                &reason,
                "denied",
            );
            emit(AgentEvent::Error { msg: reason });
            return Ok((true, None));
        }
        GateDecision::NeedsConfirm(reason) => {
            let confirm_id = next_confirm_id();
            let (tx, rx) = oneshot::channel::<bool>();
            {
                let mut pending = state
                    .pending_confirms
                    .lock()
                    .map_err(|_| "AgentState lock poisoned".to_string())?;
                pending.insert(confirm_id.clone(), tx);
            }
            set_session_status(state, session_id, AgentStatus::WaitingConfirm);
            emit(AgentEvent::GateRequest {
                id: confirm_id.clone(),
                tool: plan.tool.clone(),
                reason,
            });

            let approved = tokio::select! {
                _ = cancel.cancelled() => {
                    if let Ok(mut pending) = state.pending_confirms.lock() {
                        pending.remove(&confirm_id);
                    }
                    return Ok((false, None));
                }
                res = tokio::time::timeout(confirm_timeout, rx) => {
                    match res {
                        Ok(Ok(v)) => v,
                        _ => {
                            if let Ok(mut pending) = state.pending_confirms.lock() {
                                pending.remove(&confirm_id);
                            }
                            false
                        }
                    }
                }
            };
            set_session_status(state, session_id, AgentStatus::Running);

            if !approved {
                log_step_action(
                    db,
                    session_id,
                    &workspace_ctx.workspace_id,
                    &plan.tool,
                    "confirmation_denied_or_timeout",
                    "denied",
                );
                emit(AgentEvent::Error {
                    msg: "Action denied or confirmation timed out".to_string(),
                });
                past_actions.push(format!("DENIED: {:?}", plan.tool));
                return Ok((true, None));
            }
            user_decision = "approved";
        }
        GateDecision::Allow => {}
    }

    // 4. Act (acquire per-domain lock for page-mutating actions)
    let action_domain = match &plan.tool {
        Tool::Navigate { url } => registrable_domain(url),
        Tool::Click { .. } | Tool::Type { .. } | Tool::Scroll { .. } => {
            registrable_domain(&obs.url)
        }
        _ => None,
    };
    let _domain_guard = if let Some(dom) = action_domain.as_deref() {
        match acquire_domain_guard(state, dom, cancel, emit).await {
            Some(g) => Some(g),
            None => return Ok((false, None)),
        }
    } else {
        None
    };

    match &plan.tool {
        Tool::Done { summary } => {
            log_step_action(
                db,
                session_id,
                &workspace_ctx.workspace_id,
                &plan.tool,
                "done",
                user_decision,
            );
            set_session_status(state, session_id, AgentStatus::Done);
            emit(AgentEvent::Done {
                summary: summary.clone(),
            });
            return Ok((false, Some(summary.clone())));
        }
        Tool::AskUser { question } => {
            log_step_action(
                db,
                session_id,
                &workspace_ctx.workspace_id,
                &plan.tool,
                "ask_user",
                user_decision,
            );
            set_session_status(state, session_id, AgentStatus::Done);
            let msg = format!("Question for user: {}", question);
            emit(AgentEvent::Done {
                summary: msg.clone(),
            });
            return Ok((false, Some(msg)));
        }
        Tool::Navigate { url } => {
            tokio::select! {
                _ = cancel.cancelled() => return Ok((false, None)),
                res = tokio::time::timeout(STEP_TIMEOUT, driver.navigate(url)) => {
                    res.map_err(|_| "Navigate timed out".to_string())??;
                }
            }
            log_step_action(
                db,
                session_id,
                &workspace_ctx.workspace_id,
                &plan.tool,
                "executed",
                user_decision,
            );
            past_actions.push(format!("NAVIGATE {}", url));
        }
        Tool::Click { id } => {
            tokio::select! {
                _ = cancel.cancelled() => return Ok((false, None)),
                res = tokio::time::timeout(STEP_TIMEOUT, driver.click(*id)) => {
                    res.map_err(|_| "Click timed out".to_string())??;
                }
            }
            log_step_action(
                db,
                session_id,
                &workspace_ctx.workspace_id,
                &plan.tool,
                "executed",
                user_decision,
            );
            past_actions.push(format!("CLICK {}", id));
        }
        Tool::Type { id, text } => {
            tokio::select! {
                _ = cancel.cancelled() => return Ok((false, None)),
                res = tokio::time::timeout(STEP_TIMEOUT, driver.type_text(*id, text)) => {
                    res.map_err(|_| "Type timed out".to_string())??;
                }
            }
            log_step_action(
                db,
                session_id,
                &workspace_ctx.workspace_id,
                &plan.tool,
                "executed",
                user_decision,
            );
            past_actions.push(format!("TYPE {} {:?}", id, text));
        }
        Tool::Scroll { direction } => {
            tokio::select! {
                _ = cancel.cancelled() => return Ok((false, None)),
                res = tokio::time::timeout(STEP_TIMEOUT, driver.scroll(direction)) => {
                    res.map_err(|_| "Scroll timed out".to_string())??;
                }
            }
            log_step_action(
                db,
                session_id,
                &workspace_ctx.workspace_id,
                &plan.tool,
                "executed",
                user_decision,
            );
            past_actions.push(format!("SCROLL {}", direction));
        }
        Tool::ReadPage => {
            let post_obs = tokio::select! {
                _ = cancel.cancelled() => return Ok((false, None)),
                res = tokio::time::timeout(STEP_TIMEOUT, driver.observe()) => {
                    res.map_err(|_| "ReadPage timed out".to_string())??
                }
            };
            log_step_action(
                db,
                session_id,
                &workspace_ctx.workspace_id,
                &plan.tool,
                "executed",
                user_decision,
            );
            emit(AgentEvent::Observation {
                summary: post_obs.summary,
            });
            past_actions.push("READ_PAGE".to_string());
        }
        Tool::Recall { query } => {
            let recall_text = if let Some(db) = db {
                let _ = db.log_search(query, &workspace_ctx.memory_partition);
                let hits = db.memory_search(query, Some(&workspace_ctx.memory_partition), 5)?;
                let prefs = db.get_user_preferences().unwrap_or_default();
                let mut parts = Vec::new();
                if hits.is_empty() {
                    parts.push(format!(
                        "[from memory] No saved pages matched '{}' in workspace '{}'.",
                        query, workspace_ctx.memory_partition
                    ));
                } else {
                    parts.push("[from memory]".to_string());
                    for h in hits {
                        parts.push(format!("- [from memory] {} ({}) — {}", h.title, h.url, h.snippet));
                    }
                }
                if !prefs.is_empty() {
                    parts.push("[user preferences]".to_string());
                    for (k, v) in prefs {
                        parts.push(format!("- {}: {}", k, v));
                    }
                }
                parts.join("\n")
            } else {
                "[from memory] Memory database unavailable.".to_string()
            };
            log_step_action(
                db,
                session_id,
                &workspace_ctx.workspace_id,
                &plan.tool,
                "executed",
                user_decision,
            );
            emit(AgentEvent::Observation {
                summary: recall_text.clone(),
            });
            past_actions.push(format!("RECALL '{}':\n{}", query, recall_text));
        }
    }

    Ok((true, None))
}

async fn update_rolling_summary(
    db: Option<&DbState>,
    workspace_id: &str,
    goal: &str,
    outcome: &str,
) {
    let Some(db) = db else { return };
    let prev = db.get_workspace_summary(workspace_id).ok().flatten();
    let updated = summarize_workspace_task(prev.as_deref(), goal, outcome).await;
    let _ = db.upsert_workspace_summary(workspace_id, &updated);
}

pub async fn run_agent_loop<F>(
    session_id: String,
    workspace_ctx: WorkspaceContext,
    goal: String,
    driver: Arc<dyn PageDriver>,
    model: Arc<dyn ModelClient>,
    state: Arc<AgentState>,
    db: Option<Arc<DbState>>,
    cancel: CancellationToken,
    confirm_timeout: Duration,
    emit: F,
) where
    F: Fn(AgentEvent) + Send + Sync,
{
    let mut past_actions = Vec::new();
    let mut final_outcome: Option<String> = None;
    let mut denied_gates: i64 = 0;

    for step in 1..=MAX_STEPS {
        if cancel.is_cancelled() {
            set_session_status(&state, &session_id, AgentStatus::Cancelled);
            if let Some(d) = db.as_deref() {
                let _ = d.record_task_metric(&session_id, &workspace_ctx.workspace_id, denied_gates, 1, 0);
            }
            emit(AgentEvent::Cancelled);
            return;
        }

        match run_step(
            &session_id,
            &workspace_ctx,
            step,
            &goal,
            &mut past_actions,
            driver.as_ref(),
            model.as_ref(),
            &state,
            db.as_deref(),
            &cancel,
            confirm_timeout,
            &emit,
        )
        .await
        {
            Ok((true, _)) => {
                if past_actions.last().map(|s| s.starts_with("DENIED:")).unwrap_or(false) {
                    denied_gates += 1;
                }
            }
            Ok((false, summary_opt)) => {
                if cancel.is_cancelled() {
                    set_session_status(&state, &session_id, AgentStatus::Cancelled);
                    if let Some(d) = db.as_deref() {
                        let _ = d.record_task_metric(&session_id, &workspace_ctx.workspace_id, denied_gates, 1, 0);
                    }
                    emit(AgentEvent::Cancelled);
                    return;
                }
                final_outcome = summary_opt;
                break;
            }
            Err(err) => {
                set_session_status(&state, &session_id, AgentStatus::Error);
                if let Some(d) = db.as_deref() {
                    let _ = d.record_task_metric(&session_id, &workspace_ctx.workspace_id, denied_gates, 0, 0);
                }
                emit(AgentEvent::Error { msg: err.clone() });
                update_rolling_summary(db.as_deref(), &workspace_ctx.workspace_id, &goal, &err)
                    .await;
                return;
            }
        }
    }

    if let Some(outcome) = final_outcome {
        if let Some(d) = db.as_deref() {
            let _ = d.record_task_metric(&session_id, &workspace_ctx.workspace_id, denied_gates, 0, 0);
        }
        update_rolling_summary(
            db.as_deref(),
            &workspace_ctx.workspace_id,
            &goal,
            &outcome,
        )
        .await;
        if let Some(db_arc) = db {
            let n = COMPLETED_TASKS.fetch_add(1, Ordering::Relaxed) + 1;
            if n % REFLECT_EVERY_N_TASKS == 0 {
                tokio::spawn(async move {
                    let _ = run_reflection(&db_arc, &LocalOllamaReflectionModel).await;
                });
            }
        }
    } else {
        set_session_status(&state, &session_id, AgentStatus::Error);
        if let Some(d) = db.as_deref() {
            let _ = d.record_task_metric(&session_id, &workspace_ctx.workspace_id, denied_gates, 0, 0);
        }
        let msg = format!("Reached maximum step limit ({})", MAX_STEPS);
        emit(AgentEvent::Error { msg: msg.clone() });
        update_rolling_summary(db.as_deref(), &workspace_ctx.workspace_id, &goal, &msg).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::future::Future;
    use std::pin::Pin;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::sync::mpsc;

    use crate::bridge::models::{ModelPlan, PlanOutcome};
    use crate::core::agent_types::{AgentSession, PageElement, PageObservation};

    struct SlowModel;
    impl ModelClient for SlowModel {
        fn plan<'a>(
            &'a self,
            _system_prompt: &'a str,
            _user_prompt: &'a str,
            _current_url: &'a str,
            _screenshot_b64: Option<&'a str>,
        ) -> Pin<Box<dyn Future<Output = Result<PlanOutcome, String>> + Send + 'a>> {
            Box::pin(async move {
                tokio::time::sleep(Duration::from_secs(30)).await;
                Ok(PlanOutcome {
                    plan: ModelPlan {
                        thought: "done".into(),
                        tool: Tool::Done {
                            summary: "ok".into(),
                        },
                    },
                    notice: None,
                })
            })
        }
    }

    struct FastDoneModel;
    impl ModelClient for FastDoneModel {
        fn plan<'a>(
            &'a self,
            _system_prompt: &'a str,
            _user_prompt: &'a str,
            _current_url: &'a str,
            _screenshot_b64: Option<&'a str>,
        ) -> Pin<Box<dyn Future<Output = Result<PlanOutcome, String>> + Send + 'a>> {
            Box::pin(async move {
                tokio::time::sleep(Duration::from_millis(80)).await;
                Ok(PlanOutcome {
                    plan: ModelPlan {
                        thought: "done".into(),
                        tool: Tool::Done {
                            summary: "completed".into(),
                        },
                    },
                    notice: None,
                })
            })
        }
    }

    struct BuyButtonModel {
        step: AtomicUsize,
    }
    impl ModelClient for BuyButtonModel {
        fn plan<'a>(
            &'a self,
            _system_prompt: &'a str,
            _user_prompt: &'a str,
            _current_url: &'a str,
            _screenshot_b64: Option<&'a str>,
        ) -> Pin<Box<dyn Future<Output = Result<PlanOutcome, String>> + Send + 'a>> {
            Box::pin(async move {
                let n = self.step.fetch_add(1, Ordering::SeqCst);
                if n == 0 {
                    Ok(PlanOutcome {
                        plan: ModelPlan {
                            thought: "click buy".into(),
                            tool: Tool::Click { id: 1 },
                        },
                        notice: None,
                    })
                } else {
                    Ok(PlanOutcome {
                        plan: ModelPlan {
                            thought: "done".into(),
                            tool: Tool::Done {
                                summary: "finished".into(),
                            },
                        },
                        notice: None,
                    })
                }
            })
        }
    }

    struct RecallModel {
        step: AtomicUsize,
        expected_absent: String,
    }
    impl ModelClient for RecallModel {
        fn plan<'a>(
            &'a self,
            _system_prompt: &'a str,
            user_prompt: &'a str,
            _current_url: &'a str,
            _screenshot_b64: Option<&'a str>,
        ) -> Pin<Box<dyn Future<Output = Result<PlanOutcome, String>> + Send + 'a>> {
            let prompt_copy = user_prompt.to_string();
            let absent = self.expected_absent.clone();
            Box::pin(async move {
                let n = self.step.fetch_add(1, Ordering::SeqCst);
                if n == 0 {
                    Ok(PlanOutcome {
                        plan: ModelPlan {
                            thought: "check memory".into(),
                            tool: Tool::Recall {
                                query: "circadian".into(),
                            },
                        },
                        notice: None,
                    })
                } else {
                    assert!(prompt_copy.contains("[from memory]"));
                    assert!(prompt_copy.contains("https://en.wikipedia.org/wiki/Circadian_rhythm"));
                    if !absent.is_empty() {
                        assert!(!prompt_copy.contains(&absent));
                    }
                    Ok(PlanOutcome {
                        plan: ModelPlan {
                            thought: "done".into(),
                            tool: Tool::Done {
                                summary: "recalled".into(),
                            },
                        },
                        notice: None,
                    })
                }
            })
        }
    }

    struct MockDriver {
        clicks: AtomicUsize,
    }
    impl PageDriver for MockDriver {
        fn observe(
            &self,
        ) -> Pin<Box<dyn Future<Output = Result<PageObservation, String>> + Send + '_>> {
            Box::pin(async move {
                Ok(PageObservation {
                    url: "https://shop.example.com/item".into(),
                    elements: vec![PageElement {
                        id: 1,
                        tag: "button".into(),
                        text: "Buy Now".into(),
                        x: 10.0,
                        y: 10.0,
                    }],
                    screenshot_b64: None,
                    text_summary: "Buy item".into(),
                    summary: "1 element".into(),
                })
            })
        }
        fn click(&self, _id: u32) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + '_>> {
            Box::pin(async move {
                self.clicks.fetch_add(1, Ordering::SeqCst);
                Ok(())
            })
        }
        fn type_text<'a>(
            &'a self,
            _id: u32,
            _text: &'a str,
        ) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>> {
            Box::pin(async move { Ok(()) })
        }
        fn navigate<'a>(
            &'a self,
            _url: &'a str,
        ) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>> {
            Box::pin(async move { Ok(()) })
        }
        fn scroll<'a>(
            &'a self,
            _direction: &'a str,
        ) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>> {
            Box::pin(async move { Ok(()) })
        }
    }

    fn setup_state(session_id: &str, workspace_id: &str, cancel: CancellationToken) -> Arc<AgentState> {
        let state = Arc::new(AgentState::default());
        add_session(&state, session_id, workspace_id, cancel);
        state
    }

    fn add_session(state: &AgentState, session_id: &str, workspace_id: &str, cancel: CancellationToken) {
        state.sessions.lock().unwrap().insert(
            session_id.into(),
            AgentSession {
                id: session_id.into(),
                workspace_id: workspace_id.into(),
                goal: "test".into(),
                status: AgentStatus::Running,
                cancel,
            },
        );
    }

    #[tokio::test]
    async fn stop_cancels_immediately_mid_model_call() {
        let cancel = CancellationToken::new();
        let state = setup_state("s1", "personal", cancel.clone());
        let driver = Arc::new(MockDriver {
            clicks: AtomicUsize::new(0),
        });
        let model = Arc::new(SlowModel);
        let (tx, mut rx) = mpsc::unbounded_channel();

        let cancel_clone = cancel.clone();
        let handle = tokio::spawn(run_agent_loop(
            "s1".into(),
            WorkspaceContext::new("personal".into(), vec!["t1".into()]),
            "test".into(),
            driver,
            model,
            state.clone(),
            None,
            cancel_clone,
            Duration::from_secs(5),
            move |ev| {
                let _ = tx.send(ev);
            },
        ));

        tokio::time::sleep(Duration::from_millis(50)).await;
        let start = std::time::Instant::now();
        cancel.cancel();
        handle.await.unwrap();
        assert!(start.elapsed() < Duration::from_secs(1));

        let mut saw_cancelled = false;
        while let Ok(ev) = rx.try_recv() {
            if matches!(ev, AgentEvent::Cancelled) {
                saw_cancelled = true;
            }
        }
        assert!(saw_cancelled);
    }

    #[tokio::test]
    async fn buy_button_blocks_until_confirmed_and_denied_never_executes() {
        let cancel = CancellationToken::new();
        let state = setup_state("s-deny", "personal", cancel.clone());
        let driver = Arc::new(MockDriver {
            clicks: AtomicUsize::new(0),
        });
        let model = Arc::new(BuyButtonModel {
            step: AtomicUsize::new(0),
        });
        let (tx, mut rx) = mpsc::unbounded_channel();

        let handle = tokio::spawn(run_agent_loop(
            "s-deny".into(),
            WorkspaceContext::new("personal".into(), vec!["t1".into()]),
            "buy".into(),
            driver.clone(),
            model,
            state.clone(),
            None,
            cancel,
            Duration::from_secs(5),
            move |ev| {
                let _ = tx.send(ev);
            },
        ));

        let gate_id = loop {
            match rx.recv().await.unwrap() {
                AgentEvent::GateRequest { id, .. } => break id,
                _ => {}
            }
        };
        assert_eq!(driver.clicks.load(Ordering::SeqCst), 0);
        if let Some(sender) = state.pending_confirms.lock().unwrap().remove(&gate_id) {
            let _ = sender.send(false);
        }
        handle.await.unwrap();
        assert_eq!(driver.clicks.load(Ordering::SeqCst), 0);

        let cancel2 = CancellationToken::new();
        let state2 = setup_state("s-timeout", "personal", cancel2.clone());
        let driver2 = Arc::new(MockDriver {
            clicks: AtomicUsize::new(0),
        });
        let model2 = Arc::new(BuyButtonModel {
            step: AtomicUsize::new(0),
        });
        let (tx2, _rx2) = mpsc::unbounded_channel();
        run_agent_loop(
            "s-timeout".into(),
            WorkspaceContext::new("personal".into(), vec!["t1".into()]),
            "buy".into(),
            driver2.clone(),
            model2,
            state2,
            None,
            cancel2,
            Duration::from_millis(50),
            move |ev| {
                let _ = tx2.send(ev);
            },
        )
        .await;
        assert_eq!(driver2.clicks.load(Ordering::SeqCst), 0);

        let cancel3 = CancellationToken::new();
        let state3 = setup_state("s-approve", "personal", cancel3.clone());
        let driver3 = Arc::new(MockDriver {
            clicks: AtomicUsize::new(0),
        });
        let model3 = Arc::new(BuyButtonModel {
            step: AtomicUsize::new(0),
        });
        let (tx3, mut rx3) = mpsc::unbounded_channel();
        let handle3 = tokio::spawn(run_agent_loop(
            "s-approve".into(),
            WorkspaceContext::new("personal".into(), vec!["t1".into()]),
            "buy".into(),
            driver3.clone(),
            model3,
            state3.clone(),
            None,
            cancel3,
            Duration::from_secs(5),
            move |ev| {
                let _ = tx3.send(ev);
            },
        ));
        let gate_id3 = loop {
            match rx3.recv().await.unwrap() {
                AgentEvent::GateRequest { id, .. } => break id,
                _ => {}
            }
        };
        if let Some(sender) = state3.pending_confirms.lock().unwrap().remove(&gate_id3) {
            let _ = sender.send(true);
        }
        handle3.await.unwrap();
        assert_eq!(driver3.clicks.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn agent_recalls_own_workspace_and_prefs_not_other_workspace() {
        let db = Arc::new(DbState::open_in_memory().unwrap());
        db.set_user_preference("citation_style", "APA").unwrap();
        db.index_page(
            "https://en.wikipedia.org/wiki/Circadian_rhythm",
            "Circadian rhythm",
            "research",
            "A circadian rhythm is a natural internal process that regulates the sleep-wake cycle.",
            "Sleep-wake cycle",
            true,
        )
        .unwrap();
        db.index_page(
            "https://secret-work.example.com/circadian",
            "Work Secret",
            "work",
            "Confidential circadian project notes.",
            "Work secret",
            true,
        )
        .unwrap();

        let cancel = CancellationToken::new();
        let state = setup_state("s-recall", "research", cancel.clone());
        let driver = Arc::new(MockDriver {
            clicks: AtomicUsize::new(0),
        });
        let model = Arc::new(RecallModel {
            step: AtomicUsize::new(0),
            expected_absent: "secret-work.example.com".into(),
        });
        let (tx, mut rx) = mpsc::unbounded_channel();

        run_agent_loop(
            "s-recall".into(),
            WorkspaceContext::new("research".into(), vec!["t-res".into()]),
            "recall circadian".into(),
            driver,
            model,
            state,
            Some(Arc::clone(&db)),
            cancel,
            Duration::from_secs(5),
            move |ev| {
                let _ = tx.send(ev);
            },
        )
        .await;

        let mut saw_from_memory = false;
        let mut saw_pref = false;
        while let Ok(ev) = rx.try_recv() {
            if let AgentEvent::Observation { summary } = ev {
                if summary.contains("[from memory]") {
                    saw_from_memory = true;
                }
                if summary.contains("citation_style: APA") {
                    saw_pref = true;
                }
            }
        }
        assert!(saw_from_memory);
        assert!(saw_pref);
        assert!(!db.memory_export().unwrap().actions.is_empty());
    }

    #[tokio::test]
    async fn two_workspaces_run_in_parallel_and_stopping_one_leaves_other_running() {
        let state = Arc::new(AgentState::default());
        let cancel_work = CancellationToken::new();
        let cancel_research = CancellationToken::new();
        add_session(&state, "s-work", "work", cancel_work.clone());
        add_session(&state, "s-research", "research", cancel_research.clone());

        let (tx_w, mut rx_w) = mpsc::unbounded_channel();
        let (tx_r, mut rx_r) = mpsc::unbounded_channel();

        let h_work = tokio::spawn(run_agent_loop(
            "s-work".into(),
            WorkspaceContext::new("work".into(), vec!["t-w".into()]),
            "slow work".into(),
            Arc::new(MockDriver { clicks: AtomicUsize::new(0) }),
            Arc::new(SlowModel),
            Arc::clone(&state),
            None,
            cancel_work.clone(),
            Duration::from_secs(5),
            move |ev| { let _ = tx_w.send(ev); },
        ));

        let h_research = tokio::spawn(run_agent_loop(
            "s-research".into(),
            WorkspaceContext::new("research".into(), vec!["t-r".into()]),
            "fast research".into(),
            Arc::new(MockDriver { clicks: AtomicUsize::new(0) }),
            Arc::new(FastDoneModel),
            Arc::clone(&state),
            None,
            cancel_research,
            Duration::from_secs(5),
            move |ev| { let _ = tx_r.send(ev); },
        ));

        tokio::time::sleep(Duration::from_millis(20)).await;
        cancel_work.cancel();
        h_work.await.unwrap();
        h_research.await.unwrap();

        let mut work_cancelled = false;
        while let Ok(ev) = rx_w.try_recv() {
            if matches!(ev, AgentEvent::Cancelled) {
                work_cancelled = true;
            }
        }
        let mut research_done = false;
        while let Ok(ev) = rx_r.try_recv() {
            if matches!(ev, AgentEvent::Done { .. }) {
                research_done = true;
            }
        }
        assert!(work_cancelled);
        assert!(research_done);
    }
}
