//! The field a message to the assistant is typed in: several lines that
//! wrap at the width of the panel, a caret, a selection, and text taken
//! from the system as the editor takes it, so that dead keys and input
//! methods work.
//!
//! What the text is, is in the model (`model::text_area`). Where its
//! lines wrap is only known once the field has been laid out, so it is an
//! element of its own, which leaves what it worked out in a [`Layout`]
//! for the mouse and the arrow keys to ask.
//!
//! The element is not the assistant's alone: whatever holds a text of
//! several lines and takes typed text for it ([`Typing`]) draws it with
//! [`Input`], as the description of an issue is (`ui::text_box`). What
//! the system's input methods ask of such a text is answered here too
//! (`text_for_range` and the rest), for each of them to call.

use std::{cell::RefCell, ops::Range, rc::Rc};

use gpui::{
    App, AvailableSpace, Bounds, ContentMask, Context, Element, ElementId, ElementInputHandler,
    Entity, EntityInputHandler, FocusHandle, Font, GlobalElementId, InspectorElementId, LayoutId,
    Pixels, Point, SharedString, Style, TextAlign, TextRun, UTF16Selection, UnderlineStyle, Window,
    WrappedLine, fill, point, px, relative, size,
};

use super::{AssistantPanel, ChatId};
use crate::{
    model::text_area::TextArea,
    ui::{theme::theme, zoom::zoomed},
};

/// How tall a row of the message is, and the size of its letters, at
/// 100%: both grow and shrink with the zoom ([`line`], [`font_size`]).
const LINE: f32 = 20.;
const FONT_SIZE: f32 = 13.;
/// How many rows the field shows at the least and at the most; a longer
/// message scrolls.
const MIN_ROWS: f32 = 2.;
const MAX_ROWS: f32 = 8.;

/// How tall a row of the message is now, in whole pixels.
pub(crate) fn line() -> Pixels {
    zoomed(LINE).round()
}

fn font_size() -> Pixels {
    zoomed(FONT_SIZE)
}

/// Where the rows of a message were last drawn.
#[derive(Default)]
pub(crate) struct Layout {
    /// The lines of the text, each wrapped into its rows.
    lines: Vec<WrappedLine>,
    /// Where in the text each line starts.
    starts: Vec<usize>,
    /// The top left of the field, in the window.
    origin: Point<Pixels>,
    /// How far down the text is scrolled, and how tall it and the field
    /// are.
    scroll: Pixels,
    content: Pixels,
    view: Pixels,
    /// Where the caret was, and how long the text, when the caret was
    /// last brought into view.
    seen: Option<(usize, usize)>,
    /// How tall a row was, at the zoom it was drawn at.
    line: Pixels,
}

fn height_of(line: &WrappedLine, row: Pixels) -> Pixels {
    line.size(row).height.max(row)
}

impl Layout {
    fn len(&self) -> usize {
        match (self.starts.last(), self.lines.last()) {
            (Some(start), Some(line)) => start + line.len(),
            _ => 0,
        }
    }

    /// Where `index` is drawn, from the top left of the text: how far
    /// along, and the top of its row.
    fn place_of(&self, index: usize) -> Point<Pixels> {
        let mut top = px(0.);
        for (line, start) in self.lines.iter().zip(&self.starts) {
            let last = start + line.len();
            if index <= last {
                let place = line
                    .position_for_index(index.saturating_sub(*start), self.line)
                    .unwrap_or_default();
                return point(place.x, top + place.y);
            }
            top += height_of(line, self.line);
        }
        point(px(0.), (top - self.line).max(px(0.)))
    }

    /// The place in the text nearest to `place`, counted from the top
    /// left of the text.
    fn index_at_place(&self, place: Point<Pixels>) -> usize {
        if place.y < px(0.) {
            return 0;
        }
        let mut top = px(0.);
        for (line, start) in self.lines.iter().zip(&self.starts) {
            let height = height_of(line, self.line);
            if place.y < top + height {
                let within = point(place.x.max(px(0.)), place.y - top);
                let index = match line.closest_index_for_position(within, self.line) {
                    Ok(index) | Err(index) => index,
                };
                return start + index.min(line.len());
            }
            top += height;
        }
        self.len()
    }

