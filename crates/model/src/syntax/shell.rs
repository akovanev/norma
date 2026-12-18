//! Shell scripts: sh, bash, zsh, ksh.
//!
//! Not handled: what is inside `$(…)` and backticks is read as code, but
//! only `$(` is coloured, and inside double quotes all of it stays the
//! colour of the string; a `${…}` that runs over lines (only its line is
//! coloured); arithmetic (`$(( 1 << n ))` with a name after `<<` is
//! taken for a heredoc); a delimiter quoted in part (`E"O"F`); a second
//! heredoc on the same line (only the first is read); a heredoc whose
//! line also leaves a quote open (the quote wins); `$'…'` that runs over
//! lines (its escapes are not read after the first line). Keywords and
//! builtins are coloured only where a command starts, as far as the line
//! tells: a command carried on from the line before by a `\` is not
//! known as one, and the word after a `)` is taken for a command
//! (`echo $(date) done`).

use super::{Lexer, Token, TokenKind};

/// What a line of a shell script starts inside.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Sh {
    #[default]
    Code,
    /// A string in double quotes, which may run over lines.
    Double,
    /// A string in single quotes, which may run over lines.
    Single,
    /// The lines of a heredoc, up to the one that is its delimiter: `len`
    /// bytes whose hash is `hash` (the delimiter itself would not fit in
    /// a state that is kept for every line). `tabs` says that tabs at the
    /// start of a line are taken away first (`<<-`), `expand` that
    /// variables are expanded in it (the delimiter was not quoted).
    Heredoc {
        hash: u32,
        len: u16,
        tabs: bool,
        expand: bool,
    },
}

/// Words that steer the flow. `in` is one only after `for`, `select` and
/// `case`.
const CONTROL: [&str; 17] = [
    "if", "then", "else", "elif", "fi", "for", "while", "until", "do", "done", "case", "esac",
    "select", "break", "continue", "return", "exit",
];
/// Words of the language that are not about the flow.
const KEYWORDS: [&str; 9] = [
    "function", "time", "coproc", "[[", "local", "export", "readonly", "declare", "typeset",
];
/// Words after which the names that follow are declared: `local a b=1`.
const DECLARING: [&str; 6] = ["local", "export", "readonly", "declare", "typeset", "unset"];
/// Words after which a command starts again.
const COMMAND_AFTER: [&str; 10] = [
    "if", "then", "else", "elif", "while", "until", "do", "time", "!", "{",
];
const BUILTINS: [&str; 47] = [
    "echo",
    "printf",
    "read",
    "cd",
    "pwd",
    "pushd",
    "popd",
    "dirs",
    "source",
    ".",
    "eval",
    "exec",
    "trap",
    "set",
    "unset",
    "shift",
    "getopts",
    "test",
    "[",
    "true",
    "false",
    "alias",
    "unalias",
    "type",
    "command",
    "builtin",
    "hash",
    "wait",
    "kill",
    "jobs",
    "bg",
    "fg",
    "umask",
    "ulimit",
    "let",
    "shopt",
    "mapfile",
    "readarray",
    "complete",
    "compgen",
    "disown",
    "enable",
    "help",
    "history",
    "logout",
    "caller",
    "bind",
];

/// Whether `byte` ends a word: a blank or a character the shell splits
/// commands at.
fn is_separator(byte: u8) -> bool {
    matches!(
        byte,
        b' ' | b'\t' | b';' | b'&' | b'|' | b'(' | b')' | b'<' | b'>'
    )
}

/// Whether `byte` is part of a plain word: not a separator, and starts
/// nothing of its own (a quote, a variable, an escape).
fn is_plain(byte: u8) -> bool {
    !is_separator(byte) && !matches!(byte, b'\'' | b'"' | b'$' | b'\\' | b'`')
}

fn is_name_start(byte: u8) -> bool {
    byte.is_ascii_alphabetic() || byte == b'_'
}

