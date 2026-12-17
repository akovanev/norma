//! The right side of the window: the files that are open, as a row of tabs
//! above the text, and the one being shown, for reading and editing, or a note saying
//! why it can't be shown.
//!
//! - `tabs` draws the row of tabs.
//! - `display` is how a line is drawn and measured.
//! - `commands` is what the keyboard, mouse and menus do to the text.
//! - `find` is the bar for finding text in the file.
//! - `input` receives typed text from the system, including text composed
//!   with dead keys or an input method.
//! - `saving` writes changes to disk, by itself a moment after each one,
//!   and closes files without losing any.

mod commands;
mod display;
mod find;
mod input;
mod saving;
mod tabs;

use std::{
    ops::Range,
    path::{Path, PathBuf},
};

use gpui::{
    Context, Div, ElementInputHandler, FocusHandle, ListHorizontalSizingBehavior, ScrollHandle,
    StyledText, Task, UniformListScrollHandle, Window, canvas, div, prelude::*, px, uniform_list,
};

pub use self::saving::{AUTO_SAVE_DELAY, SaveProblem};
use self::{
    display::{
        CHAR_WIDTH, CODE_FONT, FONT_SIZE, Gutter, LINE_HEIGHT, NOTES_HEIGHT, display_colors,
        display_offset, display_text, gutter_width, shape,
    },
    find::Find,
    saving::Write,
};
use super::theme::theme;
use crate::model::{
    buffer::{self, Buffer, Loaded, MAX_FILE_SIZE, ReadOnly, Selection},
    file_ops::{self, Stamp},
    find as find_model,
    syntax::{Highlighter, Language, TokenKind},
};

/// Names an open file for as long as it is open. Its place among the tabs
/// shifts when another is closed and its path changes when it is renamed,
/// so work that finishes later (reading, saving) finds it by this.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileId(u64);

/// A file that is open in the editor: one tab.
pub struct OpenFile {
    id: FileId,
    pub path: PathBuf,
    pub content: Content,
    /// The selected text; just the caret when nothing is selected.
    pub selection: Selection,
    /// Where the text is scrolled to. New for every file, so each one starts
    /// at the top left.
    scroll: UniformListScrollHandle,
    /// What is known of the text for colouring it.
    highlighter: Highlighter,
    /// What the file looked like on disk when it was read or last saved.
    stamp: Option<Stamp>,
    /// Why the changes are not being saved by themselves, if they are not.
    pub problem: Option<SaveProblem>,
    /// The file is being written to disk right now.
    writing: bool,
    /// A write that was asked for while another was going on, to start when
    /// that one is done.
    next_write: Option<Write>,
    /// Waits a moment after the last change, then saves.
    auto_save: Option<Task<()>>,
}

pub enum Content {
    /// Still being read from disk.
    Loading,
    Text(Buffer),
    /// Not text, so there is nothing to show.
    Binary,
    /// Too large to load; holds the size in bytes.
    TooLarge(u64),
    /// Could not be read; holds the reason.
    Failed(String),
}

impl OpenFile {
    fn new(id: FileId, path: PathBuf) -> Self {
        Self {
            id,
            path,
            content: Content::Loading,
            selection: Selection::default(),
            scroll: UniformListScrollHandle::new(),
            highlighter: Highlighter::default(),
            stamp: None,
            problem: None,
            writing: false,
            next_write: None,
            auto_save: None,
        }
    }

    pub fn id(&self) -> FileId {
        self.id
    }

    pub fn buffer(&self) -> Option<&Buffer> {
        match &self.content {
            Content::Text(buffer) => Some(buffer),
            _ => None,
        }
    }

    fn buffer_mut(&mut self) -> Option<&mut Buffer> {
        match &mut self.content {
            Content::Text(buffer) => Some(buffer),
            _ => None,
        }
    }

    /// Whether the file has changes that are not saved.
    pub fn is_dirty(&self) -> bool {
        self.buffer().is_some_and(Buffer::is_dirty)
    }

    /// The selected text exactly as it is in the file, if any is selected.
    pub fn selected_text(&self) -> Option<String> {
        if self.selection.is_empty() {
            return None;
        }
        Some(
            self.buffer()?
                .text_between(self.selection.start(), self.selection.end()),
        )
    }
}

