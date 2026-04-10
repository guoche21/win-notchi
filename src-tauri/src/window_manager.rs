/// Set the Windows Terminal tab title to `name` using wt CLI.
/// Uses --window 0 to target the current window, avoiding creation of a new window.
#[cfg(target_os = "windows")]
pub fn set_wt_tab_title(name: &str) {
    let username = std::env::var("USERNAME").unwrap_or_default();
    let windows_apps = format!(r"C:\Users\{}\AppData\Local\Microsoft\WindowsApps", username);
    let path_env = std::env::var("PATH").unwrap_or_default();
    let new_path = format!("{};{};{}", windows_apps, r"C:\Program Files\WindowsApps", path_env);

    // --window 0 targets the current window (most recently focused)
    // This prevents wt from opening a new window when no window is specified
    let result = std::process::Command::new("wt.exe")
        .args(["--window", "0", "set-tab-title", name])
        .env("PATH", new_path)
        .output();

    match result {
        Ok(output) => {
            if output.status.success() {
                eprintln!("[set-tab-title] Success: set to '{}'", name);
            } else {
                let stderr = String::from_utf8_lossy(&output.stderr);
                eprintln!("[set-tab-title] Failed: {}", stderr);
            }
        }
        Err(e) => {
            eprintln!("[set-tab-title] Error: {}", e);
        }
    }
}

/// Jump to a session by tab title and terminal type.
/// Strategy based on terminal_type:
///   - VSCode/Cursor: Activate the editor window directly
///   - Windows Terminal: Find tab by title and select it
///   - Other: Try WT first, then fallback to VS Code
#[cfg(target_os = "windows")]
pub fn jump_to_session_window(_session_pid: u32, session_name: &str, terminal_type: crate::types::TerminalType) -> Result<(), String> {
    eprintln!("[jump] ==========================================");
    eprintln!("[jump] Looking for tab: '{}' terminal_type={:?}", session_name, terminal_type);

    // Strategy based on known terminal type
    match terminal_type {
        crate::types::TerminalType::VSCode | crate::types::TerminalType::Cursor => {
            eprintln!("[jump] VSCode/Cursor session - activating editor window");
            if let Some(hwnd) = find_vscode_window() {
                eprintln!("[jump] Activating VS Code window: {:?}", hwnd);
                activate_window(hwnd);
                return Ok(());
            }
            eprintln!("[jump] VS Code window not found, trying WT fallback...");
        }
        crate::types::TerminalType::WindowsTerminal => {
            eprintln!("[jump] Windows Terminal session - finding tab");
            if find_and_activate_tab_by_title(session_name) {
                eprintln!("[jump] SUCCESS: Found in Windows Terminal");
                return Ok(());
            }
            eprintln!("[jump] Tab not found in WT, trying VS Code fallback...");
            if let Some(hwnd) = find_vscode_window() {
                eprintln!("[jump] Activating VS Code window: {:?}", hwnd);
                activate_window(hwnd);
                return Ok(());
            }
        }
        crate::types::TerminalType::Other => {
            eprintln!("[jump] Unknown terminal - trying WT first...");
            if find_and_activate_tab_by_title(session_name) {
                eprintln!("[jump] SUCCESS: Found in Windows Terminal");
                return Ok(());
            }
            eprintln!("[jump] Not found in WT, trying VS Code...");
            if let Some(hwnd) = find_vscode_window() {
                eprintln!("[jump] Activating VS Code window: {:?}", hwnd);
                activate_window(hwnd);
                return Ok(());
            }
        }
    }

    // Last resort: any WT window
    eprintln!("[jump] Fallback to any WT window...");
    if let Some(&hwnd) = find_all_wt_windows().first() {
        eprintln!("[jump] Activating WT window (fallback): {:?}", hwnd);
        activate_window(hwnd);
        return Ok(());
    }

    eprintln!("[jump] FAILED: No terminal window found");
    Err(format!("No terminal window found for session '{}'", session_name))
}

