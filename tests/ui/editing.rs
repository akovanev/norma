//! Changing the text of a file and saving it.

use crate::harness::EDITOR_RIGHT;
use std::fs;

use gpui::EntityInputHandler;

use crate::harness::{CHAR, TEXT_LEFT, Ui, line_y, shortcut};

/// The shortcut that moves the caret a word to the right.
fn word_right() -> &'static str {
    if cfg!(target_os = "macos") {
        "alt-right"
    } else {
        "ctrl-right"
    }
}

/// A window with the project open and the caret at the very start of
/// `README.md`, which reads "# Norma", "", "\tindented with a tab",
/// "last line".
fn editing_readme(name: &'static str) -> (Ui, std::path::PathBuf) {
    let mut ui = Ui::new(name);
    let root = ui.project();
    ui.open_folders(&[&root]);
    ui.click_row("README.md");
    ui.click(TEXT_LEFT + 1., line_y(0));
    (ui, root)
}

pub fn typing() {
    let (mut ui, root) = editing_readme("typing");
    let readme = root.join("README.md");
    assert!(!ui.is_dirty(&readme));

    // Typing goes in at the caret, which moves along.
    ui.type_text("Hi ");
    assert_eq!(ui.lines()[0], "Hi # Norma");
    assert_eq!(ui.caret(), (0, 3));
    // The file now has unsaved changes, marked on its tab and in the tree.
    assert!(ui.is_dirty(&readme));
    ui.screenshot("typed");

    // Enter splits the line; Backspace at the start of a line joins it back.
    ui.key("enter");
    assert_eq!(ui.lines()[..2], ["Hi ", "# Norma"]);
    assert_eq!(ui.caret(), (1, 0));
    ui.key("backspace");
    assert_eq!(ui.lines()[0], "Hi # Norma");
    assert_eq!(ui.caret(), (0, 3));

    // Delete removes what is after the caret, Backspace what is before.
    ui.key("delete");
    ui.key("backspace");
    assert_eq!(ui.lines()[0], "Hi Norma");

    // The arrow keys move by a character, and across lines at the ends.
    ui.key("left");
    ui.key("left");
    assert_eq!(ui.caret(), (0, 0));
    ui.key("left");
    assert_eq!(ui.caret(), (0, 0));
    ui.key("end");
    assert_eq!(ui.caret(), (0, 8));
    ui.key("right");
    assert_eq!(ui.caret(), (1, 0));
    ui.key("home");
    ui.key(word_right());
    assert_eq!(ui.caret(), (2, 0), "over the line break");

    // Up and down keep to the column they started in, through the empty
    // line; the tab on line 3 is four columns wide.
    ui.click(TEXT_LEFT + 6. * CHAR, line_y(0));
    assert_eq!(ui.caret(), (0, 6));
    ui.key("down");
    assert_eq!(ui.caret(), (1, 0));
    ui.key("down");
    assert_eq!(ui.caret(), (2, 3));
    ui.key("up");
    ui.key("up");
    assert_eq!(ui.caret(), (0, 6));

    // Shift with the arrows selects, and typing replaces the selection.
    ui.key("home");
    ui.key("shift-right");
    ui.key("shift-right");
    assert_eq!(ui.copy().as_deref(), Some("Hi"));
    ui.type_text("Hello");
    assert_eq!(ui.lines()[0], "Hello Norma");
    // With text selected, the left arrow goes to the start of it.
    ui.key("shift-end");
    ui.key("left");
    assert_eq!(ui.caret(), (0, 5));

    // Enter keeps the indent of the line it is typed on, and Tab indents
    // the way the file does: with a tab here.
    ui.click(EDITOR_RIGHT - 20., line_y(2));
    ui.key("enter");
    ui.type_text("more");
    assert_eq!(ui.lines()[2..4], ["\tindented with a tab", "\tmore"]);
    ui.key("home");
    ui.key("tab");
    assert_eq!(ui.lines()[3], "\t\tmore");
    ui.screenshot("edited");

    // Moving the caret out of view scrolls to it: the end of a long file,
    // then the end of its longest line.
    ui.click_row("notes.txt");
    ui.click(TEXT_LEFT + 16. + 1., line_y(0));
    ui.key(if cfg!(target_os = "macos") {
        "cmd-down"
    } else {
        "ctrl-end"
    });
    assert_eq!(ui.caret(), (300, 0));
    ui.type_text("the end");
    ui.screenshot("scrolled-to-the-end");
    for _ in 0..2 {
        ui.key("up");
    }
    ui.key("end");
    ui.screenshot("scrolled-to-the-end-of-a-line");
    ui.click_row("README.md");

    // A click on the tree takes the keyboard away from the text.
    ui.click_row("src");
    ui.type_text("zzz");
    assert_eq!(ui.lines()[3], "\t\tmore");
}

