//! The panel of terminals under the text.

use crate::harness::{EDITOR_LEFT, SIDEBAR_RIGHT};
use norma::app::actions::{NewTerminal, Paste, SelectAll, ToggleTerminal, Undo};

use crate::harness::Ui;

/// Top of the panel in the 560-high window, until it is dragged.
const PANEL_TOP: f32 = 560. - 220.;
/// The buttons at the right end of its row of tabs, which ends where the
/// rail begins.
const NEW: (f32, f32) = (SIDEBAR_RIGHT - 8. - 22. - 4. - 11., PANEL_TOP + 15.);
const CLOSE: (f32, f32) = (SIDEBAR_RIGHT - 8. - 11., PANEL_TOP + 15.);

/// What programs write is drawn, colours and all. No shell is needed for
/// this, so it is tried on every system.
pub fn drawing() {
    let mut ui = Ui::new("terminal-drawing");
    let root = ui.project();
    ui.open_folders(&[&root]);
    ui.click_row("README.md");
    assert!(!ui.terminals(|terminals, _, _| terminals.is_open()));

    ui.terminals(|terminals, window, cx| terminals.show_output(SAMPLE.as_bytes(), window, cx));
    assert!(ui.terminals(|terminals, _, _| terminals.is_open()));
    let screen = ui.screen();
    assert_eq!(screen[0], "$ ls --color");
    assert_eq!(screen[1], "src  README.md  build.sh");
    assert_eq!(screen[3], "bold dim italic underline inverse");
    ui.screenshot("colours");

    // The panel is as big as it is dragged to be, and the screen has as
    // many rows as fit in it.
    let rows = |ui: &mut Ui| ui.terminals(|terminals, _, _| terminals.screen_size().unwrap().1);
    let height = |ui: &mut Ui| ui.workspace(|workspace, _, _| workspace.panel_height());
    assert_eq!(height(&mut ui), 220.);
    assert_eq!(rows(&mut ui), 9);
    ui.drag((240., PANEL_TOP + 2.), (240., PANEL_TOP - 98.));
    assert_eq!(height(&mut ui), 320.);
    assert_eq!(rows(&mut ui), 14);
    ui.screenshot("taller");
    // The text keeps some room (100 under the menu bar's 28).
    ui.drag((240., PANEL_TOP - 102.), (240., 5.));
    assert_eq!(height(&mut ui), 560. - 28. - 100.);
    ui.drag((240., 130.), (240., 555.));
    assert_eq!(height(&mut ui), 80.);
    ui.drag((240., 560. - 78.), (240., PANEL_TOP + 2.));
    assert_eq!(height(&mut ui), 220.);

    // Dragging over the screen selects, to copy.
    ui.clear_clipboard();
    let place = |row: f32, column: f32| {
        (
            EDITOR_LEFT + 8. + 7.83 * column,
            PANEL_TOP + 30. + 20. * row + 10.,
        )
    };
    ui.drag(place(1., 5.), place(1., 14.));
    assert_eq!(
        ui.terminals(|terminals, _, _| terminals.selected_text())
            .as_deref(),
        Some("README.md")
    );
    ui.screenshot("selected");
    ui.key(if cfg!(target_os = "macos") {
        "cmd-c"
    } else {
        "ctrl-shift-c"
    });
    assert_eq!(ui.clipboard().as_deref(), Some("README.md"));

    // What the menus do to the text of a file is not done to the file
    // behind the panel while the keys are the terminal's.
    ui.action(SelectAll);
    ui.action(Paste);
    ui.action(Undo);
    ui.key(if cfg!(target_os = "macos") {
        "cmd-z"
    } else {
        "ctrl-z"
    });
    assert_eq!(ui.lines()[0], "# Norma");
    assert_eq!(ui.selected(), None);

    // Ctrl+` hides and shows the panel; with Shift it opens one more.
    ui.key("ctrl-`");
    assert!(!ui.terminals(|terminals, _, _| terminals.is_open()));
    ui.key("ctrl-`");
    assert!(ui.terminals(|terminals, _, _| terminals.is_open()));

    // Hiding the panel keeps its terminals; the buttons add one and
    // close the one being shown.
    ui.action(ToggleTerminal);
    assert!(!ui.terminals(|terminals, _, _| terminals.is_open()));
    ui.action(ToggleTerminal);
    assert!(ui.terminals(|terminals, _, _| terminals.is_open()));
    ui.terminals(|terminals, window, cx| terminals.show_output(b"second", window, cx));
    let names = |ui: &mut Ui| ui.terminals(|terminals, _, _| terminals.names());
    assert_eq!(names(&mut ui), ["1: output", "2: output"]);
    assert_eq!(ui.screen()[0], "second");
    // A click on the first tab shows the first again.
    ui.click(EDITOR_LEFT + 30., PANEL_TOP + 15.);
    assert_eq!(ui.terminals(|terminals, _, _| terminals.active()), 0);
    ui.click(CLOSE.0, CLOSE.1);
    assert_eq!(names(&mut ui), ["2: output"]);
    ui.click(CLOSE.0, CLOSE.1);
    assert!(!ui.terminals(|terminals, _, _| terminals.is_open()));

    // With the panel gone the keys are the text's again.
    ui.type_text("x");
    assert_eq!(ui.lines()[0], "x# Norma");
}

