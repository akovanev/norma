//! The conversations with the assistant, kept between runs for each
//! workspace, and for each set of folders opened without one: what was
//! said, what the tools did, the model, and what the provider can go on
//! with the conversation by. Knows nothing about the UI.
//!
//! Like the sessions (`session.rs`), this is the app's own memory, in its
//! folder beside the settings: `chats/<hash of what is open>/<id>.json`,
//! a file for each conversation, which names what it was kept for, so
//! that two keys with one hash are told apart.

use std::{
    collections::HashMap,
    fs, io,
    path::PathBuf,
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    agent::{Model, Provider, Tool},
    file_ops,
    session::Key,
    settings,
};

/// The most conversations listed for a workspace, the newest first.
pub const MOST_LISTED: usize = 200;

fn is_false(value: &bool) -> bool {
    !value
}

/// A conversation as it is kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Chat {
    /// Its name among the others of its workspace ([`new_id`]).
    pub id: String,
    /// The start of what was first said.
    pub title: String,
    pub provider: Provider,
    /// The model chosen, if one was.
    #[serde(default)]
    pub model: Option<Model>,
    /// How hard the model was told to think, if it was told.
    #[serde(default)]
    pub effort: Option<String>,
    /// Whether each message asked it to prefer subagents; kept only
    /// when on.
    #[serde(default, skip_serializing_if = "is_false")]
    pub subagents: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub review: bool,
    /// What the provider goes on with the conversation by, for one that
    /// keeps it (Claude Code's session, Codex's thread).
    #[serde(default)]
    pub resume: Option<String>,
    /// When it began, and when something was last said, in milliseconds
    /// since 1970: two said in one second are told apart.
    pub created: u64,
    pub updated: u64,
    pub parts: Vec<Part>,
}

/// A part of a conversation, in the order they came.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Part {
    /// What the user said, and the pictures said with it.
    Mine {
        text: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        images: Vec<Picture>,
    },
    /// What the model said.
    Answer { text: String },
    /// A tool the model used, what it answered, and how it ended:
    /// `done`, `failed`, `denied`, `unanswered` or `stopped`.
    Tool {
        tool: Tool,
        #[serde(default)]
        answer: Option<String>,
        state: String,
    },
    /// A line of the panel's own: a turn stopped, or failed.
    Note { text: String, error: bool },
}

/// A picture that was said with a message: what it was, not the picture.
///
/// Its bytes are not kept. A file of a conversation is read whole to list
/// it and written whole at each turn, and nothing here is ever cleared
/// away, while a picture of a screen is some megabytes; Claude Code keeps
/// what it was sent in its own record of the conversation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Picture {
    /// What kind of file it was: `image/png`.
    pub media_type: String,
    /// How big, in pixels.
    pub width: u32,
    pub height: u32,
}

/// What the list of a workspace's conversations shows of one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summary {
    pub id: String,
    pub title: String,
    pub provider: Provider,
    pub model: Option<String>,
    pub updated: u64,
}

impl Chat {
    pub fn summary(&self) -> Summary {
        Summary {
            id: self.id.clone(),
            title: self.title.clone(),
            provider: self.provider,
            model: self.model.as_ref().map(|model| model.name.clone()),
            updated: self.updated,
        }
    }
}

/// Milliseconds since 1970, now.
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        })
}

/// A name for a new conversation, unlike any other: when it began, to
/// the microsecond, and a count of those named by this run.
pub fn new_id() -> String {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let micros = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_micros());
    let count = COUNT.fetch_add(1, Ordering::Relaxed);
    format!("{micros:x}-{count:x}")
}

/// Whether `id` is one [`new_id`] could have made, and so names a file
/// in the folder and nothing outside it.
pub(crate) fn is_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() || byte == b'-')
}

