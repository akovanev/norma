//! Tabs that show no open file: a view of one, of what changed in one, or
//! of an issue. There are three kinds: a comparison (`diff_view`), a
//! preview (`preview`) and an issue (`issue_view`), which is drawn by the
//! preview's means (a preview whose source is the issue), so the preview's
//! functions below answer for it too.
//!
//! Such a tab has a name of the same kind as a file's ([`FileId`]) that
//! no [`OpenFile`](super::OpenFile) has: so everything that saves, closes,
//! reads again or renames open files never finds it, and nothing typed
//! reaches it (its body has a key context of its own, not `Editor`).
//! What walks the tabs of a pane, or takes the id of one, asks here what
//! it is. A picture file is not one of these: it is an open file whose
//! content is a picture (`image_view`).

use gpui::{Context, Div};

use super::{Editor, FileId};
use crate::model::paths::display_name;

impl Editor {
    /// Whether the tab `id` shows a view, not a file.
    pub(super) fn is_view(&self, id: FileId) -> bool {
        self.is_diff(id) || self.preview_by_id(id).is_some()
    }

    /// What the tab of the view `id` is called.
    pub(super) fn view_title(&self, id: FileId) -> Option<String> {
        self.diff_title(id).or_else(|| self.preview_title(id))
    }

    /// Closes the tab of the view `id` in the pane at `pane`, and the view
    /// itself with its last tab.
    pub(super) fn close_view_tab(&mut self, pane: usize, id: FileId, cx: &mut Context<Self>) {
        if self.is_diff(id) {
            self.close_diff_tab(pane, id, cx);
        } else {
            self.close_preview_tab(pane, id, cx);
        }
    }

    /// Closes every view.
    pub(super) fn close_views(&mut self, cx: &mut Context<Self>) {
        self.close_diffs(cx);
        let ids: Vec<FileId> = self.previews.iter().map(|preview| preview.id()).collect();
        for id in ids {
            self.remove_preview(id, cx);
        }
    }

    /// The body of the pane at `index`, under its tabs, if what it shows
    /// is a view.
    pub(super) fn render_view(&mut self, index: usize, cx: &mut Context<Self>) -> Option<Div> {
        self.render_diff(index, cx)
            .or_else(|| self.render_preview(index, cx))
    }

    /// What the tabs of the pane at `pane` are called, in order: a file by
    /// its name, a view by its title. For tests.
    pub fn pane_tab_titles(&self, pane: usize) -> Vec<String> {
        let Some(pane) = self.panes.get(pane) else {
            return Vec::new();
        };
        pane.tabs
            .iter()
            .filter_map(|tab| match self.file_by_id(tab.file) {
                Some(file) => Some(display_name(&file.path)),
                None => self.view_title(tab.file),
            })
            .collect()
    }
}
