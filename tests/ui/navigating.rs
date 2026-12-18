//! The Go menu: Go to File, Go to Line, Go to Definition, Implementations
//! and References, and Back and Forward.

use crate::harness::EDITOR_LEFT;
use std::{fs, path::PathBuf};

use norma::app::actions::{
    GoBack, GoForward, GoToDefinition, GoToFile, GoToImplementations, GoToLine, GoToReferences,
    ToggleAssistant,
};

use norma::ui::layout::{MENU_BAR_CENTER_Y, PALETTE_ROW_HEIGHT, PALETTE_TOP};

use crate::harness::{CHAR, TEXT_LEFT, Ui, line_y};

/// Where to click the row at `index` of the palette: under the menu bar,
/// its border, its header (28) and the gap under it (4).
fn palette_row(index: usize) -> (f32, f32) {
    let top = MENU_BAR_CENTER_Y * 2. + PALETTE_TOP + 1. + 28. + 4.;
    (
        EDITOR_LEFT + 140.,
        top + PALETTE_ROW_HEIGHT * (index as f32 + 0.5),
    )
}

/// A small Rust project: `main.rs` uses what `shapes.rs` declares far
/// down, out of view when it is opened.
fn project(ui: &Ui) -> PathBuf {
    let root = ui.temp.join("nav");
    fs::create_dir_all(root.join("src")).unwrap();
    fs::write(
        root.join("src/main.rs"),
        "mod shapes;\n\nfn main() {\n    let c = shapes::Circle::new(2.0);\n    println!(\"{}\", c.area());\n    let total = c.area() + 1.0;\n    report(total);\n}\n",
    )
    .unwrap();
    let filler: String = (1..60).map(|n| format!("// filler {n}\n")).collect();
    fs::write(
        root.join("src/shapes.rs"),
        format!(
            "//! Shapes.\n{filler}pub trait Shape {{\n    fn area(&self) -> f64;\n}}\n\npub struct Circle {{\n    radius: f64,\n}}\n\nimpl Circle {{\n    pub fn new(radius: f64) -> Self {{\n        Circle {{ radius }}\n    }}\n}}\n\nimpl Shape for Circle {{\n    fn area(&self) -> f64 {{\n        3.14 * self.radius * self.radius\n    }}\n}}\n"
        ),
    )
    .unwrap();
    fs::write(root.join("README.md"), "# Nav\n").unwrap();
    root
}

/// The line of `shapes.rs` that starts with `start`, counting from 0.
fn shapes_line(root: &std::path::Path, start: &str) -> usize {
    fs::read_to_string(root.join("src/shapes.rs"))
        .unwrap()
        .lines()
        .position(|line| line.trim_start().starts_with(start))
        .unwrap()
}

fn shown_name(ui: &mut Ui) -> String {
    ui.file().unwrap().split(':').next().unwrap().to_string()
}

fn palette_rows(ui: &mut Ui) -> Option<Vec<String>> {
    ui.workspace(|workspace, _, cx| {
        let palette = workspace.palette().read(cx);
        palette.is_open().then(|| palette.rows())
    })
}

fn palette_title(ui: &mut Ui) -> String {
    ui.workspace(|workspace, _, cx| workspace.palette().read(cx).title().to_string())
}

/// Whether the keyboard is in the text of the active pane.
fn text_has_keyboard(ui: &mut Ui) -> bool {
    ui.workspace(|workspace, window, cx| {
        !workspace.palette().read(cx).has_keyboard(window)
            && window.focused(cx).is_some()
            && workspace.editor().read(cx).file().is_some()
    })
}

fn key_for(mac: &'static str, other: &'static str) -> &'static str {
    if cfg!(target_os = "macos") {
        mac
    } else {
        other
    }
}

