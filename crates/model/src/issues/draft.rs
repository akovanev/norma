//! A task drafted by a model from what was said in a conversation (or a
//! part of it): what the model is asked ([`prompt`]) and its answer read
//! as a [`Draft`] ([`read`]), loosely, as a plan is read
//! (`orchestration::plan`): in a fenced block or not, with words around
//! it, with names for the fields of the model's own choosing. Whatever the
//! text, an answer, not a panic: `every_start_of_a_draft_is_read`.
//!
//! The model is asked for one JSON object:
//!
//! ```json
//! {
//!   "title": "Save files atomically",
//!   "summary": "Two saves of one file can cross and lose a change.",
//!   "description": "Write to a temporary file and rename it …",
//!   "subtasks": ["Write through a temporary file", "Test two saves at once"]
//! }
//! ```

use serde_json::{Map, Value};

use super::Issue;
use crate::orchestration::plan::{cut, fences, text_of};

/// The longest a title is kept, in characters; what is longer is cut,
/// with an ellipsis.
pub const LONGEST_TITLE: usize = 80;
/// The longest a subtask's title is kept, in characters.
pub const LONGEST_SUBTASK: usize = 120;
/// The most subtasks a draft keeps; the rest are left out.
pub const MOST_SUBTASKS: usize = 8;
/// How many places in an answer a draft is looked for at, at most, where
/// it is not in a fenced block: each `{`, from the start.
const MOST_TRIES: usize = 64;

/// What every prompt asks for, in words a stand-in can tell it by.
pub const MARKER: &str = "Reply with one JSON object";

/// A task as a model drafted it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Draft {
    /// One line.
    pub title: String,
    /// A sentence or three, Markdown.
    pub summary: String,
    /// The details, Markdown.
    pub description: String,
    /// One line each, at most [`MOST_SUBTASKS`].
    pub subtasks: Vec<String>,
}

impl Draft {
    /// A new task of the draft, numbered `number`: its title, summary and
    /// description. Its subtasks are for the caller to make, each with a
    /// number of its own.
    pub fn into_issue(&self, number: u32) -> Issue {
        let mut issue = Issue::new(number, &self.title);
        issue.summary = self.summary.clone();
        issue.description = self.description.clone();
        issue
    }

    /// The draft as an entry of a discussion, in Markdown: its title, its
    /// summary, its description, and its subtasks as a list.
    pub fn as_entry_text(&self) -> String {
        let mut parts = vec![format!("**{}**", self.title)];
        for text in [&self.summary, &self.description] {
            if !text.trim().is_empty() {
                parts.push(text.trim().to_string());
            }
        }
        if !self.subtasks.is_empty() {
            let list: Vec<String> = self.subtasks.iter().map(|sub| format!("- {sub}")).collect();
            parts.push(format!("Subtasks:\n{}", list.join("\n")));
        }
        parts.join("\n\n")
    }
}

/// The shape the model is shown, which [`read`] reads.
const EXAMPLE: &str = r#"{
  "title": "Save files atomically",
  "summary": "Two saves of one file can cross and lose a change. Make each save whole or nothing.",
  "description": "Write to a temporary file beside the file and rename it over the file.\n\n- Keep the file's permissions.\n- Open question: what to do on a disk that is full.",
  "subtasks": ["Write through a temporary file", "Test two saves at once"]
}"#;

