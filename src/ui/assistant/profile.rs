//! The profile: PROFILE, the last row of the list of sessions, under
//! Agents, with Norma's mark before it, opens a sheet over the assistant,
//! in place of the conversation, as the MCP servers' is: each provider
//! with how it is on this machine. Claude Code and Codex: not installed,
//! signed out, or signed in and how (`model::agent::account`, which asks
//! their own programs and starts no conversation); Ollama: whether its
//! server answers, and with how many models.
//!
//! Norma has no sign-in of its own: it uses each provider's. Whether one
//! is signed in is asked only where `main.rs` lets the panel start what
//! is installed (`use_installed`): as the app starts, as the sheet or the
//! menu of models opens, and by Check again. The UI test never asks, and
//! says it (`set_signed`); not known is taken as signed in. A provider
//! known to be signed out stays offered, its heading in the menu of
//! models saying so.

use gpui::{
    ClickEvent, Context, Div, FocusHandle, FontWeight, Hsla, KeyDownEvent, MouseButton,
    SharedString, Stateful, Window, div, prelude::*, px,
};

use super::{AssistantPanel, ChatId, Offers};
use crate::{
    app::actions::{
        CloseFile, Copy, Cut, Find, FindNext, FindPrevious, GoToDefinition, GoToImplementations,
        GoToReferences, Paste, Redo, Replace, SelectAll, SendMessage, StopAgent, Undo,
    },
    model::agent::{
        Provider,
        account::{self, Accounts, Signed},
        presence::Presence,
        usage::{self, Limit, Usage},
    },
    ui::{
        icons::{self, icon},
        settings::{sessions_height, sessions_text},
        theme::theme,
        zoom::{sheet_height, sheet_text},
    },
};

/// How tall the row of the list of sessions that opens the sheet is, at
/// the default size of the sessions' text. It is the last thing of the
/// list, under Agents and a line.
pub const PROFILE_ENTRY_HEIGHT: f32 = 28.;
/// How tall the line between Agents and that row is, with its margins.
pub const PROFILE_LINE_HEIGHT: f32 = 9.;
/// How tall the head of the sheet, the line under it and a provider's
/// row are.
pub const PROFILE_HEAD_HEIGHT: f32 = 40.;
pub const PROFILE_INTRO_HEIGHT: f32 = 24.;
pub const PROFILE_ROW_HEIGHT: f32 = 48.;
/// The sheet's padding at its sides.
const SIDE: f32 = 12.;
const INTRO: &str = "Norma uses each provider's own sign-in.";

/// The sheet, open over the assistant.
pub(super) struct ProfileSheet {
    /// The conversation it was opened over: once another is shown, it is
    /// put away.
    pub(super) chat: ChatId,
    /// The keyboard is to go to the sheet when it is next drawn.
    focus_pending: bool,
}

/// How a provider is, as its row says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    /// Signed in, or running.
    Good,
    /// Installed, signed out.
    Out,
    /// Not installed, or not running.
    Missing,
    /// Not known, or being asked.
    Unknown,
}

/// A provider's row of the sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileRow {
    pub provider: Provider,
    pub standing: Standing,
    /// What is said under its name.
    pub status: String,
    /// Its limits, each window as the provider says it (Claude Code's
    /// session and weeks, Codex's 5h and week…), under the status.
    pub limits: Vec<Limit>,
    /// Why there are none, or that they are being asked; `None` where
    /// there is nothing to say (Ollama, not installed, not asked).
    pub limits_note: Option<String>,
}

/// How full a limit's bar is drawn as warning, then as an error.
const LIMIT_WARNING: u32 = 75;
const LIMIT_ERROR: u32 = 90;
/// How tall the line that says why there are no limits is, at the
/// default size.
pub const PROFILE_LIMIT_HEIGHT: f32 = 20.;

impl AssistantPanel {
    // ---- What tests and the workspace ask ----

    /// Says whether the user is signed in to `provider`. `main.rs` comes
    /// to it by asking the provider's program; a test says it.
    pub fn set_signed(&mut self, provider: Provider, signed: Signed, cx: &mut Context<Self>) {
        self.accounts.set(provider, signed);
        cx.notify();
    }

    /// Whether the user is known not to be signed in to `provider`.
    pub fn signed_out(&self, provider: Provider) -> bool {
        self.accounts.of(provider).out()
    }

