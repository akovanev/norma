//! Drives the real UI in a headless window: opens a folder, clicks rows and
//! menus with simulated mouse events, and checks the result.
//!
//! Set `ORION_SCREENSHOTS=<dir>` to also save what the window shows at each
//! step as PNG files (macOS and Linux only).

use std::{fs, path::PathBuf, sync::Arc};

use gpui::{
    ClipboardItem, Context, HeadlessAppContext, Keystroke, Modifiers, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, PlatformInput, ScrollDelta, ScrollEvent, Window, WindowHandle,
    point, prelude::*, px, size,
};
use orion::{
    file_view::Content,
    tree_actions::TreeCommand,
    workspace::{Picker, Workspace, layout},
};

struct Ui {
    cx: HeadlessAppContext,
    window: WindowHandle<Workspace>,
}

impl Ui {
    /// Runs pending work and draws a frame, so layout is up to date for
    /// hit-testing and screenshots.
    fn draw(&mut self) {
        self.cx.run_until_parked();
        self.cx
            .update_window(self.window.into(), |_, window, cx| {
                window.draw(cx).clear(cx)
            })
            .unwrap();
    }

    fn send(&mut self, event: PlatformInput) {
        self.draw();
        self.cx
            .update_window(self.window.into(), |_, window, cx| {
                window.dispatch_event(event, cx);
            })
            .unwrap();
        self.draw();
    }

