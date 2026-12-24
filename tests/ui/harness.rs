//! What every scenario uses: a headless window with the app in it, a folder
//! of files to work on, and ways to click, type and look at the result.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

use gpui::{
    AnyWindowHandle, ClipboardItem, Context, HeadlessAppContext, Keystroke, Modifiers, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput, ScrollDelta, ScrollEvent, Window,
    WindowHandle, point, prelude::*, px, size,
};
use norma::model::git::PathState;
use norma::model::settings::ThemeChoice;
use norma::ui::{
    assistant::AssistantPanel,
    editor::{AUTO_SAVE_DELAY, Content, Editor},
    git_view::GitRow,
    layout::{self, RailButton},
    sidebar::Sidebar,
    sides::RailEntry,
    terminal::TerminalPanel,
    tree_actions::TreeCommand,
    workspace::{Picker, Workspace},
};

pub struct Ui {
    pub cx: HeadlessAppContext,
    pub window: WindowHandle<Workspace>,
    /// The window the mouse, the keys and the screenshots go to: the main
    /// one, or the Settings window after [`Ui::aim_at_settings`].
    target: AnyWindowHandle,
    /// A folder for the scenario's files, removed when the scenario ends.
    pub temp: PathBuf,
    /// Prefix of the screenshots this scenario saves.
    name: &'static str,
    /// Where the list of tasks in the left panel began in the last frame
    /// (`Workspace::tasks_top`), for [`Ui::task_row_y`].
    tasks_top: f32,
}

impl Ui {
    /// A window with nothing open, as the app starts, for the scenario
    /// called `name`, but with the assistant and the list of sessions
    /// hidden: most scenarios were written for the text as wide as that
    /// leaves it, and those of the assistant show it
    /// ([`Ui::toggle_assistant`]). The app itself has nothing that hides
    /// the assistant.
    pub fn new(name: &'static str) -> Self {
        Self::open(name, false, (WINDOW_WIDTH, WINDOW_HEIGHT))
    }

    /// A window with nothing open, exactly as the app starts: the
    /// sessions and the assistant shown.
    pub fn as_started(name: &'static str) -> Self {
        Self::open(name, true, (WINDOW_WIDTH, WINDOW_HEIGHT))
    }

    /// The same in a window `width` by `height`: one with room for every
    /// part at the width it starts with.
    pub fn as_started_in(name: &'static str, width: f32, height: f32) -> Self {
        Self::open(name, true, (width, height))
    }

