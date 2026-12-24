//! Panes side by side, each with its own tabs, and tabs on several rows.

use crate::harness::EDITOR_LEFT;
use crate::harness::EDITOR_RIGHT;
use std::fs;

use norma::{
    app::actions::{FocusNextPane, FocusPreviousPane, ToggleWrapTabs},
    ui::layout,
};

use crate::harness::{CHAR, Ui, line_y, shortcut};

/// Left edge of the text of the right-hand one of two panes, for a file
/// with fewer than ten lines: the left pane (half of the editor), the
/// line between them and the line numbers.
const RIGHT_TEXT_LEFT: f32 = EDITOR_LEFT + (EDITOR_RIGHT - EDITOR_LEFT) / 2. + 1. + 36.;

pub fn side_by_side() {
    let mut ui = Ui::new("splitting");
    let root = ui.project();
    let readme = root.join("README.md");
    ui.open_folders(&[&root]);
    ui.click_row("README.md");
    assert_eq!(ui.panes(), [["README.md"]]);

    // Splitting shows the same file again to the right, and the new pane
    // is the one commands go to.
    ui.key(shortcut('\\'));
    assert_eq!(ui.panes(), [["README.md"], ["README.md"]]);
    assert_eq!(ui.active_pane(), 1);
    ui.screenshot("split");

    // Split Right, the last item of the menu of a tab (under the line
    // and Copy Path), splits the pane of that tab, whichever has the
    // keyboard: the new one is to its right, and takes the keyboard.
    let (left, _, tab_y) = ui.pane_tab(0, 0);
    let at = (left + 16., tab_y);
    ui.right_click(at.0, at.1);
    assert!(ui.editor(|editor, _, _| editor.tab_menu_is_open()));
    ui.screenshot("tab-menu");
    ui.click_context_item(at, 4, 1);
    assert!(!ui.editor(|editor, _, _| editor.tab_menu_is_open()));
    assert_eq!(ui.panes(), [["README.md"], ["README.md"], ["README.md"]]);
    assert_eq!(ui.active_pane(), 1);
    ui.screenshot("split-from-the-menu");
    ui.key(shortcut('w'));
    assert_eq!(ui.panes(), [["README.md"], ["README.md"]]);
    // Of several tabs, it is the one clicked that is shown again, not
    // the one its pane shows; and the pane to the right is left alone.
    let (left, _, tab_y) = ui.pane_tab(1, 0);
    ui.click(left + 16., tab_y);
    assert_eq!(ui.active_pane(), 1);
    ui.click_row("notes.txt");
    assert_eq!(
        ui.panes(),
        [vec!["README.md"], vec!["README.md", "notes.txt"]]
    );
    let (left, _, tab_y) = ui.pane_tab(1, 0);
    let at = (left + 16., tab_y);
    ui.right_click(at.0, at.1);
    ui.click_context_item(at, 4, 1);
    assert_eq!(
        ui.panes(),
        [
            vec!["README.md"],
            vec!["README.md", "notes.txt"],
            vec!["README.md"]
        ]
    );
    assert_eq!(ui.active_pane(), 2);
    // The pane it was split from shows the tab clicked.
    ui.key(shortcut('w'));
    assert_eq!(ui.active_pane(), 1);
    assert!(ui.file().unwrap().starts_with("README.md:"));
    // Back to the two panes of one tab each.
    let (left, _, tab_y) = ui.pane_tab(1, 1);
    ui.click(left + 16., tab_y);
    ui.key(shortcut('w'));
    assert_eq!(ui.panes(), [["README.md"], ["README.md"]]);
    assert_eq!(ui.active_pane(), 1);

    // Both panes show the one text: typing in either changes it in both,
    // and it is saved once.
    ui.click(RIGHT_TEXT_LEFT + 1., line_y(0));
    ui.type_text("Hi ");
    assert_eq!(ui.active_pane(), 1);
    ui.click(EDITOR_LEFT + 36. + 9. * CHAR + 1., line_y(3));
    assert_eq!(ui.active_pane(), 0);
    assert_eq!(ui.caret(), (3, 9));
    ui.type_text("!");
    assert_eq!(ui.lines()[0], "Hi # Norma");
    assert_eq!(ui.lines()[3], "last line!");
    ui.screenshot("typed-in-both");
    ui.wait_for_auto_save();
    assert_eq!(
        fs::read_to_string(&readme).unwrap(),
        "Hi # Norma\n\n\tindented with a tab\nlast line!"
    );

    // Each pane keeps its own caret. Taking away the line the right one
    // is not on leaves it where it was; it never ends up outside the text.
    ui.action(FocusNextPane);
    assert_eq!(ui.active_pane(), 1);
    assert_eq!(ui.caret(), (0, 3));
    ui.action(FocusPreviousPane);
    assert_eq!(ui.active_pane(), 0);
    assert_eq!(ui.caret(), (3, 10));
    ui.key(shortcut('a'));
    ui.type_text("x");
    assert_eq!(ui.lines(), ["x"]);
    ui.action(FocusNextPane);
    assert_eq!(ui.caret(), (0, 1));
    ui.type_text("y");
    assert_eq!(ui.lines(), ["xy"]);
    // Undo is the file's, whichever pane it is asked in.
    ui.key(shortcut('z'));
    ui.key(shortcut('z'));
    assert_eq!(ui.lines()[0], "Hi # Norma");

    // The two keys that go to the next pane, one after the other; it goes
    // round at the end.
    if cfg!(target_os = "macos") {
        ui.key("cmd-k");
        ui.key("cmd-right");
    } else {
        ui.key("ctrl-k");
        ui.key("ctrl-right");
    }
    assert_eq!(ui.active_pane(), 0);

    // A file opened from the tree goes to the pane commands go to.
    ui.click_row("unicode.txt");
    assert_eq!(
        ui.panes(),
        [vec!["README.md", "unicode.txt"], vec!["README.md"]]
    );
    ui.screenshot("another-file");

    // A tab dragged onto the other pane's row moves there.
    let (left, _, y) = ui.pane_tab(0, 1);
    let (_, right, _) = ui.pane_tab(1, 0);
    ui.mouse_down(left + 10., y, false);
    ui.mouse_move(left + 30., y);
    ui.mouse_move(right + 40., y);
    ui.mouse_up(right + 40., y);
    assert_eq!(
        ui.panes(),
        [vec!["README.md"], vec!["README.md", "unicode.txt"]]
    );
    assert_eq!(ui.active_pane(), 1);
    assert!(ui.file().unwrap().starts_with("unicode.txt:"));
    ui.screenshot("tab-moved");

    // Closing one of the two tabs of a file closes just the tab; the file
    // stays open in the other pane.
    // (The row of the last pane, with the buttons at its end, has room
    // for both tabs only while the sidebar is hidden.)
    ui.action(norma::app::actions::ToggleSidebar);
    let (_, right, y) = ui.pane_tab(1, 0);
    ui.click(right - 14., y);
    ui.action(norma::app::actions::ToggleSidebar);
    assert_eq!(ui.panes(), [vec!["README.md"], vec!["unicode.txt"]]);
    // A pane goes with its last tab, and the one left takes the keyboard.
    ui.key(shortcut('w'));
    assert_eq!(ui.panes(), [["README.md"]]);
    assert_eq!(ui.active_pane(), 0);
    ui.type_text("Z");
    assert!(ui.lines().concat().contains('Z'));
    ui.screenshot("one-pane-again");

    // The last tab of all leaves one empty pane.
    ui.key(shortcut('w'));
    assert_eq!(ui.panes(), [Vec::<String>::new()]);
    assert_eq!(ui.file(), None);
}

