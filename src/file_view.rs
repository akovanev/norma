//! The area to the right of the folder tree, showing the file that was
//! clicked: its text with line numbers, or a note saying why it can't be
//! shown.

use std::{ops::Range, path::PathBuf, sync::Arc};

use gpui::{
    AnyElement, App, Bounds, ClipboardItem, Context, DispatchPhase, Div,
    ListHorizontalSizingBehavior, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, Point, ShapedLine, SharedString, TextRun, UniformListDecoration,
    UniformListScrollHandle, Window, canvas, div, font, prelude::*, px, uniform_list,
};

use crate::{
    document::{Document, MAX_FILE_SIZE, Position, Selection, TAB_WIDTH},
    workspace::{Workspace, display_name, theme},
};

const HEADER_HEIGHT: f32 = 30.;
const LINE_HEIGHT: f32 = 20.;
const FONT_SIZE: f32 = 13.;
/// Width of one character of the code font at [`FONT_SIZE`], rounded up.
const CHAR_WIDTH: f32 = 8.;
/// Lines are cut off after this many characters. Laying out a line of
/// megabytes (minified code, for example) would freeze the window.
const MAX_LINE_CHARS: usize = 10_000;

const CODE_FONT: &str = if cfg!(target_os = "macos") {
    "Menlo"
} else if cfg!(target_os = "windows") {
    "Consolas"
} else {
    "monospace"
};

/// The file shown in the window.
pub struct OpenFile {
    pub path: PathBuf,
    pub content: Content,
    /// The selected text, if any.
    pub selection: Option<Selection>,
    /// Where the text is scrolled to. New for every file, so each one starts
    /// at the top left.
    pub(crate) scroll: UniformListScrollHandle,
}

impl OpenFile {
    pub(crate) fn new(path: PathBuf) -> Self {
        Self {
            path,
            content: Content::Loading,
            selection: None,
            scroll: UniformListScrollHandle::new(),
        }
    }

    fn document(&self) -> Option<&Arc<Document>> {
        match &self.content {
            Content::Text(document) => Some(document),
            _ => None,
        }
    }

    /// The selected text exactly as it is in the file, if any is selected.
    pub fn selected_text(&self) -> Option<&str> {
        let selection = self.selection.filter(|selection| !selection.is_empty())?;
        Some(
            self.document()?
                .text_between(selection.start(), selection.end()),
        )
    }
}

pub enum Content {
    /// Still being read from disk.
    Loading,
    Text(Arc<Document>),
    /// Not text, so there is nothing to show.
    Binary,
    /// Too large to load; holds the size in bytes.
    TooLarge(u64),
    /// Could not be read; holds the reason.
    Failed(String),
}

