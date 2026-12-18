//! The conversations kept for what is open: saved as they go, listed in
//! a tab of their own (never more than one), opened again in a tab each,
//! and forgotten.
//!
//! How they are kept is in the model (`model::chats`). Reading and
//! writing are done on background threads; what is written last wins
//! (`saving_turn`). Only `main.rs` says where they are kept, so the UI
//! test never reads or writes the conversations of whoever runs it.

use std::{path::PathBuf, sync::Arc};

use gpui::{
    ClickEvent, Context, Div, FontWeight, PromptLevel, SharedString, Window, div, prelude::*, px,
};

use super::{
    AssistantPanel, Chat, Part, ToolCard, ToolState, clipped, markdown, pictures::Picture,
    summary_of,
};
use crate::{
    model::{
        chats::{self, Summary},
        session::Key,
    },
    ui::theme::theme,
};

/// What is known of the conversations kept for what is open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Listing {
    /// Nothing: they were never asked for.
    Unknown,
    /// They are being read.
    Reading,
    Known(Vec<Summary>),
}

impl ToolState {
    /// How the state is kept.
    fn kept(&self) -> &'static str {
        match self {
            ToolState::Running => "running",
            ToolState::Asking(_) | ToolState::Unanswered => "unanswered",
            ToolState::Allowed => "allowed",
            ToolState::Denied => "denied",
            ToolState::Done => "done",
            ToolState::Failed => "failed",
            ToolState::Stopped => "stopped",
        }
    }

    /// The state a tool was kept in, now that nothing of it is running.
    fn from_kept(kept: &str) -> Self {
        match kept {
            "done" => ToolState::Done,
            "failed" => ToolState::Failed,
            "denied" => ToolState::Denied,
            "unanswered" => ToolState::Unanswered,
            _ => ToolState::Stopped,
        }
    }
}

impl AssistantPanel {
    /// Keeps the conversations in `folder` from now on, one folder of
    /// them for each workspace. Only `main.rs` calls this with the app's
    /// own folder; without it nothing is kept.
    pub fn use_history(&mut self, folder: Option<PathBuf>) {
        self.store = folder.map(|folder| Arc::new(chats::Store::new(folder)));
        self.listed = Listing::Unknown;
    }

    /// The providers work in `folder` from now on, and what is said is
    /// kept for `key`. The conversations that are open go on, kept for
    /// what is open now (a folder was added, the workspace was saved).
    pub fn set_place(&mut self, folder: Option<PathBuf>, key: Option<Key>, cx: &mut Context<Self>) {
        if self.folder != folder {
            let now = cx.background_executor().now();
            // A provider that works in a folder works in the one it was
            // started in: it is ended, and the next message starts it in
            // this one.
            for chat in &mut self.chats {
                if chat.provider.needs_folder() && chat.session.is_some() {
                    chat.session = None;
                    chat._woken = None;
                    chat.resuming = false;
                    chat.settle(None);
                    chat.finish_tools();
                    if chat.busy {
                        chat.end(now);
                        chat.stopping = false;
                        chat.note("Stopped: the folder it worked in is no longer open.", true);
                        chat.turn_changed();
                    }
                } else if let Some(session) = &chat.session {
                    // One that does not is only told where the user is.
                    session.set_folder(folder.as_deref());
                }
            }
            self.keep_ticking(cx);
        }
        self.folder = folder;
        if self.key != key {
            self.key = key;
            self.listed = Listing::Unknown;
            for index in 0..self.chats.len() {
                self.save(index, cx);
            }
            if self.history_open {
                self.read_history(cx);
            }
        }
        cx.notify();
    }

