//! Selecting what was said in a conversation with the mouse, to copy it.
//!
//! A conversation is drawn as many pieces of text: a paragraph, a cell of
//! a table, a block of code. Only the parts in view are built, so a place
//! in it is told by which part, which piece of that part and which byte
//! of the piece ([`Place`]), never by where it is in the window; what is
//! out of view can be selected and copied all the same.
//!
//! What is selected is drawn as a background under the text, as one more
//! of its styles ([`with_selection`]). Where the pieces are in the window
//! is known only for those painted in the frame being shown ([`Spot`],
//! left by [`Selectable`] as it paints): the framework's text layout ends
//! the program when it is asked about a text it has not placed.
//!
//! The preview of a file (`editor::preview`) is selected the same way: a
//! part is then an item of its list, a block of Markdown or a part of a
//! spec.

use std::{cell::RefCell, ops::Range, rc::Rc};

use gpui::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, HighlightStyle, Hsla,
    InspectorElementId, IntoElement, LayoutId, Pixels, Point, SharedString, StyledText, TextLayout,
    Window, point, px,
};

use crate::{model::text_area::TextArea, ui::theme::theme};

/// A place in a conversation: a byte of a piece of text of a part.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Place {
    /// Which part of the conversation.
    pub part: usize,
    /// Which piece of text of the part, in the order they are drawn.
    pub piece: usize,
    /// Which byte of the piece.
    pub index: usize,
}

/// A piece of text of a part, as it is copied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Piece {
    pub text: SharedString,
    /// What is between it and the piece before it of the same part: a
    /// line break, the mark of an item of a list, the gap between two
    /// cells.
    pub before: String,
    /// Whether `before` is copied even when the piece says nothing: a
    /// table's empty cell still takes its place between the others.
    pub keeps_before: bool,
}

impl Piece {
    pub fn new(text: impl Into<SharedString>, before: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            before: before.into(),
            keeps_before: false,
        }
    }

    /// A cell of a table: as `new`, but an empty one keeps its separator.
    pub fn cell(text: impl Into<SharedString>, before: impl Into<String>) -> Self {
        Self {
            keeps_before: true,
            ..Self::new(text, before)
        }
    }
}

/// What is selected in a conversation: from where the mouse went down to
/// where it is now, whichever comes first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Selection {
    pub anchor: Place,
    pub head: Place,
}

impl Selection {
    /// Nothing selected, at `place`.
    pub fn at(place: Place) -> Self {
        Self {
            anchor: place,
            head: place,
        }
    }

    /// The bytes `range` of the piece `place` is in.
    pub fn of(place: Place, range: Range<usize>) -> Self {
        Self {
            anchor: Place {
                index: range.start,
                ..place
            },
            head: Place {
                index: range.end,
                ..place
            },
        }
    }

    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }

    /// Its two ends, the earlier one first.
    fn ends(&self) -> (Place, Place) {
        if self.anchor <= self.head {
            (self.anchor, self.head)
        } else {
            (self.head, self.anchor)
        }
    }

    /// What is selected of the piece `piece` of the part `part`, which
    /// says `text` now: it may say more or less than when the selection
    /// was made, while an answer is still coming.
    pub fn in_piece(&self, part: usize, piece: usize, text: &str) -> Option<Range<usize>> {
        let (start, end) = self.ends();
        let here = (part, piece);
        if here < (start.part, start.piece) || here > (end.part, end.piece) {
            return None;
        }
        let from = if here == (start.part, start.piece) {
            start.index
        } else {
            0
        };
        let to = if here == (end.part, end.piece) {
            end.index
        } else {
            text.len()
        };
        // Inside the text, between two characters.
        let from = text.floor_char_boundary(from);
        let to = text.floor_char_boundary(to);
        (from < to).then_some(from..to)
    }

    /// Whether the piece `piece` of the part `part` is between the two
    /// ends of the selection, whatever it says.
    fn reaches(&self, part: usize, piece: usize) -> bool {
        let (start, end) = self.ends();
        let here = (part, piece);
        here >= (start.part, start.piece) && here <= (end.part, end.piece)
    }

    /// What is selected, as it is copied. `pieces_of` says the pieces of
    /// text of a part, in the order they are drawn.
    pub fn text(&self, pieces_of: impl FnMut(usize) -> Vec<Piece>) -> String {
        self.joined(pieces_of, false)
    }

    /// The same, but a part that starts with the mark of an item of a
    /// list or a quote (what is before its first piece, after the line
    /// left empty) keeps it: a preview's parts are its blocks, so a list
    /// is a part of its own.
    pub fn text_with_marks(&self, pieces_of: impl FnMut(usize) -> Vec<Piece>) -> String {
        self.joined(pieces_of, true)
    }

    fn joined(&self, mut pieces_of: impl FnMut(usize) -> Vec<Piece>, marks: bool) -> String {
        let (start, end) = self.ends();
        let mut said = String::new();
        for part in start.part..=end.part {
            let mut first = true;
            for (
                piece,
                Piece {
                    text,
                    before,
                    keeps_before,
                },
            ) in pieces_of(part).iter().enumerate()
            {
                // An empty cell has no text to copy but keeps its
                // separator, when it lies inside what is selected.
                let range = match self.in_piece(part, piece, text) {
                    Some(range) => range,
                    None if text.is_empty() && *keeps_before && self.reaches(part, piece) => 0..0,
                    None => continue,
                };
                if !said.is_empty() {
                    // A line left empty between two parts (with the mark
                    // the part starts with, if asked and it says so).
                    let between = match before.as_str() {
                        _ if !first => before.as_str(),
                        apart if marks && apart.starts_with("\n\n") => apart,
                        _ => "\n\n",
                    };
                    said.push_str(between);
                }
                first = false;
                said.push_str(&text[range]);
            }
        }
        said
    }
}

