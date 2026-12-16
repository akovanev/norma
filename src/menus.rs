//! Application menus and keyboard shortcuts.

use gpui::{KeyBinding, Menu, MenuItem};

use crate::workspace::{OpenFolder, Quit};

pub fn key_bindings() -> Vec<KeyBinding> {
    if cfg!(target_os = "macos") {
        vec![
            KeyBinding::new("cmd-o", OpenFolder, None),
            KeyBinding::new("cmd-q", Quit, None),
        ]
    } else {
        vec![KeyBinding::new("ctrl-o", OpenFolder, None)]
    }
}

/// The application menus. macOS shows them in the system menu bar; elsewhere
/// the workspace draws them at the top of the window.
pub fn menus() -> Vec<Menu> {
    if cfg!(target_os = "macos") {
        vec![
            // On macOS the first menu is the application menu.
            Menu::new("Orion").items([MenuItem::action("Quit Orion", Quit)]),
            Menu::new("File").items([MenuItem::action("Open Folder…", OpenFolder)]),
        ]
    } else {
        vec![Menu::new("File").items([
            MenuItem::action("Open Folder…", OpenFolder),
            MenuItem::separator(),
            MenuItem::action("Exit", Quit),
        ])]
    }
}
