//! The issues of the tracker (in the UI, tasks; an issue is "a task (an
//! `Issue`)"), kept between runs for each workspace, and
//! for each set of folders opened without one: a title, a description in
//! Markdown, a status, labels and the issues one needs done first. Knows
//! nothing about the UI.
//!
//! Like the conversations (`chats.rs`), this is the app's own memory, in
//! its folder beside the settings: `issues/<hash of what is open>/<id>.json`,
//! a file for each issue, which names what it was kept for, so that two
//! keys with one hash are told apart. Epics (`epics/<id>.json`) and the
//! discussion of a task (`threads/<issue id>.json`) are kept beside them
//! the same way (`epics.rs`, `thread.rs`).

use std::{
    collections::{HashMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
};

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;

use crate::{
    chats::{is_id, new_id, now},
    file_ops, pull_requests,
    session::Key,
    settings,
};

mod context;
pub mod draft;
mod epics;
#[cfg(test)]
mod tests;
mod thread;

pub use context::{Brief, carries_task, with_task};
pub use draft::Draft;
pub use epics::{Epic, EpicSort, Group, SortBy, grouped, sort_epics};
pub use thread::{Entry, EntryKind, Thread};

/// Where an issue stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Not begun.
    #[default]
    Open,
    /// Being worked on.
    InProgress,
    /// The work is done.
    Done,
    /// Put away without being done, or finished with.
    Closed,
}

impl Status {
    /// Every status, in the order `next` goes through them.
    pub const ALL: [Status; 4] = [
        Status::Open,
        Status::InProgress,
        Status::Done,
        Status::Closed,
    ];

    /// The status as it is shown.
    pub fn label(self) -> &'static str {
        match self {
            Status::Open => "Not started",
            Status::InProgress => "In progress",
            Status::Done => "Done",
            Status::Closed => "Closed",
        }
    }

    /// Whether nothing is left to do: done or closed.
    pub fn is_over(self) -> bool {
        matches!(self, Status::Done | Status::Closed)
    }

    /// The status a click on it goes to: open, in progress, done, closed,
    /// and open again.
    pub fn next(self) -> Status {
        match self {
            Status::Open => Status::InProgress,
            Status::InProgress => Status::Done,
            Status::Done => Status::Closed,
            Status::Closed => Status::Open,
        }
    }
}

/// An issue as it is kept.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Issue {
    /// Its name among the others of its workspace ([`new_id`]).
    pub id: String,
    /// Its number, shown as `#12`: no two issues of a workspace have one.
    pub number: u32,
    pub title: String,
    /// What it is about, in Markdown.
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub status: Status,
    #[serde(default)]
    pub labels: Vec<String>,
    /// The ids of the issues that are to be done before this one.
    #[serde(default)]
    pub needs: Vec<String>,
    /// When it was made, and when it was last changed, in milliseconds
    /// since 1970.
    pub created: u64,
    pub updated: u64,
    /// A short overview, shown by default; the `description` is the full
    /// text.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub summary: String,
    /// The id of the task this is a subtask of. One level only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// The id of its epic.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub epic: Option<String>,
    /// The branch the work is on, by name: what its pull requests are
    /// found by. Never the branch itself: forgetting it deletes nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<Link>,
}

/// A link kept with a task, a pull request for one: an `http` or `https`
/// address, and what it is called (`PR #12 Fix save · merged`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    pub url: String,
    #[serde(default)]
    pub title: String,
}

impl Issue {
    /// A new, open issue with the number and title given (without the
    /// blanks around it), made now.
    pub fn new(number: u32, title: &str) -> Issue {
        let at = now();
        Issue {
            id: new_id(),
            number,
            title: title.trim().to_string(),
            description: String::new(),
            status: Status::Open,
            labels: Vec::new(),
            needs: Vec::new(),
            created: at,
            updated: at,
            summary: String::new(),
            parent: None,
            epic: None,
            branch: None,
            links: Vec::new(),
        }
    }

    /// A new subtask of `parent`, in the same epic. `None` when `parent`
    /// is a subtask itself: there is one level only.
    pub fn new_subtask(number: u32, title: &str, parent: &Issue) -> Option<Issue> {
        if parent.parent.is_some() {
            return None;
        }
        let mut made = Issue::new(number, title);
        made.parent = Some(parent.id.clone());
        made.epic = parent.epic.clone();
        Some(made)
    }

