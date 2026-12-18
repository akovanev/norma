//! Where a name is declared, implemented and used, for Go to Definition,
//! Go to Implementations and Go to References.
//!
//! This goes by the name alone, not by what the code means: there is no
//! language server behind it. A name is declared where a word that
//! declares things comes before it (`fn`, `def`, `class`, `func`, `const`,
//! a type and an access modifier in C#…); it is used wherever it is,
//! outside comments and strings, which the lexers of `syntax` tell. So two
//! things with one name are not told apart, and the places are those of
//! the text on disk, or of an open file's text when it is given.
//!
//! [`search`] answers one question with a list of places, so that
//! something that knows more (a language server) could answer it instead.

use std::{
    fs,
    ops::Range,
    path::{Path, PathBuf},
};

use crate::{
    buffer::Position,
    syntax::{Language, LineLexer, Token, TokenKind},
};

/// No more places than this are found for one question.
pub const MAX_PLACES: usize = 10_000;

/// Files larger than this are not looked through: they are rarely
/// written by hand.
const MAX_FILE_LEN: u64 = 2 * 1024 * 1024;

/// What is asked about a name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Query {
    /// Where it is declared.
    Definitions,
    /// Where a trait, interface or class is implemented or extended, and
    /// where a function of that name has a body.
    Implementations,
    /// Everywhere it is, its declarations too.
    References,
}

/// The languages whose code is looked through together: JavaScript and
/// TypeScript use each other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Family {
    Python,
    Script,
    Rust,
    CSharp,
    Go,
}

fn family(language: Language) -> Option<Family> {
    match language {
        Language::Python => Some(Family::Python),
        Language::JavaScript | Language::TypeScript => Some(Family::Script),
        Language::Rust => Some(Family::Rust),
        Language::CSharp => Some(Family::CSharp),
        Language::Go => Some(Family::Go),
        Language::Json | Language::Html | Language::Markdown | Language::Shell => None,
    }
}

/// Whether names in files of `language` can be looked for.
pub fn has_names(language: Language) -> bool {
    family(language).is_some()
}

/// The name that `offset` is in, or just after, in `line`: a byte range.
pub fn word_at(line: &str, offset: usize) -> Option<Range<usize>> {
    let offset = offset.min(line.len());
    if !line.is_char_boundary(offset) {
        return None;
    }
    let start = line[..offset]
        .char_indices()
        .rev()
        .take_while(|(_, c)| is_word_char(*c))
        .last()
        .map_or(offset, |(index, _)| index);
    let end = offset
        + line[offset..]
            .char_indices()
            .find(|(_, c)| !is_word_char(*c))
            .map_or(line.len() - offset, |(index, _)| index);
    let word = &line[start..end];
    let first = word.chars().next()?;
    (!first.is_numeric()).then_some(start..end)
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// A place a name was found in a text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub line: usize,
    /// The name, in bytes of the line.
    pub range: Range<usize>,
    /// Declared for a part of the code only (a local variable, a
    /// parameter): it means nothing in other files.
    pub local: bool,
}

/// What kind of thing a declaration declares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Function,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Declared {
    kind: Kind,
    local: bool,
    /// For a function: whether it has a body here, or is only declared
    /// (in a trait, an interface, as abstract).
    body: bool,
}

impl Declared {
    fn of(kind: Kind) -> Self {
        Self {
            kind,
            local: false,
            body: true,
        }
    }

    fn local() -> Self {
        Self {
            kind: Kind::Other,
            local: true,
            body: true,
        }
    }
}

