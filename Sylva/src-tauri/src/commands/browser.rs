use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::bridge::cdp::{HttpJsonTargetSource, TargetSource, DEFAULT_CDP_URL};
use crate::core::agent_types::AgentState;
use crate::core::{normalize_url, UrlPayload};

#[tauri::command]
pub fn close_window<R: Runtime>(app: AppHandle<R>) {
    app.exit(0);
}

#[tauri::command]
pub fn minimize_window<R: Runtime>(app: AppHandle<R>) {
    if let Some(window) = app.get_window("main") {
        window.minimize().unwrap();
    }
}

#[tauri::command]
pub fn maximize_window<R: Runtime>(app: AppHandle<R>) {
    if let Some(window) = app.get_window("main") {
        if window.is_maximized().unwrap() {
            window.unmaximize().unwrap();
        } else {
            window.maximize().unwrap();
        }
    }
}
#[tauri::command]
pub fn get_webview_url<R: tauri::Runtime>(app: tauri::AppHandle<R>, tab_id: String) -> Result<String, String> {
    let webview = app.get_webview(&tab_id).ok_or("Tab not found")?;
    webview.url().map(|u| u.as_str().to_string()).map_err(|e| e.to_string())
}
#[tauri::command]
pub async fn create_tab<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    tab_id: String,
    url: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
) -> Result<(), String> {
    let window = app.get_window("main").ok_or("Main window not found")?;

    let final_url = normalize_url(&url);

    let parsed_url = final_url
        .parse()
        .map_err(|e| format!("Invalid URL: {}", e))?;
    let init_script = r#"
        window.addEventListener('keydown', (e) => {
            const isMod = e.metaKey || e.ctrlKey;
            const isAlt = e.altKey;
            let shortcut = null;

            if (isMod && e.key.toLowerCase() === 't') shortcut = 'new-tab';
            else if (isMod && e.key.toLowerCase() === 'w') shortcut = 'close-tab';
            else if (isMod && e.key.toLowerCase() === 's' && !e.shiftKey) shortcut = 'toggle-sidebar';
            else if (isMod && e.shiftKey && e.key.toLowerCase() === 's') shortcut = 'toggle-split';
            else if (isMod && e.key.toLowerCase() === 'l') shortcut = 'focus-url';
            else if (isAlt && /^[1-9]$/.test(e.key)) shortcut = `space-${e.key}`;
            else if (isMod && /^[1-9]$/.test(e.key)) shortcut = `tab-${e.key}`;

            if (shortcut) {
                e.preventDefault();
                e.stopPropagation();
                const tauriInvoke = window.__TAURI_INTERNALS__?.invoke || window.__TAURI__?.core?.invoke;
                if (tauriInvoke) {
                    tauriInvoke('forward_browser_shortcut', { shortcut });
                }
            }
        }, { capture: true });

        // Intercept target="_blank" links and force them to open in the current tab
        // Tauri v2 webviews drop target="_blank" navigations by default
        window.addEventListener('click', (e) => {
            const target = e.target.closest('a');
            if (target && target.getAttribute('target') === '_blank') {
                target.removeAttribute('target');
            }
        }, { capture: true });
    "#;
    let sylva_shield = r#"
        (function() {
            const blockList = [
                'googleadservices.com', 'doubleclick.net', 'adservice.google',
                'googlesyndication.com', 'taboola.com', 'outbrain.com',
                'criteo.com', 'amazon-adsystem.com', 'adnxs.com',
                'moatads.com', 'adform.net', 'ads-twitter.com',
                'facebook.com/tr', 'analytics.twitter.com', 'scorecardresearch.com',
                'adsafeprotected.com', 'connect.facebook.net', 'google-analytics.com'
            ];

            function isBlocked(url) {
                if (!url) return false;
                let urlStr = typeof url === 'string' ? url : url.toString();
                return blockList.some(domain => urlStr.includes(domain));
            }
            const origFetch = window.fetch;
            window.fetch = async function(...args) {
                if (isBlocked(args[0])) {
                    console.log(' Sylva Shield blocked fetch:', args[0]);
                    return new Response('Blocked by Sylva', { status: 403, statusText: 'Forbidden' });
                }
                return origFetch.apply(this, args);
            };
            const origOpen = XMLHttpRequest.prototype.open;
            XMLHttpRequest.prototype.open = function(method, url, ...rest) {
                if (isBlocked(url)) {
                    console.log(' Sylva Shield blocked XHR:', url);
                    this.send = function() {}; // Hijack send to do nothing
                    return;
                }
                return origOpen.apply(this, [method, url, ...rest]);
            };

            const injectCosmeticBlocker = () => {
                if (document.getElementById('sylva-shield-css')) return;
                const style = document.createElement('style');
                style.id = 'sylva-shield-css';
                style.innerHTML = `
                    .ad, .ads, .advert, .advertisement, .ad-container, .ad-wrapper,
                    [class*="ad-"], [id*="ad-"], [class*="ads-"],
                    [id^="div-gpt-ad"], iframe[name^="google_ads_iframe"],
                    .taboola, .outbrain, #taboola-widget,
                    .sponsored-posts, .promoted-tweet, .native-ad, .video-ads {
                        display: none !important;
                        height: 0 !important;
                        width: 0 !important;
                        pointer-events: none !important;
                        visibility: hidden !important;
                    }
                `;
                (document.head || document.documentElement).appendChild(style);
            };
            injectCosmeticBlocker();
            document.addEventListener('DOMContentLoaded', injectCosmeticBlocker);
        })();
    "#;

    let youtube_shield = r#"
        (function() {
            // Only run this script if we are actually on YouTube
            if (!window.location.hostname.includes('youtube.com')) return;

            console.log(' Sylva YouTube Shield Active');

            const skipAds = () => {
                const video = document.querySelector('video');
                if (!video) return;
                const adShowing = document.querySelector('.ad-showing');
                if (adShowing) {
                    // Fast-forward the ad to the very end instantly
                    if (Number.isFinite(video.duration) && video.duration > 0) {
                        video.currentTime = video.duration - 0.1;
                    }
                    
                    const skipButtons = document.querySelectorAll('.ytp-ad-skip-button, .ytp-ad-skip-button-modern, .ytp-skip-ad-button');
                    skipButtons.forEach(btn => {
                        if (btn) btn.click();
                    });
                }
                const staticAds = document.querySelectorAll('ytd-ad-slot-renderer, .ytp-ad-overlay-container, ytd-banner-promo-renderer');
                staticAds.forEach(ad => ad.remove());
            };
            setInterval(skipAds, 500);
        })();
    "#;

    let app_handle = app.clone();
    let tab_id_clone = tab_id.clone();

    if let Some(agent_state) = app.try_state::<std::sync::Arc<AgentState>>() {
        let cdp_url = std::env::var("SYLVA_CDP_URL")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_CDP_URL.to_string());
        let source = HttpJsonTargetSource::new(cdp_url);
        if let Ok(targets) = source.list_targets().await {
            agent_state.cdp_registry.record_snapshot(&tab_id, &targets);
        }
    }

    let builder = tauri::WebviewBuilder::new(&tab_id, tauri::WebviewUrl::External(parsed_url))
        .initialization_script(init_script)
        .initialization_script(sylva_shield) 
        .initialization_script(youtube_shield) 
        .on_navigation(move |nav_url: &tauri::Url| {
            let _ = app_handle.emit("url-changed", UrlPayload {
                tab_id: tab_id_clone.clone(),
                url: nav_url.as_str().to_string(),
            });
            true 
        });

    let child_webview = window
        .add_child(
            builder,
            tauri::LogicalPosition::new(x, y),
            tauri::LogicalSize::new(width, height),
        )
        .map_err(|e| format!("Failed to create child webview: {}", e))?;

    let _ = child_webview.show();
    let _ = child_webview.set_focus();
    
    Ok(())
}
#[tauri::command]
pub fn resize_tab<R: Runtime>(
    app: AppHandle<R>,
    tab_id: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
) -> Result<(), String> {
    let webview = app.get_webview(&tab_id).ok_or("Tab not found")?;
    webview
        .set_position(tauri::LogicalPosition::new(x, y))
        .map_err(|e| e.to_string())?;
    webview
        .set_size(tauri::LogicalSize::new(width, height))
        .map_err(|e| e.to_string())?;
    Ok(()) 
}

