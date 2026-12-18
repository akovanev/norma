//! Syntax colouring: splits a line of code into tokens by kind, for Python,
//! JavaScript, TypeScript, JSON, HTML, Markdown, Rust, C#, Go and shell
//! scripts.
//!
//! Each language has a small hand-written lexer that reads one line at a
//! time. What a line starts inside (a block comment, a triple-quoted
//! string, a `<script>`) is carried from the line before as a [`State`],
//! and [`Highlighter`] remembers those, so that only the lines being drawn
//! are read, plus once the ones above them.
//!
//! The lexers are shallow on purpose: they know words and brackets, not
//! grammar. See the notes on each for what they leave out.

mod csharp;
mod go;
mod rust;
mod shell;

use std::{ops::Range, path::Path};

use self::{csharp::Cs, go::Go, rust::Rust, shell::Sh};
use crate::buffer::Buffer;

/// A line longer than this many bytes is not coloured: it would be read in
/// full every time it is drawn.
const MAX_LEX_LEN: usize = 20_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    Python,
    JavaScript,
    TypeScript,
    Json,
    Html,
    Markdown,
    Rust,
    CSharp,
    Go,
    Shell,
}

impl Language {
    /// The language of the file at `path`, going by its extension, or by
    /// its whole name for the files a shell reads as it starts.
    pub fn of(path: &Path) -> Option<Self> {
        const NAMES: [&str; 13] = [
            ".bashrc",
            ".bash_profile",
            ".bash_login",
            ".bash_logout",
            ".bash_aliases",
            ".zshrc",
            ".zprofile",
            ".zshenv",
            ".zlogin",
            ".zlogout",
            ".kshrc",
            ".profile",
            ".envrc",
        ];
        const EXTENSIONS: [(&str, Language); 25] = [
            ("py", Language::Python),
            ("pyi", Language::Python),
            ("pyw", Language::Python),
            ("js", Language::JavaScript),
            ("mjs", Language::JavaScript),
            ("cjs", Language::JavaScript),
            ("jsx", Language::JavaScript),
            ("ts", Language::TypeScript),
            ("mts", Language::TypeScript),
            ("cts", Language::TypeScript),
            ("tsx", Language::TypeScript),
            ("json", Language::Json),
            ("jsonc", Language::Json),
            ("html", Language::Html),
            ("htm", Language::Html),
            ("md", Language::Markdown),
            ("markdown", Language::Markdown),
            ("rs", Language::Rust),
            ("cs", Language::CSharp),
            ("csx", Language::CSharp),
            ("go", Language::Go),
            ("sh", Language::Shell),
            ("bash", Language::Shell),
            ("zsh", Language::Shell),
            ("ksh", Language::Shell),
        ];
        let Some(extension) = path.extension() else {
            // A name that starts with a dot has no extension.
            let name = path.file_name()?.to_str()?;
            return NAMES.contains(&name).then_some(Language::Shell);
        };
        let extension = extension.to_str()?;
        EXTENSIONS
            .iter()
            .find(|(name, _)| extension.eq_ignore_ascii_case(name))
            .map(|(_, language)| *language)
    }

    /// The language of the file at `path` whose first line is `first_line`:
    /// by its name ([`Language::of`]), or, for a name with no extension,
    /// by the program its `#!` line names (`#!/bin/bash`,
    /// `#!/usr/bin/env zsh`).
    pub fn of_file(path: &Path, first_line: &str) -> Option<Self> {
        if let Some(language) = Self::of(path) {
            return Some(language);
        }
        if path.extension().is_some() {
            return None;
        }
        Self::of_shebang(first_line)
    }

    /// The language of the program a `#!` line names, if it is a shell.
    fn of_shebang(line: &str) -> Option<Self> {
        const SHELLS: [&str; 6] = ["sh", "bash", "zsh", "ksh", "dash", "ash"];
        let mut words = line.strip_prefix("#!")?.split_ascii_whitespace();
        let mut program = words.next()?.rsplit('/').next()?;
        // `env` runs the program named after it, past its options:
        // `#!/usr/bin/env -S bash -e`.
        if program == "env" {
            program = words.find(|word| !word.starts_with('-'))?;
        }
        SHELLS.contains(&program).then_some(Language::Shell)
    }

    /// The language called `name` where code is quoted in a text: after
    /// the fence of a block of code in Markdown.
    pub fn named(name: &str) -> Option<Self> {
        const NAMES: [(&str, Language); 27] = [
            ("python", Language::Python),
            ("py", Language::Python),
            ("javascript", Language::JavaScript),
            ("js", Language::JavaScript),
            ("jsx", Language::JavaScript),
            ("typescript", Language::TypeScript),
            ("ts", Language::TypeScript),
            ("tsx", Language::TypeScript),
            ("json", Language::Json),
            ("jsonc", Language::Json),
            ("html", Language::Html),
            ("xml", Language::Html),
            ("markdown", Language::Markdown),
            ("md", Language::Markdown),
            ("rust", Language::Rust),
            ("rs", Language::Rust),
            ("csharp", Language::CSharp),
            ("cs", Language::CSharp),
            ("c#", Language::CSharp),
            ("go", Language::Go),
            ("golang", Language::Go),
            ("sh", Language::Shell),
            ("bash", Language::Shell),
            ("shell", Language::Shell),
            ("zsh", Language::Shell),
            ("ksh", Language::Shell),
            ("shellscript", Language::Shell),
        ];
        NAMES
            .iter()
            .find(|(known, _)| name.eq_ignore_ascii_case(known))
            .map(|(_, language)| *language)
    }
}

/// The tokens of each line of `text`, which is code in `language` from
/// its first line on: for code that is shown and not edited.
pub fn tokens_of_text(language: Language, text: &str) -> Vec<Vec<Token>> {
    let mut state = State::default();
    text.split('\n')
        .map(|line| {
            let mut tokens = Vec::new();
            state = lex(language, state, line, &mut tokens);
            tokens
        })
        .collect()
}

/// Reads code in a language line after line, from its first line on,
/// carrying what each line ends inside to the next.
#[derive(Debug)]
pub struct LineLexer {
    language: Language,
    state: State,
}

impl LineLexer {
    pub fn new(language: Language) -> Self {
        Self {
            language,
            state: State::default(),
        }
    }

    /// Puts the tokens of `line`, the line after the last one read, in
    /// `tokens`, in order.
    pub fn tokens(&mut self, line: &str, tokens: &mut Vec<Token>) {
        tokens.clear();
        self.state = lex(self.language, self.state, line, tokens);
    }
}

/// What a piece of a line is, which decides its colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenKind {
    Comment,
    String,
    Number,
    /// Words of the language that declare or name things: `const`, `def`.
    Keyword,
    /// Words that steer the flow: `if`, `return`, `import`.
    Control,
    Function,
    Type,
    Variable,
    Regex,
    Tag,
    Attribute,
    Punctuation,
    Heading,
    Strong,
    Emphasis,
    Link,
}

/// A piece of a line: a range of its bytes, on character boundaries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub range: Range<usize>,
    pub kind: TokenKind,
}

/// What a line starts inside, left over from the lines before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum State {
    #[default]
    Plain,
    /// A Python triple-quoted string, opened with three of this quote.
    PyString(u8),
    Js(Js),
    Html(Html),
    Md(Md),
    Rust(Rust),
    Cs(Cs),
    Go(Go),
    Sh(Sh),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Js {
    #[default]
    Code,
    BlockComment,
    /// A template literal: `` `…` ``.
    Template,
}