    fn right_click(&mut self, x: f32, y: f32) {
        let position = point(px(x), px(y));
        self.send(PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Right,
            position,
            modifiers: Modifiers::default(),
            click_count: 1,
            first_mouse: false,
        }));
        self.send(PlatformInput::MouseUp(MouseUpEvent {
            button: MouseButton::Right,
            position,
            modifiers: Modifiers::default(),
            click_count: 1,
        }));
    }

    /// Right-clicks the tree row called `name` and returns where, which is
    /// where its context menu opens.
    fn right_click_row(&mut self, name: &str) -> (f32, f32) {
        let at = (60., self.row_y(name));
        self.right_click(at.0, at.1);
        at
    }

    /// Clicks item `index` of a context menu opened at `at`, given how many
    /// dividing lines are above the item.
    fn click_context_item(&mut self, at: (f32, f32), index: usize, dividers_above: usize) {
        let y = at.1 + 5. + 29. * index as f32 + 9. * dividers_above as f32 + 14.;
        self.click(at.0 + 20., y);
    }

    /// The labels of the open context menu, with "-" for dividing lines.
    fn context_menu(&mut self) -> Option<Vec<&'static str>> {
        self.workspace(|workspace, _, _| {
            workspace.context_menu().map(|menu| {
                menu.items
                    .iter()
                    .map(|item| item.map_or("-", TreeCommand::label))
                    .collect()
            })
        })
    }

    /// Vertical centre of the tree row called `name`.
    fn click_row(&mut self, name: &str) {
        let y = self.row_y(name);
        self.click(60., y);
    }

    fn row_y(&mut self, name: &str) -> f32 {
        let index = self
            .rows()
            .iter()
            .position(|row| row == name)
            .unwrap_or_else(|| panic!("no row called {name}"));
        layout::row_center_y(index, true)
    }

    /// Types `text` one key at a time.
    fn type_text(&mut self, text: &str) {
        for character in text.chars() {
            // Keystrokes are parsed from text that lives forever.
            self.key(Box::leak(character.to_string().into_boxed_str()));
        }
    }

    /// The name being typed in the sidebar and what is said to be wrong
    /// with it, if the name field is showing.
    fn name_input(&mut self) -> Option<(String, Option<String>)> {
        self.workspace(|workspace, _, _| {
            workspace
                .name_input()
                .map(|input| (input.field.text().to_string(), input.error.clone()))
        })
    }

    fn mouse_down(&mut self, x: f32, y: f32, shift: bool) {
        self.send(PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Left,
            position: point(px(x), px(y)),
            modifiers: Modifiers {
                shift,
                ..Default::default()
            },
            click_count: 1,
            first_mouse: false,
        }));
    }

    fn mouse_up(&mut self, x: f32, y: f32) {
        self.send(PlatformInput::MouseUp(MouseUpEvent {
            button: MouseButton::Left,
            position: point(px(x), px(y)),
            modifiers: Modifiers::default(),
            click_count: 1,
        }));
    }

    fn click(&mut self, x: f32, y: f32) {
        self.mouse_down(x, y, false);
        self.mouse_up(x, y);
    }

    fn shift_click(&mut self, x: f32, y: f32) {
        self.mouse_down(x, y, true);
        self.mouse_up(x, y);
    }

    /// Presses the mouse at `from`, moves it to `to` in two steps and
    /// releases it there.
    fn drag(&mut self, from: (f32, f32), to: (f32, f32)) {
        self.mouse_down(from.0, from.1, false);
        let halfway = ((from.0 + to.0) / 2., (from.1 + to.1) / 2.);
        for (x, y) in [halfway, to] {
            self.send(PlatformInput::MouseMove(MouseMoveEvent {
                position: point(px(x), px(y)),
                pressed_button: Some(MouseButton::Left),
                modifiers: Modifiers::default(),
            }));
        }
        self.mouse_up(to.0, to.1);
    }

    fn key(&mut self, keystroke: &'static str) {
        self.draw();
        let keystroke = Keystroke::parse(keystroke).unwrap();
        self.cx
            .update_window(self.window.into(), |_, window, cx| {
                window.dispatch_keystroke(keystroke, cx)
            })
            .unwrap();
        self.draw();
    }

    /// Copies with the keyboard shortcut and returns what landed on the
    /// clipboard. The clipboard is cleared first, so a copy that did nothing
    /// gives `None`.
    fn copy(&mut self) -> Option<String> {
        self.clear_clipboard();
        self.key(shortcut('c'));
        self.clipboard()
    }

    fn clear_clipboard(&mut self) {
        self.cx
            .update(|cx| cx.write_to_clipboard(ClipboardItem::new_string(String::new())));
    }

    fn clipboard(&mut self) -> Option<String> {
        self.draw();
        self.cx
            .update(|cx| cx.read_from_clipboard())
            .and_then(|item| item.text())
            .filter(|text| !text.is_empty())
    }

    fn screenshot(&mut self, name: &str) {
        let Some(dir) = std::env::var_os("ORION_SCREENSHOTS") else {
            return;
        };
        self.draw();
        match self.cx.capture_screenshot(self.window.into()) {
            Ok(image) => image
                .save(PathBuf::from(dir).join(format!("{name}.png")))
                .unwrap(),
            Err(error) => eprintln!("no screenshot for {name}: {error}"),
        }
    }

    fn rows(&mut self) -> Vec<String> {
        let window = self.window;
        self.cx.update(|cx| {
            let rows = window.read(cx).unwrap().tree().rows();
            rows.iter().map(|row| row.name.to_string()).collect()
        })
    }

    /// The system pickers the app has shown so far.
    fn pickers_shown(&mut self) -> Vec<Picker> {
        self.workspace(|workspace, _, _| workspace.pickers_shown().to_vec())
    }

    /// Calls a method of the workspace, as the app does once a system picker
    /// has returned a path.
    fn workspace<R>(
        &mut self,
        update: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) -> R,
    ) -> R {
        let result = self
            .cx
            .update_window(self.window.into(), |_, window, cx| {
                let workspace = window.root::<Workspace>().unwrap().unwrap();
                workspace.update(cx, |workspace, cx| update(workspace, window, cx))
            })
            .unwrap();
        self.draw();
        result
    }

    /// The workspace file that is open, if any.
    fn workspace_file(&mut self) -> Option<PathBuf> {
        self.workspace(|workspace, _, _| workspace.workspace_file().map(PathBuf::from))
    }

    fn scroll(&mut self, x: f32, y: f32, delta_x: f32, delta_y: f32) {
        self.draw();
        self.cx
            .update_window(self.window.into(), |_, window, cx| {
                window.dispatch_event(
                    PlatformInput::Scroll(ScrollEvent {
                        position: point(px(x), px(y)),
                        delta: ScrollDelta::Pixels(point(px(delta_x), px(delta_y))),
                        ..Default::default()
                    }),
                    cx,
                );
            })
            .unwrap();
        self.draw();
    }

    /// The open file as `name: line|line|…`, or `name: <state>` when it is
    /// not text.
    fn file(&mut self) -> Option<String> {
        self.draw();
        let window = self.window;
        self.cx.update(|cx| {
            let file = window.read(cx).unwrap().file()?;
            let content = match &file.content {
                Content::Loading => "loading".to_string(),
                Content::Text(document) => (0..document.line_count())
                    .map(|index| document.line(index))
                    .collect::<Vec<_>>()
                    .join("|"),
                Content::Binary => "binary".to_string(),
                Content::TooLarge(_) => "too large".to_string(),
                Content::Failed(reason) => format!("failed: {reason}"),
            };
            let name = file.path.file_name().unwrap().to_string_lossy();
            Some(format!("{name}: {content}"))
        })
    }

    fn open_menu(&mut self) -> Option<usize> {
        let window = self.window;
        self.cx.update(|cx| window.read(cx).unwrap().open_menu())
    }
}

