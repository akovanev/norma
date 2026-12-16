//! Drives the real UI in a headless window: opens a folder, clicks rows and
//! menus with simulated mouse events, and checks the result.
//!
//! Set `ORION_SCREENSHOTS=<dir>` to also save what the window shows at each
//! step as PNG files (macOS and Linux only).

use std::{fs, path::PathBuf, sync::Arc};

use gpui::{
    HeadlessAppContext, Keystroke, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent,
    PlatformInput, WindowHandle, point, prelude::*, px, size,
};
use orion::workspace::{Workspace, layout};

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

    fn open_menu(&mut self) -> Option<usize> {
        let window = self.window;
        self.cx.update(|cx| window.read(cx).unwrap().open_menu())
    }
}

fn main() {
    let root = std::env::temp_dir().join(format!("orion-ui-test-{}", std::process::id()));
    fs::create_dir_all(root.join("src/ui")).unwrap();
    fs::write(root.join("src/main.rs"), "").unwrap();
    fs::write(root.join("README.md"), "").unwrap();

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
    assert_eq!(ui.rows(), ["src", "README.md"]);

    // Clicking a folder expands it; clicking again collapses it.
    let first_row = layout::row_center_y(0, true);
    ui.click(60., first_row);
    assert_eq!(ui.rows(), ["src", "ui", "main.rs", "README.md"]);
    ui.screenshot("3-expanded");
    ui.click(60., first_row);
    assert_eq!(ui.rows(), ["src", "README.md"]);

    // Clicking a menu title drops the menu down; clicking away closes it
    // without the click reaching the tree underneath.
    ui.click(20., layout::MENU_BAR_CENTER_Y);
    assert_eq!(ui.open_menu(), Some(0));
    ui.screenshot("4-menu-over-tree");
    ui.click(60., first_row);
    assert_eq!(ui.open_menu(), None);
    assert_eq!(ui.rows(), ["src", "README.md"]);

    fs::remove_dir_all(&root).unwrap();
    println!("ui test passed");
}
