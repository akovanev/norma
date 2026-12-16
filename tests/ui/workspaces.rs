//! Several folders at once, and saving them as a workspace.

use std::fs;

use crate::harness::{PROJECT, Ui};

pub fn save_and_open() {
    let mut ui = Ui::new("workspaces");
    let root = ui.project();
    let docs = ui.docs();
    let temp = ui.temp.clone();
    ui.open_folders(&[&root]);
    ui.click_row("README.md");

    // A second folder is added under the first; one that is open already
    // is not added again.
    ui.workspace(|workspace, window, cx| {
        workspace.add_folders(vec![docs.clone(), root.clone()], window, cx)
    });
    let both: Vec<&str> = PROJECT.into_iter().chain(["docs", "guide.md"]).collect();
    assert_eq!(ui.rows(), both);
    // Adding a folder keeps the open file.
    assert!(ui.file().unwrap().starts_with("README.md"));
    ui.screenshot("two-folders");

    // Saving the workspace adds the extension to the name that was chosen.
    let saved = temp.join("team.orion-workspace");
    ui.workspace(|workspace, window, cx| workspace.save_workspace(temp.join("team"), window, cx))
        .unwrap();
    assert!(saved.is_file());
    assert_eq!(ui.workspace_file(), Some(saved.clone()));
    ui.screenshot("saved");

    // Opening a single folder replaces the workspace…
    ui.open_folders(&[&docs]);
    assert_eq!(ui.rows(), ["docs", "guide.md"]);
    assert_eq!(ui.workspace_file(), None);
    assert_eq!(ui.file(), None);

    // …and opening the saved file brings both folders back.
    ui.workspace(|workspace, window, cx| workspace.open_workspace(saved.clone(), window, cx))
        .unwrap();
    assert_eq!(ui.rows(), both);
    assert_eq!(ui.workspace_file(), Some(saved.clone()));

    // A file that is not a workspace is refused, and nothing changes.
    let error = ui
        .workspace(|workspace, window, cx| {
            workspace.open_workspace(root.join("README.md"), window, cx)
        })
        .unwrap_err();
    assert!(
        error.to_string().contains("not a workspace file"),
        "{error}"
    );
    assert_eq!(ui.rows(), both);
    assert_eq!(ui.workspace_file(), Some(saved.clone()));

    // The same goes for one named on the command line: the app says what is
    // wrong and stays as it was.
    let broken = temp.join("broken.orion-workspace");
    fs::write(&broken, "not json").unwrap();
    ui.workspace(|workspace, window, cx| workspace.open_paths(vec![broken.clone()], window, cx));
    assert_eq!(ui.rows(), both);
    assert_eq!(ui.workspace_file(), Some(saved.clone()));

    // Several folders can be named on the command line.
    ui.workspace(|workspace, window, cx| {
        workspace.open_paths(vec![docs.clone(), root.clone()], window, cx)
    });
    let reversed: Vec<&str> = ["docs", "guide.md"].into_iter().chain(PROJECT).collect();
    assert_eq!(ui.rows(), reversed);

    // A folder of the workspace that has gone missing stays listed, so that
    // saving the workspace again does not silently drop it.
    fs::remove_dir_all(&docs).unwrap();
    ui.workspace(|workspace, window, cx| workspace.open_workspace(saved.clone(), window, cx))
        .unwrap();
    let missing: Vec<&str> = PROJECT.into_iter().chain(["docs"]).collect();
    assert_eq!(ui.rows(), missing);
    ui.screenshot("missing-folder");
}