/// The word of `text` at `index`, or the blanks or the marks there: what
/// a double click selects, as in the message.
pub(crate) fn word_at(text: &str, index: usize) -> Range<usize> {
    let mut area = TextArea::default();
    area.set_text(text);
    area.select_word_at(index.min(text.len()));
    area.selection()
}

/// The line of `text` that `index` is in, without its break: what a
/// triple click selects in a preview (a line of a block of code, or a
/// paragraph whole).
pub(crate) fn line_at(text: &str, index: usize) -> Range<usize> {
    let index = text.floor_char_boundary(index.min(text.len()));
    let start = text[..index].rfind('\n').map_or(0, |at| at + 1);
    let end = text[index..].find('\n').map_or(text.len(), |at| index + at);
    start..end
}

/// `highlights` with the bytes `selected` drawn on `color` as well.
/// `highlights` are in order and apart, as the text element wants them,
/// and so is what is handed back; nothing of it is empty.
pub(crate) fn with_selection(
    highlights: Vec<(Range<usize>, HighlightStyle)>,
    selected: Range<usize>,
    color: Hsla,
) -> Vec<(Range<usize>, HighlightStyle)> {
    if selected.is_empty() {
        return highlights;
    }
    let marked = |style: HighlightStyle| HighlightStyle {
        background_color: Some(color),
        ..style
    };
    let mut all = Vec::with_capacity(highlights.len() + 3);
    let mut push = |range: Range<usize>, style: HighlightStyle| {
        if !range.is_empty() {
            all.push((range, style));
        }
    };
    // How far what is selected has been marked.
    let mut at = selected.start;
    for (range, style) in highlights {
        if range.end <= selected.start {
            push(range, style);
            continue;
        }
        // What is selected and has no style of its own, before this one.
        let gap_end = range.start.min(selected.end);
        if at < gap_end {
            push(at..gap_end, marked(HighlightStyle::default()));
            at = gap_end;
        }
        if range.start >= selected.end {
            push(range, style);
            continue;
        }
        // It is partly or wholly selected: cut in up to three.
        push(range.start..range.start.max(selected.start), style);
        let inside = range.start.max(selected.start)..range.end.min(selected.end);
        at = inside.end;
        push(inside, marked(style));
        push(range.end.min(selected.end)..range.end, style);
    }
    if at < selected.end {
        push(at..selected.end, marked(HighlightStyle::default()));
    }
    all
}

/// Where a piece of text was painted in the frame being shown.
pub(crate) struct Spot {
    part: usize,
    piece: usize,
    layout: TextLayout,
    /// As much of it as is in view: what is around it may cut it.
    visible: Bounds<Pixels>,
}

impl Spot {
    /// The part of the conversation it is a piece of.
    pub fn part(&self) -> usize {
        self.part
    }
}

