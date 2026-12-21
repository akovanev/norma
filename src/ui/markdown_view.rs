//! Markdown drawn as a document, for the preview of a file: headings by
//! size, paragraphs with bold, italic, code and links in them, lists,
//! quotes, tables, rules, and blocks of code in the colours of their
//! language.
//!
//! What the text says is read in the model (`model::markdown`), the same
//! reading the assistant's answers have. Here it is first [`prepare`]d,
//! once for each change of the text and off the UI thread: everything
//! that does not depend on the colours in use is worked out then, so that
//! drawing a frame reads nothing again.
//!
//! Its texts are selected with the mouse as the assistant's answers are
//! (`assistant::selection`): each is numbered in the order it is drawn
//! ([`Drawing`]), and [`pieces`] lists them in that order, as they are
//! copied. A diagram and its source are not among them. The assistant
//! still draws its answers its own way (`assistant::markdown`).

use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    ops::Range,
    rc::Rc,
    sync::Arc,
};

use gpui::{
    AnyElement, App, ClipboardItem, Div, FontStyle, FontWeight, HighlightStyle, InteractiveText,
    ObjectFit, RenderImage, SharedString, StrikethroughStyle, StyledImage, StyledText, SvgRenderer,
    UnderlineStyle, Window, div, img, prelude::*, px, relative,
};

use crate::{
    model::{
        markdown::{self, Block, Inline, Span},
        mermaid,
        syntax::{self, Language, TokenKind},
    },
    ui::{
        assistant::selection::{Marker, Piece},
        editor::display::CODE_FONT,
        icons::{self, ICON_SIZE, icon},
        theme::{syntax_color, theme},
        zoom::scaled,
    },
};

/// How wide a tab in quoted code is drawn.
const TAB: &str = "    ";
/// The size of the words of a paragraph.
pub const TEXT_SIZE: f32 = 14.;

/// What is done with a link that is clicked: where it leads, as written.
pub type OnLink = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// What drawing the blocks of one item of a preview needs, and counts as
/// it goes: the ids of what is drawn inside (counting from nothing for
/// each item), the texts drawn so far (each the piece of that number, as
/// [`pieces`] lists them), what a link does, and what marks the
/// selection.
pub struct Drawing<'a> {
    ids: usize,
    pieces: usize,
    on_link: &'a OnLink,
    marker: &'a Marker,
}

impl<'a> Drawing<'a> {
    pub fn new(on_link: &'a OnLink, marker: &'a Marker) -> Self {
        Self {
            ids: 0,
            pieces: 0,
            on_link,
            marker,
        }
    }

    fn next_id(&mut self) -> usize {
        self.ids += 1;
        self.ids
    }

    fn next_piece(&mut self) -> usize {
        self.pieces += 1;
        self.pieces - 1
    }
}

/// Text with the parts of it that are styled.
#[derive(Clone)]
pub struct Words {
    text: SharedString,
    spans: Vec<Span>,
}

/// A block, ready to be drawn.
#[derive(Clone)]
pub enum Shown {
    Heading {
        level: u8,
        words: Words,
    },
    Paragraph(Words),
    Code {
        language: SharedString,
        /// As it is drawn: tabs as blanks.
        text: SharedString,
        /// The coloured pieces, in bytes of `text`.
        tokens: Vec<(Range<usize>, TokenKind)>,
    },
    List {
        ordered: bool,
        start: u64,
        items: Vec<(Option<bool>, Vec<Shown>)>,
    },
    Quote(Vec<Shown>),
    Rule,
    Table {
        head: Vec<Words>,
        rows: Vec<Vec<Words>>,
    },
    /// A block of code in the language `mermaid`, drawn
    /// ([`Diagrams::draw`]).
    Diagram(Diagram),
}

/// A Mermaid diagram as it is shown: the picture, or why there is none
/// and what it says.
#[derive(Clone)]
pub struct Diagram {
    pub source: SharedString,
    pub picture: Result<Picture, SharedString>,
}

/// A diagram made into pixels, and how big it is drawn.
#[derive(Clone)]
pub struct Picture {
    pub image: Arc<RenderImage>,
    pub width: f32,
    pub height: f32,
}

