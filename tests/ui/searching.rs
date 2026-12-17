//! Find in Files: text looked for in every file of the open folders, from
//! the sidebar's third view.

use std::{fs, path::PathBuf};

use orion::app::actions::{FindInFiles, ToggleSidebar};
use orion::ui::{
    layout::{MENU_BAR_CENTER_Y, SIDEBAR_SWITCH_HEIGHT, SIDEBAR_WIDTH},
    search_view::{
        SEARCH_DELAY, SEARCH_FIELD_HEIGHT, SEARCH_HEADER_PADDING, SEARCH_ROW_HEIGHT,
        SEARCH_STATUS_HEIGHT,
    },
    sidebar::SidebarView,
};

use crate::harness::Ui;

/// Where to click the SEARCH button of the switch, after EXPLORER and GIT
/// (no number: the folder is not in a repository).
const SHOW_SEARCH: (f32, f32) = (150., MENU_BAR_CENTER_Y * 2. + SIDEBAR_SWITCH_HEIGHT / 2.);

/// Where the toggles beside the field are: Aa, then W at the right end of
/// the sidebar, inside its padding and the line along its edge.
const TOGGLES_Y: f32 = MENU_BAR_CENTER_Y * 2.
    + SIDEBAR_SWITCH_HEIGHT
    + SEARCH_HEADER_PADDING
    + SEARCH_FIELD_HEIGHT / 2.;
const WHOLE_WORD: (f32, f32) = (SIDEBAR_WIDTH - 1. - SEARCH_HEADER_PADDING - 11., TOGGLES_Y);
const MATCH_CASE: (f32, f32) = (WHOLE_WORD.0 - 22. - 4., TOGGLES_Y);

/// The middle of the row at `index` of the results: under the menu bar,
/// the switch, the field with its padding and the line that counts.
fn result_row(index: usize) -> (f32, f32) {
    let top = MENU_BAR_CENTER_Y * 2.
        + SIDEBAR_SWITCH_HEIGHT
        + SEARCH_HEADER_PADDING
        + SEARCH_FIELD_HEIGHT
        + SEARCH_STATUS_HEIGHT;
    (100., top + SEARCH_ROW_HEIGHT * (index as f32 + 0.5))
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

    // The button beside GIT shows the view, with nothing found yet.
    ui.click(SHOW_SEARCH.0, SHOW_SEARCH.1);
    assert_eq!(
        ui.sidebar(|sidebar, _, _| sidebar.view()),
        SidebarView::Search
    );
    assert!(rows(&mut ui).is_empty());
    ui.screenshot("empty");

    // The shortcut gives the field the keyboard, from a file too; what is
    // typed goes into the field, not into the file.
    ui.click(40., 43.);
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

    // A click on a place shows its file there, far down; the keyboard is
    // in the text.
    ui.click(result_row(4).0, result_row(4).1);
    assert!(ui.file().unwrap().starts_with("far.txt:"));
    assert_eq!(ui.caret(), (39, 4));
    assert!(!ui.sidebar(|sidebar, window, _| sidebar.search_has_keyboard(window)));
    ui.screenshot("gone-to");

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
    assert_eq!(ui.caret(), (2, 2));

    // Closing them forgets what was found.
    ui.sidebar(|sidebar, _, cx| sidebar.close_folders(cx));
    assert!(rows(&mut ui).is_empty());
    assert_eq!(status(&mut ui), "");
}