/// The pieces painted in the frame being shown. Emptied as the panel is
/// drawn, filled as its texts are painted.
pub(crate) type Spots = Rc<RefCell<Vec<Spot>>>;

/// The place in the conversation nearest to `position` in the window, if
/// any text is in view: in the piece under it, or the one nearest above
/// or below, then sideways.
pub(crate) fn place_at(spots: &[Spot], position: Point<Pixels>) -> Option<Place> {
    let (x, y) = (f32::from(position.x), f32::from(position.y));
    // How far outside `from..to` `at` is.
    let beyond =
        |at: f32, from: Pixels, to: Pixels| (f32::from(from) - at).max(at - f32::from(to)).max(0.);
    let away = |spot: &Spot| {
        let visible = spot.visible;
        (
            beyond(y, visible.top(), visible.bottom()),
            beyond(x, visible.left(), visible.right()),
        )
    };
    let spot = spots.iter().min_by(|a, b| {
        let (a, b) = (away(a), away(b));
        a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1))
    })?;
    // The place in it nearest to the pointer, of what is in view: on
    // its last row, not on the edge under it, which the layout takes
    // for no row at all.
    let visible = spot.visible;
    let lowest = (visible.bottom() - px(1.)).max(visible.top());
    let inside = point(
        position.x.clamp(visible.left(), visible.right()),
        position.y.clamp(visible.top(), lowest),
    );
    let (Ok(index) | Err(index)) = spot.layout.index_for_position(inside);
    Some(Place {
        part: spot.part,
        piece: spot.piece,
        index: index.min(spot.layout.len()),
    })
}

/// What the drawing of a part needs to mark what is selected of it, and
/// to say where its texts are.
pub(crate) struct Marker {
    pub part: usize,
    pub selection: Option<Selection>,
    pub spots: Spots,
}

impl Marker {
    /// The piece `piece` of the part, saying `text` in the styles
    /// `highlights`, with what is selected of it marked.
    pub fn text(
        &self,
        piece: usize,
        text: &SharedString,
        highlights: Vec<(Range<usize>, HighlightStyle)>,
    ) -> StyledText {
        let selected = self
            .selection
            .and_then(|selection| selection.in_piece(self.part, piece, text));
        let highlights = match selected {
            Some(selected) => with_selection(highlights, selected, theme().selection),
            None => highlights,
        };
        StyledText::new(text.clone()).with_highlights(highlights)
    }

    /// `element`, which draws the piece `piece` (a text [`Self::text`]
    /// made, by itself or inside something that hears clicks), saying
    /// where it is once it is painted. `placed` is that text's layout.
    pub fn spot(&self, piece: usize, placed: TextLayout, element: impl IntoElement) -> Selectable {
        Selectable {
            inner: element.into_any_element(),
            part: self.part,
            piece,
            layout: placed,
            spots: self.spots.clone(),
        }
    }

    /// The same for a text with nothing around it.
    pub fn plain(
        &self,
        piece: usize,
        text: &SharedString,
        highlights: Vec<(Range<usize>, HighlightStyle)>,
    ) -> Selectable {
        let styled = self.text(piece, text, highlights);
        let placed = styled.layout().clone();
        self.spot(piece, placed, styled)
    }
}

/// A piece of text of a conversation, which says where it was painted.
pub(crate) struct Selectable {
    inner: AnyElement,
    part: usize,
    piece: usize,
    layout: TextLayout,
    spots: Spots,
}

