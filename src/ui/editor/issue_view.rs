//! A task of the tracker (an issue, in the code) in a tab: its number,
//! title, status and when it was last changed in a head (and how its
//! subtasks stand, or, of a subtask, a link to its task); under it its
//! summary, its subtasks, its branch and links (`issue_links`), and its
//! description, folded away under its heading until that is clicked. Each is drawn as Markdown, or, while it
//! is edited, is the Markdown itself in a field of several lines under its
//! heading.
//!
//! Last is its discussion (tasks and subtasks alike): a heading,
//! DISCUSSION, with how many entries and Add note, then an item for each
//! entry, oldest first: who wrote it, its kind (a note, a finding, a
//! review) and when, with Edit (the user's own notes) and Delete, which
//! asks on the entry's head, under the mouse; then its text. A note is
//! added in a field under the heading and edited in one in its own item.
//! The discussion is the sidebar's (`issues_view/threads.rs`), pushed as
//! a copy (`set_issue_thread`); nothing is added to one being read or
//! that can't be read.
//!
//! The subtasks are a heading, SUBTASKS, with how they stand in words and
//! Add, which opens a field of one line for a new one's title (key context
//! `SubtaskTitle`: Enter adds it, through the sidebar), and a row for each:
//! its mark (a click moves it on), number, title and status. A click on a
//! row shows the subtask's summary and description under it, with Open,
//! which shows it in a tab of its own; another puts them away. Which are
//! shown is each tab's, not remembered. A subtask's tab has no subtasks.
//!
//! The tasks are the sidebar's (`issues_view`): it keeps them, and tells
//! the editor what they are whenever they change (`open_issue`,
//! `sync_issues`, `close_issues`); a tab's copy holds its subtasks and, of
//! a subtask, its task too, each put in, changed or taken out as the
//! sidebar says (`IssueDoc::take_relatives`). The tab holds a copy, named by the
//! task's id, which it never changes itself: a click on its status, or a
//! summary or description saved, is asked of the sidebar (`IssueRequest`,
//! which the sidebar hears), and comes back as a new copy. One deleted
//! closes its tabs, and so does leaving what is open.
//!
//! Such a tab is a view (`views`), drawn by the preview's means: a
//! [`Preview`](super::preview) whose source is the task, so that its texts
//! are prepared off the UI thread, drawn zoomed in one `list` that scrolls
//! them together, selected and copied as a preview's are. The headings of
//! the summary and the description are items of that list, and so is the
//! field one of them is edited in (under its heading, the items of what it
//! says drawing nothing meanwhile). Only one is edited at a time: the
//! other's Edit is greyed. Its body has the key context `Issue`; the
//! field, a [`TextBox`] of each tab's own, `IssueText`. While a field is
//! open, Save keeps it and Close File leaves the tab open, wherever the
//! keyboard is (`save_issue_in_active`, `keeps_issue_draft`). It is not
//! remembered with the workspace.

use std::{cell::RefCell, collections::HashMap, rc::Rc};

use gpui::{
    AnyElement, App, Bounds, ClickEvent, Context, Div, Entity, EntityInputHandler, EventEmitter,
    FontWeight, MouseButton, MouseDownEvent, Pixels, SharedString, Stateful, Window, canvas, div,
    prelude::*, px,
};

use super::{
    Editor, FileId, PaneId, Tab,
    display::CODE_FONT,
    preview::{DiscussionTexts, EntryItem, Kind, Preview, Source, SubtaskItem},
};
use crate::{
    app::actions::{CancelEdit, ConfirmEdit, Save},
    model::{
        chats,
        issues::{self, Entry, EntryKind, Issue, Progress, Thread},
        pull_requests,
    },
    ui::{
        icons::{CHEVRON_DOWN, CHEVRON_RIGHT, icon},
        issues_view::status_mark,
        markdown_view::{self, Drawing},
        text_box::TextBox,
        theme::theme,
        zoom::scaled,
    },
};

/// A part of a task that is shown under a heading of its own, and edited
/// there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IssuePart {
    Summary,
    Description,
    /// The subtasks of a task: its heading has Add, and the field a new
    /// one's title is typed in.
    Subtasks,
    /// The discussion of a task: its heading has Add note, and the field
    /// a note is typed in; a note of the user's is edited in a field in
    /// its own item (`IssueEdit::entry`).
    Discussion,
    /// Its branch and its links (`issue_links`): the heading has Add link,
    /// and the field of one line an address is typed in.
    Links,
}

impl IssuePart {
    /// Its heading, as it is drawn.
    fn heading(self) -> &'static str {
        match self {
            IssuePart::Summary => "SUMMARY",
            IssuePart::Description => "DESCRIPTION",
            IssuePart::Subtasks => "SUBTASKS",
            IssuePart::Discussion => "DISCUSSION",
            IssuePart::Links => "BRANCH & LINKS",
        }
    }

    /// The names of its buttons where they were painted: Edit, Save,
    /// Cancel.
    fn spots(self) -> [&'static str; 3] {
        match self {
            IssuePart::Summary => ["summary-edit", "summary-save", "summary-cancel"],
            IssuePart::Description => {
                ["description-edit", "description-save", "description-cancel"]
            }
            IssuePart::Subtasks => ["subtasks-add", "subtasks-confirm", "subtasks-cancel"],
            IssuePart::Discussion => ["discussion-add", "discussion-save", "discussion-cancel"],
            IssuePart::Links => ["link-add", "link-confirm", "link-cancel"],
        }
    }

    /// What its buttons say: Edit and Save, or Add and Add for the
    /// subtasks.
    fn labels(self) -> (&'static str, &'static str) {
        match self {
            IssuePart::Subtasks => ("Add", "Add"),
            IssuePart::Discussion => ("Add note", "Save"),
            IssuePart::Links => ("Add link", "Add"),
            _ => ("Edit", "Save"),
        }
    }

    /// What its field says while it is empty.
    fn hint(self) -> &'static str {
        match self {
            IssuePart::Summary => "Sum the task up in Markdown…",
            IssuePart::Description => "Describe the task in Markdown…",
            IssuePart::Subtasks => "Title of the new subtask…",
            IssuePart::Discussion => "Write a note in Markdown…",
            IssuePart::Links => "https://… a pull request, or any page",
        }
    }

    /// Whether its field is of one line, where Enter adds what is typed
    /// (key context `SubtaskTitle`): a title, an address.
    fn one_line(self) -> bool {
        matches!(self, IssuePart::Subtasks | IssuePart::Links)
    }
}

/// What the tab of a task asks of whoever keeps the tasks.
pub enum IssueRequest {
    /// Move the task with this id to its next status.
    Advance(String),
    /// Start a new chat from the task with this id (Chat in the head).
    Chat(String),
    /// Give the task `id` the description `text`; answered with
    /// [`Editor::issue_saved`].
    Describe { id: String, text: String },
    /// Give the task `id` the summary `text`; answered with
    /// [`Editor::issue_saved`].
    Summarize { id: String, text: String },
    /// Make a subtask of the task `parent` titled `title` (as it was
    /// typed); answered with [`Editor::issue_saved`], of the part
    /// `Subtasks`.
    AddSubtask { parent: String, title: String },
    /// Show the task with this id in a tab: a subtask's Open, or the link
    /// to a subtask's task.
    Open(String),
    /// Add a note saying `text` to the discussion of the task `id`;
    /// answered with [`Editor::issue_saved`], of the part `Discussion`.
    AddEntry { id: String, text: String },
    /// Give the entry `entry` of the discussion of the task `id` the text
    /// `text`; answered as `AddEntry` is.
    EditEntry {
        id: String,
        entry: String,
        text: String,
    },
    /// Take the entry `entry` out of the discussion of the task `id`.
    DeleteEntry { id: String, entry: String },
    /// The last tab of the task with this id closed: its discussion need
    /// not be kept at hand.
    Closed(String),
    /// Give the task with this id the branch the repository of the first
    /// folder has checked out, by name; git is not asked to do anything.
    UseBranch(String),
    /// Make the branch `name` in the repository of the first folder and
    /// switch to it (`git::create_branch`, as asked on the tab), then give
    /// it to the task `id`.
    CreateBranch { id: String, name: String },
    /// The task with this id has no branch any more; the branch itself is
    /// left as it is.
    ForgetBranch(String),
    /// Link the task `id` to `url` (as it was typed); answered with
    /// [`Editor::issue_saved`], of the part `Links`.
    AddLink { id: String, url: String },
    /// Take the link to `url` away from the task `id`.
    RemoveLink { id: String, url: String },
    /// Find the pull requests of the branch of the task with this id
    /// (`gh`), and link those not linked.
    FindPullRequests(String),
}

/// A task's discussion, as the sidebar last said it.
#[derive(Debug, Clone, PartialEq)]
pub enum Discussion {
    /// Being read: nothing can be added yet.
    Reading,
    Known(Thread),
    /// It could not be read: nothing is changed, so its file is left as
    /// it is.
    Unreadable,
}

impl Discussion {
    /// Its entries, none while it is not known.
    pub(super) fn entries(&self) -> &[Entry] {
        match self {
            Discussion::Known(thread) => &thread.entries,
            _ => &[],
        }
    }

