//! The projects: a name and a list of folders each, kept in the app's own
//! folder beside the settings. Knows nothing about the UI.
//!
//! What is kept for a project (its conversations, tasks, their
//! discussions, what was left open) is kept under the project's identity
//! (`session::Key::project`), not under its folders, so attaching or
//! removing a folder leaves all of it where it is. Beside the projects
//! there is one place with no project (`session::Key::no_project`), whose
//! conversations are kept too; Claude Code and Codex run in [`scratch`]
//! there.
//!
//! Before there were projects, the same things were kept for a workspace
//! file or for a set of folders (`session::Key::of`). A project made of
//! those takes them over once ([`adopt`], which copies and never moves or
//! writes over anything), and remembers that it did (`Project::adopted`).
//!
//! ```json
//! {
//!   "projects": [
//!     {
//!       "id": "19c1f0a2b3c-5e0a1-0",
//!       "name": "norma",
//!       "folders": ["/work/docs", "/work/norma"],
//!       "created": 1798000000000,
//!       "opened": 1798000360000,
//!       "adopted": true
//!     }
//!   ]
//! }
//! ```
//!
//! `workspace_file` and `adopted` are written only when set. A file that
//! is missing, or that can't be understood, is no projects; an entry in it
//! that can't be understood is passed over, and the rest are kept.

