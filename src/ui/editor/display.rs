//! How a line of the buffer is drawn: the font, the sizes, tabs as spaces,
//! overlong lines cut off, and converting between places in the text and
//! places on screen.

use std::ops::Range;

use gpui::{
    AnyElement, App, Bounds, Entity, HighlightStyle, Pixels, Point, ShapedLine, SharedString,
    TextRun, UniformListDecoration, Window, div, font, prelude::*, px,
};

use super::{Editor, PaneId};

use crate::{
    model::{
        buffer::{MAX_LINE_CHARS, TAB_WIDTH},
        syntax::Token,
    },
    ui::theme::{syntax_color, theme},
};

/// Height of the row of tabs.
pub(super) const HEADER_HEIGHT: f32 = 30.;
/// Height of the strip of notes under the text.
pub(super) const NOTES_HEIGHT: f32 = 22.;
pub(crate) const LINE_HEIGHT: f32 = 20.;
pub(crate) const FONT_SIZE: f32 = 13.;
/// Width of the strip at the right of the gutter, between the line numbers
/// and the text, where the mark that folds a line is drawn and clicked.
pub(super) const FOLD_MARK_WIDTH: f32 = 16.;
/// The strip that marks a changed line is in that strip too, at its left
/// edge, beside the mark that folds: the gutter is no wider for it.
const CHANGE_MARK_LEFT: f32 = 1.;
const CHANGE_MARK_WIDTH: f32 = 3.;
/// The nick that marks where lines are gone.
const DELETED_MARK_WIDTH: f32 = 7.;
const DELETED_MARK_HEIGHT: f32 = 4.;
/// Width of one character of the code font at [`FONT_SIZE`], rounded up.
pub(super) const CHAR_WIDTH: f32 = 8.;

pub(crate) const CODE_FONT: &str = if cfg!(target_os = "macos") {
    "Menlo"
} else if cfg!(target_os = "windows") {
    "Consolas"
} else {
    "monospace"
};

/// Width of the line-number gutter for a file of `line_count` lines.
pub(super) fn gutter_width(line_count: usize) -> Pixels {
    let digits = line_count.to_string().len();
    px(digits as f32 * CHAR_WIDTH + 28.)
}

/// Lays out a line as it is drawn, to convert between characters and
/// horizontal positions.
pub(super) fn shape(text: SharedString, window: &mut Window) -> ShapedLine {
    let run = TextRun {
        len: text.len(),
        font: font(CODE_FONT),
        color: theme().text,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    window
        .text_system()
        .shape_line(text, px(FONT_SIZE), &[run], None)
}

/// What the gutter shows beside a row.
pub(super) struct RowMark {
    /// The number of the line, from 1; `None` for a row that carries a
    /// line on.
    pub number: Option<usize>,
    /// Whether what follows the line is folded away under it; `None` for
    /// a line with nothing to fold.
    pub folded: Option<bool>,
    /// The line differs from what git has staged, or a line folded away
    /// under it does.
    pub changed: bool,
    /// Lines that git has are gone from right above this row.
    pub deleted_above: bool,
    /// Lines that git has are gone from right under this row: from the
    /// end of the file, or from among the lines folded away under it.
    pub deleted_below: bool,
}

/// The line numbers, the marks that fold and the marks for lines that are
/// changed. Drawn over the left edge of the list instead of inside its
/// rows, so they stay in place when the text is scrolled sideways.
pub(super) struct Gutter {
    pub width: Pixels,
    pub editor: Entity<Editor>,
    /// The pane whose file the numbers are for.
    pub pane: PaneId,
}

impl UniformListDecoration for Gutter {
    fn compute(
        &self,
        visible_range: Range<usize>,
        bounds: Bounds<Pixels>,
        scroll_offset: Point<Pixels>,
        item_height: Pixels,
        _item_count: usize,
        _window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let theme = theme();
        let marks = self
            .editor
            .read(cx)
            .row_marks(self.pane, visible_range.clone());
        // `bounds` moves with the scrolled content; undo that to stay put.
        div()
            .absolute()
            .left(-scroll_offset.x)
            .top(-scroll_offset.y)
            .w(self.width)
            .h(bounds.size.height)
            .overflow_hidden()
            .bg(theme.background)
            .font_family(CODE_FONT)
            .text_size(px(FONT_SIZE))
            .text_color(theme.text_muted)
            .children(visible_range.zip(marks).map(|(row, mark)| {
                // What follows the line can be folded away under it, or
                // is. The hand shows that the mark can be clicked; the
                // click itself is taken by where it is (`fold_mark_at`).
                let fold = mark.folded.map(|folded| {
                    div()
                        .absolute()
                        .top_0()
                        .right_0()
                        .w(px(FOLD_MARK_WIDTH))
                        .h_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(11.))
                        .cursor_pointer()
                        .when(folded, |mark| mark.text_color(theme.text))
                        .child(if folded { "▸" } else { "▾" })
                });
                // A strip down the row of a line that is changed, between
                // the number and the mark that folds.
                let changed = mark.changed.then(|| {
                    div()
                        .absolute()
                        .top_0()
                        .right(px(FOLD_MARK_WIDTH - CHANGE_MARK_LEFT - CHANGE_MARK_WIDTH))
                        .w(px(CHANGE_MARK_WIDTH))
                        .h_full()
                        .bg(theme.line_changed)
                });
                // Where lines are gone, a nick on the line between rows.
                let deleted = |below: bool| {
                    let nick = div()
                        .absolute()
                        .right(px(FOLD_MARK_WIDTH - CHANGE_MARK_LEFT - DELETED_MARK_WIDTH))
                        .w(px(DELETED_MARK_WIDTH))
                        .h(px(DELETED_MARK_HEIGHT))
                        .bg(theme.lines_deleted);
                    if below {
                        nick.bottom(px(-DELETED_MARK_HEIGHT / 2.))
                    } else if row == 0 {
                        // Nothing above the first row to draw half of it
                        // on.
                        nick.top_0()
                    } else {
                        nick.top(px(-DELETED_MARK_HEIGHT / 2.))
                    }
                };
                div()
                    .absolute()
                    .top(item_height * row as f32 + scroll_offset.y)
                    .h(item_height)
                    .w_full()
                    .pr(px(FOLD_MARK_WIDTH))
                    .flex()
                    .items_center()
                    .justify_end()
                    .children(mark.number.map(|number| number.to_string()))
                    .children(fold)
                    .children(changed)
                    .children(mark.deleted_above.then(|| deleted(false)))
                    .children(mark.deleted_below.then(|| deleted(true)))
            }))
            .into_any_element()
    }
}

