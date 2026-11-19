use tauri::ipc::Channel;

use crate::bridge::models::stream_ollama_generate;

#[tauri::command]
pub async fn chat_with_sylva(prompt: String, on_token: Channel<String>) -> Result<(), String> {
    println!("SYLVA: Conversational interface activated.");

    let system_prompt = format!(
        "You are Sylva, an elegant, highly intelligent, and minimalist AI companion integrated into a premium browser called Eclipse. \
        Be concise, helpful, and sophisticated. Do not use emojis unless necessary. \
        Respond to the user's prompt directly:\n\nUser: {}",
        prompt
    );

    stream_ollama_generate(
        &system_prompt,
        0.6,
        None,
        &on_token,
        "Cannot reach Sylva Core (Ollama)",
        false,
    )
    .await
}

#[tauri::command]
pub async fn ask_llm(prompt: String, on_token: Channel<String>) -> Result<(), String> {
    println!("SYLVA: Generic LLM Engine activated");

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

