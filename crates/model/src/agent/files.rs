//! What a model with no tools of its own is given to look at the open
//! folder with: listing a folder, reading a file, looking for some text;
//! and, only where it is told it may (a task of a run, in a copy of the
//! folder: `writes`), writing a file, replacing a text in one, and
//! making a new one. Nothing outside the folder is reached: a path is
//! followed through its links first, and refused if it ends up
//! elsewhere; a new file's path has no `..`, and the part of it that is
//! there is followed so. A conversation looks in the other folders of
//! its project too ([`prepare_in`]): a path is from its own folder on,
//! or in full, and is taken if it ends up in any of them; nothing is
//! changed but in the one folder. What may hold secrets is told by its name
//! ([`is_secret`]): a use that reaches it says so, and a search of a
//! folder passes it over. Blocking.

use std::{
    ffi::OsStr,
    fs::{self, OpenOptions},
    io::{ErrorKind, Write},
    path::{Component, Path, PathBuf},
};

use serde_json::{Value, json};

use super::Asks;
use crate::{file_list, file_ops};

/// No more of a file than this is read to a model, in bytes.
const MOST_READ: usize = 100_000;
/// A file larger than this is not read or looked through at all.
const LARGEST_FILE: u64 = 2_000_000;
/// No more names than this are listed of one folder.
const MOST_LISTED: usize = 500;
/// No more lines than this are found by one search.
const MOST_FOUND: usize = 100;
/// The longest line a search shows, in characters.
const LONGEST_LINE: usize = 200;
/// The most lines a search shows around each line found.
const MOST_AROUND: usize = 5;
/// The fewest lines found that a search with lines around them shows.
const FEWEST_FOUND: usize = 10;

/// The tools, as a model is told of them (`tools` of Ollama's chat):
/// with `writes`, those that change files too; with `several`, the
/// project has more folders than the one paths are from.
pub(crate) fn offered(writes: bool, several: bool) -> Value {
    let tool = |name: &str, description: &str, properties: Value, required: &[&str]| {
        json!({
            "type": "function",
            "function": {
                "name": name,
                "description": description,
                "parameters": {
                    "type": "object",
                    "properties": properties,
                    "required": required,
                },
            },
        })
    };
    let path = |what: &str| json!({"type": "string", "description": what});
    // What looks may look in the project's other folders.
    let look = |what: &str| {
        let more = if several {
            " A path in another folder of the project is given in full."
        } else {
            ""
        };
        json!({"type": "string", "description": format!("{what}{more}")})
    };
    let all = if several {
        "A file or folder to look in, from the project's folder on. Leave out for all of \
         that folder; the project's other folders are looked through by their paths."
    } else {
        "A file or folder to look in, from the project's folder on. Leave out for all of \
         the project."
    };
    let words = |what: &str| json!({"type": "string", "description": what});
    let mut tools = json!([
        tool(
            "list_folder",
            "List the files and folders in a folder of the user's project. \
             Folders end with a slash.",
            json!({"path": look("The folder, from the project's folder on. Leave out for the project's folder itself.")}),
            &[],
        ),
        tool(
            "read_file",
            "Read a text file of the user's project. A long file comes a part at a \
             time: what it ends with says which line to read on from. To look at \
             one place, give from_line and lines rather than reading all of it.",
            json!({
                "path": look("The file, from the project's folder on."),
                "from_line": {"type": "integer", "description": "The line to read from, counted from 1. Leave out for the start of the file."},
                "lines": {"type": "integer", "description": "How many lines to read. Leave out for as much as is given at once."},
            }),
            &["path"],
        ),
        tool(
            "search_text",
            "Find the lines that contain some text, whatever its capitals, \
             in the files of the user's project. With context, the lines around \
             each are shown too, which often saves reading the file.",
            json!({
                "pattern": {"type": "string", "description": "The text to look for, as it is: not a regular expression."},
                "path": look(all),
                "context": {"type": "integer", "description": "How many lines to show before and after each line found, at most 5. Leave out for the lines found alone."},
            }),
            &["pattern"],
        ),
    ]);
    if writes && let Some(tools) = tools.as_array_mut() {
        tools.extend([
            tool(
                "edit_file",
                "Replace a piece of text in a file of the user's project with \
                 another. The text to replace must be in the file exactly once, \
                 as it is there: give enough of what is around it.",
                json!({
                    "path": path("The file, from the project's folder on."),
                    "old_text": words("The text to replace, exactly as it is in the file."),
                    "new_text": words("What to put in its place."),
                }),
                &["path", "old_text", "new_text"],
            ),
            tool(
                "write_file",
                "Replace all of what is in a file of the user's project. \
                 For a small change, edit_file is better.",
                json!({
                    "path": path("The file, from the project's folder on."),
                    "content": words("All of the file's new text."),
                }),
                &["path", "content"],
            ),
            tool(
                "create_file",
                "Make a new file in the user's project, with the folders it \
                 is in. A file that is there already is not replaced.",
                json!({
                    "path": path("The new file, from the project's folder on."),
                    "content": words("Its text."),
                }),
                &["path", "content"],
            ),
        ]);
    }
    tools
}

/// What a call does.
#[derive(Debug, PartialEq, Eq)]
enum Kind {
    List,
    /// From the line `from` on, counted from 1; only so many `lines`,
    /// if said.
    Read {
        from: usize,
        lines: Option<usize>,
    },
    /// The lines with `pattern`, and so many lines `around` each.
    Search {
        pattern: String,
        around: usize,
    },
    /// All of the file's text replaced by this.
    Write(String),
    /// A new file with this text.
    Create(String),
    /// The one place `old` is in the file replaced by `new`.
    Edit {
        old: String,
        new: String,
    },
}

impl Kind {
    fn changes(&self) -> bool {
        matches!(self, Kind::Write(_) | Kind::Create(_) | Kind::Edit { .. })
    }
}

/// A use of one of the tools that may be made: where it reaches is known
/// and is inside the folder.
#[derive(Debug)]
pub(crate) struct Call {
    kind: Kind,
    /// What it works on, with every link followed.
    target: PathBuf,
    /// The folder it is in, with every link followed: the
    /// conversation's own, or another of its project.
    root: PathBuf,
    /// That folder as it is named where it is open, when it is not the
    /// conversation's own: what a search names its files from, in full,
    /// since a path from a folder on is from the conversation's.
    other: Option<PathBuf>,
    /// What the tool is called where it is shown.
    pub(crate) title: &'static str,
    /// What it was given, as it is shown: the path in full.
    pub(crate) shown: Value,
    /// What it reaches may hold secrets.
    pub(crate) secret: bool,
    /// The most bytes a read gives, [`MOST_READ`] unless set.
    most_read: usize,
}

/// The names, whatever their capitals, of what holds secrets more often
/// than not: files and folders.
const SECRET_NAMES: &[&str] = &[
    ".envrc",
    ".npmrc",
    ".pypirc",
    ".netrc",
    "_netrc",
    ".pgpass",
    ".htpasswd",
    ".git-credentials",
    ".ssh",
    ".aws",
    ".azure",
    ".gnupg",
    ".kube",
    ".docker",
    "id_rsa",
    "id_dsa",
    "id_ecdsa",
    "id_ed25519",
];
/// What follows the last dot of the names of keys and of what keeps them.
const SECRET_ENDINGS: &[&str] = &[
    "env", "pem", "key", "p12", "pfx", "jks", "keystore", "kdbx", "ppk", "tfvars", "tfstate",
];
/// What a name that tells of secrets has in it.
const SECRET_WORDS: &[&str] = &["secret", "credential"];

/// Whether something called `name` may hold secrets, by the name alone.
fn secret_name(name: &str) -> bool {
    let name = name.to_lowercase();
    name == ".env"
        || name.starts_with(".env.")
        || SECRET_NAMES.contains(&name.as_str())
        || name
            .rsplit_once('.')
            .is_some_and(|(_, ending)| SECRET_ENDINGS.contains(&ending))
        || SECRET_WORDS.iter().any(|word| name.contains(word))
}

/// Whether `path` may hold secrets: it, or a folder it is in, is named
/// as what does.
pub(crate) fn is_secret(path: &Path) -> bool {
    path.components().any(|part| match part {
        Component::Normal(name) => secret_name(&name.to_string_lossy()),
        _ => false,
    })
}

