// Release builds on Windows are GUI apps: don't open a console window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use gpui::{App, Bounds, TitlebarOptions, WindowBounds, WindowOptions, prelude::*, px, size};
use gpui_platform::application;
use orion::{model::settings, ui::workspace::Workspace};

fn main() {
    // Before the system reads what it puts in the menus.
    orion::app::keep_edit_menu_plain();

    // `orion <folder>...` opens those folders straight away, and
    // `orion <file>.orion-workspace` opens that workspace.
    let paths: Vec<_> = std::env::args_os()
        .skip(1)
        .filter_map(|arg| std::path::absolute(arg).ok())
        .collect();

    // Read before the window opens, for it to open in the colours chosen.
    let settings_file = settings::default_file();
    let settings = settings_file
        .as_deref()
        .map(settings::load)
        .unwrap_or_default();

    application().run(move |cx: &mut App| {
        orion::init(cx);

        let bounds = Bounds::centered(None, size(px(1100.), px(720.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(480.), px(320.))),
            titlebar: Some(TitlebarOptions {
                title: Some("Orion".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        cx.open_window(options, move |window, cx| {
            let workspace = cx.new(|cx| {
                let mut workspace = Workspace::new(window, cx);
                workspace.use_settings(settings_file.clone(), settings, cx);
                workspace.watch_disk(cx);
                workspace.open_paths(paths, window, cx);
                workspace
            });
            // The close button asks about unsaved changes first.
            let closing = workspace.clone();
            window.on_window_should_close(cx, move |window, cx| {
                closing.update(cx, |workspace, cx| workspace.may_close(window, cx))
            });
            workspace
        })
        .detach_and_log_err(cx);

        // Closing the main window ends the app on every platform; closing
        // the Settings window does not.
        cx.on_window_closed(|cx, _| {
            let main_is_open = cx
                .windows()
                .iter()
                .any(|window| window.downcast::<Workspace>().is_some());
            if !main_is_open {
                cx.quit();
            }
        })
        .detach();
        cx.activate(true);
    });
}