/// What a model is asked, to draft a task from `source`: the text
/// selected in a conversation, or the conversation as its turns
/// (`**User:**` / `**Assistant:**`). With `existing`, what `source` adds
/// to that task instead, its title naming the addition.
pub fn prompt(source: &str, existing: Option<&Issue>) -> String {
    let ask = match existing {
        None => "Turn it into ONE task for the user's task list.".to_string(),
        Some(issue) => {
            let summary = if issue.summary.trim().is_empty() {
                String::new()
            } else {
                format!("\nIts summary: {}", issue.summary.trim())
            };
            format!(
                "The user is adding it to a task they already have, #{} “{}”.{summary}\n\
                 Write only what the text adds to that task: what is new in it. The \
                 title names that addition, not the task.",
                issue.number, issue.title
            )
        }
    };
    format!(
        "This is from a conversation between a user and an assistant in a code editor, \
         or a part of it that the user chose.\n\n\
         <conversation>\n{}\n</conversation>\n\n\
         {ask}\n\n\
         Keep only what is relevant to the work to be done: the goal, the constraints and \
         the decisions reached, and the questions still open. Leave out greetings, dead \
         ends and how the conversation went. Do not look anything up and do not run \
         anything: write from the text above alone.\n\n\
         {MARKER} and nothing else, in this shape:\n\n{EXAMPLE}\n\n\
         - title: one line, at most {LONGEST_TITLE} characters, saying what is to be done;\n\
         - summary: one to three sentences;\n\
         - description: Markdown, the details;\n\
         - subtasks: the steps, one line each, at most {MOST_SUBTASKS}; an empty list when \
         the work is one step.",
        source.trim()
    )
}

/// The keys a title is looked for under, in order.
const TITLE_KEYS: [&str; 4] = ["title", "name", "heading", "task"];
const SUMMARY_KEYS: [&str; 4] = ["summary", "overview", "tldr", "short"];
const DESCRIPTION_KEYS: [&str; 6] = [
    "description",
    "details",
    "body",
    "detail",
    "text",
    "content",
];
const SUBTASK_KEYS: [&str; 7] = [
    "subtasks",
    "tasks",
    "steps",
    "checklist",
    "todo",
    "todos",
    "items",
];
/// Where a model may have put the draft inside its answer's object.
const WRAPPER_KEYS: [&str; 3] = ["task", "draft", "issue"];

/// The draft in a model's `answer`, or why there is none. Looked for in
/// the last fenced block that holds one, then in the answer as it is, then
/// at each `{` from the start (there, only an object with a summary or a
/// description beside its title, or a subtask of a cut answer would be
/// taken for the draft).
pub fn read(answer: &str) -> Result<Draft, String> {
    let fields = find(answer).ok_or_else(|| "The answer holds no task as JSON.".to_string())?;
    from_fields(&fields)
}

/// The object in `answer` that looks like a draft.
fn find(answer: &str) -> Option<Map<String, Value>> {
    let parsed = |text: &str| serde_json::from_str::<Value>(text.trim()).ok();
    if let Some(fields) = fences(answer)
        .into_iter()
        .rev()
        .filter_map(parsed)
        .find_map(|value| draft_in(value, false))
    {
        return Some(fields);
    }
    if let Some(fields) = parsed(answer).and_then(|value| draft_in(value, false)) {
        return Some(fields);
    }
    answer
        .char_indices()
        .filter(|(_, letter)| *letter == '{')
        .take(MOST_TRIES)
        .find_map(|(at, _)| {
            // The first value from there, whatever follows it.
            let value = serde_json::Deserializer::from_str(&answer[at..])
                .into_iter::<Value>()
                .next()?
                .ok()?;
            draft_in(value, true)
        })
}

/// The fields of the draft `value` is, or holds under one of
/// [`WRAPPER_KEYS`]: an object with a title. With `strict`, also a summary
/// or a description.
fn draft_in(value: Value, strict: bool) -> Option<Map<String, Value>> {
    let Value::Object(fields) = value else {
        return None;
    };
    let looks = |fields: &Map<String, Value>| {
        title_of(fields).is_some()
            && (!strict
                || text_of(fields, &SUMMARY_KEYS).is_some()
                || text_of(fields, &DESCRIPTION_KEYS).is_some())
    };
    // `{"task": {...}}`: the draft is inside.
    for key in WRAPPER_KEYS {
        if let Some(Value::Object(inner)) = fields.get(key)
            && looks(inner)
        {
            return Some(inner.clone());
        }
    }
    looks(&fields).then_some(fields)
}

/// The title in `fields`: its first line, if it says anything.
fn title_of(fields: &Map<String, Value>) -> Option<String> {
    let title = text_of(fields, &TITLE_KEYS)?;
    let line = title.lines().map(str::trim).find(|line| !line.is_empty())?;
    Some(cut(line, LONGEST_TITLE))
}

