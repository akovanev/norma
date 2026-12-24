//! What was open in a workspace is there again when it is opened again:
//! the panes, their tabs, the one shown in each, the active pane, where
//! the caret was, how far it was scrolled, what was folded and the zoom.

use std::{fs, path::Path};

use norma::{
    app::actions::{ZoomIn, ZoomOut},
    model::buffer::Position,
};

use crate::harness::{Ui, shortcut};

/// The names on the tabs of each pane, views among them.
fn titles(ui: &mut Ui) -> Vec<Vec<String>> {
    ui.editor(|editor, _, _| {
        (0..editor.pane_count())
            .map(|pane| editor.pane_tab_titles(pane))
            .collect()
    })
}

fn zoom(ui: &mut Ui) -> u32 {
    ui.editor(|editor, _, _| editor.zoom_percent())
}

/// Waits for every open file to have been read.
fn wait_for_files(ui: &mut Ui) {
    ui.wait_until("the files to be read", |ui| {
        ui.editor(|editor, _, _| {
            (0..editor.pane_count()).all(|pane| {
                editor
                    .pane_files(pane)
                    .iter()
                    .all(|file| file.buffer().is_some())
            })
        })
    });
}

#[cfg(unix)]
pub fn tabs_come_back() {
    // Where the app would keep them for whoever runs this is not touched.
    let kept =
        std::env::temp_dir().join(format!("norma-ui-reopened-sessions-{}", std::process::id()));
    fs::remove_dir_all(&kept).ok();
    // The projects too, as `main.rs` keeps them: what is left open is
    // kept for a project, which the next run has to know.
    let app = kept.with_file_name(format!("norma-ui-reopened-app-{}", std::process::id()));
    fs::remove_dir_all(&app).ok();
    let start = |kept: &Path| {
        let mut ui = Ui::new("reopening");
        let kept = kept.to_path_buf();
        let projects = app.join("projects.json");
        ui.workspace(move |workspace, window, cx| {
            workspace.use_sessions(Some(kept));
            workspace.use_projects(Some(projects), window, cx);
        });
        ui
    };
    let mut ui = start(&kept);
    let root = ui.project();
    let docs = ui.docs();
    let code = root.join("code.py");
    fs::write(&code, "def f():\n    x = 1\n    y = 2\n\nz = 3\n").unwrap();
    let gone = root.join("gone.rs");
    fs::write(&gone, "fn gone() {}\n").unwrap();
    let (readme, notes) = (root.join("README.md"), root.join("notes.txt"));
    ui.open_folders(&[&root]);
    // Nothing is remembered of folders opened for the first time.
    assert_eq!(titles(&mut ui), [Vec::<String>::new()]);

    // Three files in the first pane, the caret far down in one of them.
    for path in [&readme, &notes, &gone] {
        ui.workspace(|workspace, _, cx| workspace.open_file(path.clone(), cx));
    }
    wait_for_files(&mut ui);
    ui.editor(|editor, window, cx| editor.go_to(notes.clone(), Position::new(150, 5), window, cx));
    ui.draw();
    // A second pane with the notes again, Markdown with its preview in a
    // third, and code with a part folded.
    ui.key(shortcut('\\'));
    ui.workspace(|workspace, _, cx| workspace.open_file(readme.clone(), cx));
    ui.editor(|editor, _, cx| editor.open_preview(cx));
    ui.workspace(|workspace, _, cx| workspace.open_file(code.clone(), cx));
    wait_for_files(&mut ui);
    ui.editor(|editor, _, cx| editor.toggle_fold(0, cx));
    ui.editor(|editor, window, cx| editor.go_to_line(5, Some(2), window, cx));
    // The first pane is the active one, and the text is zoomed.
    ui.editor(|editor, window, cx| editor.focus_pane_at(0, window, cx));
    ui.action(ZoomIn);
    ui.action(ZoomIn);
    ui.draw();
    let before = titles(&mut ui);
    assert_eq!(
        before,
        [
            vec!["README.md", "notes.txt", "gone.rs"],
            vec!["notes.txt", "README.md", "code.py"],
            vec!["Preview README.md"],
        ]
    );
    assert_eq!(ui.caret(), (150, 5));
    let scrolled = ui.editor(|editor, _, _| editor.scrolled().0);
    assert!(scrolled > 1000., "{scrolled}");
    assert_eq!(zoom(&mut ui), 120);
    ui.screenshot("before");

    // Other folders have tabs and a zoom of their own: none.
    ui.open_folders(&[&docs]);
    assert_eq!(titles(&mut ui), [Vec::<String>::new()]);
    ui.wait_until("the zoom to be undone", |ui| zoom(ui) == 100);
    ui.workspace(|workspace, _, cx| workspace.open_file(docs.join("guide.md"), cx));
    // Meanwhile a file that was open is deleted.
    fs::remove_file(&gone).unwrap();

    // Back in the first folder, all is as it was but for the file that
    // is gone.
    ui.open_folders(&[&root]);
    ui.wait_until("the tabs to be back", |ui| titles(ui).len() == 3);
    wait_for_files(&mut ui);
    ui.draw();
    assert_eq!(
        titles(&mut ui),
        [
            vec!["README.md", "notes.txt"],
            vec!["notes.txt", "README.md", "code.py"],
            vec!["Preview README.md"],
        ]
    );
    assert_eq!(ui.active_pane(), 0);
    assert_eq!(ui.tabs(), ["README.md", "notes.txt"]);
    assert_eq!(ui.file().unwrap().split(':').next(), Some("notes.txt"));
    assert_eq!(ui.caret(), (150, 5));
    assert_eq!(zoom(&mut ui), 120);
    let again = ui.editor(|editor, _, _| editor.scrolled().0);
    assert!((again - scrolled).abs() < 30., "{again} after {scrolled}");
    // Opening them is no place to go back to.
    assert!(!ui.editor(|editor, _, _| editor.can_go_back()));
    ui.screenshot("back");
    // The second pane shows the code, folded and with the caret where
    // it was.
    ui.editor(|editor, window, cx| editor.focus_pane_at(1, window, cx));
    assert_eq!(ui.file().unwrap().split(':').next(), Some("code.py"));
    assert_eq!(ui.caret(), (4, 1));
    assert_eq!(ui.editor(|editor, _, _| editor.folded_lines()), [0]);
    ui.screenshot("back-folded");

    // Quitting remembers them as they are then, for the next run.
    ui.action(ZoomOut);
    fs::write(&gone, "fn back() {}\n").unwrap();
    ui.workspace(|workspace, _, cx| workspace.open_file(gone.clone(), cx));
    wait_for_files(&mut ui);
    assert!(ui.workspace(|workspace, window, cx| workspace.may_close(window, cx)));
    ui.cx.update(|cx| cx.shutdown());
    drop(ui);

    // The next run, with nothing in mind but what is on disk. A file
    // opened in a window with nothing else open stays when folders are
    // then added, and is not remembered for them in place of what was.
    let mut ui = start(&kept);
    let root = ui.project();
    let docs = ui.docs();
    // The scenario's folder went with the last run.
    fs::write(&code, "def f():\n    x = 1\n").unwrap();
    fs::write(&gone, "fn back() {}\n").unwrap();
    ui.workspace(|workspace, _, cx| workspace.open_file(docs.join("guide.md"), cx));
    ui.action(ZoomIn);
    ui.action(ZoomIn);
    assert_eq!(zoom(&mut ui), 120);
    ui.workspace(|workspace, window, cx| workspace.add_folders(vec![root.clone()], window, cx));
    ui.wait_until("the tabs of the last run", |ui| titles(ui).len() == 4);
    assert_eq!(
        titles(&mut ui),
        [
            vec!["README.md", "notes.txt"],
            vec!["notes.txt", "README.md", "code.py", "gone.rs"],
            vec!["Preview README.md"],
            vec!["guide.md"],
        ]
    );
    assert_eq!(ui.active_pane(), 1);
    assert_eq!(zoom(&mut ui), 110);

    // A session kept before tabs were remembered still brings back its
    // terminals, and no tabs.
    let id = ui
        .workspace(|workspace, _, _| workspace.current_project().cloned())
        .expect("the folder's project");
    let project = format!("\"{id}\"");
    let file = fs::read_dir(&kept)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|file| fs::read_to_string(file).unwrap().contains(&project))
        .expect("the project's session");
    ui.open_folders(&[&docs]);
    // Once what was left has been written, and the other's read.
    ui.wait_until("the other folder's tab", |ui| {
        titles(ui) == [vec!["guide.md".to_string()]]
    });
    fs::write(
        &file,
        format!(
            "{{\"project\": {project}, \"shown\": false, \"active\": 0,
              \"terminals\": [{{\"number\": 1, \"name\": \"old\"}}]}}"
        ),
    )
    .unwrap();
    ui.open_folders(&[&root]);
    ui.wait_until("the old terminal", |ui| {
        ui.terminals(|terminals, _, _| terminals.waiting()) == 1
    });
    assert_eq!(titles(&mut ui), [Vec::<String>::new()]);
    assert_eq!(zoom(&mut ui), 100);
    fs::remove_dir_all(&kept).ok();
    fs::remove_dir_all(&app).ok();
}
