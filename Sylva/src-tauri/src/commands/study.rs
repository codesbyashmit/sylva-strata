use tauri::{AppHandle, Manager, Runtime};
use tauri::ipc::Channel;

use crate::bridge::models::stream_ollama_generate;

#[tauri::command]
pub async fn extract_page_content<R: Runtime>(
    app: AppHandle<R>,
    tab_id: String,
) -> Result<String, String> {
    let webview = app.get_webview(&tab_id).ok_or("Tab not found")?;
    let url = webview.url().map_err(|e| e.to_string())?.to_string();

    println!("SYLVA: Fetching content from {}", url);

    let client = reqwest::Client::builder()
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) Chrome/120.0.0.0")
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .map_err(|e| e.to_string())?;

    let res = client.get(&url).send().await.map_err(|e| e.to_string())?;
    let html = res.text().await.map_err(|e| e.to_string())?;

    use scraper::{Html, Selector};
    let document = Html::parse_document(&html);

    let selectors = [
        "article",
        "main",
        "[role='main']",
        ".post-content",
        ".article-body",
        ".entry-content",
        "#content",
        "body",
    ];

    let mut best_text = String::new();

    for sel in &selectors {
        if let Ok(selector) = Selector::parse(sel) {
            if let Some(element) = document.select(&selector).next() {
                let text: String = element.text().collect::<Vec<_>>().join(" ");
                let cleaned = text.split_whitespace().collect::<Vec<_>>().join(" ");
                if cleaned.len() > 200 {
                    best_text = cleaned.chars().take(2500).collect();
                    break;
                }
            }
        }
    }

    if best_text.is_empty() {
        return Err("Could not extract content".to_string());
    }

    println!("SYLVA: Extracted {} chars", best_text.len());
    Ok(best_text)
}

#[tauri::command]
pub async fn ask_neuro_engine(content: String, on_token: Channel<String>) -> Result<(), String> {
    println!("SYLVA: Neuro Engine activated");
    println!("SYLVA: Processing {} characters of DOM content...", content.len());

    let prompt = format!(
        "Summarize the following web page content into a clean report.\n\
        Format with these exact sections:\n\
        # Digital Report\n\
        ## TL;DR\n\
        One sentence summary.\n\
        ## Key Facts\n\
        5-7 bullet points of the most important information from the page.\n\
        ## Conclusion\n\
        Two to three sentences wrapping up the key takeaway.\n\n\
        Be specific and use details from the text. Do not mention yourself.\n\
        Only summarize what is in the text below.\n\n\
        PAGE CONTENT:\n{}",
        content
    );

    stream_ollama_generate(
        &prompt,
        0.3,
        Some(1600),
        &on_token,
        "Cannot reach Ollama. Make sure it's running",
        true,
    )
    .await
}

#[tauri::command]
pub fn generate_speech(text: String, voice: String) -> Result<Vec<u8>, String> {
    use std::io::Write;
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    let tts_dir = "d:/Sylva/Sylva/tts";
    let piper_exe = format!("{}/piper/piper.exe", tts_dir);

    let model = match voice.as_str() {
        "ben" => format!("{}/piper/ben.onnx", tts_dir),
        "gwen" => format!("{}/piper/gwen.onnx", tts_dir),
        _ => return Err("Unknown voice".to_string()),
    };

    let temp_dir = std::env::temp_dir();
    let temp_file = temp_dir.join(format!(
        "sylva_tts_{}.wav",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));

    const CREATE_NO_WINDOW: u32 = 0x08000000;

    let mut child = Command::new(&piper_exe)
        .arg("--model")
        .arg(&model)
        .arg("--output_file")
        .arg(temp_file.to_str().unwrap())
        .arg("--quiet")
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Failed to spawn piper: {}", e))?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
    }

    let output = child.wait_with_output().map_err(|e| e.to_string())?;

    if output.status.success() {
        let bytes = std::fs::read(&temp_file).map_err(|e| e.to_string())?;
        let _ = std::fs::remove_file(&temp_file);
        Ok(bytes)
    } else {
        let _ = std::fs::remove_file(&temp_file);
        Err(String::from_utf8_lossy(&output.stderr).to_string())
    }
}

