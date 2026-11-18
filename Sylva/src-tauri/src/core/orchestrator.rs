use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;

use serde::{Deserialize, Serialize};

use crate::db::DbState;

pub const MAX_SUBTASKS: usize = 3;
pub const MAX_REPLANS: usize = 1;
pub const KNOWN_WORKSPACES: &[&str] = &["personal", "work", "research"];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Subtask {
    pub workspace_id: String,
    pub task: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuleRoute {
    NeuroSummarize,
    StudyModule,
    SingleWorkspace(Subtask),
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum OrchestratorEvent {
    Plan { subtasks: Vec<Subtask>, used_llm: bool },
    Dispatched { workspace_id: String, task: String },
    WorkerDone { workspace_id: String, summary: String },
    Merged { answer: String },
    RouteToUi { target: String },
    Error { msg: String },
}

pub trait OrchestratorPlanner: Send + Sync {
    fn plan<'a>(
        &'a self,
        request: &'a str,
        workspace_summaries: &'a HashMap<String, String>,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<Subtask>, String>> + Send + 'a>>;
}

pub trait WorkerRunner: Send + Sync {
    fn run_worker<'a>(
        &'a self,
        workspace_id: &'a str,
        task: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<String, String>> + Send + 'a>>;
}

/// Pure rule-based router (zero LLM calls).
pub fn route_by_rules(request: &str, active_workspace: &str) -> Option<RuleRoute> {
    let lower = request.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return None;
    }

    if lower.contains("summarize this page") || lower.contains("summarize page") {
        return Some(RuleRoute::NeuroSummarize);
    }
    if lower == "study"
        || lower.starts_with("study ")
        || lower.contains("concept map")
        || lower.contains("podcast")
    {
        return Some(RuleRoute::StudyModule);
    }

    // Multi-workspace comparisons must go to the structured planner
    if lower.contains("compare") {
        return None;
    }

    let mut mentioned = Vec::new();
    for &ws in KNOWN_WORKSPACES {
        if lower.contains(&format!("in {}", ws))
            || lower.contains(&format!("@{}", ws))
            || lower.starts_with(&format!("{}:", ws))
        {
            mentioned.push(ws);
        }
    }
    if mentioned.len() == 1 {
        return Some(RuleRoute::SingleWorkspace(Subtask {
            workspace_id: mentioned[0].to_string(),
            task: request.trim().to_string(),
        }));
    }

    if lower.starts_with("open ") || lower.starts_with("go to ") {
        let ws = if KNOWN_WORKSPACES.contains(&active_workspace) {
            active_workspace
        } else {
            "personal"
        };
        return Some(RuleRoute::SingleWorkspace(Subtask {
            workspace_id: ws.to_string(),
            task: request.trim().to_string(),
        }));
    }

    None
}

pub fn parse_subtasks_json(raw: &str) -> Result<Vec<Subtask>, String> {
    let trimmed = raw.trim();
    if let Ok(mut list) = serde_json::from_str::<Vec<Subtask>>(trimmed) {
        list.truncate(MAX_SUBTASKS);
        return Ok(list);
    }
    if let (Some(start), Some(end)) = (trimmed.find('['), trimmed.rfind(']')) {
        if start < end {
            if let Ok(mut list) = serde_json::from_str::<Vec<Subtask>>(&trimmed[start..=end]) {
                list.truncate(MAX_SUBTASKS);
                return Ok(list);
            }
        }
    }
    Err(format!("Invalid orchestrator plan JSON: {}", raw))
}

pub fn collect_workspace_summaries(db: Option<&DbState>) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for &ws in KNOWN_WORKSPACES {
        let summary = db
            .and_then(|d| d.get_workspace_summary(ws).ok().flatten())
            .unwrap_or_else(|| "No prior activity.".to_string());
        out.insert(ws.to_string(), summary);
    }
    out
}

pub struct LlmOrchestratorPlanner;