/// Where `name` is in `text`, code in `language`, as `query` asks.
pub fn scan(language: Language, text: &str, name: &str, query: Query) -> Vec<Hit> {
    let Some(family) = family(language) else {
        return Vec::new();
    };
    let mut hits = Vec::new();
    if name.is_empty() || !text.contains(name) {
        return hits;
    }
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lexer = LineLexer::new(language);
    let mut tokens = Vec::new();
    // Inside `const (`, `var (` or `type (` in Go.
    let mut group = false;
    for (index, line) in text.split('\n').enumerate() {
        let line = line.strip_suffix('\r').unwrap_or(line);
        lexer.tokens(line, &mut tokens);
        let opens_group = family == Family::Go && opens_group(line);
        if family == Family::Go && line.trim() == ")" {
            group = false;
        }
        if line.contains(name) {
            for range in occurrences(line, name) {
                if in_comment_or_string(&tokens, range.start) {
                    continue;
                }
                let context = Context {
                    line,
                    range: range.clone(),
                    group,
                };
                let hit = match query {
                    Query::References => Some(false),
                    Query::Definitions => declared(family, &context).map(|found| found.local),
                    Query::Implementations => {
                        let function = declared(family, &context)
                            .is_some_and(|found| found.kind == Kind::Function && found.body);
                        (function || implements(family, &context)).then_some(false)
                    }
                };
                if let Some(local) = hit {
                    hits.push(Hit {
                        line: index,
                        range,
                        local,
                    });
                    if hits.len() == MAX_PLACES {
                        return hits;
                    }
                }
            }
        }
        if opens_group {
            group = true;
        }
    }
    hits
}

/// Where `name` is in `line` as a whole word.
fn occurrences<'a>(line: &'a str, name: &'a str) -> impl Iterator<Item = Range<usize>> + 'a {
    line.match_indices(name).filter_map(move |(start, _)| {
        let end = start + name.len();
        let before = line[..start].chars().next_back();
        let after = line[end..].chars().next();
        let alone = !before.is_some_and(is_word_char) && !after.is_some_and(is_word_char);
        alone.then_some(start..end)
    })
}

fn in_comment_or_string(tokens: &[Token], at: usize) -> bool {
    tokens.iter().any(|token| {
        token.range.contains(&at)
            && matches!(
                token.kind,
                TokenKind::Comment | TokenKind::String | TokenKind::Regex
            )
    })
}

/// A name found in a line, and what is around it.
struct Context<'a> {
    line: &'a str,
    range: Range<usize>,
    /// Inside a group of declarations (Go's `const (`).
    group: bool,
}

impl<'a> Context<'a> {
    fn before(&self) -> &'a str {
        &self.line[..self.range.start]
    }

    fn after(&self) -> &'a str {
        &self.line[self.range.end..]
    }

    /// The word right before the name, if a word is.
    fn word_before(&self) -> Option<&'a str> {
        last_word(self.before()).map(|(word, _)| word)
    }

    /// The last character before the name that is not a space.
    fn char_before(&self) -> Option<char> {
        self.before().trim_end().chars().next_back()
    }

    /// The name is the first thing on its line.
    fn starts_line(&self) -> bool {
        self.before().trim().is_empty()
    }

    fn indented(&self) -> bool {
        self.line.starts_with([' ', '\t'])
    }

    fn first_word(&self) -> Option<&'a str> {
        first_word(self.line)
    }

    /// Inside brackets opened before the name on its line: a list of
    /// parameters.
    fn in_parentheses(&self) -> bool {
        let before = self.before();
        before.matches('(').count() > before.matches(')').count()
    }

    /// The line goes on to a body: it does not end with `;`.
    fn has_body(&self) -> bool {
        let line = self.line.trim_end();
        !line.ends_with(';') || line.contains("=>")
    }
}

/// The last word of `text`, if it ends with one, and what is before it.
fn last_word(text: &str) -> Option<(&str, &str)> {
    let text = text.trim_end();
    let start = text
        .char_indices()
        .rev()
        .take_while(|(_, c)| is_word_char(*c))
        .last()?
        .0;
    Some((&text[start..], &text[..start]))
}

fn first_word(text: &str) -> Option<&str> {
    let text = text.trim_start();
    let end = text
        .char_indices()
        .find(|(_, c)| !is_word_char(*c))
        .map_or(text.len(), |(index, _)| index);
    (end > 0).then(|| &text[..end])
}

/// Whether the words of `text` are all among `words` (and there is
/// nothing else but spaces).
fn only_words(text: &str, words: &[&str]) -> bool {
    text.split_whitespace().all(|word| words.contains(&word))
}

