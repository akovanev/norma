//! What every scenario uses: a headless window with the app in it, a folder
//! of files to work on, and ways to click, type and look at the result.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

use gpui::{
    ClipboardItem, Context, HeadlessAppContext, Keystroke, Modifiers, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, PlatformInput, ScrollDelta, ScrollEvent, Window, WindowHandle,
    point, prelude::*, px, size,
};
use orion::ui::{
    editor::{AUTO_SAVE_DELAY, Content, Editor},
    layout,
    tree_actions::TreeCommand,
    workspace::{Picker, Workspace},
};

pub struct Ui {
    pub cx: HeadlessAppContext,
    pub window: WindowHandle<Workspace>,
    /// A folder for the scenario's files, removed when the scenario ends.
    pub temp: PathBuf,
    /// Prefix of the screenshots this scenario saves.
    name: &'static str,
}

impl Ui {
    /// A window with nothing open, as the app starts, for the scenario
    /// called `name`.
    pub fn new(name: &'static str) -> Self {
        let temp = std::env::temp_dir().join(format!("orion-ui-{name}-{}", std::process::id()));
        fs::create_dir_all(&temp).unwrap();
        // Symbolic links in the path would make it differ from what the app
        // reports back.
        let temp = fs::canonicalize(temp).unwrap();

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
                    // Delete for real instead of filling the Trash with test
                    // files.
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
        Self {
            cx,
            window,
            temp,
            name,
        }
    }

    /// Makes the folder `project` in the scenario's folder, holding the
    /// files most scenarios use, and returns its path.
    pub fn project(&self) -> PathBuf {
        let root = self.temp.join("project");
        fs::create_dir_all(root.join("src/ui")).unwrap();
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
        // The widest line when drawn is the tabbed one, though it has fewer
        // bytes.
        fs::write(
            root.join("tabs.go"),
            format!("{}\n{}end_of_tabs\n", "x".repeat(100), "\t".repeat(40)),
        )
        .unwrap();
        fs::write(root.join("unicode.txt"), "héllo wörld\r\nsecond ✓ line\r\n").unwrap();
        root
    }

    /// Makes the folder `docs` in the scenario's folder, with one file.
    pub fn docs(&self) -> PathBuf {
        let docs = self.temp.join("docs");
        fs::create_dir_all(&docs).unwrap();
        fs::write(docs.join("guide.md"), "# Guide\n").unwrap();
        docs
    }

    /// Runs pending work and draws a frame, so layout is up to date for
    /// hit-testing and screenshots.
    pub fn draw(&mut self) {
        self.cx.run_until_parked();
        self.cx
            .update_window(self.window.into(), |_, window, cx| {
                window.draw(cx).clear(cx)
            })
            .unwrap();
    }

    pub fn send(&mut self, event: PlatformInput) {
        self.draw();
        self.cx
            .update_window(self.window.into(), |_, window, cx| {
                window.dispatch_event(event, cx);
            })
            .unwrap();
        self.draw();
    }

