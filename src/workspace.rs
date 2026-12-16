//! The main window: menu bar (where the OS has none), folder tree on the
//! left, and the clicked file on the right.

use std::{
    io,
    path::{Path, PathBuf},
    sync::Arc,
};

use gpui::{
    ClickEvent, Context, Div, FocusHandle, FontWeight, Hsla, MouseButton, MouseDownEvent,
    OwnedMenu, OwnedMenuItem, PathPromptOptions, PromptLevel, SharedString, Stateful, Window,
    actions, deferred, div, prelude::*, px, rgb, uniform_list,
};

use crate::{
    document::{self, Loaded},
    file_ops,
    file_tree::{self, FileTree, RootId, Row, ToRead},
    file_view::{self, Content, OpenFile},
    tree_actions::{ContextMenu, NameInput},
    workspace_file,
};

actions!(
    orion,
    [
        OpenFolder,
        AddFolder,
        OpenWorkspace,
        SaveWorkspace,
        SaveWorkspaceAs,
        Quit,
        Copy,
        SelectAll
    ]
);

const SIDEBAR_WIDTH: f32 = 260.;
const SIDEBAR_HEADER_HEIGHT: f32 = 30.;
const ROW_HEIGHT: f32 = 22.;
const INDENT: f32 = 12.;
const MENU_BAR_HEIGHT: f32 = 28.;

/// Where things are in the window, for tests that click on them.
pub mod layout {
    use super::*;

    /// Vertical centre of the tree row at `index`, before any scrolling.
    pub fn row_center_y(index: usize, in_window_menu: bool) -> f32 {
        let menu_bar = if in_window_menu { MENU_BAR_HEIGHT } else { 0. };
        menu_bar + SIDEBAR_HEADER_HEIGHT + ROW_HEIGHT * (index as f32 + 0.5)
    }

    pub const MENU_BAR_CENTER_Y: f32 = MENU_BAR_HEIGHT / 2.;
}

pub(crate) struct Theme {
    pub background: Hsla,
    pub sidebar: Hsla,
    pub border: Hsla,
    pub text: Hsla,
    pub text_muted: Hsla,
    pub hover: Hsla,
    pub selected: Hsla,
    pub accent: Hsla,
    pub selection: Hsla,
}

pub(crate) fn theme() -> Theme {
    Theme {
        background: rgb(0x1e1e1e).into(),
        sidebar: rgb(0x252526).into(),
        border: rgb(0x3c3c3c).into(),
        text: rgb(0xcccccc).into(),
        text_muted: rgb(0x858585).into(),
        hover: rgb(0x2a2d2e).into(),
        selected: rgb(0x37373d).into(),
        accent: rgb(0x0e639c).into(),
        selection: rgb(0x264f78).into(),
    }
}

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
    generation: u64,
    /// The selected row of the tree: its root folder and path.
    pub(crate) selected: Option<(RootId, PathBuf)>,
    /// The workspace file the folders were opened from or last saved to.
    workspace_file: Option<PathBuf>,
    /// The file shown to the right of the tree.
    pub(crate) file: Option<OpenFile>,
    /// A selection is being dragged out with the mouse.
    pub(crate) selecting: bool,
    /// Bumped every time a file is opened, so that when files are clicked
    /// faster than they load, only the last one clicked is shown.
    file_request: usize,
    /// Draw the menus inside the window (the OS has no global menu bar).
    in_window_menu: bool,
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
    pickers_shown: Vec<Picker>,
}

impl Workspace {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            tree: FileTree::new(),
            generation: 0,
            selected: None,
            workspace_file: None,
            file: None,
            selecting: false,
            file_request: 0,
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

    /// The file shown to the right of the tree, if any.
    pub fn file(&self) -> Option<&OpenFile> {
        self.file.as_ref()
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
        self.close_folders();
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
        self.close_folders();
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
        let answer = window.prompt(PromptLevel::Critical, message, Some(detail), &["OK"], cx);
        // Nothing depends on the answer, but the alert is kept waited on
        // until it is closed.
        cx.spawn(async move |_, _| {
            answer.await.ok();
        })
        .detach();
    }

