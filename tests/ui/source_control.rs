//! What git says of the open folders: colours in the tree, and the list of
//! changes.

use crate::harness::{SIDEBAR_LEFT, WINDOW_WIDTH};
use std::{fs, path::Path};

use norma::{
    model::git::{Change, PathState},
    ui::{sidebar::SidebarView, tree_actions::TreeCommand},
};

use crate::harness::{SHOW_EXPLORER, SHOW_GIT, TEXT_LEFT, Ui, has_git, line_y, shortcut};

/// Vertical centre of the row at `index` of the list of changes: the name
/// of the repository is 0, the message 1, the buttons 2.
fn row_y(index: usize) -> f32 {
    28. + 30. + 22. * index as f32 + 11.
}

/// Where to click the button that commits, and the one that pushes.
const COMMIT: (f32, f32) = (SIDEBAR_LEFT + 80., 28. + 30. + 22. * 2. + 11.);
const PUSH: (f32, f32) = (SIDEBAR_LEFT + 215., 28. + 30. + 22. * 2. + 11.);
/// The button that pulls, between those two.
const PULL: (f32, f32) = (SIDEBAR_LEFT + 140., 28. + 30. + 22. * 2. + 11.);
/// The button at the right end of a heading of the list: Stage All, or
/// Unstage All.
fn heading_button(index: usize) -> (f32, f32) {
    (SIDEBAR_LEFT + 235., row_y(index))
}

/// The messages of the commits on `branch` of the repository at `folder`,
/// newest first.
fn log(folder: &Path, branch: &str) -> Vec<String> {
    let output = std::process::Command::new("git")
        .current_dir(folder)
        .args(["log", "--format=%s", branch])
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::to_string)
        .collect()
}