/// What follows the `>` of the tag being read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum After {
    Text,
    Script,
    Style,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Html {
    Text,
    Comment,
    /// Inside a tag, after its name. `quote` is the quote of the attribute
    /// value being read, or 0.
    Tag {
        after: After,
        quote: u8,
    },
    Script(Js),
    Style {
        comment: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Md {
    Text,
    /// A fenced code block, opened with `len` of the character `mark`.
    Fence {
        mark: u8,
        len: u8,
    },
    Comment,
}

/// Remembers what each line of a file starts inside, as far down as has
/// been asked for, so that a line can be coloured without reading the whole
/// file above it again.
#[derive(Debug, Default)]
pub struct Highlighter {
    language: Option<Language>,
    /// `starts[n]` is what line `n` starts inside. Holds a prefix of the
    /// file's lines.
    starts: Vec<State>,
}

impl Highlighter {
    /// Sets the language to colour as; `None` colours nothing.
    pub fn set_language(&mut self, language: Option<Language>) {
        if self.language != language {
            self.language = language;
            self.starts.clear();
        }
    }

    /// Forgets what is known from `line` on. Call it when that line, or
    /// lines after it, were changed.
    pub fn invalidate_from(&mut self, line: usize) {
        self.starts.truncate(line + 1);
    }

    /// Whether line `line` can be coloured without first reading lines
    /// above it that have not been read yet.
    pub fn has_reached(&self, line: usize) -> bool {
        line <= self.starts.len()
    }

    /// Puts the tokens of line `line` of `buffer` in `tokens`, in order.
    /// What is not in a token is plain text.
    pub fn tokens(&mut self, buffer: &Buffer, line: usize, tokens: &mut Vec<Token>) {
        tokens.clear();
        let Some(language) = self.language else {
            return;
        };
        if self.starts.is_empty() {
            self.starts.push(State::default());
        }
        // Read the lines above that have not been read yet.
        while self.starts.len() <= line {
            let index = self.starts.len() - 1;
            let end = lex(language, self.starts[index], buffer.line(index), tokens);
            tokens.clear();
            self.starts.push(end);
        }
        let end = lex(language, self.starts[line], buffer.line(line), tokens);
        if self.starts.len() == line + 1 {
            self.starts.push(end);
        }
    }
}

/// Reads `line`, which starts inside `state`, adding its tokens to `out`.
/// Returns what the next line starts inside.
fn lex(language: Language, state: State, line: &str, out: &mut Vec<Token>) -> State {
    if line.len() > MAX_LEX_LEN {
        return state;
    }
    let lexer = &mut Lexer {
        text: line,
        bytes: line.as_bytes(),
        pos: 0,
        end: line.len(),
        out,
    };
    match language {
        Language::Python => {
            let quote = match state {
                State::PyString(quote) => Some(quote),
                _ => None,
            };
            python(lexer, quote)
        }
        Language::JavaScript | Language::TypeScript => {
            let state = match state {
                State::Js(state) => state,
                _ => Js::Code,
            };
            let typescript = language == Language::TypeScript;
            State::Js(javascript(lexer, state, typescript, false))
        }
        Language::Json => {
            let in_comment = state == State::Js(Js::BlockComment);
            if json(lexer, in_comment) {
                State::Js(Js::BlockComment)
            } else {
                State::Plain
            }
        }
        Language::Html => {
            let state = match state {
                State::Html(state) => state,
                _ => Html::Text,
            };
            State::Html(html(lexer, state))
        }
        Language::Markdown => {
            let state = match state {
                State::Md(state) => state,
                _ => Md::Text,
            };
            State::Md(markdown(lexer, state))
        }
        Language::Rust => {
            let state = match state {
                State::Rust(state) => state,
                _ => Rust::Code,
            };
            State::Rust(rust::rust(lexer, state))
        }
        Language::CSharp => {
            let state = match state {
                State::Cs(state) => state,
                _ => Cs::Code,
            };
            State::Cs(csharp::csharp(lexer, state))
        }
        Language::Go => {
            let state = match state {
                State::Go(state) => state,
                _ => Go::Code,
            };
            State::Go(go::go(lexer, state))
        }
        Language::Shell => {
            let state = match state {
                State::Sh(state) => state,
                _ => Sh::Code,
            };
            State::Sh(shell::shell(lexer, state))
        }
    }
}

// ---- Reading a line ----

struct Lexer<'a> {
    text: &'a str,
    bytes: &'a [u8],
    pos: usize,
    /// Where reading stops: the end of the line, or sooner while a part of
    /// it is read on its own.
    end: usize,
    out: &'a mut Vec<Token>,
}

fn is_word_start(byte: u8) -> bool {
    byte.is_ascii_alphabetic() || byte == b'_' || byte == b'$' || byte >= 0x80
}

fn is_word(byte: u8) -> bool {
    is_word_start(byte) || byte.is_ascii_digit()
}

impl<'a> Lexer<'a> {
    fn peek(&self) -> Option<u8> {
        self.at(0)
    }

    /// The byte `ahead` bytes after the next one.
    fn at(&self, ahead: usize) -> Option<u8> {
        let index = self.pos + ahead;
        (index < self.end).then(|| self.bytes[index])
    }

    fn advance(&mut self, count: usize) {
        self.pos = (self.pos + count).min(self.end);
    }

    fn rest(&self) -> &'a [u8] {
        &self.bytes[self.pos..self.end]
    }

    fn starts_with(&self, text: &str) -> bool {
        self.rest().starts_with(text.as_bytes())
    }

    fn starts_with_ignore_case(&self, text: &str) -> bool {
        let rest = self.rest();
        rest.len() >= text.len() && rest[..text.len()].eq_ignore_ascii_case(text.as_bytes())
    }

    /// Makes a token of what was read since `start`.
    fn push(&mut self, start: usize, kind: TokenKind) {
        if start < self.pos {
            self.out.push(Token {
                range: start..self.pos,
                kind,
            });
        }
    }

    /// Makes a token of everything up to where reading stops.
    fn rest_is(&mut self, start: usize, kind: TokenKind) {
        self.pos = self.end;
        self.push(start, kind);
    }

    fn skip_spaces(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t')) {
            self.pos += 1;
        }
    }

    /// The next byte that is not a space, without reading it.
    fn next_after_spaces(&self) -> Option<u8> {
        self.rest()
            .iter()
            .copied()
            .find(|byte| !matches!(byte, b' ' | b'\t'))
    }

    /// The last byte before `index` that is not a space.
    fn before_spaces(&self, index: usize) -> Option<u8> {
        self.bytes[..index]
            .iter()
            .rev()
            .copied()
            .find(|byte| !matches!(byte, b' ' | b'\t'))
    }

    /// Reads a word and returns it.
    fn word(&mut self) -> &'a str {
        let start = self.pos;
        while self.peek().is_some_and(is_word) {
            self.pos += 1;
        }
        &self.text[start..self.pos]
    }

    /// Reads a number: digits, and the letters, dots and signs that can be
    /// part of one.
    fn number(&mut self) {
        let start = self.pos;
        let hex = self.starts_with("0x") || self.starts_with("0X");
        while let Some(byte) = self.peek() {
            let sign_of_exponent = !hex
                && matches!(byte, b'+' | b'-')
                && self.pos > start
                && matches!(self.bytes[self.pos - 1], b'e' | b'E');
            if byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'.' || sign_of_exponent {
                self.pos += 1;
            } else {
                break;
            }
        }
        self.push(start, TokenKind::Number);
    }

    /// Reads a number where a dot may also be a range or a call: `1..5`,
    /// `1.max(2)`. A dot is part of the number only before a digit.
    fn number_in_code(&mut self) {
        let start = self.pos;
        let hex = self.starts_with("0x") || self.starts_with("0X");
        let mut seen_dot = false;
        // Letters other than the `e` of an exponent: a suffix, as in `1usize`.
        let mut suffix = false;
        while let Some(byte) = self.peek() {
            let digit_next = self.at(1).is_some_and(|next| next.is_ascii_digit());
            let before = if self.pos > start {
                self.bytes[self.pos - 1]
            } else {
                0
            };
            let part = match byte {
                b'.' => !hex && !seen_dot && !suffix && digit_next && before != b'.',
                b'+' | b'-' => !hex && !suffix && matches!(before, b'e' | b'E') && digit_next,
                b'_' => true,
                _ => byte.is_ascii_alphanumeric(),
            };
            if !part {
                break;
            }
            seen_dot |= byte == b'.';
            suffix |= byte.is_ascii_alphabetic() && !matches!(byte, b'e' | b'E');
            self.pos += 1;
        }
        self.push(start, TokenKind::Number);
    }

    /// Whether a number starts here.
    fn at_number(&self) -> bool {
        match self.peek() {
            Some(byte) if byte.is_ascii_digit() => true,
            Some(b'.') => self.at(1).is_some_and(|byte| byte.is_ascii_digit()),
            _ => false,
        }
    }

    /// Reads up to and over the closing `quote` of a string, stepping over
    /// escaped characters. Returns whether it was found.
    fn quoted(&mut self, quote: u8) -> bool {
        while let Some(byte) = self.peek() {
            if byte == b'\\' {
                self.advance(2);
            } else if byte == quote {
                self.pos += 1;
                return true;
            } else {
                self.pos += 1;
            }
        }
        false
    }

    /// Reads up to and over the next `marker`. Returns whether it was
    /// found; if not, everything is read.
    fn skip_past(&mut self, marker: &str) -> bool {
        match find(self.rest(), marker.as_bytes()) {
            Some(index) => {
                self.pos += index + marker.len();
                true
            }
            None => {
                self.pos = self.end;
                false
            }
        }
    }

    /// Reads a comment that started at `start` up to its closing `marker`.
    /// Returns whether it was closed.
    fn comment(&mut self, start: usize, marker: &str) -> bool {
        let closed = self.skip_past(marker);
        self.push(start, TokenKind::Comment);
        closed
    }
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

// ---- JavaScript and TypeScript ----
//
// Not handled: JSX tags, and what a `/` after a `}` means (taken as
// division).

const JS_CONTROL: [&str; 20] = [
    "if", "else", "for", "while", "do", "switch", "case", "default", "break", "continue", "return",
    "throw", "try", "catch", "finally", "await", "yield", "import", "export", "with",
];
const JS_KEYWORDS: [&str; 20] = [
    "var",
    "let",
    "const",
    "function",
    "class",
    "extends",
    "new",
    "delete",
    "typeof",
    "instanceof",
    "in",
    "void",
    "this",
    "super",
    "true",
    "false",
    "null",
    "undefined",
    "NaN",
    "Infinity",
];
/// Words that can be followed by an expression.
const JS_VALUES: [&str; 8] = [
    "this",
    "super",
    "true",
    "false",
    "null",
    "undefined",
    "NaN",
    "Infinity",
];
/// Keywords only where a name or a string follows; elsewhere they are
/// ordinary names.
const JS_CONTEXTUAL: [&str; 7] = ["from", "as", "of", "get", "set", "async", "static"];
const TS_KEYWORDS: [&str; 6] = [
    "interface",
    "enum",
    "implements",
    "private",
    "protected",
    "public",
];
const TS_CONTEXTUAL: [&str; 12] = [
    "type",
    "declare",
    "namespace",
    "module",
    "abstract",
    "readonly",
    "is",
    "keyof",
    "infer",
    "satisfies",
    "override",
    "asserts",
];
const TS_TYPES: [&str; 9] = [
    "string", "number", "boolean", "any", "never", "unknown", "object", "symbol", "bigint",
];

