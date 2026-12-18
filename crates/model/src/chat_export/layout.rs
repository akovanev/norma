//! A conversation laid out on the pages of a PDF: every block made into
//! lines no wider than the page, the lines put on pages one under
//! another, and each page drawn.

use std::fmt::Write as _;

use super::{
    Turn,
    file::{Doc, address_string, num, text_string},
    fonts::{Faces, Fonts, Slot, unseen},
};
use crate::markdown::{self, Block, Inline, List, Style, Table};

// A4, in points.
const PAGE_WIDTH: f32 = 595.28;
const PAGE_HEIGHT: f32 = 841.89;
const LEFT: f32 = 56.;
const RIGHT: f32 = PAGE_WIDTH - 56.;
const TOP: f32 = PAGE_HEIGHT - 56.;
const BOTTOM: f32 = 64.;
/// Where the number of a page stands.
const FOOT: f32 = 34.;

const BODY: f32 = 10.5;
const CODE: f32 = 9.;
/// A line is this many times as tall as its letters.
const LEAD: f32 = 1.45;
/// The sizes of the six headings.
const HEADINGS: [f32; 6] = [17., 14.5, 12.5, 11.5, 10.5, 10.5];
/// No text is set narrower than this, however deep it is inside lists
/// and quotes: it runs over the edge instead.
const NARROWEST: f32 = 72.;
/// Lists and quotes inside one another are laid out this deep.
const DEEPEST: usize = 24;

/// Red, green and blue, each from 0 to 1. A PDF is paper: these are not
/// the colours of the window.
type Color = (f32, f32, f32);
const TEXT: Color = (0.11, 0.12, 0.14);
const MUTED: Color = (0.42, 0.44, 0.48);
const LINK: Color = (0.04, 0.34, 0.74);
const ACCENT: Color = (0.22, 0.45, 0.85);
const SHADE: Color = (0.945, 0.95, 0.958);
const RULE: Color = (0.80, 0.81, 0.84);

/// How a letter is drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Look {
    slot: Slot,
    size: f32,
    color: Color,
    strike: bool,
    /// Code in a line of text: on a tint.
    shade: bool,
    /// Which of the addresses it leads to.
    link: Option<usize>,
}