/// The shortcuts that delete a word back and on: Alt on macOS, Ctrl
/// elsewhere, with Backspace and Delete.
fn delete_word(back: bool) -> &'static str {
    match (cfg!(target_os = "macos"), back) {
        (true, true) => "alt-backspace",
        (true, false) => "alt-delete",
        (false, true) => "ctrl-backspace",
        (false, false) => "ctrl-delete",
    }
}

pub fn deleting_words() {
    let (mut ui, _) = editing_readme("deleting-words");

    // Back over a word, then over the marks before it and the space.
    ui.type_text("let foo_bar = baz();");
    assert_eq!(ui.lines()[0], "let foo_bar = baz();# Norma");
    ui.key(delete_word(true));
    assert_eq!(ui.lines()[0], "let foo_bar = baz# Norma");
    ui.key(delete_word(true));
    assert_eq!(ui.lines()[0], "let foo_bar = # Norma");
    assert_eq!(ui.caret(), (0, 14));
    // Each is a step of undo of its own.
    ui.key(shortcut('z'));
    assert_eq!(ui.lines()[0], "let foo_bar = baz# Norma");
    ui.key(shortcut('z'));
    assert_eq!(ui.lines()[0], "let foo_bar = baz();# Norma");

    // On over the marks and the word after the caret.
    ui.key("home");
    ui.key(delete_word(false));
    assert_eq!(ui.lines()[0], " foo_bar = baz();# Norma");
    ui.key(delete_word(false));
    assert_eq!(ui.lines()[0], " = baz();# Norma");
    assert_eq!(ui.caret(), (0, 0));

    // At the start of a line, back joins it to the line before; at the
    // end, on joins the line after.
    ui.key("down");
    ui.key("home");
    ui.key(delete_word(true));
    assert_eq!(ui.lines()[0], " = baz();# Norma");
    assert_eq!(ui.lines()[1], "\tindented with a tab");
    ui.key(delete_word(false));
    assert_eq!(ui.lines()[0], " = baz();# Norma\tindented with a tab");

    // With text selected, either deletes the selection alone.
    ui.key("home");
    ui.key("shift-right");
    ui.key("shift-right");
    ui.key(delete_word(true));
    assert_eq!(ui.lines()[0], " baz();# Norma\tindented with a tab");
    ui.key("shift-right");
    ui.key(delete_word(false));
    assert_eq!(ui.lines()[0], "baz();# Norma\tindented with a tab");
    ui.screenshot("deleted-words");
}

