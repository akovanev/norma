//! Files given to the assistant with a message: a file typed after `@`
//! (`@src/main.rs`), whether one is being typed where the caret is, which
//! of the open folders' files it could be, best first, and the message
//! with the one chosen put in; and files or lines attached to a message
//! (dragged from the tree, or taken from the editor), as the model is
//! told of them.
//!
//! A file is named, never read here: the model reads what it is told of
//! through its own tools, asking as it always does, so what may hold
//! secrets is asked about as before.

use std::{ops::Range, path::PathBuf};

use crate::{file_list::Listed, fuzzy};

/// At most this many files are suggested.
pub const MOST: usize = 50;

/// The name being typed after an `@` where `caret` is, with where the `@`
/// and the name are in `text`: the `@` starts the text or follows a space,
/// and nothing but the name is between it and the caret. The name runs on
/// past the caret to the next space.
pub fn typed(text: &str, caret: usize) -> Option<(&str, Range<usize>)> {
    if caret > text.len() || !text.is_char_boundary(caret) {
        return None;
    }
    let before = &text[..caret];
    let word_start = before.rfind(char::is_whitespace).map_or(0, |at| {
        at + before[at..].chars().next().map_or(1, char::len_utf8)
    });
    let word = &text[word_start..];
    if caret == word_start || !word.starts_with('@') {
        return None;
    }
    let end = word_start + word.find(char::is_whitespace).unwrap_or(word.len());
    Some((&text[word_start + 1..end], word_start..end))
}

/// The files `typed` could be, best first, at most [`MOST`]: by their
/// letters in order, the name of the file counting for more than its
/// folders. The first of all of them, in the order listed, for nothing
/// typed.
pub fn matching<'a>(files: &'a [Listed], typed: &str) -> Vec<&'a Listed> {
    let mut found: Vec<(i32, usize, &Listed)> = files
        .iter()
        .enumerate()
        .filter_map(|(at, file)| {
            let found = fuzzy::matches(typed, &file.label, file.name_start)?;
            Some((found.score, at, file))
        })
        .collect();
    found.sort_by(|(one, a, _), (other, b, _)| other.cmp(one).then(a.cmp(b)));
    found
        .into_iter()
        .take(MOST)
        .map(|(_, _, file)| file)
        .collect()
}

/// `text` with the name being typed (`at`, as [`typed`] says) made
/// `@label` and a space after it, and where the caret goes, after that
/// space.
pub fn complete(text: &str, at: Range<usize>, label: &str) -> (String, usize) {
    let rest = &text[at.end..];
    let space = if rest.starts_with(char::is_whitespace) {
        ""
    } else {
        " "
    };
    let completed = format!("{}@{label}{space}{rest}", &text[..at.start]);
    (completed, at.start + 1 + label.len() + 1)
}

/// A file, a folder or some lines of a file given with a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attachment {
    pub path: PathBuf,
    /// How it is shown and told: from the open folder on, with `/`.
    pub label: String,
    pub folder: bool,
    /// The lines, from 1, both counted in.
    pub lines: Option<(usize, usize)>,
    /// What is there, for lines: the name they were taken for (`draw`).
    pub name: Option<String>,
}

impl Attachment {
    /// As its chip says it: `main.rs`, `src/`, `main.rs:12-40`.
    pub fn short(&self) -> String {
        let name = self
            .label
            .rsplit('/')
            .find(|part| !part.is_empty())
            .unwrap_or(&self.label);
        match self.lines {
            _ if self.folder => format!("{name}/"),
            Some((first, last)) if first == last => format!("{name}:{first}"),
            Some((first, last)) => format!("{name}:{first}-{last}"),
            None => name.to_string(),
        }
    }

    /// One line of what the model is told.
    fn told(&self) -> String {
        let what = if self.folder { "folder" } else { "file" };
        let mut line = format!("- {what} `{}`", self.label);
        if let Some((first, last)) = self.lines {
            line.push_str(&format!(", lines {first}-{last}"));
        }
        if let Some(name) = &self.name {
            line.push_str(&format!(" (`{name}`)"));
        }
        line
    }
}

