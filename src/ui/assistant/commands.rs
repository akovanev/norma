//! The menu of the commands Claude Code takes (`/usage`, `/advisor`, a
//! skill of the user's), over the message while one is typed at its
//! start: the ones what was typed could be, best first. Up and Down
//! choose, Tab puts the one chosen in the message, Enter does too and
//! sends it if it takes nothing more, Escape puts the menu away until the
//! message changes. A command is sent as the message is: Claude Code runs
//! it and answers.
//!
//! The menu is not kept anywhere: whether it is open is read from the
//! message and its caret as it is drawn ([`slash::typed`]), so however the
//! text changed (typing, Paste, Undo, the system's input), it follows.
//! What is kept is which row is chosen and that it was put away.
//!
//! The commands are those Claude Code said: a conversation's own once it
//! was started in the folder (which has the folder's commands), and before
//! that those one started away from any folder says, asked as the menu of
//! models asks its models. Codex runs no command it is sent, so its menu
//! is of Norma's own (`slash::codex`: `/status`, `/mcp`, `/new`), which
//! the panel carries out as they are sent (`local_command`), with no turn
//! and nothing said to Codex. Ollama takes no commands: no menu there.

use std::ops::Range;

use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, ScrollStrategy, SharedString, Window, deferred,
    div, prelude::*, px, uniform_list,
};

use super::{AssistantPanel, Chat, MENU_ROW_HEIGHT, Offers};
use crate::{
    model::{
        agent::{Command, Provider},
        slash,
    },
    ui::theme::theme,
};

/// How many rows of the menu are in view at once; more of them scroll.
pub const COMMAND_ROWS: usize = 8;

/// What a conversation keeps of its menu of commands.
#[derive(Default)]
pub(super) struct Suggesting {
    /// The row chosen, for the name `for_typed`; the first for any other.
    chosen: usize,
    for_typed: String,
    /// The message as it was when the menu was put away: it stays away
    /// while the message is so.
    dismissed: Option<String>,
}

/// What the menu shows.
pub(super) enum Suggestions {
    /// That the commands are still being asked for, or why they can't be.
    Note(SharedString),
    /// The commands what was typed could be, best first, the one chosen,
    /// and where the slash and the name are in the message.
    Found {
        found: Vec<Command>,
        chosen: usize,
        at: Range<usize>,
    },
}

impl AssistantPanel {
    /// What the menu of commands shows over the message of `chat`, if it
    /// is open.
    pub(super) fn suggestions(&self, chat: &Chat) -> Option<Suggestions> {
        if !matches!(chat.provider, Provider::Claude | Provider::Codex) {
            return None;
        }
        let message = &chat.message;
        if !message.selection().is_empty() || chat.composing.is_some() {
            return None;
        }
        let (typed, at) = slash::typed(message.text(), message.head())?;
        if chat.suggesting.dismissed.as_deref() == Some(message.text()) {
            return None;
        }
        // Codex's are Norma's own, known without asking.
        let codex;
        let commands = match (&self.commands, chat.provider) {
            (_, Provider::Codex) => {
                codex = slash::codex();
                &codex
            }
            (Offers::Known(commands), _) => commands,
            (Offers::Unknown | Offers::Asking, _) => {
                return Some(Suggestions::Note("Asking Claude Code…".into()));
            }
            (Offers::Failed(why), _) => return Some(Suggestions::Note(why.clone().into())),
        };
        let found: Vec<Command> = slash::matching(commands, typed)
            .into_iter()
            .cloned()
            .collect();
        if found.is_empty() {
            return None;
        }
        let chosen = if chat.suggesting.for_typed == typed {
            chat.suggesting.chosen.min(found.len() - 1)
        } else {
            0
        };
        Some(Suggestions::Found { found, chosen, at })
    }

    /// Whether the menu of commands shows commands, which the keys then
    /// move through.
    pub(super) fn suggests(&self) -> bool {
        self.shown()
            .is_some_and(|chat| matches!(self.suggestions(chat), Some(Suggestions::Found { .. })))
    }

