//! A chat started from a task: the task it is linked to, a chip under the
//! message beside the folder's (`#12 title`; a click shows the task's
//! tab, its × unlinks the chat, with no question), and the task's block
//! (`issues::Brief::block`: title, summary, description cut at 4,000
//! bytes) written after the first message sent while linked, so it is
//! said and kept with the conversation; later messages carry nothing
//! more.
//!
//! The panel never keeps tasks: the workspace pushes what it needs of
//! them (`set_task_briefs`, while the sidebar knows them) and asks which
//! tasks have chats (`tasks_with_chats`), for the mark in the tree. The
//! link is kept with the chat (`chats::Chat::task`, by the task's id); a
//! chat opened again is taken to have told its task already if one of
//! its messages carried a block (`issues::carries_task`).

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    rc::Rc,
};

use gpui::{
    AnyElement, Bounds, ClickEvent, Context, Pixels, Point, SharedString, Window, canvas, div,
    prelude::*, px,
};

use super::{AssistantEvent, AssistantPanel, Chat, Listing, Part};
use crate::model::issues::Brief;
use crate::ui::{
    icons::{self, icon},
    theme::theme,
};

/// What the chip says of a task that is no longer there.
pub const TASK_REMOVED: &str = "Task removed";

/// The task a chat is linked to.
#[derive(Debug, Clone)]
pub(super) struct TaskLink {
    /// The task's id, which is kept with the chat.
    pub id: String,
    /// What was known of it when it was linked, for while the tasks are
    /// not known (none for a chat opened again).
    pub brief: Option<Brief>,
    /// Its block was said in the conversation: nothing more is added.
    pub told: bool,
}

/// Where the chip and its × were painted last, for the test.
#[derive(Default)]
pub(super) struct TaskSpots {
    chip: Rc<RefCell<Option<Bounds<Pixels>>>>,
    unlink: Rc<RefCell<Option<Bounds<Pixels>>>>,
}

impl Chat {
    /// Whether one of the user's messages carried a task's block.
    pub(super) fn told_a_task(&self) -> bool {
        self.parts.iter().any(|part| match part {
            Part::Mine { text, .. } => crate::model::issues::carries_task(text),
            _ => false,
        })
    }
}

impl AssistantPanel {
    /// The workspace says what the tasks are, by id, while they are known;
    /// `None` while they are not (being read, or nothing open). Drawn
    /// again only when that changed.
    pub fn set_task_briefs(
        &mut self,
        briefs: Option<HashMap<String, Brief>>,
        cx: &mut Context<Self>,
    ) {
        if self.task_briefs != briefs {
            self.task_briefs = briefs;
            cx.notify();
        }
    }

    /// The brief of the task `id` as far as is known: as the workspace
    /// last said, else as it was when linked; `None` for one known to be
    /// gone, or never known.
    fn brief_of<'a>(&'a self, link: &'a TaskLink) -> Option<&'a Brief> {
        match &self.task_briefs {
            Some(briefs) => briefs.get(&link.id),
            None => link.brief.as_ref(),
        }
    }

