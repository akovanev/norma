//! The panel of terminals under the text.

use orion::app::actions::{NewTerminal, Paste, SelectAll, ToggleTerminal, Undo};

use crate::harness::Ui;

/// Top of the panel in the 560-high window, until it is dragged.
const PANEL_TOP: f32 = 560. - 220.;
/// The buttons at the right end of its row of tabs.
const NEW: (f32, f32) = (900. - 8. - 22. - 4. - 11., PANEL_TOP + 15.);
const CLOSE: (f32, f32) = (900. - 8. - 11., PANEL_TOP + 15.);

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
    ui.drag((500., PANEL_TOP + 2.), (500., PANEL_TOP - 98.));
    assert_eq!(height(&mut ui), 320.);
    assert_eq!(rows(&mut ui), 14);
    ui.screenshot("taller");
    // The text keeps some room (100 under the menu bar's 28).
    ui.drag((500., PANEL_TOP - 102.), (500., 5.));
    assert_eq!(height(&mut ui), 560. - 28. - 100.);
    ui.drag((500., 130.), (500., 555.));
    assert_eq!(height(&mut ui), 80.);
    ui.drag((500., 560. - 78.), (500., PANEL_TOP + 2.));
    assert_eq!(height(&mut ui), 220.);

    // Dragging over the screen selects, to copy.
    ui.clear_clipboard();
    let place =
        |row: f32, column: f32| (260. + 8. + 7.83 * column, PANEL_TOP + 30. + 20. * row + 10.);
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
    assert_eq!(ui.lines()[0], "# Orion");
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
    ui.click(260. + 30., PANEL_TOP + 15.);
    assert_eq!(ui.terminals(|terminals, _, _| terminals.active()), 0);
    ui.click(CLOSE.0, CLOSE.1);
    assert_eq!(names(&mut ui), ["2: output"]);
    ui.click(CLOSE.0, CLOSE.1);
    assert!(!ui.terminals(|terminals, _, _| terminals.is_open()));

    // With the panel gone the keys are the text's again.
    ui.type_text("x");
    assert_eq!(ui.lines()[0], "x# Orion");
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

    // Terminal → New Terminal.
    ui.action(NewTerminal);
    assert_eq!(ui.terminals(|terminals, _, _| terminals.count()), 1);
    ui.type_text("echo in_$(basename \"$PWD\")_$((6*7))");
    ui.key("enter");
    // It starts in the folder that is open.
    ui.wait_until("the answer", |ui| {
        ui.screen().iter().any(|line| line == "in_project_42")
    });
    // The keys went to the shell, not to the file.
    assert_eq!(ui.lines()[0], "# Orion");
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
    assert_eq!(ui.lines()[0], "y# Orion");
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
