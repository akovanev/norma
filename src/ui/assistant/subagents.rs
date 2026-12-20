//! "Subagents", a switch beside the effort button, under the message: while
//! it is on, each message to Claude Code is sent with a short request after
//! it to hand the independent parts of the work to subagents, running side
//! by side (`claude_agents::prefer_hint`).
//!
//! It is a request in the message, not a flag, so it takes effect at once
//! with no restart of Claude Code; what is shown and kept as the user's part
//! is only what was typed. Only for Claude Code. Kept with the conversation
//! (`Chat::subagents`); new conversations start with the one chosen last.

use gpui::{ClickEvent, Context, Div, SharedString, Stateful, div, prelude::*, px};

use super::{AssistantPanel, Chat};
use crate::{
    model::{agent::Provider, claude_agents},
    ui::theme::theme,
};

impl AssistantPanel {
    /// Whether the conversation shown has the switch, and if so, whether
    /// it is on.
    pub fn subagents_on(&self) -> Option<bool> {
        let chat = self.shown()?;
        self.has_subagents_switch(chat).then_some(chat.subagents)
    }

    fn has_subagents_switch(&self, chat: &Chat) -> bool {
        chat.provider == Provider::Claude && chat.agent_of.is_none()
    }

    /// Turns the request on or off for the conversation shown, and for
    /// the ones started after it.
    pub fn set_subagents(&mut self, on: bool, cx: &mut Context<Self>) {
        let Some(chat) = self.shown() else {
            return;
        };
        if !self.has_subagents_switch(chat) {
            return;
        }
        self.chosen_subagents = on;
        let index = self.active;
        self.chats[index].subagents = on;
        self.save(index, cx);
        cx.notify();
    }

    /// What is sent for `text` typed in the conversation at `index`: with
    /// the request after it while it is on.
    pub(super) fn sent_text(&self, index: usize, text: String) -> String {
        let chat = &self.chats[index];
        if !chat.subagents || !self.has_subagents_switch(chat) {
            return text;
        }
        let hint = claude_agents::prefer_hint(self.norma_agents_json().is_some());
        claude_agents::with_hint(&text, &hint)
    }

    /// The switch, after the effort button: there for Claude Code only.
    pub(super) fn render_subagents_button(
        &self,
        chat: &Chat,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        if !self.has_subagents_switch(chat) {
            return None;
        }
        let theme = theme();
        let on = chat.subagents;
        let button = div()
            .id("assistant-subagents")
            .h(px(24.))
            .px_2()
            .flex()
            .flex_none()
            .items_center()
            .rounded_md()
            .cursor_pointer()
            .text_size(px(12.))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.set_subagents(!on, cx);
            }))
            .child(SharedString::from("Subagents"));
        Some(if on {
            button.bg(theme.accent).text_color(theme.on_accent)
        } else {
            button
                .text_color(theme.text_muted)
                .hover(|style| style.bg(theme.hover).text_color(theme.text))
        })
    }
}