    /// The rows of the menu of commands, top to bottom, as `/name`, with
    /// the one chosen; or what it says instead of commands. `None` while
    /// it is closed. For tests.
    pub fn command_rows(&self) -> Option<(Vec<String>, Option<usize>)> {
        match self.suggestions(self.shown()?)? {
            Suggestions::Note(note) => Some((vec![note.to_string()], None)),
            Suggestions::Found { found, chosen, .. } => Some((
                found
                    .iter()
                    .map(|command| format!("/{}", command.name))
                    .collect(),
                Some(chosen),
            )),
        }
    }

    /// As the panel is drawn: forgets that the menu was put away once the
    /// message is no longer what it was then, and asks Claude Code what
    /// commands it takes if one is being typed to it and that was never
    /// asked.
    pub(super) fn refresh_commands(&mut self, cx: &mut Context<Self>) {
        if let Some(chat) = self.shown_mut()
            && chat
                .suggesting
                .dismissed
                .as_deref()
                .is_some_and(|dismissed| dismissed != chat.message.text())
        {
            chat.suggesting.dismissed = None;
        }
        // The row chosen is in view whenever the menu opens or what is
        // typed changes; not at every frame, or the wheel could not
        // scroll it.
        let shown = self.shown().and_then(|chat| match self.suggestions(chat)? {
            Suggestions::Found { chosen, at, .. } => Some((
                chat.id,
                chat.message.text()[at.start + 1..at.end].to_string(),
                chosen,
            )),
            Suggestions::Note(_) => None,
        });
        let seen = shown.as_ref().map(|(id, typed, _)| (*id, typed.clone()));
        if seen != self.command_seen {
            if let Some((_, _, chosen)) = shown {
                self.command_scroll
                    .scroll_to_item(chosen, ScrollStrategy::Nearest);
            }
            self.command_seen = seen;
        }
        if self.commands != Offers::Unknown {
            return;
        }
        let typing = self.shown().is_some_and(|chat| {
            chat.provider == Provider::Claude
                && slash::typed(chat.message.text(), chat.message.head()).is_some()
        });
        if typing {
            self.ask_claude(cx);
        }
    }

    /// Chooses the row `by` rows down (up, if less than nothing), round
    /// from one end to the other.
    pub(super) fn move_suggestion(&mut self, by: isize, cx: &mut Context<Self>) {
        let Some(chat) = self.shown() else {
            return;
        };
        let Some(Suggestions::Found { found, chosen, at }) = self.suggestions(chat) else {
            return;
        };
        let count = found.len() as isize;
        let chosen = (chosen as isize + by).rem_euclid(count) as usize;
        let typed = chat.message.text()[at.start + 1..at.end].to_string();
        let index = self.active;
        let suggesting = &mut self.chats[index].suggesting;
        suggesting.chosen = chosen;
        suggesting.for_typed = typed;
        self.command_scroll
            .scroll_to_item(chosen, ScrollStrategy::Nearest);
        cx.notify();
    }

    /// Puts the command at `row` of the menu (the one chosen, without)
    /// in the message, and sends it if `send` and it takes nothing more
    /// or was typed in full.
    pub(super) fn accept_suggestion(
        &mut self,
        row: Option<usize>,
        send: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(chat) = self.shown() else {
            return;
        };
        let Some(Suggestions::Found { found, chosen, at }) = self.suggestions(chat) else {
            return;
        };
        let Some(command) = found.get(row.unwrap_or(chosen)) else {
            return;
        };
        // One named in full is sent as it is, whatever it may take: what
        // it takes is typed after a space, where the menu is gone.
        let named = slash::names(command, &chat.message.text()[at.start + 1..at.end]);
        let takes_more = !command.hint.is_empty() && !named;
        let (text, caret) = slash::complete(chat.message.text(), at.clone(), command);
        self.edit(cx, |message| {
            // Through `replace`, so that Undo takes it back.
            let all = 0..message.text().len();
            message.replace(all, &text);
            message.move_to(caret.min(text.len()), false);
        });
        window.focus(&self.focus, cx);
        if send && !takes_more {
            self.send(cx);
        }
    }

