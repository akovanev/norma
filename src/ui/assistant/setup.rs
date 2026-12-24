//! Setup: the one row at the bottom of the list of sessions, under Agents
//! and a line, that opens a popup over the window with the sheets that
//! were each a row of their own: MCP servers, the orchestration and the
//! profile. Its sections are listed at its left; the sheet of the one
//! shown is at its right, as it always was drawn.
//!
//! Which section is shown is which sheet is open (`servers`,
//! `orchestration`, `profile`: opening one puts the others away, and
//! notes itself as the section shown last, `setup_last`), so the popup
//! has no state of its own beyond that. It is
//! not the conversation's: another conversation shown leaves it open. It
//! is drawn by the workspace, over a cover of the whole window
//! ([`AssistantPanel::render_setup`]); a click on the cover, Escape and
//! the sheet's × put it away.

use gpui::{
    AnyElement, ClickEvent, Context, Div, FontWeight, MouseButton, SharedString, Stateful, Window,
    deferred, div, prelude::*, px,
};

use super::AssistantPanel;
use crate::{
    model::agent::Provider,
    ui::{
        icons::{self, icon},
        settings::{sessions_height, sessions_text},
        theme::theme,
    },
};

/// How tall the row of the list of sessions that opens the popup is, at
/// the default size of the sessions' text: the last thing of the list.
pub const SETUP_ENTRY_HEIGHT: f32 = 28.;
/// How tall the line between Agents and that row is, with its margins.
pub const SETUP_LINE_HEIGHT: f32 = 9.;
/// How far the popup is kept from the window's edges, and how large it
/// grows at most.
const MARGIN: f32 = 24.;
const MOST_WIDTH: f32 = 760.;
const MOST_HEIGHT: f32 = 680.;
/// How wide the list of sections at the popup's left is.
const SECTIONS_WIDTH: f32 = 150.;
/// How tall the popup's title over the sections is, and each section.
const TITLE_HEIGHT: f32 = 40.;
pub const SETUP_SECTION_HEIGHT: f32 = 30.;

/// A section of the popup, each a sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetupSection {
    Servers,
    Orchestration,
    Profile,
}

impl SetupSection {
    pub const ALL: [SetupSection; 3] = [Self::Servers, Self::Orchestration, Self::Profile];

    fn name(self) -> &'static str {
        match self {
            Self::Servers => "MCP Servers",
            Self::Orchestration => "Orchestration",
            Self::Profile => "Profile",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Servers => "servers",
            Self::Orchestration => "orchestration",
            Self::Profile => "profile",
        }
    }
}

/// Where the popup is in a window of `window` (width, height): its box,
/// as left, top, right and bottom, centered and kept [`MARGIN`] from the
/// edges.
fn popup_box(window: (f32, f32)) -> (f32, f32, f32, f32) {
    let width = (window.0 - 2. * MARGIN).clamp(0., MOST_WIDTH);
    let height = (window.1 - 2. * MARGIN).clamp(0., MOST_HEIGHT);
    let left = ((window.0 - width) / 2.).round();
    let top = ((window.1 - height) / 2.).round();
    (left, top, left + width, top + height)
}

/// Where the sheet of the section shown is drawn in a window of `window`
/// (width, height): left, top, right and bottom, the popup's right part.
/// The one place that works it out, for drawing and for the tests.
pub fn setup_content(window: (f32, f32)) -> (f32, f32, f32, f32) {
    let (left, top, right, bottom) = popup_box(window);
    ((left + SECTIONS_WIDTH).min(right), top, right, bottom)
}

/// The middle of `section`'s row in the popup's list of sections.
pub fn setup_section_center(section: SetupSection, window: (f32, f32)) -> (f32, f32) {
    let (left, top, _, _) = popup_box(window);
    let index = SetupSection::ALL
        .iter()
        .position(|it| *it == section)
        .unwrap_or(0);
    (
        left + SECTIONS_WIDTH / 2.,
        top + TITLE_HEIGHT + SETUP_SECTION_HEIGHT * (index as f32 + 0.5),
    )
}

impl AssistantPanel {
    /// The section shown, while the popup is open.
    pub fn setup_section(&self) -> Option<SetupSection> {
        if self.servers.is_some() {
            Some(SetupSection::Servers)
        } else if self.orchestration.is_some() {
            Some(SetupSection::Orchestration)
        } else if self.profile.is_some() {
            Some(SetupSection::Profile)
        } else {
            None
        }
    }

    /// Whether `section` can be shown: the servers and the orchestration
    /// need a provider set up, the profile does not.
    fn section_can_open(&self, section: SetupSection) -> bool {
        section == SetupSection::Profile || !self.no_provider()
    }

    /// Opens the popup on `section`, or shows it in the popup open; one
    /// shown already is left as it is (its Claude Code is not started
    /// anew).
    pub fn open_setup(&mut self, section: SetupSection, cx: &mut Context<Self>) {
        if self.setup_section() == Some(section) || !self.section_can_open(section) {
            return;
        }
        match section {
            SetupSection::Servers => self.open_servers(cx),
            SetupSection::Orchestration => self.open_orchestration(cx),
            SetupSection::Profile => self.open_profile(cx),
        }
    }

