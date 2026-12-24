//! Find in Files: text looked for in every file of the open folders, from
//! the sidebar's third view.

use crate::harness::{SHOW_EXPLORER, SIDEBAR_LEFT, WINDOW_WIDTH, shortcut};
use std::{fs, path::PathBuf};

use norma::app::actions::{FindInFiles, GoBack, ToggleSidebar};
use norma::ui::{
    layout::{MENU_BAR_CENTER_Y, SIDEBAR_SWITCH_HEIGHT, sidebar_switch_center},
    search_view::{
        SEARCH_DELAY, SEARCH_FIELD_HEIGHT, SEARCH_HEADER_PADDING, SEARCH_ROW_HEIGHT,
        SEARCH_STATUS_HEIGHT,
    },
    sidebar::SidebarView,
};

use crate::harness::Ui;

/// Where to click the SEARCH button of the switch, after Explorer and Source Control
/// (no number: the folder is not in a repository).
const SHOW_SEARCH: (f32, f32) = (
    SIDEBAR_LEFT + sidebar_switch_center(2),
    MENU_BAR_CENTER_Y * 2. + SIDEBAR_SWITCH_HEIGHT / 2.,
);

/// Where the toggles beside the field are: Aa, then W at the right end of
/// the sidebar, inside its padding and the line along its edge.
const TOGGLES_Y: f32 = MENU_BAR_CENTER_Y * 2.
    + SIDEBAR_SWITCH_HEIGHT
    + SEARCH_HEADER_PADDING
    + SEARCH_FIELD_HEIGHT / 2.;
const WHOLE_WORD: (f32, f32) = (WINDOW_WIDTH - SEARCH_HEADER_PADDING - 11., TOGGLES_Y);
const MATCH_CASE: (f32, f32) = (WHOLE_WORD.0 - 22. - 4., TOGGLES_Y);

/// The middle of the row at `index` of the results: under the menu bar,
/// the switch, the field with its padding and the line that counts.
fn result_row(index: usize) -> (f32, f32) {
    let top = MENU_BAR_CENTER_Y * 2.
        + SIDEBAR_SWITCH_HEIGHT
        + SEARCH_HEADER_PADDING
        + SEARCH_FIELD_HEIGHT
        + SEARCH_STATUS_HEIGHT;
    (
        SIDEBAR_LEFT + 100.,
        top + SEARCH_ROW_HEIGHT * (index as f32 + 0.5),
    )
}

fn project(ui: &Ui) -> PathBuf {
    let root = ui.temp.join("haystack");
    fs::create_dir_all(root.join("src")).unwrap();
    fs::create_dir_all(root.join("deep/down")).unwrap();
    fs::create_dir_all(root.join("node_modules/pkg")).unwrap();
    fs::write(
        root.join("src/main.rs"),
        "fn main() {\n    let needle = 1;\n    println!(\"{needle}\");\n}\n",
    )
    .unwrap();
    fs::write(root.join("notes.txt"), "A Needle in a haystack.\nneedles\n").unwrap();
    let filler: String = (1..40).map(|n| format!("filler {n}\n")).collect();
    fs::write(
        root.join("deep/down/far.txt"),
        format!("{filler}the needle is here\n"),
    )
    .unwrap();
    fs::write(root.join("picture.bin"), b"needle\0\x01").unwrap();
    fs::write(root.join("node_modules/pkg/index.js"), "needle").unwrap();
    root
}

fn rows(ui: &mut Ui) -> Vec<String> {
    ui.sidebar(|sidebar, _, _| sidebar.search_rows())
}

fn status(ui: &mut Ui) -> String {
    ui.sidebar(|sidebar, _, _| sidebar.search_status())
}

/// Lets typing pause long enough for the search to start, and lets it end.
fn settle(ui: &mut Ui) {
    ui.draw();
    ui.cx.advance_clock(SEARCH_DELAY * 2);
    ui.draw();
}

