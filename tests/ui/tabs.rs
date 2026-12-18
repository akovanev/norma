//! Several files open at once, each in a tab, and changes saved by
//! themselves.

use crate::harness::EDITOR_RIGHT;
use crate::harness::{EDITOR_LEFT, WINDOW_WIDTH};
use std::fs;

use norma::ui::{
    editor::SaveProblem,
    layout::{RowButton, row_button_x},
};

use crate::harness::{TEXT_LEFT, Ui, line_y, shortcut};

/// The name of the file being shown.
fn shown(ui: &mut Ui) -> Option<String> {
    ui.editor(|editor, _, _| {
        let name = editor.file()?.path.file_name()?;
        Some(name.to_string_lossy().into_owned())
    })
}

pub fn opening_and_closing() {
    let mut ui = Ui::new("tabs");
    let root = ui.project();
    ui.open_folders(&[&root]);

    // Each file that is clicked gets a tab, and the last one is shown.
    assert_eq!(ui.tabs(), [""; 0]);
    ui.click_row("README.md");
    ui.click_row("notes.txt");
    ui.click_row("unicode.txt");
    assert_eq!(ui.tabs(), ["README.md", "notes.txt", "unicode.txt"]);
    assert_eq!(shown(&mut ui).as_deref(), Some("unicode.txt"));
    // All of them were read, not only the last one clicked.
    let all_read =
        ui.editor(|editor, _, _| editor.files().iter().all(|file| file.buffer().is_some()));
    assert!(all_read);

    // Clicking a file that is open shows its tab instead of adding one.
    ui.click_row("README.md");
    assert_eq!(ui.tabs().len(), 3);
    assert_eq!(shown(&mut ui).as_deref(), Some("README.md"));

    // Clicking a tab shows its file and gives it the keyboard.
    ui.click_tab(1);
    assert_eq!(shown(&mut ui).as_deref(), Some("notes.txt"));
    ui.type_text("x");
    assert!(ui.lines()[0].starts_with("xnote 1 "));
    ui.screenshot("three-files");

    // Ctrl+Tab goes to the next tab and Ctrl+Shift+Tab to the one before,
    // round the ends.
    ui.key("ctrl-tab");
    assert_eq!(shown(&mut ui).as_deref(), Some("unicode.txt"));
    ui.key("ctrl-tab");
    assert_eq!(shown(&mut ui).as_deref(), Some("README.md"));
    ui.key("ctrl-shift-tab");
    ui.key("ctrl-shift-tab");
    assert_eq!(shown(&mut ui).as_deref(), Some("notes.txt"));

    // The × of a tab closes its file; the one being shown stays shown.
    ui.close_tab(0);
    assert_eq!(ui.tabs(), ["notes.txt", "unicode.txt"]);
    assert_eq!(shown(&mut ui).as_deref(), Some("notes.txt"));

    // Closing a file saves its changes first.
    let notes = root.join("notes.txt");
    assert!(ui.is_dirty(&notes));
    ui.key(shortcut('w'));
    assert_eq!(ui.tabs(), ["unicode.txt"]);
    assert_eq!(shown(&mut ui).as_deref(), Some("unicode.txt"));
    assert!(fs::read_to_string(&notes).unwrap().starts_with("xnote 1 "));

    // With the last one closed, nothing is shown.
    ui.key(shortcut('w'));
    assert_eq!(ui.file(), None);
    ui.key(shortcut('w'));
    ui.screenshot("all-closed");

    // Files of the same name show their folders.
    fs::write(root.join("src/README.md"), "another\n").unwrap();
    ui.click_row("README.md");
    ui.workspace(|workspace, _, cx| workspace.open_file(root.join("src/README.md"), cx));
    assert_eq!(ui.tabs(), ["README.md", "README.md"]);
    assert_eq!(ui.file().as_deref(), Some("README.md: another|"));
    ui.screenshot("same-names");

    // A new tab goes next to the one being shown. More tabs than fit
    // scroll sideways, and the one being shown is scrolled into view.
    ui.click_tab(0);
    for n in 0..40 {
        let file = root.join(format!("src/file{n}.txt"));
        fs::write(&file, format!("{n}\n")).unwrap();
        ui.workspace(|workspace, _, cx| workspace.open_file(file, cx));
    }
    assert_eq!(ui.tabs().len(), 42);
    assert_eq!(ui.tabs()[..2], ["README.md", "file0.txt"]);
    assert_eq!(shown(&mut ui).as_deref(), Some("file39.txt"));
    let (left, right, _) = ui.tab(40);
    assert!(
        left >= EDITOR_LEFT && right <= EDITOR_RIGHT,
        "{left} to {right}"
    );
    // Scrolled out of view, a tab can be scrolled back to and clicked.
    ui.scroll(340., 28. + 15., 5000., 0.);
    ui.click_tab(0);
    assert_eq!(shown(&mut ui).as_deref(), Some("README.md"));
    ui.screenshot("many");
}

