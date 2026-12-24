//! The menu of what was said in a conversation, opened by a right click
//! on it: Copy, and Add to task as finding… or as review…, which go on to
//! a second step in the same menu, the tasks to add it to. It acts on what
//! is selected of the conversation if anything is, else on the whole part
//! under the pointer (an answer as its Markdown was written, a message as
//! it was typed; a tool or a note only for Copy).
//!
//! The panel never keeps the tasks: as the menu opens it asks for them
//! (`AssistantEvent::AskTasks`), and the workspace answers with those the
//! sidebar offers (`set_task_choices`), the task of the tab shown in the
//! editor first. A task chosen is said as `AssistantEvent::AddToTask`,
//! with who said it (the conversation's model as its button names it, or
//! "you" for a message of the user's own) and the conversation's id; the
//! workspace hands it to the sidebar, which keeps the discussions, and
//! says back what came of it (`added_to_task`). So a review made with
//! another model is added from that model's conversation, by its name.
//!
//! It is the panel's `Menu`, of the kind `Said`, so the workspace's cover
//! closes it. Its rows note where they were painted (`said_menu_item`),
//! which the UI test clicks.

use std::{cell::RefCell, collections::HashMap, rc::Rc};

use gpui::{
    Anchor, AnyElement, Bounds, ClickEvent, ClipboardItem, Context, MouseDownEvent, Pixels, Point,
    SharedString, Window, anchored, canvas, deferred, div, prelude::*, px,
};

use super::{
    AssistantEvent, AssistantPanel, Chat, MENU_ROW_HEIGHT, Menu, MenuKind, Part,
    selection::{Place, Selection},
};
use crate::{model::issues::EntryKind, ui::theme::theme};

/// A task something said can be added to, as the menu lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskChoice {
    pub id: String,
    /// `#12 title`.
    pub label: String,
    /// It is a subtask, listed further in under its task.
    pub subtask: bool,
}

/// What the menu of what was said acts on, and how far it has got.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SaidMenu {
    /// What Copy copies and a task is given.
    text: String,
    /// Who said it: the model's label, or `you`.
    author: String,
    /// Whether it can be added to a task: what was asked and answered,
    /// not a tool, a note, or a tab of an agent.
    addable: bool,
    /// The kind chosen, or the draft's: the tasks are listed.
    pub(super) step: Option<Step>,
}

/// What a task chosen in the second step is given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Step {
    /// What the menu acts on, as an entry of this kind.
    Add(EntryKind),
    /// The draft of the conversation's card.
    Draft,
}

impl SaidMenu {
    /// The second step of the menu for the draft of a card: the tasks.
    pub(super) fn for_draft(author: String) -> Self {
        Self {
            text: String::new(),
            author,
            addable: true,
            step: Some(Step::Draft),
        }
    }
}

/// The row that has the model draft a task.
const DRAFT_ROW: &str = "Create task from this…";
/// How many tasks are in view at once in the second step; more scroll.
const TASK_ROWS: usize = 12;
/// How wide the menu is.
const WIDTH: f32 = 300.;

/// Where the rows of the menu were painted last, by what they say.
pub(super) type SaidSpots = Rc<RefCell<HashMap<String, Bounds<Pixels>>>>;

impl AssistantPanel {
    /// The part of the conversation `chat` under `position`, if one is
    /// in view there.
    fn part_at(chat: &Chat, position: Point<Pixels>) -> Option<usize> {
        let first = chat.list.logical_scroll_top().item_ix;
        for index in first..chat.parts.len() {
            let bounds = chat.list.bounds_for_item(index)?;
            if bounds.top() > position.y {
                return None;
            }
            if bounds.contains(&position) {
                return Some(index);
            }
        }
        None
    }