pub fn in_all_folders() {
    let mut ui = Ui::new("searching");
    let root = project(&ui);
    ui.open_folders(&[&root]);

    // The button beside Source Control shows the view, with nothing found yet.
    ui.click(SHOW_SEARCH.0, SHOW_SEARCH.1);
    assert_eq!(
        ui.sidebar(|sidebar, _, _| sidebar.view()),
        SidebarView::Search
    );
    assert!(rows(&mut ui).is_empty());
    ui.screenshot("empty");

    // The shortcut gives the field the keyboard, from a file too; what is
    // typed goes into the field, not into the file.
    ui.click(SHOW_EXPLORER.0, SHOW_EXPLORER.1);
    ui.click_row("notes.txt");
    let notes = ui.file().unwrap();
    ui.key(if cfg!(target_os = "macos") {
        "cmd-shift-f"
    } else {
        "ctrl-shift-f"
    });
    assert_eq!(
        ui.sidebar(|sidebar, _, _| sidebar.view()),
        SidebarView::Search
    );
    assert!(ui.sidebar(|sidebar, window, _| sidebar.search_has_keyboard(window)));
    ui.type_text("needle");
    assert_eq!(ui.file().unwrap(), notes);
    assert_eq!(
        ui.sidebar(|sidebar, _, _| sidebar.search_query().to_string()),
        "needle"
    );
    settle(&mut ui);
    // Every file but those not text and those in skipped folders, in the
    // order Go to File lists them; capitals do not matter yet.
    assert_eq!(
        rows(&mut ui),
        [
            "notes.txt",
            "  1: A Needle in a haystack.",
            "  2: needles",
            "deep/down/far.txt",
            "  40: the needle is here",
            "src/main.rs",
            "  2: let needle = 1;",
            "  3: println!(\"{needle}\");",
        ]
    );
    assert_eq!(status(&mut ui), "5 results in 3 files");
    ui.screenshot("found");

    // Capitals, then whole words, from the toggles beside the field.
    ui.click(MATCH_CASE.0, MATCH_CASE.1);
    settle(&mut ui);
    assert_eq!(status(&mut ui), "4 results in 3 files");
    ui.click(WHOLE_WORD.0, WHOLE_WORD.1);
    settle(&mut ui);
    assert_eq!(status(&mut ui), "3 results in 2 files");
    assert_eq!(rows(&mut ui)[0], "deep/down/far.txt");
    ui.screenshot("toggled");
    ui.click(MATCH_CASE.0, MATCH_CASE.1);
    ui.click(WHOLE_WORD.0, WHOLE_WORD.1);
    settle(&mut ui);
    assert_eq!(status(&mut ui), "5 results in 3 files");

    // A click on a place shows its file there, far down, with what was
    // found selected and the caret at its end; the keyboard is in the
    // text. The file was not open: it is selected once it is read.
    ui.click(result_row(4).0, result_row(4).1);
    assert!(ui.file().unwrap().starts_with("far.txt:"));
    assert_eq!(ui.caret(), (39, 10));
    assert_eq!(ui.selected().as_deref(), Some("needle"));
    assert!(!ui.sidebar(|sidebar, window, _| sidebar.search_has_keyboard(window)));
    ui.screenshot("gone-to");

    // In a file already open, it is selected at once; Back goes back to
    // where the caret was.
    assert!(ui.tabs().contains(&"notes.txt".to_string()));
    ui.click(result_row(1).0, result_row(1).1);
    assert!(ui.file().unwrap().starts_with("notes.txt:"));
    assert_eq!(ui.caret(), (0, 8));
    assert_eq!(ui.selected().as_deref(), Some("Needle"));
    ui.action(GoBack);
    assert!(ui.file().unwrap().starts_with("far.txt:"));
    assert_eq!(ui.caret(), (39, 10));

    // A click on a file hides its places, and another shows them again.
    ui.click(result_row(0).0, result_row(0).1);
    assert_eq!(rows(&mut ui)[..2], ["notes.txt", "deep/down/far.txt"]);
    ui.click(result_row(0).0, result_row(0).1);
    assert_eq!(rows(&mut ui)[1], "  1: A Needle in a haystack.");

    // What is typed in a file and not yet saved is searched as it is.
    ui.editor(|editor, window, cx| editor.go_to_line(1, None, window, cx));
    ui.type_text("needle ");
    ui.action(FindInFiles);
    assert!(ui.sidebar(|sidebar, window, _| sidebar.search_has_keyboard(window)));
    ui.key("enter");
    ui.draw();
    assert_eq!(
        rows(&mut ui)[3..5],
        ["deep/down/far.txt", "  1: needle filler 1"]
    );

    // A selection of one line is what is looked for.
    ui.editor(|editor, window, cx| editor.go_to_line(1, None, window, cx));
    for _ in 0.."needle".len() {
        ui.key("shift-right");
    }
    assert_eq!(ui.selected().as_deref(), Some("needle"));
    ui.key("right");
    ui.key("right");
    ui.key("shift-end");
    assert_eq!(ui.selected().as_deref(), Some("filler 1"));
    ui.action(FindInFiles);
    assert_eq!(
        ui.sidebar(|sidebar, _, _| sidebar.search_query().to_string()),
        "filler 1"
    );
    ui.draw();
    // "needle filler 1", then "filler 10" to "filler 19".
    assert_eq!(status(&mut ui), "11 results in 1 file");

    // Escape gives the keyboard back to the text; nothing found is said.
    ui.key("escape");
    assert!(!ui.sidebar(|sidebar, window, _| sidebar.search_has_keyboard(window)));
    ui.action(FindInFiles);
    for _ in 0..20 {
        ui.key("backspace");
    }
    ui.type_text("nowhere to be found");
    settle(&mut ui);
    assert_eq!(status(&mut ui), "No results.");
    assert!(rows(&mut ui).is_empty());
    ui.screenshot("nothing");

    // With the sidebar hidden, Find in Files shows it again, with the
    // keyboard in the field.
    ui.action(ToggleSidebar);
    assert!(!ui.workspace(|workspace, _, _| workspace.sidebar_is_open()));
    ui.action(FindInFiles);
    assert!(ui.workspace(|workspace, _, _| workspace.sidebar_is_open()));
    assert!(ui.sidebar(|sidebar, window, _| sidebar.search_has_keyboard(window)));
    for _ in 0..30 {
        ui.key("backspace");
    }
    ui.type_text("needle");
    settle(&mut ui);
    assert_eq!(status(&mut ui), "6 results in 3 files");

    // Every open folder is searched, each file named from its folder on.
    // What was typed is looked for again in the folders opened.
    let other = ui.temp.join("other");
    fs::create_dir_all(&other).unwrap();
    fs::write(other.join("needle.md"), "# Other\n\nA needle, elsewhere.\n").unwrap();
    ui.open_folders(&[&root, &other]);
    assert_eq!(status(&mut ui), "7 results in 4 files");
    let found = rows(&mut ui);
    assert_eq!(found[0], "haystack/notes.txt");
    let at = found
        .iter()
        .position(|row| row == "other/needle.md")
        .unwrap();
    assert_eq!(found[at + 1], "  3: A needle, elsewhere.");
    ui.screenshot("two-folders");
    ui.click(result_row(at + 1).0, result_row(at + 1).1);
    assert!(ui.file().unwrap().starts_with("needle.md:"));
    assert_eq!(ui.caret(), (2, 8));
    assert_eq!(ui.selected().as_deref(), Some("needle"));

    // Closing them forgets what was found.
    ui.sidebar(|sidebar, _, cx| sidebar.close_folders(cx));
    assert!(rows(&mut ui).is_empty());
    assert_eq!(status(&mut ui), "");
}

