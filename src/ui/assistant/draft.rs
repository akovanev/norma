//! A task drafted from a conversation by its own model: Chat → Create Task
//! from Chat (Cmd/Ctrl+Shift+T) on what is selected of the conversation
//! shown, or all of it; or Create task from this… in the menu of what was
//! said (`said_menu.rs`).
//!
//! The model is asked once, apart from the conversation: a session of its
//! own on a thread of its own (`agent::ask_once`, with
//! `agent::once_options`: Claude Code with no tools in the temp folder and
//! keeping no record, Codex read only there, Ollama with no folder), told
//! `issues::draft::prompt`, and dropped when it has answered. Nothing is
//! added to the conversation and its session is untouched. What it says is
//! read as a draft (`issues::draft::read`) and waits on a card over the
//! message (one a chat, never kept): Discard, Add to task… (the second
//! step of the menu of what was said, `Step::Draft`) and Create task, each
//! handed to the workspace, which has the sidebar make or add it
//! (`AssistantEvent::CreateTask`, `AddDraftToTask`) and says back what
//! came of it (`draft_saved`). While it asks the card says so, with
//! Cancel, which drops the asking (`DraftCard` sets the flag `ask_once`
//! looks at as it is dropped); a failure says why, with Try again.
//!
//! The buttons note where they were painted (`draft_button`), which the
//! UI test clicks.

use std::{
    cell::RefCell,
    collections::HashMap,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use gpui::{
    Bounds, ClickEvent, Context, Div, FontWeight, Pixels, SharedString, canvas, div, prelude::*, px,
};

use super::{
    AssistantEvent, AssistantPanel, Menu, MenuKind, OLLAMA_NOT_ASKED, ORCHESTRATOR,
    markdown::{self, Prepared},
    said_menu::SaidMenu,
    selection::Marker,
};
use crate::{
    model::{
        agent::{self, Provider},
        issues::draft::{self, Draft},
    },
    ui::theme::theme,
};

/// Where each button of the card was painted last, by name.
pub(super) type DraftButtons = Rc<RefCell<HashMap<&'static str, Bounds<Pixels>>>>;

/// How far a draft has got.
pub(super) enum DraftState {
    /// The model is being asked.
    Asking,
    /// It could not be asked, or what it said is no draft: why.
    Failed(String),
    /// What it drafted, its description made ready to draw once.
    Drafted {
        draft: Draft,
        description: Prepared,
        /// The description is shown.
        open: bool,
        /// It was handed to be made or added, and no answer came yet.
        saving: bool,
        /// Why the last hand-over was refused.
        refused: Option<String>,
    },
}

/// The card of a draft, over the message of its conversation.
pub(super) struct DraftCard {
    /// Names the asking under way: an answer is taken only by the card
    /// that still waits for it.
    asked: u64,
    /// Who drafts it, as named on the card and in the task's discussion.
    pub(super) model: String,
    /// What it is drafted from, as the model is told it.
    pub(super) source: String,
    pub(super) state: DraftState,
    /// Set as the card goes: the asking under way gives up.
    cancel: Arc<AtomicBool>,
}

impl Drop for DraftCard {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::SeqCst);
    }
}

impl AssistantPanel {
    /// Create Task from Chat: the conversation shown is drafted a task
    /// from, what is selected of it or all that was said.
    pub fn draft_from_shown(&mut self, cx: &mut Context<Self>) {
        if self.no_provider() {
            return;
        }
        let index = self.active;
        let Some(chat) = self.chats.get(index) else {
            return;
        };
        let selected = chat
            .selection
            .filter(|selection| !selection.is_empty())
            .map(|selection| selection.text(|part| chat.pieces_of(part)))
            .filter(|text| !text.trim().is_empty());
        let source = selected.unwrap_or_else(|| agent::transcript(&super::Chat::said(&chat.parts)));
        self.draft_task(index, source, cx);
    }

    /// Has the model of the conversation at `index` draft a task of
    /// `source`, or says under the message why not.
    pub(super) fn draft_task(&mut self, index: usize, source: String, cx: &mut Context<Self>) {
        if self.no_provider() {
            return;
        }
        if let Some(why) = self.why_no_draft(index, &source) {
            self.chats[index].refused = Some(why.into());
            cx.notify();
            return;
        }
        let chat = &mut self.chats[index];
        chat.refused = None;
        let model = draft_model_label(self.label_of(&self.chats[index]), &self.chats[index]);
        self.next_draft += 1;
        let card = DraftCard {
            asked: self.next_draft,
            model,
            source,
            state: DraftState::Asking,
            cancel: Arc::new(AtomicBool::new(false)),
        };
        self.ask_draft(index, card, cx);
    }