    /// A right click in the conversation shown: the menu of what was said,
    /// for what is selected or the part under the pointer. Nothing under
    /// it and nothing selected opens nothing.
    pub(super) fn said_right_click(
        &mut self,
        event: &MouseDownEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(chat) = self.shown() else {
            return;
        };
        let selected = chat
            .selection
            .filter(|selection| !selection.is_empty())
            .map(|selection| {
                let start = selection.anchor.min(selection.head).part;
                (selection.text(|part| chat.pieces_of(part)), start)
            })
            // Blanks alone are no selection: the part is taken whole.
            .filter(|(text, _)| !text.trim().is_empty());
        let label = self.label_of(chat);
        let author = |part: usize| match chat.parts.get(part) {
            Some(Part::Mine { .. }) => "you".to_string(),
            _ => label.clone(),
        };
        let said = match selected {
            Some((text, start)) => Some((text, true, author(start))),
            None => Self::part_at(chat, event.position).map(|part| match &chat.parts[part] {
                Part::Mine { text, .. } => (text.to_string(), true, author(part)),
                Part::Answer { text, .. } => (text.clone(), true, author(part)),
                // Only to copy: all of the part, as Copy has it.
                Part::Tool(_) | Part::Note { .. } => {
                    let pieces = chat.pieces_of(part);
                    let last = pieces.len().saturating_sub(1);
                    let whole = Selection {
                        anchor: Place {
                            part,
                            piece: 0,
                            index: 0,
                        },
                        head: Place {
                            part,
                            piece: last,
                            index: pieces.get(last).map_or(0, |piece| piece.text.len()),
                        },
                    };
                    (whole.text(|part| chat.pieces_of(part)), false, author(part))
                }
            }),
        };
        let Some((text, addable, author)) = said else {
            return;
        };
        // A tab of an agent has no conversation of its own to name.
        let addable = addable && chat.agent_of.is_none() && !text.trim().is_empty();
        let id = chat.id;
        self.export_menu = None;
        self.task_choices = None;
        self.menu = Some(Menu {
            chat: id,
            position: event.position,
            kind: MenuKind::Said(Box::new(SaidMenu {
                text,
                author,
                addable,
                step: None,
            })),
            more: false,
        });
        cx.stop_propagation();
        if addable {
            cx.emit(AssistantEvent::AskTasks);
        }
        cx.notify();
    }

    /// The tasks something said can be added to, as the workspace found
    /// them as the menu opened; `None` with nothing open or the tasks not
    /// known.
    pub fn set_task_choices(&mut self, choices: Option<Vec<TaskChoice>>, cx: &mut Context<Self>) {
        self.task_choices = choices;
        cx.notify();
    }

    /// What came of adding something said to a task: why it could not be,
    /// said under the message.
    pub fn added_to_task(&mut self, result: Result<(), String>, cx: &mut Context<Self>) {
        if let (Err(why), Some(chat)) = (result, self.shown_mut()) {
            chat.refused = Some(format!("Not added to the task: {why}").into());
            cx.notify();
        }
    }

    /// Whether something said can be added to a task now: it can, and
    /// there are tasks to add it to.
    fn can_add_to_task(&self, said: &SaidMenu) -> bool {
        said.addable
            && self
                .task_choices
                .as_ref()
                .is_some_and(|tasks| !tasks.is_empty())
    }

    /// Create task from this… in the menu: the conversation's model
    /// drafts a task of what it acts on.
    fn draft_said(&mut self, cx: &mut Context<Self>) {
        let Some(menu) = self.menu.take() else {
            return;
        };
        cx.notify();
        let (MenuKind::Said(said), Some(at)) = (menu.kind, self.index_of(menu.chat)) else {
            return;
        };
        if said.addable {
            self.draft_task(at, said.text, cx);
        }
    }

    /// Copy in the menu: what it acts on goes to the clipboard.
    fn copy_said(&mut self, cx: &mut Context<Self>) {
        if let Some(MenuKind::Said(said)) = self.menu.take().map(|menu| menu.kind) {
            cx.write_to_clipboard(ClipboardItem::new_string(said.text));
        }
        cx.notify();
    }

    /// Add to task as `kind`: the menu goes on to the tasks.
    fn choose_said_kind(&mut self, kind: EntryKind, cx: &mut Context<Self>) {
        let can = match self.menu.as_ref().map(|menu| &menu.kind) {
            Some(MenuKind::Said(said)) => self.can_add_to_task(said),
            _ => false,
        };
        if let Some(Menu {
            kind: MenuKind::Said(said),
            ..
        }) = &mut self.menu
            && can
        {
            said.step = Some(Step::Add(kind));
            cx.notify();
        }
    }

    /// A task chosen: what the menu acts on is added to its discussion.
    fn add_said_to(&mut self, issue: String, cx: &mut Context<Self>) {
        let Some(menu) = self.menu.take() else {
            return;
        };
        cx.notify();
        let MenuKind::Said(said) = menu.kind else {
            return;
        };
        let Some(at) = self.index_of(menu.chat) else {
            return;
        };
        let kind = match said.step {
            Some(Step::Add(kind)) => kind,
            Some(Step::Draft) => return self.add_draft_to(at, issue, cx),
            None => return,
        };
        let chat = self.chats[at].saved_id.clone();
        cx.emit(AssistantEvent::AddToTask {
            issue,
            kind,
            author: said.author,
            text: said.text,
            chat,
        });
    }

