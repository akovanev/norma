//! Finding text in the file being shown.

use crate::harness::{CHAR, TEXT_LEFT, Ui, line_y, shortcut};

pub fn in_a_file() {
    let mut ui = Ui::new("finding");
    let root = ui.project();
    ui.open_folders(&[&root]);
    ui.click_row("notes.txt");
    ui.click(TEXT_LEFT + 8., line_y(0));
    assert_eq!(ui.found(), None);

    // The shortcut shows the bar; typing in it selects the first place
    // found from the caret on, and nothing is typed into the file.
    ui.key(shortcut('f'));
    assert_eq!(ui.found().as_deref(), Some(""));
    ui.type_text("Note 2");
    assert_eq!(ui.selected().as_deref(), Some("note 2"));
    assert_eq!(ui.caret(), (1, 6));
    // "note 2", "note 20" to "note 29", and "note 200" to "note 299".
    assert_eq!(ui.found().as_deref(), Some("1 of 111"));
    assert!(ui.lines()[0].starts_with("note 1 lorem"));
    ui.screenshot("typed");

    // More of the same narrows it down without moving on.
    ui.type_text("5");
    assert_eq!(ui.caret(), (24, 7));
    assert_eq!(ui.found().as_deref(), Some("1 of 11"));

    // Enter goes to the next, Shift+Enter back, and both go round.
    ui.key("enter");
    assert_eq!(ui.caret(), (249, 7));
    assert_eq!(ui.found().as_deref(), Some("2 of 11"));
    ui.screenshot("next");
    ui.key("shift-enter");
    ui.key("shift-enter");
    assert_eq!(ui.caret(), (258, 7));
    assert_eq!(ui.found().as_deref(), Some("11 of 11"));
    ui.key("enter");
    assert_eq!(ui.caret(), (24, 7));

    // The field can be edited, and says when there is nothing.
    ui.key("backspace");
    assert_eq!(ui.found().as_deref(), Some("7 of 111"));
    ui.type_text("zz");
    assert_eq!(ui.found().as_deref(), Some("No results"));
    ui.screenshot("nothing");

    // Capitals are told apart only when asked.
    ui.editor(|editor, window, cx| editor.set_find_query("NOTE 30", window, cx));
    assert_eq!(ui.found().as_deref(), Some("1 of 2"));
    ui.editor(|editor, window, cx| editor.toggle_find_case(window, cx));
    assert_eq!(ui.found().as_deref(), Some("No results"));
    ui.editor(|editor, window, cx| editor.toggle_find_case(window, cx));

    // Pasting goes into the bar, not into the file.
    ui.editor(|editor, window, cx| editor.set_find_query("", window, cx));
    ui.cx.update(|cx| {
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(
            "lorem ipsum\nsecond line".into(),
        ))
    });
    ui.key(shortcut('v'));
    assert_eq!(
        ui.editor(|editor, _, _| editor.find_query().to_string()),
        "lorem ipsum"
    );
    assert!(!ui.is_dirty(&root.join("notes.txt")));

    // Escape hides the bar and gives the keyboard back to the text, with
    // what was found still selected.
    ui.editor(|editor, window, cx| editor.set_find_query("note 7", window, cx));
    ui.key("escape");
    assert_eq!(ui.found(), None);
    assert_eq!(ui.selected().as_deref(), Some("note 7"));
    let (line, _) = ui.caret();
    assert_eq!(line, 69);
    ui.type_text("X");
    assert!(ui.lines()[line].starts_with("X0 lorem"));
    ui.key(shortcut('z'));
    assert_eq!(ui.selected().as_deref(), Some("note 7"));

    // Find Next works with the bar hidden, with what was searched last.
    ui.key(shortcut('g'));
    assert_eq!(ui.selected().as_deref(), Some("note 7"));
    assert_eq!(ui.caret(), (70, 6));
    ui.key(shortcut('G'));
    assert_eq!(ui.caret(), (69, 6));

    // Selected text is what the bar opens with; editing the file while it
    // is open keeps the count right.
    ui.click_row("README.md");
    ui.drag(
        (TEXT_LEFT + 4. * CHAR, line_y(2)),
        (TEXT_LEFT + 12. * CHAR, line_y(2)),
    );
    ui.key(shortcut('f'));
    assert_eq!(
        ui.editor(|editor, _, _| editor.find_query().to_string()),
        "indented"
    );
    assert_eq!(ui.found().as_deref(), Some("1 of 1"));
    ui.click(TEXT_LEFT + 30. * CHAR, line_y(3));
    ui.type_text(" indented");
    assert_eq!(ui.found().as_deref(), Some("2 found"));
    ui.screenshot("after-typing-in-the-file");

    // The buttons of the bar: next, previous, capitals, and they leave the
    // caret of the text alone otherwise.
    ui.editor(|editor, window, cx| editor.set_find_query("LINE", window, cx));
    assert_eq!(ui.found().as_deref(), Some("1 of 1"));
    ui.click(FIND_BAR_RIGHT - 124., FIND_BAR_Y);
    assert_eq!(ui.found().as_deref(), Some("No results"));
    ui.click(FIND_BAR_RIGHT - 124., FIND_BAR_Y);
    assert_eq!(ui.found().as_deref(), Some("1 of 1"));
    ui.editor(|editor, window, cx| editor.set_find_query("indented", window, cx));
    let first = ui.caret();
    ui.click(FIND_BAR_RIGHT - 46., FIND_BAR_Y);
    assert_ne!(ui.caret(), first);
    ui.click(FIND_BAR_RIGHT - 72., FIND_BAR_Y);
    assert_eq!(ui.caret(), first);

    // A click on the bar is not a click on the text under it.
    let caret = ui.caret();
    ui.click(700., line_y(0));
    assert_eq!(ui.caret(), caret);
    ui.wait_for_auto_save();

    // When the file is read again, what was found in the old text is
    // forgotten: it may be shorter now.
    ui.editor(|editor, window, cx| editor.set_find_query("last", window, cx));
    assert_eq!(ui.caret().0, 3);
    std::fs::write(root.join("README.md"), "é last\n").unwrap();
    ui.editor(|editor, _, cx| editor.reload_changed(cx));
    assert_eq!(ui.file().as_deref(), Some("README.md: é last|"));
    assert_eq!(ui.found().as_deref(), Some("1 found"));
    ui.screenshot("after-reading-again");
    ui.key("enter");
    assert_eq!(ui.selected().as_deref(), Some("last"));
    assert_eq!(ui.caret(), (0, 7));

    // The × hides the bar.
    ui.click(FIND_BAR_RIGHT - 20., FIND_BAR_Y);
    assert_eq!(ui.found(), None);
}