    pub fn right_click(&mut self, x: f32, y: f32) {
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
    pub fn right_click_row(&mut self, name: &str) -> (f32, f32) {
        let at = (60., self.row_y(name));
        self.right_click(at.0, at.1);
        at
    }

    /// Clicks item `index` of a context menu opened at `at`, given how many
    /// dividing lines are above the item.
    pub fn click_context_item(&mut self, at: (f32, f32), index: usize, dividers_above: usize) {
        let y = at.1 + 5. + 29. * index as f32 + 9. * dividers_above as f32 + 14.;
        self.click(at.0 + 20., y);
    }

    /// The labels of the open context menu, with "-" for dividing lines.
    pub fn context_menu(&mut self) -> Option<Vec<&'static str>> {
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
    pub fn click_row(&mut self, name: &str) {
        let y = self.row_y(name);
        self.click(60., y);
    }

    pub fn row_y(&mut self, name: &str) -> f32 {
        let index = self
            .rows()
            .iter()
            .position(|row| row == name)
            .unwrap_or_else(|| panic!("no row called {name}"));
        layout::row_center_y(index, true)
    }

    /// Types `text` one key at a time.
    pub fn type_text(&mut self, text: &str) {
        for character in text.chars() {
            let key = match character {
                ' ' => "space".to_string(),
                // A minus sign separates the parts of a keystroke.
                '-' => "minus".to_string(),
                capital if capital.is_ascii_uppercase() => {
                    format!("shift-{}", capital.to_ascii_lowercase())
                }
                other => other.to_string(),
            };
            // Keystrokes are parsed from text that lives forever.
            self.key(Box::leak(key.into_boxed_str()));
        }
    }

    /// The name being typed in the sidebar and what is said to be wrong
    /// with it, if the name field is showing.
    pub fn name_input(&mut self) -> Option<(String, Option<String>)> {
        self.workspace(|workspace, _, _| {
            workspace
                .name_input()
                .map(|input| (input.field.text().to_string(), input.error.clone()))
        })
    }

    pub fn mouse_down(&mut self, x: f32, y: f32, shift: bool) {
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

    pub fn mouse_up(&mut self, x: f32, y: f32) {
        self.send(PlatformInput::MouseUp(MouseUpEvent {
            button: MouseButton::Left,
            position: point(px(x), px(y)),
            modifiers: Modifiers::default(),
            click_count: 1,
        }));
    }

    pub fn click(&mut self, x: f32, y: f32) {
        self.mouse_down(x, y, false);
        self.mouse_up(x, y);
    }

    pub fn shift_click(&mut self, x: f32, y: f32) {
        self.mouse_down(x, y, true);
        self.mouse_up(x, y);
    }

    /// Presses the mouse at `from`, moves it to `to` in two steps and
    /// releases it there.
    pub fn drag(&mut self, from: (f32, f32), to: (f32, f32)) {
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

    pub fn key(&mut self, keystroke: &'static str) {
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
    pub fn copy(&mut self) -> Option<String> {
        self.clear_clipboard();
        self.key(shortcut('c'));
        self.clipboard()
    }

    pub fn clear_clipboard(&mut self) {
        self.cx
            .update(|cx| cx.write_to_clipboard(ClipboardItem::new_string(String::new())));
    }

    pub fn clipboard(&mut self) -> Option<String> {
        self.draw();
        self.cx
            .update(|cx| cx.read_from_clipboard())
            .and_then(|item| item.text())
            .filter(|text| !text.is_empty())
    }

    pub fn screenshot(&mut self, name: &str) {
        let Some(dir) = std::env::var_os("ORION_SCREENSHOTS") else {
            return;
        };
        let name = format!("{}-{name}", self.name);
        self.draw();
        match self.cx.capture_screenshot(self.window.into()) {
            Ok(image) => image
                .save(PathBuf::from(dir).join(format!("{name}.png")))
                .unwrap(),
            Err(error) => eprintln!("no screenshot for {name}: {error}"),
        }
    }

    pub fn rows(&mut self) -> Vec<String> {
        let window = self.window;
        self.cx.update(|cx| {
            let rows = window.read(cx).unwrap().tree().rows();
            rows.iter().map(|row| row.name.to_string()).collect()
        })
    }

    /// The system pickers the app has shown so far.
    pub fn pickers_shown(&mut self) -> Vec<Picker> {
        self.workspace(|workspace, _, _| workspace.pickers_shown().to_vec())
    }

    /// Calls a method of the workspace, as the app does once a system picker
    /// has returned a path.
    pub fn workspace<R>(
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
    pub fn workspace_file(&mut self) -> Option<PathBuf> {
        self.workspace(|workspace, _, _| workspace.workspace_file().map(PathBuf::from))
    }

    pub fn scroll(&mut self, x: f32, y: f32, delta_x: f32, delta_y: f32) {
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
    pub fn file(&mut self) -> Option<String> {
        self.editor(|editor, _, _| {
            let file = editor.file()?;
            let content = match &file.content {
                Content::Loading => "loading".to_string(),
                Content::Text(buffer) => (0..buffer.line_count())
                    .map(|index| buffer.line(index))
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

    /// The lines of the open file.
    pub fn lines(&mut self) -> Vec<String> {
        self.editor(|editor, _, _| {
            let buffer = editor.file().unwrap().buffer().unwrap();
            (0..buffer.line_count())
                .map(|index| buffer.line(index).to_string())
                .collect()
        })
    }

    /// Where the caret is: 0-based line and byte offset in it.
    pub fn caret(&mut self) -> (usize, usize) {
        self.editor(|editor, _, _| {
            let head = editor.file().unwrap().selection.head;
            (head.line, head.offset)
        })
    }

    /// The names of the open files, in the order of their tabs.
    pub fn tabs(&mut self) -> Vec<String> {
        self.editor(|editor, _, _| {
            let name = |path: &Path| path.file_name().unwrap().to_string_lossy().into_owned();
            editor.files().iter().map(|file| name(&file.path)).collect()
        })
    }

    /// Left, right and vertical centre of the tab at `index`, in the window.
    pub fn tab(&mut self, index: usize) -> (f32, f32, f32) {
        self.editor(|editor, _, _| {
            let bounds = editor.tab_bounds(index).expect("no such tab");
            (
                f32::from(bounds.left()),
                f32::from(bounds.right()),
                f32::from(bounds.center().y),
            )
        })
    }

    /// Clicks the name on the tab at `index`, which shows its file.
    pub fn click_tab(&mut self, index: usize) {
        let (left, _, y) = self.tab(index);
        self.click(left + 16., y);
    }

    /// Clicks the × of the tab at `index`, which closes its file.
    pub fn close_tab(&mut self, index: usize) {
        let (_, right, y) = self.tab(index);
        self.click(right - 14., y);
    }

    /// Lets enough time pass without a change for changes to be saved.
    pub fn wait_for_auto_save(&mut self) {
        self.draw();
        self.cx.advance_clock(AUTO_SAVE_DELAY * 2);
        self.draw();
    }

    /// Whether the file at `path` has unsaved changes.
    pub fn is_dirty(&mut self, path: &Path) -> bool {
        let path = path.to_path_buf();
        self.editor(move |editor, _, _| editor.is_dirty(&path))
    }

    /// Calls a method of the editor.
    pub fn editor<R>(
        &mut self,
        update: impl FnOnce(&mut Editor, &mut Window, &mut Context<Editor>) -> R,
    ) -> R {
        self.workspace(|workspace, window, cx| {
            workspace
                .editor()
                .clone()
                .update(cx, |editor, cx| update(editor, window, cx))
        })
    }

    /// Opens `folders` in place of what is open, as Open Folder… does once
    /// the system picker has returned.
    pub fn open_folders(&mut self, folders: &[&Path]) {
        let folders: Vec<PathBuf> = folders.iter().map(|folder| folder.to_path_buf()).collect();
        self.workspace(|workspace, window, cx| workspace.open_folders(folders, window, cx));
    }

    pub fn open_menu(&mut self) -> Option<usize> {
        let window = self.window;
        self.cx.update(|cx| window.read(cx).unwrap().open_menu())
    }
}

/// The shortcut for `key` with the platform's main modifier key.
pub fn shortcut(key: char) -> &'static str {
    match (key, cfg!(target_os = "macos")) {
        ('o', true) => "cmd-o",
        ('o', false) => "ctrl-o",
        ('c', true) => "cmd-c",
        ('c', false) => "ctrl-c",
        ('a', true) => "cmd-a",
        ('a', false) => "ctrl-a",
        ('s', true) => "cmd-s",
        ('s', false) => "ctrl-s",
        ('w', true) => "cmd-w",
        ('w', false) => "ctrl-w",
        ('z', true) => "cmd-z",
        ('z', false) => "ctrl-z",
        ('Z', true) => "cmd-shift-z",
        ('Z', false) => "ctrl-y",
        ('x', true) => "cmd-x",
        ('x', false) => "ctrl-x",
        ('v', true) => "cmd-v",
        ('v', false) => "ctrl-v",
        _ => panic!("no shortcut for {key}"),
    }
}

/// Left edge of the text in the file view, for a file with fewer than ten
/// lines: sidebar, then the line-number gutter.
pub const TEXT_LEFT: f32 = layout::SIDEBAR_WIDTH + 36.;
/// Width of one character of the code font.
pub const CHAR: f32 = 7.83;

/// Vertical centre of line `index` (0-based) in the file view, unscrolled:
/// under the menu bar and the row of tabs.
pub fn line_y(index: usize) -> f32 {
    28. + 30. + 20. * index as f32 + 10.
}

/// The test folder as it is listed when opened: the folder itself, then
/// what is in it.
pub const PROJECT: [&str; 7] = [
    "project",
    "src",
    "logo.png",
    "notes.txt",
    "README.md",
    "tabs.go",
    "unicode.txt",
];

impl Drop for Ui {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.temp).ok();
    }
}

/// On macOS the application menu comes first in the in-window menu bar, so
/// "File" and "Edit" are further along. Gives the index of the File menu and
/// where to click the File and Edit titles.
pub fn menu_titles() -> (usize, f32, f32) {
    if cfg!(target_os = "macos") {
        (1, 72., 111.)
    } else {
        (0, 20., 58.)
    }
}
