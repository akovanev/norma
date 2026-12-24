//! Wrapping lines too long for the pane onto several rows.

use std::fs;

use crate::harness::{TEXT_LEFT, Ui, line_y, shortcut};

pub fn word_wrap() {
    let mut ui = Ui::new("wrapping");
    let root = ui.project();
    // A short line, one of 36 words, one of 130 letters with nowhere to
    // break, and a short one. The pane holds nearly 70 letters across.
    let words = "word ".repeat(36);
    let letters = "x".repeat(130);
    let long = root.join("long.txt");
    fs::write(&long, format!("short\n{words}\n{letters}\nend")).unwrap();
    ui.open_folders(&[&root]);
    ui.click_row("long.txt");
    assert_eq!(ui.row_count(), 4);
    ui.screenshot("off");

    // Alt+Z wraps: the words take three rows and the letters two.
    ui.key("alt-z");
    assert_eq!(ui.row_count(), 7);
    ui.screenshot("on");

    // A click on the second row of the words lands in that line, at the
    // start of a word well along it.
    ui.click(TEXT_LEFT + 1., line_y(2));
    let (line, second_row) = ui.caret();
    assert_eq!(line, 1);
    assert!(second_row >= 60 && second_row % 5 == 0, "{second_row}");

    // Up and down go by rows, as the text is seen: down the line, into the
    // next, and back to where they started.
    ui.key("down");
    let (line, third_row) = ui.caret();
    assert_eq!(line, 1);
    assert!(third_row > second_row && third_row % 5 == 0, "{third_row}");
    ui.key("down");
    assert_eq!(ui.caret(), (2, 0));
    ui.key("down");
    let (line, offset) = ui.caret();
    assert_eq!(line, 2);
    assert!((60..130).contains(&offset), "{offset}");
    ui.key("down");
    assert_eq!(ui.caret(), (3, 0));
    for _ in 0..4 {
        ui.key("up");
    }
    assert_eq!(ui.caret(), (1, second_row));
    ui.key("up");
    assert_eq!(ui.caret(), (1, 0));
    ui.key("up");
    assert_eq!(ui.caret(), (0, 0));

    // Dragging from the second row of the words to the third selects what
    // is between, across the wrap.
    ui.drag((TEXT_LEFT + 1., line_y(2)), (TEXT_LEFT + 1., line_y(3)));
    let selected = ui.selected().unwrap();
    assert_eq!(selected.len(), third_row - second_row);
    assert!(selected.starts_with("word "));
    ui.screenshot("selected");

    // Typing goes in where the caret is drawn, and the rows follow.
    ui.click(TEXT_LEFT + 1., line_y(2));
    ui.type_text("NEW ");
    assert_eq!(&ui.lines()[1][second_row..second_row + 8], "NEW word");
    assert_eq!(ui.caret(), (1, second_row + 4));
    assert_eq!(ui.row_count(), 7);
    // Enough more for a fourth row, at the end of the line: End goes to
    // the end of the row first, and then of the line.
    ui.key("end");
    ui.key("end");
    ui.type_text(&"more ".repeat(8));
    assert_eq!(ui.row_count(), 8);
    ui.screenshot("typed");

    // A narrower pane wraps sooner.
    ui.key(shortcut('\\'));
    assert!(ui.row_count() > 8, "{}", ui.row_count());
    ui.screenshot("narrow");

    // Wrapping is how the text is drawn, not a change to it: the lines are
    // the same four, in the window and on disk.
    ui.wait_for_auto_save();
    let saved = fs::read_to_string(&long).unwrap();
    assert_eq!(saved.lines().count(), 4);
    assert_eq!(saved, ui.lines().join("\n"));

    // Alt+Z again, and each line is one row that scrolls sideways.
    ui.key("alt-z");
    assert_eq!(ui.row_count(), 4);
    ui.screenshot("off-again");
}

