//! The row of tabs above the text, one for each open file.

use gpui::{
    AnyElement, Bounds, ClickEvent, Context, Div, MouseButton, MouseDownEvent, Pixels, Point,
    SharedString, Stateful, Window, anchored, deferred, div, prelude::*, px,
};

use super::{Editor, FileId, PaneId, display::HEADER_HEIGHT};
use crate::app::actions::{ToggleAssistant, ToggleSidebar, ToggleTerminal};
use crate::ui::icons::{self, icon};
use crate::{
    model::paths::display_name,
    ui::{
        layout::{TAB_BUTTON_WIDTH, TAB_DIVIDER_MARGIN},
        theme::theme,
    },
};

/// A tab that is being dragged: the file, and the pane it is dragged from.
#[derive(Clone, Copy)]
struct DraggedTab {
    file: FileId,
    pane: PaneId,
}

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

/// What the menu of a tab does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabCommand {
    /// The tab.
    Close,
    /// Every other tab of its pane.
    CloseOthers,
    /// Every tab of every pane.
    CloseAll,
}

impl TabCommand {
    /// The items of the menu, top to bottom.
    pub const ALL: [TabCommand; 3] = [
        TabCommand::Close,
        TabCommand::CloseOthers,
        TabCommand::CloseAll,
    ];

    pub fn label(self) -> &'static str {
        match self {
            TabCommand::Close => "Close",
            TabCommand::CloseOthers => "Close Others",
            TabCommand::CloseAll => "Close All",
        }
    }
}

/// The menu of a tab, open: the tab, by its pane and what it shows, and
/// where it was right-clicked.
#[derive(Debug, Clone, Copy)]
pub(super) struct TabMenu {
    pane: PaneId,
    file: FileId,
    position: Point<Pixels>,
}

/// Which of the parts of the window around the text are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sides {
    pub sidebar: bool,
    /// The panel under the text, with the terminals.
    pub terminal: bool,
    pub assistant: bool,
}

/// A button at an end of a row of tabs that hides a part of the window
/// around the text, or shows it again: always there, whichever it does.
/// `path` is its icon as the part is now, `hint` what the button would do.
fn side_button(id: &'static str, path: &'static str, hint: &'static str) -> Stateful<Div> {
    let theme = theme();
    div()
        .id(id)
        .w(px(TAB_BUTTON_WIDTH))
        .h(px(HEADER_HEIGHT))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .group(id)
        .child(
            div()
                .w(px(24.))
                .h(px(22.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_sm()
                .group_hover(id, |style| style.bg(theme.hover))
                .child(icon(path, theme.text_muted)),
        )
        .tooltip(move |_, cx| cx.new(|_| Hint(hint)).into())
}

/// What the button of the sidebar would do, shown as it is or hidden.
fn sidebar_hint(shown: bool) -> &'static str {
    match (shown, cfg!(target_os = "macos")) {
        (true, true) => "Hide Sidebar (⌘B)",
        (true, false) => "Hide Sidebar (Ctrl+B)",
        (false, true) => "Show Sidebar (⌘B)",
        (false, false) => "Show Sidebar (Ctrl+B)",
    }
}

/// The same for the panel under the text.
fn terminal_hint(shown: bool) -> &'static str {
    match (shown, cfg!(target_os = "macos")) {
        (true, true) => "Hide Terminal (⌃`)",
        (true, false) => "Hide Terminal (Ctrl+`)",
        (false, true) => "Show Terminal (⌃`)",
        (false, false) => "Show Terminal (Ctrl+`)",
    }
}

/// And for the assistant.
fn assistant_hint(shown: bool) -> &'static str {
    match (shown, cfg!(target_os = "macos")) {
        (true, true) => "Hide Assistant (⌥⌘B)",
        (true, false) => "Hide Assistant (Ctrl+Alt+B)",
        (false, true) => "Show Assistant (⌥⌘B)",
        (false, false) => "Show Assistant (Ctrl+Alt+B)",
    }
}

/// What is said of a button while the mouse rests on it.
struct Hint(&'static str);

impl Render for Hint {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let theme = theme();
        div()
            .px_2()
            .py_1()
            .bg(theme.sidebar)
            .border_1()
            .border_color(theme.border)
            .rounded_sm()
            .text_color(theme.text)
            .text_size(px(12.))
            .child(self.0)
    }
}