#[tauri::command]
pub fn update_tab_bounds<R: Runtime>(
    app: AppHandle<R>,
    tab_id: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
) -> Result<(), String> {
    let webview = app.get_webview(&tab_id).ok_or("Tab not found")?;
    let _ = webview.set_position(tauri::Position::Logical(tauri::LogicalPosition::new(x, y)));
    let _ = webview.set_size(tauri::Size::Logical(tauri::LogicalSize::new(width, height)));
    Ok(())
}

#[tauri::command]
pub fn show_tab<R: Runtime>(app: AppHandle<R>, tab_id: String) -> Result<(), String> {
    let webview = app.get_webview(&tab_id).ok_or("Tab not found")?;
    webview.show().map_err(|e| e.to_string())?;
    webview.set_focus().map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub fn hide_tab<R: Runtime>(app: AppHandle<R>, tab_id: String) -> Result<(), String> {
    let webview = app.get_webview(&tab_id).ok_or("Tab not found")?;
    webview.hide().map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub fn destroy_tab<R: Runtime>(app: AppHandle<R>, tab_id: String) -> Result<(), String> {
    let webview = app.get_webview(&tab_id).ok_or("Tab not found")?;
    webview.close().map_err(|e| e.to_string())?;
    Ok(())
}



#[tauri::command]
pub fn transform_page<R: Runtime>(app: AppHandle<R>, tab_id: String) -> Result<(), String> {
    let webview = app.get_webview(&tab_id).ok_or("Tab not found")?;

    let js = r#"
(function() {
    if (document.getElementById('__sylva_reader__')) return;
    function getTitle() {
        const og = document.querySelector('meta[property="og:title"]');
        if (og) return og.getAttribute('content');
        const h1 = document.querySelector('h1');
        if (h1) return h1.innerText.trim();
        return document.title;
    }

    function getDomain() {
        try { return new URL(window.location.href).hostname.replace('www.', ''); }
        catch(e) { return window.location.hostname; }
    }
    function findMainContent() {
        const selectors = ['article', '[role="main"]', 'main', '.post-content',
            '.article-body', '.entry-content', '.content', '#content',
            '.main-content', '#main-content', '#bodyContent', '.mw-content-ltr'];
        for (const sel of selectors) {
            const el = document.querySelector(sel);
            if (el && el.innerText && el.innerText.trim().length > 300) return el;
        }
        return document.body;
    }
    function extractHeadings(root) {
        const headings = [];
        root.querySelectorAll('h2, h3').forEach((el, i) => {
            const text = el.innerText.trim();
            if (!text || text.length < 2) return;
            // Skip noisy headings
            const skip = ['references', 'see also', 'external links', 'notes', 'footnotes', 'bibliography'];
            if (skip.some(s => text.toLowerCase().includes(s))) return;
            const id = '__sylva_h_' + i;
            el.setAttribute('data-sylva-id', id);
            headings.push({ text, level: el.tagName, id });
        });
        return headings;
    }
    function extractInfobox(root) {
        const candidates = [
            '.infobox', '.infobox-table', 'table.infobox',
            '[class*="infobox"]', '[class*="info-box"]',
            '.summary-table', '.article-summary', '.factbox',
            'table.wikitable:first-of-type', '.sidebar', '.toc-table'
        ];
        for (const sel of candidates) {
            const el = root.querySelector(sel);
            if (el) return el.cloneNode(true);
        }
        const tables = root.querySelectorAll('table');
        for (const t of tables) {
            const rows = t.querySelectorAll('tr');
            if (rows.length >= 3 && rows.length <= 20) {
                let twoCol = true;
                rows.forEach(r => { if (r.querySelectorAll('td,th').length > 3) twoCol = false; });
                if (twoCol) return t.cloneNode(true);
            }
        }
        return null;
    }

    
    function extractSidebarCards(root) {
        const cards = [];
        const sections = root.querySelectorAll('section, .section, [class*="section"]');
                const headings = root.querySelectorAll('h2, h3');
        headings.forEach(h => {
            const text = h.innerText.trim();
            if (text.length < 2) return;
            const skip = ['references', 'external links', 'notes', 'footnotes', 'bibliography', 'see also'];
            if (skip.some(s => text.toLowerCase() === s)) return;
            let img = null;
            let sibling = h.nextElementSibling;
            for (let i = 0; i < 5 && sibling; i++) {
                const found = sibling.querySelector('img');
                if (found && found.naturalWidth !== 1) { img = found; break; }
                if (sibling.tagName === 'IMG') { img = sibling; break; }
                sibling = sibling.nextElementSibling;
            }
            let para = '';
            sibling = h.nextElementSibling;
            for (let i = 0; i < 6 && sibling; i++) {
                if (sibling.tagName === 'P' && sibling.innerText.trim().length > 60) {
                    para = sibling.innerText.trim();
                    break;
                }
                sibling = sibling.nextElementSibling;
            }

            if (para.length > 60 && cards.length < 4) {
                cards.push({
                    title: text,
                    imgSrc: img ? (img.src || img.getAttribute('src')) : null,
                    text: para.slice(0, 220) + (para.length > 220 ? '...' : '')
                });
            }
        });
        return cards.slice(0, 4);
    }
    function buildCleanBody(root) {
        const clone = root.cloneNode(true);
        const noiseSelectors = [
            'script', 'style', 'noscript', 'iframe',
            'nav', 'header', 'footer', 'aside',
            '.sidebar', '.side-bar', '#sidebar',
            '.advertisement', '.ads', '.ad-container', '.ad-wrapper',
            '[class*="advert"]', '[class*="banner"]',
            '.cookie', '.cookie-banner', '.cookie-notice',
            '.popup', '.modal', '.overlay',
            '.social-share', '.share-buttons',
            '.related-posts', '.recommended',
            '.newsletter', '.subscribe',
            '.comment', '.comments', '#comments',
            '[role="complementary"]', '[role="banner"]', '[role="navigation"]',
            '.infobox', '[class*="infobox"]', '.toc', '#toc',
            '.mw-editsection', '.reference', '.reflist',
            'table.infobox', '[class*="info-box"]', '.sidebar',
            '.hatnote', '.navbox', '.navbox-group',
        ];
        noiseSelectors.forEach(sel => {
            try { clone.querySelectorAll(sel).forEach(el => el.remove()); } catch(e) {}
        });
        return clone;
    }
    const mainContent = findMainContent();
    const title = getTitle();
    const domain = getDomain();
    const headings = extractHeadings(mainContent);
    const infoboxNode = extractInfobox(mainContent);
    const sidebarCards = extractSidebarCards(mainContent);
    const cleanBody = buildCleanBody(mainContent);
    function parseInfoboxRows(node) {
        if (!node) return [];
        const rows = [];
        node.querySelectorAll('tr').forEach(tr => {
            const cells = tr.querySelectorAll('th, td');
            if (cells.length >= 2) {
                const label = cells[0].innerText.trim();
                const value = cells[cells.length - 1].innerText.trim();
                if (label && value && label.length < 60 && value.length < 120) {
                    rows.push({ label, value });
                }
            }
        });
        return rows.slice(0, 12);
    }

    const infoRows = parseInfoboxRows(infoboxNode);
    const style = document.createElement('style');
    style.id = '__sylva_style__';
    style.textContent = `
        *, *::before, *::after { box-sizing: border-box; margin: 0; padding: 0; }

        html, body {
            background: #f5f4f0 !important;
            color: #1a1a1a !important;
            font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', system-ui, sans-serif !important;
            font-size: 16px !important;
            line-height: 1.6 !important;
            height: auto !important;
            overflow-x: hidden !important;
        }

        /* â”€â”€ Top Toolbar â”€â”€ */
        #__sylva_toolbar__ {
            position: fixed;
            top: 0; left: 0; right: 0;
            height: 52px;
            background: rgba(250,249,246,0.92);
            backdrop-filter: blur(12px);
            border-bottom: 1px solid #e2e0da;
            display: flex;
            align-items: center;
            padding: 0 20px;
            z-index: 999999;
            gap: 0;
        }

        #__sylva_toolbar__ .tb-brand {
            display: flex;
            align-items: center;
            gap: 9px;
            font-size: 13px;
            font-weight: 500;
            color: #1a1a1a;
            margin-right: auto;
        }

        #__sylva_toolbar__ .tb-brand-icon {
            width: 22px; height: 22px;
            background: #1a1a1a;
            border-radius: 5px;
            display: flex; align-items: center; justify-content: center;
        }

        #__sylva_toolbar__ .tb-brand-icon svg { display: block; }

        #__sylva_toolbar__ .tb-divider {
            width: 1px; height: 22px;
            background: #d8d6d0;
            margin: 0 14px;
        }

        #__sylva_toolbar__ .tb-group {
            display: flex;
            align-items: center;
            gap: 4px;
        }

        #__sylva_toolbar__ .tb-btn {
            display: flex;
            align-items: center;
            gap: 6px;
            padding: 6px 12px;
            background: transparent;
            border: none;
            border-radius: 8px;
            font-size: 13px;
            color: #444;
            cursor: pointer;
            transition: background 0.15s;
            white-space: nowrap;
        }

        #__sylva_toolbar__ .tb-btn:hover { background: rgba(0,0,0,0.06); }
        #__sylva_toolbar__ .tb-btn svg { flex-shrink: 0; }

        #__sylva_toolbar__ .tb-btn-close {
            width: 32px; height: 32px;
            padding: 0;
            border-radius: 50%;
            justify-content: center;
            margin-left: 8px;
        }

        #__sylva_toolbar__ .tb-btn-close:hover { background: rgba(0,0,0,0.08); }

        /* â”€â”€ Main Layout â”€â”€ */
        #__sylva_reader__ {
            display: grid;
            grid-template-columns: 220px 1fr 300px;
            grid-template-rows: auto;
            gap: 0;
            max-width: 1400px;
            margin: 52px auto 0 auto;
            min-height: calc(100vh - 52px);
            background: #f5f4f0;
        }

        /* â”€â”€ Left TOC â”€â”€ */
        #__sylva_toc__ {
            padding: 32px 20px 40px 28px;
            position: sticky;
            top: 52px;
            height: calc(100vh - 52px);
            overflow-y: auto;
            border-right: 1px solid #e2e0da;
            background: #f5f4f0;
        }

        #__sylva_toc__ .toc-label {
            font-size: 11px;
            font-weight: 600;
            letter-spacing: 0.08em;
            color: #888;
            text-transform: uppercase;
            margin-bottom: 16px;
        }

        #__sylva_toc__ .toc-item {
            display: flex;
            align-items: center;
            gap: 10px;
            padding: 8px 10px;
            border-radius: 8px;
            font-size: 13px;
            color: #555;
            cursor: pointer;
            text-decoration: none;
            transition: all 0.15s;
            border-left: 2px solid transparent;
            margin-bottom: 2px;
        }

        #__sylva_toc__ .toc-item:hover {
            background: rgba(0,0,0,0.05);
            color: #1a1a1a;
        }

        #__sylva_toc__ .toc-item.active {
            background: rgba(0,0,0,0.06);
            color: #1a1a1a;
            font-weight: 500;
            border-left: 2px solid #1a1a1a;
        }

        #__sylva_toc__ .toc-item svg {
            flex-shrink: 0;
            opacity: 0.45;
        }

        #__sylva_toc__ .toc-item.h3 { padding-left: 24px; font-size: 12px; }

        /* â”€â”€ Center Article â”€â”€ */
        #__sylva_article__ {
            padding: 36px 48px 80px 48px;
            background: #ffffff;
            border-right: 1px solid #e2e0da;
            min-width: 0;
        }

        #__sylva_article__ .__sylva_art_title__ {
            font-size: 42px;
            font-weight: 700;
            line-height: 1.15;
            color: #1a1a1a;
            margin-bottom: 20px;
            letter-spacing: -0.02em;
        }

        #__sylva_article__ .__sylva_meta__ {
            font-size: 12px;
            color: #999;
            letter-spacing: 0.08em;
            text-transform: uppercase;
            margin-bottom: 28px;
            padding-bottom: 20px;
            border-bottom: 1px solid #ece9e3;
        }

        #__sylva_article__ p {
            font-size: 16px !important;
            line-height: 1.75 !important;
            color: #2c2c2c !important;
            margin: 0 0 1.2em !important;
        }

        #__sylva_article__ h2 {
            font-size: 20px !important;
            font-weight: 600 !important;
            color: #1a1a1a !important;
            margin: 2.2em 0 0.6em !important;
            padding-bottom: 8px !important;
            border-bottom: 1px solid #ece9e3 !important;
        }

        #__sylva_article__ h3 {
            font-size: 16px !important;
            font-weight: 600 !important;
            color: #1a1a1a !important;
            margin: 1.8em 0 0.5em !important;
        }

        #__sylva_article__ h4 {
            font-size: 14px !important;
            font-weight: 600 !important;
            color: #1a1a1a !important;
            margin: 1.4em 0 0.4em !important;
        }

        #__sylva_article__ a {
            color: #2563EB !important;
            text-decoration: none !important;
            border-bottom: 1px solid rgba(37,99,235,0.25) !important;
        }

        #__sylva_article__ a:hover {
            border-bottom-color: rgba(37,99,235,0.8) !important;
        }

        #__sylva_article__ img {
            max-width: 100% !important;
            height: auto !important;
            border-radius: 8px !important;
            margin: 1.5em 0 !important;
            display: block !important;
        }

        /* Inline image + text layout (like the screenshot) */
        #__sylva_article__ .sylva-section-block {
            display: flex;
            gap: 20px;
            align-items: flex-start;
            margin: 0 0 1.5em !important;
            padding: 20px !important;
            background: #f9f8f5 !important;
            border-radius: 10px !important;
            border: 1px solid #ece9e3 !important;
        }

        #__sylva_article__ .sylva-section-block img {
            width: 130px !important;
            height: 100px !important;
            object-fit: cover !important;
            border-radius: 6px !important;
            flex-shrink: 0 !important;
            margin: 0 !important;
        }

        #__sylva_article__ .sylva-section-block .sylva-section-text {
            flex: 1;
            font-size: 14px !important;
            line-height: 1.65 !important;
            color: #444 !important;
        }

        #__sylva_article__ blockquote {
            border-left: 3px solid #2563EB !important;
            margin: 1.5em 0 !important;
            padding: 0.75em 0 0.75em 1.5em !important;
            color: #555 !important;
            font-style: italic !important;
            background: #f0f4ff !important;
            border-radius: 0 8px 8px 0 !important;
        }

        #__sylva_article__ pre, #__sylva_article__ code {
            font-family: 'JetBrains Mono', 'Fira Code', monospace !important;
            font-size: 13px !important;
            background: #f4f4f2 !important;
            border: 1px solid #e2e0da !important;
            border-radius: 6px !important;
        }

        #__sylva_article__ pre { padding: 1em !important; overflow-x: auto !important; }
        #__sylva_article__ code { padding: 0.15em 0.4em !important; }

        #__sylva_article__ ul, #__sylva_article__ ol {
            padding-left: 1.5em !important;
            margin: 0 0 1.2em !important;
        }

        #__sylva_article__ li {
            margin-bottom: 0.4em !important;
            color: #2c2c2c !important;
            font-size: 15px !important;
        }

        #__sylva_article__ table {
            width: 100% !important;
            border-collapse: collapse !important;
            margin: 1.5em 0 !important;
            font-size: 14px !important;
        }

        #__sylva_article__ th, #__sylva_article__ td {
            padding: 0.6em 0.8em !important;
            border: 1px solid #e2e0da !important;
            text-align: left !important;
        }

        #__sylva_article__ th {
            background: #f4f3ef !important;
            font-weight: 600 !important;
        }

        /* See Also section */
        #__sylva_article__ .sylva-see-also {
            margin-top: 2em;
            padding: 20px;
            background: #f9f8f5;
            border-radius: 10px;
            border: 1px solid #ece9e3;
        }

        #__sylva_article__ .sylva-see-also h3 {
            font-size: 14px !important;
            font-weight: 600 !important;
            color: #888 !important;
            text-transform: uppercase !important;
            letter-spacing: 0.08em !important;
            margin: 0 0 14px !important;
            border: none !important;
        }

        #__sylva_article__ .sylva-see-also .sa-tags {
            display: flex;
            flex-wrap: wrap;
            gap: 8px;
        }

        #__sylva_article__ .sylva-see-also .sa-tag {
            padding: 6px 14px;
            background: #fff;
            border: 1px solid #e2e0da;
            border-radius: 20px;
            font-size: 13px;
            color: #444;
            cursor: pointer;
            transition: all 0.15s;
        }

        #__sylva_article__ .sylva-see-also .sa-tag:hover {
            background: #1a1a1a;
            color: #fff;
            border-color: #1a1a1a;
        }

        /* â”€â”€ Right Sidebar â”€â”€ */
        #__sylva_sidebar__ {
            padding: 28px 24px 40px 24px;
            position: sticky;
            top: 52px;
            height: calc(100vh - 52px);
            overflow-y: auto;
            background: #f5f4f0;
        }

        .sylva-info-card {
            background: #ffffff;
            border: 1px solid #e2e0da;
            border-radius: 12px;
            overflow: hidden;
            margin-bottom: 16px;
        }

        .sylva-info-card .card-heading {
            font-size: 16px;
            font-weight: 600;
            color: #1a1a1a;
            padding: 16px 18px 12px;
            border-bottom: 1px solid #ece9e3;
        }

        /* Quick Facts table */
        .sylva-facts-table {
            width: 100%;
            border-collapse: collapse;
        }

        .sylva-facts-table tr {
            border-bottom: 1px solid #f0ede8;
        }

        .sylva-facts-table tr:last-child { border-bottom: none; }

        .sylva-facts-table td {
            padding: 10px 18px;
            font-size: 13px;
            vertical-align: top;
        }

        .sylva-facts-table .fact-label {
            color: #888;
            width: 45%;
            display: flex;
            align-items: center;
            gap: 8px;
        }

        .sylva-facts-table .fact-label svg { flex-shrink: 0; opacity: 0.5; }

        .sylva-facts-table .fact-value {
            color: #1a1a1a;
            font-weight: 400;
        }

        /* Info Section Card */
        .sylva-section-card {
            background: #ffffff;
            border: 1px solid #e2e0da;
            border-radius: 12px;
            overflow: hidden;
            margin-bottom: 16px;
        }

        .sylva-section-card .sc-heading {
            font-size: 16px;
            font-weight: 600;
            color: #1a1a1a;
            padding: 14px 16px 10px;
        }

        .sylva-section-card .sc-img {
            width: 100%;
            height: 130px;
            object-fit: cover;
            display: block;
        }

        .sylva-section-card .sc-text {
            font-size: 12.5px;
            color: #555;
            line-height: 1.6;
            padding: 12px 16px 16px;
        }
    `;
    const toolbar = document.createElement('div');
    toolbar.id = '__sylva_toolbar__';
    toolbar.innerHTML = `
        <div class="tb-brand">
            <div class="tb-brand-icon">
                <svg width="12" height="12" viewBox="0 0 12 12" fill="none">
                    <path d="M6 1L11 10H1L6 1Z" fill="white"/>
                </svg>
            </div>
            Sylva Mode
        </div>
        <div class="tb-group">
            <button class="tb-btn" id="__sylva_textsize__">
                <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><text x="2" y="16" font-size="11" fill="currentColor" stroke="none" font-family="sans-serif" font-weight="600">Aa</text></svg>
                Text Size
                <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><polyline points="6 9 12 15 18 9"/></svg>
            </button>
            <button class="tb-btn" id="__sylva_theme_btn__">
                <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M21 12.79A9 9 0 1 1 11.21 3 7 7 0 0 0 21 12.79z"/></svg>
                Theme
                <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><polyline points="6 9 12 15 18 9"/></svg>
            </button>
        </div>
        <div class="tb-divider"></div>
        <div class="tb-group">
            <button class="tb-btn" id="__sylva_save__">
                <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M19 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h11l5 5v11a2 2 0 0 1-2 2z"/><polyline points="17 21 17 13 7 13 7 21"/><polyline points="7 3 7 8 15 8"/></svg>
                Save
            </button>
            <button class="tb-btn" id="__sylva_share__">
                <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><circle cx="18" cy="5" r="3"/><circle cx="6" cy="12" r="3"/><circle cx="18" cy="19" r="3"/><line x1="8.59" y1="13.51" x2="15.42" y2="17.49"/><line x1="15.41" y1="6.51" x2="8.59" y2="10.49"/></svg>
                Share
            </button>
            <button class="tb-btn" id="__sylva_print__">
                <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><polyline points="6 9 6 2 18 2 18 9"/><path d="M6 18H4a2 2 0 0 1-2-2v-5a2 2 0 0 1 2-2h16a2 2 0 0 1 2 2v5a2 2 0 0 1-2 2h-2"/><rect x="6" y="14" width="12" height="8"/></svg>
            </button>
        </div>
        <div class="tb-divider"></div>
        <button class="tb-btn tb-btn-close" id="__sylva_exit__" title="Exit Sylva mode">
            <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5"><line x1="18" y1="6" x2="6" y2="18"/><line x1="6" y1="6" x2="18" y2="18"/></svg>
        </button>
    `;
    const tocIconMap = {
        'Overview':     '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><rect x="3" y="3" width="7" height="7"/><rect x="14" y="3" width="7" height="7"/><rect x="14" y="14" width="7" height="7"/><rect x="3" y="14" width="7" height="7"/></svg>',
        'History':      '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><circle cx="12" cy="12" r="10"/><polyline points="12 6 12 12 16 14"/></svg>',
        'Geography':    '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><circle cx="12" cy="12" r="10"/><line x1="2" y1="12" x2="22" y2="12"/><path d="M12 2a15.3 15.3 0 0 1 4 10 15.3 15.3 0 0 1-4 10 15.3 15.3 0 0 1-4-10 15.3 15.3 0 0 1 4-10z"/></svg>',
        'Culture':      '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M17 21v-2a4 4 0 0 0-4-4H5a4 4 0 0 0-4 4v2"/><circle cx="9" cy="7" r="4"/><path d="M23 21v-2a4 4 0 0 0-3-3.87"/><path d="M16 3.13a4 4 0 0 1 0 7.75"/></svg>',
        'Economy':      '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><line x1="12" y1="1" x2="12" y2="23"/><path d="M17 5H9.5a3.5 3.5 0 0 0 0 7h5a3.5 3.5 0 0 1 0 7H6"/></svg>',
        'Government':   '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><line x1="3" y1="22" x2="21" y2="22"/><line x1="6" y1="18" x2="6" y2="11"/><line x1="10" y1="18" x2="10" y2="11"/><line x1="14" y1="18" x2="14" y2="11"/><line x1="18" y1="18" x2="18" y2="11"/><polygon points="12 2 20 7 4 7"/></svg>',
        'Demographics': '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M17 21v-2a4 4 0 0 0-4-4H5a4 4 0 0 0-4 4v2"/><circle cx="9" cy="7" r="4"/></svg>',
        'See also':     '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6"/><polyline points="15 3 21 3 21 9"/><line x1="10" y1="14" x2="21" y2="3"/></svg>',
        'References':   '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M4 19.5A2.5 2.5 0 0 1 6.5 17H20"/><path d="M6.5 2H20v20H6.5A2.5 2.5 0 0 1 4 19.5v-15A2.5 2.5 0 0 1 6.5 2z"/></svg>',
    };

    function getTocIcon(label) {
        for (const [key, icon] of Object.entries(tocIconMap)) {
            if (label.toLowerCase().includes(key.toLowerCase())) return icon;
        }
        return '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><line x1="8" y1="6" x2="21" y2="6"/><line x1="8" y1="12" x2="21" y2="12"/><line x1="8" y1="18" x2="21" y2="18"/><line x1="3" y1="6" x2="3.01" y2="6"/><line x1="3" y1="12" x2="3.01" y2="12"/><line x1="3" y1="18" x2="3.01" y2="18"/></svg>';
    }

    const toc = document.createElement('div');
    toc.id = '__sylva_toc__';
    toc.innerHTML = `<div class="toc-label">On this page</div>`;

    headings.forEach((h, i) => {
        const a = document.createElement('div');
        a.className = 'toc-item' + (h.level === 'H3' ? ' h3' : '') + (i === 0 ? ' active' : '');
        a.innerHTML = getTocIcon(h.text) + `<span>${h.text}</span>`;
        a.addEventListener('click', () => {
            const target = document.querySelector(`[data-sylva-id="${h.id}"]`);
            if (target) target.scrollIntoView({ behavior: 'smooth', block: 'start' });
            document.querySelectorAll('.toc-item').forEach(x => x.classList.remove('active'));
            a.classList.add('active');
        });
        toc.appendChild(a);
    });
    const article = document.createElement('div');
    article.id = '__sylva_article__';

    const artMeta = document.createElement('div');
    artMeta.className = '__sylva_meta__';
    artMeta.textContent = domain.toUpperCase();
    article.appendChild(artMeta);

    const artTitle = document.createElement('h1');
    artTitle.className = '__sylva_art_title__';
    artTitle.textContent = title;
    article.appendChild(artTitle);
    function reprocessContent(root, container) {
        const children = Array.from(root.childNodes);
        let i = 0;
        while (i < children.length) {
            const node = children[i];
            if (node.nodeType === Node.TEXT_NODE) {
                container.appendChild(node.cloneNode(true));
                i++; continue;
            }
            if (node.nodeType !== Node.ELEMENT_NODE) { i++; continue; }

            const tag = node.tagName;
            if (tag === 'H2' || tag === 'H3') {
                const hClone = node.cloneNode(true);
                // Restore sylva id
                const sylvaId = node.getAttribute('data-sylva-id');
                if (sylvaId) hClone.setAttribute('id', sylvaId);
                container.appendChild(hClone);
                i++;
                let imgNode = null;
                let paraNode = null;
                let j = i;
                while (j < children.length && j < i + 4) {
                    const next = children[j];
                    if (!next || next.nodeType !== Node.ELEMENT_NODE) { j++; break; }
                    const t = next.tagName;
                    if (t === 'H2' || t === 'H3' || t === 'H4') break;
                    if (!imgNode) {
                        const img = next.querySelector ? next.querySelector('img') : null;
                        if (img || t === 'IMG') { imgNode = img || next; }
                    }
                    if (!paraNode && t === 'P' && next.innerText && next.innerText.trim().length > 60) {
                        paraNode = next;
                    }
                    j++;
                }

                if (imgNode && paraNode) {
                    const block = document.createElement('div');
                    block.className = 'sylva-section-block';
                    const imgEl = document.createElement('img');
                    imgEl.src = imgNode.src || imgNode.getAttribute('src') || '';
                    imgEl.alt = imgNode.alt || '';
                    block.appendChild(imgEl);
                    const textDiv = document.createElement('div');
                    textDiv.className = 'sylva-section-text';
                    textDiv.textContent = paraNode.innerText.trim().slice(0, 300);
                    block.appendChild(textDiv);
                    container.appendChild(block);
                    // Skip consumed nodes
                    i = j;
                } else {
                    // Append normally up to next h2
                }
                continue;
            }

            // Skip giant tables already used as infobox
            if (tag === 'TABLE') { i++; continue; }

            container.appendChild(node.cloneNode(true));
            i++;
        }
    }

    reprocessContent(cleanBody, article);
    const seeAlsoLinks = [];
    mainContent.querySelectorAll('a[href]').forEach(a => {
        const text = a.innerText.trim();
        if (text.length > 2 && text.length < 40 && !text.startsWith('http') && !text.match(/^\d/)) {
            if (!seeAlsoLinks.includes(text) && seeAlsoLinks.length < 8) seeAlsoLinks.push(text);
        }
    });
    if (seeAlsoLinks.length > 3) {
        const sa = document.createElement('div');
        sa.className = 'sylva-see-also';
        sa.innerHTML = `<h3>See Also</h3><div class="sa-tags">${seeAlsoLinks.map(t => `<span class="sa-tag">${t}</span>`).join('')}</div>`;
        article.appendChild(sa);
    }
    const sidebar = document.createElement('div');
    sidebar.id = '__sylva_sidebar__';

    // Quick Facts card
    if (infoRows.length > 0) {
        const factCard = document.createElement('div');
        factCard.className = 'sylva-info-card';
        factCard.innerHTML = `<div class="card-heading">Quick Facts</div>`;
        const table = document.createElement('table');
        table.className = 'sylva-facts-table';
        infoRows.forEach(row => {
            const tr = document.createElement('tr');
            tr.innerHTML = `
                <td class="fact-label">
                    <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><rect x="3" y="3" width="18" height="18" rx="2" ry="2"/></svg>
                    ${row.label}
                </td>
                <td class="fact-value">${row.value}</td>
            `;
            table.appendChild(tr);
        });
        factCard.appendChild(table);
        sidebar.appendChild(factCard);
    }
    sidebarCards.forEach(card => {
        const cardEl = document.createElement('div');
        cardEl.className = 'sylva-section-card';
        let html = `<div class="sc-heading">${card.title}</div>`;
        if (card.imgSrc) {
            html += `<img class="sc-img" src="${card.imgSrc}" alt="${card.title}" onerror="this.style.display='none'">`;
        }
        html += `<div class="sc-text">${card.text}</div>`;
        cardEl.innerHTML = html;
        sidebar.appendChild(cardEl);
    });
    const reader = document.createElement('div');
    reader.id = '__sylva_reader__';
    reader.appendChild(toc);
    reader.appendChild(article);
    reader.appendChild(sidebar);

    window.__sylva_original_body__ = document.body.innerHTML;
    window.__sylva_original_styles__ = [];
    document.querySelectorAll('link[rel="stylesheet"], style:not(#__sylva_style__)').forEach(el => {
        window.__sylva_original_styles__.push({ el, parent: el.parentNode, nextSibling: el.nextSibling });
        el.remove();
    });

    document.head.appendChild(style);
    document.body.innerHTML = '';
    document.body.appendChild(toolbar);
    document.body.appendChild(reader);

    let fontSize = 16;
    let darkMode = false;

    document.getElementById('__sylva_textsize__').addEventListener('click', () => {
        const sizes = [14, 16, 18, 20];
        const idx = sizes.indexOf(fontSize);
        fontSize = sizes[(idx + 1) % sizes.length];
        document.getElementById('__sylva_article__').style.fontSize = fontSize + 'px';
    });

    document.getElementById('__sylva_theme_btn__').addEventListener('click', () => {
        darkMode = !darkMode;
        if (darkMode) {
            document.body.style.background = '#111';
            document.getElementById('__sylva_toolbar__').style.background = 'rgba(17,17,17,0.92)';
            document.getElementById('__sylva_toolbar__').style.borderBottomColor = '#2a2a2a';
            document.getElementById('__sylva_article__').style.background = '#1a1a1a';
            document.getElementById('__sylva_article__').style.color = '#e0e0e0';
            document.getElementById('__sylva_toc__').style.background = '#111';
            document.getElementById('__sylva_sidebar__').style.background = '#111';
            document.getElementById('__sylva_reader__').style.background = '#111';
        } else {
            document.body.style.background = '#f5f4f0';
            document.getElementById('__sylva_toolbar__').style.background = 'rgba(250,249,246,0.92)';
            document.getElementById('__sylva_toolbar__').style.borderBottomColor = '#e2e0da';
            document.getElementById('__sylva_article__').style.background = '#ffffff';
            document.getElementById('__sylva_article__').style.color = '';
            document.getElementById('__sylva_toc__').style.background = '#f5f4f0';
            document.getElementById('__sylva_sidebar__').style.background = '#f5f4f0';
            document.getElementById('__sylva_reader__').style.background = '#f5f4f0';
        }
    });

    document.getElementById('__sylva_print__').addEventListener('click', () => window.print());

    document.getElementById('__sylva_share__').addEventListener('click', () => {
        if (navigator.share) {
            navigator.share({ title: title, url: window.location.href });
        } else {
            navigator.clipboard.writeText(window.location.href).catch(() => {});
        }
    });

    document.getElementById('__sylva_exit__').addEventListener('click', function() {
        document.body.innerHTML = window.__sylva_original_body__ || '';
        if (window.__sylva_original_styles__) {
            window.__sylva_original_styles__.forEach(({ el, parent, nextSibling }) => {
                if (parent) parent.insertBefore(el, nextSibling || null);
            });
        }
        const injectedStyle = document.getElementById('__sylva_style__');
        if (injectedStyle) injectedStyle.remove();
        delete window.__sylva_original_body__;
        delete window.__sylva_original_styles__;
    });

    if (headings.length > 0) {
        window.addEventListener('scroll', () => {
            let current = headings[0].id;
            headings.forEach(h => {
                const el = document.querySelector(`[data-sylva-id="${h.id}"]`) ||
                           document.getElementById(h.id);
                if (el && el.getBoundingClientRect().top < 120) current = h.id;
            });
            document.querySelectorAll('.toc-item').forEach((item, i) => {
                item.classList.toggle('active', headings[i] && headings[i].id === current);
            });
        }, { passive: true });
    }

})();
"#;

    webview.eval(js).map_err(|e| e.to_string())?;
    println!("SYLVA: Enhanced reader mode injected into tab {}", tab_id);
    Ok(())
}

#[tauri::command]
pub fn restore_page<R: Runtime>(app: AppHandle<R>, tab_id: String) -> Result<(), String> {
    let webview = app.get_webview(&tab_id).ok_or("Tab not found")?;
    webview
        .eval("window.location.reload()")
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub fn forward_browser_shortcut(app: tauri::AppHandle, shortcut: String) {
    let _ = app.emit("browser-shortcut", shortcut);
}

#[tauri::command]
pub fn go_back<R: tauri::Runtime>(app: tauri::AppHandle<R>, tab_id: String) -> Result<(), String> {
    let webview = app.get_webview(&tab_id).ok_or("Tab not found")?;
    webview.eval("window.history.back()").map_err(|e| e.to_string())
}

#[tauri::command]
pub fn go_forward<R: tauri::Runtime>(app: tauri::AppHandle<R>, tab_id: String) -> Result<(), String> {
    let webview = app.get_webview(&tab_id).ok_or("Tab not found")?;
    webview.eval("window.history.forward()").map_err(|e| e.to_string())
}

#[tauri::command]
pub fn reload_tab<R: tauri::Runtime>(app: tauri::AppHandle<R>, tab_id: String) -> Result<(), String> {
    let webview = app.get_webview(&tab_id).ok_or("Tab not found")?;
    webview.eval("window.location.reload()").map_err(|e| e.to_string())
}


#[tauri::command]
pub fn sync_tab_url<R: tauri::Runtime>(app: tauri::AppHandle<R>, tab_id: String, url: String) {
    let _ = app.emit("url-changed", UrlPayload {
        tab_id,
        url,
    });
}