impl LlmOrchestratorPlanner {
    pub fn build_prompt(request: &str, summaries: &HashMap<String, String>) -> String {
        let mut ctx = String::new();
        for &ws in KNOWN_WORKSPACES {
            let s = summaries
                .get(ws)
                .map(|v| v.as_str())
                .unwrap_or("No prior activity.");
            ctx.push_str(&format!("- {}: {}\n", ws, s));
        }
        format!(
            "You are the Sylva Orchestrator. Route the user request to 1 to 3 workspaces \
(valid workspace_id values: personal, work, research; note: 'Study' maps to 'research').\n\
You see ONLY workspace summaries below.\n\
Workspace summaries:\n{}\n\
User request: {}\n\n\
Respond ONLY with a JSON array of objects: [{{\"workspace_id\":\"...\",\"task\":\"...\"}}]",
            ctx, request
        )
    }
}

impl OrchestratorPlanner for LlmOrchestratorPlanner {
    fn plan<'a>(
        &'a self,
        request: &'a str,
        workspace_summaries: &'a HashMap<String, String>,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<Subtask>, String>> + Send + 'a>> {
        Box::pin(async move {
            let prompt = Self::build_prompt(request, workspace_summaries);
            let client = reqwest::Client::new();

            if let Ok(api_key) = std::env::var("GEMINI_API_KEY") {
                if !api_key.trim().is_empty() {
                    let model = std::env::var("GEMINI_MODEL")
                        .ok()
                        .filter(|v| !v.trim().is_empty())
                        .unwrap_or_else(|| "gemini-3.6-flash".to_string());
                    let url = format!(
                        "https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent?key={}",
                        model, api_key
                    );
                    if let Ok(res) = client
                        .post(&url)
                        .json(&serde_json::json!({
                            "contents": [{ "role": "user", "parts": [{ "text": prompt }] }],
                            "generationConfig": { "temperature": 0.1 }
                        }))
                        .send()
                        .await
                    {
                        if let Ok(json) = res.json::<serde_json::Value>().await {
                            if let Some(text) =
                                json["candidates"][0]["content"]["parts"][0]["text"].as_str()
                            {
                                if let Ok(tasks) = parse_subtasks_json(text) {
                                    return Ok(tasks);
                                }
                            }
                        }
                    }
                }
            }

            let ollama_model = std::env::var("OLLAMA_AGENT_MODEL")
                .ok()
                .filter(|v| !v.trim().is_empty())
                .unwrap_or_else(|| "qwen2.5:7b-instruct".to_string());
            let res = client
                .post("http://localhost:11434/api/generate")
                .json(&serde_json::json!({
                    "model": ollama_model,
                    "prompt": prompt,
                    "stream": false,
                    "options": { "temperature": 0.1 }
                }))
                .send()
                .await
                .map_err(|e| format!("Orchestrator planner failed: {}", e))?;
            let json: serde_json::Value = res
                .json()
                .await
                .map_err(|e| format!("Failed to decode planner response: {}", e))?;
            let raw = json["response"].as_str().unwrap_or("");
            parse_subtasks_json(raw)
        })
    }
}

