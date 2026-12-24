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
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
};

use crate::file_icon::FileIcon;

/// Names that are never shown, as in most editors.
const HIDDEN: &[&str] = &[".git", ".DS_Store", "Thumbs.db"];

/// One entry of a directory, as returned by [`read_dir`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirEntry {
    /// The name as it is shown. A name that is not valid UTF-8 has "�"
    /// for what is not.
    pub name: Arc<str>,
    /// The name as it is on disk, which paths are made of.
    pub file_name: OsString,
    pub is_dir: bool,
}

/// Reads one directory level: folders first, then files, each sorted by name
/// ignoring case. Blocking; call it from a background thread.
pub fn read_dir(path: &Path) -> io::Result<Vec<DirEntry>> {
    let mut entries = Vec::new();
    for entry in fs::read_dir(path)? {
        // An entry that vanished mid-listing is not worth failing the folder.
        let Ok(entry) = entry else { continue };
        let file_name = entry.file_name();
        let name = file_name.to_string_lossy().into_owned();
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
            file_name,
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
    /// The root folder this row belongs to.
    pub root: RootId,
    /// Nesting level; root folders are at depth 0.
    pub depth: usize,
    pub is_dir: bool,
    pub expanded: bool,
    /// The folder could not be read (it is missing, or permission is denied).
    pub unreadable: bool,
    /// The icon drawn beside the name, worked out once when the row is
    /// listed rather than each time it is drawn.
    pub icon: FileIcon,
}

/// Identifies a root folder for as long as the tree exists. Unlike its
/// position in the list, it does not change when another root is removed and
/// is never given to a different folder, so a directory listing that arrives
/// late cannot end up under the wrong root.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RootId(u64);

/// A directory that needs reading, for the root folder it was reached from.
/// Pass the result to [`FileTree::set_children`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToRead {
    pub root: RootId,
    pub dir: PathBuf,
}

/// The tree of one or more root folders.
///
/// A folder can be reachable from two roots when one root is inside another.
/// Everything is therefore tracked per root, so the two copies expand and
/// collapse independently.
#[derive(Default)]
pub struct FileTree {
    /// The root folders, in the order they are shown.
    roots: Vec<PathBuf>,
    /// The id of each of `roots`.
    root_ids: Vec<RootId>,
    next_root_id: u64,
    rows: Vec<Row>,
    /// Folders the user has expanded. Kept when an ancestor is collapsed, so
    /// reopening the ancestor restores what was open underneath it.
    expanded: HashSet<(RootId, PathBuf)>,
}

impl FileTree {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn roots(&self) -> &[PathBuf] {
        &self.roots
    }

