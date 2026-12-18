//! What the user chose for the app as a whole, kept between runs. Knows
//! nothing about the UI.
//!
//! The file is JSON:
//!
//! ```json
//! { "theme": "system", "font_size": 13, "explorer_font_size": 13, "sessions_font_size": 13 }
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
/// The size of the text of the sidebar (the tree, Git, Search) and of the
/// list of sessions when nothing else is chosen: what they were drawn at
/// before they could be chosen.
pub const DEFAULT_LIST_FONT_SIZE: u32 = 13;
/// The sizes of the text of the sidebar and of the sessions there are to
/// choose from: no larger than what the bars over them, as tall as the
/// rows of tabs, still hold.
pub const LIST_FONT_SIZES: RangeInclusive<u32> = 8..=20;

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
    /// The size of the text of the sidebar: the tree, Git and Search.
    /// Anything but a whole number in [`LIST_FONT_SIZES`] reads as
    /// [`DEFAULT_LIST_FONT_SIZE`].
    #[serde(
        default = "default_list_font_size",
        deserialize_with = "list_font_size_or_default"
    )]
    pub explorer_font_size: u32,
    /// The size of the text of the list of sessions and of the agents
    /// under it, read as [`Self::explorer_font_size`] is.
    #[serde(
        default = "default_list_font_size",
        deserialize_with = "list_font_size_or_default"
    )]
    pub sessions_font_size: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: ThemeChoice::default(),
            font_size: DEFAULT_FONT_SIZE,
            explorer_font_size: DEFAULT_LIST_FONT_SIZE,
            sessions_font_size: DEFAULT_LIST_FONT_SIZE,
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
    size_or_default(from, FONT_SIZES, DEFAULT_FONT_SIZE)
}

fn default_list_font_size() -> u32 {
    DEFAULT_LIST_FONT_SIZE
}

fn list_font_size_or_default<'de, D: serde::Deserializer<'de>>(from: D) -> Result<u32, D::Error> {
    size_or_default(from, LIST_FONT_SIZES, DEFAULT_LIST_FONT_SIZE)
}

/// A whole number in `sizes`, or `default` for anything else.
fn size_or_default<'de, D: serde::Deserializer<'de>>(
    from: D,
    sizes: RangeInclusive<u32>,
    default: u32,
) -> Result<u32, D::Error> {
    let value = serde_json::Value::deserialize(from)?;
    Ok(value
        .as_u64()
        .and_then(|size| u32::try_from(size).ok())
        .filter(|size| sizes.contains(size))
        .unwrap_or(default))
}

/// Where the settings are kept on this system, if it says where such
/// things go: `~/Library/Application Support/Norma` on macOS, `%APPDATA%\Norma`
/// on Windows, `$XDG_CONFIG_HOME/norma` or `~/.config/norma` elsewhere.
pub fn default_file() -> Option<PathBuf> {
    let folder = if cfg!(target_os = "macos") {
        home()?.join("Library/Application Support/Norma")
    } else if cfg!(windows) {
        PathBuf::from(env::var_os("APPDATA")?).join("Norma")
    } else {
        match env::var_os("XDG_CONFIG_HOME") {
            Some(config) if !config.is_empty() => PathBuf::from(config).join("norma"),
            _ => home()?.join(".config/norma"),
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
        let folder = env::temp_dir().join(format!("norma-settings-{name}-{}", std::process::id()));
        fs::remove_dir_all(&folder).ok();
        folder.join("nested/settings.json")
    }

    #[test]
    fn saved_settings_are_read_back() {
        let file = temp_file("round-trip");
        for theme in [ThemeChoice::System, ThemeChoice::Dark, ThemeChoice::Light] {
            for font_size in [8, DEFAULT_FONT_SIZE, 32] {
                for (explorer_font_size, sessions_font_size) in [(8, 20), (13, 13), (20, 9)] {
                    let settings = Settings {
                        theme,
                        font_size,
                        explorer_font_size,
                        sessions_font_size,
                    };
                    save(&file, &settings).unwrap();
                    assert_eq!(load(&file), settings);
                }
            }
        }
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            "{\n  \"theme\": \"light\",\n  \"font_size\": 32,\n  \
             \"explorer_font_size\": 20,\n  \"sessions_font_size\": 9\n}\n"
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
                ..Settings::default()
            }
        );
        fs::remove_dir_all(file.parent().unwrap().parent().unwrap()).ok();
    }

    #[test]
    fn list_font_sizes_out_of_range_are_the_default() {
        let file = temp_file("list-font-sizes");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        for (value, size) in [
            ("8", 8),
            ("15", 15),
            ("20", 20),
            ("7", DEFAULT_LIST_FONT_SIZE),
            ("21", DEFAULT_LIST_FONT_SIZE),
            ("32", DEFAULT_LIST_FONT_SIZE),
            ("-3", DEFAULT_LIST_FONT_SIZE),
            ("14.5", DEFAULT_LIST_FONT_SIZE),
            ("\"big\"", DEFAULT_LIST_FONT_SIZE),
            ("null", DEFAULT_LIST_FONT_SIZE),
        ] {
            for key in ["explorer_font_size", "sessions_font_size"] {
                let json = format!("{{\"font_size\": 20, \"{key}\": {value}}}");
                fs::write(&file, &json).unwrap();
                let read = load(&file);
                let (asked, other) = match key {
                    "explorer_font_size" => (read.explorer_font_size, read.sessions_font_size),
                    _ => (read.sessions_font_size, read.explorer_font_size),
                };
                assert_eq!(asked, size, "{json}");
                // The other sizes are kept as they were.
                assert_eq!(other, DEFAULT_LIST_FONT_SIZE, "{json}");
                assert_eq!(read.font_size, 20, "{json}");
            }
        }
        fs::remove_dir_all(file.parent().unwrap().parent().unwrap()).ok();
    }

    #[test]
    fn a_file_from_before_the_list_sizes_reads_their_defaults() {
        let file = temp_file("older");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, "{\n  \"theme\": \"dark\",\n  \"font_size\": 16\n}\n").unwrap();
        assert_eq!(
            load(&file),
            Settings {
                theme: ThemeChoice::Dark,
                font_size: 16,
                explorer_font_size: DEFAULT_LIST_FONT_SIZE,
                sessions_font_size: DEFAULT_LIST_FONT_SIZE,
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