use std::{
    fmt, fs, io,
    path::{Path, PathBuf},
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{
    chats, file_ops,
    file_tree::root_order,
    issues,
    paths::{display_name, workspace_name},
    recent,
    session::{self, Key},
    settings,
};

/// What a project is known by, whatever its name and folders become. Kept
/// as plain text.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ProjectId(String);

impl ProjectId {
    /// An id unlike any other: when it was made, in milliseconds, then
    /// what tells apart two made in one millisecond, by this run or by
    /// another. Hex digits and `-` only.
    #[allow(clippy::new_without_default)]
    pub fn new() -> ProjectId {
        static COUNT: AtomicU64 = AtomicU64::new(0);
        let since = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let millis = since.as_millis();
        let mix =
            (u64::from(since.subsec_nanos()) % 1_000_000) ^ (u64::from(std::process::id()) << 20);
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        ProjectId(format!("{millis:x}-{mix:x}-{count:x}"))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ProjectId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<&str> for ProjectId {
    fn from(id: &str) -> Self {
        ProjectId(id.to_string())
    }
}

impl From<String> for ProjectId {
    fn from(id: String) -> Self {
        ProjectId(id)
    }
}

/// A project: a name and the folders that belong to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    pub id: ProjectId,
    /// Its name, unlike any other project's, capitals aside.
    pub name: String,
    /// Its folders, each once, in the order the tree shows root folders
    /// in (by name, capitals aside): the first is "the first folder".
    pub folders: Vec<PathBuf>,
    /// The workspace file it was made of, if it was made of one.
    pub workspace_file: Option<PathBuf>,
    /// When it was made, and when it was last opened, in milliseconds
    /// since 1970.
    pub created: u64,
    pub opened: u64,
    /// What was kept for its folders or its workspace file before there
    /// were projects has been copied to it ([`adopt`]): not to be looked
    /// for again.
    pub adopted: bool,
}

impl Project {
    /// What is kept for it is kept under this.
    pub fn key(&self) -> Key {
        Key::project(&self.id)
    }

    /// What things were kept under for its workspace file, or else for
    /// its folders as they are now, before there were projects: where
    /// [`adopt`] copies from. `None` for a project with neither.
    pub fn old_key(&self) -> Option<Key> {
        Key::of(self.workspace_file.as_deref(), &self.folders)
    }

    /// The first of its folders, where a new terminal and an agent start.
    pub fn first_folder(&self) -> Option<&Path> {
        self.folders.first().map(PathBuf::as_path)
    }
}

/// `folders`, each once, in the order the tree shows root folders in.
/// Ones with no name at all are left out.
fn in_order(folders: &[PathBuf]) -> Vec<PathBuf> {
    let mut ordered: Vec<PathBuf> = Vec::new();
    for folder in folders {
        if !folder.as_os_str().is_empty() && !ordered.contains(folder) {
            ordered.push(folder.clone());
        }
    }
    ordered.sort_by(|a, b| root_order(a).cmp(&root_order(b)));
    ordered
}

/// `folders` as a set: the same folders in another order are the same.
fn as_set(folders: &[PathBuf]) -> Vec<PathBuf> {
    let mut folders = folders.to_vec();
    folders.sort();
    folders.dedup();
    folders
}

/// The projects, the one opened last first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Projects {
    /// In the order [`Projects::all`] gives them.
    projects: Vec<Project>,
}

impl Projects {
    /// All of them, the newest opened first.
    pub fn all(&self) -> &[Project] {
        &self.projects
    }

    pub fn is_empty(&self) -> bool {
        self.projects.is_empty()
    }

    pub fn get(&self, id: &ProjectId) -> Option<&Project> {
        self.projects.iter().find(|project| project.id == *id)
    }

    fn find(&mut self, id: &ProjectId) -> Option<&mut Project> {
        self.projects.iter_mut().find(|project| project.id == *id)
    }

    /// Puts them in order again: the newest opened first, then the newest
    /// made, then by name, so that the order never depends on how they
    /// came.
    fn sort(&mut self) {
        self.projects.sort_by(|a, b| {
            b.opened
                .cmp(&a.opened)
                .then_with(|| b.created.cmp(&a.created))
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
                .then_with(|| a.id.as_str().cmp(b.id.as_str()))
        });
    }

    /// The project named `name`, capitals aside, other than `but`.
    fn named(&self, name: &str, but: Option<&ProjectId>) -> Option<&Project> {
        let name = name.to_lowercase();
        self.projects
            .iter()
            .filter(|project| Some(&project.id) != but)
            .find(|project| project.name.to_lowercase() == name)
    }

    /// `name` as a project other than `but` may be called, or why not, in
    /// plain words.
    fn checked(&self, name: &str, but: Option<&ProjectId>) -> Result<String, String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("A project needs a name.".to_string());
        }
        if let Some(other) = self.named(name, but) {
            return Err(format!(
                "There is already a project named “{}”.",
                other.name
            ));
        }
        Ok(name.to_string())
    }

    /// `base`, or `base 2`, `base 3`… if a project has that name already,
    /// capitals aside.
    fn unique(&self, base: &str) -> String {
        let base = match base.trim() {
            "" => "Project",
            base => base,
        };
        if self.named(base, None).is_none() {
            return base.to_string();
        }
        let mut number = 2u64;
        loop {
            let name = format!("{base} {number}");
            if self.named(&name, None).is_none() {
                return name;
            }
            number += 1;
        }
    }

    /// A new project of `folders` (each kept once, in order), made and
    /// opened at `now`, with nothing adopted yet. The name is trimmed; a
    /// blank one, or one another project has, capitals aside, is refused
    /// in plain words.
    pub fn add(
        &mut self,
        name: &str,
        folders: impl AsRef<[PathBuf]>,
        workspace_file: Option<PathBuf>,
        now: u64,
    ) -> Result<ProjectId, String> {
        let name = self.checked(name, None)?;
        Ok(self.push(name, folders.as_ref(), workspace_file, now, now))
    }

    /// Adds a project whose name is known to be free.
    fn push(
        &mut self,
        name: String,
        folders: &[PathBuf],
        workspace_file: Option<PathBuf>,
        created: u64,
        opened: u64,
    ) -> ProjectId {
        let mut id = ProjectId::new();
        while self.get(&id).is_some() {
            id = ProjectId::new();
        }
        self.projects.push(Project {
            id: id.clone(),
            name,
            folders: in_order(folders),
            workspace_file,
            created,
            opened,
            adopted: false,
        });
        self.sort();
        id
    }

    /// Gives the project another name, trimmed. Refused, in plain words,
    /// when blank or another project's, capitals aside; its own name in
    /// other capitals is taken.
    pub fn rename(&mut self, id: &ProjectId, name: &str) -> Result<(), String> {
        if self.get(id).is_none() {
            return Err("There is no such project.".to_string());
        }
        let name = self.checked(name, Some(id))?;
        if let Some(project) = self.find(id) {
            project.name = name;
        }
        self.sort();
        Ok(())
    }

    /// Adds `folder` to the project, where its name puts it. Whether
    /// anything changed: not for one it has, nor for a project not there.
    pub fn attach(&mut self, id: &ProjectId, folder: impl Into<PathBuf>) -> bool {
        let folder = folder.into();
        let Some(project) = self.find(id) else {
            return false;
        };
        if folder.as_os_str().is_empty() || project.folders.contains(&folder) {
            return false;
        }
        project.folders.push(folder);
        project.folders = in_order(&project.folders);
        true
    }

    /// Takes `folder` out of the project; nothing on disk is touched, and
    /// what is kept for the project stays. Whether it was there.
    pub fn detach(&mut self, id: &ProjectId, folder: impl AsRef<Path>) -> bool {
        let folder = folder.as_ref();
        let Some(project) = self.find(id) else {
            return false;
        };
        let before = project.folders.len();
        project.folders.retain(|other| other != folder);
        project.folders.len() != before
    }

    /// Makes `folders` the project's (each kept once, in order). Whether
    /// anything changed.
    pub fn set_folders(&mut self, id: &ProjectId, folders: impl AsRef<[PathBuf]>) -> bool {
        let folders = in_order(folders.as_ref());
        match self.find(id) {
            Some(project) if project.folders != folders => {
                project.folders = folders;
                true
            }
            _ => false,
        }
    }

    /// Notes that the project is made of, or was saved as, the workspace
    /// file `file` (or of none). Whether anything changed.
    pub fn set_workspace_file(&mut self, id: &ProjectId, file: Option<PathBuf>) -> bool {
        match self.find(id) {
            Some(project) if project.workspace_file != file => {
                project.workspace_file = file;
                true
            }
            _ => false,
        }
    }

    /// The project `folders` are opened as, noted as opened at `now`: the
    /// one of exactly these folders ([`Projects::of_folders`]), or else a
    /// new one named after the first of them ([`Projects::name_for`]).
    /// `None` for no folders.
    pub fn for_folders(&mut self, folders: &[PathBuf], now: u64) -> Option<ProjectId> {
        let folders = in_order(folders);
        let first = folders.first()?;
        let id = match self.of_folders(&folders) {
            Some(project) => project.id.clone(),
            None => {
                let name = self.name_for(first);
                self.push(name, &folders, None, now, now)
            }
        };
        self.opened(&id, now);
        Some(id)
    }

    /// The project the workspace file `file`, which lists `folders`, is
    /// opened as, noted as opened at `now`: the one made of it
    /// ([`Projects::of_workspace_file`]), its folders made those the file
    /// lists, or else a new one named after the file.
    pub fn for_workspace_file(&mut self, file: &Path, folders: &[PathBuf], now: u64) -> ProjectId {
        let id = match self.of_workspace_file(file) {
            Some(project) => project.id.clone(),
            None => {
                let name = self.unique(&workspace_name(file));
                self.push(name, folders, Some(file.to_path_buf()), now, now)
            }
        };
        self.set_folders(&id, folders);
        self.opened(&id, now);
        id
    }

    /// Notes that the project was opened at `now`, which puts it first.
    /// Whether it is there.
    pub fn opened(&mut self, id: &ProjectId, now: u64) -> bool {
        let Some(project) = self.find(id) else {
            return false;
        };
        project.opened = now;
        self.sort();
        true
    }

    /// Notes whether what was kept before there were projects has been
    /// copied to the project. Whether anything changed.
    pub fn set_adopted(&mut self, id: &ProjectId, adopted: bool) -> bool {
        match self.find(id) {
            Some(project) if project.adopted != adopted => {
                project.adopted = adopted;
                true
            }
            _ => false,
        }
    }

    /// Forgets the project: only its entry here. Nothing kept for it
    /// (conversations, tasks, what was left open) and nothing in its
    /// folders is deleted. Whether it was there.
    pub fn remove(&mut self, id: &ProjectId) -> bool {
        let before = self.projects.len();
        self.projects.retain(|project| project.id != *id);
        self.projects.len() != before
    }

    /// The project of exactly these folders, in any order, each counted
    /// once; `None` for no folders. Of several, one made of no workspace
    /// file first, then the one opened last.
    pub fn of_folders(&self, folders: &[PathBuf]) -> Option<&Project> {
        let wanted = as_set(folders);
        if wanted.is_empty() {
            return None;
        }
        let mut same = self
            .projects
            .iter()
            .filter(|project| as_set(&project.folders) == wanted);
        let first = same.next()?;
        if first.workspace_file.is_none() {
            return Some(first);
        }
        same.find(|project| project.workspace_file.is_none())
            .or(Some(first))
    }

    /// The project made of the workspace file `file`; of several, the one
    /// opened last.
    pub fn of_workspace_file(&self, file: &Path) -> Option<&Project> {
        self.projects
            .iter()
            .find(|project| project.workspace_file.as_deref() == Some(file))
    }

    /// A name for a new project of `folder`: the folder's last component,
    /// or that with a number after it when a project is called so
    /// already (`norma`, `norma 2`, `norma 3`…). [`Projects::add`] takes
    /// it.
    pub fn name_for(&self, folder: impl AsRef<Path>) -> String {
        self.unique(&display_name(folder.as_ref()))
    }

    fn to_json(&self) -> Value {
        let text = |path: &PathBuf| Value::from(path.to_string_lossy().into_owned());
        let projects = self.projects.iter().map(|project| {
            let mut entry = Map::new();
            entry.insert("id".into(), project.id.as_str().into());
            entry.insert("name".into(), project.name.as_str().into());
            entry.insert(
                "folders".into(),
                Value::Array(project.folders.iter().map(text).collect()),
            );
            if let Some(file) = &project.workspace_file {
                entry.insert("workspace_file".into(), text(file));
            }
            entry.insert("created".into(), project.created.into());
            entry.insert("opened".into(), project.opened.into());
            if project.adopted {
                entry.insert("adopted".into(), true.into());
            }
            Value::Object(entry)
        });
        let mut file = Map::new();
        file.insert("projects".into(), Value::Array(projects.collect()));
        Value::Object(file)
    }

    /// What is understood of `value`, put right: an entry with no id, or
    /// with the id of one before it, is passed over; one with no name, or
    /// with another's, is given one of its own; folders are each once and
    /// in order.
    fn from_json(value: &Value) -> Projects {
        let mut projects = Projects::default();
        let entries = value
            .as_object()
            .and_then(|file| file.get("projects"))
            .and_then(Value::as_array);
        let path = |value: &Value| {
            value
                .as_str()
                .filter(|path| !path.is_empty())
                .map(PathBuf::from)
        };
        for entry in entries.into_iter().flatten() {
            let Some(entry) = entry.as_object() else {
                continue;
            };
            let Some(id) = entry
                .get("id")
                .and_then(Value::as_str)
                .filter(|id| !id.trim().is_empty())
                .map(ProjectId::from)
            else {
                continue;
            };
            if projects.get(&id).is_some() {
                continue;
            }
            let folders: Vec<PathBuf> = entry
                .get("folders")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(path)
                .collect();
            let folders = in_order(&folders);
            let workspace_file = entry.get("workspace_file").and_then(path);
            let name = entry
                .get("name")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or_default();
            let name = match name {
                "" => match (&workspace_file, folders.first()) {
                    (_, Some(folder)) => projects.name_for(folder),
                    (Some(file), None) => projects.unique(&workspace_name(file)),
                    (None, None) => projects.unique(""),
                },
                name => projects.unique(name),
            };
            let time = |name: &str| entry.get(name).and_then(Value::as_u64).unwrap_or(0);
            projects.projects.push(Project {
                id,
                name,
                folders,
                workspace_file,
                created: time("created"),
                opened: time("opened"),
                adopted: entry
                    .get("adopted")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            });
        }
        projects.sort();
        projects
    }
}

