//! The menus and shortcuts that open things.

use orion::ui::{layout, workspace::Picker};

use crate::harness::{Ui, menu_titles, shortcut};

pub fn open_folder() {
    let mut ui = Ui::new("menus");
    ui.screenshot("empty");

    // "Open Folder" is reachable from the button, the shortcut and the menu.
    ui.click(130., 121.);
    assert_eq!(ui.pickers_shown(), [Picker::OpenFolder], "button");

    ui.key(shortcut('o'));
    assert_eq!(ui.pickers_shown(), [Picker::OpenFolder; 2], "shortcut");

    let (file_menu, file_title_x, _) = menu_titles();
    ui.click(file_title_x, layout::MENU_BAR_CENTER_Y);
    assert_eq!(ui.open_menu(), Some(file_menu));
    ui.screenshot("file-menu");
    ui.click(file_title_x + 20., 44.);
    assert_eq!(ui.pickers_shown(), [Picker::OpenFolder; 3], "menu");
    assert_eq!(ui.open_menu(), None);
}

pub fn file_menu() {
    let mut ui = Ui::new("file-menu");
    let (_, file_title_x, _) = menu_titles();

    // Each item of the File menu shows its own system picker. With no
    // workspace file yet, Save Workspace asks where to save, like Save As.
    let items = [
        (44., Some(Picker::OpenFolder)),
        (73., Some(Picker::AddFolders)),
        // Save, with no file open, does nothing.
        (110., None),
        // So does Close File.
        (139., None),
        (177., Some(Picker::OpenWorkspace)),
        (206., Some(Picker::SaveWorkspace)),
        (235., Some(Picker::SaveWorkspace)),
    ];
    let mut expected = Vec::new();
    for (y, picker) in items {
        ui.click(file_title_x, layout::MENU_BAR_CENTER_Y);
        ui.click(file_title_x + 20., y);
        expected.extend(picker);
        assert_eq!(ui.pickers_shown(), expected, "item at {y}");
        assert_eq!(ui.open_menu(), None);
    }
}