impl Look {
    fn new(slot: Slot, size: f32, color: Color) -> Self {
        Self {
            slot,
            size,
            color,
            strike: false,
            shade: false,
            link: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Letter,
    Space,
    /// The line ends here.
    Break,
}

/// A letter measured.
#[derive(Debug, Clone, Copy)]
struct Glyph {
    face: usize,
    code: u16,
    width: f32,
    look: Look,
    kind: Kind,
}

/// Letters of one face and look, side by side.
struct Run {
    x: f32,
    face: usize,
    codes: Vec<u16>,
    width: f32,
    look: Look,
}

/// A row of a page: text, or what is drawn in its place, or nothing.
#[derive(Default)]
struct Line {
    height: f32,
    /// The size its letters stand on the line at.
    size: f32,
    runs: Vec<Run>,
    /// A tint behind it, from one side to the other.
    fill: Option<(f32, f32)>,
    /// Lines down its side: a quote's, or the user's.
    bars: Vec<(f32, Color)>,
    /// A line across its middle.
    rule: Option<(f32, f32)>,
    /// A line along its bottom.
    under: Option<(f32, f32, Color)>,
    /// Never the last of a page: a heading.
    keep: bool,
    /// Only room, left out at the top of a page.
    gap: bool,
}

/// Where blocks are laid: between which sides, with which lines down
/// their side.
#[derive(Clone)]
struct Place {
    left: f32,
    right: f32,
    bars: Vec<(f32, Color)>,
    depth: usize,
}

impl Place {
    fn width(&self) -> f32 {
        (self.right - self.left).max(NARROWEST)
    }

    fn inside(&self, indent: f32) -> Self {
        Self {
            left: self.left + indent,
            depth: self.depth + 1,
            ..self.clone()
        }
    }
}

struct Layout<'a> {
    faces: Faces<'a>,
    lines: Vec<Line>,
    /// The addresses the links lead to.
    links: Vec<String>,
}

/// The PDF of a conversation; with `pack`, its streams packed.
pub(super) fn document(title: &str, turns: &[Turn], fonts: &Fonts, pack: bool) -> Vec<u8> {
    let mut layout = Layout {
        faces: Faces::new(fonts),
        lines: Vec::new(),
        links: Vec::new(),
    };
    let page = Place {
        left: LEFT,
        right: RIGHT,
        bars: Vec::new(),
        depth: 0,
    };
    layout.title(title, &page);
    for turn in turns {
        layout.turn(turn, &page);
    }
    let pages = layout.pages();
    let drawn: Vec<(String, Vec<Area>)> = (0..pages.len())
        .map(|at| layout.draw(&pages[at], at + 1))
        .collect();

    let mut doc = Doc::new(pack);
    let (root, tree, info, resources) =
        (doc.reserve(), doc.reserve(), doc.reserve(), doc.reserve());
    let mut kids = String::new();
    for (content, areas) in &drawn {
        let (page, stream) = (doc.reserve(), doc.reserve());
        let _ = write!(kids, "{page} 0 R ");
        let mut links = String::new();
        for area in areas {
            let Some(address) = layout.links.get(area.link) else {
                continue;
            };
            let _ = write!(
                links,
                "<< /Type /Annot /Subtype /Link /Rect [{} {} {} {}] /Border [0 0 0] \
                 /A << /S /URI /URI {} >> >> ",
                num(area.left),
                num(area.bottom),
                num(area.right),
                num(area.top),
                address_string(address),
            );
        }
        doc.set(
            page,
            &format!(
                "<< /Type /Page /Parent {tree} 0 R /MediaBox [0 0 {} {}] \
                 /Resources {resources} 0 R /Contents {stream} 0 R /Annots [{links}] >>",
                num(PAGE_WIDTH),
                num(PAGE_HEIGHT),
            ),
        );
        doc.set_stream(stream, "", content.as_bytes());
    }
    let mut fonts = String::new();
    for (face, id) in layout.faces.write(&mut doc) {
        let _ = write!(fonts, "/F{face} {id} 0 R ");
    }
    doc.set(resources, &format!("<< /Font << {fonts}>> >>"));
    doc.set(root, &format!("<< /Type /Catalog /Pages {tree} 0 R >>"));
    doc.set(
        tree,
        &format!("<< /Type /Pages /Kids [{kids}] /Count {} >>", drawn.len()),
    );
    doc.set(
        info,
        &format!(
            "<< /Title {} /Producer {} >>",
            text_string(title),
            text_string("Orion")
        ),
    );
    doc.finish(root, info)
}

/// A place on a page that leads to an address when clicked.
struct Area {
    left: f32,
    bottom: f32,
    right: f32,
    top: f32,
    link: usize,
}

impl Layout<'_> {
    /// The letters of `text` in `look`, measured, after `out`.
    fn glyphs(&mut self, text: &str, look: Look, out: &mut Vec<Glyph>) {
        for ch in text.chars() {
            let (ch, kind, times) = match ch {
                '\n' => (' ', Kind::Break, 1),
                '\t' => (' ', Kind::Space, 4),
                // A space that does not part words is still that wide.
                ' ' | '\u{A0}' => (' ', Kind::Space, 1),
                ch if unseen(ch) => continue,
                ch if ch.is_whitespace() => (' ', Kind::Space, 1),
                ch => (ch, Kind::Letter, 1),
            };
            let found = self.faces.glyph(look.slot, ch);
            for _ in 0..times {
                out.push(Glyph {
                    face: found.face,
                    code: found.code,
                    width: if kind == Kind::Break {
                        0.
                    } else {
                        found.width * look.size
                    },
                    look,
                    kind,
                });
            }
        }
    }

    /// The letters of a styled text, which is in `base` where nothing
    /// else is said.
    fn inline(&mut self, inline: &Inline, base: Look) -> Vec<Glyph> {
        let mut out = Vec::new();
        let text = inline.text.as_str();
        let mut at = 0;
        for span in &inline.spans {
            // Only what is in the text, in order, between letters.
            let (from, to) = (span.range.start, span.range.end.min(text.len()));
            if from < at || to <= from {
                continue;
            }
            let (Some(before), Some(styled)) = (text.get(at..from), text.get(from..to)) else {
                continue;
            };
            self.glyphs(before, base, &mut out);
            let look = self.styled(base, &span.style);
            self.glyphs(styled, look, &mut out);
            at = to;
        }
        if let Some(rest) = text.get(at..) {
            self.glyphs(rest, base, &mut out);
        }
        out
    }

