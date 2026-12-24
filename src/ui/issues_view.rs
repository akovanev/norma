//! The tasks of what is open (the project, or No project), listed those
//! with something left to do first. Kept by the sidebar's entity, they are
//! drawn by the workspace in the left panel, under the switch `Chats |
//! Tasks` (`tasks_pane.rs`), with the sidebar's listeners, at the size of
//! the sessions' text (`sessions_text`, `sessions_height`). They are issues in the code (`model::issues`, `Issue`), tasks on
//! screen. A new one is typed in a field over the list; a click on the mark
//! at the left of a row moves it to its next status; a right click opens
//! the sidebar's context menu with the statuses, Move to, Rename and
//! Delete.
//!
//! Tasks are grouped into epics (`issues::grouped`): a tree of an epic's
//! row, its tasks under it, then the tasks in none under "No epic"; with no
//! epic shown, the tasks alone, as before. The rows are laid out again
//! (`lay_out`) whenever the tasks, the epics, their order, whether the
//! archived are shown or which epics are shut change; each names its task
//! or epic by id. New epic, beside +, makes one; the button left of it
//! orders the epics (by name or date, either way) and shows the archived
//! or not; a right click on an epic opens its menu (New Task, Rename,
//! Archive, Remove). A task is moved by its menu or dragged onto an epic.
//! The order, the archived shown and which epics are shut are this view's
//! alone, not remembered.
//!
//! A task's subtasks (`Issue::parent`, one level) are listed under it,
//! further in, while it is opened: a task with any has, at its right, how
//! many are over of how many and a chevron that opens or shuts it (they
//! start shut; which are opened is this view's, by id, not remembered).
//! A task's menu ends with New Subtask…; a subtask's has its statuses,
//! Rename and Delete only. A subtask goes where its task goes: moved with
//! it (never alone, nor dragged), deleted with it. The count on the
//! switch's Tasks is of tasks, not subtasks.
//!
//! How they are kept is in the model (`model::issues`): in the app's own
//! folder, one folder of them for each `session::Key`. Reading, writing
//! and deleting are done on background threads, the newest turn winning;
//! the list in memory changes at once. Only `main.rs` says where they are
//! kept (`Workspace::use_issues`), so the UI test never touches the issues
//! of whoever runs it; without a place they are kept in memory, for what
//! is open, while the app runs.
//!
//! The field is drawn outside the `Editor` key context, in a context of
//! its own, `IssueInput`, so keys typed in it never reach the file.
//!
//! A click on a row (not on its mark) opens the issue in the editor, in a
//! tab of its own (`editor::issue_view`). The issues are kept here alone:
//! the editor is told what they are whenever they change
//! (`Editor::sync_issues`), and asks here for what its tab changes
//! (`IssueRequest`: a status moved on, a summary or description saved, a
//! note of the discussion added, edited or deleted, a branch used, made
//! or forgotten, a link added or removed, pull requests found:
//! `links.rs`). The discussions are
//! kept here too, read as their tabs open (`threads.rs`), and so is what
//! the assistant's menu of what was said offers (`task_choices`).

use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::Arc,
};

use gpui::{
    ClickEvent, Context, Div, FocusHandle, FontWeight, KeyDownEvent, MouseButton, MouseDownEvent,
    Pixels, Point, PromptLevel, ScrollStrategy, SharedString, Stateful, UniformListScrollHandle,
    Window, div, prelude::*, px, uniform_list,
};

use super::{
    icons::{CHAT, CHEVRON_DOWN, CHEVRON_RIGHT, NEW_EPIC, PLUS, SOURCE_CONTROL, icon},
    layout::{
        ISSUE_FOLD_RIGHT, ISSUE_INDENT, ISSUE_MARK_LEFT, ISSUE_MARK_WIDTH, ISSUES_SORT_GAP,
        ISSUES_SORT_WIDTH, TASKS_HEADER_HEIGHT, TREE_BUTTON_SIZE, TREE_BUTTONS_RIGHT,
        issue_row_height,
    },
    settings::{sessions_height, sessions_text},
    sidebar::{DraggedPreview, Sidebar, SidebarEvent},
    theme::theme,
    tree_actions::{ContextMenu, TreeCommand},
};
use crate::app::actions::{
    CloseFile, Copy, Cut, Find, FindNext, FindPrevious, GoToDefinition, GoToImplementations,
    GoToReferences, Paste, Redo, Replace, SelectAll, Undo,
};
use crate::model::{
    issues::{self, Epic, EpicSort, Issue, SortBy, Status},
    session::Key,
    text_field::TextField,
};
use crate::ui::editor::issue_view::{IssuePart, IssueRequest};

mod drafts;
mod links;
mod threads;
use threads::ThreadSlot;

/// What a title or a name is being typed for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IssueFor {
    /// A new issue, in the epic with this id or in none.
    New(Option<String>),
    /// The issue with this id, renamed.
    Rename(String),
    /// A new epic.
    NewEpic,
    /// The epic with this id, renamed.
    RenameEpic(String),
    /// A new subtask of the task with this id.
    NewSubtask(String),
}

impl IssueFor {
    /// Whether it is about the epic `id`.
    fn is_of_epic(&self, id: &str) -> bool {
        match self {
            IssueFor::New(Some(epic)) | IssueFor::RenameEpic(epic) => epic == id,
            _ => false,
        }
    }
}

/// A title being typed over the list.
pub struct IssueInput {
    pub purpose: IssueFor,
    pub field: TextField,
}

/// A row of the list, naming what it shows by id.
#[derive(Debug, Clone, PartialEq)]
enum IssueRow {
    /// An epic, with how many of its tasks are over, of how many.
    Epic {
        id: String,
        name: String,
        archived: bool,
        over: usize,
        total: usize,
    },
    /// The heading of the tasks in no epic, while some epic is shown.
    NoEpic,
    /// A task, under an epic or "No epic" (`nested`) or in a list of tasks
    /// alone, with how many of its subtasks are over, of how many.
    Task {
        id: String,
        nested: bool,
        over: usize,
        total: usize,
    },
    /// A subtask, under its task, while that is opened.
    Subtask { id: String, nested: bool },
}

/// A task being dragged: dropped on an epic's row it goes into that epic,
/// on "No epic" into none. By id, never by row.
#[derive(Clone)]
pub struct DraggedTask {
    pub id: String,
    pub label: SharedString,
}

/// What a row of an issue is: a task (in a list of tasks alone, or under
/// a heading, `nested`) with how many of its subtasks are over of how many,
/// or a subtask under its task.
#[derive(Clone, Copy)]
enum IssueDepth {
    Task {
        nested: bool,
        over: usize,
        total: usize,
    },
    Subtask {
        nested: bool,
    },
}

/// How many epics the menu of a task offers to move it to, at most.
const MOST_MOVES: usize = 8;

/// What the view of issues holds.
pub(crate) struct Issues {
    /// Where they are kept; `None` keeps them in memory only.
    store: Option<Arc<issues::Store>>,
    /// What is open, which they belong to; `None` with nothing open.
    key: Option<Key>,
    /// The issues of `key`, as `issues::sorted` puts them.
    list: Vec<Issue>,
    /// The epics of `key`.
    epics: Vec<Epic>,
    /// `list` and `epics` are all of `key`'s: read, or nothing to read.
    /// Nothing is changed or made until they are, or a number would be
    /// given twice.
    known: bool,
    /// They are being read (or copied from the key before, then read).
    reading: bool,
    /// Counts the readings asked for: only the newest is taken, and only
    /// for the key it was asked for.
    asked: u64,
    /// Counts the writes, so that the newest of an issue or an epic wins.
    turn: u64,
    /// The issue clicked last, by id: rows move as statuses change.
    selected: Option<String>,
    /// The epic clicked last, by id; never with `selected`.
    selected_epic: Option<String>,
    /// How the epics are ordered.
    sort: EpicSort,
    /// Whether archived epics, and their tasks, are listed.
    show_archived: bool,
    /// The epics whose tasks are folded away, by id.
    shut: HashSet<String>,
    /// The tasks whose subtasks are listed under them, by id: they start
    /// shut.
    opened: HashSet<String>,
    /// The rows of the list, as `lay_out` last made them.
    rows: Vec<IssueRow>,
    /// Counts the times the rows were made again: what the workspace tells
    /// the assistant of the tasks is told again when it moves.
    revision: u64,
    /// The tasks some chat is linked to, by id, as the workspace last said:
    /// each has a mark in its row.
    with_chats: HashSet<String>,
    /// The title being typed, if any.
    pub(crate) input: Option<IssueInput>,
    pub(crate) focus: FocusHandle,
    /// Why the last write or deletion failed, if it did.
    error: Option<String>,
    scroll: UniformListScrollHandle,
    /// The discussions kept at hand, by the id of their task
    /// (`threads.rs`).
    threads: HashMap<String, ThreadSlot>,
    /// Counts the slots of discussions made, which names each.
    thread_asks: u64,
    /// The `gh` program and the arguments that come first, if it was
    /// found (`links.rs`); none in the UI test unless it gives a stand-in.
    gh: Option<(String, Vec<String>)>,
    /// The tasks whose pull requests are being found, by id.
    finding: HashSet<String>,
}

