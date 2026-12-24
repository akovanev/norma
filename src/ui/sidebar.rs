//! The left side of the window: the tree of open folders. What its context
//! menu does is in `tree_actions`.

use std::{
    io,
    path::{Path, PathBuf},
};

use gpui::{
    ClickEvent, Context, Div, Entity, EventEmitter, FocusHandle, FontWeight, MouseButton,
    MouseDownEvent, ScrollStrategy, SharedString, Stateful, UniformListScrollHandle, Window, div,
    prelude::*, px, uniform_list,
};

use super::{
    editor::Editor,
    git_view::{Git, state_color},
    icons::{self, FOLDER_OPEN, NEW_FILE, NEW_FOLDER, icon, icon_path},
    issues_view::Issues,
    layout::{
        self, INDENT, SIDEBAR_HEADER_HEIGHT, SIDEBAR_SWITCH_BUTTON_WIDTH, SIDEBAR_SWITCH_HEIGHT,
        TREE_BUTTON_SIZE, TREE_BUTTONS_RIGHT, row_height,
    },
    search_view::Search,
    settings::explorer_text,
    theme::{icon_color, theme},
    tree_actions::{ContextMenu, NameInput, TreeCommand},
};
use crate::model::{
    file_ops,
    file_tree::{self, FileTree, RootId, Row, ToRead},
    git::PathState,
    watch::DiskChange,
};
use crate::ui::editor::issue_view::IssueRequest;

/// What the sidebar tells whoever is listening.
pub enum SidebarEvent {
    /// A folder was taken out of the workspace from the context menu.
    FoldersChanged,
    /// The keyboard is given back to the text (Escape in Find in Files):
    /// the workspace knows which text is in view.
    KeyboardLeft,
}

/// What the sidebar can show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarView {
    /// The tree of open folders.
    Explorer,
    /// What is changed and what is staged, as git has it.
    Git,
    /// Text looked for in every file of the open folders.
    Search,
    /// The issues of what is open.
    Issues,
}

pub struct Sidebar {
    /// Which of the views is shown.
    view: SidebarView,
    /// What git says of the open folders.
    pub(crate) git: Git,
    /// What is looked for in the open folders, and what was found.
    pub(crate) search: Search,
    /// The issues of what is open.
    pub(crate) issues: Issues,
    pub(crate) tree: FileTree,
    /// Bumped every time the folders are replaced, so directory listings that
    /// were still being read for the previous ones are thrown away.
    generation: u64,
    /// The selected row of the tree: its root folder and path.
    pub(crate) selected: Option<(RootId, PathBuf)>,
    /// Where the tree is scrolled to.
    scroll: UniformListScrollHandle,
    /// The file the editor was showing when last looked at; the selection
    /// follows it when it changes.
    followed: Option<PathBuf>,
    /// The selected row is to be scrolled into view once it is listed.
    reveal_selected: bool,
    /// Where files are shown, to open them in and to ask what is unsaved.
    pub(crate) editor: Entity<Editor>,
    /// The name of the workspace, shown above the tree, if the folders
    /// are one.
    workspace_name: Option<String>,
    /// The context menu, if it is open.
    pub(crate) context_menu: Option<ContextMenu>,
    /// The name being typed for a new or renamed file, if any.
    pub(crate) name_input: Option<NameInput>,
    /// Keyboard focus of the name field.
    pub(crate) name_focus: FocusHandle,
    /// Keyboard focus of the field for the message of a commit.
    pub(crate) message_focus: FocusHandle,
    /// How things are deleted. Tests replace it, to stay out of the real
    /// Trash.
    pub(crate) trash: fn(&Path) -> io::Result<()>,
}

impl EventEmitter<SidebarEvent> for Sidebar {}

