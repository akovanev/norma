//! What the user chose for the app as a whole, kept between runs. Knows
//! nothing about the UI.
//!
//! The file is JSON:
//!
//! ```json
//! { "theme": "system" }
//! ```
//!
//! A file that is missing, or that can't be understood, gives the defaults:
//! a broken settings file must not keep the app from starting.

use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

/// Which colours the app is drawn in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeChoice {
    /// Dark when the system is dark, light when it is light.
    #[default]
    System,
    Dark,
    Light,
}

impl ThemeChoice {
    /// Whether the dark colours are to be used, given whether the system
    /// is dark.
    pub fn is_dark(self, system_is_dark: bool) -> bool {
        match self {
            ThemeChoice::System => system_is_dark,
            ThemeChoice::Dark => true,
            ThemeChoice::Light => false,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    /// Anything unknown in the file, such as a theme of a newer version,
    /// reads as the default.
    #[serde(default, deserialize_with = "theme_or_default")]
    pub theme: ThemeChoice,
}

fn theme_or_default<'de, D: serde::Deserializer<'de>>(from: D) -> Result<ThemeChoice, D::Error> {
    let value = serde_json::Value::deserialize(from)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}

/// Where the settings are kept on this system, if it says where such
/// things go: `~/Library/Application Support/Orion` on macOS, `%APPDATA%\Orion`
/// on Windows, `$XDG_CONFIG_HOME/orion` or `~/.config/orion` elsewhere.
pub fn default_file() -> Option<PathBuf> {
    let folder = if cfg!(target_os = "macos") {
        home()?.join("Library/Application Support/Orion")
    } else if cfg!(windows) {
        PathBuf::from(env::var_os("APPDATA")?).join("Orion")
    } else {
        match env::var_os("XDG_CONFIG_HOME") {
            Some(config) if !config.is_empty() => PathBuf::from(config).join("orion"),
            _ => home()?.join(".config/orion"),
        }
    };
    Some(folder.join("settings.json"))
}

fn home() -> Option<PathBuf> {
    env::var_os("HOME")
        .filter(|home| !home.is_empty())
        .map(PathBuf::from)
}

/// Reads the settings in `file`; the defaults if there are none to be had.
pub fn load(file: &Path) -> Settings {
    fs::read_to_string(file)
        .ok()
        .and_then(|json| serde_json::from_str(&json).ok())
        .unwrap_or_default()
}

/// Writes `settings` to `file`, making its folder if need be.
pub fn save(file: &Path, settings: &Settings) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    let mut json = serde_json::to_string_pretty(settings)?;
    json.push('\n');
    fs::write(file, json)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_file(name: &str) -> PathBuf {
        let folder = env::temp_dir().join(format!("orion-settings-{name}-{}", std::process::id()));
        fs::remove_dir_all(&folder).ok();
        folder.join("nested/settings.json")
    }

    #[test]
    fn saved_settings_are_read_back() {
        let file = temp_file("round-trip");
        for theme in [ThemeChoice::System, ThemeChoice::Dark, ThemeChoice::Light] {
            let settings = Settings { theme };
            save(&file, &settings).unwrap();
            assert_eq!(load(&file), settings);
        }
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            "{\n  \"theme\": \"light\"\n}\n"
        );
        fs::remove_dir_all(file.parent().unwrap().parent().unwrap()).ok();
    }

    #[test]
    fn missing_or_broken_settings_are_the_defaults() {
        let file = temp_file("broken");
        assert_eq!(load(&file), Settings::default());
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        for broken in [
            "",
            "not json",
            "[]",
            "{}",
            "{\"theme\": \"sepia\"}",
            "{\"theme\": 3}",
        ] {
            fs::write(&file, broken).unwrap();
            assert_eq!(load(&file), Settings::default(), "{broken}");
        }
        // What is understood is kept, whatever else is in the file.
        fs::write(&file, "{\"theme\": \"dark\", \"font\": \"big\"}").unwrap();
        assert_eq!(load(&file).theme, ThemeChoice::Dark);
        fs::remove_dir_all(file.parent().unwrap().parent().unwrap()).ok();
    }

    #[test]
    fn the_system_decides_only_when_asked_to() {
        assert!(ThemeChoice::System.is_dark(true));
        assert!(!ThemeChoice::System.is_dark(false));
        assert!(ThemeChoice::Dark.is_dark(false));
        assert!(!ThemeChoice::Light.is_dark(true));
    }
}
