//! Searching what was said to the assistant: in one conversation, or in
//! every one kept for a workspace. What was asked and answered is looked
//! through (not tools, not notes), a line at a time, capitals aside; each
//! place found keeps the part it is in and a short piece of its line to
//! show, with where the words are in it.
//!
//! Whatever the text, an answer, not a panic.

use std::ops::Range;

use crate::{
    chats::{Chat, Part, Store},
    find::{Needle, Options},
    session::Key,
};

/// At most this many places are kept of one conversation…
pub const MOST_IN_ONE: usize = 50;
/// …and of all of them together.
pub const MOST: usize = 500;
/// How much of a line is shown each side of what was found, in
/// characters.
const AROUND: usize = 40;

/// A place where the words were found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    /// The part of the conversation it is in, counted as it was kept.
    pub part: usize,
    /// Whether the user said it, or the model.
    pub mine: bool,
    /// A piece of its line, and where the words are in that piece.
    pub snippet: String,
    pub range: Range<usize>,
}

/// The places found in one conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// Its name among those kept ([`Chat::id`]).
    pub id: String,
    pub title: String,
    pub updated: u64,
    pub hits: Vec<Hit>,
    /// More were there than are kept.
    pub more: bool,
}

/// The places `query` is in `texts` (each a part's place, whether the
/// user said it, and its text), at most `most`, and whether there were
/// more.
pub fn hits_in<'a>(
    texts: impl IntoIterator<Item = (usize, bool, &'a str)>,
    query: &str,
    most: usize,
) -> (Vec<Hit>, bool) {
    let query = query.trim();
    let mut hits = Vec::new();
    if query.is_empty() || most == 0 {
        return (hits, false);
    }
    let needle = Needle::new(query, Options::default());
    let mut more = false;
    'parts: for (part, mine, text) in texts {
        for line in text.lines() {
            let mut stop = false;
            needle.each_in(line, |range| {
                if hits.len() == most {
                    more = true;
                    stop = true;
                    return false;
                }
                let (snippet, range) = snippet_of(line, range);
                hits.push(Hit {
                    part,
                    mine,
                    snippet,
                    range,
                });
                true
            });
            if stop {
                break 'parts;
            }
        }
    }
    (hits, more)
}

/// What is searched of a kept conversation: what was asked and answered,
/// by the part's place.
pub fn texts_of(chat: &Chat) -> impl Iterator<Item = (usize, bool, &str)> {
    chat.parts
        .iter()
        .enumerate()
        .filter_map(|(at, part)| match part {
            Part::Mine { text, .. } => Some((at, true, text.as_str())),
            Part::Answer { text } => Some((at, false, text.as_str())),
            _ => None,
        })
}

/// A piece of `line` around `range`, at most [`AROUND`] characters each
/// side, with `…` where it was cut, and where `range` is in it.
fn snippet_of(line: &str, range: Range<usize>) -> (String, Range<usize>) {
    let start = line[..range.start]
        .char_indices()
        .rev()
        .nth(AROUND - 1)
        .map_or(0, |(at, _)| at);
    let end = line[range.end..]
        .char_indices()
        .nth(AROUND)
        .map_or(line.len(), |(at, _)| range.end + at);
    let before = if start > 0 { "…" } else { "" };
    let after = if end < line.len() { "…" } else { "" };
    let lead = line[start..range.start].trim_start();
    let snippet = format!(
        "{before}{lead}{}{}{after}",
        &line[range.clone()],
        line[range.end..end].trim_end()
    );
    let from = before.len() + lead.len();
    (snippet, from..from + range.len())
}

/// Every conversation kept for `key` that `query` is in, the newest
/// first, but those named in `skip` (open, and searched as they are
/// now). Blocking.
pub fn search(store: &Store, key: &Key, query: &str, skip: &[String]) -> Vec<Found> {
    let mut found = Vec::new();
    let mut left = MOST;
    for summary in store.list(key) {
        if left == 0 {
            break;
        }
        if skip.contains(&summary.id) {
            continue;
        }
        let Ok(chat) = store.load(key, &summary.id) else {
            continue;
        };
        let (hits, more) = hits_in(texts_of(&chat), query, MOST_IN_ONE.min(left));
        if hits.is_empty() {
            continue;
        }
        left -= hits.len();
        found.push(Found {
            id: chat.id,
            title: chat.title,
            updated: chat.updated,
            hits,
            more,
        });
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_place_is_found_with_a_piece_of_its_line() {
        let texts = [
            (0, true, "Where is the Parser?"),
            (
                1,
                false,
                "The parser is in src/parse.rs.\nAnother parser line.",
            ),
            (2, false, "Nothing here."),
        ];
        let (hits, more) = hits_in(texts, "parser", 10);
        assert!(!more);
        assert_eq!(
            hits.iter().map(|hit| hit.part).collect::<Vec<_>>(),
            [0, 1, 1]
        );
        assert!(hits[0].mine && !hits[1].mine);
        assert_eq!(hits[0].snippet, "Where is the Parser?");
        assert_eq!(&hits[0].snippet[hits[0].range.clone()], "Parser");
        let (hits, more) = hits_in(texts, "parser", 2);
        assert_eq!(hits.len(), 2);
        assert!(more);
        assert!(hits_in(texts, "  ", 10).0.is_empty());
    }

    #[test]
    fn a_long_line_is_cut_around_what_was_found() {
        let line = format!("{}needle{}", "a".repeat(100), "b".repeat(100));
        let (hits, _) = hits_in([(0, false, line.as_str())], "needle", 10);
        let hit = &hits[0];
        assert!(hit.snippet.starts_with('…') && hit.snippet.ends_with('…'));
        assert_eq!(&hit.snippet[hit.range.clone()], "needle");
        assert!(hit.snippet.chars().count() <= 2 * AROUND + 6 + 2);
    }

    #[test]
    fn every_start_of_a_text_is_searched() {
        let text = "Ünïcödé — ✓ ok\n  spaced   ä needle ä\u{3000}end";
        for end in 0..=text.len() {
            let Some(start) = text.get(..end) else {
                continue;
            };
            for query in ["ä", "needle", "ü", "✓", " "] {
                for hit in hits_in([(0, false, start)], query, 50).0 {
                    assert!(hit.snippet.is_char_boundary(hit.range.start));
                    assert!(hit.snippet.is_char_boundary(hit.range.end));
                    assert!(hit.range.end <= hit.snippet.len());
                }
            }
        }
    }
}