pub(crate) fn render(file: Option<&OpenFile>, cx: &mut Context<Workspace>) -> Div {
    let theme = theme();
    let area = div().flex_1().min_w_0().h_full().flex().flex_col();
    let Some(file) = file else { return area };

    let header = div()
        .h(px(HEADER_HEIGHT))
        .flex_none()
        .px_3()
        .flex()
        .items_center()
        .border_b_1()
        .border_color(theme.border)
        .child(div().truncate().child(display_name(&file.path)));

    let body = match &file.content {
        Content::Loading => div().flex_1(),
        Content::Text(document) => render_text(document.clone(), file, cx),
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

fn gutter_width(document: &Document) -> Pixels {
    let digits = document.line_count().to_string().len();
    px(digits as f32 * CHAR_WIDTH + 28.)
}

fn render_text(document: Arc<Document>, file: &OpenFile, cx: &mut Context<Workspace>) -> Div {
    let theme = theme();
    let gutter_width = gutter_width(&document);
    let line_count = document.line_count();
    let widest_line = document.widest_line();
    let selection = file.selection;
    let workspace = cx.entity().downgrade();

    // The font is set here, not on the list: the list measures its widest
    // row before applying its own text style, and would get the width wrong.
    let area = div()
        .flex_1()
        .min_h_0()
        .font_family(CODE_FONT)
        .text_size(px(FONT_SIZE))
        .cursor_text()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|workspace, event: &MouseDownEvent, window, cx| {
                workspace.start_selecting(event, window, cx)
            }),
        );
    area.child(
        // Only the lines that are scrolled into view are built.
        uniform_list("file-lines", line_count, move |range, window, _| {
            range
                .map(|index| {
                    let line = document.line(index);
                    let text = display_text(line);
                    let highlight = selection
                        .and_then(|selection| selection.in_line(index, line.len()))
                        .map(|(range, continues)| {
                            let shaped = shape(text.clone(), window);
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
                })
                .collect::<Vec<_>>()
        })
        .track_scroll(&file.scroll)
        // Make every row as wide as the widest line, and scroll sideways.
        .with_width_from_item(Some(widest_line))
        .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
        .with_decoration(Gutter {
            width: gutter_width,
        })
        .size_full(),
    )
    .child(
        // Follows the mouse anywhere in the window while a selection is being
        // dragged: the pointer may well leave the text, or the rows under it
        // may be replaced as the view scrolls.
        canvas(
            |_, _, _| (),
            move |_, _, window, _| {
                let on_move = workspace.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble {
                        on_move
                            .update(cx, |workspace, cx| {
                                workspace.continue_selecting(event, window, cx)
                            })
                            .ok();
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble {
                        workspace
                            .update(cx, |workspace, _| workspace.selecting = false)
                            .ok();
                    }
                });
            },
        )
        .absolute()
        .size_0(),
    )
}

impl Workspace {
    fn start_selecting(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(file) = &mut self.file else { return };
        let Some(position) = position_at(file, event.position, window) else {
            return;
        };
        file.selection = Some(match file.selection {
            // Shift+click extends the selection from where it started.
            Some(selection) if event.modifiers.shift => Selection {
                anchor: selection.anchor,
                head: position,
            },
            _ => Selection {
                anchor: position,
                head: position,
            },
        });
        self.selecting = true;
        cx.notify();
    }

    fn continue_selecting(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.selecting {
            return;
        }
        // The button was released where the window could not see it.
        if event.pressed_button != Some(MouseButton::Left) {
            self.selecting = false;
            return;
        }
        let Some(file) = &mut self.file else { return };
        let Some(position) = position_at(file, event.position, window) else {
            return;
        };
        if let Some(selection) = &mut file.selection
            && selection.head != position
        {
            selection.head = position;
            cx.notify();
        }
    }

    /// Selects the whole of the open file.
    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        let Some(file) = &mut self.file else { return };
        let Some(end) = file.document().map(|document| document.end()) else {
            return;
        };
        file.selection = Some(Selection {
            anchor: Position { line: 0, offset: 0 },
            head: end,
        });
        cx.notify();
    }

    /// Puts the selected text on the clipboard.
    pub fn copy(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = self.file.as_ref().and_then(OpenFile::selected_text) {
            cx.write_to_clipboard(ClipboardItem::new_string(text.to_string()));
        }
    }
}

/// The place in the document that is under `point` in the window.
fn position_at(file: &OpenFile, point: Point<Pixels>, window: &mut Window) -> Option<Position> {
    let document = file.document()?;
    let (bounds, scrolled) = {
        let scroll = file.scroll.0.borrow();
        (scroll.base_handle.bounds(), scroll.base_handle.offset())
    };

    let y = point.y - bounds.top() - scrolled.y;
    if y < px(0.) {
        return Some(Position { line: 0, offset: 0 });
    }
    let line = (y / px(LINE_HEIGHT)) as usize;
    if line >= document.line_count() {
        return Some(document.end());
    }

    let text = document.line(line);
    let x = point.x - bounds.left() - scrolled.x - gutter_width(document);
    let display = shape(display_text(text), window).closest_index_for_x(x.max(px(0.)));
    Some(Position {
        line,
        offset: source_offset(text, display),
    })
}

