//! Markdown as an answer is written in it: read into blocks (headings,
//! paragraphs, lists, quotes, code, tables, rules), each with its text and
//! where in it the text is bold, italic, code, struck through or a link.
//!
//! Not all of CommonMark: what a model writes, read so that a text that is
//! still being written (a fence not closed yet, a `**` with no partner)
//! shows as what it is so far. Nothing here draws anything.

use std::ops::Range;

/// A part of a text that stands by itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    /// `# Title`: 1 for the largest, 6 for the smallest.
    Heading {
        level: u8,
        text: Inline,
    },
    Paragraph(Inline),
    /// A fenced block of code, and the language its fence names.
    Code {
        language: String,
        text: String,
    },
    List(List),
    /// Lines after `>`.
    Quote(Vec<Block>),
    /// A line across: `---`.
    Rule,
    Table(Table),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct List {
    /// Numbered, counting from `start`; or else with bullets.
    pub ordered: bool,
    pub start: u64,
    pub items: Vec<Item>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// `[ ]` or `[x]` after the marker: a task, done or not.
    pub task: Option<bool>,
    pub blocks: Vec<Block>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    pub head: Vec<Inline>,
    pub rows: Vec<Vec<Inline>>,
}

/// Text as it is shown, without the marks that style it, and the parts
/// of it that are styled: in order, none inside another.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Inline {
    pub text: String,
    pub spans: Vec<Span>,
}

/// A styled part of a text, in bytes of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    pub range: Range<usize>,
    pub style: Style,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub strike: bool,
    /// Where it leads, when it is a link.
    pub link: Option<String>,
}

impl Style {
    fn is_plain(&self) -> bool {
        *self == Style::default()
    }
}

impl Inline {
    /// Text with nothing styled in it.
    pub fn plain(text: &str) -> Self {
        Self {
            text: text.to_string(),
            spans: Vec::new(),
        }
    }
}

/// The blocks of `text`.
pub fn parse(text: &str) -> Vec<Block> {
    parse_with_lines(text)
        .into_iter()
        .map(|(block, _)| block)
        .collect()
}

/// The blocks of `text`, each with the line it starts at (counted from
/// 0, as `Buffer` counts them): where a preview finds the part of the
/// document a line of the text is in.
pub fn parse_with_lines(text: &str) -> Vec<(Block, usize)> {
    let lines: Vec<&str> = text.lines().collect();
    blocks_with_lines(&lines, 0)
}

/// How deep quotes and lists are followed into each other; what is deeper
/// is a paragraph.
const DEEPEST: usize = 12;

fn blocks(lines: &[&str], depth: usize) -> Vec<Block> {
    blocks_with_lines(lines, depth)
        .into_iter()
        .map(|(block, _)| block)
        .collect()
}

/// The blocks of `lines`, each with the index in `lines` of its first.
fn blocks_with_lines(lines: &[&str], depth: usize) -> Vec<(Block, usize)> {
    let mut starts = Vec::new();
    let mut out = Vec::new();
    let mut at = 0;
    while at < lines.len() {
        let line = lines[at];
        if line.trim().is_empty() {
            at += 1;
            continue;
        }
        let start = at;
        if let Some(fence) = fence_start(line) {
            at = code(lines, at, &fence, &mut out);
        } else if let Some((level, text)) = heading(line) {
            out.push(Block::Heading {
                level,
                text: inline(text),
            });
            at += 1;
        } else if is_rule(line) {
            out.push(Block::Rule);
            at += 1;
        } else if depth < DEEPEST && quoted(line).is_some() {
            let mut inner = Vec::new();
            while at < lines.len()
                && let Some(rest) = quoted(lines[at])
            {
                inner.push(rest);
                at += 1;
            }
            out.push(Block::Quote(blocks(&inner, depth + 1)));
        } else if depth < DEEPEST && marker(line).is_some() {
            at = list(lines, at, depth, &mut out);
        } else if is_table_start(lines, at) {
            at = table(lines, at, &mut out);
        } else {
            at += 1;
            while at < lines.len() && !ends_paragraph(lines, at) {
                at += 1;
            }
            out.push(Block::Paragraph(inline(&paragraph(&lines[start..at]))));
        }
        // Whatever was read here starts at this line.
        starts.resize(out.len(), start);
    }
    out.into_iter().zip(starts).collect()
}

/// The lines of a paragraph as one text, each on a line of its own: a
/// model that writes one thing a line means them to be read so. (Not as
/// Markdown has it, where only a line ending in two blanks or a backslash
/// is followed by a break.)
fn paragraph(lines: &[&str]) -> String {
    let mut text = String::new();
    for (index, line) in lines.iter().enumerate() {
        let last = index + 1 == lines.len();
        let line = line.trim();
        text.push_str(match line.strip_suffix('\\') {
            Some(rest) if !last => rest,
            _ => line,
        });
        if !last {
            text.push('\n');
        }
    }
    text
}

/// Whether the line at `at` is not one more line of the paragraph above.
fn ends_paragraph(lines: &[&str], at: usize) -> bool {
    let line = lines[at];
    line.trim().is_empty()
        || fence_start(line).is_some()
        || heading(line).is_some()
        || is_rule(line)
        || quoted(line).is_some()
        // A list starts in the middle of a text only with a bullet or a 1:
        // "…in\n2024. Then" is not one.
        || marker(line).is_some_and(|marker| !marker.ordered || marker.number == 1)
        || is_table_start(lines, at)
}