    /// What its items are made of.
    pub(super) fn texts(&self) -> DiscussionTexts {
        match self {
            Discussion::Reading => DiscussionTexts::Reading,
            Discussion::Unreadable => DiscussionTexts::Unreadable,
            Discussion::Known(thread) => DiscussionTexts::Entries(
                thread
                    .entries
                    .iter()
                    .map(|entry| (entry.id.clone(), entry.text.clone()))
                    .collect(),
            ),
        }
    }

    /// What its items stand for: a change of it makes them again.
    fn made_of(&self) -> (u8, Vec<(&str, &str)>) {
        let state = match self {
            Discussion::Reading => 0,
            Discussion::Known(_) => 1,
            Discussion::Unreadable => 2,
        };
        let texts = self
            .entries()
            .iter()
            .map(|entry| (entry.id.as_str(), entry.text.as_str()))
            .collect();
        (state, texts)
    }
}

/// Who wrote an entry, as its head says it: "You" for the user's own.
fn author_label(entry: &Entry) -> &str {
    if entry.author == "you" {
        "You"
    } else {
        &entry.author
    }
}

impl EventEmitter<IssueRequest> for Editor {}

/// The task a preview shows, as the sidebar last said it.
pub(super) struct IssueDoc {
    pub(super) issue: Issue,
    /// Its subtasks, in the order added; none for a subtask.
    pub(super) subtasks: Vec<Issue>,
    /// Of a subtask: the task it is a subtask of, if it is there.
    pub(super) parent: Option<Issue>,
    /// Its discussion, as the sidebar last said it.
    pub(super) thread: Discussion,
    /// Why its branch could not be made, as git said it: under the head.
    pub(super) branch_error: Option<String>,
    /// What the last Find pull requests came to (`1 added`, or what `gh`
    /// said), under its button, and whether that is a failure.
    pub(super) links_note: Option<(String, bool)>,
    /// Its pull requests are being found right now.
    pub(super) finding: bool,
    /// Counts the changes of what its items are made of (its summary and
    /// description, which subtasks it has and theirs), for the preview
    /// to tell when to make it again.
    pub(super) revision: u64,
}

impl IssueDoc {
    fn new(issue: Issue, all: &[Issue]) -> Self {
        let mut doc = IssueDoc {
            issue,
            subtasks: Vec::new(),
            parent: None,
            thread: Discussion::Reading,
            branch_error: None,
            links_note: None,
            finding: false,
            revision: 0,
        };
        doc.take_relatives(all, true);
        doc
    }

    /// Takes in what `issues` says of its subtasks and its parent: with
    /// `all`, every task there is, of which they are worked out again;
    /// else some that changed, each put in, kept or taken out by its
    /// parent. Says whether anything changed.
    fn take_relatives(&mut self, issues: &[Issue], all: bool) -> bool {
        let own = self.issue.id.as_str();
        let top = self.issue.parent.is_none();
        let subtasks: Vec<Issue> = if all {
            if top {
                issues::subtasks_of(issues, own)
                    .into_iter()
                    .cloned()
                    .collect()
            } else {
                Vec::new()
            }
        } else {
            let mut subtasks = self.subtasks.clone();
            for issue in issues {
                let at = subtasks.iter().position(|sub| sub.id == issue.id);
                let belongs = top && issue.parent.as_deref() == Some(own);
                match (at, belongs) {
                    (Some(at), true) => subtasks[at] = issue.clone(),
                    (None, true) => subtasks.push(issue.clone()),
                    (Some(at), false) => {
                        subtasks.remove(at);
                    }
                    (None, false) => {}
                }
            }
            subtasks.sort_by(|a, b| a.number.cmp(&b.number).then_with(|| a.id.cmp(&b.id)));
            subtasks
        };
        let mut changed = false;
        if subtasks != self.subtasks {
            // A status or a title is read as a row is drawn; only what
            // the rows are made of makes the items again.
            let texts = |list: &[Issue]| -> Vec<(String, String, String)> {
                list.iter()
                    .map(|sub| (sub.id.clone(), sub.summary.clone(), sub.description.clone()))
                    .collect()
            };
            if texts(&subtasks) != texts(&self.subtasks) {
                self.revision += 1;
            }
            self.subtasks = subtasks;
            changed = true;
        }
        let parent = self.issue.parent.as_deref().and_then(|wanted| {
            let found = issues.iter().find(|issue| issue.id == wanted).cloned();
            if all {
                found
            } else {
                found.or_else(|| self.parent.clone().filter(|kept| kept.id == wanted))
            }
        });
        if parent != self.parent {
            self.parent = parent;
            changed = true;
        }
        changed
    }
}

/// A part of a task being edited in a tab.
pub(super) struct IssueEdit {
    pub(super) part: IssuePart,
    /// Of the discussion: the entry whose text is edited, by id; `None`
    /// for a note being added.
    entry: Option<String>,
    pub(super) field: Entity<TextBox>,
    /// The text a Save was refused for (the tasks were being read): said
    /// under the head while it is still what is typed.
    refused: Option<String>,
    /// Of a link: the address typed that is not one (not `http` or
    /// `https`), said under the field while it is still what is typed.
    pub(super) bad_link: Option<String>,
}

impl IssueEdit {
    /// The entry of the discussion being edited, if one is.
    pub(super) fn entry(&self) -> Option<&str> {
        self.entry.as_deref()
    }
}

/// Where the buttons of the tabs of tasks were painted, by pane and name:
/// for the test, which clicks there.
pub(super) type IssueSpots = Rc<RefCell<HashMap<(u64, SharedString), Bounds<Pixels>>>>;

/// What is said under the field of a link for an address that is not one.
pub(super) const BAD_LINK: &str = "Only http and https links.";

/// How many rows a field shows at the least and at the most; a longer text
/// scrolls in it.
const FIELD_ROWS: (f32, f32) = (4., 16.);
/// The same, of the field a new subtask's title is typed in.
const TITLE_ROWS: (f32, f32) = (1., 3.);

/// Tells the list of `tab` that the part `part` of the task `preview` is
/// edited now, or no longer: its heading, which draws the field under it,
/// and the items of what it says, which draw nothing meanwhile, are
/// measured again; or, for an entry of the discussion (`entry`), that
/// entry's item, which draws the field in place of its text. The item
/// with the field keeps its keyboard (`focus`), so that the list draws it
/// while it is scrolled out of view.
fn reshape(
    tab: &Tab,
    preview: &Preview,
    part: IssuePart,
    entry: Option<&str>,
    focus: Option<gpui::FocusHandle>,
) {
    let Some(list) = &tab.list else {
        return;
    };
    let shown = list.item_count();
    if let Some(entry) = entry {
        if let Some(item) = preview.entry_item(entry).filter(|item| *item < shown) {
            list.splice_focusable(item..item + 1, [focus]);
        }
        return;
    }
    let Some((heading, items)) = preview.part_items(part) else {
        return;
    };
    if heading >= shown {
        return;
    }
    list.splice_focusable(heading..heading + 1, [focus]);
    let items = items.start.min(shown)..items.end.min(shown);
    if !items.is_empty() {
        list.remeasure_items(items);
    }
}

impl Editor {
    /// The preview that shows the task `id`, if one does.
    pub(super) fn issue_view(&self, id: &str) -> Option<FileId> {
        self.previews
            .iter()
            .find(|preview| preview.issue().is_some_and(|doc| doc.issue.id == id))
            .map(Preview::id)
    }

    /// Shows `issue` in a tab: the one that shows it already (in the
    /// active pane, or else the first that has one), or a new one in the
    /// active pane. `all` is every task there is, for its subtasks or its
    /// parent. Shows the editor if it is hidden.
    pub fn open_issue(&mut self, issue: Issue, all: &[Issue], cx: &mut Context<Self>) {
        self.asked += 1;
        let id = match self.issue_view(&issue.id) {
            Some(id) => {
                self.sync_issues(std::slice::from_ref(&issue), false, cx);
                for preview in &mut self.previews {
                    if let Source::Issue(doc) = &mut preview.source
                        && doc.issue.id == issue.id
                        && doc.take_relatives(all, true)
                    {
                        cx.notify();
                    }
                }
                id
            }
            None => {
                let id = FileId(self.next_id);
                self.next_id += 1;
                let doc = IssueDoc::new(issue, all);
                self.previews
                    .push(Preview::new(id, Source::Issue(Box::new(doc)), Kind::Issue));
                id
            }
        };
        let active = self.active_pane;
        let shown = self.panes[active]
            .tab_of(id)
            .map(|index| (active, index))
            .or_else(|| {
                self.panes
                    .iter()
                    .enumerate()
                    .find_map(|(at, pane)| Some((at, pane.tab_of(id)?)))
            });
        let (pane, index) = match shown {
            Some(found) => found,
            None => (active, self.add_tab(active, id)),
        };
        self.show(pane, index, cx);
    }

