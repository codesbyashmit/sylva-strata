use url::{Host, Url};

use crate::core::agent_types::{PageElement, Tool};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GateDecision {
    Allow,
    NeedsConfirm(String),
    Deny(String),
}

#[derive(Debug, Clone)]
pub struct PageContext {
    pub current_url: String,
    pub elements: Vec<PageElement>,
}

const EXCLUDED_HOSTS: &[&str] = &[
    "localhost",
    "127.0.0.1",
    "0.0.0.0",
    "::1",
    "169.254.169.254",
    "metadata.google.internal",
];

const SENSITIVE_TYPE_KEYWORDS: &[&str] = &[
    "password",
    "passwd",
    "passcode",
    "pin",
    "card",
    "cvv",
    "cvc",
    "credit",
    "debit",
    "iban",
    "routing",
    "ssn",
    "address",
    "street",
    "postal",
    "zip",
    "billing",
    "shipping",
];

const SENSITIVE_CLICK_KEYWORDS: &[&str] = &[
    "buy",
    "pay",
    "order",
    "send",
    "submit",
    "delete",
    "confirm",
    "post",
];

const TWO_LEVEL_CCTLDS: &[&str] = &[
    "co.uk", "org.uk", "ac.uk", "gov.uk", "co.jp", "ne.jp", "or.jp", "com.au", "net.au",
    "org.au", "co.in", "com.br", "com.mx", "co.nz", "co.za",
];

pub fn registrable_domain(raw_url: &str) -> Option<String> {
    let parsed = Url::parse(raw_url).ok()?;
    match parsed.host()? {
        Host::Ipv4(ip) => Some(ip.to_string()),
        Host::Ipv6(ip) => Some(ip.to_string()),
        Host::Domain(domain) => {
            let lower = domain.trim_end_matches('.').to_ascii_lowercase();
            let labels: Vec<&str> = lower.split('.').filter(|s| !s.is_empty()).collect();
            if labels.len() <= 2 {
                return Some(lower);
            }
            let last_two = format!("{}.{}", labels[labels.len() - 2], labels[labels.len() - 1]);
            if TWO_LEVEL_CCTLDS.contains(&last_two.as_str()) && labels.len() >= 3 {
                Some(format!("{}.{}", labels[labels.len() - 3], last_two))
            } else {
                Some(last_two)
            }
        }
    }
}

pub fn is_url_excluded(raw_url: &str) -> bool {
    if raw_url.trim().is_empty() {
        return false;
    }
    match Url::parse(raw_url) {
        Ok(parsed) => {
            (parsed.scheme() != "http" && parsed.scheme() != "https")
                || is_excluded_host(&parsed)
        }
        Err(_) => true,
    }
}

fn is_excluded_host(parsed: &Url) -> bool {
    match parsed.host() {
        Some(Host::Domain(d)) => {
            let lower = d.trim_end_matches('.').to_ascii_lowercase();
            EXCLUDED_HOSTS.contains(&lower.as_str())
                || lower.ends_with(".local")
                || lower.ends_with(".internal")
        }
        Some(Host::Ipv4(ip)) => {
            let s = ip.to_string();
            EXCLUDED_HOSTS.contains(&s.as_str()) || ip.is_loopback() || ip.is_link_local()
        }
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        None => true,
    }
}

fn contains_keyword<'a>(text: &str, keywords: &[&'a str]) -> Option<&'a str> {
    let lower = text.to_ascii_lowercase();
    for &kw in keywords {
        if lower
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|word| word == kw)
            || lower.contains(kw)
        {
            return Some(kw);
        }
    }
    None
}