/// The most pixels a diagram is made of. One that would take more (it is
/// made at twice its size, for sharp edges) is made with fewer and drawn
/// as large.
const DIAGRAM_PIXELS: f32 = 8_000_000.;

/// The diagrams of a document, made into pictures off the UI thread:
/// those of the text before that are the same are taken again, not made
/// again, so typing elsewhere in a document costs nothing here. A diagram
/// is made in the colours of the theme in use when it is made.
pub struct Diagrams {
    renderer: SvgRenderer,
    dark: bool,
    before: HashMap<u64, Diagram>,
    now: HashMap<u64, Diagram>,
}

impl Diagrams {
    pub fn new(renderer: SvgRenderer, dark: bool, before: HashMap<u64, Diagram>) -> Self {
        Self {
            renderer,
            dark,
            before,
            now: HashMap::new(),
        }
    }

    /// Puts a diagram in place of each block of Mermaid in `blocks`, those
    /// inside lists and quotes too. Blocking.
    pub fn draw(&mut self, blocks: &mut [Shown]) {
        for block in blocks {
            match block {
                Shown::Code { language, text, .. } if mermaid::is_diagram(language) => {
                    *block = Shown::Diagram(self.diagram(text));
                }
                Shown::List { items, .. } => {
                    for (_, blocks) in items {
                        self.draw(blocks);
                    }
                }
                Shown::Quote(blocks) => self.draw(blocks),
                _ => {}
            }
        }
    }

    fn diagram(&mut self, source: &SharedString) -> Diagram {
        let mut hasher = DefaultHasher::new();
        (source.as_ref(), self.dark).hash(&mut hasher);
        let key = hasher.finish();
        if let Some(diagram) = self.now.get(&key).or_else(|| self.before.get(&key)) {
            let diagram = diagram.clone();
            self.now.insert(key, diagram.clone());
            return diagram;
        }
        let picture = mermaid::svg(source, self.dark).and_then(|drawn| {
            let pixels = drawn.width * drawn.height * 4.;
            let scale = (DIAGRAM_PIXELS / pixels.max(1.)).sqrt().min(1.);
            let image = self
                .renderer
                .render_single_frame(drawn.svg.as_bytes(), scale)
                .map_err(|error| format!("The diagram can't be drawn: {error}"))?;
            Ok(Picture {
                image,
                width: drawn.width,
                height: drawn.height,
            })
        });
        let diagram = Diagram {
            source: source.clone(),
            picture: picture.map_err(SharedString::from),
        };
        self.now.insert(key, diagram.clone());
        diagram
    }

    /// A picture made by `make` of `source` (an SVG file's text) with the
    /// renderer, kept as a diagram is: taken from the text before if that
    /// was the same, whatever the theme (its colours are its own), and
    /// taken out of the windows' store when no longer shown. Blocking.
    pub fn picture(
        &mut self,
        source: &str,
        make: impl FnOnce(&SvgRenderer, &str) -> Result<Picture, String>,
    ) -> Diagram {
        let mut hasher = DefaultHasher::new();
        ("picture", source).hash(&mut hasher);
        let key = hasher.finish();
        if let Some(diagram) = self.now.get(&key).or_else(|| self.before.get(&key)) {
            let diagram = diagram.clone();
            self.now.insert(key, diagram.clone());
            return diagram;
        }
        let diagram = Diagram {
            source: SharedString::default(),
            picture: make(&self.renderer, source).map_err(SharedString::from),
        };
        self.now.insert(key, diagram.clone());
        diagram
    }

    /// The diagrams of the text just drawn, to be given as `before` to the
    /// next; and the pictures of the text before that are no longer
    /// shown, to be taken out of the windows' store
    /// (`App::drop_image`), which would keep them.
    pub fn finish(self) -> (HashMap<u64, Diagram>, Vec<Arc<RenderImage>>) {
        let gone = self
            .before
            .iter()
            .filter(|(key, _)| !self.now.contains_key(key))
            .filter_map(|(_, diagram)| Some(diagram.picture.as_ref().ok()?.image.clone()))
            .collect();
        (self.now, gone)
    }
}