pub async fn run_orchestrator<F>(
    request: String,
    active_workspace: String,
    db: Option<&DbState>,
    planner: &dyn OrchestratorPlanner,
    worker: &dyn WorkerRunner,
    emit: F,
) -> Result<String, String>
where
    F: Fn(OrchestratorEvent) + Send + Sync,
{
    if let Some(route) = route_by_rules(&request, &active_workspace) {
        match route {
            RuleRoute::NeuroSummarize => {
                emit(OrchestratorEvent::RouteToUi {
                    target: "neuro".into(),
                });
                return Ok("Routed to Neuro Engine.".into());
            }
            RuleRoute::StudyModule => {
                emit(OrchestratorEvent::RouteToUi {
                    target: "study".into(),
                });
                return Ok("Routed to Study Module.".into());
            }
            RuleRoute::SingleWorkspace(subtask) => {
                let subtasks = vec![subtask];
                emit(OrchestratorEvent::Plan {
                    subtasks: subtasks.clone(),
                    used_llm: false,
                });
                return execute_and_merge(&subtasks, None, db, &request, planner, worker, &emit).await;
            }
        }
    }

    let summaries = collect_workspace_summaries(db);
    let mut subtasks = planner.plan(&request, &summaries).await?;
    subtasks.truncate(MAX_SUBTASKS);
    if subtasks.is_empty() {
        let msg = "Orchestrator produced an empty plan.".to_string();
        emit(OrchestratorEvent::Error { msg: msg.clone() });
        return Err(msg);
    }

    emit(OrchestratorEvent::Plan {
        subtasks: subtasks.clone(),
        used_llm: true,
    });

    execute_and_merge(
        &subtasks,
        Some(&summaries),
        db,
        &request,
        planner,
        worker,
        &emit,
    )
    .await
}