/// How far a line is indented, a tab counting as four.
fn indent_of(line: &str) -> usize {
    let mut indent = 0;
    for byte in line.bytes() {
        match byte {
            b' ' => indent += 1,
            b'\t' => indent += 4,
            _ => break,
        }
    }
    indent
}

/// `line` without up to `indent` columns of blanks at its start.
fn unindent(line: &str, indent: usize) -> &str {
    let mut taken = 0;
    for (index, byte) in line.bytes().enumerate() {
        if taken >= indent {
            return &line[index..];
        }
        match byte {
            b' ' => taken += 1,
            b'\t' => taken += 4,
            _ => return &line[index..],
        }
    }
    ""
}

struct Fence {
    mark: u8,
    len: usize,
    indent: usize,
    language: String,
}

fn fence_start(line: &str) -> Option<Fence> {
    let indent = indent_of(line);
    if indent > 3 {
        return None;
    }
    let rest = line.trim_start();
    let mark = *rest.as_bytes().first()?;
    if mark != b'`' && mark != b'~' {
        return None;
    }
    let len = rest.bytes().take_while(|byte| *byte == mark).count();
    let info = rest[len..].trim();
    // `` `code` `` at the start of a line is not a fence.
    if len < 3 || (mark == b'`' && info.contains('`')) {
        return None;
    }
    let language = info.split_whitespace().next().unwrap_or("");
    Some(Fence {
        mark,
        len,
        indent,
        language: language.to_string(),
    })
}

/// Reads the code under the fence at `at`, to the fence that closes it or
/// else to the end: a block still being written has none yet.
fn code(lines: &[&str], at: usize, fence: &Fence, out: &mut Vec<Block>) -> usize {
    let mut text = String::new();
    let mut at = at + 1;
    while at < lines.len() {
        let line = lines[at];
        at += 1;
        let rest = line.trim_start();
        let len = rest.bytes().take_while(|byte| *byte == fence.mark).count();
        if len >= fence.len && rest[len..].trim().is_empty() && indent_of(line) <= 3 {
            break;
        }
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(unindent(line, fence.indent));
        // An empty first line is still a line.
        if text.is_empty() {
            text.push('\n');
        }
    }
    let text = match text.strip_prefix('\n') {
        Some(rest) if !rest.starts_with('\n') && text.trim().is_empty() => String::new(),
        _ => text,
    };
    out.push(Block::Code {
        language: fence.language.clone(),
        text,
    });
    at
}

fn heading(line: &str) -> Option<(u8, &str)> {
    if indent_of(line) > 3 {
        return None;
    }
    let rest = line.trim_start();
    let level = rest.bytes().take_while(|byte| *byte == b'#').count();
    if level == 0 || level > 6 {
        return None;
    }
    let text = &rest[level..];
    if !text.is_empty() && !text.starts_with([' ', '\t']) {
        return None;
    }
    // "## Title ##" is the same heading.
    let text = text.trim();
    let closed = text.trim_end_matches('#');
    let text = if closed.is_empty() || closed.ends_with(' ') {
        closed.trim_end()
    } else {
        text
    };
    Some((level as u8, text))
}

fn is_rule(line: &str) -> bool {
    if indent_of(line) > 3 {
        return false;
    }
    let mut marks = line.bytes().filter(|byte| !matches!(byte, b' ' | b'\t'));
    let Some(mark) = marks.next() else {
        return false;
    };
    matches!(mark, b'-' | b'*' | b'_')
        && marks.clone().all(|byte| byte == mark)
        && marks.count() >= 2
}

/// What follows the `>` of a quoted line.
fn quoted(line: &str) -> Option<&str> {
    if indent_of(line) > 3 {
        return None;
    }
    let rest = line.trim_start().strip_prefix('>')?;
    Some(rest.strip_prefix(' ').unwrap_or(rest))
}

/// The start of an item of a list.
struct Marker {
    ordered: bool,
    number: u64,
    /// How far the marker itself is indented.
    indent: usize,
    /// How far what follows the marker is: lines indented as much belong
    /// to the item.
    content: usize,
    /// Where in the line what follows the marker starts, in bytes.
    text_at: usize,
}

fn marker(line: &str) -> Option<Marker> {
    let indent = indent_of(line);
    let rest = line.trim_start();
    let bytes = rest.as_bytes();
    let (ordered, number, width) = match bytes.first()? {
        b'-' | b'*' | b'+' => (false, 0, 1),
        b'0'..=b'9' => {
            let digits = bytes
                .iter()
                .take_while(|byte| byte.is_ascii_digit())
                .count();
            if digits > 9 || !matches!(bytes.get(digits), Some(b'.' | b')')) {
                return None;
            }
            (true, rest[..digits].parse().ok()?, digits + 1)
        }
        _ => return None,
    };
    // A marker is followed by a blank, or by nothing.
    let after = &rest[width..];
    if !after.is_empty() && !after.starts_with([' ', '\t']) {
        return None;
    }
    // A rule is not an item ("- - -", "***").
    if !ordered && is_rule(line) {
        return None;
    }
    let blanks = after.len() - after.trim_start().len();
    // Text far to the right of the marker starts one blank after it.
    let blanks = if after.trim().is_empty() || blanks > 4 {
        1
    } else {
        blanks
    };
    let text_at = (line.len() - rest.len() + width + blanks).min(line.len());
    Some(Marker {
        ordered,
        number,
        indent,
        content: indent + width + blanks,
        text_at,
    })
}