/// What the name is declared as here, if it is declared here.
fn declared(family: Family, at: &Context) -> Option<Declared> {
    match family {
        Family::Rust => rust_declared(at),
        Family::Python => python_declared(at),
        Family::Script => script_declared(at),
        Family::Go => go_declared(at),
        Family::CSharp => csharp_declared(at),
    }
}

fn rust_declared(at: &Context) -> Option<Declared> {
    let before = at.before().trim_end();
    if before.ends_with("macro_rules!") {
        return Some(Declared::of(Kind::Other));
    }
    match last_word(before) {
        Some(("fn", _)) => Some(Declared {
            body: at.has_body(),
            ..Declared::of(Kind::Function)
        }),
        Some(("struct" | "enum" | "trait" | "type" | "const" | "static" | "mod" | "union", _)) => {
            Some(Declared::of(Kind::Other))
        }
        Some(("let", _)) => Some(Declared::local()),
        Some(("mut" | "ref", rest)) => match last_word(rest) {
            Some(("static", _)) => Some(Declared::of(Kind::Other)),
            Some(("let" | "ref", _)) => Some(Declared::local()),
            _ => None,
        },
        // A parameter: `fn area(&self, scale: f64)`.
        _ if matches!(at.char_before(), Some('(' | ','))
            && at.after().trim_start().starts_with(':')
            && !at.after().trim_start().starts_with("::")
            && at.in_parentheses()
            && at.before().contains("fn ") =>
        {
            Some(Declared::local())
        }
        _ => None,
    }
}

fn python_declared(at: &Context) -> Option<Declared> {
    match at.word_before() {
        Some("def") => return Some(Declared::of(Kind::Function)),
        Some("class") => return Some(Declared::of(Kind::Other)),
        Some("for") => return Some(Declared::local()),
        _ => {}
    }
    let after = at.after().trim_start();
    if at.starts_line() && after.starts_with('=') && !after.starts_with("==") {
        return Some(if at.indented() {
            Declared::local()
        } else {
            Declared::of(Kind::Other)
        });
    }
    // A parameter: `def greet(self, name: str, times=2)`.
    let opens = matches!(at.first_word(), Some("def" | "async"));
    (opens && matches!(at.char_before(), Some('(' | ',')) && at.in_parentheses())
        .then(Declared::local)
}

/// Words that can come before a method or a field in a class of
/// JavaScript or TypeScript.
const SCRIPT_MODIFIERS: [&str; 14] = [
    "async",
    "static",
    "public",
    "private",
    "protected",
    "readonly",
    "get",
    "set",
    "abstract",
    "override",
    "export",
    "default",
    "declare",
    "accessor",
];

fn script_declared(at: &Context) -> Option<Declared> {
    let before = at.before();
    match last_word(before) {
        Some(("function", _)) => return Some(Declared::of(Kind::Function)),
        Some(("class" | "interface" | "type" | "enum" | "namespace", _)) => {
            return Some(Declared::of(Kind::Other));
        }
        Some(("const" | "let" | "var", _)) => {
            return Some(if at.indented() {
                Declared::local()
            } else {
                Declared::of(Kind::Other)
            });
        }
        _ => {}
    }
    // `function* name`.
    if before.trim_end().ends_with('*')
        && last_word(before.trim_end().trim_end_matches('*'))
            .is_some_and(|(word, _)| word == "function")
    {
        return Some(Declared::of(Kind::Function));
    }
    let after = at.after().trim_start();
    let line = at.line.trim_end();
    if only_words(before, &SCRIPT_MODIFIERS) {
        let modified = !before.trim().is_empty();
        // A method: `area(): number {`, or only its signature, in an
        // interface or as abstract.
        if after.starts_with(['(', '<']) {
            if line.ends_with('{') {
                return Some(Declared::of(Kind::Function));
            }
            if line.ends_with(';') && after.contains("):") && !after.contains('=') {
                return Some(Declared {
                    body: false,
                    ..Declared::of(Kind::Function)
                });
            }
        }
        // A field: `readonly name = "circle";`, `name: string;`.
        let field = after.starts_with([':', '=', '?', '!', ';']) && !after.starts_with("==");
        if field && (modified || line.ends_with(';')) {
            return Some(Declared::of(Kind::Other));
        }
    }
    // A parameter with a type, `(radius: number)`, or one that is a
    // field too, `constructor(private radius: number)`.
    let listed = matches!(at.char_before(), Some('(' | ',')) && at.in_parentheses();
    if listed && after.starts_with([':', '?']) {
        return Some(Declared::local());
    }
    let (word, rest) = last_word(before)?;
    let modifier = SCRIPT_MODIFIERS.contains(&word)
        && matches!(rest.trim_end().chars().next_back(), Some('(' | ','));
    modifier.then(|| Declared::of(Kind::Other))
}