/// The projects of someone who had none yet, made of what they opened
/// lately: a project for each set of folders and each workspace file of
/// `entries` (newest first, as `recent` keeps them), named after its first
/// folder or the file ([`Projects::name_for`], so two folders called `app`
/// are `app` and `app 2`), last opened in the order of the list, made at
/// `now`, with nothing adopted yet. A workspace file's folders are not
/// read here: its project has none until they are set.
pub fn from_recent(entries: &[recent::Entry], now: u64) -> Projects {
    let mut projects = Projects::default();
    for (index, entry) in entries.iter().enumerate() {
        let opened = now.saturating_sub(u64::try_from(index).unwrap_or(u64::MAX));
        match entry {
            recent::Entry::Folders(folders) => {
                let folders = in_order(folders);
                let Some(first) = folders.first() else {
                    continue;
                };
                // The same folders twice are one project.
                if projects
                    .of_folders(&folders)
                    .is_some_and(|project| project.workspace_file.is_none())
                {
                    continue;
                }
                let name = projects.name_for(first);
                projects.push(name, &folders, None, now, opened);
            }
            recent::Entry::Workspace(file) => {
                if file.as_os_str().is_empty() || projects.of_workspace_file(file).is_some() {
                    continue;
                }
                let name = projects.unique(&workspace_name(file));
                projects.push(name, &[], Some(file.clone()), now, opened);
            }
        }
    }
    projects
}

