//! Go.
//!
//! Not handled: what a name is where only the grammar says. A name with
//! a capital is a type unless a type or a `:` follows it (`Name string`,
//! `Name: "x"`), so a value such as `ErrNotFound` is a type, and the type
//! of `case Circle:` and a type parameter (`[T any]`) are names. A type
//! of another package (`http.Request`) is told from a field (`r.Body`)
//! only by what is around it: after a name, a `]`, a `)`, a `*` or `...`,
//! or before a `{` with no space; so it is a name in `x.(io.Reader)` and
//! in a list of results, and the field of `*p.Next` is a type. A
//! conversion (`Celsius(x)`) is a function, a generic call
//! (`Map[int](x)`) is a type, and a type with a small letter is a name
//! except straight after `type`.

use super::{Lexer, TokenKind, is_word, is_word_start, name_kind};

/// What a line of Go starts inside.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Go {
    #[default]
    Code,
    BlockComment,
    /// A raw string, in backticks.
    RawStr,
}

const CONTROL: [&str; 15] = [
    "if",
    "else",
    "for",
    "range",
    "switch",
    "case",
    "default",
    "select",
    "return",
    "break",
    "continue",
    "goto",
    "fallthrough",
    "defer",
    "go",
];
const KEYWORDS: [&str; 14] = [
    "func",
    "var",
    "const",
    "type",
    "struct",
    "interface",
    "map",
    "chan",
    "package",
    "import",
    // Not words of the language, but values that are always there.
    "true",
    "false",
    "nil",
    "iota",
];
const TYPES: [&str; 22] = [
    "bool",
    "byte",
    "rune",
    "string",
    "error",
    "any",
    "comparable",
    "int",
    "int8",
    "int16",
    "int32",
    "int64",
    "uint",
    "uint8",
    "uint16",
    "uint32",
    "uint64",
    "uintptr",
    "float32",
    "float64",
    "complex64",
    "complex128",
];

