//! What is remembered of the editor between runs, for each workspace
//! (`model::session`): the panes from left to right, each with its tabs
//! in order and the one shown, which pane was active, and for each tab of
//! a file its selection, the line at the top of its view and what was
//! folded. A preview comes back as a preview of the file it follows; a
//! comparison does not come back.
//!
//! Bringing them back opens each file once, by its path, and reads it on
//! a background thread as opening one does; what is to be done to a tab
//! once its file is there waits in the tab (`Tab::refold`, `Tab::top`),
//! and the selection is brought inside the text when it is read
//! (`clamp_selections`). Nothing of it is a place to go back to, and the
//! keyboard stays where it was.

use std::path::Path;

use gpui::{Context, Window, px};

use super::{Content, Editor, FileId, OpenFile, Tab, image_view, preview::Kind};
use crate::model::{
    buffer::{Buffer, Selection},
    fold,
    session::{PaneEntry, TabEntry},
};

/// What tells one arrangement of the tabs from another: which panes there
/// are, which tabs each has in what order and which it shows, which pane
/// is active, the zoom, and how many times open files were renamed. Cheap to make, so that it can be compared
/// whenever the editor changes, to save only when it is news.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LayoutMark(Vec<u64>);

/// Of `lines`, those that can still be folded in `buffer`, in order.
pub(super) fn foldable(buffer: &Buffer, lines: Vec<usize>) -> Vec<usize> {
    lines
        .into_iter()
        .filter(|line| *line < buffer.line_count() && fold::can_fold(buffer, *line))
        .collect()
}

impl Editor {
    /// What tells this arrangement of the tabs from another.
    pub fn layout_mark(&self) -> LayoutMark {
        let mut mark = Vec::new();
        for pane in &self.panes {
            mark.push(pane.id.0);
            mark.push(pane.tabs.len() as u64);
            mark.extend(pane.tabs.iter().map(|tab| tab.file.0));
            mark.push(pane.active as u64);
        }
        mark.push(self.active_pane as u64);
        mark.push(u64::from(self.zoom_percent()));
        mark.push(self.renames);
        LayoutMark(mark)
    }

    /// The panes as they are now, to remember, with the index among them
    /// of the active one. Panes with nothing to remember are left out.
    pub fn layout(&self) -> (Vec<PaneEntry>, usize) {
        let mut panes = Vec::new();
        let mut active_pane = 0;
        for (index, pane) in self.panes.iter().enumerate() {
            let mut tabs = Vec::new();
            let mut active = 0;
            for (at, tab) in pane.tabs.iter().enumerate() {
                let Some(entry) = self.tab_entry(tab) else {
                    continue;
                };
                if at <= pane.active {
                    active = tabs.len();
                }
                tabs.push(entry);
            }
            if tabs.is_empty() {
                continue;
            }
            if index <= self.active_pane {
                active_pane = panes.len();
            }
            panes.push(PaneEntry { tabs, active });
        }
        (panes, active_pane)
    }

    /// What to remember of `tab`: nothing for a comparison.
    fn tab_entry(&self, tab: &Tab) -> Option<TabEntry> {
        if let Some(preview) = self.preview_by_id(tab.file) {
            return Some(TabEntry {
                path: self.file_by_id(preview.source())?.path.clone(),
                preview: true,
                ..TabEntry::default()
            });
        }
        let file = self.file_by_id(tab.file)?;
        // The top line as it was last drawn: rows of the height they were
        // drawn at, the line on the top one.
        let top = tab.top.unwrap_or_else(|| {
            let Some(height) = tab.rows.drawn_height() else {
                return 0;
            };
            let scrolled = -tab.scroll.0.borrow().base_handle.offset().y;
            let row = (scrolled / px(height)).max(0.) as usize;
            tab.rows.line_at(row).0
        });
        let folded = match &tab.refold {
            Some(lines) => lines.clone(),
            None => tab.rows.folded().to_vec(),
        };
        let caret = tab.pending.map(Selection::caret);
        let selection = caret.unwrap_or(tab.selection);
        Some(TabEntry {
            path: file.path.clone(),
            preview: false,
            anchor: selection.anchor,
            head: selection.head,
            top,
            folded,
        })
    }