/// Where the byte `index` of the field's text is drawn.
fn text_x(ui: &mut Ui, index: usize) -> f32 {
    ui.sidebar(|sidebar, _, _| sidebar.search_text_x(index))
        .unwrap()
}

fn query(ui: &mut Ui) -> String {
    ui.sidebar(|sidebar, _, _| sidebar.search_query().to_string())
}

fn selected(ui: &mut Ui) -> String {
    ui.sidebar(|sidebar, _, _| sidebar.search_selected().to_string())
}

fn asking(ui: &mut Ui) -> bool {
    ui.sidebar(|sidebar, _, _| sidebar.search_is_under_way())
}

pub fn selecting_in_the_field() {
    let mut ui = Ui::new("search-selecting");
    let root = project(&ui);
    ui.open_folders(&[&root]);
    ui.action(FindInFiles);
    let paste = shortcut('v');

    // Letters of several bytes, pasted: the test's keys are plain ones.
    let text = "the wörld 😀 needle";
    ui.copy_text(text);
    ui.key(paste);
    assert_eq!(query(&mut ui), text);
    assert_eq!(selected(&mut ui), "");
    settle(&mut ui);
    assert_eq!(status(&mut ui), "No results.");
    assert!(!asking(&mut ui));

    // A double click takes the word under it, whatever its letters, and
    // asks nothing again: the text is as it was.
    let y = TOGGLES_Y;
    let word = text_x(&mut ui, "the wö".len());
    ui.double_click(word + 1., y);
    assert_eq!(selected(&mut ui), "wörld");
    assert!(!asking(&mut ui));
    assert!(ui.sidebar(|sidebar, window, _| sidebar.search_has_keyboard(window)));
    ui.screenshot("word");
    assert_eq!(ui.copy().as_deref(), Some("wörld"));
    assert_eq!(query(&mut ui), text);

    // The same at a place written here, read off a picture of the field
    // and not asked of it: the text is measured as it is drawn.
    ui.double_click(SIDEBAR_LEFT + 120., y);
    assert_eq!(selected(&mut ui), "needle");

    // A triple click takes everything; a click puts the caret there and
    // selects nothing.
    ui.triple_click(word + 1., y);
    assert_eq!(selected(&mut ui), text);
    let after_the = text_x(&mut ui, 3);
    ui.click(after_the, y);
    assert_eq!(selected(&mut ui), "");
    assert_eq!(ui.copy(), None);

    // Shift and the arrows select from the caret, by whole characters;
    // Shift and a click from where the selection began.
    for _ in 0..6 {
        ui.key("shift-right");
    }
    assert_eq!(selected(&mut ui), " wörld");
    ui.key("shift-left");
    assert_eq!(selected(&mut ui), " wörl");
    let end = text_x(&mut ui, text.len());
    ui.shift_click(end + 20., y);
    assert_eq!(selected(&mut ui), " wörld 😀 needle");
    ui.key("shift-home");
    assert_eq!(selected(&mut ui), "the");
    assert!(!asking(&mut ui));

    // A plain arrow goes to that end of what is selected.
    ui.key("right");
    assert_eq!(selected(&mut ui), "");
    ui.key("shift-end");
    assert_eq!(selected(&mut ui), " wörld 😀 needle");
    ui.key("left");
    ui.key("shift-home");
    assert_eq!(selected(&mut ui), "the");

    // A drag selects, backwards too, and past the end of the text.
    let start = text_x(&mut ui, 0);
    let needle = text_x(&mut ui, text.len() - "needle".len());
    ui.drag((needle, y), (end + 30., y + 40.));
    assert_eq!(selected(&mut ui), "needle");
    ui.screenshot("dragged");
    ui.drag((needle, y), (start - 3., y));
    assert_eq!(selected(&mut ui), "the wörld 😀 ");
    assert_eq!(query(&mut ui), text);
    assert!(!asking(&mut ui));

    // Backspace takes what is selected, and what is left is looked for.
    ui.key("backspace");
    assert_eq!(query(&mut ui), "needle");
    assert!(asking(&mut ui));
    settle(&mut ui);
    assert_eq!(status(&mut ui), "5 results in 3 files");

    // Select All is the field's, not the file's; typing takes its place.
    ui.key(shortcut('a'));
    assert_eq!(selected(&mut ui), "needle");
    assert_eq!(ui.selected(), None);
    ui.type_text("fill");
    assert_eq!(query(&mut ui), "fill");
    // Delete takes a selection too, and a paste goes in its place.
    ui.type_text("er x");
    ui.key("shift-left");
    ui.key("shift-left");
    ui.key("delete");
    assert_eq!(query(&mut ui), "filler");
    ui.key("shift-left");
    ui.key("shift-left");
    ui.copy_text(" 39");
    ui.key(paste);
    assert_eq!(query(&mut ui), "fill 39");
    let at = text_x(&mut ui, 1);
    ui.double_click(at, y);
    assert_eq!(selected(&mut ui), "fill");
    ui.copy_text("filler");
    ui.key(paste);
    assert_eq!(query(&mut ui), "filler 39");
    settle(&mut ui);
    assert_eq!(status(&mut ui), "1 result in 1 file");

    // Cut takes it out and the search starts over.
    let at = text_x(&mut ui, 8);
    ui.double_click(at, y);
    assert_eq!(selected(&mut ui), "39");
    ui.clear_clipboard();
    ui.key(shortcut('x'));
    assert_eq!(ui.clipboard().as_deref(), Some("39"));
    assert_eq!(query(&mut ui), "filler ");
    assert!(asking(&mut ui));
    settle(&mut ui);
    assert_eq!(status(&mut ui), "39 results in 1 file");

    // What Find in Files takes from the file's selection is all selected,
    // so that typing takes its place.
    ui.click(result_row(1).0, result_row(1).1);
    ui.key("shift-end");
    let taken = ui.selected().unwrap();
    assert!(!taken.is_empty());
    ui.action(FindInFiles);
    assert_eq!(query(&mut ui), taken);
    assert_eq!(selected(&mut ui), taken);
    ui.type_text("needles");
    assert_eq!(query(&mut ui), "needles");
    settle(&mut ui);
    assert_eq!(status(&mut ui), "1 result in 1 file");

    // With nothing selected in the field, Cut and Copy do nothing: not
    // to the file beside it either, where something is selected.
    assert_eq!(selected(&mut ui), "");
    let lines = ui.lines();
    ui.clear_clipboard();
    ui.key(shortcut('x'));
    ui.key(shortcut('c'));
    assert_eq!(ui.lines(), lines);
    assert_eq!(ui.clipboard(), None);
    assert_eq!(ui.selected().as_deref(), Some(taken.as_str()));
}
