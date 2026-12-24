//! The rail at the window's right edge, the whole height under the menu
//! bar, always there: at its top a button for each view of the sidebar
//! (Explorer, Source Control, Search, Tasks), at its foot those that hide
//! and show the list of sessions, the editor and the panel of terminals.
//! The workspace draws it, from what [`Workspace::rail`] says.

use gpui::{App, ClickEvent, Context, Div, SharedString, Stateful, Window, div, prelude::*, px};

use super::{
    icons::{self, icon},
    layout::{RAIL_BUTTON_GAP, RAIL_BUTTON_SIZE, RAIL_PADDING, RAIL_WIDTH, RailButton},
    sidebar::SidebarView,
    theme::theme,
    workspace::Workspace,
};
use crate::app::actions::{ToggleEditor, ToggleSessions, ToggleTerminal};

/// A button of the rail, as it is drawn now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RailEntry {
    pub button: RailButton,
    /// The file its icon is drawn from. Those at the foot are filled while
    /// their part is shown and outlined while it is hidden.
    pub icon: &'static str,
    /// A view: it is the one the sidebar shows, and the sidebar is shown.
    /// One at the foot: its part is shown.
    pub lit: bool,
    /// What its badge counts, none when 0: the changed files of Source
    /// Control, the tasks not over of Tasks.
    pub count: usize,
    /// What is said of it while the mouse rests on it.
    pub hint: String,
}

/// The view of the sidebar a button at the rail's top shows.
fn view_of(button: RailButton) -> Option<SidebarView> {
    match button {
        RailButton::Explorer => Some(SidebarView::Explorer),
        RailButton::Git => Some(SidebarView::Git),
        RailButton::Search => Some(SidebarView::Search),
        RailButton::Tasks => Some(SidebarView::Issues),
        RailButton::Sessions | RailButton::Editor | RailButton::Terminal => None,
    }
}

impl Workspace {
    /// The buttons of the rail as they are now, from the top down: the
    /// views, then the three at the foot. What is drawn, and what tests
    /// look at.
    pub fn rail(&self, cx: &App) -> Vec<RailEntry> {
        let sidebar = self.sidebar.read(cx);
        let shown = self.sidebar_is_open().then(|| sidebar.view());
        let view = |button, icon, name: &str, count| RailEntry {
            button,
            icon,
            lit: view_of(button).is_some_and(|view| shown == Some(view)),
            count,
            hint: name.to_string(),
        };
        let toggle = |button, shown: bool, on, off, part, mac, other| RailEntry {
            button,
            icon: if shown { on } else { off },
            lit: shown,
            count: 0,
            hint: hint(shown, part, mac, other),
        };
        vec![
            view(RailButton::Explorer, icons::EXPLORER, "Explorer", 0),
            view(
                RailButton::Git,
                icons::SOURCE_CONTROL,
                "Source Control",
                sidebar.git_count(),
            ),
            view(RailButton::Search, icons::SEARCH, "Search", 0),
            view(
                RailButton::Tasks,
                icons::ISSUES,
                "Tasks",
                sidebar.issue_count(),
            ),
            toggle(
                RailButton::Sessions,
                self.sessions_are_open(),
                icons::PANEL_LEFT,
                icons::PANEL_LEFT_OFF,
                "Sessions",
                "⌥⌘B",
                "Ctrl+Alt+B",
            ),
            toggle(
                RailButton::Editor,
                self.editor_is_open(),
                icons::PANEL_CENTER,
                icons::PANEL_CENTER_OFF,
                "Editor",
                "⇧⌘B",
                "Ctrl+Shift+B",
            ),
            toggle(
                RailButton::Terminal,
                self.terminals.read(cx).is_open(),
                icons::PANEL_BOTTOM,
                icons::PANEL_BOTTOM_OFF,
                "Terminal",
                "⌃`",
                "Ctrl+`",
            ),
        ]
    }

    /// A button at the rail's top was clicked: the view the sidebar shows
    /// hides the sidebar, another shows the sidebar on that view.
    pub fn click_rail_view(
        &mut self,
        view: SidebarView,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.sidebar_is_open() && self.sidebar.read(cx).view() == view {
            self.toggle_sidebar(window, cx);
        } else {
            self.show_in_sidebar(view, cx);
        }
    }