    /// Why no task can be drafted in the conversation at `index` from
    /// `source` now, if it can't.
    fn why_no_draft(&self, index: usize, source: &str) -> Option<String> {
        let chat = &self.chats[index];
        if chat.agent_of.is_some() {
            return Some(
                "The tab of an agent is read only: draft a task from its conversation.".to_string(),
            );
        }
        if chat.parts.is_empty() || source.trim().is_empty() {
            return Some("Nothing was said yet to draft a task from.".to_string());
        }
        if self.key.is_none() {
            return Some("Open a folder first: tasks are kept for what is open.".to_string());
        }
        if chat
            .draft
            .as_ref()
            .is_some_and(|card| matches!(card.state, DraftState::Asking))
        {
            return Some("A task is already being drafted in this chat.".to_string());
        }
        if chat.provider == Provider::Ollama && chat.model.is_none() {
            return Some("Choose a model first.".to_string());
        }
        if !self.installed && !self.draft_stands_in(index) {
            return Some(
                match chat.provider {
                    Provider::Codex => agent::codex::NOT_INSTALLED,
                    Provider::Ollama => OLLAMA_NOT_ASKED,
                    Provider::Claude | Provider::Orchestrator => agent::claude::NOT_INSTALLED,
                }
                .to_string(),
            );
        }
        None
    }

    /// Whether the provider a draft of the conversation at `index` would
    /// ask is stood in for (a test).
    fn draft_stands_in(&self, index: usize) -> bool {
        match self.chats[index].provider {
            Provider::Codex => self.codex_program.is_some(),
            Provider::Ollama => self.ollama_host.is_some(),
            Provider::Claude | Provider::Orchestrator => self.claude_program.is_some(),
        }
    }

    /// Puts `card` over the conversation at `index` and asks its model,
    /// on a thread of its own.
    fn ask_draft(&mut self, index: usize, card: DraftCard, cx: &mut Context<Self>) {
        let chat = &self.chats[index];
        // The orchestrator's planner is a model of Claude Code's.
        let model = chat
            .model
            .as_ref()
            .filter(|model| {
                chat.provider != Provider::Orchestrator || model.provider == Provider::Claude
            })
            .map(|model| model.id.clone());
        let program = match chat.provider {
            Provider::Codex => self.codex_program.clone(),
            _ => self.claude_program.clone(),
        };
        let options = agent::once_options(
            chat.provider,
            model,
            chat.effort.clone(),
            program,
            self.ollama_host.clone(),
        );
        // A model of Ollama's is given what the setup gives it for a piece
        // of work; the others what Claude Code and Codex are given.
        let deadline: Duration = match chat.provider {
            Provider::Ollama => self.orchestration_setup().ollama_limit(),
            _ => agent::ONCE_TIME,
        };
        let prompt = draft::prompt(&card.source, None);
        let (asked, cancel, id) = (card.asked, card.cancel.clone(), chat.id);
        let (told, heard) = async_channel::bounded(1);
        let started = std::thread::Builder::new()
            .name("draft".into())
            .spawn(move || {
                let said = agent::ask_once(options, &prompt, deadline, &cancel);
                told.try_send(said).ok();
            });
        let chat = &mut self.chats[index];
        chat.draft = Some(card);
        if let Err(error) = started {
            self.drafted(id, asked, Err(error.to_string()), cx);
            return;
        }
        cx.spawn(async move |this, cx| {
            if let Ok(said) = heard.recv().await {
                this.update(cx, |this, cx| this.drafted(id, asked, said, cx))
                    .ok();
            }
        })
        .detach();
        cx.notify();
    }

    /// What the model said to the asking `asked` of the conversation
    /// `id`: taken only if its card still waits for it.
    fn drafted(
        &mut self,
        id: super::ChatId,
        asked: u64,
        said: Result<String, String>,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self.index_of(id) else {
            return;
        };
        let Some(card) = self.chats[index].draft.as_mut() else {
            return;
        };
        if card.asked != asked || !matches!(card.state, DraftState::Asking) {
            return;
        }
        card.state = match said.and_then(|answer| draft::read(&answer)) {
            Ok(draft) => DraftState::Drafted {
                description: markdown::prepare(&draft.description),
                draft,
                open: false,
                saving: false,
                refused: None,
            },
            Err(why) => DraftState::Failed(why),
        };
        cx.notify();
    }

