//! What was opened lately, newest first, for opening it again: sets of
//! folders opened together, and workspace files. Knows nothing about the
//! UI.
//!
//! Kept in the app's own folder beside the settings, as JSON:
//!
//! ```json
//! {
//!   "recent": [
//!     { "workspace": "/work/team.orion-workspace" },
//!     { "folders": ["/work/app", "/work/docs"] }
//!   ]
//! }
//! ```
//!
//! A file that is missing, or that can't be understood, is an empty list;
//! an entry in it that can't be understood is passed over, and the rest
//! are kept.

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
};

use serde_json::{Map, Value};

use crate::{
    file_ops,
    paths::{display_name, workspace_name},
    settings,
};

/// The most entries that are kept.
pub const MOST: usize = 10;

/// Something that was opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    /// Folders opened together without a workspace file, in the order
    /// they were opened in. Never empty.
    Folders(Vec<PathBuf>),
    /// A workspace file.
    Workspace(PathBuf),
}

impl Entry {
    /// What is open: the workspace file, or else the folders; `None` when
    /// nothing is.
    pub fn of(workspace_file: Option<&Path>, folders: &[PathBuf]) -> Option<Entry> {
        if let Some(file) = workspace_file {
            return Some(Entry::Workspace(file.to_path_buf()));
        }
        let mut unique: Vec<PathBuf> = Vec::new();
        for folder in folders {
            if !unique.contains(folder) {
                unique.push(folder.clone());
            }
        }
        (!unique.is_empty()).then_some(Entry::Folders(unique))
    }

    /// Whether the two are the same thing opened: the same folders in
    /// another order are.
    pub fn is_same(&self, other: &Entry) -> bool {
        match (self, other) {
            (Entry::Workspace(one), Entry::Workspace(other)) => one == other,
            (Entry::Folders(one), Entry::Folders(other)) => {
                let sorted = |folders: &[PathBuf]| {
                    let mut folders = folders.to_vec();
                    folders.sort();
                    folders.dedup();
                    folders
                };
                sorted(one) == sorted(other)
            }
            _ => false,
        }
    }

    /// The paths it stands for: the folders, or the workspace file.
    pub fn paths(&self) -> &[PathBuf] {
        match self {
            Entry::Folders(folders) => folders,
            Entry::Workspace(file) => std::slice::from_ref(file),
        }
    }

    /// Its name as shown: the workspace's, or the folders' one after the
    /// other.
    pub fn name(&self) -> String {
        match self {
            Entry::Workspace(file) => workspace_name(file),
            Entry::Folders(folders) => folders
                .iter()
                .map(|folder| display_name(folder))
                .collect::<Vec<_>>()
                .join(", "),
        }
    }

    /// Where it is, as shown: each path in full, with `~` for `home`.
    pub fn location(&self, home: Option<&Path>) -> String {
        self.paths()
            .iter()
            .map(|path| with_tilde(path, home))
            .collect::<Vec<_>>()
            .join(", ")
    }

    fn to_json(&self) -> Value {
        let text = |path: &PathBuf| Value::from(path.to_string_lossy().into_owned());
        let mut entry = Map::new();
        match self {
            Entry::Workspace(file) => entry.insert("workspace".into(), text(file)),
            Entry::Folders(folders) => entry.insert(
                "folders".into(),
                Value::Array(folders.iter().map(text).collect()),
            ),
        };
        Value::Object(entry)
    }

    fn from_json(value: &Value) -> Option<Entry> {
        let entry = value.as_object()?;
        let path = |value: &Value| {
            value
                .as_str()
                .filter(|path| !path.is_empty())
                .map(PathBuf::from)
        };
        if let Some(file) = entry.get("workspace") {
            return path(file).map(Entry::Workspace);
        }
        let folders: Vec<PathBuf> = entry
            .get("folders")?
            .as_array()?
            .iter()
            .filter_map(path)
            .collect();
        Entry::of(None, &folders)
    }
}

/// `path` as text, with `~` in place of `home` at its start.
pub fn with_tilde(path: &Path, home: Option<&Path>) -> String {
    if let Some(rest) = home
        .filter(|home| !home.as_os_str().is_empty())
        .and_then(|home| path.strip_prefix(home).ok())
    {
        if rest.as_os_str().is_empty() {
            return "~".to_string();
        }
        return Path::new("~").join(rest).to_string_lossy().into_owned();
    }
    path.to_string_lossy().into_owned()
}

/// What was opened lately, newest first, each once, at most [`MOST`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Recent {
    entries: Vec<Entry>,
}

impl Recent {
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Puts `entry` first, taking it out from further down if it was there
    /// already. Whether the list changed.
    pub fn add(&mut self, entry: Entry) -> bool {
        if self.entries.first() == Some(&entry) {
            return false;
        }
        self.entries.retain(|other| !other.is_same(&entry));
        self.entries.insert(0, entry);
        self.entries.truncate(MOST);
        true
    }

