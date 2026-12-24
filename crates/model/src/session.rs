//! What was left open in a workspace, kept between runs so that it is
//! there again the next time: its terminals, the panes of the editor with
//! their tabs, and how far the text was zoomed. Knows nothing about the
//! UI.
//!
//! This is the app's own memory, not the user's: it is kept in the app's
//! folder beside the settings, never in the `.norma-workspace` file, which
//! is only written when the user saves it.
//!
//! There is one small JSON file for each [`Key`]: a project, the place
//! with no project, or, as it was before there were projects, a workspace
//! file or a set of folders opened without one. It is named after a hash
//! of its key, and says its key (`"workspace"` here):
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
//!   "workspace": "/work/team.norma-workspace",
//!   "panes": [
//!     { "active": 1, "tabs": [
//!       { "path": "/work/app/README.md", "head": [0, 0] },
//!       { "path": "/work/app/src/main.rs", "anchor": [3, 0], "head": [4, 2],
//!         "top": 2, "folded": [10] }
//!     ] },
//!     { "tabs": [ { "path": "/work/app/README.md", "preview": true } ] }
//!   ],
//!   "active_pane": 0,
//!   "zoom": 120
//! }
//! ```
//!
//! With folders and no workspace file, `"folders": [...]` stands in place
//! of `"workspace"`; for a project, `"project": "<its id>"`; for the place
//! with no project, `"no_project": true`. Paths of tabs are written
//! whole, as they were on
//! disk. A place in a file is a line and a byte in it, counted from 0, as
//! `Buffer` counts them; `top` is the line at the top of the view. What
//! is as it would be anyway is left out: so a file written before tabs
//! were remembered is read as having none. A file that is missing, or
//! that can't be understood, means there is nothing to bring back;
//! whatever in it is understood is used, and what is not is passed over.

use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
};

use serde_json::{Map, Value, json};

use crate::{buffer::Position, file_ops, projects::ProjectId, settings};

/// The most terminals that are brought back, whatever the file says.
pub const MOST_TERMINALS: usize = 32;
/// The most panes that are brought back.
pub const MOST_PANES: usize = 16;
/// The most tabs of one pane that are brought back.
pub const MOST_TABS: usize = 200;
/// The most folded lines of one tab that are brought back.
pub const MOST_FOLDS: usize = 2000;
/// The zoom of text that is not zoomed, in percent.
const NO_ZOOM: u32 = 100;

/// The words a key is written with in a file kept for it, one for each
/// kind. None of them is a name of anything else in such a file.
const WORKSPACE: &str = "workspace";
const FOLDERS: &str = "folders";
const PROJECT: &str = "project";
const NO_PROJECT: &str = "no_project";

/// What something is kept for: a project, or the place with no project;
/// or, as it was before there were projects, a workspace file or else the
/// folders that are open. What was kept under one of those is adopted by
/// the project made of them (`projects::adopt`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Key {
    kind: Kind,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Kind {
    Workspace(PathBuf),
    /// Sorted as paths are, each once: the same folders in another order
    /// are the same. Not the order a project keeps its folders in.
    Folders(Vec<PathBuf>),
    /// Whatever folders the project has: attaching or removing one leaves
    /// what is kept for it where it is.
    Project(ProjectId),
    NoProject,
}

impl Key {
    /// The key for what is open, as it was before there were projects, or
    /// `None` when nothing is.
    pub fn of(workspace_file: Option<&Path>, folders: &[PathBuf]) -> Option<Key> {
        if let Some(file) = workspace_file {
            return Some(Key {
                kind: Kind::Workspace(file.to_path_buf()),
            });
        }
        if folders.is_empty() {
            return None;
        }
        let mut folders = folders.to_vec();
        folders.sort();
        folders.dedup();
        Some(Key {
            kind: Kind::Folders(folders),
        })
    }

    /// The key of the project `id`.
    pub fn project(id: &ProjectId) -> Key {
        Key {
            kind: Kind::Project(id.clone()),
        }
    }

    /// The key of the place with no project.
    pub fn no_project() -> Key {
        Key {
            kind: Kind::NoProject,
        }
    }

    /// The project this key is for, if it is for one.
    pub fn project_id(&self) -> Option<&ProjectId> {
        match &self.kind {
            Kind::Project(id) => Some(id),
            _ => None,
        }
    }

    /// Whether this is the key of the place with no project.
    pub fn is_no_project(&self) -> bool {
        self.kind == Kind::NoProject
    }