/// Reads JavaScript to the end of the line; inside an HTML page
/// (`in_html`), only up to a `</script`.
fn javascript(lexer: &mut Lexer, mut state: Js, typescript: bool, in_html: bool) -> Js {
    // Whether what was just read could be the left side of a division. If
    // not, a `/` starts a regular expression.
    let mut after_value = false;
    loop {
        match state {
            Js::BlockComment => {
                if !lexer.comment(lexer.pos, "*/") {
                    return state;
                }
                state = Js::Code;
            }
            Js::Template => {
                state = template(lexer, lexer.pos, typescript);
                if state == Js::Template {
                    return state;
                }
                after_value = true;
            }
            Js::Code => {}
        }
        let Some(byte) = lexer.peek() else {
            return Js::Code;
        };
        let start = lexer.pos;
        match byte {
            b' ' | b'\t' => lexer.pos += 1,
            b'/' if lexer.starts_with("//") => lexer.rest_is(start, TokenKind::Comment),
            b'/' if lexer.starts_with("/*") => {
                lexer.pos += 2;
                if !lexer.comment(start, "*/") {
                    return Js::BlockComment;
                }
            }
            b'/' if !after_value && regex(lexer) => after_value = true,
            b'"' | b'\'' => {
                lexer.pos += 1;
                lexer.quoted(byte);
                lexer.push(start, TokenKind::String);
                after_value = true;
            }
            b'`' => {
                lexer.pos += 1;
                state = template(lexer, start, typescript);
                if state == Js::Template {
                    return state;
                }
                after_value = true;
            }
            b'<' if in_html && lexer.starts_with_ignore_case("</script") => return Js::Code,
            _ if lexer.at_number() => {
                lexer.number();
                after_value = true;
            }
            _ if is_word_start(byte) => {
                let after_dot = lexer.before_spaces(start) == Some(b'.')
                    && !lexer.bytes[..start].ends_with(b"..");
                let word = lexer.word();
                let kind = js_word(lexer, word, after_dot, typescript);
                lexer.push(start, kind);
                let keyword = matches!(kind, TokenKind::Keyword | TokenKind::Control);
                after_value = !keyword || JS_VALUES.contains(&word);
            }
            b')' | b']' | b'}' => {
                lexer.pos += 1;
                after_value = true;
            }
            _ => {
                lexer.pos += 1;
                after_value = false;
            }
        }
    }
}

/// What kind of token the word just read is.
fn js_word(lexer: &Lexer, word: &str, after_dot: bool, typescript: bool) -> TokenKind {
    let next = lexer.next_after_spaces();
    let called = next == Some(b'(');
    if after_dot {
        return if called {
            TokenKind::Function
        } else {
            TokenKind::Variable
        };
    }
    if JS_CONTROL.contains(&word) {
        return TokenKind::Control;
    }
    if JS_KEYWORDS.contains(&word) || (typescript && TS_KEYWORDS.contains(&word)) {
        return TokenKind::Keyword;
    }
    let contextual = JS_CONTEXTUAL.contains(&word) || (typescript && TS_CONTEXTUAL.contains(&word));
    if contextual {
        // Only before a name, a string or a bracket, with a space between.
        let spaced = matches!(lexer.peek(), Some(b' ' | b'\t'));
        let follows = next.is_some_and(|byte| {
            is_word_start(byte)
                || matches!(byte, b'"' | b'\'' | b'`' | b'{' | b'[' | b'*')
                || (byte == b'(' && word == "async")
        });
        if spaced && follows {
            return if matches!(word, "from" | "as") {
                TokenKind::Control
            } else {
                TokenKind::Keyword
            };
        }
    }
    if typescript && TS_TYPES.contains(&word) {
        return TokenKind::Type;
    }
    name_kind(word, called)
}

/// The kind of a name that is not a word of the language: a capital letter
/// starts a type, unless the whole of it is capitals.
fn name_kind(word: &str, called: bool) -> TokenKind {
    let capital = word.starts_with(|first: char| first.is_ascii_uppercase());
    let all_capitals = word.len() > 1
        && !word
            .bytes()
            .any(|byte| byte.is_ascii_lowercase() || byte >= 0x80);
    if capital && !all_capitals {
        TokenKind::Type
    } else if called {
        TokenKind::Function
    } else {
        TokenKind::Variable
    }
}

/// Reads a regular expression if one starts here and ends on this line.
fn regex(lexer: &mut Lexer) -> bool {
    let start = lexer.pos;
    let mut index = start + 1;
    let mut in_class = false;
    while index < lexer.end {
        match lexer.bytes[index] {
            b'\\' => index += 1,
            b'[' => in_class = true,
            b']' => in_class = false,
            b'/' if !in_class => {
                index += 1;
                while index < lexer.end && lexer.bytes[index].is_ascii_alphabetic() {
                    index += 1;
                }
                lexer.pos = index;
                lexer.push(start, TokenKind::Regex);
                return true;
            }
            _ => {}
        }
        index += 1;
    }
    false
}

/// Reads a template literal from inside it; `start` is where its colour
/// starts. Code in `${…}` is read as code when it closes on the same line.
fn template(lexer: &mut Lexer, mut start: usize, typescript: bool) -> Js {
    while let Some(byte) = lexer.peek() {
        match byte {
            b'\\' => lexer.advance(2),
            b'`' => {
                lexer.pos += 1;
                lexer.push(start, TokenKind::String);
                return Js::Code;
            }
            b'$' if lexer.at(1) == Some(b'{') => {
                let Some(close) = matching_brace(lexer.bytes, lexer.pos + 2, lexer.end) else {
                    lexer.pos += 2;
                    continue;
                };
                lexer.push(start, TokenKind::String);
                let open = lexer.pos;
                lexer.pos += 2;
                lexer.push(open, TokenKind::Keyword);
                let end = lexer.end;
                lexer.end = close;
                javascript(lexer, Js::Code, typescript, false);
                lexer.end = end;
                lexer.pos = close + 1;
                lexer.push(close, TokenKind::Keyword);
                start = lexer.pos;
            }
            _ => lexer.pos += 1,
        }
    }
    lexer.push(start, TokenKind::String);
    Js::Template
}

/// Index of the `}` that closes a `{` opened just before `from`.
fn matching_brace(bytes: &[u8], from: usize, end: usize) -> Option<usize> {
    let mut depth = 0;
    let mut index = from;
    while index < end {
        match bytes[index] {
            b'{' => depth += 1,
            b'}' if depth == 0 => return Some(index),
            b'}' => depth -= 1,
            quote @ (b'"' | b'\'' | b'`') => {
                index += 1;
                while index < end && bytes[index] != quote {
                    if bytes[index] == b'\\' {
                        index += 1;
                    }
                    index += 1;
                }
                if index >= end {
                    return None;
                }
            }
            _ => {}
        }
        index += 1;
    }
    None
}

// ---- Python ----
//
// Not handled: what is inside the braces of an f-string, and a string
// carried on to the next line with a backslash.

const PY_CONTROL: [&str; 21] = [
    "if", "elif", "else", "for", "while", "try", "except", "finally", "with", "as", "return",
    "yield", "raise", "break", "continue", "pass", "import", "from", "await", "assert", "del",
];
const PY_KEYWORDS: [&str; 15] = [
    "def", "class", "lambda", "and", "or", "not", "in", "is", "None", "True", "False", "global",
    "nonlocal", "async", "self",
];

/// Reads a line of Python that starts inside a triple-quoted string opened
/// with `in_string`, if any.
fn python(lexer: &mut Lexer, in_string: Option<u8>) -> State {
    if let Some(quote) = in_string
        && !py_triple(lexer, 0, quote)
    {
        return State::PyString(quote);
    }
    // The word before, to tell the names that `def` and `class` give.
    let mut previous = "";
    let mut first = true;
    while let Some(byte) = lexer.peek() {
        let start = lexer.pos;
        if matches!(byte, b' ' | b'\t') {
            lexer.pos += 1;
            continue;
        }
        let was_first = std::mem::replace(&mut first, false);
        let word_before = std::mem::take(&mut previous);
        if byte == b'#' {
            lexer.rest_is(start, TokenKind::Comment);
        } else if let Some(quote_at) = py_string_start(lexer) {
            let quote = lexer.bytes[quote_at];
            lexer.pos = quote_at;
            if lexer.rest().starts_with(&[quote; 3]) {
                lexer.pos += 3;
                if !py_triple(lexer, start, quote) {
                    return State::PyString(quote);
                }
            } else {
                lexer.pos += 1;
                lexer.quoted(quote);
                lexer.push(start, TokenKind::String);
            }
        } else if lexer.at_number() {
            lexer.number();
        } else if byte == b'@' && was_first {
            // A decorator.
            lexer.pos += 1;
            while lexer
                .peek()
                .is_some_and(|byte| is_word(byte) || byte == b'.')
            {
                lexer.pos += 1;
            }
            lexer.push(start, TokenKind::Function);
        } else if is_word_start(byte) {
            let after_dot = lexer.before_spaces(start) == Some(b'.');
            let word = lexer.word();
            let called = lexer.next_after_spaces() == Some(b'(');
            let soft_keyword = was_first
                && matches!(word, "match" | "case")
                && matches!(lexer.peek(), Some(b' '))
                && lexer.text.trim_end().ends_with(':');
            let kind = if after_dot {
                if called {
                    TokenKind::Function
                } else {
                    TokenKind::Variable
                }
            } else if word_before == "def" {
                TokenKind::Function
            } else if word_before == "class" {
                TokenKind::Type
            } else if PY_CONTROL.contains(&word) || soft_keyword {
                TokenKind::Control
            } else if PY_KEYWORDS.contains(&word) {
                TokenKind::Keyword
            } else {
                name_kind(word, called)
            };
            lexer.push(start, kind);
            previous = word;
        } else {
            lexer.pos += 1;
        }
    }
    State::Plain
}

/// If a string starts here, with or without letters such as `r` or `f`
/// before the quote, gives where its quote is.
fn py_string_start(lexer: &Lexer) -> Option<usize> {
    for ahead in 0..3 {
        match lexer.at(ahead)? {
            b'"' | b'\'' => return Some(lexer.pos + ahead),
            byte if b"rRbBuUfF".contains(&byte) => {}
            _ => return None,
        }
    }
    None
}