    /// The tasks are as `issues` says: each tab of one of them shows it
    /// so. With `all`, `issues` is every task there is (they have been
    /// read): the tabs of those not in it close, and a Save refused while
    /// they were being read is no longer said to be.
    pub fn sync_issues(&mut self, issues: &[Issue], all: bool, cx: &mut Context<Self>) {
        let mut gone = Vec::new();
        let mut branched = Vec::new();
        let mut changed = false;
        for preview in &mut self.previews {
            let id = preview.id();
            let Source::Issue(doc) = &mut preview.source else {
                continue;
            };
            match issues.iter().find(|issue| issue.id == doc.issue.id) {
                Some(issue) if *issue != doc.issue => {
                    if issue.description != doc.issue.description
                        || issue.summary != doc.issue.summary
                        || issue.parent != doc.issue.parent
                        || issue.links != doc.issue.links
                    {
                        doc.revision += 1;
                    }
                    if issue.branch != doc.issue.branch {
                        branched.push(id);
                    }
                    doc.issue = issue.clone();
                    changed = true;
                }
                Some(_) => {}
                None if all => {
                    gone.push(id);
                    continue;
                }
                None => {}
            }
            // A subtask added, changed or gone shows in its task's tab;
            // a task renamed, in the heads of its subtasks.
            if doc.take_relatives(issues, all) {
                changed = true;
            }
        }
        if all {
            for tab in self.panes.iter_mut().flat_map(|pane| &mut pane.tabs) {
                if let Some(edit) = &mut tab.issue_edit
                    && edit.refused.take().is_some()
                {
                    changed = true;
                }
            }
        }
        // A branch given or forgotten: the row says so, what was asked on
        // it is over, and Find is there or not.
        for id in branched {
            self.branch_changed(id);
        }
        // What is typed in a tab of a task that is gone goes with it.
        for id in gone {
            self.remove_preview(id, cx);
        }
        if changed {
            cx.notify();
        }
    }

    /// The epics are named as `names` says, by id: the heads of the tasks
    /// in them say so.
    pub fn set_issue_epics(&mut self, names: HashMap<String, String>, cx: &mut Context<Self>) {
        if self.issue_epics != names {
            self.issue_epics = names;
            cx.notify();
        }
    }

    /// The name of the epic `issue` is in, if it is in one that is there.
    fn epic_of(&self, issue: &Issue) -> Option<&String> {
        self.issue_epics.get(issue.epic.as_deref()?)
    }

    /// Closes the tab of every task: what is open is left.
    pub fn close_issues(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<FileId> = self
            .previews
            .iter()
            .filter(|preview| preview.issue().is_some())
            .map(Preview::id)
            .collect();
        for id in ids {
            self.remove_preview(id, cx);
        }
    }

    /// The tab shown in the pane `pane` if it shows a task: the pane's
    /// place, and the task's id.
    pub(super) fn issue_tab_in(&self, pane: PaneId) -> Option<(usize, String)> {
        let index = self.pane_index(pane)?;
        let tab = self.panes[index].tab()?;
        let doc = self.preview_by_id(tab.file)?.issue()?;
        Some((index, doc.issue.id.clone()))
    }

    /// Makes the pane `pane` the one commands go to, without taking the
    /// keyboard from what is pressed in it.
    fn make_active(&mut self, pane: PaneId, cx: &mut Context<Self>) {
        if let Some(index) = self.pane_index(pane)
            && index != self.active_pane
        {
            self.active_pane = index;
            self.forget_gesture();
            cx.notify();
        }
    }

    /// Shows or folds away the description of the task shown in the pane
    /// at `index`. Not folded while it is edited.
    fn set_issue_open(&mut self, index: usize, open: bool, cx: &mut Context<Self>) {
        let Some(tab) = self.panes[index].tab() else {
            return;
        };
        let Some(preview) = self
            .previews
            .iter()
            .find(|preview| preview.id() == tab.file)
        else {
            return;
        };
        if preview.issue().is_none() || tab.issue_open == open {
            return;
        }
        let editing = tab.issue_edit.as_ref().map(|edit| edit.part);
        if !open && editing == Some(IssuePart::Description) {
            return;
        }
        // The description's blocks, which draw nothing while it is folded
        // away.
        let blocks = preview.folded_items(false);
        let pane = &mut self.panes[index];
        let active = pane.active;
        let Some(tab) = pane.tabs.get_mut(active) else {
            return;
        };
        tab.issue_open = open;
        if let Some(list) = &tab.list {
            // Only they are measured again: the place scrolled to stays.
            let shown = list.item_count();
            let blocks = blocks.start.min(shown)..blocks.end.min(shown);
            if !blocks.is_empty() {
                list.remeasure_items(blocks);
            }
        }
        // What was selected of what is folded away goes.
        if !open
            && tab.marked.is_some_and(|marked| {
                let from = marked.anchor.part.min(marked.head.part);
                let to = marked.anchor.part.max(marked.head.part);
                from < blocks.end && to >= blocks.start
            })
        {
            tab.marked = None;
        }
        cx.notify();
    }

    /// A click on the heading of the description shown in the pane
    /// `pane`: it is shown, or folded away.
    fn toggle_issue_description(&mut self, pane: PaneId, cx: &mut Context<Self>) {
        if let Some(index) = self.pane_index(pane)
            && let Some(tab) = self.panes[index].tab()
        {
            let open = !tab.issue_open;
            self.set_issue_open(index, open, cx);
        }
    }

    /// Edit: the part `part` of the task shown in the pane `pane` becomes
    /// its Markdown, in a field under its heading that takes the keyboard
    /// (the description shown first). Not while the other part is edited.
    fn edit_issue(
        &mut self,
        pane: PaneId,
        part: IssuePart,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_issue_field(pane, part, None, window, cx);
    }

    /// Edit on an entry of the discussion of the task shown in the pane
    /// `pane`: its text in a field in its item, with the keyboard. Only a
    /// note of the user's, and not while another field is open there.
    fn edit_entry(
        &mut self,
        pane: PaneId,
        entry: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_issue_field(
            pane,
            IssuePart::Discussion,
            Some(entry.to_string()),
            window,
            cx,
        );
    }

    /// Opens the field of the part `part` (or of the entry `entry` of the
    /// discussion) of the task shown in the pane `pane`.
    fn open_issue_field(
        &mut self,
        pane: PaneId,
        part: IssuePart,
        entry: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((index, id)) = self.issue_tab_in(pane) else {
            return;
        };
        let Some(view) = self.issue_view(&id) else {
            return;
        };
        match self.panes[index]
            .tab()
            .and_then(|tab| tab.issue_edit.as_ref())
        {
            // Already being edited: the keyboard goes back to it.
            Some(edit) if edit.part == part && edit.entry == entry => {
                let field = edit.field.clone();
                field.update(cx, |field, cx| field.focus(window, cx));
                return;
            }
            Some(_) => return,
            None => {}
        }
        if part == IssuePart::Description {
            self.set_issue_open(index, true, cx);
        }
        let Some(preview) = self.previews.iter().find(|preview| preview.id() == view) else {
            return;
        };
        // A subtask has no subtasks.
        if preview.part_items(part).is_none() {
            return;
        }
        let Some(doc) = preview.issue() else {
            return;
        };
        // Nothing is added to or changed in a discussion not read (or
        // that can't be), and only the user's own notes are edited.
        if part == IssuePart::Discussion {
            let Discussion::Known(thread) = &doc.thread else {
                return;
            };
            if let Some(entry) = &entry
                && !thread
                    .entries
                    .iter()
                    .any(|known| known.id == *entry && known.is_own_note())
            {
                return;
            }
            if entry
                .as_deref()
                .is_some_and(|entry| preview.entry_item(entry).is_none())
            {
                return;
            }
        }
        let text = match (part, &entry) {
            (IssuePart::Summary, _) => doc.issue.summary.clone(),
            (IssuePart::Description, _) => doc.issue.description.clone(),
            (IssuePart::Discussion, Some(entry)) => doc
                .thread
                .entries()
                .iter()
                .find(|known| known.id == *entry)
                .map(|known| known.text.clone())
                .unwrap_or_default(),
            _ => String::new(),
        };
        let field = cx.new(|cx| {
            if part.one_line() {
                // A title or an address, on a line: Enter adds it
                // (`SubtaskTitle`).
                TextBox::new(&text, part.hint(), "SubtaskTitle", cx)
                    .with_rows(TITLE_ROWS.0, TITLE_ROWS.1)
            } else {
                TextBox::new(&text, part.hint(), "IssueText", cx)
                    .with_rows(FIELD_ROWS.0, FIELD_ROWS.1)
            }
        });
        let focus = field.read(cx).focus_handle();
        let pane = &mut self.panes[index];
        let active = pane.active;
        let Some(tab) = pane.tabs.get_mut(active) else {
            return;
        };
        tab.entry_asking = None;
        // What was selected of the entry is no longer drawn.
        if let Some(item) = entry.as_deref().and_then(|entry| preview.entry_item(entry))
            && tab.marked.is_some_and(|marked| {
                let from = marked.anchor.part.min(marked.head.part);
                let to = marked.anchor.part.max(marked.head.part);
                from <= item && item <= to
            })
        {
            tab.marked = None;
        }
        tab.issue_edit = Some(IssueEdit {
            part,
            entry: entry.clone(),
            field: field.clone(),
            refused: None,
            bad_link: None,
        });
        if entry.is_some() {
            reshape(tab, preview, part, entry.as_deref(), Some(focus));
            self.active_pane = index;
            field.update(cx, |field, cx| field.focus(window, cx));
            cx.notify();
            return;
        }
        // What was selected of what the part says is no longer drawn.
        if let Some((_, items)) = preview.part_items(part)
            && tab.marked.is_some_and(|marked| {
                let (from, to) = (
                    marked.anchor.part.min(marked.head.part),
                    marked.anchor.part.max(marked.head.part),
                );
                from < items.end && to >= items.start
            })
        {
            tab.marked = None;
        }
        reshape(tab, preview, part, None, Some(focus));
        self.active_pane = index;
        field.update(cx, |field, cx| field.focus(window, cx));
        cx.notify();
    }

