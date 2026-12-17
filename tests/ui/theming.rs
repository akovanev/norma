//! The dark and the light colours, and choosing between them.

use std::fs;

use orion::{
    app::actions::OpenSettings,
    model::settings::{self, Settings, ThemeChoice},
    ui::{layout, settings::THEMES},
};

use crate::{
    harness::{
        SHOW_EXPLORER, SHOW_GIT, TEXT_LEFT, Ui, has_git, layout_sidebar_width, line_y, shortcut,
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
    ui.click(500., 300.);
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
    ui.click(500., 300.);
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
    let text_left = layout_sidebar_width() + 16. + 28.;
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
            }
    });
}