/// How long ago `then` was, at `now` (both in milliseconds), in a few
/// words.
pub fn ago(then: u64, now: u64) -> String {
    let seconds = now.saturating_sub(then) / 1000;
    let (minute, hour, day) = (60, 60 * 60, 24 * 60 * 60);
    match seconds {
        _ if seconds < minute => "just now".to_string(),
        _ if seconds < hour => format!("{} min ago", seconds / minute),
        _ if seconds < day => format!("{} h ago", seconds / hour),
        _ if seconds < 2 * day => "yesterday".to_string(),
        _ if seconds < 14 * day => format!("{} days ago", seconds / day),
        _ if seconds < 60 * day => format!("{} weeks ago", seconds / (7 * day)),
        _ if seconds < 365 * day => format!("{} months ago", seconds / (30 * day)),
        _ => format!("{} years ago", seconds / (365 * day)),
    }
}

/// Where the conversations are kept on this system, if it says where
/// such things go: the folder `chats` beside the settings file.
pub fn default_folder() -> Option<PathBuf> {
    Some(settings::default_file()?.parent()?.join("chats"))
}

/// The folder the conversations are kept in, and what has been written
/// there.
///
/// Reading and writing block, so they are for a background thread; any
/// number may run at once, in any order.
#[derive(Debug)]
pub struct Store {
    folder: PathBuf,
    /// The turn of the newest of each conversation written, so that an
    /// older one that arrives late does not replace it.
    written: Mutex<HashMap<PathBuf, u64>>,
}

impl Store {
    pub fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            written: Mutex::new(HashMap::new()),
        }
    }

    /// The folder of `key`'s conversations.
    fn folder_of(&self, key: &Key) -> PathBuf {
        let name = key.file_name();
        let name = name.strip_suffix(".json").unwrap_or(&name);
        self.folder.join(name)
    }

    fn file_of(&self, key: &Key, id: &str) -> io::Result<PathBuf> {
        if !is_id(id) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "not the name of a conversation",
            ));
        }
        Ok(self.folder_of(key).join(format!("{id}.json")))
    }

    /// Keeps `chat` for `key`. `turn` says how new it is: one with a lower
    /// turn than the last one written of the same conversation is dropped.
    pub fn save(&self, turn: u64, key: &Key, chat: &Chat) -> io::Result<()> {
        let file = self.file_of(key, &chat.id)?;
        // Held while writing, so that two writes of one file are one after
        // the other and in order.
        let mut written = self.written.lock().unwrap_or_else(PoisonError::into_inner);
        if written.get(&file).is_some_and(|newest| *newest > turn) {
            return Ok(());
        }
        let mut json = serde_json::to_value(chat)?;
        if let Some(object) = json.as_object_mut() {
            key.write(object);
        }
        let mut text = serde_json::to_string(&json)?;
        text.push('\n');
        fs::create_dir_all(self.folder_of(key))?;
        file_ops::write_file(&file, text.as_bytes())?;
        written.insert(file, turn);
        Ok(())
    }

    /// The conversation `id` of `key`.
    pub fn load(&self, key: &Key, id: &str) -> io::Result<Chat> {
        let file = self.file_of(key, id)?;
        let text = {
            // Not while it is being written.
            let _written = self.written.lock().unwrap_or_else(PoisonError::into_inner);
            fs::read_to_string(file)?
        };
        read(key, &text).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "the conversation could not be read",
            )
        })
    }

    /// The conversations kept for `key`, the newest first. One that can't
    /// be read is passed over.
    pub fn list(&self, key: &Key) -> Vec<Summary> {
        let Ok(entries) = fs::read_dir(self.folder_of(key)) else {
            return Vec::new();
        };
        let mut found: Vec<Summary> = entries
            .filter_map(Result::ok)
            .filter(|entry| {
                entry
                    .path()
                    .file_stem()
                    .and_then(|stem| stem.to_str())
                    .is_some_and(is_id)
                    && entry.path().extension().is_some_and(|ext| ext == "json")
            })
            .filter_map(|entry| {
                let text = {
                    let _written = self.written.lock().unwrap_or_else(PoisonError::into_inner);
                    fs::read_to_string(entry.path()).ok()?
                };
                Some(read(key, &text)?.summary())
            })
            .collect();
        found.sort_by(|a, b| b.updated.cmp(&a.updated).then_with(|| b.id.cmp(&a.id)));
        found.truncate(MOST_LISTED);
        found
    }

    /// Forgets the conversation `id` of `key`. One that is not there is
    /// forgotten already.
    pub fn delete(&self, key: &Key, id: &str) -> io::Result<()> {
        let file = self.file_of(key, id)?;
        let mut written = self.written.lock().unwrap_or_else(PoisonError::into_inner);
        // Anything of it that arrives late is older than this.
        written.insert(file.clone(), u64::MAX);
        match fs::remove_file(file) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }
}