/// A real shell: what is typed reaches it and what it answers is shown.
#[cfg(unix)]
pub fn a_shell() {
    let mut ui = Ui::new("terminal-shell");
    let root = ui.project();
    ui.open_folders(&[&root]);
    ui.click_row("README.md");
    // Not the shell of whoever runs this, with whatever it is set up to do.
    ui.terminals(|terminals, _, _| terminals.set_program("/bin/sh", &[]));

    // New Terminal (the panel's + button and its key).
    ui.action(NewTerminal);
    assert_eq!(ui.terminals(|terminals, _, _| terminals.count()), 1);
    ui.type_text("echo in_$(basename \"$PWD\")_$((6*7))");
    ui.key("enter");
    // It starts in the folder that is open.
    ui.wait_until("the answer", |ui| {
        ui.screen().iter().any(|line| line == "in_project_42")
    });
    // The keys went to the shell, not to the file.
    assert_eq!(ui.lines()[0], "# Norma");
    ui.screenshot("shell");

    // Ctrl+C stops what is running.
    ui.type_text("sleep 100");
    ui.key("enter");
    ui.key("ctrl-c");
    ui.type_text("echo st$((1+1))pped");
    ui.key("enter");
    ui.wait_until("the shell to be back", |ui| {
        ui.screen().iter().any(|line| line == "st2pped")
    });

    // The + opens one more, with a shell of its own.
    ui.click(NEW.0, NEW.1);
    assert_eq!(
        ui.terminals(|terminals, _, _| terminals.names()),
        ["1: sh", "2: sh"]
    );
    assert_eq!(ui.terminals(|terminals, _, _| terminals.active()), 1);
    ui.type_text("echo sec$((1+1))nd");
    ui.key("enter");
    ui.wait_until("the second shell", |ui| {
        ui.screen().iter().any(|line| line == "sec2nd")
    });
    assert!(!ui.screen().iter().any(|line| line == "in_project_42"));

    // A shell that ends takes its terminal with it; the last one takes
    // the panel, and the keys are the text's again.
    ui.type_text("exit");
    ui.key("enter");
    ui.wait_until("the second shell to end", |ui| {
        ui.terminals(|terminals, _, _| terminals.count()) == 1
    });
    ui.wait_until("the first to be shown", |ui| {
        ui.screen().iter().any(|line| line == "in_project_42")
    });
    ui.type_text("exit");
    ui.key("enter");
    ui.wait_until("the first shell to end", |ui| {
        !ui.terminals(|terminals, _, _| terminals.is_open())
    });
    ui.type_text("y");
    assert_eq!(ui.lines()[0], "y# Norma");
}

