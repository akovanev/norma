//! What can be done to the folder tree from its context menu: creating,
//! renaming and deleting files and folders, and adding and removing the
//! folders of the workspace.

use std::{
    io,
    path::{Path, PathBuf},
};

use gpui::{
    AnyElement, App, ClickEvent, ClipboardItem, Context, Div, KeyDownEvent, MouseDownEvent, Pixels,
    Point, PromptLevel, SharedString, Window, anchored, deferred, div, phi, prelude::*, px,
};

use super::{
    alert,
    editor::writes_settled,
    git_view::GitTarget,
    settings::{explorer_height, explorer_text},
    sidebar::{Sidebar, SidebarEvent},
    theme::theme,
};
use crate::{
    app::actions::AddFolder,
    model::{
        file_ops,
        file_tree::RootId,
        issues::{EpicSort, SortBy, Status},
        paths::display_name,
        text_field::TextField,
    },
};

/// Where deleted things go on this system.
pub(crate) const TRASH: &str = if cfg!(target_os = "macos") {
    "Trash"
} else {
    "Recycle Bin"
};
const MOVE_TO_TRASH: &str = if cfg!(target_os = "macos") {
    "Move to Trash"
} else {
    "Move to Recycle Bin"
};

/// An item of the context menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TreeCommand {
    NewFile,
    NewFolder,
    Rename,
    Delete,
    CopyPath,
    Reveal,
    AddFolder,
    RemoveFolder,
    // In the list of what git says is changed.
    OpenFile,
    Stage,
    Unstage,
    Discard,
    StageAll,
    UnstageAll,
    DiscardAll,
    // In the list of issues, with Rename and Delete.
    IssueStatus(Status),
    /// Into the epic at this place of the menu's `epics`.
    MoveToEpic(usize),
    MoveToNoEpic,
    /// A subtask of the task, typed in the field over the list.
    NewSubtask,
    /// A new chat linked to the task, last of the menu of a task or a
    /// subtask.
    ChatFromTask,
    // In the menu of an epic, with Rename.
    NewTaskInEpic,
    ArchiveEpic,
    UnarchiveEpic,
    RemoveEpic,
    // In the menu of the order of the epics.
    SortEpics(EpicSort),
    ShowArchived,
}

impl TreeCommand {
    pub fn label(self) -> &'static str {
        match self {
            Self::NewFile => "New File…",
            Self::NewFolder => "New Folder…",
            Self::Rename => "Rename…",
            Self::Delete => "Delete",
            Self::CopyPath => "Copy Path",
            Self::Reveal if cfg!(target_os = "macos") => "Reveal in Finder",
            Self::Reveal => "Show in File Explorer",
            Self::AddFolder => "Add Folder to Workspace…",
            Self::RemoveFolder => "Remove Folder from Workspace",
            Self::OpenFile => "Open File",
            Self::Stage => "Stage Changes",
            Self::Unstage => "Unstage Changes",
            Self::Discard => "Discard Changes…",
            Self::StageAll => "Stage All Changes",
            Self::UnstageAll => "Unstage All Changes",
            Self::DiscardAll => "Discard All Changes…",
            Self::IssueStatus(status) => status.label(),
            // The menu says which (`ContextMenu::label_of`).
            Self::MoveToEpic(_) => "Move to epic",
            Self::MoveToNoEpic => "Move to no epic",
            Self::NewSubtask => "New Subtask…",
            Self::ChatFromTask => "New Chat from Task",
            Self::NewTaskInEpic => "New Task…",
            Self::ArchiveEpic => "Archive",
            Self::UnarchiveEpic => "Unarchive",
            Self::RemoveEpic => "Remove…",
            Self::SortEpics(sort) => match (sort.by, sort.descending) {
                (SortBy::Name, false) => "Name A→Z",
                (SortBy::Name, true) => "Name Z→A",
                (SortBy::Date, false) => "Oldest first",
                (SortBy::Date, true) => "Newest first",
            },
            Self::ShowArchived => "Show archived",
        }
    }

    /// Whether it is of the menu of the order of the epics, which is
    /// opened on no row.
    pub fn orders_epics(self) -> bool {
        matches!(self, Self::SortEpics(_) | Self::ShowArchived)
    }
}