/// Reads a triple-quoted string from inside it; `start` is where its colour
/// starts. Returns whether it ends on this line.
fn py_triple(lexer: &mut Lexer, start: usize, quote: u8) -> bool {
    let mut closed = false;
    while let Some(byte) = lexer.peek() {
        if byte == b'\\' {
            lexer.advance(2);
        } else if lexer.rest().starts_with(&[quote; 3]) {
            lexer.pos += 3;
            closed = true;
            break;
        } else {
            lexer.pos += 1;
        }
    }
    lexer.push(start, TokenKind::String);
    closed
}

// ---- JSON ----

/// Reads a line of JSON; comments are allowed, as many tools write them.
/// `in_comment` and the result say whether a block comment is open.
fn json(lexer: &mut Lexer, mut in_comment: bool) -> bool {
    loop {
        if in_comment {
            if !lexer.comment(lexer.pos, "*/") {
                return true;
            }
            in_comment = false;
        }
        let Some(byte) = lexer.peek() else {
            return false;
        };
        let start = lexer.pos;
        match byte {
            b'"' => {
                lexer.pos += 1;
                lexer.quoted(b'"');
                // A string before a colon is the name of a value.
                let kind = if lexer.next_after_spaces() == Some(b':') {
                    TokenKind::Variable
                } else {
                    TokenKind::String
                };
                lexer.push(start, kind);
            }
            b'/' if lexer.starts_with("//") => lexer.rest_is(start, TokenKind::Comment),
            b'/' if lexer.starts_with("/*") => {
                lexer.pos += 2;
                in_comment = !lexer.comment(start, "*/");
                if in_comment {
                    return true;
                }
            }
            b'-' if lexer.at(1).is_some_and(|next| next.is_ascii_digit()) => {
                lexer.pos += 1;
                lexer.number();
                // One token, sign included.
                if let Some(number) = lexer.out.last_mut() {
                    number.range.start = start;
                }
            }
            _ if lexer.at_number() => lexer.number(),
            _ if is_word_start(byte) => {
                let word = lexer.word();
                if matches!(word, "true" | "false" | "null") {
                    lexer.push(start, TokenKind::Keyword);
                }
            }
            _ => lexer.pos += 1,
        }
    }
}

// ---- HTML ----
//
// `<script>` is read as JavaScript whatever its `type`. `<style>` gets only
// comments, strings, numbers and property names.

fn html(lexer: &mut Lexer, mut state: Html) -> Html {
    while lexer.pos < lexer.end {
        match state {
            Html::Text => state = html_text(lexer),
            Html::Comment => {
                if !lexer.comment(lexer.pos, "-->") {
                    return state;
                }
                state = Html::Text;
            }
            Html::Tag { after, quote } => state = html_tag(lexer, after, quote),
            Html::Script(js) => {
                let js = javascript(lexer, js, false, true);
                // It stopped short of the end at a `</script`.
                state = if lexer.pos < lexer.end {
                    Html::Text
                } else {
                    Html::Script(js)
                };
            }
            Html::Style { comment } => {
                let comment = css(lexer, comment);
                state = if lexer.pos < lexer.end {
                    Html::Text
                } else {
                    Html::Style { comment }
                };
            }
        }
    }
    state
}

/// Reads text up to and over the start of the next tag or comment.
fn html_text(lexer: &mut Lexer) -> Html {
    while let Some(byte) = lexer.peek() {
        let start = lexer.pos;
        if byte == b'&' {
            // A character written by name or number: `&amp;`.
            lexer.pos += 1;
            while lexer
                .peek()
                .is_some_and(|byte| byte.is_ascii_alphanumeric() || byte == b'#')
            {
                lexer.pos += 1;
            }
            if lexer.peek() == Some(b';') && lexer.pos > start + 1 {
                lexer.pos += 1;
                lexer.push(start, TokenKind::Keyword);
            }
        } else if lexer.starts_with("<!--") {
            return Html::Comment;
        } else if byte == b'<' {
            let closing = lexer.at(1) == Some(b'/');
            let name_at = if closing { 2 } else { 1 };
            let named = lexer
                .at(name_at)
                .is_some_and(|byte| byte.is_ascii_alphabetic() || byte == b'!');
            if !named {
                lexer.pos += 1;
                continue;
            }
            lexer.pos += name_at;
            lexer.push(start, TokenKind::Punctuation);
            let name_start = lexer.pos;
            while lexer
                .peek()
                .is_some_and(|byte| byte.is_ascii_alphanumeric() || b"-:!".contains(&byte))
            {
                lexer.pos += 1;
            }
            lexer.push(name_start, TokenKind::Tag);
            let name = &lexer.text[name_start..lexer.pos];
            let after = if closing {
                After::Text
            } else if name.eq_ignore_ascii_case("script") {
                After::Script
            } else if name.eq_ignore_ascii_case("style") {
                After::Style
            } else {
                After::Text
            };
            return Html::Tag { after, quote: 0 };
        } else {
            lexer.pos += 1;
        }
    }
    Html::Text
}

/// Reads the inside of a tag, after its name, up to and over its `>`.
fn html_tag(lexer: &mut Lexer, after: After, quote: u8) -> Html {
    if quote != 0 {
        // An attribute value carried over from the line before.
        let start = lexer.pos;
        let closed = lexer.quoted(quote);
        lexer.push(start, TokenKind::String);
        if !closed {
            return Html::Tag { after, quote };
        }
    }
    loop {
        lexer.skip_spaces();
        let Some(byte) = lexer.peek() else {
            return Html::Tag { after, quote: 0 };
        };
        let start = lexer.pos;
        match byte {
            b'>' => {
                lexer.pos += 1;
                lexer.push(start, TokenKind::Punctuation);
                return match after {
                    After::Text => Html::Text,
                    After::Script => Html::Script(Js::Code),
                    After::Style => Html::Style { comment: false },
                };
            }
            b'/' if lexer.at(1) == Some(b'>') => {
                lexer.pos += 2;
                lexer.push(start, TokenKind::Punctuation);
                return Html::Text;
            }
            b'=' | b'/' => lexer.pos += 1,
            b'"' | b'\'' => {
                lexer.pos += 1;
                let closed = lexer.quoted(byte);
                lexer.push(start, TokenKind::String);
                if !closed {
                    return Html::Tag { after, quote: byte };
                }
            }
            _ => {
                // The name of an attribute, or a value without quotes.
                let is_value = lexer.before_spaces(start) == Some(b'=');
                while lexer
                    .peek()
                    .is_some_and(|byte| !b" \t=>\"'/".contains(&byte))
                {
                    lexer.pos += 1;
                }
                let kind = if is_value {
                    TokenKind::String
                } else {
                    TokenKind::Attribute
                };
                lexer.push(start, kind);
            }
        }
    }
}

/// Reads the inside of a `<style>`, up to a `</style`. `in_comment` and the
/// result say whether a comment is open.
fn css(lexer: &mut Lexer, mut in_comment: bool) -> bool {
    loop {
        if in_comment {
            if !lexer.comment(lexer.pos, "*/") {
                return true;
            }
            in_comment = false;
        }
        let Some(byte) = lexer.peek() else {
            return false;
        };
        let start = lexer.pos;
        match byte {
            b'/' if lexer.starts_with("/*") => {
                lexer.pos += 2;
                if !lexer.comment(start, "*/") {
                    return true;
                }
            }
            b'<' if lexer.starts_with_ignore_case("</style") => return false,
            b'"' | b'\'' => {
                lexer.pos += 1;
                lexer.quoted(byte);
                lexer.push(start, TokenKind::String);
            }
            _ if lexer.at_number() => lexer.number(),
            _ if is_word_start(byte) || byte == b'-' => {
                while lexer
                    .peek()
                    .is_some_and(|byte| is_word(byte) || byte == b'-')
                {
                    lexer.pos += 1;
                }
                if lexer.peek() == Some(b':') {
                    lexer.push(start, TokenKind::Variable);
                }
            }
            _ => lexer.pos += 1,
        }
    }
}

// ---- Markdown ----
//
// Not handled: code blocks made by indenting, tables, headings underlined
// with `===`, HTML tags, and marks inside other marks (code inside bold).
// The code in a fenced block is one colour, whatever its language.

fn markdown(lexer: &mut Lexer, state: Md) -> Md {
    let indent = lexer
        .bytes
        .iter()
        .take_while(|byte| matches!(byte, b' ' | b'\t'))
        .count();
    let content = &lexer.bytes[indent..];

    match state {
        Md::Fence { mark, len } => {
            let run = content.iter().take_while(|byte| **byte == mark).count();
            let closes = run >= len as usize
                && content[run..]
                    .iter()
                    .all(|byte| matches!(byte, b' ' | b'\t'));
            lexer.rest_is(0, TokenKind::String);
            return if closes { Md::Text } else { state };
        }
        Md::Comment => {
            if !lexer.comment(0, "-->") {
                return Md::Comment;
            }
            return md_inline(lexer);
        }
        Md::Text => {}
    }

    // A fenced code block opens.
    if let Some(&mark @ (b'`' | b'~')) = content.first() {
        let run = content.iter().take_while(|byte| **byte == mark).count();
        let info_has_mark = mark == b'`' && content[run..].contains(&b'`');
        if run >= 3 && !info_has_mark {
            lexer.rest_is(0, TokenKind::String);
            return Md::Fence {
                mark,
                len: run.min(255) as u8,
            };
        }
    }
    // A heading.
    let hashes = content.iter().take_while(|byte| **byte == b'#').count();
    if (1..=6).contains(&hashes) && matches!(content.get(hashes), None | Some(b' ' | b'\t')) {
        lexer.rest_is(0, TokenKind::Heading);
        return Md::Text;
    }
    // A dividing line: three or more of one mark and nothing else.
    if let Some(&mark @ (b'-' | b'*' | b'_')) = content.first() {
        let marks = content.iter().filter(|byte| **byte == mark).count();
        let only_marks = content
            .iter()
            .all(|byte| *byte == mark || matches!(byte, b' ' | b'\t'));
        if marks >= 3 && only_marks {
            lexer.rest_is(0, TokenKind::Punctuation);
            return Md::Text;
        }
    }

    lexer.pos = indent;
    // Quoted text: any number of `>`.
    while lexer.peek() == Some(b'>') {
        let start = lexer.pos;
        lexer.pos += 1;
        lexer.push(start, TokenKind::Punctuation);
        lexer.skip_spaces();
    }
    // The mark of a list item: `-`, `*`, `+`, `1.` or `1)`.
    let start = lexer.pos;
    let digits = lexer
        .rest()
        .iter()
        .take_while(|byte| byte.is_ascii_digit())
        .count();
    let mark_len = match lexer.peek() {
        Some(b'-' | b'*' | b'+') => 1,
        _ if digits > 0 && matches!(lexer.at(digits), Some(b'.' | b')')) => digits + 1,
        _ => 0,
    };
    if mark_len > 0 && matches!(lexer.at(mark_len), Some(b' ' | b'\t')) {
        lexer.pos += mark_len;
        lexer.push(start, TokenKind::Keyword);
        lexer.skip_spaces();
        // A box to tick.
        if lexer.starts_with("[ ] ") || lexer.starts_with("[x] ") || lexer.starts_with("[X] ") {
            let start = lexer.pos;
            lexer.pos += 3;
            lexer.push(start, TokenKind::Keyword);
        }
    }
    md_inline(lexer)
}