pub fn deep_in_a_file() {
    let mut ui = Ui::new("wrapping-deep");
    let root = ui.project();
    ui.open_folders(&[&root]);
    // 300 lines, most of them longer than the pane is wide.
    ui.click_row("notes.txt");
    ui.click(TEXT_LEFT + 20., line_y(0));
    assert_eq!(ui.row_count(), 301);
    ui.key("alt-z");
    let wrapped = ui.row_count();
    assert!(wrapped > 600, "{wrapped}");

    // A place near the end is found, selected and scrolled to, by rows:
    // it is hundreds of rows further down than it is lines.
    ui.key(shortcut('f'));
    ui.editor(|editor, window, cx| editor.set_find_query("note 299", window, cx));
    assert_eq!(ui.selected().as_deref(), Some("note 299"));
    assert_eq!(ui.caret(), (298, 8));
    ui.screenshot("found");

    // From there, down goes along the rows of that line, which is four
    // rows long, and then into the next line.
    ui.key("escape");
    ui.key("down");
    let (line, offset) = ui.caret();
    assert_eq!(line, 298);
    assert!((60..100).contains(&offset), "{offset}");
    ui.key("end");
    ui.key("end");
    ui.key("down");
    assert_eq!(ui.caret(), (299, 9));

    // Typing there keeps the rows above as they were.
    ui.type_text("x");
    assert_eq!(ui.lines()[299], "note 300 x");
    assert_eq!(ui.row_count(), wrapped);
    ui.screenshot("typed");
}

pub fn home_and_end_by_rows() {
    let mut ui = Ui::new("wrapping-home-end");
    let root = ui.project();
    // A line of 36 words, which takes three rows when wrapped.
    let words = "word ".repeat(36);
    fs::write(root.join("long.txt"), format!("short\n{words}\nend")).unwrap();
    ui.open_folders(&[&root]);
    ui.click_row("long.txt");
    ui.key("alt-z");
    assert_eq!(ui.row_count(), 5);

    // Where the second and third rows of the words start.
    ui.click(TEXT_LEFT + 1., line_y(2));
    let (_, second) = ui.caret();
    ui.click(TEXT_LEFT + 1., line_y(3));
    let (_, third) = ui.caret();
    assert!(
        second > 0 && third > second && third < words.len(),
        "{second} {third}"
    );

    // Home in the middle of the second row goes to its start, and from
    // there to the start of the line; again, it stays.
    ui.click(TEXT_LEFT + 200., line_y(2));
    let (line, middle) = ui.caret();
    assert_eq!(line, 1);
    assert!(middle > second && middle < third, "{middle}");
    ui.key("home");
    assert_eq!(ui.caret(), (1, second));
    ui.key("home");
    assert_eq!(ui.caret(), (1, 0));
    ui.key("home");
    assert_eq!(ui.caret(), (1, 0));

    // End goes to the last place on the row, before the space the line
    // breaks after (the break itself is drawn at the start of the next
    // row), then to the end of the line, and stays there.
    ui.click(TEXT_LEFT + 200., line_y(2));
    ui.key("end");
    assert_eq!(ui.caret(), (1, third - 1));
    ui.screenshot("row-end");
    ui.key("end");
    assert_eq!(ui.caret(), (1, words.len()));
    ui.key("end");
    assert_eq!(ui.caret(), (1, words.len()));

    // On the last row, the end of the row is the end of the line, and
    // Home goes to the start of that row first.
    ui.key("home");
    assert_eq!(ui.caret(), (1, third));
    ui.key("home");
    assert_eq!(ui.caret(), (1, 0));

    // Shift extends the selection to the ends of the row.
    ui.click(TEXT_LEFT + 200., line_y(2));
    ui.key("shift-end");
    assert_eq!(ui.selected().as_deref(), Some(&words[middle..third - 1]));
    ui.key("shift-home");
    assert_eq!(ui.selected().as_deref(), Some(&words[second..middle]));
    ui.key("shift-home");
    assert_eq!(ui.selected().as_deref(), Some(&words[..middle]));
    ui.screenshot("selected");

    // Without wrapping, Home and End go to the ends of the line.
    ui.key("alt-z");
    assert_eq!(ui.row_count(), 3);
    ui.click(TEXT_LEFT + 200., line_y(1));
    let (_, at) = ui.caret();
    assert!(at > 0 && at < words.len(), "{at}");
    ui.key("end");
    assert_eq!(ui.caret(), (1, words.len()));
    ui.key("home");
    assert_eq!(ui.caret(), (1, 0));
}