    /// Save: what is typed in the pane `pane` is asked to be what the task
    /// says in the part edited. The field stays until the answer comes
    /// (`issue_saved`).
    pub(super) fn save_issue_edit(&mut self, pane: PaneId, cx: &mut Context<Self>) {
        let Some((index, id)) = self.issue_tab_in(pane) else {
            return;
        };
        let Some(edit) = self.panes[index]
            .tab()
            .and_then(|tab| tab.issue_edit.as_ref())
        else {
            return;
        };
        let text = edit.field.read(cx).text().to_string();
        // What is not a link is never asked to be one: the field says so.
        if edit.part == IssuePart::Links
            && !text.trim().is_empty()
            && !pull_requests::is_link(&text)
        {
            let active = self.panes[index].active;
            if let Some(edit) = self.panes[index]
                .tabs
                .get_mut(active)
                .and_then(|tab| tab.issue_edit.as_mut())
            {
                edit.bad_link = Some(text);
            }
            cx.notify();
            return;
        }
        cx.emit(match (edit.part, edit.entry.clone()) {
            (IssuePart::Summary, _) => IssueRequest::Summarize { id, text },
            (IssuePart::Description, _) => IssueRequest::Describe { id, text },
            (IssuePart::Subtasks, _) => IssueRequest::AddSubtask {
                parent: id,
                title: text,
            },
            (IssuePart::Discussion, None) => IssueRequest::AddEntry { id, text },
            (IssuePart::Discussion, Some(entry)) => IssueRequest::EditEntry { id, entry, text },
            (IssuePart::Links, _) => IssueRequest::AddLink { id, url: text },
        });
    }

    /// Cancel: what is typed in the pane `pane` is dropped, and what the
    /// task says is shown again.
    pub(super) fn cancel_issue_edit(
        &mut self,
        pane: PaneId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self.pane_index(pane) else {
            return;
        };
        let pane = &mut self.panes[index];
        let active = pane.active;
        let Some(tab) = pane.tabs.get_mut(active) else {
            return;
        };
        let Some(edit) = tab.issue_edit.take() else {
            return;
        };
        if let Some(preview) = self
            .previews
            .iter()
            .find(|preview| preview.id() == tab.file)
        {
            reshape(tab, preview, edit.part, edit.entry(), None);
        }
        window.focus(&pane.focus, cx);
        cx.notify();
    }

    /// Save, wherever the keyboard is (the menu, Cmd/Ctrl+S): with a field
    /// of a task open in the active pane, that is what is saved. Says
    /// whether there was one.
    pub(super) fn save_issue_in_active(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(pane) = self.panes.get(self.active_pane) else {
            return false;
        };
        if pane.tab().is_none_or(|tab| tab.issue_edit.is_none()) {
            return false;
        }
        let pane = pane.id;
        self.save_issue_edit(pane, cx);
        true
    }

    /// Close File, wherever the keyboard is: with a field of a task open
    /// in the active pane, the tab stays, and the keyboard goes back to
    /// the field, so what is typed is not dropped. Says whether there was
    /// one.
    pub(super) fn keeps_issue_draft(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(field) = self.issue_field_at(self.active_pane) else {
            return false;
        };
        field.update(cx, |field, cx| field.focus(window, cx));
        true
    }

    /// The answer to a `Describe` or a `Summarize`: the part `part` of the
    /// task `id` was given `text`, if `kept`. Every tab of it where `text`
    /// is what is typed for that part puts its field away; if it was not
    /// kept, the field stays, saying so.
    pub fn issue_saved(
        &mut self,
        id: &str,
        part: IssuePart,
        text: &str,
        kept: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(view) = self.issue_view(id) else {
            return;
        };
        let Some(preview) = self.previews.iter().find(|preview| preview.id() == view) else {
            return;
        };
        let mut put_away = false;
        for tab in self.panes.iter_mut().flat_map(|pane| &mut pane.tabs) {
            if tab.file != view {
                continue;
            }
            let Some(edit) = &mut tab.issue_edit else {
                continue;
            };
            if edit.part != part || edit.field.read(cx).text() != text {
                continue;
            }
            if kept {
                let entry = edit.entry.take();
                tab.issue_edit = None;
                reshape(tab, preview, part, entry.as_deref(), None);
                put_away = true;
            } else {
                edit.refused = Some(text.to_string());
            }
        }
        // The keyboard was in the field, which is gone.
        if put_away {
            self.refocus = true;
        }
        cx.notify();
    }

    /// The item that draws the field open in the tab shown in the pane
    /// at `index`, if one is: the heading of the part being edited, or the
    /// entry of the discussion.
    pub(super) fn issue_editing_heading(&self, index: usize) -> Option<usize> {
        let tab = self.panes.get(index)?.tab()?;
        let edit = tab.issue_edit.as_ref()?;
        let preview = self.preview_by_id(tab.file)?;
        match edit.entry() {
            Some(entry) => preview.entry_item(entry),
            None => Some(preview.part_items(edit.part)?.0),
        }
    }

    /// Whether the item `item` of the task `preview` is not drawn in the
    /// tab of the pane `pane`: it is of a description folded away there,
    /// or of what the part being edited there says.
    pub(super) fn issue_hides(&self, pane: PaneId, preview: &Preview, item: usize) -> bool {
        let Some(tab) = self
            .pane_index(pane)
            .and_then(|index| self.panes[index].tab())
        else {
            return false;
        };
        if preview.folded_items(tab.issue_open).contains(&item) {
            return true;
        }
        let Some(edit) = &tab.issue_edit else {
            return false;
        };
        preview
            .part_items(edit.part)
            .is_some_and(|(_, items)| items.contains(&item))
    }

