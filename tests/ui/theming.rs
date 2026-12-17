//! The dark and the light colours, and choosing between them.

use std::fs;

use orion::{
    app::actions::OpenSettings,
    model::settings::{self, Settings, ThemeChoice},
    ui::{layout, settings::THEMES},
};

use crate::{
    harness::{SHOW_EXPLORER, SHOW_GIT, Ui, has_git, shortcut},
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