    /// The menu of what was said, opening downwards from where it was
    /// asked for.
    pub(super) fn render_said_menu(
        &self,
        menu: &Menu,
        said: &SaidMenu,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = theme();
        self.said_spots.borrow_mut().clear();
        let spot = |label: String| {
            let spots = self.said_spots.clone();
            canvas(
                move |bounds, _, _| {
                    spots.borrow_mut().insert(label.clone(), bounds);
                },
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full()
        };
        let row = |id: SharedString, label: String, enabled: bool| {
            div()
                .id(id)
                .relative()
                .h(px(MENU_ROW_HEIGHT))
                .px_3()
                .flex()
                .items_center()
                .map(|row| {
                    if enabled {
                        row.cursor_pointer()
                            .hover(|style| style.bg(theme.accent).text_color(theme.on_accent))
                    } else {
                        row.text_color(theme.text_muted).opacity(0.6)
                    }
                })
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .child(SharedString::from(label.clone())),
                )
                .child(spot(label))
        };
        let mut list = div()
            .id("said-menu")
            .w(px(WIDTH))
            .py_1()
            .flex()
            .flex_col()
            .bg(theme.sidebar)
            .text_color(theme.text)
            .text_size(px(13.))
            .border_1()
            .border_color(theme.border)
            .rounded_md()
            .shadow_md()
            .occlude();
        match said.step {
            None => {
                let can = self.can_add_to_task(said);
                list = list.child(
                    row("said-copy".into(), "Copy".to_string(), true)
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.copy_said(cx))),
                );
                for kind in [EntryKind::Finding, EntryKind::Review] {
                    let label = format!("Add to task as {}…", kind.word());
                    list = list.child(
                        row(
                            SharedString::from(format!("said-{}", kind.word())),
                            label,
                            can,
                        )
                        .on_click(cx.listener(
                            move |this, _: &ClickEvent, _, cx| this.choose_said_kind(kind, cx),
                        )),
                    );
                }
                let can_draft = said.addable && !self.no_provider();
                list = list.child(
                    row("said-draft".into(), DRAFT_ROW.to_string(), can_draft).on_click(
                        cx.listener(move |this, _: &ClickEvent, _, cx| {
                            if can_draft {
                                this.draft_said(cx);
                            }
                        }),
                    ),
                );
            }
            Some(step) => {
                let heading = div()
                    .h(px(MENU_ROW_HEIGHT))
                    .px_3()
                    .flex()
                    .items_center()
                    .text_size(px(11.))
                    .text_color(theme.text_muted)
                    .child(SharedString::from(match (&self.task_choices, step) {
                        (None, _) => "The tasks are not known yet.".to_string(),
                        (Some(tasks), _) if tasks.is_empty() => {
                            "There are no tasks to add to.".to_string()
                        }
                        (_, Step::Add(kind)) => format!("Add as a {} to…", kind.word()),
                        (_, Step::Draft) => "Add the draft to…".to_string(),
                    }));
                let tasks = self.task_choices.clone().unwrap_or_default();
                let rows = tasks.into_iter().enumerate().map(|(index, task)| {
                    let id = task.id.clone();
                    row(
                        SharedString::from(format!("said-task-{index}")),
                        task.label,
                        true,
                    )
                    .when(task.subtask, |row| row.pl_6())
                    .on_click(cx.listener(
                        move |this, _: &ClickEvent, _, cx| this.add_said_to(id.clone(), cx),
                    ))
                });
                list = list.child(heading).child(
                    div()
                        .id("said-tasks")
                        .max_h(px(MENU_ROW_HEIGHT * TASK_ROWS as f32))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .children(rows),
                );
            }
        }
        deferred(
            anchored()
                .anchor(Anchor::TopLeft)
                .position(menu.position)
                .snap_to_window_with_margin(px(4.))
                .child(list),
        )
        .with_priority(1)
        .into_any_element()
    }

    // ---- For tests ----

    /// The rows of the menu of what was said, if it is open: `Copy`, the
    /// two of Add to task and Create task from this… (` (off)` after one
    /// greyed), or, a step on, the
    /// tasks (two blanks before a subtask).
    pub fn said_menu_rows(&self) -> Option<Vec<String>> {
        let MenuKind::Said(said) = &self.menu.as_ref()?.kind else {
            return None;
        };
        Some(match said.step {
            None => {
                let off = if self.can_add_to_task(said) {
                    ""
                } else {
                    " (off)"
                };
                let draft_off = if said.addable && !self.no_provider() {
                    ""
                } else {
                    " (off)"
                };
                vec![
                    "Copy".to_string(),
                    format!("Add to task as finding…{off}"),
                    format!("Add to task as review…{off}"),
                    format!("{DRAFT_ROW}{draft_off}"),
                ]
            }
            Some(_) => self
                .task_choices
                .iter()
                .flatten()
                .map(|task| {
                    let indent = if task.subtask { "  " } else { "" };
                    format!("{indent}{}", task.label)
                })
                .collect(),
        })
    }

    /// The middle of the row of the menu of what was said that says
    /// `label`, where it was painted last.
    pub fn said_menu_item(&self, label: &str) -> Option<(f32, f32)> {
        let center = self.said_spots.borrow().get(label)?.center();
        Some((f32::from(center.x), f32::from(center.y)))
    }
}
