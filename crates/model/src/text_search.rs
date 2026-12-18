//! Looking for text in every file of the open folders: Find in Files.
//! No index is kept; the files are read at each question. Blocking: call
//! it from a background thread.

use std::{
    fs,
    ops::Range,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

use crate::{
    file_list::{self, Listed},
    find::{Needle, Options},
};

/// No more places than this are found, in all the files together.
pub const MAX_MATCHES: usize = 10_000;
/// Files larger than this are passed over.
pub const MAX_FILE_LEN: u64 = 2 * 1024 * 1024;
/// How much of a line is kept to show around a place, in bytes: some
/// before it, the place, and what follows up to this.
const SHOWN_BEFORE: usize = 40;
const SHOWN_LEN: usize = 200;

/// A place where the text was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineMatch {
    /// Counting from 0, as the editor counts lines.
    pub line: usize,
    /// Where it is in the whole line, in bytes.
    pub range: Range<usize>,
    /// The part of the line shown, without its indent and cut short when
    /// long (with `…` where it was cut).
    pub text: String,
    /// Where the place is in `text`, in bytes, on character boundaries.
    pub shown: Range<usize>,
}

/// A file the text was found in, and where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileMatches {
    pub path: PathBuf,
    /// How it is shown: from its folder on, as Go to File shows it.
    pub label: String,
    /// Where the name of the file starts in `label`, in bytes.
    pub name_start: usize,
    pub matches: Vec<LineMatch>,
}

/// What a search found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Results {
    /// The files with places in them, in the order Go to File lists them.
    pub files: Vec<FileMatches>,
    /// How many places, in all the files.
    pub count: usize,
    /// The search stopped at [`MAX_MATCHES`].
    pub capped: bool,
}

/// Looks for `query` in every file of `roots` and the folders under them
/// (those Go to File lists). The files in `open`, the open ones with
/// unsaved changes, are searched as they are there, not as on disk. Files
/// that are not text (a zero byte or not UTF-8) or over [`MAX_FILE_LEN`]
/// are passed over. `None` if `cancelled` was set before it was done:
/// a newer question was asked.
pub fn search(
    roots: &[PathBuf],
    query: &str,
    options: Options,
    open: &[(PathBuf, String)],
    cancelled: &AtomicBool,
) -> Option<Results> {
    let mut results = Results::default();
    if query.is_empty() {
        return Some(results);
    }
    let files = file_list::list(roots);
    let needle = Needle::new(query, options);
    for file in files {
        if cancelled.load(Ordering::Relaxed) {
            return None;
        }
        let Some(text) = text_of(&file.path, open) else {
            continue;
        };
        let left = MAX_MATCHES - results.count;
        let matches = search_text(&text, &needle, left);
        if matches.is_empty() {
            continue;
        }
        results.count += matches.len();
        let Listed {
            path,
            label,
            name_start,
        } = file;
        results.files.push(FileMatches {
            path,
            label,
            name_start,
            matches,
        });
        if results.count == MAX_MATCHES {
            results.capped = true;
            break;
        }
    }
    Some(results)
}

/// Every place in `text`, the whole text of a file, where `needle` is, up
/// to `limit` of them. Lines are counted as the editor counts them: a
/// byte-order mark at the start is not part of the first line, and a line
/// ends at `\n`, a `\r` before it not included.
pub fn search_text(text: &str, needle: &Needle, limit: usize) -> Vec<LineMatch> {
    let mut matches = Vec::new();
    if limit == 0 {
        return matches;
    }
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    for (index, line) in text.split('\n').enumerate() {
        let line = line.strip_suffix('\r').unwrap_or(line);
        needle.each_in(line, |range| {
            matches.push(shown(index, line, range));
            matches.len() < limit
        });
        if matches.len() == limit {
            break;
        }
    }
    matches
}

/// The place `range` of `line`, with the part of the line to show.
fn shown(index: usize, line: &str, range: Range<usize>) -> LineMatch {
    let indent = line.len() - line.trim_start().len();
    // From the end of the indent, or from a little before the place when
    // that is far along.
    let mut start = indent.min(range.start);
    let mut cut_before = false;
    if range.start - start > SHOWN_BEFORE {
        start = floor_boundary(line, range.start - SHOWN_BEFORE);
        cut_before = true;
    }
    let mut end = range.end.max((start + SHOWN_LEN).min(line.len()));
    end = ceil_boundary(line, end);
    let cut_after = end < line.len();
    let mut text = String::with_capacity(end - start + 6);
    if cut_before {
        text.push('…');
    }
    let offset = text.len();
    text.push_str(&line[start..end]);
    if cut_after {
        text.push('…');
    }
    // Spaces where the tabs were: one character each, so the place stays
    // where it is.
    let text = text.replace('\t', " ");
    LineMatch {
        line: index,
        shown: offset + range.start - start..offset + range.end - start,
        range,
        text,
    }
}

