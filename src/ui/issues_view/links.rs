//! What a task's tab asks of its branch and its links
//! (`editor::issue_links`), done here, where the tasks are kept.
//!
//! The branch is of the repository of the first folder (by name): Use
//! current takes the name of the branch it has checked out, as git last
//! said (`RepoStatus::branch`), asking git nothing; Create branch runs
//! `git::create_branch` on a background thread as the sidebar's other git
//! commands run, one at a time (refused while git is busy, `busy` while it
//! runs), keeps the name on the task once it is made, and asks git again,
//! so that Source Control and the marks beside the lines follow; what git
//! says when it can't is said under the tab's head. `git switch -c` writes
//! no file of the work tree, so the editor's writes are not held. Forget
//! takes the name off the task; the branch is left.
//!
//! Find pull requests runs the user's `gh` (`pull_requests::find`) on a
//! background thread, in that repository's folder (or the first folder),
//! for the branch's pull requests, and links those not linked yet. Only
//! `main.rs` lets `gh` be looked for and run (`use_gh`); the UI test gives
//! a stand-in (`set_gh_program`), or none. Without one, a task with a
//! branch says how to get it.
//!
//! What the rows need to know (is there a repository, its branch, is git
//! busy, is `gh` there) is pushed to the editor whenever it may have
//! changed (`tell_issue_git`): after git was asked, as git becomes busy
//! or idle, and as `gh` is found.

use gpui::{AppContext, Context};

use super::super::{editor::IssueGit, sidebar::Sidebar};
use crate::model::pull_requests;

