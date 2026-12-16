//! The main window: menu bar (where the OS has none), folder tree on the
//! left, and the clicked file on the right.

use std::{
    io,
    path::{Path, PathBuf},
    time::Duration,
};

use gpui::{
    Context, Entity, FocusHandle, MouseButton, MouseDownEvent, PathPromptOptions, PromptLevel,
    Window, deferred, div, prelude::*, px,
};

use super::{
    alert,
    editor::Editor,
    theme::theme,
    tree_actions::{ContextMenu, NameInput},
};
use crate::model::{
    file_ops,
    file_tree::{self, FileTree, RootId, ToRead},
    paths::{display_name, workspace_name},
    workspace_file,
};

/// The system pickers the workspace can show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Picker {
    OpenFolder,
    AddFolders,
    OpenWorkspace,
    SaveWorkspace,
}

/// A menu that is open over the window. Only one can be open at a time.
pub enum Popup {
    /// The in-window menu with this index is dropped down.
    Menu(usize),
    /// The context menu of the folder tree.
    Context(ContextMenu),
}

pub struct Workspace {
    pub(crate) tree: FileTree,
    /// Bumped every time the folders are replaced, so directory listings that
    /// were still being read for the previous ones are thrown away.
    pub(crate) generation: u64,
    /// The selected row of the tree: its root folder and path.
    pub(crate) selected: Option<(RootId, PathBuf)>,
    /// The workspace file the folders were opened from or last saved to.
    pub(crate) workspace_file: Option<PathBuf>,
    /// Shows the open file, to the right of the tree.
    pub(crate) editor: Entity<Editor>,
    /// Draw the menus inside the window (the OS has no global menu bar).
    pub(crate) in_window_menu: bool,
    /// The menu that is open, if any.
    pub(crate) popup: Option<Popup>,
    /// The name being typed for a new or renamed file, if any.
    pub(crate) name_input: Option<NameInput>,
    /// Keyboard focus of the name field.
    pub(crate) name_focus: FocusHandle,
    /// How things are deleted. Tests replace it, to stay out of the real
    /// Trash.
    pub(crate) trash: fn(&Path) -> io::Result<()>,
    /// The system pickers that have been shown, oldest first.
    pub(crate) pickers_shown: Vec<Picker>,
}

impl Workspace {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let editor = cx.new(Editor::new);
        // The tree marks files with unsaved changes, so it is drawn again
        // whenever the editor changes.
        cx.observe(&editor, |_, _, cx| cx.notify()).detach();
        Self {
            tree: FileTree::new(),
            generation: 0,
            selected: None,
            workspace_file: None,
            editor,
            // ORION_MENU_BAR=1 forces the in-window menu on macOS, to work on
            // it without a Windows machine.
            in_window_menu: !cfg!(target_os = "macos")
                || std::env::var_os("ORION_MENU_BAR").is_some(),
            popup: None,
            name_input: None,
            name_focus: cx.focus_handle(),
            trash: file_ops::trash,
            pickers_shown: Vec::new(),
        }
    }

    pub fn tree(&self) -> &FileTree {
        &self.tree
    }

    /// The workspace file the folders were opened from or last saved to.
    pub fn workspace_file(&self) -> Option<&Path> {
        self.workspace_file.as_deref()
    }

    /// Index of the in-window menu that is dropped down, if any.
    pub fn open_menu(&self) -> Option<usize> {
        match self.popup {
            Some(Popup::Menu(index)) => Some(index),
            _ => None,
        }
    }

    /// The context menu of the folder tree, if it is open.
    pub fn context_menu(&self) -> Option<&ContextMenu> {
        match &self.popup {
            Some(Popup::Context(menu)) => Some(menu),
            _ => None,
        }
    }

    /// The name being typed for a new or renamed file, if any.
    pub fn name_input(&self) -> Option<&NameInput> {
        self.name_input.as_ref()
    }

    /// Replaces how things are deleted, so tests don't fill the real Trash.
    pub fn set_trash(&mut self, trash: fn(&Path) -> io::Result<()>) {
        self.trash = trash;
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
            .or(self.tree.roots().first().map(PathBuf::as_path))
            .map(Path::to_path_buf)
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
        for folder in folders {
            if let Some(read) = self.tree.add_root(folder) {
                self.load(read, cx);
            }
        }
        window.set_window_title(&self.title());
        cx.notify();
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
        workspace_file::save(&file, self.tree.roots())?;
        self.workspace_file = Some(file);
        window.set_window_title(&self.title());
        cx.notify();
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
        self.generation += 1;
        self.tree = FileTree::new();
        self.selected = None;
        self.workspace_file = None;
        self.name_input = None;
        // A file whose changes can't be saved stays open in its tab.
        self.editor
            .update(cx, |editor, cx| editor.close_all(window, cx));
    }

    /// The window title: the workspace, or else the folders that are open.
    pub(crate) fn title(&self) -> String {
        let name = match &self.workspace_file {
            Some(file) => workspace_name(file),
            None => self
                .tree
                .roots()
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

    /// Reads a directory on a background thread and adds its entries to the
    /// tree.
    pub(crate) fn load(&mut self, read: ToRead, cx: &mut Context<Self>) {
        let generation = self.generation;
        cx.spawn(async move |this, cx| {
            let listing = cx
                .background_spawn({
                    let dir = read.dir.clone();
                    async move { file_tree::read_dir(&dir) }
                })
                .await;
            this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                for subfolder in this.tree.set_children(&read, listing) {
                    this.load(subfolder, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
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
                    .child(self.render_sidebar(cx))
                    .child(self.editor.clone()),
            )
            .when(self.popup.is_some(), |root| {
                // Covers the window under the open menu, so a click anywhere
                // else closes the menu instead of reaching the UI.
                let close = || {
                    cx.listener(|this, _: &MouseDownEvent, _window, cx| {
                        this.popup = None;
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
            .children(
                self.context_menu()
                    .map(|menu| self.render_context_menu(menu, cx)),
            )
    }
}
