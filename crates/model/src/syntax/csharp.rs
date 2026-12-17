//! C#.
//!
//! Not handled: code in the braces of an interpolated string (the whole
//! string is one colour, and a quote inside the braces ends it early),
//! attributes in square brackets, and generic method calls (`Parse<T>()`
//! is a name, not a function).

use super::{Lexer, TokenKind, is_word_start, name_kind};

/// What a line of C# starts inside.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Cs {
    #[default]
    Code,
    BlockComment,
    /// A verbatim string, `@"…"`, in which `""` is a quote.
    Verbatim,
    /// A raw string, opened and closed by this many quotes.
    Raw(u8),
}

const CONTROL: [&str; 19] = [
    "if", "else", "switch", "case", "default", "for", "foreach", "while", "do", "break",
    "continue", "return", "throw", "try", "catch", "finally", "goto", "yield", "await",
];
const KEYWORDS: [&str; 61] = [
    "abstract",
    "as",
    "base",
    "checked",
    "class",
    "const",
    "delegate",
    "enum",
    "event",
    "explicit",
    "extern",
    "false",
    "fixed",
    "implicit",
    "in",
    "interface",
    "internal",
    "is",
    "lock",
    "namespace",
    "new",
    "null",
    "operator",
    "out",
    "override",
    "params",
    "private",
    "protected",
    "public",
    "readonly",
    "ref",
    "sealed",
    "sizeof",
    "stackalloc",
    "static",
    "struct",
    "this",
    "true",
    "typeof",
    "unchecked",
    "unsafe",
    "using",
    "virtual",
    "volatile",
    "var",
    // Words of the language only in some places, but seldom names.
    "async",
    "get",
    "set",
    "init",
    "partial",
    "record",
    "where",
    "when",
    "nameof",
    "required",
    "global",
    "not",
    "and",
    "or",
    "add",
    "remove",
];
const TYPES: [&str; 19] = [
    "bool", "byte", "sbyte", "char", "decimal", "double", "float", "int", "uint", "long", "ulong",
    "short", "ushort", "object", "string", "void", "nint", "nuint", "dynamic",
];

/// Reads a line of C# that starts inside `state`.
pub(super) fn csharp(lexer: &mut Lexer, mut state: Cs) -> Cs {
    // The word before, to tell a type that `new` makes from a call.
    let mut previous = "";
    let mut first = true;
    loop {
        match state {
            Cs::BlockComment => {
                if !lexer.comment(lexer.pos, "*/") {
                    return state;
                }
            }
            Cs::Verbatim => {
                let start = lexer.pos;
                let closed = verbatim_end(lexer);
                lexer.push(start, TokenKind::String);
                if !closed {
                    return state;
                }
            }
            Cs::Raw(quotes) => {
                let start = lexer.pos;
                let closed = raw_end(lexer, quotes);
                lexer.push(start, TokenKind::String);
                if !closed {
                    return state;
                }
            }
            Cs::Code => {}
        }
        state = Cs::Code;
        let Some(byte) = lexer.peek() else {
            return Cs::Code;
        };
        let start = lexer.pos;
        if matches!(byte, b' ' | b'\t') {
            lexer.pos += 1;
            continue;
        }
        let was_first = std::mem::replace(&mut first, false);
        let word_before = std::mem::take(&mut previous);
        match byte {
            b'/' if lexer.starts_with("//") => lexer.rest_is(start, TokenKind::Comment),
            b'/' if lexer.starts_with("/*") => {
                lexer.pos += 2;
                if !lexer.comment(start, "*/") {
                    return Cs::BlockComment;
                }
            }
            // `#if`, `#region` and the like, which start a line.
            b'#' if was_first => {
                lexer.pos += 1;
                lexer.skip_spaces();
                lexer.word();
                lexer.push(start, TokenKind::Control);
            }
            b'"' | b'$' | b'@' => match string(lexer) {
                Some(Cs::Code) => {}
                Some(open) => return open,
                // `@class` is a name whatever the word.
                None if byte == b'@' && lexer.at(1).is_some_and(is_word_start) => {
                    lexer.pos += 1;
                    lexer.word();
                    lexer.push(start, TokenKind::Variable);
                }
                None => lexer.pos += 1,
            },
            b'\'' => {
                lexer.pos += 1;
                lexer.quoted(b'\'');
                lexer.push(start, TokenKind::String);
            }
            _ if lexer.at_number() => lexer.number_in_code(),
            _ if is_word_start(byte) => {
                let after_dot = lexer.before_spaces(start) == Some(b'.');
                let word = lexer.word();
                let kind = word_kind(lexer, word, word_before, after_dot);
                lexer.push(start, kind);
                previous = word;
            }
            _ => lexer.pos += 1,
        }
    }
}