/// The conversation in `text`, if it was kept for `key` and can be read.
fn read(key: &Key, text: &str) -> Option<Chat> {
    let value: Value = serde_json::from_str(text).ok()?;
    if !key.wrote(value.as_object()?) {
        return None;
    }
    let chat: Chat = serde_json::from_value(value).ok()?;
    is_id(&chat.id).then_some(chat)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    fn temp_folder(name: &str) -> PathBuf {
        let folder =
            std::env::temp_dir().join(format!("norma-chats-{name}-{}", std::process::id()));
        fs::remove_dir_all(&folder).ok();
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn key(folder: &str) -> Key {
        Key::of(None, &[PathBuf::from(folder)]).unwrap()
    }

    fn chat(title: &str, updated: u64) -> Chat {
        Chat {
            id: new_id(),
            title: title.to_string(),
            provider: Provider::Claude,
            model: Some(Model {
                provider: Provider::Claude,
                id: "haiku".to_string(),
                name: "Haiku 5.5".to_string(),
                note: String::new(),
                resolved: "claude-haiku-5-5".to_string(),
                more: false,
                efforts: vec!["low".to_string(), "high".to_string()],
            }),
            effort: Some("high".to_string()),
            subagents: true,
            review: false,
            resume: Some("session-1".to_string()),
            created: updated,
            updated,
            parts: vec![
                Part::Mine {
                    text: "hello 😀".to_string(),
                    images: vec![Picture {
                        media_type: "image/png".to_string(),
                        width: 640,
                        height: 480,
                    }],
                },
                Part::Tool {
                    tool: Tool {
                        id: "t1".to_string(),
                        name: "Bash".to_string(),
                        summary: "ls".to_string(),
                        is_path: false,
                        detail: "ls".to_string(),
                        is_diff: false,
                    },
                    answer: Some("README.md".to_string()),
                    state: "done".to_string(),
                },
                Part::Answer {
                    text: "**hi**".to_string(),
                },
                Part::Note {
                    text: "Stopped.".to_string(),
                    error: false,
                },
            ],
        }
    }

    #[test]
    fn a_conversation_is_kept_and_read_again() {
        let store = Store::new(temp_folder("kept"));
        let work = key("/work/app");
        let first = chat("first", 100);
        store.save(1, &work, &first).unwrap();
        assert_eq!(store.load(&work, &first.id).unwrap(), first);
        // As it says what it was kept for, another key does not see it.
        assert!(store.list(&key("/work/other")).is_empty());
        assert!(store.load(&key("/work/other"), &first.id).is_err());

        let second = chat("second", 200);
        store.save(2, &work, &second).unwrap();
        let listed: Vec<String> = store
            .list(&work)
            .into_iter()
            .map(|chat| chat.title)
            .collect();
        assert_eq!(listed, ["second", "first"]);
        assert_eq!(store.list(&work)[0].model.as_deref(), Some("Haiku 5.5"));
    }

    #[test]
    fn a_conversation_with_codex_is_kept_by_its_thread() {
        let store = Store::new(temp_folder("codex"));
        let work = key("/work/app");
        let mut kept = chat("codex", 100);
        kept.provider = Provider::Codex;
        if let Some(model) = &mut kept.model {
            model.provider = Provider::Codex;
            model.id = "gpt-6-luna".to_string();
        }
        kept.resume = Some("01a2940e-thread".to_string());
        store.save(1, &work, &kept).unwrap();
        assert_eq!(store.load(&work, &kept.id).unwrap(), kept);
        assert_eq!(store.list(&work)[0].provider, Provider::Codex);
        // Written by the provider's name, as the others are.
        let written = serde_json::to_value(&kept).unwrap();
        assert_eq!(written["provider"], "codex");
        assert_eq!(written["model"]["provider"], "codex");
        // A file written before Codex was a provider reads as it did.
        let older = serde_json::to_value(chat("older", 50)).unwrap();
        let read: Chat = serde_json::from_value(older).unwrap();
        assert_eq!(read.provider, Provider::Claude);
    }

    #[test]
    fn the_newest_turn_wins() {
        let store = Store::new(temp_folder("turns"));
        let work = key("/work/app");
        let mut kept = chat("newer", 100);
        store.save(5, &work, &kept).unwrap();
        let newer = kept.clone();
        kept.title = "older".to_string();
        store.save(4, &work, &kept).unwrap();
        assert_eq!(store.load(&work, &kept.id).unwrap(), newer);
        // Forgotten, it stays forgotten whatever arrives late.
        store.delete(&work, &kept.id).unwrap();
        store.save(6, &work, &kept).unwrap();
        assert!(store.list(&work).is_empty());
        store.delete(&work, &kept.id).unwrap();
    }

    #[test]
    fn what_is_not_a_conversation_is_passed_over() {
        let folder = temp_folder("odd");
        let store = Store::new(folder.clone());
        let work = key("/work/app");
        store.save(1, &work, &chat("good", 1)).unwrap();
        let kept = fs::read_dir(&folder)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        fs::write(kept.join("abc.json"), "{ not json").unwrap();
        fs::write(kept.join("def.json"), "{\"id\": \"def\"}").unwrap();
        fs::write(kept.join("notes.txt"), "hello").unwrap();
        assert_eq!(store.list(&work).len(), 1);
        // A name that would lead out of the folder is refused.
        assert!(store.load(&work, "../../settings").is_err());
        assert!(store.delete(&work, "../x").is_err());
        let mut odd = chat("odd", 1);
        odd.id = "a/b".to_string();
        assert!(store.save(2, &work, &odd).is_err());
        assert!(!Path::new(&folder).join("a").exists());
    }

    #[test]
    fn a_message_kept_before_pictures_were_is_read() {
        let part: Part = serde_json::from_str(r#"{"kind":"mine","text":"hello"}"#).unwrap();
        assert_eq!(
            part,
            Part::Mine {
                text: "hello".to_string(),
                images: Vec::new(),
            }
        );
        // And one with none is written as it was.
        assert_eq!(
            serde_json::to_string(&part).unwrap(),
            r#"{"kind":"mine","text":"hello"}"#
        );
    }

    #[test]
    fn names_are_new_each_time() {
        let names: std::collections::HashSet<String> = (0..1000).map(|_| new_id()).collect();
        assert_eq!(names.len(), 1000);
        assert!(names.iter().all(|name| is_id(name)));
    }

    #[test]
    fn how_long_ago() {
        let now = 100_000_000;
        for (seconds, said) in [
            (5, "just now"),
            (125, "2 min ago"),
            (3 * 3600, "3 h ago"),
            (30 * 3600, "yesterday"),
            (5 * 86400, "5 days ago"),
            (21 * 86400, "3 weeks ago"),
            (90 * 86400, "3 months ago"),
            (800 * 86400, "2 years ago"),
        ] {
            assert_eq!(ago((now - seconds) * 1000, now * 1000), said, "{seconds}");
        }
        // A clock that went back is not in the future.
        assert_eq!(ago(now * 1000 + 50_000, now * 1000), "just now");
    }
}
