pub mod types;
pub mod store;
pub mod discovery;
pub mod settings;
pub mod http_server;
pub mod window_manager;
pub mod commands;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use store::new_shared_store;
use tauri::{Emitter, Manager, WebviewWindow};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{TrayIconBuilder, TrayIconEvent};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let shared_store = new_shared_store();
    let auto_hidden: Arc<AtomicBool> = Arc::new(AtomicBool::new(false));

    tauri::Builder::default()
        .manage(shared_store.clone())
        .manage(auto_hidden.clone())
        .invoke_handler(tauri::generate_handler![
            commands::respond_to_hook,
            commands::jump_to_session,
            commands::resize_window,
            commands::get_sessions,
            commands::set_window_shape,
            commands::quit_app,
            commands::hide_window,
        ])
        .setup(move |app| {
            let store = app.state::<store::SharedStore>().inner().clone();
            let app_handle = app.handle().clone();

            // Start HTTP server
            let store_http = store.clone();
            let app_http = app_handle.clone();
            tauri::async_runtime::spawn(async move {
                // Read the port we last wrote into settings.json; try to reuse it.
                let old_port = settings::read_configured_port();
                eprintln!("HTTP hook server: preferred port={:?}", old_port);

                match http_server::start(store_http, app_http.clone(), old_port).await {
                    Ok(port) => {
                        eprintln!("HTTP hook server on port {}", port);

                        let result = match old_port {
                            Some(op) if op != port => {
                                // Port changed — remove old URL entries, add new ones.
                                settings::update_hook_port(op, port).map(|_| true)
                            }
                            _ => settings::setup_hooks(port),
                        };

                        match result {
                            Ok(true) => {
                                let _ = app_http.emit("hooks-configured", ());
                                eprintln!("Hooks written to settings.json (port={})", port);
                            }
                            Ok(false) => eprintln!("Hooks already configured on port {}", port),
                            Err(e) => eprintln!("Failed to write hooks: {}", e),
                        }
                    }
                    Err(e) => eprintln!("HTTP server failed: {}", e),
                }
            });

            // Start session discovery
            let store_disc = store.clone();
            let app_disc = app_handle.clone();
            let auto_hidden_disc = auto_hidden.clone();
            tauri::async_runtime::spawn(async move {
                discovery::run_discovery(store_disc, app_disc, auto_hidden_disc).await;
            });

            // Configure the window
            let window = app.get_webview_window("main").unwrap();
            setup_window(&window);

            // Setup tray icon
            setup_tray(app, auto_hidden)?;

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error running tauri application");
}

fn setup_window(window: &WebviewWindow) {
    // Center at top of primary monitor — use same logic as resize_window
    let scale = window.scale_factor().unwrap_or(1.0);

    // Try to get monitor containing the window first, then primary
    let monitor = window.current_monitor()
        .ok()
        .flatten()
        .or_else(|| window.primary_monitor().ok().flatten());

    let screen_w = monitor
        .map(|m| m.size().width as i32)
        .unwrap_or(1920);

    let win_w_logical = 580i32; // always panel width — never changes horizontally
    let x = ((screen_w as f64 - win_w_logical as f64 * scale) / 2.0).round() as i32;
    let _ = window.set_position(tauri::PhysicalPosition::new(x.max(0), 0));

    // Set always-on-top, non-activating (Windows only)
    #[cfg(target_os = "windows")]
    {
        set_window_flags(window);
        // Set initial window shape to collapsed pill (sides click-through)
        let _ = set_initial_window_shape(window);
    }

    let _ = window.show();
}

/// Set initial window shape to collapsed pill shape (280px centered)
#[cfg(target_os = "windows")]
fn set_initial_window_shape(window: &WebviewWindow) -> Result<(), String> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Gdi::{CombineRgn, CreateRectRgn, CreateRoundRectRgn, SetWindowRgn, RGN_OR};

    let scale = window.scale_factor().unwrap_or(1.0);

    // Collapsed: 280px wide pill centered in 580px window
    let x1 = (150.0 * scale).round() as i32;
    let y1 = 0;
    let x2 = (430.0 * scale).round() as i32; // 150+280=430
    let y2 = (52.0 * scale).round() as i32;
    let corner = (26.0 * scale).round() as i32;

    eprintln!("[set_initial_window_shape] scale={} region=({}, {}, {}, {}) corners={}",
        scale, x1, y1, x2, y2, corner);

    if let Ok(hwnd) = window.hwnd() {
        let hwnd = HWND(hwnd.0 as _);
        unsafe {
            // Ensure window flags are set correctly before applying shape
            commands::ensure_window_flags(hwnd);
            // Collapsed pill: top flat (attached to screen top), bottom rounded
            let flat_height = y2 - corner; // 52 - 26 = 26 (half height)
            let rgn_flat = CreateRectRgn(x1, y1, x2, flat_height);
            let rgn_bottom = CreateRoundRectRgn(x1, y1, x2, y2, corner, corner);
            let rgn_combined = CreateRectRgn(x1, y1, x2, y2);
            CombineRgn(Some(rgn_combined), Some(rgn_flat), Some(rgn_bottom), RGN_OR);
            let _ = SetWindowRgn(hwnd, Some(rgn_combined), true);
        }
    }
    Ok(())
}

