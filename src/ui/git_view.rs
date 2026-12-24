//! What git says of the open folders: the colours of the names in the
//! tree, and the sidebar's list of what is changed and what is staged.
//!
//! Git is asked on a background thread (`model::git` runs the `git`
//! program) whenever the folders or something in them changed.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use gpui::{
    ClickEvent, ClipboardItem, Context, Div, Hsla, KeyDownEvent, MouseButton, MouseDownEvent,
    Pixels, Point, PromptLevel, SharedString, Stateful, Window, div, prelude::*, px, uniform_list,
};

use super::{
    alert,
    editor::{DiffSource, writes_settled},
    layout::row_height,
    settings::{explorer_height, explorer_text},
    sidebar::Sidebar,
    theme::theme,
    tree_actions::{ContextMenu, TreeCommand},
};
use crate::{
    app::actions::Paste,
    model::{
        git::{self, Change, PathState, RepoStatus},
        paths::display_name,
        text_field::TextField,
        watch::DiskChange,
    },
};

/// How wide the buttons that pull and push are.
const PUSH_WIDTH: f32 = 72.;
const PULL_WIDTH: f32 = 72.;

/// What is known from git of the open folders.
#[derive(Default)]
pub(crate) struct Git {
    /// The repositories the open folders are in, each once.
    repos: Vec<RepoStatus>,
    /// The rows of the list, made from `repos`.
    rows: Vec<GitRow>,
    /// Git is being asked right now.
    reading: bool,
    /// Something changed while git was being asked: ask again after.
    stale: bool,
    /// The message typed for the next commit of each repository, by its
    /// top folder.
    messages: HashMap<PathBuf, TextField>,
    /// The repository whose message has, or last had, the keyboard.
    typing_in: Option<PathBuf>,
    /// What is being done that takes a while, in words to show: a commit
    /// or a push or a pull. One at a time.
    busy: Option<&'static str>,
}

/// A row of the sidebar's list of changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitRow {
    /// The name of a repository and the branch it is on.
    Repo { name: String, branch: String },
    /// The field for the message of the next commit of a repository.
    Message {
        /// Index of the repository among the ones known.
        repo: usize,
    },
    /// The buttons that commit and push.
    Actions { repo: usize },
    /// "Staged Changes" or "Changes", and how many there are.
    Section {
        repo: usize,
        staged: bool,
        count: usize,
    },
    /// A file that is changed.
    File {
        repo: usize,
        path: PathBuf,
        name: String,
        /// The folder it is in, from the top of the repository.
        folder: String,
        change: Change,
        staged: bool,
    },
}

/// The row of the list of changes a context menu was opened on. It names
/// the repository and the file, not the place in the list, which is made
/// again whenever git is asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitTarget {
    File {
        /// The top folder of the repository.
        root: PathBuf,
        path: PathBuf,
        change: Change,
        staged: bool,
    },
    /// All that is staged, or all that is not, in a repository.
    Section { root: PathBuf, staged: bool },
}

/// The colour of a name by what git says of it.
pub(crate) fn state_color(state: PathState) -> Hsla {
    let theme = theme();
    match state {
        PathState::Ignored => theme.git_ignored,
        PathState::Changed(change) => change_color(change),
    }
}

fn change_color(change: Change) -> Hsla {
    let theme = theme();
    match change {
        Change::Modified | Change::Renamed => theme.git_modified,
        Change::Added => theme.git_added,
        Change::Untracked => theme.git_untracked,
        Change::Deleted => theme.git_deleted,
        Change::Conflicted => theme.git_conflicted,
    }
}

impl Sidebar {
    /// What git says of `path`, if it is in a repository and is anything
    /// but unchanged.
    pub fn git_state(&self, path: &Path, is_dir: bool) -> Option<PathState> {
        self.git
            .repos
            .iter()
            .find(|repo| repo.contains(path))?
            .state_of(path, is_dir)
    }

    /// The rows of the list of changes.
    pub fn git_rows(&self) -> &[GitRow] {
        &self.git.rows
    }

    /// Whether git is being asked right now, or is about to be. For tests,
    /// to wait for what it says.
    pub fn git_is_reading(&self) -> bool {
        self.git.reading
    }

