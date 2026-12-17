//! The Settings window: what the user chooses for the whole app. For now
//! that is the theme.

use gpui::{
    ClickEvent, Context, FocusHandle, SharedString, Stateful, WeakEntity, Window, div, prelude::*,
    px,
};

use super::{
    layout::{
        SETTINGS_HEADING_HEIGHT, SETTINGS_NOTE_HEIGHT, SETTINGS_PADDING, SETTINGS_ROW_HEIGHT,
    },
    theme::theme,
    workspace::Workspace,
};
use crate::{app::actions::CloseSettings, model::settings::ThemeChoice};

/// The themes there are to choose from, in the order they are listed, and
/// what is said of each.
pub const THEMES: [(ThemeChoice, &str, &str); 3] = [
    (
        ThemeChoice::System,
        "System",
        "Dark or light, as the system is",
    ),
    (ThemeChoice::Dark, "Dark", ""),
    (ThemeChoice::Light, "Light", ""),
];

pub struct SettingsPanel {
    /// The main window, which holds what is chosen and keeps it between
    /// runs.
    workspace: WeakEntity<Workspace>,
    focus: FocusHandle,
}

impl SettingsPanel {
    pub(crate) fn new(
        workspace: WeakEntity<Workspace>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        // The keyboard, for the keys that close the window.
        window.focus(&focus, cx);
        Self { workspace, focus }
    }

    fn render_theme(
        &self,
        index: usize,
        chosen: ThemeChoice,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = theme();
        let (choice, name, note) = THEMES[index];
        let on = choice == chosen;
        // A ring, filled in for the one that is chosen.
        let mark = div()
            .w(px(14.))
            .h(px(14.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .border_1()
            .border_color(if on { theme.accent } else { theme.text_muted })
            .children(on.then(|| div().w(px(6.)).h(px(6.)).rounded_full().bg(theme.accent)));
        div()
            .id(("theme", index))
            .h(px(SETTINGS_ROW_HEIGHT))
            .px_2()
            .flex()
            .items_center()
            .gap_2()
            .rounded_sm()
            .hover(|style| style.bg(theme.hover))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.workspace
                    .update(cx, |workspace, cx| workspace.set_theme(choice, cx))
                    .ok();
            }))
            .child(mark)
            .child(name)
            .children((!note.is_empty()).then(|| div().text_color(theme.text_muted).child(note)))
    }
}

impl Render for SettingsPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme();
        let chosen = self
            .workspace
            .read_with(cx, |workspace, _| workspace.theme_choice())
            .unwrap_or_default();
        div()
            .size_full()
            .track_focus(&self.focus)
            .key_context("Settings")
            .on_action(cx.listener(|_, _: &CloseSettings, window, _| window.remove_window()))
            .p(px(SETTINGS_PADDING))
            .flex()
            .flex_col()
            .bg(theme.background)
            .text_color(theme.text)
            .text_size(px(13.))
            .child(
                div()
                    .h(px(SETTINGS_HEADING_HEIGHT))
                    .flex_none()
                    .flex()
                    .items_center()
                    .text_size(px(15.))
                    .child("Theme"),
            )
            .child(
                div()
                    .h(px(SETTINGS_NOTE_HEIGHT))
                    .flex_none()
                    .text_color(theme.text_muted)
                    .child(SharedString::from("The colours Orion is drawn in.")),
            )
            .children((0..THEMES.len()).map(|index| self.render_theme(index, chosen, cx)))
    }
}
