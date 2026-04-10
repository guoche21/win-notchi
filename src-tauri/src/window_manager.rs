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
/// Strategy based on terminal_type, with host_pid for precise window matching:
///   1. host_pid present → find_window_by_pid (precise, works for all types)
///   2. host_pid absent → fallback to class/title-based search (legacy path)
///   3. Last resort: any WT window
#[cfg(target_os = "windows")]
pub fn jump_to_session_window(
    session_pid: u32,
    session_name: &str,
    session_cwd: &str,
    terminal_type: crate::types::TerminalType,
    host_pid: Option<u32>,
) -> Result<(), String> {
    use crate::types::TerminalType;

    eprintln!("[jump] ==========================================");
    eprintln!("[jump] session='{}' session_pid={} cwd='{}' terminal_type={:?} host_pid={:?}",
        session_name, session_pid, session_cwd, terminal_type, host_pid);

    // If cached detection failed (Other/None), re-detect now with the live process tree
    let (terminal_type, host_pid) = if terminal_type == TerminalType::Other && host_pid.is_none() {
        eprintln!("[jump] Cached detection was Other/None, re-detecting from pid={}", session_pid);
        let (t, p) = detect_terminal_type(session_pid);
        eprintln!("[jump] Re-detected: terminal_type={:?} host_pid={:?}", t, p);
        (t, p)
    } else {
        (terminal_type, host_pid)
    };

    // Primary path: use host_pid for precise window matching
    if let Some(pid) = host_pid {
        match terminal_type {
            TerminalType::WindowsTerminal => {
                // Find the specific WT window by PID, then select the right tab
                if let Some(hwnd) = find_window_by_pid(pid) {
                    eprintln!("[jump] Found WT window by host_pid: {:?}", hwnd);
                    // Try to select the tab by name within this specific window
                    if find_and_activate_tab_in_window(hwnd, session_name) {
                        eprintln!("[jump] SUCCESS: WT tab selected");
                        return Ok(());
                    }
                    // Tab selection failed, but still activate the correct window
                    eprintln!("[jump] Tab not found, activating WT window anyway");
                    activate_window(hwnd);
                    return Ok(());
                }
                eprintln!("[jump] host_pid {} not found as window, trying tab search fallback", pid);
                if find_and_activate_tab_by_title(session_name) {
                    return Ok(());
                }
            }
            TerminalType::VSCode | TerminalType::Cursor => {
                if let Some(hwnd) = find_window_by_pid(pid) {
                    eprintln!("[jump] Found editor window by host_pid: {:?}", hwnd);
                    activate_window(hwnd);
                    return Ok(());
                }
                eprintln!("[jump] host_pid {} not found as window, trying class-based fallback", pid);
                if let Some(hwnd) = find_vscode_window() {
                    activate_window(hwnd);
                    return Ok(());
                }
            }
            TerminalType::GitBash => {
                if let Some(hwnd) = find_window_by_pid(pid) {
                    eprintln!("[jump] Found mintty window by host_pid: {:?}", hwnd);
                    activate_window(hwnd);
                    return Ok(());
                }
                eprintln!("[jump] host_pid {} not found as window", pid);
            }
            TerminalType::Standalone => {
                // Console windows are owned by conhost, not the shell.
                // Try find_window_by_pid first (works on some Windows versions),
                // then fall back to console window title matching.
                if let Some(hwnd) = find_window_by_pid(pid) {
                    eprintln!("[jump] Found standalone window by host_pid: {:?}", hwnd);
                    activate_window(hwnd);
                    return Ok(());
                }
                eprintln!("[jump] host_pid {} not found as window, trying console title match", pid);
                if let Some(hwnd) = find_console_window(session_cwd) {
                    eprintln!("[jump] Found console window by title match: {:?}", hwnd);
                    activate_window(hwnd);
                    return Ok(());
                }
            }
            TerminalType::Other => {
                if let Some(hwnd) = find_window_by_pid(pid) {
                    eprintln!("[jump] Found window by host_pid: {:?}", hwnd);
                    activate_window(hwnd);
                    return Ok(());
                }
            }
        }
    }

    // Fallback path: no host_pid or host_pid didn't yield a window
    // Used for legacy sessions and edge cases
    eprintln!("[jump] Falling back to legacy search strategies");
    match terminal_type {
        TerminalType::VSCode | TerminalType::Cursor => {
            if let Some(hwnd) = find_vscode_window() {
                eprintln!("[jump] Legacy: found VS Code window");
                activate_window(hwnd);
                return Ok(());
            }
        }
        TerminalType::WindowsTerminal => {
            if find_and_activate_tab_by_title(session_name) {
                eprintln!("[jump] Legacy: found WT tab by title");
                return Ok(());
            }
        }
        TerminalType::Standalone => {
            if let Some(hwnd) = find_console_window(session_cwd) {
                eprintln!("[jump] Legacy: found console window by title");
                activate_window(hwnd);
                return Ok(());
            }
        }
        _ => {
            // Try everything
            if let Some(hwnd) = find_console_window(session_cwd) {
                activate_window(hwnd);
                return Ok(());
            }
            if find_and_activate_tab_by_title(session_name) {
                return Ok(());
            }
            if let Some(hwnd) = find_vscode_window() {
                activate_window(hwnd);
                return Ok(());
            }
        }
    }

    // Last resort: any visible WT window
    eprintln!("[jump] Last resort: any WT window");
    if let Some(&hwnd) = find_all_wt_windows().first() {
        eprintln!("[jump] Activating any WT window: {:?}", hwnd);
        activate_window(hwnd);
        return Ok(());
    }

    eprintln!("[jump] FAILED: No terminal window found");
    Err(format!("No terminal window found for session '{}'", session_name))
}