impl Sidebar {
    pub fn new(editor: Entity<Editor>, cx: &mut Context<Self>) -> Self {
        // The tree marks files with unsaved changes, so it is drawn again
        // whenever the editor changes.
        cx.observe(&editor, |this, _, cx| {
            this.follow_editor(cx);
            cx.notify();
        })
        .detach();
        // What the tab of an issue changes is asked of the issues here.
        cx.subscribe(&editor, |this, _, request: &IssueRequest, cx| {
            this.issue_requested(request, cx)
        })
        .detach();
        Self {
            view: SidebarView::Explorer,
            git: Git::default(),
            search: Search::new(cx.focus_handle()),
            issues: Issues::new(cx.focus_handle()),
            scroll: UniformListScrollHandle::new(),
            followed: None,
            reveal_selected: false,
            tree: FileTree::new(),
            generation: 0,
            selected: None,
            editor,
            workspace_name: None,
            context_menu: None,
            name_input: None,
            name_focus: cx.focus_handle(),
            message_focus: cx.focus_handle(),
            trash: file_ops::trash,
        }
    }

    pub fn tree(&self) -> &FileTree {
        &self.tree
    }

    /// The context menu, if it is open.
    pub fn context_menu(&self) -> Option<&ContextMenu> {
        self.context_menu.as_ref()
    }

