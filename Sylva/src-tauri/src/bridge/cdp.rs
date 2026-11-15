use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};

use chromiumoxide::browser::Browser;
use chromiumoxide::cdp::browser_protocol::input::{
    DispatchMouseEventParams, DispatchMouseEventType, InsertTextParams, MouseButton,
};
use chromiumoxide::cdp::browser_protocol::page::{
    CaptureScreenshotFormat, CaptureScreenshotParams,
};
use chromiumoxide::cdp::browser_protocol::target::{
    EventTargetCreated, EventTargetDestroyed, EventTargetInfoChanged, TargetId,
};
use chromiumoxide::Page;
use futures::{Stream, StreamExt};
use serde::Deserialize;
use tauri::{AppHandle, Manager, Runtime};
use tokio::sync::Mutex;
use tokio::task::JoinHandle;
use url::Url;

use crate::bridge::page_driver::PageDriver;
use crate::core::agent_types::{PageElement, PageObservation};

pub const DEFAULT_CDP_URL: &str = "http://127.0.0.1:9222";
const CDP_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const TARGET_POLL_TIMEOUT: Duration = Duration::from_secs(5);
const TARGET_POLL_INTERVAL: Duration = Duration::from_millis(100);
const NAV_WAIT_TIMEOUT: Duration = Duration::from_secs(12);

const SYLVA_UI_ORIGINS: &[&str] = &[
    "http://localhost:1420",
    "tauri://localhost",
    "http://tauri.localhost",
    "https://tauri.localhost",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DriverError {
    ConnectFailed(String),
    HandlerDead(String),
    NoTargetYet(String),
    ActionFailed(String),
}

impl std::fmt::Display for DriverError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DriverError::ConnectFailed(m)
            | DriverError::HandlerDead(m)
            | DriverError::NoTargetYet(m)
            | DriverError::ActionFailed(m) => write!(f, "{}", m),
        }
    }
}

impl From<DriverError> for String {
    fn from(e: DriverError) -> Self {
        e.to_string()
    }
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct CdpTargetInfo {
    pub id: String,
    #[serde(rename = "type")]
    pub target_type: String,
    pub url: String,
    #[serde(default)]
    pub title: String,
}

pub trait TargetSource: Send + Sync {
    fn list_targets(
        &self,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<CdpTargetInfo>, DriverError>> + Send + '_>>;
}

pub struct HttpJsonTargetSource {
    cdp_url: String,
    client: reqwest::Client,
}

impl HttpJsonTargetSource {
    pub fn new(cdp_url: String) -> Self {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(2))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self { cdp_url, client }
    }
}

impl TargetSource for HttpJsonTargetSource {
    fn list_targets(
        &self,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<CdpTargetInfo>, DriverError>> + Send + '_>> {
        Box::pin(async move {
            let url = format!("{}/json/list", self.cdp_url.trim_end_matches('/'));
            let res = self
                .client
                .get(&url)
                .send()
                .await
                .map_err(|e| DriverError::ConnectFailed(format!("CDP {} unreachable: {}", url, e)))?;
            res.json::<Vec<CdpTargetInfo>>()
                .await
                .map_err(|e| DriverError::ConnectFailed(format!("Invalid /json/list JSON: {}", e)))
        })
    }
}

pub fn is_sylva_ui_origin(raw_url: &str) -> bool {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() {
        return false;
    }
    if let Ok(parsed) = Url::parse(trimmed) {
        let origin = parsed.origin().ascii_serialization();
        let lower = trimmed.to_ascii_lowercase();
        return SYLVA_UI_ORIGINS
            .iter()
            .any(|ui| origin.eq_ignore_ascii_case(ui) || lower.starts_with(ui));
    }
    false
}

#[derive(Default)]
pub struct CdpRegistry {
    /// tab_id -> bound target_id
    bound_tabs: StdMutex<HashMap<String, String>>,
    /// tab_id -> snapshot of `type == "page"` target_ids taken before create_tab
    snapshots: StdMutex<HashMap<String, HashSet<String>>>,
    /// target_id -> latest known info from Target.* events
    known_targets: StdMutex<HashMap<String, CdpTargetInfo>>,
}

impl CdpRegistry {
    pub fn record_snapshot(&self, tab_id: &str, targets: &[CdpTargetInfo]) {
        let ids: HashSet<String> = targets
            .iter()
            .filter(|t| t.target_type == "page")
            .map(|t| t.id.clone())
            .collect();
        if let Ok(mut map) = self.snapshots.lock() {
            map.insert(tab_id.to_string(), ids);
        }
    }

