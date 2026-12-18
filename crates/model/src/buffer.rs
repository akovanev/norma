//! The text of a file being edited: its lines, edits with undo and redo, and
//! moving around in it. Knows nothing about the UI.
//!
//! Every line keeps the line ending it was read with, so a file that is
//! opened and saved without changes comes out byte for byte the same, even
//! if it mixes Unix and Windows line endings.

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

/// What Tab types in a file that does not indent with tabs, and so the
/// most leading spaces Shift+Tab takes from a line.
const INDENT_SPACES: &str = "    ";

/// Lines are drawn cut off after this many characters, because laying out a
/// line of megabytes would freeze the window. A file with such a line can be
/// read but not edited: what is typed past the cut could not be seen.
pub const MAX_LINE_CHARS: usize = 10_000;

/// How much of the start of a file is inspected to tell text from binary.
const SNIFF_LEN: usize = 8 * 1024;

const BOM: &str = "\u{feff}";

/// The result of loading a file.
#[derive(Debug)]
pub enum Loaded {
    Text(Buffer),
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
    // The file may have grown since its size was asked for (a log being
    // written, say); no more than the limit is ever read.
    file.take(MAX_FILE_SIZE + 1 - bytes.len() as u64)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_FILE_SIZE {
        return Ok(Loaded::TooLarge(bytes.len() as u64));
    }
    if bytes.contains(&0) {
        return Ok(Loaded::Binary);
    }

    Ok(Loaded::Text(match String::from_utf8(bytes) {
        Ok(text) => Buffer::new(&text),
        // Text in an older encoding such as Windows-1252 is still mostly
        // readable as UTF-8, with "�" for the bytes that are not valid. It
        // can't be saved back without destroying those bytes.
        Err(error) => {
            let mut buffer = Buffer::new(&String::from_utf8_lossy(error.as_bytes()));
            buffer.read_only = Some(ReadOnly::NotUtf8);
            buffer
        }
    }))
}

/// Why a file can be looked at but not changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadOnly {
    /// The file is not valid UTF-8, so saving it would lose data.
    NotUtf8,
    /// A line is longer than [`MAX_LINE_CHARS`] and is not shown in full.
    LongLine,
}

/// How a line ends in the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ending {
    /// The last line, when the file does not end with a line break.
    None,
    Lf,
    CrLf,
}

impl Ending {
    fn as_str(self) -> &'static str {
        match self {
            Ending::None => "",
            Ending::Lf => "\n",
            Ending::CrLf => "\r\n",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Line {
    text: String,
    ending: Ending,
    /// Width of `text` in columns, counting a tab as [`TAB_WIDTH`].
    columns: u32,
}

impl Line {
    fn new(text: String, ending: Ending) -> Self {
        let columns = columns(&text) as u32;
        Self {
            text,
            ending,
            columns,
        }
    }
}

/// Width of `text` in columns, counting a tab as [`TAB_WIDTH`].
fn columns(text: &str) -> usize {
    // Most text has no tabs and is ASCII; both are quick to check.
    let tabs = text.bytes().filter(|byte| *byte == b'\t').count();
    let characters = if text.is_ascii() {
        text.len()
    } else {
        text.chars().count()
    };
    characters + tabs * (TAB_WIDTH - 1)
}

/// A place in a buffer: between two characters, or at either end of a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Position {
    /// 0-based line index.
    pub line: usize,
    /// Byte offset within the line, on a character boundary.
    pub offset: usize,
}

impl Position {
    pub fn new(line: usize, offset: usize) -> Self {
        Self { line, offset }
    }
}

/// A run of selected text, from where the selection started (`anchor`) to
/// where the caret is (`head`). The head may be before the anchor, and the
/// two are equal when nothing is selected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Selection {
    pub anchor: Position,
    pub head: Position,
}

impl Selection {
    /// Nothing selected, with the caret at `position`.
    pub fn caret(position: Position) -> Self {
        Self {
            anchor: position,
            head: position,
        }
    }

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

/// A state of a buffer; see [`Buffer::save_point`].
#[derive(Debug, Clone, Copy)]
pub struct SavePoint(Option<u64>);

/// One step of undo: at `start`, the text `removed` was replaced by
/// `inserted`. Both are kept exactly, line endings included.
#[derive(Debug, Clone)]
struct Edit {
    id: u64,
    start: Position,
    removed: String,
    inserted: String,
}

/// A change to which lines a buffer has, for whatever keeps the numbers of
/// some lines to follow them: the lines from `first` on, `removed` more
/// after it, were replaced by `first` and `added` more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineEdit {
    pub first: usize,
    pub removed: usize,
    pub added: usize,
    /// The last of the lines replaced is whole at the end of what replaced
    /// them: the change ended right before it.
    pub keeps_last: bool,
}

/// How many changes to its lines a buffer remembers.
const LINE_EDITS_KEPT: usize = 256;

/// The text of a file, as a list of lines that can be edited.
#[derive(Debug)]
pub struct Buffer {
    /// Never empty: an empty file is one empty line.
    lines: Vec<Line>,
    /// The file starts with a byte-order mark, which is kept but not shown.
    has_bom: bool,
    /// The line ending given to lines made by typing Enter or pasting.
    new_line_ending: Ending,
    /// Index of a line that is as wide as any when drawn.
    widest_line: usize,
    read_only: Option<ReadOnly>,
    undo: Vec<Edit>,
    redo: Vec<Edit>,
    next_edit_id: u64,
    /// The edit on top of the undo stack when the buffer was last saved or
    /// loaded. The buffer has unsaved changes whenever the top is another.
    saved_edit: Option<u64>,
    /// The next edit starts a new undo step even if it carries on from the
    /// one before.
    undo_group_closed: bool,
    /// Counts the changes made to the text.
    revision: u64,
    /// The first line changed since [`Buffer::take_changed_from`] was last
    /// called.
    changed_from: Option<usize>,
    /// The latest changes to which lines there are, each with the revision
    /// it made, oldest first.
    line_edits: std::collections::VecDeque<(u64, LineEdit)>,
    /// The revision made by the newest change that is no longer in
    /// `line_edits`.
    line_edits_from: u64,
}

impl Buffer {
    pub fn new(text: &str) -> Self {
        let (has_bom, text) = match text.strip_prefix(BOM) {
            Some(rest) => (true, rest),
            None => (false, text),
        };
        let lines = split_lines(text);
        // New lines get whichever ending the file uses most.
        let crlf = lines
            .iter()
            .filter(|line| line.ending == Ending::CrLf)
            .count();
        let lf = lines
            .iter()
            .filter(|line| line.ending == Ending::Lf)
            .count();
        let new_line_ending = if crlf > lf { Ending::CrLf } else { Ending::Lf };
        let too_long = lines
            .iter()
            .any(|line| line.columns as usize > MAX_LINE_CHARS);

        let mut buffer = Self {
            lines,
            has_bom,
            new_line_ending,
            widest_line: 0,
            read_only: too_long.then_some(ReadOnly::LongLine),
            undo: Vec::new(),
            redo: Vec::new(),
            next_edit_id: 0,
            saved_edit: None,
            undo_group_closed: false,
            revision: 0,
            changed_from: None,
            line_edits: std::collections::VecDeque::new(),
            line_edits_from: 0,
        };
        buffer.find_widest_line();
        buffer
    }

