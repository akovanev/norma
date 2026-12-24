//! The tree of folders in the sidebar.

use crate::harness::{SIDEBAR_LEFT, SIDEBAR_RIGHT};
use norma::{
    model::{file_icon::FileIcon, settings::ThemeChoice},
    ui::{layout, tree_actions::NameFor},
};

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
    assert_eq!(problem, Some(norma::ui::editor::SaveProblem::ChangedOnDisk));
    ui.editor(|editor, _, cx| {
        let id = editor.file().unwrap().id();
        editor.discard(id, cx)
    });

    // When changes may have gone unheard, every open folder is read again.
    std::fs::write(root.join("src/ui/late.rs"), "").unwrap();
    let anything = norma::model::watch::DiskChange {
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

/// The icon of the tree row called `name`.
fn icon_of(ui: &mut Ui, name: &str) -> FileIcon {
    ui.sidebar(|sidebar, _, _| {
        let row = sidebar.tree().rows().iter().find(|row| &*row.name == name);
        row.unwrap_or_else(|| panic!("no row called {name}")).icon
    })
}

pub fn icons() {
    let mut ui = Ui::new("icons");
    let code = ui.code();
    // One of each kind that the folder of code has none of.
    let kinds = ui.temp.join("kinds");
    std::fs::create_dir_all(kinds.join("assets")).unwrap();
    for name in [
        ".gitignore",
        "Cargo.lock",
        "Cargo.toml",
        "build.sh",
        "main.go",
        "notes.txt",
        "photo.JPG",
        "site.css",
        "unknown.bin",
    ] {
        std::fs::write(kinds.join(name), "").unwrap();
    }
    ui.open_folders(&[&kinds, &code]);

    // Each row knows its icon from its name; a folder's is a folder.
    for (name, icon) in [
        ("kinds", FileIcon::Folder),
        ("assets", FileIcon::Folder),
        (".gitignore", FileIcon::Git),
        ("Cargo.lock", FileIcon::Lock),
        ("Cargo.toml", FileIcon::Config),
        ("build.sh", FileIcon::Shell),
        ("main.go", FileIcon::Go),
        ("notes.txt", FileIcon::Text),
        ("photo.JPG", FileIcon::Image),
        ("site.css", FileIcon::Css),
        ("unknown.bin", FileIcon::File),
        ("app.py", FileIcon::Python),
        ("app.js", FileIcon::JavaScript),
        ("shapes.ts", FileIcon::TypeScript),
        ("package.json", FileIcon::Json),
        ("index.html", FileIcon::Html),
    ] {
        assert_eq!(icon_of(&mut ui, name), icon, "{name}");
    }

    // A row is still clicked anywhere along it, the icon included.
    let y = ui.row_y("notes.txt");
    ui.click(SIDEBAR_LEFT + 8. + 12. + 4. + 12. + 4. + 7., y);
    assert_eq!(ui.selected_row().as_deref(), Some("notes.txt"));
    assert_eq!(ui.tabs(), ["notes.txt"]);
    ui.screenshot("dark");

    ui.workspace(|workspace, _, cx| workspace.set_theme(ThemeChoice::Light, cx));
    ui.click_row("assets");
    ui.screenshot("light");
    ui.workspace(|workspace, _, cx| workspace.set_theme(ThemeChoice::Dark, cx));
}

/// Clicks the button at `index` of the row above the tree: New File, then
/// New Folder.
fn click_tree_button(ui: &mut Ui, index: usize) {
    let (x, y) = layout::tree_button_center(index, SIDEBAR_RIGHT, true);
    ui.click(x, y);
}

/// What the name field is for and the folder it is for, if it is open.
fn naming(ui: &mut Ui) -> Option<(NameFor, std::path::PathBuf)> {
    ui.sidebar(|sidebar, _, _| {
        let input = sidebar.name_input()?;
        Some((input.purpose.clone(), input.dir.clone()))
    })
}

pub fn new_buttons() {
    let mut ui = Ui::new("tree-buttons");
    let root = ui.project();

    // With no folder open there are no buttons where they would be.
    click_tree_button(&mut ui, 0);
    click_tree_button(&mut ui, 1);
    assert_eq!(naming(&mut ui), None);

    // With nothing selected, a new file goes in the first folder. It is
    // made, listed, selected and shown, as from the context menu.
    ui.open_folders(&[&root]);
    assert_eq!(ui.selected_row(), None);
    click_tree_button(&mut ui, 0);
    assert_eq!(naming(&mut ui), Some((NameFor::NewFile, root.clone())));
    ui.screenshot("naming");
    ui.type_text("top.txt");
    ui.key("enter");
    assert_eq!(ui.name_input(), None);
    assert!(root.join("top.txt").is_file());
    assert!(ui.rows().contains(&"top.txt".to_string()));
    assert_eq!(ui.selected_row().as_deref(), Some("top.txt"));
    assert_eq!(ui.file().as_deref(), Some("top.txt: "));

    // With a folder selected, a new folder goes inside it. Here the
    // folder was closed by the click that selected it; it opens again.
    ui.click_row("src");
    ui.click_row("src");
    assert_eq!(ui.rows().len(), PROJECT.len() + 1);
    click_tree_button(&mut ui, 1);
    assert_eq!(
        naming(&mut ui),
        Some((NameFor::NewFolder, root.join("src")))
    );
    ui.type_text("models");
    ui.key("enter");
    assert!(root.join("src/models").is_dir());
    let rows = ui.rows();
    let src = rows.iter().position(|row| row == "src").unwrap();
    assert_eq!(rows[src + 1..src + 4], ["models", "ui", "main.rs"]);
    assert_eq!(ui.selected_row().as_deref(), Some("models"));

    // With a file selected, it is the folder the file is in. A name that
    // is taken is refused, and a click on the other button starts over.
    ui.click_row("main.rs");
    click_tree_button(&mut ui, 0);
    assert_eq!(naming(&mut ui), Some((NameFor::NewFile, root.join("src"))));
    ui.type_text("main.rs");
    ui.key("enter");
    assert_eq!(
        ui.name_input(),
        Some(("main.rs".into(), Some("“main.rs” already exists.".into())))
    );
    ui.screenshot("name-taken");
    click_tree_button(&mut ui, 1);
    assert_eq!(
        naming(&mut ui),
        Some((NameFor::NewFolder, root.join("src")))
    );
    ui.key("escape");
    assert_eq!(naming(&mut ui), None);

    // What is selected is no longer listed once something else removes
    // the folder it is in: the nearest folder that is listed is used.
    ui.click_row("main.rs");
    std::fs::remove_dir_all(root.join("src")).unwrap();
    ui.disk_changed(&[root.join("src")]);
    assert!(!ui.rows().contains(&"src".to_string()));
    click_tree_button(&mut ui, 0);
    assert_eq!(naming(&mut ui), Some((NameFor::NewFile, root.clone())));
    ui.key("escape");

    // The buttons stay at the right end of a sidebar dragged narrower.
    ui.drag((SIDEBAR_LEFT + 2., 300.), (SIDEBAR_LEFT + 82., 300.));
    let width = ui.workspace(|workspace, _, _| workspace.sidebar_width());
    assert!(width < layout::SIDEBAR_WIDTH);
    click_tree_button(&mut ui, 1);
    assert!(matches!(naming(&mut ui), Some((NameFor::NewFolder, _))));
    ui.screenshot("narrow");
    ui.key("escape");
}
