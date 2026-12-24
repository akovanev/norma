// Release builds on Windows are GUI apps: don't open a console window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use gpui::{App, Bounds, TitlebarOptions, WindowBounds, WindowOptions, prelude::*, px, size};
use gpui_platform::application;
use norma::{
    model::{chats, claude_agents, issues, orchestration, projects, recent, session, settings},
    ui::{icons::Assets, workspace::Workspace},
};

fn main() {
    // Started as an app, the path of the user's own shell, for what
    // Claude Code and git run. First, while there is one thread.
    norma::app::take_shell_path();

    // Before the system reads what it puts in the menus.
    norma::app::keep_edit_menu_plain();

    // `norma <folder>...` opens those folders straight away, and
    // `norma <file>.norma-workspace` opens that workspace.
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

    // The icons are inside the program; this is where they are found.
    application().with_assets(Assets).run(move |cx: &mut App| {
        norma::init(cx);
        norma::app::show_in_dock();

        // The window opens over all of the screen that is free (zoomed
        // on macOS, maximized on Windows); these are the bounds it goes
        // back to when that is undone.
        let bounds = Bounds::centered(None, size(px(1100.), px(720.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Maximized(bounds)),
            window_min_size: Some(size(px(480.), px(320.))),
            titlebar: Some(TitlebarOptions {
                title: Some("Norma".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        cx.open_window(options, move |window, cx| {
            let workspace = cx.new(|cx| {
                let mut workspace = Workspace::new(window, cx);
                workspace.use_settings(settings_file.clone(), settings, cx);
                workspace.use_sessions(session::default_folder());
                workspace.use_agents(cx);
                workspace.use_chats(chats::default_folder(), cx);
                workspace.use_issues(issues::default_folder(), cx);
                workspace.use_gh(cx);
                workspace.use_orchestration(orchestration::default_file(), cx);
                workspace.use_runs(orchestration::room::default_folder(), cx);
                workspace.use_claude_agents(claude_agents::user_folder(), cx);
                workspace.use_recent(recent::default_file(), cx);
                // After the list of what was opened lately, of which the
                // first projects are made.
                workspace.use_projects(projects::default_file(), window, cx);
                workspace.watch_disk(cx);
                if paths.is_empty() {
                    // What was left open in No project comes back.
                    workspace.switch_project(None, window, cx);
                } else {
                    workspace.open_paths(paths, window, cx);
                }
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
