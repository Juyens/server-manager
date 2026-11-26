// No console window next to the app in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod server;
mod state;

use tauri::{Emitter, Manager, WindowEvent};

use state::App;

fn main() {
    tauri::Builder::default()
        // Two windows changing the same folders would step on each other.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let config = app.path().app_config_dir()?;
            let cache = app.path().app_cache_dir()?;
            app.manage(App::new(&config, &cache));

            Ok(())
        })
        .on_window_event(|window, event| {
            // Closing must not cut the server off in the middle of a save.
            if let WindowEvent::CloseRequested { api, .. } = event
                && window.state::<App>().busy()
            {
                api.prevent_close();
                let _ = window.emit("close-blocked", ());
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::settings,
            commands::save_settings,
            commands::pick_folder,
            commands::pick_java,
            commands::load,
            commands::online,
            commands::icons,
            commands::open_config,
            commands::search,
            commands::apply,
            commands::cancel,
            commands::undo,
            commands::export,
            commands::start_server,
            commands::accept_eula,
            commands::stop_server,
            commands::send_command,
            commands::server_log,
            commands::quit,
        ])
        .run(tauri::generate_context!())
        .expect("the window could not be created");
}