    /// The workspace file this key is for, if it is for one.
    pub(crate) fn workspace(&self) -> Option<&Path> {
        match &self.kind {
            Kind::Workspace(file) => Some(file),
            _ => None,
        }
    }

    /// The folders this key is for (none for any other kind), sorted.
    pub(crate) fn folders(&self) -> &[PathBuf] {
        match &self.kind {
            Kind::Folders(folders) => folders,
            _ => &[],
        }
    }

    /// The name of the file this key's session is kept in. The same on
    /// every run and every system, which the standard hasher does not
    /// promise to be. **Never to change for a kind that is there**: what
    /// is kept is found by it.
    pub(crate) fn file_name(&self) -> String {
        // FNV-1a, 64 bits.
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        let mut take = |bytes: &[u8]| {
            for byte in bytes.iter().chain(&[0]) {
                hash ^= u64::from(*byte);
                hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
            }
        };
        match &self.kind {
            Kind::Workspace(file) => {
                take(b"workspace");
                take(file.to_string_lossy().as_bytes());
            }
            Kind::Folders(folders) => {
                take(b"folders");
                for folder in folders {
                    take(folder.to_string_lossy().as_bytes());
                }
            }
            Kind::Project(id) => {
                take(b"project");
                take(id.as_str().as_bytes());
            }
            Kind::NoProject => take(b"none"),
        }
        format!("{hash:016x}.json")
    }

    /// The key as it is written in its file, in place of whatever key was
    /// written there.
    pub(crate) fn write(&self, into: &mut Map<String, Value>) {
        for word in [WORKSPACE, FOLDERS, PROJECT, NO_PROJECT] {
            into.remove(word);
        }
        let text = |path: &PathBuf| Value::from(path.to_string_lossy().into_owned());
        match &self.kind {
            Kind::Workspace(file) => into.insert(WORKSPACE.into(), text(file)),
            Kind::Folders(folders) => into.insert(
                FOLDERS.into(),
                Value::Array(folders.iter().map(text).collect()),
            ),
            Kind::Project(id) => into.insert(PROJECT.into(), id.as_str().into()),
            Kind::NoProject => into.insert(NO_PROJECT.into(), true.into()),
        };
    }

    /// Whether `file` says it was written for this key. Two keys can have
    /// the same hash, and a file of one kind is never another kind's.
    pub(crate) fn wrote(&self, file: &Map<String, Value>) -> bool {
        let mut own = Map::new();
        self.write(&mut own);
        let own_word = match &self.kind {
            Kind::Workspace(_) => WORKSPACE,
            Kind::Folders(_) => FOLDERS,
            Kind::Project(_) => PROJECT,
            Kind::NoProject => NO_PROJECT,
        };
        // A workspace's file was never asked to have no folders, and is
        // not now: what was kept so far reads as it did.
        let others = [WORKSPACE, FOLDERS, PROJECT, NO_PROJECT]
            .into_iter()
            .filter(|word| *word != own_word)
            .filter(|word| !(own_word == WORKSPACE && *word == FOLDERS));
        own.iter()
            .all(|(name, value)| file.get(name) == Some(value))
            && others.into_iter().all(|word| !file.contains_key(word))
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

/// One tab of a pane of the editor that was open.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TabEntry {
    /// The file it showed, or the file it was a preview of.
    pub path: PathBuf,
    /// It was a preview of the file, not the file.
    pub preview: bool,
    /// Where the selection started; the same as `head` when nothing was
    /// selected.
    pub anchor: Position,
    /// Where the caret was.
    pub head: Position,
    /// The line at the top of the view.
    pub top: usize,
    /// The lines with what follows them folded away, in order.
    pub folded: Vec<usize>,
}

/// One pane of the editor that was open, with its tabs in order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PaneEntry {
    pub tabs: Vec<TabEntry>,
    /// Index in `tabs` of the one that was shown.
    pub active: usize,
}

/// What was open: the terminals in the order of their tabs, and the panes
/// of the editor from left to right.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Session {
    pub terminals: Vec<TerminalEntry>,
    /// Index in `terminals` of the one that was shown.
    pub active: usize,
    /// Whether the panel was shown, not hidden.
    pub shown: bool,
    /// How tall the panel was.
    pub height: Option<f32>,
    /// The panes of the editor that had tabs, from left to right.
    pub panes: Vec<PaneEntry>,
    /// Index in `panes` of the one commands went to.
    pub active_pane: usize,
    /// How far the text was zoomed, in percent; `None` when it was not.
    pub zoom: Option<u32>,
}

