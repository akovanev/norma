//! Rust.
//!
//! Not handled: what is inside a macro's own syntax, a turbofish call
//! (`parse::<u8>()` is a name, not a function), and an attribute that runs
//! over several lines (only its `#[` is coloured).

use super::{Lexer, TokenKind, is_word, is_word_start, name_kind};

/// What a line of Rust starts inside.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Rust {
    #[default]
    Code,
    /// Block comments nest; this is how deep.
    BlockComment(u8),
    /// A string in plain quotes, which may run over lines.
    Str,
    /// A raw string, closed by a quote and this many `#`.
    RawStr(u8),
}

const CONTROL: [&str; 11] = [
    "if", "else", "match", "for", "while", "loop", "break", "continue", "return", "await", "yield",
];
const KEYWORDS: [&str; 30] = [
    "fn",
    "let",
    "mut",
    "const",
    "static",
    "struct",
    "enum",
    "union",
    "trait",
    "impl",
    "type",
    "mod",
    "use",
    "pub",
    "crate",
    "self",
    "Self",
    "super",
    "as",
    "in",
    "ref",
    "move",
    "unsafe",
    "extern",
    "where",
    "dyn",
    "async",
    "true",
    "false",
    "macro_rules",
];
const TYPES: [&str; 17] = [
    "i8", "i16", "i32", "i64", "i128", "isize", "u8", "u16", "u32", "u64", "u128", "usize", "f32",
    "f64", "bool", "char", "str",
];

/// Reads a line of Rust that starts inside `state`.
pub(super) fn rust(lexer: &mut Lexer, mut state: Rust) -> Rust {
    // The word before, to tell the name that `fn` gives.
    let mut previous = "";
    loop {
        match state {
            Rust::BlockComment(depth) => {
                state = block_comment(lexer, lexer.pos, depth);
                if state != Rust::Code {
                    return state;
                }
            }
            Rust::Str => {
                let start = lexer.pos;
                let closed = lexer.quoted(b'"');
                lexer.push(start, TokenKind::String);
                if !closed {
                    return Rust::Str;
                }
                state = Rust::Code;
            }
            Rust::RawStr(hashes) => {
                let start = lexer.pos;
                let closed = raw_string_end(lexer, hashes);
                lexer.push(start, TokenKind::String);
                if !closed {
                    return state;
                }
                state = Rust::Code;
            }
            Rust::Code => {}
        }
        let Some(byte) = lexer.peek() else {
            return Rust::Code;
        };
        let start = lexer.pos;
        if matches!(byte, b' ' | b'\t') {
            lexer.pos += 1;
            continue;
        }
        let word_before = std::mem::take(&mut previous);
        match byte {
            b'/' if lexer.starts_with("//") => lexer.rest_is(start, TokenKind::Comment),
            b'/' if lexer.starts_with("/*") => {
                lexer.pos += 2;
                state = block_comment(lexer, start, 1);
                if state != Rust::Code {
                    return state;
                }
            }
            b'"' => {
                lexer.pos += 1;
                let closed = lexer.quoted(b'"');
                lexer.push(start, TokenKind::String);
                if !closed {
                    return Rust::Str;
                }
            }
            b'\'' => char_or_lifetime(lexer),
            b'#' if lexer.starts_with("#[") || lexer.starts_with("#![") => attribute(lexer),
            _ if byte.is_ascii_digit() => lexer.number_in_code(),
            _ if is_word_start(byte) => {
                if let Some(next) = string_with_prefix(lexer) {
                    if next != Rust::Code {
                        return next;
                    }
                    continue;
                }
                // A raw name, `r#type`, is a name whatever the word.
                let raw = lexer.starts_with("r#");
                if raw {
                    lexer.pos += 2;
                }
                let word = lexer.word();
                let kind = if raw {
                    TokenKind::Variable
                } else {
                    word_kind(lexer, word, word_before)
                };
                if kind == TokenKind::Function && lexer.peek() == Some(b'!') {
                    // The `!` of a macro is part of its name.
                    lexer.pos += 1;
                }
                lexer.push(start, kind);
                previous = word;
            }
            _ => lexer.pos += 1,
        }
    }
}

/// What kind of token the word just read is.
fn word_kind(lexer: &Lexer, word: &str, word_before: &str) -> TokenKind {
    if CONTROL.contains(&word) {
        return TokenKind::Control;
    }
    if KEYWORDS.contains(&word) {
        return TokenKind::Keyword;
    }
    if TYPES.contains(&word) {
        return TokenKind::Type;
    }
    let is_macro = lexer.peek() == Some(b'!') && lexer.at(1) != Some(b'=');
    if word_before == "fn" || is_macro {
        return TokenKind::Function;
    }
    name_kind(word, lexer.next_after_spaces() == Some(b'('))
}

