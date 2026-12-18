//! Places in the code that an answer of the assistant names: a file, a
//! line of it, or a name declared somewhere in the open folders.
//!
//! A model writes them as links (`[a](src/a.rs#L10)`) or, more often, as
//! code (`` `src/a.rs:10` ``, `` `Editor::go_to` ``, `` `parse()` ``).
//! Whether a text looks like one is told from the text alone
//! ([`of_code`], [`of_address`]), as an answer is being written; where it
//! leads is found only when it is clicked, on a background thread
//! ([`find_file`], [`find_name`]).

use std::path::{Component, Path, PathBuf};

use crate::{
    buffer::{Position, Selection},
    file_icon::FileIcon,
    file_list,
    symbols::{self, Place},
    syntax::{self, Language, TokenKind},
};

/// Where a link in an answer leads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// A file, as it was written: from one of the open folders, or from
    /// the root of the disk. The line and the column count from 1. `end`
    /// is the last line of a range (`#L10-L20`, `:10-20`), which is then
    /// selected whole, from `line` on; never before `line`.
    File {
        path: String,
        line: Option<usize>,
        column: Option<usize>,
        end: Option<usize>,
    },
    /// A name declared somewhere in the code, and the type (or module) it
    /// was written in, as in `Type::name` or `Type.name`. `near` is the
    /// file named before it in the same text ("`src/a.rs`, in `draw`"),
    /// as it was written: where the name is looked for first.
    Name {
        name: String,
        owner: Option<String>,
        near: Option<String>,
    },
}

/// Endings of files of code that the icons of the tree do not tell.
const MORE_ENDINGS: [&str; 24] = [
    "c", "h", "cc", "cpp", "cxx", "hpp", "java", "kt", "kts", "swift", "rb", "php", "sql", "proto",
    "vue", "svelte", "lua", "dart", "scala", "gradle", "graphql", "m", "mm", "zig",
];

/// Words that are values or kinds of things in most languages rather than
/// names declared in the folder: never links, whatever the lexers say.
const NOT_NAMES: [&str; 22] = [
    "true",
    "false",
    "True",
    "False",
    "null",
    "nil",
    "None",
    "undefined",
    "NaN",
    "self",
    "Self",
    "this",
    "super",
    "crate",
    "Some",
    "Ok",
    "Err",
    "Option",
    "Result",
    "String",
    "Vec",
    "Box",
];

/// What the members of are the languages' own, not the folder's:
/// `Vec::new()`, `console.log`, `Math.max` are not links.
const NOT_OWNERS: [&str; 18] = [
    "std", "core", "Option", "Result", "String", "Vec", "Box", "Some", "Ok", "Err", "console",
    "Math", "JSON", "Object", "Array", "Promise", "fmt", "os",
];

/// The languages whose words are not names.
const LANGUAGES: [Language; 6] = [
    Language::Python,
    Language::JavaScript,
    Language::TypeScript,
    Language::Rust,
    Language::CSharp,
    Language::Go,
];

/// Where the text of a span of code leads, if it looks like a place in
/// the code: a path (with a `/`, or the name of a file with an ending
/// that is known), maybe with `:line`, `:line:column` or `#Lline`; or a
/// name (`name()`, `Type::name`, `Type.name`, `snake_case`, `CamelCase`).
/// Not a plain word, a keyword, a number, or anything with a blank in it.
pub fn of_code(text: &str) -> Option<Target> {
    let text = text.trim();
    if text.is_empty() || text.chars().any(char::is_whitespace) || text.contains("://") {
        return None;
    }
    file(text, true).or_else(|| name(text))
}

/// Where the address of a Markdown link leads, if it is not on the web:
/// `src/a.rs`, `src/a.rs#L10`, `src/a.rs#L10-L20`, `src/a.rs:10:5`,
/// `file:///…`. Any path counts, known ending or not.
pub fn of_address(address: &str) -> Option<Target> {
    let address = address.trim();
    if address.contains("://") && !address.starts_with("file://") || address.starts_with("mailto:")
    {
        return None;
    }
    let address = address.strip_prefix("file://").unwrap_or(address);
    file(address, false)
}