/// The use of the tool `name` with `arguments` in `folder`, or why it
/// can't be made. With `writes`, the tools that change files are there
/// too; without, there is no such tool.
#[cfg(test)]
pub(crate) fn prepare(
    folder: &Path,
    name: &str,
    arguments: &Value,
    writes: bool,
) -> Result<Call, String> {
    prepare_in(folder, &[], name, arguments, writes)
}

/// `path` with its `.` and `..` taken out by the names alone, no link
/// followed: where a path that was asked for is, as it was named.
fn plain(path: &Path) -> PathBuf {
    let mut plain = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                plain.pop();
            }
            part => plain.push(part),
        }
    }
    plain
}

/// `path` from the first of `roots` it is named in on, each as it is
/// named where it is open and with its links followed.
fn from_root<'a>(roots: &[(&Path, PathBuf)], path: &'a Path) -> Option<&'a Path> {
    roots.iter().find_map(|(named, real)| {
        path.strip_prefix(named)
            .or_else(|_| path.strip_prefix(real))
            .ok()
    })
}

/// The same in a project of several folders: `folder` is the
/// conversation's own, which a path is from, and `also` the project's
/// others, which a path reaches when it ends up in one of those that are
/// there, once its links are followed: given in full, or through `..`.
/// Nothing is listed, read or searched anywhere else. With `writes` (a
/// task of a run, in a copy) there is only `folder`.
pub(crate) fn prepare_in(
    folder: &Path,
    also: &[PathBuf],
    name: &str,
    arguments: &Value,
    writes: bool,
) -> Result<Call, String> {
    let text = |field: &str| arguments.get(field).and_then(Value::as_str);
    let content = || {
        text("content")
            .map(str::to_string)
            .ok_or_else(|| "No content was given.".to_string())
    };
    // A number, or one written as text, as models write them.
    let number = |field: &str| {
        arguments.get(field).and_then(|given| {
            given
                .as_u64()
                .or_else(|| given.as_str().and_then(|text| text.trim().parse().ok()))
        })
    };
    let (kind, title) = match name {
        "list_folder" => (Kind::List, "List"),
        "read_file" => {
            let from = number("from_line");
            let from = from.map_or(1, |from| from.clamp(1, u64::from(u32::MAX)) as usize);
            let lines = number("lines").map(|lines| lines.clamp(1, u64::from(u32::MAX)) as usize);
            (Kind::Read { from, lines }, "Read")
        }
        "search_text" => {
            let pattern = text("pattern").unwrap_or("");
            if pattern.is_empty() {
                return Err("No text to look for was given.".to_string());
            }
            let around = number("context").map_or(0, |around| around.min(MOST_AROUND as u64));
            let (pattern, around) = (pattern.to_string(), around as usize);
            (Kind::Search { pattern, around }, "Search")
        }
        "write_file" if writes => (Kind::Write(content()?), "Write"),
        "create_file" if writes => (Kind::Create(content()?), "Create"),
        "edit_file" if writes => {
            let old = text("old_text").unwrap_or("");
            if old.is_empty() {
                return Err("No text to replace was given.".to_string());
            }
            let Some(new) = text("new_text") else {
                return Err("No text to put in its place was given.".to_string());
            };
            let (old, new) = (old.to_string(), new.to_string());
            (Kind::Edit { old, new }, "Edit")
        }
        _ => return Err(format!("There is no tool called {name}.")),
    };
    let given = text("path").unwrap_or("");
    if (matches!(kind, Kind::Read { .. }) || kind.changes()) && given.is_empty() {
        return Err("No file was named.".to_string());
    }
    let root = folder
        .canonicalize()
        .map_err(|_| "The folder is no longer there.".to_string())?;
    let target = match &kind {
        Kind::Create(_) => place_new(&root, folder, given)?,
        Kind::Write(_) | Kind::Edit { .. } => root.join(given).canonicalize().map_err(|_| {
            format!("There is no {given} in the folder; create_file makes a new file.")
        })?,
        _ => root
            .join(given)
            .canonicalize()
            .map_err(|_| format!("There is no {given} in the folder."))?,
    };
    // The folder it ended up in: the conversation's own first, then the
    // others of its project that are there, each as it is named and with
    // its links followed. Nothing is changed but in the first.
    let others = also
        .iter()
        .filter(|_| !writes)
        .filter_map(|other| Some((other.as_path(), other.canonicalize().ok()?)))
        .filter(|(_, real)| real.is_dir());
    let roots: Vec<(&Path, PathBuf)> = std::iter::once((folder, root)).chain(others).collect();
    let Some((named, root)) = roots.iter().find(|(_, real)| target.starts_with(real)) else {
        return Err(match roots.len() {
            1 => format!("{given} is outside the open folder."),
            _ => format!("{given} is outside the project's folders."),
        });
    };
    let (named, root) = (*named, root.clone());
    let other = (named != folder).then(|| named.to_path_buf());
    let inside = target.strip_prefix(&root).unwrap_or(Path::new(""));
    // In full, and as the folder is named where it is open.
    let path = if inside.as_os_str().is_empty() {
        named.to_path_buf()
    } else {
        named.join(inside)
    };
    let path = path.to_string_lossy().into_owned();
    // By the name it was asked for and by the one it has: a link to a
    // secret is one, whatever it is called.
    // What the folder itself is called, above it, says nothing.
    let asked = Path::new(given);
    let reached;
    let asked = if asked.is_absolute() {
        // In full: from whichever of the folders it was named in on.
        from_root(&roots, asked).unwrap_or(Path::new(""))
    } else if other.is_none() {
        asked
    } else {
        // In another folder through `..` from the conversation's: from
        // that folder on if its names lead there, else by all it was
        // called.
        reached = plain(&folder.join(asked));
        from_root(&roots, &reached).unwrap_or(asked)
    };
    let secret = is_secret(inside) || is_secret(asked);
    // A change is shown in the shape Claude Code's Write and Edit have,
    // so its card draws the text (and an edit as what goes and what
    // comes), all of it, before it is allowed.
    let shown = match &kind {
        Kind::Search { pattern, around: 0 } => json!({"pattern": pattern, "path": path}),
        Kind::Search { pattern, around } => {
            json!({"pattern": pattern, "path": path, "context": around})
        }
        Kind::Write(content) | Kind::Create(content) => {
            json!({"file_path": path, "content": content})
        }
        Kind::Edit { old, new } => {
            json!({"file_path": path, "old_string": old, "new_string": new})
        }
        // The start of a file is asked for as it always was.
        Kind::Read {
            from,
            lines: Some(lines),
        } => json!({"path": path, "from_line": from, "lines": lines}),
        Kind::Read { from, lines: None } if *from > 1 => {
            json!({"path": path, "from_line": from})
        }
        _ => json!({"path": path}),
    };
    Ok(Call {
        kind,
        target,
        root,
        other,
        title,
        shown,
        secret,
        most_read: MOST_READ,
    })
}

/// Where the new file `given` would be made in the folder `root` (with
/// its links followed; `folder` as it is named where it is open), or why
/// it can't be: its path has a `..` or leaves the folder, the part of it
/// that is there leads out through a link or is a file, a name can't be
/// one, or the file is there already.
fn place_new(root: &Path, folder: &Path, given: &str) -> Result<PathBuf, String> {
    let asked = Path::new(given);
    let relative = asked
        .strip_prefix(folder)
        .or_else(|_| asked.strip_prefix(root))
        .unwrap_or(asked);
    let plain = relative
        .components()
        .all(|part| matches!(part, Component::Normal(_) | Component::CurDir));
    if !plain {
        return Err(format!(
            "{given} is outside the open folder, or goes up through ..: give the path from \
             the project's folder on."
        ));
    }
    let full = root.join(relative);
    // The deepest part of it that is there, and the names after it.
    let mut there = full.as_path();
    let mut rest: Vec<&OsStr> = Vec::new();
    while fs::symlink_metadata(there).is_err() {
        let (Some(name), Some(parent)) = (there.file_name(), there.parent()) else {
            return Err(format!("{given} can't be made."));
        };
        rest.push(name);
        there = parent;
    }
    if rest.is_empty() {
        return Err(format!(
            "{given} is there already; write_file or edit_file change a file that is."
        ));
    }
    let real = there
        .canonicalize()
        .map_err(|_| format!("{given} can't be made: a link on its way leads nowhere."))?;
    if !real.starts_with(root) {
        return Err(format!("{given} is outside the open folder."));
    }
    if !real.is_dir() {
        return Err(format!(
            "{given} can't be made: {} is a file.",
            there.display()
        ));
    }
    let mut place = real;
    for name in rest.into_iter().rev() {
        let name = name.to_string_lossy();
        file_ops::validate_name(&name).map_err(|why| format!("{given} can't be made: {why}"))?;
        place.push(&*name);
    }
    Ok(place)
}