fn opens_group(line: &str) -> bool {
    matches!(line.trim_end(), "const (" | "var (" | "type (")
}

fn go_declared(at: &Context) -> Option<Declared> {
    let before = at.before();
    match last_word(before) {
        Some(("func", _)) => {
            return Some(Declared {
                body: at.line.trim_end().ends_with('{'),
                ..Declared::of(Kind::Function)
            });
        }
        Some(("type", _)) => return Some(Declared::of(Kind::Other)),
        Some(("var" | "const", _)) => {
            return Some(if at.indented() {
                Declared::local()
            } else {
                Declared::of(Kind::Other)
            });
        }
        _ => {}
    }
    // A method: `func (c *Circle) Area() float64 {`.
    if before.trim_start().starts_with("func")
        && before.trim_end().ends_with(')')
        && !at.in_parentheses()
    {
        return Some(Declared {
            body: at.line.trim_end().ends_with('{'),
            ..Declared::of(Kind::Function)
        });
    }
    if at.group && at.starts_line() {
        return Some(Declared::of(Kind::Other));
    }
    // `x := …`, `a, x := …`, `for i, b := range …`.
    let after = at.after().trim_start();
    let assigns = after.starts_with(":=")
        || after.starts_with(',')
            && after.find(":=").is_some_and(|end| {
                after[..end]
                    .chars()
                    .all(|c| is_word_char(c) || c == ',' || c.is_whitespace())
            });
    let leads =
        at.starts_line() || at.char_before() == Some(',') || at.word_before() == Some("for");
    if assigns && leads {
        return Some(Declared::local());
    }
    // A parameter or a named result: `func serve(w http.ResponseWriter)`.
    let typed = at
        .after()
        .strip_prefix(' ')
        .and_then(|rest| rest.chars().next())
        .is_some_and(|c| is_word_char(c) || matches!(c, '*' | '[' | '.'));
    let listed = matches!(at.char_before(), Some('(' | ',')) && at.in_parentheses();
    (at.first_word() == Some("func") && listed && typed).then(Declared::local)
}

/// Words that can start the declaration of a member in C#.
const CSHARP_MODIFIERS: [&str; 20] = [
    "public",
    "private",
    "protected",
    "internal",
    "static",
    "readonly",
    "const",
    "override",
    "virtual",
    "abstract",
    "async",
    "sealed",
    "extern",
    "unsafe",
    "partial",
    "new",
    "volatile",
    "event",
    "required",
    "file",
];

/// Words that come before a name in C# without declaring it.
const CSHARP_NOT_TYPES: [&str; 22] = [
    "return", "new", "await", "throw", "else", "case", "in", "is", "as", "out", "ref", "params",
    "using", "goto", "yield", "typeof", "nameof", "default", "sizeof", "when", "where", "this",
];