/// Find the first visible top-level window owned by target_pid.
/// Uses GetWindowThreadProcessId to precisely match HWND to process.
#[cfg(target_os = "windows")]
fn find_window_by_pid(target_pid: u32) -> Option<windows::Win32::Foundation::HWND> {
    use windows::Win32::Foundation::{HWND, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::*;

    struct Ctx {
        target_pid: u32,
        result: Option<HWND>,
    }

    unsafe extern "system" fn callback(hwnd: HWND, lparam: LPARAM) -> windows::core::BOOL {
        let ctx = &mut *(lparam.0 as *mut Ctx);

        // Skip invisible and child windows
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        if style & WS_VISIBLE.0 == 0 || style & WS_CHILD.0 != 0 {
            return windows::core::BOOL(1);
        }

        // Check window owner PID
        let mut owning_pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut owning_pid));
        if owning_pid != ctx.target_pid {
            return windows::core::BOOL(1);
        }

        // Require a non-empty title (filters out ghost/helper windows)
        let mut buf = [0u16; 256];
        let title_len = GetWindowTextW(hwnd, &mut buf);
        if title_len == 0 {
            return windows::core::BOOL(1);
        }

        let title = String::from_utf16_lossy(&buf[..title_len as usize]);
        eprintln!("[find-by-pid] Match: hwnd={:?} pid={} title='{}'", hwnd, ctx.target_pid, title);
        ctx.result = Some(hwnd);
        windows::core::BOOL(0) // stop enumeration
    }

    let mut ctx = Ctx { target_pid, result: None };
    unsafe {
        let _ = EnumWindows(Some(callback), LPARAM(&mut ctx as *mut _ as isize));
    }

    if ctx.result.is_none() {
        eprintln!("[find-by-pid] No window found for pid={}", target_pid);
    }
    ctx.result
}