/// The shortcut for `key` with the platform's main modifier key.
fn shortcut(key: char) -> &'static str {
    match (key, cfg!(target_os = "macos")) {
        ('o', true) => "cmd-o",
        ('o', false) => "ctrl-o",
        ('c', true) => "cmd-c",
        ('c', false) => "ctrl-c",
        ('a', true) => "cmd-a",
        ('a', false) => "ctrl-a",
        ('s', true) => "cmd-s",
        ('s', false) => "ctrl-s",
        _ => panic!("no shortcut for {key}"),
    }
}

/// Left edge of the text in the file view, for a file with fewer than ten
/// lines: sidebar, then the line-number gutter.
const TEXT_LEFT: f32 = 260. + 36.;
/// Width of one character of the code font.
const CHAR: f32 = 7.83;

/// Vertical centre of line `index` (0-based) in the file view, unscrolled:
/// under the menu bar and the file-name header.
fn line_y(index: usize) -> f32 {
    28. + 30. + 20. * index as f32 + 10.
}

/// The test folder as it is listed when opened: the folder itself, then
/// what is in it.
const PROJECT: [&str; 7] = [
    "project",
    "src",
    "logo.png",
    "notes.txt",
    "README.md",
    "tabs.go",
    "unicode.txt",
];

fn main() {
    let temp = std::env::temp_dir().join(format!("orion-ui-test-{}", std::process::id()));
    let root = temp.join("project");
    let docs = temp.join("docs");
    fs::create_dir_all(root.join("src/ui")).unwrap();
    fs::create_dir_all(&docs).unwrap();
    fs::write(docs.join("guide.md"), "# Guide\n").unwrap();
    fs::write(root.join("src/main.rs"), "").unwrap();
    fs::write(
        root.join("README.md"),
        "# Orion\n\n\tindented with a tab\nlast line",
    )
    .unwrap();
    fs::write(root.join("logo.png"), b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR").unwrap();
    let notes: String = (1..=300)
        .map(|n| format!("note {n} {}\n", "lorem ipsum ".repeat(n % 20)))
        .collect();
    fs::write(root.join("notes.txt"), notes).unwrap();
    // The widest line when drawn is the tabbed one, though it has fewer bytes.
    fs::write(
        root.join("tabs.go"),
        format!("{}\n{}end_of_tabs\n", "x".repeat(100), "\t".repeat(40)),
    )
    .unwrap();

    fs::write(root.join("unicode.txt"), "héllo wörld\r\nsecond ✓ line\r\n").unwrap();

    let mut cx = HeadlessAppContext::with_platform(
        gpui_platform::current_platform(true).text_system(),
        Arc::new(()),
        gpui_platform::current_headless_renderer,
    );
    cx.update(orion::init);
    let window = cx
        .open_window(size(px(900.), px(560.)), |_, cx| {
            cx.new(|cx| {
                let mut workspace = Workspace::new(cx);
                // Test the in-window menu on every platform.
                workspace.set_in_window_menu(true, cx);
                // Delete for real instead of filling the Trash with test files.
                workspace.set_trash(|path| {
                    if path.is_dir() {
                        fs::remove_dir_all(path)
                    } else {
                        fs::remove_file(path)
                    }
                });
                workspace
            })
        })
        .unwrap();
    let mut ui = Ui { cx, window };
    ui.screenshot("1-empty");

    // "Open Folder" is reachable from the button, the shortcut and the menu.
    ui.click(130., 91.);
    assert_eq!(ui.pickers_shown(), [Picker::OpenFolder], "button");

    ui.key(shortcut('o'));
    assert_eq!(ui.pickers_shown(), [Picker::OpenFolder; 2], "shortcut");

    // On macOS the application menu comes first, so "File" is second.
    let (file_menu, file_title_x, edit_title_x) = if cfg!(target_os = "macos") {
        (1, 72., 111.)
    } else {
        (0, 20., 58.)
    };
    ui.click(file_title_x, layout::MENU_BAR_CENTER_Y);
    assert_eq!(ui.open_menu(), Some(file_menu));
    ui.screenshot("2-file-menu");

    // Each item of the File menu shows its own system picker. Saving works
    // with nothing open, too.
    let items = [
        (44., Picker::OpenFolder),
        (73., Picker::AddFolders),
        (110., Picker::OpenWorkspace),
        // Save Workspace has no file to save to yet, so it asks for one.
        (139., Picker::SaveWorkspace),
        (168., Picker::SaveWorkspace),
    ];
    for (y, picker) in items {
        if ui.open_menu().is_none() {
            ui.click(file_title_x, layout::MENU_BAR_CENTER_Y);
        }
        ui.click(file_title_x + 20., y);
        assert_eq!(ui.pickers_shown().last(), Some(&picker));
        assert_eq!(ui.open_menu(), None);
    }
    assert_eq!(ui.pickers_shown().len(), 7);

    // Opening a folder lists its top level, folders first.
    ui.workspace(|workspace, window, cx| workspace.open_folders(vec![root.clone()], window, cx));
    assert_eq!(ui.rows(), PROJECT);

    // Clicking a folder expands it; clicking again collapses it.
    let first_row = layout::row_center_y(1, true);
    ui.click(60., first_row);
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
    ui.screenshot("3-expanded");
    ui.click(60., first_row);
    assert_eq!(ui.rows(), PROJECT);

    // Clicking a menu title drops the menu down; clicking away closes it
    // without the click reaching the tree underneath.
    ui.click(20., layout::MENU_BAR_CENTER_Y);
    assert_eq!(ui.open_menu(), Some(0));
    ui.screenshot("4-menu-over-tree");
    ui.click(60., first_row);
    assert_eq!(ui.open_menu(), None);
    assert_eq!(ui.rows(), PROJECT);

    // Clicking a text file shows its lines.
    assert_eq!(ui.file(), None);
    ui.click(60., layout::row_center_y(4, true));
    assert_eq!(
        ui.file().as_deref(),
        Some("README.md: # Orion||\tindented with a tab|last line")
    );
    ui.screenshot("5-text-file");

    // A binary file is not shown, and says so.
    ui.click(60., layout::row_center_y(2, true));
    assert_eq!(ui.file().as_deref(), Some("logo.png: binary"));
    ui.screenshot("6-binary-file");

    // A long file scrolls down and sideways.
    ui.click(60., layout::row_center_y(3, true));
    assert!(ui.file().unwrap().starts_with("notes.txt: note 1 lorem"));
    ui.screenshot("7-long-file");
    ui.scroll(600., 300., 0., -2000.);
    ui.screenshot("8-long-file-scrolled-down");
    ui.scroll(600., 300., -300., 0.);
    ui.screenshot("8b-long-file-scrolled-sideways");

    // Opening a file again starts at the top left, not where it was scrolled.
    ui.click(60., layout::row_center_y(3, true));
    ui.screenshot("9-long-file-reopened");

    // The sideways scroll reaches the end of the widest line.
    ui.click(60., layout::row_center_y(5, true));
    ui.scroll(600., 300., -5000., 0.);
    ui.screenshot("10-tabbed-file-scrolled-right");

    // Nothing is selected to begin with, so copying does nothing.
    ui.click(60., layout::row_center_y(4, true));
    assert_eq!(ui.copy(), None);

    // Dragging along a line selects it; the copy has the real tab in it.
    ui.drag((TEXT_LEFT + 1., line_y(2)), (880., line_y(2)));
    assert_eq!(ui.copy().as_deref(), Some("\tindented with a tab"));
    ui.screenshot("11-line-selected");

    // Edit > Copy in the menu copies the selection too; clicking in the menu
    // does not disturb it.
    ui.clear_clipboard();
    ui.click(edit_title_x, layout::MENU_BAR_CENTER_Y);
    ui.screenshot("11b-edit-menu");
    ui.click(edit_title_x + 20., 44.);
    assert_eq!(ui.clipboard().as_deref(), Some("\tindented with a tab"));

    // Dragging across lines, and past the end of the text, selects it all.
    ui.drag((TEXT_LEFT + 1., line_y(0)), (880., 500.));
    assert_eq!(
        ui.copy().as_deref(),
        Some("# Orion\n\n\tindented with a tab\nlast line")
    );
    ui.screenshot("12-all-lines-selected");

    // Dragging backwards and out of the text area selects just the same.
    ui.drag((880., line_y(3)), (100., line_y(2)));
    assert_eq!(
        ui.copy().as_deref(),
        Some("\tindented with a tab\nlast line")
    );

    // A plain click clears the selection.
    ui.click(TEXT_LEFT + 1., line_y(0));
    assert_eq!(ui.copy(), None);

    // Shift+click extends from the last click.
    ui.shift_click(TEXT_LEFT + 1., line_y(1));
    assert_eq!(ui.copy().as_deref(), Some("# Orion\n"));

    // Select All takes the whole file.
    ui.key(shortcut('a'));
    assert_eq!(
        ui.copy().as_deref(),
        Some("# Orion\n\n\tindented with a tab\nlast line")
    );

    // Multi-byte characters and Windows line endings: from after "hé" on the
    // first line to after "second" on the next.
    ui.click(60., layout::row_center_y(6, true));
    ui.drag(
        (TEXT_LEFT + 2. * CHAR, line_y(0)),
        (TEXT_LEFT + 6. * CHAR, line_y(1)),
    );
    assert_eq!(ui.copy().as_deref(), Some("llo wörld\r\nsecond"));
    ui.screenshot("13-unicode-selected");

    // In text scrolled sideways, the selection is still what is under the
    // mouse: characters 44 to 49 of line 10 are the word "lorem".
    ui.click(60., layout::row_center_y(3, true));
    ui.scroll(600., 300., -300., 0.);
    // Three-digit line numbers make the gutter two characters wider.
    let left = TEXT_LEFT + 16. - 300.;
    ui.drag(
        (left + 44. * CHAR, line_y(9)),
        (left + 49. * CHAR, line_y(9)),
    );
    assert_eq!(ui.copy().as_deref(), Some("lorem"));
    ui.screenshot("14-selected-after-scrolling-sideways");

    // Opening another file leaves nothing selected.
    ui.click(60., layout::row_center_y(4, true));
    assert_eq!(ui.copy(), None);

    // A second folder is added under the first; one that is open already
    // is not added again.
    ui.workspace(|workspace, window, cx| {
        workspace.add_folders(vec![docs.clone(), root.clone()], window, cx)
    });
    let both: Vec<&str> = PROJECT.into_iter().chain(["docs", "guide.md"]).collect();
    assert_eq!(ui.rows(), both);
    // Adding a folder keeps the open file.
    assert!(ui.file().unwrap().starts_with("README.md"));
    ui.screenshot("15-two-folders");

    // Saving the workspace adds the extension to the name that was chosen.
    let saved = temp.join("team.orion-workspace");
    ui.workspace(|workspace, window, cx| workspace.save_workspace(temp.join("team"), window, cx))
        .unwrap();
    assert!(saved.is_file());
    assert_eq!(ui.workspace_file(), Some(saved.clone()));
    ui.screenshot("16-workspace-saved");

    // Opening a single folder replaces the workspace…
    ui.workspace(|workspace, window, cx| workspace.open_folders(vec![docs.clone()], window, cx));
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
    ui.screenshot("17-missing-folder");

    // ---- The context menu of the tree ----
    fs::create_dir_all(&docs).unwrap();
    fs::write(docs.join("guide.md"), "# Guide\n").unwrap();
    ui.workspace(|workspace, window, cx| workspace.open_folders(vec![root.clone()], window, cx));
    assert_eq!(ui.rows(), PROJECT);
    let reveal = TreeCommand::Reveal.label();

    // A file offers Rename, Delete, Copy Path and Reveal.
    ui.click_row("README.md");
    let at = ui.right_click_row("README.md");
    assert_eq!(
        ui.context_menu().unwrap(),
        ["Rename…", "Delete", "-", "Copy Path", reveal]
    );
    ui.screenshot("18-file-context-menu");

    // Copy Path puts the full path on the clipboard and closes the menu.
    ui.clear_clipboard();
    ui.click_context_item(at, 2, 1);
    assert_eq!(ui.context_menu(), None);
    assert_eq!(
        ui.clipboard(),
        Some(root.join("README.md").to_string_lossy().into_owned())
    );

    // A click elsewhere closes the menu without reaching what is under it.
    ui.right_click_row("README.md");
    ui.click_row("src");
    assert_eq!(ui.context_menu(), None);
    assert_eq!(ui.rows(), PROJECT);

    // Rename shows a field holding the current name. Typing edits it, with
    // the arrow keys, Home and End moving the caret.
    let at = ui.right_click_row("README.md");
    ui.click_context_item(at, 0, 0);
    assert_eq!(ui.name_input(), Some(("README.md".into(), None)));
    ui.type_text("x");
    ui.key("home");
    ui.type_text("é");
    ui.key("right");
    ui.key("backspace");
    assert_eq!(ui.name_input(), Some(("éEADME.mdx".into(), None)));
    ui.screenshot("19-renaming");
    // Select All does not reach the file view while a name is being typed.
    ui.key(shortcut('a'));
    ui.key("enter");
    assert_eq!(ui.name_input(), None);
    assert!(root.join("éEADME.mdx").is_file());
    assert!(!root.join("README.md").exists());
    assert!(ui.rows().contains(&"éEADME.mdx".to_string()));
    // The file that was open is still open, under its new name, and nothing
    // in it got selected.
    assert!(ui.file().unwrap().starts_with("éEADME.mdx: # Orion"));
    assert_eq!(ui.copy(), None);

    // A name that is taken is refused, and says so; Escape gives up.
    let at = ui.right_click_row("notes.txt");
    ui.click_context_item(at, 0, 0);
    for _ in 0.."notes.txt".len() {
        ui.key("backspace");
    }
    ui.key("enter");
    assert_eq!(
        ui.name_input(),
        Some(("".into(), Some("Type a name.".into())))
    );
    ui.type_text("logo.png");
    ui.key("enter");
    assert_eq!(
        ui.name_input(),
        Some(("logo.png".into(), Some("“logo.png” already exists.".into())))
    );
    ui.screenshot("20-name-taken");
    ui.key("escape");
    assert_eq!(ui.name_input(), None);
    assert!(root.join("notes.txt").is_file());
    assert_eq!(fs::read(root.join("logo.png")).unwrap()[1..4], *b"PNG");

    // A folder offers New File and New Folder too. The new file goes into
    // the folder, which opens, and is shown.
    let at = ui.right_click_row("src");
    assert_eq!(
        ui.context_menu().unwrap(),
        [
            "New File…",
            "New Folder…",
            "-",
            "Rename…",
            "Delete",
            "-",
            "Copy Path",
            reveal
        ]
    );
    ui.click_context_item(at, 0, 0);
    ui.type_text("lib.rs");
    ui.key("enter");
    assert!(root.join("src/lib.rs").is_file());
    let rows = ui.rows();
    let src = rows.iter().position(|row| row == "src").unwrap();
    assert_eq!(rows[src + 1..src + 4], ["ui", "lib.rs", "main.rs"]);
    assert_eq!(ui.file().as_deref(), Some("lib.rs: "));
    ui.screenshot("21-new-file");

    // A folder of the workspace has no Rename or Delete, but can be removed
    // from the workspace.
    let at = ui.right_click_row("project");
    assert_eq!(
        ui.context_menu().unwrap(),
        [
            "New File…",
            "New Folder…",
            "-",
            "Copy Path",
            reveal,
            "-",
            "Add Folder to Workspace…",
            "Remove Folder from Workspace"
        ]
    );
    ui.click_context_item(at, 1, 0);
    ui.type_text("assets");
    ui.key("enter");
    assert!(root.join("assets").is_dir());
    assert_eq!(ui.rows()[..2], ["project", "assets"]);

    // Delete asks first: until the answer, nothing is deleted.
    let at = ui.right_click_row("logo.png");
    ui.click_context_item(at, 1, 0);
    assert!(root.join("logo.png").is_file());

    // Once confirmed, the file goes, and so does its row. Deleting the
    // folder that holds the open file closes that file.
    ui.workspace(|workspace, window, cx| workspace.delete(root.join("logo.png"), window, cx));
    assert!(!root.join("logo.png").exists());
    assert!(!ui.rows().contains(&"logo.png".to_string()));
    assert_eq!(ui.file().as_deref(), Some("lib.rs: "));
    ui.workspace(|workspace, window, cx| workspace.delete(root.join("src"), window, cx));
    assert!(!root.join("src").exists());
    assert!(!ui.rows().contains(&"src".to_string()));
    assert_eq!(ui.file(), None);

    // The empty part of the sidebar offers adding a folder.
    ui.right_click(100., 550.);
    assert_eq!(ui.context_menu().unwrap(), ["Add Folder to Workspace…"]);
    ui.screenshot("22-menu-at-the-bottom");
    let shown = ui.pickers_shown().len();
    // Opened this low, the menu is moved up to fit in the window, so its
    // item is above where the mouse was.
    ui.click(120., 536.);
    assert_eq!(ui.pickers_shown().len(), shown + 1);
    assert_eq!(ui.pickers_shown().last(), Some(&Picker::AddFolders));

    // Save Workspace writes to the open workspace file without asking.
    let saved = temp.join("team.orion-workspace");
    ui.workspace(|workspace, window, cx| workspace.save_workspace(saved.clone(), window, cx))
        .unwrap();
    ui.workspace(|workspace, window, cx| workspace.add_folders(vec![docs.clone()], window, cx));
    assert!(!fs::read_to_string(&saved).unwrap().contains("docs"));
    let shown = ui.pickers_shown().len();
    ui.key(shortcut('s'));
    assert!(fs::read_to_string(&saved).unwrap().contains("docs"));
    assert_eq!(ui.pickers_shown().len(), shown);

    // Removing a folder from the workspace takes it out of the tree and
    // leaves it alone on disk.
    let at = ui.right_click_row("docs");
    ui.click_context_item(at, 5, 2);
    assert!(!ui.rows().contains(&"docs".to_string()));
    assert_eq!(ui.rows()[0], "project");
    assert!(docs.join("guide.md").is_file());
    ui.key(shortcut('s'));
    assert!(!fs::read_to_string(&saved).unwrap().contains("docs"));
    ui.screenshot("23-folder-removed");

    fs::remove_dir_all(&temp).unwrap();
    println!("ui test passed");
}