impl Session {
    /// Whether there is nothing in it to bring back: no terminals, no
    /// tabs, and text that is not zoomed.
    pub fn is_empty(&self) -> bool {
        self.terminals.is_empty()
            && self.panes.is_empty()
            && self.zoom.is_none_or(|zoom| zoom == NO_ZOOM)
    }

    /// Passes over the tabs of files that are no longer there, and the
    /// previews of files with no tab of their own; then the panes left
    /// with no tabs. What was shown stays shown if it is still there, or
    /// else the tab or pane nearest to it. Asks the disk.
    fn drop_missing(&mut self) {
        let files: Vec<PathBuf> = self
            .panes
            .iter()
            .flat_map(|pane| &pane.tabs)
            .filter(|tab| !tab.preview && tab.path.is_file())
            .map(|tab| tab.path.clone())
            .collect();
        let mut active_pane = 0;
        let mut panes = Vec::new();
        for (index, mut pane) in std::mem::take(&mut self.panes).into_iter().enumerate() {
            let mut active = 0;
            let mut tabs = Vec::new();
            for (at, tab) in pane.tabs.into_iter().enumerate() {
                if files.contains(&tab.path) {
                    if at <= pane.active {
                        active = tabs.len();
                    }
                    tabs.push(tab);
                }
            }
            if tabs.is_empty() {
                continue;
            }
            if index <= self.active_pane {
                active_pane = panes.len();
            }
            pane.tabs = tabs;
            pane.active = active;
            panes.push(pane);
        }
        self.panes = panes;
        self.active_pane = active_pane;
    }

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
        if !self.panes.is_empty() {
            let panes = self.panes.iter().map(|pane| {
                let mut entry = Map::new();
                if pane.active > 0 {
                    entry.insert("active".into(), pane.active.into());
                }
                let tabs = pane.tabs.iter().map(tab_to_json);
                entry.insert("tabs".into(), Value::Array(tabs.collect()));
                Value::Object(entry)
            });
            file.insert("panes".into(), Value::Array(panes.collect()));
            file.insert("active_pane".into(), self.active_pane.into());
        }
        if let Some(zoom) = self.zoom.filter(|zoom| *zoom != NO_ZOOM) {
            file.insert("zoom".into(), zoom.into());
        }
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
        let panes: Vec<PaneEntry> = file
            .get("panes")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_object)
            .map(|pane| {
                let tabs: Vec<TabEntry> = pane
                    .get("tabs")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_object)
                    .filter_map(tab_from_json)
                    .take(MOST_TABS)
                    .collect();
                let active = index(pane.get("active")).min(tabs.len().saturating_sub(1));
                PaneEntry { tabs, active }
            })
            .filter(|pane| !pane.tabs.is_empty())
            .take(MOST_PANES)
            .collect();
        let active_pane = index(file.get("active_pane")).min(panes.len().saturating_sub(1));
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
            panes,
            active_pane,
            zoom: file
                .get("zoom")
                .and_then(Value::as_u64)
                .and_then(|zoom| u32::try_from(zoom).ok())
                .filter(|zoom| *zoom > 0 && *zoom != NO_ZOOM),
        }
    }
}

/// A number counting from 0, or 0 when it is not one.
fn index(value: Option<&Value>) -> usize {
    value
        .and_then(Value::as_u64)
        .and_then(|number| usize::try_from(number).ok())
        .unwrap_or(0)
}

fn position_to_json(position: Position) -> Value {
    json!([position.line, position.offset])
}

/// A place written as `[line, byte]`.
fn position_from_json(value: Option<&Value>) -> Option<Position> {
    let [line, offset] = value?.as_array()?.as_slice() else {
        return None;
    };
    let number = |value: &Value| usize::try_from(value.as_u64()?).ok();
    Some(Position::new(number(line)?, number(offset)?))
}

fn tab_to_json(tab: &TabEntry) -> Value {
    let mut entry = Map::new();
    entry.insert(
        "path".into(),
        tab.path.to_string_lossy().into_owned().into(),
    );
    if tab.preview {
        entry.insert("preview".into(), true.into());
        return Value::Object(entry);
    }
    if tab.anchor != tab.head {
        entry.insert("anchor".into(), position_to_json(tab.anchor));
    }
    entry.insert("head".into(), position_to_json(tab.head));
    if tab.top > 0 {
        entry.insert("top".into(), tab.top.into());
    }
    if !tab.folded.is_empty() {
        entry.insert("folded".into(), tab.folded.clone().into());
    }
    Value::Object(entry)
}

