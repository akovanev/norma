//! Drives the real UI in a headless window: opens a folder, clicks rows and
//! menus with simulated mouse events, and checks the result.
//!
//! Set `ORION_SCREENSHOTS=<dir>` to also save what the window shows at each
//! step as PNG files (macOS and Linux only).

use std::{fs, path::PathBuf, sync::Arc};

use gpui::{
    HeadlessAppContext, Keystroke, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent,
    PlatformInput, ScrollDelta, ScrollEvent, WindowHandle, point, prelude::*, px, size,
};
use orion::{
    file_view::Content,
    workspace::{Workspace, layout},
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

    fn click(&mut self, x: f32, y: f32) {
        self.draw();
        let position = point(px(x), px(y));
        self.cx
            .update_window(self.window.into(), |_, window, cx| {
                window.dispatch_event(
                    PlatformInput::MouseDown(MouseDownEvent {
                        button: MouseButton::Left,
                        position,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                        first_mouse: false,
                    }),
                    cx,
                );
                window.dispatch_event(
                    PlatformInput::MouseUp(MouseUpEvent {
                        button: MouseButton::Left,
                        position,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    }),
                    cx,
                );
            })
            .unwrap();
        self.draw();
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
            let tree = window.read(cx).unwrap().tree().unwrap();
            tree.rows().iter().map(|row| row.name.to_string()).collect()
        })
    }

    /// How many times the app has asked the system for a folder.
    fn folder_prompts(&mut self) -> usize {
        self.draw();
        let window = self.window;
        self.cx
            .update(|cx| window.read(cx).unwrap().folder_prompts())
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

const TOP_LEVEL: [&str; 5] = ["src", "logo.png", "notes.txt", "README.md", "tabs.go"];

fn main() {
    let root = std::env::temp_dir().join(format!("orion-ui-test-{}", std::process::id()));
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
    // The widest line when drawn is the tabbed one, though it has fewer bytes.
    fs::write(
        root.join("tabs.go"),
        format!("{}\n{}end_of_tabs\n", "x".repeat(100), "\t".repeat(40)),
    )
    .unwrap();

    let mut cx = HeadlessAppContext::with_platform(
        gpui_platform::current_platform(true).text_system(),
        Arc::new(()),
        gpui_platform::current_headless_renderer,
    );
    cx.update(orion::init);
    let window = cx
        .open_window(size(px(900.), px(560.)), |window, cx| {
            cx.new(|cx| {
                let mut workspace = Workspace::new(None, window, cx);
                // Test the in-window menu on every platform.
                workspace.set_in_window_menu(true, cx);
                workspace
            })
        })
        .unwrap();
    let mut ui = Ui { cx, window };
    ui.screenshot("1-empty");

    // "Open Folder" is reachable from the button, the shortcut and the menu.
    ui.click(130., 91.);
    assert_eq!(ui.folder_prompts(), 1, "Open Folder button");

    let shortcut = if cfg!(target_os = "macos") {
        "cmd-o"
    } else {
        "ctrl-o"
    };
    ui.cx
        .update_window(window.into(), |_, window, cx| {
            window.dispatch_keystroke(Keystroke::parse(shortcut).unwrap(), cx)
        })
        .unwrap();
    assert_eq!(ui.folder_prompts(), 2, "Open Folder shortcut");

    // On macOS the application menu comes first, so "File" is second.
    let (file_menu, file_title_x) = if cfg!(target_os = "macos") {
        (1, 72.)
    } else {
        (0, 20.)
    };
    ui.click(file_title_x, layout::MENU_BAR_CENTER_Y);
    assert_eq!(ui.open_menu(), Some(file_menu));
    ui.screenshot("2-file-menu");
    ui.click(file_title_x + 20., 44.);
    assert_eq!(ui.folder_prompts(), 3, "File > Open Folder…");
    assert_eq!(ui.open_menu(), None);

    // Opening a folder lists its top level, folders first.
    ui.cx
        .update_window(window.into(), |_, window, cx| {
            let workspace = window.root::<Workspace>().unwrap().unwrap();
            workspace.update(cx, |workspace, cx| {
                workspace.open_folder(root.clone(), window, cx)
            });
        })
        .unwrap();
    ui.draw();
    assert_eq!(ui.rows(), TOP_LEVEL);

    // Clicking a folder expands it; clicking again collapses it.
    let first_row = layout::row_center_y(0, true);
    ui.click(60., first_row);
    assert_eq!(
        ui.rows(),
        [
            "src",
            "ui",
            "main.rs",
            "logo.png",
            "notes.txt",
            "README.md",
            "tabs.go"
        ]
    );
    ui.screenshot("3-expanded");
    ui.click(60., first_row);
    assert_eq!(ui.rows(), TOP_LEVEL);

    // Clicking a menu title drops the menu down; clicking away closes it
    // without the click reaching the tree underneath.
    ui.click(20., layout::MENU_BAR_CENTER_Y);
    assert_eq!(ui.open_menu(), Some(0));
    ui.screenshot("4-menu-over-tree");
    ui.click(60., first_row);
    assert_eq!(ui.open_menu(), None);
    assert_eq!(ui.rows(), TOP_LEVEL);

    // Clicking a text file shows its lines.
    assert_eq!(ui.file(), None);
    ui.click(60., layout::row_center_y(3, true));
    assert_eq!(
        ui.file().as_deref(),
        Some("README.md: # Orion||\tindented with a tab|last line")
    );
    ui.screenshot("5-text-file");

    // A binary file is not shown, and says so.
    ui.click(60., layout::row_center_y(1, true));
    assert_eq!(ui.file().as_deref(), Some("logo.png: binary"));
    ui.screenshot("6-binary-file");

    // A long file scrolls down and sideways.
    ui.click(60., layout::row_center_y(2, true));
    assert!(ui.file().unwrap().starts_with("notes.txt: note 1 lorem"));
    ui.screenshot("7-long-file");
    ui.scroll(600., 300., 0., -2000.);
    ui.screenshot("8-long-file-scrolled-down");
    ui.scroll(600., 300., -300., 0.);
    ui.screenshot("8b-long-file-scrolled-sideways");

    // Opening a file again starts at the top left, not where it was scrolled.
    ui.click(60., layout::row_center_y(2, true));
    ui.screenshot("9-long-file-reopened");

    // The sideways scroll reaches the end of the widest line.
    ui.click(60., layout::row_center_y(4, true));
    ui.scroll(600., 300., -5000., 0.);
    ui.screenshot("10-tabbed-file-scrolled-right");

    fs::remove_dir_all(&root).unwrap();
    println!("ui test passed");
}
