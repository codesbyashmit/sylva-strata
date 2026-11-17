pub mod agent_runtime;
pub mod agent_types;
pub mod gate;
pub mod orchestrator;
pub mod prompts;
pub mod reflection;

use serde::Serialize;

#[derive(Clone, Serialize)]
pub struct UrlPayload {
    #[serde(rename = "tabId")]
    pub tab_id: String,
    pub url: String,
}

pub fn normalize_url(url: &str) -> String {
    if !url.starts_with("http://") && !url.starts_with("https://") {
        format!("https://{}", url)
    } else {
        url.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_url_adds_https_when_missing() {
        assert_eq!(normalize_url("example.com"), "https://example.com");
        assert_eq!(normalize_url("http://localhost:5173"), "http://localhost:5173");
        assert_eq!(normalize_url("https://github.com"), "https://github.com");
    }

    #[test]
    fn payloads_serialize_tab_id_as_camel_case() {
        let url_json = serde_json::to_value(UrlPayload {
            tab_id: "tab-1".to_string(),
            url: "https://example.com".to_string(),
        })
        .unwrap();
        assert_eq!(url_json["tabId"], "tab-1");
        assert!(url_json.get("tab_id").is_none());
    }
}