    /// The whole text exactly as it goes in the file.
    pub fn to_file_contents(&self) -> String {
        let size: usize = self.lines.iter().map(|line| line.text.len() + 2).sum();
        let mut text = String::with_capacity(size + BOM.len());
        if self.has_bom {
            text.push_str(BOM);
        }
        for line in &self.lines {
            text.push_str(&line.text);
            text.push_str(line.ending.as_str());
        }
        text
    }

    /// Why the buffer can't be edited, if it can't.
    pub fn read_only(&self) -> Option<ReadOnly> {
        self.read_only
    }

    pub fn line_count(&self) -> usize {
        self.lines.len()
    }

    /// The text of line `index` (0-based), without its line ending.
    pub fn line(&self, index: usize) -> &str {
        &self.lines[index].text
    }

    /// Index of a line that is as wide as any when drawn, counting a tab as
    /// [`TAB_WIDTH`] columns.
    pub fn widest_line(&self) -> usize {
        self.widest_line
    }

    /// The position after the last character.
    pub fn end(&self) -> Position {
        let line = self.lines.len() - 1;
        Position::new(line, self.lines[line].text.len())
    }

    /// The nearest valid position to `position`.
    pub fn clamp(&self, position: Position) -> Position {
        let line = position.line.min(self.lines.len() - 1);
        let text = &self.lines[line].text;
        let mut offset = position.offset.min(text.len());
        while !text.is_char_boundary(offset) {
            offset -= 1;
        }
        Position::new(line, offset)
    }

    /// The text between two positions, exactly as it is in the file: tabs
    /// and line endings included.
    pub fn text_between(&self, start: Position, end: Position) -> String {
        if start.line == end.line {
            return self.lines[start.line].text[start.offset..end.offset].to_string();
        }
        let first = &self.lines[start.line];
        let mut text = first.text[start.offset..].to_string();
        text.push_str(first.ending.as_str());
        for line in &self.lines[start.line + 1..end.line] {
            text.push_str(&line.text);
            text.push_str(line.ending.as_str());
        }
        text.push_str(&self.lines[end.line].text[..end.offset]);
        text
    }

    // ---- Editing ----

    /// Replaces the text between `start` and `end` with `text`, as one step
    /// of undo, and returns the position after what was inserted. Line
    /// breaks in `text` become the kind the file uses.
    ///
    /// Typing on from the previous edit, or deleting on from it, extends
    /// that undo step instead of adding one.
    pub fn replace(&mut self, start: Position, end: Position, text: &str) -> Position {
        let text = self.with_file_line_endings(text);
        let removed = self.text_between(start, end);
        if removed.is_empty() && text.is_empty() {
            return start;
        }
        let inserted_end = self.splice(start, end, &text);
        self.redo.clear();

        if !self.extend_last_edit(start, &removed, &text) {
            self.undo.push(Edit {
                id: self.next_edit_id,
                start,
                removed,
                inserted: text,
            });
            self.next_edit_id += 1;
        }
        self.undo_group_closed = false;
        inserted_end
    }

    /// Replaces each of `places` with `text`, all as one step of undo, and
    /// returns the position after the last. Each place is a line and a
    /// range of its bytes; they are in order and do not overlap. Everything
    /// between them, line endings included, stays exactly as it is.
    pub fn replace_each(&mut self, places: &[(usize, Range<usize>)], text: &str) -> Position {
        let (Some(first), Some(last)) = (places.first(), places.last()) else {
            return Position::default();
        };
        let text = self.with_file_line_endings(text);
        let start = Position::new(first.0, first.1.start);
        let end = Position::new(last.0, last.1.end);
        let removed = self.text_between(start, end);

        // The text from the first place to the last, with each replaced.
        let mut inserted = String::new();
        let mut at = start;
        for (line, range) in places {
            // What lies between the place before and this one.
            while at.line < *line {
                let between = &self.lines[at.line];
                inserted.push_str(&between.text[at.offset..]);
                inserted.push_str(between.ending.as_str());
                at = Position::new(at.line + 1, 0);
            }
            inserted.push_str(&self.lines[*line].text[at.offset..range.start]);
            inserted.push_str(&text);
            at = Position::new(*line, range.end);
        }

        let inserted_end = self.splice(start, end, &inserted);
        self.redo.clear();
        self.undo.push(Edit {
            id: self.next_edit_id,
            start,
            removed,
            inserted,
        });
        self.next_edit_id += 1;
        self.undo_group_closed = true;
        inserted_end
    }

    /// Deletes what `selection` selects, or with nothing selected, back to
    /// where [`Buffer::word_left`] would take the caret: the start of the
    /// word before it, over any space, or at the start of a line the line
    /// break before it. Returns where the caret goes. One undo step of its
    /// own, never joined to the edits before or after it.
    pub fn delete_word_left(&mut self, selection: Selection) -> Position {
        let start = if selection.is_empty() {
            self.word_left(selection.head)
        } else {
            selection.start()
        };
        self.delete_alone(start, selection.end())
    }

    /// Deletes what `selection` selects, or with nothing selected, on to
    /// where [`Buffer::word_right`] would take the caret: the end of the
    /// word after it, over any space, or at the end of a line the line
    /// break after it. Returns where the caret goes. One undo step of its
    /// own, as [`Buffer::delete_word_left`].
    pub fn delete_word_right(&mut self, selection: Selection) -> Position {
        let end = if selection.is_empty() {
            self.word_right(selection.head)
        } else {
            selection.end()
        };
        self.delete_alone(selection.start(), end)
    }

    /// Deletes from `start` to `end` as an undo step of its own.
    fn delete_alone(&mut self, start: Position, end: Position) -> Position {
        self.close_undo_group();
        let caret = self.replace(start, end, "");
        self.close_undo_group();
        caret
    }

    /// Makes the next edit a new undo step. Call it when the caret is moved
    /// between edits.
    pub fn close_undo_group(&mut self) {
        self.undo_group_closed = true;
    }

    /// Takes back the last edit. Returns what to select afterwards: the text
    /// that came back.
    pub fn undo(&mut self) -> Option<Selection> {
        let edit = self.undo.pop()?;
        let inserted_end = end_of(edit.start, &edit.inserted);
        let end = self.splice(edit.start, inserted_end, &edit.removed);
        let selection = Selection {
            anchor: edit.start,
            head: end,
        };
        self.redo.push(edit);
        self.undo_group_closed = true;
        Some(selection)
    }

    /// Does again the last edit that was undone. Returns where the caret
    /// goes afterwards: after the text that was put back in.
    pub fn redo(&mut self) -> Option<Selection> {
        let edit = self.redo.pop()?;
        let removed_end = end_of(edit.start, &edit.removed);
        let end = self.splice(edit.start, removed_end, &edit.inserted);
        self.undo.push(edit);
        self.undo_group_closed = true;
        Some(Selection::caret(end))
    }

    /// A number that is different after every change to the text, for
    /// noticing that something worked out from the text is out of date.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The first line that was changed since this was last called, if any
    /// was. Lines before it are as they were.
    pub fn take_changed_from(&mut self) -> Option<usize> {
        self.changed_from.take()
    }

