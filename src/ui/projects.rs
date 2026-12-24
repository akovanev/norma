//! The projects, as the workspace opens them (`model::projects`): the one
//! open now, or No project; finding or making the project of what is
//! opened; taking over, once, what was kept for its folders or its
//! workspace file before there were projects (`projects::adopt`).
//!
//! **What is kept for what is open is kept under its project**
//! (`Key::project`), or under No project's key (`Key::no_project`) when
//! none is: never under its folders. Adding or removing a folder changes
//! the project's folders, not the key. A window starts in No project.
//! The switcher that draws them is `switcher.rs`.

use std::{path::PathBuf, sync::Arc};

use gpui::{AppContext, Context, Window};

use super::{
    switcher::Leave,
    workspace::{Adoption, Workspace},
};
use crate::model::{
    projects::{self, ProjectId, Projects, Store},
    session::Key,
};

/// Something to do once the projects that are kept have been read.
type Pending = Box<dyn FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>)>;

/// The projects, where they are kept, and what waits for them to be read.
pub(crate) struct ProjectList {
    pub(crate) list: Projects,
    /// Where they are kept between runs, once [`Workspace::use_projects`]
    /// has been called; without it they are kept only while the app runs.
    store: Option<Arc<Store>>,
    /// The app's own folder, where No project's scratch folder is made.
    app_folder: Option<PathBuf>,
    /// The scratch folder, once made: where Claude Code and Codex work in
    /// No project.
    pub(crate) scratch: Option<PathBuf>,
    /// Whether what was kept has been read. Until it has, nothing is
    /// found, made or written, or a project would be made twice.
    loaded: bool,
    /// Counts the writes handed over, so that the last one stays.
    turn: u64,
    /// What was asked before they were read, in order.
    pending: Vec<Pending>,
}

impl Default for ProjectList {
    fn default() -> Self {
        Self {
            list: Projects::default(),
            store: None,
            app_folder: None,
            scratch: None,
            // Kept nowhere, there is nothing to read.
            loaded: true,
            turn: 0,
            pending: Vec::new(),
        }
    }
}

