//! Receives typed text from the system.
//!
//! Text does not arrive as key presses but through this interface, which is
//! what lets dead keys (`~`, `^` and the backtick on many keyboards) and
//! input methods for Chinese, Japanese and other languages work: they
//! compose text in several steps, replacing what they put in before.
//!
//! The system sees one line at a time, the one the caret is on, and counts
//! in UTF-16 units; the buffer counts in bytes.

use std::ops::Range;

use gpui::{
    Bounds, Context, EntityInputHandler, Pixels, Point, UTF16Selection, Window, point, px, size,
};

use super::{
    Editor, OpenFile, Tab,
    commands::position_at,
    display::{gutter_width, line_height},
    rows::row_top,
    shown_in,
};
use crate::model::buffer::{Position, Selection};

/// Converts a byte offset in `line` to an offset in UTF-16 units.
fn to_utf16(line: &str, offset: usize) -> usize {
    line[..offset.min(line.len())].encode_utf16().count()
}

/// Converts an offset in UTF-16 units to a byte offset in `line`, on a
/// character boundary.
fn from_utf16(line: &str, offset: usize) -> usize {
    let mut units = 0;
    for (index, character) in line.char_indices() {
        if units >= offset {
            return index;
        }
        units += character.len_utf16();
    }
    line.len()
}

impl Editor {
    /// The tab being shown and the text of the line the caret is on.
    fn caret_line(&self) -> Option<(&Tab, &str)> {
        let (tab, file) = self.shown()?;
        let buffer = file.buffer()?;
        let line = buffer.line(buffer.clamp(tab.selection.head).line);
        Some((tab, line))
    }

    /// The part of the caret's line that is selected, in bytes.
    fn selection_in_caret_line(&self) -> Option<Range<usize>> {
        let (tab, line) = self.caret_line()?;
        let selection = tab.selection;
        let head_line = selection.head.line;
        let start = selection.start();
        let end = selection.end();
        Some(
            if start.line == head_line {
                start.offset
            } else {
                0
            }..if end.line == head_line {
                end.offset
            } else {
                line.len()
            },
        )
    }

    /// What typed text replaces: the given range of the caret's line, or
    /// else the text being composed, or else the selection.
    fn range_to_replace(&self, range_utf16: Option<Range<usize>>) -> Option<(Position, Position)> {
        let (tab, line) = self.caret_line()?;
        let head_line = tab.selection.head.line;
        let in_line = range_utf16
            .map(|range| from_utf16(line, range.start)..from_utf16(line, range.end))
            .or(self.composing.clone());
        Some(match in_line {
            Some(range) => (
                Position::new(head_line, range.start),
                Position::new(head_line, range.end),
            ),
            None => (tab.selection.start(), tab.selection.end()),
        })
    }
}

impl EntityInputHandler for Editor {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        adjusted_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let (_, line) = self.caret_line()?;
        let range = from_utf16(line, range_utf16.start)..from_utf16(line, range_utf16.end);
        *adjusted_range = Some(to_utf16(line, range.start)..to_utf16(line, range.end));
        Some(line[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let (tab, line) = self.caret_line()?;
        let range = self.selection_in_caret_line()?;
        Some(UTF16Selection {
            range: to_utf16(line, range.start)..to_utf16(line, range.end),
            reversed: tab.selection.head < tab.selection.anchor,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        let (_, line) = self.caret_line()?;
        let range = self.composing.as_ref()?;
        Some(to_utf16(line, range.start)..to_utf16(line, range.end))
    }

    fn unmark_text(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {
        self.composing = None;
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((start, end)) = self.range_to_replace(range_utf16) else {
            return;
        };
        self.edit(window, cx, |buffer, _| buffer.replace(start, end, text));
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((start, end)) = self.range_to_replace(range_utf16) else {
            return;
        };
        self.edit(window, cx, |buffer, _| buffer.replace(start, end, new_text));

        // The text just put in is still being composed: the next step will
        // replace it. Composed text never has a line break in it.
        let Some((tab, file)) = shown_in(&mut self.panes, self.active_pane, &mut self.files) else {
            return;
        };
        if file
            .buffer()
            .is_none_or(|buffer| buffer.read_only().is_some())
        {
            return;
        }
        self.composing =
            (!new_text.is_empty()).then(|| start.offset..start.offset + new_text.len());
        let within =
            |offset: usize| Position::new(start.line, start.offset + from_utf16(new_text, offset));
        tab.selection = match new_selected_range_utf16 {
            Some(range) => Selection {
                anchor: within(range.start),
                head: within(range.end),
            },
            None => Selection::caret(within(usize::MAX)),
        };
        cx.notify();
    }

    /// Where on screen a range of the caret's line is, for the system to put
    /// its composition window next to.
    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        _element_bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let (tab, file) = shown_in(&mut self.panes, self.active_pane, &mut self.files)?;
        let buffer = file.buffer()?;
        tab.rows.refresh(buffer, cx);
        let head_line = buffer.clamp(tab.selection.head).line;
        let line = buffer.line(head_line);
        let (list, scrolled) = {
            let scroll = tab.scroll.0.borrow();
            (scroll.base_handle.bounds(), scroll.base_handle.offset())
        };
        let left = list.left() + scrolled.x + gutter_width(buffer.line_count());
        let place = |units: usize, window: &mut Window| {
            let position = Position::new(head_line, from_utf16(line, units));
            tab.rows.place_of(buffer, position, window, cx)
        };
        let (row, start) = place(range_utf16.start, window);
        let (end_row, end) = place(range_utf16.end, window);
        // A range that runs on to the next row is given as far as this one.
        let width = if end_row == row { end - start } else { px(0.) };
        Some(Bounds::new(
            point(left + start, list.top() + scrolled.y + row_top(row)),
            size(width, px(line_height())),
        ))
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<usize> {
        let (tab, file) = shown_in(&mut self.panes, self.active_pane, &mut self.files)?;
        let buffer = file.buffer()?;
        let position = position_at(tab, buffer, point, window, cx);
        let head_line = tab.selection.head.line;
        (position.line == head_line).then(|| to_utf16(buffer.line(head_line), position.offset))
    }

    fn accepts_text_input(&self, _window: &mut Window, _cx: &mut Context<Self>) -> bool {
        self.file()
            .and_then(OpenFile::buffer)
            .is_some_and(|buffer| buffer.read_only().is_none())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offsets_convert_between_bytes_and_utf16_units() {
        // "é" is 2 bytes and 1 unit; "😀" is 4 bytes and 2 units.
        let line = "aé😀b";
        for (bytes, units) in [(0, 0), (1, 1), (3, 2), (7, 4), (8, 5)] {
            assert_eq!(to_utf16(line, bytes), units, "{bytes} bytes");
            assert_eq!(from_utf16(line, units), bytes, "{units} units");
        }
        // Past the end, and inside a character that takes two units.
        assert_eq!(from_utf16(line, 99), line.len());
        assert_eq!(from_utf16(line, 3), 7);
    }
}