    /// Takes `entry` out. Whether it was there.
    pub fn remove(&mut self, entry: &Entry) -> bool {
        let before = self.entries.len();
        self.entries.retain(|other| !other.is_same(entry));
        self.entries.len() != before
    }

    /// Forgets everything. Whether there was anything.
    pub fn clear(&mut self) -> bool {
        let had = !self.entries.is_empty();
        self.entries.clear();
        had
    }

    /// `newer` laid over this list: its entries first, in its order, then
    /// the rest of this one.
    pub fn under(mut self, newer: &Recent) -> Recent {
        for entry in newer.entries.iter().rev() {
            self.add(entry.clone());
        }
        self
    }

    fn to_json(&self) -> Value {
        let mut file = Map::new();
        file.insert(
            "recent".into(),
            Value::Array(self.entries.iter().map(Entry::to_json).collect()),
        );
        Value::Object(file)
    }

    fn from_json(value: &Value) -> Recent {
        let mut recent = Recent::default();
        let entries = value
            .as_object()
            .and_then(|file| file.get("recent"))
            .and_then(Value::as_array);
        // Oldest first, so that the newest ends up on top; an entry that
        // comes twice is kept where it is newest.
        for entry in entries.into_iter().flatten().rev() {
            if let Some(entry) = Entry::from_json(entry) {
                recent.add(entry);
            }
        }
        recent
    }
}

/// Where the list is kept on this system, if it says where such things
/// go: `recent.json` beside the settings file.
pub fn default_file() -> Option<PathBuf> {
    Some(settings::default_file()?.parent()?.join("recent.json"))
}

/// The file the list is kept in, and how new what was written there last
/// is.
///
/// Reading and writing block, so they are for a background thread; any
/// number may run at once, in any order.
#[derive(Debug)]
pub struct Store {
    file: PathBuf,
    /// The turn of the newest list written, so that an older one that
    /// arrives late does not replace it.
    written: Mutex<u64>,
}

impl Store {
    pub fn new(file: PathBuf) -> Self {
        Self {
            file,
            written: Mutex::new(0),
        }
    }

    /// The list that is kept; an empty one if there is none to be had.
    pub fn load(&self) -> Recent {
        let json = {
            // Not while the file is being written.
            let _written = self.written.lock().unwrap_or_else(PoisonError::into_inner);
            fs::read_to_string(&self.file)
        };
        json.ok()
            .and_then(|json| serde_json::from_str::<Value>(&json).ok())
            .map(|value| Recent::from_json(&value))
            .unwrap_or_default()
    }

