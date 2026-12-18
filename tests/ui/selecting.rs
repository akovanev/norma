//! Selecting text and copying it.

use crate::harness::{EDITOR_LEFT, EDITOR_RIGHT};
use orion::{app::actions::FocusPreviousPane, ui::layout};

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
    ui.drag((TEXT_LEFT + 1., line_y(2)), (EDITOR_RIGHT - 20., line_y(2)));
    assert_eq!(ui.copy().as_deref(), Some("\tindented with a tab"));
    ui.screenshot("line-selected");

    // Dragging across lines, and past the end of the text, selects it all.
    ui.drag((TEXT_LEFT + 1., line_y(0)), (EDITOR_RIGHT - 20., 500.));
    assert_eq!(ui.copy().as_deref(), Some(README));
    ui.screenshot("all-lines-selected");

    // Dragging backwards and out of the text area selects just the same.
    ui.drag(
        (EDITOR_RIGHT - 20., line_y(3)),
        (EDITOR_LEFT + 2., line_y(2)),
    );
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
    ui.scroll(340., 300., -300., 0.);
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

pub fn words_and_lines() {
    let mut ui = Ui::new("selecting-words");
    let root = ui.project();
    ui.open_folders(&[&root]);
    ui.click_row("README.md");

    // A double click selects the word under the mouse, and Copy copies
    // it. "with" is drawn from column 13: the tab is four columns wide.
    ui.double_click(TEXT_LEFT + 14.5 * CHAR, line_y(2));
    assert_eq!(ui.selected().as_deref(), Some("with"));
    assert_eq!(ui.copy().as_deref(), Some("with"));
    ui.screenshot("word-selected");

    // Just past the end of a word is still the word.
    ui.double_click(TEXT_LEFT + 17.1 * CHAR, line_y(2));
    assert_eq!(ui.copy().as_deref(), Some("with"));

    // On space or punctuation, the run of it: the tab, and the "#".
    ui.double_click(TEXT_LEFT + 1. * CHAR, line_y(2));
    assert_eq!(ui.copy().as_deref(), Some("\t"));
    ui.double_click(TEXT_LEFT + 0.2 * CHAR, line_y(0));
    assert_eq!(ui.copy().as_deref(), Some("#"));

    // A drag that goes on from a double click takes whole words, either
    // way: from "indented" on into "a", from "with" on into "last", and
    // back into "Orion".
    ui.double_click_drag(
        (TEXT_LEFT + 6. * CHAR, line_y(2)),
        (TEXT_LEFT + 18.3 * CHAR, line_y(2)),
    );
    assert_eq!(ui.copy().as_deref(), Some("indented with a"));
    ui.double_click_drag(
        (TEXT_LEFT + 15. * CHAR, line_y(2)),
        (TEXT_LEFT + 2. * CHAR, line_y(3)),
    );
    assert_eq!(ui.copy().as_deref(), Some("with a tab\nlast"));
    ui.double_click_drag(
        (TEXT_LEFT + 15. * CHAR, line_y(2)),
        (TEXT_LEFT + 2. * CHAR, line_y(0)),
    );
    assert_eq!(ui.copy().as_deref(), Some("Orion\n\n\tindented with"));

    // A triple click selects the whole line, with its line break.
    ui.triple_click(TEXT_LEFT + 6. * CHAR, line_y(2));
    assert_eq!(ui.copy().as_deref(), Some("\tindented with a tab\n"));
    ui.screenshot("line-selected-by-triple-click");

    // Letters of several bytes are part of a word.
    ui.click_row("unicode.txt");
    ui.double_click(TEXT_LEFT + 8.5 * CHAR, line_y(0));
    assert_eq!(ui.copy().as_deref(), Some("wörld"));

    // A plain click after all that leaves only a caret.
    ui.click(TEXT_LEFT + 2.5 * CHAR, line_y(0));
    assert_eq!(ui.copy(), None);

    // A word selected in one pane is not selected in another that shows
    // the same file.
    ui.click_row("README.md");
    ui.click(TEXT_LEFT + 1., line_y(0));
    ui.key(shortcut('\\'));
    let right_text_left = EDITOR_LEFT + 320. + 1. + 36.;
    ui.double_click(right_text_left + 14.5 * CHAR, line_y(2));
    assert_eq!(ui.active_pane(), 1);
    assert_eq!(ui.selected().as_deref(), Some("with"));
    ui.action(FocusPreviousPane);
    assert_eq!(ui.selected(), None);
}

pub fn from_the_menu() {
    let mut ui = Ui::new("selecting-menu");
    let root = ui.project();
    ui.open_folders(&[&root]);
    ui.click_row("README.md");
    let (_, _, edit_title_x) = menu_titles();

    // Edit > Copy in the menu copies the selection; clicking in the menu
    // does not disturb it.
    ui.drag((TEXT_LEFT + 1., line_y(2)), (EDITOR_RIGHT - 20., line_y(2)));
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
