//! Finding text in a buffer.

use std::ops::Range;

use crate::buffer::{Buffer, Position, Selection};

/// No more matches than this are found; a search for one letter in a large
/// file would otherwise hold millions.
pub const MAX_MATCHES: usize = 10_000;

/// A place where the text searched for is: a range of the bytes of a line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Match {
    pub line: usize,
    pub range: Range<usize>,
}

impl Match {
    pub fn start(&self) -> Position {
        Position::new(self.line, self.range.start)
    }

    pub fn end(&self) -> Position {
        Position::new(self.line, self.range.end)
    }

    /// The match as selected text, with the caret after it.
    pub fn selection(&self) -> Selection {
        Selection {
            anchor: self.start(),
            head: self.end(),
        }
    }
}

/// Every place in `buffer` where `query` is, in order, up to
/// [`MAX_MATCHES`]. Matches lie within one line and do not overlap.
/// Unless `case_sensitive`, capitals and small letters are the same.
pub fn find_all(buffer: &Buffer, query: &str, case_sensitive: bool) -> Vec<Match> {
    let mut matches = Vec::new();
    if query.is_empty() {
        return matches;
    }
    let folded: Vec<char> = query.chars().flat_map(char::to_lowercase).collect();
    for line in 0..buffer.line_count() {
        let text = buffer.line(line);
        if text.len() < query.len() && case_sensitive {
            continue;
        }
        let mut from = 0;
        while let Some(range) = find_in(text, from, query, &folded, case_sensitive) {
            from = range.end;
            matches.push(Match { line, range });
            if matches.len() == MAX_MATCHES {
                return matches;
            }
        }
    }
    matches
}

/// The first place at or after byte `from` of `text` where `query` is.
/// `folded` is `query` in small letters.
fn find_in(
    text: &str,
    from: usize,
    query: &str,
    folded: &[char],
    case_sensitive: bool,
) -> Option<Range<usize>> {
    if case_sensitive {
        let start = from + text[from..].find(query)?;
        return Some(start..start + query.len());
    }
    if query.is_ascii() {
        // Bytes are enough: an ASCII letter is never part of another
        // character.
        let needle = query.as_bytes();
        let bytes = text.as_bytes();
        let last = bytes.len().checked_sub(needle.len())?;
        return (from..=last)
            .find(|start| bytes[*start..*start + needle.len()].eq_ignore_ascii_case(needle))
            .map(|start| start..start + needle.len());
    }
    text[from..].char_indices().find_map(|(offset, _)| {
        let start = from + offset;
        let length = folded_prefix(&text[start..], folded)?;
        Some(start..start + length)
    })
}

/// How many bytes at the start of `text` are `folded` when put in small
/// letters, if it starts with that.
fn folded_prefix(text: &str, folded: &[char]) -> Option<usize> {
    let mut wanted = folded.iter();
    for (offset, character) in text.char_indices() {
        if wanted.len() == 0 {
            return Some(offset);
        }
        for small in character.to_lowercase() {
            if wanted.next() != Some(&small) {
                return None;
            }
        }
    }
    (wanted.len() == 0).then_some(text.len())
}

/// Index of the first of `matches` that starts at or after `position`,
/// going round to the first one after the last. `None` without matches.
pub fn next_from(matches: &[Match], position: Position) -> Option<usize> {
    if matches.is_empty() {
        return None;
    }
    let index = matches.partition_point(|found| found.start() < position);
    Some(if index == matches.len() { 0 } else { index })
}

/// Index of the last of `matches` that starts before `position`, going
/// round to the last one before the first. `None` without matches.
pub fn previous_from(matches: &[Match], position: Position) -> Option<usize> {
    if matches.is_empty() {
        return None;
    }
    let index = matches.partition_point(|found| found.start() < position);
    Some(if index == 0 {
        matches.len() - 1
    } else {
        index - 1
    })
}

/// The part of `matches`, which are in order, that is on `line`.
pub fn on_line(matches: &[Match], line: usize) -> &[Match] {
    let start = matches.partition_point(|found| found.line < line);
    let end = matches.partition_point(|found| found.line <= line);
    &matches[start..end]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str, query: &str, case_sensitive: bool) -> Vec<(usize, usize, usize)> {
        find_all(&Buffer::new(text), query, case_sensitive)
            .into_iter()
            .map(|found| (found.line, found.range.start, found.range.end))
            .collect()
    }

    #[test]
    fn finds_every_place_in_order() {
        let text = "one two\ntwo one two\n\nthree";
        assert_eq!(found(text, "two", true), [(0, 4, 7), (1, 0, 3), (1, 8, 11)]);
        assert_eq!(found(text, "four", true), []);
        assert_eq!(found(text, "", true), []);
    }

    #[test]
    fn matches_do_not_overlap() {
        assert_eq!(found("aaaaa", "aa", true), [(0, 0, 2), (0, 2, 4)]);
        assert_eq!(found("aAaaA", "aa", false), [(0, 0, 2), (0, 2, 4)]);
    }

    #[test]
    fn capitals_matter_only_when_asked() {
        let text = "Tab tab TAB";
        assert_eq!(found(text, "tab", true), [(0, 4, 7)]);
        assert_eq!(
            found(text, "tAb", false),
            [(0, 0, 3), (0, 4, 7), (0, 8, 11)]
        );
    }

    #[test]
    fn letters_outside_ascii_are_found_whole() {
        // "é" and "É" are two bytes each.
        let text = "café CAFÉ naïve";
        assert_eq!(found(text, "É", true), [(0, 9, 11)]);
        assert_eq!(found(text, "é", false), [(0, 3, 5), (0, 9, 11)]);
        assert_eq!(found(text, "FÉ n", false), [(0, 8, 13)]);
        // An ASCII search steps over them.
        assert_eq!(found(text, "E", false), [(0, 17, 18)]);
        assert_eq!(found(text, "ï", false), [(0, 14, 16)]);
        assert_eq!(found("é", "éé", false), []);
    }

    #[test]
    fn a_search_that_finds_too_much_stops() {
        let text = "a".repeat(MAX_MATCHES + 50);
        assert_eq!(find_all(&Buffer::new(&text), "a", true).len(), MAX_MATCHES);
    }

    #[test]
    fn next_and_previous_go_round() {
        let matches = find_all(&Buffer::new("x a\na x a"), "a", true);
        assert_eq!(matches.len(), 3);
        let at = Position::new;
        assert_eq!(next_from(&matches, at(0, 0)), Some(0));
        assert_eq!(next_from(&matches, at(0, 2)), Some(0));
        assert_eq!(next_from(&matches, at(0, 3)), Some(1));
        assert_eq!(next_from(&matches, at(1, 5)), Some(0));
        assert_eq!(previous_from(&matches, at(1, 4)), Some(1));
        assert_eq!(previous_from(&matches, at(0, 2)), Some(2));
        assert_eq!(next_from(&[], at(0, 0)), None);
        assert_eq!(previous_from(&[], at(0, 0)), None);
        assert_eq!(on_line(&matches, 1).len(), 2);
        assert_eq!(on_line(&matches, 2).len(), 0);
    }
}
