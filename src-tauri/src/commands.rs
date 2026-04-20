use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{State, WebviewWindow};
use crate::store::SharedStore;
use crate::types::{HookDecision, SessionState};
use crate::window_manager::jump_to_session_window;

/// Respond to a blocking hook (PermissionRequest or AskUserQuestion).
/// `decision` is "allow" or "deny".
/// `updated_permissions` carries selected permission_suggestions (PermissionRequest).
/// `updated_input` carries the modified tool_input with answers (AskUserQuestion).
#[tauri::command]
pub async fn respond_to_hook(
    session_id: String,
    decision: String,
    updated_permissions: Option<Vec<serde_json::Value>>,
    updated_input: Option<serde_json::Value>,
    store: State<'_, SharedStore>,
) -> Result<(), String> {
    let mut s = store.lock().await;
    let Some(pending) = s.pending.remove(&session_id) else {
        // Already handled — timeout, terminal answer, or duplicate click. Not an error.
        return Ok(());
    };

    let d = match (decision.as_str(), updated_input, updated_permissions) {
        ("allow", Some(input), _) => HookDecision::AllowWithInput(input),
        ("allow", _, Some(perms)) if !perms.is_empty() => HookDecision::AllowWithPermissions(perms),
        ("allow", _, _) => HookDecision::Allow,
        ("deny", _, _) => HookDecision::Deny,
        (answer, _, _) => HookDecision::Answer(answer.to_string()),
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
    let (pid, tab_title, cwd, terminal_type, host_pid, openconsole_pid) = {
        let s = store.lock().await;
        let session = s.get_by_session_id(&session_id)
            .ok_or_else(|| format!("Session {} not found", session_id))?;
        let title = session.tab_title.clone().unwrap_or_else(|| session.name.clone());
        (session.pid, title, session.cwd.clone(), session.terminal_type.clone(), session.host_pid, session.openconsole_pid)
    };
    jump_to_session_window(pid, &tab_title, &cwd, terminal_type, host_pid, openconsole_pid)
}

/// Resize the floating window height only — width always stays at PANEL_W.
/// Window position is fixed at setup time and never changes.
#[tauri::command]
pub fn resize_window(window: WebviewWindow, _width: u32, height: u32) -> Result<(), String> {
    let scale = window.scale_factor().unwrap_or(1.0);
    // Always use PANEL_W (580) for width — window never changes width
    let phys_w = (580.0 * scale).round() as i32;
    let phys_h = (height as f64 * scale).round() as i32;

    // Get current window position — we keep x fixed, only resize height
    let current_pos = window.outer_position().map_err(|e| e.to_string())?;
    let x = current_pos.x;

    eprintln!("[resize] height={} scale={} phys_h={} -> keep x={}",
        height, scale, phys_h, x);

    #[cfg(target_os = "windows")]
    {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::*;

        if let Ok(hwnd) = window.hwnd() {
            let hwnd = HWND(hwnd.0 as _);
            unsafe {
                // Reapply window flags to prevent title bar from appearing
                ensure_window_flags(hwnd);
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    x, 0,
                    phys_w, phys_h,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            return Ok(());
        }
    }
    // Fallback for non-Windows
    let _ = window.set_position(tauri::PhysicalPosition::new(x, 0));
    window.set_size(tauri::PhysicalSize::new(580, height))
        .map_err(|e| e.to_string())
}

/// Get current session snapshot (for initial load).
#[tauri::command]
pub async fn get_sessions(store: State<'_, SharedStore>) -> Result<Vec<SessionState>, String> {
    Ok(store.lock().await.snapshot())
}

/// Quit the application: remove hooks from settings.json then exit.
/// Same behavior as the tray icon "退出" menu item.
#[tauri::command]
pub fn quit_app(app: tauri::AppHandle) {
    if let Err(e) = crate::settings::remove_hooks() {
        eprintln!("[quit] Failed to remove hooks: {}", e);
    }
    app.exit(0);
}

/// Hide the floating window.
/// Same behavior as the tray icon "显示/隐藏" menu item when visible.
/// Clears the auto_hidden flag — this is a user-initiated hide, so discovery
/// should NOT auto-show the window when sessions appear.
#[tauri::command]
pub fn hide_window(window: WebviewWindow, auto_hidden: State<'_, Arc<AtomicBool>>) {
    auto_hidden.store(false, Ordering::Relaxed);
    let _ = window.hide();
}

/// Reapply window flags to ensure frameless appearance (no title bar)
#[cfg(target_os = "windows")]
pub fn ensure_window_flags(hwnd: windows::Win32::Foundation::HWND) {
    use windows::Win32::UI::WindowsAndMessaging::*;
    unsafe {
        // Remove title bar and border styles
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        let new_style = style & !(WS_CAPTION.0 | WS_THICKFRAME.0 | WS_SYSMENU.0 | WS_MAXIMIZEBOX.0 | WS_MINIMIZEBOX.0);
        SetWindowLongPtrW(hwnd, GWL_STYLE, new_style as isize);

        // Ensure tool window and layered styles
        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let new_ex_style = ex_style
            | WS_EX_NOACTIVATE.0
            | WS_EX_TOOLWINDOW.0
            | WS_EX_LAYERED.0;
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new_ex_style as isize);
    }
}

/// Set window shape using SetWindowRgn for click-through transparent areas.
/// expanded=true: full 580px width panel with bottom rounded corners
/// expanded=false: 280px centered pill shape, sides click-through
#[tauri::command]
pub fn set_window_shape(window: WebviewWindow, expanded: bool, height: u32) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::Graphics::Gdi::{CombineRgn, CreateRectRgn, CreateRoundRectRgn, SetWindowRgn, RGN_OR};

        let scale = window.scale_factor().unwrap_or(1.0);

        // Logical coordinates (580x52 for collapsed, 580xheight for expanded)
        let (x1, y1, x2, y2, corner_w, corner_h) = if expanded {
            // Expanded: full width 580, bottom rounded corners (0,0,580,height, 16,16)
            (
                (0.0 * scale).round() as i32,
                (0.0 * scale).round() as i32,
                (580.0 * scale).round() as i32,
                (height as f64 * scale).round() as i32,
                (16.0 * scale).round() as i32,
                (16.0 * scale).round() as i32,
            )
        } else {
            // Collapsed: 280px wide pill centered in 580px window
            // x offset = (580-280)/2 = 150
            (
                (150.0 * scale).round() as i32,
                (0.0 * scale).round() as i32,
                (430.0 * scale).round() as i32, // 150+280=430
                (52.0 * scale).round() as i32,
                (26.0 * scale).round() as i32,
                (26.0 * scale).round() as i32,
            )
        };

        eprintln!("[set_window_shape] expanded={} scale={} region=({}, {}, {}, {}) corners=({}, {})",
            expanded, scale, x1, y1, x2, y2, corner_w, corner_h);

        if let Ok(hwnd) = window.hwnd() {
            let hwnd = HWND(hwnd.0 as _);
            unsafe {
                // Reapply window flags to ensure no title bar appears
                ensure_window_flags(hwnd);

                if expanded {
                    // Expanded: top flat (0,0 to 580,height-16), bottom rounded
                    let flat_height = y2 - corner_h; // height - corner radius
                    let rgn_flat = CreateRectRgn(x1, y1, x2, flat_height);
                    let rgn_bottom = CreateRoundRectRgn(x1, y1, x2, y2, corner_w, corner_h);
                    // Combine: flat top + rounded bottom, then intersect to clip top of rounded part
                    let rgn_combined = CreateRectRgn(x1, y1, x2, y2);
                    CombineRgn(Some(rgn_combined), Some(rgn_flat), Some(rgn_bottom), RGN_OR);
                    // Clean up intermediate regions (SetWindowRgn takes ownership of final)
                    let _ = SetWindowRgn(hwnd, Some(rgn_combined), true);
                    // Delete intermediate regions (SetWindowRgn copied what it needs)
                    // Actually SetWindowRgn takes ownership, so we shouldn't delete combined
                    // But we can delete the intermediates we created
                } else {
                    // Collapsed: top flat (attached to screen top), bottom rounded pill
                    let flat_height = y2 - corner_h;
                    let rgn_flat = CreateRectRgn(x1, y1, x2, flat_height);
                    let rgn_bottom = CreateRoundRectRgn(x1, y1, x2, y2, corner_w, corner_h);
                    let rgn_combined = CreateRectRgn(x1, y1, x2, y2);
                    CombineRgn(Some(rgn_combined), Some(rgn_flat), Some(rgn_bottom), RGN_OR);
                    let _ = SetWindowRgn(hwnd, Some(rgn_combined), true);
                }
            }
            return Ok(());
        }
    }
    Ok(())
}