    /// The place in the text nearest to `position` in the window.
    pub(crate) fn index_at(&self, position: Point<Pixels>) -> usize {
        self.index_at_place(point(
            position.x - self.origin.x,
            position.y - self.origin.y + self.scroll,
        ))
    }

    /// The place one row above `index`, or the start of the text.
    pub(crate) fn above(&self, index: usize) -> usize {
        let place = self.place_of(index);
        if place.y < self.line / 2. {
            return 0;
        }
        self.index_at_place(point(place.x, place.y - self.line / 2.))
    }

    /// The place one row below `index`, or the end of the text.
    pub(crate) fn below(&self, index: usize) -> usize {
        let place = self.place_of(index);
        let below = place.y + self.line * 1.5;
        if below >= self.content {
            return self.len();
        }
        self.index_at_place(point(place.x, below))
    }

    /// How far down the text is scrolled.
    pub(crate) fn scrolled(&self) -> Pixels {
        self.scroll
    }

    /// Scrolls the text by `delta`, as far as there is text.
    pub(crate) fn scroll_by(&mut self, delta: Pixels) {
        let most = (self.content - self.view).max(px(0.));
        self.scroll = (self.scroll + delta).clamp(px(0.), most);
    }

    /// Where a range of the text is in the window, for the system to put
    /// what it shows beside it.
    fn bounds_of(&self, range: Range<usize>) -> Bounds<Pixels> {
        let start = self.place_of(range.start);
        let end = self.place_of(range.end);
        // A range that runs on to the next row is given as far as this one.
        let width = if end.y == start.y {
            end.x - start.x
        } else {
            px(0.)
        };
        Bounds::new(
            point(
                self.origin.x + start.x,
                self.origin.y + start.y - self.scroll,
            ),
            size(width, self.line),
        )
    }
}

/// The lines of `text`, wrapped to `width`.
fn shape(
    text: &SharedString,
    marked: Option<&Range<usize>>,
    font: &Font,
    width: Pixels,
    window: &mut Window,
) -> Vec<WrappedLine> {
    let theme = theme();
    let run = |len: usize, underlined: bool| TextRun {
        len,
        font: font.clone(),
        color: theme.text,
        background_color: None,
        underline: underlined.then_some(UnderlineStyle {
            thickness: px(1.),
            color: Some(theme.text),
            wavy: false,
        }),
        strikethrough: None,
    };
    // What is still being composed is underlined, as the system has it.
    let runs = match marked {
        Some(marked) if marked.end <= text.len() && !marked.is_empty() => vec![
            run(marked.start, false),
            run(marked.len(), true),
            run(text.len() - marked.end, false),
        ],
        _ => vec![run(text.len(), false)],
    };
    window
        .text_system()
        .shape_text(text.clone(), font_size(), &runs, Some(width), None)
        .map(|lines| lines.into_iter().collect())
        .unwrap_or_default()
}

/// What a field draws of its text, asked of whoever holds it as it is
/// laid out and painted.
pub(crate) struct Typed {
    pub(crate) text: SharedString,
    /// What is selected, the earlier end first.
    pub(crate) selection: Range<usize>,
    /// Where the caret is.
    pub(crate) head: usize,
    /// What is still being composed with an input method.
    pub(crate) marked: Option<Range<usize>>,
    /// Where its rows are kept, for the mouse and the arrows.
    pub(crate) layout: Rc<RefCell<Layout>>,
    /// Whether it has the keyboard, which is when the caret is drawn.
    pub(crate) focused: bool,
    /// What it says while it is empty.
    pub(crate) hint: SharedString,
}

