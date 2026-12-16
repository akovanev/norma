//! Creating, renaming and deleting files and folders. Knows nothing about
//! the UI. Everything here is blocking; call it from a background thread.
//!
//! Nothing here ever replaces an existing file or folder.

use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::SystemTime,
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

/// What a file looked like on disk at some moment, to tell later whether
/// something else has changed it since.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
    len: u64,
    modified: Option<SystemTime>,
}

/// The current [`Stamp`] of the file at `path`.
pub fn stamp(path: &Path) -> io::Result<Stamp> {
    let metadata = fs::metadata(path)?;
    Ok(Stamp {
        len: metadata.len(),
        modified: metadata.modified().ok(),
    })
}

/// Replaces what is in the file at `path` with `contents`, or creates it.
///
/// The new contents are written to a temporary file next to it, which then
/// takes its place, so a crash or a full disk part-way through leaves the
/// old file whole. A link is followed and stays a link, and the file keeps
/// its permissions.
pub fn write_file(path: &Path, contents: &[u8]) -> io::Result<Stamp> {
    // Write to what a link points at, not over the link.
    let target = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let existing = fs::metadata(&target).ok();
    // Putting a new file in its place would get round a file being marked
    // read-only, which writing to it would not.
    if existing
        .as_ref()
        .is_some_and(|existing| existing.permissions().readonly())
    {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "the file is read-only",
        ));
    }

    let name = target
        .file_name()
        .ok_or_else(|| invalid("this is not a file"))?
        .to_string_lossy();
    // Unique to this write, so that two saves of one file don't collide.
    static WRITES: AtomicU64 = AtomicU64::new(0);
    let temporary = target.with_file_name(format!(
        ".{name}.orion-{}-{}",
        std::process::id(),
        WRITES.fetch_add(1, Ordering::Relaxed)
    ));

    let written = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        file.write_all(contents)?;
        file.sync_all()?;
        if let Some(existing) = &existing {
            fs::set_permissions(&temporary, existing.permissions())?;
        }
        fs::rename(&temporary, &target)
    })();

    if let Err(error) = written {
        fs::remove_file(&temporary).ok();
        // A folder that can't take a new file may still hold a file that
        // can be written; then it is written in place.
        if error.kind() == io::ErrorKind::PermissionDenied && existing.is_some() {
            fs::write(&target, contents)?;
        } else {
            return Err(error);
        }
    }
    stamp(&target)
}

/// Like [`write_file`], but only if the file is still as `known` says it
/// was: what was last read from it or written to it. Gives `None`, and
/// writes nothing, if something else has changed, removed or created it
/// since. For saving that nobody asked for, which must not replace another
/// program's work.
pub fn write_file_if_unchanged(
    path: &Path,
    contents: &[u8],
    known: Option<Stamp>,
) -> io::Result<Option<Stamp>> {
    if stamp(path).ok() != known {
        return Ok(None);
    }
    write_file(path, contents).map(Some)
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

    #[test]
    fn a_file_changed_by_something_else_is_not_written_over() {
        let dir = temp_dir("write-if-unchanged");
        let file = dir.join("a.txt");
        fs::write(&file, "as it was read").unwrap();
        let read = stamp(&file).unwrap();

        // Unchanged since it was read: written, and the new stamp is known.
        let written = write_file_if_unchanged(&file, b"first", Some(read)).unwrap();
        // Changed by something else since: left alone.
        fs::write(&file, "changed by another program").unwrap();
        let changed = write_file_if_unchanged(&file, b"second", written).unwrap();
        let kept = fs::read_to_string(&file).unwrap();
        // Removed since: not brought back.
        fs::remove_file(&file).unwrap();
        let removed = write_file_if_unchanged(&file, b"third", written).unwrap();
        let brought_back = file.exists();
        fs::remove_dir_all(&dir).unwrap();

        assert!(written.is_some());
        assert_eq!(changed, None);
        assert_eq!(kept, "changed by another program");
        assert_eq!(removed, None);
        assert!(!brought_back);
    }

    #[test]
    fn writing_a_file_replaces_its_contents_and_leaves_nothing_behind() {
        let dir = temp_dir("write");
        let file = dir.join("a.txt");
        fs::write(&file, "old contents, rather longer").unwrap();
        let before = stamp(&file).unwrap();

        let after = write_file(&file, b"new").unwrap();
        let new_file = write_file(&dir.join("b.txt"), b"created").unwrap();
        let contents = fs::read_to_string(&file).unwrap();
        let created = fs::read_to_string(dir.join("b.txt")).unwrap();
        let count = fs::read_dir(&dir).unwrap().count();
        fs::remove_dir_all(&dir).unwrap();

        assert_eq!(contents, "new");
        assert_eq!(created, "created");
        // No temporary file is left over.
        assert_eq!(count, 2);
        // The stamp tells the two versions apart.
        assert_ne!(before, after);
        assert_ne!(after, new_file);
    }

    #[cfg(unix)]
    #[test]
    fn writing_keeps_permissions_and_follows_links() {
        use std::os::unix::fs::PermissionsExt;

        let dir = temp_dir("write-link");
        let real = dir.join("script.sh");
        let link = dir.join("link.sh");
        fs::write(&real, "#!/bin/sh\n").unwrap();
        fs::set_permissions(&real, fs::Permissions::from_mode(0o750)).unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();

        write_file(&link, b"#!/bin/sh\necho hi\n").unwrap();
        let contents = fs::read_to_string(&real).unwrap();
        let mode = fs::metadata(&real).unwrap().permissions().mode() & 0o777;
        let still_a_link = link.symlink_metadata().unwrap().file_type().is_symlink();
        fs::remove_dir_all(&dir).unwrap();

        assert_eq!(contents, "#!/bin/sh\necho hi\n");
        assert_eq!(mode, 0o750);
        assert!(still_a_link);
    }

    #[cfg(unix)]
    #[test]
    fn a_read_only_file_is_not_written_over() {
        use std::os::unix::fs::PermissionsExt;

        let dir = temp_dir("write-read-only");
        let file = dir.join("locked.txt");
        fs::write(&file, "keep").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o444)).unwrap();

        let result = write_file(&file, b"replaced");
        let contents = fs::read_to_string(&file).unwrap();
        let count = fs::read_dir(&dir).unwrap().count();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
        fs::remove_dir_all(&dir).unwrap();

        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(contents, "keep");
        assert_eq!(count, 1);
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