    fn styled(&mut self, base: Look, style: &Style) -> Look {
        let mut look = base;
        look.slot = base.slot.with(style.bold, style.italic);
        if style.code {
            look.slot = Slot::Mono.with(style.bold || base.slot == Slot::Bold, false);
            look.size = base.size * 0.9;
            look.shade = true;
        }
        look.strike = style.strike;
        // Only what a reader of the PDF can open from anywhere.
        if let Some(address) = &style.link {
            look.color = LINK;
            let known = ["http://", "https://", "mailto:"];
            if known.iter().any(|start| address.starts_with(start)) {
                look.link = Some(self.links.len());
                self.links.push(address.clone());
            }
        }
        look
    }

    /// Text lines of `glyphs` in `place`, starting `indent` in from its
    /// left; each is made ready by `finish`.
    fn rows(
        &mut self,
        glyphs: &[Glyph],
        place: &Place,
        indent: f32,
        size: f32,
        pre: bool,
        finish: impl Fn(&mut Line),
    ) {
        let width = (place.width() - indent).max(NARROWEST);
        for row in wrap(glyphs, width, pre) {
            let mut line = Line {
                height: size * LEAD,
                size,
                runs: runs(&row, place.left + indent),
                bars: place.bars.clone(),
                ..Line::default()
            };
            finish(&mut line);
            self.lines.push(line);
        }
    }

    fn gap(&mut self, height: f32, place: &Place) {
        self.lines.push(Line {
            height,
            gap: true,
            bars: place.bars.clone(),
            ..Line::default()
        });
    }

    fn title(&mut self, title: &str, place: &Place) {
        let look = Look::new(Slot::Bold, 19., TEXT);
        let mut glyphs = Vec::new();
        // One line's worth, however it was written.
        let title: String = title
            .chars()
            .map(|ch| if ch.is_control() { ' ' } else { ch })
            .collect();
        self.glyphs(&title, look, &mut glyphs);
        self.rows(&glyphs, place, 0., look.size, false, |line| {
            line.keep = true
        });
        self.lines.push(Line {
            height: 10.,
            under: Some((place.left, place.right, RULE)),
            keep: true,
            ..Line::default()
        });
    }

    fn turn(&mut self, turn: &Turn, page: &Place) {
        self.gap(16., page);
        let mut place = page.clone();
        let (color, indent) = if turn.mine {
            // What the user said has a line down its side.
            place.bars.push((page.left, ACCENT));
            (ACCENT, 11.)
        } else {
            (MUTED, 0.)
        };
        let look = Look::new(Slot::Bold, 8.5, color);
        let mut label = Vec::new();
        self.glyphs(&turn.label().to_uppercase(), look, &mut label);
        self.rows(&label, &place, indent, look.size, false, |line| {
            line.keep = true
        });
        self.gap(3., &place);
        let text = turn.text.trim_matches('\n');
        if turn.mine {
            // As it was typed: its lines and its spaces.
            let mut glyphs = Vec::new();
            self.glyphs(text, Look::new(Slot::Regular, BODY, TEXT), &mut glyphs);
            self.rows(&glyphs, &place, indent, BODY, true, |_| {});
        } else {
            self.blocks(&markdown::parse(text), &place, 7.);
        }
    }

    /// Blocks one under another, `apart` from each other.
    fn blocks(&mut self, blocks: &[Block], place: &Place, apart: f32) {
        if place.depth > DEEPEST {
            return;
        }
        for (index, block) in blocks.iter().enumerate() {
            if index > 0 {
                let more = if matches!(block, Block::Heading { .. }) {
                    5.
                } else {
                    0.
                };
                self.gap(apart + more, place);
            }
            self.block(block, place);
        }
    }