    /// Brings back `panes`, which were open when what is open now was
    /// last open, and makes the one at `active_pane` the active one. The
    /// tabs still open stay, in panes after them. A file already open is
    /// not opened again; one that is new is read on a background thread.
    /// The keyboard stays where it is, or if it was in the text, goes to
    /// the active pane.
    pub fn restore(
        &mut self,
        panes: Vec<PaneEntry>,
        active_pane: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if panes.is_empty() {
            return;
        }
        let had_keyboard = self
            .panes
            .iter()
            .any(|pane| pane.focus.contains_focused(window, cx));
        // Each file once, whichever panes show it.
        let mut new = Vec::new();
        for entry in panes.iter().flat_map(|pane| &pane.tabs) {
            if !entry.preview && self.file_at(&entry.path).is_none() {
                let id = FileId(self.next_id);
                self.next_id += 1;
                self.files.push(OpenFile::new(id, entry.path.clone()));
                new.push(id);
            }
        }
        // Panes with nothing in them are used again, the first first: one
        // of them may have the keyboard.
        let (kept, mut spare): (Vec<_>, Vec<_>) = std::mem::take(&mut self.panes)
            .into_iter()
            .partition(|pane| !pane.tabs.is_empty());
        spare.reverse();
        let mut built = Vec::new();
        let mut active = 0;
        for (index, entry) in panes.into_iter().enumerate() {
            let mut pane = match spare.pop() {
                Some(pane) => pane,
                None => self.new_pane(cx),
            };
            for (at, tab) in entry.tabs.into_iter().enumerate() {
                let Some(tab) = self.restored_tab(tab) else {
                    continue;
                };
                // A pane has one tab for a file.
                if pane.tab_of(tab.file).is_some() {
                    continue;
                }
                if at <= entry.active {
                    pane.active = pane.tabs.len();
                }
                pane.tabs.push(tab);
            }
            if pane.tabs.is_empty() {
                spare.push(pane);
                continue;
            }
            pane.tabs_scroll.scroll_to_item(pane.active);
            if index <= active_pane {
                active = built.len();
            }
            built.push(pane);
        }
        if built.is_empty() {
            // Not one tab could be had.
            self.panes = kept;
        } else {
            // A tab still open (of a file that could not be saved) that
            // was brought back too is not shown twice.
            let shown: Vec<FileId> = built
                .iter()
                .flat_map(|pane| pane.tabs.iter().map(|tab| tab.file))
                .collect();
            self.panes = built;
            for mut pane in kept {
                pane.tabs.retain(|tab| !shown.contains(&tab.file));
                if pane.tabs.is_empty() {
                    continue;
                }
                pane.active = pane.active.min(pane.tabs.len() - 1);
                self.panes.push(pane);
            }
        }
        if self.panes.is_empty() {
            let pane = match spare.pop() {
                Some(pane) => pane,
                None => self.new_pane(cx),
            };
            self.panes.push(pane);
        }
        self.active_pane = active.min(self.panes.len() - 1);
        self.forget_gesture();
        for id in new {
            self.load(id, cx);
        }
        if had_keyboard {
            window.focus(&self.panes[self.active_pane].focus, cx);
        }
        cx.notify();
    }

    /// The open file at `path`, if there is one.
    fn file_at(&self, path: &Path) -> Option<FileId> {
        self.files
            .iter()
            .find(|file| file.path == path)
            .map(|file| file.id)
    }

    /// A tab for `entry`, of a file opened already: as it was, or as it
    /// will be once its file has been read.
    fn restored_tab(&mut self, entry: TabEntry) -> Option<Tab> {
        let file = self.file_at(&entry.path)?;
        if entry.preview {
            let kind = Kind::of(&entry.path)?;
            return Some(Tab::new(self.preview_of(file, kind)));
        }
        let mut tab = Tab::new(file);
        // A picture has no caret, no lines and no folds.
        if image_view::is_picture(&entry.path) {
            return Some(tab);
        }
        tab.selection = Selection {
            anchor: entry.anchor,
            head: entry.head,
        };
        tab.top = Some(entry.top);
        let refold = (!entry.folded.is_empty()).then_some(entry.folded);
        let open = self.file_by_id(file).map(|file| &file.content);
        match open {
            // Open already: brought inside its text now.
            Some(Content::Text(buffer)) => {
                tab.selection = Selection {
                    anchor: buffer.clamp(tab.selection.anchor),
                    head: buffer.clamp(tab.selection.head),
                };
                if let Some(lines) = refold {
                    tab.rows.fold_only(foldable(buffer, lines));
                }
            }
            // Once it has been read.
            Some(Content::Loading) => tab.refold = refold,
            _ => {}
        }
        Some(tab)
    }
}
