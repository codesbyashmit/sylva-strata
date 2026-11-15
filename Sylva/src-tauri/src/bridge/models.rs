use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use serde::Deserialize;
use tauri::ipc::Channel;

use crate::core::agent_types::Tool;
use crate::core::gate::is_url_excluded;

const OLLAMA_GENERATE_URL: &str = "http://localhost:11434/api/generate";
const DEFAULT_OLLAMA_SUMMARY_MODEL: &str = "qwen2.5:3b";
const DEFAULT_OLLAMA_AGENT_MODEL: &str = "qwen2.5:7b-instruct";
const DEFAULT_GEMINI_MODEL: &str = "gemini-3.6-flash";
const DEFAULT_GEMINI_BASE_URL: &str = "https://generativelanguage.googleapis.com";
const DEFAULT_OLLAMA_BASE_URL: &str = "http://localhost:11434";

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct ModelPlan {
    #[serde(default)]
    pub thought: String,
    pub tool: Tool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlanOutcome {
    pub plan: ModelPlan,
    pub notice: Option<String>,
}

pub trait ModelClient: Send + Sync {
    fn plan<'a>(
        &'a self,
        system_prompt: &'a str,
        user_prompt: &'a str,
        current_url: &'a str,
        screenshot_b64: Option<&'a str>,
    ) -> Pin<Box<dyn Future<Output = Result<PlanOutcome, String>> + Send + 'a>>;
}

#[derive(Debug)]
enum GatewayError {
    Retryable(String),
    AuthOrClient(String),
    MalformedToolCall(String),
}

impl GatewayError {
    fn into_message(self) -> String {
        match self {
            GatewayError::Retryable(m)
            | GatewayError::AuthOrClient(m)
            | GatewayError::MalformedToolCall(m) => m,
        }
    }
}

pub struct GatewayModelClient {
    client: reqwest::Client,
    gemini_api_key: Option<String>,
    gemini_model: String,
    gemini_base_url: String,
    ollama_agent_model: String,
    ollama_base_url: String,
    local_only: Arc<AtomicBool>,
}