    /// Closes every folder, the workspace and the open file.
    fn close_folders(&mut self) {
        self.generation += 1;
        self.tree = FileTree::new();
        self.selected = None;
        self.workspace_file = None;
        self.name_input = None;
        self.close_file();
    }

    /// Stops showing the open file.
    pub(crate) fn close_file(&mut self) {
        self.file = None;
        // Drops the file if it is still being read.
        self.file_request += 1;
        self.selecting = false;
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

    fn click_row(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(row) = self.tree.rows().get(index) else {
            return;
        };
        let path = row.path.clone();
        self.selected = Some((row.root, path.clone()));
        if !row.is_dir {
            self.open_file(path, cx);
        } else if let Some(read) = self.tree.toggle(index) {
            self.load(read, cx);
        }
        cx.notify();
    }

    /// Reads `path` on a background thread and shows it next to the tree.
    pub fn open_file(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.file_request += 1;
        let request = self.file_request;
        self.file = Some(OpenFile::new(path.clone()));
        self.selecting = false;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let loaded = cx
                .background_spawn(async move { document::load(&path) })
                .await;
            this.update(cx, |this, cx| {
                if this.file_request != request {
                    return;
                }
                let Some(file) = &mut this.file else { return };
                file.content = match loaded {
                    Ok(Loaded::Text(document)) => Content::Text(Arc::new(document)),
                    Ok(Loaded::Binary) => Content::Binary,
                    Ok(Loaded::TooLarge(size)) => Content::TooLarge(size),
                    Err(error) => Content::Failed(error.to_string()),
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn render_sidebar(&self, cx: &mut Context<Self>) -> Div {
        let theme = theme();
        let sidebar = div()
            .w(px(SIDEBAR_WIDTH))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .bg(theme.sidebar)
            .border_r_1()
            .border_color(theme.border)
            // A right-click that no row has taken: the empty part.
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    this.open_context_menu(None, event.position, cx)
                }),
            );

        if self.tree.roots().is_empty() {
            return sidebar.child(
                div()
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .text_color(theme.text_muted)
                            .child("No folder opened."),
                    )
                    .child(
                        div()
                            .id("open-folder")
                            .px_3()
                            .py_1()
                            .rounded_sm()
                            .bg(theme.accent)
                            .text_color(gpui::white())
                            .flex()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|style| style.opacity(0.9))
                            .on_click(|_, window, cx| {
                                window.dispatch_action(Box::new(OpenFolder), cx)
                            })
                            .child("Open Folder"),
                    ),
            );
        }

        let title = match &self.workspace_file {
            Some(file) => workspace_name(file).to_uppercase(),
            None => "FOLDERS".to_string(),
        };
        sidebar
            .child(
                div()
                    .h(px(SIDEBAR_HEADER_HEIGHT))
                    .flex_none()
                    .px_3()
                    .flex()
                    .items_center()
                    .text_size(px(11.))
                    .text_color(theme.text_muted)
                    .child(div().truncate().child(title)),
            )
            .children(
                self.name_input
                    .as_ref()
                    .map(|input| self.render_name_input(input, cx)),
            )
            .child(
                // Only the rows that are scrolled into view are built.
                uniform_list(
                    "file-tree",
                    self.tree.rows().len(),
                    cx.processor(|this, range: std::ops::Range<usize>, _window, cx| {
                        let rows = this.tree.rows();
                        let range = range.start.min(rows.len())..range.end.min(rows.len());
                        range
                            .map(|index| {
                                let row = &rows[index];
                                let selected =
                                    this.selected.as_ref().is_some_and(|(root, path)| {
                                        *root == row.root && *path == row.path
                                    });
                                render_row(index, row, selected)
                                    .on_click(cx.listener(
                                        move |this, _: &ClickEvent, _window, cx| {
                                            this.click_row(index, cx)
                                        },
                                    ))
                                    .on_mouse_down(
                                        MouseButton::Right,
                                        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                            this.open_context_menu(Some(index), event.position, cx);
                                            // Not also the sidebar's menu.
                                            cx.stop_propagation();
                                        }),
                                    )
                            })
                            .collect()
                    }),
                )
                .flex_1(),
            )
    }

    fn render_menu_bar(&self, cx: &mut Context<Self>) -> Div {
        let theme = theme();
        let menus = cx.get_menus().unwrap_or_default();
        div()
            .h(px(MENU_BAR_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .px_1()
            .bg(theme.sidebar)
            .border_b_1()
            .border_color(theme.border)
            .children(menus.into_iter().enumerate().map(|(index, menu)| {
                let open = self.open_menu() == Some(index);
                div()
                    .relative()
                    .child(
                        div()
                            .id(("menu", index))
                            .px_2()
                            .py_0p5()
                            .rounded_sm()
                            .hover(|style| style.bg(theme.hover))
                            .when(open, |title| title.bg(theme.selected))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                this.popup = Some(Popup::Menu(index));
                                cx.notify();
                            }))
                            .child(menu.name.clone()),
                    )
                    .when(open, |wrapper| {
                        wrapper.child(deferred(self.render_menu_items(&menu, cx)).with_priority(1))
                    })
            }))
    }

    fn render_menu_items(&self, menu: &OwnedMenu, cx: &mut Context<Self>) -> Div {
        let theme = theme();
        div()
            .absolute()
            .top(px(MENU_BAR_HEIGHT - 4.))
            .left_0()
            .min_w(px(200.))
            .py_1()
            .flex()
            .flex_col()
            .bg(theme.sidebar)
            .border_1()
            .border_color(theme.border)
            .rounded_sm()
            .shadow_md()
            .occlude()
            .children(menu.items.iter().enumerate().map(|(index, item)| {
                match item {
                    OwnedMenuItem::Action { name, action, .. } => {
                        let action = action.boxed_clone();
                        div()
                            .id(("menu-item", index))
                            .px_3()
                            .py_1()
                            .hover(|style| style.bg(theme.accent).text_color(gpui::white()))
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.popup = None;
                                cx.notify();
                                window.dispatch_action(action.boxed_clone(), cx);
                            }))
                            .child(SharedString::from(name.clone()))
                            .into_any_element()
                    }
                    // Submenus are not needed yet; draw anything else as a divider.
                    _ => div().my_1().h(px(1.)).bg(theme.border).into_any_element(),
                }
            }))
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
                    .child(file_view::render(self.file.as_ref(), cx)),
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