pub fn wrapped_tabs() {
    let mut ui = Ui::new("wrapped-tabs");
    let root = ui.project();
    let docs = ui.docs();
    let code = ui.code();
    ui.open_folders(&[&root, &docs, &code]);
    let names = [
        "README.md",
        "notes.txt",
        "tabs.go",
        "unicode.txt",
        "guide.md",
        "app.py",
        "app.js",
        "shapes.ts",
        "package.json",
        "index.html",
    ];
    for name in names {
        ui.click_row(name);
    }
    assert_eq!(ui.tabs(), names);

    // In one row, the tabs that don't fit are scrolled to.
    let (_, _, first_y) = ui.tab(0);
    let (_, _, last_y) = ui.tab(9);
    assert_eq!(first_y, last_y);
    ui.screenshot("one-row");

    // Wrapped, they carry on on the row under the first (one more, with
    // the preview button at the end of the row), all in view, and the
    // text starts lower.
    ui.action(ToggleWrapTabs);
    let (first_left, _, first_y) = ui.tab(0);
    let (_, last_right, last_y) = ui.tab(9);
    assert_eq!(last_y, first_y + 30.);
    assert!(first_left >= EDITOR_LEFT && last_right <= EDITOR_RIGHT);
    ui.screenshot("more-rows");

    // A tab on a row further down is clicked and closed like any other.
    ui.click_tab(8);
    assert!(ui.file().unwrap().starts_with("package.json:"));
    ui.close_tab(9);
    assert_eq!(ui.tabs().len(), 9);

    // The View menu shows what is on.
    let view_x = if cfg!(target_os = "macos") { 152. } else { 98. };
    ui.click(view_x, layout::MENU_BAR_CENTER_Y);
    ui.screenshot("view-menu");
    ui.click(340., 400.);

    ui.action(ToggleWrapTabs);
    let (_, _, first_y) = ui.tab(0);
    let (_, _, last_y) = ui.tab(8);
    assert_eq!(first_y, last_y);
}
