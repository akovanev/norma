//! Zooming the text in and out: View → Zoom In, Zoom Out and Reset Zoom,
//! their keys, and Cmd/Ctrl with the wheel over the text. The zoom itself
//! is in `display` (`zoom_by`, `set_zoom`), where the size is read, and
//! what is zoomed outside the text (previews, the assistant) in
//! `ui::zoom`; here is what the editor shows of it: the percentage for a
//! moment over the text when it changes, and while it is not 100%, a
//! small label in the corner that sets it back.

use std::time::Duration;

use gpui::{Context, Div, MouseButton, Pixels, ScrollEvent, Task, div, prelude::*, px};

use super::{
    Editor,
    display::{HEADER_HEIGHT, set_zoom, zoom, zoom_by},
};
use crate::ui::{theme::theme, zoom::WheelSteps};

/// How long the percentage is shown over the text after a change.
pub const ZOOM_NOTE_TIME: Duration = Duration::from_millis(1500);
/// Room between the label that sets the zoom back and the corner.
pub const ZOOM_LABEL_MARGIN: f32 = 8.;

/// What the editor keeps of zooming.
#[derive(Default)]
pub(super) struct ZoomState {
    /// The percentage is shown over the text until this ends; dropping it
    /// (a newer change) keeps it shown for longer.
    note: Option<Task<()>>,
    /// How far the wheel has gone towards the next step.
    wheel: WheelSteps,
}

impl Editor {
    /// Zooms in (`steps` > 0) or out, as far as the zoom goes.
    pub fn zoom(&mut self, steps: i32, cx: &mut Context<Self>) {
        if zoom_by(steps) {
            cx.refresh_windows();
        }
        // Shown even when nothing changed, so that it says why.
        self.show_zoom(cx);
    }

    /// Draws the text at the size chosen in Settings again.
    pub fn reset_zoom(&mut self, cx: &mut Context<Self>) {
        if set_zoom(100) {
            cx.refresh_windows();
        }
        self.show_zoom(cx);
    }

    /// How far the text is zoomed, in percent.
    pub fn zoom_percent(&self) -> u32 {
        zoom()
    }

    /// Whether the percentage is being shown over the text. For tests.
    pub fn shows_zoom(&self) -> bool {
        self.zoom.note.is_some()
    }

    fn show_zoom(&mut self, cx: &mut Context<Self>) {
        self.zoom.note = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(ZOOM_NOTE_TIME).await;
            this.update(cx, |this, cx| {
                this.zoom.note = None;
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    /// Cmd/Ctrl and the wheel over the text, a preview or the assistant's
    /// conversation (`zoom::WheelSteps`).
    pub(crate) fn zoom_by_wheel(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        let steps = self.zoom.wheel.of(event);
        if steps != 0 {
            self.zoom(steps, cx);
        }
    }

    /// The percentage over the text, for a moment after a change, and the
    /// label in the corner while the text is zoomed. Drawn over all the
    /// panes, outside the `Editor` key context.
    pub(super) fn render_zoom(&self, cx: &mut Context<Self>) -> Vec<Div> {
        let theme = theme();
        let percent = zoom();
        let mut shown = Vec::new();
        if self.zoom.note.is_some() {
            // Not interactive: clicks go through to the text under it.
            shown.push(
                div()
                    .absolute()
                    .top(px(HEADER_HEIGHT + 16.))
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .px_4()
                            .py_2()
                            .rounded_md()
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.sidebar)
                            .shadow_md()
                            .text_size(px(16.))
                            .text_color(theme.text)
                            .child(format!("{percent}%")),
                    ),
            );
        }
        if percent != 100 {
            shown.push(
                div().absolute().bottom(margin()).right(margin()).child(
                    div()
                        .id("reset-zoom")
                        .occlude()
                        .px_2()
                        .py_0p5()
                        .rounded_sm()
                        .border_1()
                        .border_color(theme.border)
                        .bg(theme.sidebar)
                        .hover(|style| style.bg(theme.hover))
                        .cursor_pointer()
                        .text_size(px(11.))
                        .text_color(theme.text_muted)
                        // The press is not the text's: it would move the
                        // caret or make the pane under it the active one.
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(|this, _, _, cx| this.reset_zoom(cx)))
                        .child(format!("{percent}%")),
                ),
            );
        }
        shown
    }
}

fn margin() -> Pixels {
    px(ZOOM_LABEL_MARGIN)
}
