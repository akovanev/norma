//! What differs from what git has: the marks beside the lines of a file,
//! and the tab that shows what changed in one.

use crate::harness::{EDITOR_RIGHT, SIDEBAR_LEFT};
use std::{fs, path::Path};

use orion::{
    app::actions::{FoldAll, SplitEditor, ToggleWordWrap, UnfoldAll},
    model::{git::Change, settings::ThemeChoice},
};

use crate::harness::{EDITOR_LEFT, SHOW_GIT, TEXT_LEFT, Ui, has_git, line_y, shortcut};

/// Twenty-four lines, the last one empty.
const CODE: &str = "\
use std::fmt;

struct Shape {
    width: f64,
    height: f64,
}

impl Shape {
    fn area(&self) -> f64 {
        let w = self.width; // the widest line of them all, which is folded away with the rest of this

        w * self.height
    }

    fn name(&self) -> &str {
        \"shape\"
    }
}

fn main() {
    let shape = Shape { width: 2.0, height: 3.0 };
    println!(\"{}\", shape.area());
}
";

/// Where the gutter of a file of ten to ninety-nine lines ends and its
/// text starts.
const CODE_LEFT: f32 = EDITOR_LEFT + 44.;
/// The middle of the strip of marks that fold, at the end of the gutter.
const MARK: f32 = CODE_LEFT - 8.;

/// Vertical centre of the row at `index` of the list of changes.
fn row_y(index: usize) -> f32 {
    28. + 30. + 22. * index as f32 + 11.
}

/// A repository in the scenario's project folder, with everything in it
/// committed.
fn repository(ui: &Ui) -> std::path::PathBuf {
    let root = ui.project();
    fs::write(root.join("src/shape.rs"), CODE).unwrap();
    ui.git(&root, &["init"]);
    ui.git(&root, &["add", "."]);
    ui.git(&root, &["commit", "-m", "first"]);
    root
}

fn open(ui: &mut Ui, path: &Path) {
    let path = path.to_path_buf();
    ui.workspace(|workspace, _, cx| workspace.open_file(path, cx));
    ui.wait_until("the file to be read", |ui| {
        ui.file().is_some_and(|file| !file.ends_with(": loading"))
    });
}

pub fn gutter_marks() {
    if !has_git() {
        println!("     (no git here: skipped)");
        return;
    }
    let mut ui = Ui::new("marks");
    let root = repository(&ui);
    let shape = root.join("src/shape.rs");
    ui.open_folders(&[&root]);
    open(&mut ui, &shape);
    let unmarked = ".".repeat(24);
    assert_eq!(ui.row_changes(0), unmarked);

    // What is typed is marked as it is typed, not when it is saved: a
    // line that is changed,
    ui.click(CODE_LEFT + 1., line_y(3));
    ui.key("end");
    ui.type_text(" //");
    assert_eq!(ui.row_changes(0), format!("...|{}", ".".repeat(20)));
    assert!(ui.is_dirty(&shape));
    // a line that is new,
    ui.click(CODE_LEFT + 300., line_y(0));
    ui.key("enter");
    ui.type_text("use std::io;");
    assert_eq!(ui.row_changes(0), format!(".|..|{}", ".".repeat(20)));
    // and where a line is gone.
    ui.click(CODE_LEFT + 1., line_y(7));
    ui.shift_click(CODE_LEFT + 1., line_y(8));
    ui.key("backspace");
    assert_eq!(ui.lines()[7], "impl Shape {");
    assert_eq!(ui.row_changes(0), format!(".|..|..-{}", ".".repeat(16)));
    // Taking a change back takes its mark away.
    ui.key(shortcut('z'));
    assert_eq!(ui.row_changes(0), format!(".|..|{}", ".".repeat(20)));
    ui.key(shortcut('Z'));
    ui.click(CODE_LEFT + 1., line_y(11));
    ui.key("end");
    ui.type_text(" //");
    let marked = format!(".|..|..-...|{}", ".".repeat(12));
    assert_eq!(ui.row_changes(0), marked);
    ui.screenshot("typed");

    // A line with others folded away under it is marked for them.
    ui.click(MARK, line_y(8));
    assert_eq!(ui.row_count(), 21);
    assert_eq!(ui.row_changes(0), format!(".|..|..-|{}", ".".repeat(12)));
    ui.screenshot("folded");
    ui.click(MARK, line_y(8));
    assert_eq!(ui.row_changes(0), marked);
    // With everything folded: the struct for its field, the impl for the
    // line gone from above it and for what is in a function of it.
    ui.action(FoldAll);
    assert_eq!(ui.row_count(), 11);
    assert_eq!(ui.row_changes(0), ".|.|.+.....");
    ui.screenshot("all-folded");
    ui.action(UnfoldAll);
    assert_eq!(ui.row_changes(0), marked);

    // A line that takes several rows is marked on all of them.
    ui.action(ToggleWordWrap);
    ui.click(CODE_LEFT + 1., line_y(9));
    ui.key("end");
    ui.type_text(" //");
    assert_eq!(ui.row_count(), 25);
    let wrapped = format!(".|..|..-.||.|{}", ".".repeat(12));
    assert_eq!(ui.row_changes(0), wrapped);
    ui.screenshot("wrapped");
    // Folded, the rows under the heading go, marks and all.
    ui.click(MARK, line_y(8));
    assert_eq!(ui.row_changes(0), format!(".|..|..-|{}", ".".repeat(12)));
    ui.click(MARK, line_y(8));
    assert_eq!(ui.row_changes(0), wrapped);
    ui.action(ToggleWordWrap);

    // Two panes showing the file show the same marks, each for its own
    // rows: folding in one leaves the other as it was.
    let marked = format!(".|..|..-.|.|{}", ".".repeat(12));
    assert_eq!(ui.row_changes(0), marked);
    ui.action(SplitEditor);
    assert_eq!(ui.panes().len(), 2);
    assert_eq!(ui.row_changes(1), marked);
    ui.action(FoldAll);
    assert_eq!(ui.row_changes(1), ".|.|.+.....");
    assert_eq!(ui.row_changes(0), marked);
    ui.screenshot("two-panes");
    ui.workspace(|workspace, _, cx| workspace.set_theme(ThemeChoice::Light, cx));
    ui.screenshot("two-panes-light");
    ui.workspace(|workspace, _, cx| workspace.set_theme(ThemeChoice::Dark, cx));
    ui.action(UnfoldAll);
    ui.key(shortcut('w'));
    assert_eq!(ui.panes().len(), 1);

    // The marks are against what is staged: staging the file as it is
    // takes them away, and what is typed after that is marked again.
    ui.wait_for_auto_save();
    assert!(!ui.is_dirty(&shape));
    ui.git(&root, &["add", "src/shape.rs"]);
    ui.disk_changed(&[root.join(".git/index")]);
    ui.wait_until("the marks to go", |ui| ui.row_changes(0) == unmarked);
    ui.click(CODE_LEFT + 1., line_y(0));
    ui.type_text("// ");
    assert_eq!(ui.row_changes(0), format!("|{}", ".".repeat(23)));
    // A commit changes nothing of that; taking the staged text back does.
    ui.wait_for_auto_save();
    ui.git(&root, &["commit", "-m", "second"]);
    ui.disk_changed(&[root.join(".git/index")]);
    ui.wait_until("git to be asked", |ui| {
        !ui.sidebar(|sidebar, _, _| sidebar.git_is_reading())
    });
    assert_eq!(ui.row_changes(0), format!("|{}", ".".repeat(23)));
    // Discarding puts the file back as git has it: nothing is marked.
    let changes = vec![(shape.clone(), Change::Modified)];
    ui.sidebar(|sidebar, window, cx| sidebar.discard(root.clone(), changes, window, cx));
    ui.wait_until("the file to be as git has it", |ui| {
        ui.lines()
            .first()
            .is_some_and(|line| line == "use std::fmt;")
            && ui.row_changes(0) == unmarked
    });

    // A file git has not been told of has nothing to differ from, and
    // neither has one in no repository.
    let new = root.join("src/new.rs");
    fs::write(&new, "fn new() {}\n").unwrap();
    open(&mut ui, &new);
    ui.click(TEXT_LEFT + 1., line_y(0));
    ui.type_text("// ");
    assert_eq!(ui.row_changes(0), "..");
    let plain = ui.temp.join("plain.txt");
    fs::write(&plain, "one\ntwo\n").unwrap();
    open(&mut ui, &plain);
    ui.click(TEXT_LEFT + 1., line_y(0));
    ui.type_text("// ");
    assert_eq!(ui.row_changes(0), "...");
    // Told of it, git has it: what is typed after that is marked.
    ui.wait_for_auto_save();
    ui.git(&root, &["add", "src/new.rs"]);
    ui.disk_changed(&[root.join(".git/index")]);
    ui.wait_until("git to be asked", |ui| {
        !ui.sidebar(|sidebar, _, _| sidebar.git_is_reading())
    });
    ui.click_tab(1);
    assert_eq!(ui.row_changes(0), "..");
    ui.click(TEXT_LEFT + 1., line_y(1));
    ui.type_text("more");
    assert_eq!(ui.row_changes(0), ".|");

    // A very long file is compared once the typing has stopped for a
    // moment, not at every key.
    let long = root.join("long.txt");
    let text: String = (0..60_000).map(|line| format!("line {line}\n")).collect();
    fs::write(&long, text).unwrap();
    ui.git(&root, &["add", "long.txt"]);
    open(&mut ui, &long);
    ui.wait_until("git to be asked about it", |ui| {
        ui.editor(|editor, _, _| editor.changes_are_marked())
    });
    ui.click(EDITOR_LEFT + 68. + 1., line_y(1));
    ui.type_text("x");
    ui.draw();
    assert!(!ui.editor(|editor, _, _| editor.changes_are_marked()));
    ui.cx.advance_clock(std::time::Duration::from_millis(400));
    let marks = ui.row_changes(0);
    assert_eq!(marks.len(), 60_001);
    assert_eq!(&marks[..3], ".|.");
    assert!(!marks[3..].contains('|'));
}

/// A file that a merge left to settle is compared with the last commit,
/// and has no marks beside its lines: nothing of it is staged.
pub fn conflicts() {
    if !has_git() {
        println!("     (no git here: skipped)");
        return;
    }
    let mut ui = Ui::new("conflict");
    let root = repository(&ui);
    let main = root.join("src/main.rs");
    ui.git(&root, &["checkout", "-b", "other"]);
    fs::write(&main, "fn main() { other }\n").unwrap();
    ui.git(&root, &["commit", "-am", "other"]);
    ui.git(&root, &["checkout", "main"]);
    fs::write(&main, "fn main() { main }\n").unwrap();
    ui.git(&root, &["commit", "-am", "main"]);
    // This one fails, which is the point.
    let merged = std::process::Command::new("git")
        .current_dir(&root)
        .args([
            "-c",
            "user.name=Orion",
            "-c",
            "user.email=orion@example.com",
        ])
        .args(["merge", "other"])
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(!merged.status.success());

    ui.open_folders(&[&root]);
    ui.click(SHOW_GIT.0, SHOW_GIT.1);
    ui.wait_until("the conflict to be listed", |ui| {
        ui.git_rows().contains(&"C src/main.rs".to_string())
    });
    assert_eq!(
        ui.git_rows(),
        ["project on main", "changes: 1", "C src/main.rs"]
    );
    ui.click(SIDEBAR_LEFT + 60., row_y(4));
    ui.wait_until("the changes to be shown", |ui| {
        ui.diff_rows().is_some_and(|rows| rows.len() > 1)
    });
    assert_eq!(
        ui.diff_rows().unwrap(),
        [
            "+<<<<<<< HEAD",
            " fn main() { main }",
            "+=======",
            "+fn main() { other }",
            "+>>>>>>> other",
            " ",
        ]
    );
    ui.screenshot("shown");
    open(&mut ui, &main);
    assert_eq!(ui.row_changes(0), "......");
}

pub fn comparing() {
    if !has_git() {
        println!("     (no git here: skipped)");
        return;
    }
    let mut ui = Ui::new("diff");
    let root = repository(&ui);
    let readme = root.join("README.md");
    let new = root.join("src/ui/new.rs");
    // One file changed, one changed and staged, one renamed, one new, one
    // removed, and one that is not text.
    fs::write(&readme, "# Orion\n\nchanged\n").unwrap();
    let notes = fs::read_to_string(root.join("notes.txt")).unwrap();
    let notes = notes.replacen("note 150 ", "NOTE 150 ", 1);
    fs::write(root.join("notes.txt"), notes).unwrap();
    ui.git(&root, &["add", "notes.txt"]);
    ui.git(&root, &["mv", "unicode.txt", "renamed.txt"]);
    fs::write(&new, "// new\nfn new() {}\n").unwrap();
    fs::remove_file(root.join("tabs.go")).unwrap();
    fs::write(root.join("logo.png"), b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR more").unwrap();

    ui.open_folders(&[&root]);
    ui.click(SHOW_GIT.0, SHOW_GIT.1);
    ui.wait_until("the changes to be listed", |ui| ui.git_rows().len() == 9);
    assert_eq!(
        ui.git_rows(),
        [
            "project on main",
            "staged: 2",
            "M notes.txt",
            "R renamed.txt",
            "changes: 4",
            "M README.md",
            "M logo.png",
            "U src/ui/new.rs",
            "D tabs.go",
        ]
    );
    // Where the rows are, under the message and the buttons.
    let (staged_notes, renamed, changed_readme, logo, new_row, gone) = (4, 5, 7, 8, 9, 10);
    let shown = |ui: &mut Ui| {
        ui.wait_until("the changes to be shown", |ui| {
            ui.diff_rows()
                .is_some_and(|rows| rows != ["!loading".to_string()])
        });
        ui.diff_rows().unwrap()
    };

    // A click on a changed file shows what changed in it, in a tab that
    // says so: the file against what is staged.
    ui.click(SIDEBAR_LEFT + 60., row_y(changed_readme));
    assert_eq!(
        shown(&mut ui),
        [
            " # Orion",
            " ",
            "-\tindented with a tab",
            "-last line",
            "+changed",
            "+",
        ]
    );
    assert_eq!(ui.tab_titles(), ["README.md ↔ Changes"]);
    assert_eq!(ui.file(), None);
    ui.screenshot("modified");
    // Nothing typed there goes anywhere, and there is nothing to save.
    ui.click(EDITOR_LEFT + 200., line_y(3));
    ui.type_text("typed");
    ui.key("backspace");
    ui.key(shortcut('s'));
    ui.wait_for_auto_save();
    assert_eq!(shown(&mut ui).len(), 6);
    assert_eq!(fs::read_to_string(&readme).unwrap(), "# Orion\n\nchanged\n");
    assert!(ui.editor(|editor, _, _| editor.unsaved_paths().is_empty()));
    // Finding, selecting and copying are for files.
    ui.clear_clipboard();
    ui.key(shortcut('f'));
    assert_eq!(ui.found(), None);
    ui.key(shortcut('a'));
    ui.key(shortcut('c'));
    assert_eq!(ui.clipboard(), None);
    assert_eq!(ui.tab_titles(), ["README.md ↔ Changes"]);
    // The same row again is the same tab.
    ui.click(SIDEBAR_LEFT + 60., row_y(changed_readme));
    assert_eq!(ui.tab_titles(), ["README.md ↔ Changes"]);

    // The button at the end of the strip above the rows shows the file
    // itself, beside the tab of its changes.
    let open_file = (EDITOR_RIGHT - 8. - 38., 28. + 30. + 13.);
    ui.click(open_file.0, open_file.1);
    ui.wait_until("README.md to be shown", |ui| {
        ui.file()
            .is_some_and(|file| file == "README.md: # Orion||changed|")
    });
    assert_eq!(ui.tab_titles(), ["README.md ↔ Changes", "README.md"]);
    // What is typed in the file and not saved yet is part of what changed.
    ui.click(TEXT_LEFT + 1., line_y(0));
    ui.type_text("x");
    assert!(ui.is_dirty(&readme));
    ui.click(SIDEBAR_LEFT + 60., row_y(changed_readme));
    assert_eq!(ui.tab_titles(), ["README.md ↔ Changes", "README.md"]);
    ui.wait_until("the unsaved change to be shown", |ui| {
        ui.diff_rows()
            .is_some_and(|rows| rows.contains(&"+x# Orion".to_string()))
    });
    // The file is saved as ever, by itself, with the other tab in front.
    ui.wait_for_auto_save();
    assert!(!ui.is_dirty(&readme));
    assert_eq!(
        fs::read_to_string(&readme).unwrap(),
        "x# Orion\n\nchanged\n"
    );

    // A row under Staged Changes shows what is staged against the last
    // commit, starting where the first change is.
    ui.click(SIDEBAR_LEFT + 60., row_y(staged_notes));
    let rows = shown(&mut ui);
    assert_eq!(
        ui.tab_titles(),
        ["README.md ↔ Changes", "notes.txt ↔ Staged", "README.md"]
    );
    assert_eq!(rows.len(), 302);
    let changed: Vec<&String> = rows.iter().filter(|row| !row.starts_with(' ')).collect();
    assert_eq!(changed.len(), 2);
    assert!(changed[0].starts_with("-note 150 "));
    assert!(changed[1].starts_with("+NOTE 150 "));
    ui.screenshot("staged");
    ui.workspace(|workspace, _, cx| workspace.set_theme(ThemeChoice::Light, cx));
    ui.screenshot("staged-light");
    ui.workspace(|workspace, _, cx| workspace.set_theme(ThemeChoice::Dark, cx));
    // What is staged of a renamed file is compared with the file it was.
    ui.click(SIDEBAR_LEFT + 60., row_y(renamed));
    assert_eq!(shown(&mut ui), [" héllo wörld", " second ✓ line", " "]);

    // A new file is all put in, a deleted one all taken out, and one that
    // is not text says so.
    ui.click(SIDEBAR_LEFT + 60., row_y(new_row));
    assert_eq!(shown(&mut ui), ["+// new", "+fn new() {}"]);
    ui.screenshot("new");
    ui.click(SIDEBAR_LEFT + 60., row_y(gone));
    let rows = shown(&mut ui);
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|row| row.starts_with('-')));
    assert_eq!(ui.tab_titles().len(), 6);
    ui.screenshot("deleted");
    // A file that is gone can't be shown: there is no button for it.
    ui.click(open_file.0, open_file.1);
    assert_eq!(ui.tab_titles().len(), 6);
    assert_eq!(ui.file(), None);
    ui.click(SIDEBAR_LEFT + 60., row_y(logo));
    assert_eq!(
        shown(&mut ui),
        ["!This file is binary, so its changes can't be shown."]
    );
    ui.screenshot("binary");

    // A tab of changes closes like any other, with the shortcut or its ×,
    // and can be shown in two panes.
    ui.key(shortcut('w'));
    assert_eq!(ui.tab_titles().len(), 6);
    ui.close_tab(4);
    assert_eq!(ui.tab_titles().len(), 5);
    ui.click(SIDEBAR_LEFT + 60., row_y(changed_readme));
    ui.action(SplitEditor);
    assert_eq!(ui.editor(|editor, _, _| editor.pane_count()), 2);
    assert_eq!(ui.tab_titles(), ["README.md ↔ Changes"]);
    assert!(ui.diff_rows().is_some());
    ui.screenshot("two-panes");
    ui.key(shortcut('w'));
    assert_eq!(ui.editor(|editor, _, _| editor.pane_count()), 1);
    assert_eq!(ui.tab_titles().len(), 5);

    // When git says something else, what is shown follows: staged as it
    // is, the file no longer differs from what is staged.
    ui.git(&root, &["add", "README.md"]);
    ui.disk_changed(&[root.join(".git/index")]);
    ui.wait_until("the comparison to follow", |ui| {
        ui.diff_rows().is_some_and(|rows| {
            rows == ["x# Orion", "", "changed", ""].map(|row| format!(" {row}"))
        })
    });
    ui.screenshot("no-changes");
    // The changes of a new file that is thrown away go with it.
    assert!(ui.tab_titles().contains(&"new.rs ↔ Changes".to_string()));
    let changes = vec![(new.clone(), Change::Untracked)];
    ui.sidebar(|sidebar, window, cx| sidebar.discard(root.clone(), changes, window, cx));
    ui.wait_until("the tab of the new file to go", |ui| {
        !ui.tab_titles().contains(&"new.rs ↔ Changes".to_string())
    });

    // A comparison follows its file when that is renamed, and "Open File"
    // would open it where it is now.
    let (readme, guide) = (root.join("README.md"), root.join("GUIDE.md"));
    assert!(ui.tab_titles().contains(&"README.md ↔ Changes".to_string()));
    fs::rename(&readme, &guide).unwrap();
    ui.editor(|editor, _, cx| editor.renamed(&readme, &guide, cx));
    ui.draw();
    assert!(ui.tab_titles().contains(&"GUIDE.md ↔ Changes".to_string()));
    assert!(!ui.tab_titles().contains(&"README.md ↔ Changes".to_string()));
    // With the file deleted, the comparison with it goes; the ones of
    // what is staged stay.
    let staged = |ui: &mut Ui| {
        let titles = ui.tab_titles();
        titles
            .iter()
            .filter(|title| title.ends_with("↔ Staged"))
            .count()
    };
    let before = staged(&mut ui);
    assert!(before > 0);
    fs::remove_file(&guide).unwrap();
    ui.editor(|editor, _, cx| editor.deleted(&guide, cx));
    ui.draw();
    assert!(
        !ui.tab_titles()
            .iter()
            .any(|title| title.contains("GUIDE.md"))
    );
    assert_eq!(staged(&mut ui), before);

    // Quitting has nothing to ask about: nothing here is unsaved.
    assert!(ui.workspace(|workspace, window, cx| workspace.may_close(window, cx)));
    // Other folders: the tabs of changes go with the files.
    let plain = ui.temp.join("plain");
    fs::create_dir_all(&plain).unwrap();
    ui.open_folders(&[&plain]);
    ui.draw();
    assert_eq!(ui.tab_titles(), [] as [&str; 0]);
}