fn setup_tray(app: &mut tauri::App, auto_hidden: Arc<AtomicBool>) -> Result<(), Box<dyn std::error::Error>> {
    // Create menu items
    let show_i = MenuItem::with_id(app, "show", "显示/隐藏", true, None::<&str>)?;
    let quit_i = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;

    let menu = Menu::with_items(app, &[&show_i, &quit_i])?;

    let auto_hidden_tray = auto_hidden.clone();

    let _ = TrayIconBuilder::new()
        .icon(app.default_window_icon().unwrap().clone())
        .tooltip("win-notchi")
        .menu(&menu)
        .on_menu_event(move |app: &tauri::AppHandle, event| {
            match event.id().as_ref() {
                "show" => {
                    // User manually toggled — clear auto-hidden flag
                    auto_hidden.store(false, Ordering::Relaxed);
                    if let Some(window) = app.get_webview_window("main") {
                        let is_visible = window.is_visible().unwrap_or(false);
                        eprintln!("[tray] show clicked, is_visible={}", is_visible);
                        if is_visible {
                            let r = window.hide();
                            eprintln!("[tray] -> hide() result={:?}", r);
                        } else {
                            let r = window.show();
                            eprintln!("[tray] -> show() result={:?}", r);
                        }
                    } else {
                        eprintln!("[tray] show clicked but window not found");
                    }
                }
                "quit" => {
                    if let Err(e) = settings::remove_hooks() {
                        eprintln!("[tray] Failed to remove hooks on exit: {}", e);
                    }
                    app.exit(0);
                }
                _ => {}
            }
        })
        .on_tray_icon_event(move |tray: &tauri::tray::TrayIcon, event| {
            if let TrayIconEvent::Click { .. } = event {
                // User manually toggled — clear auto-hidden flag
                auto_hidden_tray.store(false, Ordering::Relaxed);
                let app = tray.app_handle();
                if let Some(window) = app.get_webview_window("main") {
                    let is_visible = window.is_visible().unwrap_or(false);
                    if is_visible {
                        let _ = window.hide();
                    } else {
                        let _ = window.show();
                    }
                }
            }
        })
        .build(app)?;

    Ok(())
}

#[cfg(target_os = "windows")]
fn set_window_flags(window: &WebviewWindow) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::*;

    if let Ok(hwnd) = window.hwnd() {
        let hwnd = HWND(hwnd.0 as _);
        unsafe {
            // Remove title bar and border styles to ensure frameless appearance
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
            let new_style = style & !(WS_CAPTION.0 | WS_THICKFRAME.0 | WS_SYSMENU.0 | WS_MAXIMIZEBOX.0 | WS_MINIMIZEBOX.0);
            SetWindowLongPtrW(hwnd, GWL_STYLE, new_style as isize);

            // Non-activating tool window (no taskbar entry)
            let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            let new_ex_style = ex_style
                | WS_EX_NOACTIVATE.0
                | WS_EX_TOOLWINDOW.0
                | WS_EX_LAYERED.0;  // Layered window for transparency
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new_ex_style as isize);
        }
    }
}

