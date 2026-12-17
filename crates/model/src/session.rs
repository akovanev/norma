//! What was left open in a workspace, kept between runs so that it is
//! there again the next time: for now, its terminals. Knows nothing about
//! the UI.
//!
//! This is the app's own memory, not the user's: it is kept in the app's
//! folder beside the settings, never in the `.orion-workspace` file, which
//! is only written when the user saves it.
//!
//! There is one small JSON file for each workspace file, and for each set
//! of folders opened without one, named after a hash of what is open:
//!
//! ```json
//! {
//!   "active": 1,
//!   "height": 220.0,
//!   "shown": true,
//!   "terminals": [
//!     { "folder": "/work/app", "number": 1 },
//!     { "folder": "/work/app/api", "name": "server", "number": 2 }
//!   ],
//!   "workspace": "/work/team.orion-workspace"
//! }
//! ```
//!
//! With folders and no workspace file, `"folders": [...]` stands in place
//! of `"workspace"`. A file that is missing, or that can't be understood,
//! means there is nothing to bring back; whatever in it is understood is
//! used, and what is not is passed over.

use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
};

use serde_json::{Map, Value, json};

use crate::{file_ops, settings};

/// The most terminals that are brought back, whatever the file says.
pub const MOST_TERMINALS: usize = 32;

/// What a session is remembered for: a workspace file, or else the folders
/// that are open.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Key {
    workspace: Option<PathBuf>,
    /// Sorted, each once: the same folders in another order are the same.
    folders: Vec<PathBuf>,
}

impl Key {
    /// The key for what is open, or `None` when nothing is.
    pub fn of(workspace_file: Option<&Path>, folders: &[PathBuf]) -> Option<Key> {
        if let Some(file) = workspace_file {
            return Some(Key {
                workspace: Some(file.to_path_buf()),
                folders: Vec::new(),
            });
        }
        if folders.is_empty() {
            return None;
        }
        let mut folders = folders.to_vec();
        folders.sort();
        folders.dedup();
        Some(Key {
            workspace: None,
            folders,
        })
    }

    /// The name of the file this key's session is kept in. The same on
    /// every run and every system, which the standard hasher does not
    /// promise to be.
    pub(crate) fn file_name(&self) -> String {
        // FNV-1a, 64 bits.
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        let mut take = |bytes: &[u8]| {
            for byte in bytes.iter().chain(&[0]) {
                hash ^= u64::from(*byte);
                hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
            }
        };
        match &self.workspace {
            Some(file) => {
                take(b"workspace");
                take(file.to_string_lossy().as_bytes());
            }
            None => {
                take(b"folders");
                for folder in &self.folders {
                    take(folder.to_string_lossy().as_bytes());
                }
            }
        }
        format!("{hash:016x}.json")
    }

    /// The key as it is written in its file.
    pub(crate) fn write(&self, into: &mut Map<String, Value>) {
        let text = |path: &PathBuf| Value::from(path.to_string_lossy().into_owned());
        match &self.workspace {
            Some(file) => into.insert("workspace".into(), text(file)),
            None => into.insert(
                "folders".into(),
                Value::Array(self.folders.iter().map(text).collect()),
            ),
        };
    }

    /// Whether `file` says it was written for this key. Two keys can have
    /// the same hash.
    pub(crate) fn wrote(&self, file: &Map<String, Value>) -> bool {
        let mut own = Map::new();
        self.write(&mut own);
        own.iter()
            .all(|(name, value)| file.get(name) == Some(value))
            && file.contains_key("workspace") == self.workspace.is_some()
    }
}

/// One terminal that was open.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TerminalEntry {
    /// The number in its tab.
    pub number: usize,
    /// The name the user gave it, if they gave one.
    pub name: Option<String>,
    /// The folder it was in.
    pub folder: Option<PathBuf>,
}

/// The terminals that were open, in the order of their tabs.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Session {
    pub terminals: Vec<TerminalEntry>,
    /// Index in `terminals` of the one that was shown.
    pub active: usize,
    /// Whether the panel was shown, not hidden.
    pub shown: bool,
    /// How tall the panel was.
    pub height: Option<f32>,
}