    /// Puts the menu of commands away until the message changes.
    pub(super) fn close_suggestions(&mut self, cx: &mut Context<Self>) {
        if let Some(chat) = self.shown_mut() {
            chat.suggesting.dismissed = Some(chat.message.text().to_string());
            cx.notify();
        }
    }

    /// The menu of commands, over the message of `chat`, if it is open:
    /// as wide as the box of the message, its bottom on the box's top.
    pub(super) fn render_commands(
        &self,
        chat: &Chat,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let theme = theme();
        let suggestions = self.suggestions(chat)?;
        let body = match suggestions {
            Suggestions::Note(note) => div()
                .px_3()
                .py_1()
                .text_size(px(12.))
                .text_color(theme.text_muted)
                .child(note)
                .into_any_element(),
            Suggestions::Found { found, .. } => {
                let count = found.len();
                uniform_list(
                    "command-rows",
                    count,
                    cx.processor(|this, range: Range<usize>, _window, cx| {
                        this.render_command_rows(range, cx)
                    }),
                )
                .track_scroll(&self.command_scroll)
                .w_full()
                .h(px(MENU_ROW_HEIGHT * count.min(COMMAND_ROWS) as f32))
                .into_any_element()
            }
        };
        let menu = div()
            .id("command-menu")
            .absolute()
            .left(px(-1.))
            .right(px(-1.))
            .bottom_full()
            .mb_1()
            .py_1()
            .bg(theme.sidebar)
            .text_color(theme.text)
            .text_size(px(13.))
            .border_1()
            .border_color(theme.border)
            .rounded_md()
            .shadow_md()
            .occlude()
            .child(body);
        // Over the conversation above the message, which is drawn first.
        Some(deferred(menu).with_priority(1).into_any_element())
    }

    /// The rows of the menu of commands in `range`, read from the panel
    /// as they are drawn.
    fn render_command_rows(
        &mut self,
        range: Range<usize>,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let theme = theme();
        let Some(Suggestions::Found { found, chosen, .. }) =
            self.shown().and_then(|chat| self.suggestions(chat))
        else {
            return Vec::new();
        };
        range
            .filter_map(|index| {
                let command = found.get(index)?;
                let is_chosen = index == chosen;
                let (text, muted) = if is_chosen {
                    (theme.on_accent, theme.on_accent)
                } else {
                    (theme.text, theme.text_muted)
                };
                let name = SharedString::from(format!("/{}", command.name));
                let hint = SharedString::from(command.hint.clone());
                let note = SharedString::from(command.note.clone());
                Some(
                    div()
                        .id(("command-row", index))
                        .w_full()
                        .h(px(MENU_ROW_HEIGHT))
                        .px_3()
                        .flex()
                        .items_center()
                        .gap_2()
                        .cursor_pointer()
                        .text_color(text)
                        .map(|row| {
                            if is_chosen {
                                row.bg(theme.accent)
                            } else {
                                row.hover(|style| style.bg(theme.hover))
                            }
                        })
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.accept_suggestion(Some(index), false, window, cx);
                        }))
                        .child(
                            div()
                                .flex_none()
                                .font_weight(FontWeight::MEDIUM)
                                .child(name),
                        )
                        .when(!hint.is_empty(), |row| {
                            row.child(
                                div()
                                    .flex_none()
                                    .max_w(px(160.))
                                    .truncate()
                                    .text_size(px(11.))
                                    .text_color(muted)
                                    .child(hint),
                            )
                        })
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(11.))
                                .text_color(muted)
                                .child(note),
                        )
                        .into_any_element(),
                )
            })
            .collect()
    }
}
