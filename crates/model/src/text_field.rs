//! The text of a single-line input, the caret in it and what is selected.
//! Knows nothing about the UI.

use std::ops::Range;

use crate::buffer::{CharKind, char_kind};

/// A line of text being typed, with a caret between two characters and,
/// when something is selected, the other end of the selection.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TextField {
    text: String,
    /// Byte offset of the caret in `text`, on a character boundary.
    caret: usize,
    /// Byte offset of the end of the selection that stays put, on a
    /// character boundary; where the caret is when nothing is selected.
    anchor: usize,
}

impl TextField {
    /// A field holding `text`, with the caret at the end.
    pub fn new(text: &str) -> Self {
        Self {
            text: text.to_string(),
            caret: text.len(),
            anchor: text.len(),
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// The text before and after the caret.
    pub fn around_caret(&self) -> (&str, &str) {
        self.text.split_at(self.caret)
    }

    /// Byte offset of the caret.
    pub fn caret(&self) -> usize {
        self.caret
    }

    /// What is selected, as bytes of the text; empty at the caret when
    /// nothing is.
    pub fn selection(&self) -> Range<usize> {
        self.caret.min(self.anchor)..self.caret.max(self.anchor)
    }

    pub fn has_selection(&self) -> bool {
        self.caret != self.anchor
    }

    /// The text that is selected; empty when nothing is.
    pub fn selected_text(&self) -> &str {
        &self.text[self.selection()]
    }

    /// Types `text` at the caret, in place of what is selected.
    pub fn insert(&mut self, text: &str) {
        let selection = self.selection();
        self.text.replace_range(selection.clone(), text);
        self.caret = selection.start + text.len();
        self.anchor = self.caret;
    }

    /// Deletes what is selected, or the character before the caret.
    pub fn backspace(&mut self) {
        if self.delete_selection() {
            return;
        }
        let before = self.previous_boundary();
        self.text.replace_range(before..self.caret, "");
        self.caret = before;
        self.anchor = before;
    }

    /// Deletes what is selected, or the character after the caret.
    pub fn delete(&mut self) {
        if self.delete_selection() {
            return;
        }
        let after = self.next_boundary();
        self.text.replace_range(self.caret..after, "");
    }

    /// Deletes what is selected. Whether anything was.
    pub fn delete_selection(&mut self) -> bool {
        if !self.has_selection() {
            return false;
        }
        self.insert("");
        true
    }

    /// One character to the left, or to the start of what is selected.
    pub fn move_left(&mut self) {
        self.caret = if self.has_selection() {
            self.selection().start
        } else {
            self.previous_boundary()
        };
        self.anchor = self.caret;
    }

    /// One character to the right, or to the end of what is selected.
    pub fn move_right(&mut self) {
        self.caret = if self.has_selection() {
            self.selection().end
        } else {
            self.next_boundary()
        };
        self.anchor = self.caret;
    }

    pub fn move_to_start(&mut self) {
        self.caret = 0;
        self.anchor = 0;
    }

    pub fn move_to_end(&mut self) {
        self.caret = self.text.len();
        self.anchor = self.caret;
    }

    /// Moves the caret one character to the left; the other end of the
    /// selection stays.
    pub fn select_left(&mut self) {
        self.caret = self.previous_boundary();
    }

    /// Moves the caret one character to the right; the other end of the
    /// selection stays.
    pub fn select_right(&mut self) {
        self.caret = self.next_boundary();
    }

    /// Selects from the other end of the selection to the start.
    pub fn select_to_start(&mut self) {
        self.caret = 0;
    }

    /// Selects from the other end of the selection to the end.
    pub fn select_to_end(&mut self) {
        self.caret = self.text.len();
    }

    /// Puts the caret at `offset`, a byte of the text, with nothing
    /// selected. An offset past the end or inside a character is brought
    /// back to the boundary before it.
    pub fn set_caret(&mut self, offset: usize) {
        self.caret = self.boundary_at(offset);
        self.anchor = self.caret;
    }

    /// Moves the caret to `offset`, as [`Self::set_caret`] does, leaving
    /// the other end of the selection where it is.
    pub fn select_to(&mut self, offset: usize) {
        self.caret = self.boundary_at(offset);
    }

    pub fn select_all(&mut self) {
        self.anchor = 0;
        self.caret = self.text.len();
    }

    /// Selects the word at `offset`, as a double click does: a run of
    /// letters, digits and `_`, or of spaces, or of anything else, as
    /// `Buffer::word_at` has it. Between a word and something else, the
    /// word.
    pub fn select_word_at(&mut self, offset: usize) {
        let offset = self.boundary_at(offset);
        let (before, after) = self.text.split_at(offset);
        let next = after.chars().next().map(char_kind);
        let previous = before.chars().next_back().map(char_kind);
        let kind = match (previous, next) {
            (Some(CharKind::Word), Some(next)) if next != CharKind::Word => CharKind::Word,
            (_, Some(next)) => next,
            (Some(previous), None) => previous,
            (None, None) => return,
        };
        let start = before.trim_end_matches(|character| char_kind(character) == kind);
        let end = after.trim_start_matches(|character| char_kind(character) == kind);
        self.anchor = start.len();
        self.caret = self.text.len() - end.len();
    }

    /// The character boundary at `offset` or, if there is none, before it.
    fn boundary_at(&self, offset: usize) -> usize {
        let mut offset = offset.min(self.text.len());
        while !self.text.is_char_boundary(offset) {
            offset -= 1;
        }
        offset
    }

    fn previous_boundary(&self) -> usize {
        self.text[..self.caret]
            .char_indices()
            .next_back()
            .map_or(0, |(index, _)| index)
    }

    fn next_boundary(&self) -> usize {
        self.text[self.caret..]
            .chars()
            .next()
            .map_or(self.caret, |character| self.caret + character.len_utf8())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_goes_in_at_the_caret() {
        let mut field = TextField::new("mn.rs");
        field.move_to_start();
        field.move_right();
        field.insert("ai");
        assert_eq!(field.text(), "main.rs");
        assert_eq!(field.around_caret(), ("mai", "n.rs"));
    }

    #[test]
    fn deleting_takes_whole_characters() {
        let mut field = TextField::new("añb");
        field.move_left();
        field.backspace();
        assert_eq!(field.text(), "ab");
        field.move_to_start();
        field.delete();
        assert_eq!(field.text(), "b");
    }

    #[test]
    fn the_caret_stops_at_both_ends() {
        let mut field = TextField::new("é");
        field.move_right();
        field.delete();
        assert_eq!(field.around_caret(), ("é", ""));
        field.move_left();
        field.move_left();
        field.backspace();
        assert_eq!(field.around_caret(), ("", "é"));
        field.move_to_end();
        assert_eq!(field.around_caret(), ("é", ""));
    }

    #[test]
    fn shift_moves_select_and_plain_moves_collapse() {
        let mut field = TextField::new("wörld 😀");
        assert!(!field.has_selection());
        field.select_left();
        assert_eq!(field.selected_text(), "😀");
        field.select_left();
        field.select_left();
        assert_eq!(field.selected_text(), "d 😀");
        // Left goes to the start of what is selected, Right to its end.
        field.move_left();
        assert_eq!(field.around_caret(), ("wörl", "d 😀"));
        assert!(!field.has_selection());
        field.select_right();
        field.select_right();
        assert_eq!(field.selected_text(), "d ");
        field.move_right();
        assert_eq!(field.around_caret(), ("wörld ", "😀"));
        field.select_to_start();
        assert_eq!(field.selected_text(), "wörld ");
        assert_eq!(field.selection(), 0..7);
        field.select_to_end();
        assert_eq!(field.selected_text(), "😀");
        // The ends of the text stop a selection too.
        field.select_right();
        assert_eq!(field.selected_text(), "😀");
        field.move_to_start();
        field.select_left();
        assert!(!field.has_selection());
    }

    #[test]
    fn what_is_typed_or_deleted_takes_the_place_of_the_selection() {
        let mut field = TextField::new("wörld 😀");
        field.select_word_at(2);
        assert_eq!(field.selected_text(), "wörld");
        field.insert("héllo");
        assert_eq!(field.text(), "héllo 😀");
        assert_eq!(field.around_caret(), ("héllo", " 😀"));
        assert!(!field.has_selection());

        field.select_all();
        assert_eq!(field.selected_text(), "héllo 😀");
        field.backspace();
        assert_eq!(field.text(), "");
        assert_eq!(field.selection(), 0..0);

        let mut field = TextField::new("añb 😀 c");
        field.select_left();
        field.select_left();
        field.select_left();
        field.delete();
        assert_eq!(field.text(), "añb ");
        assert_eq!(field.around_caret(), ("añb ", ""));
        // With nothing selected they take one character, as before.
        field.backspace();
        assert_eq!(field.text(), "añb");
        assert!(!field.delete_selection());
        field.select_left();
        assert!(field.delete_selection());
        assert_eq!(field.text(), "añ");
    }

    #[test]
    fn a_double_click_takes_the_word_under_it() {
        let text = "wörld_1 😀, ünï";
        let mut field = TextField::new(text);
        let word = |field: &mut TextField, offset: usize| {
            field.select_word_at(offset);
            field.selected_text().to_string()
        };
        assert_eq!(word(&mut field, 0), "wörld_1");
        assert_eq!(word(&mut field, 3), "wörld_1");
        // At the end of a word, the word, not the space after it.
        assert_eq!(word(&mut field, "wörld_1".len()), "wörld_1");
        assert_eq!(word(&mut field, "wörld_1 ".len()), "😀,");
        assert_eq!(word(&mut field, "wörld_1 😀,".len()), " ");
        assert_eq!(word(&mut field, text.len()), "ünï");
        assert_eq!(word(&mut field, text.len() + 10), "ünï");
        // Inside a character is the boundary before it.
        assert_eq!(word(&mut field, 2), "wörld_1");
        let mut empty = TextField::default();
        empty.select_word_at(0);
        assert_eq!(empty.selection(), 0..0);
    }

    #[test]
    fn a_place_from_the_mouse_is_brought_onto_a_boundary() {
        let text = "a😀é";
        let mut field = TextField::new(text);
        for offset in 0..text.len() + 3 {
            field.set_caret(offset);
            assert!(text.is_char_boundary(field.caret()), "{offset}");
            assert!(!field.has_selection());
            let (before, after) = field.around_caret();
            assert_eq!(format!("{before}{after}"), text);
        }
        field.set_caret(1);
        field.select_to(3);
        assert_eq!(field.selection(), 1..1);
        field.select_to(5);
        assert_eq!(field.selected_text(), "😀");
        field.select_to(99);
        assert_eq!(field.selected_text(), "😀é");
        // Backwards: the caret is at the start of what is selected.
        field.set_caret(text.len());
        field.select_to(1);
        assert_eq!(field.selected_text(), "😀é");
        assert_eq!(field.caret(), 1);
        assert_eq!(field.around_caret(), ("a", "😀é"));
    }
}