impl GatewayModelClient {
    pub fn from_env(local_only: Arc<AtomicBool>) -> Self {
        let gemini_api_key = std::env::var("GEMINI_API_KEY")
            .ok()
            .filter(|v| !v.trim().is_empty());
        let gemini_model = std::env::var("GEMINI_MODEL")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_GEMINI_MODEL.to_string());
        let ollama_agent_model = std::env::var("OLLAMA_AGENT_MODEL")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_OLLAMA_AGENT_MODEL.to_string());
        let gemini_base_url = std::env::var("GEMINI_BASE_URL")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_GEMINI_BASE_URL.to_string());
        let ollama_base_url = std::env::var("OLLAMA_BASE_URL")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_OLLAMA_BASE_URL.to_string());

        Self {
            client: reqwest::Client::new(),
            gemini_api_key,
            gemini_model,
            gemini_base_url,
            ollama_agent_model,
            ollama_base_url,
            local_only,
        }
    }

    #[cfg(test)]
    pub fn for_test(
        gemini_api_key: Option<String>,
        gemini_base_url: String,
        ollama_base_url: String,
        local_only: Arc<AtomicBool>,
    ) -> Self {
        Self {
            client: reqwest::Client::new(),
            gemini_api_key,
            gemini_model: DEFAULT_GEMINI_MODEL.to_string(),
            gemini_base_url,
            ollama_agent_model: DEFAULT_OLLAMA_AGENT_MODEL.to_string(),
            ollama_base_url,
            local_only,
        }
    }

    fn gemini_function_declarations() -> serde_json::Value {
        let decls: Vec<serde_json::Value> = Tool::specs()
            .into_iter()
            .map(|s| {
                serde_json::json!({
                    "name": s.name,
                    "description": s.description,
                    "parameters": s.parameters
                })
            })
            .collect();
        serde_json::json!([{ "functionDeclarations": decls }])
    }

    fn ollama_tools() -> serde_json::Value {
        let tools: Vec<serde_json::Value> = Tool::specs()
            .into_iter()
            .map(|s| {
                serde_json::json!({
                    "type": "function",
                    "function": {
                        "name": s.name,
                        "description": s.description,
                        "parameters": s.parameters
                    }
                })
            })
            .collect();
        serde_json::Value::Array(tools)
    }

    fn parse_tool_from_name_args(
        name: &str,
        args: &serde_json::Value,
    ) -> Result<Tool, GatewayError> {
        let mut obj = match args {
            serde_json::Value::Object(m) => m.clone(),
            serde_json::Value::String(s) => serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(s)
                .map_err(|e| GatewayError::MalformedToolCall(format!("Invalid tool arguments JSON string: {}", e)))?,
            serde_json::Value::Null => serde_json::Map::new(),
            other => {
                return Err(GatewayError::MalformedToolCall(format!(
                    "Unexpected tool arguments type: {}",
                    other
                )))
            }
        };
        obj.insert(
            "name".to_string(),
            serde_json::Value::String(name.to_string()),
        );
        serde_json::from_value::<Tool>(serde_json::Value::Object(obj)).map_err(|e| {
            GatewayError::MalformedToolCall(format!("Unknown or malformed tool '{}': {}", name, e))
        })
    }

    async fn call_gemini_once(
        &self,
        api_key: &str,
        system_prompt: &str,
        user_prompt: &str,
        screenshot_b64: Option<&str>,
    ) -> Result<ModelPlan, GatewayError> {
        let mut parts = vec![serde_json::json!({ "text": user_prompt })];
        if let Some(b64) = screenshot_b64 {
            if !b64.is_empty() {
                parts.push(serde_json::json!({
                    "inlineData": {
                        "mimeType": "image/jpeg",
                        "data": b64
                    }
                }));
            }
        }

        let url = format!(
            "{}/v1beta/models/{}:generateContent?key={}",
            self.gemini_base_url.trim_end_matches('/'),
            self.gemini_model,
            api_key
        );

        let res = self
            .client
            .post(&url)
            .json(&serde_json::json!({
                "systemInstruction": { "parts": [{ "text": system_prompt }] },
                "contents": [{ "role": "user", "parts": parts }],
                "tools": Self::gemini_function_declarations(),
                "toolConfig": { "functionCallingConfig": { "mode": "ANY" } },
                "generationConfig": { "temperature": 0.1 }
            }))
            .send()
            .await
            .map_err(|e| GatewayError::Retryable(format!("Gemini network error: {}", e)))?;

        let status = res.status().as_u16();
        let body: serde_json::Value = res
            .json()
            .await
            .map_err(|e| GatewayError::Retryable(format!("Gemini response read error: {}", e)))?;

        if status == 429 || status >= 500 {
            let msg = body["error"]["message"]
                .as_str()
                .unwrap_or("Transient Gemini error");
            return Err(GatewayError::Retryable(format!(
                "Gemini HTTP {}: {}",
                status, msg
            )));
        }
        if status >= 400 {
            let msg = body["error"]["message"]
                .as_str()
                .unwrap_or("Gemini client/auth error");
            return Err(GatewayError::AuthOrClient(format!(
                "Gemini HTTP {}: {}",
                status, msg
            )));
        }

        let resp_parts = body["candidates"][0]["content"]["parts"]
            .as_array()
            .ok_or_else(|| {
                GatewayError::MalformedToolCall("Gemini response missing content.parts".into())
            })?;

        let mut thought = String::new();
        for part in resp_parts {
            if let Some(t) = part["text"].as_str() {
                if !thought.is_empty() {
                    thought.push(' ');
                }
                thought.push_str(t.trim());
            }
            if let Some(fc) = part.get("functionCall") {
                let name = fc["name"].as_str().ok_or_else(|| {
                    GatewayError::MalformedToolCall("functionCall missing name".into())
                })?;
                let args = &fc["args"];
                let tool = Self::parse_tool_from_name_args(name, args)?;
                if thought.is_empty() {
                    thought = format!("Call {}", name);
                }
                return Ok(ModelPlan { thought, tool });
            }
        }

        Err(GatewayError::MalformedToolCall(format!(
            "Gemini replied in plain text without a tool call: {}",
            thought
        )))
    }

    async fn call_gemini_with_retries(
        &self,
        api_key: &str,
        system_prompt: &str,
        user_prompt: &str,
        screenshot_b64: Option<&str>,
    ) -> Result<ModelPlan, GatewayError> {
        let mut prompt = user_prompt.to_string();
        let mut corrective_used = false;
        let mut transient_retried = false;

        loop {
            match self
                .call_gemini_once(api_key, system_prompt, &prompt, screenshot_b64)
                .await
            {
                Ok(plan) => return Ok(plan),
                Err(GatewayError::Retryable(msg)) if !transient_retried => {
                    transient_retried = true;
                    println!("SYLVA: Transient Gemini error ({}), retrying once...", msg);
                }
                Err(GatewayError::MalformedToolCall(msg)) if !corrective_used => {
                    corrective_used = true;
                    println!("SYLVA: Gemini plain-text/malformed tool call, retrying once...");
                    prompt.push_str(&format!(
                        "\n\nCORRECTION: {}. You MUST invoke one of the declared tools.",
                        msg
                    ));
                }
                Err(e) => return Err(e),
            }
        }
    }

    async fn call_ollama_once(
        &self,
        system_prompt: &str,
        user_prompt: &str,
    ) -> Result<ModelPlan, GatewayError> {
        let url = format!("{}/api/chat", self.ollama_base_url.trim_end_matches('/'));
        let res = self
            .client
            .post(&url)
            .json(&serde_json::json!({
                "model": self.ollama_agent_model,
                "stream": false,
                "messages": [
                    { "role": "system", "content": system_prompt },
                    { "role": "user", "content": user_prompt }
                ],
                "tools": Self::ollama_tools(),
                "options": { "temperature": 0.1 }
            }))
            .send()
            .await
            .map_err(|e| GatewayError::Retryable(format!("Ollama network error: {}", e)))?;

        let status = res.status().as_u16();
        let body: serde_json::Value = res
            .json()
            .await
            .map_err(|e| GatewayError::Retryable(format!("Ollama response read error: {}", e)))?;

        if status >= 400 {
            return Err(GatewayError::Retryable(format!(
                "Ollama HTTP {}: {}",
                status, body
            )));
        }

        let message = &body["message"];
        let thought = message["content"].as_str().unwrap_or("").trim().to_string();

        if let Some(calls) = message["tool_calls"].as_array() {
            if let Some(first) = calls.first() {
                let func = &first["function"];
                let name = func["name"].as_str().ok_or_else(|| {
                    GatewayError::MalformedToolCall("Ollama tool_call missing function.name".into())
                })?;
                let args = &func["arguments"];
                let tool = Self::parse_tool_from_name_args(name, args)?;
                let final_thought = if thought.is_empty() {
                    format!("Call {}", name)
                } else {
                    thought
                };
                return Ok(ModelPlan {
                    thought: final_thought,
                    tool,
                });
            }
        }

        Err(GatewayError::MalformedToolCall(format!(
            "Ollama replied in plain text without a tool call: {}",
            thought
        )))
    }

    async fn call_ollama_with_corrective_retry(
        &self,
        system_prompt: &str,
        user_prompt: &str,
    ) -> Result<ModelPlan, String> {
        match self.call_ollama_once(system_prompt, user_prompt).await {
            Ok(plan) => Ok(plan),
            Err(GatewayError::MalformedToolCall(msg)) => {
                let corrective = format!(
                    "{}\n\nCORRECTION: {}. You MUST invoke one of the declared tools.",
                    user_prompt, msg
                );
                self.call_ollama_once(system_prompt, &corrective)
                    .await
                    .map_err(GatewayError::into_message)
            }
            Err(e) => Err(e.into_message()),
        }
    }
}

