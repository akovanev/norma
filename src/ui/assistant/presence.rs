//! Which providers are set up on this machine, as the panel knows it
//! (`model::agent::presence`): looked for as the app starts, on a
//! background thread, only where `main.rs` lets the panel start what is
//! installed (`use_installed`), and again when the menu of models or a
//! sheet opens. A provider known to be missing is not offered: not in
//! the menu of models, the sheets' menus and rows, nor Norma's starting
//! places. With none at all the panel says what to install, in place of
//! the welcome, and nothing that needs a provider can be used.
//!
//! The UI test never lets the panel look (it never calls
//! `use_installed`): there every provider stays `Unknown`, taken as
//! there, unless a scenario says otherwise (`set_presence`).

use gpui::{ClickEvent, Context, Div, FontWeight, div, prelude::*, px, relative};

use super::{AssistantPanel, Offers};
use crate::{
    model::{
        agent::{
            Provider,
            presence::{self, Presence, Presences},
        },
        orchestration::{Offered, run::Known},
    },
    ui::theme::theme,
};

/// What the panel says where the welcome would be when no provider is
/// set up.
pub(super) const NONE_TITLE: &str = "No assistant is set up";
pub(super) const NONE_TEXT: &str = "Found none of Claude Code, Codex or Ollama. Install \
    Claude Code or Codex, or install and start Ollama, then check again.";

impl AssistantPanel {
    // ---- What tests and the workspace ask ----

    /// Says whether `provider` is set up. `main.rs` comes to it by
    /// looking; a test says it.
    pub fn set_presence(&mut self, provider: Provider, presence: Presence, cx: &mut Context<Self>) {
        if self.presences.of(provider) == presence {
            return;
        }
        self.presences.set(provider, presence);
        self.presence_changed(cx);
    }

    /// How each provider is, as far as is known.
    pub fn presences(&self) -> Presences {
        self.presences
    }

    /// Whether no provider at all is set up: nothing that needs one can
    /// be used.
    pub fn no_provider(&self) -> bool {
        self.presences.none()
    }

    /// Whether `provider` is known not to be set up.
    pub(super) fn is_missing(&self, provider: Provider) -> bool {
        self.presences.missing(provider)
    }

    /// The provider a new conversation is with, when no model was chosen
    /// yet: the first that is not missing, Claude Code first.
    pub(super) fn first_provider(&self) -> Provider {
        [Provider::Claude, Provider::Codex, Provider::Ollama]
            .into_iter()
            .find(|provider| match provider {
                // Only where Codex may be asked at all.
                Provider::Codex => self.codex_listed(),
                _ => !self.is_missing(*provider),
            })
            .unwrap_or(Provider::Claude)
    }