/// Where the first tab is clicked, and right-clicked for its menu.
const FIRST_TAB: (f32, f32) = (EDITOR_LEFT + 30., PANEL_TOP + 15.);

/// A terminal is given a name by typing it on its tab. No shell is needed
/// for this, so it is tried on every system.
pub fn renaming() {
    let mut ui = Ui::new("terminal-names");
    let root = ui.project();
    ui.open_folders(&[&root]);
    ui.click_row("README.md");
    ui.terminals(|terminals, window, cx| terminals.show_output(b"first", window, cx));
    ui.terminals(|terminals, window, cx| terminals.show_output(b"second", window, cx));
    ui.click(FIRST_TAB.0, FIRST_TAB.1);
    let names = |ui: &mut Ui| ui.terminals(|terminals, _, _| terminals.names());
    let typed = |ui: &mut Ui| {
        ui.terminals(|terminals, _, _| terminals.name_being_typed().map(str::to_string))
    };
    let written = |ui: &mut Ui| ui.terminals(|terminals, _, _| terminals.take_written());
    assert_eq!(names(&mut ui), ["1: output", "2: output"]);
    assert_eq!(ui.terminals(|terminals, _, _| terminals.active()), 0);
    // What is typed with a terminal shown is the shell's.
    ui.type_text("a");
    assert_eq!(written(&mut ui), b"a");

    // A second click on a tab opens a field in it, empty for a first name.
    ui.double_click(FIRST_TAB.0, FIRST_TAB.1);
    assert_eq!(typed(&mut ui).as_deref(), Some(""));
    ui.screenshot("field");
    ui.type_text("build it");
    ui.key("backspace");
    ui.key("left");
    ui.key("delete");
    ui.key("home");
    ui.type_text("B");
    assert_eq!(typed(&mut ui).as_deref(), Some("Bbuild "));
    ui.key("delete");
    ui.key("end");
    ui.key("backspace");
    assert_eq!(typed(&mut ui).as_deref(), Some("Build"));
    ui.screenshot("typing");
    // None of it went to the shell, or to the file behind the panel, and
    // neither does what the menus do to the text of a file. What is
    // pasted goes into the name, as far as its first line.
    ui.cx.update(|cx| {
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(" 2\nmore".to_string()))
    });
    ui.action(SelectAll);
    ui.action(Undo);
    ui.action(Paste);
    ui.key(crate::harness::shortcut('z'));
    ui.key(crate::harness::shortcut('a'));
    assert_eq!(typed(&mut ui).as_deref(), Some("Build 2"));
    assert_eq!(written(&mut ui), b"");
    assert_eq!(ui.lines()[0], "# Norma");
    assert_eq!(ui.selected(), None);
    // A click in the field leaves it open.
    ui.click(FIRST_TAB.0, FIRST_TAB.1);
    assert_eq!(typed(&mut ui).as_deref(), Some("Build 2"));

    // Enter gives the terminal the name, and the keys are the shell's
    // again.
    ui.key("enter");
    assert_eq!(typed(&mut ui), None);
    assert_eq!(names(&mut ui), ["Build 2", "2: output"]);
    assert_eq!(written(&mut ui), b"");
    ui.type_text("b");
    assert_eq!(written(&mut ui), b"b");
    ui.screenshot("named");

    // The name is there to be changed. Escape leaves it as it was.
    ui.double_click(FIRST_TAB.0, FIRST_TAB.1);
    assert_eq!(typed(&mut ui).as_deref(), Some("Build 2"));
    ui.type_text("000");
    ui.key("escape");
    assert_eq!(typed(&mut ui), None);
    assert_eq!(names(&mut ui), ["Build 2", "2: output"]);
    ui.type_text("c");
    assert_eq!(written(&mut ui), b"c");

    // A click anywhere else keeps what was typed.
    ui.double_click(FIRST_TAB.0, FIRST_TAB.1);
    ui.type_text("!");
    ui.click(340., 100.);
    assert_eq!(typed(&mut ui), None);
    assert_eq!(names(&mut ui), ["Build 2!", "2: output"]);
    assert_eq!(written(&mut ui), b"");
    assert_eq!(ui.lines()[0], "# Norma");

    // A name of nothing, or of blanks, gives the terminal its own back.
    ui.double_click(FIRST_TAB.0, FIRST_TAB.1);
    for _ in 0.."Build 2!".len() {
        ui.key("backspace");
    }
    ui.type_text("  ");
    ui.screenshot("emptied");
    ui.key("enter");
    assert_eq!(names(&mut ui), ["1: output", "2: output"]);

    // A right-click on a tab opens its menu. While it is open a click
    // anywhere else only closes it.
    ui.right_click(FIRST_TAB.0, FIRST_TAB.1);
    assert!(ui.terminals(|terminals, _, _| terminals.menu_is_open()));
    ui.screenshot("menu");
    ui.click(NEW.0, NEW.1);
    assert!(!ui.terminals(|terminals, _, _| terminals.menu_is_open()));
    assert_eq!(ui.terminals(|terminals, _, _| terminals.count()), 2);
    // Its first item names the terminal…
    ui.right_click(FIRST_TAB.0, FIRST_TAB.1);
    ui.click_context_item(FIRST_TAB, 0, 0);
    assert!(!ui.terminals(|terminals, _, _| terminals.menu_is_open()));
    assert_eq!(typed(&mut ui).as_deref(), Some(""));
    ui.type_text("logs");
    ui.key("enter");
    assert_eq!(names(&mut ui), ["logs", "2: output"]);

    // …also one that is not being shown, which keeps its name when the
    // ones before it are closed and it moves along the row.
    ui.terminals(|terminals, window, cx| terminals.rename(1, window, cx));
    ui.type_text("server");
    ui.key("enter");
    assert_eq!(names(&mut ui), ["logs", "server"]);
    ui.screenshot("both-named");
    // …and its second item closes it.
    ui.right_click(FIRST_TAB.0, FIRST_TAB.1);
    ui.click_context_item(FIRST_TAB, 1, 0);
    assert_eq!(names(&mut ui), ["server"]);
    assert_eq!(ui.screen()[0], "second");
    // One more counts on from the numbers, not from the names.
    ui.terminals(|terminals, window, cx| terminals.show_output(b"third", window, cx));
    assert_eq!(names(&mut ui), ["server", "3: output"]);

    // A terminal closed while its name is being typed takes the field
    // with it.
    ui.double_click(FIRST_TAB.0, FIRST_TAB.1);
    ui.type_text("x");
    ui.terminals(|terminals, window, cx| terminals.close(0, window, cx));
    assert_eq!(typed(&mut ui), None);
    assert_eq!(names(&mut ui), ["3: output"]);
}

