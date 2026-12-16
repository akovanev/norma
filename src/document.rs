//! Loading a file for display. Knows nothing about the UI.

use std::{
    fs::File,
    io::{self, Read},
    ops::Range,
    path::Path,
};

/// Files larger than this are not loaded.
pub const MAX_FILE_SIZE: u64 = 20 * 1024 * 1024;

/// How many columns a tab character takes up when a line is drawn.
pub const TAB_WIDTH: usize = 4;

/// How much of the start of a file is inspected to tell text from binary.
const SNIFF_LEN: usize = 8 * 1024;

/// The result of loading a file.
#[derive(Debug, PartialEq, Eq)]
pub enum Loaded {
    Text(Document),
    /// Not text: an image, an executable, an archive, UTF-16 text…
    Binary,
    /// Over [`MAX_FILE_SIZE`]; holds the size in bytes.
    TooLarge(u64),
}

/// Reads `path` and decides how it can be shown. Blocking; call it from a
/// background thread.
pub fn load(path: &Path) -> io::Result<Loaded> {
    let mut file = File::open(path)?;
    let size = file.metadata()?.len();
    if size > MAX_FILE_SIZE {
        return Ok(Loaded::TooLarge(size));
    }

    // Look at the start first, so a large binary file is not read in full.
    let mut bytes = Vec::with_capacity(size as usize);
    file.by_ref()
        .take(SNIFF_LEN as u64)
        .read_to_end(&mut bytes)?;
    if bytes.contains(&0) {
        return Ok(Loaded::Binary);
    }
    file.read_to_end(&mut bytes)?;

    if bytes.contains(&0) {
        return Ok(Loaded::Binary);
    }

    // Text in an older encoding such as Windows-1252 is still mostly
    // readable as UTF-8; the bytes that are not valid show up as "�".
    let text = match String::from_utf8(bytes) {
        Ok(text) => text,
        Err(error) => String::from_utf8_lossy(error.as_bytes()).into_owned(),
    };
    Ok(Loaded::Text(Document::new(text)))
}

/// A place in a document: between two characters, or at either end of a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Position {
    /// 0-based line index.
    pub line: usize,
    /// Byte offset within the line, on a character boundary.
    pub offset: usize,
}

/// A run of selected text, from where the selection started (`anchor`) to
/// where it currently ends (`head`). The head may be before the anchor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Selection {
    pub anchor: Position,
    pub head: Position,
}

impl Selection {
    pub fn start(&self) -> Position {
        self.anchor.min(self.head)
    }

    pub fn end(&self) -> Position {
        self.anchor.max(self.head)
    }

    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }

    /// The selected part of a line that is `line_len` bytes long, as a byte
    /// range, and whether the selection carries on past the end of the line.
    pub fn in_line(&self, line: usize, line_len: usize) -> Option<(Range<usize>, bool)> {
        let (start, end) = (self.start(), self.end());
        if self.is_empty() || line < start.line || line > end.line {
            return None;
        }
        let from = if line == start.line { start.offset } else { 0 };
        let to = if line == end.line {
            end.offset
        } else {
            line_len
        };
        Some((from..to, line < end.line))
    }
}

/// The text of a file, split into lines.
#[derive(Debug, PartialEq, Eq)]
pub struct Document {
    text: String,
    /// Byte range of every line in `text`, without its line ending.
    lines: Vec<Range<usize>>,
    /// Index of the line that is widest when drawn.
    widest_line: usize,
}

impl Document {
    pub fn new(text: String) -> Self {
        // A byte-order mark is not part of the text.
        let start = if text.starts_with('\u{feff}') { 3 } else { 0 };

        let mut lines = Vec::new();
        let mut line_start = start;
        for (index, _) in text.match_indices('\n') {
            let end = if index > line_start && text.as_bytes()[index - 1] == b'\r' {
                index - 1
            } else {
                index
            };
            lines.push(line_start..end);
            line_start = index + 1;
        }
        // Text after the last newline. A file that ends with a newline has
        // no extra empty line, but an empty file still has one line.
        if line_start < text.len() || lines.is_empty() {
            lines.push(line_start..text.len());
        }

        // Width is counted in columns, not bytes: a line of tabs is short in
        // bytes but wide on screen.
        let columns = |line: &Range<usize>| -> usize {
            text[line.clone()]
                .chars()
                .map(|c| if c == '\t' { TAB_WIDTH } else { 1 })
                .sum()
        };
        let mut widest_line = 0;
        let mut widest_columns = 0;
        for (index, line) in lines.iter().enumerate() {
            // A line with fewer bytes than the widest has columns can't win.
            if line.len() * TAB_WIDTH > widest_columns {
                let columns = columns(line);
                if columns > widest_columns {
                    widest_line = index;
                    widest_columns = columns;
                }
            }
        }

        Self {
            text,
            lines,
            widest_line,
        }
    }

    pub fn line_count(&self) -> usize {
        self.lines.len()
    }

    /// The text of line `index` (0-based), without its line ending.
    pub fn line(&self, index: usize) -> &str {
        &self.text[self.lines[index].clone()]
    }

    /// The position after the last character.
    pub fn end(&self) -> Position {
        let line = self.lines.len() - 1;
        Position {
            line,
            offset: self.lines[line].len(),
        }
    }

