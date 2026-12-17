//! Folding parts of the text away under their first line. Which lines are
//! folded is kept by each tab, with its rows: two panes showing one file
//! fold it each in their own way.

use gpui::{App, Context, Pixels, Point, Window, px};

use super::{
    Content, Editor, Tab,
    display::{FOLD_MARK_WIDTH, gutter_width, line_height},
    shown_in,
};
use crate::model::{
    buffer::{Buffer, Position, Selection},
    fold,
};

impl Editor {
    /// The lines of the file being shown that have what follows them
    /// folded away, in order.
    pub fn folded_lines(&self) -> Vec<usize> {
        self.shown()
            .map(|(tab, _)| tab.rows.folded().to_vec())
            .unwrap_or_default()
    }

    /// Folds what follows line `line` of the file being shown away under
    /// it, or shows it again if it is folded.
    pub fn toggle_fold(&mut self, line: usize, cx: &mut Context<Self>) {
        self.change_folds(cx, |tab, buffer| {
            let fold = !tab.rows.is_folded(line);
            if !fold || fold::can_fold(buffer, line) {
                tab.rows.set_folded(line, fold);
            }
        });
    }

    /// Folds away the part of the text the caret is in: what follows its
    /// line, or else the nearest part around it that is not folded yet.
    pub fn fold(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.change_folds(cx, |tab, buffer| {
            let mut line = buffer.clamp(tab.selection.head).line;
            if !fold::can_fold(buffer, line) || tab.rows.is_folded(line) {
                loop {
                    match fold::enclosing(buffer, line) {
                        Some(around) if tab.rows.is_folded(around) => line = around,
                        Some(around) => break line = around,
                        None => return,
                    }
                }
            }
            tab.rows.set_folded(line, true);
        });
        self.reveal_caret(window, cx);
    }

    /// Shows again what is folded away under the line the caret is on.
    pub fn unfold(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.change_folds(cx, |tab, buffer| {
            let line = buffer.clamp(tab.selection.head).line;
            tab.rows.set_folded(line, false);
        });
        self.reveal_caret(window, cx);
    }

    /// Folds away everything that can be.
    pub fn fold_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.change_folds(cx, |tab, buffer| tab.rows.fold_only(fold::all(buffer)));
        self.reveal_caret(window, cx);
    }

    /// Shows everything again.
    pub fn unfold_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.change_folds(cx, |tab, _| tab.rows.fold_only(Vec::new()));
        self.reveal_caret(window, cx);
    }

    /// Changes which lines of the file being shown are folded with
    /// `change`. A caret left in a line that is folded away goes to the end
    /// of the line it is under.
    fn change_folds(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Tab, &Buffer)) {
        let Some((tab, file)) = shown_in(&mut self.panes, self.active_pane, &mut self.files) else {
            return;
        };
        let Content::Text(buffer) = &file.content else {
            return;
        };
        // The folds as they are go by the text as it is now.
        tab.rows.refresh(buffer, cx);
        change(tab, buffer);
        tab.rows.refresh(buffer, cx);
        let selection = tab.selection;
        let in_view = |position: Position| {
            let position = buffer.clamp(position);
            match tab.rows.in_view_near(position.line, false) {
                Some(line) if line != position.line => buffer.line_end(line),
                _ => position,
            }
        };
        let head = in_view(selection.head);
        if head != selection.head {
            tab.selection = Selection::caret(head);
        } else {
            tab.selection.anchor = in_view(selection.anchor);
        }
        self.goal = None;
        self.composing = None;
        cx.notify();
    }
}

/// The line whose mark in the gutter, the one that folds it, is under
/// `point` in the window, if `point` is on one. The text of `tab` is
/// `buffer`.
pub(super) fn fold_mark_at(
    tab: &mut Tab,
    buffer: &Buffer,
    point: Point<Pixels>,
    cx: &App,
) -> Option<usize> {
    tab.rows.refresh(buffer, cx);
    let (bounds, scrolled) = {
        let scroll = tab.scroll.0.borrow();
        (scroll.base_handle.bounds(), scroll.base_handle.offset())
    };
    // The gutter stays where it is when the text is scrolled sideways.
    let gutter = gutter_width(buffer.line_count());
    let x = point.x - bounds.left();
    let y = point.y - bounds.top() - scrolled.y;
    if x < gutter - px(FOLD_MARK_WIDTH) || x >= gutter || y < px(0.) {
        return None;
    }
    let row = (y / px(line_height())) as usize;
    if row >= tab.rows.count(buffer) {
        return None;
    }
    let (line, row_in_line) = tab.rows.line_at(row);
    let marked = row_in_line == 0 && (tab.rows.is_folded(line) || fold::can_fold(buffer, line));
    marked.then_some(line)
}