    /// Whether the sheet is shown.
    pub fn profile_is_open(&self) -> bool {
        self.shown_profile().is_some()
    }

    /// The rows of the sheet, top to bottom: every provider, set up or
    /// not, in the order of their names.
    pub fn profile_rows(&self) -> Vec<ProfileRow> {
        [Provider::Claude, Provider::Codex, Provider::Ollama]
            .into_iter()
            .map(|provider| {
                let (standing, status) = self.standing_of(provider);
                let (limits, limits_note) = self.limits_of(provider, standing);
                ProfileRow {
                    provider,
                    standing,
                    status,
                    limits,
                    limits_note,
                }
            })
            .collect()
    }

    fn standing_of(&self, provider: Provider) -> (Standing, String) {
        if provider == Provider::Ollama {
            return self.ollama_standing();
        }
        if self.is_missing(provider) {
            return (Standing::Missing, "Not installed".to_string());
        }
        match self.accounts.of(provider) {
            Signed::Out => (Standing::Out, "Signed out".to_string()),
            Signed::In(account) => {
                let label = account.label();
                (
                    Standing::Good,
                    if label.is_empty() {
                        "Signed in".to_string()
                    } else {
                        format!("Signed in · {label}")
                    },
                )
            }
            Signed::Unknown if self.asking_accounts => (Standing::Unknown, "Checking…".to_string()),
            Signed::Unknown if self.presences.of(provider) == Presence::There => (
                Standing::Unknown,
                "Installed · sign-in not known".to_string(),
            ),
            Signed::Unknown => (Standing::Unknown, "Sign-in not known".to_string()),
        }
    }

    /// The limits of `provider` as its row shows them: none for Ollama or
    /// one not installed; what is known, else that they are being asked,
    /// else why there are none.
    fn limits_of(&self, provider: Provider, standing: Standing) -> (Vec<Limit>, Option<String>) {
        if !usage::has_limits(provider) || standing == Standing::Missing {
            return (Vec::new(), None);
        }
        match self.usage(provider) {
            Usage::Known(limits) if !limits.is_empty() => (limits.clone(), None),
            _ if self.asking_usage(provider) => (Vec::new(), Some("Checking limits…".to_string())),
            Usage::Known(_) => (Vec::new(), Some("No limits said".to_string())),
            Usage::Unavailable(why) => (Vec::new(), Some(format!("Limits: {why}"))),
            Usage::Unknown => (Vec::new(), None),
        }
    }

    /// Ollama has no account: its server answers or does not.
    fn ollama_standing(&self) -> (Standing, String) {
        if self.is_missing(Provider::Ollama) {
            return (Standing::Missing, "Not running".to_string());
        }
        match &self.ollama {
            Offers::Known(models) => (
                Standing::Good,
                match models.len() {
                    0 => "Running · no models".to_string(),
                    1 => "Running · 1 model".to_string(),
                    count => format!("Running · {count} models"),
                },
            ),
            Offers::Asking => (Standing::Unknown, "Checking…".to_string()),
            Offers::Failed(_) if self.presences.of(Provider::Ollama) == Presence::There => {
                (Standing::Missing, "Not answering".to_string())
            }
            Offers::Unknown | Offers::Failed(_) => (Standing::Unknown, "Not known".to_string()),
        }
    }

    // ---- Asking ----

