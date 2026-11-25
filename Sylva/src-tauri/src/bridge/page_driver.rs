use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use scraper::{Html, Selector};
use tauri::Runtime;
use tokio::sync::Mutex;
use url::Url;

use crate::bridge::cdp::{CdpDriver, DriverError};
use crate::core::agent_types::{PageElement, PageObservation, WorkspaceContext};

const CDP_RECOVERY_INTERVAL: Duration = Duration::from_secs(10);

pub trait PageDriver: Send + Sync {
    fn observe(&self)
        -> Pin<Box<dyn Future<Output = Result<PageObservation, String>> + Send + '_>>;
    fn click(&self, id: u32) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + '_>>;
    fn type_text<'a>(
        &'a self,
        id: u32,
        text: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>>;
    fn navigate<'a>(
        &'a self,
        url: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>>;
    fn scroll<'a>(
        &'a self,
        direction: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>>;
}

pub trait TypedCdpOps: Send + Sync {
    fn current_url(&self) -> String;
    fn observe_typed(
        &self,
    ) -> Pin<Box<dyn Future<Output = Result<PageObservation, DriverError>> + Send + '_>>;
    fn click_typed(
        &self,
        id: u32,
    ) -> Pin<Box<dyn Future<Output = Result<(), DriverError>> + Send + '_>>;
    fn type_text_typed<'a>(
        &'a self,
        id: u32,
        text: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<(), DriverError>> + Send + 'a>>;
    fn navigate_typed<'a>(
        &'a self,
        url: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<(), DriverError>> + Send + 'a>>;
    fn scroll_typed<'a>(
        &'a self,
        direction: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<(), DriverError>> + Send + 'a>>;
}

impl<R: Runtime> TypedCdpOps for CdpDriver<R> {
    fn current_url(&self) -> String {
        self.current_webview_url()
    }

    fn observe_typed(
        &self,
    ) -> Pin<Box<dyn Future<Output = Result<PageObservation, DriverError>> + Send + '_>> {
        Box::pin(CdpDriver::observe_typed(self))
    }

    fn click_typed(
        &self,
        id: u32,
    ) -> Pin<Box<dyn Future<Output = Result<(), DriverError>> + Send + '_>> {
        Box::pin(CdpDriver::click_typed(self, id))
    }

    fn type_text_typed<'a>(
        &'a self,
        id: u32,
        text: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<(), DriverError>> + Send + 'a>> {
        Box::pin(CdpDriver::type_text_typed(self, id, text))
    }

    fn navigate_typed<'a>(
        &'a self,
        url: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<(), DriverError>> + Send + 'a>> {
        Box::pin(CdpDriver::navigate_typed(self, url))
    }

    fn scroll_typed<'a>(
        &'a self,
        direction: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<(), DriverError>> + Send + 'a>> {
        Box::pin(CdpDriver::scroll_typed(self, direction))
    }
}

pub type WebviewNavHook = Arc<dyn Fn(&str) -> Result<(), String> + Send + Sync>;

pub struct ScraperDriver {
    current_url: Mutex<String>,
    client: reqwest::Client,
    webview_nav: Option<WebviewNavHook>,
}

fn is_http_or_https(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return false;
    }
    Url::parse(trimmed)
        .map(|u| u.scheme() == "http" || u.scheme() == "https")
        .unwrap_or(false)
}

impl ScraperDriver {
    pub fn new(initial_url: String) -> Self {
        Self::with_navigator(initial_url, None)
    }

    pub fn with_navigator(initial_url: String, webview_nav: Option<WebviewNavHook>) -> Self {
        let client = reqwest::Client::builder()
            .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) Chrome/120.0.0.0")
            .timeout(Duration::from_secs(10))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            current_url: Mutex::new(initial_url),
            client,
            webview_nav,
        }
    }

    pub async fn set_url(&self, url: String) {
        let mut guard = self.current_url.lock().await;
        if !url.is_empty() {
            *guard = url;
        }
    }
}