pub fn auto_saving() {
    let mut ui = Ui::new("auto-save");
    let root = ui.project();
    let readme = root.join("README.md");
    let notes = root.join("notes.txt");
    let on_disk = |path: &std::path::Path| fs::read_to_string(path).unwrap();
    ui.open_folders(&[&root]);
    ui.click_row("README.md");
    ui.click(TEXT_LEFT + 1., line_y(0));

    // A change is saved by itself, a moment after typing stops.
    ui.type_text("Auto ");
    assert!(ui.is_dirty(&readme));
    assert!(on_disk(&readme).starts_with("# Norma"));
    ui.wait_for_auto_save();
    assert!(!ui.is_dirty(&readme));
    assert!(on_disk(&readme).starts_with("Auto # Norma"));

    // Undoing is a change too.
    ui.key(shortcut('z'));
    assert!(ui.is_dirty(&readme));
    ui.wait_for_auto_save();
    assert!(!ui.is_dirty(&readme));
    assert!(on_disk(&readme).starts_with("Auto# Norma"));
    ui.key(shortcut('z'));
    ui.wait_for_auto_save();
    assert!(on_disk(&readme).starts_with("# Norma"));

    // Text still being composed with a dead key is not saved half-way.
    ui.editor(|editor, window, cx| {
        use gpui::EntityInputHandler;
        editor.replace_and_mark_text_in_range(None, "´", Some(1..1), window, cx);
    });
    ui.wait_for_auto_save();
    assert!(on_disk(&readme).starts_with("# Norma"));
    ui.editor(|editor, window, cx| {
        use gpui::EntityInputHandler;
        editor.replace_text_in_range(None, "é", window, cx);
    });
    ui.wait_for_auto_save();
    assert!(on_disk(&readme).starts_with("é# Norma"));

    // A file that another program has changed meanwhile is not replaced.
    // The changes stay unsaved, and the tab and a note under the text say so.
    fs::write(&readme, "written by another program\n").unwrap();
    ui.type_text("x");
    ui.wait_for_auto_save();
    assert_eq!(on_disk(&readme), "written by another program\n");
    assert!(ui.is_dirty(&readme));
    let problem = ui.editor(|editor, _, _| editor.file().unwrap().problem.clone());
    assert_eq!(problem, Some(SaveProblem::ChangedOnDisk));
    ui.screenshot("not-saved");

    // Closing it asks first, so it stays open until the answer. Discarding
    // the changes closes it and leaves the other program's text alone.
    ui.close_tab(0);
    assert_eq!(ui.tabs(), ["README.md"]);
    ui.editor(|editor, _, cx| {
        let id = editor.file().unwrap().id();
        editor.discard(id, cx)
    });
    assert_eq!(ui.tabs(), [""; 0]);
    assert_eq!(on_disk(&readme), "written by another program\n");

    // Opened again, it shows what is on disk.
    ui.click_row("README.md");
    assert_eq!(
        ui.file().as_deref(),
        Some("README.md: written by another program|")
    );

    // A tab left open does not go on showing old text: coming back to it
    // reads the file again if it has changed.
    ui.click_row("notes.txt");
    fs::write(&readme, "changed while another file was shown\n").unwrap();
    ui.click_tab(0);
    assert_eq!(
        ui.file().as_deref(),
        Some("README.md: changed while another file was shown|")
    );

    // The same happens to every open file when the window comes back to
    // the front, the one being shown included. One with changes of its own
    // is left alone, and so is one that is gone from the disk.
    fs::write(&readme, "changed while the window was behind\n").unwrap();
    fs::write(&notes, "also changed\n").unwrap();
    ui.editor(|editor, _, cx| editor.reload_changed(cx));
    assert_eq!(
        ui.file().as_deref(),
        Some("README.md: changed while the window was behind|")
    );
    ui.click_tab(1);
    assert_eq!(ui.file().as_deref(), Some("notes.txt: also changed|"));
    ui.type_text("mine ");
    fs::write(&notes, "changed again\n").unwrap();
    let hidden = root.join("hidden.txt");
    fs::rename(&readme, &hidden).unwrap();
    ui.editor(|editor, _, cx| editor.reload_changed(cx));
    assert_eq!(ui.file().as_deref(), Some("notes.txt: mine also changed|"));
    ui.click_tab(0);
    assert_eq!(
        ui.file().as_deref(),
        Some("README.md: changed while the window was behind|")
    );
    // Put back as the rest of the scenario expects them.
    fs::rename(&hidden, &readme).unwrap();
    ui.click_tab(1);
    ui.key(shortcut('z'));
    ui.key(shortcut('z'));
    ui.editor(|editor, _, cx| editor.reload_changed(cx));
    assert_eq!(ui.file().as_deref(), Some("notes.txt: changed again|"));
    fs::write(&notes, "note 1 again\n").unwrap();
    ui.click_tab(0);
    ui.click_tab(1);
    ui.click_tab(0);

    // A save that was about to happen does not bring back a deleted file.
    ui.click(TEXT_LEFT + 1., line_y(0));
    ui.type_text("y");
    assert!(ui.is_dirty(&readme));
    ui.sidebar(|sidebar, window, cx| sidebar.delete(readme.clone(), window, cx));
    ui.wait_for_auto_save();
    assert!(!readme.exists());
    assert_eq!(ui.tabs(), ["notes.txt"]);

    // Nor does it write a renamed file under its old name.
    let moved = root.join("moved.txt");
    ui.click(TEXT_LEFT + 1., line_y(0));
    ui.type_text("z");
    fs::rename(&notes, &moved).unwrap();
    ui.editor(|editor, _, cx| editor.renamed(&notes, &moved, cx));
    ui.wait_for_auto_save();
    assert!(!notes.exists());
    assert!(on_disk(&moved).starts_with("znote 1 "));
    assert!(!ui.is_dirty(&moved));
}