/// The row of the tree a context menu was opened on.
#[derive(Debug, Clone)]
pub struct Target {
    pub root: RootId,
    pub path: PathBuf,
    pub is_dir: bool,
    /// The row is one of the folders of the workspace.
    pub is_root: bool,
}

/// The menu shown by a right-click in the sidebar.
#[derive(Debug, Clone, Default)]
pub struct ContextMenu {
    /// Where in the window it was opened.
    pub position: Point<Pixels>,
    /// The row it was opened on, or `None` for the empty part of the sidebar.
    pub target: Option<Target>,
    /// The row of the list of changes it was opened on, if it was on one.
    pub git: Option<GitTarget>,
    /// The issue it was opened on, by id, if it was on one.
    pub issue: Option<String>,
    /// The epic it was opened on, by id, if it was on one.
    pub epic: Option<String>,
    /// The epics an issue can be moved to, id and name, as they were when
    /// it was opened: `MoveToEpic(n)` is the `n`th.
    pub epics: Vec<(String, String)>,
    /// The items drawn with a tick: what is chosen now.
    pub ticked: Vec<TreeCommand>,
    /// The items, top to bottom; `None` is a dividing line.
    pub items: Vec<Option<TreeCommand>>,
}

impl ContextMenu {
    /// What the item `command` says.
    pub fn label_of(&self, command: TreeCommand) -> String {
        match command {
            TreeCommand::MoveToEpic(index) => match self.epics.get(index) {
                Some((_, name)) => format!("Move to {name}"),
                None => command.label().to_string(),
            },
            _ => command.label().to_string(),
        }
    }

    /// Whether it is a menu of the list of issues: of an issue, of an
    /// epic, or of the order of the epics.
    pub fn is_of_issues(&self) -> bool {
        self.issue.is_some()
            || self.epic.is_some()
            || self.items.iter().flatten().any(|item| item.orders_epics())
    }

    /// The labels of its items, a tick before those chosen and `-` for a
    /// dividing line. For tests.
    pub fn labels(&self) -> Vec<String> {
        self.items
            .iter()
            .map(|item| match item {
                None => "-".to_string(),
                Some(command) if self.ticked.contains(command) => {
                    format!("✓ {}", self.label_of(*command))
                }
                Some(command) => self.label_of(*command),
            })
            .collect()
    }
}

/// What a name is being typed for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NameFor {
    NewFile,
    NewFolder,
    /// Renaming the file or folder at this path.
    Rename(PathBuf),
}

/// A name being typed in the sidebar, for a new file or folder or to rename
/// an existing one.
pub struct NameInput {
    pub purpose: NameFor,
    /// The folder the named item is, or will be, in.
    pub dir: PathBuf,
    /// The root folder it is being done under, for selecting the result.
    pub root: RootId,
    pub field: TextField,
    /// What is wrong with the name, once it has been refused.
    pub error: Option<String>,
}

impl Sidebar {
    /// Opens the context menu for the row at `index`, or for the empty part
    /// of the sidebar.
    pub(crate) fn open_context_menu(
        &mut self,
        index: Option<usize>,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        use TreeCommand::*;
        let target = index
            .and_then(|index| self.tree.rows().get(index))
            .map(|row| Target {
                root: row.root,
                path: row.path.clone(),
                is_dir: row.is_dir,
                is_root: row.depth == 0,
            });
        let items = match &target {
            // No Rename or Delete for a whole folder of the workspace: too
            // much to lose to a slip of the mouse.
            Some(target) if target.is_root => vec![
                Some(NewFile),
                Some(NewFolder),
                None,
                Some(CopyPath),
                Some(Reveal),
                None,
                Some(AddFolder),
                Some(RemoveFolder),
            ],
            Some(target) if target.is_dir => vec![
                Some(NewFile),
                Some(NewFolder),
                None,
                Some(Rename),
                Some(Delete),
                None,
                Some(CopyPath),
                Some(Reveal),
            ],
            Some(_) => vec![
                Some(Rename),
                Some(Delete),
                None,
                Some(CopyPath),
                Some(Reveal),
            ],
            // The empty part stands for the workspace as a whole.
            None if self.folder_to_remove().is_some() => {
                vec![Some(AddFolder), Some(RemoveFolder)]
            }
            None => vec![Some(AddFolder)],
        };
        if let Some(target) = &target {
            self.selected = Some((target.root, target.path.clone()));
        }
        self.context_menu = Some(ContextMenu {
            position,
            target,
            items,
            ..ContextMenu::default()
        });
        cx.notify();
    }