    pub fn take_snapshot(&self, tab_id: &str) -> Option<HashSet<String>> {
        self.snapshots
            .lock()
            .ok()
            .and_then(|mut map| map.remove(tab_id))
    }

    pub fn get_bound_target(&self, tab_id: &str) -> Option<String> {
        self.bound_tabs
            .lock()
            .ok()
            .and_then(|map| map.get(tab_id).cloned())
    }

    pub fn bind_tab(&self, tab_id: &str, target_id: &str) {
        if let Ok(mut map) = self.bound_tabs.lock() {
            map.insert(tab_id.to_string(), target_id.to_string());
        }
    }

    pub fn unbind_tab(&self, tab_id: &str) {
        if let Ok(mut map) = self.bound_tabs.lock() {
            map.remove(tab_id);
        }
    }

    pub fn is_target_bound_to_other(&self, target_id: &str, self_tab_id: &str) -> bool {
        self.bound_tabs
            .lock()
            .map(|map| {
                map.iter()
                    .any(|(t, tid)| tid == target_id && t != self_tab_id)
            })
            .unwrap_or(false)
    }

    pub fn on_target_created(&self, info: CdpTargetInfo) {
        if let Ok(mut map) = self.known_targets.lock() {
            map.insert(info.id.clone(), info);
        }
    }

    pub fn on_target_info_changed(&self, info: CdpTargetInfo) {
        if let Ok(mut map) = self.known_targets.lock() {
            map.insert(info.id.clone(), info);
        }
    }