/// The subtasks in `fields`, one line each, at most [`MOST_SUBTASKS`]:
/// texts, or objects with a title; or one text of lines.
fn subtasks_of(fields: &Map<String, Value>) -> Vec<String> {
    let Some(value) = SUBTASK_KEYS.iter().find_map(|key| fields.get(*key)) else {
        return Vec::new();
    };
    let one = |value: &Value| -> Option<String> {
        let text = match value {
            Value::String(text) => text.clone(),
            Value::Number(number) => number.to_string(),
            Value::Object(inner) => text_of(inner, &TITLE_KEYS)
                .or_else(|| text_of(inner, &["text", "description", "step"]))?,
            _ => return None,
        };
        line_of(&text)
    };
    let found: Vec<String> = match value {
        Value::Array(items) => items.iter().filter_map(one).collect(),
        Value::String(text) => text.lines().filter_map(line_of).collect(),
        _ => Vec::new(),
    };
    found.into_iter().take(MOST_SUBTASKS).collect()
}

/// The first line of `text` that says something, without the mark of a
/// list in front of it, cut to [`LONGEST_SUBTASK`].
fn line_of(text: &str) -> Option<String> {
    let line = text.lines().map(str::trim).find(|line| !line.is_empty())?;
    let line = ["- [ ] ", "- [x] ", "- ", "* ", "• "]
        .iter()
        .find_map(|mark| line.strip_prefix(mark))
        .unwrap_or(line)
        .trim();
    (!line.is_empty()).then(|| cut(line, LONGEST_SUBTASK))
}

