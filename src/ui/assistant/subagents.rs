//! Composer switches for delegation and independent review.

use gpui::{ClickEvent, Context, Div, SharedString, Stateful, div, prelude::*, px};

use super::{AssistantPanel, Chat, Hint};
use crate::{
    model::{
        agent::Provider,
        claude_agents,
        orchestration::{CodexRole, Work},
        review,
    },
    ui::theme::theme,
};

/// What the mouse resting on the switch is told.
const HINT_ON: &str = "Prefer subagents: on. Each message asks the assistant to hand \
                       independent parts of the work to subagents in parallel. Click to turn off.";
const HINT_OFF: &str = "Prefer subagents: off. The assistant decides by itself whether \
                        to use them. Click to ask it to prefer them.";

pub(super) fn codex_hint(roles: &[CodexRole]) -> String {
    let mut hint = String::from(
        "(For tasks with independent parts, spawn subagents to work on those parts in parallel. \
         Handle small tasks yourself.",
    );
    let names = roles
        .iter()
        .filter(|role| role.work != Work::Review)
        .map(|role| claude_agents::name_of(role.work))
        .collect::<Vec<_>>();
    if !names.is_empty() {
        hint.push_str(" Prefer these roles when applicable: ");
        hint.push_str(&names.join(", "));
        hint.push('.');
    }
    hint.push(')');
    hint
}

impl AssistantPanel {
    /// Whether the conversation shown has the switch, and if so, whether
    /// it is on.
    pub fn subagents_on(&self) -> Option<bool> {
        let chat = self.shown()?;
        self.has_subagents_switch(chat).then_some(chat.subagents)
    }

    fn has_subagents_switch(&self, chat: &Chat) -> bool {
        matches!(chat.provider, Provider::Claude | Provider::Codex) && chat.agent_of.is_none()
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
        let text = if chat.subagents && self.has_subagents_switch(chat) {
            if chat.provider == Provider::Claude {
                let hint = claude_agents::prefer_hint(self.norma_agents_json().is_some());
                claude_agents::with_hint(&text, &hint)
            } else if chat.session.is_some() {
                claude_agents::with_hint(&text, &chat.codex_hint)
            } else {
                claude_agents::with_hint(
                    &text,
                    &codex_hint(&self.orchestration_setup().codex_roles()),
                )
            }
        } else {
            text
        };
        if chat.review && self.has_subagents_switch(chat) {
            claude_agents::with_hint(&text, review::CHAT_HINT)
        } else {
            text
        }
    }

    pub(super) fn render_review_button(
        &self,
        chat: &Chat,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let orchestration = chat.provider == Provider::Orchestrator && chat.agent_of.is_none();
        if !orchestration && !self.has_subagents_switch(chat) {
            return None;
        }
        let on = chat.review;
        let hint = match (orchestration, on) {
            (true, true) => {
                "Review is on. Review the combined changes before Apply. Click to turn off."
            }
            (true, false) => {
                "Review is off. Click to review the next run’s combined changes before Apply."
            }
            (false, true) => {
                "Review is on. Ask norma-review to inspect code changes and append its findings. Click to turn off."
            }
            (false, false) => {
                "Review is off. Click to ask norma-review for an independent review after code changes."
            }
        };
        Some(composer_toggle(
            "assistant-review",
            "Review",
            hint,
            on,
            cx.listener(move |this, _: &ClickEvent, _, cx| {
                let index = this.active;
                this.chats[index].review = !on;
                this.save(index, cx);
                cx.notify();
            }),
        ))
    }

    pub(super) fn render_subagents_button(
        &self,
        chat: &Chat,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let on = self.has_subagents_switch(chat).then_some(chat.subagents)?;
        Some(composer_toggle(
            "assistant-subagents",
            "Subagents",
            if on { HINT_ON } else { HINT_OFF },
            on,
            cx.listener(move |this, _: &ClickEvent, _, cx| this.set_subagents(!on, cx)),
        ))
    }
}

fn composer_toggle(
    id: &'static str,
    label: &'static str,
    hint: &'static str,
    on: bool,
    click: impl Fn(&ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> Stateful<Div> {
    let theme = theme();
    let button = div()
        .id(id)
        .h(px(24.))
        .px_2()
        .flex()
        .flex_none()
        .items_center()
        .rounded_md()
        .border_1()
        .cursor_pointer()
        .text_size(px(12.))
        .on_click(click)
        // What it is now and what a click does, so a click is never
        // a guess.
        .tooltip(move |_, cx| cx.new(|_| Hint(hint)).into())
        .child(SharedString::from(label));
    if on {
        button
            .border_color(theme.accent.opacity(0.6))
            .text_color(theme.accent)
            .hover(|style| style.bg(theme.hover))
    } else {
        button
            .border_color(theme.border)
            .text_color(theme.text_muted)
            .hover(|style| style.bg(theme.hover).text_color(theme.text))
    }
}