/// Reads a block comment from inside it, `depth` comments deep; `start` is
/// where its colour starts.
fn block_comment(lexer: &mut Lexer, start: usize, mut depth: u8) -> Rust {
    while lexer.peek().is_some() {
        if lexer.starts_with("*/") {
            lexer.pos += 2;
            depth -= 1;
            if depth == 0 {
                lexer.push(start, TokenKind::Comment);
                return Rust::Code;
            }
        } else if lexer.starts_with("/*") {
            lexer.pos += 2;
            depth = depth.saturating_add(1);
        } else {
            lexer.pos += 1;
        }
    }
    lexer.push(start, TokenKind::Comment);
    Rust::BlockComment(depth)
}

/// Reads up to and over the quote and `hashes` `#` that close a raw
/// string. Returns whether they were found; if not, everything is read.
fn raw_string_end(lexer: &mut Lexer, hashes: u8) -> bool {
    let hashes = hashes as usize;
    while let Some(byte) = lexer.peek() {
        lexer.pos += 1;
        if byte == b'"' {
            let rest = lexer.rest();
            if rest.len() >= hashes && rest[..hashes].iter().all(|byte| *byte == b'#') {
                lexer.pos += hashes;
                return true;
            }
        }
    }
    false
}

/// Reads a string that starts with letters here (`b"…"`, `r#"…"#`,
/// `br"…"`, `c"…"`) or a byte (`b'x'`), if one does. Returns what follows
/// it.
fn string_with_prefix(lexer: &mut Lexer) -> Option<Rust> {
    let start = lexer.pos;
    let rest = lexer.rest();
    let letters = rest
        .iter()
        .take_while(|byte| matches!(byte, b'b' | b'c' | b'r'))
        .count();
    let prefix = &rest[..letters];
    if !matches!(prefix, b"b" | b"c" | b"r" | b"br" | b"cr") {
        return None;
    }
    let raw = prefix.ends_with(b"r");
    let hashes = if raw {
        rest[letters..]
            .iter()
            .take_while(|byte| **byte == b'#')
            .count()
    } else {
        0
    };
    let quote = rest.get(letters + hashes).copied();
    if prefix == b"b" && quote == Some(b'\'') {
        lexer.pos += 1;
        char_or_lifetime(lexer);
        // The `b` takes the colour of the character it goes with.
        if let Some(token) = lexer.out.last_mut()
            && token.range.start == start + 1
        {
            token.range.start = start;
        }
        return Some(Rust::Code);
    }
    if quote != Some(b'"') || hashes > u8::MAX as usize {
        return None;
    }
    lexer.pos += letters + hashes + 1;
    let (closed, open) = if raw {
        (
            raw_string_end(lexer, hashes as u8),
            Rust::RawStr(hashes as u8),
        )
    } else {
        (lexer.quoted(b'"'), Rust::Str)
    };
    lexer.push(start, TokenKind::String);
    Some(if closed { Rust::Code } else { open })
}

/// Reads what a `'` starts: a character, `'a'`, or a lifetime or label,
/// `'a`.
fn char_or_lifetime(lexer: &mut Lexer) {
    let start = lexer.pos;
    lexer.pos += 1;
    if lexer.peek() == Some(b'\\') {
        lexer.quoted(b'\'');
        return lexer.push(start, TokenKind::String);
    }
    // One character, then a closing quote, is a character.
    let length = lexer.text[lexer.pos..lexer.end]
        .chars()
        .next()
        .map_or(0, char::len_utf8);
    if length > 0 && lexer.at(length) == Some(b'\'') {
        lexer.pos += length + 1;
        return lexer.push(start, TokenKind::String);
    }
    while lexer.peek().is_some_and(is_word) {
        lexer.pos += 1;
    }
    lexer.push(start, TokenKind::Keyword);
}

/// Reads an attribute, `#[…]`, up to the bracket that closes it; just its
/// opening if that is not on this line.
fn attribute(lexer: &mut Lexer) {
    let start = lexer.pos;
    let open = start + lexer.rest().iter().position(|byte| *byte == b'[').unwrap();
    let mut depth = 0;
    let mut index = open;
    while index < lexer.end {
        match lexer.bytes[index] {
            b'[' => depth += 1,
            b']' => {
                depth -= 1;
                if depth == 0 {
                    lexer.pos = index + 1;
                    return lexer.push(start, TokenKind::Attribute);
                }
            }
            b'"' => {
                // A bracket in a string does not count.
                index += 1;
                while index < lexer.end && lexer.bytes[index] != b'"' {
                    if lexer.bytes[index] == b'\\' {
                        index += 1;
                    }
                    index += 1;
                }
            }
            _ => {}
        }
        index += 1;
    }
    lexer.pos = open + 1;
    lexer.push(start, TokenKind::Attribute);
}
