//! The box at the top of the text that a file, a line or a place is chosen
//! in: Go to File (with `:` in front, Go to Line), and the places that Go
//! to Definition, Implementations and References found.
//!
//! It is drawn by the workspace, outside the `Editor` key context, so keys
//! typed in it never reach the file. It says what was chosen with a
//! [`PaletteEvent`]; the workspace does it.

use std::{ops::Range, path::PathBuf, sync::Arc};

use gpui::{
    ClickEvent, Context, EventEmitter, FocusHandle, FontWeight, HighlightStyle, KeyDownEvent,
    MouseButton, ScrollStrategy, SharedString, StyledText, UniformListScrollHandle, Window, div,
    prelude::*, px, uniform_list,
};

use super::{
    layout::{PALETTE_ROW_HEIGHT, PALETTE_ROWS, PALETTE_WIDTH},
    theme::theme,
};
use crate::app::actions::{
    CloseFile, Copy, Cut, Find, FindNext, FindPrevious, Paste, Redo, Replace, SelectAll, Undo,
};
use crate::model::{
    file_list::{self, Listed},
    fuzzy,
    symbols::Place,
    text_field::TextField,
};

/// No more files than this are listed for what was typed: the best ones.
const MAX_FOUND: usize = 1000;

/// What was chosen in the palette, or that it was put away.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PaletteEvent {
    Open(PathBuf),
    /// Counting from 1.
    GoToLine {
        line: usize,
        column: Option<usize>,
    },
    GoTo(Place),
    /// Put away without choosing anything.
    Dismissed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Closed,
    /// A file is looked for by name, or a line, after a `:`.
    Files,
    /// One of the places found is chosen.
    Places,
}

/// A file that matched what was typed.
struct FileItem {
    /// In `Palette::files`.
    index: usize,
    /// The characters of its label that matched, in bytes.
    indices: Vec<usize>,
}

pub struct Palette {
    mode: Mode,
    field: TextField,
    focus: FocusHandle,
    scroll: UniformListScrollHandle,
    /// The row that Enter chooses.
    selected: usize,
    /// Every file in the open folders, once they have been gone through.
    files: Option<Arc<Vec<Listed>>>,
    /// The open files, listed first while nothing is typed.
    recent: Vec<PathBuf>,
    /// The files that match what is typed, best first.
    found: Vec<FileItem>,
    /// The folders whose files are listed, and whether they are being
    /// or have been.
    roots: Vec<PathBuf>,
    listed: bool,
    /// Count the listings and matchings asked for: only the newest result
    /// is taken.
    listing: u64,
    matching: u64,
    /// How many lines the file being shown has, if it is text.
    line_count: Option<usize>,
    /// What the places are.
    title: String,
    places: Vec<Place>,
}

impl EventEmitter<PaletteEvent> for Palette {}

