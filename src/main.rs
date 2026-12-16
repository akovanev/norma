// Release builds on Windows are GUI apps: don't open a console window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use gpui::{App, Bounds, TitlebarOptions, WindowBounds, WindowOptions, prelude::*, px, size};
use gpui_platform::application;
use orion::workspace::Workspace;

fn main() {
    // `orion <folder>` opens that folder straight away.
    let folder = std::env::args_os()
        .nth(1)
        .and_then(|arg| std::path::absolute(arg).ok())
        .filter(|path| path.is_dir());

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
        cx.open_window(options, |window, cx| {
            cx.new(|cx| Workspace::new(folder, window, cx))
        })
        .detach_and_log_err(cx);

        // One window for now, so closing it ends the app on every platform.
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        cx.activate(true);
    });
}
