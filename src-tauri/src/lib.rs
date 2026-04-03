pub mod types;
pub mod store;
pub mod discovery;
pub mod settings;
pub mod http_server;
pub mod window_manager;

use store::new_shared_store;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let store = new_shared_store();

    tauri::Builder::default()
        .manage(store)
        .plugin(tauri_plugin_opener::init())
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}