impl ModelClient for GatewayModelClient {
    fn plan<'a>(
        &'a self,
        system_prompt: &'a str,
        user_prompt: &'a str,
        current_url: &'a str,
        screenshot_b64: Option<&'a str>,
    ) -> Pin<Box<dyn Future<Output = Result<PlanOutcome, String>> + Send + 'a>> {
        Box::pin(async move {
            if self.local_only.load(Ordering::Relaxed) {
                println!(
                    "SYLVA: Local-only mode enabled; routing directly to Ollama ({})",
                    self.ollama_agent_model
                );
                let plan = self
                    .call_ollama_with_corrective_retry(system_prompt, user_prompt)
                    .await?;
                return Ok(PlanOutcome { plan, notice: None });
            }

            if is_url_excluded(current_url) {
                println!(
                    "SYLVA: URL '{}' is on exclusion list; refusing hosted call, using Ollama",
                    current_url
                );
                let plan = self
                    .call_ollama_with_corrective_retry(system_prompt, user_prompt)
                    .await?;
                return Ok(PlanOutcome {
                    plan,
                    notice: Some("Using local model".to_string()),
                });
            }

            let Some(api_key) = self.gemini_api_key.as_deref() else {
                println!("SYLVA: GEMINI_API_KEY not set; using Ollama ({})", self.ollama_agent_model);
                let plan = self
                    .call_ollama_with_corrective_retry(system_prompt, user_prompt)
                    .await?;
                return Ok(PlanOutcome {
                    plan,
                    notice: Some("Using local model".to_string()),
                });
            };

            match self
                .call_gemini_with_retries(api_key, system_prompt, user_prompt, screenshot_b64)
                .await
            {
                Ok(plan) => Ok(PlanOutcome { plan, notice: None }),
                Err(GatewayError::Retryable(reason)) => {
                    println!(
                        "SYLVA: Hosted model failed ({}), failing over to Ollama ({})",
                        reason, self.ollama_agent_model
                    );
                    let plan = self
                        .call_ollama_with_corrective_retry(system_prompt, user_prompt)
                        .await?;
                    Ok(PlanOutcome {
                        plan,
                        notice: Some("Using local model".to_string()),
                    })
                }
                Err(e) => Err(e.into_message()),
            }
        })
    }
}