/// Use UI Automation to find and select a tab by title within a single WT HWND.
/// Returns true if the tab was found and selected.
#[cfg(target_os = "windows")]
fn find_and_activate_tab_in_window(hwnd: windows::Win32::Foundation::HWND, title: &str) -> bool {
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
    };
    use windows::Win32::System::Variant::VARIANT;
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, IUIAutomation, IUIAutomationSelectionItemPattern,
        TreeScope_Descendants,
        UIA_ControlTypePropertyId, UIA_SelectionItemPatternId,
        UIA_TabControlTypeId, UIA_TabItemControlTypeId,
    };
    use windows::core::Interface;

    eprintln!("[find-tab-in-window] hwnd={:?} title='{}'", hwnd, title);

    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);

        let found = (|| -> Option<()> {
            let uia: IUIAutomation =
                CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;

            let root = uia.ElementFromHandle(hwnd).ok()?;

            // Find the tab control
            let tab_cond = uia
                .CreatePropertyCondition(
                    UIA_ControlTypePropertyId,
                    &VARIANT::from(UIA_TabControlTypeId.0),
                )
                .ok()?;

            let tab_view = match root.FindFirst(TreeScope_Descendants, &tab_cond) {
                Ok(v) => v,
                Err(_) => {
                    eprintln!("[find-tab-in-window] No tab control found");
                    return None;
                }
            };

            // Find all tab items
            let item_cond = uia
                .CreatePropertyCondition(
                    UIA_ControlTypePropertyId,
                    &VARIANT::from(UIA_TabItemControlTypeId.0),
                )
                .ok()?;

            let items = tab_view.FindAll(TreeScope_Descendants, &item_cond).ok()?;
            let count = items.Length().ok()?;
            eprintln!("[find-tab-in-window] Found {} tabs", count);

            // If only one tab, just activate the window — no need for tab selection
            if count == 1 {
                eprintln!("[find-tab-in-window] Only one tab, activating window directly");
                activate_window(hwnd);
                return Some(());
            }

            // Try to match tab by title (exact, then ends_with, then contains)
            let mut best_match: Option<(i32, windows::Win32::UI::Accessibility::IUIAutomationElement)> = None;

            for i in 0..count {
                let item = match items.GetElement(i) {
                    Ok(el) => el,
                    Err(_) => continue,
                };
                let name = match item.CurrentName() {
                    Ok(n) => n.to_string(),
                    Err(_) => continue,
                };
                eprintln!("[find-tab-in-window] Tab {}: '{}'", i, name);

                let score = if name == title {
                    3 // exact match
                } else if name.ends_with(title) {
                    2 // suffix match (WT may prepend icon)
                } else if name.contains(title) || title.contains(&name) {
                    1 // substring match
                } else {
                    0
                };

                if score > 0 {
                    if best_match.as_ref().map_or(true, |(s, _)| score > *s) {
                        best_match = Some((score, item));
                    }
                }
            }

            if let Some((score, item)) = best_match {
                eprintln!("[find-tab-in-window] Best match (score={}), selecting...", score);
                if let Ok(raw) = item.GetCurrentPattern(UIA_SelectionItemPatternId) {
                    if let Ok(pattern) = raw.cast::<IUIAutomationSelectionItemPattern>() {
                        let _ = pattern.Select();
                        activate_window(hwnd);
                        return Some(());
                    }
                }
            }

            eprintln!("[find-tab-in-window] No matching tab found for '{}'", title);
            None
        })();

        CoUninitialize();
        found.is_some()
    }
}

