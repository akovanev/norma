//! The dark and the light colours, and choosing between them.

use std::fs;

use orion::{
    app::actions::{UseDarkTheme, UseLightTheme, UseSystemTheme},
    model::settings::{self, Settings, ThemeChoice},
};

use crate::{
    harness::{SHOW_EXPLORER, SHOW_GIT, Ui, has_git},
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

    // The window is drawn in what the Settings menu says.
    assert_eq!((choice(&mut ui), dark(&mut ui)), (ThemeChoice::Dark, true));
    ui.screenshot("dark");
    ui.action(UseLightTheme);
    assert_eq!(
        (choice(&mut ui), dark(&mut ui)),
        (ThemeChoice::Light, false)
    );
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

    // The menu ticks the one that is chosen.
    let ticked = |ui: &mut Ui| {
        ui.cx.update(|cx| {
            let menus = cx.get_menus().unwrap_or_default();
            let settings = menus.iter().find(|menu| menu.name == "Settings").unwrap();
            settings
                .items
                .iter()
                .filter_map(|item| match item {
                    gpui::OwnedMenuItem::Action {
                        name,
                        checked: true,
                        ..
                    } => Some(name.clone()),
                    _ => None,
                })
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(ticked(&mut ui), ["Theme: Light"]);
    ui.action(UseDarkTheme);
    assert_eq!(ticked(&mut ui), ["Theme: Dark"]);
    assert!(dark(&mut ui));

    // Left to the system, it is whatever the system is.
    ui.action(UseSystemTheme);
    assert_eq!(choice(&mut ui), ThemeChoice::System);
    let system_is_dark = ui.cx.update(|cx| {
        matches!(
            cx.window_appearance(),
            gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark
        )
    });
    assert_eq!(dark(&mut ui), system_is_dark);

    // The choice is kept in the settings file, when there is one, and a
    // window that starts from that file starts in those colours.
    let file = ui.temp.join("settings/settings.json");
    ui.workspace(|workspace, window, cx| {
        workspace.use_settings(Some(file.clone()), Settings::default(), window, cx)
    });
    assert!(!file.exists());
    ui.action(UseLightTheme);
    ui.wait_until("the settings to be written", |_| file.exists());
    assert_eq!(settings::load(&file).theme, ThemeChoice::Light);
    ui.action(UseDarkTheme);
    ui.wait_until("the settings to be written again", |_| {
        settings::load(&file).theme == ThemeChoice::Dark
    });
    ui.workspace(|workspace, window, cx| {
        let settings = Settings {
            theme: ThemeChoice::Light,
        };
        workspace.use_settings(None, settings, window, cx)
    });
    assert_eq!(
        (choice(&mut ui), dark(&mut ui)),
        (ThemeChoice::Light, false)
    );

    // The other scenarios are drawn dark.
    ui.workspace(|workspace, window, cx| workspace.set_theme(ThemeChoice::Dark, window, cx));
}