pub fn outdenting() {
    let (mut ui, _) = editing_readme("outdenting");
    let selection = |ui: &mut Ui| {
        ui.editor(|editor, _, _| {
            let selection = editor.selection().unwrap();
            (
                (selection.anchor.line, selection.anchor.offset),
                (selection.head.line, selection.head.offset),
            )
        })
    };

    // Shift+Tab takes the tab from the caret's line, and the caret moves
    // back with its text; a line with no indent is left alone.
    ui.click(EDITOR_RIGHT - 20., line_y(2));
    assert_eq!(ui.caret(), (2, 20));
    ui.key("shift-tab");
    assert_eq!(ui.lines()[2], "indented with a tab");
    assert_eq!(ui.caret(), (2, 19));
    ui.key("shift-tab");
    assert_eq!(ui.lines()[2], "indented with a tab");
    // One undo brings the tab back.
    ui.key(shortcut('z'));
    assert_eq!(ui.lines()[2], "\tindented with a tab");

    // With several lines selected, each loses a level, the same text stays
    // selected, and one undo takes it all back.
    ui.click(TEXT_LEFT + 1., line_y(3));
    ui.key("tab");
    ui.key("tab");
    assert_eq!(ui.lines()[3], "\t\tlast line");
    // From just after the tab on one line to after "last" on the next.
    ui.click(TEXT_LEFT + 4. * CHAR + 1., line_y(2));
    ui.shift_click(TEXT_LEFT + 12. * CHAR + 1., line_y(3));
    assert_eq!(selection(&mut ui), ((2, 1), (3, 6)));
    assert_eq!(
        ui.selected().as_deref(),
        Some("indented with a tab\n\t\tlast")
    );
    ui.key("shift-tab");
    assert_eq!(ui.lines()[2..4], ["indented with a tab", "\tlast line"]);
    assert_eq!(selection(&mut ui), ((2, 0), (3, 5)));
    assert_eq!(
        ui.selected().as_deref(),
        Some("indented with a tab\n\tlast")
    );
    ui.screenshot("outdented");
    ui.key(shortcut('z'));
    assert_eq!(ui.lines()[2..4], ["\tindented with a tab", "\t\tlast line"]);

    // Outside the text Shift+Tab does nothing to the file: not in the find
    // bar, nor in the message to the assistant.
    let before = ui.lines();
    ui.key(shortcut('f'));
    ui.key("shift-tab");
    assert_eq!(ui.lines(), before);
    ui.key("escape");
    ui.toggle_assistant();
    ui.type_text("  hi");
    ui.key("shift-tab");
    assert_eq!(ui.lines(), before);
    // The message is not outdented either (what it makes of the key, as
    // of Tab, is its own).
    let message = ui.assistant(|assistant, _, _| assistant.message());
    assert!(message.starts_with("  hi"), "{message:?}");
}

pub fn undo_and_clipboard() {
    let (mut ui, root) = editing_readme("undo");
    let readme = root.join("README.md");

    // Typing is undone a word at a time, and can be done again.
    ui.type_text("one two");
    assert_eq!(ui.lines()[0], "one two# Norma");
    ui.key(shortcut('z'));
    assert_eq!(ui.lines()[0], "one# Norma");
    ui.key(shortcut('z'));
    assert_eq!(ui.lines()[0], "# Norma");
    // Back to how it was on disk, the file has no unsaved changes.
    assert!(!ui.is_dirty(&readme));
    ui.key(shortcut('z'));
    assert_eq!(ui.lines()[0], "# Norma");
    ui.key(shortcut('Z'));
    ui.key(shortcut('Z'));
    assert_eq!(ui.lines()[0], "one two# Norma");
    assert!(ui.is_dirty(&readme));

    // Cut takes the selection out and Paste puts it in at the caret.
    ui.key("home");
    for _ in 0..4 {
        ui.key("shift-right");
    }
    ui.key(shortcut('x'));
    assert_eq!(ui.lines()[0], "two# Norma");
    assert_eq!(ui.clipboard().as_deref(), Some("one "));
    ui.key("end");
    ui.key(shortcut('v'));
    assert_eq!(ui.lines()[0], "two# Normaone ");

    // Pasting several lines makes several lines, and is one undo step.
    ui.cx
        .update(|cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string("a\r\nb\nc".into())));
    ui.key(shortcut('v'));
    assert_eq!(ui.lines()[..3], ["two# Normaone a", "b", "c"]);
    assert_eq!(ui.caret(), (2, 1));
    ui.key(shortcut('z'));
    assert_eq!(ui.lines()[0], "two# Normaone ");
}