pub struct Editor {
    /// The open files, in the order of their tabs.
    files: Vec<OpenFile>,
    /// Index in `files` of the one being shown. Means nothing while no file
    /// is open.
    active: usize,
    next_id: u64,
    /// Where the row of tabs is scrolled to.
    tabs_scroll: ScrollHandle,
    /// A selection is being dragged out with the mouse.
    selecting: bool,
    focus: FocusHandle,
    /// The find bar, and what was found.
    find: Find,
    /// Text being composed with a dead key or an input method: a byte range
    /// of the line the caret is on.
    composing: Option<Range<usize>>,
    /// The column that moving up and down keeps to, across shorter lines.
    goal_column: Option<usize>,
    /// The user chose to quit without saving what could not be saved.
    quitting_unsaved: bool,
}

impl Editor {
    pub fn new(cx: &mut Context<Self>) -> Self {
        // However the app is quit (the Dock, logging out), what was typed
        // in the last moment is still written.
        cx.on_app_quit(|this, cx| {
            if !this.quitting_unsaved {
                this.save_before_quit(cx);
            }
            async {}
        })
        .detach();
        Self {
            files: Vec::new(),
            active: 0,
            next_id: 0,
            tabs_scroll: ScrollHandle::new(),
            selecting: false,
            focus: cx.focus_handle(),
            find: Find::new(cx.focus_handle()),
            composing: None,
            goal_column: None,
            quitting_unsaved: false,
        }
    }

    /// The file being shown, if any.
    pub fn file(&self) -> Option<&OpenFile> {
        self.files.get(self.active)
    }

    /// The open files, in the order of their tabs.
    pub fn files(&self) -> &[OpenFile] {
        &self.files
    }

    fn index_of(&self, id: FileId) -> Option<usize> {
        self.files.iter().position(|file| file.id == id)
    }

    fn file_by_id(&self, id: FileId) -> Option<&OpenFile> {
        self.files.iter().find(|file| file.id == id)
    }

    fn file_by_id_mut(&mut self, id: FileId) -> Option<&mut OpenFile> {
        self.files.iter_mut().find(|file| file.id == id)
    }

    /// Whether the file at `path` has changes that are not saved.
    pub fn is_dirty(&self, path: &Path) -> bool {
        self.files
            .iter()
            .any(|file| file.path == path && file.is_dirty())
    }

    /// Every file with changes that are not saved, in alphabetical order.
    pub fn unsaved_paths(&self) -> Vec<PathBuf> {
        let mut paths: Vec<PathBuf> = self
            .files
            .iter()
            .filter(|file| file.is_dirty())
            .map(|file| file.path.clone())
            .collect();
        paths.sort();
        paths
    }

    /// Shows the file at `path`: in the tab it already has, or else in a new
    /// one, reading it on a background thread.
    pub fn open(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if let Some(index) = self.files.iter().position(|file| file.path == path) {
            let id = self.files[index].id;
            self.show(index, cx);
            // It may have been changed by something else since it was read.
            self.reload_if_changed(id, cx);
            return;
        }
        let id = FileId(self.next_id);
        self.next_id += 1;
        // The new tab goes next to the one being shown.
        let index = (self.active + 1).min(self.files.len());
        self.files.insert(index, OpenFile::new(id, path));
        self.show(index, cx);
        self.load(id, cx);
    }

    /// Shows the open file `id` and gives its text the keyboard.
    pub fn activate(&mut self, id: FileId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.index_of(id) else {
            return;
        };
        self.show(index, cx);
        self.reload_if_changed(id, cx);
        window.focus(&self.focus, cx);
    }

    /// Shows the file whose tab is at `index`.
    fn show(&mut self, index: usize, cx: &mut Context<Self>) {
        if index != self.active {
            self.active = index;
            self.selecting = false;
            self.composing = None;
            self.goal_column = None;
        }
        self.tabs_scroll.scroll_to_item(index);
        cx.notify();
    }