pub enum StreamLineAction {
    Done,
    Token(String),
    Ignore,
}

pub fn parse_ollama_stream_line(line: &str) -> Result<StreamLineAction, String> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return Ok(StreamLineAction::Ignore);
    }
    let json: serde_json::Value =
        serde_json::from_str(trimmed).map_err(|e| format!("{} | Line: {}", e, trimmed))?;
    if json["done"].as_bool().unwrap_or(false) {
        return Ok(StreamLineAction::Done);
    }
    if let Some(token) = json["response"].as_str() {
        return Ok(StreamLineAction::Token(token.to_string()));
    }
    Ok(StreamLineAction::Ignore)
}

pub async fn stream_ollama_generate(
    prompt: &str,
    temperature: f64,
    num_predict: Option<u32>,
    on_token: &Channel<String>,
    connect_err_prefix: &str,
    verbose_logs: bool,
) -> Result<(), String> {
    let client = reqwest::Client::new();

    let mut options = serde_json::json!({
        "num_ctx": 4096,
        "temperature": temperature
    });
    if let Some(np) = num_predict {
        options["num_predict"] = serde_json::json!(np);
    }

    let mut res = client
        .post(OLLAMA_GENERATE_URL)
        .json(&serde_json::json!({
            "model": DEFAULT_OLLAMA_SUMMARY_MODEL,
            "prompt": prompt,
            "stream": true,
            "options": options
        }))
        .send()
        .await
        .map_err(|e| {
            if verbose_logs {
                println!("SYLVA: Cannot reach Ollama — is it running? {}", e);
            }
            format!("{}: {}", connect_err_prefix, e)
        })?;

    let mut buffer = String::new();
    let mut first_token = false;

    while let Some(chunk) = res.chunk().await.map_err(|e| e.to_string())? {
        if verbose_logs && !first_token {
            println!("SYLVA: First token streaming to UI...");
            first_token = true;
        }

        if let Ok(text) = String::from_utf8(chunk.to_vec()) {
            buffer.push_str(&text);

            while let Some(newline_idx) = buffer.find('\n') {
                let line = buffer[..newline_idx].trim().to_string();
                buffer.drain(..=newline_idx);

                if line.is_empty() {
                    continue;
                }

                match parse_ollama_stream_line(&line) {
                    Ok(StreamLineAction::Done) => {
                        if verbose_logs {
                            println!("SYLVA: Stream complete.");
                        }
                        break;
                    }
                    Ok(StreamLineAction::Token(token)) => {
                        let _ = on_token.send(token);
                    }
                    Ok(StreamLineAction::Ignore) => {}
                    Err(e) => {
                        if verbose_logs {
                            println!("SYLVA JSON parse error: {}", e);
                        }
                    }
                }
            }
        }
    }

    Ok(())
}

pub async fn warmup_ollama() {
    println!("SYLVA: Warming up Qwen 2.5 in background...");
    let client = reqwest::Client::new();
    match client
        .post(OLLAMA_GENERATE_URL)
        .json(&serde_json::json!({
            "model": DEFAULT_OLLAMA_SUMMARY_MODEL,
            "prompt": "hi",
            "stream": false,
            "options": {
                "num_predict": 1
            }
        }))
        .send()
        .await
    {
        Ok(_) => println!("SYLVA: Model warm. Neuro Engine ready."),
        Err(e) => println!("SYLVA: Warmup failed (Ollama not running?): {}", e),
    }
}