/// Reads a line of Go that starts inside `state`.
pub(super) fn go(lexer: &mut Lexer, mut state: Go) -> Go {
    // The word before, to tell the names that `func` and `type` give.
    let mut previous = "";
    // Where a name ended that stands where a type goes: a type of that
    // package may follow its dot.
    let mut package_end = None;
    loop {
        match state {
            Go::BlockComment => {
                if !lexer.comment(lexer.pos, "*/") {
                    return state;
                }
            }
            Go::RawStr => {
                let start = lexer.pos;
                let closed = lexer.skip_past("`");
                lexer.push(start, TokenKind::String);
                if !closed {
                    return state;
                }
            }
            Go::Code => {}
        }
        state = Go::Code;
        let Some(byte) = lexer.peek() else {
            return Go::Code;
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
                if !lexer.comment(start, "*/") {
                    return Go::BlockComment;
                }
            }
            b'`' => {
                lexer.pos += 1;
                let closed = lexer.skip_past("`");
                lexer.push(start, TokenKind::String);
                if !closed {
                    return Go::RawStr;
                }
            }
            // A string in plain quotes, and a rune, end with their line.
            b'"' | b'\'' => {
                lexer.pos += 1;
                lexer.quoted(byte);
                lexer.push(start, TokenKind::String);
            }
            _ if lexer.at_number() => number(lexer),
            _ if is_word_start(byte) => {
                let after_dot = after_dot(lexer, start);
                let of_package = after_dot && package_end == Some(start - 1);
                let type_place = !after_dot && is_type_place(lexer, start, word_before);
                let word = lexer.word();
                let kind = if after_dot {
                    selected_kind(lexer, word, of_package)
                } else {
                    word_kind(lexer, word, word_before)
                };
                lexer.push(start, kind);
                if type_place {
                    package_end = Some(lexer.pos);
                }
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
    if word_before == "type" {
        return TokenKind::Type;
    }
    // Functions that others may call start with a capital, so that says
    // nothing about what they are.
    if word_before == "func" || lexer.next_after_spaces() == Some(b'(') {
        return TokenKind::Function;
    }
    if is_declared(lexer) {
        return TokenKind::Variable;
    }
    name_kind(word, false)
}

/// Whether the name just read is given a type or a value by what follows:
/// `Name string`, `Next *Node`, `Name: "x"`. A type is never followed so.
fn is_declared(lexer: &Lexer) -> bool {
    let rest = lexer.rest();
    let after = rest.trim_ascii_start();
    if after.len() == rest.len() {
        return rest.starts_with(b":");
    }
    after
        .first()
        .is_some_and(|byte| is_word_start(*byte) || matches!(byte, b'*' | b'['))
        && !after.starts_with(b"struct")
        && !after.starts_with(b"interface")
}

/// What kind of token the word just read after a dot is. `of_package`
/// says that it and the name before the dot stand where a type goes.
fn selected_kind(lexer: &Lexer, word: &str, of_package: bool) -> TokenKind {
    if lexer.next_after_spaces() == Some(b'(') {
        return TokenKind::Function;
    }
    // `http.Client{` makes one; `if c.Done {` has a space.
    if of_package || lexer.peek() == Some(b'{') {
        return name_kind(word, false);
    }
    TokenKind::Variable
}

/// Whether the name at `start` comes after the dot of `a.b`, not after
/// the dots of `...`.
fn after_dot(lexer: &Lexer, start: usize) -> bool {
    let before = lexer.bytes[..start].trim_ascii_end();
    before.ends_with(b".") && !before.ends_with(b"..")
}

/// Whether the name at `start` stands where a type goes, as far as what
/// is before it on the line tells.
fn is_type_place(lexer: &Lexer, start: usize, word_before: &str) -> bool {
    // `w http.ResponseWriter`, `chan time.Time`: straight after a name.
    if !word_before.is_empty() {
        return word_before == "chan"
            || !(CONTROL.contains(&word_before) || KEYWORDS.contains(&word_before));
    }
    let before = &lexer.bytes[..start];
    match before.last() {
        // A pointer, `r *http.Request`, has its star against the name
        // and not against what is before; `a*b.X` and `a * b.X` multiply.
        Some(b'*') => !before[..before.len() - 1]
            .last()
            .is_some_and(|byte| is_word(*byte) || matches!(byte, b')' | b'}' | b'"' | b'`')),
        // `[]time.Duration`, `) http.Handler`, `...grpc.Option`.
        _ => matches!(lexer.before_spaces(start), Some(b']' | b')' | b'.')),
    }
}

/// Reads a number: `1_000`, `0x1F`, `0o17`, `0b101`, `1.5e-3`, `0x1p-2`,
/// `2i`.
fn number(lexer: &mut Lexer) {
    let start = lexer.pos;
    let hex = lexer.starts_with("0x") || lexer.starts_with("0X");
    let is_exponent = |byte: u8| {
        if hex {
            matches!(byte, b'p' | b'P')
        } else {
            matches!(byte, b'e' | b'E')
        }
    };
    let mut seen_dot = false;
    let mut seen_exponent = false;
    while let Some(byte) = lexer.peek() {
        let before = if lexer.pos > start {
            lexer.bytes[lexer.pos - 1]
        } else {
            0
        };
        let part = match byte {
            b'.' => !seen_dot && !seen_exponent && lexer.at(1) != Some(b'.'),
            b'+' | b'-' => {
                is_exponent(before) && lexer.at(1).is_some_and(|next| next.is_ascii_digit())
            }
            b'_' => true,
            _ => byte.is_ascii_alphanumeric(),
        };
        if !part {
            break;
        }
        seen_dot |= byte == b'.';
        seen_exponent |= is_exponent(byte);
        lexer.pos += 1;
    }
    lexer.push(start, TokenKind::Number);
}