fn render_row(index: usize, row: &Row, selected: bool) -> Stateful<Div> {
    let theme = theme();
    let chevron = match (row.is_dir, row.expanded) {
        (true, true) => "▾",
        (true, false) => "▸",
        (false, _) => "",
    };
    div()
        .id(index)
        .h(px(ROW_HEIGHT))
        .w_full()
        .pl(px(8. + INDENT * row.depth as f32))
        .pr_2()
        .flex()
        .items_center()
        .gap_1()
        .when(selected, |this| this.bg(theme.selected))
        .when(!selected, |this| this.hover(|style| style.bg(theme.hover)))
        .when(row.unreadable, |this| this.text_color(theme.text_muted))
        // Root folders stand out from what is inside them.
        .when(row.depth == 0, |this| this.font_weight(FontWeight::BOLD))
        .child(
            div()
                .w(px(12.))
                .flex_none()
                .text_color(theme.text_muted)
                .child(chevron),
        )
        .child(div().truncate().child(SharedString::from(row.name.clone())))
}

/// The name of a workspace file without its extension.
fn workspace_name(file: &Path) -> String {
    file.file_stem()
        .unwrap_or(file.as_os_str())
        .to_string_lossy()
        .into_owned()
}

/// The last component of a path, or the whole path for a drive or `/`.
pub(crate) fn display_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}