impl Shown {
    /// Its words, without the marks that style them: for tests.
    pub fn plain(&self) -> String {
        match self {
            Shown::Heading { level, words } => {
                format!("{} {}", "#".repeat(*level as usize), words.text)
            }
            Shown::Paragraph(words) => words.text.to_string(),
            Shown::Code { text, .. } => format!("```{text}```"),
            Shown::List { items, .. } => items
                .iter()
                .map(|(_, blocks)| {
                    let blocks: Vec<String> = blocks.iter().map(Shown::plain).collect();
                    format!("- {}", blocks.join(" "))
                })
                .collect::<Vec<_>>()
                .join("\n"),
            Shown::Quote(blocks) => {
                let blocks: Vec<String> = blocks.iter().map(Shown::plain).collect();
                format!("> {}", blocks.join(" "))
            }
            Shown::Rule => "---".to_string(),
            Shown::Diagram(diagram) => match &diagram.picture {
                Ok(picture) => format!("[diagram {}×{}]", picture.width, picture.height),
                Err(problem) => format!("[diagram: {problem}]"),
            },
            Shown::Table { head, rows } => {
                let row = |cells: &[Words]| {
                    cells
                        .iter()
                        .map(|cell| cell.text.to_string())
                        .collect::<Vec<_>>()
                        .join(" | ")
                };
                let mut lines = vec![row(head)];
                lines.extend(rows.iter().map(|cells| row(cells)));
                lines.join("\n")
            }
        }
    }
}

/// Reads `text` as Markdown, ready to be drawn: each block of the top,
/// with what stands for it, to tell a block that changed from one that
/// did not, and the line of the text it starts at (which is not part of
/// what stands for it: a line put in above changes no block). Blocking,
/// for a background thread.
pub fn prepare(text: &str) -> Vec<(Shown, u64, usize)> {
    markdown::parse_with_lines(text)
        .into_iter()
        .map(|(block, line)| {
            let mut hasher = DefaultHasher::new();
            format!("{block:?}").hash(&mut hasher);
            (shown(block), hasher.finish(), line)
        })
        .collect()
}

/// Reads `text` as Markdown, its blocks ready to be drawn one under the
/// other (`render_column`). Blocking.
pub fn prepare_blocks(text: &str) -> Vec<Shown> {
    markdown::parse(text).into_iter().map(shown).collect()
}

fn words(inline: Inline) -> Words {
    Words {
        text: SharedString::from(inline.text),
        spans: inline.spans,
    }
}

fn shown(block: Block) -> Shown {
    match block {
        Block::Heading { level, text } => Shown::Heading {
            level,
            words: words(text),
        },
        Block::Paragraph(text) => Shown::Paragraph(words(text)),
        Block::Code { language, text } => {
            let text = text.replace('\t', TAB);
            let mut tokens = Vec::new();
            if let Some(language) = Language::named(&language) {
                let mut line_start = 0;
                let lines = text.split('\n');
                for (line, line_tokens) in lines.zip(syntax::tokens_of_text(language, &text)) {
                    tokens.extend(line_tokens.into_iter().map(|token| {
                        (
                            line_start + token.range.start..line_start + token.range.end,
                            token.kind,
                        )
                    }));
                    line_start += line.len() + 1;
                }
            }
            Shown::Code {
                language: language.into(),
                text: text.into(),
                tokens,
            }
        }
        Block::List(list) => Shown::List {
            ordered: list.ordered,
            start: list.start,
            items: list
                .items
                .into_iter()
                .map(|item| (item.task, item.blocks.into_iter().map(shown).collect()))
                .collect(),
        },
        Block::Quote(blocks) => Shown::Quote(blocks.into_iter().map(shown).collect()),
        Block::Rule => Shown::Rule,
        Block::Table(table) => Shown::Table {
            head: table.head.into_iter().map(words).collect(),
            rows: table
                .rows
                .into_iter()
                .map(|cells| cells.into_iter().map(words).collect())
                .collect(),
        },
    }
}

/// The texts of `blocks`, one under the other as [`render_column`] draws
/// them, in the order they are drawn and numbered, as they are copied:
/// what is between two of them is a line break, the mark of an item of a
/// list (`- `, `1. `, `- [x] `), of a quote (`> `), or the tab between two
/// cells of a row. The first of them starts with a line left empty, which
/// is what is between two items of a preview.
pub fn pieces(blocks: &[Shown]) -> Vec<Piece> {
    let mut pieces = Vec::new();
    for block in blocks {
        pieces_into(block, "\n\n", "", &mut pieces);
    }
    pieces
}