pub fn changes() {
    if !has_git() {
        println!("     (no git here: skipped)");
        return;
    }
    let mut ui = Ui::new("git");
    let root = ui.project();
    fs::write(root.join(".gitignore"), "build/\n*.log\n").unwrap();
    ui.git(&root, &["init"]);
    ui.git(&root, &["add", "."]);
    ui.git(&root, &["commit", "-m", "first"]);

    // After the commit: one file changed, one changed and staged, one
    // new, one removed, and some that git is told to ignore.
    fs::write(root.join("README.md"), "# Norma\n\nchanged\n").unwrap();
    fs::write(root.join("src/main.rs"), "fn main() {}\n").unwrap();
    ui.git(&root, &["add", "src/main.rs"]);
    fs::write(root.join("src/ui/new.rs"), "// new\n").unwrap();
    fs::remove_file(root.join("tabs.go")).unwrap();
    fs::create_dir_all(root.join("build")).unwrap();
    fs::write(root.join("build/out.bin"), "0").unwrap();
    fs::write(root.join("debug.log"), "log").unwrap();

    ui.open_folders(&[&root]);
    ui.click_row("src");
    ui.click_row("ui");
    let changed = |change| Some(PathState::Changed(change));
    assert_eq!(
        ui.git_state(&root.join("README.md"), false),
        changed(Change::Modified)
    );
    assert_eq!(
        ui.git_state(&root.join("src/main.rs"), false),
        changed(Change::Modified)
    );
    assert_eq!(
        ui.git_state(&root.join("src/ui/new.rs"), false),
        changed(Change::Untracked)
    );
    assert_eq!(ui.git_state(&root.join("logo.png"), false), None);
    assert_eq!(
        ui.git_state(&root.join("debug.log"), false),
        Some(PathState::Ignored)
    );
    assert_eq!(
        ui.git_state(&root.join("build"), true),
        Some(PathState::Ignored)
    );
    // A folder shows that something in it is changed.
    assert_eq!(
        ui.git_state(&root.join("src"), true),
        changed(Change::Modified)
    );
    assert_eq!(
        ui.git_state(&root.join("src/ui"), true),
        changed(Change::Untracked)
    );
    assert_eq!(ui.git_state(&root, true), changed(Change::Modified));
    ui.screenshot("tree");

    // The other button of the sidebar lists what is staged and what is
    // changed.
    ui.click(SHOW_GIT.0, SHOW_GIT.1);
    assert_eq!(ui.sidebar(|sidebar, _, _| sidebar.view()), SidebarView::Git);
    assert_eq!(
        ui.git_rows(),
        [
            "project on main",
            "staged: 1",
            "M src/main.rs",
            "changes: 3",
            "M README.md",
            "U src/ui/new.rs",
            "D tabs.go",
        ]
    );
    ui.screenshot("changes");

    // Clicking a file shows what changed in it; clicking twice shows the
    // file. Above the list are the name of the repository, the message of
    // a commit and the buttons.
    ui.click(SIDEBAR_LEFT + 60., row_y(6));
    assert_eq!(ui.tab_titles(), ["README.md ↔ Changes"]);
    assert_eq!(ui.file(), None);
    ui.double_click(SIDEBAR_LEFT + 60., row_y(6));
    assert!(ui.file().is_some_and(|file| file.starts_with("README.md:")));
    assert_eq!(ui.tab_titles(), ["README.md ↔ Changes", "README.md"]);

    // The + at the end of a row stages its file, the − takes it back.
    ui.mouse_move_free(SIDEBAR_LEFT + 100., row_y(6));
    ui.click(WINDOW_WIDTH - 8. - 12. - 4. - 8., row_y(6));
    ui.wait_until("README.md to be staged", |ui| {
        ui.git_rows().contains(&"staged: 2".to_string())
    });
    assert_eq!(
        ui.git_rows(),
        [
            "project on main",
            "staged: 2",
            "M README.md",
            "M src/main.rs",
            "changes: 2",
            "U src/ui/new.rs",
            "D tabs.go",
        ]
    );
    ui.sidebar(|sidebar, window, cx| sidebar.toggle_staged(5, window, cx));
    ui.wait_until("src/main.rs to be unstaged", |ui| {
        ui.git_rows().contains(&"staged: 1".to_string())
    });

    // What is typed and saved here is a change like any other, once the
    // disk is heard to have changed.
    fs::write(root.join("notes.txt"), "less\n").unwrap();
    ui.disk_changed(&[root.join("notes.txt")]);
    ui.wait_until("notes.txt to be listed", |ui| {
        ui.git_rows().contains(&"M notes.txt".to_string())
    });
    // Neither is what git is told to ignore.
    fs::write(root.join("build/more.bin"), "1").unwrap();
    ui.disk_changed(&[root.join("build/more.bin"), root.join("debug.log")]);
    assert!(!ui.sidebar(|sidebar, _, _| sidebar.git_is_reading()));
    // Git's own housekeeping is not news; a commit is.
    ui.git(&root, &["commit", "-m", "second"]);
    ui.disk_changed(&[root.join(".git/index.lock"), root.join(".git/objects/ab")]);
    ui.draw();
    assert!(ui.git_rows().contains(&"staged: 1".to_string()));
    ui.disk_changed(&[root.join(".git/index")]);
    ui.wait_until("the commit to be seen", |ui| {
        !ui.git_rows().iter().any(|row| row.starts_with("staged"))
    });

    // Back to the folders.
    ui.click(SHOW_EXPLORER.0, SHOW_EXPLORER.1);
    assert_eq!(
        ui.sidebar(|sidebar, _, _| sidebar.view()),
        SidebarView::Explorer
    );

    // A folder that is in no repository has nothing to say.
    let plain = ui.temp.join("plain");
    fs::create_dir_all(&plain).unwrap();
    fs::write(plain.join("a.txt"), "a").unwrap();
    ui.open_folders(&[&plain]);
    assert_eq!(ui.git_state(&plain.join("a.txt"), false), None);
    assert_eq!(ui.git_rows(), [] as [&str; 0]);
    ui.click(SHOW_GIT.0, SHOW_GIT.1);
    ui.screenshot("no-repository");
}

