//! The tree of folders in the sidebar.

use orion::ui::layout;

use crate::harness::{PROJECT, Ui};

pub fn expand_and_collapse() {
    let mut ui = Ui::new("tree");
    let root = ui.project();

    // Opening a folder lists it and its top level, folders first.
    ui.open_folders(&[&root]);
    assert_eq!(ui.rows(), PROJECT);

    // Clicking a folder expands it; clicking again collapses it.
    ui.click_row("src");
    assert_eq!(
        ui.rows(),
        [
            "project",
            "src",
            "ui",
            "main.rs",
            "logo.png",
            "notes.txt",
            "README.md",
            "tabs.go",
            "unicode.txt"
        ]
    );
    ui.screenshot("expanded");
    ui.click_row("src");
    assert_eq!(ui.rows(), PROJECT);

    // So does the folder that was opened.
    ui.click_row("project");
    assert_eq!(ui.rows(), ["project"]);
    ui.click_row("project");
    assert_eq!(ui.rows(), PROJECT);
}

pub fn menu_swallows_clicks() {
    let mut ui = Ui::new("tree-menu");
    let root = ui.project();
    ui.open_folders(&[&root]);

    // Clicking a menu title drops the menu down; clicking away closes it
    // without the click reaching the tree underneath.
    ui.click(20., layout::MENU_BAR_CENTER_Y);
    assert_eq!(ui.open_menu(), Some(0));
    ui.screenshot("menu-over-tree");
    ui.click_row("src");
    assert_eq!(ui.open_menu(), None);
    assert_eq!(ui.rows(), PROJECT);
}

pub fn changes_on_disk() {
    let mut ui = Ui::new("disk");
    let root = ui.project();
    let readme = root.join("README.md");
    std::fs::write(root.join("src/ui/view.rs"), "").unwrap();
    ui.open_folders(&[&root]);
    ui.click_row("src");
    ui.click_row("ui");
    ui.click_row("README.md");
    let before = ui.rows();
    assert_eq!(before[1..5], ["src", "ui", "view.rs", "main.rs"]);

    // Another program adds a file and changes the one being shown. Once
    // that is heard of, the tree lists the file, with the folder under it
    // still open, and the text is what is on disk now.
    let added = root.join("src/added.rs");
    std::fs::write(&added, "").unwrap();
    std::fs::write(&readme, "changed elsewhere\n").unwrap();
    assert_eq!(ui.rows(), before);
    ui.disk_changed(&[added.clone(), readme.clone()]);
    assert_eq!(
        ui.rows()[1..6],
        ["src", "ui", "view.rs", "added.rs", "main.rs"]
    );
    assert_eq!(ui.lines(), ["changed elsewhere", ""]);
    assert_eq!(ui.selected_row().as_deref(), Some("README.md"));
    ui.screenshot("added");

    // A file that is removed goes from the tree.
    std::fs::remove_file(&added).unwrap();
    ui.disk_changed(&[added]);
    assert_eq!(ui.rows(), before);

    // What the editor saves itself is not news: the text stays as typed,
    // with its caret and its undo history.
    ui.click(crate::harness::TEXT_LEFT + 1., crate::harness::line_y(0));
    ui.type_text("mine");
    ui.wait_for_auto_save();
    assert_eq!(
        std::fs::read_to_string(&readme).unwrap(),
        "minechanged elsewhere\n"
    );
    ui.disk_changed(std::slice::from_ref(&readme));
    assert_eq!(ui.caret(), (0, 4));
    ui.key(crate::harness::shortcut('z'));
    assert_eq!(ui.lines()[0], "changed elsewhere");
    ui.wait_for_auto_save();

    // Changes that are not saved yet are never replaced by what something
    // else wrote; saving them is refused instead, until the user chooses.
    ui.type_text("typed");
    std::fs::write(&readme, "theirs\n").unwrap();
    ui.disk_changed(std::slice::from_ref(&readme));
    assert_eq!(ui.lines()[0], "typedchanged elsewhere");
    ui.wait_for_auto_save();
    assert_eq!(std::fs::read_to_string(&readme).unwrap(), "theirs\n");
    let problem = ui.editor(|editor, _, _| editor.file().unwrap().problem.clone());
    assert_eq!(problem, Some(orion::ui::editor::SaveProblem::ChangedOnDisk));
    ui.editor(|editor, _, cx| {
        let id = editor.file().unwrap().id();
        editor.discard(id, cx)
    });

    // When changes may have gone unheard, every open folder is read again.
    std::fs::write(root.join("src/ui/late.rs"), "").unwrap();
    let anything = orion::model::watch::DiskChange {
        paths: Vec::new(),
        anything: true,
    };
    ui.workspace(|workspace, _, cx| workspace.disk_changed(&anything, cx));
    assert_eq!(ui.rows()[1..5], ["src", "ui", "late.rs", "view.rs"]);

    // The real thing: with the folders watched, a new file shows up in
    // the tree by itself, and one that is opened follows the disk.
    ui.workspace(|workspace, _, cx| workspace.watch_disk(cx));
    ui.click_row("unicode.txt");
    let live = root.join("live.txt");
    std::fs::write(&live, "").unwrap();
    std::fs::write(root.join("unicode.txt"), "rewritten\n").unwrap();
    let mut heard = false;
    for _ in 0..200 {
        // The watcher reports in real time; the window's clock is the
        // test's to move.
        std::thread::sleep(std::time::Duration::from_millis(50));
        ui.cx.advance_clock(std::time::Duration::from_millis(200));
        ui.draw();
        heard = ui.rows().iter().any(|row| row == "live.txt") && ui.lines()[0] == "rewritten";
        if heard {
            break;
        }
    }
    assert!(heard, "the watcher said nothing: {:?}", ui.rows());
    ui.screenshot("live");
}
