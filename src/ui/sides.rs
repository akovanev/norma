//! The buttons that hide and show the parts of the window around the
//! assistant: the list of sessions, the editor, the panel under them and
//! the sidebar. They are at the end of the editor's last row of tabs, or,
//! while the editor is hidden, at the end of the assistant's.

use gpui::{Context, Div, Stateful, Window, div, prelude::*, px};

use super::{
    icons::{self, icon},
    layout::{TAB_BUTTON_HEIGHT, TAB_BUTTON_WIDTH, TAB_DIVIDER_MARGIN},
    theme::theme,
};
use crate::app::actions::{ToggleEditor, ToggleSessions, ToggleSidebar, ToggleTerminal};

/// Which of the parts of the window that can be hidden are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sides {
    /// The list of sessions, at the left.
    pub sessions: bool,
    /// The text of the files.
    pub editor: bool,
    /// The panel under the text, with the terminals.
    pub terminal: bool,
    pub sidebar: bool,
}

/// A thin line, then the buttons, always there, whichever they would do,
/// in the order of the parts they hide: the sessions', the editor's, the
/// panel's, the sidebar's.
pub(crate) fn side_buttons(sides: Sides) -> Div {
    let icon_of = |shown: bool, on: &'static str, off: &'static str| {
        if shown { on } else { off }
    };
    div()
        .flex_none()
        .flex()
        .items_start()
        .child(
            div()
                .flex_none()
                .w(px(1.))
                .h(px(TAB_BUTTON_HEIGHT - 12.))
                .mt(px(6.))
                .mx(px(TAB_DIVIDER_MARGIN))
                .bg(theme().border),
        )
        .child(
            side_button(
                "toggle-sessions",
                icon_of(sides.sessions, icons::PANEL_LEFT, icons::PANEL_LEFT_OFF),
                hint(sides.sessions, "Sessions", "⌥⌘B", "Ctrl+Alt+B"),
            )
            .on_click(|_, window, cx| window.dispatch_action(Box::new(ToggleSessions), cx)),
        )
        .child(
            side_button(
                "toggle-editor",
                icon_of(sides.editor, icons::PANEL_CENTER, icons::PANEL_CENTER_OFF),
                hint(sides.editor, "Editor", "⇧⌘B", "Ctrl+Shift+B"),
            )
            .on_click(|_, window, cx| window.dispatch_action(Box::new(ToggleEditor), cx)),
        )
        .child(
            side_button(
                "toggle-terminal",
                icon_of(sides.terminal, icons::PANEL_BOTTOM, icons::PANEL_BOTTOM_OFF),
                hint(sides.terminal, "Terminal", "⌃`", "Ctrl+`"),
            )
            .on_click(|_, window, cx| window.dispatch_action(Box::new(ToggleTerminal), cx)),
        )
        .child(
            side_button(
                "toggle-sidebar",
                icon_of(sides.sidebar, icons::PANEL_RIGHT, icons::PANEL_RIGHT_OFF),
                hint(sides.sidebar, "Sidebar", "⌘B", "Ctrl+B"),
            )
            .on_click(|_, window, cx| window.dispatch_action(Box::new(ToggleSidebar), cx)),
        )
}

/// One of the buttons. `path` is its icon as the part is now, `hint`
/// what the button would do.
fn side_button(id: &'static str, path: &'static str, hint: String) -> Stateful<Div> {
    let theme = theme();
    div()
        .id(id)
        .w(px(TAB_BUTTON_WIDTH))
        .h(px(TAB_BUTTON_HEIGHT))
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
struct Hint(String);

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