impl Palette {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            mode: Mode::Closed,
            field: TextField::default(),
            focus: cx.focus_handle(),
            scroll: UniformListScrollHandle::new(),
            selected: 0,
            files: None,
            recent: Vec::new(),
            found: Vec::new(),
            roots: Vec::new(),
            listed: false,
            listing: 0,
            matching: 0,
            line_count: None,
            title: String::new(),
            places: Vec::new(),
        }
    }

    pub fn is_open(&self) -> bool {
        self.mode != Mode::Closed
    }

    /// Whether the keyboard is in the palette.
    pub fn has_keyboard(&self, window: &Window) -> bool {
        self.focus.is_focused(window)
    }

    /// What is typed in it.
    pub fn query(&self) -> &str {
        self.field.text()
    }

    /// What its rows say, in order: the files that match, the line to go
    /// to, or the places. For tests.
    pub fn rows(&self) -> Vec<String> {
        match self.mode {
            Mode::Closed => Vec::new(),
            Mode::Files if self.line_wanted().is_some() => vec![self.line_note()],
            Mode::Files => match &self.files {
                None => vec!["Listing files…".to_string()],
                Some(files) => self
                    .found
                    .iter()
                    .map(|item| files[item.index].label.clone())
                    .collect(),
            },
            Mode::Places => self
                .places
                .iter()
                .map(|place| format!("{}:{}", file_name(place), place.line + 1))
                .collect(),
        }
    }

    /// What it says above the places.
    pub fn title(&self) -> &str {
        &self.title
    }

    /// Which row Enter chooses.
    pub fn selected(&self) -> usize {
        self.selected
    }

    /// Shows the files of `roots` to choose one by name: the open ones,
    /// `recent`, first. `line_count` is that of the file being shown, for
    /// going to a line in it after a `:`.
    pub fn show_files(
        &mut self,
        roots: Vec<PathBuf>,
        recent: Vec<PathBuf>,
        line_count: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_files(roots, recent, line_count, window, cx);
        self.list_files(cx);
    }

    fn open_files(
        &mut self,
        roots: Vec<PathBuf>,
        recent: Vec<PathBuf>,
        line_count: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.mode = Mode::Files;
        self.field = TextField::default();
        self.roots = roots;
        self.recent = recent;
        self.line_count = line_count;
        self.files = None;
        self.listed = false;
        self.listing += 1;
        self.found.clear();
        self.select(0);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Goes through the folders for their files, on a background thread.
    fn list_files(&mut self, cx: &mut Context<Self>) {
        self.listed = true;
        self.listing += 1;
        let listing = self.listing;
        let roots = self.roots.clone();
        cx.spawn(async move |this, cx| {
            let files = cx
                .background_spawn(async move { file_list::list(&roots) })
                .await;
            this.update(cx, |this, cx| {
                if this.listing == listing && this.mode == Mode::Files {
                    this.files = Some(Arc::new(files));
                    this.rematch(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Asks for a line of the file being shown, which has `line_count`
    /// lines. Rubbing out the `:` looks for a file instead: only then are
    /// the files listed.
    pub fn show_line(
        &mut self,
        roots: Vec<PathBuf>,
        recent: Vec<PathBuf>,
        line_count: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_files(roots, recent, Some(line_count), window, cx);
        self.field = TextField::new(":");
    }

    /// Shows `places` to choose one, under `title`.
    pub fn show_places(
        &mut self,
        title: String,
        places: Vec<Place>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.mode = Mode::Places;
        self.title = title;
        self.places = places;
        self.listing += 1;
        self.select(0);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Puts it away without choosing anything.
    pub fn dismiss(&mut self, cx: &mut Context<Self>) {
        if self.close(cx) {
            cx.emit(PaletteEvent::Dismissed);
        }
    }

    /// Puts it away. Whether it was there.
    fn close(&mut self, cx: &mut Context<Self>) -> bool {
        if self.mode == Mode::Closed {
            return false;
        }
        self.mode = Mode::Closed;
        self.listing += 1;
        self.files = None;
        self.found.clear();
        self.places.clear();
        cx.notify();
        true
    }

    /// Types `text` in the field, as if it were typed.
    pub fn type_text(&mut self, text: &str, cx: &mut Context<Self>) {
        if self.mode == Mode::Files {
            self.field.insert(text);
            self.changed(cx);
        }
    }

    /// Chooses the row that is selected, as Enter does.
    pub fn confirm(&mut self, cx: &mut Context<Self>) {
        self.choose(self.selected, cx);
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.select(0);
        if !self.listed && self.line_wanted().is_none() {
            self.list_files(cx);
        }
        self.rematch(cx);
        cx.notify();
    }

    fn select(&mut self, index: usize) {
        self.selected = index;
        self.scroll.scroll_to_item(index, ScrollStrategy::Nearest);
    }

    /// How many rows can be chosen.
    fn count(&self) -> usize {
        match self.mode {
            Mode::Closed => 0,
            Mode::Files if self.line_wanted().is_some() => 1,
            Mode::Files => self.found.len(),
            Mode::Places => self.places.len(),
        }
    }

    /// Matches what is typed against the files, on a background thread.
    fn rematch(&mut self, cx: &mut Context<Self>) {
        let Some(files) = self.files.clone() else {
            return;
        };
        if self.line_wanted().is_some() {
            return;
        }
        self.matching += 1;
        let matching = self.matching;
        let query = self.field.text().trim().to_string();
        let recent = self.recent.clone();
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn(async move { match_files(&files, &query, &recent) })
                .await;
            this.update(cx, |this, cx| {
                if this.matching == matching && this.mode == Mode::Files {
                    this.found = found;
                    this.select(0);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// What follows the `:` that asks for a line, if one does.
    fn line_wanted(&self) -> Option<&str> {
        self.field.text().strip_prefix(':')
    }

    /// The line and character asked for after the `:`, counting from 1.
    fn line_target(&self) -> Option<(usize, Option<usize>)> {
        let wanted = self.line_wanted()?.trim();
        let (line, column) = match wanted.split_once([':', ',']) {
            Some((line, column)) => (line, Some(column.trim())),
            None => (wanted, None),
        };
        let line = line.trim().parse().ok().filter(|line| *line > 0)?;
        let column = match column {
            Some(column) => Some(column.parse().ok().filter(|column| *column > 0)?),
            None => None,
        };
        Some((line, column))
    }

    /// What the row says while a line is asked for.
    fn line_note(&self) -> String {
        let Some(count) = self.line_count else {
            return "Open a file to go to a line in it.".to_string();
        };
        let wanted = self.line_wanted().unwrap_or_default().trim();
        match self.line_target() {
            _ if wanted.is_empty() => {
                format!("Type a line number between 1 and {count}, then press Enter.")
            }
            Some((line, None)) => format!("Go to line {}.", line.min(count)),
            Some((line, Some(column))) => {
                format!("Go to line {}, character {column}.", line.min(count))
            }
            None => format!("“{wanted}” is not a line number."),
        }
    }

    /// Chooses the row at `index`.
    fn choose(&mut self, index: usize, cx: &mut Context<Self>) {
        let event = match self.mode {
            Mode::Closed => None,
            Mode::Files if self.line_wanted().is_some() => {
                match (self.line_count, self.line_target()) {
                    (Some(_), Some((line, column))) => {
                        Some(PaletteEvent::GoToLine { line, column })
                    }
                    _ => return,
                }
            }
            Mode::Files => self.files.as_ref().and_then(|files| {
                let item = self.found.get(index)?;
                Some(PaletteEvent::Open(files[item.index].path.clone()))
            }),
            Mode::Places => self.places.get(index).cloned().map(PaletteEvent::GoTo),
        };
        let Some(event) = event else {
            return;
        };
        self.close(cx);
        cx.emit(event);
    }

    fn key_down(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let modifiers = keystroke.modifiers;
        // Ctrl+Alt is how some keyboards type characters; plain Ctrl or the
        // platform key means a shortcut.
        let is_shortcut = modifiers.platform || (modifiers.control && !modifiers.alt);
        let typing = self.mode == Mode::Files;
        let count = self.count();
        match keystroke.key.as_str() {
            "escape" => self.dismiss(cx),
            "enter" => self.confirm(cx),
            "up" if count > 0 => self.select((self.selected + count - 1) % count),
            "down" if count > 0 => self.select((self.selected + 1) % count),
            "pageup" if count > 0 => self.select(self.selected.saturating_sub(PALETTE_ROWS)),
            "pagedown" if count > 0 => self.select((self.selected + PALETTE_ROWS).min(count - 1)),
            "left" if typing => self.field.move_left(),
            "right" if typing => self.field.move_right(),
            "home" if typing => self.field.move_to_start(),
            "end" if typing => self.field.move_to_end(),
            "backspace" if typing => {
                self.field.backspace();
                self.changed(cx);
            }
            "delete" if typing => {
                self.field.delete();
                self.changed(cx);
            }
            _ => match &keystroke.key_char {
                Some(typed) if typing && !is_shortcut => {
                    self.field.insert(typed);
                    self.changed(cx);
                }
                _ => return,
            },
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// Types what is on the clipboard, up to its first line break.
    fn paste(&mut self, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            return;
        };
        self.type_text(text.lines().next().unwrap_or_default(), cx);
    }

    fn render_field(&self, window: &Window) -> impl IntoElement {
        let theme = theme();
        let focused = self.focus.is_focused(window);
        let (before, after) = self.field.around_caret();
        let empty = self.field.text().is_empty();
        div()
            .h(px(28.))
            .mx_1()
            .mt_1()
            .px_2()
            .flex()
            .items_center()
            .overflow_hidden()
            .bg(theme.background)
            .border_1()
            .border_color(if focused { theme.accent } else { theme.border })
            .rounded_sm()
            .child(
                div()
                    .flex_none()
                    .whitespace_nowrap()
                    .child(SharedString::from(before.to_string())),
            )
            .child(
                div()
                    .flex_none()
                    .w(px(1.))
                    .h(px(14.))
                    .when(focused, |caret| caret.bg(theme.text)),
            )
            .child(
                div()
                    .flex_none()
                    .whitespace_nowrap()
                    .child(SharedString::from(after.to_string())),
            )
            .when(empty, |field| {
                field.child(
                    div()
                        .flex_none()
                        .text_color(theme.text_muted)
                        .child("Search files by name (type : to go to a line)"),
                )
            })
    }

    /// The rows `range` of the list.
    fn render_rows(&self, range: Range<usize>, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let theme = theme();
        let range = range.start.min(self.count())..range.end.min(self.count());
        range
            .map(|index| {
                let (first, second) = match self.mode {
                    Mode::Places => self.place_row(index),
                    _ => self.file_row(index),
                };
                let selected = index == self.selected;
                div()
                    .id(("palette-row", index))
                    .w_full()
                    .h(px(PALETTE_ROW_HEIGHT))
                    .px_2()
                    .flex()
                    .items_center()
                    .gap_2()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .rounded_sm()
                    .cursor_pointer()
                    .when(selected, |row| row.bg(theme.selected))
                    .when(!selected, |row| row.hover(|style| style.bg(theme.hover)))
                    .on_click(
                        cx.listener(move |this, _: &ClickEvent, _, cx| this.choose(index, cx)),
                    )
                    .child(div().flex_none().child(first))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_color(theme.text_muted)
                            .child(second),
                    )
                    .into_any_element()
            })
            .collect()
    }

    /// The name of a file that matched, and its folder, with what matched
    /// standing out.
    fn file_row(&self, index: usize) -> (StyledText, StyledText) {
        let (Some(files), Some(item)) = (&self.files, self.found.get(index)) else {
            return (StyledText::new(""), StyledText::new(""));
        };
        let file = &files[item.index];
        let name = &file.label[file.name_start..];
        let folder = file.label[..file.name_start].trim_end_matches('/');
        let in_name = item
            .indices
            .iter()
            .filter(|at| **at >= file.name_start)
            .map(|at| at - file.name_start);
        let in_folder = item.indices.iter().copied().filter(|at| *at < folder.len());
        (highlighted(name, in_name), highlighted(folder, in_folder))
    }

    /// Where a place is, and the line it is in, with the name standing out.
    fn place_row(&self, index: usize) -> (StyledText, StyledText) {
        let Some(place) = self.places.get(index) else {
            return (StyledText::new(""), StyledText::new(""));
        };
        let at = format!("{}:{}", file_name(place), place.line + 1);
        let lead = place.text.len() - place.text.trim_start().len();
        let text = place.text[lead..].to_string();
        let name = place.range.start.saturating_sub(lead)..place.range.end.saturating_sub(lead);
        let line = match name.start < name.end && name.end <= text.len() {
            true => StyledText::new(text).with_highlights([(
                name,
                HighlightStyle {
                    color: Some(theme().text),
                    font_weight: Some(FontWeight::BOLD),
                    ..Default::default()
                },
            )]),
            false => StyledText::new(text),
        };
        (StyledText::new(at), line)
    }
}

/// The text of `text` with the characters starting at `indices` (bytes, in
/// order) in the accent colour.
fn highlighted(text: &str, indices: impl Iterator<Item = usize>) -> StyledText {
    let theme = theme();
    let style = HighlightStyle {
        color: Some(theme.accent),
        font_weight: Some(FontWeight::BOLD),
        ..Default::default()
    };
    let mut ranges: Vec<Range<usize>> = Vec::new();
    for at in indices {
        let Some(c) = text.get(at..).and_then(|rest| rest.chars().next()) else {
            continue;
        };
        let end = at + c.len_utf8();
        match ranges.last_mut() {
            Some(last) if last.end == at => last.end = end,
            _ => ranges.push(at..end),
        }
    }
    StyledText::new(text.to_string())
        .with_highlights(ranges.into_iter().map(|range| (range, style)))
}

fn file_name(place: &Place) -> String {
    place
        .path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The files of `files` that match `query`, best first; with nothing
/// typed, all of them, those in `recent` first.
fn match_files(files: &[Listed], query: &str, recent: &[PathBuf]) -> Vec<FileItem> {
    if query.is_empty() {
        let mut first: Vec<FileItem> = recent
            .iter()
            .filter_map(|path| files.iter().position(|file| file.path == *path))
            .map(|index| FileItem {
                index,
                indices: Vec::new(),
            })
            .collect();
        let shown: Vec<usize> = first.iter().map(|item| item.index).collect();
        first.extend(
            (0..files.len())
                .filter(|index| !shown.contains(index))
                .map(|index| FileItem {
                    index,
                    indices: Vec::new(),
                }),
        );
        return first;
    }
    let mut found: Vec<(i32, FileItem)> = files
        .iter()
        .enumerate()
        .filter_map(|(index, file)| {
            let found = fuzzy::matches(query, &file.label, file.name_start)?;
            Some((
                found.score,
                FileItem {
                    index,
                    indices: found.indices,
                },
            ))
        })
        .collect();
    found.sort_by(|(a_score, a), (b_score, b)| {
        b_score
            .cmp(a_score)
            .then(files[a.index].label.len().cmp(&files[b.index].label.len()))
            .then(a.index.cmp(&b.index))
    });
    found.truncate(MAX_FOUND);
    found.into_iter().map(|(_, item)| item).collect()
}

impl Render for Palette {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme();
        if self.mode == Mode::Closed {
            return div().id("palette");
        }
        let count = self.count();
        let header = match self.mode {
            Mode::Places => div()
                .h(px(28.))
                .px_3()
                .flex()
                .items_center()
                .text_color(theme.text_muted)
                .child(SharedString::from(self.title.clone()))
                .into_any_element(),
            _ => self.render_field(window).into_any_element(),
        };
        let line_note =
            (self.mode == Mode::Files && self.line_wanted().is_some()).then(|| self.line_note());
        let listing = self.mode == Mode::Files && self.files.is_none() && line_note.is_none();
        let note = line_note.or_else(|| listing.then(|| "Listing files…".to_string()));
        // The title says when no place was found.
        let empty_places = self.mode == Mode::Places && count == 0;
        let body = match note {
            Some(note) => div()
                .h(px(PALETTE_ROW_HEIGHT))
                .px_3()
                .flex()
                .items_center()
                .when(self.line_target().is_some(), |row| row.bg(theme.selected))
                .child(note)
                .into_any_element(),
            None if count == 0 => div()
                .h(px(PALETTE_ROW_HEIGHT))
                .px_3()
                .flex()
                .items_center()
                .text_color(theme.text_muted)
                .child("No file matches.")
                .into_any_element(),
            None => uniform_list(
                "palette-rows",
                count,
                cx.processor(|this, range: Range<usize>, _window, cx| this.render_rows(range, cx)),
            )
            .track_scroll(&self.scroll)
            .h(px(PALETTE_ROW_HEIGHT * count.min(PALETTE_ROWS) as f32))
            .into_any_element(),
        };
        div()
            .id("palette")
            .track_focus(&self.focus)
            .key_context("PaletteInput")
            .on_key_down(cx.listener(|this, event, _, cx| this.key_down(event, cx)))
            .on_action(cx.listener(|this, _: &Paste, _, cx| this.paste(cx)))
            // What would act on the file behind it does nothing here.
            .on_action(|_: &Undo, _, _| {})
            .on_action(|_: &Redo, _, _| {})
            .on_action(|_: &Cut, _, _| {})
            .on_action(|_: &Copy, _, _| {})
            .on_action(|_: &SelectAll, _, _| {})
            .on_action(|_: &Find, _, _| {})
            .on_action(|_: &Replace, _, _| {})
            .on_action(|_: &FindNext, _, _| {})
            .on_action(|_: &FindPrevious, _, _| {})
            .on_action(|_: &CloseFile, _, _| {})
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .occlude()
            .w(px(PALETTE_WIDTH))
            // Never wider than the text it is over.
            .max_w_full()
            .flex()
            .flex_col()
            .gap_1()
            .pb_1()
            .bg(theme.sidebar)
            .border_1()
            .border_color(theme.border)
            .rounded_md()
            .shadow_lg()
            .text_size(px(13.))
            .child(header)
            .when(!empty_places, |palette| {
                palette.child(div().px_1().child(body))
            })
    }
}