    /// The card of the conversation shown, if it has one.
    fn shown_draft(&self) -> Option<&DraftCard> {
        self.shown()?.draft.as_ref()
    }

    /// Cancel, Discard and Dismiss: the card goes, and an asking under
    /// way with it.
    pub fn drop_draft(&mut self, cx: &mut Context<Self>) {
        if let Some(chat) = self.shown_mut() {
            chat.draft = None;
        }
        cx.notify();
    }

    /// Try again: the model is asked anew, from the same text.
    pub fn retry_draft(&mut self, cx: &mut Context<Self>) {
        let index = self.active;
        let Some(card) = self.chats.get_mut(index).and_then(|chat| chat.draft.take()) else {
            return;
        };
        let source = card.source.clone();
        drop(card);
        self.draft_task(index, source, cx);
    }

    /// The description of the draft is shown, or put away.
    pub fn toggle_draft_description(&mut self, cx: &mut Context<Self>) {
        if let Some(DraftState::Drafted { open, .. }) = self
            .shown_mut()
            .and_then(|chat| chat.draft.as_mut())
            .map(|card| &mut card.state)
        {
            *open = !*open;
            cx.notify();
        }
    }

    /// The draft shown, if one waits and is not being handed over.
    fn waiting_draft(&self) -> Option<(&DraftCard, &Draft)> {
        let card = self.shown_draft()?;
        match &card.state {
            DraftState::Drafted {
                draft,
                saving: false,
                ..
            } => Some((card, draft)),
            _ => None,
        }
    }

    /// Notes the draft shown as being handed over.
    fn hand_over_draft(&mut self) {
        if let Some(DraftState::Drafted {
            saving, refused, ..
        }) = self
            .shown_mut()
            .and_then(|chat| chat.draft.as_mut())
            .map(|card| &mut card.state)
        {
            *saving = true;
            *refused = None;
        }
    }

    /// Create task: the workspace has the sidebar make it.
    pub fn create_drafted_task(&mut self, cx: &mut Context<Self>) {
        let Some((card, draft)) = self.waiting_draft() else {
            return;
        };
        let Some(chat) = self.shown() else {
            return;
        };
        let event = AssistantEvent::CreateTask {
            chat: chat.saved_id.clone(),
            chat_title: chat
                .title
                .as_ref()
                .map_or_else(|| "Chat".to_string(), ToString::to_string),
            author: card.model.clone(),
            draft: draft.clone(),
        };
        self.hand_over_draft();
        cx.emit(event);
        cx.notify();
    }

    /// Add to task…: the menu's second step, the tasks, opened at the
    /// button.
    pub fn open_draft_tasks(&mut self, cx: &mut Context<Self>) {
        let Some((card, _)) = self.waiting_draft() else {
            return;
        };
        let author = card.model.clone();
        let Some(chat) = self.shown().map(|chat| chat.id) else {
            return;
        };
        let position = self
            .draft_buttons
            .borrow()
            .get("draft-add")
            .map_or_else(Default::default, |bounds| bounds.origin);
        self.export_menu = None;
        self.task_choices = None;
        self.menu = Some(Menu {
            chat,
            position,
            kind: MenuKind::Said(Box::new(SaidMenu::for_draft(author))),
            more: false,
        });
        cx.emit(AssistantEvent::AskTasks);
        cx.notify();
    }

    /// A task chosen for the draft of the conversation at `index`: the
    /// workspace has the sidebar add it there.
    pub(super) fn add_draft_to(&mut self, index: usize, issue: String, cx: &mut Context<Self>) {
        let active = self.active;
        self.active = index;
        let event = self
            .waiting_draft()
            .map(|(card, draft)| AssistantEvent::AddDraftToTask {
                issue,
                chat: self.chats[index].saved_id.clone(),
                author: card.model.clone(),
                draft: draft.clone(),
            });
        if event.is_some() {
            self.hand_over_draft();
        }
        self.active = active;
        if let Some(event) = event {
            cx.emit(event);
        }
        cx.notify();
    }

    /// What came of handing the draft of the conversation `chat` (its
    /// kept id) over: made or added, the card goes; refused, it stays,
    /// saying why.
    pub fn draft_saved(&mut self, chat: &str, result: Result<(), String>, cx: &mut Context<Self>) {
        let Some(found) = self.chats.iter_mut().find(|one| one.saved_id == chat) else {
            return;
        };
        match result {
            Ok(()) => found.draft = None,
            Err(why) => {
                if let Some(DraftState::Drafted {
                    saving, refused, ..
                }) = found.draft.as_mut().map(|card| &mut card.state)
                {
                    *saving = false;
                    *refused = Some(why);
                }
            }
        }
        cx.notify();
    }