/// Byte offset in `line` where it is cut off for display, if it is too long.
fn cut_offset(line: &str) -> Option<usize> {
    // Counting characters is only needed for lines long enough to be cut.
    if line.len() <= MAX_LINE_CHARS {
        return None;
    }
    line.char_indices()
        .nth(MAX_LINE_CHARS)
        .map(|(index, _)| index)
}

/// A line as it is drawn: tabs become spaces and overlong lines are cut.
pub(super) fn display_text(line: &str) -> SharedString {
    let cut = cut_offset(line);
    let visible = &line[..cut.unwrap_or(line.len())];
    let mut text = if visible.contains('\t') {
        visible.replace('\t', &" ".repeat(TAB_WIDTH))
    } else {
        visible.to_string()
    };
    if cut.is_some() {
        text.push('…');
    }
    text.into()
}

/// Converts a byte offset in `line` to the matching byte offset in
/// [`display_text`] of that line.
pub(super) fn display_offset(line: &str, offset: usize) -> usize {
    let cut = cut_offset(line);
    let visible_end = cut.unwrap_or(line.len());
    let tabs = line[..offset.min(visible_end)].matches('\t').count();
    let display = offset.min(visible_end) + tabs * (TAB_WIDTH - 1);
    if cut.is_some() && offset == line.len() {
        // The end of a cut line is after the "…" that stands for the rest.
        display + '…'.len_utf8()
    } else {
        display
    }
}

/// The colours of `line` as it is drawn: each of `tokens`, which are in
/// order, as a range of [`display_text`] of the line.
pub(super) fn display_colors(line: &str, tokens: &[Token]) -> Vec<(Range<usize>, HighlightStyle)> {
    let visible_end = cut_offset(line).unwrap_or(line.len());
    let has_tabs = line.contains('\t');
    // How much further along a place is drawn than it is in the line, for
    // the tabs before it; counted as the tokens go by.
    let mut counted_to = 0;
    let mut shift = 0;
    let mut shown = |offset: usize| {
        if has_tabs {
            let tabs = line.as_bytes()[counted_to..offset]
                .iter()
                .filter(|byte| **byte == b'\t')
                .count();
            shift += tabs * (TAB_WIDTH - 1);
            counted_to = offset;
        }
        offset + shift
    };
    let mut colors = Vec::with_capacity(tokens.len());
    for token in tokens {
        if token.range.start >= visible_end {
            break;
        }
        let start = shown(token.range.start);
        let end = shown(token.range.end.min(visible_end));
        colors.push((start..end, syntax_color(token.kind).into()));
    }
    colors
}

