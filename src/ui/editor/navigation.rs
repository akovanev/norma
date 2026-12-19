//! Going from place to place: to a line, to a place another file, and back
//! and forward along the places left behind (Go → Back, Go → Forward).
//!
//! A place may be in a file that is not open yet, which is read later:
//! the tab keeps where its caret is to go until the text is there
//! (`Tab::pending`), and brings the caret to the middle of the view when it
//! is next drawn (`Tab::center`), which is when its height is known.

use std::path::{Path, PathBuf};

use gpui::{Context, Window};

use super::{Editor, shown_in};
use crate::model::{
    buffer::{Position, Selection},
    history::Place,
    symbols::{self, Query, Request},
    syntax::Language,
};

impl Editor {
    /// Where the caret is in the file being shown, as a place to come back
    /// to. None for a comparison, which is not a file.
    pub fn place(&self) -> Option<Place> {
        let (tab, file) = self.shown()?;
        let position = tab
            .pending
            .map_or(tab.selection.head, |pending| pending.head);
        Some(Place::new(file.path.clone(), position))
    }

    /// Remembers where the caret is, before it goes elsewhere.
    pub(super) fn leave_place(&mut self) {
        if let Some(place) = self.place() {
            self.history.leave(place);
        }
    }

    /// Shows the file at `path` with the caret at `position`, and gives it
    /// the keyboard. Where the caret was can be gone back to.
    pub fn go_to(
        &mut self,
        path: PathBuf,
        position: Position,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.go_to_range(path, Selection::caret(position), window, cx);
    }

    /// Shows the file at `path` with `selection` selected, the caret at
    /// its head, and gives it the keyboard: what Find in Files found.
    /// Where the caret was can be gone back to.
    pub fn go_to_range(
        &mut self,
        path: PathBuf,
        selection: Selection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.leave_place();
        self.jump(path, selection, window, cx);
    }

    /// Goes back to where the caret was before it last went elsewhere.
    pub fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let current = self.place();
        if let Some(place) = self.history.back(current) {
            self.jump(place.path, Selection::caret(place.position), window, cx);
        }
    }

    /// Goes forward again to where the caret was before going back.
    pub fn go_forward(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let current = self.place();
        if let Some(place) = self.history.forward(current) {
            self.jump(place.path, Selection::caret(place.position), window, cx);
        }
    }

    /// Forgets every place to go back and forward to: what was open is
    /// left.
    pub fn forget_places(&mut self) {
        self.history = Default::default();
    }

    pub fn can_go_back(&self) -> bool {
        self.history.can_go_back()
    }

    pub fn can_go_forward(&self) -> bool {
        self.history.can_go_forward()
    }

    /// Puts the caret at the start of line `line` of the file being shown,
    /// counting from 1, or at character `column` of it, counting from 1.
    /// Past the end is the last line, or the end of the line.
    pub fn go_to_line(
        &mut self,
        line: usize,
        column: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((_, file)) = self.shown() else {
            return;
        };
        let Some(buffer) = file.buffer() else {
            return;
        };
        let line = line.max(1).min(buffer.line_count()) - 1;
        let text = buffer.line(line);
        let offset = match column {
            Some(column) => text
                .char_indices()
                .nth(column.saturating_sub(1))
                .map_or(text.len(), |(offset, _)| offset),
            // Where the text of the line starts, after its indent.
            None => text.len() - text.trim_start().len(),
        };
        let path = file.path.clone();
        self.go_to(path, Position::new(line, offset), window, cx);
    }

    /// How many lines the file being shown has, if it is text.
    pub fn line_count(&self) -> Option<usize> {
        Some(self.file()?.buffer()?.line_count())
    }

    /// Shows the file `path` in the active pane, without remembering where
    /// the caret was, and selects `selection` in it, or will once the file
    /// has been read.
    fn jump(
        &mut self,
        path: PathBuf,
        selection: Selection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_here(path, cx);
        let pane = self.active_pane;
        let Some((tab, file)) = shown_in(&mut self.panes, pane, &mut self.files) else {
            return;
        };
        match file.buffer_mut() {
            Some(buffer) => {
                // What is typed next is an undo step of its own.
                buffer.close_undo_group();
                tab.selection = Selection {
                    anchor: buffer.clamp(selection.anchor),
                    head: buffer.clamp(selection.head),
                };
                tab.pending = None;
                // The caret is never left in a line that is folded away.
                tab.rows.reveal(buffer, tab.selection.head.line, cx);
            }
            None => tab.pending = Some(selection),
        }
        tab.center = true;
        self.forget_gesture();
        window.focus(&self.panes[pane].focus, cx);
        cx.notify();
    }

    /// What to ask about the name at the caret, if the caret is at a name
    /// in a file of code.
    pub fn symbol_request(&self, query: Query) -> Option<Request> {
        let (tab, file) = self.shown()?;
        let language = Language::of(&file.path).filter(|language| symbols::has_names(*language))?;
        let buffer = file.buffer()?;
        let head = buffer.clamp(tab.selection.head);
        let line = buffer.line(head.line);
        let range = symbols::word_at(line, head.offset)?;
        Some(Request {
            path: file.path.clone(),
            language,
            name: line[range].to_string(),
            position: head,
            query,
        })
    }

    /// How many changes the text of the open file at `path` has had, if
    /// it is open and read: what tells whether it was typed in since.
    pub fn revision_of(&self, path: &Path) -> Option<u64> {
        let file = self.files.iter().find(|file| file.path == path)?;
        Some(file.buffer()?.revision())
    }

    /// The text of every open file with changes that are not saved yet, to
    /// look through in place of what is on disk.
    pub fn unsaved_texts(&self) -> Vec<(PathBuf, String)> {
        self.files
            .iter()
            .filter(|file| file.is_dirty())
            .filter_map(|file| Some((file.path.clone(), file.buffer()?.to_file_contents())))
            .collect()
    }

    /// The open files, the one being shown first, then the others of its
    /// pane in the order of their tabs, then the rest.
    pub fn open_paths(&self) -> Vec<PathBuf> {
        let mut paths: Vec<PathBuf> = self
            .file()
            .map(|file| file.path.clone())
            .into_iter()
            .collect();
        let mut add = |path: &PathBuf| {
            if !paths.contains(path) {
                paths.push(path.clone());
            }
        };
        for file in self.files() {
            add(&file.path);
        }
        for file in &self.files {
            add(&file.path);
        }
        paths
    }
}