/// Whatever holds a text of several lines that [`Input`] draws: it is
/// asked what to draw, and given what is typed (`EntityInputHandler`).
pub(crate) trait Typing: EntityInputHandler {
    /// Which of its texts a field draws (a conversation's message), or
    /// `()` for one that has a single text.
    type Key: Copy + 'static;

    fn typed(&self, key: Self::Key, window: &Window) -> Option<Typed>;

    /// What has the keyboard while the text is typed in.
    fn typing_focus(&self) -> FocusHandle;
}

impl Typing for AssistantPanel {
    type Key = ChatId;

    fn typed(&self, key: ChatId, window: &Window) -> Option<Typed> {
        let (text, selection, head, marked, layout) = self.message_of(key)?;
        Some(Typed {
            text,
            selection,
            head,
            marked,
            layout,
            focused: self.focus.is_focused(window),
            hint: self.hint_of(key),
        })
    }

    fn typing_focus(&self) -> FocusHandle {
        self.focus.clone()
    }
}

/// The field itself.
pub(crate) struct Input<T: Typing> {
    pub(crate) holder: Entity<T>,
    pub(crate) key: T::Key,
    /// How many rows it shows at the least and the most, as tall as its
    /// text between; `None` takes all the room it is given, and a text
    /// taller than that scrolls.
    pub(crate) rows: Option<(f32, f32)>,
}

impl Input<AssistantPanel> {
    /// The message of the conversation `chat`: between two and eight rows.
    pub(super) fn message(panel: Entity<AssistantPanel>, chat: ChatId) -> Self {
        Self {
            holder: panel,
            key: chat,
            rows: Some((MIN_ROWS, MAX_ROWS)),
        }
    }
}

/// What is painted of the field.
pub(crate) struct Painted {
    layout: Rc<RefCell<Layout>>,
    selection: Vec<Bounds<Pixels>>,
    caret: Option<Bounds<Pixels>>,
    /// What an empty field says, in its place.
    hint: Option<WrappedLine>,
}