impl Editor {
    /// Moves the tab of the file `id` to the place `to` in the row of the
    /// active pane, counted as the row will be afterwards. The file being
    /// shown stays shown.
    pub fn move_tab(&mut self, id: FileId, to: usize, cx: &mut Context<Self>) {
        let pane = &mut self.panes[self.active_pane];
        let Some(from) = pane.tab_of(id) else {
            return;
        };
        let to = to.min(pane.tabs.len() - 1);
        if from == to {
            return;
        }
        let shown = pane.tab().map(|tab| tab.file);
        let tab = pane.tabs.remove(from);
        pane.tabs.insert(to, tab);
        if let Some(index) = shown.and_then(|shown| pane.tab_of(shown)) {
            pane.active = index;
        }
        cx.notify();
    }

    /// Puts the dragged tab at the place `to` among the tabs of the pane
    /// `pane`: along the row if it is from that pane, and out of its own
    /// pane into this one if not.
    fn drop_tab(&mut self, dragged: DraggedTab, pane: PaneId, to: usize, cx: &mut Context<Self>) {
        if dragged.pane == pane {
            if let Some(index) = self.pane_index(pane) {
                self.active_pane = index;
                self.move_tab(dragged.file, to, cx);
            }
        } else {
            self.move_tab_to_pane(dragged.file, dragged.pane, pane, to, cx);
        }
    }

    /// Shows the file whose tab is `step` tabs to the right of the one
    /// being shown (to the left if negative), going round at the ends.
    pub fn show_neighbour(&mut self, step: isize, cx: &mut Context<Self>) {
        let pane = &self.panes[self.active_pane];
        let count = pane.tabs.len() as isize;
        if count == 0 {
            return;
        }
        let index = (pane.active as isize + step).rem_euclid(count) as usize;
        let id = pane.tabs[index].file;
        self.show(self.active_pane, index, cx);
        self.reload_if_changed(id, cx);
    }

    /// Whether tabs that don't fit in the row carry on on a second row.
    pub fn wraps_tabs(&self) -> bool {
        self.wrap_tabs
    }

    /// Switches between one row of tabs that scrolls sideways and as many
    /// rows as the tabs need.
    pub fn toggle_wrap_tabs(&mut self, cx: &mut Context<Self>) {
        self.wrap_tabs = !self.wrap_tabs;
        cx.notify();
    }

    /// Where in the window the tab at `index` of the active pane is drawn.
    /// For tests that click on tabs, which are as wide as their names.
    pub fn tab_bounds(&self, index: usize) -> Option<Bounds<Pixels>> {
        self.pane_tab_bounds(self.active_pane, index)
    }

    /// Where in the window the tab at `index` of the pane at `pane` is
    /// drawn.
    pub fn pane_tab_bounds(&self, pane: usize, index: usize) -> Option<Bounds<Pixels>> {
        let scroll = &self.panes.get(pane)?.tabs_scroll;
        let bounds = scroll.bounds_for_item(index)?;
        Some(bounds + scroll.offset())
    }

    /// Which of the parts of the window around the text are shown: the
    /// sidebar, the panel under the text, the assistant. The buttons at
    /// the ends of the rows of tabs say so, and hide or show them.
    pub fn set_sides(&mut self, sides: Sides, cx: &mut Context<Self>) {
        // Asked at every byte a shell writes: only a change is news.
        if self.sides != sides {
            self.sides = sides;
            cx.notify();
        }
    }

    /// Which parts around the text the buttons say are shown. For tests.
    pub fn sides(&self) -> Sides {
        self.sides
    }

    // ---- The menu of a tab ----

    /// Whether the menu of a tab is open, over a tab that is still there.
    /// The workspace covers the rest of the window while it is.
    pub fn tab_menu_is_open(&self) -> bool {
        self.tab_menu.is_some_and(|menu| self.menu_tab_exists(menu))
    }

    pub fn close_tab_menu(&mut self, cx: &mut Context<Self>) {
        if self.tab_menu.take().is_some() {
            cx.notify();
        }
    }

    fn menu_tab_exists(&self, menu: TabMenu) -> bool {
        self.pane_index(menu.pane)
            .is_some_and(|pane| self.panes[pane].tab_of(menu.file).is_some())
    }