/// Converts a byte offset in [`display_text`] of `line` to the matching byte
/// offset in `line`. An offset inside the spaces of a tab goes to the nearer
/// side of the tab.
pub(super) fn source_offset(line: &str, display: usize) -> usize {
    let cut = cut_offset(line);
    let visible_end = cut.unwrap_or(line.len());
    let mut shown = 0;
    for (index, character) in line[..visible_end].char_indices() {
        let width = if character == '\t' {
            TAB_WIDTH
        } else {
            character.len_utf8()
        };
        if display < shown + width {
            let nearer_end = character == '\t' && display - shown > TAB_WIDTH / 2;
            return if nearer_end { index + 1 } else { index };
        }
        shown += width;
    }
    // Past what is shown: on the "…" of a cut line that is the cut itself,
    // and after it the real end of the line.
    if cut.is_some() && display > shown {
        line.len()
    } else {
        visible_end
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offsets_convert_between_a_line_and_how_it_is_drawn() {
        // "\tab\té" is drawn as "    ab    é".
        let line = "\tab\té";
        assert_eq!(display_text(line).as_ref(), "    ab    é");
        let pairs = [(0, 0), (1, 4), (2, 5), (3, 6), (4, 10), (6, 12)];
        for (source, display) in pairs {
            assert_eq!(display_offset(line, source), display, "source {source}");
            assert_eq!(source_offset(line, display), source, "display {display}");
        }
        // Inside a tab: the nearer side wins.
        assert_eq!(source_offset(line, 1), 0);
        assert_eq!(source_offset(line, 2), 0);
        assert_eq!(source_offset(line, 3), 1);
        // Past the end.
        assert_eq!(source_offset(line, 99), line.len());
    }

    #[test]
    fn offsets_in_a_cut_line_stay_on_character_boundaries() {
        let line = "é".repeat(MAX_LINE_CHARS + 5);
        let cut = MAX_LINE_CHARS * 2;
        let shown = display_text(&line);
        // The end of the line is after the "…".
        assert_eq!(display_offset(&line, line.len()), shown.len());
        assert_eq!(source_offset(&line, shown.len()), line.len());
        // Anything in the hidden part is drawn at the cut.
        assert_eq!(display_offset(&line, cut + 2), cut);
        assert_eq!(source_offset(&line, cut), cut);
        assert_eq!(source_offset(&line, 3), 2);
    }

    #[test]
    fn colors_land_on_the_text_as_it_is_drawn() {
        use crate::model::syntax::TokenKind;
        // Drawn as "    é = 1    # ü".
        let line = "\té = 1\t# ü";
        let token = |range, kind| Token { range, kind };
        let tokens = [
            token(1..3, TokenKind::Variable),
            token(6..7, TokenKind::Number),
            token(8..line.len(), TokenKind::Comment),
        ];
        let ranges: Vec<Range<usize>> = display_colors(line, &tokens)
            .into_iter()
            .map(|(range, _)| range)
            .collect();
        let shown = display_text(line);
        assert_eq!(ranges, [4..6, 9..10, 14..shown.len()]);
        for (token, range) in tokens.iter().zip(&ranges) {
            assert_eq!(range.start, display_offset(line, token.range.start));
            assert_eq!(range.end, display_offset(line, token.range.end));
            assert!(shown.is_char_boundary(range.start) && shown.is_char_boundary(range.end));
        }

        // A token that runs past where a long line is cut stops at the cut,
        // and those after it are dropped.
        let long = "é".repeat(MAX_LINE_CHARS + 5);
        let cut = MAX_LINE_CHARS * 2;
        let tokens = [
            token(0..cut + 4, TokenKind::String),
            token(cut + 4..long.len(), TokenKind::Comment),
        ];
        let ranges: Vec<Range<usize>> = display_colors(&long, &tokens)
            .into_iter()
            .map(|(range, _)| range)
            .collect();
        assert_eq!(ranges, vec![0..cut]);
    }

    #[test]
    fn tabs_are_drawn_as_spaces() {
        assert_eq!(display_text("\tlet x;").as_ref(), "    let x;");
    }

    #[test]
    fn overlong_lines_are_cut() {
        let line = "é".repeat(MAX_LINE_CHARS + 5);
        let shown = display_text(&line);
        assert_eq!(shown.chars().count(), MAX_LINE_CHARS + 1);
        assert!(shown.ends_with('…'));
    }
}