impl Session {
    fn to_json(&self, key: &Key) -> Value {
        let mut file = Map::new();
        key.write(&mut file);
        file.insert("shown".into(), self.shown.into());
        if let Some(height) = self.height.filter(|height| height.is_finite()) {
            file.insert("height".into(), json!(height));
        }
        file.insert("active".into(), self.active.into());
        let terminals = self.terminals.iter().map(|terminal| {
            let mut entry = Map::new();
            entry.insert("number".into(), terminal.number.into());
            if let Some(name) = &terminal.name {
                entry.insert("name".into(), name.as_str().into());
            }
            if let Some(folder) = &terminal.folder {
                entry.insert(
                    "folder".into(),
                    folder.to_string_lossy().into_owned().into(),
                );
            }
            Value::Object(entry)
        });
        file.insert("terminals".into(), Value::Array(terminals.collect()));
        Value::Object(file)
    }

    /// What is understood of `file`, with everything in it brought within
    /// bounds.
    fn from_json(file: &Map<String, Value>) -> Session {
        let entries = file.get("terminals").and_then(Value::as_array);
        let mut terminals: Vec<TerminalEntry> = entries
            .into_iter()
            .flatten()
            // Something that is not a terminal as known here is passed over.
            .filter_map(Value::as_object)
            .take(MOST_TERMINALS)
            .map(|entry| TerminalEntry {
                number: entry
                    .get("number")
                    .and_then(Value::as_u64)
                    .and_then(|number| usize::try_from(number).ok())
                    .unwrap_or(0),
                name: entry
                    .get("name")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|name| !name.is_empty())
                    .map(str::to_string),
                folder: entry
                    .get("folder")
                    .and_then(Value::as_str)
                    .filter(|folder| !folder.is_empty())
                    .map(PathBuf::from),
            })
            .collect();
        // Each number once, counting on from the highest for the ones
        // that have none or share one.
        let mut highest = terminals.iter().map(|terminal| terminal.number).max();
        let mut seen = Vec::new();
        for terminal in &mut terminals {
            if terminal.number == 0 || seen.contains(&terminal.number) {
                terminal.number = highest.unwrap_or(0).saturating_add(1);
                highest = Some(terminal.number);
            }
            seen.push(terminal.number);
        }
        let active = file
            .get("active")
            .and_then(Value::as_u64)
            .and_then(|active| usize::try_from(active).ok())
            .unwrap_or(0)
            .min(terminals.len().saturating_sub(1));
        Session {
            terminals,
            active,
            // A file that does not say is from when the panel was shown.
            shown: file.get("shown").and_then(Value::as_bool).unwrap_or(true),
            height: file
                .get("height")
                .and_then(Value::as_f64)
                .map(|height| height as f32)
                .filter(|height| height.is_finite() && *height > 0.),
        }
    }
}

/// Where the sessions are kept on this system, if it says where such
/// things go: the folder `sessions` beside the settings file.
pub fn default_folder() -> Option<PathBuf> {
    Some(settings::default_file()?.parent()?.join("sessions"))
}

/// The folder the sessions are kept in, and what has been written there.
///
/// Reading and writing block, so they are for a background thread; any
/// number may run at once, in any order.
#[derive(Debug)]
pub struct Store {
    folder: PathBuf,
    /// The turn of the newest session written to each file, so that an
    /// older one that arrives late does not replace it.
    written: Mutex<HashMap<String, u64>>,
}