pub async fn summarize_workspace_task(
    previous_summary: Option<&str>,
    goal: &str,
    outcome: &str,
) -> String {
    let prev = previous_summary.unwrap_or("None");
    let prompt = format!(
        "Update this rolling workspace memory summary in 2-3 concise sentences.\n\
Previous summary: {}\n\
Latest task: {}\n\
Outcome: {}\n\
Updated summary:",
        prev, goal, outcome
    );

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(8))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new());

    if let Ok(res) = client
        .post(OLLAMA_GENERATE_URL)
        .json(&serde_json::json!({
            "model": DEFAULT_OLLAMA_SUMMARY_MODEL,
            "prompt": prompt,
            "stream": false,
            "options": { "num_predict": 180, "temperature": 0.2 }
        }))
        .send()
        .await
    {
        if let Ok(json) = res.json::<serde_json::Value>().await {
            if let Some(text) = json["response"].as_str() {
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    return trimmed.chars().take(1200).collect();
                }
            }
        }
    }

    let fallback = format!("Last task: {} -> {}", goal, outcome);
    fallback.chars().take(1200).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn spawn_mock_server(
        responses: Vec<(u16, String)>,
    ) -> (String, Arc<AtomicUsize>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let count = Arc::new(AtomicUsize::new(0));
        let count_clone = Arc::clone(&count);
        let responses = Arc::new(responses);

        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let idx = count_clone.fetch_add(1, Ordering::SeqCst);
                let resp_list = Arc::clone(&responses);
                tokio::spawn(async move {
                    let mut buf = [0u8; 8192];
                    let _ = socket.read(&mut buf).await;
                    let (status, body) = resp_list
                        .get(idx)
                        .or_else(|| resp_list.last())
                        .cloned()
                        .unwrap_or((500, "{}".to_string()));
                    let http_resp = format!(
                        "HTTP/1.1 {} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        status,
                        body.len(),
                        body
                    );
                    let _ = socket.write_all(http_resp.as_bytes()).await;
                    let _ = socket.shutdown().await;
                });
            }
        });

        (format!("http://{}", addr), count)
    }

    fn ollama_done_body() -> String {
        serde_json::json!({
            "message": {
                "role": "assistant",
                "content": "Finishing via Ollama",
                "tool_calls": [{
                    "function": {
                        "name": "done",
                        "arguments": { "summary": "Completed on Ollama" }
                    }
                }]
            }
        })
        .to_string()
    }

    #[test]
    fn parses_token_done_and_invalid_lines() {
        match parse_ollama_stream_line(r#"{"response":"hello","done":false}"#).unwrap() {
            StreamLineAction::Token(t) => assert_eq!(t, "hello"),
            _ => panic!("expected token"),
        }
        assert!(matches!(
            parse_ollama_stream_line(r#"{"done":true}"#).unwrap(),
            StreamLineAction::Done
        ));
        assert!(matches!(
            parse_ollama_stream_line("   ").unwrap(),
            StreamLineAction::Ignore
        ));
        assert!(parse_ollama_stream_line("{bad json").is_err());
    }

    #[tokio::test]
    async fn failover_on_5xx_routes_to_ollama_with_notice() {
        let (gemini_url, gemini_hits) = spawn_mock_server(vec![
            (500, r#"{"error":{"message":"internal"}}"#.into()),
            (502, r#"{"error":{"message":"bad gateway"}}"#.into()),
        ])
        .await;
        let (ollama_url, ollama_hits) = spawn_mock_server(vec![(200, ollama_done_body())]).await;

        let gw = GatewayModelClient::for_test(
            Some("test-key".into()),
            gemini_url,
            ollama_url,
            Arc::new(AtomicBool::new(false)),
        );
        let outcome = gw
            .plan("sys", "usr", "https://example.com", None)
            .await
            .unwrap();
        assert_eq!(gemini_hits.load(Ordering::SeqCst), 2);
        assert_eq!(ollama_hits.load(Ordering::SeqCst), 1);
        assert_eq!(outcome.notice.as_deref(), Some("Using local model"));
        assert_eq!(
            outcome.plan.tool,
            Tool::Done {
                summary: "Completed on Ollama".into()
            }
        );
    }

    #[tokio::test]
    async fn failover_on_429_retries_once_then_uses_ollama() {
        let (gemini_url, gemini_hits) = spawn_mock_server(vec![
            (429, r#"{"error":{"message":"rate limit"}}"#.into()),
            (429, r#"{"error":{"message":"rate limit"}}"#.into()),
        ])
        .await;
        let (ollama_url, ollama_hits) = spawn_mock_server(vec![(200, ollama_done_body())]).await;

        let gw = GatewayModelClient::for_test(
            Some("test-key".into()),
            gemini_url,
            ollama_url,
            Arc::new(AtomicBool::new(false)),
        );
        let outcome = gw
            .plan("sys", "usr", "https://example.com", None)
            .await
            .unwrap();
        assert_eq!(gemini_hits.load(Ordering::SeqCst), 2);
        assert_eq!(ollama_hits.load(Ordering::SeqCst), 1);
        assert_eq!(outcome.notice.as_deref(), Some("Using local model"));
    }

    #[tokio::test]
    async fn auth_401_does_not_fail_over_to_ollama() {
        let (gemini_url, gemini_hits) = spawn_mock_server(vec![(
            401,
            r#"{"error":{"message":"API key invalid"}}"#.into(),
        )])
        .await;
        let (ollama_url, ollama_hits) = spawn_mock_server(vec![(200, ollama_done_body())]).await;

        let gw = GatewayModelClient::for_test(
            Some("bad-key".into()),
            gemini_url,
            ollama_url,
            Arc::new(AtomicBool::new(false)),
        );
        let err = gw
            .plan("sys", "usr", "https://example.com", None)
            .await
            .unwrap_err();
        assert!(err.contains("401"));
        assert_eq!(gemini_hits.load(Ordering::SeqCst), 1);
        assert_eq!(ollama_hits.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn malformed_plain_text_retries_once_and_fails_cleanly_if_repeated() {
        let plain_text = serde_json::json!({
            "candidates": [{ "content": { "parts": [{ "text": "I will just talk" }] } }]
        })
        .to_string();
        let valid_tool = serde_json::json!({
            "candidates": [{
                "content": {
                    "parts": [{
                        "functionCall": { "name": "scroll", "args": { "direction": "down" } }
                    }]
                }
            }]
        })
        .to_string();

        // Case 1: plain text then valid tool call on corrective retry
        let (gemini_url, gemini_hits) =
            spawn_mock_server(vec![(200, plain_text.clone()), (200, valid_tool)]).await;
        let (ollama_url, ollama_hits) = spawn_mock_server(vec![]).await;
        let gw = GatewayModelClient::for_test(
            Some("test-key".into()),
            gemini_url,
            ollama_url,
            Arc::new(AtomicBool::new(false)),
        );
        let outcome = gw
            .plan("sys", "usr", "https://example.com", None)
            .await
            .unwrap();
        assert_eq!(gemini_hits.load(Ordering::SeqCst), 2);
        assert_eq!(ollama_hits.load(Ordering::SeqCst), 0);
        assert_eq!(
            outcome.plan.tool,
            Tool::Scroll {
                direction: "down".into()
            }
        );

        // Case 2: plain text twice -> fails cleanly without failover
        let (gemini_url2, gemini_hits2) =
            spawn_mock_server(vec![(200, plain_text.clone()), (200, plain_text)]).await;
        let (ollama_url2, ollama_hits2) = spawn_mock_server(vec![(200, ollama_done_body())]).await;
        let gw2 = GatewayModelClient::for_test(
            Some("test-key".into()),
            gemini_url2,
            ollama_url2,
            Arc::new(AtomicBool::new(false)),
        );
        let err = gw2
            .plan("sys", "usr", "https://example.com", None)
            .await
            .unwrap_err();
        assert!(err.contains("plain text"));
        assert_eq!(gemini_hits2.load(Ordering::SeqCst), 2);
        assert_eq!(ollama_hits2.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn local_only_mode_makes_zero_hosted_requests() {
        let (gemini_url, gemini_hits) = spawn_mock_server(vec![(200, "{}".into())]).await;
        let (ollama_url, ollama_hits) = spawn_mock_server(vec![(200, ollama_done_body())]).await;

        let gw = GatewayModelClient::for_test(
            Some("test-key".into()),
            gemini_url,
            ollama_url,
            Arc::new(AtomicBool::new(true)),
        );
        let outcome = gw
            .plan("sys", "usr", "https://example.com", None)
            .await
            .unwrap();
        assert_eq!(gemini_hits.load(Ordering::SeqCst), 0);
        assert_eq!(ollama_hits.load(Ordering::SeqCst), 1);
        assert_eq!(outcome.notice, None);
    }
}