impl Issues {
    pub(crate) fn new(focus: FocusHandle) -> Self {
        Self {
            store: None,
            key: None,
            list: Vec::new(),
            epics: Vec::new(),
            known: false,
            reading: false,
            asked: 0,
            turn: 0,
            selected: None,
            selected_epic: None,
            sort: EpicSort::default(),
            show_archived: false,
            shut: HashSet::new(),
            opened: HashSet::new(),
            rows: Vec::new(),
            revision: 0,
            with_chats: HashSet::new(),
            input: None,
            focus,
            error: None,
            scroll: UniformListScrollHandle::new(),
            threads: HashMap::new(),
            thread_asks: 0,
            gh: None,
            finding: HashSet::new(),
        }
    }

    fn get(&self, id: &str) -> Option<&Issue> {
        self.list.iter().find(|issue| issue.id == id)
    }

    fn epic(&self, id: &str) -> Option<&Epic> {
        self.epics.iter().find(|epic| epic.id == id)
    }

    /// The task `issue` is a subtask of, if it is one whose task is there.
    fn parent_of(&self, issue: &Issue) -> Option<&Issue> {
        self.get(issue.parent.as_deref()?)
    }

    /// Whether the issue `id` is a subtask, of a task that is there.
    fn is_subtask(&self, id: &str) -> bool {
        self.get(id)
            .is_some_and(|issue| self.parent_of(issue).is_some())
    }

    /// Whether issues can be made and changed now: something is open and
    /// all of its issues are known.
    fn editable(&self) -> bool {
        self.key.is_some() && self.known
    }

    /// Forgets the issues and epics of what was open.
    fn clear(&mut self) {
        self.list.clear();
        self.epics.clear();
        self.selected = None;
        self.selected_epic = None;
        self.shut.clear();
        self.opened.clear();
        self.lay_out();
    }

    /// Makes the rows again from the issues, the epics, their order,
    /// whether the archived are shown and which epics are shut.
    fn lay_out(&mut self) {
        self.revision += 1;
        let groups = issues::grouped(&self.list, &self.epics, self.sort, self.show_archived);
        let any_epic = groups.iter().any(|group| group.epic.is_some());
        let mut rows = Vec::new();
        for group in groups {
            // Each task, and under one that is opened its subtasks.
            let tasks: Vec<IssueRow> = group
                .issues
                .iter()
                .flat_map(|issue| {
                    let subtasks = issues::subtasks_of(&self.list, &issue.id);
                    let over = subtasks.iter().filter(|sub| sub.status.is_over()).count();
                    let mut rows = vec![IssueRow::Task {
                        id: issue.id.clone(),
                        nested: any_epic,
                        over,
                        total: subtasks.len(),
                    }];
                    if self.opened.contains(&issue.id) {
                        rows.extend(subtasks.into_iter().map(|sub| IssueRow::Subtask {
                            id: sub.id.clone(),
                            nested: any_epic,
                        }));
                    }
                    rows
                })
                .collect();
            match group.epic {
                Some(epic) => {
                    let over = group.issues.iter().filter(|i| i.status.is_over()).count();
                    let shut = self.shut.contains(&epic.id);
                    rows.push(IssueRow::Epic {
                        id: epic.id,
                        name: epic.name,
                        archived: epic.archived,
                        over,
                        total: group.issues.len(),
                    });
                    if !shut {
                        rows.extend(tasks);
                    }
                }
                None => {
                    if any_epic {
                        rows.push(IssueRow::NoEpic);
                    }
                    rows.extend(tasks);
                }
            }
        }
        self.rows = rows;
        // An epic no longer listed is no longer selected.
        if let Some(id) = &self.selected_epic
            && !self
                .rows
                .iter()
                .any(|row| matches!(row, IssueRow::Epic { id: shown, .. } if shown == id))
        {
            self.selected_epic = None;
        }
    }

    /// The epic a new issue goes into: the selected epic, or the epic of
    /// the selected issue, if it is listed (not an archived one hidden).
    fn epic_for_new(&self) -> Option<String> {
        let id = match (&self.selected_epic, &self.selected) {
            (Some(epic), _) => Some(epic.clone()),
            (None, Some(issue)) => self.get(issue).and_then(|issue| issue.epic.clone()),
            (None, None) => None,
        }?;
        self.row_of_epic(&id).map(|_| id)
    }

    /// The epics listed, in their order, id and name.
    fn shown_epics(&self) -> Vec<(String, String)> {
        self.rows
            .iter()
            .filter_map(|row| match row {
                IssueRow::Epic { id, name, .. } => Some((id.clone(), name.clone())),
                _ => None,
            })
            .collect()
    }

    /// The place of the row of the issue `id`, if it is listed.
    fn row_of_issue(&self, id: &str) -> Option<usize> {
        self.rows.iter().position(|row| {
            matches!(row, IssueRow::Task { id: shown, .. } | IssueRow::Subtask { id: shown, .. } if shown == id)
        })
    }

    /// The place of the row of the epic `id`, if it is listed.
    fn row_of_epic(&self, id: &str) -> Option<usize> {
        self.rows
            .iter()
            .position(|row| matches!(row, IssueRow::Epic { id: shown, .. } if shown == id))
    }

    /// The name of each epic, by id, for the heads of the issues' tabs.
    fn epic_names(&self) -> HashMap<String, String> {
        self.epics
            .iter()
            .map(|epic| (epic.id.clone(), epic.name.clone()))
            .collect()
    }
}

impl Sidebar {
    /// Keeps the issues in `folder` from now on, one folder of them for
    /// each workspace. Only `main.rs` calls this with the app's own
    /// folder (and the UI test with one of its own).
    pub fn use_issues(&mut self, folder: Option<PathBuf>, cx: &mut Context<Self>) {
        let issues = &mut self.issues;
        issues.store = folder.map(|folder| Arc::new(issues::Store::new(folder)));
        issues.asked += 1;
        issues.list.clear();
        issues.epics.clear();
        issues.lay_out();
        issues.reading = false;
        // Without a place, what is in memory is all there is.
        issues.known = issues.store.is_none();
        self.forget_threads();
        cx.notify();
    }

    /// Where the issues are kept, if anywhere: for a project that takes
    /// over what was kept before there were projects.
    pub(crate) fn issues_store(&self) -> Option<Arc<issues::Store>> {
        self.issues.store.clone()
    }

    /// What is open is `key` now. Entered afresh (after `leave_issues`),
    /// its issues are read when next drawn; changed without leaving (a
    /// folder added or removed, the workspace saved), the issues and
    /// epics of the key before go with it when `issues::carries` says so
    /// (copied first, where they are kept), and are left behind otherwise.
    pub fn set_issues_key(&mut self, key: Option<Key>, cx: &mut Context<Self>) {
        if self.issues.key == key {
            return;
        }
        let before = std::mem::replace(&mut self.issues.key, key.clone());
        let issues = &mut self.issues;
        issues.asked += 1;
        issues.input = None;
        issues.error = None;
        if self
            .context_menu
            .as_ref()
            .is_some_and(|menu| menu.is_of_issues())
        {
            self.context_menu = None;
        }
        let carried_in_memory = matches!(
            (&before, &key, &self.issues.store),
            (Some(before), Some(key), None) if issues::carries(before, key)
        );
        // The discussions at hand belong to the key before; in memory,
        // they go on with the tasks they would be copied with.
        if !carried_in_memory {
            self.forget_threads();
        }
        let issues = &mut self.issues;
        match (before, key, issues.store.clone()) {
            (_, None, _) => {
                issues.clear();
                issues.known = false;
                issues.reading = false;
                // Their tabs belong to what was open.
                self.forget_issue_tabs(cx);
            }
            (Some(before), Some(key), Some(store)) => {
                // What is shown stays until the copy is read. Issues go
                // with what is open only if nothing was left behind.
                issues.known = false;
                let from = issues::carries(&before, &key).then_some(before);
                self.read_issues(store, from, key, cx);
            }
            // In memory, the same issues go on for what is open now, if
            // they would be copied to it.
            (Some(before), Some(key), None) => {
                if !issues::carries(&before, &key) {
                    issues.clear();
                    self.forget_issue_tabs(cx);
                }
            }
            (None, Some(_), store) => {
                issues.clear();
                issues.reading = false;
                issues.known = store.is_none();
                self.forget_issue_tabs(cx);
            }
        }
        cx.notify();
    }

    /// Closes the tabs of the issues, which belong to what was open, and
    /// forgets the names of its epics.
    fn forget_issue_tabs(&mut self, cx: &mut Context<Self>) {
        self.editor.update(cx, |editor, cx| {
            editor.close_issues(cx);
            editor.set_issue_epics(HashMap::new(), cx);
        });
    }

    /// What is open is about to be left for something else: its issues
    /// are kept as they are, and the next key is entered afresh.
    pub fn leave_issues(&mut self, cx: &mut Context<Self>) {
        self.set_issues_key(None, cx);
    }

    /// Reads the issues of what is open if they are not known and not
    /// being read: as the sidebar is drawn.
    pub(crate) fn list_issues(&mut self, cx: &mut Context<Self>) {
        let issues = &self.issues;
        if issues.known || issues.reading {
            return;
        }
        let (Some(store), Some(key)) = (issues.store.clone(), issues.key.clone()) else {
            return;
        };
        self.read_issues(store, None, key, cx);
    }