async fn execute_and_merge<F>(
    subtasks: &[Subtask],
    summaries: Option<&HashMap<String, String>>,
    db: Option<&DbState>,
    request: &str,
    planner: &dyn OrchestratorPlanner,
    worker: &dyn WorkerRunner,
    emit: &F,
) -> Result<String, String>
where
    F: Fn(OrchestratorEvent) + Send + Sync,
{
    let mut results: Vec<(String, String)> = Vec::new();
    let mut replans_used = 0;

    for st in subtasks.iter().take(MAX_SUBTASKS) {
        emit(OrchestratorEvent::Dispatched {
            workspace_id: st.workspace_id.clone(),
            task: st.task.clone(),
        });

        match worker.run_worker(&st.workspace_id, &st.task).await {
            Ok(summary) => {
                emit(OrchestratorEvent::WorkerDone {
                    workspace_id: st.workspace_id.clone(),
                    summary: summary.clone(),
                });
                results.push((st.workspace_id.clone(), summary));
            }
            Err(err) => {
                if replans_used < MAX_REPLANS {
                    replans_used += 1;
                    let fallback_summaries = summaries
                        .cloned()
                        .unwrap_or_else(|| collect_workspace_summaries(db));
                    let replan_req = format!(
                        "{} (previous subtask for '{}' failed: {})",
                        request, st.workspace_id, err
                    );
                    if let Ok(new_tasks) = planner.plan(&replan_req, &fallback_summaries).await {
                        if let Some(replacement) = new_tasks.into_iter().next() {
                            emit(OrchestratorEvent::Dispatched {
                                workspace_id: replacement.workspace_id.clone(),
                                task: replacement.task.clone(),
                            });
                            if let Ok(summary) = worker
                                .run_worker(&replacement.workspace_id, &replacement.task)
                                .await
                            {
                                emit(OrchestratorEvent::WorkerDone {
                                    workspace_id: replacement.workspace_id.clone(),
                                    summary: summary.clone(),
                                });
                                results.push((replacement.workspace_id, summary));
                                continue;
                            }
                        }
                    }
                }
                emit(OrchestratorEvent::Error {
                    msg: format!("[{}] {}", st.workspace_id, err),
                });
                results.push((st.workspace_id.clone(), format!("Error: {}", err)));
            }
        }
    }

    let merged = results
        .iter()
        .map(|(ws, summary)| format!("### [{}]\n{}", ws, summary))
        .collect::<Vec<_>>()
        .join("\n\n");

    emit(OrchestratorEvent::Merged {
        answer: merged.clone(),
    });
    Ok(merged)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    struct CountingPlanner {
        calls: AtomicUsize,
        plan_out: Vec<Subtask>,
    }

    impl OrchestratorPlanner for CountingPlanner {
        fn plan<'a>(
            &'a self,
            _request: &'a str,
            _workspace_summaries: &'a HashMap<String, String>,
        ) -> Pin<Box<dyn Future<Output = Result<Vec<Subtask>, String>> + Send + 'a>> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            let out = self.plan_out.clone();
            Box::pin(async move { Ok(out) })
        }
    }

    struct MockWorker;
    impl WorkerRunner for MockWorker {
        fn run_worker<'a>(
            &'a self,
            workspace_id: &'a str,
            task: &'a str,
        ) -> Pin<Box<dyn Future<Output = Result<String, String>> + Send + 'a>> {
            let ws = workspace_id.to_string();
            let t = task.to_string();
            Box::pin(async move { Ok(format!("Summary from {} for '{}'", ws, t)) })
        }
    }

    #[tokio::test]
    async fn trivial_request_uses_rules_with_zero_llm_calls() {
        let planner = CountingPlanner {
            calls: AtomicUsize::new(0),
            plan_out: vec![],
        };
        let worker = MockWorker;
        let events = Arc::new(Mutex::new(Vec::new()));
        let ev_clone = Arc::clone(&events);

        let out = run_orchestrator(
            "summarize this page".into(),
            "personal".into(),
            None,
            &planner,
            &worker,
            move |ev| ev_clone.lock().unwrap().push(ev),
        )
        .await
        .unwrap();

        assert_eq!(planner.calls.load(Ordering::SeqCst), 0);
        assert!(out.contains("Neuro Engine"));
        assert!(matches!(
            events.lock().unwrap()[0],
            OrchestratorEvent::RouteToUi { .. }
        ));
    }

    #[tokio::test]
    async fn compare_across_study_and_work_plans_two_workspaces_and_merges() {
        let db = DbState::open_in_memory().unwrap();
        db.upsert_workspace_summary("research", "Researched sleep spindles.")
            .unwrap();
        db.upsert_workspace_summary("work", "Drafted sleep app spec.")
            .unwrap();

        let planner = CountingPlanner {
            calls: AtomicUsize::new(0),
            plan_out: vec![
                Subtask {
                    workspace_id: "research".into(),
                    task: "Recall sleep findings".into(),
                },
                Subtask {
                    workspace_id: "work".into(),
                    task: "Recall sleep app spec".into(),
                },
            ],
        };
        let worker = MockWorker;
        let events = Arc::new(Mutex::new(Vec::new()));
        let ev_clone = Arc::clone(&events);

        let merged = run_orchestrator(
            "compare what I've researched in Study and Work about sleep".into(),
            "personal".into(),
            Some(&db),
            &planner,
            &worker,
            move |ev| ev_clone.lock().unwrap().push(ev),
        )
        .await
        .unwrap();

        assert_eq!(planner.calls.load(Ordering::SeqCst), 1);
        assert!(merged.contains("### [research]"));
        assert!(merged.contains("### [work]"));
    }

    #[tokio::test]
    async fn orchestrator_has_no_code_path_to_agent_confirm() {
        // Gate confirmations live in AgentState.pending_confirms and are only resolved by
        // commands::agent::agent_confirm. Verify orchestrator cannot resolve a pending gate.
        let state = crate::core::agent_types::AgentState::default();
        let (tx, mut rx) = tokio::sync::oneshot::channel::<bool>();
        state
            .pending_confirms
            .lock()
            .unwrap()
            .insert("gate-test".into(), tx);

        let planner = CountingPlanner {
            calls: AtomicUsize::new(0),
            plan_out: vec![Subtask {
                workspace_id: "work".into(),
                task: "test".into(),
            }],
        };
        let _ = run_orchestrator(
            "compare work and personal".into(),
            "personal".into(),
            None,
            &planner,
            &MockWorker,
            |_| {},
        )
        .await;

        assert!(rx.try_recv().is_err());
        assert!(state.pending_confirms.lock().unwrap().contains_key("gate-test"));
    }
}

