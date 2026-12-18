//! Every file in the open folders, for Go to File and for looking through
//! the code by name. The tree lists only the folders that are expanded;
//! this goes through all of them. Blocking: call it from a background
//! thread.

use std::{
    fs,
    path::{Path, PathBuf},
};

/// No more files than this are listed, however many there are.
pub const MAX_FILES: usize = 50_000;

/// Folders that are never gone into: those of version control, and the
/// packages a JavaScript project downloads. A folder with a `CACHEDIR.TAG`
/// in it (Cargo's `target`, among others) says itself that it holds
/// nothing anyone wrote.
const SKIPPED: [&str; 4] = [".git", ".hg", ".svn", "node_modules"];

/// A file found in one of the open folders.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    pub path: PathBuf,
    /// How it is shown: from its folder on, with `/` between the parts
    /// whatever the system, and the folder's own name first when several
    /// are open.
    pub label: String,
    /// Where the name of the file starts in `label`, in bytes.
    pub name_start: usize,
}

/// The files in `roots` and every folder under them, folder by folder in
/// the order of `roots`, each one's sorted by name. Links to folders are
/// not followed, so a link back up can't go round for ever. What can't be
/// read is passed over.
pub fn list(roots: &[PathBuf]) -> Vec<Listed> {
    let mut files = Vec::new();
    let several = roots.len() > 1;
    for root in roots {
        let prefix = several.then(|| {
            root.file_name()
                .map(|name| format!("{}/", name.to_string_lossy()))
                .unwrap_or_default()
        });
        let mut folders = vec![root.clone()];
        while let Some(folder) = folders.pop() {
            let Ok(entries) = fs::read_dir(&folder) else {
                continue;
            };
            let mut entries: Vec<_> = entries.flatten().collect();
            entries.sort_by_key(|entry| entry.file_name());
            let mut inner = Vec::new();
            for entry in entries {
                let Ok(kind) = entry.file_type() else {
                    continue;
                };
                let path = entry.path();
                if kind.is_dir() {
                    if !skipped(&path) {
                        inner.push(path);
                    }
                } else if kind.is_file() || kind.is_symlink() && path.is_file() {
                    if files.len() == MAX_FILES {
                        return files;
                    }
                    files.push(listed(root, prefix.as_deref(), path));
                }
            }
            // Popped from the end, so the first is gone into first.
            folders.extend(inner.into_iter().rev());
        }
    }
    files
}

fn skipped(folder: &Path) -> bool {
    let name = folder.file_name().unwrap_or_default();
    SKIPPED.iter().any(|skipped| name == *skipped) || folder.join("CACHEDIR.TAG").is_file()
}

fn listed(root: &Path, prefix: Option<&str>, path: PathBuf) -> Listed {
    let relative = path.strip_prefix(root).unwrap_or(&path);
    let mut label = prefix.unwrap_or_default().to_string();
    for (index, part) in relative.components().enumerate() {
        if index > 0 {
            label.push('/');
        }
        label.push_str(&part.as_os_str().to_string_lossy());
    }
    let name_start = label.rfind('/').map_or(0, |slash| slash + 1);
    Listed {
        path,
        label,
        name_start,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("norma-file-list-{name}-{}", std::process::id()));
        fs::remove_dir_all(&dir).ok();
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn labels(files: &[Listed]) -> Vec<&str> {
        files.iter().map(|file| file.label.as_str()).collect()
    }

    #[test]
    fn lists_every_file_folder_by_folder() {
        let root = temp("every");
        fs::create_dir_all(root.join("src/ui")).unwrap();
        fs::create_dir_all(root.join(".git/objects")).unwrap();
        fs::create_dir_all(root.join("node_modules/x")).unwrap();
        fs::create_dir_all(root.join("target/debug")).unwrap();
        for file in [
            "b.txt",
            "a.txt",
            "src/main.rs",
            "src/ui/view.rs",
            ".git/HEAD",
            "node_modules/x/index.js",
            "target/CACHEDIR.TAG",
            "target/debug/norma",
        ] {
            fs::write(root.join(file), "").unwrap();
        }
        let files = list(std::slice::from_ref(&root));
        assert_eq!(
            labels(&files),
            ["a.txt", "b.txt", "src/main.rs", "src/ui/view.rs"]
        );
        assert_eq!(files[3].path, root.join("src/ui/view.rs"));
        assert_eq!(&files[3].label[files[3].name_start..], "view.rs");
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn several_folders_are_told_apart_by_name() {
        let root = temp("several");
        fs::create_dir_all(root.join("one")).unwrap();
        fs::create_dir_all(root.join("two")).unwrap();
        fs::write(root.join("one/x.rs"), "").unwrap();
        fs::write(root.join("two/x.rs"), "").unwrap();
        let files = list(&[root.join("two"), root.join("one"), root.join("gone")]);
        assert_eq!(labels(&files), ["two/x.rs", "one/x.rs"]);
        assert_eq!(files[0].name_start, 4);
        fs::remove_dir_all(root).ok();
    }
}