/// Reads the marks inside a line of text: code, emphasis, links.
fn md_inline(lexer: &mut Lexer) -> Md {
    while let Some(byte) = lexer.peek() {
        let start = lexer.pos;
        match byte {
            b'\\' => lexer.advance(2),
            b'`' => {
                let run = run_length(lexer.rest(), b'`');
                lexer.pos += run;
                // Closed by a run of as many.
                let mut index = lexer.pos;
                let mut close = None;
                while index < lexer.end {
                    if lexer.bytes[index] == b'`' {
                        let length = run_length(&lexer.bytes[index..lexer.end], b'`');
                        if length == run {
                            close = Some(index + length);
                            break;
                        }
                        index += length;
                    } else {
                        index += 1;
                    }
                }
                if let Some(close) = close {
                    lexer.pos = close;
                    lexer.push(start, TokenKind::String);
                }
            }
            b'*' | b'_' => {
                let run = run_length(lexer.rest(), byte).min(3);
                let inside_word = byte == b'_'
                    && start > 0
                    && (lexer.bytes[start - 1].is_ascii_alphanumeric()
                        || lexer.bytes[start - 1] >= 0x80);
                let opens = !inside_word
                    && lexer
                        .at(run)
                        .is_some_and(|next| !matches!(next, b' ' | b'\t'));
                lexer.pos += run;
                if !opens {
                    continue;
                }
                // Closed by the next run of as many, straight after text.
                let mut index = lexer.pos + 1;
                while index < lexer.end {
                    if lexer.bytes[index] == byte
                        && !matches!(lexer.bytes[index - 1], b' ' | b'\t')
                        && run_length(&lexer.bytes[index..lexer.end], byte) >= run
                    {
                        lexer.pos = index + run;
                        let kind = if run >= 2 {
                            TokenKind::Strong
                        } else {
                            TokenKind::Emphasis
                        };
                        lexer.push(start, kind);
                        break;
                    }
                    index += 1;
                }
            }
            b'[' => md_link(lexer),
            b'<' if lexer.starts_with("<!--") => {
                lexer.pos += 4;
                if !lexer.comment(start, "-->") {
                    return Md::Comment;
                }
            }
            b'<' if is_url(&lexer.rest()[1..]) => {
                if let Some(length) = lexer.rest().iter().position(|byte| *byte == b'>') {
                    lexer.pos += length + 1;
                    lexer.push(start, TokenKind::Link);
                } else {
                    lexer.pos += 1;
                }
            }
            _ if byte.is_ascii_alphanumeric() || byte >= 0x80 => {
                if is_url(lexer.rest()) {
                    while lexer.peek().is_some_and(|byte| !b" \t)>]".contains(&byte)) {
                        lexer.pos += 1;
                    }
                    lexer.push(start, TokenKind::Link);
                } else {
                    // A whole word at a time, so that a mark inside it is
                    // seen to be inside it.
                    while lexer
                        .peek()
                        .is_some_and(|byte| byte.is_ascii_alphanumeric() || byte >= 0x80)
                    {
                        lexer.pos += 1;
                    }
                }
            }
            _ => lexer.pos += 1,
        }
    }
    Md::Text
}

/// Reads a link that starts at this `[`: `[text](address)`, `[text][name]`
/// or `[name]: address`.
fn md_link(lexer: &mut Lexer) {
    let start = lexer.pos;
    let mut index = start + 1;
    while index < lexer.end && lexer.bytes[index] != b']' {
        if lexer.bytes[index] == b'\\' {
            index += 1;
        }
        index += 1;
    }
    if index >= lexer.end {
        lexer.pos += 1;
        return;
    }
    let text_end = index + 1;
    let close = match lexer.bytes.get(text_end).filter(|_| text_end < lexer.end) {
        Some(b'(') => b')',
        Some(b'[') => b']',
        Some(b':') if lexer.before_spaces(start).is_none() => {
            lexer.pos = text_end;
            lexer.push(start, TokenKind::String);
            lexer.pos += 1;
            let address = lexer.pos;
            lexer.rest_is(address, TokenKind::Link);
            return;
        }
        _ => {
            lexer.pos += 1;
            return;
        }
    };
    let Some(length) = lexer.bytes[text_end..lexer.end]
        .iter()
        .position(|byte| *byte == close)
    else {
        lexer.pos += 1;
        return;
    };
    lexer.pos = text_end;
    lexer.push(start, TokenKind::String);
    lexer.pos = text_end + length + 1;
    lexer.push(text_end, TokenKind::Link);
}

fn run_length(bytes: &[u8], mark: u8) -> usize {
    bytes.iter().take_while(|byte| **byte == mark).count()
}

fn is_url(bytes: &[u8]) -> bool {
    bytes.starts_with(b"http://") || bytes.starts_with(b"https://") || bytes.starts_with(b"mailto:")
}