/// The terminals of a workspace are there again when it is opened again,
/// with their names and in the folders they were in.
#[cfg(unix)]
pub fn remembering() {
    use std::{fs, path::Path};

    // Where the app would keep them for whoever runs this is not touched.
    let kept = std::env::temp_dir().join(format!("norma-ui-sessions-{}", std::process::id()));
    fs::remove_dir_all(&kept).ok();
    // The projects too, as `main.rs` keeps them: what is left open is
    // kept for a project, which the next run has to know.
    let app = kept.with_file_name(format!("norma-ui-sessions-app-{}", std::process::id()));
    fs::remove_dir_all(&app).ok();
    let start = |kept: &Path| {
        let mut ui = Ui::new("terminal-memory");
        let kept = kept.to_path_buf();
        let projects = app.join("projects.json");
        ui.workspace(move |workspace, window, cx| {
            workspace.use_sessions(Some(kept));
            workspace.use_projects(Some(projects), window, cx);
        });
        // Not the shell of whoever runs this.
        ui.terminals(|terminals, _, _| terminals.set_program("/bin/sh", &[]));
        ui
    };
    let names = |ui: &mut Ui| ui.terminals(|terminals, _, _| terminals.names());
    let count = |ui: &mut Ui| ui.terminals(|terminals, _, _| terminals.count());
    let is_open = |ui: &mut Ui| ui.terminals(|terminals, _, _| terminals.is_open());
    // Asks the shell being shown where it is.
    let folder = |ui: &mut Ui, mark: &str| -> String {
        // The keys are the shell's once its screen is clicked.
        ui.click(240., PANEL_TOP + 100.);
        let ask = format!("echo {mark}_$(basename \"$PWD\")_$((6*7))");
        ui.type_text(&ask);
        ui.key("enter");
        let (start, end) = (format!("{mark}_"), "_42");
        let mut answer = None;
        ui.wait_until("where the shell is", |ui| {
            answer = ui
                .screen()
                .iter()
                .find_map(|line| Some(line.strip_prefix(&start)?.strip_suffix(end)?.to_string()));
            answer.is_some()
        });
        answer.unwrap()
    };
    // Where a shell that went into `src` is found again: there, where
    // the system says where a shell is.
    let moved = if cfg!(target_os = "macos") {
        "src"
    } else {
        "project"
    };

    let mut ui = start(&kept);
    let root = ui.project();
    let docs = ui.docs();
    let temp = ui.temp.clone();
    ui.open_folders(&[&root]);
    ui.click_row("README.md");
    // Nothing is remembered of folders opened for the first time.
    assert_eq!(count(&mut ui), 0);

    // Three terminals: the first goes into a folder, the second is given
    // a name, the third is closed.
    ui.action(NewTerminal);
    ui.type_text("cd src");
    ui.key("enter");
    assert_eq!(folder(&mut ui, "a"), "src");
    ui.action(NewTerminal);
    ui.terminals(|terminals, window, cx| terminals.rename(1, window, cx));
    ui.type_text("server");
    ui.key("enter");
    ui.action(NewTerminal);
    ui.click(CLOSE.0, CLOSE.1);
    ui.action(NewTerminal);
    assert_eq!(names(&mut ui), ["1: sh", "server", "3: sh"]);
    // The panel is dragged taller, and the first terminal is shown.
    ui.drag((240., PANEL_TOP + 2.), (240., PANEL_TOP - 58.));
    ui.click(FIRST_TAB.0, FIRST_TAB.1 - 60.);
    assert_eq!(ui.terminals(|terminals, _, _| terminals.active()), 0);
    ui.screenshot("before");

    // Other folders have terminals of their own: none yet.
    ui.open_folders(&[&docs]);
    assert_eq!(count(&mut ui), 0);
    assert!(!is_open(&mut ui));
    // The keys are the text's again.
    assert_eq!(ui.file(), None);
    ui.workspace(|workspace, _, cx| workspace.open_file(docs.join("guide.md"), cx));
    ui.action(NewTerminal);
    assert_eq!(names(&mut ui), ["1: sh"]);
    assert_eq!(folder(&mut ui, "b"), "docs");

    // Back in the first folder they are there again: as many, in their
    // order, with their numbers and names, the same one shown, the panel
    // as tall, each where it was.
    ui.open_folders(&[&root]);
    ui.wait_until("the terminals to be back", |ui| count(ui) == 3);
    assert_eq!(names(&mut ui), ["1: sh", "server", "3: sh"]);
    assert_eq!(ui.terminals(|terminals, _, _| terminals.active()), 0);
    assert!(is_open(&mut ui));
    assert_eq!(
        ui.workspace(|workspace, _, _| workspace.panel_height()),
        280.
    );
    ui.screenshot("back");
    assert_eq!(folder(&mut ui, "c"), moved);
    ui.terminals(|terminals, window, cx| terminals.show(1, window, cx));
    assert_eq!(folder(&mut ui, "d"), "project");
    // Only the terminals are brought back, not what was on their screens.
    assert!(!ui.screen().iter().any(|line| line.starts_with("a_")));
    // And the other folder's are its own.
    ui.open_folders(&[&docs]);
    ui.wait_until("the other terminal to be back", |ui| count(ui) == 1);
    assert_eq!(names(&mut ui), ["1: sh"]);
    ui.open_folders(&[&root]);
    ui.wait_until("the terminals to be back", |ui| count(ui) == 3);

    // Hidden, the panel comes back hidden, and no shell is started until
    // it is shown.
    ui.action(ToggleTerminal);
    assert!(!is_open(&mut ui));
    ui.open_folders(&[&docs]);
    ui.open_folders(&[&root]);
    assert_eq!(count(&mut ui), 0);
    assert_eq!(ui.terminals(|terminals, _, _| terminals.waiting()), 3);
    // Going elsewhere and back before it is shown forgets nothing.
    ui.open_folders(&[&docs]);
    ui.open_folders(&[&root]);
    assert_eq!(ui.terminals(|terminals, _, _| terminals.waiting()), 3);
    assert!(!is_open(&mut ui));
    ui.action(ToggleTerminal);
    assert!(is_open(&mut ui));
    assert_eq!(names(&mut ui), ["1: sh", "server", "3: sh"]);
    assert_eq!(ui.terminals(|terminals, _, _| terminals.waiting()), 0);
    // It has the keyboard, as a first terminal has.
    ui.type_text("echo sh$((1+1))wn");
    ui.key("enter");
    ui.wait_until("the shell that was shown", |ui| {
        ui.screen().iter().any(|line| line == "sh2wn")
    });

    // Saved as a workspace, the project is the workspace's from then
    // on: opened from the file, it has them, and the file the user saved
    // says nothing of them.
    let saved = temp.join("team.norma-workspace");
    ui.workspace(|workspace, window, cx| workspace.save_workspace(saved.clone(), window, cx))
        .unwrap();
    let as_saved = fs::read_to_string(&saved).unwrap();
    ui.open_folders(&[&docs]);
    ui.workspace(|workspace, window, cx| workspace.open_workspace(saved.clone(), window, cx))
        .unwrap();
    ui.wait_until("the workspace's terminals", |ui| count(ui) == 3);
    assert_eq!(names(&mut ui), ["1: sh", "server", "3: sh"]);
    assert_eq!(fs::read_to_string(&saved).unwrap(), as_saved);
    // The folder by itself is the same project.
    ui.open_folders(&[&docs]);
    ui.open_folders(&[&root]);
    ui.wait_until("the folder's terminals", |ui| count(ui) == 3);

    // A terminal whose folder is gone by the next time starts where a
    // new one would. The second goes into such a folder. Closing the
    // window remembers them as they are then.
    fs::create_dir(root.join("gone")).unwrap();
    ui.terminals(|terminals, window, cx| terminals.show(1, window, cx));
    ui.type_text("cd gone");
    ui.key("enter");
    assert_eq!(folder(&mut ui, "e"), "gone");
    assert!(ui.workspace(|workspace, window, cx| workspace.may_close(window, cx)));
    // The first goes on into another folder before the app is quit some
    // other way, which is when each shell is asked where it is, and
    // ended.
    ui.terminals(|terminals, window, cx| terminals.show(0, window, cx));
    ui.type_text("cd ui");
    ui.key("enter");
    assert_eq!(
        folder(&mut ui, "f"),
        if moved == "src" { "ui" } else { "src" }
    );
    ui.cx.update(|cx| cx.shutdown());
    drop(ui);

    // The next run, with nothing in mind but what is on disk. The files
    // are as they were, but for the folder that is gone. Folders added
    // to a window with nothing open are opened as much as added.
    let mut ui = start(&kept);
    let root = ui.project();
    assert_eq!(count(&mut ui), 0);
    ui.workspace(|workspace, window, cx| workspace.add_folders(vec![root.clone()], window, cx));
    ui.wait_until("the terminals of the last run", |ui| count(ui) == 3);
    assert_eq!(names(&mut ui), ["1: sh", "server", "3: sh"]);
    assert_eq!(ui.terminals(|terminals, _, _| terminals.active()), 0);
    // Nothing but quitting remembered where the first had gone on to.
    let further = if moved == "src" { "ui" } else { "project" };
    assert_eq!(folder(&mut ui, "g"), further);
    ui.terminals(|terminals, window, cx| terminals.show(1, window, cx));
    assert_eq!(folder(&mut ui, "h"), "project");
    ui.screenshot("next-run");
    // One more folder beside it is the project's: the same terminals,
    // none started, none ended.
    let first = ui
        .workspace(|workspace, _, _| workspace.current_project().cloned())
        .expect("the folder's project");
    let docs = ui.docs();
    ui.workspace(|workspace, window, cx| workspace.add_folders(vec![docs.clone()], window, cx));
    assert_eq!(names(&mut ui), ["1: sh", "server", "3: sh"]);
    // The other folder by itself is a project with the one it had; with
    // that closed, and its file, adding the first to it makes it a
    // project of the two, which forgets nothing of the first project.
    ui.open_folders(&[&docs]);
    ui.wait_until("the other folder's terminal", |ui| count(ui) == 1);
    ui.terminals(|terminals, window, cx| terminals.close(0, window, cx));
    ui.editor(|editor, window, cx| editor.close_all(window, cx));
    ui.workspace(|workspace, window, cx| workspace.add_folders(vec![root.clone()], window, cx));
    assert_eq!(count(&mut ui), 0);
    let open_first = |ui: &mut Ui| {
        let first = first.clone();
        ui.workspace(move |workspace, window, cx| {
            workspace.switch_project(Some(first), window, cx)
        });
    };
    open_first(&mut ui);
    ui.wait_until("the terminals of the project", |ui| count(ui) == 3);
    ui.workspace(|workspace, window, cx| workspace.switch_project(None, window, cx));
    ui.wait_until("No project's terminals: none", |ui| count(ui) == 0);
    open_first(&mut ui);
    ui.wait_until("the terminals of the project", |ui| count(ui) == 3);

    // With every terminal closed there is nothing to bring back.
    for _ in 0..3 {
        ui.terminals(|terminals, window, cx| terminals.close(0, window, cx));
    }
    ui.workspace(|workspace, window, cx| workspace.switch_project(None, window, cx));
    open_first(&mut ui);
    assert_eq!(count(&mut ui), 0);
    assert_eq!(ui.terminals(|terminals, _, _| terminals.waiting()), 0);
    assert!(!is_open(&mut ui));
    fs::remove_dir_all(&kept).ok();
    fs::remove_dir_all(&app).ok();
}