    /// Makes it a subtask of `parent`, or a task of its own with `None`,
    /// changed now. Refused (false) for a parent that is a subtask, or
    /// itself. Says whether it was changed. (That it has subtasks of its
    /// own is for [`can_parent`].)
    pub fn set_parent(&mut self, parent: Option<&Issue>) -> bool {
        let id = parent.map(|parent| parent.id.clone());
        if let Some(parent) = parent
            && (parent.parent.is_some() || parent.id == self.id)
        {
            return false;
        }
        if id == self.parent {
            return false;
        }
        self.parent = id;
        self.updated = now().max(self.updated);
        true
    }

    /// Puts it in the epic `epic`, or in none, changed now. Says whether
    /// that was a change.
    pub fn move_to(&mut self, epic: Option<&str>) -> bool {
        if self.epic.as_deref() == epic {
            return false;
        }
        self.epic = epic.map(str::to_string);
        self.updated = now().max(self.updated);
        true
    }

    /// Gives it the overview `text`, as it is written, changed now. Says
    /// whether it was changed.
    pub fn summarize(&mut self, text: &str) -> bool {
        if text == self.summary {
            return false;
        }
        self.summary = text.to_string();
        self.updated = now().max(self.updated);
        true
    }

    /// Adds a link, changed now. Only an `http` or `https` address is one
    /// (`pull_requests::is_link`): anything else, or one it has, changes
    /// nothing; says whether it was added.
    pub fn add_link(&mut self, url: &str, title: &str) -> bool {
        let url = url.trim();
        if !pull_requests::is_link(url) || self.links.iter().any(|link| link.url == url) {
            return false;
        }
        self.links.push(Link {
            url: url.to_string(),
            title: title.trim().to_string(),
        });
        self.updated = now().max(self.updated);
        true
    }

    /// Gives it the branch `branch` (its name, without the blanks around
    /// it), or none, changed now. A blank name is none. Says whether that
    /// was a change.
    pub fn set_branch(&mut self, branch: Option<&str>) -> bool {
        let branch = branch.map(str::trim).filter(|name| !name.is_empty());
        if self.branch.as_deref() == branch {
            return false;
        }
        self.branch = branch.map(str::to_string);
        self.updated = now().max(self.updated);
        true
    }

    /// Takes away the link to `url`. Says whether there was one.
    pub fn remove_link(&mut self, url: &str) -> bool {
        let before = self.links.len();
        self.links.retain(|link| link.url != url);
        let removed = self.links.len() != before;
        if removed {
            self.updated = now().max(self.updated);
        }
        removed
    }

    /// Marks it changed now, for what is kept beside it: an entry of its
    /// discussion added, edited or deleted.
    pub fn touch(&mut self) {
        self.updated = now().max(self.updated);
    }

    /// Puts it in `status`, changed now. Says whether that was a change.
    pub fn set_status(&mut self, status: Status) -> bool {
        if self.status == status {
            return false;
        }
        self.status = status;
        self.updated = now().max(self.updated);
        true
    }

    /// Gives it the title `title` (without the blanks around it), changed
    /// now. A blank title, or the one it has, changes nothing; says
    /// whether it was changed.
    pub fn rename(&mut self, title: &str) -> bool {
        let title = title.trim();
        if title.is_empty() || title == self.title {
            return false;
        }
        self.title = title.to_string();
        self.updated = now().max(self.updated);
        true
    }

    /// Gives it the description `text`, as it is written (Markdown),
    /// changed now. The description it has changes nothing; says whether
    /// it was changed.
    pub fn describe(&mut self, text: &str) -> bool {
        if text == self.description {
            return false;
        }
        self.description = text.to_string();
        self.updated = now().max(self.updated);
        true
    }
}

/// The number for the next issue: one more than the highest, or 1 when
/// there are none.
pub fn next_number(issues: &[Issue]) -> u32 {
    issues
        .iter()
        .map(|issue| issue.number)
        .max()
        .map_or(1, |most| most.saturating_add(1))
}

