//! What the user chose for the app as a whole, kept between runs. Knows
//! nothing about the UI.
//!
//! The file is JSON:
//!
//! ```json
//! { "theme": "system", "font_size": 13 }
//! ```
//!
//! A file that is missing, or that can't be understood, gives the defaults:
//! a broken settings file must not keep the app from starting.

use std::{
    env, fs, io,
    ops::RangeInclusive,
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

/// The size of the code font when nothing else is chosen, in points.
pub const DEFAULT_FONT_SIZE: u32 = 13;
/// The sizes of the code font there are to choose from.
pub const FONT_SIZES: RangeInclusive<u32> = 8..=32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    /// Anything unknown in the file, such as a theme of a newer version,
    /// reads as the default.
    #[serde(default, deserialize_with = "theme_or_default")]
    pub theme: ThemeChoice,
    /// The size of the text of files and terminals. Anything but a whole
    /// number in [`FONT_SIZES`] reads as [`DEFAULT_FONT_SIZE`].
    #[serde(
        default = "default_font_size",
        deserialize_with = "font_size_or_default"
    )]
    pub font_size: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: ThemeChoice::default(),
            font_size: DEFAULT_FONT_SIZE,
        }
    }
}

fn theme_or_default<'de, D: serde::Deserializer<'de>>(from: D) -> Result<ThemeChoice, D::Error> {
    let value = serde_json::Value::deserialize(from)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}

fn default_font_size() -> u32 {
    DEFAULT_FONT_SIZE
}

fn font_size_or_default<'de, D: serde::Deserializer<'de>>(from: D) -> Result<u32, D::Error> {
    let value = serde_json::Value::deserialize(from)?;
    Ok(value
        .as_u64()
        .and_then(|size| u32::try_from(size).ok())
        .filter(|size| FONT_SIZES.contains(size))
        .unwrap_or(DEFAULT_FONT_SIZE))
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
            for font_size in [8, DEFAULT_FONT_SIZE, 32] {
                let settings = Settings { theme, font_size };
                save(&file, &settings).unwrap();
                assert_eq!(load(&file), settings);
            }
        }
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            "{\n  \"theme\": \"light\",\n  \"font_size\": 32\n}\n"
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
        assert_eq!(load(&file).font_size, DEFAULT_FONT_SIZE);
        fs::remove_dir_all(file.parent().unwrap().parent().unwrap()).ok();
    }

    #[test]
    fn a_font_size_out_of_range_is_the_default() {
        let file = temp_file("font-size");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        for (json, size) in [
            ("{}", DEFAULT_FONT_SIZE),
            ("{\"font_size\": 8}", 8),
            ("{\"font_size\": 20}", 20),
            ("{\"font_size\": 32}", 32),
            ("{\"font_size\": 7}", DEFAULT_FONT_SIZE),
            ("{\"font_size\": 33}", DEFAULT_FONT_SIZE),
            ("{\"font_size\": 0}", DEFAULT_FONT_SIZE),
            ("{\"font_size\": -14}", DEFAULT_FONT_SIZE),
            ("{\"font_size\": 14.5}", DEFAULT_FONT_SIZE),
            ("{\"font_size\": 99999999999}", DEFAULT_FONT_SIZE),
            ("{\"font_size\": \"big\"}", DEFAULT_FONT_SIZE),
            ("{\"font_size\": null}", DEFAULT_FONT_SIZE),
        ] {
            fs::write(&file, json).unwrap();
            assert_eq!(load(&file).font_size, size, "{json}");
        }
        // A size out of range leaves the theme as it was chosen.
        fs::write(&file, "{\"theme\": \"light\", \"font_size\": 100}").unwrap();
        assert_eq!(
            load(&file),
            Settings {
                theme: ThemeChoice::Light,
                font_size: DEFAULT_FONT_SIZE,
            }
        );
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