#[cfg(test)]
mod tests {
    #[test]
    fn code_quoted_in_a_text_is_coloured_from_its_first_line() {
        use super::{Language, TokenKind, tokens_of_text};
        assert_eq!(Language::named("Rust"), Some(Language::Rust));
        assert_eq!(Language::named("c#"), Some(Language::CSharp));
        assert_eq!(Language::named("cobol"), None);
        assert_eq!(Language::named(""), None);
        // A comment that runs on is one in the next line too.
        let lines = tokens_of_text(Language::Rust, "let a = 1; /* one\ntwo */ let b;\n");
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0][0].kind, TokenKind::Keyword);
        assert_eq!(lines[1][0].kind, TokenKind::Comment);
        assert_eq!(lines[1][0].range, 0..6);
        assert!(lines[2].is_empty());
    }

    use super::{TokenKind::*, *};

    /// The tokens of `text` as (text, kind), read line by line.
    fn tokens(language: Language, text: &str) -> Vec<(std::string::String, TokenKind)> {
        let buffer = Buffer::new(text);
        let mut highlighter = Highlighter::default();
        highlighter.set_language(Some(language));
        let mut found = Vec::new();
        let mut line_tokens = Vec::new();
        for line in 0..buffer.line_count() {
            highlighter.tokens(&buffer, line, &mut line_tokens);
            for token in &line_tokens {
                found.push((
                    buffer.line(line)[token.range.clone()].to_string(),
                    token.kind,
                ));
            }
        }
        found
    }

    /// Checks that `text` has each of `expected` among its tokens.
    #[track_caller]
    fn has(language: Language, text: &str, expected: &[(&str, TokenKind)]) {
        let found = tokens(language, text);
        for (text, kind) in expected {
            assert!(
                found.contains(&(text.to_string(), *kind)),
                "no {kind:?} {text:?} in {found:?}"
            );
        }
    }

    #[test]
    fn the_language_goes_by_the_extension() {
        assert_eq!(Language::of(Path::new("a/b.py")), Some(Language::Python));
        assert_eq!(Language::of(Path::new("x.TS")), Some(Language::TypeScript));
        assert_eq!(Language::of(Path::new("x.json")), Some(Language::Json));
        assert_eq!(
            Language::of(Path::new("README.md")),
            Some(Language::Markdown)
        );
        assert_eq!(Language::of(Path::new("index.html")), Some(Language::Html));
        assert_eq!(Language::of(Path::new("main.rs")), Some(Language::Rust));
        assert_eq!(Language::of(Path::new("App.cs")), Some(Language::CSharp));
        assert_eq!(Language::of(Path::new("main.go")), Some(Language::Go));
        assert_eq!(Language::of(Path::new("main.zig")), None);
        assert_eq!(Language::of(Path::new("Makefile")), None);
        for name in [
            "run.sh", "a/b.BASH", "x.zsh", "x.ksh", ".bashrc", "~/.zshrc", ".envrc",
        ] {
            assert_eq!(
                Language::of(Path::new(name)),
                Some(Language::Shell),
                "{name}"
            );
        }
        assert_eq!(Language::of(Path::new(".gitignore")), None);
        assert_eq!(Language::of(Path::new("bashrc")), None);
        for name in ["sh", "bash", "Shell", "zsh"] {
            assert_eq!(Language::named(name), Some(Language::Shell), "{name}");
        }
    }

    #[test]
    fn a_script_with_no_extension_goes_by_its_first_line() {
        let script = Path::new("bin/deploy");
        for line in [
            "#!/bin/sh",
            "#!/bin/bash -e",
            "#! /usr/local/bin/zsh",
            "#!/usr/bin/env bash",
            "#!/usr/bin/env -S bash -eu",
            "#!/bin/dash",
        ] {
            assert_eq!(
                Language::of_file(script, line),
                Some(Language::Shell),
                "{line}"
            );
        }
        for line in [
            "",
            "echo hi",
            "# a comment",
            "#!/usr/bin/env python3",
            "#!/usr/bin/env",
            "#!",
            "#!/bin/fish",
        ] {
            assert_eq!(Language::of_file(script, line), None, "{line}");
        }
        // The name wins over the first line, and a name with an extension
        // that is not known is not coloured whatever its first line says.
        assert_eq!(
            Language::of_file(Path::new("x.py"), "#!/bin/bash"),
            Some(Language::Python)
        );
        assert_eq!(Language::of_file(Path::new("x.txt"), "#!/bin/bash"), None);
        assert_eq!(
            Language::of_file(Path::new(".zshrc"), ""),
            Some(Language::Shell)
        );
    }

    #[test]
    fn javascript_words_strings_and_numbers() {
        has(
            Language::JavaScript,
            "const total = add(items.length, 0x1f) // sum",
            &[
                ("const", Keyword),
                ("total", Variable),
                ("add", Function),
                ("items", Variable),
                ("length", Variable),
                ("0x1f", Number),
                ("// sum", Comment),
            ],
        );
        has(
            Language::JavaScript,
            "import { a as b } from 'x'; return new Thing(\"it's\")",
            &[
                ("import", Control),
                ("as", Control),
                ("from", Control),
                ("'x'", String),
                ("return", Control),
                ("new", Keyword),
                ("Thing", Type),
                ("\"it's\"", String),
            ],
        );
        // A word of the language used as a name is a name.
        has(
            Language::JavaScript,
            "let from = of.get(1)",
            &[("from", Variable), ("of", Variable), ("get", Function)],
        );
    }

    #[test]
    fn a_slash_is_a_regex_or_a_division() {
        has(
            Language::JavaScript,
            "const re = /a[/]b\\//gi;",
            &[("/a[/]b\\//gi", Regex)],
        );
        has(
            Language::JavaScript,
            "return /x/.test(s)",
            &[("/x/", Regex), ("test", Function)],
        );
        let division = tokens(Language::JavaScript, "x = a / b / c; y = f(1) / 2");
        assert!(!division.iter().any(|(_, kind)| *kind == Regex));
    }

    #[test]
    fn javascript_comments_and_templates_span_lines() {
        has(
            Language::JavaScript,
            "a /* one\ntwo */ b\nconst s = `x ${n + 1} y\nz`; let k",
            &[
                ("/* one", Comment),
                ("two */", Comment),
                ("b", Variable),
                ("`x ", String),
                ("${", Keyword),
                ("n", Variable),
                ("1", Number),
                (" y", String),
                ("z`", String),
                ("let", Keyword),
            ],
        );
    }

    #[test]
    fn typescript_adds_its_own_words() {
        let text = "interface Shape { readonly name: string }\ntype Id = number";
        has(
            Language::TypeScript,
            text,
            &[
                ("interface", Keyword),
                ("Shape", Type),
                ("readonly", Keyword),
                ("name", Variable),
                ("string", Type),
                ("type", Keyword),
                ("number", Type),
            ],
        );
        // In JavaScript they are ordinary names.
        has(
            Language::JavaScript,
            text,
            &[("interface", Variable), ("string", Variable)],
        );
    }

    #[test]
    fn python_words_strings_and_decorators() {
        has(
            Language::Python,
            "@app.route\ndef greet(self, name): # hi\n    return f'hello {name}' + str(3.5e-2)",
            &[
                ("@app.route", Function),
                ("def", Keyword),
                ("greet", Function),
                ("self", Keyword),
                ("name", Variable),
                ("# hi", Comment),
                ("return", Control),
                ("f'hello {name}'", String),
                ("str", Function),
                ("3.5e-2", Number),
            ],
        );
        has(
            Language::Python,
            "class Dog(Animal):\n    LEGS = None",
            &[
                ("class", Keyword),
                ("Dog", Type),
                ("Animal", Type),
                ("LEGS", Variable),
                ("None", Keyword),
            ],
        );
    }

    #[test]
    fn python_triple_quoted_strings_span_lines() {
        has(
            Language::Python,
            "x = rb\"\"\"one\ntwo # not a comment\n\"\"\" + y\ndef f(): '''doc''' ; pass",
            &[
                ("rb\"\"\"one", String),
                ("two # not a comment", String),
                ("\"\"\"", String),
                ("y", Variable),
                ("def", Keyword),
                ("'''doc'''", String),
                ("pass", Control),
            ],
        );
    }

    #[test]
    fn json_names_differ_from_values() {
        has(
            Language::Json,
            "{ \"name\": \"norma\", \"n\": -1.5e3, \"ok\": true, // note\n \"list\": [null] }",
            &[
                ("\"name\"", Variable),
                ("\"norma\"", String),
                ("\"n\"", Variable),
                ("-1.5e3", Number),
                ("true", Keyword),
                ("// note", Comment),
                ("\"list\"", Variable),
                ("null", Keyword),
            ],
        );
        has(
            Language::Json,
            "/* a\nb */ \"k\": \"a \\\" b\"",
            &[
                ("/* a", Comment),
                ("b */", Comment),
                ("\"a \\\" b\"", String),
            ],
        );
    }

    #[test]
    fn html_tags_attributes_and_comments() {
        has(
            Language::Html,
            "<!DOCTYPE html>\n<a href=\"x.html\" class=big\n   title='two\nlines'>T &amp; C</a><!-- note\nmore --><br/>",
            &[
                ("<", Punctuation),
                ("!DOCTYPE", Tag),
                ("html", Attribute),
                ("a", Tag),
                ("href", Attribute),
                ("\"x.html\"", String),
                ("class", Attribute),
                ("big", String),
                ("title", Attribute),
                ("'two", String),
                ("lines'", String),
                ("&amp;", Keyword),
                ("</", Punctuation),
                ("<!-- note", Comment),
                ("more -->", Comment),
                ("br", Tag),
                ("/>", Punctuation),
            ],
        );
    }

    #[test]
    fn html_scripts_are_javascript_and_styles_are_styles() {
        has(
            Language::Html,
            "<script>\nconst n = 1; /* a\nb */ let m = '</p>'\n</script><p>const</p>\n<style>\np { color: red; /* c */ margin: 2px }\n</style>",
            &[
                ("script", Tag),
                ("const", Keyword),
                ("/* a", Comment),
                ("b */", Comment),
                ("let", Keyword),
                ("'</p>'", String),
                ("p", Tag),
                ("color", Variable),
                ("/* c */", Comment),
                ("2px", Number),
                ("style", Tag),
            ],
        );
        // Text outside the script is not code.
        let found = tokens(Language::Html, "<script>let a</script>let b");
        assert_eq!(
            found
                .iter()
                .filter(|(text, kind)| text == "let" && *kind == Keyword)
                .count(),
            1
        );
    }

    #[test]
    fn markdown_marks() {
        has(
            Language::Markdown,
            "# Title\n\n- [x] done with `code` and **bold** and *it* in snake_case_name\n1. see [the docs](https://x.y/z) or <https://a.b>\n> quoted _text_\n---",
            &[
                ("# Title", Heading),
                ("-", Keyword),
                ("[x]", Keyword),
                ("`code`", String),
                ("**bold**", Strong),
                ("*it*", Emphasis),
                ("1.", Keyword),
                ("[the docs]", String),
                ("(https://x.y/z)", Link),
                ("<https://a.b>", Link),
                (">", Punctuation),
                ("_text_", Emphasis),
                ("---", Punctuation),
            ],
        );
        // The underscores in a name are not emphasis.
        let found = tokens(Language::Markdown, "a snake_case_name b");
        assert_eq!(found, Vec::new());
    }

    #[test]
    fn markdown_fences_and_comments_span_lines() {
        has(
            Language::Markdown,
            "```py\n# not a heading\n```\n# Heading\n<!-- a\nb --> *c*",
            &[
                ("```py", String),
                ("# not a heading", String),
                ("```", String),
                ("# Heading", Heading),
                ("<!-- a", Comment),
                ("b -->", Comment),
                ("*c*", Emphasis),
            ],
        );
    }

    #[test]
    fn tokens_are_in_order_on_character_boundaries() {
        let samples = [
            (
                Language::JavaScript,
                "const é = 'ü' + `ñ ${ö} \\é` // ✓ /é/",
            ),
            (Language::Python, "é = f'ü\\é' # ✓"),
            (Language::Json, "{\"é\": \"ü\\é\"}"),
            (Language::Html, "<p é=\"ü\">✓ &é; <!-- ñ --></p>"),
            (Language::Markdown, "✓ *é* **ü** `ñ` [ö](é) \\é _é"),
            (
                Language::Rust,
                "let é = 'ü'; r#\"ñ\"# b'é 'ö /* ✓ */ \"é\\ü\" 'é",
            ),
            (
                Language::CSharp,
                "var é = 'ü' + @\"ñ\"\"ö\" + $\"\"\"✓\"\"\"; // é",
            ),
            (Language::Go, "é := 'ü' + `ñ` + \"ö\\é\" /* ✓ */ 'é // é"),
            (
                Language::Shell,
                "é=ü echo \"ñ $é ${ö}\" 'é' \\é $'✓\\é' <<é # é",
            ),
        ];
        for (language, line) in samples {
            let mut out = Vec::new();
            lex(language, State::default(), line, &mut out);
            let mut end = 0;
            for token in &out {
                assert!(token.range.start >= end, "{line}: {out:?}");
                assert!(token.range.start < token.range.end, "{line}: {out:?}");
                assert!(line.is_char_boundary(token.range.start), "{line}: {out:?}");
                assert!(line.is_char_boundary(token.range.end), "{line}: {out:?}");
                end = token.range.end;
            }
        }
    }

    #[test]
    fn rust_words_numbers_and_macros() {
        has(
            Language::Rust,
            "pub fn total(items: &[u32]) -> usize { items.len() + MAX } // sum",
            &[
                ("pub", Keyword),
                ("fn", Keyword),
                ("total", Function),
                ("items", Variable),
                ("u32", Type),
                ("usize", Type),
                ("len", Function),
                ("MAX", Variable),
                ("// sum", Comment),
            ],
        );
        has(
            Language::Rust,
            "if let Some(x) = map.get(&key) { return println!(\"{x}\"); }",
            &[
                ("if", Control),
                ("let", Keyword),
                ("Some", Type),
                ("return", Control),
                ("println!", Function),
                ("\"{x}\"", String),
            ],
        );
        // A dot is part of a number only before a digit.
        has(
            Language::Rust,
            "for i in 1..10 { a = 1.5e-3f64 + 2.max(3) + 0xff_u8 + 1usize-1 }",
            &[
                ("1", Number),
                ("10", Number),
                ("1.5e-3f64", Number),
                ("2", Number),
                ("max", Function),
                ("0xff_u8", Number),
                ("1usize", Number),
            ],
        );
        has(
            Language::Rust,
            "#[derive(Debug, Clone)] struct A; #![allow(x = \"]\")] a != b; r#type",
            &[
                ("#[derive(Debug, Clone)]", Attribute),
                ("struct", Keyword),
                ("A", Type),
                ("#![allow(x = \"]\")]", Attribute),
                ("a", Variable),
                ("r#type", Variable),
            ],
        );
    }

    #[test]
    fn rust_characters_and_lifetimes() {
        has(
            Language::Rust,
            "fn f<'a>(x: &'a str, c: char) -> &'static str { 'a'; '\\''; '\\u{1F600}'; b'x'; 'é' }",
            &[
                ("'a", Keyword),
                ("'static", Keyword),
                ("'a'", String),
                ("'\\''", String),
                ("'\\u{1F600}'", String),
                ("b'x'", String),
                ("'é'", String),
                ("str", Type),
            ],
        );
        let found = tokens(Language::Rust, "impl<'a> A<'a> { 'outer: loop {} }");
        assert!(!found.iter().any(|(_, kind)| *kind == String), "{found:?}");
    }

    #[test]
    fn rust_strings_and_comments_run_over_lines() {
        has(
            Language::Rust,
            "let a = \"one\ntwo \\\" still\nend\"; let b = 1;",
            &[
                ("\"one", String),
                ("two \\\" still", String),
                ("end\"", String),
                ("b", Variable),
                ("1", Number),
            ],
        );
        has(
            Language::Rust,
            "let a = r##\"one \"# not yet\ntwo\"## + br\"x\\\" + c\"y\"; b",
            &[
                ("r##\"one \"# not yet", String),
                ("two\"##", String),
                ("br\"x\\\"", String),
                ("c\"y\"", String),
                ("b", Variable),
            ],
        );
        // Block comments nest.
        has(
            Language::Rust,
            "a /* one /* two\nstill */ in\ndone */ b",
            &[
                ("a", Variable),
                ("/* one /* two", Comment),
                ("still */ in", Comment),
                ("done */", Comment),
                ("b", Variable),
            ],
        );
    }

    #[test]
    fn csharp_words_calls_and_numbers() {
        has(
            Language::CSharp,
            "public static async Task<int> CountAsync(string path, int limit = 10) // n",
            &[
                ("public", Keyword),
                ("static", Keyword),
                ("async", Keyword),
                ("Task", Type),
                ("int", Type),
                ("CountAsync", Function),
                ("string", Type),
                ("path", Variable),
                ("10", Number),
                ("// n", Comment),
            ],
        );
        has(
            Language::CSharp,
            "foreach (var x in list.Items) { return new Thing(x.Name, 1.5f, 0xFFUL, 1_000m); }",
            &[
                ("foreach", Control),
                ("var", Keyword),
                ("in", Keyword),
                ("Items", Variable),
                ("return", Control),
                ("new", Keyword),
                ("Thing", Type),
                ("Name", Variable),
                ("1.5f", Number),
                ("0xFFUL", Number),
                ("1_000m", Number),
            ],
        );
        has(
            Language::CSharp,
            "  #region Setup\nConsole.WriteLine(@class, 'x', '\\'', 1..^2);",
            &[
                ("#region", Control),
                ("Setup", Type),
                ("Console", Type),
                ("WriteLine", Function),
                ("@class", Variable),
                ("'x'", String),
                ("'\\''", String),
                ("1", Number),
                ("2", Number),
            ],
        );
    }

    #[test]
    fn csharp_strings_and_comments_run_over_lines() {
        has(
            Language::CSharp,
            "var a = @\"one \"\"quoted\"\"\ntwo\" + $\"hi {name}\" + \"x\\\"y\"; b",
            &[
                ("@\"one \"\"quoted\"\"", String),
                ("two\"", String),
                ("$\"hi {name}\"", String),
                ("\"x\\\"y\"", String),
                ("b", Variable),
            ],
        );
        has(
            Language::CSharp,
            "var a = $\"\"\"\n  one \"\" two\n  \"\"\"; var b = \"\"\"\"\"\"; /* c\nd */ e",
            &[
                ("$\"\"\"", String),
                ("  one \"\" two", String),
                ("  \"\"\"", String),
                ("\"\"\"\"\"\"", String),
                ("/* c", Comment),
                ("d */", Comment),
                ("e", Variable),
            ],
        );
        // A string in plain quotes ends with its line.
        has(Language::CSharp, "a = \"open\nb", &[("b", Variable)]);
    }

    #[test]
    fn go_words_calls_and_types() {
        has(
            Language::Go,
            "func (s *Server) Handle(w http.ResponseWriter, r *http.Request) error { // h",
            &[
                ("func", Keyword),
                ("s", Variable),
                ("Server", Type),
                ("Handle", Function),
                ("w", Variable),
                ("http", Variable),
                ("ResponseWriter", Type),
                ("Request", Type),
                ("error", Type),
                ("// h", Comment),
            ],
        );
        has(
            Language::Go,
            "for i, b := range []byte(s) { if b == nil { go run(); defer fmt.Println(len(xs), true, iota) } }",
            &[
                ("for", Control),
                ("range", Control),
                ("byte", Type),
                ("if", Control),
                ("nil", Keyword),
                ("go", Control),
                ("run", Function),
                ("defer", Control),
                ("fmt", Variable),
                ("Println", Function),
                ("len", Function),
                ("true", Keyword),
                ("iota", Keyword),
            ],
        );
        // The names that `type` and `func` give, and a function that
        // starts with a capital.
        has(
            Language::Go,
            "type celsius float64; func Map[T any](xs []T) map[string]chan int { return NewMap(xs) }",
            &[
                ("type", Keyword),
                ("celsius", Type),
                ("float64", Type),
                ("Map", Function),
                ("T", Type),
                ("any", Type),
                ("map", Keyword),
                ("string", Type),
                ("chan", Keyword),
                ("return", Control),
                ("NewMap", Function),
            ],
        );
        for word in [
            "break",
            "default",
            "func",
            "interface",
            "select",
            "case",
            "defer",
            "go",
            "map",
            "struct",
            "chan",
            "else",
            "goto",
            "package",
            "switch",
            "const",
            "fallthrough",
            "if",
            "range",
            "type",
            "continue",
            "for",
            "import",
            "return",
            "var",
        ] {
            let found = tokens(Language::Go, word);
            assert!(matches!(found[0].1, Keyword | Control), "{found:?}");
        }
    }

    #[test]
    fn go_types_of_another_package_go_by_what_is_around() {
        has(
            Language::Go,
            "var c http.Client; ds := []time.Duration{}; func f(o ...grpc.Option) io.Reader {}",
            &[
                ("Client", Type),
                ("Duration", Type),
                ("Option", Type),
                ("Reader", Type),
            ],
        );
        has(
            Language::Go,
            "c := &http.Client{Timeout: d}; func g(names ...string, opts ...Option)",
            &[
                ("Client", Type),
                ("Timeout", Variable),
                ("string", Type),
                ("Option", Type),
            ],
        );
        // A name before its type is not one, but a type before a brace,
        // a bracket or a comma is.
        has(
            Language::Go,
            "Next *Node; Items []Item; Shape interface { Area() }; x := Point{}; var p Point",
            &[
                ("Next", Variable),
                ("Node", Type),
                ("Items", Variable),
                ("Item", Type),
                ("Shape", Type),
                ("Point", Type),
            ],
        );
        // A field is a name, also when it is multiplied or returned.
        has(
            Language::Go,
            "if r.Body == nil { return a.Width * b.Height + a.Width*b.Depth + resp.Size }",
            &[
                ("Body", Variable),
                ("Width", Variable),
                ("Height", Variable),
                ("Depth", Variable),
                ("Size", Variable),
            ],
        );
    }

    #[test]
    fn go_numbers() {
        for number in [
            "1_000", "0x1F", "0X_ff", "0o17", "0b1010", "017", "1.5", "1.", ".5", "1e-3",
            "6.02E+23", "0x1p-2", "0x1.8P+3", "2i", "2.5i", "0x1fi",
        ] {
            let found = tokens(Language::Go, &format!("x = {number} + y"));
            assert_eq!(found[1], (number.to_string(), Number), "{found:?}");
            assert_eq!(found[2], ("y".to_string(), Variable), "{found:?}");
        }
        // The sign of an exponent is part of the number only after its
        // letter: `e` is a digit in hex.
        has(
            Language::Go,
            "a = 0x1e+2 - 1e+x; b = xs[1:2]",
            &[
                ("0x1e", Number),
                ("2", Number),
                ("1e", Number),
                ("1", Number),
            ],
        );
    }

    #[test]
    fn go_strings_and_comments_run_over_lines() {
        has(
            Language::Go,
            "a := `one \\n \"two\"\nthree` + \"x\\\"y\" + 'a' + '\\'' + '\\u00e9' + 'é'; b",
            &[
                ("`one \\n \"two\"", String),
                ("three`", String),
                ("\"x\\\"y\"", String),
                ("'a'", String),
                ("'\\''", String),
                ("'\\u00e9'", String),
                ("'é'", String),
                ("b", Variable),
            ],
        );
        // A tag is a raw string.
        has(
            Language::Go,
            "Name string `json:\"name\"` /* c\nd */ e",
            &[
                ("Name", Variable),
                ("string", Type),
                ("`json:\"name\"`", String),
                ("/* c", Comment),
                ("d */", Comment),
                ("e", Variable),
            ],
        );
        // Block comments do not nest, and a string in plain quotes ends
        // with its line.
        has(
            Language::Go,
            "/* a /* b */ c */ d = \"open\ne",
            &[("/* a /* b */", Comment), ("c", Variable), ("e", Variable)],
        );
    }

    #[test]
    fn go_is_read_again_from_a_change_on() {
        let mut buffer = Buffer::new("a := 1\ns := `\ntext\n`\nb := 2\n/*\nc */ d");
        let mut highlighter = Highlighter::default();
        highlighter.set_language(Some(Language::Go));
        let mut out = Vec::new();
        highlighter.tokens(&buffer, 2, &mut out);
        assert_eq!(out[0].kind, String);
        highlighter.tokens(&buffer, 6, &mut out);
        assert_eq!((out[0].kind, out[1].kind), (Comment, Variable));
        assert_eq!(highlighter.starts[2], State::Go(Go::RawStr));
        assert_eq!(highlighter.starts[6], State::Go(Go::BlockComment));

        // Taking away the opening backtick turns the string inside out.
        let start = crate::buffer::Position::new(1, 5);
        let end = crate::buffer::Position::new(1, 6);
        buffer.replace(start, end, "");
        highlighter.invalidate_from(buffer.take_changed_from().unwrap());
        assert_eq!(highlighter.starts.len(), 2);
        highlighter.tokens(&buffer, 2, &mut out);
        assert_eq!(out[0].kind, Variable);
        highlighter.tokens(&buffer, 4, &mut out);
        assert_eq!(out[0].kind, String);
    }

    #[test]
    fn only_lines_from_a_change_on_are_read_again() {
        let mut buffer = Buffer::new("a = 1\n'''\ntext\n'''\nb = 2");
        let mut highlighter = Highlighter::default();
        highlighter.set_language(Some(Language::Python));
        let mut out = Vec::new();
        highlighter.tokens(&buffer, 4, &mut out);
        assert_eq!(out[0].kind, Variable);
        assert_eq!(highlighter.starts.len(), 6);

        // Taking away the opening quotes turns the string inside out.
        let start = crate::buffer::Position::new(1, 0);
        let end = crate::buffer::Position::new(1, 3);
        buffer.replace(start, end, "");
        highlighter.invalidate_from(buffer.take_changed_from().unwrap());
        assert_eq!(highlighter.starts.len(), 2);
        assert!(highlighter.has_reached(2));
        assert!(!highlighter.has_reached(4));
        highlighter.tokens(&buffer, 4, &mut out);
        assert_eq!(out[0].kind, String);
        highlighter.tokens(&buffer, 2, &mut out);
        assert_eq!(out[0].kind, Variable);
    }

    #[test]
    fn shell_words_numbers_and_comments() {
        has(
            Language::Shell,
            "#!/bin/bash\nif [ -f \"$f\" ]; then echo 2>&1 done; fi # end",
            &[
                ("#!/bin/bash", Comment),
                ("if", Control),
                ("[", Function),
                ("\"", String),
                ("$f", Variable),
                ("then", Control),
                ("echo", Function),
                ("2", Number),
                ("fi", Control),
                ("# end", Comment),
            ],
        );
        // `done` after `echo` is a word given to it, not the keyword.
        let found = tokens(Language::Shell, "echo done test");
        assert!(found.iter().all(|(_, kind)| *kind == Function), "{found:?}");
        has(
            Language::Shell,
            "for name in a b; do\n  local count=1 other\ndone\ncase $x in\n  y) exit 3;;\nesac",
            &[
                ("for", Control),
                ("name", Variable),
                ("in", Control),
                ("do", Control),
                ("local", Keyword),
                ("count", Variable),
                ("other", Variable),
                ("done", Control),
                ("case", Control),
                ("$x", Variable),
                ("esac", Control),
                ("exit", Control),
                ("3", Number),
            ],
        );
        has(
            Language::Shell,
            "function greet {\n  greet2() { :; }\n}\nPATH=/bin:$PATH make -j 4\n[[ $a == b ]]",
            &[
                ("function", Keyword),
                ("greet", Function),
                ("greet2", Function),
                ("PATH", Variable),
                ("$PATH", Variable),
                ("4", Number),
                ("[[", Keyword),
                ("]]", Keyword),
            ],
        );
        // `make` comes after an assignment, so it is the command; a word
        // that is not a builtin is plain.
        let found = tokens(Language::Shell, "A=1 B=\"x\" make all");
        assert!(!found.iter().any(|(text, _)| text == "make"), "{found:?}");
        let found = tokens(Language::Shell, "A=1 echo x=2");
        assert!(found.contains(&("echo".into(), Function)), "{found:?}");
        assert!(!found.iter().any(|(text, _)| text == "x"), "{found:?}");
    }

    #[test]
    fn a_hash_starts_a_comment_only_at_the_start_of_a_word() {
        let found = tokens(Language::Shell, "echo $# ${#x} a#b \"s\"#t x;#c");
        assert_eq!(
            found
                .iter()
                .filter(|(_, kind)| *kind == Comment)
                .collect::<Vec<_>>(),
            [&("#c".to_string(), Comment)]
        );
        has(
            Language::Shell,
            "echo $# ${#x} $? $@ $1 $$",
            &[
                ("$#", Variable),
                ("${#x}", Variable),
                ("$?", Variable),
                ("$@", Variable),
                ("$1", Variable),
                ("$$", Variable),
            ],
        );
    }

    #[test]
    fn shell_strings_run_over_lines() {
        has(
            Language::Shell,
            "a=\"one \\\" $b\ntwo ${c:-d} three\" 'x $y\nz' $'e\\'f'\ng=$(ls)",
            &[
                ("\"one \\\" ", String),
                ("$b", Variable),
                ("two ", String),
                ("${c:-d}", Variable),
                (" three\"", String),
                ("'x $y", String),
                ("z'", String),
                ("$'e\\'f'", String),
                ("g", Variable),
                ("$(", Variable),
            ],
        );
        // A `\` before a quote keeps it from starting a string.
        let found = tokens(Language::Shell, "echo \\\" it\\'s");
        assert!(found.iter().all(|(_, kind)| *kind != String), "{found:?}");
    }

    #[test]
    fn heredocs_are_strings_up_to_their_delimiter() {
        let text = "cat <<EOF | sort\nhi $name\n  EOF\nEOF\necho\n\
                    cat <<-'END'\n\tno $x\n\tEND\nread\ncat << \"Q\"\nQ\ntrue";
        let lines = tokens_of_text(Language::Shell, text);
        let kinds = |line: usize| {
            lines[line]
                .iter()
                .map(|token| token.kind)
                .collect::<Vec<_>>()
        };
        // `cat` is no builtin: only the delimiter is coloured.
        assert_eq!(kinds(0), [String]);
        assert_eq!(kinds(1), [String, Variable]);
        // Spaces before the delimiter make it a line of the heredoc.
        assert_eq!(kinds(2), [String]);
        assert_eq!(kinds(3), [String]);
        assert_eq!(kinds(4), [Function]);
        assert_eq!(kinds(5), [String]);
        // Quoted, nothing is expanded; with `-`, tabs go before the end.
        assert_eq!(kinds(6), [String]);
        assert_eq!(kinds(7), [String]);
        assert_eq!(kinds(8), [Function]);
        assert_eq!(kinds(10), [String]);
        assert_eq!(kinds(11), [Function]);
        // A here-string and a shift are no heredocs.
        let lines = tokens_of_text(Language::Shell, "cat <<< x\necho $((1<<2))\necho");
        assert_eq!(lines[2][0].kind, Function);
    }

    #[test]
    fn every_start_of_a_shell_script_is_read() {
        let text = "#!/bin/sh\né=\"ü $ñ ${ö\" 'é\n✓' $'é\\\n<<-\"É\" a#é \\é $(é) `é`\n\
                    \tÉ\ncase é in é) é;; esac\nx+=( é ) [[ é ]] <<é\né\n";
        let states = [
            State::default(),
            State::Sh(Sh::Double),
            State::Sh(Sh::Single),
            State::Sh(Sh::Heredoc {
                hash: 0,
                len: 1,
                tabs: true,
                expand: true,
            }),
        ];
        for end in (0..=text.len()).filter(|end| text.is_char_boundary(*end)) {
            for line in text[..end].split('\n') {
                for state in states {
                    let mut out = Vec::new();
                    lex(Language::Shell, state, line, &mut out);
                    let mut last = 0;
                    for token in &out {
                        assert!(token.range.start >= last, "{line}: {out:?}");
                        assert!(token.range.start < token.range.end, "{line}: {out:?}");
                        assert!(token.range.end <= line.len(), "{line}: {out:?}");
                        assert!(line.is_char_boundary(token.range.start), "{line}");
                        assert!(line.is_char_boundary(token.range.end), "{line}");
                        last = token.range.end;
                    }
                }
            }
            tokens_of_text(Language::Shell, &text[..end]);
        }
    }

    #[test]
    fn a_very_long_line_is_left_plain() {
        let line = "x ".repeat(MAX_LEX_LEN);
        let mut out = Vec::new();
        let state = State::Js(Js::BlockComment);
        assert_eq!(lex(Language::JavaScript, state, &line, &mut out), state);
        assert!(out.is_empty());
    }
}