/// Reads the list that starts at `at`: its items are the lines that start
/// with a marker of the same kind no further in than the first one's text,
/// each with the lines under it that are indented as far as its text.
fn list(lines: &[&str], at: usize, depth: usize, out: &mut Vec<Block>) -> usize {
    let Some(first) = marker(lines[at]) else {
        return at + 1;
    };
    let mut items = Vec::new();
    let mut at = at;
    while at < lines.len() {
        let Some(start) = marker(lines[at]) else {
            break;
        };
        if start.ordered != first.ordered || start.indent >= first.content {
            break;
        }
        let mut inner = vec![&lines[at][start.text_at..]];
        at += 1;
        while at < lines.len() {
            let line = lines[at];
            if line.trim().is_empty() {
                // A blank line stays in the item if what follows it does.
                let next = lines[at..].iter().find(|line| !line.trim().is_empty());
                if next.is_some_and(|next| indent_of(next) >= start.content) {
                    inner.push("");
                    at += 1;
                    continue;
                }
                break;
            }
            if indent_of(line) < start.content {
                break;
            }
            inner.push(unindent(line, start.content));
            at += 1;
        }
        let (task, first_line) = task(inner[0]);
        inner[0] = first_line;
        items.push(Item {
            task,
            blocks: blocks(&inner, depth + 1),
        });
        // Blank lines between two items are part of the list.
        let next = lines[at..]
            .iter()
            .position(|line| !line.trim().is_empty())
            .map(|skipped| at + skipped);
        match next {
            Some(next) if marker(lines[next]).is_some() => at = next,
            _ => break,
        }
    }
    out.push(Block::List(List {
        ordered: first.ordered,
        start: first.number,
        items,
    }));
    at
}

/// Whether the text of an item starts with a box, ticked or not, and the
/// text without it.
fn task(line: &str) -> (Option<bool>, &str) {
    for (mark, done) in [("[ ] ", false), ("[x] ", true), ("[X] ", true)] {
        if let Some(rest) = line.strip_prefix(mark) {
            return (Some(done), rest);
        }
    }
    (None, line)
}

/// The cells of a row of a table.
fn cells(line: &str) -> Vec<&str> {
    let line = line.trim();
    let line = line.strip_prefix('|').unwrap_or(line);
    let line = match line.strip_suffix('|') {
        Some(rest) if !rest.ends_with('\\') => rest,
        _ => line,
    };
    let mut cells = Vec::new();
    let mut start = 0;
    let bytes = line.as_bytes();
    let mut in_code = false;
    for (index, byte) in bytes.iter().enumerate() {
        match byte {
            b'`' => in_code = !in_code,
            b'|' if !in_code && (index == 0 || bytes[index - 1] != b'\\') => {
                cells.push(line[start..index].trim());
                start = index + 1;
            }
            _ => {}
        }
    }
    cells.push(line[start..].trim());
    cells
}

/// Whether `line` is the row under the head of a table: `|---|:--:|`.
fn is_delimiter_row(line: &str) -> bool {
    if !line.contains('-') {
        return false;
    }
    let cells = cells(line);
    cells.iter().all(|cell| {
        let dashes = cell.trim_start_matches(':').trim_end_matches(':');
        !dashes.is_empty() && dashes.bytes().all(|byte| byte == b'-')
    })
}

fn is_table_start(lines: &[&str], at: usize) -> bool {
    lines[at].contains('|')
        && lines.get(at + 1).is_some_and(|next| {
            is_delimiter_row(next) && cells(next).len() == cells(lines[at]).len()
        })
}

fn table(lines: &[&str], at: usize, out: &mut Vec<Block>) -> usize {
    let head: Vec<Inline> = cells(lines[at]).into_iter().map(inline).collect();
    let mut rows = Vec::new();
    let mut at = at + 2;
    while at < lines.len() && lines[at].contains('|') && !lines[at].trim().is_empty() {
        let mut row: Vec<Inline> = cells(lines[at]).into_iter().map(inline).collect();
        // Every row has as many cells as the head.
        row.resize(head.len(), Inline::default());
        rows.push(row);
        at += 1;
    }
    out.push(Block::Table(Table { head, rows }));
    at
}

// ---- Within a line ----

/// A piece of a text being read: some text in one style, or marks that
/// may yet turn out to open or close one.
#[derive(Debug)]
struct Piece {
    text: String,
    style: Style,
    /// The marks, when it is a run of `*`, `_` or `~` not yet used.
    delimiter: Option<Delimiter>,
}

#[derive(Debug, Clone, Copy)]
struct Delimiter {
    mark: u8,
    count: usize,
    opens: bool,
    closes: bool,
}

