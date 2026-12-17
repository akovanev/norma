//! The field a message to the assistant is typed in: several lines that
//! wrap at the width of the panel, a caret, a selection, and text taken
//! from the system as the editor takes it, so that dead keys and input
//! methods work.
//!
//! What the text is, is in the model (`model::text_area`). Where its
//! lines wrap is only known once the field has been laid out, so it is an
//! element of its own, which leaves what it worked out in a [`Layout`]
//! for the mouse and the arrow keys to ask.

use std::{cell::RefCell, ops::Range, rc::Rc};

use gpui::{
    App, AvailableSpace, Bounds, ContentMask, Context, Element, ElementId, ElementInputHandler,
    Entity, EntityInputHandler, Font, GlobalElementId, InspectorElementId, LayoutId, Pixels, Point,
    SharedString, Style, TextAlign, TextRun, UTF16Selection, UnderlineStyle, Window, WrappedLine,
    fill, point, px, relative, size,
};

use super::{AssistantPanel, ChatId};
use crate::ui::{theme::theme, zoom::zoomed};

/// How tall a row of the message is, and the size of its letters, at
/// 100%: both grow and shrink with the zoom ([`line`], [`font_size`]).
const LINE: f32 = 20.;
const FONT_SIZE: f32 = 13.;
/// How many rows the field shows at the least and at the most; a longer
/// message scrolls.
const MIN_ROWS: f32 = 2.;
const MAX_ROWS: f32 = 8.;

/// How tall a row of the message is now, in whole pixels.
pub(super) fn line() -> Pixels {
    zoomed(LINE).round()
}

fn font_size() -> Pixels {
    zoomed(FONT_SIZE)
}

/// Where the rows of a message were last drawn.
#[derive(Default)]
pub(super) struct Layout {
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
    pub(super) fn index_at(&self, position: Point<Pixels>) -> usize {
        self.index_at_place(point(
            position.x - self.origin.x,
            position.y - self.origin.y + self.scroll,
        ))
    }

    /// The place one row above `index`, or the start of the text.
    pub(super) fn above(&self, index: usize) -> usize {
        let place = self.place_of(index);
        if place.y < self.line / 2. {
            return 0;
        }
        self.index_at_place(point(place.x, place.y - self.line / 2.))
    }

    /// The place one row below `index`, or the end of the text.
    pub(super) fn below(&self, index: usize) -> usize {
        let place = self.place_of(index);
        let below = place.y + self.line * 1.5;
        if below >= self.content {
            return self.len();
        }
        self.index_at_place(point(place.x, below))
    }

    /// Scrolls the text by `delta`, as far as there is text.
    pub(super) fn scroll_by(&mut self, delta: Pixels) {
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

/// The field itself.
pub(super) struct Input {
    pub(super) panel: Entity<AssistantPanel>,
    pub(super) chat: ChatId,
}

/// What is painted of the field.
pub(super) struct Painted {
    layout: Rc<RefCell<Layout>>,
    selection: Vec<Bounds<Pixels>>,
    caret: Option<Bounds<Pixels>>,
    /// What an empty field says, in its place.
    hint: Option<WrappedLine>,
}

impl Element for Input {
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
        let (panel, chat, measured) = (self.panel.clone(), self.chat, font.clone());
        // As tall as the message, between the least and the most.
        let id = window.request_measured_layout(style, move |known, available, window, cx| {
            let width = known
                .width
                .or(match available.width {
                    AvailableSpace::Definite(width) => Some(width),
                    _ => None,
                })
                .unwrap_or(px(200.));
            let text = panel
                .read(cx)
                .message_of(chat)
                .map(|(text, ..)| text)
                .unwrap_or_default();
            let lines = shape(&text, None, &measured, width, window);
            let row = line();
            let content = lines
                .iter()
                .map(|line| height_of(line, row))
                .sum::<Pixels>();
            size(width, content.clamp(row * MIN_ROWS, row * MAX_ROWS))
        });
        let _ = cx;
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
        let panel = self.panel.read(cx);
        let (text, selection, head, marked, layout) = panel.message_of(self.chat)?;
        let focused = panel.focus.is_focused(window);
        let hint = panel.hint_of(self.chat);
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
        // Typed text comes to the panel while the field has the keyboard.
        let focus = self.panel.read(cx).focus.clone();
        window.handle_input(
            &focus,
            ElementInputHandler::new(bounds, self.panel.clone()),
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

impl EntityInputHandler for AssistantPanel {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        adjusted_range: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let message = &self.shown()?.message;
        let range = message.from_utf16(range_utf16.start)..message.from_utf16(range_utf16.end);
        *adjusted_range = Some(message.to_utf16(range.start)..message.to_utf16(range.end));
        Some(message.text()[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let message = &self.shown()?.message;
        let range = message.selection();
        Some(UTF16Selection {
            range: message.to_utf16(range.start)..message.to_utf16(range.end),
            reversed: message.is_reversed(),
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        let chat = self.shown()?;
        let range = chat.composing.as_ref()?;
        Some(chat.message.to_utf16(range.start)..chat.message.to_utf16(range.end))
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
        // The given range, or else what is being composed, or else what
        // is selected.
        let message = &mut chat.message;
        let range = range_utf16
            .map(|range| message.from_utf16(range.start)..message.from_utf16(range.end))
            .or(chat.composing.take())
            .unwrap_or(message.selection());
        message.replace(range, text);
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
        let message = &mut chat.message;
        let range = range_utf16
            .map(|range| message.from_utf16(range.start)..message.from_utf16(range.end))
            .or(chat.composing.take())
            .unwrap_or(message.selection());
        let start = range.start;
        message.replace(range, new_text);
        // What was just put in is still being composed: the next step
        // replaces it.
        chat.composing = (!new_text.is_empty()).then(|| start..start + new_text.len());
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
            message.select(within(selected.start), within(selected.end));
        }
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
        let message = &chat.message;
        let range = message.from_utf16(range_utf16.start)..message.from_utf16(range_utf16.end);
        Some(chat.layout.borrow().bounds_of(range))
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let chat = self.shown()?;
        let index = chat.layout.borrow().index_at(point);
        Some(chat.message.to_utf16(index))
    }

    fn accepts_text_input(&self, _: &mut Window, _: &mut Context<Self>) -> bool {
        self.shown().is_some()
    }
}
