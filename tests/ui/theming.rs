//! The dark and the light colours, and choosing between them.

use std::fs;

use norma::{
    app::actions::{OpenSettings, ToggleSessions},
    model::{
        agent::Event,
        settings::{self, Settings, ThemeChoice},
    },
    ui::{
        assistant::{AGENTS_BOTTOM as UNDER_AGENTS, AGENTS_HEADING_HEIGHT, HISTORY_HEADING_HEIGHT},
        layout,
        settings::{SizeOf, THEMES, sessions_height},
        sidebar::SidebarView,
    },
};

use crate::{
    harness::{
        EDITOR_LEFT, SHOW_EXPLORER, SHOW_GIT, SIDEBAR_LEFT, TEXT_LEFT, Ui, has_git, line_y,
        shortcut,
    },
    terminals::SAMPLE,
};

pub fn dark_and_light() {
    let mut ui = Ui::new("theme");
    let code = ui.code();
    if has_git() {
        ui.git(&code, &["init"]);
        fs::write(code.join(".gitignore"), "*.json\n").unwrap();
        ui.git(&code, &["add", "app.py", ".gitignore"]);
        ui.git(&code, &["commit", "-m", "first"]);
        fs::write(
            code.join("app.py"),
            fs::read_to_string(code.join("app.py")).unwrap() + "\n# more\n",
        )
        .unwrap();
    }
    ui.open_folders(&[&code]);
    ui.click_row("app.py");
    ui.terminals(|terminals, window, cx| terminals.show_output(SAMPLE.as_bytes(), window, cx));
    let choice = |ui: &mut Ui| ui.workspace(|workspace, _, _| workspace.theme_choice());
    let dark = |ui: &mut Ui| ui.workspace(|workspace, _, _| workspace.is_dark());

    // Clicks the row of a theme in the Settings window.
    let choose = |ui: &mut Ui, theme: ThemeChoice| {
        let index = THEMES.iter().position(|(listed, ..)| *listed == theme);
        ui.click(100., layout::settings_row_center_y(index.unwrap()));
    };

    // The themes are in a window of their own, and both windows are drawn
    // in the one chosen there.
    assert_eq!((choice(&mut ui), dark(&mut ui)), (ThemeChoice::Dark, true));
    ui.screenshot("dark");
    assert_eq!(ui.settings_window(), None);
    ui.action(OpenSettings);
    ui.aim_at_settings();
    ui.screenshot("settings-dark");
    choose(&mut ui, ThemeChoice::Light);
    assert_eq!(
        (choice(&mut ui), dark(&mut ui)),
        (ThemeChoice::Light, false)
    );
    ui.screenshot("settings-light");
    ui.aim_at_main();
    ui.screenshot("light");
    // Each part of the window in the light colours.
    ui.click(SHOW_GIT.0, SHOW_GIT.1);
    ui.click(240., 300.);
    ui.key(if cfg!(target_os = "macos") {
        "cmd-f"
    } else {
        "ctrl-f"
    });
    ui.type_text("def");
    ui.screenshot("light-git-and-find");
    ui.key("escape");
    ui.click(SHOW_EXPLORER.0, SHOW_EXPLORER.1);
    ui.right_click_row("app.py");
    ui.screenshot("light-menu");
    ui.key("escape");
    ui.click(400., 14.);

    // Asked for again, it is the same window. No menu is called Settings
    // any more: the item is in the first menu, or in File where the first
    // menu is not the app's.
    let settings = ui.settings_window();
    ui.key(shortcut(','));
    assert_eq!(ui.settings_window(), settings);
    let menus = ui.cx.update(|cx| cx.get_menus().unwrap_or_default());
    assert!(menus.iter().all(|menu| menu.name != "Settings"));
    let holds_settings = menus[0].items.iter().any(
        |item| matches!(item, gpui::OwnedMenuItem::Action { name, .. } if name == "Settings…"),
    );
    assert!(holds_settings);

    // Keys pressed there are not for the file behind it.
    ui.click(240., 300.);
    ui.type_text("typed");
    let typed = ui.lines();
    ui.aim_at_settings();
    ui.key(shortcut('z'));
    ui.key(shortcut('v'));
    ui.key(shortcut('x'));
    assert_eq!(ui.lines(), typed);

    // Escape closes it, and so does the key that closes a file, which
    // then leaves the file alone.
    ui.key("escape");
    assert_eq!(ui.settings_window(), None);
    ui.key(shortcut('z'));
    assert_ne!(ui.lines(), typed);
    ui.action(OpenSettings);
    ui.aim_at_settings();
    ui.key(shortcut('w'));
    assert_eq!(ui.settings_window(), None);
    assert_eq!(ui.tabs(), ["app.py"]);

    // Left to the system, it is whatever the system is.
    ui.action(OpenSettings);
    ui.aim_at_settings();
    choose(&mut ui, ThemeChoice::Dark);
    assert!(dark(&mut ui));
    choose(&mut ui, ThemeChoice::System);
    assert_eq!(choice(&mut ui), ThemeChoice::System);
    let system_is_dark = ui.cx.update(|cx| {
        matches!(
            cx.window_appearance(),
            gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark
        )
    });
    assert_eq!(dark(&mut ui), system_is_dark);
    ui.screenshot("settings-system");

    // The choice is kept in the settings file, when there is one, and a
    // window that starts from that file starts in those colours.
    let file = ui.temp.join("settings/settings.json");
    ui.workspace(|workspace, _, cx| {
        workspace.use_settings(Some(file.clone()), Settings::default(), cx)
    });
    assert!(!file.exists());
    choose(&mut ui, ThemeChoice::Light);
    ui.wait_until("the settings to be written", |_| file.exists());
    assert_eq!(settings::load(&file).theme, ThemeChoice::Light);
    choose(&mut ui, ThemeChoice::Dark);
    ui.wait_until("the settings to be written again", |_| {
        settings::load(&file).theme == ThemeChoice::Dark
    });
    ui.workspace(|workspace, _, cx| {
        let settings = Settings {
            theme: ThemeChoice::Light,
            ..Settings::default()
        };
        workspace.use_settings(None, settings, cx)
    });
    assert_eq!(
        (choice(&mut ui), dark(&mut ui)),
        (ThemeChoice::Light, false)
    );
    ui.key("escape");
    ui.aim_at_main();

    // The other scenarios are drawn dark.
    ui.workspace(|workspace, _, cx| workspace.set_theme(ThemeChoice::Dark, cx));
}