/// The text of a paragraph, a heading or a cell, with its styles.
pub fn inline(text: &str) -> Inline {
    let mut pieces = Vec::new();
    read_inline(text, &Style::default(), &mut pieces, 0);
    pair_delimiters(&mut pieces);
    let mut out = Inline::default();
    for piece in pieces {
        if piece.text.is_empty() {
            continue;
        }
        let start = out.text.len();
        out.text.push_str(&piece.text);
        if piece.style.is_plain() {
            continue;
        }
        match out.spans.last_mut() {
            Some(last) if last.range.end == start && last.style == piece.style => {
                last.range.end = out.text.len();
            }
            _ => out.spans.push(Span {
                range: start..out.text.len(),
                style: piece.style,
            }),
        }
    }
    out
}

fn push_text(pieces: &mut Vec<Piece>, text: &str, style: &Style) {
    if text.is_empty() {
        return;
    }
    match pieces.last_mut() {
        Some(last) if last.delimiter.is_none() && last.style == *style => last.text.push_str(text),
        _ => pieces.push(Piece {
            text: text.to_string(),
            style: style.clone(),
            delimiter: None,
        }),
    }
}

const ESCAPABLE: &str = "\\`*_{}[]()#+-.!|<>~\"'&$%,/:;=?@^";

fn read_inline(text: &str, style: &Style, pieces: &mut Vec<Piece>, depth: usize) {
    let bytes = text.as_bytes();
    let mut at = 0;
    // Where the plain text not yet added starts.
    let mut plain = 0;
    while at < bytes.len() {
        let byte = bytes[at];
        match byte {
            b'\\' if text[at + 1..].starts_with(|next| ESCAPABLE.contains(next)) => {
                push_text(pieces, &text[plain..at], style);
                plain = at + 1;
                at += 2;
            }
            b'`' => {
                let ticks = bytes[at..].iter().take_while(|byte| **byte == b'`').count();
                let Some(end) = closing_ticks(text, at + ticks, ticks) else {
                    at += ticks;
                    continue;
                };
                push_text(pieces, &text[plain..at], style);
                let mut code = &text[at + ticks..end];
                // "`` `a` ``" is `a` in code: one blank at each end is
                // room for the ticks.
                if code.starts_with(' ') && code.ends_with(' ') && !code.trim().is_empty() {
                    code = &code[1..code.len() - 1];
                }
                let code_style = Style {
                    code: true,
                    ..style.clone()
                };
                push_text(pieces, &code.replace('\n', " "), &code_style);
                at = end + ticks;
                plain = at;
            }
            b'[' | b'!' if depth < DEEPEST => {
                let image = byte == b'!';
                let open = if image { at + 1 } else { at };
                let link = (bytes.get(open) == Some(&b'[')).then(|| link(text, open));
                let Some((label, url, end)) = link.flatten() else {
                    at += 1;
                    continue;
                };
                push_text(pieces, &text[plain..at], style);
                let link_style = Style {
                    link: Some(url.to_string()),
                    ..style.clone()
                };
                let before = pieces.len();
                read_inline(label, &link_style, pieces, depth + 1);
                // A picture with no words is shown as where it is.
                if pieces.len() == before {
                    push_text(pieces, url, &link_style);
                }
                // Marks inside a link pair up among themselves.
                let mut inner: Vec<Piece> = pieces.drain(before..).collect();
                pair_delimiters(&mut inner);
                pieces.extend(inner);
                at = end;
                plain = at;
            }
            b'<' => {
                let Some(close) = text[at..].find('>') else {
                    at += 1;
                    continue;
                };
                let inside = &text[at + 1..at + close];
                if is_url(inside) && !inside.contains(char::is_whitespace) {
                    push_text(pieces, &text[plain..at], style);
                    let link_style = Style {
                        link: Some(inside.to_string()),
                        ..style.clone()
                    };
                    push_text(pieces, inside, &link_style);
                    at += close + 1;
                    plain = at;
                } else if matches!(inside.trim(), "br" | "br/" | "br /") {
                    push_text(pieces, &text[plain..at], style);
                    push_text(pieces, "\n", style);
                    at += close + 1;
                    plain = at;
                } else {
                    at += 1;
                }
            }
            b'h' if style.link.is_none()
                && is_url(&text[at..])
                && (at == 0 || !bytes[at - 1].is_ascii_alphanumeric()) =>
            {
                let end = at + bare_url_len(&text[at..]);
                push_text(pieces, &text[plain..at], style);
                let link_style = Style {
                    link: Some(text[at..end].to_string()),
                    ..style.clone()
                };
                push_text(pieces, &text[at..end], &link_style);
                at = end;
                plain = at;
            }
            b'&' => {
                let Some((character, len)) = entity(&text[at..]) else {
                    at += 1;
                    continue;
                };
                push_text(pieces, &text[plain..at], style);
                push_text(pieces, character, style);
                at += len;
                plain = at;
            }
            b'*' | b'_' | b'~' => {
                let count = bytes[at..].iter().take_while(|next| **next == byte).count();
                let before = text[..at].chars().next_back();
                let after = text[at + count..].chars().next();
                let Some(delimiter) = delimiter(byte, count, before, after) else {
                    at += count;
                    continue;
                };
                push_text(pieces, &text[plain..at], style);
                pieces.push(Piece {
                    text: text[at..at + count].to_string(),
                    style: style.clone(),
                    delimiter: Some(delimiter),
                });
                at += count;
                plain = at;
            }
            _ => at += 1,
        }
    }
    push_text(pieces, &text[plain..], style);
}

