use std::collections::HashSet;
use std::future::Future;
use std::pin::Pin;

use serde::Deserialize;

use crate::db::{ActionRecord, DbState, UserPreference};

pub const REFLECT_EVERY_N_TASKS: u64 = 3;

#[derive(Debug, Clone, Deserialize)]
pub struct PreferenceProposal {
    pub key: String,
    pub value: serde_json::Value,
    #[serde(default)]
    pub evidence: Vec<i64>,
    pub confidence: Option<f64>,
}

pub trait ReflectionModel: Send + Sync {
    fn propose<'a>(
        &'a self,
        prompt: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<String, String>> + Send + 'a>>;
}

pub struct LocalOllamaReflectionModel;

impl ReflectionModel for LocalOllamaReflectionModel {
    fn propose<'a>(
        &'a self,
        prompt: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<String, String>> + Send + 'a>> {
        Box::pin(async move {
            let client = reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(15))
                .build()
                .map_err(|e| e.to_string())?;
            let model = std::env::var("OLLAMA_SUMMARY_MODEL")
                .ok()
                .filter(|v| !v.trim().is_empty())
                .unwrap_or_else(|| "qwen2.5:3b".to_string());
            let res = client
                .post("http://localhost:11434/api/generate")
                .json(&serde_json::json!({
                    "model": model,
                    "prompt": prompt,
                    "stream": false,
                    "options": { "temperature": 0.1, "num_predict": 400 }
                }))
                .send()
                .await
                .map_err(|e| format!("Local reflection model unreachable: {}", e))?;
            let json: serde_json::Value = res.json().await.map_err(|e| e.to_string())?;
            Ok(json["response"].as_str().unwrap_or("[]").to_string())
        })
    }
}

pub fn parse_and_validate_proposals(
    raw: &str,
    valid_action_ids: &HashSet<i64>,
) -> Vec<PreferenceProposal> {
    let trimmed = raw.trim();
    let parsed = serde_json::from_str::<Vec<PreferenceProposal>>(trimmed).or_else(|_| {
        if let (Some(start), Some(end)) = (trimmed.find('['), trimmed.rfind(']')) {
            if start < end {
                return serde_json::from_str::<Vec<PreferenceProposal>>(&trimmed[start..=end]);
            }
        }
        Ok(Vec::new())
    });

    let Ok(list) = parsed else {
        return Vec::new();
    };

    list.into_iter()
        .filter_map(|mut p| {
            let key = p.key.trim().to_string();
            if key.is_empty() {
                return None;
            }
            p.evidence.retain(|id| valid_action_ids.contains(id));
            if p.evidence.is_empty() {
                // Reject any proposal without valid evidence
                return None;
            }
            p.key = key;
            Some(p)
        })
        .collect()
}

fn build_reflection_prompt(actions: &[ActionRecord]) -> String {
    let rows = actions
        .iter()
        .map(|a| {
            format!(
                "id={} ws={} tool={} decision={} outcome={} args={}",
                a.id, a.workspace_id, a.tool, a.user_decision, a.outcome, a.args_json
            )
        })
        .collect::<Vec<_>>()
        .join("\n");

    format!(
        "Analyze these recent user/agent action logs and propose general user preferences.\n\
Only propose a preference if there is clear repeated evidence in the logs.\n\
Respond ONLY with a JSON array like:\n\
[{{\"key\":\"prefers_primary_sources\",\"value\":true,\"evidence\":[1,2],\"confidence\":0.85}}]\n\n\
Action logs:\n{}",
        rows
    )
}

