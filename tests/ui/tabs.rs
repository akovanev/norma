//! Several files open at once, each in a tab, and changes saved by
//! themselves.

use std::fs;

use orion::ui::editor::SaveProblem;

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
    assert!(left >= 260. && right <= 900., "{left} to {right}");
    // Scrolled out of view, a tab can be scrolled back to and clicked.
    ui.scroll(600., 28. + 15., 5000., 0.);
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
    assert!(on_disk(&readme).starts_with("# Orion"));
    ui.wait_for_auto_save();
    assert!(!ui.is_dirty(&readme));
    assert!(on_disk(&readme).starts_with("Auto # Orion"));

    // Undoing is a change too.
    ui.key(shortcut('z'));
    assert!(ui.is_dirty(&readme));
    ui.wait_for_auto_save();
    assert!(!ui.is_dirty(&readme));
    assert!(on_disk(&readme).starts_with("Auto# Orion"));
    ui.key(shortcut('z'));
    ui.wait_for_auto_save();
    assert!(on_disk(&readme).starts_with("# Orion"));

    // Text still being composed with a dead key is not saved half-way.
    ui.editor(|editor, window, cx| {
        use gpui::EntityInputHandler;
        editor.replace_and_mark_text_in_range(None, "´", Some(1..1), window, cx);
    });
    ui.wait_for_auto_save();
    assert!(on_disk(&readme).starts_with("# Orion"));
    ui.editor(|editor, window, cx| {
        use gpui::EntityInputHandler;
        editor.replace_text_in_range(None, "é", window, cx);
    });
    ui.wait_for_auto_save();
    assert!(on_disk(&readme).starts_with("é# Orion"));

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

    // A save that was about to happen does not bring back a deleted file.
    ui.click(TEXT_LEFT + 1., line_y(0));
    ui.type_text("y");
    assert!(ui.is_dirty(&readme));
    ui.workspace(|workspace, window, cx| workspace.delete(readme.clone(), window, cx));
    ui.wait_for_auto_save();
    assert!(!readme.exists());
    assert_eq!(ui.tabs(), ["notes.txt"]);

    // Nor does it write a renamed file under its old name.
    let moved = root.join("moved.txt");
    ui.click(TEXT_LEFT + 16. + 1., line_y(0));
    ui.type_text("z");
    fs::rename(&notes, &moved).unwrap();
    ui.editor(|editor, _, cx| editor.renamed(&notes, &moved, cx));
    ui.wait_for_auto_save();
    assert!(!notes.exists());
    assert!(on_disk(&moved).starts_with("znote 1 "));
    assert!(!ui.is_dirty(&moved));
}
