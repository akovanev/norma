//! How an answer written in Markdown is drawn: headings, paragraphs with
//! bold, italic, code and links in them, lists, quotes, tables, rules, and
//! blocks of code in the colours of their language.
//!
//! What the text says is read in the model (`model::markdown`). Here it is
//! first [`prepare`]d, once for each change of the text: everything that
//! does not depend on the colours in use is worked out then, so that
//! drawing a frame reads nothing again.
//!
//! Each text drawn is a piece that can be selected (`selection`). They
//! are numbered as the answer is prepared, in the order they are drawn,
//! and kept apart as they are copied: so what is selected can be told
//! and copied without drawing anything.

use std::ops::Range;

use gpui::{
    AnyElement, ClickEvent, ClipboardItem, Context, Div, FontStyle, FontWeight, HighlightStyle,
    InteractiveText, SharedString, StrikethroughStyle, UnderlineStyle, div, prelude::*, px,
    relative,
};

use super::{
    AssistantPanel,
    selection::{Marker, Piece},
};
use crate::{
    model::{
        code_link::{self, Target},
        markdown::{self, Block, Inline, Span},
        syntax::{self, Language, TokenKind},
    },
    ui::{
        editor::display::CODE_FONT,
        icons::{self, ICON_SIZE, icon},
        theme::{syntax_color, theme},
        zoom::scaled,
    },
};

/// How wide a tab in quoted code is drawn.
const TAB: &str = "    ";

/// An answer, ready to be drawn.
pub(super) struct Prepared {
    blocks: Vec<Shown>,
    /// Every text of it, in the order they are drawn, as they are copied.
    pieces: Vec<Piece>,
}

/// Where a part of an answer leads when it is clicked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Link {
    /// The address of a Markdown link: on the web, or a file.
    Address(String),
    /// Code that names a place in the code: a file, a line, a name.
    Code(Target),
}

/// Text with the parts of it that are styled.
struct Words {
    text: SharedString,
    spans: Vec<Span>,
    /// The parts of it that are links, in order: Markdown's, and code that
    /// looks like a place in the code (told from its text alone).
    links: Vec<(Range<usize>, Link)>,
    /// Which of the answer's pieces of text it is.
    piece: usize,
}

enum Shown {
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
        /// Which of the answer's pieces of text it is.
        piece: usize,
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
}

/// Reads `text` as Markdown, ready to be drawn.
pub(super) fn prepare(text: &str) -> Prepared {
    let mut pieces = Vec::new();
    let blocks = markdown::parse(text)
        .into_iter()
        .map(|block| shown(block, "\n\n", "", &mut pieces))
        .collect();
    Prepared { blocks, pieces }
}

/// A text of the answer, which is its next piece: `before` is between it
/// and the one before it when they are copied.
fn words(inline: Inline, before: String, pieces: &mut Vec<Piece>) -> Words {
    // The file named last, which a name after it is looked for in first:
    // "`src/a.rs`, in `draw`".
    let mut file: Option<String> = None;
    let links = inline
        .spans
        .iter()
        .filter_map(|span| {
            let link = match &span.style.link {
                Some(address) => {
                    if let Some(Target::File { path, .. }) = code_link::of_address(address) {
                        file = Some(path);
                    }
                    Link::Address(address.clone())
                }
                None if span.style.code => {
                    let mut target = code_link::of_code(inline.text.get(span.range.clone())?)?;
                    match &mut target {
                        Target::File { path, .. } => file = Some(path.clone()),
                        Target::Name { near, .. } => *near = file.clone(),
                    }
                    Link::Code(target)
                }
                None => return None,
            };
            Some((span.range.clone(), link))
        })
        .collect();
    let text = SharedString::from(inline.text);
    pieces.push(Piece::new(text.clone(), before));
    Words {
        text,
        spans: inline.spans,
        links,
        piece: pieces.len() - 1,
    }
}

