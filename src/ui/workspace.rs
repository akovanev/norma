//! The main window: menu bar (where the OS has none), folder tree on the
//! left, and the clicked file on the right.

use std::{
    io,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use gpui::{
    App, Context, Entity, MouseButton, MouseDownEvent, PathPromptOptions, PromptLevel, Window,
    deferred, div, prelude::*, px,
};

use super::{
    alert,
    editor::Editor,
    sidebar::{Sidebar, SidebarEvent},
    theme::theme,
};
use crate::model::{
    paths::{display_name, workspace_name},
    watch::{DiskChange, DiskWatcher},
    workspace_file,
};

/// How long changes on disk are collected for before they are looked at:
/// a program that saves a file often makes several in a row.
const DISK_CHANGES_SETTLE: Duration = Duration::from_millis(100);

/// The system pickers the workspace can show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Picker {
    OpenFolder,
    AddFolders,
    OpenWorkspace,
    SaveWorkspace,
}

pub struct Workspace {
    /// The workspace file the folders were opened from or last saved to.
    pub(crate) workspace_file: Option<PathBuf>,
    /// The tree of open folders, on the left.
    pub(crate) sidebar: Entity<Sidebar>,
    /// Shows the open file, to the right of the tree.
    pub(crate) editor: Entity<Editor>,
    /// Draw the menus inside the window (the OS has no global menu bar).
    pub(crate) in_window_menu: bool,
    /// Index of the in-window menu that is dropped down, if any.
    pub(crate) open_menu: Option<usize>,
    /// The system pickers that have been shown, oldest first.
    pub(crate) pickers_shown: Vec<Picker>,
    /// Hears of changes other programs make in the open folders, once
    /// [`Workspace::watch_disk`] has been called.
    watcher: Option<Arc<Mutex<DiskWatcher>>>,
    /// Counts the times the folders to watch were set, so that when two
    /// are set close together the later one wins.
    watching: Arc<AtomicU64>,
}

