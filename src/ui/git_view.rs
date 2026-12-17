//! What git says of the open folders: the colours of the names in the
//! tree, and the sidebar's list of what is changed and what is staged.
//!
//! Git is asked on a background thread (`model::git` runs the `git`
//! program) whenever the folders or something in them changed.

use std::path::{Path, PathBuf};

use gpui::{
    ClickEvent, Context, Div, Hsla, SharedString, Stateful, Window, div, prelude::*, px,
    uniform_list,
};

use super::{
    alert,
    layout::{ROW_HEIGHT, SIDEBAR_HEADER_HEIGHT},
    sidebar::Sidebar,
    theme::theme,
};
use crate::model::{
    git::{self, Change, PathState, RepoStatus},
    paths::display_name,
    watch::DiskChange,
};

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
}

/// A row of the sidebar's list of changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitRow {
    /// The name of a repository and the branch it is on.
    Repo { name: String, branch: String },
    /// "Staged Changes" or "Changes", and how many there are.
    Section { staged: bool, count: usize },
    /// A file that is changed.
    File {
        /// Index of its repository among the ones known.
        repo: usize,
        path: PathBuf,
        name: String,
        /// The folder it is in, from the top of the repository.
        folder: String,
        change: Change,
        staged: bool,
    },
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
        let root = status.root.clone();
        let staged = *staged;
        let mut paths = vec![path.clone()];
        // A staged rename is two changes: the new name added and the old
        // one removed. Both are taken back together.
        if staged {
            let old = status.entries.iter().find(|entry| entry.path == *path);
            paths.extend(old.and_then(|entry| entry.renamed_from.clone()));
        }
        cx.spawn_in(window, async move |this, cx| {
            let done = cx
                .background_spawn(async move {
                    if staged {
                        git::unstage(&root, &paths)
                    } else {
                        git::stage(&root, &paths)
                    }
                })
                .await;
            this.update_in(cx, |this, window, cx| {
                if let Err(error) = done {
                    let message = if staged {
                        "Couldn't unstage the file"
                    } else {
                        "Couldn't stage the file"
                    };
                    alert(message, &error.to_string(), window, cx);
                }
                this.refresh_git(cx);
            })
            .ok();
        })
        .detach();
    }

    /// Shows the file of the row at `index` of the list in the editor.
    pub fn open_git_row(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(GitRow::File { path, change, .. }) = self.git.rows.get(index)
            && *change != Change::Deleted
        {
            let path = path.clone();
            self.editor.update(cx, |editor, cx| editor.open(path, cx));
        }
    }

    /// What the button that shows the list says: how many files are
    /// changed, if any are.
    pub(crate) fn git_label(&self) -> SharedString {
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
        match changed.len() {
            0 => "GIT".into(),
            count => format!("GIT ({count})").into(),
        }
    }

    /// The list of what is changed and what is staged.
    pub(crate) fn render_git(&self, cx: &mut Context<Self>) -> Div {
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
                cx.processor(|this, range: std::ops::Range<usize>, _window, cx| {
                    let rows = &this.git.rows;
                    let range = range.start.min(rows.len())..range.end.min(rows.len());
                    range
                        .map(|index| render_git_row(index, &rows[index], cx))
                        .collect()
                }),
            )
            .flex_1(),
        )
    }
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
                staged: true,
                count: staged.len(),
            });
            rows.extend(staged);
        }
        rows.push(GitRow::Section {
            staged: false,
            count: unstaged.len(),
        });
        rows.extend(unstaged);
    }
    rows
}

fn render_git_row(index: usize, row: &GitRow, cx: &mut Context<Sidebar>) -> Stateful<Div> {
    let theme = theme();
    let line = div()
        .id(index)
        .h(px(ROW_HEIGHT))
        .w_full()
        .pr_2()
        .flex()
        .items_center()
        .gap_1();
    match row {
        GitRow::Repo { name, branch } => line
            .h(px(SIDEBAR_HEADER_HEIGHT.min(ROW_HEIGHT)))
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
        GitRow::Section { staged, count } => line
            .pl_3()
            .text_size(px(11.))
            .text_color(theme.text_muted)
            .child(if *staged { "STAGED CHANGES" } else { "CHANGES" })
            .child(SharedString::from(count.to_string())),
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
                .w(px(16.))
                .h(px(16.))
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
            line.group(group)
                .pl(px(20.))
                .cursor_pointer()
                .hover(|style| style.bg(theme.hover))
                .on_click(
                    cx.listener(move |this, _: &ClickEvent, _, cx| this.open_git_row(index, cx)),
                )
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
                        .text_size(px(11.))
                        .text_color(theme.text_muted)
                        .child(SharedString::from(folder.clone())),
                )
                .child(toggle)
                .child(
                    div()
                        .w(px(12.))
                        .flex_none()
                        .flex()
                        .justify_center()
                        .text_color(color)
                        .child(SharedString::from(change.letter().to_string())),
                )
        }
    }
}