impl Sidebar {
    /// Lets `gh` be looked for and run, for finding the pull requests of
    /// a task's branch. Looked for once, on a background thread, never
    /// started by looking. Only `main.rs` calls this, so the UI test never
    /// runs the user's own.
    pub fn use_gh(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn(async { pull_requests::find_program() })
                .await;
            this.update(cx, |this, cx| {
                // A stand-in given meanwhile stays.
                if this.issues.gh.is_none() {
                    this.issues.gh =
                        found.map(|program| (program.to_string_lossy().into_owned(), Vec::new()));
                    this.tell_issue_git(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Runs `program` with `arguments` as `gh` from now on (they come
    /// before what `gh` is asked); `None` for no `gh`.
    pub fn set_gh_program(&mut self, program: Option<(&str, &[&str])>, cx: &mut Context<Self>) {
        self.issues.gh = program.map(|(program, arguments)| {
            (
                program.to_string(),
                arguments.iter().map(ToString::to_string).collect(),
            )
        });
        self.tell_issue_git(cx);
    }

    /// What the rows of the tasks' branches need of git and `gh`.
    fn issue_git(&self) -> IssueGit {
        let repo = self.first_repo();
        IssueGit {
            repository: repo.is_some(),
            branch: repo.and_then(|repo| repo.branch.clone()),
            busy: self.git_is_busy(),
            gh: self.issues.gh.is_some(),
        }
    }

    /// The branch the repository of the first folder has checked out, if
    /// git said one.
    pub fn current_branch(&self) -> Option<&str> {
        self.first_repo()?.branch.as_deref()
    }

    /// Tells the editor what the rows of the tasks' branches need, which
    /// it takes only when that changed.
    pub(crate) fn tell_issue_git(&mut self, cx: &mut Context<Self>) {
        let git = self.issue_git();
        self.editor
            .update(cx, |editor, cx| editor.set_issue_git(git, cx));
        cx.notify();
    }

    /// Says under the head of the tab of the task `id` why its branch
    /// could not be made, or nothing.
    fn branch_error(&mut self, id: &str, error: Option<String>, cx: &mut Context<Self>) {
        self.editor.update(cx, |editor, cx| {
            editor.set_issue_branch_error(id, error, cx)
        });
    }

    /// Gives the task `id` the branch the repository has checked out.
    pub(super) fn use_current_branch(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.issues.editable() {
            return;
        }
        let Some(branch) = self.current_branch().map(str::to_string) else {
            return;
        };
        let Some(mut issue) = self.issues.get(id).cloned() else {
            return;
        };
        self.branch_error(id, None, cx);
        if issue.set_branch(Some(&branch)) {
            self.keep_issue(issue, cx);
        }
    }

    /// Takes the branch off the task `id`; the branch itself stays.
    pub(super) fn forget_branch(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.issues.editable() {
            return;
        }
        let Some(mut issue) = self.issues.get(id).cloned() else {
            return;
        };
        self.branch_error(id, None, cx);
        if issue.set_branch(None) {
            self.keep_issue(issue, cx);
        }
    }

    /// Makes the branch `name` in the repository of the first folder and
    /// switches to it, then gives it to the task `id`; or says why not
    /// under the tab's head.
    pub fn create_issue_branch(&mut self, id: &str, name: &str, cx: &mut Context<Self>) {
        if !self.issues.editable() || self.issues.get(id).is_none() {
            return;
        }
        let refused = |why: &str| Some(why.to_string());
        let Some(root) = self.first_repo().map(|repo| repo.root.clone()) else {
            return self.branch_error(id, refused("The first folder is in no repository."), cx);
        };
        if self.git_is_busy() {
            return self.branch_error(id, refused("Git is busy. Try again in a moment."), cx);
        }
        self.branch_error(id, None, cx);
        self.set_git_busy(Some("Creating branch…"), cx);
        let key = self.issues.key.clone();
        let (id, name) = (id.to_string(), name.to_string());
        cx.spawn(async move |this, cx| {
            let done = cx
                .background_spawn({
                    let name = name.clone();
                    async move { crate::model::git::create_branch(&root, &name) }
                })
                .await;
            this.update(cx, |this, cx| {
                this.set_git_busy(None, cx);
                match done {
                    // Kept on the task, if it is still there for what is
                    // open.
                    Ok(()) => {
                        if this.issues.key == key
                            && this.issues.editable()
                            && let Some(mut issue) = this.issues.get(&id).cloned()
                            && issue.set_branch(Some(&name))
                        {
                            this.keep_issue(issue, cx);
                        }
                    }
                    Err(error) => this.branch_error(&id, Some(error.to_string()), cx),
                }
                this.refresh_git(cx);
            })
            .ok();
        })
        .detach();
    }

    /// Links the task `id` to `url`, named from its address. Says whether
    /// that is done (or nothing was to be: blank, not a link, or one it
    /// has): not while the tasks are not all known.
    pub fn add_issue_link(&mut self, id: &str, url: &str, cx: &mut Context<Self>) -> bool {
        if !self.issues.editable() {
            return false;
        }
        let Some(mut issue) = self.issues.get(id).cloned() else {
            return false;
        };
        if issue.add_link(url, &pull_requests::title_of(url)) {
            self.keep_issue(issue, cx);
        }
        true
    }

    /// Takes the link to `url` away from the task `id`.
    pub(super) fn remove_issue_link(&mut self, id: &str, url: &str, cx: &mut Context<Self>) {
        if !self.issues.editable() {
            return;
        }
        let Some(mut issue) = self.issues.get(id).cloned() else {
            return;
        };
        if issue.remove_link(url) {
            self.keep_issue(issue, cx);
        }
    }

    /// Asks `gh` for the pull requests of the branch of the task `id`, and
    /// links those not linked yet, titled `PR #12 Fix save · merged`. What
    /// it came to is said under Find.
    pub fn find_pull_requests(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.issues.editable() || self.issues.finding.contains(id) {
            return;
        }
        let Some(program) = self.issues.gh.clone() else {
            return;
        };
        let Some(branch) = self.issues.get(id).and_then(|issue| issue.branch.clone()) else {
            return;
        };
        let folder = self
            .first_repo()
            .map(|repo| repo.root.clone())
            .or_else(|| self.tree.roots().first().cloned());
        let Some(folder) = folder else {
            return;
        };
        self.issues.finding.insert(id.to_string());
        self.editor.update(cx, |editor, cx| {
            editor.set_issue_links_note(id, true, None, cx)
        });
        let key = self.issues.key.clone();
        let id = id.to_string();
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn(async move { pull_requests::find(&program, &folder, &branch) })
                .await;
            this.update(cx, |this, cx| {
                this.issues.finding.remove(&id);
                let note = match found {
                    Err(error) => (error, true),
                    Ok(found) if found.is_empty() => {
                        ("No pull requests for this branch.".to_string(), false)
                    }
                    Ok(found) => {
                        let task = (this.issues.key == key && this.issues.editable())
                            .then(|| this.issues.get(&id).cloned())
                            .flatten();
                        match task {
                            Some(mut issue) => {
                                let mut added = 0;
                                for pull in &found {
                                    let mut title = pull.link_title();
                                    if !pull.state.is_empty() {
                                        title.push_str(&format!(" · {}", pull.state));
                                    }
                                    if issue.add_link(&pull.url, &title) {
                                        added += 1;
                                    }
                                }
                                if added > 0 {
                                    this.keep_issue(issue, cx);
                                }
                                (format!("{added} added"), false)
                            }
                            None => ("Not added: the tasks were being read.".to_string(), true),
                        }
                    }
                };
                this.editor.update(cx, |editor, cx| {
                    editor.set_issue_links_note(&id, false, Some(note), cx)
                });
            })
            .ok();
        })
        .detach();
    }
}