impl<T: Typing> Element for Input<T> {
    type RequestLayoutState = Font;
    type PrepaintState = Option<Painted>;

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
    ) -> (LayoutId, Font) {
        let font = window.text_style().font();
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        let Some((least, most)) = self.rows else {
            // As tall as it is given.
            style.size.height = relative(1.).into();
            return (window.request_layout(style, [], cx), font);
        };
        let (holder, key, measured) = (self.holder.clone(), self.key, font.clone());
        // As tall as the text, between the least and the most.
        let id = window.request_measured_layout(style, move |known, available, window, cx| {
            let width = known
                .width
                .or(match available.width {
                    AvailableSpace::Definite(width) => Some(width),
                    _ => None,
                })
                .unwrap_or(px(200.));
            let text = holder
                .read(cx)
                .typed(key, window)
                .map(|typed| typed.text)
                .unwrap_or_default();
            let lines = shape(&text, None, &measured, width, window);
            let row = line();
            let content = lines
                .iter()
                .map(|line| height_of(line, row))
                .sum::<Pixels>();
            size(width, content.clamp(row * least, row * most))
        });
        (id, font)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        font: &mut Font,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Painted> {
        let theme = theme();
        let Typed {
            text,
            selection,
            head,
            marked,
            layout,
            focused,
            hint,
        } = self.holder.read(cx).typed(self.key, window)?;
        let width = bounds.size.width;
        let lines = shape(&text, marked.as_ref(), font, width, window);
        let mut laid = layout.borrow_mut();
        let mut starts = Vec::with_capacity(lines.len());
        let mut start = 0;
        for line in &lines {
            starts.push(start);
            start += line.len() + 1;
        }
        let row = line();
        laid.line = row;
        laid.content = lines.iter().map(|line| height_of(line, row)).sum();
        laid.lines = lines;
        laid.starts = starts;
        laid.origin = bounds.origin;
        laid.view = bounds.size.height;
        // The caret is kept in view when it has moved or the text changed,
        // not when the text was only scrolled.
        let caret = laid.place_of(head);
        if laid.seen != Some((head, text.len())) {
            laid.seen = Some((head, text.len()));
            if caret.y < laid.scroll {
                laid.scroll = caret.y;
            } else if caret.y + row > laid.scroll + laid.view {
                laid.scroll = caret.y + row - laid.view;
            }
        }
        laid.scroll_by(px(0.));

        let in_window = |place: Point<Pixels>, laid: &Layout| {
            point(
                bounds.left() + place.x,
                bounds.top() + place.y - laid.scroll,
            )
        };
        // What is selected, a row at a time.
        let mut selected = Vec::new();
        if !selection.is_empty() {
            let from = laid.place_of(selection.start);
            let to = laid.place_of(selection.end);
            let mut top = from.y;
            while top <= to.y {
                let left = if top == from.y { from.x } else { px(0.) };
                let right = if top == to.y { to.x } else { width };
                if right > left {
                    selected.push(Bounds::new(
                        in_window(point(left, top), &laid),
                        size(right - left, row),
                    ));
                }
                top += row;
            }
        }
        let caret = focused.then(|| {
            Bounds::new(
                in_window(point(caret.x, caret.y + px(2.)), &laid),
                size(px(1.5), row - px(4.)),
            )
        });
        drop(laid);

        let hint = text.is_empty().then(|| {
            let run = TextRun {
                len: hint.len(),
                font: font.clone(),
                color: theme.text_muted,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            window
                .text_system()
                .shape_text(hint, font_size(), &[run], Some(width), Some(1))
                .ok()
                .and_then(|lines| lines.into_iter().next())
        });
        Some(Painted {
            layout,
            selection: selected,
            caret,
            hint: hint.flatten(),
        })
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Font,
        painted: &mut Option<Painted>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(painted) = painted else {
            return;
        };
        let theme = theme();
        // Typed text comes to whoever holds it while the field has the
        // keyboard.
        let focus = self.holder.read(cx).typing_focus();
        window.handle_input(
            &focus,
            ElementInputHandler::new(bounds, self.holder.clone()),
            cx,
        );
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for selected in &painted.selection {
                window.paint_quad(fill(*selected, theme.selection));
            }
            let layout = painted.layout.borrow();
            let row = layout.line;
            let mut top = bounds.top() - layout.scroll;
            for line in &layout.lines {
                let height = height_of(line, row);
                if top + height > bounds.top() && top < bounds.bottom() {
                    line.paint(
                        point(bounds.left(), top),
                        row,
                        TextAlign::Left,
                        None,
                        window,
                        cx,
                    )
                    .ok();
                }
                top += height;
            }
            if let Some(hint) = &painted.hint {
                hint.paint(bounds.origin, row, TextAlign::Left, None, window, cx)
                    .ok();
            }
            if let Some(caret) = painted.caret {
                window.paint_quad(fill(caret, theme.text));
            }
        });
    }
}

// ---- What input methods ask of a text being typed ----
//
// Each holder of a text answers the system through these, then does what
// is its own (forgets another selection, says nothing was refused).

/// The text in `range_utf16`, and that range moved to whole characters.
pub(crate) fn text_for_range(
    text: &TextArea,
    range_utf16: Range<usize>,
    adjusted_range: &mut Option<Range<usize>>,
) -> String {
    let range = text.from_utf16(range_utf16.start)..text.from_utf16(range_utf16.end);
    *adjusted_range = Some(text.to_utf16(range.start)..text.to_utf16(range.end));
    text.text()[range].to_string()
}

/// What is selected, in UTF-16.
pub(crate) fn selected_range(text: &TextArea) -> UTF16Selection {
    let range = text.selection();
    UTF16Selection {
        range: text.to_utf16(range.start)..text.to_utf16(range.end),
        reversed: text.is_reversed(),
    }
}