/// Closes the context menu, which would be in the way of the next click.
fn close_menu(ui: &mut Ui) {
    ui.sidebar(|sidebar, _, cx| sidebar.close_context_menu(cx));
}

pub fn committing() {
    if !has_git() {
        println!("     (no git here: skipped)");
        return;
    }
    let mut ui = Ui::new("commit");
    let root = ui.project();
    ui.git(&root, &["init"]);
    // The app runs git as whoever uses it; here that is nobody in
    // particular, whoever runs the test.
    let no_hooks = root.join(".git/no-hooks");
    for (name, value) in [
        ("user.name", "Norma"),
        ("user.email", "norma@example.com"),
        ("commit.gpgsign", "false"),
        ("core.hooksPath", no_hooks.to_str().unwrap()),
    ] {
        ui.git(&root, &["config", name, value]);
    }
    ui.git(&root, &["add", "."]);
    ui.git(&root, &["commit", "-m", "first"]);
    // Somewhere to push to.
    let remote = ui.temp.join("remote.git");
    ui.git(&ui.temp, &["init", "--bare", remote.to_str().unwrap()]);
    ui.git(
        &root,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );

    let readme = root.join("README.md");
    let notes = root.join("notes.txt");
    let new = root.join("src/new.rs");
    let gone = root.join("tabs.go");
    let readme_was = fs::read_to_string(&readme).unwrap();
    let notes_were = fs::read_to_string(&notes).unwrap();
    fs::write(&readme, "# Norma\n\nchanged\n").unwrap();
    fs::write(&notes, "less\n").unwrap();
    fs::write(&new, "// new\n").unwrap();
    fs::remove_file(&gone).unwrap();

    ui.open_folders(&[&root]);
    ui.click(SHOW_GIT.0, SHOW_GIT.1);
    let all_four = [
        "project on main",
        "changes: 4",
        "M README.md",
        "M notes.txt",
        "U src/new.rs",
        "D tabs.go",
    ];
    ui.wait_until("the changes to be listed", |ui| ui.git_rows() == all_four);
    assert!(!ui.rows().contains(&"tabs.go".to_string()));

    // A right-click on a row offers what can be done with its file.
    let reveal = TreeCommand::Reveal.label();
    let at = (SIDEBAR_LEFT + 60., row_y(4));
    ui.right_click(at.0, at.1);
    assert_eq!(
        ui.context_menu().unwrap(),
        [
            "Open File",
            "Stage Changes",
            "Discard Changes…",
            "-",
            "Copy Path",
            reveal
        ]
    );
    ui.screenshot("file-menu");
    ui.click_context_item(at, 1, 0);
    assert_eq!(ui.context_menu(), None);
    ui.wait_until("README.md to be staged", |ui| {
        ui.git_rows()[..3] == ["project on main", "staged: 1", "M README.md"]
    });
    // What is staged can only be unstaged.
    ui.right_click(SIDEBAR_LEFT + 60., row_y(4));
    assert_eq!(
        ui.context_menu().unwrap(),
        ["Open File", "Unstage Changes", "-", "Copy Path", reveal]
    );
    // A new file is deleted, since git has nothing to put back.
    close_menu(&mut ui);
    ui.right_click(SIDEBAR_LEFT + 60., row_y(7));
    assert_eq!(
        ui.context_menu().unwrap(),
        [
            "Open File",
            "Stage Changes",
            "Delete",
            "-",
            "Copy Path",
            reveal
        ]
    );
    // A file that is gone can't be shown.
    close_menu(&mut ui);
    ui.right_click(SIDEBAR_LEFT + 60., row_y(8));
    assert_eq!(
        ui.context_menu().unwrap(),
        ["Stage Changes", "Discard Changes…", "-", "Copy Path"]
    );
    // The headings are for all the files under them.
    close_menu(&mut ui);
    let at = (SIDEBAR_LEFT + 60., row_y(5));
    ui.right_click(at.0, at.1);
    assert_eq!(
        ui.context_menu().unwrap(),
        ["Stage All Changes", "Discard All Changes…"]
    );
    ui.screenshot("group-menu");
    close_menu(&mut ui);
    let at = (SIDEBAR_LEFT + 60., row_y(3));
    ui.right_click(at.0, at.1);
    assert_eq!(ui.context_menu().unwrap(), ["Unstage All Changes"]);
    ui.click_context_item(at, 0, 0);
    ui.wait_until("README.md to be unstaged", |ui| ui.git_rows() == all_four);
    // Nothing for the name of the repository.
    ui.right_click(SIDEBAR_LEFT + 60., row_y(0));
    assert_eq!(ui.context_menu(), None);

    // Discarding the changes in a file puts it back as git has it, along
    // with what was typed in it a moment ago and not saved yet.
    let at = (SIDEBAR_LEFT + 60., row_y(5));
    ui.right_click(at.0, at.1);
    ui.click_context_item(at, 0, 0);
    ui.wait_until("notes.txt to be shown", |ui| {
        ui.file().is_some_and(|file| file == "notes.txt: less|")
    });
    ui.click(TEXT_LEFT + 1., line_y(0));
    ui.type_text("more ");
    assert!(ui.is_dirty(&notes));
    let changes = vec![(notes.clone(), Change::Modified)];
    ui.sidebar(|sidebar, window, cx| sidebar.discard(root.clone(), changes, window, cx));
    ui.wait_until("notes.txt to be as it was", |ui| {
        !ui.git_rows().contains(&"M notes.txt".to_string())
            && ui
                .lines()
                .first()
                .is_some_and(|line| line.starts_with("note 1 "))
    });
    ui.wait_for_auto_save();
    assert!(!ui.is_dirty(&notes));
    assert_eq!(fs::read_to_string(&notes).unwrap(), notes_were);
    assert_eq!(ui.lines().len(), 301);

    // Discarding all of them: a changed file is as it was, a deleted one
    // is back, in the tree too, and a new one is gone.
    let changes = vec![
        (readme.clone(), Change::Modified),
        (new.clone(), Change::Untracked),
        (gone.clone(), Change::Deleted),
    ];
    ui.sidebar(|sidebar, window, cx| sidebar.discard(root.clone(), changes, window, cx));
    let clean = ["project on main", "changes: 0"];
    ui.wait_until("nothing to be changed", |ui| ui.git_rows() == clean);
    assert_eq!(fs::read_to_string(&readme).unwrap(), readme_was);
    assert!(gone.exists());
    assert!(!new.exists());
    ui.wait_until("tabs.go to be listed again", |ui| {
        ui.rows().contains(&"tabs.go".to_string())
    });

    // A commit needs a message and something to commit.
    ui.click(COMMIT.0, COMMIT.1);
    assert!(!ui.sidebar(|sidebar, _, _| sidebar.git_is_busy()));
    fs::write(&readme, "# Norma\n\nchanged\n").unwrap();
    fs::write(&notes, "less\n").unwrap();
    ui.disk_changed(&[readme.clone(), notes.clone()]);
    ui.wait_until("the changes to be listed", |ui| ui.git_rows().len() == 4);
    ui.click(COMMIT.0, COMMIT.1);
    assert!(!ui.sidebar(|sidebar, _, _| sidebar.git_is_busy()));

    // The message is typed in the field above the buttons; what is on the
    // clipboard goes in there too, and none of it into the file shown.
    ui.click(SIDEBAR_LEFT + 100., row_y(1));
    ui.type_text("change ");
    ui.cx
        .update(|cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string("the\nreadme".into())));
    ui.key(shortcut('v'));
    ui.key(shortcut('z'));
    assert_eq!(
        ui.sidebar(|sidebar, _, _| sidebar.commit_message(0).to_string()),
        "change the readme"
    );
    assert!(!ui.is_dirty(&notes));
    ui.screenshot("message");

    // With something staged, that is what is committed.
    ui.sidebar(|sidebar, window, cx| sidebar.toggle_staged(4, window, cx));
    ui.wait_until("README.md to be staged", |ui| {
        ui.git_rows().contains(&"staged: 1".to_string())
    });
    ui.click(COMMIT.0, COMMIT.1);
    let one_left = ["project on main", "changes: 1", "M notes.txt"];
    ui.wait_until("the commit to be made", |ui| ui.git_rows() == one_left);
    assert_eq!(log(&root, "main"), ["change the readme", "first"]);
    assert_eq!(
        ui.sidebar(|sidebar, _, _| sidebar.commit_message(0).to_string()),
        ""
    );

    // With nothing staged, everything is; Enter commits too.
    fs::write(root.join("src/new.rs"), "// new\n").unwrap();
    ui.disk_changed(std::slice::from_ref(&new));
    ui.wait_until("the new file to be listed", |ui| ui.git_rows().len() == 4);
    ui.click(SIDEBAR_LEFT + 100., row_y(1));
    ui.type_text("the rest");
    ui.key("enter");
    ui.wait_until("the commit to be made", |ui| ui.git_rows() == clean);
    assert_eq!(
        log(&root, "main"),
        ["the rest", "change the readme", "first"]
    );

    // Pushing sends the commits to where the branch goes: the first time,
    // to origin.
    assert!(log(&remote, "main").is_empty());
    ui.click(PUSH.0, PUSH.1);
    ui.wait_until("the push to be made", |ui| {
        !ui.sidebar(|sidebar, _, _| sidebar.git_is_busy() || sidebar.git_is_reading())
    });
    assert_eq!(log(&remote, "main").len(), 3);
    ui.screenshot("pushed");
    // With nothing more to send, the button does nothing.
    ui.click(PUSH.0, PUSH.1);
    assert!(!ui.sidebar(|sidebar, _, _| sidebar.git_is_busy()));
}