pub fn following_and_dragging() {
    let mut ui = Ui::new("tabs-following");
    let root = ui.project();
    let docs = ui.docs();
    let deep = root.join("src/ui/deep.rs");
    fs::write(&deep, "fn deep() {}\n").unwrap();
    ui.open_folders(&[&root, &docs]);

    // The tree selects the file being shown, whichever way it came to be.
    ui.click_row("README.md");
    ui.click_row("notes.txt");
    ui.click_row("guide.md");
    assert_eq!(ui.selected_row().as_deref(), Some("guide.md"));
    ui.click_tab(0);
    assert_eq!(ui.selected_row().as_deref(), Some("README.md"));
    ui.key("ctrl-tab");
    assert_eq!(ui.selected_row().as_deref(), Some("notes.txt"));
    ui.key(shortcut('w'));
    assert_eq!(ui.selected_row().as_deref(), Some("guide.md"));

    // A file inside folders that are closed has them opened.
    assert!(!ui.rows().contains(&"deep.rs".to_string()));
    ui.workspace(|workspace, _, cx| workspace.open_file(deep.clone(), cx));
    assert_eq!(ui.selected_row().as_deref(), Some("deep.rs"));
    // The roots are in the order of their names: docs, then project.
    assert_eq!(
        ui.rows()[..7],
        [
            "docs", "guide.md", "project", "src", "ui", "deep.rs", "main.rs"
        ]
    );
    ui.screenshot("revealed");

    // Selecting a folder by hand is not undone, and a file outside the
    // folders leaves nothing selected.
    ui.click_row("docs");
    assert_eq!(ui.selected_row().as_deref(), Some("docs"));
    let outside = ui.temp.join("outside.txt");
    fs::write(&outside, "outside\n").unwrap();
    ui.workspace(|workspace, _, cx| workspace.open_file(outside.clone(), cx));
    assert_eq!(ui.selected_row(), None);
    ui.key(shortcut('w'));

    // Dragging a tab onto another puts it there; the others make room.
    ui.click_row("notes.txt");
    ui.click_row("tabs.go");
    assert_eq!(
        ui.tabs(),
        ["README.md", "guide.md", "deep.rs", "notes.txt", "tabs.go"]
    );
    // The row is scrolled to the tab shown, so the first tab's left end
    // may be out of view.
    let (x, y) = ui.tab_grip(0);
    let (to_x, _) = ui.tab_grip(2);
    ui.mouse_down(x, y, false);
    ui.mouse_move(x + 20., y);
    ui.mouse_move(to_x, y);
    ui.screenshot("dragging");
    ui.mouse_up(to_x, y);
    assert_eq!(
        ui.tabs(),
        ["guide.md", "deep.rs", "README.md", "notes.txt", "tabs.go"]
    );
    // The file that was shown is still the one shown.
    assert!(ui.file().unwrap().starts_with("tabs.go:"));

    // Leftwards, and onto the empty end of the row.
    ui.drag_tab(3, 0);
    assert_eq!(
        ui.tabs(),
        ["notes.txt", "guide.md", "deep.rs", "README.md", "tabs.go"]
    );
    let (x, y) = ui.tab_grip(1);
    ui.mouse_down(x, y, false);
    ui.mouse_move(x + 20., y);
    ui.mouse_move(EDITOR_RIGHT - 20., y);
    ui.mouse_up(EDITOR_RIGHT - 20., y);
    assert_eq!(
        ui.tabs(),
        ["notes.txt", "deep.rs", "README.md", "tabs.go", "guide.md"]
    );

    // A press and release without moving is still a click.
    ui.click_tab(1);
    assert!(ui.file().unwrap().starts_with("deep.rs:"));
    assert_eq!(
        ui.tabs(),
        ["notes.txt", "deep.rs", "README.md", "tabs.go", "guide.md"]
    );
    ui.screenshot("reordered");
}