    /// What is open is about to be left for something else: its
    /// conversations are kept, and end. What is being typed stays, in a
    /// conversation of its own.
    pub fn leave(&mut self, cx: &mut Context<Self>) {
        for index in 0..self.chats.len() {
            self.save(index, cx);
        }
        self.listed = Listing::Unknown;
        self.history_error = None;
        // What was allowed was allowed while this was open, and the
        // commands said were this folder's.
        self.leave.forget();
        if self.commands != super::Offers::Asking {
            self.commands = super::Offers::Unknown;
        }
        if !self.chats.iter().any(Chat::is_begun) {
            return;
        }
        self.menu = None;
        self.selecting = false;
        let typed = self.shown().map(|chat| chat.message.text().to_string());
        let mut fresh = self.new_conversation();
        if let Some(typed) = typed.filter(|typed| !typed.is_empty()) {
            fresh.message.set_text(&typed);
        }
        self.chats = vec![fresh];
        self.active = 0;
        self.keep_ticking(cx);
        cx.notify();
    }

    /// The conversation at `index` as it is kept, if anything was said in
    /// it.
    fn kept_form(&self, index: usize) -> Option<chats::Chat> {
        let chat = self.chats.get(index)?;
        if chat.parts.is_empty() {
            return None;
        }
        let parts = chat
            .parts
            .iter()
            .map(|part| match part {
                Part::Mine { text, pictures } => chats::Part::Mine {
                    text: text.to_string(),
                    images: pictures
                        .iter()
                        .map(|picture| picture.note.clone())
                        .collect(),
                },
                Part::Answer { text, .. } => chats::Part::Answer { text: text.clone() },
                Part::Tool(card) => chats::Part::Tool {
                    // As far as it is shown once it has run: what a tool
                    // writes may be long.
                    tool: agent_tool(card),
                    answer: card.answer.as_ref().map(ToString::to_string),
                    state: card.state.kept().to_string(),
                },
                Part::Note { text, error } => chats::Part::Note {
                    text: text.to_string(),
                    error: *error,
                },
            })
            .collect();
        Some(chats::Chat {
            id: chat.saved_id.clone(),
            title: chat.name().to_string(),
            provider: chat.provider,
            model: chat.model.clone(),
            resume: chat.resume.clone(),
            created: chat.created,
            updated: chat.updated,
            parts,
        })
    }

    /// Keeps the conversation at `index` as it is now, on a background
    /// thread. Nothing is kept of one in which nothing was said.
    pub(super) fn save(&mut self, index: usize, cx: &mut Context<Self>) {
        let (Some(store), Some(key)) = (self.store.clone(), self.key.clone()) else {
            return;
        };
        let Some(kept) = self.kept_form(index) else {
            return;
        };
        self.saving_turn += 1;
        let turn = self.saving_turn;
        // The list shows it as it is now, first.
        if let Listing::Known(listed) = &mut self.listed {
            listed.retain(|summary| summary.id != kept.id);
            listed.insert(0, kept.summary());
        }
        // Not being able to keep it is no reason to bother the user.
        cx.background_spawn(async move {
            store.save(turn, &key, &kept).ok();
        })
        .detach();
    }

    /// The same for every conversation, written before this returns. For
    /// when the app is about to quit and nothing started now would be
    /// waited for.
    pub fn save_all_now(&mut self) {
        let (Some(store), Some(key)) = (self.store.clone(), self.key.clone()) else {
            return;
        };
        for index in 0..self.chats.len() {
            if let Some(kept) = self.kept_form(index) {
                self.saving_turn += 1;
                store.save(self.saving_turn, &key, &kept).ok();
            }
        }
    }

    // ---- The list ----

    /// Whether the list of kept conversations is shown.
    pub fn history_is_open(&self) -> bool {
        self.history_open
    }

    /// The titles of the conversations kept for what is open, the newest
    /// first, once they have been read. For tests.
    pub fn history(&self) -> Option<Vec<String>> {
        match &self.listed {
            Listing::Known(listed) => Some(listed.iter().map(|chat| chat.title.clone()).collect()),
            _ => None,
        }
    }