/// Where the run of `ticks` backticks that closes a piece of code starts.
fn closing_ticks(text: &str, from: usize, ticks: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut at = from;
    while at < bytes.len() {
        if bytes[at] != b'`' {
            at += 1;
            continue;
        }
        let run = bytes[at..].iter().take_while(|byte| **byte == b'`').count();
        if run == ticks {
            return Some(at);
        }
        at += run;
    }
    None
}

/// The link whose `[` is at `open`: its words, where it leads and where
/// it ends.
fn link(text: &str, open: usize) -> Option<(&str, &str, usize)> {
    let bytes = text.as_bytes();
    let mut depth = 0;
    let mut at = open;
    let close = loop {
        match bytes.get(at)? {
            b'\\' => at += 1,
            b'`' => {
                let ticks = bytes[at..].iter().take_while(|byte| **byte == b'`').count();
                at = closing_ticks(text, at + ticks, ticks).map_or(at, |end| end + ticks - 1);
            }
            b'[' => depth += 1,
            b']' => {
                depth -= 1;
                if depth == 0 {
                    break at;
                }
            }
            _ => {}
        }
        at += 1;
    };
    if bytes.get(close + 1) != Some(&b'(') {
        return None;
    }
    // The address may have brackets of its own, in pairs.
    let start = close + 2;
    let mut depth = 1;
    let mut at = start;
    let end = loop {
        match bytes.get(at)? {
            b'\\' => at += 1,
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    break at;
                }
            }
            b'\n' => return None,
            _ => {}
        }
        at += 1;
    };
    // `(address "title")`: the title is left out.
    let inside = text[start..end].trim();
    let url = inside.split([' ', '\t']).next().unwrap_or("");
    let url = url
        .strip_prefix('<')
        .and_then(|url| url.strip_suffix('>'))
        .unwrap_or(url);
    Some((&text[open + 1..close], url, end + 1))
}

fn is_url(text: &str) -> bool {
    ["https://", "http://"]
        .iter()
        .any(|scheme| text.len() > scheme.len() && text.starts_with(scheme))
}

/// How long the address at the start of `text` is: to the first blank,
/// without the full stop or bracket of the sentence it is in.
fn bare_url_len(text: &str) -> usize {
    let end = text
        .find(|character: char| character.is_whitespace() || matches!(character, '<' | '>' | '`'))
        .unwrap_or(text.len());
    let mut url = &text[..end];
    while let Some(last) = url.chars().next_back() {
        let trailing = match last {
            '.' | ',' | ';' | ':' | '!' | '?' | '\'' | '"' | '*' | '_' | '~' => true,
            // A bracket that closes one opened before the address.
            ')' => url.matches(')').count() > url.matches('(').count(),
            ']' => url.matches(']').count() > url.matches('[').count(),
            _ => false,
        };
        if !trailing {
            break;
        }
        url = &url[..url.len() - last.len_utf8()];
    }
    url.len()
}

/// The character `&name;` at the start of `text` stands for, and how long
/// it is written.
fn entity(text: &str) -> Option<(&'static str, usize)> {
    const ENTITIES: [(&str, &str); 7] = [
        ("&amp;", "&"),
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&quot;", "\""),
        ("&#39;", "'"),
        ("&apos;", "'"),
        ("&nbsp;", "\u{a0}"),
    ];
    ENTITIES
        .iter()
        .find(|(name, _)| text.starts_with(name))
        .map(|(name, character)| (*character, name.len()))
}

/// Whether a run of marks can open or close a style, by what is on
/// either side of it; `None` when it is just those characters.
fn delimiter(
    mark: u8,
    count: usize,
    before: Option<char>,
    after: Option<char>,
) -> Option<Delimiter> {
    let blank = |side: Option<char>| side.is_none_or(char::is_whitespace);
    let punctuation = |side: Option<char>| side.is_some_and(|side| side.is_ascii_punctuation());
    let left = !blank(after) && (!punctuation(after) || blank(before) || punctuation(before));
    let right = !blank(before) && (!punctuation(before) || blank(after) || punctuation(after));
    let (opens, closes) = match mark {
        // An underscore inside a word is part of the word: snake_case.
        b'_' => (
            left && (!right || punctuation(before)),
            right && (!left || punctuation(after)),
        ),
        // Only two tildes strike through.
        b'~' if count != 2 => return None,
        _ => (left, right),
    };
    (opens || closes).then_some(Delimiter {
        mark,
        count,
        opens,
        closes,
    })
}