pub fn font_size() {
    let mut ui = Ui::new("font-size");
    let root = ui.project();
    let file = root.join("sized.txt");
    let words = "word ".repeat(60);
    fs::write(&file, format!("one\ntwo\nthree\nfour\n{words}\n")).unwrap();
    ui.open_folders(&[&root]);
    ui.click_row("sized.txt");
    ui.key("alt-z");
    ui.terminals(|terminals, window, cx| terminals.show_output(SAMPLE.as_bytes(), window, cx));
    ui.draw();
    let size = |ui: &mut Ui| ui.workspace(|workspace, _, _| workspace.font_size());
    let terminal = |ui: &mut Ui| ui.terminals(|terminals, _, _| terminals.screen_size().unwrap());
    let rows_before = ui.row_count();
    let terminal_before = terminal(&mut ui);
    assert_eq!(size(&mut ui), settings::DEFAULT_FONT_SIZE);

    // With a settings file, to see the size kept beside the theme.
    let kept = ui.temp.join("settings/settings.json");
    ui.workspace(|workspace, _, cx| {
        workspace.use_settings(Some(kept.clone()), Settings::default(), cx)
    });
    ui.action(OpenSettings);
    ui.aim_at_settings();
    let (smaller, larger) = (
        layout::settings_font_button(false),
        layout::settings_font_button(true),
    );
    ui.click(larger.0, larger.1);
    ui.click(larger.0, larger.1);
    assert_eq!(size(&mut ui), 15);
    ui.click(smaller.0, smaller.1);
    assert_eq!(size(&mut ui), 14);
    ui.screenshot("settings");
    ui.wait_until("the size to be written", |_| {
        settings::load(&kept).font_size == 14
    });
    // Choosing a theme keeps the size that was chosen, and the other way
    // round.
    let theme_row = THEMES
        .iter()
        .position(|(listed, ..)| *listed == ThemeChoice::Light)
        .unwrap();
    ui.click(100., layout::settings_row_center_y(theme_row));
    ui.wait_until("the theme to be written", |_| {
        settings::load(&kept)
            == Settings {
                theme: ThemeChoice::Light,
                font_size: 14,
                ..Settings::default()
            }
    });
    ui.workspace(|workspace, _, cx| workspace.set_theme(ThemeChoice::Dark, cx));

    // No smaller than the smallest there is, nor larger than the largest.
    ui.workspace(|workspace, _, cx| workspace.set_font_size(8, cx));
    ui.click(smaller.0, smaller.1);
    assert_eq!(size(&mut ui), 8);
    ui.workspace(|workspace, _, cx| workspace.set_font_size(32, cx));
    ui.click(larger.0, larger.1);
    assert_eq!(size(&mut ui), 32);
    ui.workspace(|workspace, _, cx| workspace.set_font_size(99, cx));
    assert_eq!(size(&mut ui), 32);

    // At twice the default, rows are twice as tall and characters twice
    // as wide: the long line takes more rows, a click lands on the line
    // drawn there, and the terminal holds fewer rows and columns.
    ui.workspace(|workspace, _, cx| workspace.set_font_size(26, cx));
    ui.screenshot("settings-26");
    ui.key("escape");
    ui.aim_at_main();
    ui.draw();
    assert!(ui.row_count() > rows_before, "{rows_before}");
    // The gutter is wider too: a digit of 16 and its padding.
    let text_left = EDITOR_LEFT + 16. + 28.;
    ui.click(text_left + 1., 28. + 30. + 40. * 2. + 20.);
    assert_eq!(ui.caret(), (2, 0));
    let (columns, rows) = terminal(&mut ui);
    assert!(
        columns < terminal_before.0 && rows < terminal_before.1,
        "{:?} then {:?}",
        terminal_before,
        (columns, rows)
    );
    ui.screenshot("26");

    // The marks that fold are beside the taller rows, and what is under a
    // folded line takes none of them.
    fs::write(
        root.join("fold.py"),
        "def f():\n    a = 1\n    b = 2\nend\n",
    )
    .unwrap();
    ui.disk_changed(std::slice::from_ref(&root));
    ui.click_row("fold.py");
    ui.click(text_left - 8., 28. + 30. + 20.);
    assert_eq!(ui.editor(|editor, _, _| editor.folded_lines()), [0]);
    ui.click(text_left + 1., 28. + 30. + 40. + 20.);
    assert_eq!(ui.caret(), (3, 0));
    ui.screenshot("26-folded");
    ui.click_row("sized.txt");

    // Back to the default, everything is where it was.
    ui.workspace(|workspace, _, cx| workspace.set_font_size(13, cx));
    ui.draw();
    assert_eq!(ui.row_count(), rows_before);
    assert_eq!(terminal(&mut ui), terminal_before);
    ui.click(TEXT_LEFT + 1., line_y(3));
    assert_eq!(ui.caret(), (3, 0));
    ui.wait_until("the default size to be written", |_| {
        settings::load(&kept)
            == Settings {
                theme: ThemeChoice::Dark,
                font_size: settings::DEFAULT_FONT_SIZE,
                ..Settings::default()
            }
    });
}