    /// The names of those conversations, in the same order. For tests.
    pub fn history_ids(&self) -> Option<Vec<String>> {
        match &self.listed {
            Listing::Known(listed) => Some(listed.iter().map(|chat| chat.id.clone()).collect()),
            _ => None,
        }
    }

    /// Whether the list of kept conversations has a tab, shown or not.
    pub fn has_history_tab(&self) -> bool {
        self.history_tab
    }

    /// Shows the tab of the list of kept conversations, or closes it if
    /// it is the one shown.
    pub fn toggle_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.history_open {
            self.close_history(window, cx);
        } else {
            self.show_history(window, cx);
        }
    }

    /// Shows the panel with the list of kept conversations, in its tab:
    /// the one it has, or a new one after the others. The keyboard comes
    /// to the panel, away from the file beside it.
    pub fn show_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open = true;
        self.history_tab = true;
        self.history_open = true;
        self.history_error = None;
        self.menu = None;
        self.selecting = false;
        window.focus(&self.focus, cx);
        self.read_history(cx);
        cx.notify();
    }

    /// Closes the tab of the list of kept conversations. The conversation
    /// that was shown before it is shown again.
    pub fn close_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.history_tab {
            return;
        }
        let shown = std::mem::take(&mut self.history_open);
        self.history_tab = false;
        self.history_error = None;
        if shown {
            window.focus(&self.focus, cx);
        }
        cx.notify();
    }

    /// Reads the list again, on a background thread.
    fn read_history(&mut self, cx: &mut Context<Self>) {
        let (Some(store), Some(key)) = (self.store.clone(), self.key.clone()) else {
            return;
        };
        if !matches!(self.listed, Listing::Known(_)) {
            self.listed = Listing::Reading;
        }
        let asked = key.clone();
        cx.spawn(async move |this, cx| {
            let listed = cx.background_spawn(async move { store.list(&key) }).await;
            this.update(cx, |this, cx| {
                // Unless something else was opened meanwhile.
                if this.key.as_ref() == Some(&asked) {
                    this.listed = Listing::Known(this.with_open(listed));
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// `listed` as read from disk, with the conversations that are open as
    /// they are now: what was written of them may not have reached the
    /// disk when it was read. Without those forgotten meanwhile.
    fn with_open(&self, mut listed: Vec<Summary>) -> Vec<Summary> {
        listed.retain(|summary| !self.forgotten.contains(&summary.id));
        for index in 0..self.chats.len() {
            if let Some(kept) = self.kept_form(index) {
                listed.retain(|summary| summary.id != kept.id);
                listed.push(kept.summary());
            }
        }
        listed.sort_by(|a, b| b.updated.cmp(&a.updated).then_with(|| b.id.cmp(&a.id)));
        listed
    }

    /// Whether the list has been read, or there is nothing to read. For
    /// tests, which wait for it.
    pub fn history_is_settled(&self) -> bool {
        self.store.is_none() || self.key.is_none() || matches!(self.listed, Listing::Known(_))
    }

    /// Shows the kept conversation `id` in a tab: the one it is open in,
    /// or a new one, which the next message goes on with.
    pub fn open_saved(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(index) = self.chats.iter().position(|chat| chat.saved_id == id) {
            self.history_open = false;
            self.show(index, window, cx);
            return;
        }
        let (Some(store), Some(key)) = (self.store.clone(), self.key.clone()) else {
            return;
        };
        let id = id.to_string();
        let asked = key.clone();
        cx.spawn_in(window, async move |this, cx| {
            let kept = cx
                .background_spawn(async move { store.load(&key, &id) })
                .await;
            this.update_in(cx, |this, window, cx| {
                if this.key.as_ref() != Some(&asked) {
                    return;
                }
                match kept {
                    Ok(kept) => this.restore(kept, window, cx),
                    Err(error) => {
                        this.history_error =
                            Some(format!("The chat could not be opened: {error}").into());
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// Shows `kept` in a tab: the one being shown, if nothing was said in
    /// it, or a new one.
    fn restore(&mut self, kept: chats::Chat, window: &mut Window, cx: &mut Context<Self>) {
        // It may have been opened by another click meanwhile.
        if let Some(index) = self.chats.iter().position(|chat| chat.saved_id == kept.id) {
            self.history_open = false;
            self.show(index, window, cx);
            return;
        }
        let mut chat = self.new_conversation();
        chat.saved_id = kept.id;
        chat.title = Some(kept.title.into());
        chat.provider = kept.provider;
        chat.model = kept.model;
        chat.resume = kept.resume;
        chat.created = kept.created;
        chat.updated = kept.updated;
        for part in kept.parts {
            let part = match part {
                chats::Part::Mine { text, images } => Part::Mine {
                    text: text.into(),
                    // What they were: the pictures themselves are not kept.
                    pictures: images.into_iter().map(Picture::kept).collect(),
                },
                chats::Part::Answer { text } => Part::Answer {
                    prepared: markdown::prepare(&text),
                    // Never the key of a block that is still coming.
                    block: String::new(),
                    text,
                },
                chats::Part::Tool {
                    tool,
                    answer,
                    state,
                } => Part::Tool(ToolCard {
                    summary: summary_of(&tool, self.folder.as_deref()).into(),
                    detail: clipped(&tool.detail).into(),
                    asked: None,
                    asks: crate::model::agent::Asks::Once,
                    answer: answer.map(Into::into),
                    state: ToolState::from_kept(&state),
                    open: false,
                    tool,
                }),
                chats::Part::Note { text, error } => Part::Note {
                    text: text.into(),
                    error,
                },
            };
            chat.push(part);
        }
        let untouched = self.shown().is_some_and(|shown| {
            !shown.is_begun() && shown.message.is_empty() && shown.attached.is_empty()
        });
        if untouched {
            self.chats[self.active] = chat;
        } else {
            self.chats.push(chat);
            self.active = self.chats.len() - 1;
        }
        self.history_open = false;
        self.selecting = false;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Asks whether to forget the kept conversation `id`, and forgets it
    /// if so. The question is the system's, so a test calls
    /// [`Self::delete_saved`] instead.
    pub fn confirm_delete(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let title = match &self.listed {
            Listing::Known(listed) => listed
                .iter()
                .find(|chat| chat.id == id)
                .map(|chat| chat.title.clone()),
            _ => None,
        };
        let answer = window.prompt(
            PromptLevel::Warning,
            &format!(
                "Delete “{}”?",
                title.unwrap_or_else(|| "this chat".to_string())
            ),
            Some("The chat is removed from the history of this workspace. This can't be undone."),
            &["Delete", "Cancel"],
            cx,
        );
        let id = id.to_string();
        cx.spawn(async move |this, cx| {
            if answer.await == Ok(0) {
                this.update(cx, |this, cx| this.delete_saved(&id, cx)).ok();
            }
        })
        .detach();
    }

    /// Forgets the kept conversation `id`. If it is open, its tab closes,
    /// which ends its provider.
    pub fn delete_saved(&mut self, id: &str, cx: &mut Context<Self>) {
        self.forgotten.insert(id.to_string());
        if let Listing::Known(listed) = &mut self.listed {
            listed.retain(|chat| chat.id != id);
        }
        if let Some(index) = self.chats.iter().position(|chat| chat.saved_id == id) {
            // Closed without being kept again.
            self.chats.remove(index);
            if self.chats.is_empty() {
                let chat = self.new_conversation();
                self.chats.push(chat);
            }
            if index < self.active || self.active == self.chats.len() {
                self.active = self.active.saturating_sub(1);
            }
        }
        if let (Some(store), Some(key)) = (self.store.clone(), self.key.clone()) {
            let id = id.to_string();
            cx.spawn(async move |this, cx| {
                let deleted = cx
                    .background_spawn(async move { store.delete(&key, &id) })
                    .await;
                if let Err(error) = deleted {
                    this.update(cx, |this, cx| {
                        this.history_error =
                            Some(format!("The chat could not be deleted: {error}").into());
                        cx.notify();
                    })
                    .ok();
                }
            })
            .detach();
        }
        cx.notify();
    }

    // ---- Drawing ----

    /// The list of kept conversations, the newest first.
    pub(super) fn render_history(&self, cx: &mut Context<Self>) -> Div {
        let theme = theme();
        let note = |text: &'static str| {
            div()
                .px_4()
                .py_3()
                .text_size(px(12.))
                .text_color(theme.text_muted)
                .child(text)
        };
        let heading = div()
            .h(px(32.))
            .px_4()
            .flex()
            .items_center()
            .justify_between()
            .text_size(px(11.))
            .font_weight(FontWeight::BOLD)
            .text_color(theme.text_muted)
            .child("CHATS IN THIS WORKSPACE")
            .children(match &self.listed {
                Listing::Known(listed) if !listed.is_empty() => Some(listed.len().to_string()),
                _ => None,
            });
        let list = div().size_full().flex().flex_col().child(heading);
        let list = list.children(self.history_error.as_ref().map(|error| {
            div()
                .px_4()
                .pb_2()
                .text_size(px(12.))
                .text_color(theme.error)
                .child(error.clone())
        }));
        if self.store.is_none() {
            return list.child(note("Chats are not kept here."));
        }
        if self.key.is_none() {
            return list.child(note("Open a folder: its chats are kept with it."));
        }
        let listed = match &self.listed {
            Listing::Known(listed) => listed,
            Listing::Unknown | Listing::Reading => return list.child(note("Reading…")),
        };
        if listed.is_empty() {
            return list.child(note(
                "No chats yet. What you say here is kept with the workspace.",
            ));
        }
        let now = chats::now();
        let rows = listed.iter().enumerate().map(|(index, chat)| {
            let open = self.chats.iter().any(|open| open.saved_id == chat.id);
            let who = chat
                .model
                .clone()
                .unwrap_or_else(|| chat.provider.name().to_string());
            let (opened, deleted) = (chat.id.clone(), chat.id.clone());
            let group = SharedString::from(format!("history-row-{index}"));
            let delete = div()
                .id(("delete-chat", index))
                .w(px(20.))
                .h(px(20.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded_sm()
                .text_color(theme.text_muted)
                .invisible()
                .group_hover(group.clone(), |style| style.visible())
                .hover(|style| style.bg(theme.selected).text_color(theme.text))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.confirm_delete(&deleted, window, cx);
                }))
                .child("×");
            div()
                .id(("history-row", index))
                .group(group)
                .mx_2()
                .px_2()
                .py_1p5()
                .flex()
                .items_center()
                .gap_2()
                .rounded_md()
                .cursor_pointer()
                .hover(|style| style.bg(theme.hover))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.open_saved(&opened, window, cx);
                }))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .truncate()
                                .text_color(theme.text)
                                .child(SharedString::from(chat.title.clone())),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_size(px(11.))
                                .text_color(theme.text_muted)
                                .child(SharedString::from(format!(
                                    "{who} · {}{}",
                                    chats::ago(chat.updated, now),
                                    if open { " · open" } else { "" }
                                ))),
                        ),
                )
                .child(delete)
        });
        list.child(
            div()
                .id("chat-history-list")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .pb_2()
                .children(rows),
        )
    }
}

/// The tool of a card as it is kept: what it was given, as far as it is
/// shown once it has run.
fn agent_tool(card: &ToolCard) -> crate::model::agent::Tool {
    crate::model::agent::Tool {
        detail: card.detail.to_string(),
        summary: card.tool.summary.clone(),
        ..card.tool.clone()
    }
}