    fn open(name: &'static str, with_assistant: bool, window_size: (f32, f32)) -> Self {
        let temp = std::env::temp_dir().join(format!("norma-ui-{name}-{}", std::process::id()));
        fs::create_dir_all(&temp).unwrap();
        // Symbolic links in the path would make it differ from what the app
        // reports back.
        let temp = fs::canonicalize(temp).unwrap();

        let mut cx = HeadlessAppContext::with_platform(
            gpui_platform::current_platform(true).text_system(),
            // The icons, as `main.rs` gives them to the app.
            Arc::new(norma::ui::icons::Assets),
            gpui_platform::current_headless_renderer,
        );
        cx.update(norma::init);
        let window = cx
            .open_window(size(px(window_size.0), px(window_size.1)), |window, cx| {
                cx.new(|cx| {
                    let mut workspace = Workspace::new(window, cx);
                    // Test the in-window menu on every platform.
                    workspace.set_in_window_menu(true, cx);
                    // The same colours whatever the system is set to.
                    workspace.set_theme(ThemeChoice::Dark, cx);
                    if !with_assistant {
                        workspace
                            .assistant()
                            .update(cx, |assistant, cx| assistant.hide(window, cx));
                        workspace.toggle_sessions(window, cx);
                        // As wide as it was drawn when those scenarios
                        // were written; `assistant::parts` sees the width
                        // it starts at.
                        workspace.set_assistant_width(Some(ASSISTANT_WIDTH), cx);
                    }
                    // Delete for real instead of filling the Trash with test
                    // files.
                    workspace.sidebar().update(cx, |sidebar, _| {
                        sidebar.set_trash(|path| {
                            if path.is_dir() {
                                fs::remove_dir_all(path)
                            } else {
                                fs::remove_file(path)
                            }
                        })
                    });
                    workspace
                })
            })
            .unwrap();
        Self {
            cx,
            window,
            target: window.into(),
            temp,
            name,
            tasks_top: 0.,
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
            "# Norma\n\n\tindented with a tab\nlast line",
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

    /// Makes the folder `code` in the scenario's folder, with a file in
    /// each language that is coloured, and returns its path.
    pub fn code(&self) -> PathBuf {
        let code = self.temp.join("code");
        fs::create_dir_all(&code).unwrap();
        fs::write(
            code.join("app.py"),
            "import os\nfrom typing import List\n\n\n@dataclass\nclass Greeter(Base):\n    \"\"\"Says hello.\n\n    Twice, if asked.\n    \"\"\"\n\n    LIMIT = 0x1f\n\n    def greet(self, name: str, times=2) -> List[str]:\n        # One line each.\n        if not name:\n            return []\n        return [f\"hello {name}\" for _ in range(times)]\n",
        )
        .unwrap();
        fs::write(
            code.join("app.js"),
            "import { readFile } from 'node:fs';\n\n/* Counts the words\n   in a file. */\nexport async function count(path, limit = 10) {\n\tconst text = await readFile(path, \"utf8\");\n\tconst words = text.split(/\\s+/g).filter(Boolean);\n\tif (words.length / 2 > limit) {\n\t\tconsole.log(`many: ${words.length} in\n${path}`);\n\t}\n\treturn new Map([[path, words.length]]); // done\n}\n",
        )
        .unwrap();
        fs::write(
            code.join("shapes.ts"),
            "export interface Shape {\n  readonly name: string;\n  area(): number;\n}\n\ntype Id = number | undefined;\n\nexport class Circle implements Shape {\n  readonly name = \"circle\";\n  constructor(private radius: number) {}\n  area(): number {\n    return Math.PI * this.radius ** 2;\n  }\n}\n\nconst shapes: Array<Shape> = [new Circle(1.5)];\n",
        )
        .unwrap();
        fs::write(
            code.join("package.json"),
            "{\n  \"name\": \"norma\",\n  \"version\": \"0.1.0\",\n  \"private\": true,\n  \"retries\": -3,\n  \"tags\": [\"editor\", null, 1.5e3],\n  // Not strictly JSON.\n  \"scripts\": { \"test\": \"cargo test\" }\n}\n",
        )
        .unwrap();
        fs::write(
            code.join("index.html"),
            "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n  <!-- The page\n       of the app. -->\n  <title>Norma &amp; friends</title>\n  <style>\n    body { margin: 0; color: #ccc; /* grey */ }\n  </style>\n  <script>\n    const greet = (name) => `hello ${name}`;\n    document.title = greet('you'); // set\n  </script>\n</head>\n<body class=main data-x='1'>\n  <a href=\"docs.html\"\n     title=\"The docs\">Docs</a><br/>\n</body>\n</html>\n",
        )
        .unwrap();
        fs::write(
            code.join("lib.rs"),
            "//! Shapes.\nuse std::fmt;\n\n/* A shape /* with\n   an area */ and a name. */\n#[derive(Debug, Clone)]\npub struct Circle<'a> {\n    name: &'a str,\n    radius: f64,\n}\n\nimpl<'a> Circle<'a> {\n    pub fn area(&self) -> f64 {\n        let label = r#\"a \"round\" one\nthat runs on\"#;\n        println!(\"{label}: {}\", self.name);\n        3.14_f64 * self.radius.powi(2)\n    }\n}\n\nfn main() {\n    let c = Circle { name: \"c\", radius: 1.5 };\n    for i in 0..10 { if i > 'a' as u32 { break; } }\n}\n",
        )
        .unwrap();
        fs::write(
            code.join("Program.cs"),
            "using System;\n\nnamespace Shapes\n{\n    /* A circle,\n       which is round. */\n    public class Circle : IShape\n    {\n        private readonly double _radius = 1.5;\n\n        public double Area() => Math.PI * _radius * _radius;\n\n        public override string ToString()\n        {\n            var text = @\"a \"\"round\"\" one\nthat runs on\";\n            return $\"{text}: {Area():F2}\";\n        }\n    }\n}\n",
        )
        .unwrap();
        fs::write(
            code.join("server.go"),
            "// Package shapes draws shapes.\npackage shapes\n\nimport (\n\t\"fmt\"\n\t\"net/http\"\n)\n\n/* A circle,\n   which is round. */\ntype Circle struct {\n\tName   string  `json:\"name\"`\n\tRadius float64 `json:\"radius\"`\n}\n\nconst usage = `a \"round\" one\nthat runs on`\n\nfunc (c *Circle) Area() float64 {\n\treturn 3.14 * c.Radius * c.Radius\n}\n\nfunc serve(w http.ResponseWriter, r *http.Request) {\n\tfor i, b := range []byte(usage) {\n\t\tif b == '\\n' || i > 0x1F {\n\t\t\tbreak\n\t\t}\n\t}\n\tc := &Circle{Name: \"c\", Radius: 1.5e-1}\n\tfmt.Fprintln(w, len(c.Name), c.Area(), nil)\n}\n",
        )
        .unwrap();
        fs::write(
            code.join("notes.md"),
            "# Notes\n\nSome *emphasis*, some **strong words** and `code`, in a snake_case_name.\n\n- [x] a [link](https://example.com) and <https://example.org>\n- [ ] plain https://example.net too\n1. numbered\n\n> quoted text\n\n```sh\n# not a heading\ncargo run\n```\n\n<!-- hidden\n     comment -->\n---\n## Second heading\n",
        )
        .unwrap();
        code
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
        let drawn = self
            .cx
            .update_window(self.target, |_, window, cx| window.draw(cx).clear(cx));
        // The Settings window may just have been closed.
        if drawn.is_err() {
            assert_ne!(self.target, self.window.into(), "the main window is gone");
            self.aim_at_main();
            self.draw();
            return;
        }
        if let Ok(top) = self.cx.update_window(self.window.into(), |_, window, cx| {
            let workspace = window.root::<Workspace>().unwrap().unwrap();
            workspace.read(cx).tasks_top()
        }) {
            self.tasks_top = top;
        }
    }

    /// Where the list of tasks in the left panel begins, as last drawn.
    pub fn tasks_top(&self) -> f32 {
        self.tasks_top
    }

    /// Vertical centre of the row of tasks at `index`, unscrolled, as last
    /// drawn: under the head of the left panel, which is taller while a
    /// project's chips are there.
    pub fn task_row_y(&self, index: usize) -> f32 {
        layout::issue_row_center_y(index, self.tasks_top)
    }

    /// Shows the tasks in the left panel: the sessions shown, if hidden,
    /// and Tasks clicked on the switch; and hides the sidebar at the
    /// right, so the editor is about as wide as it was when the tasks were
    /// a view of the sidebar.
    pub fn show_tasks(&mut self) {
        if !self.workspace(|workspace, _, _| workspace.sessions_are_open()) {
            self.workspace(|workspace, window, cx| workspace.toggle_sessions(window, cx));
        }
        if self.workspace(|workspace, _, _| workspace.sidebar_is_open()) {
            self.workspace(|workspace, window, cx| workspace.toggle_sidebar(window, cx));
        }
        let (x, y) = self
            .workspace(|workspace, _, _| workspace.project_spot("list-tasks"))
            .expect("the switch is drawn");
        self.click(x, y);
        assert_eq!(
            self.workspace(|workspace, _, _| workspace.left_list()),
            norma::ui::tasks_pane::LeftList::Tasks
        );
    }

    /// From now on the mouse, the keys and the screenshots are for the
    /// Settings window, which has to be open.
    pub fn aim_at_settings(&mut self) {
        self.target = self.settings_window().expect("the Settings window");
        self.draw();
    }

    /// From now on they are for the main window again.
    pub fn aim_at_main(&mut self) {
        self.target = self.window.into();
        self.draw();
    }

    /// The Settings window, if it is open.
    pub fn settings_window(&mut self) -> Option<AnyWindowHandle> {
        self.workspace(|workspace, _, cx| workspace.settings_window(cx))
    }

    pub fn send(&mut self, event: PlatformInput) {
        self.draw();
        self.cx
            .update_window(self.target, |_, window, cx| {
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
        let at = (SIDEBAR_LEFT + 60., self.row_y(name));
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
        self.sidebar(|sidebar, _, _| {
            sidebar.context_menu().map(|menu| {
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
        self.click(SIDEBAR_LEFT + 60., y);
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
        self.sidebar(|sidebar, _, _| {
            sidebar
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

    /// Moves the mouse to a place with the left button held down.
    pub fn mouse_move(&mut self, x: f32, y: f32) {
        self.send(PlatformInput::MouseMove(MouseMoveEvent {
            position: point(px(x), px(y)),
            pressed_button: Some(MouseButton::Left),
            modifiers: Modifiers::default(),
        }));
    }

    /// Moves the mouse to a place with no button held down.
    pub fn mouse_move_free(&mut self, x: f32, y: f32) {
        self.send(PlatformInput::MouseMove(MouseMoveEvent {
            position: point(px(x), px(y)),
            pressed_button: None,
            modifiers: Modifiers::default(),
        }));
    }

    /// Drags the tab at index `from` onto the one at index `to`.
    pub fn drag_tab(&mut self, from: usize, to: usize) {
        let (x, y) = self.tab_grip(from);
        let (to_x, _) = self.tab_grip(to);
        self.mouse_down(x, y, false);
        self.mouse_move(x + 20., y);
        self.mouse_move(to_x, y);
        self.mouse_up(to_x, y);
    }

    pub fn click(&mut self, x: f32, y: f32) {
        self.mouse_down(x, y, false);
        self.mouse_up(x, y);
    }

    /// Clicks twice in the same place, the second click counted as such.
    pub fn double_click(&mut self, x: f32, y: f32) {
        self.clicks(x, y, 2);
    }

    /// Clicks three times in the same place, each click counted as such.
    pub fn triple_click(&mut self, x: f32, y: f32) {
        self.clicks(x, y, 3);
    }

    /// Clicks `count` times in the same place, as quickly as the system
    /// counts them as one double or triple click.
    fn clicks(&mut self, x: f32, y: f32, count: usize) {
        for click_count in 1..=count {
            self.press(x, y, click_count);
            self.release(x, y, click_count);
        }
    }

    /// Double clicks at `from`, and with the second press held, moves the
    /// mouse to `to` and releases it there.
    pub fn double_click_drag(&mut self, from: (f32, f32), to: (f32, f32)) {
        self.click(from.0, from.1);
        self.press(from.0, from.1, 2);
        self.mouse_move(to.0, to.1);
        self.release(to.0, to.1, 2);
    }

    fn press(&mut self, x: f32, y: f32, click_count: usize) {
        self.send(PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Left,
            position: point(px(x), px(y)),
            modifiers: Modifiers::default(),
            click_count,
            first_mouse: false,
        }));
    }

    fn release(&mut self, x: f32, y: f32, click_count: usize) {
        self.send(PlatformInput::MouseUp(MouseUpEvent {
            button: MouseButton::Left,
            position: point(px(x), px(y)),
            modifiers: Modifiers::default(),
            click_count,
        }));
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
            .update_window(self.target, |_, window, cx| {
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

    /// Puts `text` on the clipboard, as copying it elsewhere would.
    pub fn copy_text(&mut self, text: &str) {
        self.cx
            .update(|cx| cx.write_to_clipboard(ClipboardItem::new_string(text.to_string())));
    }

    pub fn clear_clipboard(&mut self) {
        self.cx
            .update(|cx| cx.write_to_clipboard(ClipboardItem::new_string(String::new())));
    }

    /// Puts a picture on the clipboard, as a program that copies one
    /// does: the bytes of a file of `format`.
    pub fn copy_picture(&mut self, format: gpui::ImageFormat, bytes: Vec<u8>) {
        let picture = gpui::Image::from_bytes(format, bytes);
        self.cx
            .update(|cx| cx.write_to_clipboard(ClipboardItem::new_image(&picture)));
    }

    pub fn clipboard(&mut self) -> Option<String> {
        self.draw();
        self.cx
            .update(|cx| cx.read_from_clipboard())
            .and_then(|item| item.text())
            .filter(|text| !text.is_empty())
    }

    pub fn screenshot(&mut self, name: &str) {
        let Some(dir) = std::env::var_os("NORMA_SCREENSHOTS") else {
            return;
        };
        let name = format!("{}-{name}", self.name);
        self.draw();
        match self.cx.capture_screenshot(self.target) {
            Ok(image) => image
                .save(PathBuf::from(dir).join(format!("{name}.png")))
                .unwrap(),
            Err(error) => eprintln!("no screenshot for {name}: {error}"),
        }
    }

    /// The window as drawn now, as pixels, to tell whether something moved;
    /// `None` where it can't be captured.
    pub fn pixels(&mut self) -> Option<Vec<u8>> {
        self.draw();
        self.cx
            .capture_screenshot(self.target)
            .ok()
            .map(|image| image.into_raw())
    }

    pub fn rows(&mut self) -> Vec<String> {
        self.sidebar(|sidebar, _, _| {
            let rows = sidebar.tree().rows();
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

    /// Calls a method of the sidebar, which holds the tree of folders.
    pub fn sidebar<R>(
        &mut self,
        update: impl FnOnce(&mut Sidebar, &mut Window, &mut Context<Sidebar>) -> R,
    ) -> R {
        self.workspace(|workspace, window, cx| {
            workspace
                .sidebar()
                .clone()
                .update(cx, |sidebar, cx| update(sidebar, window, cx))
        })
    }

    /// The name of the selected row of the tree, if one is selected.
    pub fn selected_row(&mut self) -> Option<String> {
        self.sidebar(|sidebar, _, _| {
            sidebar
                .selected()
                .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
        })
    }

    /// The workspace file that is open, if any.
    pub fn workspace_file(&mut self) -> Option<PathBuf> {
        self.workspace(|workspace, _, _| workspace.workspace_file().map(PathBuf::from))
    }

    pub fn scroll(&mut self, x: f32, y: f32, delta_x: f32, delta_y: f32) {
        self.scroll_with(
            x,
            y,
            ScrollDelta::Pixels(point(px(delta_x), px(delta_y))),
            Modifiers::default(),
        );
    }

    /// Scrolls by `delta` at (`x`, `y`) with `modifiers` held.
    pub fn scroll_with(&mut self, x: f32, y: f32, delta: ScrollDelta, modifiers: Modifiers) {
        self.draw();
        self.cx
            .update_window(self.window.into(), |_, window, cx| {
                window.dispatch_event(
                    PlatformInput::Scroll(ScrollEvent {
                        position: point(px(x), px(y)),
                        delta,
                        modifiers,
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
                Content::Image(picture) => format!("picture {}", picture.label()),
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

    /// The coloured pieces of line `line` (0-based) of the open file, as
    /// `text:Kind` joined by spaces.
    pub fn colors(&mut self, line: usize) -> String {
        self.editor(|editor, _, _| {
            editor
                .line_tokens(line)
                .into_iter()
                .map(|(text, kind)| format!("{text}:{kind:?}"))
                .collect::<Vec<_>>()
                .join(" ")
        })
    }

    /// What the find bar says it found, or `None` when it is not showing.
    pub fn found(&mut self) -> Option<String> {
        self.editor(|editor, _, _| editor.is_finding().then(|| editor.find_summary()))
    }

    /// The selected text of the open file.
    pub fn selected(&mut self) -> Option<String> {
        self.editor(|editor, _, _| editor.selected_text())
    }

    /// Where the caret is: 0-based line and byte offset in it.
    pub fn caret(&mut self) -> (usize, usize) {
        self.editor(|editor, _, _| {
            let head = editor.selection().unwrap().head;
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

    /// What the tabs of the active pane are called, in order: files and
    /// comparisons alike.
    pub fn tab_titles(&mut self) -> Vec<String> {
        self.editor(|editor, _, _| editor.tab_titles())
    }

    /// The rows of the comparison being shown, each after `-`, `+` or a
    /// space; `None` when a file is shown, or nothing.
    pub fn diff_rows(&mut self) -> Option<Vec<String>> {
        self.editor(|editor, _, _| editor.diff_rows())
    }

    /// Waits for git to have been asked about the file being shown and
    /// its text to have been compared, then gives what the gutter marks
    /// beside each row of the pane at `pane`.
    pub fn row_changes(&mut self, pane: usize) -> String {
        self.wait_until("the changed lines to be marked", |ui| {
            ui.editor(|editor, _, _| editor.changes_are_marked())
        });
        self.editor(|editor, _, _| editor.row_changes(pane))
    }

    /// Left, right and vertical centre of the tab at `index`, in the window.
    /// A place inside the tab at `index` that is in view: near its left
    /// end, or near its right end when the row is scrolled past its left.
    pub fn tab_grip(&mut self, index: usize) -> (f32, f32) {
        let (left, right, y) = self.tab(index);
        let x = if left + 10. < EDITOR_LEFT + 10. {
            right - 20.
        } else {
            left + 10.
        };
        (x, y)
    }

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

    /// The names on the tabs of each pane, from left to right.
    pub fn panes(&mut self) -> Vec<Vec<String>> {
        self.editor(|editor, _, _| {
            let name = |path: &Path| path.file_name().unwrap().to_string_lossy().into_owned();
            (0..editor.pane_count())
                .map(|pane| {
                    let files = editor.pane_files(pane);
                    files.iter().map(|file| name(&file.path)).collect()
                })
                .collect()
        })
    }

    /// Which pane commands go to, counting from the left.
    pub fn active_pane(&mut self) -> usize {
        self.editor(|editor, _, _| editor.active_pane())
    }

    /// Left, right and vertical centre of the tab at `index` of the pane
    /// at `pane`, in the window.
    pub fn pane_tab(&mut self, pane: usize, index: usize) -> (f32, f32, f32) {
        self.editor(|editor, _, _| {
            let bounds = editor.pane_tab_bounds(pane, index).expect("no such tab");
            (
                f32::from(bounds.left()),
                f32::from(bounds.right()),
                f32::from(bounds.center().y),
            )
        })
    }

    /// How many rows the file being shown takes.
    pub fn row_count(&mut self) -> usize {
        self.editor(|editor, _, _| editor.row_count())
    }

    /// Does what a menu item or shortcut for `action` would.
    pub fn action(&mut self, action: impl gpui::Action) {
        self.draw();
        self.cx
            .update_window(self.window.into(), |_, window, cx| {
                window.dispatch_action(Box::new(action), cx)
            })
            .unwrap();
        self.draw();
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

    /// Tells the window that something else changed `paths` on disk, as
    /// the watcher of the open folders does.
    pub fn disk_changed(&mut self, paths: &[PathBuf]) {
        let change = norma::model::watch::DiskChange::of(paths.iter().cloned());
        self.workspace(|workspace, _, cx| workspace.disk_changed(&change, cx));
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

    /// Clicks `button` of the rail at the window's right edge.
    pub fn click_rail(&mut self, button: RailButton) {
        let (x, y) = rail(button);
        self.click(x, y);
    }

    /// `button` of the rail as it is drawn now: its icon, whether it is
    /// lit, what its badge counts.
    pub fn rail_entry(&mut self, button: RailButton) -> RailEntry {
        let entries = self.workspace(|workspace, _, cx| workspace.rail(cx));
        let entry = entries.into_iter().find(|entry| entry.button == button);
        entry.expect("every button is on the rail")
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

    /// Calls a method of the panel of terminals.
    pub fn terminals<R>(
        &mut self,
        update: impl FnOnce(&mut TerminalPanel, &mut Window, &mut Context<TerminalPanel>) -> R,
    ) -> R {
        self.workspace(|workspace, window, cx| {
            workspace
                .terminals()
                .clone()
                .update(cx, |terminals, cx| update(terminals, window, cx))
        })
    }

    /// Shows the assistant, which the harness hid, with the keyboard in
    /// its message; or hides it again.
    pub fn toggle_assistant(&mut self) {
        self.assistant(|assistant, window, cx| assistant.toggle(window, cx));
        self.cx.run_until_parked();
    }

    /// Calls a method of the assistant.
    pub fn assistant<R>(
        &mut self,
        update: impl FnOnce(&mut AssistantPanel, &mut Window, &mut Context<AssistantPanel>) -> R,
    ) -> R {
        self.workspace(|workspace, window, cx| {
            workspace
                .assistant()
                .clone()
                .update(cx, |assistant, cx| update(assistant, window, cx))
        })
    }

    /// The lines on the screen of the terminal being shown.
    pub fn screen(&mut self) -> Vec<String> {
        self.terminals(|terminals, _, _| terminals.screen())
    }

    /// Draws again and again until `done` says so. For what a shell does
    /// in its own time. Panics if that takes more than ten seconds.
    pub fn wait_until(&mut self, what: &str, mut done: impl FnMut(&mut Self) -> bool) {
        let start = std::time::Instant::now();
        loop {
            self.draw();
            if done(self) {
                return;
            }
            if start.elapsed() > std::time::Duration::from_secs(10) {
                let screen = self.screen();
                panic!("waited too long for {what}; the terminal shows {screen:#?}");
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    /// Runs git with `arguments` in `folder`, as someone with no settings
    /// of their own.
    pub fn git(&self, folder: &Path, arguments: &[&str]) {
        let output = std::process::Command::new("git")
            .current_dir(folder)
            .args([
                "-c",
                "user.name=Norma",
                "-c",
                "user.email=norma@example.com",
            ])
            .args([
                "-c",
                "init.defaultBranch=main",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(arguments)
            .env(
                "GIT_CONFIG_GLOBAL",
                if cfg!(windows) { "NUL" } else { "/dev/null" },
            )
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git {arguments:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    /// What git says of `path`, as the tree shows it.
    pub fn git_state(&mut self, path: &Path, is_dir: bool) -> Option<PathState> {
        let path = path.to_path_buf();
        self.sidebar(move |sidebar, _, _| sidebar.git_state(&path, is_dir))
    }

    /// The sidebar's list of changes: a line for each row.
    pub fn git_rows(&mut self) -> Vec<String> {
        self.sidebar(|sidebar, _, _| {
            sidebar
                .git_rows()
                .iter()
                .filter_map(|row| match row {
                    // The field and the buttons are there for every
                    // repository.
                    GitRow::Message { .. } | GitRow::Actions { .. } => None,
                    row => Some(row),
                })
                .map(|row| match row {
                    GitRow::Repo { name, branch } => format!("{name} on {branch}"),
                    GitRow::Message { .. } | GitRow::Actions { .. } => String::new(),
                    GitRow::Section {
                        staged: true,
                        count,
                        ..
                    } => format!("staged: {count}"),
                    GitRow::Section {
                        staged: false,
                        count,
                        ..
                    } => format!("changes: {count}"),
                    GitRow::File {
                        name,
                        folder,
                        change,
                        ..
                    } if folder.is_empty() => format!("{} {name}", change.letter()),
                    GitRow::File {
                        name,
                        folder,
                        change,
                        ..
                    } => format!("{} {folder}/{name}", change.letter()),
                })
                .collect()
        })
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
        ('f', true) => "cmd-f",
        ('f', false) => "ctrl-f",
        ('g', true) => "cmd-g",
        ('g', false) => "f3",
        ('G', true) => "cmd-shift-g",
        ('G', false) => "shift-f3",
        ('\\', true) => "cmd-\\",
        ('\\', false) => "ctrl-\\",
        (',', true) => "cmd-,",
        (',', false) => "ctrl-,",
        _ => panic!("no shortcut for {key}"),
    }
}

/// How wide the test's window is, and how tall.
pub const WINDOW_WIDTH: f32 = 900.;
pub const WINDOW_HEIGHT: f32 = 560.;
/// Right edge of the sidebar, and of the panel of terminals: where the
/// rail at the window's right edge begins.
pub const SIDEBAR_RIGHT: f32 = WINDOW_WIDTH - layout::RAIL_WIDTH;
/// Left edge of the sidebar, which is left of the rail, as wide as it
/// starts.
pub const SIDEBAR_LEFT: f32 = SIDEBAR_RIGHT - layout::SIDEBAR_WIDTH;
/// How wide the assistant is taken to have been dragged in a window of
/// [`Ui::new`], once shown: all the room the text, the sidebar and the
/// rail leave.
pub const ASSISTANT_WIDTH: f32 = SIDEBAR_LEFT - 220.;
/// Left and right edges of the list of tasks in the left panel, as wide
/// as the sessions start: from the window's left edge to the line at the
/// panel's right.
pub const TASKS_LEFT: f32 = 0.;
pub const TASKS_RIGHT: f32 = layout::SESSIONS_WIDTH - 1.;
/// Left and right edges of the editor with the assistant hidden, as
/// `Ui::new` leaves it, and the sidebar as wide as it starts.
pub const EDITOR_LEFT: f32 = 0.;
pub const EDITOR_RIGHT: f32 = SIDEBAR_LEFT;

/// Left edge of the text in the file view, for a file with fewer than ten
/// lines: the line-number gutter, at the left of the window.
pub const TEXT_LEFT: f32 = EDITOR_LEFT + 36.;
/// Width of one character of the code font.
pub const CHAR: f32 = 7.83;

/// Vertical centre of line `index` (0-based) in the file view, unscrolled:
/// under the menu bar and the row of tabs.
/// Whether there is a git to try the app with.
pub fn has_git() -> bool {
    std::process::Command::new("git")
        .arg("--version")
        .output()
        .is_ok_and(|output| output.status.success())
}

/// The middle of `button` of the rail at the right edge of the test's
/// window.
pub const fn rail(button: RailButton) -> (f32, f32) {
    layout::rail_button_center(button, (WINDOW_WIDTH, WINDOW_HEIGHT), true)
}

/// Where to click on the rail to show the folders, and to show what git
/// says, in a sidebar that shows another view (a click on the view shown
/// hides the sidebar).
pub const SHOW_EXPLORER: (f32, f32) = rail(RailButton::Explorer);
pub const SHOW_GIT: (f32, f32) = rail(RailButton::Git);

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