impl Workspace {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let editor = cx.new(Editor::new);
        // Another program may have changed the open files while the window
        // was behind it.
        cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.editor
                    .update(cx, |editor, cx| editor.reload_changed(cx));
            }
        })
        .detach();
        let sidebar = cx.new(|cx| Sidebar::new(editor.clone(), cx));
        // The sidebar's menu needs the rest of the window covered while it
        // is open, which is drawn here.
        cx.observe(&sidebar, |_, _, cx| cx.notify()).detach();
        cx.subscribe_in(
            &sidebar,
            window,
            |this, _, event: &SidebarEvent, window, cx| match event {
                SidebarEvent::FoldersChanged => {
                    window.set_window_title(&this.title(cx));
                    this.watch_folders(cx);
                }
            },
        )
        .detach();
        Self {
            workspace_file: None,
            sidebar,
            editor,
            // ORION_MENU_BAR=1 forces the in-window menu on macOS, to work on
            // it without a Windows machine.
            in_window_menu: !cfg!(target_os = "macos")
                || std::env::var_os("ORION_MENU_BAR").is_some(),
            open_menu: None,
            pickers_shown: Vec::new(),
            watcher: None,
            watching: Arc::new(AtomicU64::new(0)),
        }
    }

    // ---- Changes on disk ----

    /// Starts watching the open folders for changes other programs make,
    /// so that the tree and the open files keep up with the disk. If the
    /// system won't let them be watched, the app works as without: files
    /// are looked at again when the window comes to the front.
    pub fn watch_disk(&mut self, cx: &mut Context<Self>) {
        if self.watcher.is_some() {
            return;
        }
        // The watcher reports on a thread of its own; this brings what it
        // says to the main thread.
        let (heard, changes) = async_channel::unbounded();
        let Ok(watcher) = DiskWatcher::new(move |change| {
            heard.try_send(change).ok();
        }) else {
            return;
        };
        self.watcher = Some(Arc::new(Mutex::new(watcher)));
        cx.spawn(async move |this, cx| {
            while let Ok(mut change) = changes.recv().await {
                cx.background_executor().timer(DISK_CHANGES_SETTLE).await;
                while let Ok(more) = changes.try_recv() {
                    change.merge(more);
                }
                let taken = this.update(cx, |this, cx| this.disk_changed(&change, cx));
                if taken.is_err() {
                    break;
                }
            }
        })
        .detach();
        self.watch_folders(cx);
    }

    /// Watches the folders that are open now, and no others.
    fn watch_folders(&mut self, cx: &mut Context<Self>) {
        let Some(watcher) = self.watcher.clone() else {
            return;
        };
        let folders = self.folders(cx);
        let turn = self.watching.fetch_add(1, Ordering::SeqCst) + 1;
        let latest = self.watching.clone();
        // Starting to watch a folder may read the disk.
        cx.background_spawn(async move {
            let Ok(mut watcher) = watcher.lock() else {
                return;
            };
            // Unless the folders were set again while this was waiting.
            if latest.load(Ordering::SeqCst) == turn {
                watcher.watch(&folders);
            }
        })
        .detach();
    }

    /// Takes in changes that something else made on disk. The watcher
    /// calls this; so can a test, which has no need to wait for it.
    pub fn disk_changed(&mut self, change: &DiskChange, cx: &mut Context<Self>) {
        self.sidebar
            .update(cx, |sidebar, cx| sidebar.disk_changed(change, cx));
        self.editor
            .update(cx, |editor, cx| editor.disk_changed(change, cx));
    }

    /// The tree of open folders.
    pub fn sidebar(&self) -> &Entity<Sidebar> {
        &self.sidebar
    }

    /// The folders that are open.
    pub fn folders(&self, cx: &App) -> Vec<PathBuf> {
        self.sidebar.read(cx).tree().roots().to_vec()
    }

    /// The workspace file the folders were opened from or last saved to.
    pub fn workspace_file(&self) -> Option<&Path> {
        self.workspace_file.as_deref()
    }

    /// Index of the in-window menu that is dropped down, if any.
    pub fn open_menu(&self) -> Option<usize> {
        self.open_menu
    }

    /// The editor, which shows the open file to the right of the tree.
    pub fn editor(&self) -> &Entity<Editor> {
        &self.editor
    }

    /// The system pickers that have been shown, oldest first.
    pub fn pickers_shown(&self) -> &[Picker] {
        &self.pickers_shown
    }

    /// Whether the menus are drawn inside the window. Defaults to what the
    /// platform needs.
    pub fn set_in_window_menu(&mut self, in_window_menu: bool, cx: &mut Context<Self>) {
        self.in_window_menu = in_window_menu;
        cx.notify();
    }

    /// Opens what was named on the command line: a workspace file, or any
    /// number of folders.
    pub fn open_paths(&mut self, paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        let workspace = paths
            .iter()
            .find(|path| workspace_file::is_workspace_file(path));
        if let Some(file) = workspace {
            self.open_workspace_or_explain(file.clone(), window, cx);
        } else {
            let folders: Vec<PathBuf> = paths.into_iter().filter(|path| path.is_dir()).collect();
            if !folders.is_empty() {
                self.open_folders(folders, window, cx);
            }
        }
    }

    /// Shows the system folder picker and opens the chosen folder in place
    /// of what is open now.
    pub fn prompt_for_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picker = Picker::OpenFolder;
        self.prompt_for_paths(picker, window, cx, |this, folders, window, cx| {
            this.open_folders(folders, window, cx)
        });
    }

    /// Shows the system folder picker and adds the chosen folders to the
    /// ones that are open.
    pub fn prompt_to_add_folders(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picker = Picker::AddFolders;
        self.prompt_for_paths(picker, window, cx, |this, folders, window, cx| {
            this.add_folders(folders, window, cx)
        });
    }

    /// Shows the system file picker and opens the chosen workspace file.
    pub fn prompt_to_open_workspace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picker = Picker::OpenWorkspace;
        self.prompt_for_paths(picker, window, cx, |this, mut files, window, cx| {
            if let Some(file) = files.pop() {
                this.open_workspace_or_explain(file, window, cx);
            }
        });
    }

    /// Asks where to save, then writes the open folders to a workspace file.
    pub fn prompt_to_save_workspace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pickers_shown.push(Picker::SaveWorkspace);
        // Start next to the current workspace file, or in the first folder,
        // or with nothing open in the home folder.
        let directory = self
            .workspace_file
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_path_buf)
            .or_else(|| self.folders(cx).into_iter().next())
            .or_else(std::env::home_dir)
            .unwrap_or_else(|| PathBuf::from("."));
        let suggested = self
            .workspace_file
            .as_deref()
            .map(display_name)
            .unwrap_or(format!("workspace.{}", workspace_file::EXTENSION));
        let chosen = cx.prompt_for_new_path(&directory, Some(&suggested));
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(file))) = chosen.await {
                this.update_in(cx, |this, window, cx| {
                    if let Err(error) = this.save_workspace(file, window, cx) {
                        this.explain(
                            "The workspace could not be saved.",
                            &error.to_string(),
                            window,
                            cx,
                        );
                    }
                })
                .ok();
            }
        })
        .detach();
    }

    /// Shows the system picker for folders, or for one file, and passes what
    /// was chosen to `then`.
    fn prompt_for_paths(
        &mut self,
        picker: Picker,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, Vec<PathBuf>, &mut Window, &mut Context<Self>) + 'static,
    ) {
        self.pickers_shown.push(picker);
        let file = picker == Picker::OpenWorkspace;
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: file,
            directories: !file,
            multiple: !file,
            prompt: None,
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = chosen.await {
                this.update_in(cx, |this, window, cx| then(this, paths, window, cx))
                    .ok();
            }
        })
        .detach();
    }

    /// Opens `folders` in place of what is open now.
    pub fn open_folders(
        &mut self,
        folders: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_folders(window, cx);
        self.add_folders(folders, window, cx);
    }

    /// Adds `folders` to the ones that are open. A folder that is open
    /// already is not added twice.
    pub fn add_folders(
        &mut self,
        folders: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.sidebar
            .update(cx, |sidebar, cx| sidebar.add_folders(folders, cx));
        self.workspace_changed(window, cx);
    }

    /// Opens the folders listed in the workspace file `file` in place of
    /// what is open now. Nothing changes if the file can't be read.
    pub fn open_workspace(
        &mut self,
        file: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> io::Result<()> {
        let folders = workspace_file::load(&file)?;
        self.close_folders(window, cx);
        self.workspace_file = Some(file);
        self.add_folders(folders, window, cx);
        Ok(())
    }

    /// Saves to the workspace file that is open, or asks where to save when
    /// the folders have not been saved as a workspace yet.
    pub fn save_workspace_or_prompt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(file) = self.workspace_file.clone() else {
            return self.prompt_to_save_workspace(window, cx);
        };
        if let Err(error) = self.save_workspace(file, window, cx) {
            self.explain(
                "The workspace could not be saved.",
                &error.to_string(),
                window,
                cx,
            );
        }
    }

    /// Writes the open folders to the workspace file `file`, adding the
    /// workspace extension to its name if it is missing.
    pub fn save_workspace(
        &mut self,
        file: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> io::Result<()> {
        let file = workspace_file::with_extension(file);
        workspace_file::save(&file, &self.folders(cx))?;
        self.workspace_file = Some(file);
        self.workspace_changed(window, cx);
        Ok(())
    }

    fn open_workspace_or_explain(
        &mut self,
        file: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = display_name(&file);
        if let Err(error) = self.open_workspace(file, window, cx) {
            self.explain(
                &format!("The workspace “{name}” could not be opened."),
                &error.to_string(),
                window,
                cx,
            );
        }
    }

    /// Tells the user about something that went wrong.
    pub(crate) fn explain(
        &self,
        message: &str,
        detail: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        alert(message, detail, window, cx);
    }

    /// Closes every folder, the workspace and the open files.
    pub(crate) fn close_folders(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.workspace_file = None;
        self.sidebar
            .update(cx, |sidebar, cx| sidebar.close_folders(cx));
        // A file whose changes can't be saved stays open in its tab.
        self.editor
            .update(cx, |editor, cx| editor.close_all(window, cx));
    }

    /// Shows the name of the workspace, or of its folders, wherever it is
    /// shown, after either changed.
    fn workspace_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.workspace_file.as_deref().map(workspace_name);
        self.sidebar
            .update(cx, |sidebar, cx| sidebar.set_workspace_name(name, cx));
        window.set_window_title(&self.title(cx));
        self.watch_folders(cx);
        cx.notify();
    }

    /// The window title: the workspace, or else the folders that are open.
    pub(crate) fn title(&self, cx: &App) -> String {
        let name = match &self.workspace_file {
            Some(file) => workspace_name(file),
            None => self
                .folders(cx)
                .iter()
                .map(|root| display_name(root))
                .collect::<Vec<_>>()
                .join(", "),
        };
        if name.is_empty() {
            "Orion".to_string()
        } else {
            format!("{name} — Orion")
        }
    }

    /// Shows the file at `path` next to the tree.
    pub fn open_file(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.editor.update(cx, |editor, cx| editor.open(path, cx));
    }

    // ---- Quitting ----

    /// Whether the window may close now. Changes not yet saved are saved
    /// first. If some can't be, or a save is still going on, it may not: the user is asked what to do
    /// with them, and the app quits afterwards unless they cancel.
    pub fn may_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // A save that is going on is waited for: saving the same file again
        // right now could leave the older of the two on disk.
        if self.editor.read(cx).is_writing() {
            cx.spawn_in(window, async move |this, cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(20))
                        .await;
                    let writing = this.update(cx, |this, cx| this.editor.read(cx).is_writing());
                    if !matches!(writing, Ok(true)) {
                        break;
                    }
                }
                this.update_in(cx, |this, window, cx| {
                    if this.may_close(window, cx) {
                        cx.quit();
                    }
                })
                .ok();
            })
            .detach();
            return false;
        }
        let unsaved = self.editor.update(cx, |editor, cx| {
            editor.save_before_quit(cx);
            editor.unsaved_paths()
        });
        if unsaved.is_empty() {
            return true;
        }
        let names: Vec<String> = unsaved.iter().map(|path| display_name(path)).collect();
        let message = match names.as_slice() {
            [name] => format!("The changes you made to “{name}” could not be saved."),
            names => format!(
                "The changes you made to these {} files could not be saved.",
                names.len()
            ),
        };
        let detail = format!(
            "{}\n\nSomething else changed them on disk, or they could not be written. \
             Save All replaces what is on disk with your changes; otherwise your \
             changes will be lost.",
            names.join("\n")
        );
        let answer = window.prompt(
            PromptLevel::Warning,
            &message,
            Some(&detail),
            &["Save All", "Don't Save", "Cancel"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| match answer.await {
            Ok(0) => {
                this.update_in(cx, |this, window, cx| this.save_all_and_quit(window, cx))
                    .ok();
            }
            Ok(1) => {
                this.update_in(cx, |this, _, cx| this.quit_unsaved(cx)).ok();
            }
            _ => {}
        })
        .detach();
        false
    }

    /// Quits, leaving unsaved what could not be saved.
    pub fn quit_unsaved(&mut self, cx: &mut Context<Self>) {
        self.editor.update(cx, |editor, _| editor.quit_unsaved());
        cx.quit();
    }

    /// Saves every file with unsaved changes and quits. If one can't be
    /// saved, says so and stays open.
    pub fn save_all_and_quit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.editor.update(cx, |editor, cx| editor.save_all(cx)) {
            Ok(()) => cx.quit(),
            Err((path, error)) => self.explain(
                &format!("“{}” could not be saved.", display_name(&path)),
                &error.to_string(),
                window,
                cx,
            ),
        }
    }
}

impl Render for Workspace {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme();
        let menu_open = self.open_menu.is_some() || self.sidebar.read(cx).context_menu().is_some();
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(theme.background)
            .text_color(theme.text)
            .text_size(px(13.))
            .when(self.in_window_menu, |root| {
                root.child(self.render_menu_bar(cx))
            })
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(self.sidebar.clone())
                    .child(self.editor.clone()),
            )
            .when(menu_open, |root| {
                // Covers the window under the open menu, so a click anywhere
                // else closes the menu instead of reaching the UI.
                let close = || {
                    cx.listener(|this, _: &MouseDownEvent, _window, cx| {
                        this.open_menu = None;
                        this.sidebar
                            .update(cx, |sidebar, cx| sidebar.close_context_menu(cx));
                        cx.notify();
                    })
                };
                root.child(deferred(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .occlude()
                        .on_mouse_down(MouseButton::Left, close())
                        .on_mouse_down(MouseButton::Right, close()),
                ))
            })
    }
}