    /// The card over the message of the conversation shown, if it has a
    /// draft.
    pub(super) fn render_draft(&self, cx: &mut Context<Self>) -> Option<Div> {
        self.draft_buttons.borrow_mut().clear();
        let card = self.shown_draft()?;
        let theme = theme();
        let button = |name: &'static str, label: &'static str, strong: bool, enabled: bool| {
            let spots = self.draft_buttons.clone();
            div()
                .id(name)
                .relative()
                .h(px(26.))
                .px_3()
                .flex()
                .items_center()
                .rounded_md()
                .border_1()
                .text_size(px(12.))
                .map(|button| match (strong, enabled) {
                    (_, false) => button
                        .border_color(theme.border)
                        .text_color(theme.text_muted)
                        .opacity(0.6),
                    (true, true) => button
                        .cursor_pointer()
                        .bg(theme.accent)
                        .border_color(theme.accent)
                        .text_color(theme.on_accent),
                    (false, true) => button
                        .cursor_pointer()
                        .border_color(theme.border)
                        .text_color(theme.text)
                        .hover(|style| style.bg(theme.hover)),
                })
                .child(
                    canvas(
                        move |bounds, _, _| {
                            spots.borrow_mut().insert(name, bounds);
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .size_full(),
                )
                .child(label)
        };
        let muted = |text: String| {
            div()
                .text_size(px(11.))
                .text_color(theme.text_muted)
                .child(SharedString::from(text))
        };
        let row = || div().pt_1().flex().items_center().gap_2();
        let foot = muted(format!(
            "Asks {} once; nothing is added to the chat.",
            card.model
        ));
        let mut body = div()
            .mx_3()
            .mb_2()
            .p_2()
            .flex()
            .flex_col()
            .gap_1()
            .rounded_md()
            .border_1()
            .border_color(theme.border)
            .bg(theme.sidebar)
            .text_size(px(13.))
            .text_color(theme.text);
        match &card.state {
            DraftState::Asking => {
                body = body
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .child(div().w(px(6.)).h(px(6.)).rounded_full().bg(theme.accent))
                            .child(SharedString::from(asking_line(card))),
                    )
                    .child(foot)
                    .child(row().justify_start().child(
                        button("draft-cancel", "Cancel", false, true).on_click(
                            cx.listener(|this, _: &ClickEvent, _, cx| this.drop_draft(cx)),
                        ),
                    ));
            }
            DraftState::Failed(why) => {
                body = body
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .child("No task was drafted"),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(theme.warning)
                            .child(SharedString::from(why.clone())),
                    )
                    .child(
                        row()
                            .justify_between()
                            .child(button("draft-dismiss", "Dismiss", false, true).on_click(
                                cx.listener(|this, _: &ClickEvent, _, cx| this.drop_draft(cx)),
                            ))
                            .child(button("draft-retry", "Try again", true, true).on_click(
                                cx.listener(|this, _: &ClickEvent, _, cx| this.retry_draft(cx)),
                            )),
                    );
            }
            DraftState::Drafted {
                draft,
                description,
                open,
                saving,
                refused,
            } => {
                let enabled = !saving;
                let subtasks = draft.subtasks.iter().map(|sub| {
                    div()
                        .pl_2()
                        .flex()
                        .gap_1p5()
                        .text_size(px(12.))
                        .child(div().text_color(theme.text_muted).child("•"))
                        .child(div().min_w_0().child(SharedString::from(sub.clone())))
                });
                let lines = draft.description.lines().count();
                let shown_description = (*open && lines > 0).then(|| {
                    let marker = Marker {
                        part: usize::MAX,
                        selection: None,
                        spots: Default::default(),
                    };
                    div()
                        .id("draft-description-text")
                        .max_h(px(200.))
                        .overflow_y_scroll()
                        .pl_2()
                        .text_size(px(12.))
                        .child(description.render(&marker, cx))
                });
                body = body
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .flex_none()
                                    .text_size(px(11.))
                                    .text_color(theme.text_muted)
                                    .child("New task"),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .font_weight(FontWeight::BOLD)
                                    .child(SharedString::from(draft.title.clone())),
                            ),
                    )
                    .children((!draft.summary.is_empty()).then(|| {
                        div()
                            .text_size(px(12.))
                            .child(SharedString::from(draft.summary.clone()))
                    }))
                    .children(subtasks)
                    .children((lines > 0).then(|| {
                        let spots = self.draft_buttons.clone();
                        div()
                            .id("draft-description")
                            .relative()
                            .flex()
                            .text_size(px(11.))
                            .text_color(theme.text_muted)
                            .cursor_pointer()
                            .hover(|style| style.text_color(theme.text))
                            .child(SharedString::from(format!(
                                "{} Description: {lines} {}",
                                if *open { "▾" } else { "▸" },
                                if lines == 1 { "line" } else { "lines" }
                            )))
                            .child(
                                canvas(
                                    move |bounds, _, _| {
                                        spots.borrow_mut().insert("draft-description", bounds);
                                    },
                                    |_, _, _, _| {},
                                )
                                .absolute()
                                .size_full(),
                            )
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.toggle_draft_description(cx)
                            }))
                    }))
                    .children(shown_description)
                    .children(refused.as_ref().map(|why| {
                        div()
                            .text_size(px(12.))
                            .text_color(theme.warning)
                            .child(SharedString::from(why.clone()))
                    }))
                    .child(foot)
                    .child(
                        row()
                            .justify_between()
                            .child(button("draft-discard", "Discard", false, enabled).on_click(
                                cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    if enabled {
                                        this.drop_draft(cx)
                                    }
                                }),
                            ))
                            .child(
                                div()
                                    .flex()
                                    .gap_2()
                                    .child(
                                        button("draft-add", "Add to task…", false, enabled)
                                            .on_click(cx.listener(
                                                |this, _: &ClickEvent, _, cx| {
                                                    this.open_draft_tasks(cx)
                                                },
                                            )),
                                    )
                                    .child(
                                        button("draft-create", "Create task", true, enabled)
                                            .on_click(cx.listener(
                                                |this, _: &ClickEvent, _, cx| {
                                                    this.create_drafted_task(cx)
                                                },
                                            )),
                                    ),
                            ),
                    );
            }
        }
        Some(body)
    }

    // ---- For tests ----

    /// The card of a draft of the conversation shown, as lines: while it
    /// asks `Drafting a task with <model>…`; failed, `Failed: <why>`;
    /// drafted, the title, `Summary: …`, `- <subtask>` each, and
    /// `Description: N lines`, with `Refused: <why>` after a refusal.
    pub fn draft_card(&self) -> Option<Vec<String>> {
        let card = self.shown_draft()?;
        Some(match &card.state {
            DraftState::Asking => vec![asking_line(card)],
            DraftState::Failed(why) => vec![format!("Failed: {why}")],
            DraftState::Drafted { draft, refused, .. } => {
                let mut lines = vec![draft.title.clone(), format!("Summary: {}", draft.summary)];
                lines.extend(draft.subtasks.iter().map(|sub| format!("- {sub}")));
                lines.push(format!(
                    "Description: {} lines",
                    draft.description.lines().count()
                ));
                lines.extend(refused.iter().map(|why| format!("Refused: {why}")));
                lines
            }
        })
    }

    /// What the draft of the conversation shown is drafted from, as the
    /// model is told it.
    pub fn draft_source(&self) -> Option<String> {
        Some(self.shown_draft()?.source.clone())
    }

    /// The middle of the card's button `name` (`cancel`, `retry`,
    /// `dismiss`, `discard`, `add`, `create`, `description`), where it was
    /// painted in the last frame.
    pub fn draft_button(&self, name: &str) -> Option<(f32, f32)> {
        let key = format!("draft-{name}");
        let center = self.draft_buttons.borrow().get(key.as_str())?.center();
        Some((f32::from(center.x), f32::from(center.y)))
    }
}

/// What the card says while it asks.
fn asking_line(card: &DraftCard) -> String {
    format!("Drafting a task with {}…", card.model)
}

/// Who a draft of `chat` is drafted by, from what its button of models
/// says (`label`): the orchestrator's planner by its model's name, or as
/// Claude Code.
fn draft_model_label(label: String, chat: &super::Chat) -> String {
    if chat.provider != Provider::Orchestrator {
        return label;
    }
    match &chat.model {
        Some(model) if model.provider == Provider::Claude => model.name.clone(),
        _ => label
            .strip_prefix(ORCHESTRATOR)
            .map(|_| Provider::Claude.name().to_string())
            .unwrap_or(label),
    }
}
