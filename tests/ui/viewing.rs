//! Showing files next to the tree.

use crate::harness::Ui;

pub fn kinds_of_file() {
    let mut ui = Ui::new("viewing");
    let root = ui.project();
    ui.open_folders(&[&root]);

    // Clicking a text file shows its lines.
    assert_eq!(ui.file(), None);
    ui.click_row("README.md");
    assert_eq!(
        ui.file().as_deref(),
        Some("README.md: # Norma||\tindented with a tab|last line")
    );
    ui.screenshot("text-file");

    // A file that ends with a line break has an empty last line, where
    // typing would carry on.
    ui.click_row("unicode.txt");
    assert_eq!(
        ui.file().as_deref(),
        Some("unicode.txt: héllo wörld|second ✓ line|")
    );

    // A binary file is not shown, and says so.
    ui.click_row("logo.png");
    assert_eq!(ui.file().as_deref(), Some("logo.png: binary"));
    ui.screenshot("binary-file");
}

pub fn scrolling() {
    let mut ui = Ui::new("scrolling");
    let root = ui.project();
    ui.open_folders(&[&root]);

    // A long file scrolls down and sideways.
    ui.click_row("notes.txt");
    assert!(ui.file().unwrap().starts_with("notes.txt: note 1 lorem"));
    ui.screenshot("long-file");
    ui.scroll(340., 300., 0., -2000.);
    ui.screenshot("scrolled-down");
    ui.scroll(340., 300., -300., 0.);
    ui.screenshot("scrolled-sideways");

    // Another file starts at the top left; coming back to this one finds it
    // scrolled to where it was left.
    ui.click_row("README.md");
    ui.click_row("notes.txt");
    ui.screenshot("long-file-reopened");

    // The sideways scroll reaches the end of the widest line.
    ui.click_row("tabs.go");
    ui.scroll(340., 300., -5000., 0.);
    ui.screenshot("tabbed-file-scrolled-right");
}