/// Pairs each run of marks that can close with the nearest one before it
/// that can open: what is between them is styled, and the marks used are
/// taken away. What is left unpaired stays as the characters it is.
fn pair_delimiters(pieces: &mut [Piece]) {
    let mut closer = 0;
    while closer < pieces.len() {
        let Some(closing) = pieces[closer]
            .delimiter
            .filter(|delimiter| delimiter.closes)
        else {
            closer += 1;
            continue;
        };
        let opener = (0..closer).rev().find(|index| {
            pieces[*index].delimiter.is_some_and(|opening| {
                opening.opens && opening.mark == closing.mark && opening.count > 0
            })
        });
        let Some(opener) = opener else {
            closer += 1;
            continue;
        };
        let opening = pieces[opener].delimiter.unwrap_or(closing);
        let used = match closing.mark {
            b'~' => 2,
            _ => opening.count.min(closing.count).min(2),
        };
        for piece in &mut pieces[opener + 1..closer] {
            match (closing.mark, used) {
                (b'~', _) => piece.style.strike = true,
                (_, 2) => piece.style.bold = true,
                _ => piece.style.italic = true,
            }
        }
        // Marks between the two that found no partner are plain text.
        for piece in &mut pieces[opener + 1..closer] {
            piece.delimiter = None;
        }
        for index in [opener, closer] {
            let piece = &mut pieces[index];
            if let Some(delimiter) = &mut piece.delimiter {
                delimiter.count -= used;
                piece.text.truncate(delimiter.count);
            }
        }
        // The same closer may close one more: `***both***`.
        if pieces[closer].delimiter.is_none_or(|left| left.count == 0) {
            closer += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn styled(text: &str) -> Vec<(String, String)> {
        let inline = inline(text);
        inline
            .spans
            .iter()
            .map(|span| {
                let style = &span.style;
                let mut marks = String::new();
                for (on, mark) in [
                    (style.bold, "b"),
                    (style.italic, "i"),
                    (style.code, "c"),
                    (style.strike, "s"),
                ] {
                    if on {
                        marks.push_str(mark);
                    }
                }
                if let Some(link) = &style.link {
                    marks.push_str(&format!("→{link}"));
                }
                (inline.text[span.range.clone()].to_string(), marks)
            })
            .collect()
    }

    fn pairs(spans: &[(&str, &str)]) -> Vec<(String, String)> {
        spans
            .iter()
            .map(|(text, marks)| (text.to_string(), marks.to_string()))
            .collect()
    }

    #[test]
    fn bold_italic_code_and_struck() {
        assert_eq!(inline("plain words").text, "plain words");
        assert_eq!(
            styled("a **bold** and *slanted* and `code` and ~~gone~~ word"),
            pairs(&[
                ("bold", "b"),
                ("slanted", "i"),
                ("code", "c"),
                ("gone", "s")
            ])
        );
        assert_eq!(
            inline("a **bold** and *slanted* word").text,
            "a bold and slanted word"
        );
        assert_eq!(styled("***both***"), pairs(&[("both", "bi")]));
        assert_eq!(
            styled("**bold with *slanted* inside**"),
            pairs(&[("bold with ", "b"), ("slanted", "bi"), (" inside", "b")])
        );
        assert_eq!(
            styled("__bold__ and _slanted_"),
            pairs(&[("bold", "b"), ("slanted", "i")])
        );
    }

    #[test]
    fn marks_that_are_not_marks_stay() {
        // Inside a word, an underscore is a character.
        assert_eq!(inline("a snake_case_name here").spans, []);
        assert_eq!(
            inline("a snake_case_name here").text,
            "a snake_case_name here"
        );
        // With nothing to pair with, so is a star: a text still being
        // written.
        assert_eq!(inline("2 * 3 * 4").text, "2 * 3 * 4");
        assert_eq!(inline("2 * 3 * 4").spans, []);
        assert_eq!(inline("**not closed").text, "**not closed");
        assert_eq!(inline("a ~single~ tilde").text, "a ~single~ tilde");
        // One with a backslash before it is meant as itself.
        assert_eq!(inline(r"\*not slanted\*").text, "*not slanted*");
        assert_eq!(inline(r"\*not slanted\*").spans, []);
        // Nothing in code is a mark.
        assert_eq!(styled("`a * b * c`"), pairs(&[("a * b * c", "c")]));
        assert_eq!(styled("`` a ` b ``"), pairs(&[("a ` b", "c")]));
        assert_eq!(inline("a ` lone tick").text, "a ` lone tick");
    }

    #[test]
    fn links() {
        assert_eq!(
            styled("see [the docs](https://example.com/a_(b)) now"),
            pairs(&[("the docs", "→https://example.com/a_(b)")])
        );
        assert_eq!(
            inline("see [the docs](https://example.com) now").text,
            "see the docs now"
        );
        assert_eq!(
            styled("[**bold** link](x.md \"title\")"),
            pairs(&[("bold", "b→x.md"), (" link", "→x.md")])
        );
        assert_eq!(
            styled("at <https://example.org> or https://example.net/x?y=1."),
            pairs(&[
                ("https://example.org", "→https://example.org"),
                ("https://example.net/x?y=1", "→https://example.net/x?y=1"),
            ])
        );
        assert_eq!(
            styled("(https://example.com/path)"),
            pairs(&[("https://example.com/path", "→https://example.com/path")])
        );
        assert_eq!(
            styled("![a picture](p.png)"),
            pairs(&[("a picture", "→p.png")])
        );
        // Brackets that are not a link.
        assert_eq!(
            inline("an [index] and (brackets)").text,
            "an [index] and (brackets)"
        );
        assert_eq!(inline("an [index] and (brackets)").spans, []);
        assert_eq!(inline("a < b and c > d").text, "a < b and c > d");
    }

    #[test]
    fn entities_and_breaks() {
        assert_eq!(
            inline("a &lt;b&gt; &amp; c&nbsp;d").text,
            "a <b> & c\u{a0}d"
        );
        assert_eq!(inline("R&D &unknown;").text, "R&D &unknown;");
        assert_eq!(inline("one<br>two").text, "one\ntwo");
    }

    #[test]
    fn headings_paragraphs_and_rules() {
        let blocks = parse(
            "# Title\n\nFirst line\nsecond line.  \nThird.\n\n---\n### Sub ##\n#not a heading",
        );
        assert_eq!(
            blocks,
            [
                Block::Heading {
                    level: 1,
                    text: Inline::plain("Title")
                },
                Block::Paragraph(Inline::plain("First line\nsecond line.\nThird.")),
                Block::Rule,
                Block::Heading {
                    level: 3,
                    text: Inline::plain("Sub")
                },
                Block::Paragraph(Inline::plain("#not a heading")),
            ]
        );
    }

    #[test]
    fn fenced_code() {
        let blocks = parse("Before\n```rust\nfn main() {\n    let a = \"**x**\";\n}\n```\nAfter");
        assert_eq!(
            blocks,
            [
                Block::Paragraph(Inline::plain("Before")),
                Block::Code {
                    language: "rust".to_string(),
                    text: "fn main() {\n    let a = \"**x**\";\n}".to_string()
                },
                Block::Paragraph(Inline::plain("After")),
            ]
        );
        // A block still being written runs to the end.
        assert_eq!(
            parse("~~~\n# not a heading\n\nlast"),
            [Block::Code {
                language: String::new(),
                text: "# not a heading\n\nlast".to_string()
            }]
        );
        // A longer fence holds a shorter one.
        assert_eq!(
            parse("````md\n```\ninner\n```\n````"),
            [Block::Code {
                language: "md".to_string(),
                text: "```\ninner\n```".to_string()
            }]
        );
        assert_eq!(
            parse("```\n```"),
            [Block::Code {
                language: String::new(),
                text: String::new()
            }]
        );
    }

    fn paragraph_of(text: &str) -> Block {
        Block::Paragraph(Inline::plain(text))
    }

    #[test]
    fn lists() {
        let blocks = parse("- one\n- two\n  more of two\n\n  a second paragraph\n- three\n\nafter");
        assert_eq!(
            blocks,
            [
                Block::List(List {
                    ordered: false,
                    start: 0,
                    items: vec![
                        Item {
                            task: None,
                            blocks: vec![paragraph_of("one")]
                        },
                        Item {
                            task: None,
                            blocks: vec![
                                paragraph_of("two\nmore of two"),
                                paragraph_of("a second paragraph")
                            ]
                        },
                        Item {
                            task: None,
                            blocks: vec![paragraph_of("three")]
                        },
                    ],
                }),
                paragraph_of("after"),
            ]
        );
    }

    #[test]
    fn lists_in_lists_and_tasks() {
        let blocks =
            parse("3. first\n   - inner a\n   - inner b\n4. second\n\n- [x] done\n- [ ] to do");
        let Block::List(numbered) = &blocks[0] else {
            panic!("{blocks:?}");
        };
        assert!(numbered.ordered);
        assert_eq!(numbered.start, 3);
        assert_eq!(numbered.items.len(), 2);
        assert_eq!(numbered.items[0].blocks[0], paragraph_of("first"));
        let Block::List(inner) = &numbered.items[0].blocks[1] else {
            panic!("{numbered:?}");
        };
        assert!(!inner.ordered);
        assert_eq!(inner.items.len(), 2);
        let Block::List(tasks) = &blocks[1] else {
            panic!("{blocks:?}");
        };
        assert_eq!(tasks.items[0].task, Some(true));
        assert_eq!(tasks.items[1].task, Some(false));
        assert_eq!(tasks.items[1].blocks, [paragraph_of("to do")]);
    }

    #[test]
    fn what_is_not_a_list() {
        // A number in the middle of a text, and a rule.
        assert_eq!(
            parse("It was in\n2024. Then"),
            [paragraph_of("It was in\n2024. Then")]
        );
        assert_eq!(parse("* * *"), [Block::Rule]);
        assert_eq!(parse("-not an item"), [paragraph_of("-not an item")]);
        // Code in an item keeps its lines.
        let blocks = parse("1. run\n   ```sh\n   cargo test\n   ```\n2. done");
        let Block::List(list) = &blocks[0] else {
            panic!("{blocks:?}");
        };
        assert_eq!(
            list.items[0].blocks[1],
            Block::Code {
                language: "sh".to_string(),
                text: "cargo test".to_string()
            }
        );
        assert_eq!(list.items.len(), 2);
    }

    #[test]
    fn quotes() {
        assert_eq!(
            parse("> quoted\n> text\n>\n> - item\n\nafter"),
            [
                Block::Quote(vec![
                    paragraph_of("quoted\ntext"),
                    Block::List(List {
                        ordered: false,
                        start: 0,
                        items: vec![Item {
                            task: None,
                            blocks: vec![paragraph_of("item")]
                        }]
                    }),
                ]),
                paragraph_of("after"),
            ]
        );
    }

    #[test]
    fn tables() {
        let blocks =
            parse("| Name | Size |\n|:-----|-----:|\n| `a.rs` | 12 |\n| b \\| c |\n\nafter");
        let Block::Table(table) = &blocks[0] else {
            panic!("{blocks:?}");
        };
        assert_eq!(table.head, [Inline::plain("Name"), Inline::plain("Size")]);
        assert_eq!(table.rows.len(), 2);
        assert_eq!(table.rows[0][0].text, "a.rs");
        assert!(table.rows[0][0].spans[0].style.code);
        assert_eq!(table.rows[1], [Inline::plain("b | c"), Inline::default()]);
        assert_eq!(blocks[1], paragraph_of("after"));
        // A line with a bar is not a table by itself.
        assert_eq!(parse("a | b"), [paragraph_of("a | b")]);
    }

    /// Text with letters of more than one byte in every kind of place.
    const MIXED: &str = "# Заголовок 😀 **жирный** `код`\n\nПривет, *мир* — это\u{a0}тест: [ссылка 日本語](https://example.com/путь_(x)) и <https://例え.jp/a>.\\\nЕщё ~~зачёркнуто~~ и snake_case_имя, 2 * 3 * 4, **не закрыто\n\n- [x] 一つ目 `コード` и **太字**\n- [ ] 二つ目\u{3000}с пробелом\n  продолжение 😀\n\n  ```rust\n  let ж = \"😀\"; // комментарий\n  ```\n\u{a0}- неразрывный пробел перед маркером\n1. первый\n   - вложенный 🎉\n10) десятый\n\n> цитата *курсив*\n> - пункт 日本\n\n| Имя | 値 |\n|:----|---:|\n| `а.rs` | 😀 \\| 🎉 |\n| б |\n\n```\nбез языка \\ и `\n~~~\n```\n\n***\n\n\\*не курсив\\* &amp; &nbsp; R&D <br> ![картинка 😀](п.png) [не ссылка] (скобки) h http https://пример.рф/стр?а=1).\n**😀***🎉*__ж___\n";

    /// Checks that the styled parts of `inline` are in order, none
    /// inside another, and cut between characters.
    fn check(inline: &Inline) {
        let mut end = 0;
        for span in &inline.spans {
            assert!(span.range.start >= end, "{inline:?}");
            assert!(span.range.start < span.range.end, "{inline:?}");
            assert!(span.range.end <= inline.text.len(), "{inline:?}");
            assert!(inline.text.is_char_boundary(span.range.start), "{inline:?}");
            assert!(inline.text.is_char_boundary(span.range.end), "{inline:?}");
            end = span.range.end;
        }
    }

    fn check_all(blocks: &[Block]) {
        for block in blocks {
            match block {
                Block::Heading { text, .. } | Block::Paragraph(text) => check(text),
                Block::Code { .. } | Block::Rule => {}
                Block::List(list) => list.items.iter().for_each(|item| check_all(&item.blocks)),
                Block::Quote(blocks) => check_all(blocks),
                Block::Table(table) => {
                    table.head.iter().for_each(check);
                    table.rows.iter().flatten().for_each(check);
                }
            }
        }
    }

    #[test]
    fn every_start_of_a_text_is_read() {
        // An answer is read again each time more of it has come, wherever
        // it was cut: in the middle of a link, a fence, a table.
        let ends = MIXED
            .char_indices()
            .map(|(index, _)| index)
            .chain([MIXED.len()]);
        for end in ends {
            check_all(&parse(&MIXED[..end]));
        }
        // The whole of it has every kind of block.
        let blocks = parse(MIXED);
        for kind in [
            "Heading",
            "Paragraph",
            "Code",
            "List",
            "Quote",
            "Rule",
            "Table",
        ] {
            assert!(
                blocks
                    .iter()
                    .any(|block| format!("{block:?}").starts_with(kind)),
                "no {kind}"
            );
        }
        // And every line of it by itself, from each of its characters on.
        for line in MIXED.lines() {
            for (start, _) in line.char_indices() {
                check(&inline(&line[start..]));
            }
        }
    }

    #[test]
    fn nothing_and_nonsense_do_no_harm() {
        assert_eq!(parse(""), []);
        assert_eq!(parse("\n\n  \n"), []);
        for text in [
            "[", "![", "[a](", "[a](b", "`", "***", "<", "&", "> ", "- ", "1.", "|", "\\",
        ] {
            parse(text);
            // Read to the end, whatever is in it.
            let shown: String = parse(&format!("x{text}"))
                .iter()
                .map(|block| format!("{block:?}"))
                .collect();
            assert!(shown.contains('x'), "{text}: {shown}");
        }
        let deep = "> ".repeat(40) + "deep";
        assert!(!parse(&deep).is_empty());
    }

    #[test]
    fn each_block_says_the_line_it_starts_at() {
        let text = "# Title\r\n\r\nA paragraph\non two lines.\n\n\n- one\n- two\n  more\n\n\
```rust\nfn main() {}\n```\n> quoted\n> on\n| a | b |\n|---|---|\n| 1 | 2 |\n---\nЖ end 😀";
        let starts: Vec<usize> = parse_with_lines(text)
            .into_iter()
            .map(|(_, line)| line)
            .collect();
        assert_eq!(starts, [0, 2, 6, 10, 13, 15, 18, 19]);
        // The blocks are those `parse` reads.
        let blocks: Vec<Block> = parse_with_lines(text)
            .into_iter()
            .map(|(block, _)| block)
            .collect();
        assert_eq!(blocks, parse(text));
        assert!(parse_with_lines("").is_empty());
        assert_eq!(
            parse_with_lines("\n\n  \nx").last().map(|(_, line)| *line),
            Some(3)
        );
    }
}