    /// Asks git again what is changed in the open folders. It is asked on
    /// a background thread, one question at a time.
    pub fn refresh_git(&mut self, cx: &mut Context<Self>) {
        if self.git.reading {
            self.git.stale = true;
            return;
        }
        self.git.reading = true;
        let folders = self.tree.roots().to_vec();
        cx.spawn(async move |this, cx| {
            let repos = cx
                .background_spawn(async move {
                    let mut repos: Vec<RepoStatus> = Vec::new();
                    for folder in &folders {
                        // A folder git can't be asked about is shown as one
                        // that is in no repository.
                        if let Ok(Some(status)) = git::status(folder)
                            && !repos.iter().any(|repo| repo.root == status.root)
                        {
                            repos.push(status);
                        }
                    }
                    repos
                })
                .await;
            this.update(cx, |this, cx| {
                this.git.reading = false;
                this.git.rows = rows_of(&repos);
                this.git.repos = repos;
                // The rows of the tasks' branches say what git says now.
                this.tell_issue_git(cx);
                // What git has staged of the open files may be another
                // text now.
                let editor = this.editor.clone();
                editor.update(cx, |editor, cx| {
                    let listed = |path: &Path| {
                        matches!(this.git_state(path, false), Some(PathState::Changed(_)))
                    };
                    editor.git_changed(listed, cx);
                    // And what is shown of how files changed follows.
                    editor.refresh_diffs(|path, staged| this.diff_source(path, staged), cx);
                });
                if std::mem::take(&mut this.git.stale) {
                    this.refresh_git(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Asks git again if `change` on disk could have changed its answer.
    pub(crate) fn git_disk_changed(&mut self, change: &DiskChange, cx: &mut Context<Self>) {
        // Git's own files change all the time while it works, and as it is
        // asked; only a few of them say that something is different.
        // And what git is told to ignore changes nothing it says: a build
        // writes thousands of such files.
        let matters = |path: &PathBuf| {
            let inside_git = path.components().any(|part| part.as_os_str() == ".git");
            if inside_git {
                return git::is_status_file(path);
            }
            self.git_state(path, false) != Some(PathState::Ignored)
        };
        if change.anything || change.paths.iter().any(matters) {
            self.refresh_git(cx);
        }
    }

    /// Stages the file of the row at `index` of the list, or takes it out
    /// of what is staged.
    pub fn toggle_staged(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(GitRow::File {
            repo, path, staged, ..
        }) = self.git.rows.get(index)
        else {
            return;
        };
        let Some(status) = self.git.repos.get(*repo) else {
            return;
        };
        self.set_staged(
            status.root.clone(),
            vec![path.clone()],
            !*staged,
            window,
            cx,
        );
    }

    /// Stages `paths` of the repository at `root`, or with `stage` off
    /// takes them out of what is staged.
    fn set_staged(
        &mut self,
        root: PathBuf,
        mut paths: Vec<PathBuf>,
        stage: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A staged rename is two changes: the new name added and the old
        // one removed. Both are taken back together.
        if !stage && let Some(status) = self.git.repos.iter().find(|repo| repo.root == root) {
            let old: Vec<PathBuf> = status
                .staged()
                .filter(|entry| paths.contains(&entry.path))
                .filter_map(|entry| entry.renamed_from.clone())
                .collect();
            paths.extend(old);
        }
        if paths.is_empty() {
            return;
        }
        cx.spawn_in(window, async move |this, cx| {
            let done = cx
                .background_spawn(async move {
                    if stage {
                        git::stage(&root, &paths)
                    } else {
                        git::unstage(&root, &paths)
                    }
                })
                .await;
            this.update_in(cx, |this, window, cx| {
                if let Err(error) = done {
                    let message = if stage {
                        "Couldn't stage the changes"
                    } else {
                        "Couldn't unstage the changes"
                    };
                    alert(message, &error.to_string(), window, cx);
                }
                this.refresh_git(cx);
            })
            .ok();
        })
        .detach();
    }

    /// Stages every file under Changes of the repository at `repo`, or with
    /// `staged` on takes every file under Staged Changes out of what is
    /// staged. Does nothing while git is busy.
    pub fn stage_section(
        &mut self,
        repo: usize,
        staged: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.git.busy.is_some() {
            return;
        }
        let Some(status) = self.git.repos.get(repo) else {
            return;
        };
        let root = status.root.clone();
        let paths: Vec<PathBuf> = if staged {
            status.staged().map(|entry| entry.path.clone()).collect()
        } else {
            status.unstaged().map(|entry| entry.path.clone()).collect()
        };
        // `set_staged` adds the old names of staged renames.
        self.set_staged(root, paths, !staged, window, cx);
    }

    // ---- Committing, pushing and pulling ----

    /// What is typed as the message of the next commit of the repository
    /// at `repo` of the ones known.
    pub fn commit_message(&self, repo: usize) -> &str {
        self.git
            .repos
            .get(repo)
            .and_then(|status| self.git.messages.get(&status.root))
            .map_or("", TextField::text)
    }

    /// What is being done that takes a while, if anything is: a commit or
    /// a push.
    pub fn git_is_busy(&self) -> bool {
        self.git.busy.is_some()
    }

    /// Git is doing `busy` now (in words), or nothing that takes a while.
    /// The rows of the tasks' branches are told: none is made meanwhile.
    pub(crate) fn set_git_busy(&mut self, busy: Option<&'static str>, cx: &mut Context<Self>) {
        self.git.busy = busy;
        self.tell_issue_git(cx);
        cx.notify();
    }

    /// The repository the first folder (by name) is in, as git last said.
    pub(crate) fn first_repo(&self) -> Option<&RepoStatus> {
        let first = self.tree.roots().first()?;
        self.git.repos.iter().find(|repo| repo.contains(first))
    }

    /// Gives the keyboard to the message of the repository at `repo`.
    pub fn focus_message(&mut self, repo: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(status) = self.git.repos.get(repo) else {
            return;
        };
        self.git.typing_in = Some(status.root.clone());
        window.focus(&self.message_focus, cx);
        cx.notify();
    }

    /// Commits in the repository at `repo`, with the message typed for it:
    /// what is staged, or every change when nothing is. Does nothing
    /// without a message or without anything to commit.
    pub fn commit(&mut self, repo: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(status) = self.git.repos.get(repo) else {
            return;
        };
        let Some(all) = commit_takes_all(status) else {
            return;
        };
        let root = status.root.clone();
        let message = self.commit_message(repo).trim().to_string();
        if message.is_empty() || self.git.busy.is_some() {
            return;
        }
        self.set_git_busy(Some("Committing…"), cx);
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let done = cx
                .background_spawn({
                    let root = root.clone();
                    async move { git::commit(&root, &message, all) }
                })
                .await;
            this.update_in(cx, |this, window, cx| {
                this.set_git_busy(None, cx);
                match done {
                    // The message has been used.
                    Ok(()) => {
                        this.git.messages.remove(&root);
                    }
                    Err(error) => alert("Couldn't commit", &error.to_string(), window, cx),
                }
                this.refresh_git(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Pushes the branch of the repository at `repo` to where it goes.
    pub fn push(&mut self, repo: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(status) = self.git.repos.get(repo) else {
            return;
        };
        if !status.can_push() || self.git.busy.is_some() {
            return;
        }
        let root = status.root.clone();
        self.set_git_busy(Some("Pushing…"), cx);
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let done = cx.background_spawn(async move { git::push(&root) }).await;
            this.update_in(cx, |this, window, cx| {
                this.set_git_busy(None, cx);
                if let Err(error) = done {
                    alert("Couldn't push", &error.to_string(), window, cx);
                }
                this.refresh_git(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Brings what the branch follows into it, by fast-forward only (the
    /// repository at `repo`). A pull rewrites files on disk, so it is
    /// refused while an open file of the repository has changes that are
    /// not saved; otherwise the editor's writes to files of the repository
    /// are held until the pull is done, and the open files are read again
    /// after it (one typed in meanwhile is not, and its next save finds the
    /// file changed on disk and asks).
    pub fn pull(&mut self, repo: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(status) = self.git.repos.get(repo) else {
            return;
        };
        if !status.can_pull() || self.git.busy.is_some() {
            return;
        }
        let root = status.root.clone();
        let (unsaved, open) = {
            let editor = self.editor.read(cx);
            let under = |paths: Vec<PathBuf>| -> Vec<PathBuf> {
                paths
                    .into_iter()
                    .filter(|path| status.contains(path))
                    .collect()
            };
            (under(editor.unsaved_paths()), under(editor.open_paths()))
        };
        if !unsaved.is_empty() {
            let names: Vec<String> = unsaved.iter().map(|path| display_name(path)).collect();
            alert(
                "Couldn't pull",
                &format!(
                    "These files have changes that are not saved yet: {}. \
                     Save or close them first.",
                    names.join(", ")
                ),
                window,
                cx,
            );
            return;
        }
        // No write of the editor's is to land on what the pull puts there,
        // neither one that starts now nor one that is going on.
        let mut held = open.clone();
        held.push(root.clone());
        self.editor
            .update(cx, |editor, _| editor.hold_writes(&held));
        self.set_git_busy(Some("Pulling…"), cx);
        cx.notify();
        let editor = self.editor.clone();
        cx.spawn_in(window, async move |this, cx| {
            writes_settled(&editor, &held, cx).await;
            let done = cx.background_spawn(async move { git::pull(&root) }).await;
            this.update_in(cx, |this, window, cx| {
                this.set_git_busy(None, cx);
                this.editor.update(cx, |editor, cx| {
                    // Files with changes typed since are left as they are.
                    editor.read_again(&open, cx);
                    editor.release_writes(&held, window, cx);
                });
                // New and removed files are in the tree again.
                for read in this.tree.refresh_all() {
                    this.load(read, cx);
                }
                if let Err(error) = done {
                    alert("Couldn't pull", &error.to_string(), window, cx);
                }
                this.refresh_git(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Keys typed in the message of a commit.
    fn message_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(root) = self.git.typing_in.clone() else {
            return;
        };
        let keystroke = &event.keystroke;
        let modifiers = keystroke.modifiers;
        // Ctrl+Alt is how some keyboards type characters; plain Ctrl or the
        // platform key means a shortcut.
        let is_shortcut = modifiers.platform || (modifiers.control && !modifiers.alt);
        let field = self.git.messages.entry(root.clone()).or_default();
        match keystroke.key.as_str() {
            "enter" => {
                if let Some(repo) = self.git.repos.iter().position(|repo| repo.root == root) {
                    self.commit(repo, window, cx);
                }
            }
            "escape" => window.blur(cx),
            "backspace" => field.backspace(),
            "delete" => field.delete(),
            "left" => field.move_left(),
            "right" => field.move_right(),
            "home" => field.move_to_start(),
            "end" => field.move_to_end(),
            "tab" => return,
            _ => match &keystroke.key_char {
                Some(typed) if !is_shortcut => field.insert(typed),
                _ => return,
            },
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// Types what is on the clipboard into the message, on one line.
    fn paste_into_message(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.git.typing_in.clone() else {
            return;
        };
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
            self.git.messages.entry(root).or_default().insert(&line);
            cx.notify();
        }
    }

    // ---- The context menu ----

    /// Opens the context menu for the row at `index` of the list, if it is
    /// one that has something to offer.
    pub fn open_git_menu(&mut self, index: usize, position: Point<Pixels>, cx: &mut Context<Self>) {
        use TreeCommand::*;
        let root_of = |repo: &usize| self.git.repos.get(*repo).map(|repo| repo.root.clone());
        let (target, items) = match self.git.rows.get(index) {
            Some(GitRow::File {
                repo,
                path,
                change,
                staged,
                ..
            }) => {
                let Some(root) = root_of(repo) else { return };
                // A file that is gone can't be shown.
                let there = *change != Change::Deleted;
                let mut items = Vec::new();
                if there {
                    items.push(Some(OpenFile));
                }
                items.push(Some(if *staged { Unstage } else { Stage }));
                match change {
                    _ if *staged => {}
                    // Git can't bring back what it never had: a new file
                    // is deleted as any file is.
                    Change::Untracked => items.push(Some(Delete)),
                    // Settled by hand, then staged.
                    Change::Conflicted => {}
                    _ => items.push(Some(Discard)),
                }
                items.extend([None, Some(CopyPath)]);
                if there {
                    items.push(Some(Reveal));
                }
                let target = GitTarget::File {
                    root,
                    path: path.clone(),
                    change: *change,
                    staged: *staged,
                };
                (target, items)
            }
            Some(GitRow::Section {
                repo,
                staged,
                count,
            }) if *count > 0 => {
                let Some(root) = root_of(repo) else { return };
                let items = if *staged {
                    vec![Some(UnstageAll)]
                } else {
                    vec![Some(StageAll), Some(DiscardAll)]
                };
                let target = GitTarget::Section {
                    root,
                    staged: *staged,
                };
                (target, items)
            }
            _ => return,
        };
        self.context_menu = Some(ContextMenu {
            position,
            git: Some(target),
            items,
            ..ContextMenu::default()
        });
        cx.notify();
    }

    /// Does what the context menu item `command` says to the row of the
    /// list the menu was opened on.
    pub fn run_git_command(
        &mut self,
        command: TreeCommand,
        target: GitTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match target {
            GitTarget::File {
                root, path, change, ..
            } => match command {
                TreeCommand::OpenFile => self.editor.update(cx, |editor, cx| editor.open(path, cx)),
                TreeCommand::Stage => self.set_staged(root, vec![path], true, window, cx),
                TreeCommand::Unstage => self.set_staged(root, vec![path], false, window, cx),
                TreeCommand::Discard => {
                    self.confirm_discard(root, vec![(path, change)], window, cx)
                }
                TreeCommand::Delete => self.confirm_delete(path, window, cx),
                TreeCommand::CopyPath => cx.write_to_clipboard(ClipboardItem::new_string(
                    path.to_string_lossy().into_owned(),
                )),
                TreeCommand::Reveal => cx.reveal_path(&path),
                _ => {}
            },
            GitTarget::Section { root, staged } => {
                let Some(status) = self.git.repos.iter().find(|repo| repo.root == root) else {
                    return;
                };
                match command {
                    TreeCommand::StageAll if !staged => {
                        let paths = status.unstaged().map(|entry| entry.path.clone());
                        self.set_staged(root, paths.collect(), true, window, cx)
                    }
                    TreeCommand::UnstageAll if staged => {
                        let paths = status.staged().map(|entry| entry.path.clone());
                        self.set_staged(root, paths.collect(), false, window, cx)
                    }
                    TreeCommand::DiscardAll if !staged => {
                        let changes = status
                            .unstaged()
                            .filter_map(|entry| Some((entry.path.clone(), entry.unstaged?)))
                            .collect();
                        self.confirm_discard(root, changes, window, cx)
                    }
                    _ => {}
                }
            }
        }
    }

    // ---- Taking changes back ----

    /// Asks whether to take back `changes`, each a file and how it is
    /// changed, in the repository at `root`; and does if the answer is yes.
    fn confirm_discard(
        &mut self,
        root: PathBuf,
        changes: Vec<(PathBuf, Change)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let new = changes
            .iter()
            .filter(|(_, change)| *change == Change::Untracked)
            .count();
        let changed = changes
            .iter()
            .filter(|(_, change)| restores(*change))
            .count();
        let files = |count: usize, one: &str, many: &str| {
            if count == 1 {
                format!("1 {one}")
            } else {
                format!("{count} {many}")
            }
        };
        let (message, mut detail) = match changes.as_slice() {
            [] => return,
            [(path, change)] if restores(*change) => (
                format!("Discard the changes in “{}”?", display_name(path)),
                "The file goes back to how git has it. This can't be undone.".to_string(),
            ),
            _ if changed == 0 && new == 0 => return,
            _ => (
                "Discard all changes?".to_string(),
                if changed > 0 {
                    format!(
                        "{} back to how git has them. This can't be undone.",
                        files(changed, "changed file goes", "changed files go")
                    )
                } else {
                    String::new()
                },
            ),
        };
        if new > 0 {
            if !detail.is_empty() {
                detail.push(' ');
            }
            detail.push_str(&format!(
                "{} moved to the {}.",
                files(new, "new file is", "new files are"),
                super::tree_actions::TRASH
            ));
        }
        let answer = window.prompt(
            PromptLevel::Warning,
            &message,
            Some(&detail),
            &["Discard", "Cancel"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if answer.await == Ok(0) {
                this.update_in(cx, |this, window, cx| {
                    this.discard(root, changes, window, cx)
                })
                .ok();
            }
        })
        .detach();
    }

    /// Takes back `changes`, each a file and how it is changed, in the
    /// repository at `root`, without asking: a changed or deleted file is
    /// again as git has it, and a new one goes to the Trash. A conflict is
    /// left as it is. What was typed in such a file and not saved yet goes
    /// too.
    pub fn discard(
        &mut self,
        root: PathBuf,
        changes: Vec<(PathBuf, Change)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let only = changes.len() == 1;
        let (restored, rest): (Vec<_>, Vec<_>) = changes
            .into_iter()
            .partition(|(_, change)| restores(*change));
        let restored: Vec<PathBuf> = restored.into_iter().map(|(path, _)| path).collect();
        let new: Vec<PathBuf> = rest
            .into_iter()
            .filter(|(_, change)| *change == Change::Untracked)
            .map(|(path, _)| path)
            .collect();
        // Before git writes the files: no write of the editor's is to land
        // on what it puts there, neither one that starts now nor one that
        // is going on.
        self.editor
            .update(cx, |editor, _| editor.hold_writes(&restored));
        let editor = self.editor.clone();
        let trash = self.trash;
        cx.spawn_in(window, async move |this, cx| {
            writes_settled(&editor, &restored, cx).await;
            // Nothing typed is to be saved over what git puts there.
            editor.update(cx, |editor, cx| editor.drop_changes(&restored, cx));
            let held = restored.clone();
            let (result, restored, trashed) = cx
                .background_spawn(async move {
                    let mut result = git::discard(&root, &restored);
                    let mut trashed = Vec::new();
                    for path in new {
                        // A new folder listed as one thing is a repository
                        // of its own. Too much to throw out along with
                        // everything else; only when asked for by itself.
                        if !only && path.is_dir() {
                            continue;
                        }
                        match trash(&path) {
                            Ok(()) => trashed.push(path),
                            Err(error) if result.is_ok() => result = Err(error),
                            Err(_) => {}
                        }
                    }
                    (result, restored, trashed)
                })
                .await;
            this.update_in(cx, |this, window, cx| {
                this.editor.update(cx, |editor, cx| {
                    editor.read_again(&restored, cx);
                    editor.release_writes(&held, window, cx);
                });
                for path in &trashed {
                    this.deleted(path, cx);
                }
                // A deleted file is back in its folder.
                let mut folders: Vec<&Path> =
                    restored.iter().filter_map(|path| path.parent()).collect();
                folders.sort_unstable();
                folders.dedup();
                for folder in folders {
                    this.refresh(folder, cx);
                }
                if let Err(error) = result {
                    alert(
                        "Couldn't discard the changes",
                        &error.to_string(),
                        window,
                        cx,
                    );
                }
                this.refresh_git(cx);
            })
            .ok();
        })
        .detach();
    }

    /// Shows what changed in the file of the row at `index` of the list,
    /// in the editor: what is staged against the last commit for a row
    /// under Staged Changes, the file against what is staged for one
    /// under Changes.
    pub fn open_git_row(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(GitRow::File { path, staged, .. }) = self.git.rows.get(index) else {
            return;
        };
        if let Some(source) = self.diff_source(path, *staged) {
            self.editor
                .update(cx, |editor, cx| editor.open_diff(source, cx));
        }
    }

    /// Which changes of the file at `path` to show, the staged ones or the
    /// others, if git lists it as changed that way.
    fn diff_source(&self, path: &Path, staged: bool) -> Option<DiffSource> {
        let status = self.git.repos.iter().find(|repo| repo.contains(path))?;
        let entry = status.entries.iter().find(|entry| entry.path == path)?;
        let change = if staged {
            entry.staged?
        } else {
            entry.unstaged?
        };
        // What is staged of a renamed file is compared with the file it
        // was.
        let renamed_from = entry
            .renamed_from
            .as_ref()
            .filter(|_| staged)
            .and_then(|old| Some(status.relative(old)?.into_owned()));
        Some(DiffSource {
            root: status.root.clone(),
            path: path.to_path_buf(),
            inside: status.relative(path)?.into_owned(),
            renamed_from,
            staged,
            change,
            given: None,
        })
    }

    /// Shows the file itself of the row at `index` of the list in the
    /// editor.
    pub fn open_git_file(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(GitRow::File { path, change, .. }) = self.git.rows.get(index)
            // A file that is gone can't be shown.
            && *change != Change::Deleted
        {
            let path = path.clone();
            self.editor.update(cx, |editor, cx| editor.open(path, cx));
        }
    }

    /// How many files are changed, for the button that shows the list.
    pub(crate) fn git_count(&self) -> usize {
        let mut changed: Vec<&PathBuf> = self
            .git
            .rows
            .iter()
            .filter_map(|row| match row {
                GitRow::File { path, .. } => Some(path),
                _ => None,
            })
            .collect();
        // A file both staged and changed again is one file.
        changed.sort_unstable();
        changed.dedup();
        changed.len()
    }

    /// The list of what is changed and what is staged.
    pub(crate) fn render_git(&self, _window: &mut Window, cx: &mut Context<Self>) -> Div {
        let theme = theme();
        let view = div().flex_1().min_h_0().flex().flex_col();
        let note = |text: &'static str| div().p_4().text_color(theme.text_muted).child(text);
        if self.tree.roots().is_empty() {
            return view.child(note("No folder opened."));
        }
        if self.git.repos.is_empty() {
            return view.child(note(if self.git.reading {
                "Asking git…"
            } else {
                "The open folders are not in a git repository."
            }));
        }
        view.child(
            // Only the rows that are scrolled into view are built.
            uniform_list(
                "git-changes",
                self.git.rows.len(),
                cx.processor(|this, range: std::ops::Range<usize>, window, cx| {
                    let rows = &this.git.rows;
                    let range = range.start.min(rows.len())..range.end.min(rows.len());
                    range
                        .map(|index| this.render_git_row(index, &rows[index], window, cx))
                        .collect()
                }),
            )
            .flex_1(),
        )
    }

    fn render_git_row(
        &self,
        index: usize,
        row: &GitRow,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = theme();
        let line = div()
            .id(index)
            .h(px(row_height()))
            .w_full()
            .pr_2()
            .flex()
            .items_center()
            .gap_1();
        // A right-click on a row that has a menu.
        let with_menu = |line: Stateful<Div>, cx: &mut Context<Self>| {
            line.on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    this.open_git_menu(index, event.position, cx);
                    cx.stop_propagation();
                }),
            )
        };
        match row {
            // As tall as every other row: the list measures only one.
            GitRow::Repo { name, branch } => line
                .pl_3()
                .font_weight(gpui::FontWeight::BOLD)
                .child(div().truncate().child(SharedString::from(name.clone())))
                .child(
                    div()
                        .flex_none()
                        .font_weight(gpui::FontWeight::NORMAL)
                        .text_color(theme.text_muted)
                        .child(SharedString::from(branch.clone())),
                ),
            GitRow::Message { repo } => {
                let repo = *repo;
                let root = self.git.repos.get(repo).map(|status| &status.root);
                let typing = root.is_some() && self.git.typing_in.as_ref() == root;
                let focused = typing && self.message_focus.is_focused(window);
                let (before, after) = root
                    .and_then(|root| self.git.messages.get(root))
                    .map_or(("", ""), TextField::around_caret);
                let empty = before.is_empty() && after.is_empty();
                let text = |text: &str| {
                    div()
                        .flex_none()
                        .whitespace_nowrap()
                        .child(SharedString::from(text.to_string()))
                };
                let field = div()
                    .id(("commit-message", repo))
                    .flex_1()
                    .min_w_0()
                    .h(px(row_height() - 2.))
                    .px_1()
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .bg(theme.background)
                    .border_1()
                    .border_color(if focused { theme.accent } else { theme.border })
                    .rounded_sm()
                    .cursor_text()
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.focus_message(repo, window, cx)
                    }))
                    // Only the one being typed in hears the keyboard.
                    .when(typing, |field| {
                        field
                            .track_focus(&self.message_focus)
                            .key_context("CommitMessage")
                            .on_key_down(cx.listener(Self::message_key_down))
                            .on_action(
                                cx.listener(|this, _: &Paste, _, cx| this.paste_into_message(cx)),
                            )
                    })
                    .child(text(before))
                    .children(focused.then(|| {
                        div()
                            .flex_none()
                            .w(px(1.))
                            .h(px(explorer_height(14.)))
                            .bg(theme.text)
                    }))
                    .child(text(after))
                    .children(empty.then(|| {
                        div()
                            .flex_none()
                            .whitespace_nowrap()
                            .text_color(theme.text_muted)
                            .child("Message (Enter to commit)")
                    }));
                line.pl_3().child(field)
            }
            GitRow::Actions { repo } => {
                let repo = *repo;
                let status = self.git.repos.get(repo);
                let takes_all = status.and_then(commit_takes_all);
                let idle = self.git.busy.is_none();
                let can_commit =
                    idle && takes_all.is_some() && !self.commit_message(repo).trim().is_empty();
                let can_push = idle && status.is_some_and(RepoStatus::can_push);
                let can_pull = idle && status.is_some_and(RepoStatus::can_pull);
                let commit: SharedString = match (self.git.busy, takes_all) {
                    (Some(doing), _) => doing.into(),
                    (None, Some(true)) => "Commit All".into(),
                    (None, _) => "Commit".into(),
                };
                let push: SharedString = match status.map_or(0, |status| status.ahead) {
                    0 => "Push".into(),
                    ahead => format!("Push ↑{ahead}").into(),
                };
                let pull: SharedString = match status.map_or(0, |status| status.behind) {
                    0 => "Pull".into(),
                    behind => format!("Pull ↓{behind}").into(),
                };
                let button = |id: &'static str, label: SharedString, enabled: bool| {
                    div()
                        .id((id, repo))
                        .h(px(row_height() - 2.))
                        .px_2()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_sm()
                        .text_size(explorer_text(12.))
                        .map(|button| {
                            if enabled {
                                button
                                    .bg(theme.accent)
                                    .text_color(theme.on_accent)
                                    .cursor_pointer()
                                    .hover(|style| style.opacity(0.9))
                            } else {
                                button.bg(theme.hover).text_color(theme.text_muted)
                            }
                        })
                        .child(div().truncate().child(label))
                };
                line.pl_3()
                    .child(
                        button("commit", commit, can_commit)
                            .flex_1()
                            .min_w_0()
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.commit(repo, window, cx)
                            })),
                    )
                    .child(
                        button("pull", pull, can_pull)
                            .w(px(PULL_WIDTH))
                            .flex_none()
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.pull(repo, window, cx)
                            })),
                    )
                    .child(
                        button("push", push, can_push)
                            .w(px(PUSH_WIDTH))
                            .flex_none()
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.push(repo, window, cx)
                            })),
                    )
            }
            GitRow::Section {
                repo,
                staged,
                count,
            } => {
                let (repo, staged) = (*repo, *staged);
                let enabled = self.git.busy.is_none();
                let label = if staged { "Unstage All" } else { "Stage All" };
                // Nothing to stage, nothing to offer.
                let all = (*count > 0).then(|| {
                    div()
                        .id(("stage-all", repo * 2 + usize::from(staged)))
                        .flex_none()
                        .h(px(explorer_height(16.)))
                        .px_1()
                        .flex()
                        .items_center()
                        .rounded_sm()
                        .text_size(explorer_text(11.))
                        .map(|button| {
                            if enabled {
                                button
                                    .text_color(theme.text)
                                    .cursor_pointer()
                                    .hover(|style| style.bg(theme.selected))
                            } else {
                                button.text_color(theme.text_muted)
                            }
                        })
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            cx.stop_propagation();
                            this.stage_section(repo, staged, window, cx);
                        }))
                        .child(label)
                });
                with_menu(line, cx)
                    .pl_3()
                    .text_size(explorer_text(11.))
                    .text_color(theme.text_muted)
                    .child(if staged { "STAGED CHANGES" } else { "CHANGES" })
                    .child(SharedString::from(count.to_string()))
                    .children(all.map(|all| div().flex_1().flex().justify_end().child(all)))
            }
            GitRow::File {
                name,
                folder,
                change,
                staged,
                ..
            } => {
                let color = change_color(*change);
                let group = SharedString::from(format!("git-row-{index}"));
                // Shown while the pointer is on the row.
                let toggle = div()
                    .id(("git-toggle", index))
                    .w(px(explorer_height(16.)))
                    .h(px(explorer_height(16.)))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_sm()
                    .invisible()
                    .group_hover(group.clone(), |style| style.visible())
                    .hover(|style| style.bg(theme.selected))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        cx.stop_propagation();
                        this.toggle_staged(index, window, cx);
                    }))
                    .child(if *staged { "−" } else { "+" });
                with_menu(line, cx)
                    .group(group)
                    .pl(px(20.))
                    .cursor_pointer()
                    .hover(|style| style.bg(theme.hover))
                    // A click shows what changed in the file; the second
                    // click of two shows the file.
                    .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                        if event.click_count() > 1 {
                            this.open_git_file(index, cx)
                        } else {
                            this.open_git_row(index, cx)
                        }
                    }))
                    .child(
                        div()
                            .flex_none()
                            .max_w_full()
                            .truncate()
                            .text_color(color)
                            .when(*change == Change::Deleted, |name| name.line_through())
                            .child(SharedString::from(name.clone())),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(explorer_text(11.))
                            .text_color(theme.text_muted)
                            .child(SharedString::from(folder.clone())),
                    )
                    .child(toggle)
                    .child(
                        div()
                            .w(explorer_text(12.))
                            .flex_none()
                            .flex()
                            .justify_center()
                            .text_color(color)
                            .child(SharedString::from(change.letter().to_string())),
                    )
            }
        }
    }
}

