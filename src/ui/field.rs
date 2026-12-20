//! What the single-line fields with a selection share (the find bar's and
//! Find in Files'): where the text of a field was painted, so that a place
//! under the mouse is a byte of it; what the mouse and the keys that move
//! the caret do to it; and its text drawn with what is selected marked.
//!
//! The text itself, its caret and its selection are a
//! [`TextField`], which knows nothing of this.

use std::{cell::RefCell, ops::Range, rc::Rc};

use gpui::{
    App, Canvas, ClipboardItem, Context, DispatchPhase, Div, Entity, HighlightStyle, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, ShapedLine, SharedString, StyledText,
    TextRun, canvas, div, prelude::*, px,
};

use super::theme::theme;
use crate::model::text_field::TextField;

/// How wide the caret is drawn between the two parts of the text.
pub(crate) const CARET_WIDTH: f32 = 1.;

/// Where the text of a field was last painted: kept by the view, written
/// as the field is painted ([`measure`]), read when the mouse is pressed
/// or dragged in it.
#[derive(Clone, Default)]
pub(crate) struct Spot(Rc<RefCell<Option<Painted>>>);

struct Painted {
    /// Where the text starts, in the window.
    left: Pixels,
    /// The middle of the field from top to bottom, in the window.
    middle: Pixels,
    /// The whole text, laid out in the font and size it is drawn in.
    line: ShapedLine,
    /// The byte the caret is drawn at, and how wide: what comes after it
    /// is that much further right.
    caret: usize,
    caret_width: Pixels,
}

impl Spot {
    /// The byte of the text nearest to `x` of the window, between two
    /// characters. Nothing before the field was painted.
    pub(crate) fn byte_at(&self, x: Pixels) -> Option<usize> {
        let painted = self.0.borrow();
        let painted = painted.as_ref()?;
        let mut x = x - painted.left;
        let caret_x = painted.line.x_for_index(painted.caret);
        if x > caret_x {
            x = (x - painted.caret_width).max(caret_x);
        }
        Some(painted.line.closest_index_for_x(x.max(px(0.))))
    }

    /// Where in the window the byte `index` of the text is drawn. For
    /// tests, which click there.
    pub(crate) fn x_of(&self, index: usize) -> Option<f32> {
        let painted = self.0.borrow();
        let painted = painted.as_ref()?;
        let mut x = painted.left + painted.line.x_for_index(index);
        if index > painted.caret {
            x += painted.caret_width;
        }
        Some(f32::from(x))
    }

    /// The middle of the field from top to bottom, in the window. For
    /// tests, which click there.
    pub(crate) fn y_middle(&self) -> Option<f32> {
        Some(f32::from(self.0.borrow().as_ref()?.middle))
    }
}

/// An element as wide as nothing, to be the first child of a field, before
/// its text: as it is painted it lays out the field's text in the font and
/// size of the field, and leaves that and where it starts in `spot`.
/// `caret_width` is how wide the caret between the two parts is drawn.
pub(crate) fn measure(spot: &Spot, field: &TextField, caret_width: f32) -> Canvas<()> {
    let spot = spot.clone();
    let text = SharedString::from(field.text().to_string());
    let caret = field.caret();
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            // The style of the text is only known while painting.
            let style = window.text_style();
            let size = style.font_size.to_pixels(window.rem_size());
            let run = TextRun {
                len: text.len(),
                font: style.font(),
                color: style.color,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let line = window.text_system().shape_line(text, size, &[run], None);
            *spot.0.borrow_mut() = Some(Painted {
                left: bounds.origin.x,
                middle: bounds.center().y,
                line,
                caret,
                caret_width: px(caret_width),
            });
        },
    )
    .flex_none()
    .w(px(0.))
    .h_full()
}

