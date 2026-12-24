//! The discussion of a task: notes, findings and reviews, in the order
//! they were added, kept in `threads/<issue id>.json`.
//!
//! A discussion that can't be read whole is not read at all
//! ([`Store::load_thread`] says so with an error, never as an empty one),
//! so that nothing writes over it: an entry of a kind this build does not
//! know reads as a note that keeps its word ([`Entry::kind_word`]), and is
//! written back with it; an entry with no id, or a file of another shape,
//! makes the whole discussion unreadable.

use std::{fs, io, path::PathBuf, sync::PoisonError};

use serde::{Deserialize, Serialize};

use super::{Store, read_value};
use crate::{
    chats::{new_id, now},
    session::Key,
};

/// What an entry is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EntryKind {
    #[default]
    Note,
    Finding,
    Review,
}

impl EntryKind {
    /// The word it is written and shown as.
    pub fn word(self) -> &'static str {
        match self {
            EntryKind::Note => "note",
            EntryKind::Finding => "finding",
            EntryKind::Review => "review",
        }
    }

    fn of_word(word: &str) -> Option<EntryKind> {
        [EntryKind::Note, EntryKind::Finding, EntryKind::Review]
            .into_iter()
            .find(|kind| kind.word() == word)
    }
}

/// One thing said about a task.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(from = "RawEntry", into = "RawEntry")]
pub struct Entry {
    pub id: String,
    pub kind: EntryKind,
    /// The word of a kind this build does not know, read as a note and
    /// written back as it was; `None` for the kinds it knows.
    pub kind_word: Option<String>,
    /// `you`, or a model's label.
    pub author: String,
    /// In Markdown.
    pub text: String,
    /// Milliseconds since 1970.
    pub created: u64,
    /// The id of the conversation it came from.
    pub chat: Option<String>,
}

/// An entry as it is written.
#[derive(Serialize, Deserialize)]
struct RawEntry {
    id: String,
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    author: String,
    #[serde(default)]
    text: String,
    #[serde(default)]
    created: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    chat: Option<String>,
}

impl From<RawEntry> for Entry {
    fn from(raw: RawEntry) -> Entry {
        let (kind, kind_word) = match raw.kind.as_deref() {
            None => (EntryKind::Note, None),
            Some(word) => match EntryKind::of_word(word) {
                Some(kind) => (kind, None),
                None => (EntryKind::Note, Some(word.to_string())),
            },
        };
        Entry {
            id: raw.id,
            kind,
            kind_word,
            author: raw.author,
            text: raw.text,
            created: raw.created,
            chat: raw.chat,
        }
    }
}

impl From<Entry> for RawEntry {
    fn from(entry: Entry) -> RawEntry {
        RawEntry {
            kind: Some(
                entry
                    .kind_word
                    .unwrap_or_else(|| entry.kind.word().to_string()),
            ),
            id: entry.id,
            author: entry.author,
            text: entry.text,
            created: entry.created,
            chat: entry.chat,
        }
    }
}

impl Entry {
    /// A note of the user's, made now.
    pub fn note(text: &str) -> Entry {
        Entry::from_model(EntryKind::Note, "you", text, None)
    }

    /// An entry of `kind` by `author`, made now, from the conversation
    /// `chat` if given.
    pub fn from_model(kind: EntryKind, author: &str, text: &str, chat: Option<&str>) -> Entry {
        Entry {
            id: new_id(),
            kind,
            kind_word: None,
            author: author.to_string(),
            text: text.to_string(),
            created: now(),
            chat: chat.map(str::to_string),
        }
    }

    /// Whether it is the user's own note, which can be edited: not a
    /// model's, nor one of a kind this build does not know.
    pub fn is_own_note(&self) -> bool {
        self.kind == EntryKind::Note && self.kind_word.is_none() && self.author == "you"
    }

    /// The word of its kind, as it is shown: `note`, `finding`, `review`,
    /// or the word of a kind this build does not know.
    pub fn kind_label(&self) -> &str {
        self.kind_word.as_deref().unwrap_or(self.kind.word())
    }
}

/// The entries of a task's discussion, in the order added.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Thread {
    /// Required: a file without it is of a shape this build does not
    /// know, not an empty discussion.
    pub entries: Vec<Entry>,
}

impl Thread {
    pub fn add(&mut self, entry: Entry) {
        self.entries.push(entry);
    }

    /// Takes away the entry `id`. Says whether there was one.
    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.entries.len();
        self.entries.retain(|entry| entry.id != id);
        self.entries.len() != before
    }

    /// Gives the entry `id` the text `text`. Says whether it was changed.
    pub fn edit(&mut self, id: &str, text: &str) -> bool {
        match self.entries.iter_mut().find(|entry| entry.id == id) {
            Some(entry) if entry.text != text => {
                entry.text = text.to_string();
                true
            }
            _ => false,
        }
    }
}

impl Store {
    pub(super) fn threads_of(&self, key: &Key) -> PathBuf {
        self.folder_of(key).join("threads")
    }

    pub(super) fn write_thread(
        &self,
        turn: u64,
        key: &Key,
        issue_id: &str,
        thread: &Thread,
        only_new: bool,
    ) -> io::Result<bool> {
        let file = self.file_in(&self.threads_of(key), issue_id)?;
        self.write_value(turn, key, file, serde_json::to_value(thread)?, only_new)
    }

    /// Keeps the discussion of the issue `issue_id` for `key`; one with a
    /// lower `turn` than the last written or deleted is dropped.
    pub fn save_thread(
        &self,
        turn: u64,
        key: &Key,
        issue_id: &str,
        thread: &Thread,
    ) -> io::Result<()> {
        self.write_thread(turn, key, issue_id, thread, false)
            .map(|_| ())
    }

    /// The discussion of the issue `issue_id`: empty when there is none.
    /// One that can't be read, wholly, is an error (`InvalidData`), and so
    /// is a file kept for another key: never an empty discussion, which
    /// the next save would write over it.
    pub fn load_thread(&self, key: &Key, issue_id: &str) -> io::Result<Thread> {
        let file = self.file_in(&self.threads_of(key), issue_id)?;
        let text = {
            // Not while it is being written.
            let _written = self.written.lock().unwrap_or_else(PoisonError::into_inner);
            match fs::read_to_string(&file) {
                Ok(text) => text,
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    return Ok(Thread::default());
                }
                Err(error) => return Err(error),
            }
        };
        read_thread(key, &text).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "the discussion could not be read",
            )
        })
    }

    /// Forgets the discussion of the issue `issue_id` (one whose entries
    /// were all deleted), as of `turn`: a save of an older turn that
    /// arrives later is dropped, a newer one is written. A delete older
    /// than what was written last does nothing. None is forgotten already.
    pub fn delete_thread(&self, turn: u64, key: &Key, issue_id: &str) -> io::Result<()> {
        let file = self.file_in(&self.threads_of(key), issue_id)?;
        self.remove(file, turn)
    }
}

/// The thread in `text`, if it was kept for `key` and can be read whole.
pub(super) fn read_thread(key: &Key, text: &str) -> Option<Thread> {
    serde_json::from_value(read_value(key, text)?).ok()
}