/// Whether the task `id` may be made a subtask of `parent`: both are
/// there, they differ, `parent` is not a subtask and `id` has no subtasks.
pub fn can_parent(issues: &[Issue], id: &str, parent: &str) -> bool {
    let find = |wanted: &str| issues.iter().find(|issue| issue.id == wanted);
    id != parent
        && find(id).is_some()
        && find(parent).is_some_and(|parent| parent.parent.is_none())
        && !issues
            .iter()
            .any(|issue| issue.parent.as_deref() == Some(id))
}

/// The subtasks of `parent_id`, in the order they were added.
pub fn subtasks_of<'a>(issues: &'a [Issue], parent_id: &str) -> Vec<&'a Issue> {
    let mut found: Vec<&Issue> = issues
        .iter()
        .filter(|issue| issue.parent.as_deref() == Some(parent_id))
        .collect();
    found.sort_by(|a, b| a.number.cmp(&b.number).then_with(|| a.id.cmp(&b.id)));
    found
}

/// The tasks that are not subtasks, in the order given. A subtask whose
/// parent is not there is shown at the top rather than lost.
pub fn top_level(issues: &[Issue]) -> Vec<&Issue> {
    let ids: HashSet<&str> = issues.iter().map(|issue| issue.id.as_str()).collect();
    issues
        .iter()
        .filter(|issue| {
            issue
                .parent
                .as_deref()
                .is_none_or(|parent| !ids.contains(parent))
        })
        .collect()
}

/// How the subtasks of a task stand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Progress {
    pub not_started: usize,
    pub in_progress: usize,
    pub done: usize,
    pub closed: usize,
}

impl Progress {
    pub fn of(subtasks: &[&Issue]) -> Progress {
        let mut progress = Progress::default();
        for issue in subtasks {
            match issue.status {
                Status::Open => progress.not_started += 1,
                Status::InProgress => progress.in_progress += 1,
                Status::Done => progress.done += 1,
                Status::Closed => progress.closed += 1,
            }
        }
        progress
    }

    pub fn total(&self) -> usize {
        self.not_started + self.in_progress + self.done + self.closed
    }

    /// How many are over: done or closed.
    pub fn over(&self) -> usize {
        self.done + self.closed
    }

    /// `2/5 done` (done and closed over all), empty for none.
    pub fn label(&self) -> String {
        match self.total() {
            0 => String::new(),
            total => format!("{}/{} done", self.over(), total),
        }
    }

    /// Each status that has any, in words: `1 in progress · 2 done · 1
    /// closed · 1 not started`, in that order; empty for none.
    pub fn words(&self) -> String {
        [
            (self.in_progress, "in progress"),
            (self.done, "done"),
            (self.closed, "closed"),
            (self.not_started, "not started"),
        ]
        .into_iter()
        .filter(|(count, _)| *count > 0)
        .map(|(count, words)| format!("{count} {words}"))
        .collect::<Vec<_>>()
        .join(" · ")
    }
}

/// The ids of `id` and of its subtasks, for a delete that takes them
/// along. `id` first; just `id` when it is not there.
pub fn with_subtasks(issues: &[Issue], id: &str) -> Vec<String> {
    let mut ids = vec![id.to_string()];
    ids.extend(subtasks_of(issues, id).into_iter().map(|i| i.id.clone()));
    ids
}

/// `issues` for a list: those with something left to do first, then
/// those that are over, each the highest number (the newest) first.
pub fn sorted(mut issues: Vec<Issue>) -> Vec<Issue> {
    issues.sort_by(|a, b| {
        a.status
            .is_over()
            .cmp(&b.status.is_over())
            .then_with(|| b.number.cmp(&a.number))
            .then_with(|| b.id.cmp(&a.id))
    });
    issues
}

/// Where the issues are kept on this system, if it says where such things
/// go: the folder `issues` beside the settings file.
pub fn default_folder() -> Option<PathBuf> {
    Some(settings::default_file()?.parent()?.join("issues"))
}

/// The folder the issues are kept in, and what has been written there.
///
/// Reading and writing block, so they are for a background thread; any
/// number may run at once, in any order.
#[derive(Debug)]
pub struct Store {
    folder: PathBuf,
    /// The turn of the newest of each issue written, so that an older one
    /// that arrives late does not replace it.
    written: Mutex<HashMap<PathBuf, u64>>,
}