/// What [`adopt`] copied.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Adopted {
    /// What was left open was copied.
    pub session: bool,
    /// How many conversations were.
    pub chats: usize,
    /// How many tasks were (their epics and discussions go with them).
    pub issues: usize,
}

impl Adopted {
    /// Whether nothing was copied.
    pub fn is_nothing(&self) -> bool {
        *self == Adopted::default()
    }
}

/// Copies to `to` what is kept for `from`, in each store given: the
/// tasks with their epics and discussions, the conversations, and what was
/// left open. For a project (`to`) that takes over what was kept for its
/// folders or its workspace file before there were projects (`from`,
/// `Key::of`).
///
/// **It copies, and never moves or writes over**: what is kept for `from`
/// stays as it is, and whatever `to` has already (a task or a
/// conversation of the same id, a session) is left as it is. So it can be
/// done again after a failure, and done twice it copies nothing the
/// second time. Blocking.
pub fn adopt(
    from: &Key,
    to: &Key,
    sessions: Option<&session::Store>,
    chats: Option<&chats::Store>,
    issues: Option<&issues::Store>,
) -> io::Result<Adopted> {
    let mut adopted = Adopted::default();
    if from == to {
        return Ok(adopted);
    }
    if let Some(issues) = issues {
        adopted.issues = issues.copy_to(from, to)?;
    }
    if let Some(chats) = chats {
        adopted.chats = chats.copy_to(from, to)?;
    }
    if let Some(sessions) = sessions {
        adopted.session = sessions.copy_to(from, to)?;
    }
    Ok(adopted)
}