pub async fn run_reflection(
    db: &DbState,
    model: &dyn ReflectionModel,
) -> Result<Vec<UserPreference>, String> {
    let actions = db.recent_reflectable_actions(40)?;
    if actions.is_empty() {
        return db.list_user_preferences();
    }

    let valid_ids: HashSet<i64> = actions.iter().map(|a| a.id).collect();
    let prompt = build_reflection_prompt(&actions);
    let raw = model.propose(&prompt).await?;
    let proposals = parse_and_validate_proposals(&raw, &valid_ids);

    for p in proposals {
        let val_str = match &p.value {
            serde_json::Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        let conf = p.confidence.unwrap_or(0.8).clamp(0.0, 1.0);
        let _ = db.upsert_learned_preference(&p.key, &val_str, &p.evidence, conf);
    }

    db.list_user_preferences()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::prompts::build_system_prompt_with_context;

    struct MockReflectionModel {
        output: String,
    }
    impl ReflectionModel for MockReflectionModel {
        fn propose<'a>(
            &'a self,
            _prompt: &'a str,
        ) -> Pin<Box<dyn Future<Output = Result<String, String>> + Send + 'a>> {
            let out = self.output.clone();
            Box::pin(async move { Ok(out) })
        }
    }

    #[tokio::test]
    async fn repeated_denials_propose_preference_with_evidence_and_toggle_updates_prompt() {
        let db = DbState::open_in_memory().unwrap();
        db.log_action("s1", "work", "click", r#"{"id":1}"#, "denied", "denied")
            .unwrap();
        db.log_action("s2", "work", "click", r#"{"id":2}"#, "denied", "denied")
            .unwrap();
        let actions = db.recent_reflectable_actions(10).unwrap();
        let ids: Vec<i64> = actions.iter().map(|a| a.id).collect();

        let model = MockReflectionModel {
            output: serde_json::json!([{
                "key": "avoid_auto_purchase_clicks",
                "value": true,
                "evidence": ids,
                "confidence": 0.9
            }])
            .to_string(),
        };

        let prefs = run_reflection(&db, &model).await.unwrap();
        assert_eq!(prefs.len(), 1);
        assert_eq!(prefs[0].key, "avoid_auto_purchase_clicks");
        assert!(!prefs[0].evidence_ids.is_empty());

        let prompt_enabled =
            build_system_prompt_with_context("", None, &db.get_user_preferences().unwrap());
        assert!(prompt_enabled.contains("avoid_auto_purchase_clicks: true"));

        // Disabling removes it from the next prompt
        db.toggle_user_preference(prefs[0].id, false).unwrap();
        let prompt_disabled =
            build_system_prompt_with_context("", None, &db.get_user_preferences().unwrap());
        assert!(!prompt_disabled.contains("avoid_auto_purchase_clicks"));
    }

    #[tokio::test]
    async fn rejects_proposals_without_evidence_and_respects_user_edits() {
        let db = DbState::open_in_memory().unwrap();
        db.log_action("s1", "research", "recall", r#"{"query":"x"}"#, "executed", "none")
            .unwrap();
        let id = db.recent_reflectable_actions(10).unwrap()[0].id;

        db.set_user_preference("prefers_primary_sources", "false")
            .unwrap();

        let model = MockReflectionModel {
            output: serde_json::json!([
                { "key": "no_evidence_pref", "value": true, "evidence": [] },
                { "key": "prefers_primary_sources", "value": true, "evidence": [id] }
            ])
            .to_string(),
        };

        let prefs = run_reflection(&db, &model).await.unwrap();
        assert_eq!(prefs.len(), 1);
        // User edit overrides model
        assert_eq!(prefs[0].key, "prefers_primary_sources");
        assert_eq!(prefs[0].value, "false");
    }

    #[tokio::test]
    async fn deleting_memory_removes_dependent_evidence() {
        let db = DbState::open_in_memory().unwrap();
        db.log_action("s1", "work", "click", r#"{"id":1}"#, "denied", "denied")
            .unwrap();
        let id = db.recent_reflectable_actions(10).unwrap()[0].id;

        let model = MockReflectionModel {
            output: serde_json::json!([{
                "key": "cautious_clicking",
                "value": true,
                "evidence": [id]
            }])
            .to_string(),
        };
        run_reflection(&db, &model).await.unwrap();
        assert_eq!(db.list_user_preferences().unwrap().len(), 1);

        db.prune_action_and_dependent_evidence(id).unwrap();
        assert!(db.list_user_preferences().unwrap().is_empty());
    }
}

