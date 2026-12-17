//! The row of tabs above the text, one for each open file.

use gpui::{
    Bounds, ClickEvent, Context, Div, MouseButton, MouseDownEvent, Pixels, SharedString, Stateful,
    Window, div, prelude::*, px,
};

use super::{Editor, FileId, display::HEADER_HEIGHT};
use crate::{model::paths::display_name, ui::theme::theme};

/// A tab that is being dragged along the row.
#[derive(Clone, Copy)]
struct DraggedTab(FileId);

/// What follows the mouse while a tab is dragged: its name.
struct TabPreview {
    name: SharedString,
}

impl Render for TabPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let theme = theme();
        div()
            .h(px(HEADER_HEIGHT - 4.))
            .px_3()
            .flex()
            .items_center()
            .bg(theme.selected)
            .border_1()
            .border_color(theme.border)
            .rounded_sm()
            .text_color(theme.text)
            .text_size(px(13.))
            .opacity(0.9)
            .child(self.name.clone())
    }
}

impl Editor {
    /// Moves the tab of the file `id` to the place `to` in the row, counted
    /// as the row will be afterwards. The file being shown stays shown.
    pub fn move_tab(&mut self, id: FileId, to: usize, cx: &mut Context<Self>) {
        let Some(from) = self.index_of(id) else {
            return;
        };
        let to = to.min(self.files.len() - 1);
        if from == to {
            return;
        }
        let shown = self.files.get(self.active).map(|file| file.id);
        let file = self.files.remove(from);
        self.files.insert(to, file);
        if let Some(index) = shown.and_then(|shown| self.index_of(shown)) {
            self.active = index;
        }
        cx.notify();
    }

    /// Moves the dragged tab `id` to where the tab of `onto` is, which
    /// makes room by moving towards where the dragged one came from.
    fn drop_tab(&mut self, id: FileId, onto: FileId, cx: &mut Context<Self>) {
        if let Some(to) = self.index_of(onto) {
            self.move_tab(id, to, cx);
        }
    }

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
            // A tab dropped on the empty part of the row goes to the end.
            .on_drop(cx.listener(|this, dragged: &DraggedTab, _, cx| {
                this.move_tab(dragged.0, usize::MAX, cx)
            }))
            .children((0..self.files.len()).map(|index| self.render_tab(index, cx)))
    }

    fn render_tab(&self, index: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = theme();
        let file = &self.files[index];
        let id = file.id;
        let shown = index == self.active;
        let dirty = file.is_dirty();
        // Named after the file, not its place, which changes when a tab is
        // dragged or closed.
        let group = SharedString::from(format!("tab-{}", id.0));
        let label = SharedString::from(display_name(&file.path));
        let preview = label.clone();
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
            .id(("close-tab", id.0))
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
            .id(("tab", id.0))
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
            // Tabs are put in another order by dragging one onto another.
            .on_drag(DraggedTab(id), move |_, _, _, cx| {
                let name = preview.clone();
                cx.new(|_| TabPreview { name })
            })
            .drag_over::<DraggedTab>(move |style, dragged, _, _| {
                if dragged.0 == id {
                    style
                } else {
                    style.bg(theme.selected)
                }
            })
            .on_drop(cx.listener(move |this, dragged: &DraggedTab, _, cx| {
                this.drop_tab(dragged.0, id, cx)
            }))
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
            .child(label)
            .children(folder.map(|folder| {
                div()
                    .text_size(px(11.))
                    .text_color(theme.text_muted)
                    .child(SharedString::from(folder))
            }))
            .child(close)
    }
}