    /// The head of the task shown in the pane at `index`, if it shows one:
    /// its number and title, and under them its status and when it was
    /// last changed; under the head, why a Save was refused, while it was.
    pub(super) fn render_issue_head(&self, index: usize, cx: &mut Context<Self>) -> Option<Div> {
        let pane = &self.panes[index];
        let pane_id = pane.id;
        let tab = pane.tab()?;
        let doc = self.preview_by_id(tab.file)?.issue()?;
        let theme = theme();
        let issue = &doc.issue;
        // Where the buttons are is said again as this frame is painted.
        self.issue_spots
            .borrow_mut()
            .retain(|(pane, _), _| *pane != pane_id.0);
        let issue_id = issue.id.clone();
        let chat_id = issue.id.clone();
        // A new chat from the task, at the right of its title.
        let chat = div()
            .id(("issue-chat", pane_id.0))
            .relative()
            .h(px(20.))
            .px_1p5()
            .flex_none()
            .flex()
            .items_center()
            .gap_1()
            .rounded_sm()
            .cursor_pointer()
            .text_size(px(11.))
            .text_color(theme.text_muted)
            .hover(|style| style.bg(theme.hover).text_color(theme.text))
            .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                cx.emit(IssueRequest::Chat(chat_id.clone()));
            }))
            .child(crate::ui::icons::icon(crate::ui::icons::CHAT, theme.text_muted).size(px(12.)))
            .child("Chat")
            .child(self.issue_spot(pane_id, "chat"));
        let status = div()
            .id(("issue-status", pane_id.0))
            .relative()
            .h(px(24.))
            .ml(px(-8.))
            .px_2()
            .flex_none()
            .flex()
            .items_center()
            .gap_2()
            .rounded_sm()
            .cursor_pointer()
            .hover(|style| style.bg(theme.hover))
            .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                cx.emit(IssueRequest::Advance(issue_id.clone()));
            }))
            .child(status_mark(issue.status))
            .child(issue.status.label())
            .child(self.issue_spot(pane_id, "status"));
        let updated = div()
            .flex_none()
            .text_size(px(11.))
            .text_color(theme.text_muted)
            .child(SharedString::from(updated_label(issue.updated)));
        // The number and title on a row of their own, so that a narrow
        // pane cuts neither the status nor when it was changed.
        let title = div()
            .flex()
            .items_baseline()
            .gap_2()
            .text_size(px(15.))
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
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(SharedString::from(issue.title.clone())),
            )
            .child(chat);
        // The epic it is in, after its status.
        let epic = self.epic_of(issue).map(|name| {
            div()
                // The status has room of its own around it.
                .ml(px(-6.))
                .min_w_0()
                .truncate()
                .text_color(theme.text_muted)
                .child(SharedString::from(format!("· {name}")))
        });
        // How its subtasks stand, after that.
        let progress = Progress::of(&doc.subtasks.iter().collect::<Vec<_>>()).label();
        let progress = (!progress.is_empty()).then(|| {
            div()
                .ml(px(-6.))
                .flex_none()
                .text_color(theme.text_muted)
                .child(SharedString::from(format!("· {progress}")))
        });
        // A subtask names its task, a link to its tab.
        let parent = doc.parent.as_ref().map(|parent| {
            let parent_id = parent.id.clone();
            div()
                .ml(px(-6.))
                .min_w_0()
                .flex()
                .gap_1()
                .child(div().flex_none().text_color(theme.text_muted).child("·"))
                .child(
                    div()
                        .id(("issue-parent", pane_id.0))
                        .relative()
                        .min_w_0()
                        .truncate()
                        .cursor_pointer()
                        .text_color(theme.link)
                        .hover(|style| style.text_color(theme.text))
                        .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                            cx.emit(IssueRequest::Open(parent_id.clone()));
                        }))
                        .child(SharedString::from(format!(
                            "Subtask of #{} {}",
                            parent.number, parent.title
                        )))
                        .child(self.issue_spot(pane_id, "parent")),
                )
        });
        let row = div()
            .flex()
            .items_center()
            .gap_2()
            .child(status)
            .children(epic)
            .children(progress)
            .children(parent)
            .child(div().flex_1())
            .child(updated);
        let head = div()
            .flex_none()
            .px_6()
            .pt_3()
            .pb_2()
            .flex()
            .flex_col()
            .gap_1()
            .border_b_1()
            .border_color(theme.border)
            .bg(theme.background)
            .text_size(px(12.))
            .text_color(theme.text)
            .child(title)
            .child(row);
        let refused = tab
            .issue_edit
            .as_ref()
            .filter(|edit| {
                edit.refused
                    .as_deref()
                    .is_some_and(|refused| refused == edit.field.read(cx).text())
            })
            .map(|_| {
                div()
                    .flex_none()
                    .px_6()
                    .py_1()
                    .border_b_1()
                    .border_color(theme.border)
                    .text_size(px(11.))
                    .text_color(theme.warning)
                    .child("Not saved: the tasks are still being read. Try again in a moment.")
            });
        // Why its branch could not be made, as git said it.
        let branch_error = doc.branch_error.as_ref().map(|error| {
            div()
                .flex_none()
                .px_6()
                .py_1()
                .border_b_1()
                .border_color(theme.border)
                .text_size(px(11.))
                .text_color(theme.warning)
                .child(SharedString::from(format!(
                    "The branch could not be made: {error}"
                )))
        });
        Some(
            div()
                .flex_none()
                .flex()
                .flex_col()
                .child(head)
                .children(refused)
                .children(branch_error),
        )
    }

    /// The heading of the part `part` of the task shown in the pane
    /// `pane`, an item of its list: what it is, Edit (greyed while the
    /// other part is edited), or Cancel and Save while it is edited, with
    /// the field under it; the description's with a chevron and how long
    /// it is, a click on it showing it or folding it away.
    pub(super) fn render_issue_section(
        &self,
        pane: PaneId,
        part: IssuePart,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = theme();
        let Some(tab) = self
            .pane_index(pane)
            .and_then(|index| self.panes[index].tab())
        else {
            return div().into_any_element();
        };
        let Some(doc) = self.preview_by_id(tab.file).and_then(Preview::issue) else {
            return div().into_any_element();
        };
        let editing = tab.issue_edit.as_ref().map(|edit| edit.part);
        // An entry being edited has its field in its own item.
        let field = tab
            .issue_edit
            .as_ref()
            .filter(|edit| edit.part == part && edit.entry.is_none())
            .map(|edit| edit.field.clone());
        let [edit_spot, save_spot, cancel_spot] = part.spots();
        let (edit_label, save_label) = part.labels();
        let button = |name: &'static str, label: &'static str, strong: bool, enabled: bool| {
            div()
                .id((name, pane.0))
                .relative()
                .h(scaled(22.))
                .px_3()
                .flex_none()
                .flex()
                .items_center()
                .rounded_sm()
                .border_1()
                .text_size(scaled(12.))
                .map(|button| match (strong, enabled) {
                    (true, _) => button
                        .cursor_pointer()
                        .bg(theme.accent)
                        .border_color(theme.accent)
                        .text_color(theme.on_accent),
                    (false, true) => button
                        .cursor_pointer()
                        .border_color(theme.border)
                        .text_color(theme.text)
                        .hover(|style| style.bg(theme.hover)),
                    (false, false) => button
                        .border_color(theme.border)
                        .text_color(theme.text_muted)
                        .opacity(0.6),
                })
                .child(label)
                .child(self.issue_spot(pane, name))
        };
        let actions = match field {
            Some(_) => div()
                .flex_none()
                .flex()
                .gap_2()
                .child(
                    button(cancel_spot, "Cancel", false, true).on_click(cx.listener(
                        move |this, _: &ClickEvent, window, cx| {
                            cx.stop_propagation();
                            this.cancel_issue_edit(pane, window, cx)
                        },
                    )),
                )
                .child(
                    button(save_spot, save_label, true, true).on_click(cx.listener(
                        move |this, _: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            this.save_issue_edit(pane, cx)
                        },
                    )),
                ),
            None => {
                // Not while the other part is being edited: its text would
                // have to go somewhere. Nothing is added to a discussion
                // not read, or that can't be.
                let enabled = editing.is_none()
                    && (part != IssuePart::Discussion
                        || matches!(doc.thread, Discussion::Known(_)));
                div()
                    .flex_none()
                    .child(
                        button(edit_spot, edit_label, false, enabled).on_click(cx.listener(
                            move |this, _: &ClickEvent, window, cx| {
                                cx.stop_propagation();
                                if enabled {
                                    this.edit_issue(pane, part, window, cx)
                                }
                            },
                        )),
                    )
            }
        };
        let label = div()
            .flex_none()
            .text_size(scaled(11.))
            .font_weight(FontWeight::BOLD)
            .text_color(theme.text_muted)
            .child(part.heading());
        let mut heading = div()
            .id(("issue-heading", pane.0 * 8 + part as u64))
            .relative()
            .h(scaled(28.))
            .flex()
            .items_center()
            .gap_2()
            .border_b_1()
            .border_color(theme.border);
        heading = match part {
            IssuePart::Summary | IssuePart::Links => heading.child(label),
            IssuePart::Discussion => {
                let count = match &doc.thread {
                    Discussion::Known(thread) => entries_label(thread.entries.len()),
                    _ => String::new(),
                };
                heading.child(label).child(
                    div()
                        .flex_none()
                        .text_size(scaled(11.))
                        .text_color(theme.text_muted)
                        .child(SharedString::from(count)),
                )
            }
            IssuePart::Subtasks => {
                let words = Progress::of(&doc.subtasks.iter().collect::<Vec<_>>()).words();
                heading.child(label).child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(scaled(11.))
                        .text_color(theme.text_muted)
                        .child(SharedString::from(words)),
                )
            }
            IssuePart::Description => {
                let open = tab.issue_open;
                let description = &doc.issue.description;
                let length = match description.lines().count() {
                    0 => "empty".to_string(),
                    1 => "1 line".to_string(),
                    lines => format!("{lines} lines"),
                };
                heading
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.toggle_issue_description(pane, cx)
                    }))
                    .child(icon(
                        if open { CHEVRON_DOWN } else { CHEVRON_RIGHT },
                        theme.text_muted,
                    ))
                    .child(label)
                    .child(
                        div()
                            .flex_none()
                            .text_size(scaled(11.))
                            .text_color(theme.text_muted)
                            .child(SharedString::from(length)),
                    )
                    .child(self.issue_spot(pane, "description-toggle"))
            }
        };
        let heading = heading.child(div().flex_1()).child(actions);
        // An address typed that is not a link, while it is what is typed.
        let bad_link = tab
            .issue_edit
            .as_ref()
            .filter(|edit| edit.part == part)
            .filter(|edit| {
                edit.bad_link
                    .as_deref()
                    .is_some_and(|bad| bad == edit.field.read(cx).text())
            })
            .map(|_| {
                div()
                    .pt_1()
                    .text_size(scaled(11.))
                    .text_color(theme.warning)
                    .child(BAD_LINK)
            });
        div()
            .w_full()
            .flex()
            .flex_col()
            .child(heading)
            .children(field.map(|field| self.render_issue_field(pane, part, field, cx)))
            .children(bad_link)
            .into_any_element()
    }

    /// The row of a subtask in the tab of its task in the pane `pane`, the
    /// item `item`: its status mark (a click moves it on), number, title
    /// and status; a click on it shows its summary and description under
    /// it (drawn by `drawing`, so they are selected as the rest is), with
    /// Open, which shows it in a tab of its own; another puts them away.
    /// Nothing for one no longer there: the items are made again a moment
    /// after the copy changes.
    pub(super) fn render_subtask_row(
        &self,
        pane: PaneId,
        item: usize,
        row: &SubtaskItem,
        drawing: &mut Drawing,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = theme();
        let Some(tab) = self
            .pane_index(pane)
            .and_then(|index| self.panes[index].tab())
        else {
            return div().into_any_element();
        };
        let Some(sub) = self
            .preview_by_id(tab.file)
            .and_then(Preview::issue)
            .and_then(|doc| doc.subtasks.iter().find(|sub| sub.id == row.id))
        else {
            return div().into_any_element();
        };
        let opened = tab.subtasks_open.contains(&row.id);
        let number = sub.number;
        let (toggle, advance, open) = (row.id.clone(), row.id.clone(), row.id.clone());
        let mark = div()
            .id(("subtask-mark", item))
            .relative()
            .w(scaled(20.))
            .h_full()
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                // Not also the row's.
                cx.stop_propagation();
                cx.emit(IssueRequest::Advance(advance.clone()));
            }))
            .child(status_mark(sub.status))
            .child(self.issue_spot(pane, format!("subtask-mark-{number}")));
        let open_button = opened.then(|| {
            div()
                .id(("subtask-open", item))
                .relative()
                .h(scaled(20.))
                .px_2()
                .flex_none()
                .flex()
                .items_center()
                .rounded_sm()
                .border_1()
                .border_color(theme.border)
                .text_size(scaled(11.))
                .cursor_pointer()
                .hover(|style| style.bg(theme.hover))
                .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    cx.emit(IssueRequest::Open(open.clone()));
                }))
                .child("Open")
                .child(self.issue_spot(pane, format!("subtask-open-{number}")))
        });
        let line = div()
            .id(("subtask-row", item))
            .relative()
            .h(scaled(26.))
            .flex()
            .items_center()
            .gap_2()
            .rounded_sm()
            .cursor_pointer()
            .when(opened, |line| line.bg(theme.hover))
            .when(!opened, |line| line.hover(|style| style.bg(theme.hover)))
            .when(sub.status.is_over(), |line| {
                line.text_color(theme.text_muted)
            })
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.toggle_subtask(pane, &toggle, cx)
            }))
            .child(mark)
            .child(
                div()
                    .flex_none()
                    .text_color(theme.text_muted)
                    .child(SharedString::from(format!("#{number}"))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(SharedString::from(sub.title.clone())),
            )
            .child(
                div()
                    .flex_none()
                    .text_size(scaled(11.))
                    .text_color(theme.text_muted)
                    .child(sub.status.label()),
            )
            .children(open_button)
            .child(div().w_1().flex_none())
            .child(self.issue_spot(pane, format!("subtask-{number}")));
        let body = opened.then(|| {
            let inner = if row.blocks.is_empty() {
                div().text_color(theme.text_muted).child("No description.")
            } else {
                markdown_view::render_column(&row.blocks, drawing)
            };
            div()
                .w_full()
                .pl(scaled(28.))
                .pr_2()
                .pt_1()
                .pb_3()
                .child(inner)
        });
        div()
            .w_full()
            .flex()
            .flex_col()
            .child(line)
            .children(body)
            .into_any_element()
    }

    /// The item of the entry `row` of the discussion of the task in the
    /// pane `pane`, the item `item`: a head with who wrote it, its kind and
    /// when, and at its right, under the mouse, Edit (the user's own notes
    /// only) and Delete, which asks on the head itself ("Delete? Cancel
    /// Delete"); under the head its text (drawn by `drawing`, so it is
    /// selected as the rest is), or, while it is edited, the field, with
    /// Cancel and Save on the head. Nothing for one no longer there: the
    /// items are made again a moment after the copy changes.
    pub(super) fn render_entry(
        &self,
        pane: PaneId,
        item: usize,
        row: &EntryItem,
        drawing: &mut Drawing,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = theme();
        let Some(tab) = self
            .pane_index(pane)
            .and_then(|index| self.panes[index].tab())
        else {
            return div().into_any_element();
        };
        let Some(preview) = self.preview_by_id(tab.file) else {
            return div().into_any_element();
        };
        let Some(entry) = preview
            .issue()
            .and_then(|doc| doc.thread.entries().iter().find(|e| e.id == row.id))
        else {
            return div().into_any_element();
        };
        let number = preview
            .entry_ids()
            .iter()
            .position(|id| *id == row.id)
            .unwrap_or(0);
        let editing_here = tab
            .issue_edit
            .as_ref()
            .filter(|edit| edit.entry.as_deref() == Some(row.id.as_str()))
            .map(|edit| edit.field.clone());
        let any_field = tab.issue_edit.is_some();
        let asking = tab.entry_asking.as_deref() == Some(row.id.as_str());
        let group = SharedString::from(format!("entry-{}-{item}", pane.0));
        let button = |name: SharedString, label: &'static str, strong: bool, enabled: bool| {
            div()
                .id(SharedString::from(format!("{name}-{}", pane.0)))
                .h(scaled(20.))
                .px_2()
                .flex_none()
                .flex()
                .items_center()
                .rounded_sm()
                .border_1()
                .text_size(scaled(11.))
                .map(|button| match (strong, enabled) {
                    (true, _) => button
                        .cursor_pointer()
                        .bg(theme.accent)
                        .border_color(theme.accent)
                        .text_color(theme.on_accent),
                    (false, true) => button
                        .cursor_pointer()
                        .border_color(theme.border)
                        .text_color(theme.text)
                        .hover(|style| style.bg(theme.hover)),
                    (false, false) => button
                        .border_color(theme.border)
                        .text_color(theme.text_muted)
                        .opacity(0.6),
                })
                .child(label)
        };
        // A button with the place it was painted noted around it, so that
        // one shown only under the mouse is still found.
        let noted = |name: SharedString, inner: Stateful<Div>| {
            div()
                .relative()
                .flex_none()
                .child(self.issue_spot(pane, name))
                .child(inner)
        };
        let id = row.id.clone();
        let actions =
            if asking {
                let (cancel, confirm) = (
                    format!("entry-cancel-{number}"),
                    format!("entry-confirm-{number}"),
                );
                let deleted = id.clone();
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_size(scaled(11.))
                            .text_color(theme.warning)
                            .child("Delete?"),
                    )
                    .child(noted(
                        cancel.clone().into(),
                        button(cancel.into(), "Cancel", false, true).on_click(cx.listener(
                            move |this, _: &ClickEvent, _, cx| {
                                cx.stop_propagation();
                                this.ask_delete_entry(pane, None, cx);
                            },
                        )),
                    ))
                    .child(noted(
                        confirm.clone().into(),
                        button(confirm.into(), "Delete", true, true).on_click(cx.listener(
                            move |this, _: &ClickEvent, _, cx| {
                                cx.stop_propagation();
                                this.delete_entry(pane, &deleted, cx);
                            },
                        )),
                    ))
            } else if editing_here.is_some() {
                let [_, save, cancel] = IssuePart::Discussion.spots();
                div()
                    .flex_none()
                    .flex()
                    .gap_2()
                    .child(noted(
                        cancel.into(),
                        button(cancel.into(), "Cancel", false, true).on_click(cx.listener(
                            move |this, _: &ClickEvent, window, cx| {
                                cx.stop_propagation();
                                this.cancel_issue_edit(pane, window, cx)
                            },
                        )),
                    ))
                    .child(noted(
                        save.into(),
                        button(save.into(), "Save", true, true).on_click(cx.listener(
                            move |this, _: &ClickEvent, _, cx| {
                                cx.stop_propagation();
                                this.save_issue_edit(pane, cx)
                            },
                        )),
                    ))
            } else {
                // Not while a field is open in the tab: its text would have to
                // go somewhere.
                let enabled = !any_field;
                let hidden = |inner: Stateful<Div>| {
                    inner
                        .invisible()
                        .group_hover(group.clone(), |style| style.visible())
                };
                let edit =
                    entry.is_own_note().then(|| {
                        let (name, edited) = (format!("entry-edit-{number}"), id.clone());
                        noted(
                            name.clone().into(),
                            hidden(button(name.into(), "Edit", false, enabled).on_click(
                                cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    cx.stop_propagation();
                                    if enabled {
                                        this.edit_entry(pane, &edited, window, cx);
                                    }
                                }),
                            )),
                        )
                    });
                let name = format!("entry-delete-{number}");
                let asked = id.clone();
                let delete =
                    noted(
                        name.clone().into(),
                        hidden(button(name.into(), "Delete", false, enabled).on_click(
                            cx.listener(move |this, _: &ClickEvent, _, cx| {
                                cx.stop_propagation();
                                if enabled {
                                    this.ask_delete_entry(pane, Some(&asked), cx);
                                }
                            }),
                        )),
                    );
                div()
                    .flex_none()
                    .flex()
                    .gap_2()
                    .children(edit)
                    .child(delete)
            };
        // Its kind: a review stands out, a finding a little.
        let badge = div()
            .flex_none()
            .px_1p5()
            .rounded_sm()
            .border_1()
            .text_size(scaled(10.))
            .map(|badge| match (entry.kind, entry.kind_word.is_some()) {
                (EntryKind::Review, false) => badge
                    .bg(theme.accent)
                    .border_color(theme.accent)
                    .text_color(theme.on_accent),
                (EntryKind::Finding, false) => {
                    badge.border_color(theme.warning).text_color(theme.warning)
                }
                _ => badge
                    .border_color(theme.border)
                    .text_color(theme.text_muted),
            })
            .child(SharedString::from(entry.kind_label().to_string()));
        let head = div()
            .relative()
            .h(scaled(26.))
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(SharedString::from(author_label(entry).to_string())),
            )
            .child(badge)
            .child(
                div()
                    .flex_none()
                    .text_size(scaled(11.))
                    .text_color(theme.text_muted)
                    .child(SharedString::from(chats::ago(entry.created, chats::now()))),
            )
            .child(div().flex_1())
            .child(actions)
            .child(self.issue_spot(pane, format!("entry-{number}")));
        let body = match editing_here {
            Some(field) => self
                .render_issue_field(pane, IssuePart::Discussion, field, cx)
                .into_any_element(),
            None if row.blocks.is_empty() => div()
                .text_color(theme.text_muted)
                .child("(empty)")
                .into_any_element(),
            None => markdown_view::render_column(&row.blocks, drawing).into_any_element(),
        };
        div()
            .id(SharedString::from(format!("entry-{}-{item}", pane.0)))
            .group(group)
            .w_full()
            .px_2()
            .pb_1()
            .rounded_sm()
            .border_l_2()
            .border_color(match entry.kind {
                EntryKind::Review if entry.kind_word.is_none() => theme.accent,
                _ => theme.border,
            })
            .flex()
            .flex_col()
            .child(head)
            .child(body)
            .into_any_element()
    }

    /// Delete on an entry of the discussion in the pane `pane` (`Some`):
    /// its head asks "Delete?"; Cancel there (`None`) puts the question
    /// away.
    fn ask_delete_entry(&mut self, pane: PaneId, entry: Option<&str>, cx: &mut Context<Self>) {
        let Some(index) = self.pane_index(pane) else {
            return;
        };
        let pane = &mut self.panes[index];
        let active = pane.active;
        if let Some(tab) = pane.tabs.get_mut(active) {
            tab.entry_asking = entry.map(str::to_string);
            cx.notify();
        }
    }

    /// Delete, as asked, on the entry `entry` of the discussion of the
    /// task in the pane `pane`: asked of the sidebar, which keeps it.
    fn delete_entry(&mut self, pane: PaneId, entry: &str, cx: &mut Context<Self>) {
        let Some((index, id)) = self.issue_tab_in(pane) else {
            return;
        };
        let active = self.panes[index].active;
        if let Some(tab) = self.panes[index].tabs.get_mut(active) {
            tab.entry_asking = None;
        }
        cx.emit(IssueRequest::DeleteEntry {
            id,
            entry: entry.to_string(),
        });
        cx.notify();
    }

    /// The discussion of the task `id` is as `discussion` says: each tab
    /// of it shows it so. A field of an entry no longer there goes, and
    /// so does a question of one; a Save of a note refused while it was
    /// being read is no longer said to be.
    pub fn set_issue_thread(&mut self, id: &str, discussion: Discussion, cx: &mut Context<Self>) {
        let Some(view) = self.issue_view(id) else {
            return;
        };
        let Some(Source::Issue(doc)) = self
            .previews
            .iter_mut()
            .find(|preview| preview.id() == view)
            .map(|preview| &mut preview.source)
        else {
            return;
        };
        if doc.thread == discussion {
            return;
        }
        if doc.thread.made_of() != discussion.made_of() {
            doc.revision += 1;
        }
        let known = matches!(discussion, Discussion::Known(_));
        let ids: Vec<String> = discussion
            .entries()
            .iter()
            .map(|entry| entry.id.clone())
            .collect();
        doc.thread = discussion;
        let mut dropped = false;
        for tab in self.panes.iter_mut().flat_map(|pane| &mut pane.tabs) {
            if tab.file != view {
                continue;
            }
            // Only a discussion known to lack an entry takes its field or
            // question away: one being read again keeps them.
            let gone = |entry: &String| known && !ids.contains(entry);
            if tab.entry_asking.as_ref().is_some_and(gone) {
                tab.entry_asking = None;
            }
            let Some(edit) = &mut tab.issue_edit else {
                continue;
            };
            if edit.part != IssuePart::Discussion {
                continue;
            }
            if edit.entry.as_ref().is_some_and(gone) {
                tab.issue_edit = None;
                dropped = true;
            } else if known {
                edit.refused = None;
            }
        }
        if dropped {
            self.refocus = true;
        }
        cx.notify();
    }

    /// Whether a tab shows the task `id`.
    pub fn shows_issue(&self, id: &str) -> bool {
        self.issue_view(id).is_some()
    }

    /// The tasks shown in tabs, by id.
    pub fn shown_issue_ids(&self) -> Vec<String> {
        self.previews
            .iter()
            .filter_map(|preview| Some(preview.issue()?.issue.id.clone()))
            .collect()
    }

    /// The task shown in the active pane, by id, if it shows one.
    pub fn active_issue_id(&self) -> Option<String> {
        let tab = self.panes.get(self.active_pane)?.tab()?;
        Some(self.preview_by_id(tab.file)?.issue()?.issue.id.clone())
    }

    /// A click on the row of the subtask `id` in the tab of the pane
    /// `pane`: its summary and description are shown under it, or put
    /// away. Only that row is measured again.
    fn toggle_subtask(&mut self, pane: PaneId, id: &str, cx: &mut Context<Self>) {
        let Some(index) = self.pane_index(pane) else {
            return;
        };
        let pane = &mut self.panes[index];
        let active = pane.active;
        let Some(tab) = pane.tabs.get_mut(active) else {
            return;
        };
        let Some(item) = self
            .previews
            .iter()
            .find(|preview| preview.id() == tab.file)
            .and_then(|preview| preview.subtask_item(id))
        else {
            return;
        };
        if tab.subtasks_open.remove(id) {
            // What was selected of what is put away goes.
            if tab.marked.is_some_and(|marked| {
                let from = marked.anchor.part.min(marked.head.part);
                let to = marked.anchor.part.max(marked.head.part);
                from <= item && item <= to
            }) {
                tab.marked = None;
            }
        } else {
            tab.subtasks_open.insert(id.to_string());
        }
        if let Some(list) = &tab.list
            && item < list.item_count()
        {
            list.remeasure_items(item..item + 1);
        }
        cx.notify();
    }

    /// Notes where the button it is put in was painted.
    pub(super) fn issue_spot<N: Into<SharedString>>(
        &self,
        pane: PaneId,
        name: N,
    ) -> impl IntoElement + use<N> {
        let spots = self.issue_spots.clone();
        let name = name.into();
        canvas(
            move |bounds, _, _| {
                spots.borrow_mut().insert((pane.0, name.clone()), bounds);
            },
            |_, _, _, _| {},
        )
        // From the top left: an element placed absolutely with no inset
        // goes where it would have been in the flow, after what is beside
        // it.
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }

    /// The field a part of the task is edited in, in the pane `pane`, under
    /// its heading: Save (and Cmd/Ctrl+S, Cmd/Ctrl+Enter) keeps it, Escape
    /// drops it.
    fn render_issue_field(
        &self,
        pane: PaneId,
        part: IssuePart,
        field: Entity<TextBox>,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = theme();
        div()
            .relative()
            .w_full()
            .mt_2()
            .px_2()
            .py_2()
            .rounded_md()
            .border_1()
            .border_color(theme.border)
            .bg(theme.background)
            // Markdown in the code font; a title or an address as the
            // rest is written.
            .when(!part.one_line(), |field| field.font_family(CODE_FONT))
            // A press in the field makes its pane the one commands go to,
            // and leaves it the keyboard (the field's own press does not
            // go on to the pane, which would take it).
            .capture_any_mouse_down(
                cx.listener(move |this, _: &MouseDownEvent, _, cx| this.make_active(pane, cx)),
            )
            // A press in the margin around it gives it the keyboard too.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                    if let Some(index) = this.pane_index(pane)
                        && let Some(field) = this.issue_field_at(index)
                    {
                        field.update(cx, |field, cx| field.focus(window, cx));
                    }
                    cx.stop_propagation();
                }),
            )
            .on_action(cx.listener(move |this, _: &Save, _, cx| this.save_issue_edit(pane, cx)))
            .on_action(
                cx.listener(move |this, _: &ConfirmEdit, _, cx| this.save_issue_edit(pane, cx)),
            )
            .on_action(cx.listener(move |this, _: &CancelEdit, window, cx| {
                this.cancel_issue_edit(pane, window, cx)
            }))
            .child(field)
            .child(self.issue_spot(pane, "field"))
    }

    /// How far down the field of the active pane's tab is scrolled.
    pub fn issue_field_scroll(&self, cx: &App) -> Option<f32> {
        let field = self.issue_field_at(self.active_pane)?;
        Some(field.read(cx).scrolled())
    }

    /// The field of the tab shown in the pane at `index`, if a part of its
    /// task is being edited.
    pub(super) fn issue_field_at(&self, index: usize) -> Option<Entity<TextBox>> {
        let tab = self.panes.get(index)?.tab()?;
        Some(tab.issue_edit.as_ref()?.field.clone())
    }

    // ---- For tests ----

    /// The tab shown in the active pane and the task it shows, if it shows
    /// one.
    pub(super) fn active_issue(&self) -> Option<(&Tab, &Preview)> {
        let tab = self.panes.get(self.active_pane)?.tab()?;
        let preview = self.preview_by_id(tab.file)?;
        preview.issue()?;
        Some((tab, preview))
    }

    /// The task shown in the active pane, `#2 [Not started] title`.
    pub fn issue_shown(&self) -> Option<String> {
        let issue = &self.active_issue()?.1.issue()?.issue;
        Some(format!(
            "#{} [{}] {}",
            issue.number,
            issue.status.label(),
            issue.title
        ))
    }

    /// The name of the epic the head of the task shown in the active pane
    /// says it is in.
    pub fn issue_epic_shown(&self) -> Option<String> {
        let issue = &self.active_issue()?.1.issue()?.issue;
        self.epic_of(issue).cloned()
    }

    /// The description of the task shown in the active pane, as the tab
    /// has it.
    pub fn issue_description(&self) -> Option<String> {
        Some(self.active_issue()?.1.issue()?.issue.description.clone())
    }

    /// The summary of the task shown in the active pane, as the tab has
    /// it.
    pub fn issue_summary(&self) -> Option<String> {
        Some(self.active_issue()?.1.issue()?.issue.summary.clone())
    }

    /// When the task shown in the active pane was last changed, in
    /// milliseconds since 1970, as the tab has it.
    pub fn issue_updated(&self) -> Option<u64> {
        Some(self.active_issue()?.1.issue()?.issue.updated)
    }

    /// When the task shown in the active pane was last changed, as its
    /// head says it (`Updated just now`).
    pub fn issue_updated_label(&self) -> Option<String> {
        Some(updated_label(self.active_issue()?.1.issue()?.issue.updated))
    }

    /// Whether the description of the task shown in the active pane is
    /// shown, not folded away.
    pub fn issue_description_open(&self) -> Option<bool> {
        Some(self.active_issue()?.0.issue_open)
    }

    /// What the tab of the active pane shows of its task once made, an
    /// item to a line (`== Summary`, a block, a `!note`); the heading of a
    /// part being edited says `[editing]`, and what that part says is left
    /// out.
    pub fn issue_lines(&self) -> Option<Vec<String>> {
        let (tab, preview) = self.active_issue()?;
        let editing = tab
            .issue_edit
            .as_ref()
            .filter(|edit| edit.entry.is_none())
            .and_then(|edit| preview.part_items(edit.part));
        let mut lines = Vec::new();
        // The subtasks, the branch and links and the discussion have
        // accessors of their own.
        let subtasks = preview
            .part_items(IssuePart::Subtasks)
            .map(|(heading, _)| heading..preview.description_heading().unwrap_or(heading));
        let links = preview.links_items().unwrap_or(0..0);
        let folded = preview.folded_items(tab.issue_open);
        let discussion = preview.discussion_heading();
        let count = preview.item_count();
        for (item, line) in preview.item_lines(0..count).into_iter().enumerate() {
            if subtasks.as_ref().is_some_and(|items| items.contains(&item))
                || links.contains(&item)
                || folded.contains(&item)
                || discussion.is_some_and(|heading| item >= heading)
            {
                continue;
            }
            match &editing {
                Some((heading, _)) if *heading == item => lines.push(format!("{line} [editing]")),
                Some((_, items)) if items.contains(&item) => {}
                _ => lines.push(line),
            }
        }
        Some(lines)
    }

    /// The rows of the subtasks the tab of the active pane shows, once
    /// made, `#4 [In progress] title` each; `None` when it shows no task
    /// or one with no section of them (a subtask).
    pub fn issue_subtask_rows(&self) -> Option<Vec<String>> {
        let (_, preview) = self.active_issue()?;
        preview.subtasks_heading()?;
        let doc = preview.issue()?;
        Some(
            preview
                .subtask_ids()
                .into_iter()
                .filter_map(|id| doc.subtasks.iter().find(|sub| sub.id == id))
                .map(|sub| format!("#{} [{}] {}", sub.number, sub.status.label(), sub.title))
                .collect(),
        )
    }

    /// The entries of the discussion the tab of the active pane shows,
    /// once made, oldest first, `You · note: text` each (the text as it is
    /// written), with ` [editing]` after one being edited and ` [Delete?]`
    /// after one whose Delete asks; `None` when it shows no task.
    pub fn issue_discussion_rows(&self) -> Option<Vec<String>> {
        let (tab, preview) = self.active_issue()?;
        let doc = preview.issue()?;
        let editing = tab.issue_edit.as_ref().and_then(|edit| edit.entry.clone());
        Some(
            preview
                .entry_ids()
                .into_iter()
                .filter_map(|id| doc.thread.entries().iter().find(|e| e.id == id))
                .map(|entry| {
                    let mut line = format!(
                        "{} · {}: {}",
                        author_label(entry),
                        entry.kind_label(),
                        entry.text
                    );
                    if editing.as_deref() == Some(entry.id.as_str()) {
                        line.push_str(" [editing]");
                    }
                    if tab.entry_asking.as_deref() == Some(entry.id.as_str()) {
                        line.push_str(" [Delete?]");
                    }
                    line
                })
                .collect(),
        )
    }

    /// What is said under the heading of the discussion of the task shown
    /// in the active pane in place of entries (`No notes yet.`,
    /// `Reading…`, `The discussion could not be read.`), once made.
    pub fn issue_discussion_note(&self) -> Option<String> {
        Some(self.active_issue()?.1.discussion_note()?.to_string())
    }

    /// How many entries the heading of the discussion of the task shown in
    /// the active pane says it has (`3 entries`; empty while it is not
    /// known, or has none).
    pub fn issue_discussion_count(&self) -> Option<String> {
        match &self.active_issue()?.1.issue()?.thread {
            Discussion::Known(thread) => Some(entries_label(thread.entries.len())),
            _ => Some(String::new()),
        }
    }

    /// The id of the entry of the discussion of the task shown in the
    /// active pane at `index`, oldest first.
    pub fn issue_entry_id(&self, index: usize) -> Option<String> {
        let (_, preview) = self.active_issue()?;
        preview.entry_ids().get(index).map(|id| id.to_string())
    }

    /// How the subtasks of the task shown in the active pane stand, as
    /// the heading of their section says it.
    pub fn issue_subtask_progress(&self) -> Option<String> {
        let doc = self.active_issue()?.1.issue()?;
        Some(Progress::of(&doc.subtasks.iter().collect::<Vec<_>>()).words())
    }

    /// How the subtasks of the task shown in the active pane stand, as its
    /// head says it (`3/5 done`); empty with none.
    pub fn issue_progress_label(&self) -> Option<String> {
        let doc = self.active_issue()?.1.issue()?;
        Some(Progress::of(&doc.subtasks.iter().collect::<Vec<_>>()).label())
    }

    /// The task the subtask shown in the active pane names in its head,
    /// `#3 title`.
    pub fn issue_parent_shown(&self) -> Option<String> {
        let parent = self.active_issue()?.1.issue()?.parent.as_ref()?;
        Some(format!("#{} {}", parent.number, parent.title))
    }

    /// What is shown under the row of the subtask numbered `number` in the
    /// tab of the active pane, a block to a line (`!No description.` for
    /// none); `None` while it is not opened there.
    pub fn issue_subtask_lines(&self, number: u32) -> Option<Vec<String>> {
        let (tab, preview) = self.active_issue()?;
        let doc = preview.issue()?;
        let sub = doc.subtasks.iter().find(|sub| sub.number == number)?;
        if !tab.subtasks_open.contains(&sub.id) {
            return None;
        }
        let row = preview.subtask_at(preview.subtask_item(&sub.id)?)?;
        if row.blocks.is_empty() {
            return Some(vec!["!No description.".to_string()]);
        }
        Some(row.blocks.iter().map(|block| block.plain()).collect())
    }

    /// What is typed in the field of the tab shown in the active pane, if
    /// a part of its task is being edited.
    pub fn issue_editing(&self, cx: &App) -> Option<String> {
        let field = self.issue_field_at(self.active_pane)?;
        Some(field.read(cx).text().to_string())
    }

    /// Which part of the task shown in the active pane is being edited.
    pub fn issue_editing_part(&self) -> Option<IssuePart> {
        Some(self.active_issue()?.0.issue_edit.as_ref()?.part)
    }

    /// Whether the tab of the active pane says its last Save was refused.
    pub fn issue_save_refused(&self, cx: &App) -> bool {
        self.panes
            .get(self.active_pane)
            .and_then(|pane| pane.tab())
            .and_then(|tab| tab.issue_edit.as_ref())
            .is_some_and(|edit| {
                edit.refused
                    .as_deref()
                    .is_some_and(|refused| refused == edit.field.read(cx).text())
            })
    }

    /// Whether the field of the active pane's tab has the keyboard.
    pub fn issue_field_focused(&self, window: &Window, cx: &App) -> bool {
        self.issue_field_at(self.active_pane)
            .is_some_and(|field| field.read(cx).is_focused(window))
    }

    /// Types `text` into the field of the active pane's tab, as the system
    /// hands typed text over (letters of any script).
    pub fn type_in_issue(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(field) = self.issue_field_at(self.active_pane) {
            field.update(cx, |field, cx| {
                field.replace_text_in_range(None, text, window, cx)
            });
        }
    }

    /// Where the button `name` of the tab of the active pane's task was
    /// painted last (`status`, `summary-edit`, `summary-save`,
    /// `summary-cancel`, `description-toggle`, `description-edit`…, and
    /// `field`, the field being edited).
    pub fn issue_spot_bounds(&self, name: &str) -> Option<Bounds<Pixels>> {
        let pane = self.panes.get(self.active_pane)?.id;
        let spots = self.issue_spots.borrow();
        spots
            .iter()
            .find(|((at, spot), _)| *at == pane.0 && spot.as_ref() == name)
            .map(|(_, bounds)| *bounds)
    }

    /// The middle of the button `name` (as [`Editor::issue_spot_bounds`]
    /// names them), where it was painted last.
    pub fn issue_button(&self, name: &str) -> Option<(f32, f32)> {
        let center = self.issue_spot_bounds(name)?.center();
        Some((f32::from(center.x), f32::from(center.y)))
    }
}

/// How many entries a discussion has, as its heading says it: `1 entry`,
/// `3 entries`; nothing for none (a note says so under it).
fn entries_label(count: usize) -> String {
    match count {
        0 => String::new(),
        1 => "1 entry".to_string(),
        count => format!("{count} entries"),
    }
}

/// `Updated 2 h ago`, of a time in milliseconds since 1970, as the
/// sessions say it.
fn updated_label(updated: u64) -> String {
    format!("Updated {}", chats::ago(updated, chats::now()))
}