pub fn saving() {
    let (mut ui, root) = editing_readme("saving");
    let readme = root.join("README.md");

    // Save writes the file and clears the unsaved mark.
    ui.type_text("Saved ");
    assert!(ui.is_dirty(&readme));
    ui.key(shortcut('s'));
    assert!(!ui.is_dirty(&readme));
    assert_eq!(
        fs::read_to_string(&readme).unwrap(),
        "Saved # Norma\n\n\tindented with a tab\nlast line"
    );
    // Undoing after a save is a change again.
    ui.key(shortcut('z'));
    assert!(ui.is_dirty(&readme));
    ui.key(shortcut('Z'));
    assert!(!ui.is_dirty(&readme));

    // A file with Windows line endings keeps them, and gets them on the
    // lines that are added.
    let unicode = root.join("unicode.txt");
    ui.click_row("unicode.txt");
    ui.click(EDITOR_RIGHT - 20., line_y(0));
    ui.key("enter");
    ui.type_text("new");
    ui.key(shortcut('s'));
    assert_eq!(
        fs::read_to_string(&unicode).unwrap(),
        "héllo wörld\r\nnew\r\nsecond ✓ line\r\n"
    );

    // If something else changes the file on disk meanwhile, saving asks
    // first: until the answer, the other change is left alone.
    fs::write(
        &unicode,
        "changed by another program, and longer than before\n",
    )
    .unwrap();
    ui.type_text("er");
    ui.key(shortcut('s'));
    assert!(
        fs::read_to_string(&unicode)
            .unwrap()
            .starts_with("changed by")
    );
    assert!(ui.is_dirty(&unicode));
    // Choosing to overwrite writes it.
    ui.editor(|editor, window, cx| editor.write(window, cx));
    assert_eq!(
        fs::read_to_string(&unicode).unwrap(),
        "héllo wörld\r\nnewer\r\nsecond ✓ line\r\n"
    );
    assert!(!ui.is_dirty(&unicode));

    // While something else is about to write or move a file (a discard, a
    // rename), saving it waits until that is done, and then goes ahead.
    let held = vec![root.clone()];
    ui.editor(|editor, _, _| editor.hold_writes(&held));
    ui.type_text("!");
    ui.key(shortcut('s'));
    assert!(ui.is_dirty(&unicode));
    assert_eq!(
        fs::read_to_string(&unicode).unwrap(),
        "héllo wörld\r\nnewer\r\nsecond ✓ line\r\n"
    );
    assert!(!ui.editor(|editor, _, _| editor.writing_under(&held)));
    ui.editor(|editor, window, cx| editor.release_writes(&held, window, cx));
    ui.wait_until("the held save to be written", |ui| !ui.is_dirty(&unicode));
    assert_eq!(
        fs::read_to_string(&unicode).unwrap(),
        "héllo wörld\r\nnewer!\r\nsecond ✓ line\r\n"
    );
}

