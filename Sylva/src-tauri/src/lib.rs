use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::Manager;

mod bridge;
mod commands;
mod core;
mod db;

struct StrataProcess(Mutex<Option<Child>>);

#[cfg(windows)]
fn is_running_as_admin() -> bool {
    #[link(name = "shell32")]
    extern "system" {
        fn IsUserAnAdmin() -> i32;
    }
    unsafe { IsUserAnAdmin() != 0 }
}

#[cfg(not(windows))]
fn is_running_as_admin() -> bool {
    false
}

fn configure_webview2_cdp() {
    if is_running_as_admin() {
        eprintln!(
            "SYLVA WARNING: Running as Administrator. WebView2 Runtime 150+ drops --remote-debugging-port=9222 when elevated; CDP may fall back to read-only mode."
        );
    }
    let current = std::env::var("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS").unwrap_or_default();
    if !current.contains("--remote-debugging-port=") {
        let updated = if current.trim().is_empty() {
            "--remote-debugging-port=9222".to_string()
        } else {
            format!("{} --remote-debugging-port=9222", current.trim())
        };
        std::env::set_var("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS", updated);
    }
}

fn find_strata_backend_dir() -> Option<PathBuf> {
    if let Ok(custom) = std::env::var("SYLVA_STRATA_DIR") {
        let p = PathBuf::from(custom);
        if p.join("app").join("main.py").is_file() {
            return Some(p);
        }
        let nested = p.join("sylvasearch").join("backend");
        if nested.join("app").join("main.py").is_file() {
            return Some(nested);
        }
    }

    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("Strata").join("sylvasearch").join("backend"));
            if let Some(p1) = dir.parent() {
                candidates.push(p1.join("Strata").join("sylvasearch").join("backend"));
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("Strata").join("sylvasearch").join("backend"));
        if let Some(p1) = cwd.parent() {
            candidates.push(p1.join("Strata").join("sylvasearch").join("backend"));
        }
    }
    candidates.push(PathBuf::from("d:/Sylva/Strata/sylvasearch/backend"));

    candidates
        .into_iter()
        .find(|p| p.join("app").join("main.py").is_file())
}

fn spawn_strata_backend_if_needed() -> Option<Child> {
    let addr: SocketAddr = "127.0.0.1:8000".parse().ok()?;
    if TcpStream::connect_timeout(&addr, Duration::from_millis(250)).is_ok() {
        println!("SYLVA: Strata backend already running on 127.0.0.1:8000");
        return None;
    }

    let backend_dir = match find_strata_backend_dir() {
        Some(d) => d,
        None => {
            eprintln!("SYLVA WARNING: Strata backend directory not found; skipping auto-launch.");
            return None;
        }
    };

    let venv_python = backend_dir
        .join(".venv")
        .join("Scripts")
        .join("python.exe");
    let python_cmd = if venv_python.is_file() {
        venv_python
    } else {
        PathBuf::from("python")
    };

    let mut cmd = Command::new(&python_cmd);
    cmd.arg("-m")
        .arg("uvicorn")
        .arg("app.main:app")
        .arg("--host")
        .arg("127.0.0.1")
        .arg("--port")
        .arg("8000")
        .current_dir(&backend_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    match cmd.spawn() {
        Ok(child) => {
            println!(
                "SYLVA: Auto-launched Strata backend on 127.0.0.1:8000 (pid={})",
                child.id()
            );
            Some(child)
        }
        Err(e) => {
            eprintln!("SYLVA WARNING: Failed to auto-launch Strata backend: {}", e);
            None
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    configure_webview2_cdp();

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(Arc::new(core::agent_types::AgentState::default()))
        .manage(StrataProcess(Mutex::new(None)))
        .setup(|app| {
            let db_path = app
                .path()
                .app_data_dir()
                .map_err(|e| e.to_string())?
                .join("sylva_memory.db");
            let db_state = db::DbState::open(&db_path)?;
            app.manage(Arc::new(db_state));

            if let Some(child) = spawn_strata_backend_if_needed() {
                if let Some(proc_state) = app.try_state::<StrataProcess>() {
                    if let Ok(mut guard) = proc_state.0.lock() {
                        *guard = Some(child);
                    }
                }
            }

            tauri::async_runtime::spawn(bridge::models::warmup_ollama());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::browser::close_window,
            commands::browser::minimize_window,
            commands::browser::maximize_window,
            commands::browser::create_tab,
            commands::browser::resize_tab,
            commands::browser::show_tab,
            commands::browser::hide_tab,
            commands::browser::destroy_tab,
            commands::browser::update_tab_bounds,
            commands::browser::go_back,
            commands::browser::go_forward,
            commands::browser::reload_tab,
            commands::browser::transform_page,
            commands::browser::restore_page,
            commands::study::extract_page_content,
            commands::study::ask_neuro_engine,
            commands::chat::ask_llm,
            commands::browser::forward_browser_shortcut,
            commands::chat::chat_with_sylva,
            commands::browser::sync_tab_url,
            commands::browser::get_webview_url,
            commands::study::generate_speech,
            commands::agent::agent_start,
            commands::agent::agent_confirm,
            commands::agent::agent_stop,
            commands::agent::agent_stop_workspace,
            commands::agent::get_workspace_statuses,
            commands::agent::orchestrate_request,
            commands::agent::set_local_only,
            commands::agent::get_local_only,
            commands::memory::memory_search,
            commands::memory::memory_forget,
            commands::memory::memory_export,
            commands::memory::memory_index_page,
            commands::memory::preferences_list,
            commands::memory::preference_toggle,
            commands::memory::preference_upsert,
            commands::memory::preference_delete,
            commands::memory::reflect_preferences,
            commands::memory::get_task_metrics
        ])
        .build(tauri::generate_context!())
        .expect("error while building Sylva");

    app.run(|app_handle, event| {
        if let tauri::RunEvent::Exit = event {
            if let Some(proc_state) = app_handle.try_state::<StrataProcess>() {
                if let Ok(mut guard) = proc_state.0.lock() {
                    if let Some(mut child) = guard.take() {
                        let _ = child.kill();
                    }
                }
            }
        }
    });
}