    /// The changes to which lines there are that were made after the
    /// buffer was at `revision`, oldest first. `None` when that is too long
    /// ago for them all to be known.
    pub fn line_edits_since(&self, revision: u64) -> Option<impl Iterator<Item = &LineEdit>> {
        (revision >= self.line_edits_from).then(|| {
            self.line_edits
                .iter()
                .filter(move |(made, _)| *made > revision)
                .map(|(_, edit)| edit)
        })
    }

    /// Whether the buffer differs from what was last saved or loaded.
    pub fn is_dirty(&self) -> bool {
        self.undo.last().map(|edit| edit.id) != self.saved_edit
    }

    /// Names the state the buffer is in now, to pass to
    /// [`Buffer::mark_saved`] once that state has been written to disk.
    /// Saving takes a moment, and the buffer may be edited meanwhile.
    pub fn save_point(&mut self) -> SavePoint {
        // Otherwise typing on would extend the saved edit, and the buffer
        // would still look saved.
        self.undo_group_closed = true;
        SavePoint(self.undo.last().map(|edit| edit.id))
    }

    /// Records that the state named by `point` is what is on disk.
    pub fn mark_saved(&mut self, point: SavePoint) {
        self.saved_edit = point.0;
    }

    /// The line break the file uses, for a line made by typing Enter.
    pub fn line_break(&self) -> &'static str {
        self.new_line_ending.as_str()
    }

    /// What Tab types: a tab if the file indents with tabs, else spaces.
    pub fn indent(&self) -> &'static str {
        let uses_tabs = self
            .lines
            .iter()
            .take(1000)
            .any(|line| line.text.starts_with('\t'));
        if uses_tabs { "\t" } else { INDENT_SPACES }
    }

    /// Takes one level of indent from the start of every line `selection`
    /// touches, as one step of undo: a leading tab, or up to as many
    /// leading spaces as Tab types. Lines with no indent stay as they are.
    /// A selection that ends at the very start of a line does not touch
    /// that line. Returns the selection moved left by what was taken from
    /// the line of each of its ends, so the same text stays selected.
    pub fn outdent(&mut self, selection: Selection) -> Selection {
        let (start, end) = (selection.start(), selection.end());
        let last = if end.line > start.line && end.offset == 0 {
            end.line - 1
        } else {
            end.line
        };
        let places: Vec<(usize, Range<usize>)> = (start.line..=last)
            .filter_map(|line| {
                let text = &self.lines[line].text;
                let taken = if text.starts_with('\t') {
                    1
                } else {
                    text.bytes()
                        .take(INDENT_SPACES.len())
                        .take_while(|byte| *byte == b' ')
                        .count()
                };
                (taken > 0).then_some((line, 0..taken))
            })
            .collect();
        if places.is_empty() {
            return selection;
        }
        self.replace_each(&places, "");
        let moved = |position: Position| {
            let taken = places
                .iter()
                .find(|(line, _)| *line == position.line)
                .map_or(0, |(_, range)| range.end);
            Position::new(position.line, position.offset - taken.min(position.offset))
        };
        Selection {
            anchor: moved(selection.anchor),
            head: moved(selection.head),
        }
    }

    fn with_file_line_endings(&self, text: &str) -> String {
        if !text.contains(['\n', '\r']) {
            return text.to_string();
        }
        let unix = text.replace("\r\n", "\n");
        match self.new_line_ending {
            Ending::CrLf => unix.replace('\n', "\r\n"),
            _ => unix,
        }
    }

    /// Folds an edit into the one before when it carries straight on from
    /// it: more typing on the same line, or more deleting.
    fn extend_last_edit(&mut self, start: Position, removed: &str, inserted: &str) -> bool {
        if self.undo_group_closed {
            return false;
        }
        let Some(last) = self.undo.last_mut() else {
            return false;
        };
        if Some(last.id) == self.saved_edit {
            return false;
        }
        let one_line = |text: &str| !text.contains('\n');
        let typing = removed.is_empty() && one_line(inserted);
        let deleting = inserted.is_empty() && one_line(removed);

        if typing && last.removed.is_empty() && one_line(&last.inserted) {
            // Each word is its own step: a space after a letter starts one.
            let starts_word = inserted.starts_with(char::is_whitespace)
                && !last.inserted.ends_with(char::is_whitespace);
            if end_of(last.start, &last.inserted) == start && !starts_word {
                last.inserted.push_str(inserted);
                return true;
            }
        }
        if deleting && last.inserted.is_empty() && one_line(&last.removed) {
            // Backspace: the deleted text is just before the last.
            if end_of(start, removed) == last.start {
                last.removed.insert_str(0, removed);
                last.start = start;
                return true;
            }
            // Delete: it is just after.
            if start == last.start {
                last.removed.push_str(removed);
                return true;
            }
        }
        false
    }

    /// Replaces the text between `start` and `end` with `text`, taking the
    /// line endings in `text` as they are. Returns the position after what
    /// was inserted.
    fn splice(&mut self, start: Position, end: Position, text: &str) -> Position {
        self.revision += 1;
        self.changed_from = Some(
            self.changed_from
                .map_or(start.line, |line| line.min(start.line)),
        );
        let removed_lines = end.line - start.line;
        let prefix = &self.lines[start.line].text[..start.offset];
        let suffix = &self.lines[end.line].text[end.offset..];
        let last_ending = self.lines[end.line].ending;

        let mut new_lines = split_lines(text);
        let inserted_end = Position::new(
            start.line + new_lines.len() - 1,
            new_lines.last().map_or(0, |line| line.text.len())
                + if new_lines.len() == 1 {
                    prefix.len()
                } else {
                    0
                },
        );
        let first = &mut new_lines[0];
        *first = Line::new(format!("{prefix}{}", first.text), first.ending);
        let last = new_lines.last_mut().expect("split_lines gives a line");
        *last = Line::new(format!("{}{suffix}", last.text), last_ending);

        let widest_columns = self.lines[self.widest_line].columns;
        let old_range = start.line..end.line + 1;
        let new_count = new_lines.len();
        self.lines.splice(old_range.clone(), new_lines);
        if removed_lines > 0 || new_count > 1 {
            if self.line_edits.len() == LINE_EDITS_KEPT
                && let Some((made, _)) = self.line_edits.pop_front()
            {
                self.line_edits_from = made;
            }
            let edit = LineEdit {
                first: start.line,
                removed: removed_lines,
                added: new_count - 1,
                keeps_last: end.offset == 0,
            };
            self.line_edits.push_back((self.revision, edit));
        }

        // Keep track of the widest line without measuring every line again,
        // unless the widest one was changed and may have become narrower.
        let new_range = start.line..start.line + new_count;
        let widest_new = new_range
            .clone()
            .max_by_key(|index| self.lines[*index].columns)
            .expect("at least one line");
        if self.lines[widest_new].columns >= widest_columns {
            self.widest_line = widest_new;
        } else if old_range.contains(&self.widest_line) {
            self.find_widest_line();
        } else if self.widest_line >= old_range.end {
            self.widest_line = self.widest_line + new_count - old_range.len();
        }
        inserted_end
    }

    fn find_widest_line(&mut self) {
        // The first of the widest, so that it does not jump about.
        let mut widest = 0;
        for (index, line) in self.lines.iter().enumerate() {
            if line.columns > self.lines[widest].columns {
                widest = index;
            }
        }
        self.widest_line = widest;
    }

    // ---- Moving around ----

    /// One character back, going to the end of the line above at the start
    /// of a line.
    pub fn left(&self, position: Position) -> Position {
        let text = &self.lines[position.line].text;
        match text[..position.offset].char_indices().next_back() {
            Some((offset, _)) => Position::new(position.line, offset),
            None if position.line > 0 => self.line_end(position.line - 1),
            None => position,
        }
    }

    /// One character on, going to the start of the line below at the end of
    /// a line.
    pub fn right(&self, position: Position) -> Position {
        let text = &self.lines[position.line].text;
        match text[position.offset..].chars().next() {
            Some(character) => Position::new(position.line, position.offset + character.len_utf8()),
            None if position.line + 1 < self.lines.len() => Position::new(position.line + 1, 0),
            None => position,
        }
    }

    /// Back to the start of the word, over any space before it.
    pub fn word_left(&self, position: Position) -> Position {
        let text = &self.lines[position.line].text[..position.offset];
        if text.is_empty() {
            return self.left(position);
        }
        let before_space = text.trim_end_matches(char::is_whitespace);
        let kind = before_space.chars().next_back().map(char_kind);
        let offset = before_space
            .trim_end_matches(|character| Some(char_kind(character)) == kind)
            .len();
        Position::new(position.line, offset)
    }

    /// On to the end of the word, over any space before it.
    pub fn word_right(&self, position: Position) -> Position {
        let line = &self.lines[position.line].text;
        let text = &line[position.offset..];
        if text.is_empty() {
            return self.right(position);
        }
        let after_space = text.trim_start_matches(char::is_whitespace);
        let kind = after_space.chars().next().map(char_kind);
        let rest = after_space.trim_start_matches(|character| Some(char_kind(character)) == kind);
        Position::new(position.line, line.len() - rest.len())
    }

    /// The run of characters of one kind around `position`, as a double
    /// click selects it: a word (letters, digits, `_`), a run of space or
    /// one of punctuation. The character after `position` is taken, unless
    /// only the one before it is part of a word (a click just past the end
    /// of a word selects the word), or there is none after it. In an empty
    /// line both ends are `position`.
    pub fn word_at(&self, position: Position) -> (Position, Position) {
        let position = self.clamp(position);
        let text = &self.lines[position.line].text;
        let (before, after) = text.split_at(position.offset);
        let next = after.chars().next().map(char_kind);
        let previous = before.chars().next_back().map(char_kind);
        let kind = match (previous, next) {
            (Some(CharKind::Word), Some(next)) if next != CharKind::Word => CharKind::Word,
            (_, Some(next)) => next,
            (Some(previous), None) => previous,
            (None, None) => return (position, position),
        };
        let start = before.trim_end_matches(|character| char_kind(character) == kind);
        let end = after.trim_start_matches(|character| char_kind(character) == kind);
        (
            Position::new(position.line, start.len()),
            Position::new(position.line, text.len() - end.len()),
        )
    }

    /// The whole of `line`, as a triple click selects it: from its start to
    /// the start of the next line, or to its end if it is the last.
    pub fn line_at(&self, line: usize) -> (Position, Position) {
        let line = line.min(self.lines.len() - 1);
        let end = if line + 1 < self.lines.len() {
            Position::new(line + 1, 0)
        } else {
            self.line_end(line)
        };
        (Position::new(line, 0), end)
    }

    pub fn line_start(&self, line: usize) -> Position {
        Position::new(line, 0)
    }

    pub fn line_end(&self, line: usize) -> Position {
        Position::new(line, self.lines[line].text.len())
    }

    /// The column `position` is drawn at, counting a tab as [`TAB_WIDTH`].
    pub fn column(&self, position: Position) -> usize {
        columns(&self.lines[position.line].text[..position.offset])
    }

    /// The position on `line` nearest to `column`.
    pub fn at_column(&self, line: usize, column: usize) -> Position {
        let text = &self.lines[line].text;
        let mut at = 0;
        for (offset, character) in text.char_indices() {
            let width = if character == '\t' { TAB_WIDTH } else { 1 };
            // Past the middle of a character counts as after it.
            if column < at + width.div_ceil(2) {
                return Position::new(line, offset);
            }
            at += width;
        }
        Position::new(line, text.len())
    }

    /// `lines` lines up (negative) or down from `position`, keeping to
    /// `column` as nearly as each line allows. Stops at the first and last
    /// lines, going to the very start or end when already on them.
    pub fn vertically(&self, position: Position, lines: isize, column: usize) -> Position {
        let last = self.lines.len() - 1;
        let target = position.line as isize + lines;
        if target < 0 {
            return if position.line == 0 {
                Position::default()
            } else {
                self.at_column(0, column)
            };
        }
        if target as usize > last {
            return if position.line == last {
                self.end()
            } else {
                self.at_column(last, column)
            };
        }
        self.at_column(target as usize, column)
    }
}