    pub fn on_target_destroyed(&self, target_id: &str) {
        if let Ok(mut map) = self.known_targets.lock() {
            map.remove(target_id);
        }
        if let Ok(mut bound) = self.bound_tabs.lock() {
            bound.retain(|_, tid| tid != target_id);
        }
    }
}

pub fn select_target_for_tab(
    tab_id: &str,
    expected_url: &str,
    snapshot_before: Option<&HashSet<String>>,
    targets: &[CdpTargetInfo],
    registry: &CdpRegistry,
) -> Result<CdpTargetInfo, DriverError> {
    let candidates: Vec<CdpTargetInfo> = targets
        .iter()
        .filter(|t| t.target_type == "page")
        .filter(|t| !is_sylva_ui_origin(&t.url))
        .filter(|t| !registry.is_target_bound_to_other(&t.id, tab_id))
        .cloned()
        .collect();

    if let Some(before) = snapshot_before {
        let new_targets: Vec<CdpTargetInfo> = candidates
            .into_iter()
            .filter(|t| !before.contains(&t.id))
            .collect();

        return match new_targets.len() {
            1 => Ok(new_targets.into_iter().next().unwrap()),
            0 => Err(DriverError::NoTargetYet(format!(
                "No new page target appeared for tab '{}' (before count={})",
                tab_id,
                before.len()
            ))),
            _ => {
                let desc = new_targets
                    .iter()
                    .map(|t| format!("{}({})", t.id, t.url))
                    .collect::<Vec<_>>()
                    .join(", ");
                Err(DriverError::NoTargetYet(format!(
                    "Multiple new page targets appeared for tab '{}': [{}]",
                    tab_id, desc
                )))
            }
        };
    }

    // Pre-existing tab (no snapshot): best-effort URL match
    if !expected_url.is_empty() {
        let url_matches: Vec<CdpTargetInfo> = candidates
            .iter()
            .filter(|t| t.url == expected_url)
            .cloned()
            .collect();
        if url_matches.len() == 1 {
            return Ok(url_matches.into_iter().next().unwrap());
        }
        if url_matches.len() > 1 {
            let desc = url_matches
                .iter()
                .map(|t| format!("{}({})", t.id, t.url))
                .collect::<Vec<_>>()
                .join(", ");
            println!(
                "SYLVA WARNING: Ambiguous pre-existing URL match for tab '{}' ({}): [{}]",
                tab_id, expected_url, desc
            );
            return Err(DriverError::NoTargetYet(format!(
                "Ambiguous CDP target match for tab '{}': [{}]",
                tab_id, desc
            )));
        }
    }

    let desc = candidates
        .iter()
        .map(|t| format!("{}({})", t.id, t.url))
        .collect::<Vec<_>>()
        .join(", ");
    Err(DriverError::NoTargetYet(format!(
        "No matching pre-existing page target for tab '{}' (candidates: [{}])",
        tab_id, desc
    )))
}

pub async fn resolve_tab_target(
    tab_id: &str,
    expected_url: &str,
    source: &dyn TargetSource,
    registry: &CdpRegistry,
    poll_timeout: Duration,
    poll_interval: Duration,
) -> Result<CdpTargetInfo, DriverError> {
    if let Some(bound_id) = registry.get_bound_target(tab_id) {
        let targets = source.list_targets().await?;
        if let Some(found) = targets
            .into_iter()
            .find(|t| t.id == bound_id && t.target_type == "page" && !is_sylva_ui_origin(&t.url))
        {
            return Ok(found);
        }
        registry.unbind_tab(tab_id);
    }

    let snapshot = registry.take_snapshot(tab_id);
    let deadline = Instant::now() + poll_timeout;

    loop {
        let targets = source.list_targets().await?;
        let last_err = match select_target_for_tab(
            tab_id,
            expected_url,
            snapshot.as_ref(),
            &targets,
            registry,
        ) {
            Ok(target) => {
                registry.bind_tab(tab_id, &target.id);
                return Ok(target);
            }
            Err(e) => e,
        };
        if Instant::now() >= deadline {
            return Err(last_err);
        }
        tokio::time::sleep(poll_interval).await;
    }
}

pub fn spawn_handler_loop<S, E>(
    mut stream: S,
    disconnected: Arc<AtomicBool>,
) -> JoinHandle<()>
where
    S: Stream<Item = Result<(), E>> + Unpin + Send + 'static,
    E: std::fmt::Debug + Send + 'static,
{
    tokio::spawn(async move {
        while let Some(item) = stream.next().await {
            if let Err(e) = item {
                eprintln!("SYLVA CDP handler error: {:?}", e);
            }
        }
        disconnected.store(true, Ordering::SeqCst);
        eprintln!("SYLVA CDP handler stream ended; driver marked disconnected.");
    })
}

async fn spawn_target_listeners(browser: &Browser, registry: Arc<CdpRegistry>) {
    if let Ok(mut created) = browser.event_listener::<EventTargetCreated>().await {
        let reg = Arc::clone(&registry);
        tokio::spawn(async move {
            while let Some(ev) = created.next().await {
                reg.on_target_created(CdpTargetInfo {
                    id: ev.target_info.target_id.inner().to_string(),
                    target_type: ev.target_info.r#type.clone(),
                    url: ev.target_info.url.clone(),
                    title: ev.target_info.title.clone(),
                });
            }
        });
    }
    if let Ok(mut changed) = browser.event_listener::<EventTargetInfoChanged>().await {
        let reg = Arc::clone(&registry);
        tokio::spawn(async move {
            while let Some(ev) = changed.next().await {
                reg.on_target_info_changed(CdpTargetInfo {
                    id: ev.target_info.target_id.inner().to_string(),
                    target_type: ev.target_info.r#type.clone(),
                    url: ev.target_info.url.clone(),
                    title: ev.target_info.title.clone(),
                });
            }
        });
    }
    if let Ok(mut destroyed) = browser.event_listener::<EventTargetDestroyed>().await {
        let reg = Arc::clone(&registry);
        tokio::spawn(async move {
            while let Some(ev) = destroyed.next().await {
                reg.on_target_destroyed(ev.target_id.inner());
            }
        });
    }
}

struct CdpSession {
    browser: Browser,
    handler: JoinHandle<()>,
    disconnected: Arc<AtomicBool>,
    pages: HashMap<String, Page>,
}

pub struct CdpDriver<R: Runtime> {
    app: AppHandle<R>,
    tab_id: String,
    cdp_url: String,
    registry: Arc<CdpRegistry>,
    session: Mutex<Option<CdpSession>>,
}

impl<R: Runtime> CdpDriver<R> {
    pub fn new(app: AppHandle<R>, tab_id: String, registry: Arc<CdpRegistry>) -> Self {
        let cdp_url = std::env::var("SYLVA_CDP_URL")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_CDP_URL.to_string());
        Self {
            app,
            tab_id,
            cdp_url,
            registry,
            session: Mutex::new(None),
        }
    }