/// What is being composed, in UTF-16.
pub(crate) fn marked_range(
    text: &TextArea,
    composing: &Option<Range<usize>>,
) -> Option<Range<usize>> {
    let range = composing.as_ref()?;
    Some(text.to_utf16(range.start)..text.to_utf16(range.end))
}

/// The range the system names, or else what is being composed, or else
/// what is selected, in bytes; nothing is composed after.
fn range_of(
    text: &TextArea,
    composing: &mut Option<Range<usize>>,
    range_utf16: Option<Range<usize>>,
) -> Range<usize> {
    range_utf16
        .map(|range| text.from_utf16(range.start)..text.from_utf16(range.end))
        .or(composing.take())
        .unwrap_or(text.selection())
}

/// Puts what was typed in place of the range the system names.
pub(crate) fn replace_text(
    text: &mut TextArea,
    composing: &mut Option<Range<usize>>,
    range_utf16: Option<Range<usize>>,
    typed: &str,
) {
    let range = range_of(text, composing, range_utf16);
    text.replace(range, typed);
}

/// Puts what is being composed in place of the range the system names,
/// and selects what it says of it.
pub(crate) fn replace_and_mark(
    text: &mut TextArea,
    composing: &mut Option<Range<usize>>,
    range_utf16: Option<Range<usize>>,
    new_text: &str,
    new_selected_range_utf16: Option<Range<usize>>,
) {
    let range = range_of(text, composing, range_utf16);
    let start = range.start;
    text.replace(range, new_text);
    // What was just put in is still being composed: the next step
    // replaces it.
    *composing = (!new_text.is_empty()).then(|| start..start + new_text.len());
    if let Some(selected) = new_selected_range_utf16 {
        let within = |units: usize| {
            let bytes: usize = new_text
                .chars()
                .scan(0, |seen, character| {
                    let before = *seen;
                    *seen += character.len_utf16();
                    Some((before, character.len_utf8()))
                })
                .take_while(|(before, _)| *before < units)
                .map(|(_, bytes)| bytes)
                .sum();
            start + bytes
        };
        text.select(within(selected.start), within(selected.end));
    }
}

/// Where the range the system names is drawn.
pub(crate) fn bounds_for_range(
    text: &TextArea,
    layout: &Layout,
    range_utf16: Range<usize>,
) -> Bounds<Pixels> {
    let range = text.from_utf16(range_utf16.start)..text.from_utf16(range_utf16.end);
    layout.bounds_of(range)
}

/// The character under `point` in the window, in UTF-16.
pub(crate) fn index_for_point(text: &TextArea, layout: &Layout, point: Point<Pixels>) -> usize {
    text.to_utf16(layout.index_at(point))
}

impl EntityInputHandler for AssistantPanel {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        adjusted_range: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let message = &self.shown()?.message;
        Some(text_for_range(message, range_utf16, adjusted_range))
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(selected_range(&self.shown()?.message))
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        let chat = self.shown()?;
        marked_range(&chat.message, &chat.composing)
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        if let Some(chat) = self.shown_mut() {
            chat.composing = None;
        }
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(chat) = self.shown_mut() else {
            return;
        };
        // One selection at a time: the message's from now on.
        chat.selection = None;
        replace_text(&mut chat.message, &mut chat.composing, range_utf16, text);
        chat.refused = None;
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(chat) = self.shown_mut() else {
            return;
        };
        chat.selection = None;
        replace_and_mark(
            &mut chat.message,
            &mut chat.composing,
            range_utf16,
            new_text,
            new_selected_range_utf16,
        );
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        _element_bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let chat = self.shown()?;
        Some(bounds_for_range(
            &chat.message,
            &chat.layout.borrow(),
            range_utf16,
        ))
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let chat = self.shown()?;
        Some(index_for_point(&chat.message, &chat.layout.borrow(), point))
    }

    fn accepts_text_input(&self, _: &mut Window, _: &mut Context<Self>) -> bool {
        self.shown().is_some()
    }
}