pub fn unsaved_changes() {
    let (mut ui, root) = editing_readme("unsaved");
    let readme = root.join("README.md");
    let notes = root.join("notes.txt");
    let may_close =
        |ui: &mut Ui| ui.workspace(|workspace, window, cx| workspace.may_close(window, cx));

    // With nothing changed, the window may close.
    assert!(may_close(&mut ui));

    // Looking at another file does not lose the changes in this one, even
    // before they have been saved.
    ui.type_text("Draft ");
    ui.click_row("notes.txt");
    assert!(ui.file().unwrap().starts_with("notes.txt: note 1"));
    assert!(ui.is_dirty(&readme));
    ui.screenshot("marked-in-the-tree");
    ui.click(TEXT_LEFT + 16. + 1., line_y(0));
    ui.type_text("x");

    // Coming back, they are there, with the caret and the undo history.
    ui.click_row("README.md");
    assert_eq!(ui.lines()[0], "Draft # Norma");
    assert_eq!(ui.caret(), (0, 6));
    ui.key(shortcut('z'));
    assert_eq!(ui.lines()[0], "Draft# Norma");
    ui.key(shortcut('Z'));
    assert_eq!(ui.lines()[0], "Draft # Norma");

    // Opening another folder saves the open files and closes them.
    let docs = ui.docs();
    ui.open_folders(&[&docs]);
    assert_eq!(ui.file(), None);
    assert_eq!(ui.tabs(), [""; 0]);
    assert!(
        fs::read_to_string(&readme)
            .unwrap()
            .starts_with("Draft # Norma")
    );
    assert!(fs::read_to_string(&notes).unwrap().starts_with("xnote 1 "));

    // Quitting saves what has not had time to be saved, without asking.
    ui.open_folders(&[&root]);
    ui.click_row("README.md");
    ui.click(TEXT_LEFT + 1., line_y(0));
    ui.type_text("Final ");
    assert!(ui.is_dirty(&readme));
    assert!(may_close(&mut ui));
    assert!(
        fs::read_to_string(&readme)
            .unwrap()
            .starts_with("Final Draft # Norma")
    );

    // A save that is still going on is waited for, not raced.
    ui.type_text("Late ");
    let closed = ui.workspace(|workspace, window, cx| {
        let editor = workspace.editor().clone();
        editor.update(cx, |editor, cx| editor.save(window, cx));
        workspace.may_close(window, cx)
    });
    assert!(!closed);
    assert!(!ui.is_dirty(&readme));
    assert!(
        fs::read_to_string(&readme)
            .unwrap()
            .starts_with("Final Late Draft # Norma")
    );

    // A file that something else has changed on disk is not replaced: the
    // window may not close until the user has been asked.
    ui.type_text("Mine ");
    fs::write(&readme, "written by another program\n").unwrap();
    assert!(!may_close(&mut ui));
    assert_eq!(
        fs::read_to_string(&readme).unwrap(),
        "written by another program\n"
    );
    assert!(ui.is_dirty(&readme));

    // "Save All" writes it all the same, after which it may close.
    ui.editor(|editor, _, cx| editor.save_all(cx)).unwrap();
    assert!(
        fs::read_to_string(&readme)
            .unwrap()
            .starts_with("Final Late Mine Draft # Norma")
    );
    assert!(may_close(&mut ui));
}

pub fn composing_and_read_only() {
    let (mut ui, root) = editing_readme("composing");

    // A dead key or an input method puts in text that the next step
    // replaces: "´" then "e" ends up as a single "é".
    ui.editor(|editor, window, cx| {
        editor.replace_and_mark_text_in_range(None, "´", Some(1..1), window, cx);
        assert_eq!(editor.marked_text_range(window, cx), Some(0..1));
        editor.replace_text_in_range(None, "é", window, cx);
        assert_eq!(editor.marked_text_range(window, cx), None);
    });
    assert_eq!(ui.lines()[0], "é# Norma");
    assert_eq!(ui.caret(), (0, 2));
    // The system counts in UTF-16 units: replacing unit 1 to 2 is the "#".
    ui.editor(|editor, window, cx| editor.replace_text_in_range(Some(1..2), "=", window, cx));
    assert_eq!(ui.lines()[0], "é= Norma");

    // A file that is not UTF-8 is shown but can't be changed or saved, as
    // that would destroy what could not be read.
    let latin1 = root.join("latin1.txt");
    fs::write(&latin1, b"caf\xe9\n").unwrap();
    ui.workspace(|workspace, _, cx| workspace.open_file(latin1.clone(), cx));
    assert_eq!(ui.file().as_deref(), Some("latin1.txt: caf\u{fffd}|"));
    ui.click(TEXT_LEFT + 1., line_y(0));
    ui.type_text("x");
    ui.key("backspace");
    ui.key("enter");
    ui.key(shortcut('v'));
    ui.key(shortcut('s'));
    assert_eq!(ui.file().as_deref(), Some("latin1.txt: caf\u{fffd}|"));
    assert_eq!(fs::read(&latin1).unwrap(), b"caf\xe9\n");
    ui.screenshot("read-only");
}
