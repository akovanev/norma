//! Epics: named groups of tasks, kept beside the tasks (`epics/<id>.json`),
//! and the tasks laid out under them.

use std::{io, path::PathBuf};

use serde::{Deserialize, Serialize};

use super::{Issue, Store, read_as, sorted, top_level};
use crate::{
    chats::{new_id, now},
    session::Key,
};

/// A group of tasks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Epic {
    pub id: String,
    pub name: String,
    /// When it was made, and last changed, in milliseconds since 1970.
    pub created: u64,
    pub updated: u64,
    /// Put away: it and its tasks are left out of the list unless asked
    /// for.
    #[serde(default)]
    pub archived: bool,
}

impl Epic {
    /// A new epic named `name` (without the blanks around it), made now.
    pub fn new(name: &str) -> Epic {
        let at = now();
        Epic {
            id: new_id(),
            name: name.trim().to_string(),
            created: at,
            updated: at,
            archived: false,
        }
    }

    /// Gives it the name `name`, changed now. A blank name, or the one it
    /// has, changes nothing; says whether it was changed.
    pub fn rename(&mut self, name: &str) -> bool {
        let name = name.trim();
        if name.is_empty() || name == self.name {
            return false;
        }
        self.name = name.to_string();
        self.updated = now().max(self.updated);
        true
    }

    /// Archives or brings it back, changed now. Says whether that was a
    /// change.
    pub fn set_archived(&mut self, archived: bool) -> bool {
        if self.archived == archived {
            return false;
        }
        self.archived = archived;
        self.updated = now().max(self.updated);
        true
    }
}

/// What epics are ordered by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SortBy {
    #[default]
    Name,
    /// When it was made.
    Date,
}

/// How epics are ordered: by name ascending unless said.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EpicSort {
    pub by: SortBy,
    pub descending: bool,
}

/// Puts `epics` in the order `sort` says. Names are compared capitals
/// aside, then by id; dates are when they were made, then by id.
pub fn sort_epics(epics: &mut [Epic], sort: EpicSort) {
    epics.sort_by(|a, b| {
        let order = match sort.by {
            SortBy::Name => a
                .name
                .to_lowercase()
                .cmp(&b.name.to_lowercase())
                .then_with(|| a.id.cmp(&b.id)),
            SortBy::Date => a.created.cmp(&b.created).then_with(|| a.id.cmp(&b.id)),
        };
        if sort.descending {
            order.reverse()
        } else {
            order
        }
    });
}

/// An epic and its top-level tasks; `epic` is `None` for the tasks that
/// are in none.
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    pub epic: Option<Epic>,
    pub issues: Vec<Issue>,
}

/// `issues` in groups: one for each epic, in the order `sort` says
/// (archived epics and their tasks only when `archived`; empty epics
/// are kept), then, if any, one with `epic: None` for the tasks in no epic
/// or in one that is not there. Only top-level tasks, by [`sorted`]:
/// subtasks are for `subtasks_of`.
pub fn grouped(issues: &[Issue], epics: &[Epic], sort: EpicSort, archived: bool) -> Vec<Group> {
    let tops: Vec<Issue> = top_level(issues).into_iter().cloned().collect();
    let mut shown: Vec<Epic> = epics
        .iter()
        .filter(|epic| archived || !epic.archived)
        .cloned()
        .collect();
    sort_epics(&mut shown, sort);
    let mut groups: Vec<Group> = shown
        .into_iter()
        .map(|epic| {
            let inside = tops
                .iter()
                .filter(|issue| issue.epic.as_deref() == Some(epic.id.as_str()))
                .cloned()
                .collect();
            Group {
                issues: sorted(inside),
                epic: Some(epic),
            }
        })
        .collect();
    let loose: Vec<Issue> = tops
        .into_iter()
        .filter(|issue| {
            issue
                .epic
                .as_deref()
                .is_none_or(|id| !epics.iter().any(|epic| epic.id == id))
        })
        .collect();
    if !loose.is_empty() {
        groups.push(Group {
            epic: None,
            issues: sorted(loose),
        });
    }
    groups
}

impl Store {
    pub(super) fn epics_of(&self, key: &Key) -> PathBuf {
        self.folder_of(key).join("epics")
    }

    pub(super) fn write_epic(
        &self,
        turn: u64,
        key: &Key,
        epic: &Epic,
        only_new: bool,
    ) -> io::Result<bool> {
        let file = self.file_in(&self.epics_of(key), &epic.id)?;
        self.write_value(turn, key, file, serde_json::to_value(epic)?, only_new)
    }

    /// Keeps `epic` for `key`; one with a lower `turn` than the last of
    /// the same epic written is dropped.
    pub fn save_epic(&self, turn: u64, key: &Key, epic: &Epic) -> io::Result<()> {
        self.write_epic(turn, key, epic, false).map(|_| ())
    }

    /// The epics kept for `key`, by name. One that can't be read is passed
    /// over.
    pub fn list_epics(&self, key: &Key) -> Vec<Epic> {
        let mut found: Vec<Epic> = self.list_in(&self.epics_of(key), key, |e: &Epic| &e.id);
        sort_epics(&mut found, EpicSort::default());
        found
    }

    /// Forgets the epic `id` of `key`, as of `turn`: a save of an older
    /// turn that arrives later is dropped, a newer one is written. The
    /// tasks in it are left as they are, for the caller to take out of it.
    pub fn delete_epic(&self, turn: u64, key: &Key, id: &str) -> io::Result<()> {
        let file = self.file_in(&self.epics_of(key), id)?;
        self.remove(file, turn)
    }

    /// The epic `id` of `key`.
    pub fn load_epic(&self, key: &Key, id: &str) -> io::Result<Epic> {
        let file = self.file_in(&self.epics_of(key), id)?;
        let text = self
            .read_text(&file)
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        read_as(key, &text, |e: &Epic| &e.id)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "the epic could not be read"))
    }
}