/// Whether a project needs [`adopt`] before what is kept for it is read:
/// it has not taken over yet, and there is something it could have been
/// kept under before (`Project::old_key`). The copy to make, if so.
pub fn to_adopt(project: &Project) -> Option<(Key, Key)> {
    if project.adopted {
        return None;
    }
    Some((project.old_key()?, project.key()))
}

/// Now, in milliseconds since 1970, as projects note when they were made
/// and opened.
pub fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|since| u64::try_from(since.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
}

/// Makes, if it is not there, and gives back the folder `scratch` of
/// `app_folder` (the app's own folder, where the settings are): where
/// Claude Code and Codex run in the place with no project. Empty as it is
/// made; whatever is put there later stays. Blocking.
pub fn scratch(app_folder: &Path) -> io::Result<PathBuf> {
    let folder = app_folder.join("scratch");
    fs::create_dir_all(&folder)?;
    Ok(folder)
}

/// Where the projects are kept on this system, if it says where such
/// things go: `projects.json` beside the settings file.
pub fn default_file() -> Option<PathBuf> {
    Some(settings::default_file()?.parent()?.join("projects.json"))
}

/// The file the projects are kept in, and how new what was written there
/// last is.
///
/// Reading and writing block, so they are for a background thread; any
/// number may run at once, in any order.
#[derive(Debug)]
pub struct Store {
    file: PathBuf,
    /// The turn of the newest projects written, so that older ones that
    /// arrive late do not replace them.
    written: Mutex<u64>,
}

impl Store {
    pub fn new(file: PathBuf) -> Self {
        Self {
            file,
            written: Mutex::new(0),
        }
    }

    /// Whether anything was ever kept: without a file, this is the first
    /// run with projects ([`from_recent`]).
    pub fn exists(&self) -> bool {
        self.file.exists()
    }

    /// The projects that are kept; none if there are none to be had.
    /// Whatever the file, an answer, not a panic.
    pub fn load(&self) -> Projects {
        let json = {
            // Not while the file is being written.
            let _written = self.written.lock().unwrap_or_else(PoisonError::into_inner);
            fs::read_to_string(&self.file)
        };
        json.ok()
            .and_then(|json| serde_json::from_str::<Value>(&json).ok())
            .map(|value| Projects::from_json(&value))
            .unwrap_or_default()
    }

    /// Keeps `projects`. `turn` says how new they are: ones with a lower
    /// turn than the last written are dropped.
    pub fn save(&self, turn: u64, projects: &Projects) -> io::Result<()> {
        // Held while writing, so that two writes are one after the other.
        let mut written = self.written.lock().unwrap_or_else(PoisonError::into_inner);
        if *written > turn {
            return Ok(());
        }
        if let Some(folder) = self.file.parent() {
            fs::create_dir_all(folder)?;
        }
        let mut json = serde_json::to_string_pretty(&projects.to_json())?;
        json.push('\n');
        file_ops::write_file(&self.file, json.as_bytes())?;
        *written = turn;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
