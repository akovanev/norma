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

/// How to search.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Options {
    /// Capitals and small letters are different letters.
    pub case_sensitive: bool,
    /// Only where the text is not part of a longer word.
    pub whole_word: bool,
}

/// Every place in `buffer` where `query` is, in order, up to
/// [`MAX_MATCHES`]. Matches lie within one line and do not overlap.
pub fn find_all(buffer: &Buffer, query: &str, options: Options) -> Vec<Match> {
    find_up_to(buffer, query, options, MAX_MATCHES)
}

/// Every place in `buffer` where `query` is, in order, up to `limit` of
/// them.
pub fn find_up_to(buffer: &Buffer, query: &str, options: Options, limit: usize) -> Vec<Match> {
    let mut matches = Vec::new();
    if query.is_empty() || limit == 0 {
        return matches;
    }
    let needle = Needle::new(query, options);
    for line in 0..buffer.line_count() {
        needle.each_in(buffer.line(line), |range| {
            matches.push(Match { line, range });
            matches.len() < limit
        });
        if matches.len() == limit {
            break;
        }
    }
    matches
}

/// What is searched for, made ready to look through many lines with.
#[derive(Debug, Clone)]
pub struct Needle<'a> {
    query: &'a str,
    /// `query` in small letters.
    folded: Vec<char>,
    options: Options,
}

impl<'a> Needle<'a> {
    pub fn new(query: &'a str, options: Options) -> Self {
        Self {
            query,
            folded: query.chars().flat_map(char::to_lowercase).collect(),
            options,
        }
    }

    /// Calls `found` with each place in `text` (one line) where the
    /// needle is, in order and not overlapping, until it returns `false`.
    pub fn each_in(&self, text: &str, mut found: impl FnMut(Range<usize>) -> bool) {
        let case_sensitive = self.options.case_sensitive;
        if self.query.is_empty() || text.len() < self.query.len() && case_sensitive {
            return;
        }
        let mut from = 0;
        while let Some(range) = find_in(text, from, self.query, &self.folded, case_sensitive) {
            if self.options.whole_word && !is_whole_word(text, &range) {
                // Look again from the next character on.
                let step = text[range.start..].chars().next().map_or(1, char::len_utf8);
                from = range.start + step;
                continue;
            }
            from = range.end;
            if !found(range) {
                return;
            }
        }
    }
}

/// Whether the part `range` of `text` has no letter, digit or underscore
/// right before or after it.
fn is_whole_word(text: &str, range: &Range<usize>) -> bool {
    let is_word = |character: char| character.is_alphanumeric() || character == '_';
    let before = text[..range.start].chars().next_back();
    let after = text[range.end..].chars().next();
    !before.is_some_and(is_word) && !after.is_some_and(is_word)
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

    const EXACT: Options = Options {
        case_sensitive: true,
        whole_word: false,
    };

    fn found(text: &str, query: &str, case_sensitive: bool) -> Vec<(usize, usize, usize)> {
        let options = Options {
            case_sensitive,
            whole_word: false,
        };
        find_all(&Buffer::new(text), query, options)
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
        let buffer = Buffer::new(&text);
        assert_eq!(find_all(&buffer, "a", EXACT).len(), MAX_MATCHES);
        // Unless more are asked for.
        let all = find_up_to(&buffer, "a", EXACT, usize::MAX);
        assert_eq!(all.len(), MAX_MATCHES + 50);
        assert_eq!(find_up_to(&buffer, "a", EXACT, 3).len(), 3);
    }

    #[test]
    fn whole_words_only_when_asked() {
        let whole = |text: &str, query: &str| -> Vec<(usize, usize)> {
            let options = Options {
                case_sensitive: false,
                whole_word: true,
            };
            find_all(&Buffer::new(text), query, options)
                .into_iter()
                .map(|found| (found.range.start, found.range.end))
                .collect()
        };
        // Not inside a longer word, nor next to a digit or an underscore.
        assert_eq!(
            whole("tab tabs Tab, a_tab tab2 (tab)", "tab"),
            [(0, 3), (9, 12), (26, 29)]
        );
        // A place that is part of a word does not hide one right after it.
        assert_eq!(whole("aa a", "a"), [(3, 4)]);
        assert_eq!(whole("ééé é", "é"), [(7, 9)]);
        // What is searched for need not be a word itself.
        assert_eq!(whole("a+b a+bc", "a+b"), [(0, 3)]);
    }

    #[test]
    fn next_and_previous_go_round() {
        let matches = find_all(&Buffer::new("x a\na x a"), "a", EXACT);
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
