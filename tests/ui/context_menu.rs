//! The right-click menu of the tree.

use crate::harness::SIDEBAR_LEFT;
use std::fs;

use norma::ui::{layout, tree_actions::TreeCommand, workspace::Picker};

use crate::harness::{PROJECT, Ui, menu_titles, shortcut};

pub fn file_operations() {
    let mut ui = Ui::new("context-menu");
    let root = ui.project();
    ui.open_folders(&[&root]);
    let reveal = TreeCommand::Reveal.label();

    // A file offers Rename, Delete, Copy Path and Reveal.
    ui.click_row("README.md");
    let at = ui.right_click_row("README.md");
    assert_eq!(
        ui.context_menu().unwrap(),
        ["Rename…", "Delete", "-", "Copy Path", reveal]
    );
    ui.screenshot("file");

    // Copy Path puts the full path on the clipboard and closes the menu.
    ui.clear_clipboard();
    ui.click_context_item(at, 2, 1);
    assert_eq!(ui.context_menu(), None);
    assert_eq!(
        ui.clipboard(),
        Some(root.join("README.md").to_string_lossy().into_owned())
    );

    // A click elsewhere closes the menu without reaching what is under it.
    ui.right_click_row("README.md");
    ui.click_row("src");
    assert_eq!(ui.context_menu(), None);
    assert_eq!(ui.rows(), PROJECT);

    // Rename shows a field holding the current name. Typing edits it, with
    // the arrow keys, Home and End moving the caret.
    let at = ui.right_click_row("README.md");
    ui.click_context_item(at, 0, 0);
    assert_eq!(ui.name_input(), Some(("README.md".into(), None)));
    ui.type_text("x");
    ui.key("home");
    ui.type_text("é");
    ui.key("right");
    ui.key("backspace");
    assert_eq!(ui.name_input(), Some(("éEADME.mdx".into(), None)));
    ui.screenshot("renaming");
    // Select All does not reach the file while a name is being typed.
    ui.key(shortcut('a'));
    ui.key("enter");
    assert_eq!(ui.name_input(), None);
    assert!(root.join("éEADME.mdx").is_file());
    assert!(!root.join("README.md").exists());
    assert!(ui.rows().contains(&"éEADME.mdx".to_string()));
    // The file that was open is still open, under its new name, and nothing
    // in it got selected.
    assert!(ui.file().unwrap().starts_with("éEADME.mdx: # Norma"));
    assert_eq!(ui.copy(), None);

    // A name that is taken is refused, and says so; Escape gives up.
    let at = ui.right_click_row("notes.txt");
    ui.click_context_item(at, 0, 0);
    for _ in 0.."notes.txt".len() {
        ui.key("backspace");
    }
    ui.key("enter");
    assert_eq!(
        ui.name_input(),
        Some(("".into(), Some("Type a name.".into())))
    );
    ui.type_text("logo.png");
    ui.key("enter");
    assert_eq!(
        ui.name_input(),
        Some(("logo.png".into(), Some("“logo.png” already exists.".into())))
    );
    ui.screenshot("name-taken");
    ui.key("escape");
    assert_eq!(ui.name_input(), None);
    assert!(root.join("notes.txt").is_file());
    assert_eq!(fs::read(root.join("logo.png")).unwrap()[1..4], *b"PNG");

    // A folder offers New File and New Folder too. The new file goes into
    // the folder, which opens, and is shown.
    let at = ui.right_click_row("src");
    assert_eq!(
        ui.context_menu().unwrap(),
        [
            "New File…",
            "New Folder…",
            "-",
            "Rename…",
            "Delete",
            "-",
            "Copy Path",
            reveal
        ]
    );
    ui.click_context_item(at, 0, 0);
    ui.type_text("lib.rs");
    ui.key("enter");
    assert!(root.join("src/lib.rs").is_file());
    let rows = ui.rows();
    let src = rows.iter().position(|row| row == "src").unwrap();
    assert_eq!(rows[src + 1..src + 4], ["ui", "lib.rs", "main.rs"]);
    assert_eq!(ui.file().as_deref(), Some("lib.rs: "));
    ui.screenshot("new-file");

    // Delete asks first: until the answer, nothing is deleted.
    let at = ui.right_click_row("logo.png");
    ui.click_context_item(at, 1, 0);
    assert!(root.join("logo.png").is_file());

    // Once confirmed, the file goes, and so does its row. Deleting the
    // folder that holds the open file closes that file.
    ui.sidebar(|sidebar, window, cx| sidebar.delete(root.join("logo.png"), window, cx));
    assert!(!root.join("logo.png").exists());
    assert!(!ui.rows().contains(&"logo.png".to_string()));
    assert_eq!(ui.file().as_deref(), Some("lib.rs: "));
    ui.sidebar(|sidebar, window, cx| sidebar.delete(root.join("src"), window, cx));
    assert!(!root.join("src").exists());
    assert!(!ui.rows().contains(&"src".to_string()));
    // The renamed file is still open in its tab, and is shown instead.
    assert_eq!(ui.tabs(), ["éEADME.mdx"]);
    assert!(ui.file().unwrap().starts_with("éEADME.mdx: # Norma"));
}