fn is_name(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// FNV-1a, enough to tell a delimiter from the lines of its heredoc.
fn hash(bytes: &[u8]) -> u32 {
    bytes.iter().fold(0x811c_9dc5, |hash, byte| {
        (hash ^ u32::from(*byte)).wrapping_mul(0x0100_0193)
    })
}

/// Steps over a `\` and the character after it, whole, however many
/// bytes it takes.
fn escape(lexer: &mut Lexer) {
    lexer.pos += 1;
    let length = lexer
        .text
        .get(lexer.pos..lexer.end)
        .and_then(|rest| rest.chars().next())
        .map_or(0, char::len_utf8);
    lexer.advance(length);
}

/// Reads a line of a shell script that starts inside `state`.
pub(super) fn shell(lexer: &mut Lexer, state: Sh) -> Sh {
    match state {
        Sh::Heredoc { .. } => return heredoc_line(lexer, state),
        Sh::Double => {
            if !string_body(lexer, 0, true, true) {
                return Sh::Double;
            }
        }
        Sh::Single => {
            let closed = lexer.skip_past("'");
            lexer.push(0, TokenKind::String);
            if !closed {
                return Sh::Single;
            }
        }
        Sh::Code => {}
    }
    code(lexer)
}

/// Reads code, up to the end of the line or a quote left open.
fn code(lexer: &mut Lexer) -> Sh {
    // Whether a command starts at the next word.
    let mut command = lexer.pos == 0;
    // Whether the value of a name is being read (`A=1 cmd`): it is not
    // the command, and the command is still to come.
    let mut assigning = false;
    // Whether the words are names being declared: `local a=1 b`.
    let mut declaring = false;
    // Whether an `in` is awaited: after `for`, `select` and `case`.
    let mut awaiting_in = false;
    let mut previous = "";
    let mut heredoc = None;
    while let Some(byte) = lexer.peek() {
        let start = lexer.pos;
        match byte {
            b' ' | b'\t' => {
                lexer.pos += 1;
                assigning = false;
            }
            b'#' if start == 0 || is_separator(lexer.bytes[start - 1]) => {
                lexer.rest_is(start, TokenKind::Comment);
            }
            b'\'' => {
                lexer.pos += 1;
                let closed = lexer.skip_past("'");
                lexer.push(start, TokenKind::String);
                if !closed {
                    return Sh::Single;
                }
                command &= assigning;
            }
            b'"' => {
                lexer.pos += 1;
                if !string_body(lexer, start, true, true) {
                    return Sh::Double;
                }
                command &= assigning;
            }
            // A string with escapes: `$'\n'`.
            b'$' if lexer.at(1) == Some(b'\'') => {
                lexer.pos += 2;
                let closed = lexer.quoted(b'\'');
                lexer.push(start, TokenKind::String);
                if !closed {
                    return Sh::Single;
                }
                command &= assigning;
            }
            b'$' => {
                // A command starts inside `$(`.
                if lexer.at(1) == Some(b'(') {
                    command = true;
                } else {
                    command &= assigning;
                }
                if !dollar(lexer) {
                    lexer.pos += 1;
                }
            }
            b'`' => {
                lexer.pos += 1;
                command = true;
            }
            b'\\' => escape(lexer),
            b'<' if lexer.starts_with("<<<") => lexer.pos += 3,
            b'<' if lexer.starts_with("<<") => {
                let found = heredoc_start(lexer);
                if heredoc.is_none() {
                    heredoc = found;
                }
            }
            // Redirections, which split no command: `2>&1`, `&>`, `>|`.
            b'<' | b'>' => {
                lexer.pos += 1;
                if matches!(lexer.peek(), Some(b'&' | b'|')) {
                    lexer.pos += 1;
                }
            }
            b'&' if lexer.at(1) == Some(b'>') => lexer.pos += 2,
            b';' | b'&' | b'|' | b'(' | b')' => {
                lexer.pos += 1;
                command = true;
                assigning = false;
                declaring = false;
                awaiting_in = false;
            }
            _ if assigning => {
                while lexer.peek().is_some_and(is_plain) {
                    lexer.pos += 1;
                }
                if lexer.pos == start {
                    lexer.pos += 1;
                }
            }
            _ => {
                if (command || declaring)
                    && let Some(length) = assignment(lexer)
                {
                    lexer.pos += length;
                    lexer.push(start, TokenKind::Variable);
                    assigning = true;
                    continue;
                }
                while lexer.peek().is_some_and(is_plain) {
                    lexer.pos += 1;
                }
                if lexer.pos == start {
                    lexer.pos += 1;
                    continue;
                }
                let text = lexer.text;
                let word = text.get(start..lexer.pos).unwrap_or("");
                let word_before = std::mem::replace(&mut previous, word);
                let at_command = std::mem::take(&mut command);
                if at_command {
                    declaring = DECLARING.contains(&word);
                }
                let kind = if at_command && CONTROL.contains(&word) {
                    awaiting_in = matches!(word, "for" | "select" | "case");
                    Some(TokenKind::Control)
                } else if word == "in" && awaiting_in {
                    awaiting_in = false;
                    Some(TokenKind::Control)
                } else if (at_command && KEYWORDS.contains(&word)) || word == "]]" {
                    Some(TokenKind::Keyword)
                } else if is_number(word) {
                    Some(TokenKind::Number)
                } else if word_before == "function"
                    || (at_command && (BUILTINS.contains(&word) || defines_function(lexer.rest())))
                {
                    Some(TokenKind::Function)
                } else if (declaring || matches!(word_before, "for" | "select"))
                    && word.bytes().next().is_some_and(is_name_start)
                    && word.bytes().all(is_name)
                {
                    Some(TokenKind::Variable)
                } else {
                    None
                };
                if at_command && COMMAND_AFTER.contains(&word) {
                    command = true;
                }
                if let Some(kind) = kind {
                    lexer.push(start, kind);
                }
            }
        }
    }
    heredoc.unwrap_or(Sh::Code)
}

/// Whether `word` is a number: digits, maybe with a dot between them.
fn is_number(word: &str) -> bool {
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    match word.split_once('.') {
        Some((whole, fraction)) => digits(whole) && digits(fraction),
        None => digits(word),
    }
}

/// Whether what follows a name defines a function of it: `()`.
fn defines_function(rest: &[u8]) -> bool {
    rest.trim_ascii_start()
        .strip_prefix(b"(")
        .is_some_and(|inside| inside.trim_ascii_start().starts_with(b")"))
}

/// The length of the name that is given a value here, if one is:
/// `name=`, `name+=`, `name[…]=`.
fn assignment(lexer: &Lexer) -> Option<usize> {
    let rest = lexer.rest();
    if !rest.first().copied().is_some_and(is_name_start) {
        return None;
    }
    let length = rest.iter().take_while(|byte| is_name(**byte)).count();
    let mut after = &rest[length..];
    if after.starts_with(b"[") {
        let close = after.iter().position(|byte| *byte == b']')?;
        after = &after[close + 1..];
    }
    let after = after.strip_prefix(b"+").unwrap_or(after);
    after.starts_with(b"=").then_some(length)
}

/// Reads a variable at a `$`, if one is there: `$name`, `$1`, `$@`,
/// `${…}`, or the opening of `$(` and `$((`. Returns whether one was.
fn dollar(lexer: &mut Lexer) -> bool {
    let start = lexer.pos;
    let rest = lexer.rest();
    let length = match rest.get(1).copied() {
        Some(b'{') => {
            // Up to the brace that closes it, or the end of the line.
            let mut depth = 0usize;
            let mut length = rest.len();
            for (index, &byte) in rest.iter().enumerate().skip(1) {
                match byte {
                    b'{' => depth += 1,
                    b'}' => {
                        depth -= 1;
                        if depth == 0 {
                            length = index + 1;
                            break;
                        }
                    }
                    _ => {}
                }
            }
            length
        }
        Some(b'(') if rest.get(2) == Some(&b'(') => 3,
        Some(b'(') => 2,
        Some(byte) if is_name_start(byte) => {
            1 + rest[1..].iter().take_while(|byte| is_name(**byte)).count()
        }
        Some(byte) if byte.is_ascii_digit() => 2,
        Some(b'@' | b'*' | b'#' | b'?' | b'$' | b'!' | b'-') => 2,
        _ => return false,
    };
    lexer.advance(length);
    lexer.push(start, TokenKind::Variable);
    true
}

/// Reads the inside of a string in double quotes (`quoted`), or a line
/// of a heredoc, colouring the variables in it if they are expanded; its
/// colour starts at `start`. Returns whether the closing quote was
/// found.
fn string_body(lexer: &mut Lexer, mut start: usize, quoted: bool, expand: bool) -> bool {
    while let Some(byte) = lexer.peek() {
        match byte {
            b'\\' if expand => escape(lexer),
            b'"' if quoted => {
                lexer.pos += 1;
                lexer.push(start, TokenKind::String);
                return true;
            }
            b'$' if expand => {
                let at = lexer.pos;
                if dollar(lexer) {
                    // The string before the variable goes before it.
                    let variable = lexer.out.pop();
                    if start < at {
                        lexer.out.push(Token {
                            range: start..at,
                            kind: TokenKind::String,
                        });
                    }
                    lexer.out.extend(variable);
                    start = lexer.pos;
                } else {
                    lexer.pos += 1;
                }
            }
            _ => lexer.pos += 1,
        }
    }
    lexer.push(start, TokenKind::String);
    false
}

/// Reads what `<<` starts: the delimiter of a heredoc. Returns the state
/// the lines after this one start in, if it is one.
fn heredoc_start(lexer: &mut Lexer) -> Option<Sh> {
    lexer.pos += 2;
    let tabs = lexer.peek() == Some(b'-');
    if tabs {
        lexer.pos += 1;
    }
    lexer.skip_spaces();
    let start = lexer.pos;
    let (delimiter, expand) = match lexer.peek()? {
        quote @ (b'\'' | b'"') => {
            let inside = lexer.pos + 1;
            let close = lexer.rest()[1..].iter().position(|byte| *byte == quote)?;
            lexer.pos = inside + close + 1;
            (inside..inside + close, false)
        }
        byte => {
            let escaped = byte == b'\\';
            if escaped {
                lexer.pos += 1;
            }
            let inside = lexer.pos;
            while lexer.peek().is_some_and(is_plain) {
                lexer.pos += 1;
            }
            // `<<2` is far likelier to be a shift than a heredoc.
            if lexer.pos == inside || lexer.bytes[inside].is_ascii_digit() {
                return None;
            }
            (inside..lexer.pos, !escaped)
        }
    };
    lexer.push(start, TokenKind::String);
    let delimiter = &lexer.bytes[delimiter];
    Some(Sh::Heredoc {
        hash: hash(delimiter),
        len: u16::try_from(delimiter.len()).ok()?,
        tabs,
        expand,
    })
}

/// Reads a line of a heredoc: a line of it, or the delimiter that ends
/// it.
fn heredoc_line(lexer: &mut Lexer, state: Sh) -> Sh {
    let Sh::Heredoc {
        hash: delimiter,
        len,
        tabs,
        expand,
    } = state
    else {
        return state;
    };
    let mut line = lexer.rest();
    line = line.strip_suffix(b"\r").unwrap_or(line);
    if tabs {
        let leading = line.iter().take_while(|byte| **byte == b'\t').count();
        line = &line[leading..];
    }
    if line.len() == usize::from(len) && hash(line) == delimiter {
        lexer.rest_is(0, TokenKind::String);
        return Sh::Code;
    }
    if expand {
        string_body(lexer, 0, false, true);
    } else {
        lexer.rest_is(0, TokenKind::String);
    }
    state
}