/// Clicks the − or + of the sizes `of` in the Settings window `times`
/// times.
fn step_size(ui: &mut Ui, of: SizeOf, larger: bool, times: usize) {
    let (x, y) = layout::settings_size_button(of, larger);
    for _ in 0..times {
        ui.click(x, y);
    }
}

fn size_of(ui: &mut Ui, of: SizeOf) -> u32 {
    ui.workspace(move |workspace, _, _| workspace.size_of(of))
}

/// Where the list of sessions starts in the UI test's window: under the
/// menu bar, the head of the list (the switcher of projects and, with a
/// project open, its folders) and its padding.
const SESSIONS_TOP: f32 =
    28. + 30. + layout::PROJECT_CHIPS_HEIGHT + layout::LIST_SWITCH_HEIGHT + 8.;
/// The bottom of the window, which the agents under the sessions end
/// above, with their padding.
const AGENTS_BOTTOM: f32 = 560. - UNDER_AGENTS;

/// The sizes of the text of the sidebar and of the sessions are chosen in
/// Settings, each on its own, and kept beside the rest; the rows grow with
/// them and go back to where they were at the default.
pub fn list_font_sizes() {
    let mut ui = Ui::new("font-lists");
    let root = ui.project();
    if has_git() {
        ui.git(&root, &["init"]);
    }
    let kept = ui.temp.join("settings/settings.json");
    // Drawn dark, as the other scenarios are.
    let dark = Settings {
        theme: ThemeChoice::Dark,
        ..Settings::default()
    };
    ui.workspace(|workspace, _, cx| {
        workspace.use_settings(Some(kept.clone()), dark, cx);
        workspace.use_chats(Some(ui_chats()), cx);
    });
    ui.open_folders(&[&root]);
    ui.draw();
    for of in SizeOf::ALL {
        let default = match of {
            SizeOf::Code => settings::DEFAULT_FONT_SIZE,
            _ => settings::DEFAULT_LIST_FONT_SIZE,
        };
        assert_eq!(size_of(&mut ui, of), default, "{of:?}");
    }
    let rows = ui.rows();
    // A file with a file above it.
    let below = rows.iter().position(|row| row == "notes.txt").unwrap();
    assert_eq!(rows[below - 1], "logo.png");
    let at_default = layout::row_center_y(below, true);

    // The new rows are under the old ones, which stay where they were.
    ui.action(OpenSettings);
    ui.aim_at_settings();
    ui.screenshot("settings");
    step_size(&mut ui, SizeOf::Explorer, true, 9);
    // No larger than the largest there is.
    assert_eq!(size_of(&mut ui, SizeOf::Explorer), 20);
    step_size(&mut ui, SizeOf::Sessions, true, 4);
    step_size(&mut ui, SizeOf::Sessions, false, 1);
    assert_eq!(size_of(&mut ui, SizeOf::Sessions), 16);
    // Each on its own.
    assert_eq!(size_of(&mut ui, SizeOf::Code), settings::DEFAULT_FONT_SIZE);
    ui.screenshot("settings-lists");
    ui.wait_until("the sizes to be written", |_| {
        settings::load(&kept)
            == Settings {
                explorer_font_size: 20,
                sessions_font_size: 16,
                ..dark
            }
    });
    // The size of files is still changed by its own buttons.
    step_size(&mut ui, SizeOf::Code, true, 1);
    assert_eq!(size_of(&mut ui, SizeOf::Code), 14);
    step_size(&mut ui, SizeOf::Code, false, 1);
    assert_eq!(size_of(&mut ui, SizeOf::Code), 13);
    ui.key("escape");
    ui.aim_at_main();
    ui.draw();

    // The rows of the tree are taller: where the row of notes.txt was,
    // the one above it is now, and each row is clicked where it is drawn.
    let row = layout::row_height();
    assert_eq!(row, 34.);
    let top = layout::row_center_y(0, true) - row / 2.;
    let under = ((at_default - top) / row) as usize;
    assert_eq!(under, below - 1);
    ui.click(SIDEBAR_LEFT + 60., at_default);
    assert_eq!(ui.selected_row().as_deref(), Some("logo.png"));
    ui.click_row("notes.txt");
    assert_eq!(ui.selected_row().as_deref(), Some("notes.txt"));
    ui.screenshot("explorer-20");
    if has_git() {
        ui.sidebar(|sidebar, _, cx| sidebar.show(SidebarView::Git, cx));
        ui.wait_until("git to answer", |ui| !ui.git_rows().is_empty());
        ui.screenshot("git-20");
    }
    ui.sidebar(|sidebar, _, cx| sidebar.show(SidebarView::Search, cx));
    ui.screenshot("search-20");
    ui.sidebar(|sidebar, _, cx| sidebar.show(SidebarView::Explorer, cx));

    // The heading of History and that of Agents are taller too: a click
    // under where each ended at the default is on it.
    ui.action(ToggleSessions);
    ui.wait_until("the list of sessions", |ui| {
        ui.assistant(|assistant, _, _| assistant.history_is_settled())
    });
    let history_open = |ui: &mut Ui| ui.assistant(|assistant, _, _| assistant.history_is_open());
    let agents_open = |ui: &mut Ui| ui.assistant(|assistant, _, _| assistant.agents_are_open());
    let heading = sessions_height(HISTORY_HEADING_HEIGHT);
    assert_eq!(heading, 34.);
    let below_history = SESSIONS_TOP + HISTORY_HEADING_HEIGHT + 3.;
    let above_agents = AGENTS_BOTTOM - AGENTS_HEADING_HEIGHT - 3.;
    assert!(!history_open(&mut ui));
    ui.click(60., below_history);
    assert!(history_open(&mut ui));
    assert!(!agents_open(&mut ui));
    ui.click(60., above_agents);
    assert!(agents_open(&mut ui));
    ui.screenshot("sessions-16");
    ui.assistant(|assistant, _, cx| assistant.toggle_agents(cx));
    ui.click(60., SESSIONS_TOP + heading / 2.);
    assert!(!history_open(&mut ui));

    // Back to the defaults, everything is where it was.
    ui.workspace(|workspace, _, cx| {
        workspace.set_size_of(SizeOf::Explorer, settings::DEFAULT_LIST_FONT_SIZE, cx);
        workspace.set_size_of(SizeOf::Sessions, settings::DEFAULT_LIST_FONT_SIZE, cx);
    });
    ui.draw();
    assert_eq!(layout::row_center_y(below, true), at_default);
    ui.click(SIDEBAR_LEFT + 60., at_default);
    assert_eq!(ui.selected_row().as_deref(), Some("notes.txt"));
    ui.click(60., below_history);
    ui.click(60., above_agents);
    assert!(!history_open(&mut ui) && !agents_open(&mut ui));
    ui.screenshot("defaults");
    ui.wait_until("the defaults to be written", |_| {
        settings::load(&kept) == dark
    });
    ui.action(ToggleSessions);
}