fn floor_boundary(text: &str, mut at: usize) -> usize {
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

fn ceil_boundary(text: &str, mut at: usize) -> usize {
    while !text.is_char_boundary(at) {
        at += 1;
    }
    at
}

/// The text of the file at `path`: as it is open, or as it is on disk if
/// it is text and not too large.
fn text_of(path: &Path, open: &[(PathBuf, String)]) -> Option<String> {
    if let Some((_, text)) = open.iter().find(|(open, _)| open == path) {
        return Some(text.clone());
    }
    let size = fs::metadata(path).ok()?.len();
    if size > MAX_FILE_LEN {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    if bytes.contains(&0) {
        return None;
    }
    String::from_utf8(bytes).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANY: Options = Options {
        case_sensitive: false,
        whole_word: false,
    };

    fn temp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("norma-text-search-{name}-{}", std::process::id()));
        fs::remove_dir_all(&dir).ok();
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn places(text: &str, query: &str, options: Options) -> Vec<(usize, Range<usize>, String)> {
        search_text(text, &Needle::new(query, options), MAX_MATCHES)
            .into_iter()
            .map(|found| {
                // The place shown is the place found.
                let line = text
                    .trim_start_matches('\u{feff}')
                    .split('\n')
                    .nth(found.line)
                    .unwrap();
                assert!(found.text.is_char_boundary(found.shown.start));
                assert!(found.text.is_char_boundary(found.shown.end));
                assert_eq!(
                    found.text[found.shown.clone()].replace(' ', "\t"),
                    line[found.range.clone()].replace(' ', "\t")
                );
                (found.line, found.range, found.text)
            })
            .collect()
    }

    #[test]
    fn lines_are_counted_as_the_editor_counts_them() {
        let text = "\u{feff}one Two\r\nthree\rtwo\n\ttwo";
        assert_eq!(
            places(text, "two", ANY),
            [
                (0, 4..7, "one Two".to_string()),
                (1, 6..9, "three\rtwo".to_string()),
                (2, 1..4, "two".to_string()),
            ]
        );
        let exact = Options {
            case_sensitive: true,
            whole_word: true,
        };
        assert_eq!(places("Two two twos", "two", exact).len(), 1);
    }

    #[test]
    fn long_lines_are_cut_around_the_place() {
        let line = format!("{}é needle {}", "ü".repeat(100), "ä".repeat(300));
        let found = places(&line, "NEEDLE", ANY);
        let (_, range, text) = &found[0];
        assert_eq!(*range, 203..209);
        assert!(text.starts_with('…') && text.ends_with('…'));
        assert!(text.len() < 300);
        // Several places on one line are each shown.
        let found = places("a.a.a", "a", ANY);
        assert_eq!(found.len(), 3);
        // A short line is kept whole, without its indent.
        assert_eq!(places("    let x = 1;", "x", ANY)[0].2, "let x = 1;");
    }

    #[test]
    fn searches_the_folders_and_what_is_unsaved() {
        let root = temp("folders");
        fs::create_dir_all(root.join("src")).unwrap();
        fs::create_dir_all(root.join("node_modules")).unwrap();
        fs::write(root.join("a.txt"), "needle\nno\nneedle needle").unwrap();
        fs::write(root.join("src/b.rs"), "// on disk\n").unwrap();
        fs::write(root.join("c.bin"), b"needle\0").unwrap();
        fs::write(root.join("d.txt"), b"needle \xff").unwrap();
        fs::write(root.join("node_modules/e.js"), "needle").unwrap();
        let open = [(root.join("src/b.rs"), "// needle, unsaved\n".to_string())];
        let never = AtomicBool::new(false);
        let results = search(std::slice::from_ref(&root), "needle", ANY, &open, &never).unwrap();
        let labels: Vec<&str> = results.files.iter().map(|f| f.label.as_str()).collect();
        assert_eq!(labels, ["a.txt", "src/b.rs"]);
        assert_eq!(results.count, 4);
        assert!(!results.capped);
        let lines: Vec<usize> = results.files[0].matches.iter().map(|m| m.line).collect();
        assert_eq!(lines, [0, 2, 2]);
        assert_eq!(
            &results.files[1].label[results.files[1].name_start..],
            "b.rs"
        );

        // Nothing is looked for when nothing is asked.
        let none = search(std::slice::from_ref(&root), "", ANY, &[], &never).unwrap();
        assert_eq!(none, Results::default());
        // A question asked again since stops this one.
        let stop = AtomicBool::new(true);
        assert_eq!(
            search(std::slice::from_ref(&root), "needle", ANY, &[], &stop),
            None
        );
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn a_search_that_finds_too_much_stops() {
        let root = temp("capped");
        let line = "x ".repeat(MAX_MATCHES / 2 + 10);
        fs::write(root.join("a.txt"), &line).unwrap();
        fs::write(root.join("b.txt"), &line).unwrap();
        fs::write(root.join("c.txt"), &line).unwrap();
        let never = AtomicBool::new(false);
        let results = search(std::slice::from_ref(&root), "x", ANY, &[], &never).unwrap();
        assert_eq!(results.count, MAX_MATCHES);
        assert!(results.capped);
        assert_eq!(results.files.len(), 2);
        fs::remove_dir_all(root).ok();
    }
}
