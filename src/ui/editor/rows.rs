//! The rows a file is drawn in. Without word wrap a row is a line; with it,
//! a line too long for the pane takes several. A line that is folded away
//! under another takes none. Everything that converts between places in
//! the text and places on screen goes through here, so that it holds
//! whichever way the text is shown.

use std::ops::Range;

use gpui::{
    AnyElement, App, AvailableSpace, Bounds, Element, ElementId, Entity, GlobalElementId,
    InspectorElementId, LayoutId, LineFragment, Pixels, SharedString, Style, Window, font, px,
    relative, size,
};

use super::{
    Editor, PaneId,
    display::{
        CODE_FONT, char_width, display_offset, display_text, font_size, line_height, shape,
        source_offset,
    },
};
use crate::model::{
    buffer::{Buffer, Position, TAB_WIDTH},
    fold::Folds,
    wrap::{self, RowMap},
};

/// Room kept free to the right of the text.
pub(super) const RIGHT_MARGIN: f32 = 16.;

/// The rows of one tab's file.
#[derive(Default)]
pub(super) struct Rows {
    /// How wide a row may be; `None` when lines are not wrapped.
    width: Option<Pixels>,
    /// Which rows each line takes, when lines are wrapped or folded away.
    map: Option<RowMap>,
    /// The state of the text that `map` was made from.
    revision: Option<u64>,
    /// The lines with what follows them folded away.
    folds: Folds,
    /// The folds were changed since `map` was made.
    refolded: bool,
    /// The widest line that is in view, when the widest of all is folded
    /// away.
    widest: Option<usize>,
    /// The size of the font that the lines were wrapped at.
    wrapped_at: f32,
    /// The height of a row when they were last drawn; nothing before.
    drawn_at: f32,
}

impl Rows {
    /// The height of a row when they were last drawn, if they were, and
    /// remembers the height they are drawn at now.
    pub fn redrawn_at(&mut self, height: f32) -> Option<f32> {
        let before = std::mem::replace(&mut self.drawn_at, height);
        (before > 0.).then_some(before)
    }

    /// The height of a row when they were last drawn, if they were.
    pub fn drawn_height(&self) -> Option<f32> {
        (self.drawn_at > 0.).then_some(self.drawn_at)
    }

    /// Whether long lines are wrapped.
    pub fn wraps(&self) -> bool {
        self.width.is_some()
    }

    /// Sets how wide a row may be; `None` stops wrapping. Returns whether
    /// that is a change.
    pub fn set_width(&mut self, width: Option<Pixels>) -> bool {
        // No narrower than a few characters, or nothing would fit.
        let width = width.map(|width| width.max(px(char_width() * 8.)));
        let changed = self.width != width;
        if changed {
            self.width = width;
            self.forget();
        }
        changed
    }

    /// Drops what is known of the lines, to measure them again: the text
    /// is another text now. The lines that were folded still are, where
    /// there is still something under them.
    pub fn forget(&mut self) {
        self.map = None;
        self.revision = None;
    }

    /// Works out the rows again if the text or the folds have changed
    /// since they were. Nothing to do for text that is neither wrapped nor
    /// folded. Otherwise every line is looked at, but only those too long
    /// for a row are measured.
    pub fn refresh(&mut self, buffer: &Buffer, cx: &App) {
        let revision = buffer.revision();
        let changed = self.revision != Some(revision);
        // The folds move with the lines they are on.
        if changed
            && !self.folds.is_empty()
            && let Some(known) = self.revision
        {
            match buffer.line_edits_since(known) {
                Some(edits) => edits.for_each(|edit| self.folds.follow(edit)),
                // Too much has happened to tell where they went.
                None => {
                    self.folds.clear();
                }
            }
        }
        // A line takes other rows at another size.
        let resized = self.width.is_some() && self.wrapped_at != font_size();
        if !changed && !self.refolded && !resized {
            return;
        }
        self.wrapped_at = font_size();
        self.revision = Some(revision);
        self.refolded = false;
        self.widest = None;
        let hidden = self.folds.hidden(buffer);
        if self.width.is_none() && hidden.is_empty() {
            self.map = None;
            return;
        }
        let width = self.width;
        let mut hidden = hidden.into_iter().peekable();
        let mut breaks = Vec::new();
        let rows_of_lines = (0..buffer.line_count()).map(|index| {
            while hidden.peek().is_some_and(|range| range.end <= index) {
                hidden.next();
            }
            if hidden.peek().is_some_and(|range| range.contains(&index)) {
                return 0;
            }
            let Some(width) = width else {
                return 1;
            };
            let line = buffer.line(index);
            if fits(line.len() * TAB_WIDTH, width) {
                return 1;
            }
            let tabs = line.bytes().filter(|byte| *byte == b'\t').count();
            if fits(line.len() + tabs * (TAB_WIDTH - 1), width) {
                return 1;
            }
            find_breaks(&display_text(line), width, &mut breaks, cx);
            breaks.len() + 1
        });
        let map = RowMap::with_hidden(rows_of_lines);
        // The list is as wide as its widest row, which it is told of by
        // its place: not one that is folded away.
        if width.is_none() && map.rows_of(buffer.widest_line()) == 0 {
            self.widest = (0..buffer.line_count())
                .filter(|line| map.rows_of(*line) > 0)
                .max_by_key(|line| {
                    let line = buffer.line(*line);
                    let tabs = line.bytes().filter(|byte| *byte == b'\t').count();
                    line.len() + tabs * (TAB_WIDTH - 1)
                });
        }
        self.map = Some(map);
    }