    /// The text between two positions, exactly as it is in the file: tabs
    /// and line endings included.
    pub fn text_between(&self, start: Position, end: Position) -> &str {
        let index = |position: Position| self.lines[position.line].start + position.offset;
        &self.text[index(start)..index(end)]
    }

    /// Index of the line that is widest when drawn, counting a tab as
    /// [`TAB_WIDTH`] columns.
    pub fn widest_line(&self) -> usize {
        self.widest_line
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn lines(text: &str) -> Vec<String> {
        let document = Document::new(text.to_string());
        (0..document.line_count())
            .map(|index| document.line(index).to_string())
            .collect()
    }

    #[test]
    fn splits_lines_on_unix_and_windows_endings() {
        assert_eq!(lines("a\nbb\r\nccc"), ["a", "bb", "ccc"]);
    }

    #[test]
    fn trailing_newline_does_not_add_a_line() {
        assert_eq!(lines("a\nb\n"), ["a", "b"]);
        assert_eq!(lines("a\n\n"), ["a", ""]);
    }

    #[test]
    fn empty_file_has_one_empty_line() {
        assert_eq!(lines(""), [""]);
    }

    #[test]
    fn byte_order_mark_is_dropped() {
        assert_eq!(lines("\u{feff}a\nb"), ["a", "b"]);
    }

    fn position(line: usize, offset: usize) -> Position {
        Position { line, offset }
    }

    #[test]
    fn selected_text_keeps_tabs_and_line_endings() {
        let document = Document::new("\tone\r\ntwo\nthree".to_string());
        assert_eq!(
            document.text_between(position(0, 0), position(2, 2)),
            "\tone\r\ntwo\nth"
        );
        assert_eq!(document.text_between(position(1, 1), position(1, 3)), "wo");
        assert_eq!(document.end(), position(2, 5));
    }

    #[test]
    fn selection_is_ordered_whichever_way_it_was_dragged() {
        let backwards = Selection {
            anchor: position(2, 1),
            head: position(0, 3),
        };
        assert_eq!(backwards.start(), position(0, 3));
        assert_eq!(backwards.end(), position(2, 1));
    }

    #[test]
    fn selection_covers_part_of_each_line_it_touches() {
        let selection = Selection {
            anchor: position(1, 2),
            head: position(3, 4),
        };
        assert_eq!(selection.in_line(0, 10), None);
        assert_eq!(selection.in_line(1, 10), Some((2..10, true)));
        assert_eq!(selection.in_line(2, 0), Some((0..0, true)));
        assert_eq!(selection.in_line(3, 10), Some((0..4, false)));
        assert_eq!(selection.in_line(4, 10), None);

        let empty = Selection {
            anchor: position(1, 2),
            head: position(1, 2),
        };
        assert_eq!(empty.in_line(1, 10), None);
    }

    #[test]
    fn finds_the_widest_line() {
        let document = Document::new("ab\nabcdef\nabc\n".to_string());
        assert_eq!(document.widest_line(), 1);
    }

    #[test]
    fn tabs_count_as_several_columns_for_the_widest_line() {
        // Fewer bytes than the first line, but wider once tabs are expanded.
        let document = Document::new("abcdefgh\n\t\t\tx\n".to_string());
        assert_eq!(document.widest_line(), 1);
    }

    #[test]
    fn load_tells_text_from_binary() {
        let dir = std::env::temp_dir().join(format!("orion-document-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("text.txt"), "héllo\nworld\n").unwrap();
        fs::write(dir.join("image.png"), b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR").unwrap();
        fs::write(dir.join("latin1.txt"), b"caf\xe9\n").unwrap();
        // A null byte beyond the part that is sniffed.
        let mut late_null = vec![b'a'; SNIFF_LEN * 2];
        late_null.push(0);
        fs::write(dir.join("late-null.bin"), late_null).unwrap();

        let text = load(&dir.join("text.txt")).unwrap();
        let image = load(&dir.join("image.png")).unwrap();
        let latin1 = load(&dir.join("latin1.txt")).unwrap();
        let late_null = load(&dir.join("late-null.bin")).unwrap();
        let missing = load(&dir.join("missing.txt"));
        fs::remove_dir_all(&dir).unwrap();

        assert_eq!(
            text,
            Loaded::Text(Document::new("héllo\nworld\n".to_string()))
        );
        assert_eq!(image, Loaded::Binary);
        assert_eq!(
            latin1,
            Loaded::Text(Document::new("caf\u{fffd}\n".to_string()))
        );
        assert_eq!(late_null, Loaded::Binary);
        assert!(missing.is_err());
    }

    #[test]
    fn load_refuses_files_over_the_size_limit() {
        let path = std::env::temp_dir().join(format!("orion-large-test-{}", std::process::id()));
        let file = File::create(&path).unwrap();
        // A sparse file: the size is set without writing the data.
        file.set_len(MAX_FILE_SIZE + 1).unwrap();
        let loaded = load(&path).unwrap();
        fs::remove_file(&path).unwrap();
        assert_eq!(loaded, Loaded::TooLarge(MAX_FILE_SIZE + 1));
    }
}
