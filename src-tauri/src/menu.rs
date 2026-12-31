//! Native macOS menu bar.
//!
//! Items that need app state (rescan, cancel, navigate, reveal, trash) emit a
//! `menu-action` event with their id; the UI listens for it and acts on the
//! current selection.

use tauri::menu::{AboutMetadata, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::{AppHandle, Runtime};

/// Menu item ids forwarded to the UI as `menu-action` events.
pub const FORWARDED_ACTIONS: &[&str] = &[
    "rescan",
    "cancel-scan",
    "go-up",
    "go-home",
    "go-root",
    "reveal",
    "trash",
    "select-all",
];

pub fn build_menu<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
    let about = AboutMetadata {
        name: Some("dCleaner".to_string()),
        version: Some(env!("CARGO_PKG_VERSION").to_string()),
        comments: Some("Disk usage analyzer for macOS".to_string()),
        ..Default::default()
    };

    let app_menu = Submenu::with_items(
        app,
        "dCleaner",
        true,
        &[
            &PredefinedMenuItem::about(app, Some("About dCleaner"), Some(about))?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::services(app, None)?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::hide(app, Some("Hide dCleaner"))?,
            &PredefinedMenuItem::hide_others(app, Some("Hide Others"))?,
            &PredefinedMenuItem::show_all(app, Some("Show All"))?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::quit(app, Some("Quit dCleaner"))?,
        ],
    )?;

    let file_menu = Submenu::with_items(
        app,
        "File",
        true,
        &[&PredefinedMenuItem::close_window(
            app,
            Some("Close Window"),
        )?],
    )?;

    // Cmd+A is forwarded to the UI so it selects every listed item instead of
    // selecting text in the page.
    let select_all = MenuItem::with_id(app, "select-all", "Select All", true, Some("CmdOrCtrl+A"))?;
    let edit_menu = Submenu::with_items(
        app,
        "Edit",
        true,
        &[
            &PredefinedMenuItem::undo(app, None)?,
            &PredefinedMenuItem::redo(app, None)?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::cut(app, None)?,
            &PredefinedMenuItem::copy(app, None)?,
            &PredefinedMenuItem::paste(app, None)?,
            &PredefinedMenuItem::separator(app)?,
            &select_all,
        ],
    )?;

    let rescan = MenuItem::with_id(app, "rescan", "Rescan", true, Some("CmdOrCtrl+R"))?;
    let cancel = MenuItem::with_id(app, "cancel-scan", "Cancel Scan", true, Some("CmdOrCtrl+."))?;
    let go_up = MenuItem::with_id(app, "go-up", "Back", true, Some("CmdOrCtrl+["))?;
    let scan_menu = Submenu::with_items(
        app,
        "Scan",
        true,
        &[
            &rescan,
            &cancel,
            &PredefinedMenuItem::separator(app)?,
            &go_up,
        ],
    )?;

    let go_home = MenuItem::with_id(
        app,
        "go-home",
        "Home Folder",
        true,
        Some("CmdOrCtrl+Shift+H"),
    )?;
    let go_root = MenuItem::with_id(app, "go-root", "Macintosh HD", true, None::<&str>)?;
    let go_menu = Submenu::with_items(app, "Go", true, &[&go_home, &go_root])?;

    let reveal = MenuItem::with_id(
        app,
        "reveal",
        "Reveal in Finder",
        true,
        Some("CmdOrCtrl+Shift+R"),
    )?;
    let trash = MenuItem::with_id(
        app,
        "trash",
        "Move to Trash",
        true,
        Some("CmdOrCtrl+Backspace"),
    )?;
    let item_menu = Submenu::with_items(
        app,
        "Item",
        true,
        &[&reveal, &PredefinedMenuItem::separator(app)?, &trash],
    )?;

    let window_menu = Submenu::with_items(
        app,
        "Window",
        true,
        &[
            &PredefinedMenuItem::minimize(app, None)?,
            &PredefinedMenuItem::maximize(app, None)?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::bring_all_to_front(app, None)?,
        ],
    )?;

    Menu::with_items(
        app,
        &[
            &app_menu,
            &file_menu,
            &edit_menu,
            &scan_menu,
            &go_menu,
            &item_menu,
            &window_menu,
        ],
    )
}