    /// The rail: on the sidebar's background, a line at its left, the
    /// views at its top and the three that hide and show at its foot,
    /// where `layout::rail_button_center` says they are.
    pub(crate) fn render_rail(&mut self, cx: &mut Context<Self>) -> Div {
        // The count of Tasks needs them, and the sidebar, which reads
        // them as it is drawn, may be hidden.
        self.sidebar
            .update(cx, |sidebar, cx| sidebar.list_issues(cx));
        let theme = theme();
        let entries = self.rail(cx);
        let (views, toggles): (Vec<_>, Vec<_>) = entries
            .into_iter()
            .partition(|entry| view_of(entry.button).is_some());
        let group = |buttons: Vec<Stateful<Div>>| {
            div()
                .flex_none()
                .flex()
                .flex_col()
                .gap(px(RAIL_BUTTON_GAP))
                .children(buttons)
        };
        let views = views
            .into_iter()
            .filter_map(|entry| {
                let view = view_of(entry.button)?;
                Some(rail_button(&entry, true).on_click(cx.listener(
                    move |this, _: &ClickEvent, window, cx| this.click_rail_view(view, window, cx),
                )))
            })
            .collect();
        let toggles = toggles
            .into_iter()
            .map(|entry| {
                let button = entry.button;
                rail_button(&entry, false).on_click(move |_, window, cx| match button {
                    RailButton::Sessions => window.dispatch_action(Box::new(ToggleSessions), cx),
                    RailButton::Editor => window.dispatch_action(Box::new(ToggleEditor), cx),
                    _ => window.dispatch_action(Box::new(ToggleTerminal), cx),
                })
            })
            .collect();
        div()
            .w(px(RAIL_WIDTH))
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .justify_between()
            // The line is in the room left of the buttons.
            .pl(px(RAIL_PADDING - 1.))
            .py(px(RAIL_PADDING))
            .bg(theme.sidebar)
            .border_l_1()
            .border_color(theme.border)
            .child(group(views))
            .child(group(toggles))
    }
}

/// One of the rail's buttons. A view that is lit has the selection's
/// background and a bar in the accent colour along its right edge; one
/// with something to count has it in a badge at its top right corner.
fn rail_button(entry: &RailEntry, view: bool) -> Stateful<Div> {
    let theme = theme();
    let id = match entry.button {
        RailButton::Explorer => "show-explorer",
        RailButton::Git => "show-git",
        RailButton::Search => "show-search",
        RailButton::Tasks => "show-issues",
        RailButton::Sessions => "toggle-sessions",
        RailButton::Editor => "toggle-editor",
        RailButton::Terminal => "toggle-terminal",
    };
    let lit = view && entry.lit;
    let color = if lit { theme.text } else { theme.text_muted };
    let hint = SharedString::from(entry.hint.clone());
    let count = entry.count;
    div()
        .id(id)
        .group(id)
        .relative()
        .size(px(RAIL_BUTTON_SIZE))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_sm()
        .cursor_pointer()
        .map(|button| {
            if lit {
                button.bg(theme.selected)
            } else {
                button.hover(|style| style.bg(theme.hover))
            }
        })
        .child(
            icon(entry.icon, color)
                .size(px(16.))
                .when(view && !lit, |icon| {
                    icon.group_hover(id, |style| style.text_color(theme.text))
                }),
        )
        .when(lit, |button| {
            button.child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .right_0()
                    .w(px(2.))
                    .bg(theme.accent),
            )
        })
        .when(count > 0, |button| {
            // Past 99 there is no room for the number.
            let text = if count > 99 {
                "99+".to_string()
            } else {
                count.to_string()
            };
            button.child(
                div()
                    .absolute()
                    .top(px(1.))
                    .right(px(3.))
                    .h(px(13.))
                    .min_w(px(13.))
                    .px(px(3.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(theme.accent)
                    .text_color(theme.on_accent)
                    .text_size(px(9.))
                    .line_height(px(13.))
                    .child(SharedString::from(text)),
            )
        })
        .tooltip(move |_, cx| cx.new(|_| Hint(hint.clone())).into())
}

/// What the button of `part` would do, shown as it is or hidden, and the
/// keys that do the same.
fn hint(shown: bool, part: &str, mac: &str, other: &str) -> String {
    let verb = if shown { "Hide" } else { "Show" };
    let keys = if cfg!(target_os = "macos") {
        mac
    } else {
        other
    };
    format!("{verb} {part} ({keys})")
}

/// What is said of a button while the mouse rests on it.
struct Hint(SharedString);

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
            .child(self.0.clone())
    }
}
