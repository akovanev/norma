//! How a line of the buffer is drawn: the font, the sizes, tabs as spaces,
//! overlong lines cut off, and converting between places in the text and
//! places on screen.

use std::{
    ops::{Range, RangeInclusive},
    sync::atomic::{AtomicU32, Ordering},
};

use gpui::{
    AnyElement, App, Bounds, Entity, HighlightStyle, Pixels, Point, ShapedLine, SharedString,
    TextRun, UniformListDecoration, Window, div, font, prelude::*, px,
};

use super::{Editor, PaneId};

use crate::{
    model::{
        buffer::{MAX_LINE_CHARS, TAB_WIDTH},
        settings::{DEFAULT_FONT_SIZE, FONT_SIZES},
        syntax::Token,
    },
    ui::theme::{syntax_color, theme},
};

/// Height of the row of tabs.
pub(super) const HEADER_HEIGHT: f32 = 30.;
/// Height of the strip of notes under the text.
pub(super) const NOTES_HEIGHT: f32 = 22.;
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

/// The size of the code font the user chose (Settings), as the bits of an
/// `f32`. One for the whole app, read as things are drawn, as the colours
/// are: drawing the windows again after a change is all it takes.
static CHOSEN_FONT_SIZE: AtomicU32 = AtomicU32::new((DEFAULT_FONT_SIZE as f32).to_bits());

/// Sets the size the code font is chosen to be. The windows have to be
/// drawn again to show it. Kept to the sizes there are to choose from.
pub(crate) fn set_font_size(size: f32) {
    let size = size.clamp(*FONT_SIZES.start() as f32, *FONT_SIZES.end() as f32);
    CHOSEN_FONT_SIZE.store(size.to_bits(), Ordering::Relaxed);
}

/// How much larger than chosen the code font is drawn, in percent: View →
/// Zoom In and Zoom Out, Cmd/Ctrl and the wheel. For the whole app, as the
/// size is, and only while it runs: it is not written to the settings.
static ZOOM: AtomicU32 = AtomicU32::new(100);
/// What one step of zooming changes, in percent.
pub(crate) const ZOOM_STEP: u32 = 10;
/// How far the zoom goes either way, in percent.
pub(crate) const ZOOM_RANGE: RangeInclusive<u32> = 50..=300;
/// No zoom makes the text smaller than this, whatever size was chosen.
const MIN_ZOOMED_SIZE: f32 = 6.;

/// The zoom in use, in percent; 100 is the size chosen.
pub(crate) fn zoom() -> u32 {
    ZOOM.load(Ordering::Relaxed)
}

/// Zooms by `steps` steps (fewer than none makes the text smaller), within
/// [`ZOOM_RANGE`], and never so far out that the text is smaller than
/// [`MIN_ZOOMED_SIZE`]. Returns whether that changed anything; the
/// windows have to be drawn again to show it.
pub(crate) fn zoom_by(steps: i32) -> bool {
    let chosen = chosen_font_size();
    let mut zoom = zoom();
    for _ in 0..steps.unsigned_abs() {
        let next = if steps > 0 {
            zoom + ZOOM_STEP
        } else {
            zoom.saturating_sub(ZOOM_STEP)
        };
        let readable = steps > 0 || chosen * next as f32 / 100. >= MIN_ZOOMED_SIZE;
        if !ZOOM_RANGE.contains(&next) || !readable {
            break;
        }
        zoom = next;
    }
    set_zoom(zoom)
}

/// Sets the zoom to `percent`, within [`ZOOM_RANGE`]. Returns whether
/// that changed it.
pub(crate) fn set_zoom(percent: u32) -> bool {
    let percent = percent.clamp(*ZOOM_RANGE.start(), *ZOOM_RANGE.end());
    ZOOM.swap(percent, Ordering::Relaxed) != percent
}

fn chosen_font_size() -> f32 {
    f32::from_bits(CHOSEN_FONT_SIZE.load(Ordering::Relaxed))
}

/// The size the text of files, comparisons and terminals is drawn at: the
/// size chosen, zoomed. Everything that depends on it goes through here,
/// [`line_height`] and [`char_width`].
pub(crate) fn font_size() -> f32 {
    let chosen = chosen_font_size();
    let zoomed = chosen * zoom() as f32 / 100.;
    // A size chosen smaller after zooming out may go under the least.
    if zoom() < 100 {
        zoomed.max(MIN_ZOOMED_SIZE.min(chosen))
    } else {
        zoomed
    }
}

/// Height of a row of text at the size in use.
pub(crate) fn line_height() -> f32 {
    line_height_at(font_size())
}

/// Width of one character of the code font at the size in use, rounded
/// up: no character is drawn wider for each of its bytes.
pub(crate) fn char_width() -> f32 {
    char_width_at(font_size())
}

/// 20 at 13, which is what the rows were before the size could change.
fn line_height_at(size: f32) -> f32 {
    // Multiplied first, so that 13 gives 20 exactly.
    (size * 20. / 13.).round()
}

/// 8 at 13: Menlo's characters are 0.602 of the size wide, Consolas's
/// 0.55, and 8/13 is more than either.
fn char_width_at(size: f32) -> f32 {
    (size * 8. / 13.).ceil()
}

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
    px(digits as f32 * char_width() + 28.)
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
        .shape_line(text, px(font_size()), &[run], None)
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
            .text_size(px(font_size()))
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
    fn the_default_size_keeps_the_rows_as_they_were() {
        assert_eq!(line_height_at(13.), 20.);
        assert_eq!(char_width_at(13.), 8.);
        // Larger, and never narrower than Menlo's characters.
        for size in FONT_SIZES {
            let size = size as f32;
            assert!(char_width_at(size) >= size * 0.602, "{size}");
            assert!(line_height_at(size) > size, "{size}");
        }
        assert_eq!(line_height_at(26.), 40.);
        assert_eq!(char_width_at(26.), 16.);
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