/// What a message with `attached` is sent as: what was typed, then a
/// list of what is attached, which the model is told to read itself.
/// After the text, so a command typed at its start (`/review`) stays
/// first. Nothing attached is the text as it is.
pub fn with_attached(text: &str, attached: &[Attachment]) -> String {
    if attached.is_empty() {
        return text.to_string();
    }
    let mut out = String::new();
    if !text.is_empty() {
        out.push_str(text);
        out.push_str("\n\n");
    }
    out.push_str("Attached (paths from the open folder; read them with your tools as needed):");
    for attachment in attached {
        out.push('\n');
        out.push_str(&attachment.told());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listed(label: &str) -> Listed {
        Listed {
            path: PathBuf::from("/r").join(label),
            label: label.to_string(),
            name_start: label.rfind('/').map_or(0, |at| at + 1),
        }
    }

    #[test]
    fn a_name_is_typed_after_an_at_that_starts_a_word() {
        assert_eq!(typed("@", 1), Some(("", 0..1)));
        assert_eq!(typed("@ma", 3), Some(("ma", 0..3)));
        assert_eq!(typed("see @src/ma now", 11), Some(("src/ma", 4..11)));
        // The name runs on past the caret.
        assert_eq!(typed("see @src/ma now", 6), Some(("src/ma", 4..11)));
        // Before the @, past the name, or an @ inside a word.
        assert_eq!(typed("see @src", 4), None);
        assert_eq!(typed("see @src now", 12), None);
        assert_eq!(typed("me@mail", 7), None);
        assert_eq!(typed("", 0), None);
        assert_eq!(typed("a\n@b", 4), Some(("b", 2..4)));
        // Letters of several bytes.
        assert_eq!(typed("é @né", 7), Some(("né", 3..7)));
        assert_eq!(typed("é\u{3000}@x", 7), Some(("x", 5..7)));
    }

    #[test]
    fn every_start_of_a_text_is_read() {
        let text = "Lis @src/é.rs, und\u{3000}@ä/b @";
        for end in 0..=text.len() {
            if let Some(start) = text.get(..end) {
                for caret in 0..=start.len() + 1 {
                    if let Some((name, at)) = typed(start, caret) {
                        assert_eq!(&start[at.start..at.start + 1], "@");
                        assert_eq!(&start[at.start + 1..at.end], name);
                        let (done, caret) = complete(start, at, "x/é");
                        assert!(done.is_char_boundary(caret));
                    }
                }
            }
        }
    }

    #[test]
    fn the_name_of_the_file_counts_for_more_than_its_folders() {
        let files = [
            listed("src/main.rs"),
            listed("main/other.rs"),
            listed("README.md"),
        ];
        let found = matching(&files, "main");
        assert_eq!(found[0].label, "src/main.rs");
        assert_eq!(found.len(), 2);
        assert_eq!(matching(&files, "").len(), 3);
        assert_eq!(matching(&files, "zzz").len(), 0);
    }

    #[test]
    fn the_one_chosen_is_put_in_with_a_space() {
        assert_eq!(
            complete("see @ma now", 4..7, "src/main.rs"),
            ("see @src/main.rs now".to_string(), 17)
        );
        assert_eq!(
            complete("@ma", 0..3, "src/main.rs"),
            ("@src/main.rs ".to_string(), 13)
        );
    }

    #[test]
    fn the_model_is_told_what_is_attached_after_the_message() {
        let file = Attachment {
            path: PathBuf::from("/r/src/a.rs"),
            label: "src/a.rs".to_string(),
            folder: false,
            lines: Some((12, 40)),
            name: Some("draw".to_string()),
        };
        let folder = Attachment {
            path: PathBuf::from("/r/src"),
            label: "src".to_string(),
            folder: true,
            lines: None,
            name: None,
        };
        assert_eq!(file.short(), "a.rs:12-40");
        assert_eq!(folder.short(), "src/");
        assert_eq!(with_attached("Why?", &[]), "Why?");
        assert_eq!(
            with_attached("/review Why?", &[file.clone(), folder]),
            "/review Why?\n\n\
             Attached (paths from the open folder; read them with your tools as needed):\n\
             - file `src/a.rs`, lines 12-40 (`draw`)\n\
             - folder `src`"
        );
        assert_eq!(
            with_attached("", &[file]),
            "Attached (paths from the open folder; read them with your tools as needed):\n\
             - file `src/a.rs`, lines 12-40 (`draw`)"
        );
    }
}