    pub fn close_context_menu(&mut self, cx: &mut Context<Self>) {
        if self.context_menu.take().is_some() {
            cx.notify();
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

    /// Sets the name shown above the tree: that of the workspace, or
    /// `None` for folders that are not one.
    pub fn set_workspace_name(&mut self, name: Option<String>, cx: &mut Context<Self>) {
        self.workspace_name = name;
        cx.notify();
    }

    /// Adds `folders` to the ones that are open. A folder that is open
    /// already is not added twice.
    pub fn add_folders(&mut self, folders: Vec<PathBuf>, cx: &mut Context<Self>) {
        for folder in folders {
            if let Some(read) = self.tree.add_root(folder) {
                self.load(read, cx);
            }
        }
        self.search_again(cx);
        self.refresh_git(cx);
        cx.notify();
    }

    /// Closes every folder.
    pub fn close_folders(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        self.tree = FileTree::new();
        self.selected = None;
        self.name_input = None;
        self.context_menu = None;
        self.forget_search();
        self.refresh_git(cx);
        cx.notify();
    }

    /// Selects the file the editor shows, when that has changed to another.
    fn follow_editor(&mut self, cx: &mut Context<Self>) {
        let editor = self.editor.read(cx);
        let shown = editor.file().map(|file| &file.path);
        if shown == self.followed.as_ref() {
            return;
        }
        self.followed = shown.cloned();
        if let Some(path) = self.followed.clone() {
            self.reveal(&path, cx);
        }
    }

    /// Selects the row of the file at `path`, opening the folders it is in
    /// and scrolling to it. A file in none of the folders leaves nothing
    /// selected.
    pub fn reveal(&mut self, path: &Path, cx: &mut Context<Self>) {
        // The row that was clicked to show it stays the selected one, even
        // if another root shows the file too.
        if self
            .selected
            .as_ref()
            .is_some_and(|(_, selected)| selected == path)
        {
            return;
        }
        let Some((root, to_read)) = self.tree.reveal(path) else {
            self.selected = None;
            cx.notify();
            return;
        };
        for read in to_read {
            self.load(read, cx);
        }
        self.selected = Some((root, path.to_path_buf()));
        self.reveal_selected = true;
        self.scroll_to_selected();
        cx.notify();
    }

    /// Selects the row of the folder at `path` and opens it, with the
    /// folders it is in, scrolling to it. A root folder is one too. A
    /// folder in none of the open ones changes nothing.
    pub fn reveal_folder(&mut self, path: &Path, cx: &mut Context<Self>) {
        let Some((root, to_read)) = self.tree.reveal_folder(path) else {
            return;
        };
        for read in to_read {
            self.load(read, cx);
        }
        self.selected = Some((root, path.to_path_buf()));
        self.reveal_selected = true;
        self.scroll_to_selected();
        cx.notify();
    }

    /// Scrolls to the selected row if that was asked for and the row is
    /// listed by now.
    fn scroll_to_selected(&mut self) {
        if !self.reveal_selected {
            return;
        }
        let Some((root, path)) = &self.selected else {
            self.reveal_selected = false;
            return;
        };
        let row = self
            .tree
            .rows()
            .iter()
            .position(|row| row.root == *root && row.path == *path);
        if let Some(index) = row {
            self.scroll.scroll_to_item(index, ScrollStrategy::Center);
            self.reveal_selected = false;
        }
    }

    /// The selected row, as the name of its root folder and its path.
    pub fn selected(&self) -> Option<&Path> {
        self.selected.as_ref().map(|(_, path)| path.as_path())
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
                this.scroll_to_selected();
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Takes in changes that something else made on disk: the folders they
    /// are in are read again wherever the tree shows them open.
    pub fn disk_changed(&mut self, change: &DiskChange, cx: &mut Context<Self>) {
        self.git_disk_changed(change, cx);
        let to_read: Vec<ToRead> = if change.anything {
            self.tree.refresh_all()
        } else {
            let folders = change.folders();
            folders
                .into_iter()
                .flat_map(|folder| self.tree.refresh(folder))
                .collect()
        };
        for read in to_read {
            self.reload(read, cx);
        }
    }

    /// Reads a directory that is shown already on a background thread, and
    /// lists it again if it is not as it is shown. One that is the same is
    /// left alone, with the folders open in it: most changes on disk are
    /// to what is in files, not to which files there are.
    fn reload(&mut self, read: ToRead, cx: &mut Context<Self>) {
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
                if let Ok(entries) = &listing
                    && this.tree.shows(&read, entries)
                {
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

    pub(crate) fn click_row(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        // The keyboard now belongs to the tree, not to the text.
        window.blur(cx);
        let Some(row) = self.tree.rows().get(index) else {
            return;
        };
        let path = row.path.clone();
        self.selected = Some((row.root, path.clone()));
        self.reveal_selected = false;
        if !row.is_dir {
            self.editor.update(cx, |editor, cx| editor.open(path, cx));
        } else if let Some(read) = self.tree.toggle(index) {
            self.load(read, cx);
        }
        cx.notify();
    }

    /// Which of its views the sidebar shows.
    pub fn view(&self) -> SidebarView {
        self.view
    }

    /// Shows the folders or what git says of them.
    pub fn show(&mut self, view: SidebarView, cx: &mut Context<Self>) {
        self.view = view;
        self.context_menu = None;
        self.issues.input = None;
        cx.notify();
    }

    /// The row at the top that switches between the views: one icon
    /// each, `SIDEBAR_SWITCH_BUTTON_WIDTH` wide (a new view is a line in
    /// `views`).
    fn render_switch(&self, cx: &mut Context<Self>) -> Div {
        let theme = theme();
        let changed = self.git_count();
        let views: [(&'static str, &'static str, &'static str, SidebarView, usize);
            layout::SIDEBAR_VIEWS] = [
            (
                "show-explorer",
                icons::EXPLORER,
                "Explorer",
                SidebarView::Explorer,
                0,
            ),
            (
                "show-git",
                icons::SOURCE_CONTROL,
                "Source Control",
                SidebarView::Git,
                changed,
            ),
            (
                "show-search",
                icons::SEARCH,
                "Search",
                SidebarView::Search,
                0,
            ),
            (
                "show-issues",
                icons::ISSUES,
                "Tasks",
                SidebarView::Issues,
                self.issue_count(),
            ),
        ];
        let button = |(id, path, name, view, count): (
            &'static str,
            &'static str,
            &'static str,
            SidebarView,
            usize,
        )| {
            let shown = self.view == view;
            let color = if shown { theme.text } else { theme.text_muted };
            div()
                .id(id)
                .group(id)
                .w(px(SIDEBAR_SWITCH_BUTTON_WIDTH))
                .h_full()
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .gap_1()
                .cursor_pointer()
                .border_b_2()
                .map(|button| {
                    if shown {
                        button.border_color(theme.accent)
                    } else {
                        // The same height as with the line under it.
                        button
                            .border_color(theme.sidebar)
                            .hover(|style| style.text_color(theme.text))
                    }
                })
                .text_color(color)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.show(view, cx)))
                .tooltip(move |_, cx| cx.new(|_| SwitchHint(name)).into())
                .child(
                    icons::icon(path, color)
                        .size(px(16.))
                        .group_hover(id, |style| style.text_color(theme.text)),
                )
                .when(count > 0, |button| {
                    button.child(
                        div()
                            .text_size(explorer_text(10.))
                            .child(SharedString::from(count.to_string())),
                    )
                })
        };
        div()
            .h(px(SIDEBAR_SWITCH_HEIGHT))
            .flex_none()
            .flex()
            // A narrow sidebar cuts the last button off.
            .overflow_hidden()
            .border_b_1()
            .border_color(theme.border)
            .children(views.map(button))
    }

    fn render_tree(&self, cx: &mut Context<Self>) -> Div {
        let theme = theme();
        let sidebar = div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            // A right-click that no row has taken: the empty part.
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    this.open_context_menu(None, event.position, cx)
                }),
            );

        if self.tree.roots().is_empty() {
            return sidebar.child(
                // Only a word: a folder is opened from the list drawn
                // where the text would be, the menu or the keys.
                div()
                    .p_4()
                    .text_color(theme.text_muted)
                    .child("No folder opened."),
            );
        }

        let title = match &self.workspace_name {
            Some(name) => name.to_uppercase(),
            None => "FOLDERS".to_string(),
        };
        sidebar
            .child(
                div()
                    .h(px(SIDEBAR_HEADER_HEIGHT))
                    .flex_none()
                    .pl_3()
                    .pr(px(TREE_BUTTONS_RIGHT))
                    .flex()
                    .items_center()
                    .text_size(explorer_text(11.))
                    .text_color(theme.text_muted)
                    .child(div().flex_1().min_w_0().truncate().child(title))
                    // Where `layout::tree_button_center` says they are.
                    .child(tree_button("new-file", NEW_FILE, TreeCommand::NewFile, cx))
                    .child(tree_button(
                        "new-folder",
                        NEW_FOLDER,
                        TreeCommand::NewFolder,
                        cx,
                    )),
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
                                let unsaved = this.editor.read(cx).is_dirty(&row.path);
                                let selected =
                                    this.selected.as_ref().is_some_and(|(root, path)| {
                                        *root == row.root && *path == row.path
                                    });
                                let git = this.git_state(&row.path, row.is_dir);
                                let dragged = DraggedFile {
                                    path: row.path.clone(),
                                    folder: row.is_dir,
                                    name: row.name.clone().into(),
                                };
                                render_row(index, row, selected, unsaved, git)
                                    // Onto the assistant, to attach it.
                                    .on_drag(dragged, |dragged, _, _, cx| {
                                        cx.new(|_| DraggedPreview(dragged.name.clone()))
                                    })
                                    .on_click(cx.listener(
                                        move |this, _: &ClickEvent, window, cx| {
                                            this.click_row(index, window, cx)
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
                .track_scroll(&self.scroll)
                .flex_1(),
            )
    }
}

/// A file or a folder of the tree being dragged: dropped on the
/// assistant, it is attached to the message (`AssistantPanel::drop_file`).
/// By path, never by row, which shifts as the tree changes.
#[derive(Clone)]
pub struct DraggedFile {
    pub path: PathBuf,
    pub folder: bool,
    pub name: SharedString,
}

/// What follows the mouse while a row of the tree, or a task, is dragged:
/// its name.
pub(crate) struct DraggedPreview(pub(crate) SharedString);

impl Render for DraggedPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let theme = theme();
        div()
            .px_2()
            .py_1()
            .bg(theme.selected)
            .border_1()
            .border_color(theme.border)
            .rounded_sm()
            .text_color(theme.text)
            .text_size(px(13.))
            .opacity(0.9)
            .child(self.0.clone())
    }
}

impl Render for Sidebar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The count on the switch needs them.
        self.list_issues(cx);
        // The menu is drawn over the whole window, at the mouse.
        let menu = self
            .context_menu
            .as_ref()
            .map(|menu| self.render_context_menu(menu, cx));
        let theme = theme();
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.sidebar)
            .border_l_1()
            .border_color(theme.border)
            // At the size chosen for the sidebar; its rows are as much
            // taller (`layout::row_height`).
            .text_size(explorer_text(13.))
            .child(self.render_switch(cx))
            .child(match self.view {
                SidebarView::Explorer => self.render_tree(cx),
                SidebarView::Git => self.render_git(window, cx),
                SidebarView::Search => self.render_search(window, cx),
                SidebarView::Issues => self.render_issues(window, cx),
            })
            .children(menu)
    }
}

