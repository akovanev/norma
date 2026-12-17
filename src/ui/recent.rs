//! What was opened lately: kept for the workspace, shown in File → Open
//! Recent and, in a window with nothing open, where the text would be.

use std::{path::PathBuf, sync::Arc};

use gpui::{
    AnyElement, App, ClickEvent, Context, FontWeight, SharedString, Window, div, prelude::*, px,
};

use super::{layout::MENU_BAR_HEIGHT, theme::theme, workspace::Workspace};
use crate::{
    app::actions::{OpenFolder, OpenWorkspace},
    model::recent::{Entry, Recent, Store},
};

/// How tall the editor's row of tabs is: the list is drawn under it, so
/// that the buttons at its end can still be clicked.
const TAB_ROW_HEIGHT: f32 = 30.;
/// Where the list is in the space under the row of tabs.
pub const RECENT_TOP: f32 = 32.;
pub const RECENT_LEFT: f32 = 40.;
/// How tall a heading ("Start", "Recent") and each row under it are.
pub const RECENT_HEADING_HEIGHT: f32 = 28.;
pub const RECENT_ROW_HEIGHT: f32 = 26.;
/// The space between the two groups.
const RECENT_GAP: f32 = 16.;

/// Vertical centre of the row of the entry at `index` of the list shown
/// with nothing open. For tests that click on them.
pub fn recent_row_center_y(index: usize, in_window_menu: bool) -> f32 {
    let menu_bar = if in_window_menu { MENU_BAR_HEIGHT } else { 0. };
    menu_bar
        + TAB_ROW_HEIGHT
        + RECENT_TOP
        + RECENT_HEADING_HEIGHT
        + 2. * RECENT_ROW_HEIGHT
        + RECENT_GAP
        + RECENT_HEADING_HEIGHT
        + RECENT_ROW_HEIGHT * (index as f32 + 0.5)
}

/// What was opened lately, and where it is kept.
#[derive(Default)]
pub(crate) struct RecentList {
    list: Recent,
    /// Where the list is kept between runs, once
    /// [`Workspace::use_recent`] has been called.
    store: Option<Arc<Store>>,
    /// Whether what was kept has been read. Until it has, nothing is
    /// written, or a list of one would replace the one that is kept.
    loaded: bool,
    /// Counts what was handed over to be written, so that what was handed
    /// over last is what stays.
    turn: u64,
}

impl Workspace {
    /// Keeps what is opened in `file` from now on, and reads what was
    /// kept there. Only `main.rs` calls this, so the UI test never touches
    /// the list of whoever runs it; without it the list is only kept while
    /// the app runs.
    pub fn use_recent(&mut self, file: Option<PathBuf>, cx: &mut Context<Self>) {
        let Some(file) = file else {
            return;
        };
        let store = Arc::new(Store::new(file));
        self.recent.store = Some(store.clone());
        self.recent.loaded = false;
        cx.spawn(async move |this, cx| {
            let kept = cx.background_spawn(async move { store.load() }).await;
            this.update(cx, |this, cx| {
                this.recent.loaded = true;
                // What was opened while it was being read is newer.
                let merged = kept.clone().under(&this.recent.list);
                let changed = merged != kept;
                this.recent.list = merged;
                if changed {
                    this.save_recent(cx);
                }
                this.update_menus(cx);
            })
            .ok();
        })
        .detach();
    }

    /// What was opened lately, newest first.
    pub fn recent(&self) -> &[Entry] {
        self.recent.list.entries()
    }

    /// Puts what is open now at the top of the list.
    pub(crate) fn remember_opened(&mut self, cx: &mut Context<Self>) {
        let Some(entry) = Entry::of(self.workspace_file.as_deref(), &self.folders(cx)) else {
            return;
        };
        if self.recent.list.add(entry) {
            self.recent_changed(cx);
        }
    }

    /// Forgets everything that was opened lately.
    pub fn clear_recent(&mut self, cx: &mut Context<Self>) {
        if self.recent.list.clear() {
            self.recent_changed(cx);
        }
    }

    fn recent_changed(&mut self, cx: &mut Context<Self>) {
        self.save_recent(cx);
        self.update_menus(cx);
    }

    /// Writes the list on a background thread.
    fn save_recent(&mut self, cx: &mut Context<Self>) {
        let Some(store) = self.recent.store.clone() else {
            return;
        };
        if !self.recent.loaded {
            return;
        }
        self.recent.turn += 1;
        let turn = self.recent.turn;
        let list = self.recent.list.clone();
        // Not being able to keep it is no reason to bother the user.
        cx.background_spawn(async move {
            store.save(turn, &list).ok();
        })
        .detach();
    }

