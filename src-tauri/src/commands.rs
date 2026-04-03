use tauri::{State, WebviewWindow};
use crate::store::SharedStore;
use crate::types::{HookDecision, SessionState};
use crate::window_manager::jump_to_session_window;

/// Respond to a blocking hook (PermissionRequest or AskUserQuestion).
/// `decision` is "allow", "deny", or an answer string for Ask.
#[tauri::command]
pub async fn respond_to_hook(
    session_id: String,
    decision: String,
    store: State<'_, SharedStore>,
) -> Result<(), String> {
    let mut s = store.lock().await;
    let pending = s.pending.remove(&session_id)
        .ok_or_else(|| format!("No pending action for session {}", session_id))?;

    let d = match decision.as_str() {
        "allow" => HookDecision::Allow,
        "deny" => HookDecision::Deny,
        answer => HookDecision::Answer(answer.to_string()),
    };
    let _ = pending.response_tx.send(d);
    Ok(())
}

/// Focus the terminal window for a session.
#[tauri::command]
pub async fn jump_to_session(
    session_id: String,
    store: State<'_, SharedStore>,
) -> Result<(), String> {
    let pid = {
        let s = store.lock().await;
        s.sessions.get(&session_id)
            .map(|s| s.pid)
            .ok_or_else(|| format!("Session {} not found", session_id))?
    };
    if pid == 0 {
        return Err("Session PID not known yet".to_string());
    }
    jump_to_session_window(pid)
}

/// Resize the floating window (collapse/expand).
#[tauri::command]
pub fn resize_window(window: WebviewWindow, width: u32, height: u32) -> Result<(), String> {
    window.set_size(tauri::PhysicalSize::new(width, height))
        .map_err(|e| e.to_string())
}

/// Get current session snapshot (for initial load).
#[tauri::command]
pub async fn get_sessions(store: State<'_, SharedStore>) -> Result<Vec<SessionState>, String> {
    Ok(store.lock().await.snapshot())
}