pub fn files_and_lines() {
    let mut ui = Ui::new("navigating-files");
    let root = project(&ui);
    ui.open_folders(&[&root]);

    // The shortcut shows every file of the folder, the tree's folders
    // closed or not.
    ui.key(key_for("cmd-p", "ctrl-p"));
    assert_eq!(
        palette_rows(&mut ui).unwrap(),
        ["README.md", "src/main.rs", "src/shapes.rs"]
    );
    ui.screenshot("all");
    // Letters in order, not side by side; nothing is typed into a file.
    ui.type_text("shrs");
    assert_eq!(palette_rows(&mut ui).unwrap(), ["src/shapes.rs"]);
    ui.screenshot("typed");
    ui.key("backspace");
    ui.key("backspace");
    ui.key("backspace");
    assert_eq!(
        palette_rows(&mut ui).unwrap(),
        ["src/shapes.rs", "src/main.rs"]
    );
    ui.key("enter");
    assert_eq!(palette_rows(&mut ui), None);
    assert_eq!(shown_name(&mut ui), "shapes.rs");
    assert!(text_has_keyboard(&mut ui));

    // Go to Line, from its shortcut: the line comes to the middle.
    ui.key("ctrl-g");
    assert_eq!(
        palette_rows(&mut ui).unwrap(),
        ["Type a line number between 1 and 80, then press Enter."]
    );
    ui.type_text("70");
    assert_eq!(palette_rows(&mut ui).unwrap(), ["Go to line 70."]);
    ui.key("enter");
    // After the indent.
    assert_eq!(ui.caret(), (69, 4));
    ui.screenshot("line");
    ui.action(GoToLine);
    ui.type_text("2:4");
    assert_eq!(
        palette_rows(&mut ui).unwrap(),
        ["Go to line 2, character 4."]
    );
    ui.key("enter");
    assert_eq!(ui.caret(), (1, 3));
    ui.action(GoToLine);
    ui.type_text("x");
    assert_eq!(
        palette_rows(&mut ui).unwrap(),
        ["“x” is not a line number."]
    );
    ui.key("enter");
    assert!(palette_rows(&mut ui).is_some());
    // Rubbing out the colon looks for files instead.
    ui.key("backspace");
    ui.key("backspace");
    assert_eq!(palette_rows(&mut ui).unwrap().len(), 3);
    // Escape puts it away and gives the keyboard back.
    ui.key("escape");
    assert_eq!(palette_rows(&mut ui), None);
    assert!(text_has_keyboard(&mut ui));

    // Back and forward go along the places left.
    ui.key(key_for("ctrl--", "alt-left"));
    assert_eq!(ui.caret(), (69, 4));
    ui.key(key_for("ctrl--", "alt-left"));
    assert_eq!(ui.caret(), (0, 0));
    ui.action(GoBack);
    // Before shapes.rs was opened, there was no file.
    assert_eq!(ui.caret(), (0, 0));
    ui.key(key_for("ctrl-_", "alt-right"));
    assert_eq!(ui.caret(), (69, 4));
    ui.action(GoForward);
    assert_eq!(ui.caret(), (1, 3));

    // With the assistant shown it is no wider than the text.
    ui.action(ToggleAssistant);
    ui.action(GoToFile);
    ui.screenshot("narrow");
    let wide = ui.workspace(|workspace, _, cx| workspace.palette().read(cx).is_open());
    assert!(wide);
    ui.key("escape");
    ui.action(ToggleAssistant);

    // A click beside it puts it away, and opens nothing.
    ui.action(GoToFile);
    assert!(palette_rows(&mut ui).is_some());
    ui.click(TEXT_LEFT + 100., 400.);
    assert_eq!(palette_rows(&mut ui), None);
    assert_eq!(shown_name(&mut ui), "shapes.rs");

    // A file closed since is opened again by going back to it.
    ui.action(GoToFile);
    ui.type_text("main");
    ui.key("enter");
    assert_eq!(shown_name(&mut ui), "main.rs");
    ui.click_tab(0);
    assert_eq!(shown_name(&mut ui), "shapes.rs");
    ui.close_tab(0);
    assert_eq!(ui.tabs(), ["main.rs"]);
    ui.action(GoBack);
    assert_eq!(shown_name(&mut ui), "shapes.rs");
    assert_eq!(ui.caret(), (1, 3));
}

