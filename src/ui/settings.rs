//! The Settings window: what the user chooses for the whole app. For now
//! that is the theme, the size of the text of files and of the assistant's
//! conversation, and the sizes of the text of the sidebar (Explorer) and of
//! the list of sessions.
//!
//! The last two are kept here as the code font's size is kept in
//! `editor::display`: one for the whole app, read as things are drawn
//! ([`explorer_text`], [`sessions_text`] and the heights beside them), set
//! by the workspace. At the default every size is what it was before they
//! could be chosen, so nothing clicked by position moves.

use std::sync::atomic::{AtomicU32, Ordering};

use gpui::{
    ClickEvent, Context, FocusHandle, Pixels, SharedString, Stateful, WeakEntity, Window, div,
    prelude::*, px,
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
    model::settings::{
        DEFAULT_FONT_SIZE, DEFAULT_LIST_FONT_SIZE, FONT_SIZES, LIST_FONT_SIZES, ThemeChoice,
    },
};

/// The size of the text of the sidebar (the tree, Git and Search) the user
/// chose, in points.
static EXPLORER_FONT_SIZE: AtomicU32 = AtomicU32::new(DEFAULT_LIST_FONT_SIZE);
/// The size of the text of the list of sessions and of the agents under
/// it the user chose, in points.
static SESSIONS_FONT_SIZE: AtomicU32 = AtomicU32::new(DEFAULT_LIST_FONT_SIZE);

/// Sets the sizes of the text of the sidebar and of the sessions, each kept
/// to the sizes there are. The windows have to be drawn again to show them.
pub(crate) fn set_list_font_sizes(explorer: u32, sessions: u32) {
    let keep = |size: u32| size.clamp(*LIST_FONT_SIZES.start(), *LIST_FONT_SIZES.end());
    EXPLORER_FONT_SIZE.store(keep(explorer), Ordering::Relaxed);
    SESSIONS_FONT_SIZE.store(keep(sessions), Ordering::Relaxed);
}

/// How much larger than at the default the sidebar is drawn: exactly 1 at
/// [`DEFAULT_LIST_FONT_SIZE`].
pub fn explorer_scale() -> f32 {
    EXPLORER_FONT_SIZE.load(Ordering::Relaxed) as f32 / DEFAULT_LIST_FONT_SIZE as f32
}

/// How much larger than at the default the sessions are drawn: exactly 1
/// at [`DEFAULT_LIST_FONT_SIZE`].
pub fn sessions_scale() -> f32 {
    SESSIONS_FONT_SIZE.load(Ordering::Relaxed) as f32 / DEFAULT_LIST_FONT_SIZE as f32
}

/// A text of the sidebar that is `size` pixels at the default.
pub(crate) fn explorer_text(size: f32) -> Pixels {
    px(size * explorer_scale())
}

/// The height of something of the sidebar that holds text and is `height`
/// pixels at the default, in whole pixels.
pub fn explorer_height(height: f32) -> f32 {
    (height * explorer_scale()).round()
}

/// A text of the sessions that is `size` pixels at the default.
pub(crate) fn sessions_text(size: f32) -> Pixels {
    px(size * sessions_scale())
}

/// The height of something of the sessions that holds text and is
/// `height` pixels at the default, in whole pixels.
pub fn sessions_height(height: f32) -> f32 {
    (height * sessions_scale()).round()
}

/// Which size of text a row of − and + in the Settings window changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SizeOf {
    /// The text of files, terminals and the assistant's conversation.
    Code,
    /// The text of the sidebar.
    Explorer,
    /// The text of the list of sessions.
    Sessions,
}

impl SizeOf {
    /// In the order they are listed.
    pub const ALL: [SizeOf; 3] = [SizeOf::Code, SizeOf::Explorer, SizeOf::Sessions];

    fn sizes(self) -> std::ops::RangeInclusive<u32> {
        match self {
            SizeOf::Code => FONT_SIZES,
            SizeOf::Explorer | SizeOf::Sessions => LIST_FONT_SIZES,
        }
    }

    fn default_size(self) -> u32 {
        match self {
            SizeOf::Code => DEFAULT_FONT_SIZE,
            SizeOf::Explorer | SizeOf::Sessions => DEFAULT_LIST_FONT_SIZE,
        }
    }

    /// The heading of its group, and what is said under it.
    fn words(self) -> (&'static str, &'static str) {
        match self {
            SizeOf::Code => (
                "Editor & assistant font size",
                "The text of files, terminals and the conversation.",
            ),
            SizeOf::Explorer => (
                "Explorer font size",
                "The tree, Git and Search, at the right.",
            ),
            SizeOf::Sessions => (
                "Sessions font size",
                "The sessions, the tasks and the agents, at the left.",
            ),
        }
    }

    /// The ids of its − and + buttons.
    fn ids(self) -> (&'static str, &'static str) {
        match self {
            SizeOf::Code => ("font-smaller", "font-larger"),
            SizeOf::Explorer => ("explorer-font-smaller", "explorer-font-larger"),
            SizeOf::Sessions => ("sessions-font-smaller", "sessions-font-larger"),
        }
    }
}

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

    /// The − and + that make the text `of` smaller and larger, with the
    /// size between them.
    fn render_font_size(&self, of: SizeOf, size: u32, cx: &mut Context<Self>) -> gpui::Div {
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
                        .update(cx, |workspace, cx| workspace.set_size_of(of, size, cx))
                        .ok();
                }))
                .child(label)
        };
        let sizes = of.sizes();
        let smaller = size.checked_sub(1).filter(|size| sizes.contains(size));
        let larger = Some(size + 1).filter(|size| sizes.contains(size));
        let (smaller_id, larger_id) = of.ids();
        let note = if size == of.default_size() {
            "The default"
        } else {
            ""
        };
        div()
            .h(px(SETTINGS_ROW_HEIGHT))
            .px(px(SETTINGS_ROW_PADDING))
            .flex()
            .items_center()
            .child(step(smaller_id, "−", smaller))
            .child(
                div()
                    .w(px(SETTINGS_VALUE_WIDTH))
                    .flex_none()
                    .flex()
                    .justify_center()
                    .child(SharedString::from(size.to_string())),
            )
            .child(step(larger_id, "+", larger))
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
        let (chosen, sizes) = self
            .workspace
            .read_with(cx, |workspace, _| {
                (
                    workspace.theme_choice(),
                    SizeOf::ALL.map(|of| workspace.size_of(of)),
                )
            })
            .unwrap_or((
                ThemeChoice::default(),
                SizeOf::ALL.map(SizeOf::default_size),
            ));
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
            .child(note("The colours Norma is drawn in."))
            .children((0..THEMES.len()).map(|index| self.render_theme(index, chosen, cx)))
            .children(SizeOf::ALL.into_iter().zip(sizes).flat_map(|(of, size)| {
                // Where `layout::settings_size_button` says they are.
                let (title, said) = of.words();
                [
                    div().h(px(SETTINGS_GROUP_GAP)).flex_none(),
                    heading(title),
                    note(said),
                    self.render_font_size(of, size, cx),
                ]
            }))
    }
}