impl Element for Selectable {
    type RequestLayoutState = ();
    type PrepaintState = ();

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
        (self.inner.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.inner.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.inner.paint(window, cx);
        // Only now is the text placed: asked any earlier, its layout
        // ends the program.
        let visible = self
            .layout
            .bounds()
            .intersect(&window.content_mask().bounds);
        if visible.size.width > px(0.) && visible.size.height > px(0.) {
            self.spots.borrow_mut().push(Spot {
                part: self.part,
                piece: self.piece,
                layout: self.layout.clone(),
                visible,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui::{FontWeight, hsla};

    use super::*;

    fn place(part: usize, piece: usize, index: usize) -> Place {
        Place { part, piece, index }
    }

    fn bold() -> HighlightStyle {
        HighlightStyle {
            font_weight: Some(FontWeight::BOLD),
            ..Default::default()
        }
    }

    #[test]
    fn an_empty_cell_keeps_its_separator_when_copied() {
        // | A | B |
        // |   | C |
        let table = |_: usize| {
            vec![
                Piece::cell("A", "\n\n"),
                Piece::cell("B", "\t"),
                Piece::cell("", "\n"),
                Piece::cell("C", "\t"),
            ]
        };
        let all = Selection {
            anchor: place(0, 0, 0),
            head: place(0, 3, 1),
        };
        assert_eq!(all.text(table), "A\tB\n\tC");
        // Selected from the middle of B: the empty cell is still inside.
        let from_b = Selection {
            anchor: place(0, 1, 0),
            head: place(0, 3, 1),
        };
        assert_eq!(from_b.text(table), "B\n\tC");
        // An empty cell past the end of the selection adds nothing.
        let short = Selection {
            anchor: place(0, 0, 0),
            head: place(0, 1, 1),
        };
        assert_eq!(short.text(table), "A\tB");
    }

    #[test]
    fn a_selection_is_the_same_whichever_end_it_began_at() {
        let forward = Selection {
            anchor: place(1, 0, 3),
            head: place(2, 1, 4),
        };
        let backward = Selection {
            anchor: forward.head,
            head: forward.anchor,
        };
        for selection in [forward, backward] {
            // Before it, in it and after it.
            assert_eq!(selection.in_piece(0, 5, "abcdefgh"), None);
            assert_eq!(selection.in_piece(1, 0, "abcdefgh"), Some(3..8));
            assert_eq!(selection.in_piece(1, 1, "abcdefgh"), Some(0..8));
            assert_eq!(selection.in_piece(2, 0, "abcdefgh"), Some(0..8));
            assert_eq!(selection.in_piece(2, 1, "abcdefgh"), Some(0..4));
            assert_eq!(selection.in_piece(2, 2, "abcdefgh"), None);
            assert_eq!(selection.in_piece(3, 0, "abcdefgh"), None);
        }
        // Inside one piece, and nothing at all.
        let inside = Selection::of(place(4, 2, 0), 2..5);
        assert_eq!(inside.in_piece(4, 2, "abcdefgh"), Some(2..5));
        assert!(!inside.is_empty());
        let nothing = Selection::at(place(4, 2, 3));
        assert!(nothing.is_empty());
        assert_eq!(nothing.in_piece(4, 2, "abcdefgh"), None);
    }

    #[test]
    fn what_is_selected_stays_inside_a_text_that_changed() {
        // An answer that is still coming says something else, shorter or
        // with other letters, under a selection made earlier: whatever
        // the two ends, what is marked is inside it, between characters.
        let text = "día 😀 日本";
        for from in 0..text.len() + 3 {
            for to in 0..text.len() + 3 {
                let selection = Selection {
                    anchor: place(0, 0, from),
                    head: place(0, 0, to),
                };
                for end in text.char_indices().map(|(at, _)| at).chain([text.len()]) {
                    let now = &text[..end];
                    if let Some(range) = selection.in_piece(0, 0, now) {
                        assert!(range.start < range.end && range.end <= now.len());
                        assert!(now.is_char_boundary(range.start));
                        assert!(now.is_char_boundary(range.end));
                    }
                }
            }
        }
    }

    #[test]
    fn what_is_copied_is_the_pieces_with_what_is_between_them() {
        let pieces = |part: usize| match part {
            0 => vec![Piece::new("Ask me", "")],
            1 => vec![
                Piece::new("Heading", "\n\n"),
                Piece::new("first", "\n\n- "),
                Piece::new("second", "\n- "),
                Piece::new("", "\n\n"),
                Piece::new("a", "\n\n"),
                Piece::new("b", "\t"),
            ],
            _ => vec![Piece::new("End 😀", "")],
        };
        let all = Selection {
            anchor: place(0, 0, 4),
            head: place(2, 0, 3),
        };
        assert_eq!(
            all.text(pieces),
            "me\n\nHeading\n\n- first\n- second\n\na\tb\n\nEnd"
        );
        // From the middle of one piece to the middle of another: nothing
        // before the first of them.
        let some = Selection {
            anchor: place(1, 2, 3),
            head: place(1, 1, 2),
        };
        assert_eq!(some.text(pieces), "rst\n- sec");
        // Past the end of what a piece says now, and in the middle of a
        // letter of several bytes.
        let beyond = Selection {
            anchor: place(2, 0, 5),
            head: place(2, 0, 99),
        };
        assert_eq!(beyond.text(pieces), "😀");
        assert_eq!(Selection::at(place(1, 0, 2)).text(pieces), "");
    }

    #[test]
    fn a_double_click_takes_the_word_under_it() {
        assert_eq!(word_at("saved by itself", 7), 6..8);
        assert_eq!(word_at("saved by itself", 99), 9..15);
        assert_eq!(word_at("день 😀", 2), 0..8);
        assert_eq!(word_at("", 0), 0..0);
    }

    #[test]
    fn a_triple_click_takes_the_line_under_it() {
        let code = "fn main() {\n    let ж = 1;\n}";
        assert_eq!(&code[line_at(code, 0)], "fn main() {");
        assert_eq!(&code[line_at(code, 14)], "    let ж = 1;");
        // In the middle of a letter of several bytes, and past the end.
        assert_eq!(&code[line_at(code, 21)], "    let ж = 1;");
        assert_eq!(&code[line_at(code, 99)], "}");
        assert_eq!(line_at("", 3), 0..0);
        assert_eq!(&code[line_at(code, 11)], "fn main() {");
    }

    #[test]
    fn a_part_that_starts_with_a_list_keeps_its_mark() {
        // The blocks of a preview are parts of their own: one that is a
        // list says so before its first item.
        let pieces = |part: usize| match part {
            0 => vec![Piece::new("Some words", "\n\n")],
            _ => vec![Piece::new("one", "\n\n- "), Piece::new("two", "\n- ")],
        };
        let across = Selection {
            anchor: place(0, 0, 5),
            head: place(1, 1, 3),
        };
        assert_eq!(across.text_with_marks(pieces), "words\n\n- one\n- two");
        // The assistant's answers are parts of their own, copied as they
        // were.
        assert_eq!(across.text(pieces), "words\n\none\n- two");
    }

    /// Checks what [`with_selection`] made of `highlights` in `text`: in
    /// order, apart, between characters, with the same styles as before
    /// but for the background, which is on what is selected and nowhere
    /// else.
    fn check(text: &str, highlights: &[(Range<usize>, HighlightStyle)], selected: Range<usize>) {
        let color = hsla(0.5, 0.5, 0.5, 1.);
        let marked = with_selection(highlights.to_vec(), selected.clone(), color);
        let mut end = 0;
        for (range, _) in &marked {
            assert!(range.start >= end && range.start < range.end, "{marked:?}");
            assert!(range.end <= text.len(), "{marked:?}");
            assert!(text.is_char_boundary(range.start) && text.is_char_boundary(range.end));
            end = range.end;
        }
        for (at, _) in text.char_indices() {
            let style_at = |all: &[(Range<usize>, HighlightStyle)]| {
                all.iter()
                    .find(|(range, _)| range.contains(&at))
                    .map(|(_, style)| *style)
            };
            let before = style_at(highlights).unwrap_or_default();
            let after = style_at(&marked).unwrap_or_default();
            let expected = HighlightStyle {
                background_color: selected.contains(&at).then_some(color),
                ..before
            };
            assert_eq!(after, expected, "at {at} of {text:?}, {selected:?}");
        }
    }

    #[test]
    fn what_is_selected_is_marked_in_any_styles_wherever_it_starts_and_ends() {
        let text = "día **😀** и `код` 日本 end";
        let at = |word: &str| {
            let start = text.find(word).unwrap();
            start..start + word.len()
        };
        let styles = [
            vec![],
            vec![(at("😀"), bold())],
            vec![(at("día"), bold()), (at("😀"), bold()), (at("end"), bold())],
            // Two that touch.
            vec![(at("и"), bold()), (at(" `код`"), HighlightStyle::default())],
            vec![(0..text.len(), bold())],
        ];
        let ends: Vec<usize> = text
            .char_indices()
            .map(|(at, _)| at)
            .chain([text.len()])
            .collect();
        for highlights in &styles {
            for &from in &ends {
                for &to in &ends {
                    if from <= to {
                        check(text, highlights, from..to);
                    }
                }
            }
        }
        // Nothing selected changes nothing.
        let highlights = styles[2].clone();
        assert_eq!(
            with_selection(highlights.clone(), 4..4, hsla(0., 0., 0., 1.)),
            highlights
        );
    }
}