pub fn names() {
    let mut ui = Ui::new("navigating-names");
    let root = project(&ui);
    ui.open_folders(&[&root]);
    ui.action(GoToFile);
    ui.type_text("main");
    ui.key("enter");
    assert_eq!(shown_name(&mut ui), "main.rs");

    // F12 on `Circle` goes to its declaration in the other file, far down,
    // which comes to the middle of the view.
    ui.click(TEXT_LEFT + CHAR * 22.2, line_y(3));
    assert_eq!(ui.caret(), (3, 22));
    ui.key("f12");
    assert_eq!(shown_name(&mut ui), "shapes.rs");
    let circle = shapes_line(&root, "pub struct Circle");
    assert_eq!(ui.caret(), (circle, 11));
    assert!(text_has_keyboard(&mut ui));
    ui.screenshot("definition");
    // And back.
    ui.action(GoBack);
    assert_eq!(shown_name(&mut ui), "main.rs");
    assert_eq!(ui.caret(), (3, 22));

    // `area` has two: the trait's and the one with a body. They are
    // listed to choose from.
    ui.click(TEXT_LEFT + CHAR * 22.2, line_y(4));
    assert_eq!(ui.caret(), (4, 22));
    ui.action(GoToDefinition);
    assert_eq!(palette_title(&mut ui), "2 definitions of ‘area’");
    let declared = shapes_line(&root, "fn area(&self) -> f64;");
    let implemented = shapes_line(&root, "fn area(&self) -> f64 {");
    assert_eq!(
        palette_rows(&mut ui).unwrap(),
        [
            format!("shapes.rs:{}", declared + 1),
            format!("shapes.rs:{}", implemented + 1)
        ]
    );
    ui.screenshot("definitions");
    ui.key("down");
    ui.key("enter");
    assert_eq!(shown_name(&mut ui), "shapes.rs");
    assert_eq!(ui.caret(), (implemented, 7));
    ui.action(GoBack);

    // Its implementation: only the one with a body, gone to at once.
    ui.key(key_for("cmd-f12", "ctrl-f12"));
    assert_eq!(palette_rows(&mut ui), None);
    assert_eq!(ui.caret(), (implemented, 7));
    ui.action(GoBack);

    // Its references: those of this file first.
    ui.key("shift-f12");
    assert_eq!(palette_title(&mut ui), "4 references to ‘area’");
    assert_eq!(
        palette_rows(&mut ui).unwrap(),
        [
            "main.rs:5".to_string(),
            "main.rs:6".to_string(),
            format!("shapes.rs:{}", declared + 1),
            format!("shapes.rs:{}", implemented + 1)
        ]
    );
    ui.screenshot("references");
    // A click on a row goes there.
    let (x, y) = palette_row(1);
    ui.click(x, y);
    assert_eq!(palette_rows(&mut ui), None);
    assert_eq!(shown_name(&mut ui), "main.rs");
    assert_eq!(ui.caret(), (5, 18));

    // A local: the `let` above it, in this file.
    ui.click(TEXT_LEFT + CHAR * 12., line_y(6));
    ui.action(GoToDefinition);
    assert_eq!(ui.caret(), (5, 8));

    // Nothing found says so; a click on no name does nothing.
    ui.click(TEXT_LEFT + CHAR * 5.5, line_y(6));
    ui.action(GoToDefinition);
    assert_eq!(palette_title(&mut ui), "No definition found for ‘report’");
    assert_eq!(palette_rows(&mut ui).unwrap(), Vec::<String>::new());
    ui.screenshot("nothing");
    ui.key("escape");
    ui.click(TEXT_LEFT + CHAR * 30., line_y(7));
    ui.action(GoToReferences);
    assert_eq!(palette_rows(&mut ui), None);
    ui.action(GoToImplementations);
    assert_eq!(palette_rows(&mut ui), None);
    // Nothing was typed into the file along the way.
    assert!(!ui.is_dirty(&root.join("src/main.rs")));
    assert!(!ui.is_dirty(&root.join("src/shapes.rs")));
}
