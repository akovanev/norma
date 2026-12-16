//! The area to the right of the folder tree, showing the file that was
//! clicked: its text with line numbers, or a note saying why it can't be
//! shown.

use std::{ops::Range, path::PathBuf, sync::Arc};

use gpui::{
    AnyElement, App, Bounds, Div, ListHorizontalSizingBehavior, Pixels, Point, SharedString,
    UniformListDecoration, Window, div, prelude::*, px, uniform_list,
};

use crate::{
    document::{Document, MAX_FILE_SIZE, TAB_WIDTH},
    workspace::{display_name, theme},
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

/// `list_id` must change whenever a different document is shown, so the new
/// one starts scrolled to the top.
pub(crate) fn render(file: Option<&OpenFile>, list_id: usize) -> Div {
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
        Content::Text(document) => render_text(document.clone(), list_id),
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

fn render_text(document: Arc<Document>, list_id: usize) -> Div {
    let digits = document.line_count().to_string().len();
    let gutter_width = px(digits as f32 * CHAR_WIDTH + 28.);
    let line_count = document.line_count();
    let widest_line = document.widest_line();

    // The font is set here, not on the list: the list measures its widest
    // row before applying its own text style, and would get the width wrong.
    let area = div()
        .flex_1()
        .min_h_0()
        .font_family(CODE_FONT)
        .text_size(px(FONT_SIZE));
    area.child(
        // Only the lines that are scrolled into view are built.
        uniform_list(("file-lines", list_id), line_count, move |range, _, _| {
            range
                .map(|index| {
                    div()
                        .h(px(LINE_HEIGHT))
                        // Room for the line number, which the gutter draws.
                        .pl(gutter_width)
                        .pr_4()
                        .flex()
                        .items_center()
                        .child(
                            div()
                                .flex_none()
                                .whitespace_nowrap()
                                .child(display_text(document.line(index))),
                        )
                })
                .collect::<Vec<_>>()
        })
        // Make every row as wide as the widest line, and scroll sideways.
        .with_width_from_item(Some(widest_line))
        .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
        .with_decoration(Gutter {
            width: gutter_width,
        })
        .size_full(),
    )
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

/// A line as it is drawn: tabs become spaces and overlong lines are cut.
fn display_text(line: &str) -> SharedString {
    let cut = line
        .char_indices()
        .nth(MAX_LINE_CHARS)
        .map(|(index, _)| index);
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

fn megabytes(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / (1024. * 1024.))
}

#[cfg(test)]
mod tests {
    use super::*;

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
