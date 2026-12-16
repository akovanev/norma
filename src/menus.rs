//! Application menus and keyboard shortcuts.

use gpui::{KeyBinding, Menu, MenuItem, OsAction};

use crate::workspace::{
    AddFolder, Copy, OpenFolder, OpenWorkspace, Quit, SaveWorkspaceAs, SelectAll,
};

pub fn key_bindings() -> Vec<KeyBinding> {
    if cfg!(target_os = "macos") {
        vec![
            KeyBinding::new("cmd-o", OpenFolder, None),
            KeyBinding::new("cmd-q", Quit, None),
            KeyBinding::new("cmd-c", Copy, None),
            KeyBinding::new("cmd-a", SelectAll, None),
        ]
    } else {
        vec![
            KeyBinding::new("ctrl-o", OpenFolder, None),
            KeyBinding::new("ctrl-c", Copy, None),
            KeyBinding::new("ctrl-a", SelectAll, None),
        ]
    }
}

/// The application menus. macOS shows them in the system menu bar; elsewhere
/// the workspace draws them at the top of the window.
pub fn menus() -> Vec<Menu> {
    let edit = Menu::new("Edit").items([
        MenuItem::os_action("Copy", Copy, OsAction::Copy),
        MenuItem::os_action("Select All", SelectAll, OsAction::SelectAll),
    ]);
    let mut file = vec![
        MenuItem::action("Open Folder…", OpenFolder),
        MenuItem::action("Add Folder to Workspace…", AddFolder),
        MenuItem::separator(),
        MenuItem::action("Open Workspace…", OpenWorkspace),
        MenuItem::action("Save Workspace As…", SaveWorkspaceAs),
    ];
    if cfg!(target_os = "macos") {
        vec![
            // On macOS the first menu is the application menu.
            Menu::new("Orion").items([MenuItem::action("Quit Orion", Quit)]),
            Menu::new("File").items(file),
            edit,
        ]
    } else {
        file.extend([MenuItem::separator(), MenuItem::action("Exit", Quit)]);
        vec![Menu::new("File").items(file), edit]
    }
}
