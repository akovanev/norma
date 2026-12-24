//! The conversations with the assistant, kept between runs for each
//! workspace, and for each set of folders opened without one: what was
//! said, what the tools did, the model, and what the provider can go on
//! with the conversation by. Knows nothing about the UI.
//!
//! Like the sessions (`session.rs`), this is the app's own memory, in its
//! folder beside the settings: `chats/<hash of what is open>/<id>.json`,
//! a file for each conversation, which names what it was kept for, so
//! that two keys with one hash are told apart. What it is kept for is a
//! project, or the place with no project; those kept before there were
//! projects, for a workspace file or a set of folders, are copied to the
//! project made of them ([`Store::copy_to`]).

use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Deserializer, Serialize, Serializer};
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

/// A folder as it is written: as text, whatever its name is made of (a
/// name that is not Unicode would otherwise fail the whole conversation).
fn write_folder<S: Serializer>(folder: &Option<PathBuf>, to: S) -> Result<S::Ok, S::Error> {
    match folder {
        Some(folder) => to.serialize_str(&folder.to_string_lossy()),
        None => to.serialize_none(),
    }
}

/// A folder as it is read: anything that is not a path is none.
fn read_folder<'de, D: Deserializer<'de>>(from: D) -> Result<Option<PathBuf>, D::Error> {
    let value = Value::deserialize(from)?;
    Ok(value
        .as_str()
        .filter(|folder| !folder.is_empty())
        .map(PathBuf::from))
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
    /// The folder of its project the conversation works in, if one was
    /// chosen; kept only when set, so an older file reads as before.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "write_folder",
        deserialize_with = "read_folder"
    )]
    pub folder: Option<PathBuf>,
    /// The id of the task (an issue) it was started from; kept only when
    /// set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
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
    /// The id of the task it was started from, if it was from one.
    pub task: Option<String>,
}