/// Lays out a line as it is drawn, to convert between characters and
/// horizontal positions.
fn shape(text: SharedString, window: &mut Window) -> ShapedLine {
    let run = TextRun {
        len: text.len(),
        font: font(CODE_FONT),
        color: theme().text,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    window
        .text_system()
        .shape_line(text, px(FONT_SIZE), &[run], None)
}

/// The line numbers. Drawn over the left edge of the list instead of inside
/// its rows, so they stay in place when the text is scrolled sideways.
struct Gutter {
    width: Pixels,
}

impl UniformListDecoration for Gutter {
    fn compute(
        &self,
        visible_range: Range<usize>,
        bounds: Bounds<Pixels>,
        scroll_offset: Point<Pixels>,
        item_height: Pixels,
        _item_count: usize,
        _window: &mut Window,
        _cx: &mut App,
    ) -> AnyElement {
        let theme = theme();
        // `bounds` moves with the scrolled content; undo that to stay put.
        div()
            .absolute()
            .left(-scroll_offset.x)
            .top(-scroll_offset.y)
            .w(self.width)
            .h(bounds.size.height)
            .overflow_hidden()
            .bg(theme.background)
            .font_family(CODE_FONT)
            .text_size(px(FONT_SIZE))
            .text_color(theme.text_muted)
            .children(visible_range.map(|index| {
                div()
                    .absolute()
                    .top(item_height * index as f32 + scroll_offset.y)
                    .h(item_height)
                    .w_full()
                    .pr_4()
                    .flex()
                    .items_center()
                    .justify_end()
                    .child((index + 1).to_string())
            }))
            .into_any_element()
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

/// Byte offset in `line` where it is cut off for display, if it is too long.
fn cut_offset(line: &str) -> Option<usize> {
    // Counting characters is only needed for lines long enough to be cut.
    if line.len() <= MAX_LINE_CHARS {
        return None;
    }
    line.char_indices()
        .nth(MAX_LINE_CHARS)
        .map(|(index, _)| index)
}

/// A line as it is drawn: tabs become spaces and overlong lines are cut.
fn display_text(line: &str) -> SharedString {
    let cut = cut_offset(line);
    let visible = &line[..cut.unwrap_or(line.len())];
    let mut text = if visible.contains('\t') {
        visible.replace('\t', &" ".repeat(TAB_WIDTH))
    } else {
        visible.to_string()
    };
    if cut.is_some() {
        text.push('…');
    }
    text.into()
}

/// Converts a byte offset in `line` to the matching byte offset in
/// [`display_text`] of that line.
fn display_offset(line: &str, offset: usize) -> usize {
    let cut = cut_offset(line);
    let visible_end = cut.unwrap_or(line.len());
    let tabs = line[..offset.min(visible_end)].matches('\t').count();
    let display = offset.min(visible_end) + tabs * (TAB_WIDTH - 1);
    if cut.is_some() && offset == line.len() {
        // The end of a cut line is after the "…" that stands for the rest.
        display + '…'.len_utf8()
    } else {
        display
    }
}

/// Converts a byte offset in [`display_text`] of `line` to the matching byte
/// offset in `line`. An offset inside the spaces of a tab goes to the nearer
/// side of the tab.
fn source_offset(line: &str, display: usize) -> usize {
    let cut = cut_offset(line);
    let visible_end = cut.unwrap_or(line.len());
    let mut shown = 0;
    for (index, character) in line[..visible_end].char_indices() {
        let width = if character == '\t' {
            TAB_WIDTH
        } else {
            character.len_utf8()
        };
        if display < shown + width {
            let nearer_end = character == '\t' && display - shown > TAB_WIDTH / 2;
            return if nearer_end { index + 1 } else { index };
        }
        shown += width;
    }
    // Past what is shown: on the "…" of a cut line that is the cut itself,
    // and after it the real end of the line.
    if cut.is_some() && display > shown {
        line.len()
    } else {
        visible_end
    }
}

fn megabytes(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / (1024. * 1024.))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offsets_convert_between_a_line_and_how_it_is_drawn() {
        // "\tab\té" is drawn as "    ab    é".
        let line = "\tab\té";
        assert_eq!(display_text(line).as_ref(), "    ab    é");
        let pairs = [(0, 0), (1, 4), (2, 5), (3, 6), (4, 10), (6, 12)];
        for (source, display) in pairs {
            assert_eq!(display_offset(line, source), display, "source {source}");
            assert_eq!(source_offset(line, display), source, "display {display}");
        }
        // Inside a tab: the nearer side wins.
        assert_eq!(source_offset(line, 1), 0);
        assert_eq!(source_offset(line, 2), 0);
        assert_eq!(source_offset(line, 3), 1);
        // Past the end.
        assert_eq!(source_offset(line, 99), line.len());
    }

    #[test]
    fn offsets_in_a_cut_line_stay_on_character_boundaries() {
        let line = "é".repeat(MAX_LINE_CHARS + 5);
        let cut = MAX_LINE_CHARS * 2;
        let shown = display_text(&line);
        // The end of the line is after the "…".
        assert_eq!(display_offset(&line, line.len()), shown.len());
        assert_eq!(source_offset(&line, shown.len()), line.len());
        // Anything in the hidden part is drawn at the cut.
        assert_eq!(display_offset(&line, cut + 2), cut);
        assert_eq!(source_offset(&line, cut), cut);
        assert_eq!(source_offset(&line, 3), 2);
    }

    #[test]
    fn tabs_are_drawn_as_spaces() {
        assert_eq!(display_text("\tlet x;").as_ref(), "    let x;");
    }

    #[test]
    fn overlong_lines_are_cut() {
        let line = "é".repeat(MAX_LINE_CHARS + 5);
        let shown = display_text(&line);
        assert_eq!(shown.chars().count(), MAX_LINE_CHARS + 1);
        assert!(shown.ends_with('…'));
    }
}