    pub fn current_webview_url(&self) -> String {
        self.app
            .get_webview(&self.tab_id)
            .and_then(|w| w.url().ok())
            .map(|u| u.to_string())
            .unwrap_or_default()
    }

    async fn ensure_page(&self) -> Result<Page, DriverError> {
        let mut guard = self.session.lock().await;
        if let Some(sess) = guard.as_ref() {
            if sess.disconnected.load(Ordering::SeqCst) {
                let prev = guard.take().unwrap();
                prev.handler.abort();
                return Err(DriverError::HandlerDead(
                    "CDP handler disconnected".to_string(),
                ));
            }
            if let Some(page) = sess.pages.get(&self.tab_id) {
                return Ok(page.clone());
            }
        }

        if guard.is_none() {
            let (browser, handler) = tokio::time::timeout(
                CDP_CONNECT_TIMEOUT,
                Browser::connect(&self.cdp_url),
            )
            .await
            .map_err(|_| {
                DriverError::ConnectFailed(format!("Timed out connecting to CDP at {}", self.cdp_url))
            })?
            .map_err(|e| {
                DriverError::ConnectFailed(format!("Failed to connect to CDP at {}: {}", self.cdp_url, e))
            })?;

            let disconnected = Arc::new(AtomicBool::new(false));
            let handler_task = spawn_handler_loop(handler, Arc::clone(&disconnected));
            spawn_target_listeners(&browser, Arc::clone(&self.registry)).await;

            *guard = Some(CdpSession {
                browser,
                handler: handler_task,
                disconnected,
                pages: HashMap::new(),
            });
        }

        let source = HttpJsonTargetSource::new(self.cdp_url.clone());
        let expected_url = self.current_webview_url();
        let target = resolve_tab_target(
            &self.tab_id,
            &expected_url,
            &source,
            &self.registry,
            TARGET_POLL_TIMEOUT,
            TARGET_POLL_INTERVAL,
        )
        .await?;

        let sess = guard.as_mut().unwrap();
        if sess.disconnected.load(Ordering::SeqCst) {
            return Err(DriverError::HandlerDead(
                "CDP handler disconnected while resolving target".to_string(),
            ));
        }

        let tid = TargetId::from(target.id.clone());
        let attach_deadline = Instant::now() + TARGET_POLL_TIMEOUT;
        let mut attempt = 0usize;
        let mut last_get_err = String::new();
        let page = loop {
            attempt += 1;
            if let Err(e) = sess.browser.fetch_targets().await {
                eprintln!("SYLVA CDP fetch_targets err (attempt {}): {:?}", attempt, e);
            }
            match sess.browser.get_page(tid.clone()).await {
                Ok(p) => break Some(p),
                Err(e) => {
                    last_get_err = format!("{:?}", e);
                    eprintln!(
                        "SYLVA CDP get_page({}) err (attempt {}): {}",
                        target.id, attempt, last_get_err
                    );
                }
            }
            if Instant::now() >= attach_deadline {
                break None;
            }
            tokio::time::sleep(TARGET_POLL_INTERVAL).await;
        };

        let page = match page {
            Some(p) => p,
            None => {
                let pages = sess.browser.pages().await.map_err(|e| {
                    DriverError::HandlerDead(format!("Failed to fetch CDP pages: {}", e))
                })?;
                pages
                    .into_iter()
                    .find(|p| p.target_id() == &tid)
                    .ok_or_else(|| {
                        DriverError::NoTargetYet(format!(
                            "Target '{}' exists in /json/list but not yet attached in chromiumoxide (last get_page err: {})",
                            target.id, last_get_err
                        ))
                    })?
            }
        };

        sess.pages.insert(self.tab_id.clone(), page.clone());
        Ok(page)
    }

    async fn invalidate_session(&self) {
        let mut guard = self.session.lock().await;
        if let Some(sess) = guard.take() {
            sess.handler.abort();
        }
    }