/// Where the chats of [`list_font_sizes`] are kept: nowhere that is read.
fn ui_chats() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("norma-ui-font-lists-chats-{}", std::process::id()))
}

/// The left, top and height of the part `index` of the conversation.
fn part(ui: &mut Ui, index: usize) -> (f32, f32, f32) {
    let bounds = ui
        .assistant(move |assistant, _, _| assistant.part_bounds(index))
        .expect("the part is in view");
    (
        f32::from(bounds.left()),
        f32::from(bounds.top()),
        f32::from(bounds.size.height),
    )
}

/// The conversation with the assistant is drawn at the size chosen for
/// the text of files, as the text is; its message is not.
pub fn conversation_font_size() {
    let mut ui = Ui::new("font-conversation");
    let root = ui.project();
    ui.open_folders(&[&root]);
    ui.click_row("README.md");
    ui.toggle_assistant();
    let said = |block: &str, text: &str| Event::Said {
        block: block.to_string(),
        text: text.to_string(),
    };
    ui.assistant(|assistant, _, cx| {
        assistant.hear(
            vec![
                // Short enough for one row at twice the size too.
                said("m1/0", "Saved **by itself**, at once."),
                said(
                    "m2/0",
                    "## Saving\n\nSaved a second after.\n\n\
                     ```rust\nfn save() {}\n```\n",
                ),
            ],
            cx,
        )
    });
    let lines = ui.lines();
    let at_start = |ui: &mut Ui| ui.scroll(220., 200., 0., 5000.);
    at_start(&mut ui);
    let (_, _, first) = part(&mut ui, 0);
    let (_, _, second) = part(&mut ui, 1);
    ui.screenshot("13");

    // At twice the size, twice as tall, where it starts.
    ui.workspace(|workspace, _, cx| workspace.set_font_size(26, cx));
    ui.draw();
    at_start(&mut ui);
    let (_, _, larger_first) = part(&mut ui, 0);
    let (_, _, larger_second) = part(&mut ui, 1);
    let about_twice = |larger: f32, at_default: f32| (larger / at_default - 2.).abs() < 0.25;
    assert!(about_twice(larger_first, first), "{first} → {larger_first}");
    assert!(
        about_twice(larger_second, second),
        "{second} → {larger_second}"
    );
    // The zoom is as it was: only the size changed.
    assert_eq!(ui.editor(|editor, _, _| editor.zoom_percent()), 100);
    ui.screenshot("26");

    // Back at the default, as tall as before.
    ui.workspace(|workspace, _, cx| workspace.set_font_size(13, cx));
    ui.draw();
    at_start(&mut ui);
    assert_eq!(part(&mut ui, 0).2, first);
    assert_eq!(part(&mut ui, 1).2, second);
    assert_eq!(ui.lines(), lines);
}