pub fn workspace_folders() {
    let mut ui = Ui::new("context-folders");
    let root = ui.project();
    let docs = ui.docs();
    ui.open_folders(&[&root]);
    let reveal = TreeCommand::Reveal.label();

    // A folder of the workspace has no Rename or Delete, but can be removed
    // from the workspace.
    let at = ui.right_click_row("project");
    assert_eq!(
        ui.context_menu().unwrap(),
        [
            "New File…",
            "New Folder…",
            "-",
            "Copy Path",
            reveal,
            "-",
            "Add Folder to Workspace…",
            "Remove Folder from Workspace"
        ]
    );
    ui.click_context_item(at, 1, 0);
    ui.type_text("assets");
    ui.key("enter");
    assert!(root.join("assets").is_dir());
    assert_eq!(ui.rows()[..2], ["project", "assets"]);

    // The empty part of the sidebar offers adding a folder, and removing
    // the one the selected row is in.
    ui.right_click(SIDEBAR_LEFT + 100., 550.);
    assert_eq!(
        ui.context_menu().unwrap(),
        ["Add Folder to Workspace…", "Remove Folder from Workspace"]
    );
    ui.screenshot("at-the-bottom");
    // Opened this low, the menu is moved up to fit in the window, so its
    // items are above where the mouse was.
    ui.click(SIDEBAR_LEFT + 120., 510.);
    assert_eq!(ui.pickers_shown(), [Picker::AddFolders]);

    // File > Save Workspace writes to the open workspace file without
    // asking.
    let (_, file_title_x, _) = menu_titles();
    let save_workspace = |ui: &mut Ui| {
        ui.click(file_title_x, layout::MENU_BAR_CENTER_Y);
        ui.click(file_title_x + 20., 206.);
    };
    let saved = ui.temp.join("team.norma-workspace");
    ui.workspace(|workspace, window, cx| workspace.save_workspace(saved.clone(), window, cx))
        .unwrap();
    ui.workspace(|workspace, window, cx| workspace.add_folders(vec![docs.clone()], window, cx));
    assert!(!fs::read_to_string(&saved).unwrap().contains("docs"));
    save_workspace(&mut ui);
    assert!(fs::read_to_string(&saved).unwrap().contains("docs"));
    assert_eq!(ui.pickers_shown().len(), 1);

    // Removing a folder from the workspace takes it out of the tree and
    // leaves it alone on disk.
    let at = ui.right_click_row("docs");
    ui.click_context_item(at, 5, 2);
    assert!(!ui.rows().contains(&"docs".to_string()));
    assert_eq!(ui.rows()[0], "project");
    assert!(docs.join("guide.md").is_file());
    save_workspace(&mut ui);
    assert!(!fs::read_to_string(&saved).unwrap().contains("docs"));
    ui.screenshot("folder-removed");

    // From the empty part, with one folder left, it is that one that goes;
    // with none there is nothing to remove.
    ui.sidebar(|sidebar, window, cx| {
        sidebar.run_tree_command(TreeCommand::RemoveFolder, None, window, cx)
    });
    assert!(ui.rows().is_empty());
    assert!(root.join("notes.txt").is_file());
    ui.right_click(SIDEBAR_LEFT + 100., 550.);
    assert_eq!(ui.context_menu().unwrap(), ["Add Folder to Workspace…"]);
}