/// The texts of `block` added to `pieces`; `gap` (the breaks of lines) and
/// then `indent` (what its lines start with) are between it and what is
/// before it. As [`render`] draws them: a diagram has none, nor does the
/// source shown under a diagram that can't be drawn, and a row of a table
/// has as many cells as its head.
fn pieces_into(block: &Shown, gap: &str, indent: &str, pieces: &mut Vec<Piece>) {
    let before = format!("{gap}{indent}");
    match block {
        Shown::Heading { words, .. } | Shown::Paragraph(words) => {
            pieces.push(Piece::new(words.text.clone(), before));
        }
        Shown::Code { text, .. } => pieces.push(Piece::new(text.clone(), before)),
        Shown::Diagram(_) | Shown::Rule => {}
        Shown::List {
            ordered,
            start,
            items,
        } => {
            for (index, (task, blocks)) in items.iter().enumerate() {
                let mark = match (task, ordered) {
                    (Some(true), _) => "- [x] ".to_string(),
                    (Some(false), _) => "- [ ] ".to_string(),
                    (None, true) => format!("{}. ", start + index as u64),
                    (None, false) => "- ".to_string(),
                };
                // Its mark before what it starts with, and the rest of it
                // in line with that.
                let (first, rest) = (format!("{indent}{mark}"), format!("{indent}  "));
                for (at, block) in blocks.iter().enumerate() {
                    match (index, at) {
                        (0, 0) => pieces_into(block, gap, &first, pieces),
                        (_, 0) => pieces_into(block, "\n", &first, pieces),
                        _ => pieces_into(block, "\n", &rest, pieces),
                    }
                }
            }
        }
        Shown::Quote(blocks) => {
            let quoted = format!("{indent}> ");
            for (at, block) in blocks.iter().enumerate() {
                pieces_into(block, if at == 0 { gap } else { "\n" }, &quoted, pieces);
            }
        }
        Shown::Table { head, rows } => {
            // A row to a line, its cells a tab apart.
            for (at, words) in head.iter().enumerate() {
                let before = if at == 0 { before.clone() } else { "\t".into() };
                pieces.push(Piece::cell(words.text.clone(), before));
            }
            for row in rows {
                for (at, words) in row.iter().take(head.len().max(1)).enumerate() {
                    let before = if at == 0 {
                        format!("\n{indent}")
                    } else {
                        "\t".to_string()
                    };
                    pieces.push(Piece::cell(words.text.clone(), before));
                }
            }
        }
    }
}

/// Blocks one under the other. Whatever is drawn inside must be inside an
/// element with an id of its own: the ids given here count up in
/// `drawing`, and so do the texts drawn, which are numbered as [`pieces`]
/// lists them.
pub fn render_column(blocks: &[Shown], drawing: &mut Drawing) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_3()
        .min_w_0()
        .children(blocks.iter().map(|block| render(block, drawing)))
}