fn from_fields(fields: &Map<String, Value>) -> Result<Draft, String> {
    let title =
        title_of(fields).ok_or_else(|| "The task the answer holds has no title.".to_string())?;
    Ok(Draft {
        title,
        summary: text_of(fields, &SUMMARY_KEYS).unwrap_or_default(),
        description: text_of(fields, &DESCRIPTION_KEYS).unwrap_or_default(),
        subtasks: subtasks_of(fields),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_example_of_the_prompt_is_read() {
        let draft = read(EXAMPLE).unwrap();
        assert_eq!(draft.title, "Save files atomically");
        assert_eq!(draft.subtasks.len(), 2);
        assert!(draft.description.contains("Open question"));
        // And the whole prompt, as a model might echo it.
        let asked = prompt("Make saving safe.", None);
        assert_eq!(read(&asked).unwrap().title, "Save files atomically");
    }

    #[test]
    fn the_prompt_says_what_it_is_from_and_what_to_answer() {
        let asked = prompt("  The race is in `save`.\n", None);
        assert!(asked.contains("<conversation>\nThe race is in `save`.\n</conversation>"));
        assert!(asked.contains(MARKER), "{asked}");
        assert!(asked.contains("Leave out greetings, dead ends"));
        assert!(!asked.contains("already have"));

        let mut issue = Issue::new(12, "Save safely");
        issue.summary = "Saves can cross.".to_string();
        let asked = prompt("Also on Windows.", Some(&issue));
        assert!(asked.contains("#12 “Save safely”"), "{asked}");
        assert!(asked.contains("Its summary: Saves can cross."));
        assert!(asked.contains("names that addition"));
        assert!(asked.contains(MARKER));
    }

    #[test]
    fn the_prompt_has_no_word_the_stand_ins_react_to() {
        // The UI test's stand-ins for Claude Code answer a message with
        // a tool, or slowly, when it says so.
        let issue = Issue::new(1, "Plain");
        for asked in [prompt("Plain.", None), prompt("Plain.", Some(&issue))] {
            let lower = asked.to_lowercase();
            assert!(!lower.contains("tool"), "{asked}");
            assert!(!lower.contains("slow"), "{asked}");
            // The marker goes as it is in a line of JSON.
            assert!(!MARKER.contains(['"', '\\', '\n']));
        }
    }

    #[test]
    fn a_draft_is_read_loosely() {
        // In a fenced block, with words around it; the last block that
        // holds one.
        let answer = "Here it is:\n```json\n{\"title\": \"First\"}\n```\nBetter:\n```json\n{\"name\": \"Fix the race\", \"details\": \"In `save`.\", \"overview\": \"Two writes cross.\", \"steps\": [\"Lock\", {\"title\": \"Test it\"}, \"\", 3]}\n```\nDone.";
        let draft = read(answer).unwrap();
        assert_eq!(
            draft,
            Draft {
                title: "Fix the race".to_string(),
                summary: "Two writes cross.".to_string(),
                description: "In `save`.".to_string(),
                subtasks: vec!["Lock".to_string(), "Test it".to_string(), "3".to_string()],
            }
        );
        // Wrapped, and with no fence.
        let answer = "{\"task\": {\"title\": \"  Wrapped\\nsecond line \", \"summary\": \"s\", \"checklist\": \"- one\\n- [ ] two\\n\\n\"}}";
        let draft = read(answer).unwrap();
        assert_eq!(draft.title, "Wrapped");
        assert_eq!(draft.subtasks, ["one", "two"]);
        // After words, not in a fence: only one with more than a title.
        let answer =
            "Sure. {\"title\": \"Only a step\"} and then {\"title\": \"T\", \"body\": \"B\"}";
        assert_eq!(read(answer).unwrap().title, "T");
    }

    #[test]
    fn a_long_title_and_many_subtasks_are_cut() {
        let long = "é".repeat(200);
        let subtasks: Vec<String> = (0..20).map(|n| format!("\"step {n}\"")).collect();
        let answer = format!(
            "{{\"title\": \"{long}\", \"subtasks\": [{}]}}",
            subtasks.join(",")
        );
        let draft = read(&answer).unwrap();
        assert_eq!(draft.title.chars().count(), LONGEST_TITLE);
        assert!(draft.title.ends_with('…'));
        assert_eq!(draft.subtasks.len(), MOST_SUBTASKS);
        assert_eq!(draft.subtasks[7], "step 7");
    }

    #[test]
    fn what_is_no_draft_is_refused_with_why() {
        assert_eq!(
            read("I can't."),
            Err("The answer holds no task as JSON.".to_string())
        );
        assert_eq!(
            read("[1, 2]"),
            Err("The answer holds no task as JSON.".to_string())
        );
        assert!(read("{\"summary\": \"no title\"}").is_err());
        assert!(read("{\"title\": \"   \"}").is_err());
    }

    #[test]
    fn a_draft_becomes_a_task_and_an_entry() {
        let draft = Draft {
            title: "Fix it".to_string(),
            summary: "Short.".to_string(),
            description: "Long\n\ntext.".to_string(),
            subtasks: vec!["One".to_string(), "Two".to_string()],
        };
        let issue = draft.into_issue(7);
        assert_eq!(
            (issue.number, issue.title.as_str(), issue.summary.as_str()),
            (7, "Fix it", "Short.")
        );
        assert_eq!(issue.description, "Long\n\ntext.");
        assert_eq!(
            draft.as_entry_text(),
            "**Fix it**\n\nShort.\n\nLong\n\ntext.\n\nSubtasks:\n- One\n- Two"
        );
        let bare = Draft {
            title: "Only".to_string(),
            ..Draft::default()
        };
        assert_eq!(bare.as_entry_text(), "**Only**");
    }

    #[test]
    fn every_start_of_a_draft_is_read() {
        let answer = "Voilà ✓ — the task:\n```json\n{\"title\": \"Réparer l’écriture 🗂\", \"summary\": \"Deux écritures se croisent.\", \"description\": \"- été\\n- ça\", \"subtasks\": [\"Écrire 🧪\", {\"title\": \"Tester\"}]}\n```\nFin {\"title\": \"x\", \"body\": \"y\"";
        let mut at = 0;
        while at <= answer.len() {
            if answer.is_char_boundary(at) {
                let _ = read(&answer[..at]);
            }
            at += 1;
        }
        assert_eq!(read(answer).unwrap().title, "Réparer l’écriture 🗂");
    }
}
