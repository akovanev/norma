//! What a model with no tools of its own is given to look at the open
//! folder with: listing a folder, reading a file, looking for some text.
//! Nothing here changes anything, and nothing outside the folder is
//! reached: a path is followed through its links first, and refused if it
//! ends up elsewhere. Blocking.

use std::{
    fs,
    path::{Path, PathBuf},
};

use serde_json::{Value, json};

use crate::file_list;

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

/// The tools, as a model is told of them (`tools` of Ollama's chat).
pub(crate) fn offered() -> Value {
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
    json!([
        tool(
            "list_folder",
            "List the files and folders in a folder of the user's project. \
             Folders end with a slash.",
            json!({"path": path("The folder, from the project's folder on. Leave out for the project's folder itself.")}),
            &[],
        ),
        tool(
            "read_file",
            "Read a text file of the user's project.",
            json!({"path": path("The file, from the project's folder on.")}),
            &["path"],
        ),
        tool(
            "search_text",
            "Find the lines that contain some text, whatever its capitals, \
             in the files of the user's project.",
            json!({
                "pattern": {"type": "string", "description": "The text to look for, as it is: not a regular expression."},
                "path": path("A file or folder to look in, from the project's folder on. Leave out for all of the project."),
            }),
            &["pattern"],
        ),
    ])
}

/// What a call does.
#[derive(Debug, PartialEq, Eq)]
enum Kind {
    List,
    Read,
    Search(String),
}

/// A use of one of the tools that may be made: where it reaches is known
/// and is inside the folder.
#[derive(Debug)]
pub(crate) struct Call {
    kind: Kind,
    /// What it works on, with every link followed.
    target: PathBuf,
    /// The folder, with every link followed.
    root: PathBuf,
    /// What the tool is called where it is shown.
    pub(crate) title: &'static str,
    /// What it was given, as it is shown: the path in full.
    pub(crate) shown: Value,
}

/// The use of the tool `name` with `arguments` in `folder`, or why it
/// can't be made.
pub(crate) fn prepare(folder: &Path, name: &str, arguments: &Value) -> Result<Call, String> {
    let text = |field: &str| arguments.get(field).and_then(Value::as_str);
    let (kind, title) = match name {
        "list_folder" => (Kind::List, "List"),
        "read_file" => (Kind::Read, "Read"),
        "search_text" => {
            let pattern = text("pattern").unwrap_or("");
            if pattern.is_empty() {
                return Err("No text to look for was given.".to_string());
            }
            (Kind::Search(pattern.to_string()), "Search")
        }
        _ => return Err(format!("There is no tool called {name}.")),
    };
    let given = text("path").unwrap_or("");
    if kind == Kind::Read && given.is_empty() {
        return Err("No file was named.".to_string());
    }
    let root = folder
        .canonicalize()
        .map_err(|_| "The folder is no longer there.".to_string())?;
    let target = root
        .join(given)
        .canonicalize()
        .map_err(|_| format!("There is no {given} in the folder."))?;
    let Ok(inside) = target.strip_prefix(&root) else {
        return Err(format!("{given} is outside the open folder."));
    };
    // In full, and as the folder is named where it is open.
    let path = if inside.as_os_str().is_empty() {
        folder.to_path_buf()
    } else {
        folder.join(inside)
    };
    let path = path.to_string_lossy().into_owned();
    let shown = match &kind {
        Kind::Search(pattern) => json!({"pattern": pattern, "path": path}),
        _ => json!({"path": path}),
    };
    Ok(Call {
        kind,
        target,
        root,
        title,
        shown,
    })
}

impl Call {
    /// Does it: what the model is answered, or what went wrong.
    pub(crate) fn run(&self) -> Result<String, String> {
        match &self.kind {
            Kind::List => list(&self.target),
            Kind::Read => read(&self.target),
            Kind::Search(pattern) => Ok(search(&self.root, &self.target, pattern)),
        }
    }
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

fn read(file: &Path) -> Result<String, String> {
    let mut text = text_of(file)?;
    if text.len() > MOST_READ {
        let whole = text.len();
        let mut end = MOST_READ;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
        text.push_str(&format!("\n… (the first {end} of {whole} bytes)"));
    }
    Ok(text)
}

/// The lines with `pattern` in them in `within`, a file or a folder,
/// each named from `root` on.
fn search(root: &Path, within: &Path, pattern: &str) -> String {
    let files = if within.is_dir() {
        file_list::list(&[within.to_path_buf()])
            .into_iter()
            .map(|listed| listed.path)
            .collect()
    } else {
        vec![within.to_path_buf()]
    };
    let pattern = pattern.to_lowercase();
    let mut found = Vec::new();
    'files: for file in files {
        let Ok(text) = text_of(&file) else {
            continue;
        };
        let name = file
            .strip_prefix(root)
            .unwrap_or(&file)
            .to_string_lossy()
            .replace('\\', "/");
        for (number, line) in text.lines().enumerate() {
            if !line.to_lowercase().contains(&pattern) {
                continue;
            }
            if found.len() == MOST_FOUND {
                found.push("… and more".to_string());
                break 'files;
            }
            let line = line.trim();
            let shown: String = line.chars().take(LONGEST_LINE).collect();
            let cut = if shown.len() < line.len() { "…" } else { "" };
            found.push(format!("{name}:{}: {shown}{cut}", number + 1));
        }
    }
    if found.is_empty() {
        return "Nothing was found.".to_string();
    }
    found.join("\n")
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A folder with a project in it, and a file beside the project.
    pub(crate) fn project(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("orion-files-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let root = dir.join("project");
        fs::create_dir_all(root.join("src")).unwrap();
        fs::create_dir_all(root.join(".git")).unwrap();
        fs::write(root.join("README.md"), "# Orion\nA small édítor.\n").unwrap();
        fs::write(root.join("src/main.rs"), "fn main() {\n    orion();\n}\n").unwrap();
        fs::write(root.join(".git/config"), "orion\n").unwrap();
        fs::write(root.join("logo.png"), [0xff, 0xd8, 0x00]).unwrap();
        fs::write(dir.join("secret.txt"), "outside").unwrap();
        dir
    }

    fn run(folder: &Path, name: &str, arguments: Value) -> Result<String, String> {
        prepare(folder, name, &arguments)?.run()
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
            "# Orion\nA small édítor.\n"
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
        let call = prepare(&root, "read_file", &json!({"path": "src/../README.md"})).unwrap();
        assert_eq!(call.title, "Read");
        assert_eq!(
            call.shown,
            json!({"path": root.join("README.md").to_string_lossy()})
        );
        let call = prepare(&root, "search_text", &json!({"pattern": "x"})).unwrap();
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
            assert!(
                !run(&root, "search_text", json!({"pattern": "outside"}))
                    .unwrap()
                    .contains("secret")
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

    #[test]
    fn lines_are_found_whatever_their_capitals() {
        let dir = project("search");
        let root = dir.join("project");
        // Not in `.git`, nor in what is not text.
        assert_eq!(
            run(&root, "search_text", json!({"pattern": "ORION"})).unwrap(),
            "README.md:1: # Orion\nsrc/main.rs:2: orion();"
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
    fn a_long_file_is_cut_between_characters() {
        let dir = project("long");
        let root = dir.join("project");
        fs::write(root.join("long.txt"), "é".repeat(MOST_READ)).unwrap();
        let read = run(&root, "read_file", json!({"path": "long.txt"})).unwrap();
        assert!(read.ends_with(&format!(
            "\n… (the first {MOST_READ} of {} bytes)",
            MOST_READ * 2
        )));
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
}
