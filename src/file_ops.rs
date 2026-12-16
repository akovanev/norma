//! Creating, renaming and deleting files and folders. Knows nothing about
//! the UI. Everything here is blocking; call it from a background thread.
//!
//! Nothing here ever replaces an existing file or folder.

use std::{
    fs::{self, OpenOptions},
    io,
    path::{Path, PathBuf},
};

/// Checks that `name` can be the name of a file or folder. The error says
/// what is wrong with it, for showing to the user.
pub fn validate_name(name: &str) -> Result<(), &'static str> {
    if name.is_empty() {
        return Err("Type a name.");
    }
    if name == "." || name == ".." {
        return Err("This name is reserved.");
    }
    if name.contains(['/', '\\']) {
        return Err("A name can't contain a slash.");
    }
    if cfg!(windows) && name.contains(['<', '>', ':', '"', '|', '?', '*']) {
        return Err("A name can't contain any of < > : \" | ? *");
    }
    if name != name.trim() {
        return Err("A name can't start or end with a space.");
    }
    Ok(())
}

/// Creates the empty file `name` in the folder `dir`.
pub fn create_file(dir: &Path, name: &str) -> io::Result<PathBuf> {
    let path = new_path(dir, name)?;
    // `create_new` fails if something with this name exists.
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)?;
    Ok(path)
}

/// Creates the folder `name` in the folder `dir`.
pub fn create_folder(dir: &Path, name: &str) -> io::Result<PathBuf> {
    let path = new_path(dir, name)?;
    fs::create_dir(&path)?;
    Ok(path)
}

/// Gives the file or folder at `path` the name `name`, in the same folder.
pub fn rename(path: &Path, name: &str) -> io::Result<PathBuf> {
    let dir = path
        .parent()
        .ok_or_else(|| invalid("this can't be renamed"))?;
    let target = new_path(dir, name)?;
    if target == path {
        return Ok(target);
    }
    // `fs::rename` would silently replace an existing file. The one name
    // that may already "exist" is the item's own, when only the case of
    // letters changes on a file system that ignores case.
    let only_case_changes = path
        .file_name()
        .is_some_and(|old| old.to_string_lossy().to_lowercase() == name.to_lowercase())
        && same_item(path, &target);
    if target.symlink_metadata().is_ok() && !only_case_changes {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!("“{name}” already exists"),
        ));
    }
    fs::rename(path, &target)?;
    Ok(target)
}

/// Moves the file or folder at `path` to the system Trash or Recycle Bin.
pub fn trash(path: &Path) -> io::Result<()> {
    #[allow(unused_mut)]
    let mut context = ::trash::TrashContext::default();
    // On macOS the default is to ask Finder to do it, which needs the user to
    // grant this app permission to control Finder.
    #[cfg(target_os = "macos")]
    {
        use ::trash::macos::{DeleteMethod, TrashContextExtMacos};
        context.set_delete_method(DeleteMethod::NsFileManager);
    }
    context.delete(path).map_err(io::Error::other)
}

fn new_path(dir: &Path, name: &str) -> io::Result<PathBuf> {
    validate_name(name).map_err(invalid)?;
    Ok(dir.join(name))
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

/// Whether two paths name the same file or folder on disk.
fn same_item(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("orion-ops-{name}-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn names_are_checked() {
        assert!(validate_name("main.rs").is_ok());
        assert!(validate_name("with space.txt").is_ok());
        assert!(validate_name(".gitignore").is_ok());
        for bad in ["", ".", "..", "a/b", "a\\b", " lead", "trail "] {
            assert!(validate_name(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn creates_files_and_folders_without_replacing_anything() {
        let dir = temp_dir("create");
        let file = create_file(&dir, "new.txt").unwrap();
        fs::write(&file, "keep me").unwrap();
        let folder = create_folder(&dir, "sub").unwrap();

        let file_again = create_file(&dir, "new.txt");
        let folder_again = create_folder(&dir, "sub");
        let file_over_folder = create_file(&dir, "sub");
        let outside = create_file(&dir, "../escape.txt");
        let kept = fs::read_to_string(&file).unwrap();
        let is_dir = folder.is_dir();
        fs::remove_dir_all(&dir).unwrap();

        assert_eq!(file, dir.join("new.txt"));
        assert!(is_dir);
        assert_eq!(file_again.unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(
            folder_again.unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert!(file_over_folder.is_err());
        assert_eq!(outside.unwrap_err().kind(), io::ErrorKind::InvalidInput);
        assert_eq!(kept, "keep me");
    }

    #[test]
    fn renames_without_replacing_anything() {
        let dir = temp_dir("rename");
        fs::write(dir.join("a.txt"), "a").unwrap();
        fs::write(dir.join("b.txt"), "b").unwrap();

        let renamed = rename(&dir.join("a.txt"), "c.txt").unwrap();
        let onto_existing = rename(&dir.join("c.txt"), "b.txt");
        let same_name = rename(&dir.join("c.txt"), "c.txt").unwrap();
        let invalid = rename(&dir.join("c.txt"), "x/y");
        let case_only = rename(&dir.join("c.txt"), "C.txt").unwrap();
        let names: Vec<String> = {
            let mut names: Vec<String> = fs::read_dir(&dir)
                .unwrap()
                .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            names.sort();
            names
        };
        let b = fs::read_to_string(dir.join("b.txt")).unwrap();
        fs::remove_dir_all(&dir).unwrap();

        assert_eq!(renamed, dir.join("c.txt"));
        assert_eq!(
            onto_existing.unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(same_name, dir.join("c.txt"));
        assert_eq!(invalid.unwrap_err().kind(), io::ErrorKind::InvalidInput);
        assert_eq!(case_only, dir.join("C.txt"));
        assert_eq!(names, ["C.txt", "b.txt"]);
        assert_eq!(b, "b");
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_not_renamed_over_the_file_it_points_to() {
        let dir = temp_dir("rename-link");
        fs::write(dir.join("real.txt"), "real").unwrap();
        std::os::unix::fs::symlink(dir.join("real.txt"), dir.join("link.txt")).unwrap();

        let result = rename(&dir.join("link.txt"), "real.txt");
        let real = fs::read_to_string(dir.join("real.txt"));
        let link_kept = dir.join("link.txt").symlink_metadata().is_ok();
        fs::remove_dir_all(&dir).unwrap();

        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(real.unwrap(), "real");
        assert!(link_kept);
    }

    /// Really moves a file to the user's Trash, so it only runs when asked
    /// for: `cargo test --lib -- --ignored moves_a_file_to_the_trash`.
    #[test]
    #[ignore]
    fn moves_a_file_to_the_trash() {
        let dir = temp_dir("trash");
        let file = dir.join("orion-trash-test.txt");
        fs::write(&file, "safe to delete").unwrap();
        let result = trash(&file);
        let still_there = file.exists();
        fs::remove_dir_all(&dir).unwrap();
        result.unwrap();
        assert!(!still_there);
    }
}
