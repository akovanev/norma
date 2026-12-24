//! The zoom outside the text of files: the previews and what is said to
//! the assistant are drawn larger and smaller with it. The zoom itself is
//! the editor's (`editor::display::zoom`), one for the whole app. The size
//! of the code font chosen in Settings is not used for previews; what is
//! said to the assistant is drawn at it as well ([`conversation_factor`]:
//! the zoom times the size chosen over the default, so 1 at 13 and 100%).
//!
//! What is zoomed is drawn inside [`Zoomed`], which makes a rem as much
//! larger as the zoom is: its sizes are written in rems ([`scaled`]),
//! the spacing of GPUI's own (`gap_3`, `px_2`…) is in rems already. At
//! 100% a rem is 16 pixels, as everywhere else, so nothing moves. What
//! is shaped by hand takes [`zoomed`] pixels instead.

use std::{cell::Cell, ops::Deref};

use gpui::{
    AnyElement, App, Bounds, DispatchPhase, Element, ElementId, GlobalElementId, HitboxBehavior,
    InspectorElementId, IntoElement, LayoutId, ListState, Pixels, Rems, ScrollDelta, ScrollEvent,
    TouchPhase, Window, canvas, prelude::*, px, rems,
};

use super::editor::display::{font_size, zoom};
use crate::model::settings::DEFAULT_FONT_SIZE;

/// How many pixels a rem is, unzoomed.
const REM: f32 = 16.;
/// How far a trackpad has to scroll, with Cmd/Ctrl held, for one step.
const PIXELS_PER_STEP: f32 = 40.;

/// How much larger than at 100% things are drawn: 1 at 100%.
pub fn factor() -> f32 {
    zoom() as f32 / 100.
}

/// How much larger than at 100% and the default size of the code font the
/// assistant's conversation is drawn: the zoom, and the size chosen in
/// Settings over the default. Exactly 1 at 13 and 100%.
pub fn conversation_factor() -> f32 {
    // The code font's size is the size chosen, zoomed, already.
    font_size() / DEFAULT_FONT_SIZE as f32
}

/// A text of the sheets (Setup's MCP Servers, Orchestration, Profile) and of the
/// welcome that is `size` pixels at the default size of the code font and
/// 100%: the size of the conversation's own text (the code font's, zoomed)
/// plus how far `size` is from the default 13, so the main text (13) is the
/// conversation's and the smaller and larger ones keep their distance from
/// it. The one place that works those sizes out.
pub fn sheet_text(size: f32) -> Pixels {
    px((font_size() + size - DEFAULT_FONT_SIZE as f32).max(MIN_SHEET_TEXT))
}

/// The height (or width) of something of the sheets that holds text and is
/// `size` pixels at the default size of the code font and 100%, in whole
/// pixels: it grows with the conversation's text, as `explorer_height`
/// does for the sidebar's.
pub fn sheet_height(size: f32) -> f32 {
    (size * conversation_factor()).round()
}

/// The least a text of a sheet is drawn at.
const MIN_SHEET_TEXT: f32 = 6.;

/// `size` pixels at 100%, zoomed: for what is measured and shaped by
/// hand, outside any [`Zoomed`].
pub fn zoomed(size: f32) -> Pixels {
    px(size * factor())
}

/// A length that is `size` pixels at 100%, inside [`Zoomed`]: a text size,
/// or the size of something that holds text.
pub fn scaled(size: f32) -> Rems {
    rems(size / REM)
}

/// `child`, drawn at the zoom.
pub fn at_zoom(child: impl IntoElement) -> Zoomed {
    at_factor(factor(), child)
}

/// `child`, drawn `factor` times as large as at 100%: a rem is `factor`
/// times 16 pixels in it. [`at_zoom`] is this at the zoom's [`factor`].
pub fn at_factor(factor: f32, child: impl IntoElement) -> Zoomed {
    Zoomed {
        child: child.into_any_element(),
        rem: px(REM * factor),
    }
}

/// An element whose rems are zoomed, for laying out, placing and painting
/// what is in it. Sizes in pixels inside it stay as they are.
pub struct Zoomed {
    child: AnyElement,
    /// How large a rem is inside it.
    rem: Pixels,
}

impl Element for Zoomed {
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
        let id = window.with_rem_size(Some(self.rem), |window| {
            self.child.request_layout(window, cx)
        });
        (id, ())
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
        window.with_rem_size(Some(self.rem), |window| {
            self.child.prepaint(window, cx);
        });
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
        window.with_rem_size(Some(self.rem), |window| self.child.paint(window, cx));
    }
}

/// The state of a `list` drawn at the zoom: the heights it measured are
/// measured again when the zoom has changed since, keeping the place
/// scrolled to in proportion. Asked for as it is drawn ([`Self::at_zoom`],
/// or [`Self::at`] with the factor it is drawn at), so that however the
/// zoom or the size changed (a key, the wheel, a workspace opened again,
/// Settings), and whether the list was shown then or not, it is seen to.
pub struct ZoomedList {
    state: ListState,
    /// The factor its items were last measured at.
    measured_at: Cell<f32>,
}

impl ZoomedList {
    pub fn new(state: ListState) -> Self {
        Self {
            state,
            measured_at: Cell::new(factor()),
        }
    }

    /// The state, its items measured again if the zoom changed.
    pub fn at_zoom(&self) -> ListState {
        self.at(factor())
    }

    /// The state, its items measured again if they were measured at
    /// another factor than `factor` (that of the [`Zoomed`] it is drawn in).
    pub fn at(&self, factor: f32) -> ListState {
        if self.measured_at.replace(factor) != factor {
            self.state.remeasure();
        }
        self.state.clone()
    }
}

impl Deref for ZoomedList {
    type Target = ListState;

    fn deref(&self) -> &ListState {
        &self.state
    }
}

/// How far Cmd/Ctrl and the wheel have gone towards the next step of
/// zooming.
#[derive(Default)]
pub struct WheelSteps {
    scrolled: f32,
}

impl WheelSteps {
    /// The steps `event` makes: a notch of a wheel is a step, and so is
    /// every [`PIXELS_PER_STEP`] a trackpad scrolls. Up zooms in.
    pub fn of(&mut self, event: &ScrollEvent) -> i32 {
        match event.delta {
            ScrollDelta::Lines(lines) if lines.y != 0. => lines.y.signum() as i32,
            ScrollDelta::Lines(_) => 0,
            ScrollDelta::Pixels(pixels) => {
                let moved = f32::from(pixels.y);
                // A new gesture, or the other way, starts counting again.
                if event.touch_phase == TouchPhase::Started
                    || moved.signum() != self.scrolled.signum()
                {
                    self.scrolled = 0.;
                }
                self.scrolled += moved;
                let steps = (self.scrolled / PIXELS_PER_STEP).trunc();
                self.scrolled -= steps * PIXELS_PER_STEP;
                steps as i32
            }
        }
    }
}

/// Over all of its parent, which has to be `relative`: Cmd/Ctrl and the
/// wheel there are given to `zoom`, and do not also scroll (they are
/// taken before what is under it has them). Hides nothing under it.
pub fn wheel_zooms(
    zoom: impl Fn(&ScrollEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |_, hitbox, window, _| {
            window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture
                    && event.modifiers.secondary(cx)
                    && hitbox.should_handle_scroll(window)
                {
                    cx.stop_propagation();
                    zoom(event, window, cx);
                }
            });
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}