    /// The id of the root folder `path`, if it is one.
    pub fn root_of(&self, path: &Path) -> Option<RootId> {
        let index = self.roots.iter().position(|root| root == path)?;
        self.root_ids.get(index).copied()
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// Adds `path` as a root folder, shown expanded among the others in
    /// the order of their names (capitals aside, then the whole path).
    /// Returns what to read to fill it, or `None` if it is a root already.
    pub fn add_root(&mut self, path: PathBuf) -> Option<ToRead> {
        if self.roots.contains(&path) {
            return None;
        }
        let root = RootId(self.next_root_id);
        self.next_root_id += 1;
        let key = root_order(&path);
        let index = self
            .roots
            .iter()
            .position(|other| root_order(other) > key)
            .unwrap_or(self.roots.len());
        // The rows of a root lie together, its own first.
        let at = match self.root_ids.get(index) {
            Some(next) => self
                .rows
                .iter()
                .position(|row| row.root == *next)
                .unwrap_or(self.rows.len()),
            None => self.rows.len(),
        };
        // A drive or `/` has no last component; show the whole path then.
        let name = path.file_name().unwrap_or(path.as_os_str());
        self.rows.insert(
            at,
            Row {
                name: name.to_string_lossy().into(),
                path: path.clone(),
                root,
                depth: 0,
                is_dir: true,
                expanded: true,
                unreadable: false,
                icon: FileIcon::Folder,
            },
        );
        self.expanded.insert((root, path.clone()));
        self.roots.insert(index, path.clone());
        self.root_ids.insert(index, root);
        Some(ToRead { root, dir: path })
    }

    /// Takes a root folder, and everything shown under it, out of the tree.
    pub fn remove_root(&mut self, root: RootId) {
        let Some(index) = self.root_ids.iter().position(|id| *id == root) else {
            return;
        };
        self.roots.remove(index);
        self.root_ids.remove(index);
        self.rows.retain(|row| row.root != root);
        self.expanded.retain(|(id, _)| *id != root);
    }

    /// What to read to bring every shown copy of the folder `dir` up to
    /// date, after something in it was created, renamed or deleted.
    pub fn refresh(&self, dir: &Path) -> Vec<ToRead> {
        self.rows
            .iter()
            .filter(|row| row.is_dir && row.expanded && row.path == dir)
            .map(|row| ToRead {
                root: row.root,
                dir: row.path.clone(),
            })
            .collect()
    }

    /// What to read to bring the whole tree up to date: every folder that
    /// is shown open.
    pub fn refresh_all(&self) -> Vec<ToRead> {
        self.rows
            .iter()
            .filter(|row| row.is_dir && row.expanded)
            .map(|row| ToRead {
                root: row.root,
                dir: row.path.clone(),
            })
            .collect()
    }

    /// Whether the folder that `read` is for is shown open with exactly
    /// `entries` in it, so that there is nothing to change.
    pub fn shows(&self, read: &ToRead, entries: &[DirEntry]) -> bool {
        let Some(index) = self
            .rows
            .iter()
            .position(|row| row.root == read.root && row.path == read.dir)
        else {
            return false;
        };
        let folder = &self.rows[index];
        if !folder.expanded {
            return false;
        }
        // Its own entries, not what is in the folders among them.
        let depth = folder.depth + 1;
        let shown = self.rows[index + 1..]
            .iter()
            .take_while(|row| row.depth >= depth)
            .filter(|row| row.depth == depth);
        shown
            .map(|row| (&row.name, row.is_dir))
            .eq(entries.iter().map(|entry| (&entry.name, entry.is_dir)))
    }

    /// Expands the folder `dir` under `root` if it is shown collapsed.
    /// Returns what to read to fill it.
    pub fn expand(&mut self, root: RootId, dir: &Path) -> Option<ToRead> {
        let index = self
            .rows
            .iter()
            .position(|row| row.root == root && row.path == dir)?;
        if self.rows[index].expanded {
            return None;
        }
        self.toggle(index)
    }

    /// Opens every folder that `path` is inside, so that its row is shown
    /// once they have been read. Returns the root it is under, and what to
    /// read; `None` if it is in none of the roots. Under a root that is
    /// inside another, it is shown in the inner one.
    pub fn reveal(&mut self, path: &Path) -> Option<(RootId, Vec<ToRead>)> {
        let index = (0..self.roots.len())
            .filter(|index| path.starts_with(&self.roots[*index]) && path != self.roots[*index])
            .max_by_key(|index| self.roots[*index].as_os_str().len())?;
        let root = self.root_ids[index];
        let root_path = self.roots[index].clone();
        // The folders it is in, outermost first.
        let mut folders: Vec<&Path> = path
            .ancestors()
            .skip(1)
            .take_while(|folder| folder.starts_with(&root_path))
            .collect();
        folders.reverse();

        let mut to_read = Vec::new();
        for folder in folders {
            let row = self
                .rows
                .iter()
                .position(|row| row.root == root && row.path == folder);
            match row {
                Some(index) if !self.rows[index].expanded => to_read.extend(self.toggle(index)),
                Some(_) => {}
                // Not listed yet: it is opened when the folder it is in
                // has been read.
                None => {
                    self.expanded.insert((root, folder.to_path_buf()));
                }
            }
        }
        Some((root, to_read))
    }

    /// As [`reveal`](Self::reveal) for the folder at `path`, which is
    /// opened too. A root folder is one as well.
    pub fn reveal_folder(&mut self, path: &Path) -> Option<(RootId, Vec<ToRead>)> {
        let (root, mut to_read) = match self.roots.iter().position(|root| root == path) {
            Some(index) => (self.root_ids[index], Vec::new()),
            None => self.reveal(path)?,
        };
        let row = self
            .rows
            .iter()
            .position(|row| row.root == root && row.path == path);
        match row {
            Some(index) if !self.rows[index].expanded => to_read.extend(self.toggle(index)),
            Some(_) => {}
            None => {
                self.expanded.insert((root, path.to_path_buf()));
            }
        }
        Some((root, to_read))
    }

    /// Expands or collapses the folder at `index`. Returns the directory to
    /// read when the folder was expanded.
    pub fn toggle(&mut self, index: usize) -> Option<ToRead> {
        let row = self.rows.get_mut(index)?;
        if !row.is_dir {
            return None;
        }
        let key = (row.root, row.path.clone());
        if row.expanded {
            row.expanded = false;
            self.expanded.remove(&key);
            self.remove_children(index);
            None
        } else {
            row.expanded = true;
            row.unreadable = false;
            let (root, dir) = key.clone();
            self.expanded.insert(key);
            Some(ToRead { root, dir })
        }
    }

    /// Stores the result of reading a directory. Returns the sub-folders that
    /// were expanded before and so need reading too.
    pub fn set_children(
        &mut self,
        read: &ToRead,
        result: io::Result<Vec<DirEntry>>,
    ) -> Vec<ToRead> {
        let ToRead { root, dir } = read;
        // The folder may have been collapsed, or have gone from the tree,
        // while it was being read.
        let Some(index) = self
            .rows
            .iter()
            .position(|row| row.root == *root && row.path == *dir)
        else {
            return Vec::new();
        };
        if !self.rows[index].expanded {
            return Vec::new();
        }
        self.remove_children(index);

        let entries = match result {
            Ok(entries) => entries,
            Err(_) => {
                let row = &mut self.rows[index];
                row.expanded = false;
                row.unreadable = true;
                self.expanded.remove(&(*root, dir.clone()));
                return Vec::new();
            }
        };

        let depth = self.rows[index].depth + 1;
        let mut to_read = Vec::new();
        let children: Vec<Row> = entries
            .into_iter()
            .map(|entry| {
                let path = dir.join(&entry.file_name);
                let expanded = entry.is_dir && self.expanded.contains(&(*root, path.clone()));
                if expanded {
                    to_read.push(ToRead {
                        root: *root,
                        dir: path.clone(),
                    });
                }
                Row {
                    path,
                    icon: FileIcon::of(&entry.name, entry.is_dir),
                    name: entry.name,
                    root: *root,
                    depth,
                    is_dir: entry.is_dir,
                    expanded,
                    unreadable: false,
                }
            })
            .collect();
        self.rows.splice(index + 1..index + 1, children);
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

/// What root folders are ordered by: the name as shown, capitals aside,
/// then the whole path, so that two of one name keep an order.
pub(crate) fn root_order(path: &Path) -> (String, &Path) {
    let name = path.file_name().unwrap_or(path.as_os_str());
    (name.to_string_lossy().to_lowercase(), path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> DirEntry {
        DirEntry {
            name: name.into(),
            file_name: name.into(),
            is_dir: true,
        }
    }

    fn file(name: &str) -> DirEntry {
        DirEntry {
            name: name.into(),
            file_name: name.into(),
            is_dir: false,
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_name_that_is_not_utf8_leads_to_its_own_file() {
        use std::os::unix::ffi::OsStrExt;
        // "café" in Latin-1, as some file systems may hold it.
        let on_disk = std::ffi::OsStr::from_bytes(b"caf\xe9.txt");
        let entry = DirEntry {
            name: on_disk.to_string_lossy().into(),
            file_name: on_disk.into(),
            is_dir: false,
        };
        let mut tree = FileTree::new();
        let read = tree.add_root(PathBuf::from("/root")).unwrap();
        tree.set_children(&read, Ok(vec![entry]));
        let row = &tree.rows()[1];

        assert_eq!(&*row.name, "caf\u{FFFD}.txt");
        assert_eq!(row.path, Path::new("/root").join(on_disk));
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

    /// The read of `dir` for the root that was added `nth` (0-based).
    fn read(nth: u64, dir: &str) -> ToRead {
        ToRead {
            root: RootId(nth),
            dir: dir.into(),
        }
    }

    /// A tree with the single root `/p`, already listed.
    fn sample() -> FileTree {
        let mut tree = FileTree::new();
        let root = tree.add_root("/p".into()).unwrap();
        assert_eq!(root, read(0, "/p"));
        tree.set_children(
            &root,
            Ok(vec![dir("src"), dir("tests"), file("Cargo.toml")]),
        );
        tree
    }

    const SAMPLE: &str = "p/\n  src/\n  tests/\n  Cargo.toml";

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
    fn a_root_is_shown_expanded_with_its_entries() {
        assert_eq!(dump(&sample()), SAMPLE);
    }

    #[test]
    fn expand_inserts_children_and_collapse_removes_them() {
        let mut tree = sample();
        assert_eq!(tree.toggle(1), Some(read(0, "/p/src")));
        tree.set_children(&read(0, "/p/src"), Ok(vec![dir("ui"), file("main.rs")]));
        assert_eq!(
            dump(&tree),
            "p/\n  src/\n    ui/\n    main.rs\n  tests/\n  Cargo.toml"
        );

        assert_eq!(tree.toggle(1), None);
        assert_eq!(dump(&tree), SAMPLE);
    }

    #[test]
    fn a_root_can_be_collapsed_and_reopened() {
        let mut tree = sample();
        assert_eq!(tree.toggle(0), None);
        assert_eq!(dump(&tree), "p/");
        assert_eq!(tree.toggle(0), Some(read(0, "/p")));
    }

    #[test]
    fn toggling_a_file_does_nothing() {
        let mut tree = sample();
        assert_eq!(tree.toggle(3), None);
        assert_eq!(tree.toggle(99), None);
        assert_eq!(dump(&tree), SAMPLE);
    }

    #[test]
    fn reopening_a_folder_restores_expanded_subfolders() {
        let mut tree = sample();
        tree.toggle(1);
        tree.set_children(&read(0, "/p/src"), Ok(vec![dir("ui"), file("main.rs")]));
        tree.toggle(2);
        tree.set_children(&read(0, "/p/src/ui"), Ok(vec![file("tree.rs")]));
        tree.toggle(1);
        assert_eq!(dump(&tree), SAMPLE);

        tree.toggle(1);
        let to_read = tree.set_children(&read(0, "/p/src"), Ok(vec![dir("ui"), file("main.rs")]));
        assert_eq!(to_read, [read(0, "/p/src/ui")]);
        tree.set_children(&read(0, "/p/src/ui"), Ok(vec![file("tree.rs")]));
        assert_eq!(
            dump(&tree),
            "p/\n  src/\n    ui/\n      tree.rs\n    main.rs\n  tests/\n  Cargo.toml"
        );
    }

    #[test]
    fn result_for_a_collapsed_folder_is_ignored() {
        let mut tree = sample();
        tree.toggle(1);
        tree.toggle(1);
        tree.set_children(&read(0, "/p/src"), Ok(vec![file("main.rs")]));
        assert_eq!(dump(&tree), SAMPLE);
    }

    #[test]
    fn a_second_result_replaces_the_first() {
        let mut tree = sample();
        tree.toggle(1);
        tree.set_children(&read(0, "/p/src"), Ok(vec![file("old.rs")]));
        tree.set_children(&read(0, "/p/src"), Ok(vec![file("new.rs")]));
        assert_eq!(
            dump(&tree),
            "p/\n  src/\n    new.rs\n  tests/\n  Cargo.toml"
        );
    }

    #[test]
    fn unreadable_folder_collapses_and_is_marked() {
        let mut tree = sample();
        tree.toggle(2);
        tree.set_children(
            &read(0, "/p/tests"),
            Err(io::Error::from(io::ErrorKind::PermissionDenied)),
        );
        let row = &tree.rows()[2];
        assert!(row.unreadable && !row.expanded);
        assert_eq!(dump(&tree), SAMPLE);
    }

    #[test]
    fn a_missing_root_stays_in_the_tree_marked_unreadable() {
        let mut tree = sample();
        let gone = tree.add_root("/gone".into()).unwrap();
        tree.set_children(&gone, Err(io::Error::from(io::ErrorKind::NotFound)));
        assert_eq!(tree.roots(), [PathBuf::from("/gone"), PathBuf::from("/p")]);
        let row = tree.rows().first().unwrap();
        assert!(row.unreadable && !row.expanded);
        assert_eq!(dump(&tree), format!("gone/\n{SAMPLE}"));
    }

    #[test]
    fn roots_are_listed_in_the_order_added_without_duplicates() {
        let mut tree = sample();
        let other = tree.add_root("/q".into()).unwrap();
        assert_eq!(other, read(1, "/q"));
        assert_eq!(tree.add_root("/p".into()), None);
        tree.set_children(&other, Ok(vec![file("notes.txt")]));
        assert_eq!(dump(&tree), format!("{SAMPLE}\nq/\n  notes.txt"));
    }

    /// A tree with the roots `/a`, `/b` and `/c`, each holding one file.
    fn three_roots() -> FileTree {
        let mut tree = FileTree::new();
        for (path, name) in [("/a", "a.txt"), ("/b", "b.txt"), ("/c", "c.txt")] {
            let root = tree.add_root(path.into()).unwrap();
            tree.set_children(&root, Ok(vec![file(name)]));
        }
        tree
    }

    #[test]
    fn removing_a_root_takes_its_rows_and_leaves_the_others() {
        let mut tree = three_roots();
        tree.remove_root(RootId(1));
        assert_eq!(tree.roots(), [PathBuf::from("/a"), PathBuf::from("/c")]);
        assert_eq!(dump(&tree), "a/\n  a.txt\nc/\n  c.txt");

        // The roots after it still take their listings.
        tree.set_children(&read(2, "/c"), Ok(vec![file("new.txt")]));
        assert_eq!(dump(&tree), "a/\n  a.txt\nc/\n  new.txt");
    }

    #[test]
    fn a_listing_for_a_removed_root_is_dropped() {
        let mut tree = three_roots();
        tree.remove_root(RootId(1));
        assert!(
            tree.set_children(&read(1, "/b"), Ok(vec![dir("late")]))
                .is_empty()
        );
        assert_eq!(dump(&tree), "a/\n  a.txt\nc/\n  c.txt");
    }

    #[test]
    fn a_removed_root_can_be_added_again_as_a_new_root() {
        let mut tree = three_roots();
        tree.remove_root(RootId(1));
        let again = tree.add_root("/b".into()).unwrap();
        assert_eq!(again, read(3, "/b"));
        // A listing requested before the removal does not fill the new one.
        tree.set_children(&read(1, "/b"), Ok(vec![file("stale.txt")]));
        tree.set_children(&again, Ok(vec![file("fresh.txt")]));
        assert_eq!(dump(&tree), "a/\n  a.txt\nb/\n  fresh.txt\nc/\n  c.txt");
    }

    #[test]
    fn removing_a_root_keeps_the_same_folder_under_another_root() {
        let mut tree = sample();
        let inner = tree.add_root("/p/src".into()).unwrap();
        tree.set_children(&inner, Ok(vec![file("main.rs")]));
        tree.toggle(1);
        tree.set_children(&read(0, "/p/src"), Ok(vec![file("main.rs")]));

        tree.remove_root(inner.root);
        assert_eq!(
            dump(&tree),
            "p/\n  src/\n    main.rs\n  tests/\n  Cargo.toml"
        );
        tree.remove_root(RootId(0));
        assert_eq!(dump(&tree), "");
        assert!(tree.roots().is_empty());
    }

    #[test]
    fn refresh_names_every_shown_copy_of_a_folder() {
        let mut tree = sample();
        let inner = tree.add_root("/p/src".into()).unwrap();
        tree.set_children(&inner, Ok(vec![]));
        // Collapsed inside `/p`: only the root copy needs reading.
        assert_eq!(tree.refresh(Path::new("/p/src")), [read(1, "/p/src")]);
        tree.toggle(1);
        assert_eq!(
            tree.refresh(Path::new("/p/src")),
            [read(0, "/p/src"), read(1, "/p/src")]
        );
        assert_eq!(tree.refresh(Path::new("/elsewhere")), []);
    }

    #[test]
    fn a_listing_that_changes_nothing_is_told_apart() {
        let mut tree = sample();
        let root = read(0, "/p");
        let listed = [dir("src"), dir("tests"), file("Cargo.toml")];
        assert!(tree.shows(&root, &listed));
        assert!(!tree.shows(&root, &listed[..2]));
        assert!(!tree.shows(&root, &[dir("src"), dir("tests"), file("new.txt")]));
        assert!(!tree.shows(&root, &[dir("src"), dir("tests"), dir("Cargo.toml")]));
        assert!(!tree.shows(&read(0, "/elsewhere"), &[]));

        // What is in an open folder further down does not count as the
        // root's own, and a closed folder shows nothing.
        let src = read(0, "/p/src");
        assert!(!tree.shows(&src, &[file("main.rs")]));
        let to_read = tree.expand(RootId(0), Path::new("/p/src")).unwrap();
        tree.set_children(&to_read, Ok(vec![file("main.rs")]));
        assert!(tree.shows(&src, &[file("main.rs")]));
        assert!(tree.shows(&root, &listed));

        // Every open folder is read again when anything may have changed.
        let all: Vec<PathBuf> = tree
            .refresh_all()
            .into_iter()
            .map(|read| read.dir)
            .collect();
        assert_eq!(all, [PathBuf::from("/p"), PathBuf::from("/p/src")]);
    }

    #[test]
    fn expand_opens_a_collapsed_folder_only() {
        let mut tree = sample();
        assert_eq!(
            tree.expand(RootId(0), Path::new("/p/src")),
            Some(read(0, "/p/src"))
        );
        assert_eq!(tree.expand(RootId(0), Path::new("/p/src")), None);
        assert_eq!(tree.expand(RootId(0), Path::new("/p/nope")), None);
    }

    #[test]
    fn a_root_inside_another_root_is_tracked_separately() {
        let mut tree = sample();
        let inner = tree.add_root("/p/src".into()).unwrap();
        assert_eq!(inner, read(1, "/p/src"));
        tree.set_children(&inner, Ok(vec![file("main.rs")]));
        // The listing went to the root, not to the same folder inside `/p`.
        assert_eq!(dump(&tree), format!("{SAMPLE}\nsrc/\n  main.rs"));

        // Expanding that folder inside `/p` leaves the root alone.
        assert_eq!(tree.toggle(1), Some(read(0, "/p/src")));
        tree.set_children(&read(0, "/p/src"), Ok(vec![file("main.rs")]));
        assert_eq!(
            dump(&tree),
            "p/\n  src/\n    main.rs\n  tests/\n  Cargo.toml\nsrc/\n  main.rs"
        );
        // And collapsing the root leaves the copy inside `/p` open.
        tree.toggle(5);
        assert_eq!(
            dump(&tree),
            "p/\n  src/\n    main.rs\n  tests/\n  Cargo.toml\nsrc/"
        );
    }

    #[test]
    fn revealing_a_file_opens_the_folders_it_is_in() {
        let mut tree = FileTree::new();
        let root = tree.add_root("/p".into()).unwrap();
        tree.set_children(&root, Ok(vec![dir("a"), file("x")]));
        assert_eq!(dump(&tree), "p/\n  a/\n  x");

        // `a` is listed and is read now; `b` is opened when it turns up.
        let (id, to_read) = tree.reveal(Path::new("/p/a/b/f.txt")).unwrap();
        assert_eq!(id, root.root);
        assert_eq!(to_read, [read(0, "/p/a")]);
        let more = tree.set_children(&to_read[0], Ok(vec![dir("b"), dir("c")]));
        assert_eq!(more, [read(0, "/p/a/b")]);
        tree.set_children(&more[0], Ok(vec![file("f.txt")]));
        assert_eq!(dump(&tree), "p/\n  a/\n    b/\n      f.txt\n    c/\n  x");

        // Nothing to do for what is showing already, or for a file that is
        // in none of the folders.
        assert_eq!(tree.reveal(Path::new("/p/a/b/f.txt")).unwrap().1, []);
        assert_eq!(tree.reveal(Path::new("/p/x")).unwrap().1, []);
        assert!(tree.reveal(Path::new("/q/x")).is_none());
        assert!(tree.reveal(Path::new("/p")).is_none());

        // With one root inside another, the inner one shows it.
        let inner = tree.add_root("/p/a".into()).unwrap();
        let (id, to_read) = tree.reveal(Path::new("/p/a/b/f.txt")).unwrap();
        assert_eq!(id, inner.root);
        assert_eq!(to_read, []);
    }

    #[test]
    fn read_dir_lists_one_level_and_hides_git() {
        let root = std::env::temp_dir().join(format!("norma-test-{}", std::process::id()));
        fs::create_dir_all(root.join("sub/deep")).unwrap();
        fs::create_dir_all(root.join(".git")).unwrap();
        fs::write(root.join("b.txt"), "").unwrap();
        fs::write(root.join("A.txt"), "").unwrap();

        let entries = read_dir(&root).unwrap();
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(entries, [dir("sub"), file("A.txt"), file("b.txt")]);
    }

    #[test]
    fn roots_are_in_the_order_of_their_names() {
        let mut tree = FileTree::new();
        let web = tree.add_root("/x/web".into()).unwrap();
        tree.set_children(&web, Ok(vec![file("index.html")]));
        tree.add_root("/y/Api".into()).unwrap();
        let docs = tree.add_root("/z/docs".into()).unwrap();
        tree.set_children(&docs, Ok(vec![file("a.md")]));
        tree.add_root("/a/web".into()).unwrap();
        assert_eq!(
            tree.roots(),
            [
                PathBuf::from("/y/Api"),
                "/z/docs".into(),
                "/a/web".into(),
                "/x/web".into()
            ]
        );
        assert_eq!(dump(&tree), "Api/\ndocs/\n  a.md\nweb/\nweb/\n  index.html");
        // Each root still reads into its own rows.
        tree.remove_root(web.root);
        assert_eq!(dump(&tree), "Api/\ndocs/\n  a.md\nweb/");
    }
}