impl Store {
    pub fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            written: Mutex::new(HashMap::new()),
        }
    }

    /// The folder of `key`'s issues.
    fn folder_of(&self, key: &Key) -> PathBuf {
        let name = key.file_name();
        let name = name.strip_suffix(".json").unwrap_or(&name);
        self.folder.join(name)
    }

    fn file_of(&self, key: &Key, id: &str) -> io::Result<PathBuf> {
        self.file_in(&self.folder_of(key), id)
    }

    /// The file of `id` in `folder`.
    fn file_in(&self, folder: &Path, id: &str) -> io::Result<PathBuf> {
        if !is_id(id) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "not the name of an issue",
            ));
        }
        Ok(folder.join(format!("{id}.json")))
    }

    /// Keeps `issue` for `key`. `turn` says how new it is: one with a lower
    /// turn than the last one written of the same issue is dropped.
    pub fn save(&self, turn: u64, key: &Key, issue: &Issue) -> io::Result<()> {
        self.write(turn, key, issue, false).map(|_| ())
    }

    /// Writes `issue` for `key`, and says whether it was written. With
    /// `only_new`, an issue whose file is there, or that was forgotten, is
    /// left as it is.
    fn write(&self, turn: u64, key: &Key, issue: &Issue, only_new: bool) -> io::Result<bool> {
        let file = self.file_of(key, &issue.id)?;
        self.write_value(turn, key, file, serde_json::to_value(issue)?, only_new)
    }

    /// Writes `json` (an object) with the key's words to `file`, and says
    /// whether it was written, by the rules of [`Store::write`].
    fn write_value(
        &self,
        turn: u64,
        key: &Key,
        file: PathBuf,
        mut json: Value,
        only_new: bool,
    ) -> io::Result<bool> {
        // Held while writing, so that two writes of one file are one after
        // the other and in order.
        let mut written = self.written.lock().unwrap_or_else(PoisonError::into_inner);
        if written.get(&file).is_some_and(|newest| *newest > turn) {
            return Ok(false);
        }
        if only_new && file.exists() {
            return Ok(false);
        }
        if let Some(object) = json.as_object_mut() {
            key.write(object);
        }
        let mut text = serde_json::to_string(&json)?;
        text.push('\n');
        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder)?;
        }
        file_ops::write_file(&file, text.as_bytes())?;
        written.insert(file, turn);
        Ok(true)
    }

    /// The text of `file`, if it can be read, not while it is written.
    fn read_text(&self, file: &Path) -> Option<String> {
        let _written = self.written.lock().unwrap_or_else(PoisonError::into_inner);
        fs::read_to_string(file).ok()
    }

    /// Takes `file` away, as of `turn`: a write of an older turn that
    /// arrives later is dropped, one of a newer turn is written
    /// (`u64::MAX` for what is gone for good, a deleted issue). A remove
    /// older than the last write of the file does nothing. The guard is put
    /// in only once the file is gone (or was not there): a failure leaves
    /// later saves working.
    fn remove(&self, file: PathBuf, turn: u64) -> io::Result<()> {
        let mut written = self.written.lock().unwrap_or_else(PoisonError::into_inner);
        if written.get(&file).is_some_and(|newest| *newest > turn) {
            return Ok(());
        }
        match fs::remove_file(&file) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        written.insert(file, turn);
        Ok(())
    }

    /// The ids of the files in `folder`, `<id>.json` each.
    fn ids_in(&self, folder: &Path) -> Vec<String> {
        let Ok(entries) = fs::read_dir(folder) else {
            return Vec::new();
        };
        entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
            .filter_map(|path| {
                path.file_stem()
                    .and_then(|stem| stem.to_str())
                    .filter(|stem| is_id(stem))
                    .map(str::to_string)
            })
            .collect()
    }

    /// Everything of `folder` that reads as a `T` kept for `key`.
    fn list_in<T: DeserializeOwned>(
        &self,
        folder: &Path,
        key: &Key,
        id_of: fn(&T) -> &str,
    ) -> Vec<T> {
        self.ids_in(folder)
            .into_iter()
            .filter_map(|id| {
                let text = self.read_text(&self.file_in(folder, &id).ok()?)?;
                read_as(key, &text, id_of)
            })
            .collect()
    }

    /// The issue `id` of `key`.
    pub fn load(&self, key: &Key, id: &str) -> io::Result<Issue> {
        let file = self.file_of(key, id)?;
        let text = {
            // Not while it is being written.
            let _written = self.written.lock().unwrap_or_else(PoisonError::into_inner);
            fs::read_to_string(file)?
        };
        read(key, &text).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidData, "the issue could not be read")
        })
    }

    /// The issues kept for `key` (subtasks too), as [`sorted`] puts them.
    /// One that can't be read is passed over.
    pub fn list(&self, key: &Key) -> Vec<Issue> {
        sorted(self.list_in(&self.folder_of(key), key, |issue: &Issue| &issue.id))
    }

    /// Forgets the issue `id` of `key`, and then its discussion: both stay
    /// forgotten, whatever arrives later. One that is not there is
    /// forgotten already. An issue that can't be removed is an error, its
    /// discussion is left, and later saves of both still work; once the
    /// issue is gone, a discussion that can't be removed is no error of
    /// the issue's (nothing reaches it any more).
    pub fn delete(&self, key: &Key, id: &str) -> io::Result<()> {
        let file = self.file_of(key, id)?;
        self.remove(file, u64::MAX)?;
        let thread = self.file_in(&self.threads_of(key), id)?;
        let _ = self.remove(thread, u64::MAX);
        Ok(())
    }

    /// Keeps for `to` every issue of `from` that `to` has no issue with the
    /// same id of, and the epics and discussions it lacks too, for when
    /// what is open changes and so does the key. What is in `from` stays as
    /// it is. Says how many issues were copied.
    pub fn copy_to(&self, from: &Key, to: &Key) -> io::Result<usize> {
        let mut copied = 0;
        for issue in self.list(from) {
            if self.write(0, to, &issue, true)? {
                copied += 1;
            }
        }
        for epic in self.list_epics(from) {
            self.write_epic(0, to, &epic, true)?;
        }
        for id in self.ids_in(&self.threads_of(from)) {
            // A discussion that can't be read is left where it is, not
            // copied as empty, and does not stop the rest.
            if let Ok(thread) = self.load_thread(from, &id)
                && !thread.entries.is_empty()
            {
                self.write_thread(0, to, &id, &thread, true)?;
            }
        }
        Ok(copied)
    }
}