    fn block(&mut self, block: &Block, place: &Place) {
        match block {
            Block::Heading { level, text } => {
                let size = HEADINGS[usize::from(level.saturating_sub(1)).min(5)];
                let glyphs = self.inline(text, Look::new(Slot::Bold, size, TEXT));
                self.rows(&glyphs, place, 0., size, false, |line| line.keep = true);
            }
            Block::Paragraph(text) => {
                let glyphs = self.inline(text, Look::new(Slot::Regular, BODY, TEXT));
                self.rows(&glyphs, place, 0., BODY, false, |_| {});
            }
            Block::Code { text, .. } => {
                let sides = (place.left, place.left + place.width());
                let pad = |lines: &mut Vec<Line>| {
                    lines.push(Line {
                        height: 5.,
                        fill: Some(sides),
                        bars: place.bars.clone(),
                        ..Line::default()
                    })
                };
                let mut glyphs = Vec::new();
                let text = text.strip_suffix('\n').unwrap_or(text);
                self.glyphs(text, Look::new(Slot::Mono, CODE, TEXT), &mut glyphs);
                pad(&mut self.lines);
                self.rows(&glyphs, place, 8., CODE, true, |line| {
                    line.fill = Some(sides);
                    // The tint takes the room that the text ends short of.
                    line.height = CODE * 1.4;
                });
                pad(&mut self.lines);
            }
            Block::List(list) => self.list(list, place),
            Block::Quote(blocks) => {
                let mut inside = place.inside(12.);
                inside.bars.push((place.left + 2., RULE));
                let from = self.lines.len();
                self.blocks(blocks, &inside, 5.);
                if self.lines.len() == from {
                    self.gap(BODY * LEAD, &inside);
                }
            }
            Block::Rule => self.lines.push(Line {
                height: 9.,
                rule: Some((place.left, place.left + place.width())),
                bars: place.bars.clone(),
                ..Line::default()
            }),
            Block::Table(table) => self.table(table, place),
        }
    }

    fn list(&mut self, list: &List, place: &Place) {
        let look = Look::new(Slot::Regular, BODY, TEXT);
        let marks: Vec<Vec<Glyph>> = list
            .items
            .iter()
            .enumerate()
            .map(|(index, item)| {
                let mark = match item.task {
                    Some(true) => "[x]".to_string(),
                    Some(false) => "[ ]".to_string(),
                    None if list.ordered => {
                        format!("{}.", list.start.saturating_add(index as u64))
                    }
                    None => "•".to_string(),
                };
                let mut glyphs = Vec::new();
                self.glyphs(&mark, look, &mut glyphs);
                glyphs
            })
            .collect();
        let widest = marks
            .iter()
            .map(|mark| mark.iter().map(|glyph| glyph.width).sum::<f32>())
            .fold(0., f32::max);
        let inside = place.inside((widest + 6.).max(14.));
        for (index, (item, mark)) in list.items.iter().zip(marks).enumerate() {
            if index > 0 {
                self.gap(2.5, place);
            }
            let from = self.lines.len();
            self.blocks(&item.blocks, &inside, 4.);
            // The mark stands on the first line of text, or on one of
            // its own.
            let first = self.lines[from..].iter().position(|line| line.size > 0.);
            let at = match first {
                Some(first) => from + first,
                None => {
                    self.lines.push(Line {
                        height: BODY * LEAD,
                        size: BODY,
                        bars: place.bars.clone(),
                        ..Line::default()
                    });
                    self.lines.len() - 1
                }
            };
            if let Some(line) = self.lines.get_mut(at) {
                // In front, as it is read.
                line.runs.splice(0..0, runs(&mark, place.left));
            }
        }
    }

    fn table(&mut self, table: &Table, place: &Place) {
        let columns = table
            .rows
            .iter()
            .map(Vec::len)
            .chain([table.head.len()])
            .max()
            .unwrap_or(0)
            .max(1);
        let column = (place.width() / columns as f32).max(36.);
        let rows =
            std::iter::once((&table.head, true)).chain(table.rows.iter().map(|row| (row, false)));
        for (cells, head) in rows {
            let slot = if head { Slot::Bold } else { Slot::Regular };
            let wrapped: Vec<Vec<Vec<Glyph>>> = cells
                .iter()
                .map(|cell| {
                    let glyphs = self.inline(cell, Look::new(slot, BODY - 1., TEXT));
                    wrap(&glyphs, column - 8., false)
                })
                .collect();
            let tall = wrapped.iter().map(Vec::len).max().unwrap_or(0).max(1);
            for row in 0..tall {
                let mut line = Line {
                    height: (BODY - 1.) * LEAD,
                    size: BODY - 1.,
                    bars: place.bars.clone(),
                    // A row stays whole where it can.
                    keep: row + 1 < tall && tall < 12,
                    ..Line::default()
                };
                for (index, cell) in wrapped.iter().enumerate() {
                    if let Some(glyphs) = cell.get(row) {
                        let left = place.left + column * index as f32 + 4.;
                        line.runs.extend(runs(glyphs, left));
                    }
                }
                self.lines.push(line);
            }
            self.lines.push(Line {
                height: 3.,
                under: Some((
                    place.left,
                    place.left + column * columns as f32,
                    if head { MUTED } else { RULE },
                )),
                bars: place.bars.clone(),
                ..Line::default()
            });
            self.gap(3., place);
        }
    }

