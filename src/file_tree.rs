//! Folder tree model. Knows nothing about the UI.
//!
//! The tree is stored as the flat list of rows that are currently visible,
//! in display order. Expanding a folder inserts its children after it and
//! collapsing removes them, so memory is proportional to what is on screen
//! rather than to the size of the folder on disk. Directories are only read
//! when they are expanded.
//!
//! Reading the disk is left to the caller: [`FileTree::toggle`] and
//! [`FileTree::set_children`] return the directories that need reading, the
//! caller runs [`read_dir`] for each of them off the UI thread and hands the
//! result back to [`FileTree::set_children`].

use std::{
    collections::HashSet,
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
};

/// Names that are never shown, as in most editors.
const HIDDEN: &[&str] = &[".git", ".DS_Store", "Thumbs.db"];

/// One entry of a directory, as returned by [`read_dir`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirEntry {
    pub name: Arc<str>,
    pub is_dir: bool,
}

/// Reads one directory level: folders first, then files, each sorted by name
/// ignoring case. Blocking; call it from a background thread.
pub fn read_dir(path: &Path) -> io::Result<Vec<DirEntry>> {
    let mut entries = Vec::new();
    for entry in fs::read_dir(path)? {
        // An entry that vanished mid-listing is not worth failing the folder.
        let Ok(entry) = entry else { continue };
        let name = entry.file_name().to_string_lossy().into_owned();
        if HIDDEN.contains(&name.as_str()) {
            continue;
        }
        let is_dir = match entry.file_type() {
            // Follow symlinks so a link to a folder can be expanded.
            Ok(file_type) if file_type.is_symlink() => {
                fs::metadata(entry.path()).is_ok_and(|target| target.is_dir())
            }
            Ok(file_type) => file_type.is_dir(),
            Err(_) => false,
        };
        entries.push(DirEntry {
            name: name.into(),
            is_dir,
        });
    }
    sort_entries(&mut entries);
    Ok(entries)
}

fn sort_entries(entries: &mut [DirEntry]) {
    // The name itself breaks ties between names that differ only by case,
    // which would otherwise keep whatever order the disk returned.
    entries
        .sort_by_cached_key(|entry| (!entry.is_dir, entry.name.to_lowercase(), entry.name.clone()));
}

/// A visible row of the tree.
#[derive(Debug, Clone)]
pub struct Row {
    pub path: PathBuf,
    pub name: Arc<str>,
    /// Nesting level; the children of the opened folder are at depth 0.
    pub depth: usize,
    pub is_dir: bool,
    pub expanded: bool,
    /// The folder could not be read (for example, permission denied).
    pub unreadable: bool,
}

pub struct FileTree {
    root: PathBuf,
    rows: Vec<Row>,
    /// Folders the user has expanded. Kept when an ancestor is collapsed, so
    /// reopening the ancestor restores what was open underneath it.
    expanded: HashSet<PathBuf>,
}

impl FileTree {
    /// An empty tree for `root`. The caller must read `root` and pass the
    /// result to [`FileTree::set_children`] to fill it.
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            rows: Vec::new(),
            expanded: HashSet::new(),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// Expands or collapses the folder at `index`. Returns the directory to
    /// read when the folder was expanded.
    pub fn toggle(&mut self, index: usize) -> Option<PathBuf> {
        let row = self.rows.get_mut(index)?;
        if !row.is_dir {
            return None;
        }
        if row.expanded {
            row.expanded = false;
            let path = row.path.clone();
            self.expanded.remove(&path);
            self.remove_children(index);
            None
        } else {
            row.expanded = true;
            row.unreadable = false;
            self.expanded.insert(row.path.clone());
            Some(row.path.clone())
        }
    }

    /// Stores the result of reading `dir`. Returns the sub-folders that were
    /// expanded before and so need reading too.
    pub fn set_children(&mut self, dir: &Path, result: io::Result<Vec<DirEntry>>) -> Vec<PathBuf> {
        let (insert_at, depth) = if dir == self.root {
            self.rows.clear();
            (0, 0)
        } else {
            // The folder may have been collapsed or scrolled out of the tree
            // while it was being read.
            let Some(index) = self.rows.iter().position(|row| row.path == dir) else {
                return Vec::new();
            };
            if !self.rows[index].expanded {
                return Vec::new();
            }
            self.remove_children(index);
            (index + 1, self.rows[index].depth + 1)
        };

        let entries = match result {
            Ok(entries) => entries,
            Err(_) => {
                if insert_at > 0 {
                    let row = &mut self.rows[insert_at - 1];
                    row.expanded = false;
                    row.unreadable = true;
                    self.expanded.remove(dir);
                }
                return Vec::new();
            }
        };

        let mut to_read = Vec::new();
        let children: Vec<Row> = entries
            .into_iter()
            .map(|entry| {
                let path = dir.join(&*entry.name);
                let expanded = entry.is_dir && self.expanded.contains(&path);
                if expanded {
                    to_read.push(path.clone());
                }
                Row {
                    path,
                    name: entry.name,
                    depth,
                    is_dir: entry.is_dir,
                    expanded,
                    unreadable: false,
                }
            })
            .collect();
        self.rows.splice(insert_at..insert_at, children);
        to_read
    }