/// What a few programs might write: the sixteen colours, some of the 256,
/// one given as red, green and blue, and the ways text is marked.
pub const SAMPLE: &str = "$ ls --color\r\n\
\x1b[1;34msrc\x1b[0m  README.md  \x1b[1;32mbuild.sh\x1b[0m\r\n\
\x1b[30mblack \x1b[31mred \x1b[32mgreen \x1b[33myellow \x1b[34mblue \x1b[35mmagenta \x1b[36mcyan \x1b[37mwhite\x1b[0m\r\n\
\x1b[1mbold\x1b[0m \x1b[2mdim\x1b[0m \x1b[3mitalic\x1b[0m \x1b[4munderline\x1b[0m \x1b[7minverse\x1b[0m\r\n\
\x1b[90mblack \x1b[91mred \x1b[92mgreen \x1b[93myellow \x1b[94mblue \x1b[95mmagenta \x1b[96mcyan \x1b[97mwhite\x1b[0m\r\n\
\x1b[41m red \x1b[42m green \x1b[44m blue \x1b[0m \x1b[38;5;208morange 208\x1b[0m \x1b[38;2;255;105;180mpink rgb\x1b[0m\r\n\
\x1b[32m+ added line\x1b[0m\r\n\x1b[31m- removed line\x1b[0m\r\n$ ";
