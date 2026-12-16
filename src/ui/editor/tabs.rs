//! The row of tabs above the text, one for each open file.

use gpui::{
    Bounds, ClickEvent, Context, Div, MouseButton, MouseDownEvent, Pixels, SharedString, Stateful,
    div, prelude::*, px,
};

use super::{Editor, display::HEADER_HEIGHT};
use crate::{model::paths::display_name, ui::theme::theme};

impl Editor {
    /// Shows the file whose tab is `step` tabs to the right of the one
    /// being shown (to the left if negative), going round at the ends.
    pub fn show_neighbour(&mut self, step: isize, cx: &mut Context<Self>) {
        let count = self.files.len() as isize;
        if count == 0 {
            return;
        }
        let index = (self.active as isize + step).rem_euclid(count) as usize;
        let id = self.files[index].id;
        self.show(index, cx);
        self.reload_if_changed(id, cx);
    }

    /// Where in the window the tab at `index` is drawn. For tests that
    /// click on tabs, which are as wide as their names.
    pub fn tab_bounds(&self, index: usize) -> Option<Bounds<Pixels>> {
        let bounds = self.tabs_scroll.bounds_for_item(index)?;
        Some(bounds + self.tabs_scroll.offset())
    }

    /// The row of tabs. A handful of small elements each, so all of them
    /// are built; the row scrolls sideways when they don't fit.
    pub(super) fn render_tabs(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        div()
            .id("tabs")
            .h(px(HEADER_HEIGHT))
            .flex_none()
            .flex()
            .bg(theme().sidebar)
            .overflow_x_scroll()
            .track_scroll(&self.tabs_scroll)
            .children((0..self.files.len()).map(|index| self.render_tab(index, cx)))
    }

    fn render_tab(&self, index: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = theme();
        let file = &self.files[index];
        let id = file.id;
        let shown = index == self.active;
        let dirty = file.is_dirty();
        let group = SharedString::from(format!("tab-{index}"));
        // Files of the same name are told apart by their folders.
        let name = file.path.file_name();
        let folder = self
            .files
            .iter()
            .any(|other| other.id != id && other.path.file_name() == name)
            .then(|| file.path.parent().map(display_name))
            .flatten();

        // Where the × is. A dot there marks changes that are not saved yet;
        // on a file with nothing to save, the × shows only on the tab being
        // shown or under the mouse.
        let close = div()
            .id(("close-tab", index))
            .w(px(18.))
            .h(px(18.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded_sm()
            .hover(|style| style.bg(theme.border))
            .when(!dirty && !shown, |close| {
                close
                    .opacity(0.)
                    .group_hover(group.clone(), |style| style.opacity(1.))
            })
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                // Not also a click on the tab, which would show it.
                cx.stop_propagation();
                this.close(id, window, cx);
            }))
            .child(if dirty { "●" } else { "×" });

        div()
            .id(index)
            .group(group.clone())
            .h_full()
            .flex_none()
            .pl_3()
            .pr_1()
            .flex()
            .items_center()
            .gap_1p5()
            .whitespace_nowrap()
            .border_r_1()
            .border_color(theme.border)
            .relative()
            // A line along the top marks the tab being shown.
            .when(shown, |tab| {
                tab.bg(theme.background).child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .w_full()
                        .h(px(1.))
                        .bg(theme.accent),
                )
            })
            .when(!shown, |tab| {
                tab.text_color(theme.text_muted)
                    .hover(|style| style.bg(theme.hover))
            })
            .on_click(
                cx.listener(move |this, _: &ClickEvent, window, cx| this.activate(id, window, cx)),
            )
            // The middle button closes a tab.
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |this, _: &MouseDownEvent, window, cx| this.close(id, window, cx)),
            )
            // An exclamation mark for changes that could not be saved.
            .children(
                file.problem
                    .is_some()
                    .then(|| div().text_color(theme.warning).child("!")),
            )
            .child(SharedString::from(display_name(&file.path)))
            .children(folder.map(|folder| {
                div()
                    .text_size(px(11.))
                    .text_color(theme.text_muted)
                    .child(SharedString::from(folder))
            }))
            .child(close)
    }
}