impl Workspace {
    /// Keeps the projects in `file` from now on (`projects.json` beside
    /// the settings), reads them, and makes No project's scratch folder
    /// beside it. The first time, with no file there yet, the first
    /// projects are made of what was opened lately (`projects::from_recent`),
    /// so `use_recent` is called first. Only `main.rs` calls this (and the
    /// UI test with a file of its own); without it the projects are kept
    /// only while the app runs.
    pub fn use_projects(
        &mut self,
        file: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(file) = file else {
            return;
        };
        let app_folder = file.parent().map(PathBuf::from);
        let store = Arc::new(Store::new(file));
        self.projects.store = Some(store.clone());
        self.projects.app_folder = app_folder.clone();
        self.projects.loaded = false;
        let recent = self.recent_store();
        cx.spawn_in(window, async move |this, cx| {
            let (list, first, scratch) = cx
                .background_spawn(async move {
                    let first = !store.exists();
                    let list = if first {
                        let entries = recent
                            .map(|recent| recent.load().entries().to_vec())
                            .unwrap_or_default();
                        projects::from_recent(&entries, projects::now_millis())
                    } else {
                        store.load()
                    };
                    let scratch = app_folder.and_then(|folder| projects::scratch(&folder).ok());
                    (list, first, scratch)
                })
                .await;
            this.update_in(cx, |this, window, cx| {
                this.projects.list = list;
                this.projects.loaded = true;
                this.projects.scratch = scratch;
                if first {
                    this.save_projects(cx);
                }
                // No project's assistant works in the scratch folder.
                if this.project.is_none() {
                    this.tell_place(cx);
                }
                for then in std::mem::take(&mut this.projects.pending) {
                    then(this, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// The projects, the newest opened first.
    pub fn projects(&self) -> &Projects {
        &self.projects.list
    }

    /// The project open now; `None` is No project.
    pub fn current_project(&self) -> Option<&ProjectId> {
        self.project.as_ref()
    }

    /// Whether the projects that are kept have been read. For tests.
    pub fn projects_are_known(&self) -> bool {
        self.projects.loaded
    }

    /// What everything is kept for now: the project open, or No project.
    pub(crate) fn key(&self) -> Key {
        match &self.project {
            Some(id) => Key::project(id),
            None => Key::no_project(),
        }
    }

    /// The key the assistant and the tasks are told: none while a project
    /// takes over what was kept before, so that nothing is read or written
    /// under it before what it takes over is there.
    pub(crate) fn told_key(&self) -> Option<Key> {
        (!self.adopting).then(|| self.key())
    }

    /// The assistant's own folder, for what is not a conversation's: the
    /// first folder of the project, or No project's scratch folder (once
    /// made). Each conversation works in a folder of its own.
    pub(crate) fn assistant_folder(&self, folders: &[PathBuf]) -> Option<PathBuf> {
        match &self.project {
            Some(_) => folders.first().cloned(),
            None => self.projects.scratch.clone(),
        }
    }

    /// Does `then` now if the projects are known, or once they are read.
    pub(crate) fn when_projects_known(
        &mut self,
        then: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.projects.loaded {
            then(self, window, cx);
        } else {
            self.projects.pending.push(Box::new(then));
        }
    }

    /// Writes the projects on a background thread, once what was kept has
    /// been read.
    pub(crate) fn save_projects(&mut self, cx: &mut Context<Self>) {
        let Some(store) = self.projects.store.clone() else {
            return;
        };
        if !self.projects.loaded {
            return;
        }
        self.projects.turn += 1;
        let turn = self.projects.turn;
        let list = self.projects.list.clone();
        // Not being able to keep them is no reason to bother the user.
        cx.background_spawn(async move {
            store.save(turn, &list).ok();
        })
        .detach();
    }

    /// Leaves what is open for the project `target`, or for No project
    /// with `None`, as opening folders does: what is open is remembered
    /// and closed, and what was left open in `target` comes back. A
    /// project that is not there is not opened. Once the projects are
    /// known; while a conversation is at work, once the user says so
    /// (`confirm_leave`).
    pub fn switch_project(
        &mut self,
        target: Option<ProjectId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.when_projects_known(
            move |this, window, cx| {
                if let Some(id) = &target
                    && this.projects.list.get(id).is_none()
                {
                    return;
                }
                this.confirm_leave(Leave::Project(target), window, cx);
            },
            window,
            cx,
        );
    }

    /// Leaves what is open and enters `target` (a project known to be
    /// there, or No project): its folders, its workspace file, what was
    /// left open in it, its conversations and its tasks. With
    /// `keep_tabs`, the editor's tabs stay (folders added to No project).
    pub(crate) fn enter_place(
        &mut self,
        target: Option<ProjectId>,
        keep_tabs: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let left = self.leave_session(cx);
        self.entered = true;
        if keep_tabs {
            self.workspace_file = None;
            self.sidebar
                .update(cx, |sidebar, cx| sidebar.close_folders(cx));
        } else {
            self.close_folders(window, cx);
        }
        self.project = target.clone();
        let mut adoption = None;
        if let Some(id) = &target {
            self.projects.list.opened(id, projects::now_millis());
            self.save_projects(cx);
            if let Some(project) = self.projects.list.get(id) {
                self.workspace_file = project.workspace_file.clone();
                let folders = project.folders.clone();
                adoption = projects::to_adopt(project).map(|(from, to)| Adoption {
                    id: id.clone(),
                    from,
                    to,
                    sessions: self.sessions.clone(),
                    chats: self.assistant.read(cx).chats_store(),
                    issues: self.sidebar.read(cx).issues_store(),
                });
                if !folders.is_empty() {
                    self.sidebar
                        .update(cx, |sidebar, cx| sidebar.add_folders(folders, cx));
                }
            }
        }
        // With nothing kept anywhere there is nothing to take over.
        let adoption = adoption.filter(Adoption::has_stores);
        self.adopting = adoption.is_some();
        self.workspace_changed(window, cx);
        self.remember_opened(cx);
        self.enter_session(left, adoption, window, cx);
    }

    /// The open folders changed (one added, or removed in the tree): they
    /// are the project's now. What is kept for it stays where it is.
    pub(crate) fn folders_are_the_projects(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.project.clone() else {
            return;
        };
        // With none left the project keeps the ones it had, or it could
        // never be found by them again.
        let folders = self.folders(cx);
        if folders.is_empty() {
            return;
        }
        if self.projects.list.set_folders(&id, folders) {
            self.save_projects(cx);
        }
    }

    /// Tells the assistant where to work and what to keep conversations
    /// for, and the sidebar whose tasks to show.
    pub(crate) fn tell_place(&mut self, cx: &mut Context<Self>) {
        let folders = self.folders(cx);
        let folder = self.assistant_folder(&folders);
        // A conversation works in one of the project's folders and may
        // reach the others; No project has none but its scratch folder.
        let project_folders = if self.project.is_some() {
            folders
        } else {
            Vec::new()
        };
        let key = self.told_key();
        self.assistant.update(cx, |assistant, cx| {
            assistant.set_place(folder, project_folders, key.clone(), cx)
        });
        self.sidebar
            .update(cx, |sidebar, cx| sidebar.set_issues_key(key, cx));
    }
}