    /// Does what the context menu item `command` says to the row the menu
    /// was opened on.
    pub fn run_tree_command(
        &mut self,
        command: TreeCommand,
        target: Option<Target>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match (command, target) {
            // The workspace shows the picker, as for the same item of its menu.
            (TreeCommand::AddFolder, _) => window.dispatch_action(Box::new(AddFolder), cx),
            (TreeCommand::RemoveFolder, Some(target)) => self.remove_folder(target.root, cx),
            (TreeCommand::RemoveFolder, None) => {
                if let Some(root) = self.folder_to_remove() {
                    self.remove_folder(root, cx)
                }
            }
            (TreeCommand::NewFile, Some(target)) => {
                self.ask_for_name(NameFor::NewFile, &target, window, cx)
            }
            (TreeCommand::NewFolder, Some(target)) => {
                self.ask_for_name(NameFor::NewFolder, &target, window, cx)
            }
            (TreeCommand::Rename, Some(target)) => {
                self.ask_for_name(NameFor::Rename(target.path.clone()), &target, window, cx)
            }
            (TreeCommand::Delete, Some(target)) => self.confirm_delete(target.path, window, cx),
            (TreeCommand::CopyPath, Some(target)) => cx.write_to_clipboard(
                ClipboardItem::new_string(target.path.to_string_lossy().into_owned()),
            ),
            (TreeCommand::Reveal, Some(target)) => cx.reveal_path(&target.path),
            // The rest are for the list of changes; see `run_git_command`.
            (_, _) => {}
        }
    }

    /// Where the buttons above the tree make a new file or folder: the
    /// selected folder, or the folder the selected file is in, or the
    /// first folder of the workspace when nothing is selected. `None`
    /// with no folder open.
    pub fn new_item_target(&self) -> Option<Target> {
        let rows = self.tree.rows();
        let row = match &self.selected {
            // What is selected may be out of sight in a folder that was
            // closed since; then it is the nearest folder still listed.
            Some((root, selected)) => selected.ancestors().find_map(|path| {
                rows.iter()
                    .find(|row| row.is_dir && row.root == *root && row.path == path)
            }),
            None => None,
        };
        let row = row.or_else(|| rows.first())?;
        Some(Target {
            root: row.root,
            path: row.path.clone(),
            is_dir: true,
            is_root: row.depth == 0,
        })
    }

    /// What the New File and New Folder buttons above the tree do: the
    /// same as those items of the context menu, in [`Self::new_item_target`].
    pub fn new_item(&mut self, command: TreeCommand, window: &mut Window, cx: &mut Context<Self>) {
        self.context_menu = None;
        if let Some(target) = self.new_item_target() {
            self.run_tree_command(command, Some(target), window, cx);
        }
    }

    /// The folder that Remove Folder from Workspace takes out when the menu
    /// was opened on the empty part of the sidebar: the one the selected row
    /// is in, or the only one there is. With several folders and nothing
    /// selected there is no saying which is meant.
    fn folder_to_remove(&self) -> Option<RootId> {
        if let Some((root, _)) = &self.selected {
            return Some(*root);
        }
        let mut roots = self.tree.rows().iter().filter(|row| row.depth == 0);
        let only = roots.next()?;
        roots.next().is_none().then_some(only.root)
    }

    /// Takes one of the folders out of the workspace. Nothing on disk is
    /// touched, and a file that is open stays open.
    pub fn remove_folder(&mut self, root: RootId, cx: &mut Context<Self>) {
        self.tree.remove_root(root);
        if self.selected.as_ref().is_some_and(|(id, _)| *id == root) {
            self.selected = None;
        }
        if self
            .name_input
            .as_ref()
            .is_some_and(|input| input.root == root)
        {
            self.name_input = None;
        }
        self.search_again(cx);
        cx.emit(SidebarEvent::FoldersChanged);
        cx.notify();
    }

