//! The conversations kept for what is open: saved as they go, listed
//! as the sessions at the left of the window (the workspace draws the
//! list there, `render_sessions`), opened again in a tab each, and
//! forgotten.
//!
//! How they are kept is in the model (`model::chats`). Reading and
//! writing are done on background threads; what is written last wins
//! (`saving_turn`). Only `main.rs` says where they are kept, so the UI
//! test never reads or writes the conversations of whoever runs it.

use std::{path::PathBuf, sync::Arc};

use gpui::{
    AnyElement, ClickEvent, Context, Div, FontWeight, PromptLevel, SharedString, Window, div,
    prelude::*, px, relative,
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
    ui::{
        icons::{self, icon},
        settings::{sessions_height, sessions_text},
        theme::theme,
    },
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

    /// Where the conversations are kept, if anywhere: for a project that
    /// takes over what was kept before there were projects.
    pub(crate) fn chats_store(&self) -> Option<Arc<chats::Store>> {
        self.store.clone()
    }

    /// What is open now: `folder` is the project's own (its first by
    /// name, or No project's scratch folder), `folders` all of the
    /// project's (none in No project), and what is said is kept for
    /// `key`. The conversations that are open go on, kept for what is
    /// open now (a folder was added or removed, the workspace was saved),
    /// each in its own folder while that is still the project's.
    pub fn set_place(
        &mut self,
        folder: Option<PathBuf>,
        folders: Vec<PathBuf>,
        key: Option<Key>,
        cx: &mut Context<Self>,
    ) {
        if self.folder != folder || self.folders != folders {
            if self.folder != folder {
                // The sheet of MCP servers asks a Claude Code in the
                // folder that was open.
                self.servers = None;
            }
            // Allow all is for the project's folders as they are: those
            // taken out no longer, those added too.
            let allowing = self.allows_all();
            for old in self.project_folders() {
                self.leave.stop_allowing_all(&old);
            }
            self.folder = folder;
            self.folders = folders;
            if allowing {
                for new in self.project_folders() {
                    self.leave.allow_all(&new);
                }
            }
            self.follow_folders(cx);
        }
        if self.key != key {
            self.key = key;
            self.listed = Listing::Unknown;
            for index in 0..self.chats.len() {
                self.save(index, cx);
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
        // The sheet of MCP servers asks a Claude Code in this folder.
        self.servers = None;
        self.orchestration = None;
        self.profile = None;
        self.search = None;
        self.pending_reveal = None;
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
    /// it: by the user, so one holding only notes of the panel's (Codex's
    /// `/status`) is not kept. Nothing of the tab of an agent, which is
    /// not kept or listed.
    fn kept_form(&self, index: usize) -> Option<chats::Chat> {
        let chat = self.chats.get(index)?;
        let said = chat
            .parts
            .iter()
            .any(|part| matches!(part, Part::Mine { .. }));
        if !said || chat.agent_of.is_some() {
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
            effort: chat.effort.clone(),
            subagents: chat.subagents,
            review: chat.review,
            resume: chat.resume.clone(),
            folder: chat.folder.clone(),
            task: chat.task.as_ref().map(|link| link.id.clone()),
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
        // The list shows it as it is now, where its time puts it: the
        // list is always in view, and is not read again for this.
        if let Listing::Known(listed) = &mut self.listed {
            listed.retain(|summary| summary.id != kept.id);
            listed.push(kept.summary());
            sort_newest_first(listed);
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
        sort_newest_first(&mut listed);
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
            self.show(index, window, cx);
            return;
        }
        let mut chat = self.new_conversation();
        chat.saved_id = kept.id;
        chat.title = Some(kept.title.into());
        chat.provider = kept.provider;
        chat.model = kept.model;
        chat.effort = kept.effort;
        chat.subagents = kept.subagents;
        chat.review = kept.review;
        chat.resume = kept.resume;
        chat.created = kept.created;
        // Where it worked: a conversation kept before it was said began
        // in the project's first folder, where its provider keeps it.
        let moved = self.kept_folder(&mut chat, kept.folder);
        let folder = self.folder_of(&chat);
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
                    summary: summary_of(&tool, folder.as_deref()).into(),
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
        if let Some(moved) = moved {
            chat.note(&moved, false);
        }
        // Still linked to the task it was started from; told it already
        // if a message carried its block.
        let told = chat.told_a_task();
        chat.task = kept.task.map(|id| super::task_link::TaskLink {
            id,
            brief: None,
            told,
        });
        let untouched = self.shown().is_some_and(|shown| {
            !shown.is_begun()
                && shown.message.is_empty()
                && shown.attached.is_empty()
                && shown.agent_of.is_none()
        });
        if untouched {
            self.chats[self.active] = chat;
        } else {
            self.chats.push(chat);
            self.active = self.chats.len() - 1;
        }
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
            // Closed without being kept again, with the tabs of its agents.
            self.remove_chat(index);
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

    /// The kept conversations that are not open in a tab, the newest
    /// first: what History lists.
    fn closed(&self) -> Vec<&Summary> {
        match &self.listed {
            Listing::Known(listed) => listed
                .iter()
                .filter(|kept| !self.chats.iter().any(|open| open.saved_id == kept.id))
                .collect(),
            _ => Vec::new(),
        }
    }

    /// The titles History lists, the newest first. For tests.
    pub fn closed_history(&self) -> Vec<String> {
        self.closed()
            .iter()
            .map(|chat| chat.title.clone())
            .collect()
    }

    /// The names of the sessions as they are listed: those open in a
    /// tab, then those History lists. For tests, which click their rows.
    pub fn session_rows(&self) -> (Vec<String>, Vec<String>) {
        let Listing::Known(listed) = &self.listed else {
            return Default::default();
        };
        let is_open = |id: &str| self.chats.iter().any(|open| open.saved_id == id);
        let (open, closed): (Vec<_>, Vec<_>) = listed.iter().partition(|chat| is_open(&chat.id));
        let ids = |chats: Vec<&Summary>| chats.iter().map(|chat| chat.id.clone()).collect();
        (ids(open), ids(closed))
    }

    /// Whether History shows what it lists.
    pub fn history_is_open(&self) -> bool {
        self.history_open
    }

    /// Shows what History lists, or only its heading again.
    pub fn toggle_history(&mut self, cx: &mut Context<Self>) {
        self.history_open = !self.history_open;
        cx.notify();
    }

    /// Asks whether to forget every conversation History lists, and
    /// forgets them if so: those listed when it was asked, not one kept
    /// or closed meanwhile. The question is the system's, so a test
    /// calls [`Self::clear_history`] instead.
    pub fn confirm_clear_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ids: Vec<String> = self.closed().iter().map(|chat| chat.id.clone()).collect();
        if ids.is_empty() {
            return;
        }
        let answer = window.prompt(
            PromptLevel::Warning,
            &match ids.len() {
                1 => "Delete the chat in History?".to_string(),
                count => format!("Delete all {count} chats in History?"),
            },
            Some(
                "They are removed from the history of this workspace. The chats that are open \
                 stay. This can't be undone.",
            ),
            &["Delete", "Cancel"],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if answer.await == Ok(0) {
                this.update(cx, |this, cx| this.forget(ids, cx)).ok();
            }
        })
        .detach();
    }

    /// Forgets every conversation History lists. Those open in a tab
    /// stay, and go on.
    pub fn clear_history(&mut self, cx: &mut Context<Self>) {
        let ids = self.closed().iter().map(|chat| chat.id.clone()).collect();
        self.forget(ids, cx);
    }

    /// Forgets the kept conversations `ids`, but for one opened since.
    fn forget(&mut self, mut ids: Vec<String>, cx: &mut Context<Self>) {
        ids.retain(|id| !self.chats.iter().any(|open| open.saved_id == *id));
        if ids.is_empty() {
            return;
        }
        self.forgotten.extend(ids.iter().cloned());
        if let Listing::Known(listed) = &mut self.listed {
            listed.retain(|chat| !ids.contains(&chat.id));
        }
        if let (Some(store), Some(key)) = (self.store.clone(), self.key.clone()) {
            cx.spawn(async move |this, cx| {
                let failed = cx
                    .background_spawn(async move {
                        ids.iter()
                            .filter_map(|id| store.delete(&key, id).err())
                            .next_back()
                    })
                    .await;
                if let Some(error) = failed {
                    this.update(cx, |this, cx| {
                        this.history_error =
                            Some(format!("A chat could not be deleted: {error}").into());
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

    /// The sessions, which the workspace draws at the left of the window:
    /// the conversations open in a tab in which something was said, the
    /// newest first, and under them History, the kept ones that are not
    /// open, shown when its heading is clicked. The list is read, on a
    /// background thread, when it is drawn and not known: at first, and
    /// after something else was opened. Under them all, at the bottom
    /// and under a line, the row that opens the MCP servers
    /// (`servers.rs`) and the agents at work (`agents.rs`). Over them all
    /// is `head`, the workspace's switcher of projects (`switcher.rs`) and
    /// its switch `Chats | Tasks`. With `body`, the tasks the switch shows,
    /// that is drawn in place of the sessions, between the head and what
    /// is at the bottom, which stays (`tasks_pane.rs`).
    pub fn render_sessions(
        &mut self,
        head: AnyElement,
        body: Option<AnyElement>,
        cx: &mut Context<Self>,
    ) -> Div {
        // Read for the tasks too: their marks say which have chats kept.
        if self.listed == Listing::Unknown {
            self.read_history(cx);
        }
        let theme = theme();
        // What opens the sheet of MCP servers and the agents at work are
        // listed last, under a line, whatever is over them.
        let agents = self.render_agents(cx);
        let alone = |note: Div| div().flex_1().min_h_0().child(note);
        let note = |text: &'static str| {
            div()
                .px_4()
                .py_3()
                .text_size(sessions_text(12.))
                .text_color(theme.text_muted)
                .child(text)
        };
        // Kept nowhere, the open ones are all there is to list.
        let unkept;
        let listed = match &self.listed {
            _ if self.store.is_none() => {
                unkept = self.with_open(Vec::new());
                Some(&unkept)
            }
            Listing::Known(listed) => Some(listed),
            Listing::Unknown | Listing::Reading => None,
        };
        let is_open = |id: &str| self.chats.iter().any(|open| open.saved_id == id);
        let list = div()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.sidebar)
            .border_r_1()
            .border_color(theme.border)
            .line_height(relative(1.5))
            // At the size chosen for the sessions; their rows are as much
            // taller (`session_row_height`).
            .text_size(sessions_text(13.))
            .child(head);
        if let Some(body) = body {
            return list
                .child(div().flex_1().min_h_0().flex().flex_col().child(body))
                .child(agents);
        }
        let list = list.children(self.history_error.as_ref().map(|error| {
            div()
                .px_4()
                .pt_2()
                .text_size(sessions_text(12.))
                .text_color(theme.error)
                .child(error.clone())
        }));
        // With no key yet (a project taking over what was kept before),
        // the list is as good as being read.
        let Some(listed) = listed.filter(|_| self.store.is_none() || self.key.is_some()) else {
            return list.child(alone(note("Reading…"))).child(agents);
        };
        let shown = self.shown().map(|chat| chat.saved_id.as_str());
        let row = |index: usize, chat: &Summary| {
            // The one whose conversation is in view stands out.
            let shown = shown == Some(chat.id.as_str());
            let (opened, deleted) = (chat.id.clone(), chat.id.clone());
            let group = SharedString::from(format!("history-row-{index}"));
            let delete = div()
                .id(("delete-chat", index))
                .w(px(sessions_height(20.)))
                .h(px(sessions_height(20.)))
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
                .relative()
                .h(px(session_row_height()))
                .mx_2()
                .pl_2()
                .pr_1()
                .flex()
                .items_center()
                .gap_1()
                .rounded_md()
                .cursor_pointer()
                .text_color(if shown { theme.text } else { theme.text_muted })
                .when(shown, |row| row.bg(theme.selected))
                .hover(|style| {
                    style
                        .bg(if shown { theme.selected } else { theme.hover })
                        .text_color(theme.text)
                })
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.open_saved(&opened, window, cx);
                }))
                // The mark of the one shown, at the row's left edge.
                .children(shown.then(|| {
                    div()
                        .absolute()
                        .left_0()
                        .top(px(sessions_height(7.)))
                        .bottom(px(sessions_height(7.)))
                        .w(px(2.))
                        .rounded_sm()
                        .bg(theme.accent)
                }))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .when(shown, |title| title.font_weight(FontWeight::MEDIUM))
                        .child(SharedString::from(chat.title.clone())),
                )
                .child(delete)
        };
        // The rows are numbered through both lists, the open ones first.
        let (open, closed): (Vec<_>, Vec<_>) = listed.iter().partition(|chat| is_open(&chat.id));
        let open_rows: Vec<_> = open
            .iter()
            .enumerate()
            .map(|(index, chat)| row(index, chat))
            .collect();
        let closed_rows: Vec<_> = if self.history_open {
            closed
                .iter()
                .enumerate()
                .map(|(index, chat)| row(open.len() + index, chat))
                .collect()
        } else {
            Vec::new()
        };
        let clear = (self.history_open && !closed.is_empty()).then(|| {
            div()
                .id("clear-history")
                .flex_none()
                .whitespace_nowrap()
                .h(px(sessions_height(20.)))
                .px_1p5()
                .flex()
                .items_center()
                .rounded_sm()
                .font_weight(FontWeight::NORMAL)
                .hover(|style| style.bg(theme.selected).text_color(theme.text))
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.confirm_clear_history(window, cx);
                }))
                .child("Clear all")
        });
        let history = div()
            .id("history-heading")
            .h(px(history_heading_height()))
            .mx_2()
            .px_2()
            .flex()
            .items_center()
            .gap_1()
            .rounded_md()
            .cursor_pointer()
            .text_size(sessions_text(11.))
            .font_weight(FontWeight::BOLD)
            .text_color(theme.text_muted)
            .hover(|style| style.bg(theme.hover))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_history(cx)))
            .child(icon(
                if self.history_open {
                    icons::CHEVRON_DOWN
                } else {
                    icons::CHEVRON_RIGHT
                },
                theme.text_muted,
            ))
            .child("HISTORY")
            .children((!closed.is_empty()).then(|| {
                div()
                    .font_weight(FontWeight::NORMAL)
                    .child(closed.len().to_string())
            }))
            .child(div().flex_1())
            .children(clear);
        let nothing = open.is_empty() && closed.is_empty();
        list.child(
            div()
                .id("chat-history-list")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .py_2()
                .children(open_rows)
                .child(history)
                .children(closed_rows)
                .children(nothing.then(|| {
                    note(
                        "No sessions yet. What you say to the assistant is kept with the workspace.",
                    )
                })),
        )
        .child(agents)
    }
}

/// How tall a row of the list of sessions is, and the heading of
/// History under the open ones, at the default size of the sessions'
/// text; [`session_row_height`] and [`history_heading_height`] are how
/// tall they are drawn.
pub const SESSION_ROW_HEIGHT: f32 = 30.;
pub const HISTORY_HEADING_HEIGHT: f32 = 28.;

/// How tall a row of the list of sessions is drawn, at the size of the
/// sessions' text chosen: [`SESSION_ROW_HEIGHT`] at the default.
pub fn session_row_height() -> f32 {
    sessions_height(SESSION_ROW_HEIGHT)
}

/// How tall the heading of History is drawn, at the size of the
/// sessions' text chosen: [`HISTORY_HEADING_HEIGHT`] at the default.
pub fn history_heading_height() -> f32 {
    sessions_height(HISTORY_HEADING_HEIGHT)
}

/// The one said in last first.
fn sort_newest_first(listed: &mut [Summary]) {
    listed.sort_by(|a, b| b.updated.cmp(&a.updated).then_with(|| b.id.cmp(&a.id)));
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