/// One block.
pub fn render(block: &Shown, drawing: &mut Drawing) -> AnyElement {
    let theme = theme();
    match block {
        Shown::Heading { level, words } => {
            let size = match level {
                1 => 26.,
                2 => 21.,
                3 => 17.5,
                4 => 15.5,
                _ => TEXT_SIZE,
            };
            div()
                .pt_2()
                .text_size(scaled(size))
                .line_height(relative(1.3))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text)
                // The two largest have a line under them, as on GitHub.
                .when(*level <= 2, |heading| {
                    heading.pb_1().border_b_1().border_color(theme.border)
                })
                .child(text(words, drawing))
                .into_any_element()
        }
        Shown::Paragraph(words) => text(words, drawing),
        Shown::Code {
            language,
            text,
            tokens,
        } => {
            let piece = drawing.next_piece();
            code(language, text, tokens, Some(piece), drawing)
        }
        Shown::Diagram(diagram) => self::diagram(diagram, drawing),
        Shown::List {
            ordered,
            start,
            items,
        } => {
            // As wide as the widest number.
            let digits = (start + items.len() as u64).to_string().len() as f32;
            let marker_width = if *ordered { 10. + 8. * digits } else { 14. };
            div()
                .flex()
                .flex_col()
                .gap_1()
                .children(items.iter().enumerate().map(|(index, (task, blocks))| {
                    let mark = match (task, ordered) {
                        (Some(true), _) => "☑".to_string(),
                        (Some(false), _) => "☐".to_string(),
                        (None, true) => format!("{}.", start + index as u64),
                        (None, false) => "•".to_string(),
                    };
                    div()
                        .flex()
                        .gap_1p5()
                        .child(
                            div()
                                .flex_none()
                                .w(scaled(marker_width))
                                .flex()
                                .justify_end()
                                .text_color(theme.text_muted)
                                .child(mark),
                        )
                        .child(render_column(blocks, drawing).gap_1().flex_1())
                }))
                .into_any_element()
        }
        Shown::Quote(blocks) => div()
            .pl_3()
            .border_l_4()
            .border_color(theme.border)
            .text_color(theme.text_muted)
            .child(render_column(blocks, drawing))
            .into_any_element(),
        Shown::Rule => div()
            .my_1()
            .h(scaled(2.))
            .flex_none()
            .bg(theme.border)
            .into_any_element(),
        Shown::Table { head, rows } => {
            let columns = head.len().max(1) as u16;
            let mut cells = Vec::with_capacity(head.len() * (rows.len() + 1));
            let cell = |words: &Words, heading: bool, drawing: &mut Drawing| {
                div()
                    .min_w_0()
                    .px_2()
                    .py_1()
                    .border_b_1()
                    .border_r_1()
                    .border_color(theme.border)
                    .when(heading, |cell| {
                        cell.bg(theme.code_block).font_weight(FontWeight::BOLD)
                    })
                    .child(text(words, drawing))
            };
            for words in head {
                cells.push(cell(words, true, drawing));
            }
            for row in rows {
                // A row with fewer cells than the head is filled out.
                for at in 0..head.len().max(1) {
                    match row.get(at) {
                        Some(words) => cells.push(cell(words, false, drawing)),
                        None => {
                            cells.push(div().border_b_1().border_r_1().border_color(theme.border))
                        }
                    }
                }
            }
            // Cells wrap at words, so only what cannot wrap (a long word, a
            // wide picture of a name) makes the table wider than the pane,
            // and it then scrolls sideways, by a sideways movement only.
            div()
                .id(("table", drawing.next_id()))
                .flex()
                .overflow_x_scroll()
                .restrict_scroll_to_axis()
                .child(
                    // Grows to the pane, and no narrower than its columns.
                    div()
                        .flex_1()
                        .grid()
                        .grid_cols_min_content(columns)
                        .border_t_1()
                        .border_l_1()
                        .border_color(theme.border)
                        .children(cells),
                )
                .into_any_element()
        }
    }
}

/// A piece of text, the next of the item, with its styles, what is
/// selected of it, and its links to click.
fn text(words: &Words, drawing: &mut Drawing) -> AnyElement {
    let theme = theme();
    let piece = drawing.next_piece();
    let marker = drawing.marker;
    if words.spans.is_empty() {
        return marker
            .plain(piece, &words.text, Vec::new())
            .into_any_element();
    }
    let highlights = words.spans.iter().map(|span| {
        let style = &span.style;
        let link = style.link.is_some();
        (
            span.range.clone(),
            HighlightStyle {
                color: link.then_some(theme.link),
                font_weight: style.bold.then_some(FontWeight::BOLD),
                font_style: style.italic.then_some(FontStyle::Italic),
                background_color: style.code.then_some(theme.code_inline),
                underline: link.then_some(UnderlineStyle {
                    thickness: px(1.),
                    color: Some(theme.link.opacity(0.5)),
                    wavy: false,
                }),
                strikethrough: style.strike.then_some(StrikethroughStyle {
                    thickness: px(1.),
                    color: None,
                }),
                fade_out: None,
            },
        )
    });
    let code = words
        .spans
        .iter()
        .filter(|span| span.style.code)
        .map(|span| (span.range.clone(), SharedString::from(CODE_FONT)));
    let styled = marker
        .text(piece, &words.text, highlights.collect())
        .with_font_family_overrides(code);
    let placed = styled.layout().clone();
    let (ranges, addresses): (Vec<_>, Vec<_>) = words
        .spans
        .iter()
        .filter_map(|span| Some((span.range.clone(), span.style.link.clone()?)))
        .unzip();
    if ranges.is_empty() {
        return marker.spot(piece, placed, styled).into_any_element();
    }
    let on_link = drawing.on_link.clone();
    let linked = InteractiveText::new(("words", drawing.next_id()), styled).on_click(
        ranges,
        move |index, window, cx| {
            if let Some(address) = addresses.get(index) {
                on_link(address, window, cx);
            }
        },
    );
    marker.spot(piece, placed, linked).into_any_element()
}