pub fn staging_all() {
    if !has_git() {
        println!("     (no git here: skipped)");
        return;
    }
    let mut ui = Ui::new("stage-all");
    let root = ui.project();
    ui.git(&root, &["init"]);
    ui.git(&root, &["add", "."]);
    ui.git(&root, &["commit", "-m", "first"]);
    fs::write(root.join("README.md"), "# Norma\n\nchanged\n").unwrap();
    fs::write(root.join("notes.txt"), "less\n").unwrap();
    fs::write(root.join("src/new.rs"), "// new\n").unwrap();
    // A rename staged: both names go back together.
    ui.git(&root, &["mv", "tabs.go", "moved.go"]);

    ui.open_folders(&[&root]);
    ui.click(SHOW_GIT.0, SHOW_GIT.1);
    ui.wait_until("the changes to be listed", |ui| {
        ui.git_rows()
            .first()
            .is_some_and(|row| row == "project on main")
            && ui.git_rows().contains(&"U src/new.rs".to_string())
    });
    let before = ui.git_rows();
    assert!(before.contains(&"staged: 1".to_string()), "{before:?}");
    assert!(before.contains(&"changes: 3".to_string()), "{before:?}");
    ui.screenshot("stage-all-before");

    // Rows: the repository 0, the message 1, the buttons 2, Staged Changes
    // 3, its file 4, Changes 5.
    ui.click(heading_button(5).0, heading_button(5).1);
    ui.wait_until("everything to be staged", |ui| {
        ui.git_rows().contains(&"staged: 4".to_string())
            && ui.git_rows().contains(&"changes: 0".to_string())
    });
    ui.screenshot("stage-all-staged");
    let staged = String::from_utf8(
        std::process::Command::new("git")
            .current_dir(&root)
            .args(["diff", "--cached", "--no-renames", "--name-only"])
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    for name in [
        "README.md",
        "notes.txt",
        "src/new.rs",
        "moved.go",
        "tabs.go",
    ] {
        assert!(staged.lines().any(|line| line == name), "{name}: {staged}");
    }

    // Nothing is left under Changes, so it has no button; Staged Changes
    // gives everything back, the rename's old name too.
    ui.click(heading_button(3).0, heading_button(3).1);
    ui.wait_until("everything to be unstaged", |ui| {
        ui.git_rows().contains(&"changes: 5".to_string())
            && !ui.git_rows().iter().any(|row| row.starts_with("staged"))
    });
    let staged = std::process::Command::new("git")
        .current_dir(&root)
        .args(["diff", "--cached", "--no-renames", "--name-only"])
        .output()
        .unwrap()
        .stdout;
    assert!(staged.is_empty());
    ui.screenshot("stage-all-unstaged");
}

pub fn pulling() {
    if !has_git() {
        println!("     (no git here: skipped)");
        return;
    }
    let mut ui = Ui::new("pull");
    let root = ui.project();
    ui.git(&root, &["init"]);
    ui.git(&root, &["add", "."]);
    ui.git(&root, &["commit", "-m", "first"]);
    let remote = ui.temp.join("remote.git");
    ui.git(&ui.temp, &["init", "--bare", remote.to_str().unwrap()]);
    ui.git(
        &root,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    ui.git(&root, &["push", "--set-upstream", "origin", "main"]);
    // Another copy sends a change to a file that is open here.
    let other = ui.temp.join("other");
    ui.git(
        &ui.temp,
        &["clone", remote.to_str().unwrap(), other.to_str().unwrap()],
    );
    fs::write(other.join("notes.txt"), "from elsewhere\n").unwrap();
    fs::write(other.join("brought.txt"), "new\n").unwrap();
    ui.git(&other, &["add", "."]);
    ui.git(&other, &["commit", "-m", "second"]);
    ui.git(&other, &["push"]);

    ui.open_folders(&[&root]);
    ui.click(SHOW_EXPLORER.0, SHOW_EXPLORER.1);
    ui.click_row("notes.txt");
    ui.wait_until("the file to be read", |ui| {
        ui.file()
            .is_some_and(|file| file.starts_with("notes.txt: ") && !file.contains("loading"))
    });
    assert_ne!(ui.file().unwrap(), "notes.txt: from elsewhere");
    ui.click(SHOW_GIT.0, SHOW_GIT.1);
    ui.wait_until("git to be read", |ui| {
        !ui.sidebar(|s, _, _| s.git_is_reading())
    });

    ui.click(PULL.0, PULL.1);
    ui.wait_until("the pull to be made", |ui| {
        !ui.sidebar(|sidebar, _, _| sidebar.git_is_busy() || sidebar.git_is_reading())
    });
    assert_eq!(log(&root, "main"), ["second", "first"]);
    assert_eq!(
        fs::read_to_string(root.join("brought.txt")).unwrap(),
        "new\n"
    );
    // The open file shows what was pulled, and is not changed.
    ui.wait_until("the open file to be read again", |ui| {
        ui.file().as_deref() == Some("notes.txt: from elsewhere|")
    });
    assert!(!ui.is_dirty(&root.join("notes.txt")));
    ui.screenshot("pulled");

    // With nothing more to pull the button still pulls, and changes nothing.
    ui.click(PULL.0, PULL.1);
    ui.wait_until("the second pull to be made", |ui| {
        !ui.sidebar(|sidebar, _, _| sidebar.git_is_busy() || sidebar.git_is_reading())
    });
    assert_eq!(log(&root, "main"), ["second", "first"]);
}