/// What kind of token the word just read is.
fn word_kind(lexer: &Lexer, word: &str, word_before: &str, after_dot: bool) -> TokenKind {
    let called = lexer.next_after_spaces() == Some(b'(');
    if after_dot {
        // Methods and properties start with a capital here, so that says
        // nothing about what they are.
        return if called {
            TokenKind::Function
        } else {
            TokenKind::Variable
        };
    }
    if CONTROL.contains(&word) {
        return TokenKind::Control;
    }
    if KEYWORDS.contains(&word) {
        return TokenKind::Keyword;
    }
    if TYPES.contains(&word) {
        return TokenKind::Type;
    }
    if called && word_before != "new" {
        return TokenKind::Function;
    }
    name_kind(word, false)
}

/// Reads a string that starts here, with whatever `$` and `@` go before
/// its quotes, if one does. Returns what follows it.
fn string(lexer: &mut Lexer) -> Option<Cs> {
    let start = lexer.pos;
    let rest = lexer.rest();
    let marks = rest
        .iter()
        .take_while(|byte| matches!(byte, b'$' | b'@'))
        .count();
    let verbatim = rest[..marks].contains(&b'@');
    let quotes = rest[marks..]
        .iter()
        .take_while(|byte| **byte == b'"')
        .count();
    if quotes == 0 {
        return None;
    }
    let (closed, open) = if quotes >= 3 && !verbatim {
        // A raw string: closed by as many quotes as opened it. All of
        // them here already is an empty one.
        let count = quotes.min(u8::MAX as usize) as u8;
        lexer.pos += marks + quotes;
        let closed = quotes >= 6 || raw_end(lexer, count);
        (closed, Cs::Raw(count))
    } else if verbatim {
        lexer.pos += marks + 1;
        (verbatim_end(lexer), Cs::Verbatim)
    } else {
        lexer.pos += marks + 1;
        // A string in plain quotes ends with its line.
        lexer.quoted(b'"');
        (true, Cs::Code)
    };
    lexer.push(start, TokenKind::String);
    Some(if closed { Cs::Code } else { open })
}

/// Reads up to and over the quote that closes a verbatim string, in which
/// two quotes are a quote. Returns whether it was found.
fn verbatim_end(lexer: &mut Lexer) -> bool {
    while let Some(byte) = lexer.peek() {
        lexer.pos += 1;
        if byte == b'"' {
            if lexer.peek() == Some(b'"') {
                lexer.pos += 1;
            } else {
                return true;
            }
        }
    }
    false
}

/// Reads up to and over the `quotes` quotes that close a raw string.
/// Returns whether they were found; if not, everything is read.
fn raw_end(lexer: &mut Lexer, quotes: u8) -> bool {
    let quotes = quotes as usize;
    while lexer.peek().is_some() {
        let run = lexer
            .rest()
            .iter()
            .take_while(|byte| **byte == b'"')
            .count();
        if run >= quotes {
            lexer.pos += run;
            return true;
        }
        lexer.pos += run.max(1);
    }
    false
}