/// A tab as it was written, if it names a file.
fn tab_from_json(tab: &Map<String, Value>) -> Option<TabEntry> {
    let path = tab
        .get("path")
        .and_then(Value::as_str)
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)?;
    let preview = tab.get("preview").and_then(Value::as_bool).unwrap_or(false);
    let head = position_from_json(tab.get("head")).unwrap_or_default();
    let mut folded: Vec<usize> = tab
        .get("folded")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|line| usize::try_from(line.as_u64()?).ok())
        .take(MOST_FOLDS)
        .collect();
    folded.sort_unstable();
    folded.dedup();
    Some(TabEntry {
        path,
        preview,
        anchor: position_from_json(tab.get("anchor")).unwrap_or(head),
        head,
        top: index(tab.get("top")),
        folded,
    })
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
    /// session with nothing in it is forgotten instead.
    pub fn save(&self, turn: u64, key: &Key, session: &Session) -> io::Result<()> {
        let name = key.file_name();
        // Held while writing, so that two writes of one file are one after
        // the other and in order.
        let mut written = self.written.lock().unwrap_or_else(PoisonError::into_inner);
        if written.get(&name).is_some_and(|newest| *newest > turn) {
            return Ok(());
        }
        let file = self.folder.join(&name);
        if session.is_empty() {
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

    /// Remembers for `to` what is remembered for `from`, if `to` has no
    /// session of its own: none kept, and none written or forgotten by
    /// this run. What is kept for `from` stays as it is. Whether it was
    /// copied; one that can't be read is passed over.
    pub fn copy_to(&self, from: &Key, to: &Key) -> io::Result<bool> {
        if from == to {
            return Ok(false);
        }
        let name = to.file_name();
        let target = self.folder.join(&name);
        // Held from the look to the write, so that nothing is written
        // for `to` in between.
        let mut written = self.written.lock().unwrap_or_else(PoisonError::into_inner);
        if written.get(&name).is_some_and(|newest| *newest > 0) || target.exists() {
            return Ok(false);
        }
        let Ok(json) = fs::read_to_string(self.folder.join(from.file_name())) else {
            return Ok(false);
        };
        let Ok(Value::Object(file)) = serde_json::from_str::<Value>(&json) else {
            return Ok(false);
        };
        if !from.wrote(&file) {
            return Ok(false);
        }
        // As it is written, not as the disk is now: tabs of files that
        // are gone are passed over when it is read, as they always are.
        let session = Session::from_json(&file);
        if session.is_empty() {
            return Ok(false);
        }
        fs::create_dir_all(&self.folder)?;
        let mut json = serde_json::to_string_pretty(&session.to_json(to))?;
        json.push('\n');
        file_ops::write_file(&target, json.as_bytes())?;
        written.insert(name, 0);
        Ok(true)
    }

    /// What is remembered for `key`, if anything is. A terminal whose
    /// folder is no longer there comes back without one; a tab whose file
    /// is no longer there does not come back.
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
        for terminal in &mut session.terminals {
            terminal.folder = terminal.folder.take().filter(|folder| folder.is_dir());
        }
        session.drop_missing();
        if session.is_empty() {
            return None;
        }
        Some(session)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_folder(name: &str) -> PathBuf {
        let folder =
            std::env::temp_dir().join(format!("norma-session-{name}-{}", std::process::id()));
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
            ..Session::default()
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
            Some(&temp.join("team.norma-workspace")),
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
            Key::of(Some(&temp.join("team.norma-workspace")), &[]).unwrap()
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
            "{\"workspace\": \"/x.norma-workspace\", \"terminals\": [{\"number\": 1}]}",
        )
        .unwrap();
        assert_eq!(store.load(&one), None);
        fs::remove_dir_all(temp).ok();
    }

    /// What is kept is found by these names: a change of any of them
    /// would leave everything kept so far behind. The values were worked
    /// out before projects were added.
    #[test]
    fn the_names_of_the_files_kept_so_far_stay_as_they_were() {
        let name = |workspace: Option<&str>, folders: &[&str]| {
            let folders: Vec<PathBuf> = folders.iter().map(PathBuf::from).collect();
            Key::of(workspace.map(Path::new), &folders)
                .unwrap()
                .file_name()
        };
        assert_eq!(name(None, &["/work/app"]), "7a7fca187bd4d9e2.json");
        assert_eq!(
            name(Some("/work/team.norma-workspace"), &[]),
            "834ef438595ecd2f.json"
        );
        // Several folders are hashed in the order of their paths, capitals
        // first, however they were given: not in the order of their names.
        assert_eq!(
            name(None, &["/work/docs", "/work/app", "/work/Zed", "/work/app"]),
            "e208a3e94635ebe0.json"
        );
    }

    /// A key of each kind: a workspace file, folders, a project, no
    /// project.
    fn a_key_of_each_kind() -> [Key; 4] {
        [
            Key::of(Some(Path::new("/work/team.norma-workspace")), &[]).unwrap(),
            Key::of(None, &[PathBuf::from("/work/app")]).unwrap(),
            Key::project(&ProjectId::from("18c5a2b3f00-1f-0")),
            Key::no_project(),
        ]
    }

    #[test]
    fn a_project_and_no_project_have_keys_of_their_own() {
        let id = ProjectId::from("18c5a2b3f00-1f-0");
        let project = Key::project(&id);
        assert_eq!(project.project_id(), Some(&id));
        assert!(!project.is_no_project());
        assert_eq!(project, Key::project(&id));
        assert_ne!(project, Key::project(&ProjectId::from("18c5a2b3f00-1f-1")));
        let none = Key::no_project();
        assert_eq!(none.project_id(), None);
        assert!(none.is_no_project());
        assert_eq!(none, Key::no_project());
        assert_ne!(none, project);
        // The keys from before there were projects are neither, and a
        // project's key is for no workspace file and no folders: whatever
        // folders the project has, it is the same.
        let [workspace, folders, ..] = a_key_of_each_kind();
        for old in [&workspace, &folders] {
            assert_eq!(old.project_id(), None);
            assert!(!old.is_no_project());
        }
        assert_eq!(
            workspace.workspace(),
            Some(Path::new("/work/team.norma-workspace"))
        );
        assert_eq!(folders.folders(), [PathBuf::from("/work/app")]);
        for new in [&project, &none] {
            assert_eq!(new.workspace(), None);
            assert!(new.folders().is_empty());
        }
        // The names of their files don't change from run to run either,
        // and are no other key's.
        assert_eq!(project.file_name(), "22f5ce5339291378.json");
        assert_eq!(none.file_name(), "7394cd71d5fc4001.json");
        let names: std::collections::HashSet<String> =
            a_key_of_each_kind().iter().map(Key::file_name).collect();
        assert_eq!(names.len(), 4);
        // A project called as a folder or a kind is, is still a project.
        for id in ["/work/app", "none", "folders", "workspace", ""] {
            let key = Key::project(&ProjectId::from(id));
            assert!(!names.contains(&key.file_name()), "{id}");
            assert!(!folders.wrote(&written_by(&key)));
            assert!(!none.wrote(&written_by(&key)));
            assert!(key.wrote(&written_by(&key)));
        }
    }

    fn written_by(key: &Key) -> Map<String, Value> {
        let mut file = Map::new();
        key.write(&mut file);
        file
    }

    #[test]
    fn a_key_reads_only_what_was_written_for_it() {
        let keys = a_key_of_each_kind();
        let written: Vec<Value> = keys
            .iter()
            .map(|key| Value::Object(written_by(key)))
            .collect();
        assert_eq!(
            written,
            [
                json!({ "workspace": "/work/team.norma-workspace" }),
                json!({ "folders": ["/work/app"] }),
                json!({ "project": "18c5a2b3f00-1f-0" }),
                json!({ "no_project": true }),
            ]
        );
        // Each kind reads its own, and none reads another's.
        for (wrote, file) in written.iter().enumerate() {
            for (reads, key) in keys.iter().enumerate() {
                assert_eq!(
                    key.wrote(file.as_object().unwrap()),
                    wrote == reads,
                    "{key:?} and {file}"
                );
            }
        }
        // Nor another of its own kind, nor a file that says nothing.
        let others = [
            Key::of(Some(Path::new("/work/other.norma-workspace")), &[]).unwrap(),
            Key::of(None, &[PathBuf::from("/work/app"), PathBuf::from("/b")]).unwrap(),
            Key::project(&ProjectId::from("18c5a2b3f00-1f-1")),
        ];
        for (key, other) in keys.iter().zip(&others) {
            assert!(!key.wrote(&written_by(other)));
            assert!(!other.wrote(&written_by(key)));
        }
        for key in &keys {
            assert!(!key.wrote(&Map::new()));
        }
        // A file that names two kinds is neither's, but a workspace's
        // that lists folders too, which was always read.
        let [workspace, folders, project, none] = &keys;
        let both = json!({ "folders": ["/work/app"], "project": "18c5a2b3f00-1f-0" });
        assert!(!folders.wrote(both.as_object().unwrap()));
        assert!(!project.wrote(both.as_object().unwrap()));
        let both = json!({ "project": "18c5a2b3f00-1f-0", "no_project": true });
        assert!(!project.wrote(both.as_object().unwrap()));
        assert!(!none.wrote(both.as_object().unwrap()));
        let both = json!({
            "workspace": "/work/team.norma-workspace",
            "folders": ["/work/app"]
        });
        assert!(workspace.wrote(both.as_object().unwrap()));
        assert!(!folders.wrote(both.as_object().unwrap()));
        // Only what says it is no project is: not a word of another shape.
        for wrong in [
            json!({ "no_project": false }),
            json!({ "no_project": "true" }),
        ] {
            assert!(!none.wrote(wrong.as_object().unwrap()));
        }
        assert!(!project.wrote(json!({ "project": 3 }).as_object().unwrap()));

        // Written over what another key wrote, a key takes its place, and
        // the rest of the file stays.
        for key in &keys {
            for before in &keys {
                let mut file = written_by(before);
                file.insert("title".into(), "kept".into());
                key.write(&mut file);
                assert!(key.wrote(&file), "{key:?} over {before:?}");
                assert_eq!(before.wrote(&file), key == before);
                assert_eq!(file.get("title"), Some(&Value::from("kept")));
                assert_eq!(file.len(), 2);
            }
        }
    }

    #[test]
    fn each_kind_of_key_has_a_session_of_its_own() {
        let temp = temp_folder("kinds");
        let store = Store::new(temp.join("sessions"));
        let keys = a_key_of_each_kind();
        let named = |name: &str| Session {
            terminals: vec![TerminalEntry {
                number: 1,
                name: Some(name.into()),
                folder: None,
            }],
            shown: true,
            ..Session::default()
        };
        let names = ["workspace", "folders", "project", "none"];
        for (key, name) in keys.iter().zip(names) {
            store.save(1, key, &named(name)).unwrap();
        }
        for (key, name) in keys.iter().zip(names) {
            assert_eq!(store.load(key), Some(named(name)));
        }
        // A file of one kind under the name of another's is not read.
        for key in &keys {
            for other in &keys {
                if key == other {
                    continue;
                }
                let later = Store::new(temp.join(format!("moved-{}", key.file_name())));
                fs::create_dir_all(&later.folder).unwrap();
                fs::copy(
                    store.folder.join(other.file_name()),
                    later.folder.join(key.file_name()),
                )
                .unwrap();
                assert_eq!(later.load(key), None, "{key:?} read {other:?}");
            }
        }
        fs::remove_dir_all(temp).ok();
    }

    #[test]
    fn a_session_is_copied_only_to_a_key_that_has_none() {
        let temp = temp_folder("copy");
        let store = Store::new(temp.join("sessions"));
        let old = folders_key(&[&temp]);
        let project = Key::project(&ProjectId::from("18c5a2b3f00-1f-0"));
        // Nothing to copy, and nothing made on disk for it.
        assert!(!store.copy_to(&old, &project).unwrap());
        assert!(!temp.join("sessions").exists());

        // Tabs of files that are gone are copied as they were written:
        // they are passed over when the copy is read, as always.
        let there = file(&temp, "there.rs", "fn main() {}\n");
        let mut session = sample(&temp);
        session.zoom = Some(120);
        session.panes = vec![PaneEntry {
            tabs: vec![tab(&temp.join("gone.rs")), tab(&there)],
            active: 1,
        }];
        store.save(1, &old, &session).unwrap();
        assert!(store.copy_to(&old, &project).unwrap());
        let mut read = session.clone();
        read.panes[0].tabs.remove(0);
        read.panes[0].active = 0;
        assert_eq!(store.load(&project), Some(read.clone()));
        // Copied, not moved, and the copy says what it is kept for.
        assert_eq!(store.load(&old), Some(read.clone()));
        let text = |key: &Key| fs::read_to_string(store.folder.join(key.file_name())).unwrap();
        let copy: Value = serde_json::from_str(&text(&project)).unwrap();
        let mut expected: Value = serde_json::from_str(&text(&old)).unwrap();
        project.write(expected.as_object_mut().unwrap());
        assert_eq!(copy, expected);
        assert_eq!(copy["project"], json!("18c5a2b3f00-1f-0"));
        assert_eq!(copy.get("folders"), None);
        assert_eq!(copy["panes"][0]["tabs"].as_array().unwrap().len(), 2);

        // A second time, and once the project has its own, nothing is
        // copied: what it has is never written over.
        assert!(!store.copy_to(&old, &project).unwrap());
        let own = Session {
            zoom: Some(150),
            ..Session::default()
        };
        store.save(2, &project, &own).unwrap();
        assert!(!store.copy_to(&old, &project).unwrap());
        assert_eq!(store.load(&project), Some(own.clone()));
        // Nor by a later run, which has nothing in mind.
        let later = Store::new(temp.join("sessions"));
        assert!(!later.copy_to(&old, &project).unwrap());
        assert_eq!(later.load(&project), Some(own));

        // A session saved as nothing by this run stays nothing: what was
        // closed in the project does not come back from before it.
        let emptied = Key::project(&ProjectId::from("18c5a2b3f00-1f-1"));
        store.save(3, &emptied, &Session::default()).unwrap();
        assert!(!store.copy_to(&old, &emptied).unwrap());
        assert_eq!(store.load(&emptied), None);
        // A save that comes after a copy is the newer, whatever its turn.
        let fresh = Key::project(&ProjectId::from("18c5a2b3f00-1f-2"));
        assert!(store.copy_to(&old, &fresh).unwrap());
        store.save(0, &fresh, &sample(&temp)).unwrap();
        assert_eq!(store.load(&fresh), Some(sample(&temp)));

        // A key is not copied to itself; what can't be read, or was kept
        // for something else, is passed over.
        assert!(!store.copy_to(&old, &old).unwrap());
        let other = folders_key(&[&temp.join("other")]);
        let target = Key::no_project();
        for broken in [
            "",
            "not json",
            "[]",
            "{\"folders\": [\"/elsewhere\"], \"zoom\": 150}",
        ] {
            fs::write(store.folder.join(other.file_name()), broken).unwrap();
            assert!(!store.copy_to(&other, &target).unwrap(), "{broken}");
            assert_eq!(store.load(&target), None);
        }
        // To the place with no project as to any key.
        assert!(store.copy_to(&old, &target).unwrap());
        assert_eq!(store.load(&target), Some(read));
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
                ..Session::default()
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

    /// A file in `folder` with `text` in it.
    fn file(folder: &Path, name: &str, text: &str) -> PathBuf {
        let path = folder.join(name);
        fs::write(&path, text).unwrap();
        path
    }

    fn tab(path: &Path) -> TabEntry {
        TabEntry {
            path: path.to_path_buf(),
            ..TabEntry::default()
        }
    }

    #[test]
    fn the_panes_their_tabs_and_the_zoom_are_read_back() {
        let temp = temp_folder("panes");
        let store = Store::new(temp.join("sessions"));
        let key = folders_key(&[&temp]);
        let (readme, main) = (
            file(&temp, "README.md", "# A\n"),
            file(&temp, "main.rs", "x"),
        );
        let session = Session {
            panes: vec![
                PaneEntry {
                    tabs: vec![
                        tab(&readme),
                        TabEntry {
                            anchor: Position::new(3, 0),
                            head: Position::new(4, 2),
                            top: 2,
                            folded: vec![10, 40],
                            ..tab(&main)
                        },
                    ],
                    active: 1,
                },
                PaneEntry {
                    tabs: vec![TabEntry {
                        preview: true,
                        ..tab(&readme)
                    }],
                    active: 0,
                },
            ],
            active_pane: 1,
            zoom: Some(120),
            ..Session::default()
        };
        // With no terminals, tabs are something to remember.
        assert!(!session.is_empty());
        store.save(1, &key, &session).unwrap();
        assert_eq!(store.load(&key), Some(session.clone()));

        let written = temp.join("sessions").join(key.file_name());
        let written: Value = serde_json::from_str(&fs::read_to_string(written).unwrap()).unwrap();
        let (readme, main) = (readme.to_string_lossy(), main.to_string_lossy());
        assert_eq!(
            written,
            json!({
                "folders": [temp.to_string_lossy()],
                "shown": false,
                "active": 0,
                "terminals": [],
                "panes": [
                    { "active": 1, "tabs": [
                        { "path": readme, "head": [0, 0] },
                        { "path": main, "anchor": [3, 0], "head": [4, 2], "top": 2,
                          "folded": [10, 40] }
                    ] },
                    { "tabs": [ { "path": readme, "preview": true } ] }
                ],
                "active_pane": 1,
                "zoom": 120
            })
        );

        // A zoom alone is something to remember too; none is not.
        let zoomed = Session {
            zoom: Some(80),
            ..Session::default()
        };
        store.save(2, &key, &zoomed).unwrap();
        assert_eq!(store.load(&key), Some(zoomed));
        let unzoomed = Session {
            zoom: Some(100),
            ..Session::default()
        };
        assert!(unzoomed.is_empty());
        store.save(3, &key, &unzoomed).unwrap();
        assert_eq!(store.load(&key), None);
        fs::remove_dir_all(temp).ok();
    }

    #[test]
    fn a_file_written_before_tabs_were_remembered_has_none() {
        let temp = temp_folder("old");
        let store = Store::new(temp.clone());
        let key = folders_key(&[&temp]);
        let folder = serde_json::to_string(&temp.to_string_lossy()).unwrap();
        fs::write(
            temp.join(key.file_name()),
            format!(
                "{{\"folders\": [{folder}], \"shown\": false, \"height\": 250.0,
                  \"active\": 0, \"terminals\": [{{\"number\": 1}}]}}"
            ),
        )
        .unwrap();
        assert_eq!(
            store.load(&key),
            Some(Session {
                terminals: vec![TerminalEntry {
                    number: 1,
                    ..TerminalEntry::default()
                }],
                height: Some(250.),
                ..Session::default()
            })
        );
        fs::remove_dir_all(temp).ok();
    }

    #[test]
    fn tabs_of_files_that_are_gone_do_not_come_back() {
        let temp = temp_folder("gone");
        let store = Store::new(temp.join("sessions"));
        let key = folders_key(&[&temp]);
        let (a, b, c) = (
            file(&temp, "a.md", "a"),
            file(&temp, "b.rs", "b"),
            file(&temp, "c.rs", "c"),
        );
        let gone = temp.join("gone.md");
        let preview = |path: &Path| TabEntry {
            preview: true,
            ..tab(path)
        };
        let session = Session {
            panes: vec![
                // The tab shown is gone: the one before it is shown.
                PaneEntry {
                    tabs: vec![tab(&a), tab(&b), tab(&gone), tab(&c)],
                    active: 2,
                },
                // Nothing left of it but a preview of a file that is gone.
                PaneEntry {
                    tabs: vec![tab(&gone), preview(&gone)],
                    active: 0,
                },
                // A preview stays while its file has a tab.
                PaneEntry {
                    tabs: vec![tab(&gone), preview(&a)],
                    active: 0,
                },
            ],
            active_pane: 1,
            ..Session::default()
        };
        store.save(1, &key, &session).unwrap();
        assert_eq!(
            store.load(&key),
            Some(Session {
                panes: vec![
                    PaneEntry {
                        tabs: vec![tab(&a), tab(&b), tab(&c)],
                        active: 1,
                    },
                    PaneEntry {
                        tabs: vec![preview(&a)],
                        active: 0,
                    },
                ],
                // The pane before the one that went.
                active_pane: 0,
                ..Session::default()
            })
        );
        // With every file gone, there is nothing to bring back.
        for path in [&a, &b, &c] {
            fs::remove_file(path).unwrap();
        }
        assert_eq!(store.load(&key), None);
        fs::remove_dir_all(temp).ok();
    }

    #[test]
    fn tabs_are_read_leniently_and_within_bounds() {
        let temp = temp_folder("lenient-tabs");
        let store = Store::new(temp.clone());
        let key = folders_key(&[&temp]);
        let path = file(&temp, "a.rs", "a");
        let folder = serde_json::to_string(&temp.to_string_lossy()).unwrap();
        let name = serde_json::to_string(&path.to_string_lossy()).unwrap();
        fs::write(
            temp.join(key.file_name()),
            format!(
                "{{\"folders\": [{folder}], \"zoom\": \"big\", \"active_pane\": 9,
                  \"panes\": [
                    7,
                    {{\"tabs\": []}},
                    {{\"active\": 5, \"tabs\": [
                      {{\"path\": {name}, \"head\": [2], \"anchor\": \"x\",
                        \"top\": -1, \"folded\": [9, 3, 3, \"x\"]}},
                      {{\"head\": [0, 0]}},
                      {{\"path\": \"\"}}
                    ]}}
                  ]}}"
            ),
        )
        .unwrap();
        assert_eq!(
            store.load(&key),
            Some(Session {
                panes: vec![PaneEntry {
                    tabs: vec![TabEntry {
                        folded: vec![3, 9],
                        ..tab(&path)
                    }],
                    active: 0,
                }],
                shown: true,
                ..Session::default()
            })
        );
        fs::remove_dir_all(temp).ok();
    }
}
