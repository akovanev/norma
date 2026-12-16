//! The main window: menu bar (where the OS has none), folder tree on the
//! left, and the clicked file on the right.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use gpui::{
    ClickEvent, Context, Div, Hsla, MouseButton, OwnedMenu, OwnedMenuItem, PathPromptOptions,
    SharedString, Stateful, Window, actions, deferred, div, prelude::*, px, rgb, uniform_list,
};

use crate::{
    document::{self, Loaded},
    file_tree::{self, FileTree, Row},
    file_view::{self, Content, OpenFile},
};

actions!(orion, [OpenFolder, Quit]);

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
    }
}

pub struct Workspace {
    tree: Option<FileTree>,
    /// Bumped every time a folder is opened, so directory listings that were
    /// still being read for the previous folder are thrown away.
    generation: u64,
    selected: Option<PathBuf>,
    /// The file shown to the right of the tree.
    file: Option<OpenFile>,
    /// Bumped every time a file is opened, so that when files are clicked
    /// faster than they load, only the last one clicked is shown.
    file_request: usize,
    /// Draw the menus inside the window (the OS has no global menu bar).
    in_window_menu: bool,
    /// Index of the in-window menu that is dropped down.
    open_menu: Option<usize>,
    /// How many times the folder picker has been shown.
    folder_prompts: usize,
}

impl Workspace {
    pub fn new(folder: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut workspace = Self {
            tree: None,
            generation: 0,
            selected: None,
            file: None,
            file_request: 0,
            // ORION_MENU_BAR=1 forces the in-window menu on macOS, to work on
            // it without a Windows machine.
            in_window_menu: !cfg!(target_os = "macos")
                || std::env::var_os("ORION_MENU_BAR").is_some(),
            open_menu: None,
            folder_prompts: 0,
        };
        if let Some(folder) = folder {
            workspace.open_folder(folder, window, cx);
        }
        workspace
    }

    pub fn tree(&self) -> Option<&FileTree> {
        self.tree.as_ref()
    }

    /// Index of the in-window menu that is dropped down, if any.
    pub fn open_menu(&self) -> Option<usize> {
        self.open_menu
    }

    /// The file shown to the right of the tree, if any.
    pub fn file(&self) -> Option<&OpenFile> {
        self.file.as_ref()
    }

    /// How many times the folder picker has been shown.
    pub fn folder_prompts(&self) -> usize {
        self.folder_prompts
    }

    /// Whether the menus are drawn inside the window. Defaults to what the
    /// platform needs.
    pub fn set_in_window_menu(&mut self, in_window_menu: bool, cx: &mut Context<Self>) {
        self.in_window_menu = in_window_menu;
        cx.notify();
    }

    /// Shows the system folder picker and opens the chosen folder.
    pub fn prompt_for_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.folder_prompts += 1;
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(mut paths))) = chosen.await
                && let Some(path) = paths.pop()
            {
                this.update_in(cx, |this, window, cx| this.open_folder(path, window, cx))
                    .ok();
            }
        })
        .detach();
    }

    pub fn open_folder(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        window.set_window_title(&format!("{} — Orion", display_name(&path)));
        self.generation += 1;
        self.selected = None;
        self.file = None;
        self.file_request += 1;
        self.tree = Some(FileTree::new(path.clone()));
        self.load(path, cx);
        cx.notify();
    }

    /// Reads `dir` on a background thread and adds its entries to the tree.
    fn load(&mut self, dir: PathBuf, cx: &mut Context<Self>) {
        let generation = self.generation;
        cx.spawn(async move |this, cx| {
            let listing = cx
                .background_spawn({
                    let dir = dir.clone();
                    async move { file_tree::read_dir(&dir) }
                })
                .await;
            this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                let Some(tree) = &mut this.tree else { return };
                for subfolder in tree.set_children(&dir, listing) {
                    this.load(subfolder, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn click_row(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(tree) = &mut self.tree else { return };
        let Some(row) = tree.rows().get(index) else {
            return;
        };
        let path = row.path.clone();
        self.selected = Some(path.clone());
        if !row.is_dir {
            self.open_file(path, cx);
        } else if let Some(dir) = tree.toggle(index) {
            self.load(dir, cx);
        }
        cx.notify();
    }

    /// Reads `path` on a background thread and shows it next to the tree.
    pub fn open_file(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.file_request += 1;
        let request = self.file_request;
        self.file = Some(OpenFile {
            path: path.clone(),
            content: Content::Loading,
        });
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
            .border_color(theme.border);

        let Some(tree) = &self.tree else {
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
                    .child(
                        div()
                            .truncate()
                            .child(display_name(tree.root()).to_uppercase()),
                    ),
            )
            .child(
                // Only the rows that are scrolled into view are built.
                uniform_list(
                    "file-tree",
                    tree.rows().len(),
                    cx.processor(|this, range: std::ops::Range<usize>, _window, cx| {
                        let Some(tree) = &this.tree else {
                            return Vec::new();
                        };
                        let rows = tree.rows();
                        let range = range.start.min(rows.len())..range.end.min(rows.len());
                        range
                            .map(|index| {
                                let row = &rows[index];
                                let selected = this.selected.as_ref() == Some(&row.path);
                                render_row(index, row, selected).on_click(cx.listener(
                                    move |this, _: &ClickEvent, _window, cx| {
                                        this.click_row(index, cx)
                                    },
                                ))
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
                let open = self.open_menu == Some(index);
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
                                this.open_menu = Some(index);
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
                                this.open_menu = None;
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
                    .child(file_view::render(self.file.as_ref(), self.file_request)),
            )
            .when(self.open_menu.is_some(), |root| {
                // Covers the window under the dropped-down menu, so a click
                // anywhere else closes the menu instead of reaching the UI.
                root.child(deferred(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .occlude()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _window, cx| {
                                this.open_menu = None;
                                cx.notify();
                            }),
                        ),
                ))
            })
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
        .child(
            div()
                .w(px(12.))
                .flex_none()
                .text_color(theme.text_muted)
                .child(chevron),
        )
        .child(div().truncate().child(SharedString::from(row.name.clone())))
}

/// The last component of a path, or the whole path for a drive or `/`.
pub(crate) fn display_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}
