//! How much of their limits the user has used with Claude Code and Codex
//! (`model::agent::usage`), as the panel knows it, for the profile; and
//! Codex's commands, which Norma carries out itself (`/status`, `/mcp`,
//! `/new`), since Codex runs none it is sent.
//!
//! The limits are asked only where `main.rs` lets the panel start what is
//! installed (`installed`): as the profile opens and by its Check again
//! (never as the app starts), and by `/status`. Each
//! provider is asked on a background thread, one asking of it at a time.
//! The UI test never asks, and says them (`set_usage`).

use gpui::{AppContext, Context};

use super::{AssistantPanel, Part, Suggesting};
use crate::model::{
    agent::{
        Provider,
        account::Signed,
        usage::{self, Usage},
    },
    slash,
};

impl AssistantPanel {
    // ---- What the profile, tests and the workspace ask ----

    /// What is known of `provider`'s limits.
    pub fn usage(&self, provider: Provider) -> &Usage {
        self.usages.of(provider)
    }

    /// Whether `provider` is being asked for its limits now.
    pub fn asking_usage(&self, provider: Provider) -> bool {
        self.asking_usage.contains(&provider)
    }

    /// Says what is known of `provider`'s limits. Asking the programs
    /// comes to it; a test says it. A `/status` that waits for them is
    /// written again.
    pub fn set_usage(&mut self, provider: Provider, usage: Usage, cx: &mut Context<Self>) {
        self.usages.set(provider, usage);
        self.rewrite_statuses();
        cx.notify();
    }

    // ---- Asking ----

    /// Asks each of `providers` that has limits for them, on a background
    /// thread, unless it is being asked already. Only where the panel may
    /// start what is installed; a stand-in is never asked.
    pub(super) fn look_for_usage(&mut self, providers: &[Provider], cx: &mut Context<Self>) {
        if !self.installed {
            return;
        }
        for &provider in providers {
            if !usage::has_limits(provider) || self.asking_usage.contains(&provider) {
                continue;
            }
            self.asking_usage.push(provider);
            cx.spawn(async move |this, cx| {
                let found = cx
                    .background_spawn(async move { usage::look_one(provider) })
                    .await;
                this.update(cx, |this, cx| {
                    this.asking_usage.retain(|one| *one != provider);
                    this.set_usage(provider, found, cx);
                })
                .ok();
            })
            .detach();
        }
        cx.notify();
    }

    // ---- Codex's commands ----

    /// Carries out `text` if it is one of Codex's commands, typed whole
    /// to Codex with nothing attached; whether it was. Nothing is sent.
    pub(super) fn local_command(
        &mut self,
        index: usize,
        text: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        let chat = &self.chats[index];
        if chat.provider != Provider::Codex || !chat.attached.is_empty() || !chat.files.is_empty() {
            return false;
        }
        let commands = slash::codex();
        let Some(command) = slash::command_in(&commands, text) else {
            return false;
        };
        let name = command.name.clone();
        let chat = &mut self.chats[index];
        chat.message.take();
        chat.suggesting = Suggesting::default();
        chat.refused = None;
        match name.as_str() {
            "status" => self.show_status(index, cx),
            "mcp" => self.open_servers_on(Some(Provider::Codex), cx),
            "new" => self.fresh_chat(),
            _ => {}
        }
        cx.notify();
        true
    }

    /// Says, as a note of the panel's, the model and effort of the
    /// conversation at `index`, its folder, the account and the limits;
    /// asks for the limits again, and writes the note again when they
    /// come.
    fn show_status(&mut self, index: usize, cx: &mut Context<Self>) {
        let provider = self.chats[index].provider;
        // Asked afresh each time, where they can be: what was said may be
        // hours old, or a timeout as the app started.
        self.look_for_usage(&[provider], cx);
        let text = self.status_text(index);
        let waiting = self.status_waits(provider);
        let chat = &mut self.chats[index];
        let at = chat.push(Part::Note {
            text: text.into(),
            error: false,
        });
        chat.status_at = waiting.then_some(at);
    }

    /// What `/status` says of the conversation at `index`. Whose the
    /// account is (an email) is never said: a note is kept with the chat.
    fn status_text(&self, index: usize) -> String {
        let chat = &self.chats[index];
        let provider = chat.provider;
        let name = provider.name();
        let mut lines = vec![format!("{name} status")];
        let model = match &chat.model {
            Some(model) => model.name.clone(),
            None => format!("as {name} has it set"),
        };
        lines.push(format!("Model: {model}"));
        lines.push(format!(
            "Effort: {}",
            chat.effort
                .clone()
                .unwrap_or_else(|| format!("as {name} has it set"))
        ));
        lines.push(format!(
            "Folder: {}",
            self.folder_of(chat)
                .as_ref()
                .map_or("none open".to_string(), |folder| folder
                    .display()
                    .to_string())
        ));
        let account = match self.accounts.of(provider) {
            Signed::In(account) => {
                let how: Vec<&str> = [&account.how, &account.plan]
                    .into_iter()
                    .flatten()
                    .map(String::as_str)
                    .collect();
                if how.is_empty() {
                    "signed in".to_string()
                } else {
                    format!("signed in · {}", how.join(" · "))
                }
            }
            Signed::Out => "signed out".to_string(),
            Signed::Unknown => "not known".to_string(),
        };
        lines.push(format!("Account: {account}"));
        match self.usage(provider) {
            Usage::Known(limits) => {
                lines.push("Limits:".to_string());
                lines.extend(limits.iter().map(|limit| format!("  {}", limit.line())));
            }
            Usage::Unavailable(why) => lines.push(format!("Limits: {why}")),
            Usage::Unknown if self.asking_usage(provider) => {
                lines.push(format!("Limits: asking {name}…"));
            }
            Usage::Unknown => lines.push("Limits: not known".to_string()),
        }
        lines.join("\n")
    }

    /// Whether a `/status` of `provider` is still to be written again:
    /// while its limits are asked for or not known (a test says them
    /// later).
    fn status_waits(&self, provider: Provider) -> bool {
        self.asking_usage(provider) || *self.usage(provider) == Usage::Unknown
    }

    /// Writes again each `/status` that waits for limits, and stops
    /// waiting once they are known or said to be unavailable.
    fn rewrite_statuses(&mut self) {
        for index in 0..self.chats.len() {
            let Some(at) = self.chats[index].status_at else {
                continue;
            };
            let text = self.status_text(index);
            let waiting = self.status_waits(self.chats[index].provider);
            let chat = &mut self.chats[index];
            if let Some(Part::Note { text: note, .. }) = chat.parts.get_mut(at) {
                *note = text.into();
                chat.list.remeasure_items(at..at + 1);
            }
            if !waiting {
                chat.status_at = None;
            }
        }
    }

    /// What a `/status` that waits for limits is, for tests: whether the
    /// conversation shown has one.
    pub fn status_waiting(&self) -> bool {
        self.shown().is_some_and(|chat| chat.status_at.is_some())
    }
}