    /// Shows the field for typing a name in the sidebar.
    fn ask_for_name(
        &mut self,
        purpose: NameFor,
        target: &Target,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (dir, name) = match &purpose {
            // The new item goes in the folder that was clicked, which is
            // opened so that it can be seen arriving.
            NameFor::NewFile | NameFor::NewFolder => {
                if let Some(read) = self.tree.expand(target.root, &target.path) {
                    self.load(read, cx);
                }
                (target.path.clone(), String::new())
            }
            NameFor::Rename(path) => {
                let Some(dir) = path.parent() else { return };
                (dir.to_path_buf(), display_name(path))
            }
        };
        self.name_input = Some(NameInput {
            purpose,
            dir,
            root: target.root,
            field: TextField::new(&name),
            error: None,
        });
        window.focus(&self.name_focus, cx);
        cx.notify();
    }

    fn name_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(input) = &mut self.name_input else {
            return;
        };
        let keystroke = &event.keystroke;
        let modifiers = keystroke.modifiers;
        // Ctrl+Alt is how some keyboards type characters; plain Ctrl or the
        // platform key means a shortcut.
        let is_shortcut = modifiers.platform || (modifiers.control && !modifiers.alt);
        match keystroke.key.as_str() {
            "enter" => return self.commit_name(window, cx),
            "escape" => {
                self.name_input = None;
                cx.notify();
                return;
            }
            "backspace" => input.field.backspace(),
            "delete" => input.field.delete(),
            "left" => input.field.move_left(),
            "right" => input.field.move_right(),
            "home" => input.field.move_to_start(),
            "end" => input.field.move_to_end(),
            // Tab types a character on some systems; a name has no use for it.
            "tab" => return,
            _ => match &keystroke.key_char {
                Some(typed) if !is_shortcut => input.field.insert(typed),
                _ => return,
            },
        }
        input.error = None;
        cx.stop_propagation();
        cx.notify();
    }

    /// Creates or renames with the name that was typed. The field stays
    /// open, saying what is wrong, if that can't be done.
    fn commit_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(input) = &mut self.name_input else {
            return;
        };
        let name = input.field.text().to_string();
        if let Err(problem) = file_ops::validate_name(&name) {
            input.error = Some(problem.to_string());
            cx.notify();
            return;
        }
        let purpose = input.purpose.clone();
        let dir = input.dir.clone();
        let root = input.root;
        // A file being renamed is not written meanwhile: a write would go
        // to the old name. One going on is waited for.
        let held: Vec<PathBuf> = match &purpose {
            NameFor::Rename(path) => vec![path.clone()],
            _ => Vec::new(),
        };
        self.editor
            .update(cx, |editor, _| editor.hold_writes(&held));
        let editor = self.editor.clone();

        cx.spawn_in(window, async move |this, cx| {
            writes_settled(&editor, &held, cx).await;
            let result = cx
                .background_spawn({
                    let (purpose, dir, name) = (purpose.clone(), dir.clone(), name.clone());
                    async move {
                        match &purpose {
                            NameFor::NewFile => file_ops::create_file(&dir, &name),
                            NameFor::NewFolder => file_ops::create_folder(&dir, &name),
                            NameFor::Rename(path) => file_ops::rename(path, &name),
                        }
                    }
                })
                .await;
            this.update_in(cx, |this, window, cx| {
                match result {
                    Ok(path) => this.named(purpose, root, &dir, path, cx),
                    Err(error) => {
                        if let Some(input) = &mut this.name_input {
                            input.error = Some(explain_error(&error, &name));
                            cx.notify();
                        }
                    }
                }
                // The files have their new names now: what waited is
                // written there.
                this.editor
                    .update(cx, |editor, cx| editor.release_writes(&held, window, cx));
            })
            .ok();
        })
        .detach();
    }

    /// Brings the window up to date after `path` was created or renamed to.
    fn named(
        &mut self,
        purpose: NameFor,
        root: RootId,
        dir: &Path,
        path: PathBuf,
        cx: &mut Context<Self>,
    ) {
        self.name_input = None;
        self.selected = Some((root, path.clone()));
        match purpose {
            NameFor::NewFile => self.editor.update(cx, |editor, cx| editor.open(path, cx)),
            NameFor::NewFolder => {}
            NameFor::Rename(old) => {
                // An open file may be the renamed one, or inside it.
                self.editor
                    .update(cx, |editor, cx| editor.renamed(&old, &path, cx));
            }
        }
        self.refresh(dir, cx);
        cx.notify();
    }

    /// Asks whether to delete `path`, and does it if the answer is yes.
    pub(crate) fn confirm_delete(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.confirm_delete_then(path, |_| {}, window, cx);
    }

    /// Asks whether to delete `path`, and does it if the answer is yes,
    /// then calls `done` once it is gone.
    pub(crate) fn confirm_delete_then(
        &mut self,
        path: PathBuf,
        done: impl FnOnce(&mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.spawn_in(window, async move |this, cx| {
            // The disk is asked what is there, but not on this thread: the
            // row may be of the git list, which does not know.
            let is_dir = cx
                .background_spawn({
                    let path = path.clone();
                    async move { path.is_dir() }
                })
                .await;
            let answer = this.update_in(cx, |this, window, cx| {
                let name = display_name(&path);
                let mut detail = if is_dir {
                    format!("The folder and everything in it will be moved to the {TRASH}.")
                } else {
                    format!("The file will be moved to the {TRASH}.")
                };
                // What goes to the Trash is the file as it is on disk.
                let unsaved = this.editor.read(cx).unsaved_paths();
                if unsaved.iter().any(|unsaved| unsaved.starts_with(&path)) {
                    detail.push_str(" Changes you have not saved will be lost.");
                }
                window.prompt(
                    PromptLevel::Warning,
                    &format!("Delete “{name}”?"),
                    Some(&detail),
                    &[MOVE_TO_TRASH, "Cancel"],
                    cx,
                )
            });
            let Ok(answer) = answer else {
                return;
            };
            if answer.await == Ok(0) {
                this.update_in(cx, |this, window, cx| {
                    this.delete_then(path, done, window, cx)
                })
                .ok();
            }
        })
        .detach();
    }

    /// Moves the file or folder at `path` to the Trash, without asking.
    pub fn delete(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.delete_then(path, |_| {}, window, cx);
    }

    /// Moves the file or folder at `path` to the Trash, without asking,
    /// then calls `done` if it is gone.
    pub fn delete_then(
        &mut self,
        path: PathBuf,
        done: impl FnOnce(&mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let trash = self.trash;
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_spawn({
                    let path = path.clone();
                    async move { trash(&path) }
                })
                .await;
            this.update_in(cx, |this, window, cx| match result {
                Ok(()) => {
                    this.deleted(&path, cx);
                    done(cx);
                }
                Err(error) => alert(
                    &format!("“{}” could not be deleted.", display_name(&path)),
                    &error.to_string(),
                    window,
                    cx,
                ),
            })
            .ok();
        })
        .detach();
    }

    /// Brings the window up to date after `path` was deleted.
    pub(crate) fn deleted(&mut self, path: &Path, cx: &mut Context<Self>) {
        if self
            .selected
            .as_ref()
            .is_some_and(|(_, selected)| selected.starts_with(path))
        {
            self.selected = None;
        }
        // An open file may be the deleted one, or inside it.
        self.editor
            .update(cx, |editor, cx| editor.deleted(path, cx));
        if let Some(dir) = path.parent() {
            self.refresh(dir, cx);
        }
        // One change fewer, if git knew of it.
        self.refresh_git(cx);
        cx.notify();
    }

    /// Reads the folder `dir` again wherever the tree shows it.
    pub(crate) fn refresh(&mut self, dir: &Path, cx: &mut Context<Self>) {
        for read in self.tree.refresh(dir) {
            self.load(read, cx);
        }
    }

    pub(crate) fn render_context_menu(
        &self,
        menu: &ContextMenu,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = theme();
        let ticks = !menu.ticked.is_empty();
        let items = menu.items.iter().enumerate().map(|(index, item)| {
            let Some(command) = *item else {
                return div().my_1().h(px(1.)).bg(theme.border).into_any_element();
            };
            let target = menu.target.clone();
            let git = menu.git.clone();
            let issue = menu.issue.clone();
            let epic = menu.epic.clone();
            let epics = menu.epics.clone();
            let ticked = menu.ticked.contains(&command);
            div()
                .id(("context-item", index))
                .px_3()
                .py_1()
                .flex()
                .hover(|style| style.bg(theme.accent).text_color(theme.on_accent))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.context_menu = None;
                    cx.notify();
                    if command.orders_epics() {
                        return this.order_epics(command, cx);
                    }
                    match (issue.clone(), epic.clone(), git.clone()) {
                        (Some(issue), _, _) => {
                            this.run_issue_command(command, issue, &epics, window, cx)
                        }
                        (None, Some(epic), _) => this.run_epic_command(command, epic, window, cx),
                        (None, None, Some(git)) => this.run_git_command(command, git, window, cx),
                        (None, None, None) => {
                            this.run_tree_command(command, target.clone(), window, cx)
                        }
                    }
                }))
                // A column for the ticks, where there are any.
                .when(ticks, |row| {
                    row.child(
                        div()
                            .w(px(16.))
                            .flex_none()
                            .child(if ticked { "✓" } else { "" }),
                    )
                })
                .child(SharedString::from(menu.label_of(command)))
                .into_any_element()
        });
        let list = div()
            .min_w(px(220.))
            // A menu, at the size of the window's menus whatever size was
            // chosen for the sidebar it is drawn from, and as tall a row
            // wherever it is drawn (the left panel's lines are closer).
            .text_size(px(13.))
            .line_height(phi())
            .py_1()
            .flex()
            .flex_col()
            .bg(theme.sidebar)
            .border_1()
            .border_color(theme.border)
            .rounded_sm()
            .shadow_md()
            .occlude()
            .children(items);
        // Opens at the mouse, moved as needed to fit inside the window.
        deferred(
            anchored()
                .position(menu.position)
                .snap_to_window_with_margin(px(4.))
                .child(list),
        )
        .with_priority(1)
        .into_any_element()
    }

    /// The field for typing a name, shown above the tree.
    pub(crate) fn render_name_input(&self, input: &NameInput, cx: &mut Context<Self>) -> Div {
        let theme = theme();
        let label = match &input.purpose {
            NameFor::NewFile => format!("New file in “{}”", display_name(&input.dir)),
            NameFor::NewFolder => format!("New folder in “{}”", display_name(&input.dir)),
            NameFor::Rename(path) => format!("Rename “{}”", display_name(path)),
        };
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
                    .text_size(explorer_text(11.))
                    .text_color(theme.text_muted)
                    .child(label),
            )
            .child(
                div()
                    .id("name-input")
                    .track_focus(&self.name_focus)
                    .key_context("NameInput")
                    .on_key_down(cx.listener(Self::name_key_down))
                    // A click anywhere else gives up on the name.
                    .on_mouse_down_out(cx.listener(|this, _: &MouseDownEvent, _, cx| {
                        this.name_input = None;
                        cx.notify();
                    }))
                    .h(px(explorer_height(24.)))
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
                            .child(before.to_string()),
                    )
                    .child(
                        div()
                            .flex_none()
                            .w(px(1.))
                            .h(px(explorer_height(14.)))
                            .bg(theme.text),
                    )
                    .child(
                        div()
                            .flex_none()
                            .whitespace_nowrap()
                            .child(after.to_string()),
                    ),
            )
            .children(input.error.as_ref().map(|error| {
                div()
                    .text_size(explorer_text(11.))
                    .text_color(theme.error)
                    .child(error.clone())
            }))
            .children(input.error.is_none().then(|| {
                div()
                    .text_size(explorer_text(11.))
                    .text_color(theme.text_muted)
                    .child("Enter to confirm, Esc to cancel")
            }))
    }
}

/// Why creating or renaming `name` failed, in words for the user.
fn explain_error(error: &io::Error, name: &str) -> String {
    match error.kind() {
        io::ErrorKind::AlreadyExists => format!("“{name}” already exists."),
        io::ErrorKind::PermissionDenied => "You don't have permission to do that here.".into(),
        io::ErrorKind::NotFound => "The folder is no longer there.".into(),
        _ => error.to_string(),
    }
}