    /// What `offers` of `provider` are, as the setup takes them: missing
    /// where it is known not to be set up.
    pub(super) fn offered_of<'a>(&self, provider: Provider, offers: &'a Offers) -> Offered<'a> {
        if self.is_missing(provider) {
            return Offered::Missing;
        }
        match offers {
            Offers::Unknown | Offers::Asking => Offered::Unknown,
            Offers::Failed(_) => Offered::Absent,
            Offers::Known(models) => Offered::Known(models),
        }
    }

    /// The same, owned, as a run is given it.
    pub(super) fn known_of(&self, provider: Provider, offers: &Offers) -> Known {
        match self.offered_of(provider, offers) {
            Offered::Unknown => Known::Unknown,
            Offered::Absent => Known::Absent,
            Offered::Missing => Known::Missing,
            Offered::Known(models) => Known::Models(models.to_vec()),
        }
    }

    // ---- Looking ----

    /// Looks for every provider, on a background thread: Claude Code
    /// and Codex by their programs (neither is started), Ollama by its
    /// server answering. Only where the panel may start what is
    /// installed; a stand-in is not looked for.
    pub(super) fn look_for_providers(&mut self, cx: &mut Context<Self>) {
        if !self.installed {
            return;
        }
        let host = self.ollama_host.clone();
        cx.spawn(async move |this, cx| {
            let looked = cx
                .background_spawn(async move { presence::look(host.as_deref()) })
                .await;
            this.update(cx, |this, cx| {
                this.ollama = match looked.ollama {
                    Ok(models) => Offers::Known(models),
                    Err(why) => Offers::Failed(why),
                };
                this.take_presences(looked.presences, cx);
            })
            .ok();
        })
        .detach();
    }

    /// Looks again for Claude Code and Codex where they were missing (a
    /// file looked for, on a background thread): they may have been
    /// installed since. Ollama is looked at as its models are asked.
    pub(super) fn look_again(&mut self, cx: &mut Context<Self>) {
        if !self.installed {
            return;
        }
        let missing: Vec<Provider> = [Provider::Claude, Provider::Codex]
            .into_iter()
            .filter(|provider| self.is_missing(*provider))
            .collect();
        if missing.is_empty() {
            return;
        }
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn(async move {
                    missing
                        .into_iter()
                        .map(|provider| (provider, presence::installed(provider)))
                        .collect::<Vec<_>>()
                })
                .await;
            this.update(cx, |this, cx| {
                let mut presences = this.presences;
                for (provider, presence) in found {
                    presences.set(provider, presence);
                }
                this.take_presences(presences, cx);
            })
            .ok();
        })
        .detach();
    }

    /// Ollama answered for its models, or did not: whether it is there.
    /// Only where the panel may start what is installed and Ollama is
    /// the user's own, not a stand-in.
    pub(super) fn ollama_answered(&mut self, answered: bool, cx: &mut Context<Self>) {
        if !self.installed || self.ollama_host.is_some() {
            return;
        }
        let mut presences = self.presences;
        presences.set(
            Provider::Ollama,
            if answered {
                Presence::There
            } else {
                Presence::Missing
            },
        );
        self.take_presences(presences, cx);
    }

    /// Check again, under the note that none is set up.
    pub fn check_providers(&mut self, cx: &mut Context<Self>) {
        self.look_for_providers(cx);
        cx.notify();
    }

    fn take_presences(&mut self, presences: Presences, cx: &mut Context<Self>) {
        if self.presences != presences {
            let found = [Provider::Claude, Provider::Ollama, Provider::Codex]
                .into_iter()
                .any(|provider| self.is_missing(provider) && !presences.missing(provider));
            self.presences = presences;
            self.presence_changed(cx);
            // One set up since is asked for its models where they are
            // being shown.
            if found
                && (self.menu.is_some() || self.orchestration.is_some() || self.servers.is_some())
            {
                self.ask_models(cx);
            }
        }
        cx.notify();
    }

    /// What is known of the providers changed: a conversation in which
    /// nothing was said, with a provider that is missing and no model
    /// chosen, is with the first that is there; what a run is given is
    /// told again; and menus that list a missing provider are put away.
    fn presence_changed(&mut self, cx: &mut Context<Self>) {
        let first = self.first_provider();
        let missing = self.presences;
        for chat in &mut self.chats {
            let unchosen = chat.model.is_none()
                && chat.parts.is_empty()
                && !chat.busy
                && chat.session.is_none()
                && chat.agent_of.is_none();
            if unchosen
                && chat.provider != first
                && matches!(
                    chat.provider,
                    Provider::Claude | Provider::Codex | Provider::Ollama
                )
                && missing.missing(chat.provider)
            {
                chat.provider = first;
                chat.effort = None;
            }
        }
        // The choice new conversations start with, if its provider is
        // gone.
        if self
            .chosen
            .as_ref()
            .is_some_and(|model| missing.missing(model.provider))
        {
            self.chosen = None;
            self.chosen_effort = None;
        }
        // The sheet's side of a provider that went missing goes.
        let sides = self.orchestration_sides();
        if let Some(sheet) = &mut self.orchestration {
            sheet.leave_missing_side(&sides);
        }
        self.tell_all_run_settings();
        cx.notify();
    }

    /// Tells every conversation with the orchestrator the settings of a
    /// run as they are now: a plan may be waiting for a provider's models.
    pub(super) fn tell_all_run_settings(&self) {
        for chat in &self.chats {
            if chat.provider == Provider::Orchestrator
                && let Some(session) = &chat.session
            {
                self.tell_run_settings(session);
            }
        }
    }

    // ---- Drawing ----

    /// What is said in place of the welcome when no provider is set up:
    /// what to install, and Check again. Drawn where the welcome is, so
    /// the message under it stays where it is.
    pub(super) fn render_no_provider(&self, welcome: Div, cx: &mut Context<Self>) -> Div {
        let theme = theme();
        welcome
            .child(
                div()
                    .text_size(px(15.))
                    .font_weight(FontWeight::MEDIUM)
                    .child(NONE_TITLE),
            )
            .child(
                div()
                    .max_w(px(320.))
                    .text_color(theme.text_muted)
                    .text_size(px(12.))
                    .line_height(relative(1.5))
                    .text_center()
                    .child(NONE_TEXT),
            )
            .child(
                div()
                    .id("check-providers")
                    .px_3()
                    .py(px(3.))
                    .rounded_md()
                    .border_1()
                    .border_color(theme.border)
                    .text_size(px(12.))
                    .cursor_pointer()
                    .hover(|style| style.bg(theme.hover))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.check_providers(cx);
                    }))
                    .child("Check again"),
            )
    }
}