    pub async fn observe_typed(&self) -> Result<PageObservation, DriverError> {
        let page = self.ensure_page().await?;

        let extract_js = r#"(function() {
            const selectors = ['article', 'main', '[role="main"]', '#content', 'body'];
            let mainText = '';
            for (const sel of selectors) {
                const node = document.querySelector(sel);
                if (node && node.innerText && node.innerText.trim().length > 100) {
                    mainText = node.innerText.replace(/\s+/g, ' ').trim();
                    break;
                }
            }
            if (!mainText && document.body) {
                mainText = (document.body.innerText || '').replace(/\s+/g, ' ').trim();
            }
            if (mainText.length > 16000) {
                mainText = mainText.slice(0, 16000);
            }

            const interactiveSel = 'a, button, input, select, textarea, [role="button"], [role="link"], [role="textbox"], [tabindex]:not([tabindex="-1"])';
            const elements = [];
            let counter = 1;

            function collectFromDoc(doc, offsetX, offsetY) {
                const nodes = doc.querySelectorAll(interactiveSel);
                nodes.forEach((el) => {
                    const rect = el.getBoundingClientRect();
                    const style = doc.defaultView ? doc.defaultView.getComputedStyle(el) : null;
                    if (rect.width === 0 || rect.height === 0) return;
                    if (style && (style.visibility === 'hidden' || style.display === 'none')) return;

                    let label = (
                        el.innerText ||
                        el.value ||
                        el.getAttribute('aria-label') ||
                        el.getAttribute('placeholder') ||
                        el.getAttribute('name') ||
                        el.getAttribute('title') ||
                        ''
                    ).replace(/\s+/g, ' ').trim();
                    if (!label && el.tagName === 'INPUT' && (el.type || '').toLowerCase() === 'password') {
                        label = 'password input';
                    }
                    if (!label || label.length > 120) return;

                    el.setAttribute('data-sylva-cdp-id', String(counter));
                    elements.push({
                        id: counter,
                        tag: (el.getAttribute('role') || el.tagName || '').toLowerCase(),
                        text: label.slice(0, 80),
                        x: offsetX + rect.left + rect.width / 2,
                        y: offsetY + rect.top + rect.height / 2
                    });
                    counter++;
                });

                const frames = doc.querySelectorAll('iframe');
                frames.forEach((frame) => {
                    try {
                        const fdoc = frame.contentDocument;
                        if (!fdoc) return;
                        const fr = frame.getBoundingClientRect();
                        collectFromDoc(fdoc, offsetX + fr.left, offsetY + fr.top);
                    } catch (_) {}
                });
            }

            collectFromDoc(document, 0, 0);
            return {
                url: window.location.href,
                text: mainText,
                elements: elements
            };
        })()"#;

        let eval_res = match page.evaluate(extract_js).await {
            Ok(r) => r,
            Err(e) => {
                self.invalidate_session().await;
                return Err(DriverError::HandlerDead(format!(
                    "CDP observe evaluate failed: {}",
                    e
                )));
            }
        };

        let val: serde_json::Value = eval_res
            .into_value()
            .map_err(|e| DriverError::ActionFailed(format!("CDP observe decode failed: {}", e)))?;

        let url = val["url"]
            .as_str()
            .map(|s| s.to_string())
            .unwrap_or_else(|| self.current_webview_url());
        let text_summary = val["text"].as_str().unwrap_or("").to_string();
        let elements: Vec<PageElement> =
            serde_json::from_value(val["elements"].clone()).unwrap_or_default();

        let screenshot_b64 = if elements.is_empty() {
            let params = CaptureScreenshotParams::builder()
                .format(CaptureScreenshotFormat::Jpeg)
                .quality(40)
                .build();
            page.execute(params)
                .await
                .ok()
                .map(|resp| String::from(resp.result.data))
        } else {
            None
        };

        let summary = format!(
            "[CDP ACTIVE] Observed {} interactive elements ({} chars text) at {}",
            elements.len(),
            text_summary.len(),
            url
        );

        Ok(PageObservation {
            url,
            elements,
            screenshot_b64,
            text_summary,
            summary,
        })
    }

    async fn locate_element_center(&self, page: &Page, id: u32) -> Result<(f64, f64), DriverError> {
        let script = format!(
            r#"(function(targetId) {{
                function findInDoc(doc, offsetX, offsetY) {{
                    const el = doc.querySelector('[data-sylva-cdp-id="' + targetId + '"]');
                    if (el) {{
                        el.scrollIntoView({{ block: 'center', inline: 'center' }});
                        const r = el.getBoundingClientRect();
                        return {{ x: offsetX + r.left + r.width / 2, y: offsetY + r.top + r.height / 2, found: true }};
                    }}
                    const frames = doc.querySelectorAll('iframe');
                    for (const frame of frames) {{
                        try {{
                            const fdoc = frame.contentDocument;
                            if (!fdoc) continue;
                            const fr = frame.getBoundingClientRect();
                            const res = findInDoc(fdoc, offsetX + fr.left, offsetY + fr.top);
                            if (res && res.found) return res;
                        }} catch (_) {{}}
                    }}
                    return null;
                }}
                return findInDoc(document, 0, 0);
            }})({})"#,
            id
        );

        let val = page
            .evaluate(script)
            .await
            .map_err(|e| DriverError::HandlerDead(format!("CDP evaluate failed: {}", e)))?
            .into_value::<serde_json::Value>()
            .map_err(|e| DriverError::ActionFailed(format!("Failed to decode coordinates: {}", e)))?;

        let x = val["x"]
            .as_f64()
            .ok_or_else(|| DriverError::ActionFailed(format!("Element {} not found in DOM", id)))?;
        let y = val["y"]
            .as_f64()
            .ok_or_else(|| DriverError::ActionFailed(format!("Element {} missing y", id)))?;
        Ok((x, y))
    }

    async fn dispatch_click_at(&self, page: &Page, x: f64, y: f64) -> Result<(), DriverError> {
        let move_params = DispatchMouseEventParams::builder()
            .r#type(DispatchMouseEventType::MouseMoved)
            .x(x)
            .y(y)
            .build()
            .map_err(DriverError::ActionFailed)?;
        page.execute(move_params)
            .await
            .map_err(|e| DriverError::HandlerDead(format!("CDP mouseMoved failed: {}", e)))?;

        let down_params = DispatchMouseEventParams::builder()
            .r#type(DispatchMouseEventType::MousePressed)
            .x(x)
            .y(y)
            .button(MouseButton::Left)
            .click_count(1)
            .build()
            .map_err(DriverError::ActionFailed)?;
        page.execute(down_params)
            .await
            .map_err(|e| DriverError::HandlerDead(format!("CDP mousePressed failed: {}", e)))?;

        let up_params = DispatchMouseEventParams::builder()
            .r#type(DispatchMouseEventType::MouseReleased)
            .x(x)
            .y(y)
            .button(MouseButton::Left)
            .click_count(1)
            .build()
            .map_err(DriverError::ActionFailed)?;
        page.execute(up_params)
            .await
            .map_err(|e| DriverError::HandlerDead(format!("CDP mouseReleased failed: {}", e)))?;

        Ok(())
    }

    pub async fn click_typed(&self, id: u32) -> Result<(), DriverError> {
        let page = self.ensure_page().await?;
        let (x, y) = self.locate_element_center(&page, id).await?;
        if let Err(e) = self.dispatch_click_at(&page, x, y).await {
            self.invalidate_session().await;
            return Err(e);
        }
        Ok(())
    }

    pub async fn type_text_typed(&self, id: u32, text: &str) -> Result<(), DriverError> {
        let page = self.ensure_page().await?;
        let (x, y) = self.locate_element_center(&page, id).await?;
        self.dispatch_click_at(&page, x, y).await?;

        let focus_js = format!(
            r#"(function(targetId) {{
                function focusInDoc(doc) {{
                    const el = doc.querySelector('[data-sylva-cdp-id="' + targetId + '"]');
                    if (el) {{ el.focus(); return true; }}
                    for (const f of doc.querySelectorAll('iframe')) {{
                        try {{
                            if (f.contentDocument && focusInDoc(f.contentDocument)) return true;
                        }} catch (_) {{}}
                    }}
                    return false;
                }}
                return focusInDoc(document);
            }})({})"#,
            id
        );
        let _ = page.evaluate(focus_js).await;

        if let Err(e) = page.execute(InsertTextParams::new(text)).await {
            self.invalidate_session().await;
            return Err(DriverError::HandlerDead(format!(
                "CDP Input.insertText failed: {}",
                e
            )));
        }
        Ok(())
    }

    pub async fn navigate_typed(&self, url: &str) -> Result<(), DriverError> {
        let page = self.ensure_page().await?;
        if let Err(e) = page.goto(url).await {
            self.invalidate_session().await;
            return Err(DriverError::HandlerDead(format!(
                "CDP Page.navigate failed: {}",
                e
            )));
        }
        let _ = tokio::time::timeout(NAV_WAIT_TIMEOUT, page.wait_for_navigation()).await;
        Ok(())
    }

    pub async fn scroll_typed(&self, direction: &str) -> Result<(), DriverError> {
        let page = self.ensure_page().await?;
        let dy = if direction.eq_ignore_ascii_case("up") {
            -500
        } else {
            500
        };
        if let Err(e) = page.evaluate(format!("window.scrollBy(0, {});", dy)).await {
            self.invalidate_session().await;
            return Err(DriverError::HandlerDead(format!("CDP scroll failed: {}", e)));
        }
        Ok(())
    }
}