/// A button of the row above the tree, which does what the item `command`
/// of the context menu does, in the folder that is selected.
fn tree_button(
    id: &'static str,
    picture: &'static str,
    command: TreeCommand,
    cx: &mut Context<Sidebar>,
) -> Stateful<Div> {
    let theme = theme();
    div()
        .id(id)
        .size(px(TREE_BUTTON_SIZE))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_sm()
        .cursor_pointer()
        .hover(|style| style.bg(theme.selected))
        // On the click, not the press: the press is what closes a name
        // field that is open, and this opens the next one.
        .on_click(
            cx.listener(move |this, _: &ClickEvent, window, cx| this.new_item(command, window, cx)),
        )
        .child(icon(picture, theme.text))
}

fn render_row(
    index: usize,
    row: &Row,
    selected: bool,
    unsaved: bool,
    git: Option<PathState>,
) -> Stateful<Div> {
    let theme = theme();
    // What git says of a file is said again at the end of its row, with
    // a letter; of a folder, with a dot for what is inside it.
    let mark = match git {
        Some(PathState::Changed(change)) if !row.is_dir => Some(change.letter().to_string()),
        Some(PathState::Changed(_)) => Some("•".to_string()),
        _ => None,
    };
    let chevron = match (row.is_dir, row.expanded) {
        (true, true) => "▾",
        (true, false) => "▸",
        (false, _) => "",
    };
    div()
        .id(index)
        .h(px(row_height()))
        .w_full()
        .pl(px(8. + INDENT * row.depth as f32))
        .pr_2()
        .flex()
        .items_center()
        .gap_1()
        .when(selected, |this| this.bg(theme.selected))
        .when(!selected, |this| this.hover(|style| style.bg(theme.hover)))
        // The name takes the colour of what git says of it.
        .when_some(git, |this, state| this.text_color(state_color(state)))
        .when(row.unreadable, |this| this.text_color(theme.text_muted))
        // Root folders stand out from what is inside them.
        .when(row.depth == 0, |this| this.font_weight(FontWeight::BOLD))
        .child(
            div()
                .w(explorer_text(12.))
                .flex_none()
                .text_color(theme.text_muted)
                .child(chevron),
        )
        // What kind of thing it is, in the colour of its kind whatever
        // git says of the name.
        .child(icon(
            if row.is_dir && row.expanded {
                FOLDER_OPEN
            } else {
                icon_path(row.icon)
            },
            icon_color(row.icon),
        ))
        .child(
            div()
                .flex_1()
                .truncate()
                .child(SharedString::from(row.name.clone())),
        )
        // A dot marks a file with unsaved changes.
        .children(unsaved.then(|| div().flex_none().child("●")))
        .children(mark.map(|mark| {
            div()
                .w(explorer_text(12.))
                .flex_none()
                .flex()
                .justify_center()
                .font_weight(FontWeight::NORMAL)
                .child(mark)
        }))
}

/// What is said of a button of the switch while the mouse rests on it.
struct SwitchHint(&'static str);

impl Render for SwitchHint {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let theme = theme();
        div()
            .px_2()
            .py_1()
            .bg(theme.sidebar)
            .border_1()
            .border_color(theme.border)
            .rounded_sm()
            .text_color(theme.text)
            .text_size(px(12.))
            .child(self.0)
    }
}