impl PageDriver for ScraperDriver {
    fn observe(
        &self,
    ) -> Pin<Box<dyn Future<Output = Result<PageObservation, String>> + Send + '_>> {
        Box::pin(async move {
            let url = self.current_url.lock().await.clone();
            if !is_http_or_https(&url) {
                let msg = "[READ-ONLY FALLBACK] Current page is blank. Use navigate to open a URL.";
                return Ok(PageObservation {
                    url,
                    elements: vec![],
                    screenshot_b64: None,
                    text_summary: msg.to_string(),
                    summary: msg.to_string(),
                });
            }

            let html = self
                .client
                .get(&url)
                .send()
                .await
                .map_err(|e| format!("ScraperDriver fetch failed: {}", e))?
                .text()
                .await
                .map_err(|e| format!("ScraperDriver body read failed: {}", e))?;

            let document = Html::parse_document(&html);
            let mut text_summary = String::new();
            for sel in ["article", "main", "[role='main']", "#content", "body"] {
                if let Ok(selector) = Selector::parse(sel) {
                    if let Some(el) = document.select(&selector).next() {
                        let joined = el.text().collect::<Vec<_>>().join(" ");
                        let cleaned = joined.split_whitespace().collect::<Vec<_>>().join(" ");
                        if !cleaned.is_empty() {
                            text_summary = cleaned.chars().take(16_000).collect();
                            break;
                        }
                    }
                }
            }

            let mut elements = Vec::new();
            if let Ok(a_sel) = Selector::parse("a, button") {
                for (idx, el) in document.select(&a_sel).take(80).enumerate() {
                    let label = el
                        .text()
                        .collect::<Vec<_>>()
                        .join(" ")
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ");
                    if !label.is_empty() && label.len() <= 100 {
                        elements.push(PageElement {
                            id: (idx + 1) as u32,
                            tag: el.value().name().to_string(),
                            text: label,
                            x: 0.0,
                            y: 0.0,
                        });
                    }
                }
            }

            let notice = "[READ-ONLY FALLBACK: ScraperDriver] CDP is unavailable. click, type_text, and scroll are disabled; only navigate, read_page, and done are available.";
            Ok(PageObservation {
                url: url.clone(),
                elements,
                screenshot_b64: None,
                text_summary: format!("{}\n{}", notice, text_summary),
                summary: format!("{} (fetched {} chars from {})", notice, text_summary.len(), url),
            })
        })
    }

    fn click(&self, _id: u32) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + '_>> {
        Box::pin(async move {
            Err("Read-only fallback active (CDP unavailable): click is unavailable".into())
        })
    }

    fn type_text<'a>(
        &'a self,
        _id: u32,
        _text: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>> {
        Box::pin(async move {
            Err("Read-only fallback active (CDP unavailable): type_text is unavailable".into())
        })
    }

    fn navigate<'a>(
        &'a self,
        url: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>> {
        Box::pin(async move {
            if !is_http_or_https(url) {
                return Err(format!("Invalid or non-http(s) URL: {}", url));
            }
            if let Some(nav) = &self.webview_nav {
                let _ = nav(url);
            }
            self.set_url(url.to_string()).await;
            Ok(())
        })
    }

    fn scroll<'a>(
        &'a self,
        _direction: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>> {
        Box::pin(async move {
            Err("Read-only fallback active (CDP unavailable): scroll is unavailable".into())
        })
    }
}

pub struct FallbackPageDriver<C: TypedCdpOps> {
    cdp: C,
    scraper: ScraperDriver,
    fallback_active: AtomicBool,
    last_retry: Mutex<Option<Instant>>,
    retry_interval: Duration,
}

impl<C: TypedCdpOps> FallbackPageDriver<C> {
    pub fn new(cdp: C, initial_url: String) -> Self {
        Self::with_navigator_and_retry(cdp, initial_url, None, CDP_RECOVERY_INTERVAL)
    }

    pub fn with_navigator(cdp: C, initial_url: String, webview_nav: Option<WebviewNavHook>) -> Self {
        Self::with_navigator_and_retry(cdp, initial_url, webview_nav, CDP_RECOVERY_INTERVAL)
    }

    #[cfg(test)]
    pub fn with_retry_interval(cdp: C, initial_url: String, retry_interval: Duration) -> Self {
        Self::with_navigator_and_retry(cdp, initial_url, None, retry_interval)
    }

    pub fn with_navigator_and_retry(
        cdp: C,
        initial_url: String,
        webview_nav: Option<WebviewNavHook>,
        retry_interval: Duration,
    ) -> Self {
        Self {
            cdp,
            scraper: ScraperDriver::with_navigator(initial_url, webview_nav),
            fallback_active: AtomicBool::new(false),
            last_retry: Mutex::new(None),
            retry_interval,
        }
    }