/// Use UI Automation to find a tab by title across all WT windows and select it.
#[cfg(target_os = "windows")]
fn find_and_activate_tab_by_title(title: &str) -> bool {
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
    };
    use windows::Win32::System::Variant::VARIANT;
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, IUIAutomation, IUIAutomationSelectionItemPattern,
        TreeScope_Descendants,
        UIA_ControlTypePropertyId, UIA_NamePropertyId, UIA_SelectionItemPatternId,
        UIA_TabControlTypeId, UIA_TabItemControlTypeId,
    };
    use windows::core::Interface;

    eprintln!("[find-tab] Looking for tab with title: '{}'", title);

    let wt_windows = find_all_wt_windows();
    eprintln!("[find-tab] Found {} WT windows", wt_windows.len());

    if wt_windows.is_empty() {
        return false;
    }

    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);

        let found = (|| -> Option<()> {
            let uia: IUIAutomation =
                CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;

            // First, let's dump the UI structure to debug
            eprintln!("[find-tab] Debugging UI structure...");

            for (win_idx, hwnd) in wt_windows.iter().enumerate() {
                eprintln!("[find-tab] Checking window {}: {:?}", win_idx, hwnd);

                let root = match uia.ElementFromHandle(*hwnd) {
                    Ok(r) => r,
                    Err(e) => {
                        eprintln!("[find-tab]   ElementFromHandle failed: {:?}", e);
                        continue;
                    }
                };

                // Get window name
                let win_name = root.CurrentName().ok()?.to_string();
                eprintln!("[find-tab]   Window name: '{}'", win_name);

                // Try to find tab control with Descendants scope
                let tab_cond = uia
                    .CreatePropertyCondition(
                        UIA_ControlTypePropertyId,
                        &VARIANT::from(UIA_TabControlTypeId.0),
                    )
                    .ok()?;

                let tab_view = match root.FindFirst(TreeScope_Descendants, &tab_cond) {
                    Ok(v) => v,
                    Err(e) => {
                        eprintln!("[find-tab]   FindFirst tab failed: {:?}", e);
                        // Try finding all controls to see what's available
                        dump_all_children(&uia, &root, 0);
                        continue;
                    }
                };

                eprintln!("[find-tab]   Found tab control");

                // Find all TabItems under the TabControl (use Descendants, not Children)
                let item_cond = uia
                    .CreatePropertyCondition(
                        UIA_ControlTypePropertyId,
                        &VARIANT::from(UIA_TabItemControlTypeId.0),
                    )
                    .ok()?;

                // Note: WT's tab items are nested deeper, use Descendants
                let items = match tab_view.FindAll(TreeScope_Descendants, &item_cond) {
                    Ok(i) => i,
                    Err(e) => {
                        eprintln!("[find-tab]   FindAll tabs failed: {:?}", e);
                        continue;
                    }
                };

                let count = match items.Length() {
                    Ok(n) => n,
                    Err(e) => {
                        eprintln!("[find-tab]   Length failed: {:?}", e);
                        continue;
                    }
                };

                eprintln!("[find-tab]   Found {} tabs in window {}", count, win_idx);

                // If no TabItems found, dump the tab control structure for debugging
                if count == 0 {
                    eprintln!("[find-tab]   Dumping tab control children:");
                    dump_all_children(&uia, &tab_view, 2);
                }

                for i in 0..count {
                    let item = match items.GetElement(i) {
                        Ok(el) => el,
                        Err(e) => {
                            eprintln!("[find-tab]     GetElement({}) failed: {:?}", i, e);
                            continue;
                        }
                    };

                    let name = match item.CurrentName() {
                        Ok(n) => n,
                        Err(e) => {
                            eprintln!("[find-tab]     CurrentName({}) failed: {:?}", i, e);
                            continue;
                        }
                    };

                    let name_str = name.to_string();
                    eprintln!("[find-tab]     Tab {}: '{}'", i, name_str);

                    // WT may add icon prefix like '✳ ' to tab titles, check exact or suffix match
                    if name_str == title || name_str.ends_with(title) {
                        eprintln!("[find-tab]     MATCH! Activating...");
                        if let Ok(raw) = item.GetCurrentPattern(UIA_SelectionItemPatternId) {
                            if let Ok(pattern) = raw.cast::<IUIAutomationSelectionItemPattern>() {
                                let _ = pattern.Select();
                                activate_window(*hwnd);
                                return Some(());
                            }
                        }
                    }
                }

                // Approach 2: If no TabItems found, look for any element with matching name
                if count == 0 {
                    eprintln!("[find-tab]   Trying name-based search...");
                    let name_cond = uia
                        .CreatePropertyCondition(
                            UIA_NamePropertyId,
                            &VARIANT::from(title),
                        )
                        .ok()?;
                    let named_el = root.FindFirst(TreeScope_Descendants, &name_cond).ok()?;
                    eprintln!("[find-tab]   Found element with name '{}': {:?}", title, named_el);
                    // Try to select it if it has the pattern
                    if let Ok(raw) = named_el.GetCurrentPattern(UIA_SelectionItemPatternId) {
                        if let Ok(pattern) = raw.cast::<IUIAutomationSelectionItemPattern>() {
                            let _ = pattern.Select();
                            activate_window(*hwnd);
                            return Some(());
                        }
                    }
                }
            }
            None
        })();

        CoUninitialize();

        let result = found.is_some();
        if result {
            eprintln!("[find-tab] SUCCESS: Found and activated tab '{}'", title);
        } else {
            eprintln!("[find-tab] FAILED: No tab matching '{}' found in any WT window", title);
        }

        result
    }
}