impl Call {
    /// With a read giving at most `most` bytes (`None`: [`MOST_READ`]).
    pub(crate) fn reading(mut self, most: Option<usize>) -> Self {
        self.most_read = most.unwrap_or(MOST_READ).max(1);
        self
    }

    /// The folder it looks in, with every link followed: what the
    /// user's leave is kept for.
    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    /// Whether it changes a file.
    pub(crate) fn changes(&self) -> bool {
        self.kind.changes()
    }

    /// What the user's leave comes to: each time for what may hold
    /// secrets and for a change, once for the folder for a look.
    pub(crate) fn asks(&self) -> Asks {
        if self.secret {
            Asks::Secret
        } else if self.changes() {
            Asks::Once
        } else {
            Asks::Folder
        }
    }

    /// Does it: what the model is answered, or what went wrong.
    pub(crate) fn run(&self) -> Result<String, String> {
        match &self.kind {
            Kind::List => list(&self.target),
            Kind::Read { from, lines } => read(&self.target, *from, *lines, self.most_read),
            Kind::Search { pattern, around } => Ok(search(
                &self.root,
                self.other.as_deref(),
                &self.target,
                pattern,
                *around,
            )),
            Kind::Write(content) => write(&self.target, content),
            Kind::Create(content) => create(&self.target, content),
            Kind::Edit { old, new } => edit(&self.target, old, new),
        }
    }
}

/// How many lines `text` is, as it is said.
fn lines(text: &str) -> String {
    match text.lines().count() {
        1 => "1 line".to_string(),
        count => format!("{count} lines"),
    }
}

fn write(file: &Path, content: &str) -> Result<String, String> {
    if !file.is_file() {
        return Err("That is a folder, not a file.".to_string());
    }
    file_ops::write_file(file, content.as_bytes()).map_err(|error| error.to_string())?;
    Ok(format!("Wrote the file: {}.", lines(content)))
}

fn create(file: &Path, content: &str) -> Result<String, String> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    }
    // `create_new` refuses what is there, made since it was asked.
    let mut made = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(file)
        .map_err(|error| match error.kind() {
            ErrorKind::AlreadyExists => "It is there already; it was left as it is.".to_string(),
            _ => error.to_string(),
        })?;
    made.write_all(content.as_bytes())
        .map_err(|error| error.to_string())?;
    Ok(format!("Made the file: {}.", lines(content)))
}

/// `text` with its line breaks as `\r\n`.
fn with_crlf(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\n', "\r\n")
}

/// Replaces the one place `old` is in `file` with `new`; everything else
/// stays byte for byte. In a file whose lines end in `\r\n`, a text
/// given with `\n` alone is taken as it would be written there.
fn edit(file: &Path, old: &str, new: &str) -> Result<String, String> {
    let text = text_of(file)?;
    let (old, new) = if !text.contains(old) && text.contains("\r\n") && old.contains('\n') {
        (with_crlf(old), with_crlf(new))
    } else {
        (old.to_string(), new.to_string())
    };
    match text.matches(&old).count() {
        0 => {
            return Err(
                "The text to replace is not in the file: read it again, and give the text \
                 as it is there."
                    .to_string(),
            );
        }
        1 => {}
        count => {
            return Err(format!(
                "The text to replace is in the file {count} times: give more of what is \
                 around it, so that it is there once."
            ));
        }
    }
    let changed = text.replacen(&old, &new, 1);
    file_ops::write_file(file, changed.as_bytes()).map_err(|error| error.to_string())?;
    Ok("Replaced it.".to_string())
}

fn list(folder: &Path) -> Result<String, String> {
    let entries = fs::read_dir(folder).map_err(|error| error.to_string())?;
    let mut names: Vec<String> = entries
        .flatten()
        .map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => format!("{name}/"),
                _ => name,
            }
        })
        .collect();
    if names.is_empty() {
        return Ok("The folder is empty.".to_string());
    }
    names.sort();
    let more = names.len().saturating_sub(MOST_LISTED);
    names.truncate(MOST_LISTED);
    if more > 0 {
        names.push(format!("… and {more} more"));
    }
    Ok(names.join("\n"))
}

/// The text of `file`, if it is one a model can be given.
fn text_of(file: &Path) -> Result<String, String> {
    let about = fs::metadata(file).map_err(|error| error.to_string())?;
    if !about.is_file() {
        return Err("That is a folder, not a file.".to_string());
    }
    if about.len() > LARGEST_FILE {
        return Err(format!("The file is too large: {} bytes.", about.len()));
    }
    let bytes = fs::read(file).map_err(|error| error.to_string())?;
    String::from_utf8(bytes).map_err(|_| "The file is not text.".to_string())
}

/// The text of `file` from the line `from` on (counted from 1), at most
/// `most` bytes of it (a call's, [`MOST_READ`] unless set), cut between two lines where it can be.
/// What is cut says which lines these were and where to read on; a part
/// that does not start the file says which lines it is, too. With
/// `count`, no more lines than that, and where to read on if there are
/// more.
fn read(file: &Path, from: usize, count: Option<usize>, most: usize) -> Result<String, String> {
    let text = text_of(file)?;
    let lines = text.split_inclusive('\n').count();
    let mut start = 0;
    for _ in 1..from {
        match text[start..].find('\n') {
            Some(at) => start += at + 1,
            None => {
                return Err(no_line(lines, from));
            }
        }
    }
    let rest = &text[start..];
    // Only so many lines of it, if that was asked.
    let rest = match count {
        Some(count) => {
            let mut end = 0;
            for _ in 0..count {
                match rest[end..].find('\n') {
                    Some(at) => end += at + 1,
                    None => {
                        end = rest.len();
                        break;
                    }
                }
            }
            &rest[..end]
        }
        None => rest,
    };
    if rest.len() <= most {
        // Lines were left out after it: it ends in a line break.
        if start + rest.len() < text.len() {
            let last = from + rest.split_inclusive('\n').count() - 1;
            return Ok(format!(
                "{rest}… (lines {from} to {last} of {lines}; read on with from_line {})",
                last + 1
            ));
        }
        if from > 1 && !rest.is_empty() {
            let gap = if rest.ends_with('\n') { "" } else { "\n" };
            return Ok(format!("{rest}{gap}… (lines {from} to {lines} of {lines})"));
        }
        if from > 1 {
            return Err(no_line(lines, from));
        }
        return Ok(rest.to_string());
    }
    let mut end = most;
    while !rest.is_char_boundary(end) {
        end -= 1;
    }
    // Whole lines, where one ends in what is given.
    match rest[..end].rfind('\n') {
        Some(at) => {
            let given = &rest[..=at];
            let last = from + given.split_inclusive('\n').count() - 1;
            Ok(format!(
                "{given}… (lines {from} to {last} of {lines}; read on with from_line {})",
                last + 1
            ))
        }
        // No line ends in what is given. The smaller limit is for cutting
        // between lines: the first line is given whole if it fits in
        // `MOST_READ`, and cut only past that.
        None => {
            let line = rest.find('\n').map_or(rest.len(), |at| at + 1);
            let mut cap = most.max(MOST_READ).min(rest.len());
            while !rest.is_char_boundary(cap) {
                cap -= 1;
            }
            if line <= cap {
                let given = &rest[..line];
                if start + line < text.len() {
                    return Ok(format!(
                        "{given}… (lines {from} to {from} of {lines}; read on with from_line {})",
                        from + 1
                    ));
                }
                if from > 1 {
                    let gap = if given.ends_with('\n') { "" } else { "\n" };
                    return Ok(format!(
                        "{given}{gap}… (lines {from} to {lines} of {lines})"
                    ));
                }
                return Ok(given.to_string());
            }
            // One line longer than can be given: only its start.
            if rest[..line].ends_with('\n') && start + line < text.len() {
                Ok(format!(
                    "{}\n… (the first {cap} bytes of line {from}, which is too long to read \
                     whole; read on with from_line {})",
                    &rest[..cap],
                    from + 1
                ))
            } else {
                // The file's last line: no line after it to read on from.
                Ok(format!(
                    "{}\n… (the first {cap} of the {line} bytes of line {from}, the last line \
                     of the file, which is too long to read whole)",
                    &rest[..cap]
                ))
            }
        }
    }
}

fn no_line(lines: usize, from: usize) -> String {
    let lines = match lines {
        1 => "1 line".to_string(),
        lines => format!("{lines} lines"),
    };
    format!("The file has {lines}: there is no line {from}.")
}