/// The mouse was pressed in a field: once puts the caret there (with
/// Shift, selects up to there), twice selects the word, three times
/// everything. Whether a drag from here goes on selecting.
pub(crate) fn press(field: &mut TextField, spot: &Spot, event: &MouseDownEvent) -> bool {
    let Some(at) = spot.byte_at(event.position.x) else {
        return false;
    };
    match event.click_count {
        0 | 1 if event.modifiers.shift => field.select_to(at),
        0 | 1 => field.set_caret(at),
        2 => {
            field.select_word_at(at);
            return false;
        }
        _ => {
            field.select_all();
            return false;
        }
    }
    true
}

/// The mouse moved to `x` of the window with the button held since a
/// press in the field.
pub(crate) fn drag_to(field: &mut TextField, spot: &Spot, x: Pixels) {
    if let Some(at) = spot.byte_at(x) {
        field.select_to(at);
    }
}

/// Hears the mouse for `view` anywhere in the window, for as long as it is
/// drawn: `moved` with where the pointer is while the button is held,
/// `released` when it is let go. Draw it only while a field is selecting.
/// A move with the button no longer held ends it too: the release may
/// have come before this was first drawn.
pub(crate) fn follow_drag<V: 'static>(
    view: Entity<V>,
    moved: fn(&mut V, Pixels, &mut Context<V>),
    released: fn(&mut V, &mut Context<V>),
) -> Canvas<()> {
    canvas(
        |_, _, _| (),
        move |_, _, window, _| {
            let on_move = view.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if phase != DispatchPhase::Capture {
                    return;
                }
                if event.pressed_button == Some(MouseButton::Left) {
                    on_move.update(cx, |view, cx| moved(view, event.position.x, cx));
                } else {
                    on_move.update(cx, released);
                }
            });
            window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture {
                    view.update(cx, released);
                }
            });
        },
    )
    .absolute()
    .size_0()
}

/// What a key that moves the caret does: with Shift it selects. Whether
/// `key` was such a key.
pub(crate) fn move_key(field: &mut TextField, key: &str, shift: bool) -> bool {
    match (key, shift) {
        ("left", false) => field.move_left(),
        ("left", true) => field.select_left(),
        ("right", false) => field.move_right(),
        ("right", true) => field.select_right(),
        ("home", false) => field.move_to_start(),
        ("home", true) => field.select_to_start(),
        ("end", false) => field.move_to_end(),
        ("end", true) => field.select_to_end(),
        _ => return false,
    }
    true
}

/// Puts what is selected on the clipboard. Whether anything was.
pub(crate) fn copy(field: &TextField, cx: &mut App) -> bool {
    if !field.has_selection() {
        return false;
    }
    cx.write_to_clipboard(ClipboardItem::new_string(field.selected_text().to_string()));
    true
}

/// Puts what is selected on the clipboard and takes it out of the field.
/// Whether the text changed.
pub(crate) fn cut(field: &mut TextField, cx: &mut App) -> bool {
    copy(field, cx) && field.delete_selection()
}

/// The text before the caret and the text after it, each as wide as it is
/// and no wider, with what is selected marked if `marked` (the field has
/// the keyboard). The caret goes between them.
pub(crate) fn parts(field: &TextField, marked: bool) -> (Div, Div) {
    let (before, after) = field.around_caret();
    let selection = field.selection();
    let caret = field.caret();
    // What is selected is all on one side of the caret.
    let (in_before, in_after) = if !marked || selection.is_empty() {
        (None, None)
    } else if selection.end <= caret {
        (Some(selection), None)
    } else {
        (None, Some(0..selection.end - caret))
    };
    (part(before, in_before), part(after, in_after))
}

fn part(text: &str, selected: Option<Range<usize>>) -> Div {
    let piece = div().flex_none().whitespace_nowrap();
    let shown = SharedString::from(text.to_string());
    match selected {
        Some(range) => piece.child(StyledText::new(shown).with_highlights([(
            range,
            HighlightStyle {
                background_color: Some(theme().selection),
                ..Default::default()
            },
        )])),
        None => piece.child(shown),
    }
}