/// Words are runs of letters, digits and underscores; punctuation is apart.
#[derive(PartialEq, Eq, Clone, Copy)]
pub(crate) enum CharKind {
    Word,
    Space,
    Other,
}

pub(crate) fn char_kind(character: char) -> CharKind {
    if character.is_alphanumeric() || character == '_' {
        CharKind::Word
    } else if character.is_whitespace() {
        CharKind::Space
    } else {
        CharKind::Other
    }
}

/// Splits text into lines, each with the line ending it had. There is always
/// at least one line, and the last has no ending.
fn split_lines(text: &str) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut rest = text;
    while let Some(index) = rest.find('\n') {
        let (line, ending) = match rest[..index].strip_suffix('\r') {
            Some(line) => (line, Ending::CrLf),
            None => (&rest[..index], Ending::Lf),
        };
        lines.push(Line::new(line.to_string(), ending));
        rest = &rest[index + 1..];
    }
    lines.push(Line::new(rest.to_string(), Ending::None));
    lines
}

/// The position after `text`, if it is put in at `start`.
fn end_of(start: Position, text: &str) -> Position {
    match text.rfind('\n') {
        None => Position::new(start.line, start.offset + text.len()),
        Some(last_break) => Position::new(
            start.line + text.matches('\n').count(),
            text.len() - last_break - 1,
        ),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn at(line: usize, offset: usize) -> Position {
        Position::new(line, offset)
    }

    fn lines(buffer: &Buffer) -> Vec<&str> {
        (0..buffer.line_count())
            .map(|index| buffer.line(index))
            .collect()
    }

    /// Types `text` at `position`, as one call per character like a keyboard.
    fn type_at(buffer: &mut Buffer, mut position: Position, text: &str) -> Position {
        for character in text.chars() {
            position = buffer.replace(position, position, &character.to_string());
        }
        position
    }

    // ---- Reading and writing ----

    #[test]
    fn replacing_many_places_is_one_step_and_keeps_line_endings() {
        // Lines that end in different ways, as a file put together from
        // several may.
        let original = "a cat\r\ncat, cat\n\nno cat";
        let mut buffer = Buffer::new(original);
        let places = [(0, 2..5), (1, 0..3), (1, 5..8), (3, 3..6)];
        let end = buffer.replace_each(&places, "horse");
        assert_eq!(lines(&buffer), ["a horse", "horse, horse", "", "no horse"]);
        assert_eq!(end, Position::new(3, 8));
        assert_eq!(
            buffer.to_file_contents(),
            "a horse\r\nhorse, horse\n\nno horse"
        );
        assert!(buffer.is_dirty());

        // One undo takes all of it back, exactly; one redo does it again.
        buffer.undo().unwrap();
        assert_eq!(buffer.to_file_contents(), original);
        assert!(buffer.undo().is_none());
        buffer.redo().unwrap();
        assert_eq!(lines(&buffer), ["a horse", "horse, horse", "", "no horse"]);

        // Shorter, longer and nothing at all.
        let mut buffer = Buffer::new("aXbXc");
        buffer.replace_each(&[(0, 1..2), (0, 3..4)], "");
        assert_eq!(lines(&buffer), ["abc"]);
        assert_eq!(buffer.replace_each(&[], "x"), Position::default());
        assert_eq!(lines(&buffer), ["abc"]);
    }

    // ---- Outdenting ----

    #[test]
    fn outdent_takes_a_tab_or_a_level_of_spaces() {
        let mut buffer = Buffer::new("\t\tx\n      y\n  z\nw");
        // A tab from a line indented with tabs.
        let caret = Selection::caret(at(0, 3));
        assert_eq!(buffer.outdent(caret), Selection::caret(at(0, 2)));
        assert_eq!(lines(&buffer), ["\tx", "      y", "  z", "w"]);
        // Four of six spaces.
        assert_eq!(
            buffer.outdent(Selection::caret(at(1, 7))),
            Selection::caret(at(1, 3))
        );
        assert_eq!(buffer.line(1), "  y");
        // Fewer spaces than a level: all of them.
        assert_eq!(
            buffer.outdent(Selection::caret(at(2, 3))),
            Selection::caret(at(2, 1))
        );
        assert_eq!(buffer.line(2), "z");
        // No indent: nothing changes, and nothing is there to undo.
        let mut plain = Buffer::new("w");
        let caret = Selection::caret(at(0, 1));
        assert_eq!(plain.outdent(caret), caret);
        assert!(!plain.is_dirty());
        assert!(plain.undo().is_none());
    }

    #[test]
    fn outdent_takes_one_level_from_mixed_indents() {
        // Spaces before a tab: only the spaces; a tab before spaces: only
        // the tab.
        let mut buffer = Buffer::new("  \tx\n\t  y");
        buffer.outdent(Selection {
            anchor: at(0, 0),
            head: at(1, 4),
        });
        assert_eq!(lines(&buffer), ["\tx", "  y"]);
    }

    #[test]
    fn outdent_of_several_lines_keeps_the_same_text_selected() {
        let original = "    one\r\ntwo\n\tthree\n  four\nfive";
        let mut buffer = Buffer::new(original);
        let selection = Selection {
            anchor: at(0, 6),
            head: at(3, 3),
        };
        let selected = buffer.text_between(selection.start(), selection.end());
        let after = buffer.outdent(selection);
        assert_eq!(lines(&buffer), ["one", "two", "three", "four", "five"]);
        assert_eq!(
            after,
            Selection {
                anchor: at(0, 2),
                head: at(3, 1),
            }
        );
        // The line endings between stay as they were.
        assert_eq!(buffer.to_file_contents(), "one\r\ntwo\nthree\nfour\nfive");
        // Backwards too: the anchor and the head each move by their line.
        let mut buffer = Buffer::new(original);
        let after = buffer.outdent(Selection {
            anchor: at(3, 3),
            head: at(0, 6),
        });
        assert_eq!(after.anchor, at(3, 1));
        assert_eq!(after.head, at(0, 2));
        assert_eq!(
            buffer.text_between(after.start(), after.end()),
            selected.replace("\n\tthree", "\nthree").replace("  f", "f")
        );
    }

    #[test]
    fn outdent_leaves_the_line_a_selection_ends_at_the_start_of() {
        let mut buffer = Buffer::new("\ta\n\tb\n\tc");
        let after = buffer.outdent(Selection {
            anchor: at(0, 0),
            head: at(2, 0),
        });
        assert_eq!(lines(&buffer), ["a", "b", "\tc"]);
        assert_eq!(
            after,
            Selection {
                anchor: at(0, 0),
                head: at(2, 0),
            }
        );
    }

    #[test]
    fn outdent_with_the_caret_inside_the_indent_goes_to_the_line_start() {
        let mut buffer = Buffer::new("      x");
        let after = buffer.outdent(Selection {
            anchor: at(0, 2),
            head: at(0, 5),
        });
        assert_eq!(buffer.line(0), "  x");
        assert_eq!(
            after,
            Selection {
                anchor: at(0, 0),
                head: at(0, 1),
            }
        );
    }

    #[test]
    fn outdent_is_one_undo_step() {
        let original = "\tone\n    two\nthree";
        let mut buffer = Buffer::new(original);
        // Typing just before is a step of its own.
        type_at(&mut buffer, at(2, 5), "!");
        buffer.outdent(Selection {
            anchor: at(0, 0),
            head: at(2, 6),
        });
        assert_eq!(lines(&buffer), ["one", "two", "three!"]);
        buffer.undo().unwrap();
        assert_eq!(lines(&buffer), ["\tone", "    two", "three!"]);
        buffer.undo().unwrap();
        assert_eq!(buffer.to_file_contents(), original);
        buffer.redo().unwrap();
        buffer.redo().unwrap();
        assert_eq!(lines(&buffer), ["one", "two", "three!"]);
    }

    #[test]
    fn splits_lines_on_unix_and_windows_endings() {
        assert_eq!(lines(&Buffer::new("a\nbb\r\nccc")), ["a", "bb", "ccc"]);
    }

    #[test]
    fn a_final_line_break_leaves_an_empty_last_line() {
        assert_eq!(lines(&Buffer::new("a\nb\n")), ["a", "b", ""]);
        assert_eq!(lines(&Buffer::new("")), [""]);
    }

    #[test]
    fn an_unedited_file_is_written_back_byte_for_byte() {
        let files = [
            "",
            "one line",
            "ends with a break\n",
            "unix\nlines\n",
            "windows\r\nlines\r\n",
            "mixed\r\nline\nendings\r\nno final break",
            "\u{feff}with a byte-order mark\r\n",
            "\n\n\n",
            "old mac\rline breaks stay inside the line\n",
            "tabs\tand ünïcödé ✓\n",
        ];
        for file in files {
            assert_eq!(Buffer::new(file).to_file_contents(), file, "{file:?}");
        }
    }

    #[test]
    fn the_byte_order_mark_is_not_part_of_the_text() {
        let buffer = Buffer::new("\u{feff}a\nb");
        assert_eq!(lines(&buffer), ["a", "b"]);
    }

    #[test]
    fn load_tells_text_from_binary() {
        let dir = std::env::temp_dir().join(format!("norma-buffer-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("text.txt"), "héllo\nworld\n").unwrap();
        fs::write(dir.join("image.png"), b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR").unwrap();
        fs::write(dir.join("latin1.txt"), b"caf\xe9\n").unwrap();
        // A null byte beyond the part that is sniffed.
        let mut late_null = vec![b'a'; SNIFF_LEN * 2];
        late_null.push(0);
        fs::write(dir.join("late-null.bin"), late_null).unwrap();
        fs::write(dir.join("long.txt"), "x".repeat(MAX_LINE_CHARS + 1)).unwrap();

        let text = load(&dir.join("text.txt")).unwrap();
        let image = load(&dir.join("image.png")).unwrap();
        let latin1 = load(&dir.join("latin1.txt")).unwrap();
        let late_null = load(&dir.join("late-null.bin")).unwrap();
        let long = load(&dir.join("long.txt")).unwrap();
        let missing = load(&dir.join("missing.txt"));
        fs::remove_dir_all(&dir).unwrap();

        let Loaded::Text(text) = text else {
            panic!("text.txt is text")
        };
        assert_eq!(lines(&text), ["héllo", "world", ""]);
        assert_eq!(text.read_only(), None);
        assert!(matches!(image, Loaded::Binary));
        assert!(matches!(late_null, Loaded::Binary));
        assert!(missing.is_err());

        // Shown, with "�" for what is not UTF-8, but not to be saved over.
        let Loaded::Text(latin1) = latin1 else {
            panic!("latin1.txt is shown as text")
        };
        assert_eq!(lines(&latin1), ["caf\u{fffd}", ""]);
        assert_eq!(latin1.read_only(), Some(ReadOnly::NotUtf8));

        let Loaded::Text(long) = long else {
            panic!("long.txt is text")
        };
        assert_eq!(long.read_only(), Some(ReadOnly::LongLine));
    }

    #[test]
    fn load_refuses_files_over_the_size_limit() {
        let path = std::env::temp_dir().join(format!("norma-large-test-{}", std::process::id()));
        let file = File::create(&path).unwrap();
        // A sparse file: the size is set without writing the data.
        file.set_len(MAX_FILE_SIZE + 1).unwrap();
        let loaded = load(&path).unwrap();
        fs::remove_file(&path).unwrap();
        assert!(matches!(loaded, Loaded::TooLarge(size) if size == MAX_FILE_SIZE + 1));
    }

    // ---- Selections ----

    #[test]
    fn selected_text_keeps_tabs_and_line_endings() {
        let buffer = Buffer::new("\tone\r\ntwo\nthree");
        assert_eq!(buffer.text_between(at(0, 0), at(2, 2)), "\tone\r\ntwo\nth");
        assert_eq!(buffer.text_between(at(1, 1), at(1, 3)), "wo");
        assert_eq!(buffer.end(), at(2, 5));
    }

    #[test]
    fn selection_is_ordered_whichever_way_it_was_dragged() {
        let backwards = Selection {
            anchor: at(2, 1),
            head: at(0, 3),
        };
        assert_eq!(backwards.start(), at(0, 3));
        assert_eq!(backwards.end(), at(2, 1));
    }

    #[test]
    fn selection_covers_part_of_each_line_it_touches() {
        let selection = Selection {
            anchor: at(1, 2),
            head: at(3, 4),
        };
        assert_eq!(selection.in_line(0, 10), None);
        assert_eq!(selection.in_line(1, 10), Some((2..10, true)));
        assert_eq!(selection.in_line(2, 0), Some((0..0, true)));
        assert_eq!(selection.in_line(3, 10), Some((0..4, false)));
        assert_eq!(selection.in_line(4, 10), None);
        assert_eq!(Selection::caret(at(1, 2)).in_line(1, 10), None);
    }

    // ---- Editing ----

    #[test]
    fn typing_inserts_and_returns_where_the_caret_goes() {
        let mut buffer = Buffer::new("held\n");
        let caret = buffer.replace(at(0, 3), at(0, 3), "lo wor");
        assert_eq!(caret, at(0, 9));
        assert_eq!(buffer.to_file_contents(), "hello word\n");
    }

    #[test]
    fn a_line_break_splits_the_line_and_deleting_it_joins_them() {
        let mut buffer = Buffer::new("onetwo\nthree");
        let caret = buffer.replace(at(0, 3), at(0, 3), "\n");
        assert_eq!(caret, at(1, 0));
        assert_eq!(lines(&buffer), ["one", "two", "three"]);

        // Backspace at the start of a line joins it to the one above.
        let caret = buffer.replace(at(1, 3), at(2, 0), "");
        assert_eq!(caret, at(1, 3));
        assert_eq!(buffer.to_file_contents(), "one\ntwothree");
    }

    #[test]
    fn replacing_across_lines_keeps_what_is_outside() {
        let mut buffer = Buffer::new("alpha\nbeta\ngamma\ndelta\n");
        let caret = buffer.replace(at(0, 2), at(2, 3), "X\nY");
        assert_eq!(caret, at(1, 1));
        assert_eq!(buffer.to_file_contents(), "alX\nYma\ndelta\n");
    }

    #[test]
    fn new_lines_use_the_line_ending_of_the_file() {
        let mut windows = Buffer::new("a\r\nb\r\n");
        assert_eq!(windows.line_break(), "\r\n");
        windows.replace(at(0, 1), at(0, 1), "\n");
        // Pasted text is converted, whichever endings it came with.
        windows.replace(at(2, 1), at(2, 1), "1\n2\r\n3");
        assert_eq!(windows.to_file_contents(), "a\r\n\r\nb1\r\n2\r\n3\r\n");

        let mut unix = Buffer::new("a\nb\n");
        unix.replace(at(0, 1), at(0, 1), "1\r\n2");
        assert_eq!(unix.to_file_contents(), "a1\n2\nb\n");
    }

    #[test]
    fn tab_indents_the_way_the_file_does() {
        assert_eq!(Buffer::new("fn a() {\n\tb();\n}\n").indent(), "\t");
        assert_eq!(Buffer::new("fn a() {\n    b();\n}\n").indent(), "    ");
        assert_eq!(Buffer::new("").indent(), "    ");
    }

    #[test]
    fn undo_and_redo_go_back_and_forth_exactly() {
        let original = "alpha\r\nbeta\ngamma\n";
        let mut buffer = Buffer::new(original);
        buffer.replace(at(0, 2), at(2, 3), "X");
        buffer.close_undo_group();
        buffer.replace(at(0, 0), at(0, 0), "new\n");
        let edited = buffer.to_file_contents();
        assert_eq!(edited, "new\nalXma\n");

        // The text that comes back is selected.
        assert_eq!(
            buffer.undo(),
            Some(Selection {
                anchor: at(0, 0),
                head: at(0, 0)
            })
        );
        assert_eq!(
            buffer.undo(),
            Some(Selection {
                anchor: at(0, 2),
                head: at(2, 3)
            })
        );
        // Mixed line endings come back as they were.
        assert_eq!(buffer.to_file_contents(), original);
        assert_eq!(buffer.undo(), None);

        assert_eq!(buffer.redo(), Some(Selection::caret(at(0, 3))));
        assert_eq!(buffer.redo(), Some(Selection::caret(at(1, 0))));
        assert_eq!(buffer.to_file_contents(), edited);
        assert_eq!(buffer.redo(), None);
    }

    #[test]
    fn a_new_edit_forgets_what_was_undone() {
        let mut buffer = Buffer::new("a");
        buffer.replace(at(0, 1), at(0, 1), "b");
        buffer.undo();
        buffer.replace(at(0, 1), at(0, 1), "c");
        assert_eq!(buffer.redo(), None);
        assert_eq!(buffer.to_file_contents(), "ac");
    }

    #[test]
    fn typing_is_undone_a_word_at_a_time() {
        let mut buffer = Buffer::new("");
        type_at(&mut buffer, at(0, 0), "let x = 1;");
        buffer.undo();
        assert_eq!(buffer.to_file_contents(), "let x =");
        buffer.undo();
        assert_eq!(buffer.to_file_contents(), "let x");
        buffer.undo();
        buffer.undo();
        assert_eq!(buffer.to_file_contents(), "");
    }

    #[test]
    fn moving_the_caret_or_a_line_break_starts_a_new_undo_step() {
        let mut buffer = Buffer::new("");
        let caret = type_at(&mut buffer, at(0, 0), "ab");
        buffer.close_undo_group();
        let caret = type_at(&mut buffer, caret, "cd");
        let caret = buffer.replace(caret, caret, "\n");
        type_at(&mut buffer, caret, "ef");

        buffer.undo();
        assert_eq!(buffer.to_file_contents(), "abcd\n");
        buffer.undo();
        assert_eq!(buffer.to_file_contents(), "abcd");
        buffer.undo();
        assert_eq!(buffer.to_file_contents(), "ab");
    }

    #[test]
    fn a_run_of_deleting_is_one_undo_step() {
        let mut buffer = Buffer::new("abcdef");
        // Backspace three times from the end.
        for offset in [5, 4, 3] {
            buffer.replace(at(0, offset), at(0, offset + 1), "");
        }
        assert_eq!(buffer.to_file_contents(), "abc");
        assert_eq!(
            buffer.undo(),
            Some(Selection {
                anchor: at(0, 3),
                head: at(0, 6)
            })
        );
        assert_eq!(buffer.to_file_contents(), "abcdef");

        // Delete twice from the start.
        buffer.replace(at(0, 0), at(0, 1), "");
        buffer.replace(at(0, 0), at(0, 1), "");
        assert_eq!(buffer.to_file_contents(), "cdef");
        buffer.undo();
        assert_eq!(buffer.to_file_contents(), "abcdef");
    }

    #[test]
    fn the_buffer_is_dirty_until_it_matches_what_was_saved() {
        let mut buffer = Buffer::new("a");
        assert!(!buffer.is_dirty());
        type_at(&mut buffer, at(0, 1), "b");
        assert!(buffer.is_dirty());
        let point = buffer.save_point();
        buffer.mark_saved(point);
        assert!(!buffer.is_dirty());

        // Typing on after a save is a change, not part of the saved edit.
        type_at(&mut buffer, at(0, 2), "c");
        assert!(buffer.is_dirty());
        buffer.undo();
        assert!(!buffer.is_dirty());
        assert_eq!(buffer.to_file_contents(), "ab");

        // Undoing past the save is a change too, and redoing comes back.
        buffer.undo();
        assert!(buffer.is_dirty());
        buffer.redo();
        assert!(!buffer.is_dirty());
    }

    #[test]
    fn edits_made_while_saving_are_still_unsaved() {
        let mut buffer = Buffer::new("a");
        type_at(&mut buffer, at(0, 1), "b");
        let point = buffer.save_point();
        // The write is under way when more is typed.
        type_at(&mut buffer, at(0, 2), "c");
        buffer.mark_saved(point);
        assert!(buffer.is_dirty());
        buffer.undo();
        assert!(!buffer.is_dirty());
        assert_eq!(buffer.to_file_contents(), "ab");
    }

    #[test]
    fn the_widest_line_is_kept_up_to_date() {
        let mut buffer = Buffer::new("ab\nabcdef\nabc\n");
        assert_eq!(buffer.widest_line(), 1);
        // A line of tabs has few bytes but is wide when drawn.
        buffer.replace(at(2, 3), at(2, 3), "\t\t");
        assert_eq!(buffer.widest_line(), 2);
        // Lines added above move it down.
        buffer.replace(at(0, 0), at(0, 0), "x\ny\n");
        assert_eq!(buffer.widest_line(), 4);
        // When it shrinks, another takes over.
        buffer.replace(at(4, 0), at(4, 5), "");
        assert_eq!(buffer.widest_line(), 3);
        // And when lines above are removed, it moves up.
        buffer.replace(at(0, 0), at(2, 0), "");
        assert_eq!(buffer.widest_line(), 1);
        assert_eq!(buffer.line(buffer.widest_line()), "abcdef");
    }

    // ---- Moving around ----

    #[test]
    fn left_and_right_step_over_whole_characters_and_line_breaks() {
        let buffer = Buffer::new("aé\n✓");
        assert_eq!(buffer.right(at(0, 1)), at(0, 3));
        assert_eq!(buffer.right(at(0, 3)), at(1, 0));
        assert_eq!(buffer.right(at(1, 3)), at(1, 3));
        assert_eq!(buffer.left(at(1, 0)), at(0, 3));
        assert_eq!(buffer.left(at(0, 3)), at(0, 1));
        assert_eq!(buffer.left(at(0, 0)), at(0, 0));
    }

    #[test]
    fn words_are_stepped_over_whole() {
        let buffer = Buffer::new("let foo_bar = baz();\nnext");
        assert_eq!(buffer.word_right(at(0, 0)), at(0, 3));
        assert_eq!(buffer.word_right(at(0, 3)), at(0, 11));
        assert_eq!(buffer.word_right(at(0, 11)), at(0, 13));
        assert_eq!(buffer.word_right(at(0, 14)), at(0, 17));
        assert_eq!(buffer.word_right(at(0, 17)), at(0, 20));
        assert_eq!(buffer.word_right(at(0, 20)), at(1, 0));

        assert_eq!(buffer.word_left(at(0, 20)), at(0, 17));
        assert_eq!(buffer.word_left(at(0, 14)), at(0, 12));
        assert_eq!(buffer.word_left(at(0, 12)), at(0, 4));
        assert_eq!(buffer.word_left(at(1, 0)), at(0, 20));
    }

    #[test]
    fn words_are_deleted_as_the_caret_steps_over_them() {
        let caret = |position| Selection::caret(position);
        let mut buffer = Buffer::new("let foo_bar = baz();");
        // Back: the marks, the word, the space and a mark, the space and
        // a word.
        assert_eq!(buffer.delete_word_left(caret(at(0, 20))), at(0, 17));
        assert_eq!(buffer.line(0), "let foo_bar = baz");
        assert_eq!(buffer.delete_word_left(caret(at(0, 17))), at(0, 14));
        assert_eq!(buffer.delete_word_left(caret(at(0, 14))), at(0, 12));
        assert_eq!(buffer.line(0), "let foo_bar ");
        assert_eq!(buffer.delete_word_left(caret(at(0, 12))), at(0, 4));
        assert_eq!(buffer.line(0), "let ");

        let mut buffer = Buffer::new("let foo_bar = baz();");
        assert_eq!(buffer.delete_word_right(caret(at(0, 0))), at(0, 0));
        assert_eq!(buffer.line(0), " foo_bar = baz();");
        buffer.delete_word_right(caret(at(0, 0)));
        assert_eq!(buffer.line(0), " = baz();");
        buffer.delete_word_right(caret(at(0, 0)));
        assert_eq!(buffer.line(0), " baz();");
        buffer.delete_word_right(caret(at(0, 4)));
        assert_eq!(buffer.line(0), " baz");
    }

    #[test]
    fn deleting_a_word_at_the_end_of_a_line_joins_it() {
        let mut buffer = Buffer::new("ab\ncd\n");
        assert_eq!(
            buffer.delete_word_left(Selection::caret(at(1, 0))),
            at(0, 2)
        );
        assert_eq!(buffer.to_file_contents(), "abcd\n");
        assert_eq!(
            buffer.delete_word_right(Selection::caret(at(0, 4))),
            at(0, 4)
        );
        assert_eq!(buffer.to_file_contents(), "abcd");
        // At the start and the end of the file there is nothing to delete.
        assert_eq!(
            buffer.delete_word_left(Selection::caret(at(0, 0))),
            at(0, 0)
        );
        assert_eq!(
            buffer.delete_word_right(Selection::caret(at(0, 4))),
            at(0, 4)
        );
        assert_eq!(buffer.to_file_contents(), "abcd");
    }

    #[test]
    fn words_of_several_bytes_are_deleted_whole() {
        let mut buffer = Buffer::new("héllo wörld ✓✓ añb");
        let end = buffer.end();
        assert_eq!(buffer.delete_word_left(Selection::caret(end)), at(0, 21));
        assert_eq!(buffer.line(0), "héllo wörld ✓✓ ");
        assert_eq!(
            buffer.delete_word_left(Selection::caret(at(0, 21))),
            at(0, 14)
        );
        assert_eq!(buffer.line(0), "héllo wörld ");
        assert_eq!(
            buffer.delete_word_right(Selection::caret(at(0, 0))),
            at(0, 0)
        );
        assert_eq!(buffer.line(0), " wörld ");
        buffer.delete_word_right(Selection::caret(at(0, 0)));
        assert_eq!(buffer.line(0), " ");
    }

    #[test]
    fn deleting_a_word_with_a_selection_deletes_the_selection() {
        let selection = Selection {
            anchor: at(0, 6),
            head: at(0, 1),
        };
        let mut buffer = Buffer::new("héllo wörld");
        assert_eq!(buffer.delete_word_left(selection), at(0, 1));
        assert_eq!(buffer.line(0), "h wörld");
        let mut buffer = Buffer::new("héllo wörld");
        assert_eq!(buffer.delete_word_right(selection), at(0, 1));
        assert_eq!(buffer.line(0), "h wörld");
    }

    #[test]
    fn deleting_a_word_is_one_undo_step_of_its_own() {
        let mut buffer = Buffer::new("");
        let caret = type_at(&mut buffer, at(0, 0), "one two");
        // Backspace once, then a word: two steps, not one.
        let caret = buffer.replace(buffer.left(caret), caret, "");
        let caret = buffer.delete_word_left(Selection::caret(caret));
        assert_eq!(buffer.to_file_contents(), "one ");
        // And Backspace after it is a step of its own too.
        buffer.replace(buffer.left(caret), caret, "");
        assert_eq!(buffer.to_file_contents(), "one");

        buffer.undo();
        assert_eq!(buffer.to_file_contents(), "one ");
        let selection = buffer.undo().expect("the word comes back");
        assert_eq!(buffer.to_file_contents(), "one tw");
        assert_eq!(selection.start(), at(0, 4));
        assert_eq!(selection.end(), at(0, 6));
        buffer.redo();
        assert_eq!(buffer.to_file_contents(), "one ");

        // Two words deleted one after the other are two steps.
        let mut buffer = Buffer::new("a b c");
        let caret = buffer.delete_word_left(Selection::caret(at(0, 5)));
        buffer.delete_word_left(Selection::caret(caret));
        assert_eq!(buffer.to_file_contents(), "a ");
        buffer.undo();
        assert_eq!(buffer.to_file_contents(), "a b ");
    }

    #[test]
    fn a_word_is_found_around_a_place() {
        let buffer = Buffer::new("let héllo_wörld = ✓✓(a);  \n\nend");
        // Inside a word, at its start and just past its end: the word,
        // letters of several bytes and all.
        assert_eq!(buffer.word_at(at(0, 7)), (at(0, 4), at(0, 17)));
        assert_eq!(buffer.word_at(at(0, 4)), (at(0, 4), at(0, 17)));
        assert_eq!(buffer.word_at(at(0, 17)), (at(0, 4), at(0, 17)));
        // Space, and punctuation, are runs of their own kind.
        assert_eq!(buffer.word_at(at(0, 18)), (at(0, 18), at(0, 19)));
        assert_eq!(buffer.word_at(at(0, 19)), (at(0, 19), at(0, 20)));
        assert_eq!(buffer.word_at(at(0, 0)), (at(0, 0), at(0, 3)));
        // "✓✓(" is one run of punctuation, three bytes a mark.
        assert_eq!(buffer.word_at(at(0, 23)), (at(0, 20), at(0, 27)));
        assert_eq!(buffer.word_at(at(0, 27)), (at(0, 27), at(0, 28)));
        // At the end of the line, the space before it.
        assert_eq!(buffer.word_at(at(0, 32)), (at(0, 30), at(0, 32)));
        // An empty line has nothing to select, and the last word is found
        // at the very end of the text.
        assert_eq!(buffer.word_at(at(1, 0)), (at(1, 0), at(1, 0)));
        assert_eq!(buffer.word_at(at(2, 3)), (at(2, 0), at(2, 3)));
        // A place past the text is clamped first.
        assert_eq!(buffer.word_at(at(9, 9)), (at(2, 0), at(2, 3)));
    }

    #[test]
    fn a_line_is_taken_with_its_ending() {
        let buffer = Buffer::new("one\r\ntwo");
        assert_eq!(buffer.line_at(0), (at(0, 0), at(1, 0)));
        assert_eq!(buffer.text_between(at(0, 0), at(1, 0)), "one\r\n");
        assert_eq!(buffer.line_at(1), (at(1, 0), at(1, 3)));
        assert_eq!(buffer.line_at(5), (at(1, 0), at(1, 3)));
    }

    #[test]
    fn up_and_down_keep_to_the_column() {
        let buffer = Buffer::new("a long line\n\tx\n\nlast");
        // Column 9 of the first line; a tab is four columns wide.
        assert_eq!(buffer.column(at(0, 9)), 9);
        assert_eq!(buffer.column(at(1, 1)), 4);
        assert_eq!(buffer.vertically(at(0, 9), 1, 9), at(1, 2));
        assert_eq!(buffer.vertically(at(1, 2), 1, 9), at(2, 0));
        assert_eq!(buffer.vertically(at(2, 0), 1, 9), at(3, 4));
        // In the middle of a tab, the nearer side wins.
        assert_eq!(buffer.at_column(1, 1), at(1, 0));
        assert_eq!(buffer.at_column(1, 2), at(1, 1));
        // Past the last line goes to the very end, and above the first to
        // the very start.
        assert_eq!(buffer.vertically(at(3, 1), 1, 1), at(3, 4));
        assert_eq!(buffer.vertically(at(0, 5), -1, 5), at(0, 0));
        // A page is many lines at once, stopping at the last.
        assert_eq!(buffer.vertically(at(0, 2), 50, 2), at(3, 2));
    }

    #[test]
    fn positions_are_clamped_into_the_text() {
        let buffer = Buffer::new("aé\nb");
        assert_eq!(buffer.clamp(at(0, 2)), at(0, 1));
        assert_eq!(buffer.clamp(at(0, 99)), at(0, 3));
        assert_eq!(buffer.clamp(at(9, 9)), at(1, 1));
    }
}