impl<R: Runtime> PageDriver for CdpDriver<R> {
    fn observe(
        &self,
    ) -> Pin<Box<dyn Future<Output = Result<PageObservation, String>> + Send + '_>> {
        Box::pin(async move { self.observe_typed().await.map_err(Into::into) })
    }

    fn click(&self, id: u32) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + '_>> {
        Box::pin(async move { self.click_typed(id).await.map_err(Into::into) })
    }

    fn type_text<'a>(
        &'a self,
        id: u32,
        text: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>> {
        Box::pin(async move { self.type_text_typed(id, text).await.map_err(Into::into) })
    }

    fn navigate<'a>(
        &'a self,
        url: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>> {
        Box::pin(async move { self.navigate_typed(url).await.map_err(Into::into) })
    }

    fn scroll<'a>(
        &'a self,
        direction: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>> {
        Box::pin(async move { self.scroll_typed(direction).await.map_err(Into::into) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    struct FakeTargetSource {
        batches: Vec<Vec<CdpTargetInfo>>,
        calls: AtomicUsize,
    }

    impl FakeTargetSource {
        fn new(batches: Vec<Vec<CdpTargetInfo>>) -> Self {
            Self {
                batches,
                calls: AtomicUsize::new(0),
            }
        }
    }

    impl TargetSource for FakeTargetSource {
        fn list_targets(
            &self,
        ) -> Pin<Box<dyn Future<Output = Result<Vec<CdpTargetInfo>, DriverError>> + Send + '_>>
        {
            Box::pin(async move {
                let idx = self.calls.fetch_add(1, Ordering::SeqCst);
                let batch = self
                    .batches
                    .get(idx)
                    .or_else(|| self.batches.last())
                    .cloned()
                    .unwrap_or_default();
                Ok(batch)
            })
        }
    }

    fn page_target(id: &str, url: &str) -> CdpTargetInfo {
        CdpTargetInfo {
            id: id.into(),
            target_type: "page".into(),
            url: url.into(),
            title: String::new(),
        }
    }

    #[tokio::test]
    async fn normal_create_binds_single_new_page_and_ignores_ui_and_iframes() {
        let reg = CdpRegistry::default();
        let initial = vec![
            page_target("ui-1", "http://localhost:1420/"),
            page_target("ui-2", "tauri://localhost"),
            page_target("ui-3", "https://tauri.localhost/index.html"),
            CdpTargetInfo {
                id: "iframe-1".into(),
                target_type: "iframe".into(),
                url: "https://youtube.com/embed/1".into(),
                title: String::new(),
            },
        ];
        reg.record_snapshot("tab-1", &initial);

        let mut after = initial.clone();
        after.push(page_target("page-new", "https://wikipedia.org/"));
        let source = FakeTargetSource::new(vec![after]);

        let bound = resolve_tab_target(
            "tab-1",
            "https://wikipedia.org/",
            &source,
            &reg,
            Duration::from_millis(300),
            Duration::from_millis(20),
        )
        .await
        .unwrap();

        assert_eq!(bound.id, "page-new");
        assert_eq!(reg.get_bound_target("tab-1").as_deref(), Some("page-new"));
    }

    #[tokio::test]
    async fn late_target_appearance_succeeds_after_polling() {
        let reg = CdpRegistry::default();
        let initial = vec![page_target("ui-1", "http://localhost:1420/")];
        reg.record_snapshot("tab-late", &initial);

        let mut appeared = initial.clone();
        appeared.push(page_target("page-late", "https://example.com/"));

        let source = FakeTargetSource::new(vec![initial.clone(), initial, appeared]);
        let bound = resolve_tab_target(
            "tab-late",
            "https://example.com/",
            &source,
            &reg,
            Duration::from_millis(500),
            Duration::from_millis(20),
        )
        .await
        .unwrap();
        assert_eq!(bound.id, "page-late");
    }

    #[tokio::test]
    async fn two_tabs_created_close_together_never_steal_each_others_target() {
        let reg = CdpRegistry::default();
        let base = vec![page_target("ui-1", "http://localhost:1420/")];
        reg.record_snapshot("tab-a", &base);

        let mut with_a = base.clone();
        with_a.push(page_target("page-a", "https://a.example.com/"));
        reg.record_snapshot("tab-b", &with_a);

        let mut with_ab = with_a.clone();
        with_ab.push(page_target("page-b", "https://b.example.com/"));

        let src_a = FakeTargetSource::new(vec![with_a]);
        let res_a = resolve_tab_target(
            "tab-a",
            "https://a.example.com/",
            &src_a,
            &reg,
            Duration::from_millis(200),
            Duration::from_millis(20),
        )
        .await
        .unwrap();

        let src_b = FakeTargetSource::new(vec![with_ab]);
        let res_b = resolve_tab_target(
            "tab-b",
            "https://b.example.com/",
            &src_b,
            &reg,
            Duration::from_millis(200),
            Duration::from_millis(20),
        )
        .await
        .unwrap();

        assert_eq!(res_a.id, "page-a");
        assert_eq!(res_b.id, "page-b");
    }

    #[tokio::test]
    async fn ui_target_and_spoofed_window_global_are_never_bound() {
        let reg = CdpRegistry::default();
        // UI target whose title/URL is localhost:1420 or tauri.localhost must never bind
        let only_ui = vec![
            page_target("ui-1", "http://localhost:1420/"),
            page_target("ui-2", "http://tauri.localhost/"),
        ];
        reg.record_snapshot("tab-spoof", &only_ui);

        // Even if a page claims another tab's ID in its title/global, binding uses diff only
        let mut with_spoof = only_ui.clone();
        with_spoof.push(CdpTargetInfo {
            id: "page-real".into(),
            target_type: "page".into(),
            url: "https://evil.example/?__SYLVA_TAB_ID__=tab-other".into(),
            title: "tab-other".into(),
        });
        let source = FakeTargetSource::new(vec![with_spoof]);
        let bound = resolve_tab_target(
            "tab-spoof",
            "",
            &source,
            &reg,
            Duration::from_millis(200),
            Duration::from_millis(20),
        )
        .await
        .unwrap();
        assert_eq!(bound.id, "page-real");
        assert!(is_sylva_ui_origin("http://localhost:1420/"));
        assert!(is_sylva_ui_origin("tauri://localhost"));
        assert!(is_sylva_ui_origin("https://tauri.localhost"));
    }

    #[tokio::test]
    async fn handler_continues_after_error_until_stream_ends() {
        let reg = Arc::new(CdpRegistry::default());
        let disconnected = Arc::new(AtomicBool::new(false));

        let items: Vec<Result<(), &'static str>> = vec![
            Err("unknown event deserialization error"),
            Ok(()),
        ];
        let stream = futures::stream::iter(items);
        let handle = spawn_handler_loop(stream, Arc::clone(&disconnected));
        handle.await.unwrap();

        assert!(disconnected.load(Ordering::SeqCst));
        // Registry target lifecycle hooks work cleanly
        reg.on_target_created(page_target("t-99", "https://example.com/"));
        assert!(reg.known_targets.lock().unwrap().contains_key("t-99"));
        reg.on_target_destroyed("t-99");
        assert!(!reg.known_targets.lock().unwrap().contains_key("t-99"));
    }
}
