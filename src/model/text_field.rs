//! The text of a single-line input and the caret in it. Knows nothing about
//! the UI.

/// A line of text being typed, with a caret between two characters.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TextField {
    text: String,
    /// Byte offset of the caret in `text`, on a character boundary.
    caret: usize,
}

impl TextField {
    /// A field holding `text`, with the caret at the end.
    pub fn new(text: &str) -> Self {
        Self {
            text: text.to_string(),
            caret: text.len(),
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// The text before and after the caret.
    pub fn around_caret(&self) -> (&str, &str) {
        self.text.split_at(self.caret)
    }

    /// Types `text` at the caret.
    pub fn insert(&mut self, text: &str) {
        self.text.insert_str(self.caret, text);
        self.caret += text.len();
    }

    /// Deletes the character before the caret.
    pub fn backspace(&mut self) {
        let before = self.previous_boundary();
        self.text.replace_range(before..self.caret, "");
        self.caret = before;
    }

    /// Deletes the character after the caret.
    pub fn delete(&mut self) {
        let after = self.next_boundary();
        self.text.replace_range(self.caret..after, "");
    }

    pub fn move_left(&mut self) {
        self.caret = self.previous_boundary();
    }

    pub fn move_right(&mut self) {
        self.caret = self.next_boundary();
    }

    pub fn move_to_start(&mut self) {
        self.caret = 0;
    }

    pub fn move_to_end(&mut self) {
        self.caret = self.text.len();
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
}