/// A Mermaid diagram, at its own size (zoomed: larger than the pixels it
/// was made with past 200%) or the width there is, whichever is less;
/// or, when it can't be drawn, why, over its text. Nothing of it is
/// selected.
fn diagram(diagram: &Diagram, drawing: &mut Drawing) -> AnyElement {
    let theme = theme();
    match &diagram.picture {
        Ok(picture) => div()
            .id(("diagram", drawing.next_id()))
            .w_full()
            .flex()
            .justify_center()
            .child(
                img(picture.image.clone())
                    .w(scaled(picture.width))
                    .max_w_full()
                    .h(scaled(picture.height))
                    .object_fit(ObjectFit::Contain),
            )
            .into_any_element(),
        Err(problem) => div()
            .id(("diagram", drawing.next_id()))
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .text_size(scaled(12.))
                    .text_color(theme.warning)
                    .child(problem.clone()),
            )
            .child(code(
                &SharedString::from("mermaid"),
                &diagram.source,
                &[],
                None,
                drawing,
            ))
            .into_any_element(),
    }
}

/// A block of code: what language it is and a button that copies it, over
/// the code itself, which scrolls sideways where its lines are long. The
/// code is the piece `piece` of the item, if it can be selected.
fn code(
    language: &SharedString,
    text: &SharedString,
    tokens: &[(Range<usize>, TokenKind)],
    piece: Option<usize>,
    drawing: &mut Drawing,
) -> AnyElement {
    let theme = theme();
    let highlights: Vec<_> = tokens
        .iter()
        .map(|(range, kind)| {
            (
                range.clone(),
                HighlightStyle {
                    color: Some(syntax_color(*kind)),
                    ..Default::default()
                },
            )
        })
        .collect();
    let copied = text.clone();
    let copy = div()
        .id(("copy-code", drawing.next_id()))
        .w(scaled(20.))
        .h(scaled(20.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_sm()
        .cursor_pointer()
        .hover(|style| style.bg(theme.hover))
        .on_click(move |_, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(copied.to_string()));
        })
        .child(icon(icons::COPY, theme.text_muted).size(scaled(ICON_SIZE)));
    let code_text = match piece {
        Some(piece) => drawing
            .marker
            .plain(piece, text, highlights)
            .into_any_element(),
        None => StyledText::new(text.clone())
            .with_highlights(highlights)
            .into_any_element(),
    };
    div()
        .rounded_md()
        .bg(theme.code_block)
        .border_1()
        .border_color(theme.border)
        .overflow_hidden()
        .child(
            div()
                .h(scaled(24.))
                .pl_3()
                .pr_1()
                .flex()
                .items_center()
                .justify_between()
                .border_b_1()
                .border_color(theme.border)
                .text_size(scaled(11.))
                .text_color(theme.text_muted)
                .child(if language.is_empty() {
                    SharedString::from("code")
                } else {
                    language.clone()
                })
                .child(copy),
        )
        .child(
            div()
                .id(("code", drawing.next_id()))
                // A flex row, the text in a child that is not shrunk: laid
                // out as a block, the text is cut to the width, and there
                // would be nothing to scroll.
                .flex()
                .overflow_x_scroll()
                // Sideways only by a sideways movement: the wheel is the
                // document's.
                .restrict_scroll_to_axis()
                .px_3()
                .py_2()
                .font_family(CODE_FONT)
                .text_size(scaled(12.5))
                .line_height(relative(1.5))
                .whitespace_nowrap()
                .text_color(theme.text)
                .child(div().flex_none().child(code_text)),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(blocks: &[Shown]) {
        for block in blocks {
            match block {
                Shown::Code { text, tokens, .. } => {
                    let mut end = 0;
                    for (range, _) in tokens {
                        assert!(range.start >= end && range.end <= text.len(), "{text}");
                        assert!(text.is_char_boundary(range.start), "{text}");
                        assert!(text.is_char_boundary(range.end), "{text}");
                        end = range.end;
                    }
                }
                Shown::List { items, .. } => items.iter().for_each(|(_, blocks)| check(blocks)),
                Shown::Quote(blocks) => check(blocks),
                _ => {}
            }
        }
    }

    #[test]
    fn every_start_of_a_document_is_prepared() {
        // A file is prepared again at every change while it is
        // previewed: half typed, cut inside a letter's bytes.
        let text = "# Заголовок 😀\n\nТекст **жирный** `код` [ссылка](docs/a.md#b)\n\n\
                    - пункт\n  ```rust\n  fn main() { let ж = \"😀\"; }\n  ```\n\n\
                    | a | б |\n|---|---|\n| 1 | 2 |\n\n> цитата\n\n---\n\n```js\nconst я = `ш ${1}`;\n```\n";
        let ends = text
            .char_indices()
            .map(|(index, _)| index)
            .chain([text.len()]);
        for end in ends {
            let prepared = prepare(&text[..end]);
            let blocks: Vec<Shown> = prepared.into_iter().map(|(block, _, _)| block).collect();
            check(&blocks);
        }
    }

    #[test]
    fn a_block_that_did_not_change_stands_for_the_same() {
        let before = prepare("# A\n\nOne\n\nTwo\n");
        let after = prepare("# A\n\nOne more\n\nTwo\n");
        assert_eq!(before.len(), 3);
        assert_eq!(before[0].1, after[0].1);
        assert_ne!(before[1].1, after[1].1);
        assert_eq!(before[2].1, after[2].1);
        assert_eq!(after[1].0.plain(), "One more");
    }

    #[test]
    fn the_texts_of_a_block_are_listed_in_the_order_they_are_drawn() {
        let text = "# Head\n\nPara **bold**\n\n- one\n- two\n  - nested\n1. first\n\n\
                    > quoted\n> more\n\n| a | b |\n|---|---|\n| 1 | 2 | 3 |\n| 4 |\n\n\
                    ```rust\nfn x() {}\n```\n\n---\n";
        let listed: Vec<Vec<(String, String)>> = prepare(text)
            .into_iter()
            .map(|(block, _, _)| {
                pieces(std::slice::from_ref(&block))
                    .into_iter()
                    .map(|piece| (piece.text.to_string(), piece.before))
                    .collect()
            })
            .collect();
        let expected: Vec<Vec<(&str, &str)>> = vec![
            vec![("Head", "\n\n")],
            vec![("Para bold", "\n\n")],
            vec![("one", "\n\n- "), ("two", "\n- "), ("nested", "\n  - ")],
            vec![("first", "\n\n1. ")],
            vec![("quoted\nmore", "\n\n> ")],
            // A cell past the head's is not drawn, nor listed; a row
            // short of cells is read with empty ones.
            vec![
                ("a", "\n\n"),
                ("b", "\t"),
                ("1", "\n"),
                ("2", "\t"),
                ("4", "\n"),
                ("", "\t"),
            ],
            vec![("fn x() {}", "\n\n")],
            vec![],
        ];
        let expected: Vec<Vec<(String, String)>> = expected
            .into_iter()
            .map(|pieces| {
                pieces
                    .into_iter()
                    .map(|(text, before)| (text.to_string(), before.to_string()))
                    .collect()
            })
            .collect();
        assert_eq!(listed, expected);
        // A diagram is a picture: nothing of it is selected.
        let diagram = Shown::Diagram(Diagram {
            source: "flowchart LR\n A --> B".into(),
            picture: Err("not drawn".into()),
        });
        assert!(pieces(&[diagram]).is_empty());
        // A spec's description is one item: its blocks count on.
        let column = prepare_blocks("One\n\n- two");
        let texts: Vec<String> = pieces(&column)
            .into_iter()
            .map(|piece| format!("{:?}{}", piece.before, piece.text))
            .collect();
        assert_eq!(texts, ["\"\\n\\n\"One", "\"\\n\\n- \"two"]);
    }
}