    /// Asks Claude Code's and Codex's own programs whether they are
    /// signed in, on a background thread, one asking at a time. Only
    /// where the panel may start what is installed; a stand-in is never
    /// asked.
    pub(super) fn look_for_accounts(&mut self, cx: &mut Context<Self>) {
        if !self.installed || self.asking_accounts {
            return;
        }
        self.asking_accounts = true;
        cx.spawn(async move |this, cx| {
            let accounts: Accounts = cx.background_spawn(async move { account::look() }).await;
            this.update(cx, |this, cx| {
                this.asking_accounts = false;
                this.accounts = accounts;
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Check again, in the head of the sheet: every provider is looked
    /// for, and those with an account asked whether it is signed in.
    pub fn check_profile(&mut self, cx: &mut Context<Self>) {
        self.look_for_providers(cx);
        self.look_for_accounts(cx);
        self.look_for_usage(&[Provider::Claude, Provider::Codex], cx);
        cx.notify();
    }

    // ---- Opening, closing ----

    pub(super) fn shown_profile(&self) -> Option<&ProfileSheet> {
        let shown = self.shown()?.id;
        self.profile.as_ref().filter(|sheet| sheet.chat == shown)
    }

    /// Opens the sheet over the assistant, in place of another sheet if
    /// one was open, and looks at the providers again. With no provider
    /// set up too: that is what it then says.
    pub fn open_profile(&mut self, cx: &mut Context<Self>) {
        let Some(chat) = self.shown().map(|chat| chat.id) else {
            return;
        };
        self.menu = None;
        self.servers = None;
        self.orchestration = None;
        self.search = None;
        self.profile = Some(ProfileSheet {
            chat,
            focus_pending: true,
        });
        self.check_profile(cx);
    }

    /// Puts the sheet away once the conversation it was opened over is
    /// no longer shown (another tab, a new chat, a session opened).
    pub(super) fn drop_stale_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.shown().map(|chat| chat.id);
        if self
            .profile
            .as_ref()
            .is_some_and(|sheet| Some(sheet.chat) != shown)
        {
            self.profile = None;
            if self.profile_focus.is_focused(window) {
                window.focus(&self.focus, cx);
            }
        }
    }

    /// Puts the sheet away and gives the keyboard back to the message.
    pub fn close_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.profile.take().is_some() {
            window.focus(&self.focus, cx);
            cx.notify();
        }
    }

    fn profile_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.keystroke.key != "escape" {
            return;
        }
        self.close_profile(window, cx);
        cx.stop_propagation();
    }

    // ---- Drawing ----

    /// The row of the list of sessions that opens the sheet, and puts it
    /// away again: the last, under Agents, Norma's mark before its name.
    /// It is there with no provider set up too.
    pub(super) fn render_profile_entry(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = theme();
        let open = self.shown_profile().is_some();
        div()
            .id("profile-entry")
            .h(px(sessions_height(PROFILE_ENTRY_HEIGHT)))
            .mx_2()
            .px_2()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .rounded_md()
            .cursor_pointer()
            .text_size(sessions_text(11.))
            .font_weight(FontWeight::BOLD)
            .text_color(theme.text_muted)
            .when(open, |row| row.bg(theme.selected))
            .hover(|style| style.bg(theme.hover))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                if this.shown_profile().is_some() {
                    this.close_profile(window, cx);
                } else {
                    this.open_profile(cx);
                }
            }))
            .child(icon(icons::NORMA, theme.accent))
            .child("PROFILE")
    }

    /// The sheet, in place of the conversation and the message.
    pub(super) fn render_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let theme = theme();
        let focus: FocusHandle = self.profile_focus.clone();
        let Some(sheet) = self.profile.as_mut() else {
            return div();
        };
        if std::mem::take(&mut sheet.focus_pending) {
            window.focus(&focus, cx);
        }
        let header = div()
            .h(px(PROFILE_HEAD_HEIGHT))
            .px(px(SIDE))
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .child(icon(icons::NORMA, theme.accent).size(px(16.)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(sheet_text(15.))
                    .font_weight(FontWeight::BOLD)
                    .child("Profile"),
            )
            .child(
                div()
                    .id("profile-check")
                    .h(px(sheet_height(24.)))
                    .px_2()
                    .flex()
                    .flex_none()
                    .items_center()
                    .rounded_md()
                    .border_1()
                    .border_color(theme.border)
                    .cursor_pointer()
                    .text_size(sheet_text(12.))
                    .hover(|style| style.bg(theme.hover))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.check_profile(cx);
                    }))
                    .child("Check again"),
            )
            .child(
                div()
                    .id("profile-close")
                    .size(px(24.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|style| style.bg(theme.hover))
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.close_profile(window, cx);
                    }))
                    .child(icon(icons::CROSS, theme.text_muted).size(px(14.))),
            );
        let intro = div()
            .h(px(sheet_height(PROFILE_INTRO_HEIGHT)))
            .px(px(SIDE))
            .flex()
            .flex_none()
            .items_center()
            .text_size(sheet_text(12.))
            .text_color(theme.text_muted)
            .child(div().min_w_0().truncate().child(INTRO));
        let rows = self.profile_rows().into_iter().map(|row| {
            let (mark, color): (&str, Hsla) = match row.standing {
                Standing::Good => ("●", theme.working),
                Standing::Out => ("⚠", theme.warning),
                Standing::Missing => ("✕", theme.error),
                Standing::Unknown => ("○", theme.idle),
            };
            let head = div()
                .h(px(sheet_height(PROFILE_ROW_HEIGHT)))
                .flex()
                .flex_none()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .w(px(14.))
                        .flex_none()
                        .text_size(sheet_text(11.))
                        .text_color(color)
                        .child(mark),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(div().truncate().child(row.provider.name()))
                        .child(
                            div()
                                .truncate()
                                .text_size(sheet_text(12.))
                                .text_color(match row.standing {
                                    Standing::Out => theme.warning,
                                    _ => theme.text_muted,
                                })
                                .child(SharedString::from(row.status)),
                        ),
                );
            let limits = row.limits.iter().map(|limit| render_limit(limit, theme));
            let note = row.limits_note.map(|note| {
                div()
                    .h(px(sheet_height(PROFILE_LIMIT_HEIGHT)))
                    .pl(px(LIMIT_INDENT))
                    .flex()
                    .items_center()
                    .text_size(sheet_text(11.))
                    .text_color(theme.text_muted)
                    .child(div().min_w_0().truncate().child(SharedString::from(note)))
            });
            let more = !row.limits.is_empty() || note.is_some();
            div()
                .px(px(SIDE))
                .flex()
                .flex_col()
                .flex_none()
                .border_t_1()
                .border_color(theme.border)
                .when(more, |row| row.pb_2())
                .child(head)
                .children(limits)
                .children(note)
        });
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .pb_2()
            .text_size(sheet_text(13.))
            .text_color(theme.text)
            .track_focus(&focus)
            .key_context("ProfileSheet")
            .on_key_down(cx.listener(|this, event, window, cx| {
                this.profile_key_down(event, window, cx);
            }))
            // What would act on the message or the file beside it does
            // nothing here.
            .on_action(|_: &Undo, _, _| {})
            .on_action(|_: &Redo, _, _| {})
            .on_action(|_: &Cut, _, _| {})
            .on_action(|_: &Copy, _, _| {})
            .on_action(|_: &Paste, _, _| {})
            .on_action(|_: &SelectAll, _, _| {})
            .on_action(|_: &SendMessage, _, _| {})
            .on_action(|_: &StopAgent, _, _| {})
            .on_action(|_: &Find, _, _| {})
            .on_action(|_: &Replace, _, _| {})
            .on_action(|_: &FindNext, _, _| {})
            .on_action(|_: &FindPrevious, _, _| {})
            .on_action(|_: &GoToDefinition, _, _| {})
            .on_action(|_: &GoToImplementations, _, _| {})
            .on_action(|_: &GoToReferences, _, _| {})
            .on_action(|_: &CloseFile, _, _| {})
            // A press anywhere in it keeps the keyboard in the sheet.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    window.focus(&this.profile_focus, cx);
                }),
            )
            .child(header)
            .child(intro)
            .child(
                div()
                    .id("profile-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .children(rows),
            )
    }
}

