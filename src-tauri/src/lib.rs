mod commands;
mod dto;
mod junk_manager;
mod menu;
mod scan_manager;

use std::sync::Arc;

use tauri::Emitter;

use crate::junk_manager::JunkManager;
use crate::scan_manager::ScanManager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let result = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(Arc::new(ScanManager::new()))
        .manage(Arc::new(JunkManager::new()))
        .menu(menu::build_menu)
        .on_menu_event(|app, event| {
            let id = event.id().as_ref();
            if menu::FORWARDED_ACTIONS.contains(&id) {
                let _ = app.emit("menu-action", id);
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::start_scan,
            commands::cancel_scan,
            commands::get_children,
            commands::trash_nodes,
            commands::reveal_node,
            commands::get_sources,
            commands::scan_junk_root,
            commands::trash_junk_items,
            commands::reveal_junk_item,
        ])
        .run(tauri::generate_context!());

    if let Err(err) = result {
        eprintln!("dCleaner failed to start: {err}");
        std::process::exit(1);
    }
}