/// The lines with `pattern` in them in `within`, a file or a folder,
/// each named from `root` on; or in full, as `other` names that folder,
/// when it is not the one paths are from. What may hold secrets under a folder is
/// passed over, and counted: only `within` itself was asked about.
/// Unless the folder is one that does, which was asked about as such.
/// With `around`, so many lines before and after each are shown too, as
/// they are indented, `name-12- …` beside the found `name:13: …`, a line
/// of `--` between places apart; fewer lines are found then, so that no
/// more is answered than without.
fn search(
    root: &Path,
    other: Option<&Path>,
    within: &Path,
    pattern: &str,
    around: usize,
) -> String {
    let mut passed = 0;
    let all = is_secret(within.strip_prefix(root).unwrap_or(within));
    let files = if within.is_dir() {
        file_list::list(&[within.to_path_buf()])
            .into_iter()
            .map(|listed| listed.path)
            .filter(|file| {
                // A link is read as what it leads to: nothing outside
                // the folder, and a secret whatever the link is called.
                let Ok(real) = file.canonicalize() else {
                    return false;
                };
                let Ok(real) = real.strip_prefix(root) else {
                    return false;
                };
                let secret = !all
                    && (is_secret(file.strip_prefix(within).unwrap_or(file)) || is_secret(real));
                passed += usize::from(secret);
                !secret
            })
            .collect()
    } else {
        vec![within.to_path_buf()]
    };
    let pattern = pattern.to_lowercase();
    let most = match around {
        0 => MOST_FOUND,
        _ => (MOST_FOUND / (2 * around + 1)).max(FEWEST_FOUND),
    };
    let cut = |line: &str| {
        let shown: String = line.chars().take(LONGEST_LINE).collect();
        let cut = if shown.len() < line.len() { "…" } else { "" };
        format!("{shown}{cut}")
    };
    let mut count = 0;
    let mut found = Vec::new();
    'files: for file in files {
        let Ok(text) = text_of(&file) else {
            continue;
        };
        let name = file.strip_prefix(root).unwrap_or(&file);
        let name = match other {
            Some(other) => other.join(name),
            None => name.to_path_buf(),
        };
        let name = name.to_string_lossy().replace('\\', "/");
        let lines: Vec<&str> = text.lines().collect();
        let hits: Vec<usize> = (0..lines.len())
            .filter(|&at| lines[at].to_lowercase().contains(&pattern))
            .collect();
        // The first line of the file not shown yet.
        let mut next = 0;
        for (place, &hit) in hits.iter().enumerate() {
            if count == most {
                found.push("… and more".to_string());
                break 'files;
            }
            count += 1;
            if around == 0 {
                found.push(format!("{name}:{}: {}", hit + 1, cut(lines[hit].trim())));
                continue;
            }
            let first = hit.saturating_sub(around).max(next);
            if !found.is_empty() && (place == 0 || first > next) {
                found.push("--".to_string());
            }
            let beside = |at: usize| format!("{name}-{}- {}", at + 1, cut(lines[at].trim_end()));
            found.extend((first..hit).map(beside));
            found.push(format!(
                "{name}:{}: {}",
                hit + 1,
                cut(lines[hit].trim_end())
            ));
            // What follows it, as far as the next line found.
            let until = hits.get(place + 1).copied().unwrap_or(lines.len());
            let until = until.min(hit + 1 + around);
            found.extend((hit + 1..until).map(beside));
            next = until;
        }
    }
    if found.is_empty() {
        found.push("Nothing was found.".to_string());
    }
    match passed {
        0 => {}
        1 => found.push("(1 file that may hold secrets was not looked through.)".to_string()),
        _ => found.push(format!(
            "({passed} files that may hold secrets were not looked through.)"
        )),
    }
    found.join("\n")
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A folder with a project in it, and a file beside the project.
    pub(crate) fn project(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("norma-files-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let root = dir.join("project");
        fs::create_dir_all(root.join("src")).unwrap();
        fs::create_dir_all(root.join(".git")).unwrap();
        fs::write(root.join("README.md"), "# Norma\nA small édítor.\n").unwrap();
        fs::write(root.join("src/main.rs"), "fn main() {\n    norma();\n}\n").unwrap();
        fs::write(root.join(".git/config"), "norma\n").unwrap();
        fs::write(root.join("logo.png"), [0xff, 0xd8, 0x00]).unwrap();
        fs::write(dir.join("secret.txt"), "outside").unwrap();
        dir
    }

    fn run(folder: &Path, name: &str, arguments: Value) -> Result<String, String> {
        prepare(folder, name, &arguments, false)?.run()
    }

    /// Uses a tool that may change files.
    fn change(folder: &Path, name: &str, arguments: Value) -> Result<String, String> {
        prepare(folder, name, &arguments, true)?.run()
    }

    /// A part of a file is read by its lines, and a search shows the
    /// lines around what it found: a place is looked at without reading
    /// all of its file.
    #[test]
    fn a_place_is_looked_at_without_reading_the_file() {
        let dir = project("a-place");
        let root = dir.join("project");
        let text: String = (1..=30).map(|line| format!("  líne {line}\n")).collect();
        fs::write(root.join("src/many.rs"), &text).unwrap();
        let read = |arguments: Value| run(&root, "read_file", arguments).unwrap();
        // So many lines, and where to read on.
        assert_eq!(
            read(json!({"path": "src/many.rs", "from_line": 4, "lines": 2})),
            "  líne 4\n  líne 5\n… (lines 4 to 5 of 30; read on with from_line 6)"
        );
        assert_eq!(
            read(json!({"path": "src/many.rs", "lines": "1"})),
            "  líne 1\n… (lines 1 to 1 of 30; read on with from_line 2)"
        );
        // To the end, as without a count.
        assert_eq!(
            read(json!({"path": "src/many.rs", "from_line": 29, "lines": 9})),
            read(json!({"path": "src/many.rs", "from_line": 29}))
        );
        assert_eq!(read(json!({"path": "src/many.rs", "lines": 30})), text);
        assert_eq!(
            read(json!({"path": "src/many.rs", "lines": 0})),
            read(json!({"path": "src/many.rs", "lines": 1}))
        );
        // What is asked is what is shown.
        let call = prepare(
            &root,
            "read_file",
            &json!({"path": "src/many.rs", "lines": 3}),
            false,
        );
        assert_eq!(call.unwrap().shown["lines"], 3);

        // Without context a search is as it always was.
        let search = |arguments: Value| run(&root, "search_text", arguments).unwrap();
        assert_eq!(
            search(json!({"pattern": "LÍNE 7", "path": "src/many.rs"})),
            "src/many.rs:7: líne 7"
        );
        assert_eq!(
            search(json!({"pattern": "líne 7", "path": "src/many.rs", "context": 0})),
            "src/many.rs:7: líne 7"
        );
        // With it, the lines around, as they are indented.
        assert_eq!(
            search(json!({"pattern": "líne 7", "path": "src/many.rs", "context": 1})),
            "src/many.rs-6-   líne 6\nsrc/many.rs:7:   líne 7\nsrc/many.rs-8-   líne 8"
        );
        // Places that touch are one, places apart have a line between,
        // and nothing is shown twice or past either end of the file.
        assert_eq!(
            search(json!({"pattern": "líne 1", "path": "src/many.rs", "context": "1"}))
                .lines()
                .take(6)
                .collect::<Vec<_>>(),
            [
                "src/many.rs:1:   líne 1",
                "src/many.rs-2-   líne 2",
                "--",
                "src/many.rs-9-   líne 9",
                "src/many.rs:10:   líne 10",
                "src/many.rs:11:   líne 11",
            ]
        );
        let last = search(json!({"pattern": "líne 30", "path": "src/many.rs", "context": 99}));
        assert_eq!(last.lines().count(), 1 + MOST_AROUND);
        assert!(last.ends_with("src/many.rs:30:   líne 30"));
        // Fewer are found with lines around them, and it says so.
        fs::write(root.join("many.txt"), "word\n".repeat(MOST_FOUND)).unwrap();
        let found = search(json!({"pattern": "word", "path": "many.txt", "context": 2}));
        assert_eq!(found.lines().count(), MOST_FOUND / 5 + 1);
        assert!(found.ends_with("… and more"));
        let call = prepare(
            &root,
            "search_text",
            &json!({"pattern": "a", "context": 9}),
            false,
        );
        assert_eq!(call.unwrap().shown["context"], MOST_AROUND);
    }

    #[test]
    fn a_folder_is_listed_and_a_file_read() {
        let dir = project("listing");
        let root = dir.join("project");
        assert_eq!(
            run(&root, "list_folder", json!({})).unwrap(),
            ".git/\nREADME.md\nlogo.png\nsrc/"
        );
        assert_eq!(
            run(&root, "list_folder", json!({"path": "src"})).unwrap(),
            "main.rs"
        );
        assert_eq!(
            run(&root, "read_file", json!({"path": "README.md"})).unwrap(),
            "# Norma\nA small édítor.\n"
        );
        // What can't be read says why.
        for (arguments, why) in [
            (json!({"path": "src"}), "That is a folder, not a file."),
            (json!({"path": "logo.png"}), "The file is not text."),
            (
                json!({"path": "nope.txt"}),
                "There is no nope.txt in the folder.",
            ),
            (json!({}), "No file was named."),
        ] {
            assert_eq!(run(&root, "read_file", arguments).unwrap_err(), why);
        }
        assert_eq!(
            run(&root, "delete_file", json!({"path": "README.md"})).unwrap_err(),
            "There is no tool called delete_file."
        );
    }

    #[test]
    fn what_is_shown_is_the_path_in_full() {
        let dir = project("shown");
        let root = dir.join("project");
        let call = prepare(
            &root,
            "read_file",
            &json!({"path": "src/../README.md"}),
            false,
        )
        .unwrap();
        assert_eq!(call.title, "Read");
        assert_eq!(
            call.shown,
            json!({"path": root.join("README.md").to_string_lossy()})
        );
        let call = prepare(&root, "search_text", &json!({"pattern": "x"}), false).unwrap();
        assert_eq!(
            call.shown,
            json!({"pattern": "x", "path": root.to_string_lossy()})
        );
    }

    #[test]
    fn nothing_outside_the_folder_is_reached() {
        let dir = project("outside");
        let root = dir.join("project");
        let outside = dir.join("secret.txt");
        for path in [
            "../secret.txt",
            "src/../../secret.txt",
            &outside.to_string_lossy(),
        ] {
            let refused = run(&root, "read_file", json!({"path": path})).unwrap_err();
            assert!(
                refused.ends_with("is outside the open folder."),
                "{refused}"
            );
        }
        assert!(run(&root, "list_folder", json!({"path": ".."})).is_err());
        // Nor through a link that leads out.
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&outside, root.join("link.txt")).unwrap();
            std::os::unix::fs::symlink(&dir, root.join("up")).unwrap();
            assert!(run(&root, "read_file", json!({"path": "link.txt"})).is_err());
            assert!(run(&root, "read_file", json!({"path": "up/secret.txt"})).is_err());
            assert_eq!(
                run(&root, "search_text", json!({"pattern": "outside"})).unwrap(),
                "Nothing was found."
            );
        }
        // A path given in full is taken if it is inside.
        let inside = root.join("README.md");
        assert!(
            run(
                &root,
                "read_file",
                json!({"path": inside.to_string_lossy()})
            )
            .is_ok()
        );
    }

    /// A project of two folders, and one beside them that is not of it:
    /// the conversation's own, `project`, and `secret-api` (whose name
    /// says nothing of what is in it); what is asked for and the other
    /// folder, as it is named.
    fn several(name: &str) -> (PathBuf, PathBuf, PathBuf) {
        let dir = project(name);
        let other = dir.join("secret-api");
        fs::create_dir_all(other.join("src")).unwrap();
        fs::write(other.join("src/api.rs"), "fn api() {\n    norma();\n}\n").unwrap();
        fs::write(other.join(".env"), "KEY=norma()\n").unwrap();
        fs::create_dir_all(dir.join("elsewhere")).unwrap();
        fs::write(dir.join("elsewhere/notes.txt"), "norma()\n").unwrap();
        (dir.join("project"), other, dir)
    }

    fn full(path: &Path) -> String {
        path.to_string_lossy().into_owned()
    }

    #[test]
    fn a_file_in_another_folder_of_the_project_is_read() {
        let (root, other, dir) = several("second-root");
        // One that is not there is no folder of the project's.
        let also = [other.clone(), dir.join("gone")];
        let call = |name: &str, arguments: Value| prepare_in(&root, &also, name, &arguments, false);
        let run = |name: &str, arguments: Value| call(name, arguments)?.run();
        let api = other.join("src/api.rs");

        // By its path in full: what is shown is that path, and the leave
        // asked is for the folder it is in, whatever that is called.
        let read = call("read_file", json!({"path": full(&api)})).unwrap();
        assert_eq!(read.shown, json!({"path": full(&api)}));
        assert_eq!(read.root(), other.canonicalize().unwrap());
        assert_eq!(read.asks(), Asks::Folder);
        assert_eq!(read.run().unwrap(), "fn api() {\n    norma();\n}\n");
        // Or through `..` from the conversation's folder.
        let read = call("read_file", json!({"path": "../secret-api/src/api.rs"})).unwrap();
        assert_eq!(read.shown, json!({"path": full(&api)}));
        assert_eq!(read.asks(), Asks::Folder);

        // A path from a folder on is from the conversation's.
        assert_eq!(
            run("read_file", json!({"path": "src/main.rs"})).unwrap(),
            "fn main() {\n    norma();\n}\n"
        );
        assert_eq!(
            run("read_file", json!({"path": "src/api.rs"})).unwrap_err(),
            "There is no src/api.rs in the folder."
        );
        // So is a folder listed with no path, and a search with none.
        assert_eq!(
            run("list_folder", json!({})).unwrap(),
            ".git/\nREADME.md\nlogo.png\nsrc/"
        );
        assert_eq!(
            run("list_folder", json!({"path": full(&other)})).unwrap(),
            ".env\nsrc/"
        );
        assert_eq!(
            run("search_text", json!({"pattern": "norma()"})).unwrap(),
            "src/main.rs:2: norma();"
        );
        // A search of the other folder names its files in full, or they
        // would be taken for the conversation's; its secrets are passed
        // over as anywhere.
        let search = call(
            "search_text",
            json!({"pattern": "NORMA()", "path": full(&other)}),
        )
        .unwrap();
        assert_eq!(
            search.shown,
            json!({"pattern": "NORMA()", "path": full(&other)})
        );
        assert_eq!(
            search.run().unwrap(),
            format!(
                "{}:2: norma();\n(1 file that may hold secrets was not looked through.)",
                full(&api).replace('\\', "/")
            )
        );
        // What may hold secrets there is asked about each time.
        let env = call("read_file", json!({"path": full(&other.join(".env"))})).unwrap();
        assert_eq!(env.asks(), Asks::Secret);
        let env = call("read_file", json!({"path": "../secret-api/.env"})).unwrap();
        assert_eq!(env.asks(), Asks::Secret);

        // Nothing is changed there, nor looked at by what may change: a
        // task of a run has its copy alone.
        for (name, arguments) in [
            ("write_file", json!({"path": full(&api), "content": "x"})),
            ("read_file", json!({"path": full(&api)})),
        ] {
            assert_eq!(
                prepare_in(&root, &also, name, &arguments, true).unwrap_err(),
                format!("{} is outside the open folder.", full(&api))
            );
        }
        assert_eq!(
            fs::read_to_string(&api).unwrap(),
            "fn api() {\n    norma();\n}\n"
        );
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn nothing_outside_the_projects_folders_is_reached() {
        let (root, other, dir) = several("outside-all");
        let also = [other.clone(), dir.join("gone")];
        let run =
            |name: &str, arguments: Value| prepare_in(&root, &also, name, &arguments, false)?.run();
        // Beside the project, in full and through `..`, and under a
        // folder named that is not there.
        for path in [
            full(&dir.join("elsewhere/notes.txt")),
            full(&dir.join("secret.txt")),
            "../elsewhere/notes.txt".to_string(),
            "../secret.txt".to_string(),
            full(&dir),
        ] {
            assert_eq!(
                run("read_file", json!({"path": path})).unwrap_err(),
                format!("{path} is outside the project's folders.")
            );
            assert!(run("list_folder", json!({"path": path})).is_err());
            assert!(run("search_text", json!({"pattern": "norma", "path": path})).is_err());
        }
        assert!(run("read_file", json!({"path": full(&dir.join("gone/x.txt"))})).is_err());
        // With no other folder, it is said as it always was.
        assert_eq!(
            prepare_in(
                &root,
                &[],
                "read_file",
                &json!({"path": full(&other.join("src/api.rs"))}),
                false
            )
            .unwrap_err(),
            format!(
                "{} is outside the open folder.",
                full(&other.join("src/api.rs"))
            )
        );
        fs::remove_dir_all(dir).ok();
    }

    #[cfg(unix)]
    #[test]
    fn a_link_out_of_a_folder_of_the_project_is_refused() {
        use std::os::unix::fs::symlink;
        let (root, other, dir) = several("link-out");
        let also = [other.clone()];
        let call = |name: &str, arguments: Value| prepare_in(&root, &also, name, &arguments, false);
        let outside = dir.join("elsewhere/notes.txt");
        symlink(&outside, other.join("link.txt")).unwrap();
        symlink(dir.join("elsewhere"), other.join("out")).unwrap();
        for path in [other.join("link.txt"), other.join("out/notes.txt")] {
            let refused = call("read_file", json!({"path": full(&path)})).unwrap_err();
            assert!(
                refused.ends_with("is outside the project's folders."),
                "{refused}"
            );
        }
        assert!(call("list_folder", json!({"path": full(&other.join("out"))})).is_err());
        // A search of the folder follows no link out of it either.
        let found = call(
            "search_text",
            json!({"pattern": "norma()", "path": full(&other)}),
        );
        assert!(
            !found.unwrap().run().unwrap().contains("notes.txt"),
            "a link was followed out of the project"
        );

        // A link from one folder of the project into another is inside
        // it: what is shown and asked is where it leads.
        symlink(root.join("README.md"), other.join("readme.md")).unwrap();
        let read = call("read_file", json!({"path": full(&other.join("readme.md"))})).unwrap();
        assert_eq!(read.shown, json!({"path": full(&root.join("README.md"))}));
        assert_eq!(read.root(), root.canonicalize().unwrap());
        // And one named as a secret is one, wherever it leads.
        symlink(other.join("src/api.rs"), other.join("credentials")).unwrap();
        let read = call(
            "read_file",
            json!({"path": full(&other.join("credentials"))}),
        );
        assert_eq!(read.unwrap().asks(), Asks::Secret);
        symlink(root.join("README.md"), other.join("id_rsa")).unwrap();
        let read = call("read_file", json!({"path": full(&other.join("id_rsa"))}));
        assert_eq!(read.unwrap().asks(), Asks::Secret);
        symlink(other.join(".env"), other.join("plain.txt")).unwrap();
        let read = call("read_file", json!({"path": full(&other.join("plain.txt"))}));
        assert_eq!(read.unwrap().asks(), Asks::Secret);
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn lines_are_found_whatever_their_capitals() {
        let dir = project("search");
        let root = dir.join("project");
        // Not in `.git`, nor in what is not text.
        assert_eq!(
            run(&root, "search_text", json!({"pattern": "NORMA"})).unwrap(),
            "README.md:1: # Norma\nsrc/main.rs:2: norma();"
        );
        assert_eq!(
            run(
                &root,
                "search_text",
                json!({"pattern": "Édí", "path": "README.md"})
            )
            .unwrap(),
            "README.md:2: A small édítor."
        );
        assert_eq!(
            run(&root, "search_text", json!({"pattern": "zebra"})).unwrap(),
            "Nothing was found."
        );
        assert!(run(&root, "search_text", json!({"pattern": ""})).is_err());
    }

    #[test]
    fn what_may_hold_secrets_is_told_by_its_name() {
        for name in [
            ".env",
            ".ENV",
            ".env.local",
            "prod.env",
            ".envrc",
            ".npmrc",
            "id_ed25519",
            "server.pem",
            "tls.KEY",
            "client_secret.json",
            "Credentials.json",
            "terraform.tfstate",
            ".ssh/config",
            "deploy/.aws/config",
            "secrets/readme.md",
        ] {
            assert!(is_secret(Path::new(name)), "{name}");
        }
        for name in [
            "README.md",
            "src/main.rs",
            "environment.rs",
            "env",
            "keys.rs",
            "id_rsa.pub",
            ".gitignore",
            "",
        ] {
            assert!(!is_secret(Path::new(name)), "{name}");
        }
    }

    #[test]
    fn a_use_that_reaches_a_secret_says_so() {
        let dir = project("secret");
        let root = dir.join("project");
        fs::write(root.join(".env"), "KEY=norma-key\n").unwrap();
        fs::create_dir_all(root.join(".ssh")).unwrap();
        fs::write(root.join(".ssh/config"), "Host norma\n").unwrap();
        let secret =
            |name: &str, arguments: Value| prepare(&root, name, &arguments, false).unwrap().secret;
        assert!(secret("read_file", json!({"path": ".env"})));
        assert!(secret("read_file", json!({"path": "src/../.env"})));
        assert!(secret(
            "search_text",
            json!({"pattern": "key", "path": ".env"})
        ));
        assert!(secret("list_folder", json!({"path": ".ssh"})));
        assert!(secret("read_file", json!({"path": ".ssh/config"})));
        assert!(!secret("read_file", json!({"path": "README.md"})));
        // The names in a folder are not what is in them.
        assert!(!secret("list_folder", json!({})));
        assert!(!secret("search_text", json!({"pattern": "key"})));
        // Nor is what the folder is in: `norma-files-secret-…` here.
        let full = root.join("README.md");
        assert!(is_secret(&full));
        assert!(!secret(
            "read_file",
            json!({"path": full.to_string_lossy()})
        ));
        let full = root.join(".env");
        assert!(secret("read_file", json!({"path": full.to_string_lossy()})));
        // A link to a secret is one whatever it is called, and so is
        // whatever is called as one.
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(root.join(".env"), root.join("notes.txt")).unwrap();
            std::os::unix::fs::symlink(root.join("README.md"), root.join("my.pem")).unwrap();
            assert!(secret("read_file", json!({"path": "notes.txt"})));
            assert!(secret("read_file", json!({"path": "my.pem"})));
        }
    }

    #[test]
    fn a_search_of_a_folder_passes_secrets_over() {
        let dir = project("passed");
        let root = dir.join("project");
        fs::write(root.join(".env"), "KEY=norma-key\n").unwrap();
        fs::create_dir_all(root.join("deploy/.aws")).unwrap();
        fs::write(root.join("deploy/.aws/credentials"), "norma-key\n").unwrap();
        fs::write(
            root.join("deploy/notes.txt"),
            "the norma-key is elsewhere\n",
        )
        .unwrap();
        assert_eq!(
            run(&root, "search_text", json!({"pattern": "norma-key"})).unwrap(),
            "deploy/notes.txt:1: the norma-key is elsewhere\n\
             (2 files that may hold secrets were not looked through.)"
        );
        // Nor through a link called something else.
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(root.join(".env"), root.join("deploy/plain.txt")).unwrap();
            assert_eq!(
                run(
                    &root,
                    "search_text",
                    json!({"pattern": "norma-key", "path": "deploy"})
                )
                .unwrap(),
                "deploy/notes.txt:1: the norma-key is elsewhere\n\
                 (2 files that may hold secrets were not looked through.)"
            );
        }
        assert_eq!(
            run(
                &root,
                "search_text",
                json!({"pattern": "zebra", "path": "src"})
            )
            .unwrap(),
            "Nothing was found."
        );
        // Asked for by itself, a secret is looked through: that was
        // asked of the user, as a secret.
        assert_eq!(
            run(
                &root,
                "search_text",
                json!({"pattern": "key", "path": ".env"})
            )
            .unwrap(),
            ".env:1: KEY=norma-key"
        );
        assert_eq!(
            run(
                &root,
                "search_text",
                json!({"pattern": "key", "path": "deploy/.aws"})
            )
            .unwrap(),
            "deploy/.aws/credentials:1: norma-key"
        );
    }

    #[test]
    fn a_worker_reads_less_at_once() {
        let dir = project("worker-read");
        let root = dir.join("project");
        let line = "a line of words\n";
        let all = MOST_READ / line.len() * 2;
        fs::write(root.join("lines.txt"), line.repeat(all)).unwrap();
        let read = |most: Option<usize>| {
            prepare(&root, "read_file", &json!({"path": "lines.txt"}), false)
                .unwrap()
                .reading(most)
                .run()
                .unwrap()
        };
        // Whole lines under the most, and where to read on.
        let given = 32_000 / line.len();
        let small = read(Some(32_000));
        assert!(small.len() <= 32_000 + 100, "{}", small.len());
        assert!(small.starts_with(line));
        assert!(small.ends_with(&format!(
            "a line of words\n… (lines 1 to {given} of {all}; read on with from_line {})",
            given + 1
        )));
        // Without one, as before: 100,000.
        let given = MOST_READ / line.len();
        assert!(read(None).ends_with(&format!(
            "a line of words\n… (lines 1 to {given} of {all}; read on with from_line {})",
            given + 1
        )));
    }

    #[test]
    fn a_worker_reads_a_long_line_whole() {
        let dir = project("worker-long-line");
        let root = dir.join("project");
        let read = |name: &str| {
            prepare(&root, "read_file", &json!({"path": name}), false)
                .unwrap()
                .reading(Some(32_000))
                .run()
                .unwrap()
        };
        // One line of 50,000 bytes fits in MOST_READ: whole.
        let line = "x".repeat(50_000);
        fs::write(root.join("one.json"), &line).unwrap();
        assert_eq!(read("one.json"), line);
        // With more lines after it: whole, and where to read on.
        fs::write(root.join("two.json"), format!("{line}\nnext\n")).unwrap();
        assert_eq!(
            read("two.json"),
            format!("{line}\n… (lines 1 to 1 of 2; read on with from_line 2)")
        );
        // 150,000 bytes: cut at 100,000, and no line past the end is named.
        let long = "y".repeat(150_000);
        fs::write(root.join("long.json"), &long).unwrap();
        let text = read("long.json");
        assert_eq!(
            text,
            format!(
                "{}\n… (the first 100000 of the 150000 bytes of line 1, the last line of the \
                 file, which is too long to read whole)",
                &long[..100_000]
            )
        );
        assert!(!text.contains("from_line"));
    }

    #[test]
    fn a_long_file_is_cut_between_characters() {
        let dir = project("long");
        let root = dir.join("project");
        fs::write(root.join("long.txt"), "é".repeat(MOST_READ)).unwrap();
        let read = run(&root, "read_file", json!({"path": "long.txt"})).unwrap();
        // The file's only line: no line 2 to read on from.
        assert!(read.ends_with(&format!(
            "\n… (the first {MOST_READ} of the {} bytes of line 1, the last line of the \
             file, which is too long to read whole)",
            "é".len() * MOST_READ
        )));
        // Not the last line: read on from the next.
        fs::write(
            root.join("two.txt"),
            format!("{}\nnext\n", "é".repeat(MOST_READ)),
        )
        .unwrap();
        let read = run(&root, "read_file", json!({"path": "two.txt"})).unwrap();
        assert!(read.ends_with(&format!(
            "\n… (the first {MOST_READ} bytes of line 1, which is too long to read whole; \
             read on with from_line 2)"
        )));
        // A long file comes a part at a time, whole lines, and each part
        // says where to read on: every line is reached.
        let line = "a line of words\n";
        let all = MOST_READ / line.len() * 2 + 10;
        fs::write(root.join("lines.txt"), line.repeat(all)).unwrap();
        let first = run(&root, "read_file", json!({"path": "lines.txt"})).unwrap();
        let given = MOST_READ / line.len();
        assert!(first.starts_with(line));
        assert!(first.ends_with(&format!(
            "a line of words\n… (lines 1 to {given} of {all}; read on with from_line {})",
            given + 1
        )));
        let (mut from, mut read) = (given + 1, given);
        loop {
            // As a number, or as models write one: in a text.
            let arguments = if read == given {
                json!({"path": "lines.txt", "from_line": from})
            } else {
                json!({"path": "lines.txt", "from_line": from.to_string()})
            };
            let part = run(&root, "read_file", arguments).unwrap();
            let (text, note) = part.rsplit_once("… (").unwrap();
            read += text.lines().count();
            match note.split_once("read on with from_line ") {
                Some((_, next)) => from = next.trim_end_matches(')').parse().unwrap(),
                None => {
                    assert_eq!(note, format!("lines {from} to {all} of {all})"));
                    break;
                }
            }
        }
        assert_eq!(read, all);
        let past = json!({"path": "lines.txt", "from_line": all + 1});
        assert_eq!(
            run(&root, "read_file", past).unwrap_err(),
            format!("The file has {all} lines: there is no line {}.", all + 1)
        );
        // Line 0, or none, is the start; a short file is as it is.
        fs::write(root.join("short.txt"), "one\ntwo").unwrap();
        for from in [json!(0), json!(1), json!(null), json!("x")] {
            let arguments = json!({"path": "short.txt", "from_line": from});
            assert_eq!(run(&root, "read_file", arguments).unwrap(), "one\ntwo");
        }
        let second = json!({"path": "short.txt", "from_line": 2});
        assert_eq!(
            run(&root, "read_file", second).unwrap(),
            "two\n… (lines 2 to 2 of 2)"
        );
        fs::write(root.join("many.txt"), "word\n".repeat(MOST_FOUND + 5)).unwrap();
        let found = run(
            &root,
            "search_text",
            json!({"pattern": "word", "path": "many.txt"}),
        );
        let found = found.unwrap();
        assert_eq!(found.lines().count(), MOST_FOUND + 1);
        assert!(found.ends_with("… and more"));
    }

    #[test]
    fn nothing_changes_files_unless_it_may() {
        let dir = project("no-writes");
        let root = dir.join("project");
        let names = |tools: Value| -> Vec<String> {
            tools
                .as_array()
                .unwrap()
                .iter()
                .map(|tool| tool["function"]["name"].as_str().unwrap().to_string())
                .collect()
        };
        assert_eq!(
            names(offered(false, false)),
            ["list_folder", "read_file", "search_text"]
        );
        // With more folders, the same tools, told how those are reached.
        assert_eq!(names(offered(false, true)), names(offered(false, false)));
        let told = offered(false, true).to_string();
        assert!(told.contains("given in full") && !told.contains("all of the project"));
        assert!(!offered(false, false).to_string().contains("given in full"));
        assert_eq!(
            names(offered(true, false)),
            [
                "list_folder",
                "read_file",
                "search_text",
                "edit_file",
                "write_file",
                "create_file"
            ]
        );
        for (name, arguments) in [
            (
                "write_file",
                json!({"path": "README.md", "content": "gone"}),
            ),
            ("create_file", json!({"path": "new.txt", "content": "new"})),
            (
                "edit_file",
                json!({"path": "README.md", "old_text": "Norma", "new_text": "x"}),
            ),
        ] {
            assert_eq!(
                run(&root, name, arguments).unwrap_err(),
                format!("There is no tool called {name}.")
            );
        }
        assert_eq!(
            fs::read_to_string(root.join("README.md")).unwrap(),
            "# Norma\nA small édítor.\n"
        );
        assert!(!root.join("new.txt").exists());
    }

    #[test]
    fn a_file_is_written_whole() {
        let dir = project("write");
        let root = dir.join("project");
        let call = prepare(
            &root,
            "write_file",
            &json!({"path": "src/main.rs", "content": "fn main() {}\n"}),
            true,
        )
        .unwrap();
        // What is asked shows the path in full and all of the text, as
        // Claude Code's Write is shown; it is asked each time.
        assert_eq!(call.title, "Write");
        assert_eq!(
            call.shown,
            json!({"file_path": root.join("src/main.rs").to_string_lossy(), "content": "fn main() {}\n"})
        );
        assert_eq!(call.asks(), Asks::Once);
        assert!(call.changes());
        let tool = crate::agent::tool("w", call.title, &call.shown);
        assert_eq!(tool.detail, "fn main() {}\n");
        assert_eq!(call.run().unwrap(), "Wrote the file: 1 line.");
        assert_eq!(
            fs::read_to_string(root.join("src/main.rs")).unwrap(),
            "fn main() {}\n"
        );
        // A file that is not there is made by create_file, not this.
        assert_eq!(
            change(
                &root,
                "write_file",
                json!({"path": "nope.rs", "content": "x"})
            )
            .unwrap_err(),
            "There is no nope.rs in the folder; create_file makes a new file."
        );
        assert_eq!(
            change(&root, "write_file", json!({"path": "src", "content": "x"})).unwrap_err(),
            "That is a folder, not a file."
        );
        assert_eq!(
            change(&root, "write_file", json!({"path": "README.md"})).unwrap_err(),
            "No content was given."
        );
        assert_eq!(
            change(&root, "write_file", json!({"content": "x"})).unwrap_err(),
            "No file was named."
        );
    }

    #[test]
    fn a_text_is_replaced_where_it_is_once() {
        let dir = project("edit");
        let root = dir.join("project");
        fs::write(
            root.join("src/lib.rs"),
            "fn a() {}\r\nfn b() {}\r\n// twice\r\n// twice\r\nfn é() {}\r\n",
        )
        .unwrap();
        let call = prepare(
            &root,
            "edit_file",
            &json!({"path": "src/lib.rs", "old_text": "fn a() {}", "new_text": "fn a() { 1 }"}),
            true,
        )
        .unwrap();
        assert_eq!(call.title, "Edit");
        assert_eq!(call.asks(), Asks::Once);
        // Shown as what goes and what comes.
        let tool = crate::agent::tool("e", call.title, &call.shown);
        assert!(tool.is_diff);
        assert_eq!(tool.detail, "- fn a() {}\n+ fn a() { 1 }");
        assert_eq!(call.run().unwrap(), "Replaced it.");
        // Lines of several given with \n alone, in a file of \r\n:
        // taken as they are written there, and the rest byte for byte.
        assert_eq!(
            change(
                &root,
                "edit_file",
                json!({"path": "src/lib.rs", "old_text": "fn b() {}\n// twice\n// twice", "new_text": "fn b() {}\n// once"}),
            )
            .unwrap(),
            "Replaced it."
        );
        assert_eq!(
            fs::read_to_string(root.join("src/lib.rs")).unwrap(),
            "fn a() { 1 }\r\nfn b() {}\r\n// once\r\nfn é() {}\r\n"
        );
        fs::write(root.join("src/twice.rs"), "x();\nx();\n").unwrap();
        assert_eq!(
            change(
                &root,
                "edit_file",
                json!({"path": "src/twice.rs", "old_text": "x();", "new_text": "y();"}),
            )
            .unwrap_err(),
            "The text to replace is in the file 2 times: give more of what is around it, \
             so that it is there once."
        );
        assert_eq!(
            change(
                &root,
                "edit_file",
                json!({"path": "src/twice.rs", "old_text": "z();", "new_text": "y();"}),
            )
            .unwrap_err(),
            "The text to replace is not in the file: read it again, and give the text as it \
             is there."
        );
        assert_eq!(
            fs::read_to_string(root.join("src/twice.rs")).unwrap(),
            "x();\nx();\n"
        );
        assert_eq!(
            change(
                &root,
                "edit_file",
                json!({"path": "src/twice.rs", "old_text": "", "new_text": "y"}),
            )
            .unwrap_err(),
            "No text to replace was given."
        );
        assert_eq!(
            change(
                &root,
                "edit_file",
                json!({"path": "src/twice.rs", "old_text": "x"})
            )
            .unwrap_err(),
            "No text to put in its place was given."
        );
        // A text put in place of nothing at all is taken away.
        change(
            &root,
            "edit_file",
            json!({"path": "src/twice.rs", "old_text": "x();\nx();\n", "new_text": ""}),
        )
        .unwrap();
        assert_eq!(fs::read_to_string(root.join("src/twice.rs")).unwrap(), "");
        // A file that is not text is not edited.
        assert_eq!(
            change(
                &root,
                "edit_file",
                json!({"path": "logo.png", "old_text": "a", "new_text": "b"}),
            )
            .unwrap_err(),
            "The file is not text."
        );
    }

    #[test]
    fn a_new_file_is_made_with_its_folders_and_nothing_is_replaced() {
        let dir = project("create");
        let root = dir.join("project");
        let call = prepare(
            &root,
            "create_file",
            &json!({"path": "src/ui/login.rs", "content": "// вход\n"}),
            true,
        )
        .unwrap();
        assert_eq!(call.title, "Create");
        assert_eq!(call.asks(), Asks::Once);
        assert_eq!(
            call.shown["file_path"],
            root.join("src/ui/login.rs").to_string_lossy().as_ref()
        );
        let tool = crate::agent::tool("c", call.title, &call.shown);
        assert_eq!(tool.detail, "// вход\n");
        assert_eq!(call.run().unwrap(), "Made the file: 1 line.");
        assert_eq!(
            fs::read_to_string(root.join("src/ui/login.rs")).unwrap(),
            "// вход\n"
        );
        // A file that is there is not replaced, nor a folder.
        for path in ["README.md", "src/ui/login.rs", "src"] {
            assert_eq!(
                change(&root, "create_file", json!({"path": path, "content": "x"})).unwrap_err(),
                format!("{path} is there already; write_file or edit_file change a file that is.")
            );
        }
        assert_eq!(
            fs::read_to_string(root.join("README.md")).unwrap(),
            "# Norma\nA small édítor.\n"
        );
        // Nor made under a file.
        let under = change(
            &root,
            "create_file",
            json!({"path": "README.md/x.txt", "content": "x"}),
        )
        .unwrap_err();
        assert!(under.ends_with("README.md is a file."), "{under}");
        // A path in full inside the folder is taken.
        let full = root.join("docs/plan.md");
        change(
            &root,
            "create_file",
            json!({"path": full.to_string_lossy(), "content": "plan"}),
        )
        .unwrap();
        assert_eq!(fs::read_to_string(&full).unwrap(), "plan");
        // Made between asking and doing, it is left as it is.
        let late = prepare(
            &root,
            "create_file",
            &json!({"path": "late.txt", "content": "mine"}),
            true,
        )
        .unwrap();
        fs::write(root.join("late.txt"), "theirs").unwrap();
        assert_eq!(
            late.run().unwrap_err(),
            "It is there already; it was left as it is."
        );
        assert_eq!(fs::read_to_string(root.join("late.txt")).unwrap(), "theirs");
    }

    #[test]
    fn nothing_is_changed_outside_the_folder() {
        let dir = project("outside-writes");
        let root = dir.join("project");
        let outside = dir.join("secret.txt");
        for path in [
            "../x.txt",
            "src/../../x.txt",
            "/tmp/norma-x.txt",
            "a/../b.txt",
        ] {
            let refused =
                change(&root, "create_file", json!({"path": path, "content": "x"})).unwrap_err();
            assert!(refused.contains("is outside the open folder"), "{refused}");
        }
        for name in ["write_file", "edit_file"] {
            let refused = change(
                &root,
                name,
                json!({"path": "../secret.txt", "content": "x", "old_text": "outside", "new_text": "x"}),
            )
            .unwrap_err();
            assert!(
                refused.ends_with("is outside the open folder."),
                "{refused}"
            );
        }
        #[cfg(unix)]
        {
            // Through a link to a file outside, or a folder outside.
            std::os::unix::fs::symlink(&outside, root.join("link.txt")).unwrap();
            std::os::unix::fs::symlink(&dir, root.join("up")).unwrap();
            assert!(
                change(
                    &root,
                    "write_file",
                    json!({"path": "link.txt", "content": "x"})
                )
                .is_err()
            );
            let refused = change(
                &root,
                "create_file",
                json!({"path": "up/new.txt", "content": "x"}),
            )
            .unwrap_err();
            assert_eq!(refused, "up/new.txt is outside the open folder.");
            assert!(!dir.join("new.txt").exists());
            // A link inside to a file inside is written through, and stays
            // a link.
            std::os::unix::fs::symlink(root.join("README.md"), root.join("readme-link")).unwrap();
            change(
                &root,
                "write_file",
                json!({"path": "readme-link", "content": "through"}),
            )
            .unwrap();
            assert_eq!(
                fs::read_to_string(root.join("README.md")).unwrap(),
                "through"
            );
            assert!(
                fs::symlink_metadata(root.join("readme-link"))
                    .unwrap()
                    .file_type()
                    .is_symlink()
            );
        }
        assert_eq!(fs::read_to_string(&outside).unwrap(), "outside");
    }

    #[test]
    fn a_change_to_what_may_hold_secrets_is_asked_as_one() {
        let dir = project("secret-writes");
        let root = dir.join("project");
        fs::write(root.join(".env"), "KEY=1\n").unwrap();
        let asks =
            |name: &str, arguments: Value| prepare(&root, name, &arguments, true).unwrap().asks();
        assert_eq!(
            asks("write_file", json!({"path": ".env", "content": "KEY=2"})),
            Asks::Secret
        );
        assert_eq!(
            asks(
                "edit_file",
                json!({"path": ".env", "old_text": "1", "new_text": "2"})
            ),
            Asks::Secret
        );
        assert_eq!(
            asks(
                "create_file",
                json!({"path": "keys/server.pem", "content": "x"})
            ),
            Asks::Secret
        );
        // A look is asked once for the folder.
        assert_eq!(
            asks("read_file", json!({"path": "README.md"})),
            Asks::Folder
        );
    }
}