    /// Does `command` of the menu to the tab of `file` in the pane `pane`.
    /// Everything closes as the tab's × closes it: a file only with its
    /// last tab, after saving; one that can't be saved stays open.
    pub fn run_tab_command(
        &mut self,
        command: TabCommand,
        pane: PaneId,
        file: FileId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match command {
            TabCommand::Close => self.close_tab(pane, file, window, cx),
            TabCommand::CloseOthers => {
                let Some(index) = self.pane_index(pane) else {
                    return;
                };
                // It is the one left shown.
                self.activate(pane, file, window, cx);
                let others: Vec<FileId> = self.panes[index]
                    .tabs
                    .iter()
                    .map(|tab| tab.file)
                    .filter(|other| *other != file)
                    .collect();
                for other in others {
                    // A preview may have gone with its file already.
                    if self
                        .pane_index(pane)
                        .is_some_and(|index| self.panes[index].tab_of(other).is_some())
                    {
                        self.close_tab(pane, other, window, cx);
                    }
                }
            }
            TabCommand::CloseAll => self.close_all(window, cx),
        }
        cx.notify();
    }

    /// The menu of the tab that was right-clicked, if it is in the pane at
    /// `pane_index`.
    fn render_tab_menu(&self, pane_index: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.tab_menu?;
        let pane = self.panes[pane_index].id;
        if menu.pane != pane || !self.menu_tab_exists(menu) {
            return None;
        }
        let theme = theme();
        let items = TabCommand::ALL
            .into_iter()
            .enumerate()
            .map(|(index, command)| {
                div()
                    .id(SharedString::from(format!("tab-menu-{}-{index}", pane.0)))
                    .px_3()
                    .py_1()
                    .cursor_pointer()
                    .hover(|style| style.bg(theme.accent).text_color(theme.on_accent))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.tab_menu = None;
                        this.run_tab_command(command, menu.pane, menu.file, window, cx);
                    }))
                    .child(command.label())
            });
        let list = div()
            .min_w(px(160.))
            .py_1()
            .flex()
            .flex_col()
            .bg(theme.sidebar)
            .text_color(theme.text)
            .text_size(px(13.))
            .border_1()
            .border_color(theme.border)
            .rounded_sm()
            .shadow_md()
            .occlude()
            .children(items);
        // Opens at the mouse, moved as needed to fit inside the window,
        // over what the workspace covers the rest of the window with.
        Some(
            deferred(
                anchored()
                    .position(menu.position)
                    .snap_to_window_with_margin(px(4.))
                    .child(list),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }

    /// What is above the text of the pane at `pane_index`, also when
    /// nothing is open in it: its tabs, and at the right end, where it
    /// stays however many tabs there are, the button that splits the
    /// pane. The last pane has more after it, past a thin line: the
    /// buttons that hide and show the parts of the window around the
    /// text, always there, whichever they would do, in the order of
    /// those parts: the assistant's, the panel's under the text, the
    /// sidebar's.
    pub(super) fn render_tab_row(&self, pane_index: usize, cx: &mut Context<Self>) -> Div {
        let id = self.panes[pane_index].id;
        let sides = self.sides;
        let last = pane_index + 1 == self.panes.len();
        let icon_of = |shown: bool, on: &'static str, off: &'static str| {
            if shown { on } else { off }
        };
        div()
            .flex_none()
            .flex()
            .items_start()
            .bg(theme().sidebar)
            // A tab dropped on the empty part of the row, or on the button,
            // goes to the end.
            .on_drop(cx.listener(move |this, dragged: &DraggedTab, _, cx| {
                this.drop_tab(*dragged, id, usize::MAX, cx)
            }))
            .child(self.render_tabs(pane_index, cx))
            // Always there, left of the split button, and greyed out where
            // the file shown can't be previewed.
            .child(self.render_preview_button(pane_index, cx))
            .child(self.render_split_button(pane_index, cx))
            .children(last.then(|| {
                div()
                    .flex_none()
                    .w(px(1.))
                    .h(px(HEADER_HEIGHT - 12.))
                    .mt(px(6.))
                    .mx(px(TAB_DIVIDER_MARGIN))
                    .bg(theme().border)
            }))
            // In the order of the parts they hide: the assistant at the
            // left, the panel under the text, the sidebar at the right.
            .children(last.then(|| {
                side_button(
                    "toggle-assistant",
                    icon_of(sides.assistant, icons::PANEL_LEFT, icons::PANEL_LEFT_OFF),
                    assistant_hint(sides.assistant),
                )
                .on_click(|_, window, cx| window.dispatch_action(Box::new(ToggleAssistant), cx))
            }))
            .children(last.then(|| {
                side_button(
                    "toggle-terminal",
                    icon_of(sides.terminal, icons::PANEL_BOTTOM, icons::PANEL_BOTTOM_OFF),
                    terminal_hint(sides.terminal),
                )
                .on_click(|_, window, cx| window.dispatch_action(Box::new(ToggleTerminal), cx))
            }))
            .children(last.then(|| {
                side_button(
                    "toggle-sidebar",
                    icon_of(sides.sidebar, icons::PANEL_RIGHT, icons::PANEL_RIGHT_OFF),
                    sidebar_hint(sides.sidebar),
                )
                .on_click(|_, window, cx| window.dispatch_action(Box::new(ToggleSidebar), cx))
            }))
            .children(self.render_tab_menu(pane_index, cx))
    }

    /// The button that shows a preview of the file of the pane at
    /// `pane_index` in the pane to its right. It is always there, so the
    /// buttons beside it stay put; greyed out, and doing nothing, where
    /// the file shown can't be previewed.
    fn render_preview_button(&self, pane_index: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = theme();
        let enabled = self.can_preview(pane_index);
        let pane = self.panes[pane_index].id;
        let group = SharedString::from(format!("open-preview-{}", pane.0));
        div()
            .id(("open-preview", pane.0))
            .w(px(TAB_BUTTON_WIDTH))
            .h(px(HEADER_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .when(!enabled, |button| button.opacity(0.4))
            .group(group.clone())
            .child(
                div()
                    .w(px(24.))
                    .h(px(22.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_sm()
                    .when(enabled, |mark| {
                        mark.group_hover(group, |style| style.bg(theme.hover))
                    })
                    .child(icon(icons::PREVIEW, theme.text_muted)),
            )
            .tooltip(|_, cx| {
                let hint = if cfg!(target_os = "macos") {
                    "Open Preview (⌘K V)"
                } else {
                    "Open Preview (Ctrl+K V)"
                };
                cx.new(|_| Hint(hint)).into()
            })
            .when(enabled, |button| {
                button.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    // The pane the button is in, whichever had the keyboard.
                    this.focus_pane(pane, window, cx);
                    this.open_preview(cx);
                }))
            })
    }

    /// The button that shows the file of the pane at `pane_index` again in
    /// a new pane to its right.
    fn render_split_button(&self, pane_index: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = theme();
        // Nothing to split while nothing is open in the pane.
        let empty = self.panes[pane_index].tab().is_none();
        let pane = self.panes[pane_index].id;
        // Drawn, not a character of some font: a frame with a line down
        // the middle.
        let icon = div()
            .w(px(15.))
            .h(px(12.))
            .flex()
            .justify_center()
            .border_1()
            .border_color(theme.text_muted)
            .rounded(px(2.))
            .child(div().w(px(1.)).h_full().bg(theme.text_muted));
        div()
            .id(("split", pane.0))
            .w(px(TAB_BUTTON_WIDTH))
            .h(px(HEADER_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .when(empty, |button| button.opacity(0.4))
            .child(
                div()
                    .w(px(24.))
                    .h(px(22.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_sm()
                    .when(!empty, |mark| {
                        mark.group_hover(SharedString::from(format!("split-{}", pane.0)), |style| {
                            style.bg(theme.hover)
                        })
                    })
                    .child(icon),
            )
            .group(SharedString::from(format!("split-{}", pane.0)))
            .tooltip(|_, cx| {
                let hint = if cfg!(target_os = "macos") {
                    "Split Editor Right (⌘\\)"
                } else {
                    "Split Editor Right (Ctrl+\\)"
                };
                cx.new(|_| Hint(hint)).into()
            })
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                // The pane the button is in, whichever had the keyboard.
                this.focus_pane(pane, window, cx);
                this.split(window, cx);
            }))
    }

    /// The row of tabs of the pane at `pane_index`. A handful of small
    /// elements each, so all of them are built; the row scrolls sideways
    /// when they don't fit, or carries on on the next row if that is asked
    /// for.
    fn render_tabs(&self, pane_index: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let pane = &self.panes[pane_index];
        div()
            .id("tabs")
            .flex_1()
            .min_w_0()
            .flex()
            .map(|row| {
                if self.wrap_tabs {
                    row.min_h(px(HEADER_HEIGHT)).flex_wrap()
                } else {
                    row.h(px(HEADER_HEIGHT)).overflow_x_scroll()
                }
            })
            .track_scroll(&pane.tabs_scroll)
            .children((0..pane.tabs.len()).map(|index| self.render_tab(pane_index, index, cx)))
    }

    fn render_tab(&self, pane_index: usize, index: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = theme();
        let pane = &self.panes[pane_index];
        let pane_id = pane.id;
        let id = pane.tabs[index].file;
        let file = self.file_by_id(id);
        // A tab that shows what changed in a file is called after that;
        // it has nothing to save, so nothing is ever marked on it.
        let label = match file {
            Some(file) => display_name(&file.path),
            None => match self.view_title(id) {
                Some(title) => title,
                None => return div().id(("tab", id.0)),
            },
        };
        let shown = index == pane.active;
        let in_active_pane = pane_index == self.active_pane;
        let dirty = file.is_some_and(|file| file.is_dirty());
        let problem = file.is_some_and(|file| file.problem.is_some());
        // Named after the pane and the file, not the tab's place, which
        // changes when a tab is dragged or closed.
        let group = SharedString::from(format!("tab-{}-{}", pane_id.0, id.0));
        let label = SharedString::from(label);
        let preview = label.clone();
        // Files of the same name are told apart by their folders.
        let folder = file.and_then(|file| {
            let name = file.path.file_name();
            self.files
                .iter()
                .any(|other| other.id != id && other.path.file_name() == name)
                .then(|| file.path.parent().map(display_name))
                .flatten()
        });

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
                this.close_tab(pane_id, id, window, cx);
            }))
            .child(if dirty { "●" } else { "×" });

        let dragged = DraggedTab {
            file: id,
            pane: pane_id,
        };
        div()
            .id(("tab", id.0))
            .group(group.clone())
            .h(px(HEADER_HEIGHT))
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
            // A line along the top marks the tab being shown: bright in the
            // pane that commands go to, dim in the others.
            .when(shown, |tab| {
                tab.bg(theme.background).child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .w_full()
                        .h(px(1.))
                        .bg(if in_active_pane {
                            theme.accent
                        } else {
                            theme.text_muted
                        }),
                )
            })
            .when(!shown, |tab| {
                tab.text_color(theme.text_muted)
                    .hover(|style| style.bg(theme.hover))
            })
            .cursor_pointer()
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.activate(pane_id, id, window, cx)
            }))
            // The right button opens its menu.
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.tab_menu = Some(TabMenu {
                        pane: pane_id,
                        file: id,
                        position: event.position,
                    });
                    cx.notify();
                }),
            )
            // Tabs are put in another order, or in another pane, by
            // dragging one onto another.
            .on_drag(dragged, move |_, _, _, cx| {
                let name = preview.clone();
                cx.new(|_| TabPreview { name })
            })
            .drag_over::<DraggedTab>(move |style, dragged, _, _| {
                if dragged.file == id && dragged.pane == pane_id {
                    style
                } else {
                    style.bg(theme.selected)
                }
            })
            .on_drop(cx.listener(move |this, dragged: &DraggedTab, _, cx| {
                // Not also a drop on the row, which would put it last.
                cx.stop_propagation();
                // Where the tab dropped on is now.
                let to = this
                    .pane_index(pane_id)
                    .and_then(|pane| this.panes[pane].tab_of(id));
                if let Some(to) = to {
                    this.drop_tab(*dragged, pane_id, to, cx);
                }
            }))
            // The middle button closes a tab.
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                    this.close_tab(pane_id, id, window, cx)
                }),
            )
            // An exclamation mark for changes that could not be saved.
            .children(problem.then(|| div().text_color(theme.warning).child("!")))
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