/// `block` as it is drawn. Its texts are added to `pieces`; when they are
/// copied, `gap` (the breaks of lines) and then `indent` (what its lines
/// start with: the mark of an item of a list, of a quote) are between the
/// block and what is before it.
fn shown(block: Block, gap: &str, indent: &str, pieces: &mut Vec<Piece>) -> Shown {
    let before = format!("{gap}{indent}");
    match block {
        Block::Heading { level, text } => Shown::Heading {
            level,
            words: words(text, before, pieces),
        },
        Block::Paragraph(text) => Shown::Paragraph(words(text, before, pieces)),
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
            let text = SharedString::from(text);
            pieces.push(Piece::new(text.clone(), before));
            Shown::Code {
                language: language.into(),
                text,
                tokens,
                piece: pieces.len() - 1,
            }
        }
        Block::List(list) => {
            let (ordered, start) = (list.ordered, list.start);
            let items = list.items.into_iter().enumerate().map(|(index, item)| {
                let mark = match (item.task, ordered) {
                    (Some(true), _) => "- [x] ".to_string(),
                    (Some(false), _) => "- [ ] ".to_string(),
                    (None, true) => format!("{}. ", start + index as u64),
                    (None, false) => "- ".to_string(),
                };
                // Its mark before what it starts with, and the rest of
                // it in line with that.
                let (first, rest) = (format!("{indent}{mark}"), format!("{indent}  "));
                let blocks =
                    item.blocks
                        .into_iter()
                        .enumerate()
                        .map(|(at, block)| match (index, at) {
                            (0, 0) => shown(block, gap, &first, pieces),
                            (_, 0) => shown(block, "\n", &first, pieces),
                            _ => shown(block, "\n", &rest, pieces),
                        });
                (item.task, blocks.collect())
            });
            Shown::List {
                ordered,
                start,
                items: items.collect(),
            }
        }
        Block::Quote(blocks) => {
            let quoted = format!("{indent}> ");
            let blocks = blocks
                .into_iter()
                .enumerate()
                .map(|(at, block)| shown(block, if at == 0 { gap } else { "\n" }, &quoted, pieces));
            Shown::Quote(blocks.collect())
        }
        Block::Rule => Shown::Rule,
        Block::Table(table) => {
            // A row to a line, its cells a tab apart.
            let mut row = |cells: Vec<Inline>, before: String| -> Vec<Words> {
                cells
                    .into_iter()
                    .enumerate()
                    .map(|(at, cell)| {
                        let before = if at == 0 {
                            before.clone()
                        } else {
                            "\t".to_string()
                        };
                        words(cell, before, pieces)
                    })
                    .collect()
            };
            let head = row(table.head, before);
            let rows = table
                .rows
                .into_iter()
                .map(|cells| row(cells, format!("\n{indent}")))
                .collect();
            Shown::Table { head, rows }
        }
    }
}

impl Prepared {
    /// The blocks, one under the other. Whatever is drawn inside must be
    /// inside an element with an id of its own: the ids given here count
    /// from nothing each time. `marker` marks what is selected.
    pub(super) fn render(&self, marker: &Marker, cx: &mut Context<AssistantPanel>) -> Div {
        let mut ids = 0;
        column(&self.blocks, &mut ids, marker, cx)
    }

    /// Its texts, in the order they are drawn, as they are copied.
    pub(super) fn pieces(&self) -> &[Piece] {
        &self.pieces
    }
}

fn column(
    blocks: &[Shown],
    ids: &mut usize,
    marker: &Marker,
    cx: &mut Context<AssistantPanel>,
) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .min_w_0()
        .children(blocks.iter().map(|block| render(block, ids, marker, cx)))
}

fn next(ids: &mut usize) -> usize {
    *ids += 1;
    *ids
}