    async fn enter_fallback(&self, reason: &str) {
        self.fallback_active.store(true, Ordering::Relaxed);
        *self.last_retry.lock().await = Some(Instant::now());
        eprintln!(
            "SYLVA WARNING: CDP connection/handler error ({}), switching to read-only ScraperDriver.",
            reason
        );
        let url = self.cdp.current_url();
        if !url.is_empty() {
            self.scraper.set_url(url).await;
        }
    }

    async fn should_retry_cdp(&self) -> bool {
        let mut guard = self.last_retry.lock().await;
        match *guard {
            Some(prev) if prev.elapsed() < self.retry_interval => false,
            _ => {
                *guard = Some(Instant::now());
                true
            }
        }
    }

    async fn handle_cdp_err(&self, err: DriverError) -> Result<bool, String> {
        match err {
            DriverError::ConnectFailed(m) | DriverError::HandlerDead(m) => {
                self.enter_fallback(&m).await;
                Ok(true)
            }
            DriverError::NoTargetYet(m) | DriverError::ActionFailed(m) => Err(m),
        }
    }
}

impl<C: TypedCdpOps> PageDriver for FallbackPageDriver<C> {
    fn observe(
        &self,
    ) -> Pin<Box<dyn Future<Output = Result<PageObservation, String>> + Send + '_>> {
        Box::pin(async move {
            if self.fallback_active.load(Ordering::Relaxed) {
                if self.should_retry_cdp().await {
                    if let Ok(obs) = self.cdp.observe_typed().await {
                        self.fallback_active.store(false, Ordering::Relaxed);
                        self.scraper.set_url(obs.url.clone()).await;
                        return Ok(obs);
                    }
                }
                return self.scraper.observe().await;
            }

            match self.cdp.observe_typed().await {
                Ok(obs) => {
                    self.scraper.set_url(obs.url.clone()).await;
                    Ok(obs)
                }
                Err(err) => {
                    if self.handle_cdp_err(err).await? {
                        self.scraper.observe().await
                    } else {
                        unreachable!()
                    }
                }
            }
        })
    }

    fn click(&self, id: u32) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + '_>> {
        Box::pin(async move {
            if !self.fallback_active.load(Ordering::Relaxed) {
                match self.cdp.click_typed(id).await {
                    Ok(()) => return Ok(()),
                    Err(err) => {
                        self.handle_cdp_err(err).await?;
                    }
                }
            }
            self.scraper.click(id).await
        })
    }

    fn type_text<'a>(
        &'a self,
        id: u32,
        text: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>> {
        Box::pin(async move {
            if !self.fallback_active.load(Ordering::Relaxed) {
                match self.cdp.type_text_typed(id, text).await {
                    Ok(()) => return Ok(()),
                    Err(err) => {
                        self.handle_cdp_err(err).await?;
                    }
                }
            }
            self.scraper.type_text(id, text).await
        })
    }

    fn navigate<'a>(
        &'a self,
        url: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>> {
        Box::pin(async move {
            self.scraper.set_url(url.to_string()).await;
            if !self.fallback_active.load(Ordering::Relaxed) {
                match self.cdp.navigate_typed(url).await {
                    Ok(()) => return Ok(()),
                    Err(err) => {
                        self.handle_cdp_err(err).await?;
                    }
                }
            }
            self.scraper.navigate(url).await
        })
    }

    fn scroll<'a>(
        &'a self,
        direction: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>> {
        Box::pin(async move {
            if !self.fallback_active.load(Ordering::Relaxed) {
                match self.cdp.scroll_typed(direction).await {
                    Ok(()) => return Ok(()),
                    Err(err) => {
                        self.handle_cdp_err(err).await?;
                    }
                }
            }
            self.scraper.scroll(direction).await
        })
    }
}

pub struct ScopedPageDriver<D: PageDriver> {
    inner: D,
    tab_id: String,
    workspace_ctx: WorkspaceContext,
}

impl<D: PageDriver> ScopedPageDriver<D> {
    pub fn new(inner: D, tab_id: String, workspace_ctx: WorkspaceContext) -> Self {
        Self {
            inner,
            tab_id,
            workspace_ctx,
        }
    }

