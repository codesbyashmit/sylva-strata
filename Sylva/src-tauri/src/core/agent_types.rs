use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "name", rename_all = "snake_case")]
pub enum Tool {
    Navigate { url: String },
    Click { id: u32 },
    Type { id: u32, text: String },
    Scroll { direction: String },
    ReadPage,
    Recall { query: String },
    Done { summary: String },
    AskUser { question: String },
}

pub struct ToolSpec {
    pub name: &'static str,
    pub description: &'static str,
    pub parameters: serde_json::Value,
}

impl Tool {
    pub fn specs() -> Vec<ToolSpec> {
        vec![
            ToolSpec {
                name: "navigate",
                description: "Navigate the active tab to an http(s) URL.",
                parameters: serde_json::json!({
                    "type": "object",
                    "properties": {
                        "url": { "type": "string", "description": "Destination http(s) URL" }
                    },
                    "required": ["url"]
                }),
            },
            ToolSpec {
                name: "click",
                description: "Click an interactive element by its numeric ID.",
                parameters: serde_json::json!({
                    "type": "object",
                    "properties": {
                        "id": { "type": "integer", "description": "Element ID from the page list" }
                    },
                    "required": ["id"]
                }),
            },
            ToolSpec {
                name: "type",
                description: "Type text into an input element by its numeric ID.",
                parameters: serde_json::json!({
                    "type": "object",
                    "properties": {
                        "id": { "type": "integer", "description": "Input element ID" },
                        "text": { "type": "string", "description": "Text to enter" }
                    },
                    "required": ["id", "text"]
                }),
            },
            ToolSpec {
                name: "scroll",
                description: "Scroll the page up or down.",
                parameters: serde_json::json!({
                    "type": "object",
                    "properties": {
                        "direction": { "type": "string", "enum": ["up", "down"] }
                    },
                    "required": ["direction"]
                }),
            },
            ToolSpec {
                name: "read_page",
                description: "Re-read the current page elements and state.",
                parameters: serde_json::json!({
                    "type": "object",
                    "properties": {}
                }),
            },
            ToolSpec {
                name: "recall",
                description: "Search previously visited pages in workspace memory by keyword.",
                parameters: serde_json::json!({
                    "type": "object",
                    "properties": {
                        "query": { "type": "string", "description": "Keyword search query" }
                    },
                    "required": ["query"]
                }),
            },
            ToolSpec {
                name: "ask_user",
                description: "Ask the user a clarifying question or request guidance.",
                parameters: serde_json::json!({
                    "type": "object",
                    "properties": {
                        "question": { "type": "string", "description": "Question for the user" }
                    },
                    "required": ["question"]
                }),
            },
            ToolSpec {
                name: "done",
                description: "Finish the task and return a concise summary.",
                parameters: serde_json::json!({
                    "type": "object",
                    "properties": {
                        "summary": { "type": "string", "description": "Final answer or summary" }
                    },
                    "required": ["summary"]
                }),
            },
        ]
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AgentEvent {
    Step { n: u32, thought: String, tool: Tool },
    Observation { summary: String },
    GateRequest { id: String, tool: Tool, reason: String },
    Notice { msg: String },
    Error { msg: String },
    Done { summary: String },
    Cancelled,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AgentStatus {
    Running,
    WaitingConfirm,
    Done,
    Cancelled,
    Error,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct AgentSession {
    pub id: String,
    pub workspace_id: String,
    pub goal: String,
    pub status: AgentStatus,
    pub cancel: CancellationToken,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PageElement {
    pub id: u32,
    pub tag: String,
    pub text: String,
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone)]
pub struct PageObservation {
    pub url: String,
    pub elements: Vec<PageElement>,
    pub screenshot_b64: Option<String>,
    pub text_summary: String,
    pub summary: String,
}

#[derive(Debug, Clone)]
pub struct WorkspaceContext {
    pub workspace_id: String,
    pub tab_ids: Vec<String>,
    pub memory_partition: String,
    pub tool_allowlist: Vec<String>,
    pub system_prompt_extra: String,
}

impl WorkspaceContext {
    pub fn new(workspace_id: String, tab_ids: Vec<String>) -> Self {
        let system_prompt_extra = match workspace_id.as_str() {
            "work" => "Workspace focus: Work — prioritize accuracy, concise professional outputs, and careful verification.".to_string(),
            "research" => "Workspace focus: Research — prioritize primary sources, citations, and thorough comparisons.".to_string(),
            _ => "Workspace focus: Personal — prioritize helpfulness and clear summaries.".to_string(),
        };
        let tool_allowlist = Tool::specs()
            .into_iter()
            .map(|s| s.name.to_string())
            .collect();
        Self {
            memory_partition: workspace_id.clone(),
            workspace_id,
            tab_ids,
            tool_allowlist,
            system_prompt_extra,
        }
    }

    pub fn owns_tab(&self, tab_id: &str) -> bool {
        self.tab_ids.iter().any(|id| id == tab_id)
    }

    pub fn allows_tool(&self, tool: &Tool) -> bool {
        let name = serde_json::to_value(tool)
            .ok()
            .and_then(|v| v["name"].as_str().map(|s| s.to_string()))
            .unwrap_or_default();
        self.tool_allowlist.iter().any(|allowed| allowed == &name)
    }
}

pub struct AgentState {
    pub sessions: Mutex<HashMap<String, AgentSession>>,
    pub workspace_sessions: Mutex<HashMap<String, String>>,
    pub pending_confirms: Mutex<HashMap<String, oneshot::Sender<bool>>>,
    pub domain_locks: Mutex<HashMap<String, std::sync::Arc<tokio::sync::Mutex<()>>>>,
    pub cdp_registry: std::sync::Arc<crate::bridge::cdp::CdpRegistry>,
    pub local_only: AtomicBool,
}

impl Default for AgentState {
    fn default() -> Self {
        let local_only = std::env::var("SYLVA_LOCAL_ONLY")
            .ok()
            .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
            .unwrap_or(false);
        Self {
            sessions: Mutex::new(HashMap::new()),
            workspace_sessions: Mutex::new(HashMap::new()),
            pending_confirms: Mutex::new(HashMap::new()),
            domain_locks: Mutex::new(HashMap::new()),
            cdp_registry: std::sync::Arc::new(crate::bridge::cdp::CdpRegistry::default()),
            local_only: AtomicBool::new(local_only),
        }
    }
}