    /// Reads `key`'s issues and epics on a background thread, after copying
    /// those of `from` to it, if given. A copy that fails is said under
    /// the header, and what `key` has is read all the same.
    fn read_issues(
        &mut self,
        store: Arc<issues::Store>,
        from: Option<Key>,
        key: Key,
        cx: &mut Context<Self>,
    ) {
        self.issues.asked += 1;
        self.issues.reading = true;
        let asked = self.issues.asked;
        cx.spawn(async move |this, cx| {
            let (copied, found, epics) = cx
                .background_spawn(async move {
                    let copied = match from {
                        Some(from) => store.copy_to(&from, &key).map(|_| ()),
                        None => Ok(()),
                    };
                    (copied, store.list(&key), store.list_epics(&key))
                })
                .await;
            this.update(cx, |this, cx| {
                // Unless something else was opened, or asked, meanwhile.
                if this.issues.asked != asked {
                    return;
                }
                let issues = &mut this.issues;
                issues.list = found;
                issues.epics = epics;
                issues.known = true;
                issues.reading = false;
                if let Err(error) = copied {
                    issues.error =
                        Some(format!("The tasks could not all be carried over: {error}"));
                }
                if let Some(id) = &issues.selected
                    && issues.get(id).is_none()
                {
                    issues.selected = None;
                }
                let epics: HashSet<String> =
                    issues.epics.iter().map(|epic| epic.id.clone()).collect();
                issues.shut.retain(|id| epics.contains(id));
                let ids: HashSet<String> = issues.list.iter().map(|i| i.id.clone()).collect();
                issues.opened.retain(|id| ids.contains(id));
                issues.lay_out();
                // The tabs of issues show them as read; those of issues
                // not there close.
                let list = issues.list.clone();
                let names = issues.epic_names();
                this.editor.update(cx, |editor, cx| {
                    editor.set_issue_epics(names, cx);
                    editor.sync_issues(&list, true, cx);
                });
                // The discussions of the tasks still shown, read again.
                this.want_shown_threads(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// How many tasks have something left to do, for the button that
    /// shows the list: none while they are not known. Subtasks are part of
    /// their task, and not counted.
    pub fn issue_count(&self) -> usize {
        if !self.issues.known {
            return 0;
        }
        let tops = issues::top_level(&self.issues.list);
        tops.iter().filter(|issue| !issue.status.is_over()).count()
    }

    /// The issues as they are listed, `#2 [Not started] title` each. For tests.
    pub fn issue_rows(&self) -> Vec<String> {
        self.issues
            .list
            .iter()
            .map(|issue| {
                format!(
                    "#{} [{}] {}",
                    issue.number,
                    issue.status.label(),
                    issue.title
                )
            })
            .collect()
    }

    /// The id of the issue listed at `index`. For tests.
    pub fn issue_id(&self, index: usize) -> Option<String> {
        self.issues.list.get(index).map(|issue| issue.id.clone())
    }

    /// Whether all the issues of what is open are known. For tests.
    pub fn issues_known(&self) -> bool {
        self.issues.known
    }

    /// The rows of the tree as they are listed: `v Epic 1/2` for an open
    /// epic (`>` for one shut, `(archived)` after an archived one's name,
    /// no count for one with no tasks), `No epic`, and a task as in
    /// [`Self::issue_rows`], two blanks before one under a heading; a task
    /// with subtasks ends ` v 1/2` while they are listed (`>` while not),
    /// and they are under it, two blanks further in. For tests.
    pub fn issue_tree_rows(&self) -> Vec<String> {
        let issues = &self.issues;
        issues
            .rows
            .iter()
            .map(|row| match row {
                IssueRow::Epic {
                    id,
                    name,
                    archived,
                    over,
                    total,
                } => {
                    let mut line = format!(
                        "{} {name}",
                        if issues.shut.contains(id) { ">" } else { "v" }
                    );
                    if *archived {
                        line.push_str(" (archived)");
                    }
                    if *total > 0 {
                        line.push_str(&format!(" {over}/{total}"));
                    }
                    line
                }
                IssueRow::NoEpic => "No epic".to_string(),
                IssueRow::Task {
                    id,
                    nested,
                    over,
                    total,
                } => match issues.get(id) {
                    Some(issue) => {
                        let mut line = format!(
                            "{}#{} [{}] {}",
                            if *nested { "  " } else { "" },
                            issue.number,
                            issue.status.label(),
                            issue.title
                        );
                        if issues.with_chats.contains(id) {
                            line.push_str(" (chats)");
                        }
                        if self.on_branch_of(issue) {
                            line.push_str(" (on branch)");
                        }
                        if *total > 0 {
                            let open = if issues.opened.contains(id) { "v" } else { ">" };
                            line.push_str(&format!(" {open} {over}/{total}"));
                        }
                        line
                    }
                    None => String::new(),
                },
                IssueRow::Subtask { id, nested } => match issues.get(id) {
                    Some(issue) => format!(
                        "{}  #{} [{}] {}{}{}",
                        if *nested { "  " } else { "" },
                        issue.number,
                        issue.status.label(),
                        issue.title,
                        if issues.with_chats.contains(id) {
                            " (chats)"
                        } else {
                            ""
                        },
                        if self.on_branch_of(issue) {
                            " (on branch)"
                        } else {
                            ""
                        }
                    ),
                    None => String::new(),
                },
            })
            .collect()
    }

    /// What the dialog that asks before the issue `id` is deleted says:
    /// its question and what it says under it. A task's subtasks go with
    /// it, and it says how many.
    pub fn delete_question(&self, id: &str) -> Option<(String, String)> {
        let issues = &self.issues;
        let issue = issues.get(id)?;
        let (number, title) = (issue.number, &issue.title);
        let forgotten = "will be forgotten. This can't be undone.";
        if issues.parent_of(issue).is_some() {
            return Some((
                format!("Delete subtask #{number}?"),
                format!("“{title}” {forgotten}"),
            ));
        }
        Some(match issues::subtasks_of(&issues.list, id).len() {
            0 => (
                format!("Delete task #{number}?"),
                format!("“{title}” {forgotten}"),
            ),
            1 => (
                format!("Delete task #{number} and its subtask?"),
                format!("“{title}” and its subtask {forgotten}"),
            ),
            count => (
                format!("Delete task #{number} and its {count} subtasks?"),
                format!("“{title}” and its {count} subtasks {forgotten}"),
            ),
        })
    }

    /// Lists the subtasks of the task `id` under it, or folds them away.
    pub fn toggle_issue_subtasks(&mut self, id: &str, cx: &mut Context<Self>) {
        let opened = &mut self.issues.opened;
        if !opened.remove(id) {
            opened.insert(id.to_string());
        }
        self.issues.lay_out();
        cx.notify();
    }

    /// The id of the issue numbered `number`. For tests.
    pub fn issue_id_of(&self, number: u32) -> Option<String> {
        let issues = &self.issues.list;
        let found = issues.iter().find(|issue| issue.number == number)?;
        Some(found.id.clone())
    }

    /// The id of the epic named `name`. For tests.
    pub fn epic_id(&self, name: &str) -> Option<String> {
        let found = self.issues.epics.iter().find(|epic| epic.name == name)?;
        Some(found.id.clone())
    }

    /// The epic clicked last, by its name. For tests.
    pub fn selected_epic(&self) -> Option<String> {
        let id = self.issues.selected_epic.as_ref()?;
        self.issues.epic(id).map(|epic| epic.name.clone())
    }

    /// The issue clicked last, as `#number`. For tests.
    pub fn selected_issue(&self) -> Option<String> {
        let id = self.issues.selected.as_ref()?;
        self.issues
            .get(id)
            .map(|issue| format!("#{}", issue.number))
    }

    /// The title being typed over the list, if the field is showing. For
    /// tests.
    pub fn issue_input(&self) -> Option<&IssueInput> {
        self.issues.input.as_ref()
    }

    /// Shows the field for the title of a new issue, if issues can be made
    /// now: in the epic of the selected row, or in none.
    pub fn new_issue(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let epic = self.issues.epic_for_new();
        self.ask_for_title(IssueFor::New(epic), "", window, cx);
    }

    /// Shows the field for the name of a new epic, if epics can be made
    /// now.
    pub fn new_epic(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ask_for_title(IssueFor::NewEpic, "", window, cx);
    }

    /// Shows the field over the list, filled with `text`, for `purpose`.
    fn ask_for_title(
        &mut self,
        purpose: IssueFor,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.context_menu = None;
        if !self.issues.editable() {
            return;
        }
        self.issues.input = Some(IssueInput {
            purpose,
            field: TextField::new(text),
        });
        window.focus(&self.issues.focus, cx);
        cx.notify();
    }

    /// Shows the field filled with the title of the issue `id`, to rename
    /// it.
    fn rename_issue(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(title) = self.issues.get(id).map(|issue| issue.title.clone()) else {
            return;
        };
        self.ask_for_title(IssueFor::Rename(id.to_string()), &title, window, cx);
    }

    /// Shows the field filled with the name of the epic `id`, to rename it.
    fn rename_epic(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.issues.epic(id).map(|epic| epic.name.clone()) else {
            return;
        };
        self.ask_for_title(IssueFor::RenameEpic(id.to_string()), &name, window, cx);
    }

    fn issue_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(input) = &mut self.issues.input else {
            return;
        };
        let keystroke = &event.keystroke;
        let modifiers = keystroke.modifiers;
        // Ctrl+Alt is how some keyboards type characters; plain Ctrl or the
        // platform key means a shortcut.
        let is_shortcut = modifiers.platform || (modifiers.control && !modifiers.alt);
        match keystroke.key.as_str() {
            "enter" => {
                self.commit_issue(window, cx);
                cx.stop_propagation();
                return;
            }
            "escape" => {
                self.issues.input = None;
                window.blur(cx);
                cx.stop_propagation();
                cx.notify();
                return;
            }
            "backspace" => input.field.backspace(),
            "delete" => input.field.delete(),
            "left" => input.field.move_left(),
            "right" => input.field.move_right(),
            "home" => input.field.move_to_start(),
            "end" => input.field.move_to_end(),
            // A title has no use for a tab.
            "tab" => return,
            _ => match &keystroke.key_char {
                Some(typed) if !is_shortcut => input.field.insert(typed),
                _ => return,
            },
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// Types what is on the clipboard into the title, on one line.
    fn paste_into_issue(&mut self, cx: &mut Context<Self>) {
        let Some(input) = &mut self.issues.input else {
            return;
        };
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
            input.field.insert(&line);
            cx.notify();
        }
    }

    /// Makes or renames the issue or epic with the title typed. A blank
    /// title puts the field away and changes nothing.
    fn commit_issue(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(input) = self.issues.input.take() else {
            return;
        };
        window.blur(cx);
        cx.notify();
        let title = input.field.text().trim().to_string();
        if title.is_empty() || !self.issues.editable() {
            return;
        }
        match input.purpose {
            IssueFor::New(epic) => {
                let mut issue = Issue::new(issues::next_number(&self.issues.list), &title);
                // Into the epic only if it is still there.
                if let Some(epic) = epic.filter(|id| self.issues.epic(id).is_some()) {
                    // Opened, so that it can be seen arriving.
                    self.issues.shut.remove(&epic);
                    issue.epic = Some(epic);
                }
                let id = issue.id.clone();
                self.issues.selected = Some(id.clone());
                self.issues.selected_epic = None;
                self.keep_issue(issue, cx);
                if let Some(row) = self.issues.row_of_issue(&id) {
                    self.issues.scroll.scroll_to_item(row, ScrollStrategy::Top);
                }
            }
            IssueFor::Rename(id) => {
                let Some(mut issue) = self.issues.get(&id).cloned() else {
                    return;
                };
                if issue.rename(&title) {
                    self.keep_issue(issue, cx);
                }
            }
            IssueFor::NewEpic => {
                let epic = Epic::new(&title);
                let id = epic.id.clone();
                self.issues.selected_epic = Some(id.clone());
                self.issues.selected = None;
                self.keep_epic(epic, cx);
                if let Some(row) = self.issues.row_of_epic(&id) {
                    self.issues.scroll.scroll_to_item(row, ScrollStrategy::Top);
                }
            }
            IssueFor::RenameEpic(id) => {
                let Some(mut epic) = self.issues.epic(&id).cloned() else {
                    return;
                };
                if epic.rename(&title) {
                    self.keep_epic(epic, cx);
                }
            }
            IssueFor::NewSubtask(parent) => {
                if let Some(id) = self.make_subtask(&parent, &title, cx) {
                    self.issues.selected = Some(id.clone());
                    self.issues.selected_epic = None;
                    if let Some(row) = self.issues.row_of_issue(&id) {
                        self.issues.scroll.scroll_to_item(row, ScrollStrategy::Top);
                    }
                }
            }
        }
    }

    /// Makes a subtask of the task `parent` titled `title` (on one line),
    /// with the next number, and lists it: the task is opened, and so is
    /// its epic. Its id; none for a blank title or a parent that is not
    /// there or is a subtask itself.
    fn make_subtask(
        &mut self,
        parent: &str,
        title: &str,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
        if title.is_empty() || !self.issues.editable() {
            return None;
        }
        let parent = self.issues.get(parent)?.clone();
        let issue = Issue::new_subtask(issues::next_number(&self.issues.list), &title, &parent)?;
        self.issues.opened.insert(parent.id.clone());
        if let Some(epic) = &parent.epic {
            self.issues.shut.remove(epic);
        }
        let id = issue.id.clone();
        self.keep_issue(issue, cx);
        Some(id)
    }

    /// A subtask titled `title` (as typed in the tab of the task
    /// `parent`). Says whether the field may go: not while the issues are
    /// not all known; a blank title makes nothing and lets it go.
    pub fn add_subtask(&mut self, parent: &str, title: &str, cx: &mut Context<Self>) -> bool {
        if !self.issues.editable() {
            return false;
        }
        self.make_subtask(parent, title, cx);
        true
    }

    /// Puts the issue `id` into the epic `epic`, or into none, and its
    /// subtasks with it. A subtask is not moved alone: it goes with its
    /// task.
    pub fn move_issue(&mut self, id: &str, epic: Option<&str>, cx: &mut Context<Self>) {
        if !self.issues.editable() || epic.is_some_and(|epic| self.issues.epic(epic).is_none()) {
            return;
        }
        if self.issues.get(id).is_none() || self.issues.is_subtask(id) {
            return;
        }
        let moved: Vec<Issue> = issues::with_subtasks(&self.issues.list, id)
            .iter()
            .filter_map(|id| {
                let mut issue = self.issues.get(id)?.clone();
                issue.move_to(epic).then_some(issue)
            })
            .collect();
        self.keep_issues(moved, cx);
    }

    /// Archives the epic `id`, or brings it back: archived, it and its
    /// issues are listed only while the archived are shown.
    pub fn set_epic_archived(&mut self, id: &str, archived: bool, cx: &mut Context<Self>) {
        if !self.issues.editable() {
            return;
        }
        let Some(mut epic) = self.issues.epic(id).cloned() else {
            return;
        };
        if epic.set_archived(archived) {
            self.keep_epic(epic, cx);
        }
    }

    /// Opens the tasks of the epic `id`, or folds them away.
    pub fn toggle_epic(&mut self, id: &str, cx: &mut Context<Self>) {
        let shut = &mut self.issues.shut;
        if !shut.remove(id) {
            shut.insert(id.to_string());
        }
        self.issues.lay_out();
        cx.notify();
    }

    /// Selects the epic `id`, and opens or shuts it: a click on its row.
    pub fn click_epic(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        window.blur(cx);
        self.issues.selected_epic = Some(id.to_string());
        self.issues.selected = None;
        self.toggle_epic(id, cx);
    }

    /// Orders the epics as `sort` says.
    pub fn sort_epics(&mut self, sort: EpicSort, cx: &mut Context<Self>) {
        self.issues.sort = sort;
        self.issues.lay_out();
        cx.notify();
    }

    /// Lists the archived epics and their issues, or not.
    pub fn show_archived_epics(&mut self, shown: bool, cx: &mut Context<Self>) {
        self.issues.show_archived = shown;
        self.issues.lay_out();
        cx.notify();
    }

    /// Puts `epic` in place of the one with its id, or as a new one, and
    /// keeps it on a background thread. The tabs of its issues say its
    /// name.
    fn keep_epic(&mut self, epic: Epic, cx: &mut Context<Self>) {
        let issues = &mut self.issues;
        match issues.epics.iter_mut().find(|kept| kept.id == epic.id) {
            Some(kept) => *kept = epic.clone(),
            None => issues.epics.push(epic.clone()),
        }
        issues.lay_out();
        let names = issues.epic_names();
        self.editor
            .update(cx, |editor, cx| editor.set_issue_epics(names, cx));
        cx.notify();
        let issues = &mut self.issues;
        let (Some(store), Some(key)) = (issues.store.clone(), issues.key.clone()) else {
            return;
        };
        issues.turn += 1;
        let turn = issues.turn;
        let saving = cx.background_spawn(async move { store.save_epic(turn, &key, &epic) });
        cx.spawn(async move |this, cx| {
            let result = saving.await;
            this.update(cx, |this, cx| {
                this.issues.error = result
                    .err()
                    .map(|error| format!("An epic could not be kept: {error}"));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Asks whether to remove the epic `id`, and does it if the answer is
    /// yes. Its issues are kept.
    pub fn confirm_remove_epic(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(epic) = self.issues.epic(&id) else {
            return;
        };
        let count = self
            .issues
            .list
            .iter()
            .filter(|issue| issue.epic.as_deref() == Some(id.as_str()))
            .count();
        let detail = match count {
            0 => "It has no tasks.".to_string(),
            1 => "Its task is kept, in no epic.".to_string(),
            count => format!("Its {count} tasks are kept, in no epic."),
        };
        let answer = window.prompt(
            PromptLevel::Warning,
            &format!("Remove the epic “{}”?", epic.name),
            Some(&detail),
            &["Remove", "Cancel"],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if answer.await == Ok(0) {
                this.update(cx, |this, cx| this.remove_epic(&id, cx)).ok();
            }
        })
        .detach();
    }

    /// Forgets the epic `id`, without asking. Its issues (subtasks too)
    /// are kept, in no epic.
    pub fn remove_epic(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.issues.editable() || self.issues.epic(id).is_none() {
            return;
        }
        let issues = &mut self.issues;
        let mut moved = Vec::new();
        for issue in &mut issues.list {
            if issue.epic.as_deref() == Some(id) && issue.move_to(None) {
                moved.push(issue.clone());
            }
        }
        issues.epics.retain(|epic| epic.id != id);
        issues.shut.remove(id);
        if issues.selected_epic.as_deref() == Some(id) {
            issues.selected_epic = None;
        }
        if issues
            .input
            .as_ref()
            .is_some_and(|input| input.purpose.is_of_epic(id))
        {
            issues.input = None;
        }
        issues.list = issues::sorted(std::mem::take(&mut issues.list));
        issues.lay_out();
        let names = issues.epic_names();
        self.editor.update(cx, |editor, cx| {
            editor.set_issue_epics(names, cx);
            editor.sync_issues(&moved, false, cx);
        });
        cx.notify();
        let issues = &mut self.issues;
        let (Some(store), Some(key)) = (issues.store.clone(), issues.key.clone()) else {
            return;
        };
        issues.turn += 1;
        let turn = issues.turn;
        let id = id.to_string();
        // The issues first, out of it; then the epic. The first failure
        // is the one said.
        let removing = cx.background_spawn(async move {
            for issue in &moved {
                store.save(turn, &key, issue)?;
            }
            store.delete_epic(turn, &key, &id)
        });
        cx.spawn(async move |this, cx| {
            let result = removing.await;
            this.update(cx, |this, cx| {
                this.issues.error = result
                    .err()
                    .map(|error| format!("An epic could not be removed: {error}"));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Moves the issue `id` to its next status (open, in progress, done,
    /// closed, open again).
    pub fn advance_issue(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(status) = self.issues.get(id).map(|issue| issue.status.next()) {
            self.set_issue_status(id, status, cx);
        }
    }

    /// Puts the issue `id` in `status`.
    pub fn set_issue_status(&mut self, id: &str, status: Status, cx: &mut Context<Self>) {
        if !self.issues.editable() {
            return;
        }
        let Some(mut issue) = self.issues.get(id).cloned() else {
            return;
        };
        if issue.set_status(status) {
            self.keep_issue(issue, cx);
        }
    }

    /// Gives the issue `id` the description `text` (Markdown, from its
    /// tab). Says whether it has it now: not while the issues are not all
    /// known.
    pub fn describe_issue(&mut self, id: &str, text: &str, cx: &mut Context<Self>) -> bool {
        if !self.issues.editable() {
            return false;
        }
        let Some(mut issue) = self.issues.get(id).cloned() else {
            return false;
        };
        if issue.describe(text) {
            self.keep_issue(issue, cx);
        }
        true
    }

    /// Gives the issue `id` the summary `text` (Markdown, from its tab).
    /// Says whether it has it now: not while the issues are not all known.
    pub fn summarize_issue(&mut self, id: &str, text: &str, cx: &mut Context<Self>) -> bool {
        if !self.issues.editable() {
            return false;
        }
        let Some(mut issue) = self.issues.get(id).cloned() else {
            return false;
        };
        if issue.summarize(text) {
            self.keep_issue(issue, cx);
        }
        true
    }

    /// What the tab of an issue asks.
    pub fn issue_requested(&mut self, request: &IssueRequest, cx: &mut Context<Self>) {
        let (id, part, text, kept) = match request {
            IssueRequest::Advance(id) => return self.advance_issue(id, cx),
            IssueRequest::Open(id) => return self.reveal_issue(id, cx),
            IssueRequest::Chat(id) => return self.chat_from_task(id, cx),
            IssueRequest::Closed(id) => return self.thread_closed(id, cx),
            IssueRequest::DeleteEntry { id, entry } => return self.delete_entry(id, entry, cx),
            IssueRequest::UseBranch(id) => return self.use_current_branch(id, cx),
            IssueRequest::ForgetBranch(id) => return self.forget_branch(id, cx),
            IssueRequest::CreateBranch { id, name } => {
                return self.create_issue_branch(id, name, cx);
            }
            IssueRequest::RemoveLink { id, url } => return self.remove_issue_link(id, url, cx),
            IssueRequest::FindPullRequests(id) => return self.find_pull_requests(id, cx),
            IssueRequest::AddLink { id, url } => {
                let kept = self.add_issue_link(id, url, cx);
                (id, IssuePart::Links, url, kept)
            }
            IssueRequest::AddEntry { id, text } => {
                let kept = self.add_note(id, text, cx);
                (id, IssuePart::Discussion, text, kept)
            }
            IssueRequest::EditEntry { id, entry, text } => {
                let kept = self.edit_entry(id, entry, text, cx);
                (id, IssuePart::Discussion, text, kept)
            }
            IssueRequest::AddSubtask { parent, title } => {
                let kept = self.add_subtask(parent, title, cx);
                (parent, IssuePart::Subtasks, title, kept)
            }
            IssueRequest::Describe { id, text } => {
                let kept = self.describe_issue(id, text, cx);
                (id, IssuePart::Description, text, kept)
            }
            IssueRequest::Summarize { id, text } => {
                let kept = self.summarize_issue(id, text, cx);
                (id, IssuePart::Summary, text, kept)
            }
        };
        self.editor.update(cx, |editor, cx| {
            editor.issue_saved(id, part, text, kept, cx)
        });
    }

    /// Shows the issue `id` in the editor, in a tab of its own, with its
    /// discussion (read if it is not at hand).
    fn open_issue(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(issue) = self.issues.get(id).cloned() {
            let all = self.issues.list.clone();
            self.editor
                .update(cx, |editor, cx| editor.open_issue(issue, &all, cx));
            self.want_thread(id, cx);
        }
    }

    /// The tasks something from a chat can be added to, for its menu: the
    /// task `first` (the one shown in the editor) first if it is there,
    /// then those not over, each top-level task followed by its subtasks
    /// not over; the id, `#12 title` and whether it is a subtask of each.
    /// `None` while the tasks are not known (or nothing is open).
    pub fn task_choices(&self, first: Option<&str>) -> Option<Vec<(String, String, bool)>> {
        let issues = &self.issues;
        if !issues.editable() {
            return None;
        }
        let row = |issue: &Issue, sub: bool| {
            (
                issue.id.clone(),
                format!("#{} {}", issue.number, issue.title),
                sub,
            )
        };
        let mut rows = Vec::new();
        let first = first.and_then(|id| issues.get(id));
        // A task shown first brings its subtasks with it; a subtask
        // shown first comes alone.
        let mut taken: HashSet<&str> = HashSet::new();
        if let Some(issue) = first {
            rows.push(row(issue, false));
            taken.insert(&issue.id);
            if issues.parent_of(issue).is_none() {
                for sub in issues::subtasks_of(&issues.list, &issue.id) {
                    if !sub.status.is_over() {
                        rows.push(row(sub, true));
                        taken.insert(&sub.id);
                    }
                }
            }
        }
        for top in issues::top_level(&issues.list) {
            if top.status.is_over() || taken.contains(top.id.as_str()) {
                continue;
            }
            rows.push(row(top, false));
            for sub in issues::subtasks_of(&issues.list, &top.id) {
                if !sub.status.is_over() && !taken.contains(sub.id.as_str()) {
                    rows.push(row(sub, true));
                }
            }
        }
        Some(rows)
    }

    /// Selects the issue `id`, lists it (a subtask's task opened, the epic
    /// it is in too) and shows it in the editor: what a tab asks
    /// (`IssueRequest::Open`).
    pub fn reveal_issue(&mut self, id: &str, cx: &mut Context<Self>) {
        let issues = &mut self.issues;
        let Some(issue) = issues.get(id).cloned() else {
            return;
        };
        if let Some(parent) = issues.parent_of(&issue).map(|parent| parent.id.clone()) {
            issues.opened.insert(parent);
        }
        if let Some(epic) = &issue.epic {
            issues.shut.remove(epic);
        }
        issues.selected = Some(id.to_string());
        issues.selected_epic = None;
        issues.lay_out();
        if let Some(row) = issues.row_of_issue(id) {
            issues.scroll.scroll_to_item(row, ScrollStrategy::Center);
        }
        self.open_issue(id, cx);
        cx.notify();
    }

    /// A new chat is to be started from the task `id`: the workspace
    /// hands it to the assistant.
    fn chat_from_task(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.issues.get(id).is_some() {
            cx.emit(SidebarEvent::ChatFromTask(id.to_string()));
        }
    }

    /// What the assistant is told of the tasks, by id, while they are
    /// known; `None` while they are not.
    pub fn task_briefs(&self) -> Option<HashMap<String, issues::Brief>> {
        let issues = &self.issues;
        (issues.known && issues.key.is_some()).then(|| {
            issues
                .list
                .iter()
                .map(|issue| (issue.id.clone(), issues::Brief::of(issue)))
                .collect()
        })
    }

    /// Whether [`Self::task_briefs`] gives them.
    pub fn task_briefs_known(&self) -> bool {
        self.issues.known && self.issues.key.is_some()
    }

    /// Counts the times the tasks were laid out again, which moves
    /// whenever they change.
    pub fn issues_revision(&self) -> u64 {
        self.issues.revision
    }

    /// The tasks some chat is linked to, as the assistant says them: drawn
    /// again only when that changed.
    pub fn set_tasks_with_chats(&mut self, tasks: HashSet<String>, cx: &mut Context<Self>) {
        if self.issues.with_chats != tasks {
            self.issues.with_chats = tasks;
            cx.notify();
        }
    }

    /// Puts `issue` in the list in place of the one with its id, or as a
    /// new one, and keeps it on a background thread. A tab that shows it
    /// shows it so.
    fn keep_issue(&mut self, issue: Issue, cx: &mut Context<Self>) {
        self.keep_issues(vec![issue], cx);
    }

    /// Puts each of `changed` in the list in place of the one with its id,
    /// or as a new one, and keeps them on one background task. The tabs
    /// that show them, or their tasks or subtasks, show them so.
    fn keep_issues(&mut self, changed: Vec<Issue>, cx: &mut Context<Self>) {
        if changed.is_empty() {
            return;
        }
        self.editor
            .update(cx, |editor, cx| editor.sync_issues(&changed, false, cx));
        let issues = &mut self.issues;
        let mut list = std::mem::take(&mut issues.list);
        for issue in &changed {
            match list.iter_mut().find(|kept| kept.id == issue.id) {
                Some(kept) => *kept = issue.clone(),
                None => list.push(issue.clone()),
            }
        }
        issues.list = issues::sorted(list);
        issues.lay_out();
        cx.notify();
        let (Some(store), Some(key)) = (issues.store.clone(), issues.key.clone()) else {
            return;
        };
        issues.turn += 1;
        let turn = issues.turn;
        // The first failure is the one said.
        let saving = cx.background_spawn(async move {
            for issue in &changed {
                store.save(turn, &key, issue)?;
            }
            Ok::<(), std::io::Error>(())
        });
        cx.spawn(async move |this, cx| {
            let result = saving.await;
            this.update(cx, |this, cx| {
                this.issues.error = result
                    .err()
                    .map(|error| format!("A task could not be kept: {error}"));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Asks whether to delete the issue `id`, and does it if the answer is
    /// yes.
    pub fn confirm_delete_issue(
        &mut self,
        id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((question, detail)) = self.delete_question(&id) else {
            return;
        };
        let answer = window.prompt(
            PromptLevel::Warning,
            &question,
            Some(&detail),
            &["Delete", "Cancel"],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if answer.await == Ok(0) {
                this.update(cx, |this, cx| this.delete_issue(&id, cx)).ok();
            }
        })
        .detach();
    }

    /// Forgets the issue `id`, and its subtasks, without asking.
    pub fn delete_issue(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.issues.editable() {
            return;
        }
        let issues = &mut self.issues;
        if issues.get(id).is_none() {
            return;
        }
        let ids = issues::with_subtasks(&issues.list, id);
        issues.list.retain(|issue| !ids.contains(&issue.id));
        // Their discussions go with them (`Store::delete`).
        issues.threads.retain(|id, _| !ids.contains(id));
        issues.opened.remove(id);
        issues.lay_out();
        if issues
            .selected
            .as_ref()
            .is_some_and(|selected| ids.contains(selected))
        {
            issues.selected = None;
        }
        if matches!(&issues.input, Some(IssueInput { purpose: IssueFor::Rename(of) | IssueFor::NewSubtask(of), .. }) if ids.contains(of))
        {
            issues.input = None;
        }
        // Their tabs close, and what was typed in them goes.
        let list = issues.list.clone();
        self.editor
            .update(cx, |editor, cx| editor.sync_issues(&list, true, cx));
        let issues = &mut self.issues;
        cx.notify();
        let (Some(store), Some(key)) = (issues.store.clone(), issues.key.clone()) else {
            return;
        };
        // The subtasks first: a failure leaves the task with what is left.
        let deleting = cx.background_spawn(async move {
            for id in ids.iter().rev() {
                store.delete(&key, id)?;
            }
            Ok::<(), std::io::Error>(())
        });
        cx.spawn(async move |this, cx| {
            let result = deleting.await;
            this.update(cx, |this, cx| {
                this.issues.error = result
                    .err()
                    .map(|error| format!("A task could not be deleted: {error}"));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Selects the issue `id`, and shows it in the editor.
    pub fn select_issue(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        // The keyboard now belongs to the list, not to the text.
        window.blur(cx);
        self.issues.selected = Some(id.to_string());
        self.issues.selected_epic = None;
        self.open_issue(id, cx);
        cx.notify();
    }

    /// Opens the context menu for the issue `id`: its statuses, the epics
    /// it can be moved to (the first `MOST_MOVES` listed, but its own) and
    /// no epic if it is in one, Rename and Delete.
    fn open_issue_menu(&mut self, id: &str, position: Point<Pixels>, cx: &mut Context<Self>) {
        if !self.issues.editable() {
            return;
        }
        let Some(issue) = self.issues.get(id) else {
            return;
        };
        // A subtask goes where its task goes, and has none of its own:
        // its statuses, Rename and Delete.
        if self.issues.parent_of(issue).is_some() {
            let mut items: Vec<Option<TreeCommand>> = Status::ALL
                .iter()
                .map(|status| Some(TreeCommand::IssueStatus(*status)))
                .collect();
            // New Chat from Task last, so the items above stay put.
            items.extend([
                None,
                Some(TreeCommand::Rename),
                Some(TreeCommand::Delete),
                None,
                Some(TreeCommand::ChatFromTask),
            ]);
            self.issues.selected = Some(id.to_string());
            self.issues.selected_epic = None;
            self.context_menu = Some(ContextMenu {
                position,
                issue: Some(id.to_string()),
                items,
                ..ContextMenu::default()
            });
            cx.notify();
            return;
        }
        let own = issue.epic.clone();
        let epics: Vec<(String, String)> = self
            .issues
            .shown_epics()
            .into_iter()
            .filter(|(epic, _)| Some(epic) != own.as_ref())
            .take(MOST_MOVES)
            .collect();
        let in_one = own.is_some_and(|own| self.issues.epic(&own).is_some());
        self.issues.selected = Some(id.to_string());
        self.issues.selected_epic = None;
        let mut items: Vec<Option<TreeCommand>> = Status::ALL
            .iter()
            .map(|status| Some(TreeCommand::IssueStatus(*status)))
            .collect();
        if !epics.is_empty() || in_one {
            items.push(None);
            items.extend((0..epics.len()).map(|index| Some(TreeCommand::MoveToEpic(index))));
            if in_one {
                items.push(Some(TreeCommand::MoveToNoEpic));
            }
        }
        // New Subtask and New Chat from Task last, so that the items above
        // stay where they were.
        items.extend([
            None,
            Some(TreeCommand::Rename),
            Some(TreeCommand::Delete),
            None,
            Some(TreeCommand::NewSubtask),
            Some(TreeCommand::ChatFromTask),
        ]);
        self.context_menu = Some(ContextMenu {
            position,
            issue: Some(id.to_string()),
            epics,
            items,
            ..ContextMenu::default()
        });
        cx.notify();
    }

    /// Opens the context menu for the epic `id`: New Task, Rename,
    /// Archive or Unarchive, Remove.
    fn open_epic_menu(&mut self, id: &str, position: Point<Pixels>, cx: &mut Context<Self>) {
        if !self.issues.editable() {
            return;
        }
        let Some(epic) = self.issues.epic(id) else {
            return;
        };
        let archive = if epic.archived {
            TreeCommand::UnarchiveEpic
        } else {
            TreeCommand::ArchiveEpic
        };
        self.issues.selected_epic = Some(id.to_string());
        self.issues.selected = None;
        self.context_menu = Some(ContextMenu {
            position,
            epic: Some(id.to_string()),
            items: vec![
                Some(TreeCommand::NewTaskInEpic),
                Some(TreeCommand::Rename),
                None,
                Some(archive),
                Some(TreeCommand::RemoveEpic),
            ],
            ..ContextMenu::default()
        });
        cx.notify();
    }

    /// Opens the menu of how the epics are ordered, and whether the
    /// archived are shown, the choices ticked.
    fn open_sort_menu(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        if self.issues.key.is_none() {
            return;
        }
        let sorts = [
            (SortBy::Name, false),
            (SortBy::Name, true),
            (SortBy::Date, false),
            (SortBy::Date, true),
        ]
        .map(|(by, descending)| TreeCommand::SortEpics(EpicSort { by, descending }));
        let mut items: Vec<Option<TreeCommand>> = sorts.iter().copied().map(Some).collect();
        items.extend([None, Some(TreeCommand::ShowArchived)]);
        let mut ticked = vec![TreeCommand::SortEpics(self.issues.sort)];
        if self.issues.show_archived {
            ticked.push(TreeCommand::ShowArchived);
        }
        self.context_menu = Some(ContextMenu {
            position,
            ticked,
            items,
            ..ContextMenu::default()
        });
        cx.notify();
    }

    /// Does what the item `command` of the menu of the order says.
    pub fn order_epics(&mut self, command: TreeCommand, cx: &mut Context<Self>) {
        match command {
            TreeCommand::SortEpics(sort) => self.sort_epics(sort, cx),
            TreeCommand::ShowArchived => {
                let shown = !self.issues.show_archived;
                self.show_archived_epics(shown, cx)
            }
            _ => {}
        }
    }

    /// Does what the context menu item `command` says to the issue `id`;
    /// `epics` are those the menu offered to move it to.
    pub fn run_issue_command(
        &mut self,
        command: TreeCommand,
        id: String,
        epics: &[(String, String)],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match command {
            TreeCommand::IssueStatus(status) => self.set_issue_status(&id, status, cx),
            TreeCommand::MoveToEpic(index) => {
                if let Some((epic, _)) = epics.get(index) {
                    self.move_issue(&id, Some(epic), cx)
                }
            }
            TreeCommand::MoveToNoEpic => self.move_issue(&id, None, cx),
            TreeCommand::Rename => self.rename_issue(&id, window, cx),
            TreeCommand::Delete => self.confirm_delete_issue(id, window, cx),
            TreeCommand::NewSubtask
                if self.issues.get(&id).is_some() && !self.issues.is_subtask(&id) =>
            {
                self.ask_for_title(IssueFor::NewSubtask(id), "", window, cx)
            }
            TreeCommand::ChatFromTask => self.chat_from_task(&id, cx),
            _ => {}
        }
    }

    /// Does what the context menu item `command` says to the epic `id`.
    pub fn run_epic_command(
        &mut self,
        command: TreeCommand,
        id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match command {
            TreeCommand::NewTaskInEpic => {
                if self.issues.epic(&id).is_some() {
                    self.ask_for_title(IssueFor::New(Some(id)), "", window, cx)
                }
            }
            TreeCommand::Rename => self.rename_epic(&id, window, cx),
            TreeCommand::ArchiveEpic => self.set_epic_archived(&id, true, cx),
            TreeCommand::UnarchiveEpic => self.set_epic_archived(&id, false, cx),
            TreeCommand::RemoveEpic => self.confirm_remove_epic(id, window, cx),
            _ => {}
        }
    }

    /// The view: its header with the order of the epics, New epic and +,
    /// the field while a title is typed, and the tree.
    pub(crate) fn render_issues(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let theme = theme();
        let issues = &self.issues;
        let can_add = issues.editable();
        let header_button = |id: &'static str, picture: &'static str| {
            div()
                .id(id)
                .size(px(TREE_BUTTON_SIZE))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded_sm()
                .map(|button| {
                    if can_add {
                        button
                            .cursor_pointer()
                            .hover(|style| style.bg(theme.selected))
                            .child(icon(picture, theme.text))
                    } else {
                        button.child(icon(picture, theme.text_muted))
                    }
                })
        };
        // On the click, not the press: the press is what closes a field
        // that is open, and these open the next one.
        let new_epic = header_button("new-epic", NEW_EPIC)
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.new_epic(window, cx)));
        let add = header_button("new-issue", PLUS)
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.new_issue(window, cx)));
        let sort_label = match (issues.sort.by, issues.sort.descending) {
            (SortBy::Name, false) => "A→Z",
            (SortBy::Name, true) => "Z→A",
            (SortBy::Date, false) => "Oldest",
            (SortBy::Date, true) => "Newest",
        };
        let can_sort = issues.key.is_some();
        let sort = div()
            .id("epic-sort")
            .w(px(ISSUES_SORT_WIDTH))
            .h(px(TREE_BUTTON_SIZE))
            .mr(px(ISSUES_SORT_GAP))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .gap_1()
            .rounded_sm()
            .when(can_sort, |button| {
                button
                    .cursor_pointer()
                    .hover(|style| style.bg(theme.selected))
            })
            .on_click(cx.listener(|this, event: &ClickEvent, _, cx| {
                this.open_sort_menu(event.position(), cx)
            }))
            .child(SharedString::from(sort_label))
            .child(icon(CHEVRON_DOWN, theme.text_muted));
        // The switch over it says Tasks: this row has only its buttons.
        let header = div()
            .h(px(TASKS_HEADER_HEIGHT))
            .flex_none()
            .pl_3()
            .pr(px(TREE_BUTTONS_RIGHT))
            .flex()
            .items_center()
            .text_size(sessions_text(11.))
            .text_color(theme.text_muted)
            .child(div().flex_1())
            // Where `layout::issues_sort_center`, `issues_new_epic_center`
            // and `issues_add_center` say they are.
            .child(sort)
            .child(new_epic)
            .child(add);
        let view = div().flex_1().min_h_0().flex().flex_col().child(header);
        let note = |text: &'static str| div().p_4().text_color(theme.text_muted).child(text);
        if issues.key.is_none() {
            return view.child(note("Open a folder to keep tasks."));
        }
        let view = view
            .children(
                issues
                    .input
                    .as_ref()
                    .map(|input| self.render_issue_input(input, window, cx)),
            )
            .children(issues.error.as_ref().map(|error| {
                div()
                    .px_3()
                    .pb_1()
                    .text_size(sessions_text(11.))
                    .text_color(theme.error)
                    .child(SharedString::from(error.clone()))
            }));
        if issues.rows.is_empty() {
            return view.child(note(match (issues.known, issues.list.is_empty()) {
                (false, _) => "Reading tasks…",
                (true, true) if issues.epics.is_empty() => "No tasks yet.",
                (true, _) => "Every task is in an archived epic.",
            }));
        }
        view.child(
            // Only the rows that are scrolled into view are built.
            uniform_list(
                "issues",
                issues.rows.len(),
                cx.processor(|this, range: std::ops::Range<usize>, _window, cx| {
                    let rows = &this.issues.rows;
                    let range = range.start.min(rows.len())..range.end.min(rows.len());
                    range
                        .map(|index| match &rows[index] {
                            IssueRow::Epic {
                                id,
                                name,
                                archived,
                                over,
                                total,
                            } => this.render_epic_row(
                                index,
                                id,
                                name,
                                *archived,
                                (*over, *total),
                                cx,
                            ),
                            IssueRow::NoEpic => this.render_no_epic_row(index, cx),
                            IssueRow::Task {
                                id,
                                nested,
                                over,
                                total,
                            } => match this.issues.get(id) {
                                Some(issue) => this.render_issue_row(
                                    index,
                                    issue,
                                    IssueDepth::Task {
                                        nested: *nested,
                                        over: *over,
                                        total: *total,
                                    },
                                    cx,
                                ),
                                None => div().id(index),
                            },
                            IssueRow::Subtask { id, nested } => match this.issues.get(id) {
                                Some(issue) => this.render_issue_row(
                                    index,
                                    issue,
                                    IssueDepth::Subtask { nested: *nested },
                                    cx,
                                ),
                                None => div().id(index),
                            },
                        })
                        .collect()
                }),
            )
            .track_scroll(&issues.scroll)
            .flex_1(),
        )
    }

    /// The row of an epic: a chevron, its name, and how many of its tasks
    /// are over of how many. A click opens or shuts it, a right click
    /// opens its menu, and a task dropped on it goes into it.
    fn render_epic_row(
        &self,
        index: usize,
        id: &str,
        name: &str,
        archived: bool,
        (over, total): (usize, usize),
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = theme();
        let selected = self.issues.selected_epic.as_deref() == Some(id);
        let open = !self.issues.shut.contains(id);
        let (click, menu, drop) = (id.to_string(), id.to_string(), id.to_string());
        let mut label = name.to_string();
        if archived {
            label.push_str(" (archived)");
        }
        div()
            .id(index)
            .h(px(issue_row_height()))
            .w_full()
            .pl(px(ISSUE_MARK_LEFT))
            .pr_2()
            .flex()
            .items_center()
            .gap_1()
            .cursor_pointer()
            .when(selected, |row| row.bg(theme.selected))
            .when(!selected, |row| row.hover(|style| style.bg(theme.hover)))
            .when(archived, |row| row.text_color(theme.text_muted))
            .drag_over::<DraggedTask>(|style, _, _, _| style.bg(theme.hover))
            .on_drop(cx.listener(move |this, dragged: &DraggedTask, _, cx| {
                this.move_issue(&dragged.id, Some(&drop), cx)
            }))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.click_epic(&click, window, cx)
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    this.open_epic_menu(&menu, event.position, cx);
                    cx.stop_propagation();
                }),
            )
            .child(
                div()
                    .w(px(ISSUE_MARK_WIDTH))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon(
                        if open { CHEVRON_DOWN } else { CHEVRON_RIGHT },
                        theme.text_muted,
                    )),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(SharedString::from(label)),
            )
            .children((total > 0).then(|| {
                div()
                    .flex_none()
                    .text_size(sessions_text(11.))
                    .text_color(theme.text_muted)
                    .child(SharedString::from(format!("{over}/{total}")))
            }))
    }

    /// The heading of the tasks in no epic. A click selects nothing, so
    /// that + makes a task in none; a task dropped on it goes into none.
    fn render_no_epic_row(&self, index: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = theme();
        div()
            .id(index)
            .h(px(issue_row_height()))
            .w_full()
            .pl(px(ISSUE_MARK_LEFT))
            .pr_2()
            .flex()
            .items_center()
            // Where the names of the epics start.
            .gap_1()
            .child(div().w(px(ISSUE_MARK_WIDTH)).flex_none())
            .text_color(theme.text_muted)
            .drag_over::<DraggedTask>(|style, _, _, _| style.bg(theme.hover))
            .on_drop(cx.listener(|this, dragged: &DraggedTask, _, cx| {
                this.move_issue(&dragged.id, None, cx)
            }))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                window.blur(cx);
                this.issues.selected = None;
                this.issues.selected_epic = None;
                cx.notify();
            }))
            .child("No epic")
    }

    /// The row of a task or a subtask: its status mark (a click moves it
    /// on), number and title; a task with subtasks has, at its right, how
    /// many are over of how many and a chevron, a click on which lists
    /// them under it or folds them away. A task is dragged onto an epic;
    /// a subtask is not.
    fn render_issue_row(
        &self,
        index: usize,
        issue: &Issue,
        depth: IssueDepth,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = theme();
        let selected = self.issues.selected.as_deref() == Some(issue.id.as_str());
        // Muted when over, or in an epic that is archived.
        let over = issue.status.is_over()
            || issue
                .epic
                .as_deref()
                .and_then(|epic| self.issues.epic(epic))
                .is_some_and(|epic| epic.archived);
        let id = issue.id.clone();
        let mark_id = issue.id.clone();
        let menu_id = issue.id.clone();
        let dragged = DraggedTask {
            id: issue.id.clone(),
            label: format!("#{} {}", issue.number, issue.title).into(),
        };
        let (nested, subtask) = match depth {
            IssueDepth::Task { nested, .. } => (nested, false),
            IssueDepth::Subtask { nested } => (nested, true),
        };
        let indent = match (nested, subtask) {
            (false, false) => 0.,
            (true, true) => 2. * ISSUE_INDENT,
            _ => ISSUE_INDENT,
        };
        let fold = match depth {
            IssueDepth::Task { over, total, .. } if total > 0 => {
                let open = self.issues.opened.contains(&issue.id);
                let id = issue.id.clone();
                Some(
                    // Where `layout::issue_fold_center_x` says its chevron is.
                    div()
                        .id(("issue-fold", index))
                        .h_full()
                        .flex_none()
                        .flex()
                        .items_center()
                        .pl_1()
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.toggle_issue_subtasks(&id, cx);
                            // Not also the row's.
                            cx.stop_propagation();
                        }))
                        .child(
                            div()
                                .text_size(sessions_text(11.))
                                .text_color(theme.text_muted)
                                .child(SharedString::from(format!("{over}/{total}"))),
                        )
                        .child(
                            div()
                                .w(px(ISSUE_MARK_WIDTH))
                                .flex_none()
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(icon(
                                    if open { CHEVRON_DOWN } else { CHEVRON_RIGHT },
                                    theme.text_muted,
                                )),
                        ),
                )
            }
            _ => None,
        };
        div()
            .id(index)
            .h(px(issue_row_height()))
            .w_full()
            .pl(px(ISSUE_MARK_LEFT + indent))
            // Onto an epic's row, to move it there; a subtask goes with
            // its task.
            .when(!subtask, |row| {
                row.on_drag(dragged, |dragged, _, _, cx| {
                    cx.new(|_| DraggedPreview(dragged.label.clone()))
                })
            })
            .pr(px(ISSUE_FOLD_RIGHT))
            .flex()
            .items_center()
            .gap_1()
            .when(selected, |row| row.bg(theme.selected))
            .when(!selected, |row| row.hover(|style| style.bg(theme.hover)))
            .when(over, |row| row.text_color(theme.text_muted))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.select_issue(&id, window, cx)
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    this.open_issue_menu(&menu_id, event.position, cx);
                    cx.stop_propagation();
                }),
            )
            .child(
                // Where `layout::issue_mark_center_x` says it is.
                div()
                    .id(("issue-mark", index))
                    .w(px(ISSUE_MARK_WIDTH))
                    .h_full()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.advance_issue(&mark_id, cx);
                        // Not also the row's.
                        cx.stop_propagation();
                    }))
                    .child(status_mark(issue.status)),
            )
            .child(
                div()
                    .flex_none()
                    .text_color(theme.text_muted)
                    .child(SharedString::from(format!("#{}", issue.number))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(SharedString::from(issue.title.clone())),
            )
            // A task some chat was started from.
            .when(self.issues.with_chats.contains(&issue.id), |row| {
                row.child(icon(CHAT, theme.text_muted).size(px(12.)))
            })
            // The task whose branch is checked out: the one being worked
            // on.
            .when(self.on_branch_of(issue), |row| {
                row.child(icon(SOURCE_CONTROL, theme.accent).size(px(12.)))
            })
            .children(fold)
    }

    /// Whether `issue` has a branch, and it is the one the repository of
    /// the first folder has checked out.
    fn on_branch_of(&self, issue: &Issue) -> bool {
        issue
            .branch
            .as_deref()
            .is_some_and(|branch| self.current_branch() == Some(branch))
    }

    /// The field for typing a title, over the list.
    fn render_issue_input(
        &self,
        input: &IssueInput,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = theme();
        let epic_name = |id: &str| self.issues.epic(id).map(|epic| epic.name.clone());
        let label: SharedString = match &input.purpose {
            IssueFor::New(epic) => match epic.as_deref().and_then(epic_name) {
                Some(name) => format!("New task in “{name}”").into(),
                None => "New task".into(),
            },
            IssueFor::Rename(id) => match self.issues.get(id) {
                Some(issue) => format!("Rename #{}", issue.number).into(),
                None => "Rename".into(),
            },
            IssueFor::NewEpic => "New epic".into(),
            IssueFor::RenameEpic(id) => match epic_name(id) {
                Some(name) => format!("Rename the epic “{name}”").into(),
                None => "Rename the epic".into(),
            },
            IssueFor::NewSubtask(parent) => match self.issues.get(parent) {
                Some(issue) => format!("New subtask of #{}", issue.number).into(),
                None => "New subtask".into(),
            },
        };
        let focused = self.issues.focus.is_focused(window);
        let (before, after) = input.field.around_caret();
        div()
            .flex_none()
            .px_3()
            .pb_2()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .truncate()
                    .text_size(sessions_text(11.))
                    .text_color(theme.text_muted)
                    .child(label),
            )
            .child(
                div()
                    .id("issue-input")
                    .track_focus(&self.issues.focus)
                    .key_context("IssueInput")
                    .on_key_down(cx.listener(Self::issue_key_down))
                    .on_action(cx.listener(|this, _: &Paste, _, cx| this.paste_into_issue(cx)))
                    // What would act on the file beside it does nothing
                    // here, from the keys or the menus.
                    .on_action(|_: &Undo, _, _| {})
                    .on_action(|_: &Redo, _, _| {})
                    .on_action(|_: &Cut, _, _| {})
                    .on_action(|_: &Copy, _, _| {})
                    .on_action(|_: &SelectAll, _, _| {})
                    .on_action(|_: &Find, _, _| {})
                    .on_action(|_: &Replace, _, _| {})
                    .on_action(|_: &FindNext, _, _| {})
                    .on_action(|_: &FindPrevious, _, _| {})
                    .on_action(|_: &GoToDefinition, _, _| {})
                    .on_action(|_: &GoToImplementations, _, _| {})
                    .on_action(|_: &GoToReferences, _, _| {})
                    .on_action(|_: &CloseFile, _, _| {})
                    // A click anywhere else gives up on the title.
                    .on_mouse_down_out(cx.listener(|this, _: &MouseDownEvent, _, cx| {
                        this.issues.input = None;
                        cx.notify();
                    }))
                    .h(px(sessions_height(24.)))
                    .px_1()
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .bg(theme.background)
                    .border_1()
                    .border_color(theme.accent)
                    .rounded_sm()
                    .child(
                        div()
                            .flex_none()
                            .whitespace_nowrap()
                            .child(SharedString::from(before.to_string())),
                    )
                    .children(focused.then(|| {
                        div()
                            .flex_none()
                            .w(px(1.))
                            .h(px(sessions_height(14.)))
                            .bg(theme.text)
                    }))
                    .child(
                        div()
                            .flex_none()
                            .whitespace_nowrap()
                            .child(SharedString::from(after.to_string())),
                    ),
            )
            .child(
                div()
                    .text_size(sessions_text(11.))
                    .text_color(theme.text_muted)
                    .child("Enter to confirm, Esc to cancel"),
            )
    }
}

/// The mark of a status at the left of its row: a ring for open, a ring
/// with a dot for in progress, a disc for done and for closed, each in a
/// colour of its own.
pub(crate) fn status_mark(status: Status) -> Div {
    let theme = theme();
    let size = px(10.);
    let ring = |color| {
        div()
            .size(size)
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .border_2()
            .border_color(color)
    };
    let disc = |color| div().size(size).flex_none().rounded_full().bg(color);
    match status {
        Status::Open => ring(theme.accent),
        Status::InProgress => {
            ring(theme.warning).child(div().size(px(4.)).rounded_full().bg(theme.warning))
        }
        Status::Done => disc(theme.working),
        Status::Closed => disc(theme.idle),
    }
}