/// Use UI Automation to find a tab by title across all WT windows and select it.
/// Legacy fallback used when host_pid is not available.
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

            for (win_idx, hwnd) in wt_windows.iter().enumerate() {
                eprintln!("[find-tab] Checking window {}: {:?}", win_idx, hwnd);

                let root = match uia.ElementFromHandle(*hwnd) {
                    Ok(r) => r,
                    Err(e) => {
                        eprintln!("[find-tab]   ElementFromHandle failed: {:?}", e);
                        continue;
                    }
                };

                let win_name = root.CurrentName().ok()?.to_string();
                eprintln!("[find-tab]   Window name: '{}'", win_name);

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
                        dump_all_children(&uia, &root, 0);
                        continue;
                    }
                };

                let item_cond = uia
                    .CreatePropertyCondition(
                        UIA_ControlTypePropertyId,
                        &VARIANT::from(UIA_TabItemControlTypeId.0),
                    )
                    .ok()?;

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

                    // WT may add icon prefix; check exact, suffix, or substring match
                    if name_str == title || name_str.ends_with(title) || name_str.contains(title) {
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

                // Fallback: name-based search if no tab items found
                if count == 0 {
                    eprintln!("[find-tab]   Trying name-based search...");
                    let name_cond = uia
                        .CreatePropertyCondition(
                            UIA_NamePropertyId,
                            &VARIANT::from(title),
                        )
                        .ok()?;
                    if let Ok(named_el) = root.FindFirst(TreeScope_Descendants, &name_cond) {
                        eprintln!("[find-tab]   Found element with name '{}'", title);
                        if let Ok(raw) = named_el.GetCurrentPattern(UIA_SelectionItemPatternId) {
                            if let Ok(pattern) = raw.cast::<IUIAutomationSelectionItemPattern>() {
                                let _ = pattern.Select();
                                activate_window(*hwnd);
                                return Some(());
                            }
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

/// Find VS Code/Cursor window by class name.
/// Legacy fallback for sessions without host_pid.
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
                let title_len = GetWindowTextW(hwnd, &mut buf);
                let title = if title_len > 0 {
                    String::from_utf16_lossy(&buf[..title_len as usize])
                } else {
                    "(no title)".to_string()
                };

                eprintln!("[find-vscode] Checking window: hwnd={:?}, class='{}', title='{}'", hwnd, class, title);

                // Skip windows with no title — these are Electron helper/background windows
                if title_len == 0 || title == "(no title)" {
                    eprintln!("[find-vscode] Skipping no-title window");
                    return windows::core::BOOL(1);
                }

                let title_lower = title.to_lowercase();

                // Positive check: must look like an editor window
                let is_editor = title_lower.contains("visual studio code")
                    || title_lower.contains("cursor")
                    || title_lower.contains("code -")
                    || title_lower.contains("- code")
                    || title_lower.ends_with(".rs")
                    || title_lower.ends_with(".ts")
                    || title_lower.ends_with(".tsx")
                    || title_lower.ends_with(".js")
                    || title_lower.ends_with(".go")
                    || title_lower.ends_with(".py")
                    || title_lower.ends_with(".md")
                    || title_lower.ends_with(".json")
                    || title_lower.ends_with(".toml")
                    || title_lower.ends_with(".html")
                    || title_lower.ends_with(".css")
                    || title_lower.contains("[extension development host]");

                // Negative check: known browser indicators
                let is_browser = title_lower.contains("google chrome")
                    || title_lower.contains("microsoft edge")
                    || title_lower.contains("firefox")
                    || title_lower.contains("opera")
                    || title_lower.contains("brave")
                    || title_lower.contains("vivaldi")
                    || title_lower.contains("- 用户")
                    || title_lower.contains("和另外")
                    || title_lower.contains("个页面");

                if is_browser {
                    eprintln!("[find-vscode] Skipping browser window: '{}'", title);
                } else if is_editor {
                    eprintln!("[find-vscode] MATCH! Found editor window: {:?} '{}'", hwnd, title);
                    ctx.result = Some(hwnd);
                    return windows::core::BOOL(0);
                } else {
                    eprintln!("[find-vscode] Skipping unknown Chrome_WidgetWin: '{}'", title);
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

/// Find a console window (standalone PowerShell/cmd) by matching the window title
/// against the session CWD. Console windows are owned by conhost.exe so we can't
/// match by shell PID — we match by title instead.
#[cfg(target_os = "windows")]
fn find_console_window(cwd: &str) -> Option<windows::Win32::Foundation::HWND> {
    use windows::Win32::Foundation::{HWND, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::*;

    // Extract last path component for matching
    let cwd_last = cwd.split(['/', '\\'])
        .filter(|s| !s.is_empty())
        .last()
        .unwrap_or("");

    struct Ctx {
        cwd: String,
        cwd_last: String,
        result: Option<HWND>,
    }

    unsafe extern "system" fn callback(hwnd: HWND, lparam: LPARAM) -> windows::core::BOOL {
        let ctx = &mut *(lparam.0 as *mut Ctx);

        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        if style & WS_VISIBLE.0 == 0 || style & WS_CHILD.0 != 0 {
            return windows::core::BOOL(1);
        }

        let mut class_buf = [0u16; 64];
        let class_len = GetClassNameW(hwnd, &mut class_buf);
        if class_len == 0 {
            return windows::core::BOOL(1);
        }
        let class = String::from_utf16_lossy(&class_buf[..class_len as usize]);

        // Only check console windows
        if class != "ConsoleWindowClass" {
            return windows::core::BOOL(1);
        }

        let mut title_buf = [0u16; 512];
        let title_len = GetWindowTextW(hwnd, &mut title_buf);
        if title_len == 0 {
            return windows::core::BOOL(1);
        }
        let title = String::from_utf16_lossy(&title_buf[..title_len as usize]);

        eprintln!("[find-console] Checking: hwnd={:?} class='{}' title='{}'", hwnd, class, title);

        let title_lower = title.to_lowercase();
        let cwd_lower = ctx.cwd.to_lowercase();
        let cwd_last_lower = ctx.cwd_last.to_lowercase();

        // Match: title contains the full CWD path or its last component
        if title_lower.contains(&cwd_lower) || title_lower.contains(&cwd_last_lower) {
            eprintln!("[find-console] MATCH by CWD!");
            ctx.result = Some(hwnd);
            return windows::core::BOOL(0);
        }

        windows::core::BOOL(1)
    }

    let mut ctx = Ctx {
        cwd: cwd.to_string(),
        cwd_last: cwd_last.to_string(),
        result: None,
    };
    unsafe {
        let _ = EnumWindows(Some(callback), LPARAM(&mut ctx as *mut _ as isize));
    }

    if ctx.result.is_none() {
        eprintln!("[find-console] No ConsoleWindowClass window matching cwd='{}'", cwd);
    }
    ctx.result
}

/// Bring a window to front, using AttachThreadInput to bypass focus-stealing prevention.
#[cfg(target_os = "windows")]
fn activate_window(hwnd: windows::Win32::Foundation::HWND) {
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::Win32::System::Threading::AttachThreadInput;
    unsafe {
        eprintln!("[activate-window] Activating hwnd: {:?}", hwnd);

        // Restore if minimized
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }

        // AttachThreadInput trick: attach target window's thread to the current
        // foreground thread so SetForegroundWindow works even with focus-stealing prevention.
        let fg_hwnd = GetForegroundWindow();
        let mut fg_pid: u32 = 0;
        let fg_thread = GetWindowThreadProcessId(fg_hwnd, Some(&mut fg_pid));
        let mut target_pid: u32 = 0;
        let target_thread = GetWindowThreadProcessId(hwnd, Some(&mut target_pid));

        let attached = fg_thread != 0 && fg_thread != target_thread;
        if attached {
            let _ = AttachThreadInput(target_thread, fg_thread, true);
        }

        let _ = BringWindowToTop(hwnd);
        let fg_result = SetForegroundWindow(hwnd);
        eprintln!("[activate-window] SetForegroundWindow result: {:?}", fg_result);

        if attached {
            let _ = AttachThreadInput(target_thread, fg_thread, false);
        }

        let new_fg = GetForegroundWindow();
        if new_fg == hwnd {
            eprintln!("[activate-window] SUCCESS: Window is now foreground");
        } else {
            eprintln!("[activate-window] WARNING: Window is NOT foreground (expected {:?}, got {:?})", hwnd, new_fg);
        }
    }
}

/// Detect terminal type by walking the process tree.
/// Returns (TerminalType, Option<host_pid>) where host_pid is the PID of the
/// top-level host process (the one that owns the visible window).
#[cfg(target_os = "windows")]
pub fn detect_terminal_type(pid: u32) -> (crate::types::TerminalType, Option<u32>) {
    use crate::types::TerminalType;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
    };
    use windows::Win32::Foundation::CloseHandle;

    eprintln!("[detect-terminal] Starting detection for pid: {}", pid);

    if pid == 0 {
        eprintln!("[detect-terminal] PID is 0, returning Other");
        return (TerminalType::Other, None);
    }

    unsafe {
        let snapshot = match CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) {
            Ok(handle) => handle,
            Err(e) => {
                eprintln!("[detect-terminal] Failed to create snapshot: {:?}", e);
                return (TerminalType::Other, None);
            }
        };

        // Build parent -> process mapping: pid -> (parent_pid, process_name_lowercase)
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

        // Walk up the process tree
        let mut current_pid = pid;
        let mut depth = 0;

        // State for tracking editor processes (need to find topmost code.exe/cursor.exe)
        let mut editor_type: Option<TerminalType> = None;
        let mut editor_topmost_pid: u32 = 0;
        // Track conhost/openconsole as a potential Standalone indicator
        let mut conhost_pid: Option<u32> = None;
        // Track shell processes (powershell/pwsh/cmd/bash) for Standalone detection
        let mut shell_pid: Option<u32> = None;

        while depth < 15 {
            let (parent_pid, process_name) = match parent_map.get(&current_pid) {
                Some(v) => v,
                None => {
                    eprintln!("[detect-terminal] No parent found for pid {} at depth {}", current_pid, depth);
                    break;
                }
            };
            let name = process_name.trim();
            eprintln!("[detect-terminal] Depth {}: pid={}, name='{}', parent={}", depth, current_pid, name, parent_pid);

            if name.contains("windowsterminal.exe") || name.contains("wt.exe") {
                eprintln!("[detect-terminal] Found WindowsTerminal! pid={}", current_pid);
                return (TerminalType::WindowsTerminal, Some(current_pid));
            }

            if name.contains("mintty.exe") {
                eprintln!("[detect-terminal] Found mintty (Git Bash)! pid={}", current_pid);
                return (TerminalType::GitBash, Some(current_pid));
            }

            if name.contains("code.exe") {
                editor_type = Some(TerminalType::VSCode);
                editor_topmost_pid = current_pid;
                eprintln!("[detect-terminal] Found code.exe at pid={}, continuing up for topmost", current_pid);
            } else if name.contains("cursor.exe") {
                editor_type = Some(TerminalType::Cursor);
                editor_topmost_pid = current_pid;
                eprintln!("[detect-terminal] Found cursor.exe at pid={}, continuing up for topmost", current_pid);
            } else if editor_type.is_some() {
                eprintln!("[detect-terminal] Editor chain ended at non-editor '{}'. Topmost editor pid={}", name, editor_topmost_pid);
                return (editor_type.unwrap(), Some(editor_topmost_pid));
            }

            // Track conhost/openconsole — DON'T return, they appear in WT trees too
            if name.contains("conhost.exe") || name.contains("openconsole.exe") {
                eprintln!("[detect-terminal] Noted conhost/openconsole at pid={}, continuing up", current_pid);
                conhost_pid = Some(current_pid);
            }

            // Track shell processes for Standalone detection
            if shell_pid.is_none()
                && (name.contains("powershell.exe")
                    || name.contains("pwsh.exe")
                    || name.contains("cmd.exe")
                    || name == "bash.exe")
            {
                eprintln!("[detect-terminal] Noted shell process '{}' at pid={}", name, current_pid);
                shell_pid = Some(current_pid);
            }

            current_pid = *parent_pid;
            depth += 1;
        }

        // If we ran out of tree but had found an editor, return what we have
        if let Some(t) = editor_type {
            eprintln!("[detect-terminal] Reached tree root with editor: pid={}", editor_topmost_pid);
            return (t, Some(editor_topmost_pid));
        }

        // If we saw conhost/openconsole but nothing else → standalone terminal
        if let Some(cpid) = conhost_pid {
            eprintln!("[detect-terminal] Only found conhost (no WT/editor above). Standalone: pid={}", cpid);
            return (TerminalType::Standalone, Some(cpid));
        }

        // If we saw a shell process (powershell/pwsh/cmd) launched from explorer/etc
        // → standalone terminal (no conhost in tree on modern Windows)
        if let Some(spid) = shell_pid {
            eprintln!("[detect-terminal] Found standalone shell at pid={}", spid);
            return (TerminalType::Standalone, Some(spid));
        }
    }

    eprintln!("[detect-terminal] No terminal found, returning Other");
    (TerminalType::Other, None)
}

#[cfg(not(target_os = "windows"))]
pub fn detect_terminal_type(_pid: u32) -> (crate::types::TerminalType, Option<u32>) {
    (crate::types::TerminalType::Other, None)
}

/// Stub for non-Windows builds.
#[cfg(not(target_os = "windows"))]
pub fn set_wt_tab_title(_name: &str) {}

#[cfg(not(target_os = "windows"))]
pub fn jump_to_session_window(
    _session_pid: u32,
    _session_name: &str,
    _session_cwd: &str,
    _terminal_type: crate::types::TerminalType,
    _host_pid: Option<u32>,
) -> Result<(), String> {
    Err("Jump not supported on this platform".to_string())
}