fn render(
    block: &Shown,
    ids: &mut usize,
    marker: &Marker,
    cx: &mut Context<AssistantPanel>,
) -> AnyElement {
    let theme = theme();
    match block {
        Shown::Heading { level, words } => {
            let size = match level {
                1 => 18.,
                2 => 16.,
                3 => 14.5,
                _ => 13.,
            };
            div()
                .pt_1()
                .text_size(scaled(size))
                .font_weight(FontWeight::BOLD)
                .child(text(words, ids, marker, cx))
                .into_any_element()
        }
        Shown::Paragraph(words) => text(words, ids, marker, cx),
        Shown::Code {
            language,
            text,
            tokens,
            piece,
        } => code(language, text, tokens, *piece, ids, marker, cx),
        Shown::List {
            ordered,
            start,
            items,
        } => {
            // As wide as the widest number.
            let digits = (start + items.len() as u64).to_string().len() as f32;
            let marker_width = if *ordered { 8. + 7. * digits } else { 12. };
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
                        .child(column(blocks, ids, marker, cx).flex_1())
                }))
                .into_any_element()
        }
        Shown::Quote(blocks) => div()
            .pl_3()
            .border_l_2()
            .border_color(theme.border)
            .text_color(theme.text_muted)
            .child(column(blocks, ids, marker, cx))
            .into_any_element(),
        Shown::Rule => div()
            .my_1()
            .h(scaled(1.))
            .flex_none()
            .bg(theme.border)
            .into_any_element(),
        Shown::Table { head, rows } => {
            let columns = head.len().max(1) as u16;
            let cell = |words: &Words, heading: bool, ids: &mut usize, cx: &mut Context<_>| {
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
                    .child(text(words, ids, marker, cx))
            };
            let mut cells = Vec::with_capacity(head.len() * (rows.len() + 1));
            for words in head {
                cells.push(cell(words, true, ids, cx));
            }
            for row in rows {
                for words in row {
                    cells.push(cell(words, false, ids, cx));
                }
            }
            // As wide as its columns need and no narrower than the answer;
            // wider than that it moves sideways, by a sideways movement only.
            div()
                .id(("table", next(ids)))
                .flex()
                .overflow_x_scroll()
                .restrict_scroll_to_axis()
                .child(
                    div()
                        .flex_1()
                        .grid()
                        .grid_cols_min_content(columns)
                        .border_t_1()
                        .border_l_1()
                        .border_color(theme.border)
                        .rounded_sm()
                        .children(cells),
                )
                .into_any_element()
        }
    }
}