/// Whether the issues of `from` are to be copied to `to` when what is
/// open changes: when `to` is a project and `from` a workspace file or
/// folders, as they were kept before there were projects (the project
/// takes them over); when `to` is a workspace file (saved from what was
/// open), or its folders hold every folder of `from`. Not when folders
/// were only removed or replaced, nor from a workspace file to bare
/// folders; and never from a project or from the place with no project to
/// anything else, nor to that place. Two keys that are the same carry,
/// and the copy then copies nothing.
pub fn carries(from: &Key, to: &Key) -> bool {
    if from == to {
        return true;
    }
    let before_projects = |key: &Key| key.project_id().is_none() && !key.is_no_project();
    if !before_projects(from) {
        return false;
    }
    if !before_projects(to) {
        return to.project_id().is_some();
    }
    if to.workspace().is_some() {
        return true;
    }
    from.workspace().is_none() && from.folders().iter().all(|f| to.folders().contains(f))
}

/// The issue in `text`, if it was kept for `key` and can be read.
fn read(key: &Key, text: &str) -> Option<Issue> {
    read_as(key, text, |issue: &Issue| &issue.id)
}

/// The `T` in `text`, if it was kept for `key`, can be read and `id_of`
/// says a name that is one.
fn read_as<T: DeserializeOwned>(key: &Key, text: &str, id_of: fn(&T) -> &str) -> Option<T> {
    let value = read_value(key, text)?;
    let found: T = serde_json::from_value(value).ok()?;
    is_id(id_of(&found)).then_some(found)
}

/// The object in `text`, if it was kept for `key`.
fn read_value(key: &Key, text: &str) -> Option<Value> {
    let value: Value = serde_json::from_str(text).ok()?;
    key.wrote(value.as_object()?).then_some(value)
}
