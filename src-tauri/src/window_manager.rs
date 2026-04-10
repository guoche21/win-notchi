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

/// Find VS Code/Cursor window by class name and window title.
/// VS Code uses "Chrome_WidgetWin" class but can be distinguished by window title.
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

        // Check class name - VS Code uses Chrome_WidgetWin
        let len = GetClassNameW(hwnd, &mut buf);
        if len > 0 {
            let class = String::from_utf16_lossy(&buf[..len as usize]).to_lowercase();
            if class.contains("chrome_widgetwin") {
                // Found a Chrome-based window, check title to distinguish from browser
                let title_len = GetWindowTextW(hwnd, &mut buf);
                let title = if title_len > 0 {
                    String::from_utf16_lossy(&buf[..title_len as usize])
                } else {
                    "(no title)".to_string()
                };

                eprintln!("[find-vscode] Checking window: hwnd={:?}, class='{}', title='{}'", hwnd, class, title);

                // VS Code/Cursor windows typically contain file paths, folder names, or "Code"
                // Browser windows typically contain browser names like Chrome, Edge, etc.
                let title_lower = title.to_lowercase();

                // Check for browser indicators (more comprehensive list)
                let is_browser = title_lower.contains("chrome")
                    || title_lower.contains("edge")
                    || title_lower.contains("firefox")
                    || title_lower.contains("opera")
                    || title_lower.contains("brave")
                    || title_lower.contains("vivaldi")
                    || title_lower.contains("- 用户")  // Chinese "- User" commonly in Edge
                    || title_lower.contains("和另外")  // Chinese "and X other pages"
                    || title_lower.contains("个页面"); // Chinese "pages"

                if is_browser {
                    eprintln!("[find-vscode] Skipping browser window: '{}'", title);
                } else {
                    eprintln!("[find-vscode] MATCH! Found VS Code window: {:?}", hwnd);
                    ctx.result = Some(hwnd);
                    return windows::core::BOOL(0);
                }
            }
        }
        windows::core::BOOL(1)
    }

    let mut ctx = Ctx { result: None };
    unsafe {
        let _ = EnumWindows(Some(callback), LPARAM(&mut ctx as *mut _ as isize));
    }

    if ctx.result.is_none() {
        eprintln!("[find-vscode] No VS Code window found");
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
        eprintln!("[activate-window] Activating hwnd: {:?}", hwnd);

        let is_minimized = IsIconic(hwnd).as_bool();
        eprintln!("[activate-window] Is minimized: {}", is_minimized);

        let show_result = if is_minimized {
            ShowWindow(hwnd, SW_RESTORE)
        } else {
            ShowWindow(hwnd, SW_SHOW)
        };
        eprintln!("[activate-window] ShowWindow result: {:?}", show_result);

        // Get current foreground window for debugging
        let fg_window = GetForegroundWindow();
        eprintln!("[activate-window] Current foreground window: {:?}", fg_window);

        let fg_result = SetForegroundWindow(hwnd);
        eprintln!("[activate-window] SetForegroundWindow result: {:?}", fg_result);

        // Check if it worked
        let new_fg_window = GetForegroundWindow();
        eprintln!("[activate-window] New foreground window: {:?}", new_fg_window);

        if new_fg_window == hwnd {
            eprintln!("[activate-window] SUCCESS: Window is now foreground");
        } else {
            eprintln!("[activate-window] WARNING: Window is NOT foreground (expected {:?}, got {:?})", hwnd, new_fg_window);
        }
    }
}

/// Detect terminal type by checking process tree.
#[cfg(target_os = "windows")]
pub fn detect_terminal_type(pid: u32) -> crate::types::TerminalType {
    use crate::types::TerminalType;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
    };
    use windows::Win32::Foundation::CloseHandle;

    eprintln!("[detect-terminal] Starting detection for pid: {}", pid);

    if pid == 0 {
        eprintln!("[detect-terminal] PID is 0, returning Other");
        return TerminalType::Other;
    }

    unsafe {
        let snapshot = match CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) {
            Ok(handle) => handle,
            Err(e) => {
                eprintln!("[detect-terminal] Failed to create snapshot: {:?}", e);
                return TerminalType::Other;
            }
        };

        // Build parent -> process mapping
        let mut parent_map: std::collections::HashMap<u32, (u32, String)> = std::collections::HashMap::new();
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };

        if Process32FirstW(snapshot, &mut entry).is_ok() {
            loop {
                let process_name = String::from_utf16_lossy(&entry.szExeFile)
                    .trim_end_matches('\0')
                    .to_lowercase();
                parent_map.insert(entry.th32ProcessID, (entry.th32ParentProcessID, process_name));

                if Process32NextW(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }

        let _ = CloseHandle(snapshot);

        eprintln!("[detect-terminal] Built process map with {} entries", parent_map.len());

        // Walk up the process tree to find terminal
        let mut current_pid = pid;
        let mut depth = 0;
        while depth < 10 {
            if let Some((parent_pid, process_name)) = parent_map.get(&current_pid) {
                eprintln!("[detect-terminal] Depth {}: pid={}, name='{}', parent={}", depth, current_pid, process_name, parent_pid);
                let name = process_name.trim();
                if name.contains("code.exe") {
                    eprintln!("[detect-terminal] Found VSCode!");
                    return TerminalType::VSCode;
                } else if name.contains("cursor.exe") {
                    eprintln!("[detect-terminal] Found Cursor!");
                    return TerminalType::Cursor;
                } else if name.contains("windowsterminal.exe") || name.contains("wt.exe") {
                    eprintln!("[detect-terminal] Found WindowsTerminal!");
                    return TerminalType::WindowsTerminal;
                }
                current_pid = *parent_pid;
                depth += 1;
            } else {
                eprintln!("[detect-terminal] No parent found for pid {} at depth {}", current_pid, depth);
                break;
            }
        }
    }

    eprintln!("[detect-terminal] No terminal found, returning Other");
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