/// Every file in the folder `kept` and the folders in it, read as text
/// and put together: what is remembered of the workspace.
fn remembered(kept: &std::path::Path) -> String {
    let mut text = String::new();
    let mut folders = vec![kept.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                folders.push(path);
            } else {
                text += &fs::read_to_string(&path).unwrap_or_default();
            }
        }
    }
    text
}

/// The buttons at the right end of the row of tabs, and the menu of a
/// tab: Close, Close Others, Close All.
pub fn the_menu_of_a_tab() {
    // Where the app would keep the tabs for whoever runs this is not
    // touched.
    let kept = std::env::temp_dir().join(format!("norma-ui-tab-menu-{}", std::process::id()));
    fs::remove_dir_all(&kept).ok();
    let mut ui = Ui::new("tab-menu");
    let folder = kept.clone();
    ui.workspace(move |workspace, _, _| workspace.use_sessions(Some(folder)));
    let root = ui.project();
    let notes = root.join("notes.txt");
    let unicode = root.join("unicode.txt");
    ui.open_folders(&[&root]);
    ui.click_row("README.md");
    ui.click_row("notes.txt");
    ui.click_row("unicode.txt");
    // The text unicode.txt again in a second pane.
    ui.key(shortcut('\\'));
    assert_eq!(
        ui.panes(),
        [
            vec!["README.md", "notes.txt", "unicode.txt"],
            vec!["unicode.txt"]
        ]
    );
    ui.screenshot("row");

    // The last pane's row ends with the split button, a line, then the
    // assistant's, the terminal's and the sidebar's.
    let y = 28. + 15.;
    ui.click(row_button_x(EDITOR_RIGHT, RowButton::Split), y);
    assert_eq!(ui.panes().len(), 3);
    ui.key(shortcut('w'));
    assert_eq!(ui.panes().len(), 2);
    let sidebar = |ui: &mut Ui| ui.workspace(|workspace, _, _| workspace.sidebar_is_open());
    ui.click(row_button_x(EDITOR_RIGHT, RowButton::Sidebar), y);
    assert!(!sidebar(&mut ui));
    // The row ends at the window's edge while the sidebar is hidden.
    ui.click(row_button_x(WINDOW_WIDTH, RowButton::Sidebar), y);
    assert!(sidebar(&mut ui));

    // Changes in notes.txt that are not saved yet.
    let (left, _, tab_y) = ui.pane_tab(0, 1);
    ui.click(left + 16., tab_y);
    ui.type_text("x");
    assert!(ui.is_dirty(&notes));

    // A right click on a tab opens its menu; a click anywhere else only
    // closes it.
    let menu_open = |ui: &mut Ui| ui.editor(|editor, _, _| editor.tab_menu_is_open());
    let (left, _, tab_y) = ui.pane_tab(0, 0);
    let at = (left + 16., tab_y);
    ui.right_click(at.0, at.1);
    assert!(menu_open(&mut ui));
    ui.screenshot("menu");
    ui.click(EDITOR_RIGHT - 200., 400.);
    assert!(!menu_open(&mut ui));
    // Not also a click in the text of the second pane.
    assert_eq!(ui.active_pane(), 0);
    assert_eq!(ui.panes()[0].len(), 3);

    // Close Others leaves only that tab in its pane, saving what it
    // closes first; the other pane is as it was, and unicode.txt, still
    // shown there, stays open.
    ui.right_click(at.0, at.1);
    ui.click_context_item(at, 1, 0);
    assert!(!menu_open(&mut ui));
    ui.wait_until("the others to be closed", |ui| {
        ui.panes() == [vec!["README.md"], vec!["unicode.txt"]]
    });
    assert!(fs::read_to_string(&notes).unwrap().starts_with("xnote 1 "));
    // It is the one shown there.
    assert_eq!(ui.active_pane(), 0);
    assert_eq!(shown(&mut ui).as_deref(), Some("README.md"));
    // What is remembered of the workspace follows.
    ui.wait_until("the closed tabs to be forgotten", |_| {
        let text = remembered(&kept);
        text.contains("README.md") && !text.contains("notes.txt")
    });

    // Close All closes every tab of every pane, saving first.
    let (left, _, tab_y) = ui.pane_tab(1, 0);
    ui.click(left + 16., tab_y);
    ui.type_text("y");
    assert!(ui.is_dirty(&unicode));
    let (left, _, tab_y) = ui.pane_tab(1, 0);
    let at = (left + 16., tab_y);
    ui.right_click(at.0, at.1);
    ui.click_context_item(at, 2, 0);
    ui.wait_until("every tab to be closed", |ui| {
        ui.panes() == [Vec::<String>::new()]
    });
    assert!(fs::read_to_string(&unicode).unwrap().contains('y'));
    ui.wait_until("no tab to be remembered", |_| {
        !remembered(&kept).contains("README.md")
    });
    ui.screenshot("all-closed");

    // Close closes the one tab.
    ui.click_row("README.md");
    ui.click_row("notes.txt");
    let (left, _, tab_y) = ui.pane_tab(0, 0);
    let at = (left + 16., tab_y);
    ui.right_click(at.0, at.1);
    ui.click_context_item(at, 0, 0);
    assert_eq!(ui.tabs(), ["notes.txt"]);

    // Copy Path, under a line after the items that close, puts the whole
    // path of the tab's file on the clipboard and closes nothing.
    let (left, _, tab_y) = ui.pane_tab(0, 0);
    let at = (left + 16., tab_y);
    ui.right_click(at.0, at.1);
    ui.screenshot("menu-copy-path");
    ui.click_context_item(at, 3, 1);
    assert!(!menu_open(&mut ui));
    assert_eq!(
        ui.clipboard().as_deref(),
        Some(notes.to_string_lossy().as_ref())
    );
    assert_eq!(ui.tabs(), ["notes.txt"]);
    fs::remove_dir_all(&kept).ok();
}