impl Chat {
    pub fn summary(&self) -> Summary {
        Summary {
            id: self.id.clone(),
            title: self.title.clone(),
            provider: self.provider,
            model: self.model.as_ref().map(|model| model.name.clone()),
            updated: self.updated,
            task: self.task.clone(),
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
        self.write(turn, key, chat, false).map(|_| ())
    }

    /// Writes `chat` for `key`, and says whether it was written. With
    /// `only_new`, a conversation whose file is there is left as it is.
    fn write(&self, turn: u64, key: &Key, chat: &Chat, only_new: bool) -> io::Result<bool> {
        let file = self.file_of(key, &chat.id)?;
        // Held while writing, so that two writes of one file are one after
        // the other and in order.
        let mut written = self.written.lock().unwrap_or_else(PoisonError::into_inner);
        if written.get(&file).is_some_and(|newest| *newest > turn) {
            return Ok(false);
        }
        if only_new && file.exists() {
            return Ok(false);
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
        Ok(true)
    }

    /// The ids of the files in `folder`, `<id>.json` each.
    fn ids_in(folder: &Path) -> Vec<String> {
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

    /// Keeps for `to` every conversation of `from` that `to` has none
    /// with the same id of, written again since each names what it is
    /// kept for: for a project that takes over what was kept for its
    /// folders. Nothing of `to` is written over, one deleted there by this
    /// run stays deleted, what is in `from` stays as it is, and one that
    /// can't be read is passed over. Says how many were copied.
    pub fn copy_to(&self, from: &Key, to: &Key) -> io::Result<usize> {
        if from == to {
            return Ok(0);
        }
        let folder = self.folder_of(from);
        let mut copied = 0;
        for id in Self::ids_in(&folder) {
            let text = {
                // Not while it is being written.
                let _written = self.written.lock().unwrap_or_else(PoisonError::into_inner);
                fs::read_to_string(folder.join(format!("{id}.json")))
            };
            let Some(chat) = text.ok().and_then(|text| read(from, &text)) else {
                continue;
            };
            if self.write(0, to, &chat, true)? {
                copied += 1;
            }
        }
        Ok(copied)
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
        let folder = self.folder_of(key);
        let mut found: Vec<Summary> = Self::ids_in(&folder)
            .into_iter()
            .filter_map(|id| {
                let text = {
                    let _written = self.written.lock().unwrap_or_else(PoisonError::into_inner);
                    fs::read_to_string(folder.join(format!("{id}.json"))).ok()?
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
    use super::*;
    use crate::projects::ProjectId;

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
            folder: None,
            task: None,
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

    #[test]
    fn a_file_from_before_folders_and_tasks_reads_as_before() {
        let store = Store::new(temp_folder("older"));
        let work = key("/work/app");
        let mut kept = chat("older", 100);
        // Neither is written unless set, so a file is as it was.
        let written = serde_json::to_value(&kept).unwrap();
        assert_eq!(written.get("folder"), None);
        assert_eq!(written.get("task"), None);
        store.save(1, &work, &kept).unwrap();
        let file = store.file_of(&work, &kept.id).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        assert!(!text.contains("\"folder\""), "{text}");
        assert!(!text.contains("\"task\""), "{text}");
        // A file written before there were any: no `folder`, no `task`,
        // nor the switches kept only when on.
        fs::write(
            &file,
            format!(
                "{{\"id\":\"{}\",\"title\":\"older\",\"provider\":\"claude\",\
                 \"model\":null,\"effort\":null,\"resume\":\"session-1\",\"created\":100,\
                 \"updated\":100,\"parts\":[{{\"kind\":\"answer\",\"text\":\"hi\"}}],\
                 \"folders\":[\"/work/app\"]}}\n",
                kept.id
            ),
        )
        .unwrap();
        let read = store.load(&work, &kept.id).unwrap();
        assert_eq!(read.folder, None);
        assert_eq!(read.task, None);
        assert_eq!(read.resume.as_deref(), Some("session-1"));
        assert_eq!(read.parts.len(), 1);
        assert_eq!(store.list(&work)[0].task, None);

        // Set, both are kept, read back and said in the list.
        kept.folder = Some(PathBuf::from("/work/app/docs ж"));
        kept.task = Some("19c1f0a2b3c-0".to_string());
        store.save(2, &work, &kept).unwrap();
        assert_eq!(store.load(&work, &kept.id).unwrap(), kept);
        assert_eq!(store.list(&work)[0].task.as_deref(), Some("19c1f0a2b3c-0"));
        assert_eq!(kept.summary().task.as_deref(), Some("19c1f0a2b3c-0"));
        let written = serde_json::to_value(&kept).unwrap();
        assert_eq!(written["folder"], "/work/app/docs ж");
        assert_eq!(written["task"], "19c1f0a2b3c-0");
        // The folder the conversation works in is not what it is kept
        // for: a key of folders still reads it.
        assert!(store.load(&key("/work/app/docs ж"), &kept.id).is_err());

        // A folder that is no path is none, not a conversation lost.
        for (wrong, expected) in [
            ("3", None),
            ("null", None),
            ("\"\"", None),
            ("[\"/a\"]", None),
            ("\"/a\"", Some(PathBuf::from("/a"))),
        ] {
            let mut json = serde_json::to_value(&kept).unwrap();
            json["folder"] = serde_json::from_str(wrong).unwrap();
            work.write(json.as_object_mut().unwrap());
            fs::write(&file, json.to_string()).unwrap();
            assert_eq!(
                store.load(&work, &kept.id).unwrap().folder,
                expected,
                "{wrong}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_whose_name_is_no_text_does_not_lose_the_conversation() {
        use std::{ffi::OsStr, os::unix::ffi::OsStrExt};

        let store = Store::new(temp_folder("no-text"));
        let work = key("/work/app");
        let mut kept = chat("odd", 100);
        kept.folder = Some(PathBuf::from(OsStr::from_bytes(b"/work/\xff\xfe")));
        store.save(1, &work, &kept).unwrap();
        let read = store.load(&work, &kept.id).unwrap();
        assert_eq!(read.title, "odd");
        assert_eq!(read.folder, Some(PathBuf::from("/work/\u{fffd}\u{fffd}")));
    }

    #[test]
    fn conversations_are_kept_for_a_project_and_for_no_project() {
        let store = Store::new(temp_folder("kinds"));
        let project = Key::project(&ProjectId::from("18c5a2b3f00-1f-0"));
        let other = Key::project(&ProjectId::from("18c5a2b3f00-1f-1"));
        let none = Key::no_project();
        let folders = key("/work/app");
        let workspace = Key::of(Some(Path::new("/work/team.norma-workspace")), &[]).unwrap();
        let keys = [&project, &other, &none, &folders, &workspace];
        let kept: Vec<Chat> = keys
            .iter()
            .enumerate()
            .map(|(index, key)| {
                let kept = chat(&format!("chat {index}"), 100);
                store.save(1, key, &kept).unwrap();
                kept
            })
            .collect();
        // Each has its own, and sees none of another's.
        for (key, kept) in keys.iter().zip(&kept) {
            assert_eq!(store.load(key, &kept.id).unwrap(), *kept);
            let listed: Vec<String> = store.list(key).into_iter().map(|chat| chat.id).collect();
            assert_eq!(listed, std::slice::from_ref(&kept.id));
            for other in keys.iter().filter(|other| other != &key) {
                assert!(store.load(other, &kept.id).is_err());
            }
        }
        // A file of one kind put where another's are is not read there.
        for (from, kept) in keys.iter().zip(&kept) {
            for to in keys.iter().filter(|to| to != &from) {
                let moved = store.folder_of(to).join(format!("{}.json", kept.id));
                fs::copy(store.file_of(from, &kept.id).unwrap(), &moved).unwrap();
                assert!(store.load(to, &kept.id).is_err());
                assert_eq!(store.list(to).len(), 1);
                fs::remove_file(moved).unwrap();
            }
        }
        // The file says which project it is kept for.
        let text = fs::read_to_string(store.file_of(&project, &kept[0].id).unwrap()).unwrap();
        let written: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(written["project"], "18c5a2b3f00-1f-0");
        let text = fs::read_to_string(store.file_of(&none, &kept[2].id).unwrap()).unwrap();
        let written: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(written["no_project"], true);
    }

    #[test]
    fn conversations_are_copied_to_a_key_without_writing_over_any() {
        let store = Store::new(temp_folder("copy"));
        let old = key("/work/app");
        let project = Key::project(&ProjectId::from("18c5a2b3f00-1f-0"));
        // Nothing kept: nothing copied.
        assert_eq!(store.copy_to(&old, &project).unwrap(), 0);
        assert!(!store.folder_of(&project).exists());

        let mut first = chat("first", 100);
        first.folder = Some(PathBuf::from("/work/app"));
        first.task = Some("19c1f0a2b3c-0".to_string());
        let (second, third) = (chat("second", 200), chat("third", 300));
        for kept in [&first, &second, &third] {
            store.save(1, &old, kept).unwrap();
        }
        // The project has one of the same id already, and deleted another
        // in this run.
        let mut own = second.clone();
        own.title = "the project's own".to_string();
        store.save(1, &project, &own).unwrap();
        store.save(1, &project, &third).unwrap();
        store.delete(&project, &third.id).unwrap();
        // Beside them, what can't be read and what is nobody's.
        let folder = store.folder_of(&old);
        fs::write(folder.join("abc-1.json"), "not json").unwrap();
        fs::write(
            folder.join("abc-2.json"),
            "{\"id\":\"abc-2\",\"folders\":[\"/elsewhere\"]}",
        )
        .unwrap();
        fs::write(folder.join("notes.txt"), "not a conversation").unwrap();

        assert_eq!(store.copy_to(&old, &project).unwrap(), 1);
        assert_eq!(store.load(&project, &first.id).unwrap(), first);
        assert_eq!(store.load(&project, &second.id).unwrap(), own);
        assert!(store.load(&project, &third.id).is_err());
        assert_eq!(store.list(&project).len(), 2);
        // Written again for the project: the copy names it, and no
        // longer the folders.
        let text = fs::read_to_string(store.file_of(&project, &first.id).unwrap()).unwrap();
        let written: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(written["project"], "18c5a2b3f00-1f-0");
        assert_eq!(written.get("folders"), None);
        assert_eq!(written["folder"], "/work/app");
        // Copied, not moved.
        for kept in [&first, &second, &third] {
            assert_eq!(store.load(&old, &kept.id).unwrap(), *kept);
        }
        assert!(folder.join("abc-1.json").exists());

        // What is said in the project since is never written over, and a
        // second time copies nothing; a later run neither, but for the
        // one it does not know was deleted.
        let mut said = first.clone();
        said.parts.push(Part::Answer {
            text: "more".to_string(),
        });
        said.updated = 400;
        store.save(2, &project, &said).unwrap();
        assert_eq!(store.copy_to(&old, &project).unwrap(), 0);
        assert_eq!(store.load(&project, &first.id).unwrap(), said);
        assert_eq!(store.copy_to(&old, &old).unwrap(), 0);
        let later = Store::new(store.folder.clone());
        assert_eq!(later.copy_to(&old, &project).unwrap(), 1);
        assert_eq!(later.load(&project, &first.id).unwrap(), said);
        assert_eq!(later.load(&project, &second.id).unwrap(), own);
        assert_eq!(later.load(&project, &third.id).unwrap(), third);
        // A save after a copy is the newer, whatever its turn.
        let fresh = Key::no_project();
        assert_eq!(later.copy_to(&old, &fresh).unwrap(), 3);
        later.save(0, &fresh, &said).unwrap();
        assert_eq!(later.load(&fresh, &first.id).unwrap(), said);
        // More than a list shows are all copied.
        let many = key("/work/many");
        for index in 0..MOST_LISTED + 5 {
            store
                .save(1, &many, &chat(&format!("chat {index}"), 100))
                .unwrap();
        }
        let all = Key::project(&ProjectId::from("18c5a2b3f00-1f-2"));
        assert_eq!(store.copy_to(&many, &all).unwrap(), MOST_LISTED + 5);
    }
}