    /// Whether the rows are not simply the lines: some are wrapped, or
    /// folded away.
    pub fn differ_from_lines(&self) -> bool {
        self.map.is_some()
    }

    /// The row of the widest line in view.
    pub fn widest_row(&self, buffer: &Buffer) -> usize {
        self.first_row(self.widest.unwrap_or(buffer.widest_line()))
    }

    // ---- Folding ----

    /// The lines with what follows them folded away, in order.
    pub fn folded(&self) -> &[usize] {
        self.folds.lines()
    }

    /// Whether what follows line `line` is folded away under it.
    pub fn is_folded(&self, line: usize) -> bool {
        self.folds.is_folded(line)
    }

    /// Folds what follows line `line` away under it, or shows it again.
    pub fn set_folded(&mut self, line: usize, folded: bool) {
        self.refolded |= if folded {
            self.folds.fold(line)
        } else {
            self.folds.unfold(line)
        };
    }

    /// Folds what follows each of `lines`, which are in order, and nothing
    /// else.
    pub fn fold_only(&mut self, lines: Vec<usize>) {
        self.folds.set(lines);
        self.refolded = true;
    }

    /// Whether the folds were changed since the rows were worked out.
    pub fn refolded(&self) -> bool {
        self.refolded
    }

    /// Whether line `line` is folded away, as the rows were last worked
    /// out.
    pub fn is_hidden(&self, line: usize) -> bool {
        self.map
            .as_ref()
            .is_some_and(|map| line < map.line_count() && map.rows_of(line) == 0)
    }

    /// Shows line `line` again if it is folded away: whatever it is under
    /// is unfolded.
    pub fn reveal(&mut self, buffer: &Buffer, line: usize, cx: &App) {
        self.refresh(buffer, cx);
        if self.is_hidden(line) && self.folds.reveal(buffer, line) {
            self.refolded = true;
            self.refresh(buffer, cx);
        }
    }

    /// The line in view nearest to `line`: itself if it is not folded away,
    /// else the first one after it, or with `forward` off the last one
    /// before it. `None` when there is none that way.
    pub fn in_view_near(&self, line: usize, forward: bool) -> Option<usize> {
        if !self.is_hidden(line) {
            return Some(line);
        }
        let map = self.map.as_ref()?;
        // The row of the next line in view.
        let row = map.first_row(line);
        if forward {
            (row < map.row_count()).then(|| map.line_at(row).0)
        } else {
            row.checked_sub(1).map(|row| map.line_at(row).0)
        }
    }

    /// How many rows the file takes.
    pub fn count(&self, buffer: &Buffer) -> usize {
        match &self.map {
            Some(map) => map.row_count(),
            None => buffer.line_count(),
        }
    }

    /// The line that row `row` is part of, and which of its rows it is.
    pub fn line_at(&self, row: usize) -> (usize, usize) {
        match &self.map {
            Some(map) => map.line_at(row),
            None => (row, 0),
        }
    }

    /// The first row of line `line`.
    pub fn first_row(&self, line: usize) -> usize {
        match &self.map {
            Some(map) => map.first_row(line),
            None => line,
        }
    }

    /// Where `display`, a line as it is drawn, breaks into rows: the byte
    /// each row after the first starts at.
    pub fn breaks(&self, display: &str, breaks: &mut Vec<usize>, cx: &App) {
        breaks.clear();
        if let Some(width) = self.width
            && !fits(display.len(), width)
        {
            find_breaks(display, width, breaks, cx);
        }
    }

    /// The row that `position` is drawn on, and how far along it.
    pub fn place_of(
        &self,
        buffer: &Buffer,
        position: Position,
        window: &mut Window,
        cx: &App,
    ) -> (usize, Pixels) {
        let line = buffer.line(position.line);
        let display = display_text(line);
        let offset = display_offset(line, position.offset);
        let mut breaks = Vec::new();
        self.breaks(&display, &mut breaks, cx);
        let row = wrap::row_of(&breaks, offset);
        let range = wrap::row_range(&breaks, row, display.len());
        let x = shape(piece(&display, &range), window).x_for_index(offset - range.start);
        (self.first_row(position.line) + row, x)
    }

