//! The sidebar's third view: text looked for in every file of the open
//! folders (Find in Files). The files are read on a background thread at
//! each question; only the newest is answered, and a newer one stops an
//! older one between two files.
//!
//! The field is drawn in the sidebar, outside the `Editor` key context,
//! in a context of its own, `SearchInput`, so keys typed in it never
//! reach the file.

use std::{
    collections::HashSet,
    ops::Range,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use gpui::{
    AnyElement, ClickEvent, Context, Div, FocusHandle, HighlightStyle, KeyDownEvent, MouseButton,
    MouseDownEvent, Pixels, SharedString, StyledText, UniformListScrollHandle, Window, div,
    prelude::*, px, uniform_list,
};

use super::{
    field::{self, CARET_WIDTH, Spot},
    layout::{ROW_HEIGHT, row_height},
    settings::{explorer_height, explorer_text},
    sidebar::{Sidebar, SidebarView},
    theme::theme,
    workspace::Workspace,
};
use crate::app::actions::{
    CloseFile, Copy, Cut, Find, FindNext, FindPrevious, GoToDefinition, GoToImplementations,
    GoToReferences, Paste, Redo, Replace, SelectAll, Undo,
};
use crate::model::{
    buffer::{Position, Selection},
    find::Options,
    text_field::TextField,
    text_search::{self, MAX_MATCHES, Results},
};

/// How long typing has to pause before the folders are searched.
pub const SEARCH_DELAY: Duration = Duration::from_millis(150);
/// How tall the part above the results is: the field with its toggles,
/// and the line that counts what was found, at the default size of the
/// sidebar's text (the heights grow with it; the padding does not).
/// For tests that click on the rows by position.
pub const SEARCH_FIELD_HEIGHT: f32 = 26.;
pub const SEARCH_HEADER_PADDING: f32 = 8.;
pub const SEARCH_STATUS_HEIGHT: f32 = 22.;
/// How tall each row of the results is, at the default size of the
/// sidebar's text; [`search_row_height`] is how tall it is drawn.
pub const SEARCH_ROW_HEIGHT: f32 = ROW_HEIGHT;

/// How wide a digit of a place's line number is reckoned, at the default
/// size of the sidebar's text (the numbers are drawn at 11).
const LINE_NUMBER_DIGIT: f32 = 7.;

/// How tall each row of the results is drawn, at the size of the
/// sidebar's text chosen: [`SEARCH_ROW_HEIGHT`] at the default.
pub fn search_row_height() -> f32 {
    row_height()
}

/// A row of the results.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SearchRow {
    /// A file, by its index in the results.
    File(usize),
    /// A place in a file: the file's index and the place's.
    Match(usize, usize),
}

/// What the search view holds.
pub(crate) struct Search {
    field: TextField,
    /// Where the field's text was painted, for the mouse.
    spot: Spot,
    /// The mouse is held since a press in the field, selecting.
    dragging: bool,
    pub(crate) focus: FocusHandle,
    options: Options,
    /// What the last search answered; `None` before any, or with nothing
    /// typed.
    results: Option<Arc<Results>>,
    /// A search is under way or waits for typing to pause.
    searching: bool,
    /// Counts the questions: only the newest is answered.
    asked: u64,
    /// Set to stop the search under way.
    cancel: Option<Arc<AtomicBool>>,
    /// The rows shown, made again when the results or `collapsed` change.
    rows: Vec<SearchRow>,
    /// The files whose places are hidden, by index in the results.
    collapsed: HashSet<usize>,
    /// The row last clicked.
    selected: Option<usize>,
    scroll: UniformListScrollHandle,
}

impl Search {
    pub(crate) fn new(focus: FocusHandle) -> Self {
        Self {
            field: TextField::default(),
            spot: Spot::default(),
            dragging: false,
            focus,
            options: Options::default(),
            results: None,
            searching: false,
            asked: 0,
            cancel: None,
            rows: Vec::new(),
            collapsed: HashSet::new(),
            selected: None,
            scroll: UniformListScrollHandle::new(),
        }
    }

    fn rebuild_rows(&mut self) {
        self.rows.clear();
        let Some(results) = &self.results else {
            return;
        };
        for (index, file) in results.files.iter().enumerate() {
            self.rows.push(SearchRow::File(index));
            if !self.collapsed.contains(&index) {
                self.rows
                    .extend((0..file.matches.len()).map(|at| SearchRow::Match(index, at)));
            }
        }
    }