impl Store {
    pub fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            written: Mutex::new(HashMap::new()),
        }
    }

    /// Remembers `session` for `key`. `turn` says how new it is: one with
    /// a lower turn than the last one written for the key is dropped. A
    /// session with no terminals is forgotten instead.
    pub fn save(&self, turn: u64, key: &Key, session: &Session) -> io::Result<()> {
        let name = key.file_name();
        // Held while writing, so that two writes of one file are one after
        // the other and in order.
        let mut written = self.written.lock().unwrap_or_else(PoisonError::into_inner);
        if written.get(&name).is_some_and(|newest| *newest > turn) {
            return Ok(());
        }
        let file = self.folder.join(&name);
        if session.terminals.is_empty() {
            match fs::remove_file(&file) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
                _ => {}
            }
        } else {
            fs::create_dir_all(&self.folder)?;
            let mut json = serde_json::to_string_pretty(&session.to_json(key))?;
            json.push('\n');
            file_ops::write_file(&file, json.as_bytes())?;
        }
        written.insert(name, turn);
        Ok(())
    }

    /// What is remembered for `key`, if anything is. A terminal whose
    /// folder is no longer there comes back without one.
    pub fn load(&self, key: &Key) -> Option<Session> {
        let file = self.folder.join(key.file_name());
        let json = {
            // Not while the file is being written.
            let _written = self.written.lock().unwrap_or_else(PoisonError::into_inner);
            fs::read_to_string(file).ok()?
        };
        let value: Value = serde_json::from_str(&json).ok()?;
        let file = value.as_object()?;
        if !key.wrote(file) {
            return None;
        }
        let mut session = Session::from_json(file);
        if session.terminals.is_empty() {
            return None;
        }
        for terminal in &mut session.terminals {
            terminal.folder = terminal.folder.take().filter(|folder| folder.is_dir());
        }
        Some(session)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_folder(name: &str) -> PathBuf {
        let folder =
            std::env::temp_dir().join(format!("orion-session-{name}-{}", std::process::id()));
        fs::remove_dir_all(&folder).ok();
        fs::create_dir_all(&folder).unwrap();
        fs::canonicalize(folder).unwrap()
    }

    fn folders_key(folders: &[&Path]) -> Key {
        let folders: Vec<PathBuf> = folders.iter().map(|folder| folder.to_path_buf()).collect();
        Key::of(None, &folders).unwrap()
    }

    fn sample(folder: &Path) -> Session {
        Session {
            terminals: vec![
                TerminalEntry {
                    number: 1,
                    name: None,
                    folder: Some(folder.to_path_buf()),
                },
                TerminalEntry {
                    number: 3,
                    name: Some("server".into()),
                    folder: None,
                },
            ],
            active: 1,
            shown: false,
            height: Some(310.),
        }
    }

    #[test]
    fn a_saved_session_is_read_back() {
        let temp = temp_folder("round-trip");
        // The folder of sessions is made when the first one is written.
        let store = Store::new(temp.join("app/sessions"));
        let key = folders_key(&[&temp]);
        assert_eq!(store.load(&key), None);
        let session = sample(&temp);
        store.save(1, &key, &session).unwrap();
        assert_eq!(store.load(&key), Some(session.clone()));
        // And by a later run, which starts with nothing in mind.
        let later = Store::new(temp.join("app/sessions"));
        assert_eq!(later.load(&key), Some(session));

        // As text, whatever order its parts are written in.
        let file = temp.join("app/sessions").join(key.file_name());
        let written: Value = serde_json::from_str(&fs::read_to_string(file).unwrap()).unwrap();
        let folder = temp.to_string_lossy();
        assert_eq!(
            written,
            json!({
                "folders": [folder],
                "shown": false,
                "height": 310.0,
                "active": 1,
                "terminals": [
                    { "number": 1, "folder": folder },
                    { "number": 3, "name": "server" }
                ]
            })
        );
        fs::remove_dir_all(temp).ok();
    }

    #[test]
    fn each_workspace_and_set_of_folders_has_its_own() {
        let temp = temp_folder("keys");
        let (a, b) = (temp.join("a"), temp.join("b"));
        let store = Store::new(temp.join("sessions"));
        let workspace = Key::of(
            Some(&temp.join("team.orion-workspace")),
            std::slice::from_ref(&a),
        )
        .unwrap();
        let one = folders_key(&[&a]);
        let both = folders_key(&[&a, &b]);
        assert_eq!(Key::of(None, &[]), None);
        // The order the folders are in, and one named twice, change nothing.
        assert_eq!(both, folders_key(&[&b, &a, &b]));
        // A workspace file is the same whatever folders it lists today.
        assert_eq!(
            workspace,
            Key::of(Some(&temp.join("team.orion-workspace")), &[]).unwrap()
        );

        let named = |name: &str| Session {
            terminals: vec![TerminalEntry {
                number: 1,
                name: Some(name.into()),
                folder: None,
            }],
            shown: true,
            ..Session::default()
        };
        store.save(1, &workspace, &named("workspace")).unwrap();
        store.save(1, &one, &named("one")).unwrap();
        store.save(1, &both, &named("both")).unwrap();
        assert_eq!(store.load(&workspace), Some(named("workspace")));
        assert_eq!(store.load(&one), Some(named("one")));
        assert_eq!(store.load(&both), Some(named("both")));
        // The names of the files don't change from run to run.
        assert_eq!(
            Key::of(None, &[PathBuf::from("/work/app")])
                .unwrap()
                .file_name(),
            "7a7fca187bd4d9e2.json"
        );

        // A file written for something else that happens to have the same
        // name is not taken for this key's.
        let other = store.folder.join(one.file_name());
        fs::write(
            &other,
            "{\"folders\": [\"/elsewhere\"], \"terminals\": [{\"number\": 1}]}",
        )
        .unwrap();
        assert_eq!(store.load(&one), None);
        fs::write(
            &other,
            "{\"workspace\": \"/x.orion-workspace\", \"terminals\": [{\"number\": 1}]}",
        )
        .unwrap();
        assert_eq!(store.load(&one), None);
        fs::remove_dir_all(temp).ok();
    }

    #[test]
    fn no_terminals_is_nothing_to_remember() {
        let temp = temp_folder("empty");
        let store = Store::new(temp.join("sessions"));
        let key = folders_key(&[&temp]);
        // Nothing is made on disk for it.
        store.save(1, &key, &Session::default()).unwrap();
        assert!(!temp.join("sessions").exists());
        store.save(2, &key, &sample(&temp)).unwrap();
        store.save(3, &key, &Session::default()).unwrap();
        assert_eq!(store.load(&key), None);
        assert!(!temp.join("sessions").join(key.file_name()).exists());
        fs::remove_dir_all(temp).ok();
    }

    #[test]
    fn an_older_session_does_not_replace_a_newer_one() {
        let temp = temp_folder("turns");
        let store = Store::new(temp.join("sessions"));
        let key = folders_key(&[&temp]);
        let other = folders_key(&[&temp.join("other")]);
        let newer = sample(&temp);
        let older = Session {
            active: 0,
            ..newer.clone()
        };
        store.save(5, &key, &newer).unwrap();
        store.save(4, &key, &older).unwrap();
        assert_eq!(store.load(&key), Some(newer));
        // Turns are counted for each key by itself.
        store.save(2, &other, &older).unwrap();
        assert_eq!(store.load(&other), Some(older.clone()));
        // And forgetting counts as writing.
        store.save(7, &key, &Session::default()).unwrap();
        store.save(6, &key, &older).unwrap();
        assert_eq!(store.load(&key), None);
        fs::remove_dir_all(temp).ok();
    }

    #[test]
    fn a_missing_or_broken_file_is_nothing_to_bring_back() {
        let temp = temp_folder("broken");
        let store = Store::new(temp.clone());
        let key = folders_key(&[&temp]);
        let file = temp.join(key.file_name());
        let folder = serde_json::to_string(&temp.to_string_lossy()).unwrap();
        assert_eq!(store.load(&key), None);
        for broken in [
            "".to_string(),
            "not json".to_string(),
            "[]".to_string(),
            "{}".to_string(),
            format!("{{\"folders\": [{folder}]}}"),
            format!("{{\"folders\": [{folder}], \"terminals\": 3}}"),
            format!("{{\"folders\": [{folder}], \"terminals\": []}}"),
            format!("{{\"folders\": [{folder}], \"terminals\": [7, \"x\"]}}"),
        ] {
            fs::write(&file, &broken).unwrap();
            assert_eq!(store.load(&key), None, "{broken}");
        }
        fs::remove_dir_all(temp).ok();
    }

    #[test]
    fn what_is_understood_is_used_and_kept_within_bounds() {
        let temp = temp_folder("lenient");
        let store = Store::new(temp.clone());
        let key = folders_key(&[&temp]);
        let file = temp.join(key.file_name());
        let folder = serde_json::to_string(&temp.to_string_lossy()).unwrap();
        // Things a newer version might write, kinds that are wrong, a
        // number used twice, a folder that is gone, a name of blanks.
        fs::write(
            &file,
            format!(
                "{{\"folders\": [{folder}], \"version\": 9, \"active\": 40, \"shown\": \"yes\",
                  \"height\": \"tall\", \"terminals\": [
                    {{\"number\": 2, \"name\": \" build \", \"folder\": {folder}, \"colour\": \"red\"}},
                    null,
                    {{\"number\": 2, \"name\": 5, \"folder\": \"/no/such/folder/anywhere\"}},
                    {{\"name\": \"  \"}}
                  ]}}"
            ),
        )
        .unwrap();
        let entry = |number, name: Option<&str>, folder: Option<&Path>| TerminalEntry {
            number,
            name: name.map(str::to_string),
            folder: folder.map(Path::to_path_buf),
        };
        assert_eq!(
            store.load(&key),
            Some(Session {
                terminals: vec![
                    entry(2, Some("build"), Some(&temp)),
                    entry(3, None, None),
                    entry(4, None, None),
                ],
                active: 2,
                shown: true,
                height: None,
            })
        );

        // No more terminals than a person would have opened.
        let many: Vec<String> = (1..=100)
            .map(|number| format!("{{\"number\": {number}}}"))
            .collect();
        fs::write(
            &file,
            format!(
                "{{\"folders\": [{folder}], \"height\": -4, \"terminals\": [{}]}}",
                many.join(",")
            ),
        )
        .unwrap();
        let session = store.load(&key).unwrap();
        assert_eq!(session.terminals.len(), MOST_TERMINALS);
        assert_eq!(session.height, None);
        fs::remove_dir_all(temp).ok();
    }
}