    fn verify_tab_ownership(&self) -> Result<(), String> {
        if self.workspace_ctx.owns_tab(&self.tab_id) {
            Ok(())
        } else {
            Err(format!(
                "Workspace '{}' is not permitted to access tab '{}'",
                self.workspace_ctx.workspace_id, self.tab_id
            ))
        }
    }
}

impl<D: PageDriver> PageDriver for ScopedPageDriver<D> {
    fn observe(
        &self,
    ) -> Pin<Box<dyn Future<Output = Result<PageObservation, String>> + Send + '_>> {
        Box::pin(async move {
            self.verify_tab_ownership()?;
            self.inner.observe().await
        })
    }

    fn click(&self, id: u32) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + '_>> {
        Box::pin(async move {
            self.verify_tab_ownership()?;
            self.inner.click(id).await
        })
    }

    fn type_text<'a>(
        &'a self,
        id: u32,
        text: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>> {
        Box::pin(async move {
            self.verify_tab_ownership()?;
            self.inner.type_text(id, text).await
        })
    }

    fn navigate<'a>(
        &'a self,
        url: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>> {
        Box::pin(async move {
            self.verify_tab_ownership()?;
            self.inner.navigate(url).await
        })
    }

    fn scroll<'a>(
        &'a self,
        direction: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>> {
        Box::pin(async move {
            self.verify_tab_ownership()?;
            self.inner.scroll(direction).await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    struct FlakyCdp {
        mode: AtomicUsize, // 0 = ok, 1 = HandlerDead, 2 = NoTargetYet
        url: String,
    }

    impl TypedCdpOps for FlakyCdp {
        fn current_url(&self) -> String {
            self.url.clone()
        }
        fn observe_typed(
            &self,
        ) -> Pin<Box<dyn Future<Output = Result<PageObservation, DriverError>> + Send + '_>>
        {
            Box::pin(async move {
                match self.mode.load(Ordering::SeqCst) {
                    1 => Err(DriverError::HandlerDead("lost".into())),
                    2 => Err(DriverError::NoTargetYet("still loading".into())),
                    _ => Ok(PageObservation {
                        url: self.url.clone(),
                        elements: vec![],
                        screenshot_b64: None,
                        text_summary: "live cdp".into(),
                        summary: "[CDP ACTIVE] ok".into(),
                    }),
                }
            })
        }
        fn click_typed(
            &self,
            _id: u32,
        ) -> Pin<Box<dyn Future<Output = Result<(), DriverError>> + Send + '_>> {
            Box::pin(async move { Ok(()) })
        }
        fn type_text_typed<'a>(
            &'a self,
            _id: u32,
            _text: &'a str,
        ) -> Pin<Box<dyn Future<Output = Result<(), DriverError>> + Send + 'a>> {
            Box::pin(async move { Ok(()) })
        }
        fn navigate_typed<'a>(
            &'a self,
            _url: &'a str,
        ) -> Pin<Box<dyn Future<Output = Result<(), DriverError>> + Send + 'a>> {
            Box::pin(async move { Ok(()) })
        }
        fn scroll_typed<'a>(
            &'a self,
            _direction: &'a str,
        ) -> Pin<Box<dyn Future<Output = Result<(), DriverError>> + Send + 'a>> {
            Box::pin(async move { Ok(()) })
        }
    }

    #[tokio::test]
    async fn scoped_driver_blocks_access_to_other_workspace_tab() {
        let scraper = ScraperDriver::new("https://example.com".into());
        let ctx = WorkspaceContext::new("work".into(), vec!["tab-work-1".into()]);
        let scoped = ScopedPageDriver::new(scraper, "tab-personal-9".into(), ctx);

        let err = scoped.observe().await.unwrap_err();
        assert!(err.contains("not permitted to access tab"));
        assert!(scoped.click(1).await.is_err());
        assert!(scoped.type_text(1, "x").await.is_err());
        assert!(scoped.navigate("https://example.com").await.is_err());
    }

    #[tokio::test]
    async fn scraper_driver_reads_html_and_blocks_click_and_type() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        tokio::spawn(async move {
            if let Ok((mut socket, _)) = listener.accept().await {
                let mut buf = [0u8; 4096];
                let _ = socket.read(&mut buf).await;
                let html = "<html><body><main><h1>Sleep</h1><p>Memory consolidation study.</p><a href='/next'>Next</a></main></body></html>";
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    html.len(),
                    html
                );
                let _ = socket.write_all(resp.as_bytes()).await;
            }
        });

        let driver = ScraperDriver::new(format!("http://{}/", addr));
        let obs = driver.observe().await.unwrap();
        assert!(obs.summary.contains("READ-ONLY FALLBACK"));
        assert!(obs.text_summary.contains("Memory consolidation study."));
        assert_eq!(obs.elements.len(), 1);
        assert!(driver.click(1).await.is_err());
        assert!(driver.type_text(1, "hello").await.is_err());
    }

    #[tokio::test]
    async fn connection_lost_falls_back_to_scraper_and_recovers_and_no_target_does_not_switch() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            if let Ok((mut socket, _)) = listener.accept().await {
                let mut buf = [0u8; 4096];
                let _ = socket.read(&mut buf).await;
                let html = "<html><body><main><p>Fallback content</p></main></body></html>";
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    html.len(),
                    html
                );
                let _ = socket.write_all(resp.as_bytes()).await;
            }
        });

        let url = format!("http://{}/", addr);
        let cdp = FlakyCdp {
            mode: AtomicUsize::new(2), // NoTargetYet
            url: url.clone(),
        };
        let driver = FallbackPageDriver::with_retry_interval(cdp, url, Duration::from_millis(30));

        // NoTargetYet returns Err without switching to fallback
        let err = driver.observe().await.unwrap_err();
        assert!(err.contains("still loading"));
        assert!(!driver.fallback_active.load(Ordering::SeqCst));

        // HandlerDead switches to ScraperDriver
        driver.cdp.mode.store(1, Ordering::SeqCst);
        let obs_fb = driver.observe().await.unwrap();
        assert!(obs_fb.summary.contains("READ-ONLY FALLBACK"));
        assert!(driver.fallback_active.load(Ordering::SeqCst));

        // After retry interval, CDP recovers automatically
        tokio::time::sleep(Duration::from_millis(40)).await;
        driver.cdp.mode.store(0, Ordering::SeqCst);
        let obs_rec = driver.observe().await.unwrap();
        assert!(obs_rec.summary.contains("[CDP ACTIVE]"));
        assert!(!driver.fallback_active.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn scraper_about_blank_and_non_http_return_blank_observation() {
        for raw in ["about:blank", "", "   ", "file:///C:/secret.txt", "javascript:alert(1)"] {
            let driver = ScraperDriver::new(raw.to_string());
            let obs = driver.observe().await.unwrap();
            assert!(obs.summary.contains("Current page is blank"));
            assert!(obs.elements.is_empty());
        }
    }

    #[tokio::test]
    async fn scraper_navigate_from_blank_updates_url_and_notifies_webview() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            if let Ok((mut socket, _)) = listener.accept().await {
                let mut buf = [0u8; 4096];
                let _ = socket.read(&mut buf).await;
                let html = "<html><body><main><p>Navigated page</p></main></body></html>";
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    html.len(),
                    html
                );
                let _ = socket.write_all(resp.as_bytes()).await;
            }
        });

        let navigated_to = Arc::new(std::sync::Mutex::new(None::<String>));
        let nav_clone = Arc::clone(&navigated_to);
        let hook: WebviewNavHook = Arc::new(move |u: &str| {
            *nav_clone.lock().unwrap() = Some(u.to_string());
            Ok(())
        });

        let driver = ScraperDriver::with_navigator("about:blank".into(), Some(hook));
        let blank_obs = driver.observe().await.unwrap();
        assert!(blank_obs.summary.contains("Current page is blank"));

        let target_url = format!("http://{}/", addr);
        driver.navigate(&target_url).await.unwrap();
        assert_eq!(navigated_to.lock().unwrap().as_deref(), Some(target_url.as_str()));

        let obs = driver.observe().await.unwrap();
        assert!(obs.text_summary.contains("Navigated page"));
    }

    #[tokio::test]
    async fn scraper_navigate_invalid_or_non_http_url_returns_err() {
        let driver = ScraperDriver::new("about:blank".into());
        assert!(driver.navigate("not a valid url").await.is_err());
        assert!(driver.navigate("javascript:alert(1)").await.is_err());
        assert!(driver.navigate("file:///C:/Windows/System32").await.is_err());
    }
}