    /// Shows a new chat linked to the task `id`, its message with the
    /// keyboard: the one shown if nothing was said in it, as New Chat
    /// does.
    pub fn chat_from_task(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.fresh_chat();
        let brief = self
            .task_briefs
            .as_ref()
            .and_then(|briefs| briefs.get(&id))
            .cloned();
        let index = self.active;
        self.chats[index].task = Some(TaskLink {
            id,
            brief,
            told: false,
        });
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// The chat shown is linked to no task from now on; the task is left
    /// as it is.
    pub fn unlink_task(&mut self, cx: &mut Context<Self>) {
        let index = self.active;
        let Some(chat) = self.chats.get_mut(index) else {
            return;
        };
        if chat.task.take().is_some() {
            self.save(index, cx);
            cx.notify();
        }
    }

    /// The block to write after a message being sent in the chat at
    /// `index`, if it is linked to a task that has not been told and is
    /// still known; noted as told.
    pub(super) fn take_task_block(&mut self, index: usize) -> Option<Brief> {
        let link = self.chats[index].task.as_ref().filter(|link| !link.told)?;
        let brief = self.brief_of(link).cloned()?;
        if let Some(link) = &mut self.chats[index].task {
            link.told = true;
        }
        Some(brief)
    }

    /// The tasks some chat is linked to: those open, and those kept for
    /// what is open as far as they were listed (an open one as it is now).
    pub fn tasks_with_chats(&self) -> HashSet<String> {
        let mut tasks: HashSet<String> = self
            .chats
            .iter()
            .filter(|chat| chat.agent_of.is_none())
            .filter_map(|chat| chat.task.as_ref().map(|link| link.id.clone()))
            .collect();
        if let Listing::Known(listed) = &self.listed {
            let open: HashSet<&str> = self
                .chats
                .iter()
                .map(|chat| chat.saved_id.as_str())
                .collect();
            tasks.extend(
                listed
                    .iter()
                    .filter(|summary| !open.contains(summary.id.as_str()))
                    .filter_map(|summary| summary.task.clone()),
            );
        }
        tasks
    }

    /// What the chip of the chat shown says, if it has one. For tests.
    pub fn task_chip(&self) -> Option<String> {
        let chat = self.shown()?;
        chat.agent_of.is_none().then_some(())?;
        chat.task.as_ref().map(|link| self.chip_label(link))
    }

    /// The id of the task the chat shown is linked to. For tests.
    pub fn linked_task(&self) -> Option<String> {
        self.shown()?.task.as_ref().map(|link| link.id.clone())
    }

    /// The middle of the chip, and of its ×, as painted last. For tests.
    pub fn task_chip_center(&self) -> Option<Point<Pixels>> {
        self.task_spots.chip.borrow().map(|bounds| bounds.center())
    }

    pub fn task_unlink_center(&self) -> Option<Point<Pixels>> {
        self.task_spots
            .unlink
            .borrow()
            .map(|bounds| bounds.center())
    }

    fn chip_label(&self, link: &TaskLink) -> String {
        match (self.brief_of(link), &self.task_briefs) {
            (Some(brief), _) => brief.label(),
            (None, Some(_)) => TASK_REMOVED.to_string(),
            (None, None) => "Task".to_string(),
        }
    }

    /// The chip of the task `chat` is linked to, if it is: `#12 title`, a
    /// click on which shows the task's tab, and a × that unlinks it.
    pub(super) fn render_task_chip(
        &self,
        chat: &Chat,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if chat.agent_of.is_some() {
            return None;
        }
        let link = chat.task.as_ref()?;
        let theme = theme();
        let gone = self.task_briefs.is_some() && self.brief_of(link).is_none();
        let label = self.chip_label(link);
        let id = link.id.clone();
        let chip_spot = self.task_spots.chip.clone();
        let unlink_spot = self.task_spots.unlink.clone();
        Some(
            div()
                .id("assistant-task")
                .relative()
                .h(px(20.))
                .min_w_0()
                .max_w(px(260.))
                .pl_1p5()
                .pr_0p5()
                .flex()
                .items_center()
                .gap_1()
                .rounded_md()
                .text_size(px(11.))
                .text_color(theme.text_muted)
                .when(!gone, |chip| {
                    chip.cursor_pointer()
                        .hover(|style| style.bg(theme.hover).text_color(theme.text))
                        .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                            cx.emit(AssistantEvent::ShowTask(id.clone()));
                        }))
                })
                .child(icon(icons::ISSUES, theme.text_muted).size(px(12.)))
                .child(div().min_w_0().truncate().child(SharedString::from(label)))
                .child(
                    div()
                        .id("assistant-task-unlink")
                        .relative()
                        .size(px(16.))
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .rounded_md()
                        .cursor_pointer()
                        .hover(|style| style.bg(theme.selected).text_color(theme.text))
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.unlink_task(cx);
                            // Not also the chip's.
                            cx.stop_propagation();
                        }))
                        .child("×")
                        .child(
                            canvas(
                                move |bounds, _, _| {
                                    *unlink_spot.borrow_mut() = Some(bounds);
                                },
                                |_, _, _, _| {},
                            )
                            .absolute()
                            .size_full(),
                        ),
                )
                .child(
                    canvas(
                        move |bounds, _, _| {
                            *chip_spot.borrow_mut() = Some(bounds);
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .size_full(),
                )
                .into_any_element(),
        )
    }
}
