//! The right side of the window: the file that was clicked, for reading and
//! editing, or a note saying why it can't be shown.
//!
//! - `display` is how a line is drawn and measured.
//! - `commands` is what the keyboard, mouse and menus do to the text.
//! - `input` receives typed text from the system, including text composed
//!   with dead keys or an input method.

mod commands;
mod display;
mod input;

use std::{
    collections::HashMap,
    io,
    ops::Range,
    path::{Path, PathBuf},
};

use gpui::{
    Context, Div, ElementInputHandler, FocusHandle, ListHorizontalSizingBehavior, PromptLevel,
    UniformListScrollHandle, Window, canvas, div, prelude::*, px, uniform_list,
};

use self::display::{
    CHAR_WIDTH, CODE_FONT, FONT_SIZE, Gutter, HEADER_HEIGHT, LINE_HEIGHT, display_offset,
    display_text, gutter_width, shape,
};
use super::{alert, theme::theme};
use crate::model::{
    buffer::{self, Buffer, Loaded, MAX_FILE_SIZE, ReadOnly, Selection},
    file_ops::{self, Stamp},
    paths::display_name,
};

/// A file that is open in the editor.
pub struct OpenFile {
    pub path: PathBuf,
    pub content: Content,
    /// The selected text; just the caret when nothing is selected.
    pub selection: Selection,
    /// Where the text is scrolled to. New for every file, so each one starts
    /// at the top left.
    scroll: UniformListScrollHandle,
    /// What the file looked like on disk when it was read or last saved.
    stamp: Option<Stamp>,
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
    fn new(path: PathBuf) -> Self {
        Self {
            path,
            content: Content::Loading,
            selection: Selection::default(),
            scroll: UniformListScrollHandle::new(),
            stamp: None,
        }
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
    /// The file being shown.
    file: Option<OpenFile>,
    /// Files with unsaved changes other than the one shown. They are kept
    /// here until they are saved, so that looking at another file never
    /// loses work.
    unsaved: HashMap<PathBuf, OpenFile>,
    /// Bumped every time a file is opened, so that when files are clicked
    /// faster than they load, only the last one clicked is shown.
    request: usize,
    /// A selection is being dragged out with the mouse.
    selecting: bool,
    focus: FocusHandle,
    /// Text being composed with a dead key or an input method: a byte range
    /// of the line the caret is on.
    composing: Option<Range<usize>>,
    /// The column that moving up and down keeps to, across shorter lines.
    goal_column: Option<usize>,
}

impl Editor {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            file: None,
            unsaved: HashMap::new(),
            request: 0,
            selecting: false,
            focus: cx.focus_handle(),
            composing: None,
            goal_column: None,
        }
    }

    /// The file being shown, if any.
    pub fn file(&self) -> Option<&OpenFile> {
        self.file.as_ref()
    }

    /// Whether the file at `path` has changes that are not saved.
    pub fn is_dirty(&self, path: &Path) -> bool {
        self.unsaved.contains_key(path)
            || self
                .file
                .as_ref()
                .is_some_and(|file| file.path == path && file.is_dirty())
    }

    /// Every file with changes that are not saved, in alphabetical order.
    pub fn unsaved_paths(&self) -> Vec<PathBuf> {
        let mut paths: Vec<PathBuf> = self.unsaved.keys().cloned().collect();
        if let Some(file) = self.file.as_ref().filter(|file| file.is_dirty()) {
            paths.push(file.path.clone());
        }
        paths.sort();
        paths
    }

    /// Shows the file at `path`, reading it on a background thread unless it
    /// is being kept with unsaved changes.
    pub fn open(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        // Already showing it: reading it again would lose the caret, the
        // undo history and any edits.
        if self
            .file
            .as_ref()
            .is_some_and(|file| file.path == path && file.buffer().is_some())
        {
            return;
        }
        self.close(cx);
        if let Some(file) = self.unsaved.remove(&path) {
            self.file = Some(file);
            return;
        }

        self.request += 1;
        let request = self.request;
        self.file = Some(OpenFile::new(path.clone()));
        cx.spawn(async move |this, cx| {
            let (loaded, stamp) = cx
                .background_spawn(async move { (buffer::load(&path), file_ops::stamp(&path).ok()) })
                .await;
            this.update(cx, |this, cx| {
                if this.request != request {
                    return;
                }
                let Some(file) = &mut this.file else { return };
                file.stamp = stamp;
                file.content = match loaded {
                    Ok(Loaded::Text(buffer)) => Content::Text(buffer),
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

    /// Stops showing the file. If it has unsaved changes it is kept, and
    /// comes back as it was when it is opened again.
    pub fn close(&mut self, cx: &mut Context<Self>) {
        // Drops the file if it is still being read.
        self.request += 1;
        self.selecting = false;
        self.composing = None;
        self.goal_column = None;
        if let Some(file) = self.file.take()
            && file.is_dirty()
        {
            self.unsaved.insert(file.path.clone(), file);
        }
        cx.notify();
    }

    /// Follows a file or folder that was renamed from `old` to `new`.
    pub fn renamed(&mut self, old: &Path, new: &Path, cx: &mut Context<Self>) {
        let moved = |path: &Path| {
            let rest = path.strip_prefix(old).ok()?;
            Some(if rest.as_os_str().is_empty() {
                new.to_path_buf()
            } else {
                new.join(rest)
            })
        };
        if let Some(file) = &mut self.file
            && let Some(path) = moved(&file.path)
        {
            file.path = path;
        }
        self.unsaved = std::mem::take(&mut self.unsaved)
            .into_iter()
            .map(|(path, mut file)| {
                if let Some(path) = moved(&path) {
                    file.path = path;
                }
                (file.path.clone(), file)
            })
            .collect();
        cx.notify();
    }

    /// Forgets a file or folder that was deleted, with whatever unsaved
    /// changes there were in it.
    pub fn deleted(&mut self, path: &Path, cx: &mut Context<Self>) {
        if self
            .file
            .as_ref()
            .is_some_and(|file| file.path.starts_with(path))
        {
            self.file = None;
            self.request += 1;
        }
        self.unsaved.retain(|unsaved, _| !unsaved.starts_with(path));
        cx.notify();
    }

    // ---- Saving ----

    /// Saves the file being shown. Asks first if the file has been changed
    /// on disk by something else since it was read.
    pub fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(file) = &self.file else { return };
        if file
            .buffer()
            .is_none_or(|buffer| buffer.read_only().is_some())
        {
            return;
        }
        let changed_on_disk = match (file.stamp, file_ops::stamp(&file.path)) {
            (Some(known), Ok(now)) => known != now,
            // It was there and has gone, or the other way about.
            (Some(_), Err(_)) => false,
            (None, on_disk) => on_disk.is_ok(),
        };
        if !changed_on_disk {
            return self.write(window, cx);
        }
        let answer = window.prompt(
            PromptLevel::Warning,
            &format!(
                "“{}” has been changed on disk since you opened it.",
                display_name(&file.path)
            ),
            Some("Saving will replace those changes with yours."),
            &["Overwrite", "Cancel"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if answer.await == Ok(0) {
                this.update_in(cx, |this, window, cx| this.write(window, cx))
                    .ok();
            }
        })
        .detach();
    }

    /// Writes the file being shown to disk on a background thread, whatever
    /// is there now.
    pub fn write(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(file) = &mut self.file else { return };
        let path = file.path.clone();
        let Some(buffer) = file.buffer_mut() else {
            return;
        };
        let contents = buffer.to_file_contents();
        let point = buffer.save_point();

        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_spawn({
                    let path = path.clone();
                    async move { file_ops::write_file(&path, contents.as_bytes()) }
                })
                .await;
            this.update_in(cx, |this, window, cx| {
                match result {
                    Ok(stamp) => {
                        // The file may have been put aside meanwhile.
                        let file = match &mut this.file {
                            Some(file) if file.path == path => Some(file),
                            _ => this.unsaved.get_mut(&path),
                        };
                        if let Some(file) = file {
                            file.stamp = Some(stamp);
                            if let Some(buffer) = file.buffer_mut() {
                                buffer.mark_saved(point);
                            }
                        }
                        // Saved files need not be kept any longer.
                        this.unsaved.retain(|_, file| file.is_dirty());
                    }
                    Err(error) => alert(
                        &format!("“{}” could not be saved.", display_name(&path)),
                        &error.to_string(),
                        window,
                        cx,
                    ),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Saves every file with unsaved changes, waiting for each. For when
    /// the app is about to quit. Stops at the first file that fails, and
    /// says which.
    pub fn save_all(&mut self, cx: &mut Context<Self>) -> Result<(), (PathBuf, io::Error)> {
        let shown = self.file.iter_mut().filter(|file| file.is_dirty());
        for file in shown.chain(self.unsaved.values_mut()) {
            let path = file.path.clone();
            let Some(buffer) = file.buffer_mut() else {
                continue;
            };
            let point = buffer.save_point();
            match file_ops::write_file(&path, buffer.to_file_contents().as_bytes()) {
                Ok(stamp) => {
                    buffer.mark_saved(point);
                    file.stamp = Some(stamp);
                }
                Err(error) => return Err((path, error)),
            }
        }
        self.unsaved.clear();
        cx.notify();
        Ok(())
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

    fn render_lines(&self, range: Range<usize>, window: &mut Window) -> Vec<Div> {
        let theme = theme();
        let Some(file) = &self.file else {
            return Vec::new();
        };
        let Some(buffer) = file.buffer() else {
            return Vec::new();
        };
        let gutter_width = gutter_width(buffer.line_count());
        let selection = file.selection;
        let focused = self.focus.is_focused(window);
        let range = range.start.min(buffer.line_count())..range.end.min(buffer.line_count());

        range
            .map(|index| {
                let line = buffer.line(index);
                let text = display_text(line);
                let needs_layout = selection.in_line(index, line.len()).is_some()
                    || (focused && selection.head.line == index);
                let shaped = needs_layout.then(|| shape(text.clone(), window));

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
                    .children(highlight)
                    .child(div().flex_none().whitespace_nowrap().child(text))
                    .children(caret)
            })
            .collect()
    }
}

impl Render for Editor {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme();
        let area = div().flex_1().min_w_0().h_full().flex().flex_col();
        let Some(file) = &self.file else { return area };

        let note = file.buffer().and_then(|buffer| match buffer.read_only()? {
            ReadOnly::NotUtf8 => Some("Read-only: this file is not UTF-8 text"),
            ReadOnly::LongLine => Some("Read-only: a line is too long to show in full"),
        });
        let header = div()
            .h(px(HEADER_HEIGHT))
            .flex_none()
            .px_3()
            .flex()
            .items_center()
            .gap_2()
            .border_b_1()
            .border_color(theme.border)
            // A dot marks unsaved changes.
            .children(file.is_dirty().then(|| div().flex_none().child("●")))
            .child(div().truncate().child(display_name(&file.path)))
            .children(note.map(|note| {
                div()
                    .flex_none()
                    .text_size(px(11.))
                    .text_color(theme.text_muted)
                    .child(note)
            }));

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
        area.child(header).child(body)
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