fn csharp_declared(at: &Context) -> Option<Declared> {
    let word = at.word_before();
    match word {
        Some("class" | "struct" | "interface" | "enum" | "record" | "namespace") => {
            return Some(Declared::of(Kind::Other));
        }
        Some("var") => return Some(Declared::local()),
        _ => {}
    }
    let modified = at
        .first_word()
        .is_some_and(|first| CSHARP_MODIFIERS.contains(&first));
    let after = at.after().trim_start();
    // A constructor: `public Circle(double radius)`.
    if word.is_some_and(|word| CSHARP_MODIFIERS.contains(&word)) && after.starts_with('(') {
        return Some(Declared::of(Kind::Function));
    }
    // After a type: a word that is not a keyword, or the end of a generic,
    // an array or a nullable type.
    let typed = match word {
        Some(word) => !CSHARP_NOT_TYPES.contains(&word) && !CSHARP_MODIFIERS.contains(&word),
        None => matches!(at.char_before(), Some('>' | ']' | '?')),
    };
    if !typed {
        return None;
    }
    if modified && at.in_parentheses() {
        // A parameter of a member being declared.
        return Some(Declared::local());
    }
    if modified {
        let function = after.starts_with(['(', '<']);
        return Some(if function {
            Declared {
                body: at.has_body(),
                ..Declared::of(Kind::Function)
            }
        } else {
            Declared::of(Kind::Other)
        });
    }
    // A local with its type: `double area = …;`.
    let alone = at.before().split_whitespace().count() == 1;
    (alone && at.indented() && after.starts_with(['=', ';']) && !after.starts_with("=="))
        .then(Declared::local)
}

/// Whether the name is implemented or extended here: `impl Shape for
/// Circle`, `class Circle implements Shape`, `class Circle : IShape`,
/// `class Greeter(Base)`.
fn implements(family: Family, at: &Context) -> bool {
    let before = at.before();
    match family {
        Family::Rust => {
            let line = at.line.trim_start();
            let line = line.strip_prefix("unsafe ").unwrap_or(line);
            if !line.starts_with("impl") {
                return false;
            }
            let before = before.trim();
            let before = before.strip_prefix("unsafe ").unwrap_or(before);
            // Right after `impl` and its generics, or after its `for`.
            before.ends_with(" for")
                || before
                    .strip_prefix("impl")
                    .is_some_and(|rest| generics_only(rest.trim()))
        }
        Family::Script => {
            let declares = has_word(before, "class") || has_word(before, "interface");
            declares && (has_word(before, "implements") || has_word(before, "extends"))
        }
        Family::CSharp => {
            let declares = ["class", "struct", "record", "interface"]
                .iter()
                .any(|word| has_word(before, word));
            declares && before.contains(':')
        }
        Family::Python => at.first_word() == Some("class") && at.in_parentheses(),
        // Go's interfaces are met without saying so.
        Family::Go => false,
    }
}

/// Whether `text` is nothing, or one list of generics: `<'a, T: Shape>`.
fn generics_only(text: &str) -> bool {
    let Some(rest) = text.strip_prefix('<') else {
        return text.is_empty();
    };
    let mut depth = 1;
    for (index, c) in rest.char_indices() {
        match c {
            '<' => depth += 1,
            '>' => {
                depth -= 1;
                if depth == 0 {
                    return rest[index + 1..].trim().is_empty();
                }
            }
            _ => {}
        }
    }
    false
}

fn has_word(text: &str, word: &str) -> bool {
    occurrences(text, word).next().is_some()
}

/// A place a name was found in a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub path: PathBuf,
    pub line: usize,
    /// The name, in bytes of `text`.
    pub range: Range<usize>,
    /// The line it is in, cut short when it is long.
    pub text: String,
}

impl Place {
    pub fn position(&self) -> Position {
        Position::new(self.line, self.range.start)
    }
}

/// How much of a line a place keeps.
const MAX_TEXT_LEN: usize = 300;

/// A question about the name at a place in a file.
#[derive(Debug, Clone)]
pub struct Request {
    /// The file it was asked in.
    pub path: PathBuf,
    pub language: Language,
    pub name: String,
    /// Where the caret was.
    pub position: Position,
    pub query: Query,
}