/// Debug helper: dump all child elements
#[cfg(target_os = "windows")]
unsafe fn dump_all_children(
    uia: &windows::Win32::UI::Accessibility::IUIAutomation,
    parent: &windows::Win32::UI::Accessibility::IUIAutomationElement,
    depth: usize,
) {
    use windows::Win32::UI::Accessibility::TreeScope_Children;

    if depth > 3 {
        return;
    }

    let indent = "  ".repeat(depth);

    // Get all children
    let Ok(true_cond) = uia.CreateTrueCondition() else { return };
    let Ok(children) = parent.FindAll(TreeScope_Children, &true_cond) else { return };
    let Ok(count) = children.Length() else { return };

    for i in 0..count {
        if let Ok(child) = children.GetElement(i) {
            let name = child.CurrentName().map(|n| n.to_string()).unwrap_or_default();
            let ctrl_type = child.CurrentControlType().map(|t| t.0).unwrap_or(0);
            eprintln!("[find-tab] {}{}[{}]: '{}'", indent, ctrl_type, i, name);
            dump_all_children(uia, &child, depth + 1);
        }
    }
}

/// Find VS Code window by class name.
#[cfg(target_os = "windows")]
fn find_vscode_window() -> Option<windows::Win32::Foundation::HWND> {
    use windows::Win32::Foundation::{HWND, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::*;

    struct Ctx {
        result: Option<HWND>,
    }

    unsafe extern "system" fn callback(hwnd: HWND, lparam: LPARAM) -> windows::core::BOOL {
        let ctx = &mut *(lparam.0 as *mut Ctx);
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        if style & WS_VISIBLE.0 == 0 || style & WS_CHILD.0 != 0 {
            return windows::core::BOOL(1);
        }

        let mut buf = [0u16; 256];
        let len = GetClassNameW(hwnd, &mut buf);
        if len > 0 {
            let class = String::from_utf16_lossy(&buf[..len as usize]).to_lowercase();
            if class.contains("chrome_widgetwin") {
                ctx.result = Some(hwnd);
                return windows::core::BOOL(0);
            }
        }
        windows::core::BOOL(1)
    }

    let mut ctx = Ctx { result: None };
    unsafe {
        let _ = EnumWindows(Some(callback), LPARAM(&mut ctx as *mut _ as isize));
    }
    ctx.result
}

/// Enumerate all visible top-level Windows Terminal windows.
#[cfg(target_os = "windows")]
fn find_all_wt_windows() -> Vec<windows::Win32::Foundation::HWND> {
    use windows::Win32::Foundation::{HWND, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::*;

    struct Ctx {
        results: Vec<HWND>,
    }

    unsafe extern "system" fn callback(hwnd: HWND, lparam: LPARAM) -> windows::core::BOOL {
        let ctx = &mut *(lparam.0 as *mut Ctx);
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        if style & WS_VISIBLE.0 == 0 || style & WS_CHILD.0 != 0 {
            return windows::core::BOOL(1);
        }
        let mut buf = [0u16; 64];
        let len = GetClassNameW(hwnd, &mut buf);
        if len > 0 {
            let class = String::from_utf16_lossy(&buf[..len as usize]);
            if class == "CASCADIA_HOSTING_WINDOW_CLASS" {
                ctx.results.push(hwnd);
            }
        }
        windows::core::BOOL(1)
    }

    let mut ctx = Ctx { results: Vec::new() };
    unsafe {
        let _ = EnumWindows(Some(callback), LPARAM(&mut ctx as *mut _ as isize));
    }
    ctx.results
}

/// Bring a window to front, preserving its current size state.
/// Also ensures VibeIsland window stays properly styled after focus change.
#[cfg(target_os = "windows")]
fn activate_window(hwnd: windows::Win32::Foundation::HWND) {
    use windows::Win32::UI::WindowsAndMessaging::*;
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        } else {
            let _ = ShowWindow(hwnd, SW_SHOW);
        }
        let _ = SetForegroundWindow(hwnd);
        // Note: We don't use AttachThreadInput as it requires additional
        // Windows API features. SetForegroundWindow alone is usually sufficient.
    }
}

/// Detect terminal type by checking process tree.
#[cfg(target_os = "windows")]
pub fn detect_terminal_type(pid: u32) -> crate::types::TerminalType {
    use crate::types::TerminalType;

    if pid == 0 {
        return TerminalType::Other;
    }

    // TODO: Implement process tree walking to detect parent terminal
    // For now, return Other and rely on fallback behavior
    // Full implementation would use CreateToolhelp32Snapshot to walk parent PIDs
    // and check process names for Code.exe, cursor.exe, WindowsTerminal.exe, etc.

    TerminalType::Other
}

#[cfg(not(target_os = "windows"))]
pub fn detect_terminal_type(_pid: u32) -> crate::types::TerminalType {
    crate::types::TerminalType::Other
}

/// Stub for non-Windows builds.
#[cfg(not(target_os = "windows"))]
pub fn set_wt_tab_title(_name: &str) {}

#[cfg(not(target_os = "windows"))]
pub fn jump_to_session_window(_session_pid: u32, _session_name: &str, _terminal_type: crate::types::TerminalType) -> Result<(), String> {
    Err("Jump not supported on this platform".to_string())
}
