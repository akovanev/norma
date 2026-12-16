//! Application menus and keyboard shortcuts.

use gpui::{KeyBinding, Menu, MenuItem, NoAction, OsAction};

use crate::workspace::{
    AddFolder, Copy, OpenFolder, OpenWorkspace, Quit, SaveWorkspace, SaveWorkspaceAs, SelectAll,
};

pub fn key_bindings() -> Vec<KeyBinding> {
    // Shortcuts use Cmd on macOS and Ctrl elsewhere.
    let mac = cfg!(target_os = "macos");
    let open = if mac { "cmd-o" } else { "ctrl-o" };
    let save = if mac { "cmd-s" } else { "ctrl-s" };
    let copy = if mac { "cmd-c" } else { "ctrl-c" };
    let select_all = if mac { "cmd-a" } else { "ctrl-a" };
    // While a name is being typed, the shortcuts that act on the file view
    // do nothing instead.
    let typing = Some("NameInput");
    let mut bindings = vec![
        KeyBinding::new(open, OpenFolder, None),
        KeyBinding::new(save, SaveWorkspace, None),
        KeyBinding::new(copy, Copy, None),
        KeyBinding::new(select_all, SelectAll, None),
        KeyBinding::new(copy, NoAction, typing),
        KeyBinding::new(select_all, NoAction, typing),
    ];
    if mac {
        bindings.push(KeyBinding::new("cmd-q", Quit, None));
    }
    bindings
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
        MenuItem::action("Save Workspace", SaveWorkspace),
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
