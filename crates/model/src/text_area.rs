//! The text of an input of several lines, the caret and what is selected
//! in it, with undo. Knows nothing about the UI: where a line wraps, and so
//! what is above and below the caret, is for whoever draws it to say
//! ([`TextArea::move_to`]).

use std::ops::Range;

/// How many steps back are kept.
const UNDO_STEPS: usize = 200;

/// Text being typed, with a selection that runs from `anchor` to `head`,
/// which is where the caret is. Both are bytes of the text, on character
/// boundaries.
#[derive(Debug, Clone, Default)]
pub struct TextArea {
    text: String,
    anchor: usize,
    head: usize,
    undone: Vec<Step>,
    redone: Vec<Step>,
    /// The last change was typing that the next typed character goes on
    /// with, as one step back.
    typing: bool,
}

#[derive(Debug, Clone)]
struct Step {
    text: String,
    anchor: usize,
    head: usize,
}

impl TextArea {
    /// A text holding `text`, the caret at its end, with nothing to undo.
    pub fn with_text(text: &str) -> Self {
        Self {
            text: text.to_string(),
            anchor: text.len(),
            head: text.len(),
            ..Self::default()
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// Where the caret is.
    pub fn head(&self) -> usize {
        self.head
    }

    /// What is selected, the earlier end first; empty when nothing is.
    pub fn selection(&self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }

    /// Whether the selection was made backwards: the caret is at its start.
    pub fn is_reversed(&self) -> bool {
        self.head < self.anchor
    }

    pub fn selected_text(&self) -> &str {
        &self.text[self.selection()]
    }

    /// Takes the text out, leaving nothing, and nothing to undo.
    pub fn take(&mut self) -> String {
        *self = Self {
            text: std::mem::take(&mut self.text),
            ..Self::default()
        };
        std::mem::take(&mut self.text)
    }

    /// Puts `text` in place of what is there, the caret after it.
    pub fn set_text(&mut self, text: &str) {
        self.remember(false);
        self.text = text.to_string();
        self.anchor = self.text.len();
        self.head = self.text.len();
    }

    // ---- Changing the text ----

    /// Types `text` over what is selected.
    pub fn insert(&mut self, text: &str) {
        self.replace(self.selection(), text);
    }

    /// Puts `text` in place of `range`, the caret after it.
    pub fn replace(&mut self, range: Range<usize>, text: &str) {
        let range = self.boundary(range.start)..self.boundary(range.end.max(range.start));
        // Characters typed one after the other are undone together.
        let typed = range.is_empty() && !text.contains('\n') && text.chars().count() == 1;
        if !(typed && self.typing) {
            self.remember(typed);
        }
        self.text.replace_range(range.clone(), text);
        self.head = range.start + text.len();
        self.anchor = self.head;
        self.redone.clear();
    }

    /// Deletes what is selected, or else the character before the caret.
    pub fn backspace(&mut self) {
        let range = match self.selection() {
            range if range.is_empty() => self.before(self.head)..self.head,
            range => range,
        };
        self.delete_range(range);
    }

    /// Deletes what is selected, or else the character after the caret.
    pub fn delete(&mut self) {
        let range = match self.selection() {
            range if range.is_empty() => self.head..self.after(self.head),
            range => range,
        };
        self.delete_range(range);
    }

    /// Deletes what is selected, or else back to the start of the word.
    pub fn delete_word_left(&mut self) {
        let range = match self.selection() {
            range if range.is_empty() => self.word_left(self.head)..self.head,
            range => range,
        };
        self.delete_range(range);
    }

    /// Deletes what is selected, or else on to the end of the word.
    pub fn delete_word_right(&mut self) {
        let range = match self.selection() {
            range if range.is_empty() => self.head..self.word_right(self.head),
            range => range,
        };
        self.delete_range(range);
    }

    fn delete_range(&mut self, range: Range<usize>) {
        if !range.is_empty() {
            self.replace(range, "");
        }
    }

    // ---- Undo ----

    fn remember(&mut self, typing: bool) {
        self.undone.push(Step {
            text: self.text.clone(),
            anchor: self.anchor,
            head: self.head,
        });
        if self.undone.len() > UNDO_STEPS {
            self.undone.remove(0);
        }
        self.typing = typing;
    }

    fn swap(&mut self, step: Step) -> Step {
        let now = Step {
            text: std::mem::replace(&mut self.text, step.text),
            anchor: self.anchor,
            head: self.head,
        };
        self.anchor = step.anchor;
        self.head = step.head;
        self.typing = false;
        now
    }

    pub fn undo(&mut self) {
        if let Some(step) = self.undone.pop() {
            let now = self.swap(step);
            self.redone.push(now);
        }
    }

    pub fn redo(&mut self) {
        if let Some(step) = self.redone.pop() {
            let now = self.swap(step);
            self.undone.push(now);
        }
    }

    // ---- Moving the caret ----

    /// Puts the caret at `index`; with `select`, what is between where the
    /// selection began and there is selected.
    pub fn move_to(&mut self, index: usize, select: bool) {
        self.head = self.boundary(index);
        if !select {
            self.anchor = self.head;
        }
        self.typing = false;
    }

    /// Selects from `anchor` to `head`.
    pub fn select(&mut self, anchor: usize, head: usize) {
        self.anchor = self.boundary(anchor);
        self.head = self.boundary(head);
        self.typing = false;
    }

    pub fn select_all(&mut self) {
        self.select(0, self.text.len());
    }

    /// Selects the word at `index`, or the blanks or the marks there.
    pub fn select_word_at(&mut self, index: usize) {
        let index = self.boundary(index);
        let kind = |character: char| {
            if character.is_alphanumeric() || character == '_' {
                0
            } else if character.is_whitespace() {
                1
            } else {
                2
            }
        };
        let Some(here) = self.text[index..]
            .chars()
            .next()
            .or_else(|| self.text[..index].chars().next_back())
            .map(kind)
        else {
            return;
        };
        let start = self.text[..index]
            .char_indices()
            .rev()
            .take_while(|(_, character)| kind(*character) == here)
            .last()
            .map_or(index, |(at, _)| at);
        let end = self.text[index..]
            .char_indices()
            .find(|(_, character)| kind(*character) != here)
            .map_or(self.text.len(), |(at, _)| index + at);
        self.select(start, end);
    }

    pub fn move_left(&mut self, select: bool) {
        let to = match self.selection() {
            // Without Shift, a selection is left at its start.
            range if !select && !range.is_empty() => range.start,
            _ => self.before(self.head),
        };
        self.move_to(to, select);
    }

    pub fn move_right(&mut self, select: bool) {
        let to = match self.selection() {
            range if !select && !range.is_empty() => range.end,
            _ => self.after(self.head),
        };
        self.move_to(to, select);
    }

    pub fn move_word_left(&mut self, select: bool) {
        self.move_to(self.word_left(self.head), select);
    }

    pub fn move_word_right(&mut self, select: bool) {
        self.move_to(self.word_right(self.head), select);
    }

    /// To the start of the line the caret is in, as the text has lines:
    /// not of the row it is drawn in.
    pub fn move_to_line_start(&mut self, select: bool) {
        self.move_to(self.line_of(self.head).start, select);
    }

    pub fn move_to_line_end(&mut self, select: bool) {
        self.move_to(self.line_of(self.head).end, select);
    }

    pub fn move_to_start(&mut self, select: bool) {
        self.move_to(0, select);
    }

    pub fn move_to_end(&mut self, select: bool) {
        self.move_to(self.text.len(), select);
    }

    /// The line `index` is in, without the break that ends it.
    pub fn line_of(&self, index: usize) -> Range<usize> {
        let index = self.boundary(index);
        let start = self.text[..index].rfind('\n').map_or(0, |at| at + 1);
        let end = self.text[index..]
            .find('\n')
            .map_or(self.text.len(), |at| index + at);
        start..end
    }

    // ---- Counting as the system does ----

    /// `index` as the system counts it, in UTF-16 units.
    pub fn to_utf16(&self, index: usize) -> usize {
        self.text[..self.boundary(index)].encode_utf16().count()
    }

    /// The byte at `units` UTF-16 units, on a character boundary.
    pub fn from_utf16(&self, units: usize) -> usize {
        let mut seen = 0;
        for (index, character) in self.text.char_indices() {
            if seen >= units {
                return index;
            }
            seen += character.len_utf16();
        }
        self.text.len()
    }

    // ---- Places ----

    /// `index`, or the character boundary before it, inside the text.
    fn boundary(&self, index: usize) -> usize {
        let mut index = index.min(self.text.len());
        while !self.text.is_char_boundary(index) {
            index -= 1;
        }
        index
    }

    fn before(&self, index: usize) -> usize {
        self.text[..index]
            .char_indices()
            .next_back()
            .map_or(0, |(at, _)| at)
    }

    fn after(&self, index: usize) -> usize {
        self.text[index..]
            .chars()
            .next()
            .map_or(index, |character| index + character.len_utf8())
    }

    fn word_left(&self, index: usize) -> usize {
        let is_word = |character: char| character.is_alphanumeric() || character == '_';
        let mut at = index;
        let mut in_word = false;
        for (start, character) in self.text[..index].char_indices().rev() {
            if is_word(character) {
                in_word = true;
            } else if in_word {
                break;
            }
            at = start;
        }
        at
    }

    fn word_right(&self, index: usize) -> usize {
        let is_word = |character: char| character.is_alphanumeric() || character == '_';
        let mut in_word = false;
        for (start, character) in self.text[index..].char_indices() {
            if is_word(character) {
                in_word = true;
            } else if in_word {
                return index + start;
            }
        }
        self.text.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(text: &str) -> TextArea {
        let mut area = TextArea::default();
        area.insert(text);
        area
    }

    #[test]
    fn a_text_given_has_nothing_to_undo() {
        let mut area = TextArea::with_text("# Заголовок");
        assert_eq!(area.head(), "# Заголовок".len());
        area.undo();
        assert_eq!(area.text(), "# Заголовок");
        area.insert("!");
        area.undo();
        assert_eq!(area.text(), "# Заголовок");
    }

    #[test]
    fn typing_replaces_what_is_selected() {
        let mut area = area("hello world");
        assert_eq!(area.head(), 11);
        area.select(0, 5);
        assert_eq!(area.selected_text(), "hello");
        area.insert("bye");
        assert_eq!(area.text(), "bye world");
        assert_eq!(area.selection(), 3..3);
        area.insert("\n");
        assert_eq!(area.text(), "bye\n world");
    }

    #[test]
    fn deleting_takes_whole_characters_or_the_selection() {
        let mut area = area("añ😀b");
        area.move_left(false);
        area.backspace();
        assert_eq!(area.text(), "añb");
        area.backspace();
        assert_eq!(area.text(), "ab");
        area.move_to_start(false);
        area.backspace();
        area.delete();
        assert_eq!(area.text(), "b");
        area.select_all();
        area.delete();
        assert!(area.is_empty());
        area.delete();
        area.backspace();

        let mut area = self::area("one two_three  ");
        area.delete_word_left();
        assert_eq!(area.text(), "one ");
        area.delete_word_left();
        assert_eq!(area.text(), "");

        let mut area = self::area("one two_three  four");
        area.move_to_start(false);
        area.delete_word_right();
        assert_eq!(area.text(), " two_three  four");
        area.delete_word_right();
        assert_eq!(area.text(), "  four");
        area.undo();
        assert_eq!(area.text(), " two_three  four");
    }

    #[test]
    fn the_caret_moves_by_characters_words_and_lines() {
        let mut area = area("first line\nsecond one");
        area.move_to_line_start(false);
        assert_eq!(area.head(), 11);
        area.move_left(false);
        assert_eq!(area.head(), 10);
        area.move_to_line_start(false);
        assert_eq!(area.head(), 0);
        area.move_word_right(false);
        assert_eq!(area.head(), 5);
        area.move_word_right(true);
        assert_eq!(area.selected_text(), " line");
        assert!(!area.is_reversed());
        // Without Shift a selection is left at the end asked for.
        area.move_left(false);
        assert_eq!(area.selection(), 5..5);
        area.move_to_line_end(false);
        assert_eq!(area.head(), 10);
        area.move_to_end(true);
        assert_eq!(area.selected_text(), "\nsecond one");
        area.move_word_left(false);
        assert_eq!(area.head(), 18);
        area.move_to_start(true);
        assert!(area.is_reversed());
        assert_eq!(area.line_of(13), 11..21);
        // Never between the bytes of a character, never past the end.
        let mut area = self::area("é");
        area.move_to(1, false);
        assert_eq!(area.head(), 0);
        area.move_to(99, false);
        assert_eq!(area.head(), 2);
    }

    #[test]
    fn a_word_is_selected_where_it_is_clicked() {
        let mut area = area("let snake_case = 1;");
        area.select_word_at(6);
        assert_eq!(area.selected_text(), "snake_case");
        area.select_word_at(4);
        assert_eq!(area.selected_text(), "snake_case");
        area.select_word_at(3);
        assert_eq!(area.selected_text(), " ");
        area.select_word_at(19);
        assert_eq!(area.selected_text(), ";");
        TextArea::default().select_word_at(0);
    }

    #[test]
    fn undo_and_redo() {
        let mut area = TextArea::default();
        for character in ["h", "i"] {
            area.insert(character);
        }
        area.insert(" there");
        area.select(0, 2);
        area.insert("yo");
        assert_eq!(area.text(), "yo there");
        area.undo();
        assert_eq!(area.text(), "hi there");
        assert_eq!(area.selected_text(), "hi");
        area.undo();
        // Typed one after the other, undone together.
        assert_eq!(area.text(), "hi");
        area.undo();
        assert_eq!(area.text(), "");
        area.undo();
        area.redo();
        assert_eq!(area.text(), "hi");
        area.redo();
        area.redo();
        assert_eq!(area.text(), "yo there");
        area.redo();
        // Something typed after going back leaves nothing to go forward to.
        area.undo();
        assert_eq!(area.selected_text(), "hi");
        area.insert("!");
        area.redo();
        assert_eq!(area.text(), "! there");
    }

    #[test]
    fn taking_the_text_leaves_nothing() {
        let mut area = area("send me");
        assert_eq!(area.take(), "send me");
        assert!(area.is_empty());
        assert_eq!(area.selection(), 0..0);
        area.undo();
        assert!(area.is_empty());
    }

    #[test]
    fn places_are_counted_as_the_system_counts() {
        // "é" is 2 bytes and 1 unit; "😀" is 4 bytes and 2 units.
        let area = area("aé😀b");
        for (bytes, units) in [(0, 0), (1, 1), (3, 2), (7, 4), (8, 5)] {
            assert_eq!(area.to_utf16(bytes), units, "{bytes} bytes");
            assert_eq!(area.from_utf16(units), bytes, "{units} units");
        }
        assert_eq!(area.from_utf16(99), 8);
        assert_eq!(area.from_utf16(3), 7);
    }
}