/// A piece of text, with its styles, and its links to click.
fn text(
    words: &Words,
    ids: &mut usize,
    marker: &Marker,
    cx: &mut Context<AssistantPanel>,
) -> AnyElement {
    let theme = theme();
    if words.spans.is_empty() {
        return marker
            .plain(words.piece, &words.text, Vec::new())
            .into_any_element();
    }
    let highlights = words.spans.iter().map(|span| {
        let style = &span.style;
        let link = words.links.iter().any(|(range, _)| *range == span.range);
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
        .text(words.piece, &words.text, highlights.collect())
        .with_font_family_overrides(code);
    if words.links.is_empty() {
        let placed = styled.layout().clone();
        return marker.spot(words.piece, placed, styled).into_any_element();
    }
    let panel = cx.weak_entity();
    let (ranges, links): (Vec<_>, Vec<_>) = words.links.iter().cloned().unzip();
    let placed = styled.layout().clone();
    let linked =
        InteractiveText::new(("words", next(ids)), styled).on_click(ranges, move |index, _, cx| {
            let Some(link) = links.get(index) else {
                return;
            };
            panel.update(cx, |panel, cx| panel.follow(link, cx)).ok();
        });
    marker.spot(words.piece, placed, linked).into_any_element()
}

/// A block of code: what language it is and a button that copies it, over
/// the code itself, which scrolls sideways where its lines are long.
fn code(
    language: &SharedString,
    text: &SharedString,
    tokens: &[(Range<usize>, TokenKind)],
    piece: usize,
    ids: &mut usize,
    marker: &Marker,
    cx: &mut Context<AssistantPanel>,
) -> AnyElement {
    let theme = theme();
    let highlights = tokens.iter().map(|(range, kind)| {
        (
            range.clone(),
            HighlightStyle {
                color: Some(syntax_color(*kind)),
                ..Default::default()
            },
        )
    });
    let copied = text.clone();
    let copy = div()
        .id(("copy-code", next(ids)))
        .w(scaled(20.))
        .h(scaled(20.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_sm()
        .cursor_pointer()
        .hover(|style| style.bg(theme.hover))
        .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(copied.to_string()));
        }))
        .child(icon(icons::COPY, theme.text_muted).size(scaled(ICON_SIZE)));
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
                .id(("code", next(ids)))
                // A flex row, the text in a child that is not shrunk: laid
                // out as a block, the text is cut to the width and there
                // would be nothing to scroll.
                .flex()
                .overflow_x_scroll()
                // Sideways only by a sideways movement: the wheel is the
                // conversation's.
                .restrict_scroll_to_axis()
                .px_3()
                .py_2()
                .font_family(CODE_FONT)
                .text_size(scaled(12.))
                .line_height(relative(1.5))
                .whitespace_nowrap()
                .text_color(theme.text)
                .child(
                    div()
                        .flex_none()
                        .child(marker.plain(piece, text, highlights.collect())),
                ),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Checks the coloured pieces of every block of code: in order,
    /// inside the code, cut between characters, as the text element
    /// insists.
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
    fn code_cut_anywhere_is_still_coloured_inside_itself() {
        // An answer is prepared again each time more of it has come: in
        // the middle of a string, a comment, a letter's worth of bytes.
        let code = [
            (
                "python",
                "def привет(имя: str) -> str:\n\t\"\"\"Док 😀\n\tстрока\"\"\"\n\treturn f\"{имя} 日本\"  # коммент\n",
            ),
            (
                "js",
                "const ж = `шаблон ${имя} 😀\nвторая`; /* блок\nкоммент */ let r = /а+/g;\n",
            ),
            (
                "ts",
                "interface Форма { readonly имя: string; } // 日本語\n",
            ),
            (
                "json",
                "{ \"ключ 😀\": [1.5e3, null, \"значение\"], // нет\n}\n",
            ),
            (
                "html",
                "<p class=\"а\" data-x='é'>Текст &amp; 😀<!-- ком\nмент --></p>\n<script>let ж = 'я';</script>\n",
            ),
            (
                "md",
                "# Заголовок 😀\n*курсив* **жирный** `код` [ссылка](http://а.рф)\n",
            ),
            (
                "rust",
                "fn main() { let ж = r#\"сырая \"строка\" 😀\nдальше\"#; /* вложенный /* ком */ */ let c = 'é'; }\n",
            ),
            (
                "c#",
                "var текст = @\"дословная \"\"строка\"\" 😀\nдальше\"; // ком\n",
            ),
            ("go", "s := `сырая 😀\nстрока`; r := 'é' // ком\n"),
            ("cobol", "НЕИЗВЕСТНЫЙ ЯЗЫК 😀\n"),
        ];
        // Each by itself, and then again in an item of a list, where the
        // lines that are not indented cut it short: nonsense, as a text
        // still being written may be.
        let mut clean = String::from("Перед кодом 😀\n\n");
        let mut text = String::new();
        for (language, code) in code {
            clean.push_str(&format!("```{language}\n{code}```\n\n"));
            text.push_str(&format!("- пункт\n  ```{language}\n  {code}  ```\n\n"));
        }
        let text = format!("{clean}{text}");
        let ends = text
            .char_indices()
            .map(|(index, _)| index)
            .chain([text.len()]);
        for end in ends {
            check(&prepare(&text[..end]).blocks);
        }
        let whole = prepare(&clean);
        let coloured = whole
            .blocks
            .iter()
            .filter(|block| matches!(block, Shown::Code { tokens, .. } if !tokens.is_empty()))
            .count();
        assert_eq!(coloured, 9);
    }

    /// The links of every text of the answer, in order.
    fn links_of(blocks: &[Shown], out: &mut Vec<(String, Link)>) {
        fn add(words: &Words, out: &mut Vec<(String, Link)>) {
            for (range, link) in &words.links {
                assert!(words.text.is_char_boundary(range.start), "{}", words.text);
                assert!(words.text.is_char_boundary(range.end), "{}", words.text);
                out.push((words.text[range.clone()].to_string(), link.clone()));
            }
        }
        for block in blocks {
            match block {
                Shown::Heading { words, .. } | Shown::Paragraph(words) => add(words, out),
                Shown::Table { head, rows } => head
                    .iter()
                    .chain(rows.iter().flatten())
                    .for_each(|words| add(words, out)),
                Shown::List { items, .. } => {
                    items.iter().for_each(|(_, blocks)| links_of(blocks, out))
                }
                Shown::Quote(blocks) => links_of(blocks, out),
                Shown::Code { .. } | Shown::Rule => {}
            }
        }
    }

    #[test]
    fn code_that_names_a_place_is_a_link_however_much_has_come() {
        let text = "См. `src/файл.rs:3` и `Тип::метод()`, не `true` и не `a b`; \
                    [там](docs/😀.md#L2).\n\n- `parse_line()`\n\n| `View.draw` |\n|---|\n| x |\n";
        let ends = text.char_indices().map(|(at, _)| at).chain([text.len()]);
        for end in ends {
            links_of(&prepare(&text[..end]).blocks, &mut Vec::new());
        }
        let mut links = Vec::new();
        links_of(&prepare(text).blocks, &mut links);
        let texts: Vec<&str> = links.iter().map(|(text, _)| text.as_str()).collect();
        assert_eq!(
            texts,
            [
                "src/файл.rs:3",
                "Тип::метод()",
                "там",
                "parse_line()",
                "View.draw"
            ]
        );
        assert_eq!(links[2].1, Link::Address("docs/😀.md#L2".to_string()));
        assert!(matches!(
            &links[0].1,
            Link::Code(Target::File { line: Some(3), .. })
        ));
        // A name is looked for first in the file named before it in the
        // same text, and the one in another text in none.
        assert!(matches!(
            &links[1].1,
            Link::Code(Target::Name { near: Some(near), .. }) if near == "src/файл.rs"
        ));
        assert!(matches!(
            &links[3].1,
            Link::Code(Target::Name { near: None, .. })
        ));
        // The texts are what they were: only where they lead is added.
        assert_eq!(prepare(text).pieces().len(), 4);
    }

    #[test]
    fn code_is_coloured_by_its_language_with_tabs_as_blanks() {
        let prepared =
            prepare("```rust\nfn main() {\n\tlet a = 1; // one\n}\n```\n\n```\nplain\n```");
        let [
            Shown::Code {
                language,
                text,
                tokens,
                ..
            },
            Shown::Code { tokens: none, .. },
        ] = prepared.blocks.as_slice()
        else {
            panic!("two blocks of code");
        };
        assert_eq!(language.as_ref(), "rust");
        assert_eq!(text.as_ref(), "fn main() {\n    let a = 1; // one\n}");
        let piece = |kind: TokenKind| {
            let (range, _) = tokens.iter().find(|(_, found)| *found == kind).unwrap();
            &text[range.clone()]
        };
        assert_eq!(piece(TokenKind::Keyword), "fn");
        assert_eq!(piece(TokenKind::Comment), "// one");
        // In order and inside the text, as the text element wants them.
        let mut end = 0;
        for (range, _) in tokens {
            assert!(range.start >= end && range.end <= text.len());
            assert!(text.is_char_boundary(range.start) && text.is_char_boundary(range.end));
            end = range.end;
        }
        // A language that is not known has no colours.
        assert!(none.is_empty());
    }
}