/// Answers `request` by looking through the file it was asked in and then
/// through `files`, those in the same languages. The text of a file in
/// `open` is used instead of what is on disk (it may not be saved yet).
/// The places of the file it was asked in come first. Blocking: reads
/// files.
///
/// A local declaration counts only in the file it was asked in, and only
/// the nearest one above the caret, if there is one.
pub fn search(request: &Request, files: &[PathBuf], open: &[(PathBuf, String)]) -> Vec<Place> {
    let Some(asked_family) = family(request.language) else {
        return Vec::new();
    };
    let others = files.iter().filter(|path| {
        **path != request.path && Language::of(path).and_then(family) == Some(asked_family)
    });
    let mut places = Vec::new();
    let mut locals = Vec::new();
    for path in std::iter::once(&request.path).chain(others) {
        let Some(language) = Language::of(path) else {
            continue;
        };
        let Some(text) = text_of(path, open) else {
            continue;
        };
        let first = *path == request.path;
        let hits = scan(language, &text, &request.name, request.query);
        if hits.is_empty() {
            continue;
        }
        let lines: Vec<&str> = text
            .strip_prefix('\u{feff}')
            .unwrap_or(&text)
            .split('\n')
            .collect();
        for hit in hits {
            if hit.local && !first {
                continue;
            }
            let line = lines.get(hit.line).copied().unwrap_or_default();
            let line = line.strip_suffix('\r').unwrap_or(line);
            let place = place(path, line, &hit);
            if hit.local {
                locals.push(place);
            } else {
                places.push(place);
            }
            if places.len() == MAX_PLACES {
                return places;
            }
        }
    }
    if request.query == Query::Definitions {
        let nearest = locals
            .iter()
            .filter(|place| place.position() <= request.position)
            .max_by_key(|place| place.position());
        if let Some(nearest) = nearest {
            return vec![nearest.clone()];
        }
        if places.is_empty() {
            return locals;
        }
        return places;
    }
    // Only declarations are local; the rest are in the order they were
    // found in, file by file.
    places
}

/// Where `name` is declared in `files`, whatever their language, for a
/// name with no file to ask in (one the assistant wrote). Locals are left
/// out: they mean nothing outside their part of the code. The text of a
/// file in `open` is used instead of what is on disk. Blocking: reads
/// files.
pub fn declarations(name: &str, files: &[PathBuf], open: &[(PathBuf, String)]) -> Vec<Place> {
    let mut places = Vec::new();
    for path in files {
        let Some(language) = Language::of(path).filter(|language| has_names(*language)) else {
            continue;
        };
        let Some(text) = text_of(path, open) else {
            continue;
        };
        let hits = scan(language, &text, name, Query::Definitions);
        if hits.iter().all(|hit| hit.local) {
            continue;
        }
        let lines: Vec<&str> = text
            .strip_prefix('\u{feff}')
            .unwrap_or(&text)
            .split('\n')
            .collect();
        for hit in hits.iter().filter(|hit| !hit.local) {
            let line = lines.get(hit.line).copied().unwrap_or_default();
            let line = line.strip_suffix('\r').unwrap_or(line);
            places.push(place(path, line, hit));
            if places.len() == MAX_PLACES {
                return places;
            }
        }
    }
    places
}

fn place(path: &Path, line: &str, hit: &Hit) -> Place {
    let mut cut = line.len().min(MAX_TEXT_LEN).max(hit.range.end);
    while !line.is_char_boundary(cut) {
        cut += 1;
    }
    Place {
        path: path.to_path_buf(),
        line: hit.line,
        range: hit.range.clone(),
        text: line[..cut].to_string(),
    }
}

/// The text of the file at `path`: as it is open, or as it is on disk if
/// it is text and not too large.
fn text_of(path: &Path, open: &[(PathBuf, String)]) -> Option<String> {
    if let Some((_, text)) = open.iter().find(|(open, _)| open == path) {
        return Some(text.clone());
    }
    let size = fs::metadata(path).ok()?.len();
    if size > MAX_FILE_LEN {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    if bytes.contains(&0) {
        return None;
    }
    String::from_utf8(bytes).ok()
}

#[cfg(test)]
mod tests;
