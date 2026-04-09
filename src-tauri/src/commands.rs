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
    let (pid, tab_title, terminal_type) = {
        let s = store.lock().await;
        let session = s.get_by_session_id(&session_id)
            .ok_or_else(|| format!("Session {} not found", session_id))?;
        // Use tab_title if set (by SessionStart), otherwise fallback to name
        let title = session.tab_title.clone().unwrap_or_else(|| session.name.clone());
        (session.pid, title, session.terminal_type.clone())
    };
    jump_to_session_window(pid, &tab_title, terminal_type)
}

/// Resize the floating window (collapse/expand), keeping it horizontally centered.
/// On Windows, uses SetWindowPos for an atomic position+size change to avoid a
/// one-frame flicker caused by separate set_position / set_size calls.
#[tauri::command]
pub fn resize_window(window: WebviewWindow, width: u32, height: u32) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        use windows::Win32::Foundation::{HWND, RECT};
        use windows::Win32::UI::WindowsAndMessaging::*;

        if let Ok(hwnd) = window.hwnd() {
            let hwnd = HWND(hwnd.0 as _);
            let scale = window.scale_factor().unwrap_or(1.0);
            let phys_w = (width as f64 * scale).round() as i32;
            let phys_h = (height as f64 * scale).round() as i32;

            // Get screen width to calculate centered X position
            let screen_w = window.primary_monitor()
                .ok().flatten()
                .map(|m| m.size().width as i32)
                .unwrap_or(1920); // fallback
            let x = (screen_w - phys_w) / 2;

            unsafe {
                // Atomically set position (centered) + size to avoid flicker
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    x, 0,  // Y is always 0 (top of screen)
                    phys_w, phys_h,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            return Ok(());
        }
    }
    // Fallback for non-Windows
    if let Ok(Some(monitor)) = window.primary_monitor() {
        let screen_w = monitor.size().width as i32;
        let x = (screen_w - width as i32) / 2;
        let _ = window.set_position(tauri::PhysicalPosition::new(x, 0));
    }
    window.set_size(tauri::PhysicalSize::new(width, height))
        .map_err(|e| e.to_string())
}

/// Get current session snapshot (for initial load).
#[tauri::command]
pub async fn get_sessions(store: State<'_, SharedStore>) -> Result<Vec<SessionState>, String> {
    Ok(store.lock().await.snapshot())
}
