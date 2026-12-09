// No console window next to the app in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod server;
mod state;
mod update;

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
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(update::Found::default())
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
            commands::library_list,
            commands::save_settings,
            commands::set_instance,
            commands::set_memory,
            commands::select,
            commands::add_folder,
            commands::forget,
            commands::open_folder,
            commands::share,
            commands::server_files,
            commands::start_script,
            commands::make_start_script,
            commands::save_start_script,
            commands::unshare,
            commands::install_shared,
            commands::delete_server,
            commands::reinstall_server,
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
            commands::start_network,
            commands::stop_network,
            commands::accept_eula,
            commands::stop_server,
            commands::send_command,
            commands::server_log,
            commands::versions,
            commands::free_port,
            commands::create_server,
            commands::create_network,
            commands::network_view,
            commands::network_add,
            commands::network_remove,
            commands::network_port,
            commands::set_port,
            commands::network_bind,
            commands::network_order,
            commands::network_new_code,
            commands::network_online,
            commands::join_with_code,
            commands::quit,
            update::version,
            update::check_update,
            update::install_update,
        ])
        .run(tauri::generate_context!())
        .expect("the window could not be created");
}