    /// Puts the popup away, whichever section it shows (the servers'
    /// own Claude Code ends with it), and gives the keyboard back to the
    /// message.
    pub fn close_setup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_servers(window, cx);
        self.close_orchestration(window, cx);
        self.close_profile(window, cx);
    }

    /// What the row of Setup says beside its name: how many providers are
    /// set up, as known without asking anything.
    pub fn setup_status(&self) -> String {
        let count = [Provider::Claude, Provider::Codex, Provider::Ollama]
            .into_iter()
            .filter(|provider| match provider {
                Provider::Codex => self.codex_listed(),
                _ => !self.is_missing(*provider),
            })
            .count();
        match count {
            0 => "no provider".to_string(),
            1 => "1 provider".to_string(),
            n => format!("{n} providers"),
        }
    }

    /// The row of the list of sessions that opens the popup, on the
    /// section shown last (the profile with no provider set up), and
    /// puts it away again: the last, under Agents, Norma's mark before
    /// its name and how many providers are set up after it.
    pub(super) fn render_setup_entry(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = theme();
        let open = self.setup_section().is_some();
        div()
            .id("setup-entry")
            .h(px(sessions_height(SETUP_ENTRY_HEIGHT)))
            .mx_2()
            .px_2()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .rounded_md()
            .cursor_pointer()
            .text_size(sessions_text(11.))
            .text_color(theme.text_muted)
            .when(open, |row| row.bg(theme.selected))
            .hover(|style| style.bg(theme.hover))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                if this.setup_section().is_some() {
                    this.close_setup(window, cx);
                } else {
                    let last = this.setup_last;
                    let section = if this.section_can_open(last) {
                        last
                    } else {
                        SetupSection::Profile
                    };
                    this.open_setup(section, cx);
                }
            }))
            .child(icon(icons::NORMA, theme.accent))
            .child(div().font_weight(FontWeight::BOLD).child("SETUP"))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .child(SharedString::from(self.setup_status())),
            )
    }

    /// The popup, while a section is shown: a cover of the whole window
    /// that puts it away when clicked, and over it, in the middle, the
    /// list of sections and the sheet of the one shown. Drawn by the
    /// workspace at its root, so nothing of the parts under it clips it.
    pub fn render_setup(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let section = self.setup_section()?;
        let theme = theme();
        let viewport = window.viewport_size();
        let size = (f32::from(viewport.width), f32::from(viewport.height));
        let (left, top, right, bottom) = popup_box(size);
        // The keyboard stays in it while it is open: nothing under the
        // cover can be clicked, so whatever took the keyboard meanwhile
        // (another conversation shown, Go to File, the terminal) gives it
        // back to the sheet, and Escape still puts it away.
        let focus = match section {
            SetupSection::Servers => self.servers_focus.clone(),
            SetupSection::Orchestration => self.orchestration_focus.clone(),
            SetupSection::Profile => self.profile_focus.clone(),
        };
        if !focus.is_focused(window) {
            window.focus(&focus, cx);
        }
        let sheet = match section {
            SetupSection::Servers => self.render_servers(window, cx),
            SetupSection::Orchestration => self.render_orchestration(window, cx),
            SetupSection::Profile => self.render_profile(window, cx),
        };
        let sections = SetupSection::ALL.map(|it| {
            let shown = it == section;
            let can = self.section_can_open(it);
            div()
                .id(SharedString::from(format!("setup-section-{}", it.key())))
                .h(px(SETUP_SECTION_HEIGHT))
                .mx_2()
                .px_2()
                .flex()
                .flex_none()
                .items_center()
                .rounded_md()
                .text_size(px(13.))
                .text_color(if shown { theme.text } else { theme.text_muted })
                .when(shown, |row| row.bg(theme.selected))
                .when(!can, |row| row.opacity(0.5))
                .when(can && !shown, |row| {
                    row.cursor_pointer()
                        .hover(|style| style.bg(theme.hover))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.open_setup(it, cx);
                        }))
                })
                .child(it.name())
        });
        let list = div()
            .w(px(SECTIONS_WIDTH))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .bg(theme.sidebar)
            .border_r_1()
            .border_color(theme.border)
            .child(
                div()
                    .h(px(TITLE_HEIGHT))
                    .px_4()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_2()
                    .text_size(px(15.))
                    .font_weight(FontWeight::BOLD)
                    .child(icon(icons::NORMA, theme.accent).size(px(16.)))
                    .child("Setup"),
            )
            .children(sections);
        let body = div()
            .id("setup-popup")
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(right - left))
            .h(px(bottom - top))
            .flex()
            .overflow_hidden()
            .rounded_lg()
            .border_1()
            .border_color(theme.border)
            .bg(theme.background)
            .text_color(theme.text)
            .shadow_lg()
            // A press in it goes no further, to the cover under it.
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(list)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(sheet),
            );
        let close = || {
            cx.listener(|this, _: &gpui::MouseDownEvent, window, cx| {
                this.close_setup(window, cx);
            })
        };
        Some(
            deferred(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .occlude()
                    .bg(theme.cover)
                    .on_mouse_down(MouseButton::Left, close())
                    .on_mouse_down(MouseButton::Right, close())
                    .child(body),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }
}
