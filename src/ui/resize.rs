//! Dragging the line between two parts of the window to give one of them
//! more room.
//!
//! The line itself is a pixel wide, too thin to catch, so each of the two
//! parts lays a [`grip`] along its side of it. While one is held, the part
//! that owns the size draws a [`follow`], which hears the mouse wherever in
//! the window it goes.

use gpui::{
    App, Canvas, CursorStyle, DispatchPhase, Div, ElementId, Entity, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, Stateful, Window, canvas, div, prelude::*, px,
};

use super::theme::theme;

/// How far a grip reaches into its part of the window.
pub(crate) const GRIP: f32 = 4.;

/// Which side of its part of the window a grip lies along.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Edge {
    Left,
    Right,
    Top,
    Bottom,
}

/// A strip along `edge` of the element it is a child of, which must be
/// `relative`, to be the last child, so that it lies over the others.
/// `held` is whether the line is being dragged right now, which it shows.
pub(crate) fn grip(
    id: impl Into<ElementId>,
    edge: Edge,
    held: bool,
    on_down: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let theme = theme();
    let strip = div().id(id).absolute();
    let strip = match edge {
        Edge::Left => strip.left_0().top_0().h_full().w(px(GRIP)),
        Edge::Right => strip.right_0().top_0().h_full().w(px(GRIP)),
        Edge::Top => strip.top_0().left_0().w_full().h(px(GRIP)),
        Edge::Bottom => strip.bottom_0().left_0().w_full().h(px(GRIP)),
    };
    // The half next to the line lights up, so that the two grips of a
    // line light up as one.
    let mark = div().absolute().bg(theme.accent);
    let mark = match edge {
        Edge::Left => mark.left_0().top_0().h_full().w(px(GRIP / 2.)),
        Edge::Right => mark.right_0().top_0().h_full().w(px(GRIP / 2.)),
        Edge::Top => mark.top_0().left_0().w_full().h(px(GRIP / 2.)),
        Edge::Bottom => mark.bottom_0().left_0().w_full().h(px(GRIP / 2.)),
    };
    let group = "grip";
    strip
        .group(group)
        .cursor(match edge {
            Edge::Left | Edge::Right => CursorStyle::ResizeColumn,
            Edge::Top | Edge::Bottom => CursorStyle::ResizeRow,
        })
        // What lies under the strip must not take the press as well: it
        // would start a selection, or scroll.
        .occlude()
        .on_mouse_down(MouseButton::Left, move |event, window, cx| {
            cx.stop_propagation();
            on_down(event, window, cx);
        })
        .child(if held {
            mark
        } else {
            mark.invisible().group_hover(group, |style| style.visible())
        })
}

/// As `follow`, but `moved` is given the whole event, so it can tell
/// whether a button is still held.
pub(crate) fn follow_event<V: 'static>(
    view: Entity<V>,
    moved: fn(&mut V, &MouseMoveEvent, &mut Window, &mut gpui::Context<V>),
    released: fn(&mut V, &mut gpui::Context<V>),
) -> Canvas<()> {
    canvas(
        |_, _, _| (),
        move |_, _, window, _| {
            let on_move = view.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture {
                    on_move.update(cx, |view, cx| moved(view, event, window, cx));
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

/// Hears the mouse for `view` for as long as it is drawn, anywhere in the
/// window: `moved` as the pointer moves, `released` when the button is let
/// go. Draw it only while something is being dragged.
pub(crate) fn follow<V: 'static>(
    view: Entity<V>,
    moved: fn(&mut V, Point<Pixels>, &mut Window, &mut gpui::Context<V>),
    released: fn(&mut V, &mut gpui::Context<V>),
) -> Canvas<()> {
    canvas(
        |_, _, _| (),
        move |_, _, window, _| {
            let on_move = view.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture {
                    on_move.update(cx, |view, cx| moved(view, event.position, window, cx));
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
