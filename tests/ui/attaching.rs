//! Files given to the assistant: typed after `@` from a menu of the open
//! folder's files, and attached (as the tree and the editor do) as chips
//! over the message, told to the model after what was typed.

use norma::model::mention::Attachment;

use crate::harness::{SIDEBAR_LEFT, TEXT_LEFT, Ui, line_y};

fn mention_rows(ui: &mut Ui) -> Option<(Vec<String>, Option<usize>)> {
    ui.assistant(|assistant, _, _| assistant.mention_rows())
}

fn message(ui: &mut Ui) -> String {
    ui.assistant(|assistant, _, _| assistant.message())
}

/// A file typed after `@`, chosen from the menu, and files attached and
/// sent.
#[cfg(unix)]
pub fn attaching() {
    let mut ui = Ui::new("assistant-attaching");
    let root = ui.project();
    ui.open_folders(&[&root]);
    // A Claude Code that hears and says nothing.
    ui.assistant(|assistant, _, _| {
        assistant.set_claude_program("/bin/sh", &["-c", "cat >/dev/null"])
    });
    ui.toggle_assistant();

    // `@` lists the folder's files, read on a background thread; what is
    // typed after it narrows them, the name of the file first.
    ui.type_text("see @");
    ui.wait_until("the files", |ui| {
        mention_rows(ui).is_some_and(|(_, chosen)| chosen.is_some())
    });
    ui.type_text("mai");
    ui.wait_until("the files narrowed", |ui| {
        mention_rows(ui)
            .is_some_and(|(rows, _)| rows.first().map(String::as_str) == Some("src/main.rs"))
    });
    ui.screenshot("menu");
    // Tab puts it in, with a space, and the menu goes.
    ui.key("tab");
    assert_eq!(message(&mut ui), "see @src/main.rs ");
    assert_eq!(mention_rows(&mut ui), None);
    // An `@` inside a word is no file; Escape puts the menu away until
    // the message changes.
    ui.type_text("me@x ");
    assert_eq!(mention_rows(&mut ui), None);
    ui.type_text("@READ");
    ui.wait_until("README", |ui| {
        mention_rows(ui)
            .is_some_and(|(rows, _)| rows.first().map(String::as_str) == Some("README.md"))
    });
    ui.key("escape");
    assert_eq!(mention_rows(&mut ui), None);
    ui.type_text("M");
    assert!(mention_rows(&mut ui).is_some());
    ui.key("escape");

    // Lines of a file and a folder attached are chips over the message,
    // once each; the mark takes one away.
    let lines = Attachment {
        path: root.join("README.md"),
        label: "README.md".to_string(),
        folder: false,
        lines: Some((2, 3)),
        name: Some("Norma".to_string()),
    };
    let folder = Attachment {
        path: root.join("src"),
        label: "src".to_string(),
        folder: true,
        lines: None,
        name: None,
    };
    for attachment in [lines.clone(), folder.clone(), lines] {
        ui.assistant(|assistant, window, cx| assistant.attach_file(attachment, window, cx));
    }
    let attached = |ui: &mut Ui| ui.assistant(|assistant, _, _| assistant.attached_files());
    assert_eq!(attached(&mut ui), ["README.md:2-3", "src/"]);
    ui.screenshot("chips");
    ui.assistant(|assistant, _, cx| assistant.remove_file(1, cx));
    assert_eq!(attached(&mut ui), ["README.md:2-3"]);

    // A row of the tree dragged onto the assistant is attached too.
    let y = ui.row_y("notes.txt");
    ui.drag((SIDEBAR_LEFT + 60., y), (200., 300.));
    assert_eq!(attached(&mut ui), ["README.md:2-3", "notes.txt"]);
    // A click on a row still opens it, and attaches nothing.
    ui.click_row("README.md");
    assert_eq!(attached(&mut ui), ["README.md:2-3", "notes.txt"]);

    // Sent, the model is told what is attached after what was typed.
    ui.assistant(|assistant, _, cx| assistant.send(cx));
    assert!(attached(&mut ui).is_empty());
    let said = ui.assistant(|assistant, _, _| assistant.transcript());
    assert_eq!(
        said[0],
        "me: see @src/main.rs me@x @READM\n\n\
         Attached (paths from the open folder; read them with your tools as needed):\n\
         - file `README.md`, lines 2-3 (`Norma`)\n\
         - file `notes.txt`"
    );
}

/// Lines of a file given to the assistant from the editor: the part
/// under a right click (a function with its body, and its name), or the
/// selection's lines with Cmd/Ctrl+L.
pub fn adding_lines() {
    let mut ui = Ui::new("assistant-adding-lines");
    let root = ui.project();
    std::fs::write(
        root.join("draw.rs"),
        "use x;\nfn draw() {\n    one();\n    two();\n}\nfn other() {}\n",
    )
    .unwrap();
    ui.open_folders(&[&root]);
    ui.click_row("draw.rs");
    let attached = |ui: &mut Ui| ui.assistant(|assistant, _, _| assistant.attached_files());

    // A right click on the name of the function opens the menu of the
    // text; Add to Chat gives the function, as folding has it.
    let (x, y) = (TEXT_LEFT + 4. * 8. + 4., line_y(1));
    ui.right_click(x, y);
    assert!(ui.editor(|editor, _, _| editor.tab_menu_is_open()));
    ui.screenshot("menu");
    ui.click(x + 30., y + 1. + 4. + 10.);
    assert!(!ui.editor(|editor, _, _| editor.tab_menu_is_open()));
    assert_eq!(attached(&mut ui), ["draw.rs:2-5"]);

    // With lines selected, Cmd/Ctrl+L gives those.
    ui.click(TEXT_LEFT + 2., line_y(2));
    ui.mouse_down(TEXT_LEFT + 200., line_y(3), true);
    ui.mouse_up(TEXT_LEFT + 200., line_y(3));
    ui.key(if cfg!(target_os = "macos") {
        "cmd-l"
    } else {
        "ctrl-l"
    });
    assert_eq!(attached(&mut ui), ["draw.rs:2-5", "draw.rs:3-4"]);

    // Told with the name it was taken for.
    ui.toggle_assistant();
    ui.screenshot("chips");
    ui.assistant(|assistant, _, _| {
        assistant.set_claude_program("/bin/sh", &["-c", "cat >/dev/null"])
    });
    ui.assistant(|assistant, _, cx| assistant.send(cx));
    let said = ui.assistant(|assistant, _, _| assistant.transcript());
    assert_eq!(
        said[0],
        "me: Attached (paths from the open folder; read them with your tools as needed):\n\
         - file `draw.rs`, lines 2-5 (`draw`)\n\
         - file `draw.rs`, lines 3-4"
    );
}
