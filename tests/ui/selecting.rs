//! Selecting text and copying it.

use orion::ui::layout;

use crate::harness::{CHAR, TEXT_LEFT, Ui, line_y, menu_titles, shortcut};

const README: &str = "# Orion\n\n\tindented with a tab\nlast line";

pub fn with_the_mouse() {
    let mut ui = Ui::new("selecting");
    let root = ui.project();
    ui.open_folders(&[&root]);

    // Nothing is selected to begin with, so copying does nothing.
    ui.click_row("README.md");
    assert_eq!(ui.copy(), None);

    // Dragging along a line selects it; the copy has the real tab in it.
    ui.drag((TEXT_LEFT + 1., line_y(2)), (880., line_y(2)));
    assert_eq!(ui.copy().as_deref(), Some("\tindented with a tab"));
    ui.screenshot("line-selected");

    // Dragging across lines, and past the end of the text, selects it all.
    ui.drag((TEXT_LEFT + 1., line_y(0)), (880., 500.));
    assert_eq!(ui.copy().as_deref(), Some(README));
    ui.screenshot("all-lines-selected");

    // Dragging backwards and out of the text area selects just the same.
    ui.drag((880., line_y(3)), (100., line_y(2)));
    assert_eq!(
        ui.copy().as_deref(),
        Some("\tindented with a tab\nlast line")
    );

    // A plain click clears the selection.
    ui.click(TEXT_LEFT + 1., line_y(0));
    assert_eq!(ui.copy(), None);

    // Shift+click extends from the last click.
    ui.shift_click(TEXT_LEFT + 1., line_y(1));
    assert_eq!(ui.copy().as_deref(), Some("# Orion\n"));

    // Multi-byte characters and Windows line endings: from after "hé" on the
    // first line to after "second" on the next.
    ui.click_row("unicode.txt");
    ui.drag(
        (TEXT_LEFT + 2. * CHAR, line_y(0)),
        (TEXT_LEFT + 6. * CHAR, line_y(1)),
    );
    assert_eq!(ui.copy().as_deref(), Some("llo wörld\r\nsecond"));
    ui.screenshot("unicode-selected");

    // In text scrolled sideways, the selection is still what is under the
    // mouse: characters 44 to 49 of line 10 are the word "lorem".
    ui.click_row("notes.txt");
    ui.scroll(600., 300., -300., 0.);
    // Three-digit line numbers make the gutter two characters wider.
    let left = TEXT_LEFT + 16. - 300.;
    ui.drag(
        (left + 44. * CHAR, line_y(9)),
        (left + 49. * CHAR, line_y(9)),
    );
    assert_eq!(ui.copy().as_deref(), Some("lorem"));
    ui.screenshot("selected-after-scrolling-sideways");

    // A file opened for the first time has nothing selected; one that was
    // open all along has what was selected in it.
    ui.click_row("tabs.go");
    assert_eq!(ui.copy(), None);
    ui.click_row("README.md");
    assert_eq!(ui.copy().as_deref(), Some("# Orion\n"));
}

pub fn from_the_menu() {
    let mut ui = Ui::new("selecting-menu");
    let root = ui.project();
    ui.open_folders(&[&root]);
    ui.click_row("README.md");
    let (_, _, edit_title_x) = menu_titles();

    // Edit > Copy in the menu copies the selection; clicking in the menu
    // does not disturb it.
    ui.drag((TEXT_LEFT + 1., line_y(2)), (880., line_y(2)));
    ui.clear_clipboard();
    ui.click(edit_title_x, layout::MENU_BAR_CENTER_Y);
    ui.screenshot("edit-menu");
    // Copy is the fourth item, under a dividing line.
    ui.click(edit_title_x + 20., 139.);
    assert_eq!(ui.clipboard().as_deref(), Some("\tindented with a tab"));

    // Select All takes the whole file, wherever the keyboard focus is.
    ui.click_row("src");
    ui.key(shortcut('a'));
    assert_eq!(ui.copy().as_deref(), Some(README));
}