    /// Keeps `recent`. `turn` says how new it is: one with a lower turn
    /// than the last one written is dropped.
    pub fn save(&self, turn: u64, recent: &Recent) -> io::Result<()> {
        // Held while writing, so that two writes are one after the other.
        let mut written = self.written.lock().unwrap_or_else(PoisonError::into_inner);
        if *written > turn {
            return Ok(());
        }
        if let Some(folder) = self.file.parent() {
            fs::create_dir_all(folder)?;
        }
        let mut json = serde_json::to_string_pretty(&recent.to_json())?;
        json.push('\n');
        file_ops::write_file(&self.file, json.as_bytes())?;
        *written = turn;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_file(name: &str) -> PathBuf {
        let folder =
            std::env::temp_dir().join(format!("orion-recent-{name}-{}", std::process::id()));
        fs::remove_dir_all(&folder).ok();
        folder.join("nested/recent.json")
    }

    fn folders(paths: &[&str]) -> Entry {
        Entry::Folders(paths.iter().map(PathBuf::from).collect())
    }

    fn workspace(path: &str) -> Entry {
        Entry::Workspace(PathBuf::from(path))
    }

    #[test]
    fn what_is_open_is_the_workspace_or_else_the_folders() {
        let open = [
            PathBuf::from("/a"),
            PathBuf::from("/b"),
            PathBuf::from("/a"),
        ];
        assert_eq!(
            Entry::of(Some(Path::new("/w.orion-workspace")), &open),
            Some(workspace("/w.orion-workspace"))
        );
        assert_eq!(Entry::of(None, &open), Some(folders(&["/a", "/b"])));
        assert_eq!(Entry::of(None, &[]), None);
    }

    #[test]
    fn the_newest_is_first_each_once_and_at_most_ten() {
        let mut recent = Recent::default();
        assert!(recent.add(folders(&["/a"])));
        assert!(recent.add(workspace("/w.orion-workspace")));
        assert!(recent.add(folders(&["/b", "/c"])));
        // Opening the first again moves it to the top.
        assert!(recent.add(folders(&["/a"])));
        assert_eq!(
            recent.entries(),
            [
                folders(&["/a"]),
                folders(&["/b", "/c"]),
                workspace("/w.orion-workspace"),
            ]
        );
        // What is on top already changes nothing.
        assert!(!recent.add(folders(&["/a"])));
        // The same folders in another order are the same, kept in the
        // order of the latest opening.
        assert!(recent.add(folders(&["/c", "/b"])));
        assert_eq!(recent.entries().len(), 3);
        assert_eq!(recent.entries()[0], folders(&["/c", "/b"]));
        // A folder and a workspace file are never the same.
        assert!(!folders(&["/w.orion-workspace"]).is_same(&workspace("/w.orion-workspace")));

        for index in 0..20 {
            recent.add(folders(&[&format!("/f{index}")]));
        }
        assert_eq!(recent.entries().len(), MOST);
        assert_eq!(recent.entries()[0], folders(&["/f19"]));
        assert_eq!(recent.entries()[MOST - 1], folders(&["/f10"]));

        assert!(recent.remove(&folders(&["/f15"])));
        assert!(!recent.remove(&folders(&["/f15"])));
        assert_eq!(recent.entries().len(), MOST - 1);
        assert!(recent.clear());
        assert!(!recent.clear());
        assert!(recent.is_empty());
    }

    #[test]
    fn a_newer_list_is_laid_over_an_older_one() {
        let mut older = Recent::default();
        older.add(folders(&["/a"]));
        older.add(folders(&["/b"]));
        let mut newer = Recent::default();
        newer.add(folders(&["/a"]));
        newer.add(workspace("/w.orion-workspace"));
        assert_eq!(
            older.under(&newer).entries(),
            [
                workspace("/w.orion-workspace"),
                folders(&["/a"]),
                folders(&["/b"]),
            ]
        );
    }

    #[test]
    fn names_and_places_as_shown() {
        let home = Path::new("/Users/me");
        let both = folders(&["/Users/me/work/app", "/srv/docs"]);
        assert_eq!(both.name(), "app, docs");
        assert_eq!(both.location(Some(home)), "~/work/app, /srv/docs");
        assert_eq!(both.location(None), "/Users/me/work/app, /srv/docs");
        let team = workspace("/Users/me/team.orion-workspace");
        assert_eq!(team.name(), "team");
        assert_eq!(team.location(Some(home)), "~/team.orion-workspace");
        assert_eq!(with_tilde(home, Some(home)), "~");
        // Only whole folder names count.
        assert_eq!(
            with_tilde(Path::new("/Users/meadow"), Some(home)),
            "/Users/meadow"
        );
        assert_eq!(with_tilde(home, Some(Path::new(""))), "/Users/me");
    }

    #[test]
    fn a_kept_list_is_read_back() {
        let file = temp_file("round-trip");
        let store = Store::new(file.clone());
        assert!(store.load().is_empty());
        let mut recent = Recent::default();
        recent.add(folders(&["/a", "/b"]));
        recent.add(workspace("/w.orion-workspace"));
        store.save(1, &recent).unwrap();
        assert_eq!(store.load(), recent);
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            "{\n  \"recent\": [\n    {\n      \"workspace\": \"/w.orion-workspace\"\n    },\n    \
             {\n      \"folders\": [\n        \"/a\",\n        \"/b\"\n      ]\n    }\n  ]\n}\n"
        );
        // An older list that arrives late is dropped.
        store.save(0, &Recent::default()).unwrap();
        assert_eq!(store.load(), recent);
        store.save(2, &Recent::default()).unwrap();
        assert!(store.load().is_empty());
        fs::remove_dir_all(file.parent().unwrap().parent().unwrap()).ok();
    }

    #[test]
    fn what_is_not_understood_is_passed_over() {
        let file = temp_file("broken");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        let store = Store::new(file.clone());
        for broken in ["", "not json", "[]", "{}", "{\"recent\": 3}"] {
            fs::write(&file, broken).unwrap();
            assert!(store.load().is_empty(), "{broken}");
        }
        let mut lines = vec![
            "{\"workspace\": \"/w.orion-workspace\"}".to_string(),
            "3".into(),
            "{\"folders\": []}".into(),
            "{\"folders\": [\"\", 4, \"/a\"]}".into(),
            "{\"workspace\": \"\"}".into(),
            "{\"what\": \"/b\"}".into(),
            // Twice: the newer place counts.
            "{\"workspace\": \"/w.orion-workspace\"}".into(),
        ];
        for index in 0..20 {
            lines.push(format!("{{\"folders\": [\"/f{index}\"]}}"));
        }
        fs::write(&file, format!("{{\"recent\": [{}]}}", lines.join(","))).unwrap();
        let recent = store.load();
        assert_eq!(recent.entries().len(), MOST);
        assert_eq!(recent.entries()[0], workspace("/w.orion-workspace"));
        assert_eq!(recent.entries()[1], folders(&["/a"]));
        assert_eq!(recent.entries()[2], folders(&["/f0"]));
        fs::remove_dir_all(file.parent().unwrap().parent().unwrap()).ok();
    }
}
