//! The tree of folders in the sidebar.

use orion::ui::layout;

use crate::harness::{PROJECT, Ui};

pub fn expand_and_collapse() {
    let mut ui = Ui::new("tree");
    let root = ui.project();

    // Opening a folder lists it and its top level, folders first.
    ui.open_folders(&[&root]);
    assert_eq!(ui.rows(), PROJECT);

    // Clicking a folder expands it; clicking again collapses it.
    ui.click_row("src");
    assert_eq!(
        ui.rows(),
        [
            "project",
            "src",
            "ui",
            "main.rs",
            "logo.png",
            "notes.txt",
            "README.md",
            "tabs.go",
            "unicode.txt"
        ]
    );
    ui.screenshot("expanded");
    ui.click_row("src");
    assert_eq!(ui.rows(), PROJECT);

    // So does the folder that was opened.
    ui.click_row("project");
    assert_eq!(ui.rows(), ["project"]);
    ui.click_row("project");
    assert_eq!(ui.rows(), PROJECT);
}

pub fn menu_swallows_clicks() {
    let mut ui = Ui::new("tree-menu");
    let root = ui.project();
    ui.open_folders(&[&root]);

    // Clicking a menu title drops the menu down; clicking away closes it
    // without the click reaching the tree underneath.
    ui.click(20., layout::MENU_BAR_CENTER_Y);
    assert_eq!(ui.open_menu(), Some(0));
    ui.screenshot("menu-over-tree");
    ui.click_row("src");
    assert_eq!(ui.open_menu(), None);
    assert_eq!(ui.rows(), PROJECT);
}
