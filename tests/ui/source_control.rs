//! What git says of the open folders: colours in the tree, and the list of
//! changes.

use std::fs;

use orion::{
    model::git::{Change, PathState},
    ui::sidebar::SidebarView,
};

use crate::harness::{SHOW_EXPLORER, SHOW_GIT, Ui, has_git};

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
    fs::write(root.join("README.md"), "# Orion\n\nchanged\n").unwrap();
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

    // Clicking a file shows it.
    let row_y = |index: usize| 28. + 30. + 22. * index as f32 + 11.;
    ui.click(60., row_y(4));
    assert!(ui.file().is_some_and(|file| file.starts_with("README.md:")));

    // The + at the end of a row stages its file, the − takes it back.
    ui.mouse_move_free(100., row_y(4));
    ui.click(260. - 8. - 12. - 4. - 8., row_y(4));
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
    ui.sidebar(|sidebar, window, cx| sidebar.toggle_staged(3, window, cx));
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