    /// Which lines are on each page, and how far up it each one's top
    /// is.
    fn pages(&self) -> Vec<Vec<(f32, usize)>> {
        let mut pages: Vec<Vec<(f32, usize)>> = vec![Vec::new()];
        let mut top = TOP;
        for (index, line) in self.lines.iter().enumerate() {
            let first = pages.last().is_none_or(Vec::is_empty);
            if line.gap {
                // Room is left out at the top of a page and at its end.
                if !first {
                    if top - line.height >= BOTTOM
                        && let Some(page) = pages.last_mut()
                    {
                        page.push((top, index));
                    }
                    top -= line.height;
                }
                continue;
            }
            // What must not be parted from what follows needs room for
            // it too: no more than a part of the page, or it would
            // never fit.
            let mut needed = line.height;
            if line.keep {
                for next in self.lines[index + 1..].iter().take(40) {
                    needed += next.height;
                    if !next.gap && !next.keep {
                        break;
                    }
                }
                needed = needed.min((TOP - BOTTOM) / 3.);
            }
            if !first && top - needed < BOTTOM {
                pages.push(Vec::new());
                top = TOP;
            }
            if let Some(page) = pages.last_mut() {
                page.push((top, index));
            }
            top -= line.height;
        }
        pages
    }

    /// What draws a page, the `number`th, and the places on it that
    /// lead somewhere.
    fn draw(&mut self, page: &[(f32, usize)], number: usize) -> (String, Vec<Area>) {
        let mut out = String::new();
        let mut areas = Vec::new();
        let mut color: Option<Color> = None;
        // A box in one colour.
        let mut filled = |out: &mut String, tint: Color, x: f32, y: f32, w: f32, h: f32| {
            if color != Some(tint) {
                let _ = writeln!(out, "{} {} {} rg", num(tint.0), num(tint.1), num(tint.2));
                color = Some(tint);
            }
            let _ = writeln!(out, "{} {} {} {} re f", num(x), num(y), num(w), num(h));
        };
        // The tints first, so none covers a letter of the line before.
        for (top, index) in page {
            let line = &self.lines[*index];
            let bottom = top - line.height;
            if let Some((left, right)) = line.fill {
                filled(&mut out, SHADE, left, bottom, right - left, line.height);
            }
            for (x, tint) in &line.bars {
                filled(&mut out, *tint, *x, bottom, 2., line.height);
            }
            if let Some((left, right)) = line.rule {
                filled(
                    &mut out,
                    RULE,
                    left,
                    bottom + line.height / 2.,
                    right - left,
                    0.7,
                );
            }
            if let Some((left, right, tint)) = line.under {
                filled(&mut out, tint, left, bottom, right - left, 0.7);
            }
            let base = top - line.height / 2. - line.size * 0.34;
            for run in &line.runs {
                if run.look.shade {
                    let size = run.look.size;
                    filled(
                        &mut out,
                        SHADE,
                        run.x - 1.,
                        base - size * 0.28,
                        run.width + 2.,
                        size * 1.2,
                    );
                }
            }
        }
        for (top, index) in page {
            let line = &self.lines[*index];
            let base = top - line.height / 2. - line.size * 0.34;
            for run in &line.runs {
                let look = run.look;
                if color != Some(look.color) {
                    let tint = look.color;
                    let _ = writeln!(out, "{} {} {} rg", num(tint.0), num(tint.1), num(tint.2));
                    color = Some(tint);
                }
                let _ = write!(
                    out,
                    "BT /F{} {} Tf 1 0 0 1 {} {} Tm ",
                    run.face,
                    num(look.size),
                    num(run.x),
                    num(base)
                );
                self.faces.shown(&run.codes, &mut out);
                out.push_str(" Tj ET\n");
                if look.strike {
                    let _ = writeln!(
                        out,
                        "{} {} {} 0.6 re f",
                        num(run.x),
                        num(base + look.size * 0.27),
                        num(run.width)
                    );
                }
                if let Some(link) = look.link {
                    let _ = writeln!(
                        out,
                        "{} {} {} 0.5 re f",
                        num(run.x),
                        num(base - 1.6),
                        num(run.width)
                    );
                    areas.push(Area {
                        left: run.x,
                        bottom: base - look.size * 0.28,
                        right: run.x + run.width,
                        top: base + look.size * 0.9,
                        link,
                    });
                }
            }
        }
        // Its number, in the middle under the text.
        let look = Look::new(Slot::Regular, 8., MUTED);
        let mut glyphs = Vec::new();
        self.glyphs(&number.to_string(), look, &mut glyphs);
        let width: f32 = glyphs.iter().map(|glyph| glyph.width).sum();
        for run in runs(&glyphs, (PAGE_WIDTH - width) / 2.) {
            let _ = write!(
                out,
                "{} {} {} rg BT /F{} {} Tf 1 0 0 1 {} {} Tm ",
                num(MUTED.0),
                num(MUTED.1),
                num(MUTED.2),
                run.face,
                num(look.size),
                num(run.x),
                num(FOOT)
            );
            self.faces.shown(&run.codes, &mut out);
            out.push_str(" Tj ET\n");
        }
        (out, areas)
    }
}

