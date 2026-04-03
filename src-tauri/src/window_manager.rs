/// Jump to the terminal window that hosts the given process (by pid from session file).
/// Strategy: walk up the process ancestor chain until we find a window owned by a known terminal.
#[cfg(target_os = "windows")]
pub fn jump_to_session_window(session_pid: u32) -> Result<(), String> {
    use windows::Win32::UI::WindowsAndMessaging::*;

    // Build a pid -> parent_pid map via snapshot
    let ancestors = get_ancestor_pids(session_pid)?;

    // Find the first ancestor that has a visible top-level window
    for pid in &ancestors {
        if let Some(hwnd) = find_window_for_pid(*pid) {
            unsafe {
                let _ = ShowWindow(hwnd, SW_RESTORE);
                let _ = SetForegroundWindow(hwnd);
            }
            return Ok(());
        }
    }
    Err(format!("No terminal window found for pid {}", session_pid))
}

#[cfg(target_os = "windows")]
fn get_ancestor_pids(start_pid: u32) -> Result<Vec<u32>, String> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::*;

    let mut pid_to_parent: std::collections::HashMap<u32, u32> = std::collections::HashMap::new();

    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)
            .map_err(|e| format!("CreateToolhelp32Snapshot: {e}"))?;

        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };

        if Process32FirstW(snapshot, &mut entry).is_ok() {
            loop {
                pid_to_parent.insert(entry.th32ProcessID, entry.th32ParentProcessID);
                if Process32NextW(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snapshot);
    }

    // Walk ancestor chain (guard against cycles with max depth)
    let mut result = vec![start_pid];
    let mut current = start_pid;
    for _ in 0..20 {
        match pid_to_parent.get(&current) {
            Some(&parent) if parent != 0 && parent != current => {
                result.push(parent);
                current = parent;
            }
            _ => break,
        }
    }
    Ok(result)
}

#[cfg(target_os = "windows")]
fn find_window_for_pid(target_pid: u32) -> Option<windows::Win32::Foundation::HWND> {
    use windows::Win32::Foundation::{HWND, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::*;

    struct SearchCtx {
        target_pid: u32,
        result: Option<HWND>,
    }

    unsafe extern "system" fn enum_callback(
        hwnd: HWND,
        lparam: LPARAM,
    ) -> windows::core::BOOL {
        let ctx = &mut *(lparam.0 as *mut SearchCtx);
        let mut window_pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut window_pid));

        if window_pid == ctx.target_pid {
            // Only consider visible top-level windows
            let visible = IsWindowVisible(hwnd).as_bool();
            // GetParent returns Err when there is no parent (top-level window)
            let is_top = match GetParent(hwnd) {
                Ok(parent) => parent.0.is_null(),
                Err(_) => true,
            };
            if visible && is_top {
                ctx.result = Some(hwnd);
                return windows::core::BOOL(0); // stop enumeration
            }
        }
        windows::core::BOOL(1) // continue
    }

    let mut ctx = SearchCtx {
        target_pid,
        result: None,
    };
    unsafe {
        // EnumWindows returns Result<()>; ignore the "enumeration aborted" error
        let _ = EnumWindows(Some(enum_callback), LPARAM(&mut ctx as *mut _ as isize));
    }
    ctx.result
}

/// Stub for non-Windows builds (tests).
#[cfg(not(target_os = "windows"))]
pub fn jump_to_session_window(_session_pid: u32) -> Result<(), String> {
    Err("Jump not supported on this platform".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(target_os = "windows")]
    fn get_ancestors_of_current_process() {
        let pid = std::process::id();
        let ancestors = get_ancestor_pids(pid).unwrap();
        // Current process should be the first ancestor
        assert_eq!(ancestors[0], pid);
        // Should have at least parent
        assert!(ancestors.len() >= 2);
    }

    #[test]
    #[cfg(not(target_os = "windows"))]
    fn jump_returns_error_on_non_windows() {
        let result = jump_to_session_window(1234);
        assert!(result.is_err());
    }
}