/// `text` as a path and where in the file, if it is one. With `strict`,
/// only what plainly looks like a path counts.
fn file(text: &str, strict: bool) -> Option<Target> {
    let Written {
        path,
        line,
        column,
        end,
    } = split_place(text);
    if path.is_empty() || path.starts_with('-') {
        return None;
    }
    if strict && !looks_like_path(path) {
        return None;
    }
    Some(Target::File {
        path: path.to_string(),
        line,
        column,
        end,
    })
}

/// A path as written, and where in it: what [`split_place`] reads.
struct Written<'a> {
    path: &'a str,
    line: Option<usize>,
    column: Option<usize>,
    /// The last line of a range, never before `line`.
    end: Option<usize>,
}

/// A path and the line and column after it, and the last line of a range:
/// `#L10`, `#L10-L20`, `#L10-20`, `#L10C5`, `:10`, `:10:5`, `:10-20`. Read
/// from the right, digits only, so `C:\a.rs` stays a path. A range written
/// backwards (`#L20-L10`) is the same lines; an end that is not a number
/// is no end.
fn split_place(text: &str) -> Written<'_> {
    let place = |path, line: Option<usize>, column, end: Option<usize>| {
        // Lines from `line` to `end`, whichever way they were written.
        let (line, end) = match (line, end) {
            (Some(line), Some(end)) => (Some(line.min(end)), Some(line.max(end))),
            _ => (line, None),
        };
        Written {
            path,
            line,
            column,
            end,
        }
    };
    if let Some((path, fragment)) = text.split_once('#') {
        let fragment = fragment.strip_prefix('L').unwrap_or("");
        let (start, end) = fragment.split_once('-').unwrap_or((fragment, ""));
        let (first, column) = start.split_once('C').unwrap_or((start, ""));
        // `L20`, `L20C3`: the end's column is not kept.
        let end = end.strip_prefix('L').unwrap_or(end);
        let end = end.split_once('C').map_or(end, |(line, _)| line);
        return place(path, number(first), number(column), number(end));
    }
    let Some((rest, last)) = text.rsplit_once(':') else {
        return place(text, None, None, None);
    };
    // `:10-20` is from line 10 to 20.
    let (last, end) = last.split_once('-').unwrap_or((last, ""));
    let Some(last) = number(last) else {
        return place(text, None, None, None);
    };
    match rest.rsplit_once(':') {
        Some((path, line)) if number(line).is_some() => place(path, number(line), Some(last), None),
        _ => place(rest, Some(last), None, number(end)),
    }
}

