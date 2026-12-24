//! The switch `Chats | Tasks` at the head of the left panel, under the
//! switcher of projects and its chips, and the tasks it shows there.
//!
//! The switch is the workspace's, not remembered: Chats as a window opens.
//! Chats is the list of sessions (`AssistantPanel::render_sessions`);
//! Tasks is the tree of tasks, which the sidebar's entity keeps
//! (`issues_view.rs`: its state, discussions, links), drawn here with the
//! sidebar's listeners as the sessions are drawn with the panel's. What
//! is at the bottom of the panel (MCP servers, Orchestration, Agents,
//! Profile, or Setup) stays under either. The Tasks segment counts the
//! tasks not over (not subtasks), as the rail's button did; the workspace
//! asks for the tasks as it is drawn, whichever list is shown, since the
//! count and what the assistant offers need them.

use gpui::{
    AnyElement, App, ClickEvent, Context, Div, FontWeight, SharedString, Window, div, prelude::*,
    px,
};

use super::{
    icons::{self, icon},
    layout::{LIST_SWITCH_HEIGHT, MENU_BAR_HEIGHT},
    settings::sessions_text,
    theme::theme,
    workspace::Workspace,
};

/// Which list the left panel shows under its switch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeftList {
    /// The conversations: those open, then History.
    Chats,
    /// The tasks of what is open.
    Tasks,
}

impl Workspace {
    /// Which list the left panel shows.
    pub fn left_list(&self) -> LeftList {
        self.left_list
    }

    /// Shows `list` under the switch. What of the tasks was open over the
    /// panel (a menu, the field of a title) goes when they are no longer
    /// shown, and the keyboard the field had goes back to the text.
    pub fn show_left_list(&mut self, list: LeftList, window: &mut Window, cx: &mut Context<Self>) {
        if self.left_list == list {
            return;
        }
        self.left_list = list;
        if list != LeftList::Tasks {
            self.put_tasks_away(window, cx);
        }
        cx.notify();
    }

    /// Whether the field of a task's title, in the left panel, has the
    /// keyboard.
    pub fn tasks_have_keyboard(&self, window: &Window, cx: &App) -> bool {
        let issues = &self.sidebar.read(cx).issues;
        issues.input.is_some() && issues.focus.is_focused(window)
    }

    /// Closes a menu of the tasks and the field of a title, as they go
    /// out of sight; the keyboard the field had goes back to the text.
    pub(crate) fn put_tasks_away(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let had_keyboard = self.tasks_have_keyboard(window, cx);
        self.sidebar
            .update(cx, |sidebar, cx| sidebar.close_tasks_menu(cx));
        if had_keyboard {
            self.focus_text(window, cx);
        }
    }

    /// What the Tasks segment of the switch counts: the tasks not over,
    /// not subtasks; none (0) until they are read.
    pub fn tasks_count(&self, cx: &App) -> usize {
        self.sidebar.read(cx).issue_count()
    }

    /// Where the list of tasks begins (the top of the row of its buttons),
    /// from the window's top: under the menu bar, the switcher, the chips
    /// of a project and the switch. For tests that click on tasks.
    pub fn tasks_top(&self) -> f32 {
        let bar = if self.in_window_menu {
            MENU_BAR_HEIGHT
        } else {
            0.
        };
        bar + self.sessions_head_height()
    }

    /// The switch: two segments as wide as each other, the chosen one
    /// standing out, the Tasks one with the count of tasks not over.
    /// Noted where painted (`list-chats`, `list-tasks`).
    pub(crate) fn render_list_switch(&mut self, cx: &mut Context<Self>) -> Div {
        let theme = theme();
        let count = self.tasks_count(cx);
        let segment = |list: LeftList, name: &'static str, spot: &'static str, picture| {
            let chosen = self.left_list == list;
            let color = if chosen { theme.text } else { theme.text_muted };
            div()
                .id(spot)
                .relative()
                .flex_1()
                .min_w_0()
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .gap_1()
                .rounded_sm()
                .cursor_pointer()
                .text_color(color)
                .map(|segment| {
                    if chosen {
                        segment.bg(theme.selected).font_weight(FontWeight::MEDIUM)
                    } else {
                        segment.hover(|style| style.bg(theme.hover).text_color(theme.text))
                    }
                })
                .child(self.switcher.spot(spot))
                .child(icon(picture, color).size(px(12.)))
                .child(name)
                .when(list == LeftList::Tasks && count > 0, |segment| {
                    let text = if count > 99 {
                        "99+".to_string()
                    } else {
                        count.to_string()
                    };
                    segment.child(
                        div()
                            .h(px(14.))
                            .min_w(px(14.))
                            .px(px(4.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .bg(theme.accent)
                            .text_color(theme.on_accent)
                            .text_size(px(9.))
                            .line_height(px(14.))
                            .font_weight(FontWeight::NORMAL)
                            .child(SharedString::from(text)),
                    )
                })
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.show_left_list(list, window, cx)
                }))
        };
        div()
            .h(px(LIST_SWITCH_HEIGHT))
            .flex_none()
            .px_2()
            .py(px(4.))
            .flex()
            .gap_1()
            .border_b_1()
            .border_color(theme.border)
            .text_size(sessions_text(12.))
            .child(segment(
                LeftList::Chats,
                "Chats",
                "list-chats",
                icons::SPARKLE,
            ))
            .child(segment(
                LeftList::Tasks,
                "Tasks",
                "list-tasks",
                icons::ISSUES,
            ))
    }

    /// The tasks, as the sidebar draws them, with its listeners, and its
    /// menu of a task, an epic or the order of the epics while it is open.
    pub(crate) fn render_tasks(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.sidebar.update(cx, |sidebar, cx| {
            let menu = sidebar
                .context_menu
                .as_ref()
                .filter(|menu| menu.is_of_issues())
                .map(|menu| sidebar.render_context_menu(menu, cx));
            sidebar
                .render_issues(window, cx)
                .children(menu)
                .into_any_element()
        })
    }
}