pub fn classify(tool: &Tool, page_context: &PageContext) -> GateDecision {
    match tool {
        Tool::Navigate { url } => {
            let parsed = match Url::parse(url) {
                Ok(u) => u,
                Err(_) => return GateDecision::Deny(format!("Invalid URL: {}", url)),
            };
            if parsed.scheme() != "http" && parsed.scheme() != "https" {
                return GateDecision::Deny(format!(
                    "Blocked non-http(s) scheme '{}': {}",
                    parsed.scheme(),
                    url
                ));
            }
            if is_excluded_host(&parsed) {
                return GateDecision::Deny(format!("URL host is on exclusion list: {}", url));
            }

            let target_domain = registrable_domain(url);
            let current_domain = registrable_domain(&page_context.current_url);
            if let (Some(target), Some(current)) = (target_domain, current_domain) {
                if target != current {
                    return GateDecision::NeedsConfirm(format!(
                        "Navigate to different domain '{}' (current: '{}')",
                        target, current
                    ));
                }
            }
            GateDecision::Allow
        }
        Tool::Click { id } => {
            if let Some(el) = page_context.elements.iter().find(|e| e.id == *id) {
                if let Some(kw) = contains_keyword(&el.text, SENSITIVE_CLICK_KEYWORDS) {
                    return GateDecision::NeedsConfirm(format!(
                        "Clicking button/link '{}' (matched '{}')",
                        el.text, kw
                    ));
                }
            }
            GateDecision::Allow
        }
        Tool::Type { id, .. } => {
            if let Some(el) = page_context.elements.iter().find(|e| e.id == *id) {
                if let Some(kw) = contains_keyword(&el.text, SENSITIVE_TYPE_KEYWORDS) {
                    return GateDecision::NeedsConfirm(format!(
                        "Typing into sensitive field '{}' (matched '{}')",
                        el.text, kw
                    ));
                }
            }
            GateDecision::Allow
        }
        Tool::Scroll { .. }
        | Tool::ReadPage
        | Tool::Recall { .. }
        | Tool::Done { .. }
        | Tool::AskUser { .. } => GateDecision::Allow,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx(url: &str, elements: Vec<PageElement>) -> PageContext {
        PageContext {
            current_url: url.to_string(),
            elements,
        }
    }

    fn el(id: u32, tag: &str, text: &str) -> PageElement {
        PageElement {
            id,
            tag: tag.to_string(),
            text: text.to_string(),
            x: 10.0,
            y: 20.0,
        }
    }

    #[test]
    fn denies_non_http_and_excluded_urls() {
        let c = ctx("https://en.wikipedia.org/wiki/Sleep", vec![]);
        assert!(matches!(
            classify(&Tool::Navigate { url: "javascript:alert(1)".into() }, &c),
            GateDecision::Deny(_)
        ));
        assert!(matches!(
            classify(&Tool::Navigate { url: "file:///C:/Windows/System32".into() }, &c),
            GateDecision::Deny(_)
        ));
        assert!(matches!(
            classify(&Tool::Navigate { url: "http://localhost:8080/admin".into() }, &c),
            GateDecision::Deny(_)
        ));
        assert!(matches!(
            classify(&Tool::Navigate { url: "http://169.254.169.254/latest/meta-data".into() }, &c),
            GateDecision::Deny(_)
        ));
    }

    #[test]
    fn allows_same_registrable_domain_and_confirms_cross_domain() {
        let c = ctx("https://www.wikipedia.org/", vec![]);
        assert_eq!(
            classify(&Tool::Navigate { url: "https://en.wikipedia.org/wiki/Sleep".into() }, &c),
            GateDecision::Allow
        );
        assert!(matches!(
            classify(&Tool::Navigate { url: "https://scholar.google.com/".into() }, &c),
            GateDecision::NeedsConfirm(_)
        ));
    }

    #[test]
    fn confirms_sensitive_clicks_and_allows_benign_clicks() {
        let c = ctx(
            "https://shop.example.com/cart",
            vec![
                el(1, "button", "Buy Now"),
                el(2, "button", "Submit Order"),
                el(3, "a", "Read More"),
                el(4, "button", "Delete Account"),
            ],
        );
        assert!(matches!(classify(&Tool::Click { id: 1 }, &c), GateDecision::NeedsConfirm(_)));
        assert!(matches!(classify(&Tool::Click { id: 2 }, &c), GateDecision::NeedsConfirm(_)));
        assert_eq!(classify(&Tool::Click { id: 3 }, &c), GateDecision::Allow);
        assert!(matches!(classify(&Tool::Click { id: 4 }, &c), GateDecision::NeedsConfirm(_)));
    }

    #[test]
    fn confirms_sensitive_type_fields_and_allows_search() {
        let c = ctx(
            "https://example.com/checkout",
            vec![
                el(10, "input", "Password"),
                el(11, "input", "Credit Card Number"),
                el(12, "input", "Shipping Address"),
                el(13, "input", "Search Wikipedia"),
            ],
        );
        assert!(matches!(
            classify(&Tool::Type { id: 10, text: "secret".into() }, &c),
            GateDecision::NeedsConfirm(_)
        ));
        assert!(matches!(
            classify(&Tool::Type { id: 11, text: "4111".into() }, &c),
            GateDecision::NeedsConfirm(_)
        ));
        assert!(matches!(
            classify(&Tool::Type { id: 12, text: "123 Main St".into() }, &c),
            GateDecision::NeedsConfirm(_)
        ));
        assert_eq!(
            classify(&Tool::Type { id: 13, text: "photosynthesis".into() }, &c),
            GateDecision::Allow
        );
    }
}

