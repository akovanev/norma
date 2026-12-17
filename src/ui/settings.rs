//! The Settings window: what the user chooses for the whole app. For now
//! that is the theme and the size of the text of files.

use gpui::{
    ClickEvent, Context, FocusHandle, SharedString, Stateful, WeakEntity, Window, div, prelude::*,
    px,
};

use super::{
    layout::{
        SETTINGS_GROUP_GAP, SETTINGS_HEADING_HEIGHT, SETTINGS_NOTE_HEIGHT, SETTINGS_PADDING,
        SETTINGS_ROW_HEIGHT, SETTINGS_ROW_PADDING, SETTINGS_STEP_WIDTH, SETTINGS_VALUE_WIDTH,
    },
    theme::theme,
    workspace::Workspace,
};
use crate::{
    app::actions::CloseSettings,
    model::settings::{DEFAULT_FONT_SIZE, FONT_SIZES, ThemeChoice},
};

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

    /// The − and + that make the text of files smaller and larger, with
    /// the size between them.
    fn render_font_size(&self, size: u32, cx: &mut Context<Self>) -> gpui::Div {
        let theme = theme();
        let step = |id: &'static str, label: &'static str, to: Option<u32>| {
            let enabled = to.is_some();
            div()
                .id(id)
                .w(px(SETTINGS_STEP_WIDTH))
                .h(px(SETTINGS_STEP_WIDTH - 4.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded_sm()
                .border_1()
                .border_color(theme.border)
                .text_color(if enabled {
                    theme.text
                } else {
                    theme.text_muted
                })
                .when(enabled, |button| {
                    button.hover(|style| style.bg(theme.hover))
                })
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    let Some(size) = to else {
                        return;
                    };
                    this.workspace
                        .update(cx, |workspace, cx| workspace.set_font_size(size, cx))
                        .ok();
                }))
                .child(label)
        };
        let smaller = size.checked_sub(1).filter(|size| FONT_SIZES.contains(size));
        let larger = Some(size + 1).filter(|size| FONT_SIZES.contains(size));
        let note = if size == DEFAULT_FONT_SIZE {
            "The default"
        } else {
            ""
        };
        div()
            .h(px(SETTINGS_ROW_HEIGHT))
            .px(px(SETTINGS_ROW_PADDING))
            .flex()
            .items_center()
            .child(step("font-smaller", "−", smaller))
            .child(
                div()
                    .w(px(SETTINGS_VALUE_WIDTH))
                    .flex_none()
                    .flex()
                    .justify_center()
                    .child(SharedString::from(size.to_string())),
            )
            .child(step("font-larger", "+", larger))
            .child(div().ml_3().text_color(theme.text_muted).child(note))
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
        let (chosen, font_size) = self
            .workspace
            .read_with(cx, |workspace, _| {
                (workspace.theme_choice(), workspace.font_size())
            })
            .unwrap_or((ThemeChoice::default(), DEFAULT_FONT_SIZE));
        let heading = |text: &'static str| {
            div()
                .h(px(SETTINGS_HEADING_HEIGHT))
                .flex_none()
                .flex()
                .items_center()
                .text_size(px(15.))
                .child(text)
        };
        let note = |text: &'static str| {
            div()
                .h(px(SETTINGS_NOTE_HEIGHT))
                .flex_none()
                .text_color(theme.text_muted)
                .child(SharedString::from(text))
        };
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
            .child(heading("Theme"))
            .child(note("The colours Orion is drawn in."))
            .children((0..THEMES.len()).map(|index| self.render_theme(index, chosen, cx)))
            .child(div().h(px(SETTINGS_GROUP_GAP)).flex_none())
            .child(heading("Font size"))
            .child(note("The size of the text of files and terminals."))
            .child(self.render_font_size(font_size, cx))
    }
}