/// The letters of a line as runs of one face and look, from `x` on.
fn runs(glyphs: &[Glyph], x: f32) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    let mut x = x;
    for glyph in glyphs {
        match runs.last_mut() {
            Some(run) if run.face == glyph.face && run.look == glyph.look => {
                run.codes.push(glyph.code);
                run.width += glyph.width;
            }
            _ => runs.push(Run {
                x,
                face: glyph.face,
                codes: vec![glyph.code],
                width: glyph.width,
                look: glyph.look,
            }),
        }
        x += glyph.width;
    }
    runs
}

/// The letters in lines no wider than `width`, parted at a space where
/// there is one and inside a word where there is not. With `pre` the
/// spaces are kept as they were, at the start of a line too.
fn wrap(glyphs: &[Glyph], width: f32, pre: bool) -> Vec<Vec<Glyph>> {
    let mut lines = Vec::new();
    let mut line: Vec<Glyph> = Vec::new();
    let mut used = 0.;
    // How many letters of the line could stay if it were parted at its
    // last space.
    let mut part: Option<usize> = None;
    for glyph in glyphs {
        if glyph.kind == Kind::Break {
            lines.push(std::mem::take(&mut line));
            (used, part) = (0., None);
            continue;
        }
        // At most twice: at the last space, then inside the word.
        while used + glyph.width > width && !line.is_empty() {
            if glyph.kind == Kind::Space && !pre {
                break;
            }
            let at = part.take().filter(|at| {
                line[..(*at).min(line.len())]
                    .iter()
                    .any(|glyph| glyph.kind == Kind::Letter)
            });
            let rest = match at {
                Some(at) => line.split_off(at.min(line.len())),
                None => Vec::new(),
            };
            if !pre {
                while line.last().is_some_and(|glyph| glyph.kind == Kind::Space) {
                    line.pop();
                }
            }
            lines.push(std::mem::replace(&mut line, rest));
            used = line.iter().map(|glyph| glyph.width).sum();
        }
        if glyph.kind == Kind::Space && !pre && (line.is_empty() || used + glyph.width > width) {
            // No space starts a line; one that does not fit ends it.
            if !line.is_empty() {
                lines.push(std::mem::take(&mut line));
                (used, part) = (0., None);
            }
            continue;
        }
        line.push(*glyph);
        used += glyph.width;
        if glyph.kind == Kind::Space {
            part = Some(line.len());
        }
    }
    if !line.is_empty() || lines.is_empty() {
        lines.push(line);
    }
    lines
}