    /// Where the row that `position` is drawn on starts and ends in its
    /// line, when the line is wrapped onto several rows; `None` otherwise.
    /// A place where the line breaks is drawn at the start of the row after
    /// it, so the end of a row the line carries on from is the last place
    /// before the break, as [`Rows::position_at`] has it; the end of the
    /// last row is the end of the line.
    pub fn row_ends(
        &self,
        buffer: &Buffer,
        position: Position,
        cx: &App,
    ) -> Option<(Position, Position)> {
        if !self.wraps() {
            return None;
        }
        let line = buffer.line(position.line);
        let display = display_text(line);
        let mut breaks = Vec::new();
        self.breaks(&display, &mut breaks, cx);
        if breaks.is_empty() {
            return None;
        }
        let row = wrap::row_of(&breaks, display_offset(line, position.offset));
        let range = wrap::row_range(&breaks, row, display.len());
        let start = Position::new(position.line, source_offset(line, range.start));
        let end = if row < breaks.len() {
            let last = display[range.clone()]
                .char_indices()
                .next_back()
                .map_or(0, |(index, _)| index);
            Position::new(position.line, source_offset(line, range.start + last))
        } else {
            buffer.line_end(position.line)
        };
        Some((start, end))
    }

    /// The place in the text nearest to `x` along row `row`.
    pub fn position_at(
        &self,
        buffer: &Buffer,
        row: usize,
        x: Pixels,
        window: &mut Window,
        cx: &App,
    ) -> Position {
        let (line_index, row_in_line) = self.line_at(row);
        let line = buffer.line(line_index);
        let display = display_text(line);
        let mut breaks = Vec::new();
        self.breaks(&display, &mut breaks, cx);
        let row_in_line = row_in_line.min(breaks.len());
        let range = wrap::row_range(&breaks, row_in_line, display.len());
        let text = piece(&display, &range);
        let mut index = shape(text.clone(), window).closest_index_for_x(x.max(px(0.)));
        // The end of a row that the line carries on from is drawn as the
        // start of the next; the last place on this row is one before it.
        if row_in_line < breaks.len() && index == text.len() {
            index = text
                .char_indices()
                .next_back()
                .map_or(0, |(index, _)| index);
        }
        Position::new(line_index, source_offset(line, range.start + index))
    }
}

/// Whether text of `bytes` bytes is sure to fit in `width`. A character is
/// drawn no wider than [`char_width`] for each of its bytes.
fn fits(bytes: usize, width: Pixels) -> bool {
    px(bytes as f32 * char_width()) <= width
}

/// Finds where `display` breaks to fit in `width`, between words where it
/// can, going by how wide each character is drawn.
fn find_breaks(display: &str, width: Pixels, breaks: &mut Vec<usize>, cx: &App) {
    breaks.clear();
    let mut wrapper = cx
        .text_system()
        .line_wrapper(font(CODE_FONT), px(font_size()));
    let fragments = [LineFragment::text(display)];
    breaks.extend(
        wrapper
            .wrap_line(&fragments, width, gpui::IndentAdjustment::NoIndent)
            .map(|boundary| boundary.ix)
            .filter(|at| *at > 0 && *at < display.len()),
    );
}

/// The part of a line that is on one row, to draw or measure.
pub(super) fn piece(display: &SharedString, range: &Range<usize>) -> SharedString {
    if range.start == 0 && range.end == display.len() {
        display.clone()
    } else {
        display[range.clone()].to_string().into()
    }
}

/// How far down the top of row `row` is.
pub(super) fn row_top(row: usize) -> Pixels {
    px(line_height()) * row as f32
}

/// The text of the file a pane shows. It is an element of its own because
/// how the lines wrap depends on how wide the pane is, which is only known
/// once it has been laid out: the list of rows is made then.
pub(super) struct TextArea {
    pub editor: Entity<Editor>,
    pub pane: PaneId,
}

impl Element for TextArea {
    type RequestLayoutState = ();
    type PrepaintState = Option<AnyElement>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        let pane = self.pane;
        let mut list = self.editor.update(cx, |editor, cx| {
            editor.render_rows(pane, bounds.size, window, cx)
        })?;
        let space = size(
            AvailableSpace::Definite(bounds.size.width),
            AvailableSpace::Definite(bounds.size.height),
        );
        list.layout_as_root(space, window, cx);
        list.prepaint_at(bounds.origin, window, cx);
        Some(list)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        list: &mut Option<AnyElement>,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(list) = list {
            list.paint(window, cx);
        }
    }
}