/// The right edge of the find bar and the middle of its height, in the
/// window used by the tests. Its buttons are 22 wide with 4 between them.
const FIND_BAR_RIGHT: f32 = 900. - 20.;
const FIND_BAR_Y: f32 = 28. + 30. + 17.;

pub fn replacing() {
    let mut ui = Ui::new("replacing");
    let root = ui.project();
    let pets = root.join("pets.txt");
    // Lines that end in different ways, as in a file put together from
    // two; replacing must not make them alike.
    std::fs::write(&pets, "cat cats\r\nCat scat\nthe cat\n").unwrap();
    ui.open_folders(&[&root]);
    ui.click_row("pets.txt");
    ui.click(TEXT_LEFT + 1., line_y(0));

    // The shortcut shows the bar with its second row. Typing what to find
    // selects the first place; Tab goes to what to put instead.
    ui.key(if cfg!(target_os = "macos") {
        "cmd-alt-f"
    } else {
        "ctrl-h"
    });
    assert!(ui.editor(|editor, _, _| editor.is_replacing()));
    ui.type_text("cat");
    assert_eq!(ui.found().as_deref(), Some("1 of 5"));
    ui.key("tab");
    ui.type_text("dog");
    // Nothing typed in the bar went into the file.
    assert_eq!(ui.lines()[0], "cat cats");
    ui.screenshot("typed");

    // Enter in the second field replaces the selected place and selects
    // the next one.
    ui.key("enter");
    assert_eq!(ui.lines()[0], "dog cats");
    assert_eq!(ui.selected().as_deref(), Some("cat"));
    assert_eq!(ui.caret(), (0, 7));
    assert_eq!(ui.found().as_deref(), Some("1 of 4"));
    ui.screenshot("one-replaced");

    // Only whole words ("W"): not "cats" or "scat". Only in small letters
    // too ("Aa"): one place is left, the last line's. Each selects the
    // first place left from the selection on.
    ui.click(FIND_BAR_RIGHT - 98., FIND_BAR_Y);
    assert_eq!(ui.found().as_deref(), Some("1 of 2"));
    assert_eq!(ui.selected().as_deref(), Some("Cat"));
    ui.click(FIND_BAR_RIGHT - 124., FIND_BAR_Y);
    assert_eq!(ui.found().as_deref(), Some("1 of 1"));
    assert_eq!(ui.caret(), (2, 7));
    ui.screenshot("whole-word");
    ui.click(FIND_BAR_RIGHT - 98., FIND_BAR_Y);
    ui.click(FIND_BAR_RIGHT - 124., FIND_BAR_Y);
    assert_eq!(ui.found().as_deref(), Some("4 of 4"));

    // "All" replaces the rest, whatever their capitals, and says there
    // are none left.
    let replaced = ui.editor(|editor, window, cx| editor.replace_all(window, cx));
    assert_eq!(replaced, 4);
    assert_eq!(ui.lines(), ["dog dogs", "dog sdog", "the dog", ""]);
    assert_eq!(ui.found().as_deref(), Some("No results"));
    ui.screenshot("all-replaced");

    // The line endings are as they were, in what is saved.
    ui.wait_for_auto_save();
    assert_eq!(
        std::fs::read_to_string(&pets).unwrap(),
        "dog dogs\r\ndog sdog\nthe dog\n"
    );

    // One undo takes back all of "All"; the next, the single one before.
    ui.key("escape");
    ui.key(shortcut('z'));
    assert_eq!(ui.lines(), ["dog cats", "Cat scat", "the cat", ""]);
    ui.key(shortcut('z'));
    assert_eq!(ui.lines()[0], "cat cats");

    // A read-only file is searched but not changed.
    std::fs::write(root.join("latin1.txt"), b"caf\xe9 cat\n").unwrap();
    ui.editor(|editor, _, cx| editor.open(root.join("latin1.txt"), cx));
    ui.draw();
    ui.editor(|editor, window, cx| editor.open_replace(window, cx));
    ui.editor(|editor, window, cx| editor.set_find_query("cat", window, cx));
    assert_eq!(ui.found().as_deref(), Some("1 of 1"));
    let replaced = ui.editor(|editor, window, cx| editor.replace_all(window, cx));
    assert_eq!(replaced, 0);
    ui.editor(|editor, window, cx| editor.replace_next(window, cx));
    assert!(ui.lines()[0].ends_with(" cat"));
}