    /// Removes the rows nested under the row at `index`.
    fn remove_children(&mut self, index: usize) {
        let depth = self.rows[index].depth;
        let end = self.rows[index + 1..]
            .iter()
            .position(|row| row.depth <= depth)
            .map_or(self.rows.len(), |offset| index + 1 + offset);
        self.rows.drain(index + 1..end);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> DirEntry {
        DirEntry {
            name: name.into(),
            is_dir: true,
        }
    }

    fn file(name: &str) -> DirEntry {
        DirEntry {
            name: name.into(),
            is_dir: false,
        }
    }

    /// Renders the tree as indented names, with `/` after folders.
    fn dump(tree: &FileTree) -> String {
        tree.rows()
            .iter()
            .map(|row| {
                let suffix = if row.is_dir { "/" } else { "" };
                format!("{}{}{}", "  ".repeat(row.depth), row.name, suffix)
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn sample() -> FileTree {
        let mut tree = FileTree::new("/p".into());
        tree.set_children(
            Path::new("/p"),
            Ok(vec![dir("src"), dir("tests"), file("Cargo.toml")]),
        );
        tree
    }

    #[test]
    fn sorts_folders_first_ignoring_case() {
        let mut entries = vec![
            file("b.txt"),
            dir("Zeta"),
            file("A.txt"),
            dir("alpha"),
            file("a.txt"),
        ];
        sort_entries(&mut entries);
        let names: Vec<&str> = entries.iter().map(|entry| &*entry.name).collect();
        assert_eq!(names, ["alpha", "Zeta", "A.txt", "a.txt", "b.txt"]);
    }

    #[test]
    fn expand_inserts_children_and_collapse_removes_them() {
        let mut tree = sample();
        assert_eq!(tree.toggle(0), Some(PathBuf::from("/p/src")));
        tree.set_children(Path::new("/p/src"), Ok(vec![dir("ui"), file("main.rs")]));
        assert_eq!(dump(&tree), "src/\n  ui/\n  main.rs\ntests/\nCargo.toml");

        assert_eq!(tree.toggle(0), None);
        assert_eq!(dump(&tree), "src/\ntests/\nCargo.toml");
    }

    #[test]
    fn toggling_a_file_does_nothing() {
        let mut tree = sample();
        assert_eq!(tree.toggle(2), None);
        assert_eq!(tree.toggle(99), None);
        assert_eq!(dump(&tree), "src/\ntests/\nCargo.toml");
    }

    #[test]
    fn reopening_a_folder_restores_expanded_subfolders() {
        let mut tree = sample();
        tree.toggle(0);
        tree.set_children(Path::new("/p/src"), Ok(vec![dir("ui"), file("main.rs")]));
        tree.toggle(1);
        tree.set_children(Path::new("/p/src/ui"), Ok(vec![file("tree.rs")]));
        tree.toggle(0);
        assert_eq!(dump(&tree), "src/\ntests/\nCargo.toml");

        tree.toggle(0);
        let to_read = tree.set_children(Path::new("/p/src"), Ok(vec![dir("ui"), file("main.rs")]));
        assert_eq!(to_read, [PathBuf::from("/p/src/ui")]);
        tree.set_children(Path::new("/p/src/ui"), Ok(vec![file("tree.rs")]));
        assert_eq!(
            dump(&tree),
            "src/\n  ui/\n    tree.rs\n  main.rs\ntests/\nCargo.toml"
        );
    }

    #[test]
    fn result_for_a_collapsed_folder_is_ignored() {
        let mut tree = sample();
        tree.toggle(0);
        tree.toggle(0);
        tree.set_children(Path::new("/p/src"), Ok(vec![file("main.rs")]));
        assert_eq!(dump(&tree), "src/\ntests/\nCargo.toml");
    }

    #[test]
    fn a_second_result_replaces_the_first() {
        let mut tree = sample();
        tree.toggle(0);
        tree.set_children(Path::new("/p/src"), Ok(vec![file("old.rs")]));
        tree.set_children(Path::new("/p/src"), Ok(vec![file("new.rs")]));
        assert_eq!(dump(&tree), "src/\n  new.rs\ntests/\nCargo.toml");
    }

    #[test]
    fn unreadable_folder_collapses_and_is_marked() {
        let mut tree = sample();
        tree.toggle(1);
        tree.set_children(
            Path::new("/p/tests"),
            Err(io::Error::from(io::ErrorKind::PermissionDenied)),
        );
        let row = &tree.rows()[1];
        assert!(row.unreadable && !row.expanded);
        assert_eq!(dump(&tree), "src/\ntests/\nCargo.toml");
    }

    #[test]
    fn read_dir_lists_one_level_and_hides_git() {
        let root = std::env::temp_dir().join(format!("orion-test-{}", std::process::id()));
        fs::create_dir_all(root.join("sub/deep")).unwrap();
        fs::create_dir_all(root.join(".git")).unwrap();
        fs::write(root.join("b.txt"), "").unwrap();
        fs::write(root.join("A.txt"), "").unwrap();

        let entries = read_dir(&root).unwrap();
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(entries, [dir("sub"), file("A.txt"), file("b.txt")]);
    }
}