/// Where a limit's line starts: under the provider's name, past its mark.
const LIMIT_INDENT: f32 = 22.;

/// One limit: its label and the percent used, a bar of it under them,
/// and when it resets under that. Stacked, so a narrow panel cuts only
/// the texts, never the percent.
fn render_limit(limit: &Limit, theme: &crate::ui::theme::Theme) -> Div {
    let used = limit.used_percent.min(100);
    let color = if used >= LIMIT_ERROR {
        theme.error
    } else if used >= LIMIT_WARNING {
        theme.warning
    } else {
        theme.accent
    };
    let head = div()
        .flex()
        .items_center()
        .gap_2()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .child(SharedString::from(limit.label.clone())),
        )
        .child(
            div()
                .flex_none()
                .text_color(theme.text)
                .child(SharedString::from(format!("{used}%"))),
        );
    let bar = div()
        .mt(px(3.))
        .w_full()
        .h(px(5.))
        .rounded_sm()
        .bg(theme.border)
        .child(
            div()
                .h_full()
                .w(gpui::relative(used as f32 / 100.))
                .rounded_sm()
                .bg(color),
        );
    div()
        .pt(px(6.))
        .pl(px(LIMIT_INDENT))
        .flex()
        .flex_col()
        .text_size(sheet_text(11.))
        .text_color(theme.text_muted)
        .child(head)
        .child(bar)
        .children(limit.resets_now().map(|resets| {
            div()
                .mt(px(2.))
                .min_w_0()
                .truncate()
                .text_size(sheet_text(10.))
                .child(SharedString::from(format!("Resets {resets}")))
        }))
}