    /// Opens `entry` again, in place of what is open now, as Open Folder
    /// and Open Workspace do. What is no longer there is taken out of the
    /// list, and what is open stays open; of a set of folders, the ones
    /// that are still there are opened.
    pub fn open_recent(&mut self, entry: Entry, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            let there = cx
                .background_spawn({
                    let entry = entry.clone();
                    async move {
                        match &entry {
                            Entry::Folders(folders) => folders
                                .iter()
                                .filter(|folder| folder.is_dir())
                                .cloned()
                                .collect::<Vec<_>>(),
                            Entry::Workspace(file) => {
                                file.is_file().then(|| file.clone()).into_iter().collect()
                            }
                        }
                    }
                })
                .await;
            this.update_in(cx, |this, window, cx| {
                if there.len() != entry.paths().len() && this.recent.list.remove(&entry) {
                    this.recent_changed(cx);
                }
                if there.is_empty() {
                    let home = std::env::home_dir();
                    this.explain(
                        &format!("“{}” is no longer there.", entry.name()),
                        &entry.location(home.as_deref()),
                        window,
                        cx,
                    );
                    return;
                }
                match entry {
                    Entry::Folders(_) => this.open_folders(there, window, cx),
                    Entry::Workspace(file) => this.open_workspace_or_explain(file, window, cx),
                }
            })
            .ok();
        })
        .detach();
    }

    /// Whether the window has nothing open: no folder, no workspace, no
    /// tab.
    fn shows_nothing(&self, cx: &App) -> bool {
        let editor = self.editor.read(cx);
        self.workspace_file.is_none()
            && self.folders(cx).is_empty()
            && editor.files().is_empty()
            && editor.pane_count() == 1
            // A comparison is a tab with no file.
            && editor.tab_titles().is_empty()
    }

    /// With nothing open, where the text would be: how to open something,
    /// and what was opened lately.
    pub(crate) fn render_recent(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.shows_nothing(cx) {
            return None;
        }
        let theme = theme();
        let home = std::env::home_dir();
        let heading = |text: &'static str| {
            div()
                .h(px(RECENT_HEADING_HEIGHT))
                .flex_none()
                .flex()
                .items_center()
                .text_size(px(15.))
                .child(text)
        };
        let link = |id: &'static str, text: &'static str, open: fn(&mut Window, &mut App)| {
            div()
                .id(id)
                .h(px(RECENT_ROW_HEIGHT))
                .flex_none()
                .flex()
                .items_center()
                .child(
                    div()
                        .text_color(theme.link)
                        .cursor_pointer()
                        .hover(|style| style.underline())
                        .child(text),
                )
                .on_click(move |_: &ClickEvent, window, cx| open(window, cx))
        };
        let entries = self.recent();
        let rows: Vec<AnyElement> = if entries.is_empty() {
            vec![
                div()
                    .h(px(RECENT_ROW_HEIGHT))
                    .flex_none()
                    .flex()
                    .items_center()
                    .text_color(theme.text_muted)
                    .child("Nothing opened yet.")
                    .into_any_element(),
            ]
        } else {
            entries
                .iter()
                .enumerate()
                .map(|(index, entry)| {
                    let open = entry.clone();
                    div()
                        .id(("recent", index))
                        .h(px(RECENT_ROW_HEIGHT))
                        .flex_none()
                        .px_2()
                        // The text lines up with the headings.
                        .ml(px(-8.))
                        .rounded_sm()
                        .flex()
                        .items_center()
                        .gap_3()
                        .cursor_pointer()
                        .hover(|style| style.bg(theme.hover))
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.open_recent(open.clone(), window, cx)
                        }))
                        .child(
                            div()
                                .flex_none()
                                .font_weight(FontWeight::BOLD)
                                .child(SharedString::from(entry.name())),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_color(theme.text_muted)
                                .child(SharedString::from(entry.location(home.as_deref()))),
                        )
                        .into_any_element()
                })
                .collect()
        };
        Some(
            div()
                .id("recent-list")
                .absolute()
                .top(px(TAB_ROW_HEIGHT))
                .left_0()
                .right_0()
                .bottom_0()
                .bg(theme.background)
                .occlude()
                .overflow_y_scroll()
                .pt(px(RECENT_TOP))
                .pl(px(RECENT_LEFT))
                .pr(px(RECENT_LEFT))
                .flex()
                .flex_col()
                .child(heading("Start"))
                .child(link(
                    "recent-open-folder",
                    "Open Folder…",
                    |window, cx| window.dispatch_action(Box::new(OpenFolder), cx),
                ))
                .child(link(
                    "recent-open-workspace",
                    "Open Workspace…",
                    |window, cx| window.dispatch_action(Box::new(OpenWorkspace), cx),
                ))
                .child(div().h(px(RECENT_GAP)).flex_none())
                .child(heading("Recent"))
                .children(rows)
                .into_any_element(),
        )
    }
}