    /// Reads the file `id` from disk on a background thread and shows what
    /// was read. Never replaces changes that are not saved.
    fn load(&mut self, id: FileId, cx: &mut Context<Self>) {
        let Some(path) = self.file_by_id(id).map(|file| file.path.clone()) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_spawn({
                    let path = path.clone();
                    async move { (buffer::load(&path), file_ops::stamp(&path).ok()) }
                })
                .await;
            this.update(cx, |this, cx| {
                let Some(file) = this.file_by_id_mut(id) else {
                    // Closed meanwhile.
                    return;
                };
                if file.path != path {
                    // Renamed meanwhile.
                    return this.load(id, cx);
                }
                if file.is_dirty() || file.writing {
                    return;
                }
                let (loaded, stamp) = read;
                file.stamp = stamp;
                file.problem = None;
                file.content = match loaded {
                    Ok(Loaded::Text(buffer)) => Content::Text(buffer),
                    Ok(Loaded::Binary) => Content::Binary,
                    Ok(Loaded::TooLarge(size)) => Content::TooLarge(size),
                    Err(error) => Content::Failed(error.to_string()),
                };
                file.highlighter = Highlighter::default();
                // The text may be shorter than what was shown before.
                if let Content::Text(buffer) = &file.content {
                    file.selection = Selection {
                        anchor: buffer.clamp(file.selection.anchor),
                        head: buffer.clamp(file.selection.head),
                    };
                }
                // What was found in the old text is not where it was.
                this.forget_matches();
                if this.file().is_some_and(|shown| shown.id == id) {
                    this.composing = None;
                    this.goal_column = None;
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Reads the file `id` again if it is not as it was when it was read or
    /// last saved, so that a tab left open does not go on showing old text.
    fn reload_if_changed(&mut self, id: FileId, cx: &mut Context<Self>) {
        let Some(file) = self.file_by_id(id) else {
            return;
        };
        if file.is_dirty() || file.writing || matches!(file.content, Content::Loading) {
            return;
        }
        let path = file.path.clone();
        cx.spawn(async move |this, cx| {
            let now = cx
                .background_spawn(async move { file_ops::stamp(&path).ok() })
                .await;
            this.update(cx, |this, cx| {
                // A file that is gone keeps showing what it held: that may
                // be the last copy of it.
                let changed = now.is_some()
                    && this
                        .file_by_id(id)
                        .is_some_and(|file| file.stamp != now && !file.writing);
                if changed {
                    this.load(id, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Reads again every open file that something else has changed on disk
    /// and that has no changes of its own. Called when the window comes
    /// back to the front, which is when another program may have been at
    /// them.
    pub fn reload_changed(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<FileId> = self.files.iter().map(|file| file.id).collect();
        for id in ids {
            self.reload_if_changed(id, cx);
        }
    }

    /// Takes away the tab of the file `id`, along with any changes in it
    /// that are not saved: see `close` for the careful way.
    fn remove(&mut self, id: FileId, cx: &mut Context<Self>) {
        let Some(index) = self.index_of(id) else {
            return;
        };
        self.files.remove(index);
        if index < self.active {
            self.active -= 1;
        } else if index == self.active {
            // The tab after it, or else the last one, is shown instead.
            self.active = index.min(self.files.len().saturating_sub(1));
            self.selecting = false;
            self.composing = None;
            self.goal_column = None;
        }
        cx.notify();
    }

    /// Follows a file or folder that was renamed from `old` to `new`.
    pub fn renamed(&mut self, old: &Path, new: &Path, cx: &mut Context<Self>) {
        for file in &mut self.files {
            if let Ok(rest) = file.path.strip_prefix(old) {
                file.path = if rest.as_os_str().is_empty() {
                    new.to_path_buf()
                } else {
                    new.join(rest)
                };
            }
        }
        cx.notify();
    }

    /// Closes a file that was deleted, or every file in a folder that was,
    /// with whatever unsaved changes there were in them.
    pub fn deleted(&mut self, path: &Path, cx: &mut Context<Self>) {
        let gone: Vec<FileId> = self
            .files
            .iter()
            .filter(|file| file.path.starts_with(path))
            .map(|file| file.id)
            .collect();
        for id in gone {
            self.remove(id, cx);
        }
    }

    // ---- Drawing ----

    fn render_text(&self, file: &OpenFile, buffer: &Buffer, cx: &mut Context<Self>) -> Div {
        let line_count = buffer.line_count();
        let gutter_width = gutter_width(line_count);
        let editor = cx.entity();

        // The font is set here, not on the list: the list measures its widest
        // row before applying its own text style, and would get the width wrong.
        let area = div()
            .relative()
            .flex_1()
            .min_h_0()
            .font_family(CODE_FONT)
            .text_size(px(FONT_SIZE))
            .cursor_text()
            .track_focus(&self.focus)
            .key_context("Editor");
        self.handle_commands(area, cx)
            .child(
                // Only the lines that are scrolled into view are built.
                uniform_list(
                    "file-lines",
                    line_count,
                    cx.processor(|this, range: Range<usize>, window, _| {
                        this.render_lines(range, window)
                    }),
                )
                .track_scroll(&file.scroll)
                // Make every row as wide as the widest line, and scroll sideways.
                .with_width_from_item(Some(buffer.widest_line()))
                .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
                .with_decoration(Gutter {
                    width: gutter_width,
                })
                .size_full(),
            )
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, cx| {
                        // Typed text comes from the system through this.
                        let focus = editor.read(cx).focus.clone();
                        window.handle_input(
                            &focus,
                            ElementInputHandler::new(bounds, editor.clone()),
                            cx,
                        );
                        // Follows the mouse anywhere in the window while a
                        // selection is being dragged: the pointer may well
                        // leave the text.
                        commands::follow_mouse(editor, window);
                    },
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
    }

    /// The coloured pieces of line `line` of the file being shown, as their
    /// text and kind. For tests.
    pub fn line_tokens(&mut self, line: usize) -> Vec<(String, TokenKind)> {
        let Some(file) = self.files.get_mut(self.active) else {
            return Vec::new();
        };
        let Content::Text(buffer) = &mut file.content else {
            return Vec::new();
        };
        file.highlighter.set_language(Language::of(&file.path));
        if let Some(changed) = buffer.take_changed_from() {
            file.highlighter.invalidate_from(changed);
        }
        let mut tokens = Vec::new();
        file.highlighter.tokens(buffer, line, &mut tokens);
        let text = buffer.line(line);
        tokens
            .into_iter()
            .map(|token| (text[token.range].to_string(), token.kind))
            .collect()
    }

    fn render_lines(&mut self, range: Range<usize>, window: &mut Window) -> Vec<Div> {
        let theme = theme();
        let focused = self.focus.is_focused(window);
        let Some(file) = self.files.get_mut(self.active) else {
            return Vec::new();
        };
        let Content::Text(buffer) = &mut file.content else {
            return Vec::new();
        };
        // The colours go by the name the file has now, and are worked out
        // again from the first line changed since they were last drawn.
        let highlighter = &mut file.highlighter;
        highlighter.set_language(Language::of(&file.path));
        if let Some(line) = buffer.take_changed_from() {
            highlighter.invalidate_from(line);
        }
        let buffer = &*buffer;
        let mut tokens = Vec::new();
        let matches = self.find.matches.as_slice();
        let gutter_width = gutter_width(buffer.line_count());
        let selection = file.selection;
        let range = range.start.min(buffer.line_count())..range.end.min(buffer.line_count());
        let measuring = range.len() == 1;

        range
            .map(|index| {
                let line = buffer.line(index);
                let text = display_text(line);
                // The list asks for the widest line by itself, to measure
                // it, wherever it is in the file. Colours don't change its
                // width, so it is not worth reading all the lines above it
                // for, each time the text changes.
                if measuring && !highlighter.has_reached(index) {
                    tokens.clear();
                } else {
                    highlighter.tokens(buffer, index, &mut tokens);
                }
                let colors = display_colors(line, &tokens);
                let line_matches = find_model::on_line(matches, index);
                let needs_layout = selection.in_line(index, line.len()).is_some()
                    || (focused && selection.head.line == index)
                    || !line_matches.is_empty();
                let shaped = needs_layout.then(|| shape(text.clone(), window));

                // Every place the words being searched for are; the selected
                // one is drawn as the selection, over this.
                let found: Vec<Div> = line_matches
                    .iter()
                    .zip(std::iter::repeat(shaped.as_ref()))
                    .filter_map(|(found, shaped)| {
                        let shaped = shaped?;
                        let start = shaped.x_for_index(display_offset(line, found.range.start));
                        let end = shaped.x_for_index(display_offset(line, found.range.end));
                        Some(
                            div()
                                .absolute()
                                .top_0()
                                .left(gutter_width + start)
                                .w(end - start)
                                .h_full()
                                .bg(theme.found),
                        )
                    })
                    .collect();
                let highlight = selection
                    .in_line(index, line.len())
                    .zip(shaped.as_ref())
                    .map(|((range, continues), shaped)| {
                        let start = shaped.x_for_index(display_offset(line, range.start));
                        let mut end = shaped.x_for_index(display_offset(line, range.end));
                        if continues {
                            // Shows that the line break is selected too.
                            end += px(CHAR_WIDTH);
                        }
                        div()
                            .absolute()
                            .top_0()
                            .left(gutter_width + start)
                            .w(end - start)
                            .h_full()
                            .bg(theme.selection)
                    });
                let caret = shaped
                    .as_ref()
                    .filter(|_| focused && selection.head.line == index)
                    .map(|shaped| {
                        let x = shaped.x_for_index(display_offset(line, selection.head.offset));
                        div()
                            .absolute()
                            .top_0()
                            .left(gutter_width + x)
                            .w(px(2.))
                            .h_full()
                            .bg(theme.text)
                    });
                div()
                    .relative()
                    .h(px(LINE_HEIGHT))
                    // Room for the line number, which the gutter draws.
                    .pl(gutter_width)
                    .pr_4()
                    .flex()
                    .items_center()
                    .children(found)
                    .children(highlight)
                    .child(
                        div()
                            .flex_none()
                            .whitespace_nowrap()
                            .child(StyledText::new(text).with_highlights(colors)),
                    )
                    .children(caret)
            })
            .collect()
    }
}

impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme();
        let area = div().flex_1().min_w_0().h_full().flex().flex_col();
        // The bar is drawn beside the text, not inside it, so that keys
        // typed in the bar are not also keys for the text.
        let find_bar = if self.find.open && self.file().is_some_and(|file| file.buffer().is_some())
        {
            self.refresh_matches();
            Some(self.render_find(window, cx))
        } else {
            // Nothing is marked in the text while the bar is hidden.
            self.forget_matches();
            None
        };
        let Some(file) = self.file() else { return area };

        let body = match &file.content {
            Content::Loading => div().flex_1(),
            Content::Text(buffer) => self.render_text(file, buffer, cx),
            Content::Binary => render_note("This file is binary, so it can't be shown.".into()),
            Content::TooLarge(size) => render_note(format!(
                "This file is too large to show ({}; the limit is {}).",
                megabytes(*size),
                megabytes(MAX_FILE_SIZE),
            )),
            Content::Failed(reason) => render_note(format!("Couldn't open this file: {reason}")),
        };

        // Anything to say about the file goes in a strip under the text,
        // which is there only when there is something to say.
        let read_only = file.buffer().and_then(|buffer| match buffer.read_only()? {
            ReadOnly::NotUtf8 => Some("Read-only: this file is not UTF-8 text"),
            ReadOnly::LongLine => Some("Read-only: a line is too long to show in full"),
        });
        let not_saved = file.problem.as_ref().map(|problem| match problem {
            SaveProblem::ChangedOnDisk => {
                "Not saved: the file was changed on disk. Save to replace it.".to_string()
            }
            SaveProblem::Failed(reason) => format!("Not saved: {reason}"),
        });
        let notes = (read_only.is_some() || not_saved.is_some()).then(|| {
            div()
                .h(px(NOTES_HEIGHT))
                .flex_none()
                .px_3()
                .flex()
                .items_center()
                .gap_3()
                .border_t_1()
                .border_color(theme.border)
                .text_size(px(11.))
                .children(
                    read_only
                        .map(|note| div().flex_none().text_color(theme.text_muted).child(note)),
                )
                .children(
                    not_saved.map(|note| div().truncate().text_color(theme.warning).child(note)),
                )
        });
        area.child(self.render_tabs(cx))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(body)
                    .children(find_bar),
            )
            .children(notes)
    }
}

fn render_note(text: String) -> Div {
    div()
        .flex_1()
        .p_4()
        .flex()
        .justify_center()
        .text_color(theme().text_muted)
        .child(text)
}

fn megabytes(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / (1024. * 1024.))
}
