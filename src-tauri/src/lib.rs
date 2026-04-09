pub mod types;
pub mod store;
pub mod discovery;
pub mod settings;
pub mod http_server;
pub mod window_manager;
pub mod commands;

use store::new_shared_store;
use tauri::{Emitter, Manager, WebviewWindow};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let shared_store = new_shared_store();

    tauri::Builder::default()
        .manage(shared_store.clone())
        .invoke_handler(tauri::generate_handler![
            commands::respond_to_hook,
            commands::jump_to_session,
            commands::resize_window,
            commands::get_sessions,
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
            tauri::async_runtime::spawn(async move {
                discovery::run_discovery(store_disc, app_disc).await;
            });

            // Configure the window
            let window = app.get_webview_window("main").unwrap();
            setup_window(&window);

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error running tauri application");
}

fn setup_window(window: &WebviewWindow) {
    // Center at top of primary monitor — window is always PANEL_W (580) wide
    if let Ok(Some(monitor)) = window.primary_monitor() {
        let scale = window.scale_factor().unwrap_or(1.0);
        let screen_w = monitor.size().width as i32;
        let win_w_logical = 580i32; // always panel width — never changes horizontally
        let phys_w = (win_w_logical as f64 * scale).round() as i32;
        let x = (screen_w - phys_w) / 2;
        let _ = window.set_position(tauri::PhysicalPosition::new(x, 0));
    }

    // Set always-on-top, non-activating (Windows only)
    #[cfg(target_os = "windows")]
    set_window_flags(window);

    let _ = window.show();
}

#[cfg(target_os = "windows")]
fn set_window_flags(window: &WebviewWindow) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::*;

    if let Ok(hwnd) = window.hwnd() {
        let hwnd = HWND(hwnd.0 as _);
        unsafe {
            // Non-activating tool window (no taskbar entry)
            let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(
                hwnd,
                GWL_EXSTYLE,
                ex_style
                    | WS_EX_NOACTIVATE.0 as isize
                    | WS_EX_TOOLWINDOW.0 as isize,
            );
        }
    }
}