/// `text` as a number, if it is only digits.
fn number(text: &str) -> Option<usize> {
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

/// Whether `path` plainly is one: made of the characters paths are made
/// of, with a letter in it, and with a `/` (or a `\`) or the name of a
/// file whose ending is known.
fn looks_like_path(path: &str) -> bool {
    let allowed = |c: char| c.is_alphanumeric() || "_-./\\~@+".contains(c);
    // A drive, as in `C:\`.
    let rest = match path.as_bytes() {
        [drive, b':', b'\\' | b'/', ..] if drive.is_ascii_alphabetic() => &path[2..],
        _ => path,
    };
    if !rest.chars().all(allowed) || !rest.chars().any(char::is_alphabetic) {
        return false;
    }
    let name = rest.rsplit(['/', '\\']).next().unwrap_or(rest);
    if rest.contains(['/', '\\']) {
        // Not `//`, `a//b` or `1/2`: each part a name, one with a letter.
        let parts: Vec<&str> = rest.split(['/', '\\']).collect();
        let inner = &parts[1..parts.len().saturating_sub(1).max(1)];
        return inner.iter().all(|part| !part.is_empty())
            && parts
                .iter()
                .any(|part| part.chars().any(char::is_alphabetic));
    }
    // `self.config`, `console.log`: a member, not a file.
    let first = name.split('.').next().unwrap_or(name);
    if NOT_OWNERS.contains(&first) || NOT_NAMES.contains(&first) {
        return false;
    }
    known_file_name(name)
}

/// `text` as a name, for a path with no `/` that was not found:
/// `response.json` may be a member as well as a file.
pub fn as_name(text: &str) -> Option<Target> {
    if text.contains(['/', '\\']) {
        return None;
    }
    name(text)
}

/// Whether `name` is the name of a file, as the tree's icons know them
/// or with an ending of code: not `e.g.`, `v1.2`, `self.items`.
fn known_file_name(name: &str) -> bool {
    let Some((stem, ending)) = name.rsplit_once('.') else {
        return FileIcon::of(name, false) != FileIcon::File;
    };
    if ending.is_empty() || stem.is_empty() && FileIcon::of(name, false) == FileIcon::File {
        return false;
    }
    FileIcon::of(name, false) != FileIcon::File
        || MORE_ENDINGS
            .iter()
            .any(|known| ending.eq_ignore_ascii_case(known))
}

/// `text` as a name, if it looks like one of code: `name()`,
/// `Type::name`, `Type.name`, `snake_case`, `CamelCase`. Not a plain
/// lower-case word, a word in capitals, a keyword or a value.
fn name(text: &str) -> Option<Target> {
    // `name()`, `name(a)`: a call, however it is written.
    let (text, called) = match text.split_once('(') {
        Some((name, rest)) if rest.ends_with(')') => (name, true),
        Some(_) => return None,
        None => (text, false),
    };
    let parts: Vec<&str> = if text.contains("::") {
        text.split("::").collect()
    } else {
        text.split('.').collect()
    };
    if !parts.iter().all(|part| is_identifier(part)) {
        return None;
    }
    let name = *parts.last()?;
    let owner = parts.len().checked_sub(2).map(|at| parts[at]);
    if is_word_of_a_language(name) {
        return None;
    }
    let qualified = owner.is_some();
    let codelike = called
        || qualified
        || name.contains('_') && name.chars().any(char::is_alphabetic)
        || has_capital_after_start(name)
        || name.starts_with(char::is_uppercase) && name.chars().any(char::is_lowercase);
    if !codelike || name.chars().count() < 2 {
        return None;
    }
    if parts[..parts.len() - 1]
        .iter()
        .any(|part| NOT_OWNERS.contains(part))
    {
        return None;
    }
    let owner = owner
        .filter(|owner| !is_word_of_a_language(owner))
        .map(str::to_string);
    Some(Target::Name {
        name: name.to_string(),
        owner,
        near: None,
    })
}

/// Whether `word` is a name as the languages have them: a letter or `_`,
/// then letters, digits and `_`.
fn is_identifier(word: &str) -> bool {
    let mut chars = word.chars();
    chars
        .next()
        .is_some_and(|first| first.is_alphabetic() || first == '_')
        && chars.all(|c| c.is_alphanumeric() || c == '_')
}

/// `camelCase`: a capital after a small letter.
fn has_capital_after_start(word: &str) -> bool {
    word.chars()
        .zip(word.chars().skip(1))
        .any(|(before, c)| before.is_lowercase() && c.is_uppercase())
}

/// Whether `word` means something of itself in a language (`fn`,
/// `return`, `None`, `int`), as its lexer or the list of values says.
fn is_word_of_a_language(word: &str) -> bool {
    if NOT_NAMES.contains(&word) {
        return true;
    }
    LANGUAGES.iter().any(|language| {
        let tokens = syntax::tokens_of_text(*language, word);
        tokens.first().is_some_and(|line| {
            line.iter().any(|token| {
                token.range == (0..word.len())
                    && matches!(
                        token.kind,
                        TokenKind::Keyword | TokenKind::Control | TokenKind::Number
                    )
            })
        })
    })
}

/// The file `path` names, as a model wrote it: from the root of the disk,
/// from one of `roots` (or from the folder a root is in, when the path
/// starts with the root's own name), or, failing those, the file of the
/// open folders whose path ends with it, the shortest first. Blocking:
/// looks at the disk, and may list the folders.
pub fn find_file(path: &str, roots: &[PathBuf]) -> Option<PathBuf> {
    let written = Path::new(path);
    if written.is_absolute() {
        return written.is_file().then(|| written.to_path_buf());
    }
    let written: PathBuf = written
        .components()
        .filter(|part| *part != Component::CurDir)
        .collect();
    if written.as_os_str().is_empty() {
        return None;
    }
    for root in roots {
        let joined = root.join(&written);
        if joined.is_file() {
            return Some(joined);
        }
        if let (Some(name), Some(parent)) = (root.file_name(), root.parent())
            && written.starts_with(name)
            && parent.join(&written).is_file()
        {
            return Some(parent.join(&written));
        }
    }
    // `..` can't be the end of a path that was found.
    if written
        .components()
        .any(|part| part == Component::ParentDir)
    {
        return None;
    }
    file_list::list(roots)
        .into_iter()
        .map(|listed| listed.path)
        .filter(|found| found.ends_with(&written))
        .min_by_key(|found| found.components().count())
}

/// The folder `path` names, looked for as [`find_file`] looks for a file:
/// from the root of the disk, from one of `roots` (or from the folder a
/// root is in), or the folder of a listed file whose path ends with it,
/// the shortest first. Blocking.
pub fn find_folder(path: &str, roots: &[PathBuf]) -> Option<PathBuf> {
    let written = Path::new(path);
    if written.is_absolute() {
        return written.is_dir().then(|| written.to_path_buf());
    }
    let written: PathBuf = written
        .components()
        .filter(|part| *part != Component::CurDir)
        .collect();
    if written.as_os_str().is_empty() {
        return None;
    }
    for root in roots {
        let joined = root.join(&written);
        if joined.is_dir() {
            return Some(joined);
        }
        if let (Some(name), Some(parent)) = (root.file_name(), root.parent())
            && written.starts_with(name)
            && parent.join(&written).is_dir()
        {
            return Some(parent.join(&written));
        }
    }
    if written
        .components()
        .any(|part| part == Component::ParentDir)
    {
        return None;
    }
    let listed = file_list::list(roots);
    listed
        .iter()
        .flat_map(|listed| listed.path.ancestors().skip(1))
        .filter(|folder| folder.ends_with(&written))
        .filter(|folder| roots.iter().any(|root| folder.starts_with(root)))
        .min_by_key(|folder| folder.components().count())
        .map(Path::to_path_buf)
}

/// Where line `line` and column `column` (both from 1, in characters)
/// are in `text`; with no column, where the text of the line starts,
/// after its indent. A line past the end is the last one, line 0 the
/// first.
pub fn position_in(text: &str, line: usize, column: Option<usize>) -> Position {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let lines: Vec<&str> = text.split('\n').collect();
    let at = line.max(1).min(lines.len()) - 1;
    let found = lines[at].strip_suffix('\r').unwrap_or(lines[at]);
    let offset = match column {
        Some(column) => found
            .char_indices()
            .nth(column.saturating_sub(1))
            .map_or(found.len(), |(offset, _)| offset),
        None => found.len() - found.trim_start().len(),
    };
    Position::new(at, offset)
}

/// Lines `from` to `to` (both from 1, `to` not before `from`) of `text`
/// selected whole, as a triple click selects a line: from the start of
/// the first to the start of the line after the last, or the end of the
/// text when the last is the last of the text. Lines past the end are the
/// last one, line 0 the first.
pub fn lines_in(text: &str, from: usize, to: usize) -> Selection {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let lines: Vec<&str> = text.split('\n').collect();
    let first = from.max(1).min(lines.len()) - 1;
    let last = to.max(from).max(1).min(lines.len()) - 1;
    let head = if last + 1 < lines.len() {
        Position::new(last + 1, 0)
    } else {
        let found = lines[last].strip_suffix('\r').unwrap_or(lines[last]);
        Position::new(last, found.len())
    };
    Selection {
        anchor: Position::new(first, 0),
        head,
    }
}

/// Where `name` is declared in `files`. Declared in several places, and
/// written as a member of `owner` (`Type::name`), those in the files
/// where `owner` is declared are the only ones, if there are any; of
/// what is left, those in the file `near`, the one named just before it,
/// if there are any. Blocking: reads files.
pub fn find_name(
    name: &str,
    owner: Option<&str>,
    near: Option<&Path>,
    files: &[PathBuf],
    open: &[(PathBuf, String)],
) -> Vec<Place> {
    let mut places = symbols::declarations(name, files, open);
    if places.len() > 1
        && let Some(owner) = owner
    {
        let homes: Vec<PathBuf> = symbols::declarations(owner, files, open)
            .into_iter()
            .map(|place| place.path)
            .collect();
        if places.iter().any(|place| homes.contains(&place.path)) {
            places.retain(|place| homes.contains(&place.path));
        }
    }
    if places.len() > 1
        && let Some(near) = near
        && places.iter().any(|place| place.path == near)
    {
        places.retain(|place| place.path == near);
    }
    places
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn file(path: &str, line: Option<usize>, column: Option<usize>) -> Option<Target> {
        Some(Target::File {
            path: path.to_string(),
            line,
            column,
            end: None,
        })
    }

    fn lines(path: &str, line: usize, end: usize) -> Option<Target> {
        Some(Target::File {
            path: path.to_string(),
            line: Some(line),
            column: None,
            end: Some(end),
        })
    }

    fn name(name: &str, owner: Option<&str>) -> Option<Target> {
        Some(Target::Name {
            name: name.to_string(),
            owner: owner.map(str::to_string),
            near: None,
        })
    }

    #[test]
    fn paths_in_code_are_links_with_their_lines() {
        assert_eq!(
            of_code("src/ui/assistant.rs"),
            file("src/ui/assistant.rs", None, None)
        );
        assert_eq!(of_code("src/x.rs:3"), file("src/x.rs", Some(3), None));
        assert_eq!(of_code("src/x.rs:3:7"), file("src/x.rs", Some(3), Some(7)));
        assert_eq!(of_code("src/x.rs:3-9"), lines("src/x.rs", 3, 9));
        assert_eq!(of_code("src/x.rs#L12"), file("src/x.rs", Some(12), None));
        assert_eq!(of_code("src/x.rs#L12-L20"), lines("src/x.rs", 12, 20));
        assert_eq!(of_code("main.rs"), file("main.rs", None, None));
        assert_eq!(of_code("Cargo.toml"), file("Cargo.toml", None, None));
        assert_eq!(of_code("README.md:4"), file("README.md", Some(4), None));
        assert_eq!(of_code("app.c"), file("app.c", None, None));
        assert_eq!(of_code("./run.sh"), file("./run.sh", None, None));
        assert_eq!(of_code("/etc/hosts"), file("/etc/hosts", None, None));
        assert_eq!(of_code("src/ui/"), file("src/ui/", None, None));
        assert_eq!(
            of_code("C:\\work\\a.rs:2"),
            file("C:\\work\\a.rs", Some(2), None)
        );
        assert_eq!(of_code("src/файл.rs:3"), file("src/файл.rs", Some(3), None));
    }

    #[test]
    fn names_in_code_are_links() {
        assert_eq!(of_code("Editor::go_to"), name("go_to", Some("Editor")));
        assert_eq!(of_code("editor.go_to()"), name("go_to", Some("editor")));
        assert_eq!(of_code("self.folder"), name("folder", None));
        assert_eq!(of_code("parse_line()"), name("parse_line", None));
        assert_eq!(of_code("render(cx)"), name("render", None));
        assert_eq!(of_code("MyClass"), name("MyClass", None));
        assert_eq!(of_code("camelCase"), name("camelCase", None));
        assert_eq!(of_code("MAX_PLACES"), name("MAX_PLACES", None));
        assert_eq!(
            of_code("crate::model::symbols"),
            name("symbols", Some("model"))
        );
        assert_eq!(of_code("Тип::метод()"), name("метод", Some("Тип")));
        assert_eq!(of_code("self.config"), name("config", None));
        assert_eq!(of_code("this.text"), name("text", None));
        // Or a file, which if it is not found is looked for as a name.
        assert_eq!(of_code("response.json"), file("response.json", None, None));
        assert_eq!(as_name("response.json"), name("json", Some("response")));
        assert_eq!(as_name("src/a.rs"), None);
    }

    #[test]
    fn plain_words_values_and_keywords_are_not_links() {
        for text in [
            "",
            " ",
            "true",
            "None",
            "null",
            "self",
            "Some",
            "fn",
            "return",
            "impl",
            "def",
            "class",
            "func",
            "var",
            "42",
            "3.14",
            "1/2",
            "//",
            "a b",
            "cargo test",
            "render",
            "x",
            "HTTP",
            "e.g.",
            "v1.2.3",
            "Vec<T>",
            "foo(",
            "println!",
            "&str",
            "--release",
            "https://example.com/a.rs",
            "src/x.rs:",
            "a|b",
            "#[derive]",
            "=>",
            "...",
            "Vec::new()",
            "String::from()",
            "console.log",
            "Math.max()",
            "std::fs::read",
        ] {
            assert_eq!(of_code(text), None, "{text:?}");
        }
    }

    #[test]
    fn addresses_of_links_are_files_with_their_lines() {
        assert_eq!(
            of_address("src/main.rs#L3"),
            file("src/main.rs", Some(3), None)
        );
        assert_eq!(
            of_address("src/main.rs#L3C4"),
            file("src/main.rs", Some(3), Some(4))
        );
        assert_eq!(of_address("src/main.rs#L3-L9"), lines("src/main.rs", 3, 9));
        assert_eq!(of_address("CLAUDE"), file("CLAUDE", None, None));
        assert_eq!(
            of_address("notes.txt:5:2"),
            file("notes.txt", Some(5), Some(2))
        );
        assert_eq!(
            of_address("file:///work/a.rs#L2"),
            file("/work/a.rs", Some(2), None)
        );
        assert_eq!(of_address("https://example.com/a.rs"), None);
        assert_eq!(of_address("mailto:a@b.c"), None);
        assert_eq!(of_address("#L3"), None);
    }

    #[test]
    fn ranges_of_lines_are_read_whichever_way_they_are_written() {
        // One line is no range.
        assert_eq!(of_address("a.rs#L7"), file("a.rs", Some(7), None));
        assert_eq!(of_code("src/a.rs:7"), file("src/a.rs", Some(7), None));
        // A range, with or without the second `L`, with columns.
        assert_eq!(of_address("a.rs#L10-L20"), lines("a.rs", 10, 20));
        assert_eq!(of_address("a.rs#L10-20"), lines("a.rs", 10, 20));
        assert_eq!(of_address("a.rs:10-20"), lines("a.rs", 10, 20));
        assert_eq!(
            of_address("a.rs#L10C2-L20C5"),
            Some(Target::File {
                path: "a.rs".to_string(),
                line: Some(10),
                column: Some(2),
                end: Some(20),
            })
        );
        assert_eq!(of_address("a.rs#L10-L10"), lines("a.rs", 10, 10));
        // Backwards is the same lines.
        assert_eq!(of_address("a.rs#L20-L10"), lines("a.rs", 10, 20));
        assert_eq!(of_code("src/a.rs:20-10"), lines("src/a.rs", 10, 20));
        // An end that is not a number is no end.
        for bogus in [
            "a.rs#L10-",
            "a.rs#L10-Lx",
            "a.rs#L10-L",
            "a.rs:10-",
            "a.rs:10-x",
        ] {
            assert_eq!(of_address(bogus), file("a.rs", Some(10), None), "{bogus}");
        }
        // Nor is a start that is not one.
        assert_eq!(of_address("a.rs#Lx-L20"), file("a.rs", None, None));
        // `:line:column-…` has a column, not a range.
        assert_eq!(of_address("a.rs:3:7-9"), file("a.rs", Some(3), Some(7)));
    }

    #[test]
    fn lines_are_selected_whole_and_clamped_to_the_text() {
        let text = "\u{feff}one\r\ntwo\r\nthree\r\nfour";
        let lines = |from, to| {
            let selection = lines_in(text, from, to);
            (selection.anchor, selection.head)
        };
        // To the start of the line after the last, as a triple click.
        assert_eq!(lines(2, 3), (Position::new(1, 0), Position::new(3, 0)));
        assert_eq!(lines(1, 1), (Position::new(0, 0), Position::new(1, 0)));
        // The last line of the text ends at its end.
        assert_eq!(lines(3, 4), (Position::new(2, 0), Position::new(3, 4)));
        // Past the end is the last line; 0 is the first.
        assert_eq!(lines(2, 99), (Position::new(1, 0), Position::new(3, 4)));
        assert_eq!(lines(50, 99), (Position::new(3, 0), Position::new(3, 4)));
        assert_eq!(lines(0, 0), (Position::new(0, 0), Position::new(1, 0)));
        // An end before the start is the start.
        assert_eq!(lines(3, 1), (Position::new(2, 0), Position::new(3, 0)));
        // A text of nothing, or ending in a line break.
        assert_eq!(lines_in("", 4, 9), Selection::caret(Position::new(0, 0)));
        assert_eq!(
            lines_in("a\n", 1, 9),
            Selection {
                anchor: Position::new(0, 0),
                head: Position::new(1, 0),
            }
        );
    }

    #[test]
    fn every_start_of_a_text_is_read() {
        // An answer is read again as each piece of it comes.
        for text in [
            "src/файл.rs:3:7",
            "Тип::метод(арг)",
            "C:\\путь\\😀.rs#L12-L20",
            "src/файл.rs:20-1😀",
            "a.rs#L1C2-L3C4",
            "file:///раз/два.md#L1C2",
        ] {
            let ends = text.char_indices().map(|(at, _)| at).chain([text.len()]);
            for end in ends {
                of_code(&text[..end]);
                of_address(&text[..end]);
            }
        }
    }

    #[test]
    fn a_place_in_a_text_is_after_the_indent_or_at_the_column() {
        let text = "\u{feff}first\r\n    второй ряд\r\nlast";
        assert_eq!(position_in(text, 2, None), Position::new(1, 4));
        assert_eq!(position_in(text, 2, Some(6)), Position::new(1, 6));
        assert_eq!(position_in(text, 2, Some(7)), Position::new(1, 8));
        assert_eq!(position_in(text, 2, Some(99)), Position::new(1, 23));
        assert_eq!(position_in(text, 0, None), Position::new(0, 0));
        assert_eq!(position_in(text, 99, None), Position::new(2, 0));
    }

    #[test]
    fn files_are_found_from_any_root_or_by_their_end() {
        let base = std::env::temp_dir().join(format!("norma-code-link-{}", std::process::id()));
        let (one, two) = (base.join("one"), base.join("two"));
        fs::create_dir_all(one.join("src/ui")).unwrap();
        fs::create_dir_all(two.join("lib")).unwrap();
        fs::write(one.join("src/ui/view.rs"), "").unwrap();
        fs::write(two.join("lib/tool.py"), "").unwrap();
        fs::write(two.join("tool.py"), "").unwrap();
        let roots = [one.clone(), two.clone()];
        let found = |path: &str| find_file(path, &roots);
        assert_eq!(found("src/ui/view.rs"), Some(one.join("src/ui/view.rs")));
        assert_eq!(found("./src/ui/view.rs"), Some(one.join("src/ui/view.rs")));
        assert_eq!(found("lib/tool.py"), Some(two.join("lib/tool.py")));
        // Written from the root's own name.
        assert_eq!(found("two/lib/tool.py"), Some(two.join("lib/tool.py")));
        // By the end of its path, the shortest first.
        assert_eq!(found("ui/view.rs"), Some(one.join("src/ui/view.rs")));
        assert_eq!(found("view.rs"), Some(one.join("src/ui/view.rs")));
        assert_eq!(found("tool.py"), Some(two.join("tool.py")));
        let absolute = one.join("src/ui/view.rs");
        assert_eq!(found(absolute.to_str().unwrap()), Some(absolute.clone()));
        // Not a folder, nor what is not there.
        assert_eq!(found("src/ui"), None);
        assert_eq!(found("src/ui/gone.rs"), None);
        // A folder is found the same ways, and is not a file.
        let folder = |path: &str| find_folder(path, &roots);
        assert_eq!(folder("src/ui"), Some(one.join("src/ui")));
        assert_eq!(folder("src/ui/"), Some(one.join("src/ui")));
        assert_eq!(folder("two/lib"), Some(two.join("lib")));
        assert_eq!(folder("two"), Some(two.clone()));
        assert_eq!(folder("ui"), Some(one.join("src/ui")));
        assert_eq!(folder(one.to_str().unwrap()), Some(one.clone()));
        assert_eq!(folder("src/ui/view.rs"), None);
        assert_eq!(folder("src/gone"), None);
        assert_eq!(folder("./"), None);
        fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn a_member_is_looked_for_where_its_type_is_declared() {
        let base = std::env::temp_dir().join(format!("norma-code-name-{}", std::process::id()));
        fs::create_dir_all(&base).unwrap();
        let (a, b) = (base.join("a.rs"), base.join("b.py"));
        fs::write(
            &a,
            "struct Editor;\nimpl Editor {\n    fn go_to(&self) {}\n}\n",
        )
        .unwrap();
        fs::write(&b, "class Other:\n    def go_to(self):\n        pass\n").unwrap();
        let files = [a.clone(), b.clone()];
        let found = |owner: Option<&str>| -> Vec<(PathBuf, usize)> {
            find_name("go_to", owner, None, &files, &[])
                .into_iter()
                .map(|place| (place.path, place.line))
                .collect()
        };
        assert_eq!(found(None), [(a.clone(), 2), (b.clone(), 1)]);
        assert_eq!(found(Some("Editor")), [(a.clone(), 2)]);
        assert_eq!(found(Some("Other")), [(b.clone(), 1)]);
        // An owner declared nowhere leaves them all.
        assert_eq!(found(Some("Nowhere")).len(), 2);
        // Unsaved text stands for the disk's.
        let open = [(b.clone(), "def go_to():\n    pass\n".to_string())];
        let places = find_name("go_to", None, None, &files, &open);
        assert_eq!(places[1].line, 0);
        // The file named just before it is where it is looked for first;
        // not before the owner's, and not when it is not declared there.
        let near = |owner, near: &Path| -> Vec<PathBuf> {
            find_name("go_to", owner, Some(near), &files, &[])
                .into_iter()
                .map(|place| place.path)
                .collect()
        };
        assert_eq!(near(None, &b), std::slice::from_ref(&b));
        assert_eq!(near(Some("Editor"), &b), std::slice::from_ref(&a));
        assert_eq!(near(None, &base.join("c.rs")).len(), 2);
        fs::remove_dir_all(&base).ok();
    }
}