/// Whether a commit in `repo` would take every change, because nothing is
/// staged. `None` when there is nothing it could take.
fn commit_takes_all(repo: &RepoStatus) -> Option<bool> {
    if repo.staged().next().is_some() {
        return Some(false);
    }
    let mut unstaged = repo.unstaged().peekable();
    unstaged.peek()?;
    // Staging a conflict says that it is settled, which is for the user to
    // say.
    let conflict = unstaged.any(|entry| entry.unstaged == Some(Change::Conflicted));
    (!conflict).then_some(true)
}

/// Whether git can put a file changed like this back as it was.
fn restores(change: Change) -> bool {
    !matches!(change, Change::Untracked | Change::Conflicted)
}

/// The rows of the list for `repos`: for each, its name, what is staged
/// and what is changed. A repository with nothing changed says so.
fn rows_of(repos: &[RepoStatus]) -> Vec<GitRow> {
    let mut rows = Vec::new();
    for (index, repo) in repos.iter().enumerate() {
        rows.push(GitRow::Repo {
            name: display_name(&repo.root),
            branch: repo.branch.clone().unwrap_or_else(|| "detached".into()),
        });
        rows.push(GitRow::Message { repo: index });
        rows.push(GitRow::Actions { repo: index });
        let file = |path: &Path, change: Change, staged: bool| GitRow::File {
            repo: index,
            path: path.to_path_buf(),
            name: display_name(path),
            folder: path
                .parent()
                .and_then(|folder| folder.strip_prefix(&repo.root).ok())
                .map(|folder| folder.to_string_lossy().replace('\\', "/"))
                .unwrap_or_default(),
            change,
            staged,
        };
        let staged: Vec<GitRow> = repo
            .staged()
            .filter_map(|entry| Some(file(&entry.path, entry.staged?, true)))
            .collect();
        let unstaged: Vec<GitRow> = repo
            .unstaged()
            .filter_map(|entry| Some(file(&entry.path, entry.unstaged?, false)))
            .collect();
        if !staged.is_empty() {
            rows.push(GitRow::Section {
                repo: index,
                staged: true,
                count: staged.len(),
            });
            rows.extend(staged);
        }
        rows.push(GitRow::Section {
            repo: index,
            staged: false,
            count: unstaged.len(),
        });
        rows.extend(unstaged);
    }
    rows
}