    /// Stops the search under way, if there is one, and forgets what was
    /// found.
    fn clear(&mut self) {
        self.asked += 1;
        if let Some(cancel) = self.cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.searching = false;
        self.results = None;
        self.collapsed.clear();
        self.selected = None;
        self.rows.clear();
    }
}

impl Workspace {
    /// Shows the search in the sidebar, with the keyboard in its field:
    /// Edit → Find in Files. A selection of one line in the file being
    /// shown is what is looked for.
    pub fn find_in_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selected = self
            .editor()
            .read(cx)
            .selected_text()
            .filter(|text| !text.contains(['\n', '\r']));
        self.show_in_sidebar(SidebarView::Search, cx);
        self.sidebar()
            .clone()
            .update(cx, |sidebar, cx| sidebar.focus_search(selected, window, cx));
    }
}

impl Sidebar {
    /// Gives the search field the keyboard, with `text` in it in place of
    /// what was there, if there is some.
    pub fn focus_search(
        &mut self,
        text: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.search.focus, cx);
        if let Some(text) = text
            && text != self.search.field.text()
        {
            self.search.field = TextField::new(&text);
            // All of it is selected, so that typing takes its place.
            self.search.field.select_all();
            self.search_soon(false, cx);
        }
        cx.notify();
    }

    /// Whether the keyboard is in the search field.
    pub fn search_has_keyboard(&self, window: &Window) -> bool {
        self.search.focus.is_focused(window)
    }

    /// What is typed in the search field.
    pub fn search_query(&self) -> &str {
        self.search.field.text()
    }

    /// Whether the folders are being searched, or are about to be.
    pub fn search_is_under_way(&self) -> bool {
        self.search.searching
    }

    /// What is selected in the search field; empty when nothing is.
    pub fn search_selected(&self) -> &str {
        self.search.field.selected_text()
    }

    /// Where in the window the byte `index` of the search field's text is
    /// drawn, once it has been. For tests, which click there.
    pub fn search_text_x(&self, index: usize) -> Option<f32> {
        self.search.spot.x_of(index)
    }

    /// What the line over the results says.
    pub fn search_status(&self) -> String {
        let search = &self.search;
        match &search.results {
            _ if search.field.text().is_empty() => String::new(),
            None if search.searching => "Searching…".to_string(),
            None => String::new(),
            Some(results) if results.count == 0 => {
                if search.searching {
                    "Searching…".to_string()
                } else {
                    "No results.".to_string()
                }
            }
            Some(results) => {
                let count = if results.capped {
                    format!("{MAX_MATCHES}+")
                } else {
                    results.count.to_string()
                };
                let files = results.files.len();
                format!(
                    "{count} result{} in {files} file{}",
                    if results.count == 1 { "" } else { "s" },
                    if files == 1 { "" } else { "s" },
                )
            }
        }
    }

    /// What the rows of the results say, in order: a file's label, then
    /// each place in it as its line (counting from 1) and its text. For
    /// tests.
    pub fn search_rows(&self) -> Vec<String> {
        let Some(results) = &self.search.results else {
            return Vec::new();
        };
        self.search
            .rows
            .iter()
            .map(|row| match *row {
                SearchRow::File(file) => results.files[file].label.clone(),
                SearchRow::Match(file, at) => {
                    let found = &results.files[file].matches[at];
                    format!("  {}: {}", found.line + 1, found.text)
                }
            })
            .collect()
    }

    /// Capitals and small letters are told apart, or no longer.
    pub fn toggle_search_case(&mut self, cx: &mut Context<Self>) {
        self.search.options.case_sensitive = !self.search.options.case_sensitive;
        self.search_soon(false, cx);
    }

    /// Only whole words are found, or any part of a word too.
    pub fn toggle_search_whole_word(&mut self, cx: &mut Context<Self>) {
        self.search.options.whole_word = !self.search.options.whole_word;
        self.search_soon(false, cx);
    }

    /// The folders were closed or others opened: what was found is gone.
    pub(crate) fn forget_search(&mut self) {
        self.search.clear();
    }

    /// The folders changed: what is typed is looked for in them again.
    pub(crate) fn search_again(&mut self, cx: &mut Context<Self>) {
        if !self.search.field.text().is_empty() {
            self.search_soon(false, cx);
        }
    }

    /// Looks for what is typed, on a background thread: after
    /// [`SEARCH_DELAY`] if `delay`, for typing to pause. Stops the search
    /// under way.
    fn search_soon(&mut self, delay: bool, cx: &mut Context<Self>) {
        let search = &mut self.search;
        let query = search.field.text().to_string();
        if query.is_empty() {
            search.clear();
            cx.notify();
            return;
        }
        search.asked += 1;
        let asked = search.asked;
        if let Some(cancel) = search.cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        let cancelled = Arc::new(AtomicBool::new(false));
        search.cancel = Some(cancelled.clone());
        search.searching = true;
        let options = search.options;
        let roots = self.tree.roots().to_vec();
        cx.spawn(async move |this, cx| {
            if delay {
                cx.background_executor().timer(SEARCH_DELAY).await;
            }
            // What is unsaved is taken once typing has paused.
            let open = this.update(cx, |this, cx| {
                (this.search.asked == asked).then(|| this.editor.read(cx).unsaved_texts())
            });
            let Ok(Some(open)) = open else {
                return;
            };
            let results = cx
                .background_spawn(async move {
                    text_search::search(&roots, &query, options, &open, &cancelled)
                })
                .await;
            this.update(cx, |this, cx| {
                let search = &mut this.search;
                if search.asked != asked {
                    return;
                }
                search.searching = false;
                search.cancel = None;
                if let Some(results) = results {
                    search.results = Some(Arc::new(results));
                    search.collapsed.clear();
                    search.selected = None;
                    search.rebuild_rows();
                    search.scroll.scroll_to_item(0, gpui::ScrollStrategy::Top);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Opens what the row at `index` of the results is: a place is gone
    /// to, a file's places are hidden or shown again.
    pub fn open_search_row(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(results), Some(row)) = (&self.search.results, self.search.rows.get(index)) else {
            return;
        };
        self.search.selected = Some(index);
        match *row {
            SearchRow::File(file) => {
                if !self.search.collapsed.remove(&file) {
                    self.search.collapsed.insert(file);
                }
                self.search.rebuild_rows();
            }
            SearchRow::Match(file, at) => {
                let path = results.files[file].path.clone();
                let found = &results.files[file].matches[at];
                // What was found is selected, the caret at its end.
                let selection = Selection {
                    anchor: Position::new(found.line, found.range.start),
                    head: Position::new(found.line, found.range.end),
                };
                self.editor.update(cx, |editor, cx| {
                    editor.go_to_range(path, selection, window, cx)
                });
            }
        }
        cx.notify();
    }

    fn search_key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let modifiers = keystroke.modifiers;
        // Ctrl+Alt is how some keyboards type characters; plain Ctrl or the
        // platform key means a shortcut.
        let is_shortcut = modifiers.platform || (modifiers.control && !modifiers.alt);
        let field = &mut self.search.field;
        match keystroke.key.as_str() {
            "escape" => {
                // The keys go back to the text.
                cx.emit(super::sidebar::SidebarEvent::KeyboardLeft);
            }
            // At once, without waiting.
            "enter" => self.search_soon(false, cx),
            // Moving the caret or the selection asks nothing again.
            key if field::move_key(field, key, modifiers.shift) => {}
            "backspace" => {
                field.backspace();
                self.search_soon(true, cx);
            }
            "delete" => {
                field.delete();
                self.search_soon(true, cx);
            }
            "tab" => return,
            _ => match &keystroke.key_char {
                Some(typed) if !is_shortcut => {
                    field.insert(typed);
                    self.search_soon(true, cx);
                }
                _ => return,
            },
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// A press in the field: the keyboard goes to it and the caret where
    /// the press was; twice selects a word, three times everything.
    fn search_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.search.focus, cx);
        let search = &mut self.search;
        search.dragging = field::press(&mut search.field, &search.spot, event);
        cx.notify();
    }

    /// The mouse moved with the button held since a press in the field.
    fn search_drag_to(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let search = &mut self.search;
        field::drag_to(&mut search.field, &search.spot, x);
        cx.notify();
    }

    fn search_stop_dragging(&mut self, cx: &mut Context<Self>) {
        self.search.dragging = false;
        cx.notify();
    }

    /// Types what is on the clipboard into the field, up to its first line
    /// break, in place of what is selected.
    fn paste_into_search(&mut self, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            return;
        };
        self.search
            .field
            .insert(text.lines().next().unwrap_or_default());
        self.search_soon(true, cx);
    }

    /// The field, its toggles, what was found and the list of it.
    pub(crate) fn render_search(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let theme = theme();
        let view = div().flex_1().min_h_0().flex().flex_col();
        if self.tree.roots().is_empty() {
            return view.child(
                div()
                    .p_4()
                    .text_color(theme.text_muted)
                    .child("No folder opened."),
            );
        }
        let status = self.search_status();
        let nothing_found = status == "No results.";
        view.child(
            div()
                .flex_none()
                .p(px(SEARCH_HEADER_PADDING))
                .pb_0()
                .flex()
                .items_center()
                .gap_1()
                .child(self.render_search_field(nothing_found, window, cx))
                .child(
                    toggle("search-case", "Aa", self.search.options.case_sensitive).on_click(
                        cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_search_case(cx)),
                    ),
                )
                .child(
                    toggle("search-word", "W", self.search.options.whole_word).on_click(
                        cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.toggle_search_whole_word(cx)
                        }),
                    ),
                ),
        )
        .child(
            div()
                .h(px(explorer_height(SEARCH_STATUS_HEIGHT)))
                .flex_none()
                .px(px(SEARCH_HEADER_PADDING + 2.))
                .flex()
                .items_center()
                .text_size(explorer_text(11.))
                .text_color(theme.text_muted)
                .child(SharedString::from(status)),
        )
        .child(
            // Only the rows that are scrolled into view are built.
            uniform_list(
                "search-results",
                self.search.rows.len(),
                cx.processor(|this, range: Range<usize>, _window, cx| {
                    this.render_search_rows(range, cx)
                }),
            )
            .track_scroll(&self.search.scroll)
            .flex_1(),
        )
    }

    fn render_search_field(
        &self,
        nothing_found: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = theme();
        let focused = self.search.focus.is_focused(window);
        let (before, after) = field::parts(&self.search.field, focused);
        let empty = self.search.field.text().is_empty();
        let border = match (focused, nothing_found) {
            (_, true) => theme.warning,
            (true, false) => theme.accent,
            (false, false) => theme.border,
        };
        div()
            .id("search-field")
            .track_focus(&self.search.focus)
            .key_context("SearchInput")
            .on_key_down(cx.listener(Self::search_key_down))
            .on_action(cx.listener(|this, _: &Paste, _, cx| this.paste_into_search(cx)))
            // What would act on the file beside it does nothing here.
            .on_action(|_: &Undo, _, _| {})
            .on_action(|_: &Redo, _, _| {})
            // What is selected is the field's own to cut and copy.
            .on_action(cx.listener(|this, _: &Cut, _, cx| {
                if field::cut(&mut this.search.field, cx) {
                    this.search_soon(true, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &Copy, _, cx| {
                field::copy(&this.search.field, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectAll, _, cx| {
                this.search.field.select_all();
                cx.notify();
            }))
            .on_action(|_: &Find, _, _| {})
            .on_action(|_: &Replace, _, _| {})
            .on_action(|_: &FindNext, _, _| {})
            .on_action(|_: &FindPrevious, _, _| {})
            .on_action(|_: &GoToDefinition, _, _| {})
            .on_action(|_: &GoToImplementations, _, _| {})
            .on_action(|_: &GoToReferences, _, _| {})
            .on_action(|_: &CloseFile, _, _| {})
            .on_mouse_down(MouseButton::Left, cx.listener(Self::search_mouse_down))
            .flex_1()
            .min_w_0()
            .h(px(explorer_height(SEARCH_FIELD_HEIGHT)))
            .px_1p5()
            .flex()
            .items_center()
            .overflow_hidden()
            .bg(theme.background)
            .border_1()
            .border_color(border)
            .rounded_sm()
            .cursor_text()
            // Leaves where the text starts, for the mouse.
            .child(field::measure(
                &self.search.spot,
                &self.search.field,
                if focused { CARET_WIDTH } else { 0. },
            ))
            .child(before)
            .children(focused.then(|| {
                div()
                    .flex_none()
                    .w(px(CARET_WIDTH))
                    .h(px(explorer_height(14.)))
                    .bg(theme.text)
            }))
            .child(after)
            .children(empty.then(|| {
                div()
                    .flex_none()
                    .whitespace_nowrap()
                    .text_color(theme.text_muted)
                    .child("Search")
            }))
            // Hears the mouse all over the window while it selects.
            .children(self.search.dragging.then(|| {
                field::follow_drag(
                    cx.entity(),
                    Self::search_drag_to,
                    Self::search_stop_dragging,
                )
            }))
    }

    fn render_search_rows(&self, range: Range<usize>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = theme();
        let Some(results) = &self.search.results else {
            return Vec::new();
        };
        let rows = &self.search.rows;
        let range = range.start.min(rows.len())..range.end.min(rows.len());
        range
            .map(|index| {
                let selected = self.search.selected == Some(index);
                let row = div()
                    .id(("search-row", index))
                    .h(px(search_row_height()))
                    .w_full()
                    .pr_2()
                    .flex()
                    .items_center()
                    .gap_1()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .cursor_pointer()
                    .when(selected, |row| row.bg(theme.selected))
                    .when(!selected, |row| row.hover(|style| style.bg(theme.hover)))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.open_search_row(index, window, cx)
                    }));
                match rows[index] {
                    SearchRow::File(file) => {
                        let file_matches = &results.files[file];
                        let name = &file_matches.label[file_matches.name_start..];
                        let folder =
                            file_matches.label[..file_matches.name_start].trim_end_matches('/');
                        let chevron = if self.search.collapsed.contains(&file) {
                            "▸"
                        } else {
                            "▾"
                        };
                        row.pl_2()
                            .child(
                                div()
                                    .w(explorer_text(12.))
                                    .flex_none()
                                    .text_color(theme.text_muted)
                                    .child(chevron),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .child(SharedString::from(name.to_string())),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(explorer_text(11.))
                                    .text_color(theme.text_muted)
                                    .child(SharedString::from(folder.to_string())),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .px_1p5()
                                    .rounded_md()
                                    .bg(theme.hover)
                                    .text_size(explorer_text(11.))
                                    .child(SharedString::from(
                                        file_matches.matches.len().to_string(),
                                    )),
                            )
                    }
                    SearchRow::Match(file, at) => {
                        let found = &results.files[file].matches[at];
                        let shown = found.shown.clone();
                        let fits = shown.start < shown.end
                            && shown.end <= found.text.len()
                            && found.text.is_char_boundary(shown.start)
                            && found.text.is_char_boundary(shown.end);
                        let text = StyledText::new(found.text.clone());
                        let text = if fits {
                            text.with_highlights([(
                                shown,
                                HighlightStyle {
                                    color: Some(theme.text),
                                    background_color: Some(theme.found),
                                    ..Default::default()
                                },
                            )])
                        } else {
                            text
                        };
                        // The numbers of a file's places are right-aligned
                        // to the widest of them; `min_w` with `flex_none`
                        // lets a wider one grow rather than be cut.
                        let digits = results.files[file]
                            .matches
                            .iter()
                            .map(|found| found.line + 1)
                            .max()
                            .unwrap_or(1)
                            .to_string()
                            .len();
                        row.pl(px(28.))
                            .text_color(theme.text_muted)
                            .child(
                                div()
                                    .flex_none()
                                    .min_w(explorer_text(LINE_NUMBER_DIGIT * digits as f32))
                                    .mr_1()
                                    .text_right()
                                    .text_size(explorer_text(11.))
                                    // Dimmer than the snippet in both themes.
                                    .text_color(theme.idle)
                                    .child(SharedString::from((found.line + 1).to_string())),
                            )
                            .child(div().min_w_0().truncate().child(text))
                    }
                }
                .into_any_element()
            })
            .collect()
    }
}

/// A button that is on or off beside the field, as the find bar has.
fn toggle(id: &'static str, label: &'static str, on: bool) -> gpui::Stateful<Div> {
    let theme = theme();
    let hovered = if on { theme.accent } else { theme.hover };
    div()
        .id(id)
        .min_w(px(explorer_height(22.)))
        .h(px(explorer_height(22.)))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_sm()
        .cursor_pointer()
        .text_size(explorer_text(12.))
        .when(on, |button| {
            button.bg(theme.accent).text_color(theme.on_accent)
        })
        .hover(|style| style.bg(hovered))
        .child(label)
}
