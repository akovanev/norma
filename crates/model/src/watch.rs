//! Hears of changes that other programs make in the open folders, so that
//! the tree and the open files can catch up with the disk.
//!
//! The system reports them on a thread of its own; what is done about them
//! is up to whoever is listening.

use std::{
    io,
    path::{Path, PathBuf},
};

use notify::{RecommendedWatcher, RecursiveMode, Watcher};

/// What was heard from the disk.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DiskChange {
    /// What was created, changed, renamed or removed.
    pub paths: Vec<PathBuf>,
    /// Some changes went by unheard: anything may have changed.
    pub anything: bool,
}

impl DiskChange {
    /// A change to each of `paths`.
    pub fn of(paths: impl IntoIterator<Item = PathBuf>) -> Self {
        Self {
            paths: paths.into_iter().collect(),
            anything: false,
        }
    }

    /// Takes in what was heard after this.
    pub fn merge(&mut self, later: DiskChange) {
        self.paths.extend(later.paths);
        self.anything |= later.anything;
    }

    /// The folders something changed in: the folder of each path, and the
    /// path itself, which may be a folder. Without duplicates.
    pub fn folders(&self) -> Vec<&Path> {
        let mut folders: Vec<&Path> = self
            .paths
            .iter()
            .flat_map(|path| [path.parent(), Some(path.as_path())])
            .flatten()
            .collect();
        folders.sort_unstable();
        folders.dedup();
        folders
    }
}

/// Watches folders, and everything in them, for changes.
pub struct DiskWatcher {
    watcher: RecommendedWatcher,
    /// The folders being watched.
    folders: Vec<PathBuf>,
}

impl DiskWatcher {
    /// A watcher of no folders yet. `on_change` is called for each change,
    /// on a thread of the watcher's, so it must not take long.
    pub fn new(on_change: impl Fn(DiskChange) + Send + 'static) -> io::Result<Self> {
        let watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
            // After an error (events that were dropped, say) nothing is
            // known of what changed, so everything is looked at again.
            let Ok(event) = event else {
                on_change(DiskChange {
                    anything: true,
                    paths: Vec::new(),
                });
                return;
            };
            // A file being read is not a file being changed.
            if event.kind.is_access() {
                return;
            }
            on_change(DiskChange {
                anything: event.need_rescan(),
                paths: event.paths,
            });
        })
        .map_err(io::Error::other)?;
        Ok(Self {
            watcher,
            folders: Vec::new(),
        })
    }

    /// Watches `folders` and no others. A folder that can't be watched (it
    /// is missing, say) is left out. May read the disk; call it from a
    /// background thread.
    pub fn watch(&mut self, folders: &[PathBuf]) {
        for gone in self.folders.iter().filter(|old| !folders.contains(old)) {
            self.watcher.unwatch(gone).ok();
        }
        let mut watched = Vec::new();
        for folder in folders {
            let known = self.folders.contains(folder);
            if known || self.watcher.watch(folder, RecursiveMode::Recursive).is_ok() {
                watched.push(folder.clone());
            }
        }
        self.folders = watched;
    }

    /// The folders being watched.
    pub fn folders(&self) -> &[PathBuf] {
        &self.folders
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, sync::mpsc, time::Duration};

    use super::*;

    #[test]
    fn folders_changed_in_are_listed_once() {
        let change = DiskChange::of([
            PathBuf::from("/a/b/one.txt"),
            PathBuf::from("/a/b/two.txt"),
            PathBuf::from("/a/c"),
        ]);
        let folders: Vec<&Path> = change.folders();
        let expected = ["/a", "/a/b", "/a/b/one.txt", "/a/b/two.txt", "/a/c"];
        assert_eq!(folders, expected.map(Path::new));

        let mut change = DiskChange::default();
        change.merge(DiskChange::of([PathBuf::from("/x/y")]));
        change.merge(DiskChange {
            paths: Vec::new(),
            anything: true,
        });
        assert_eq!(change.paths, [PathBuf::from("/x/y")]);
        assert!(change.anything);
    }

    /// Waits for a change to `path` to be heard; gives up after a while.
    fn hears_of(changes: &mpsc::Receiver<DiskChange>, path: &Path) -> bool {
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while let Some(left) = deadline.checked_duration_since(std::time::Instant::now()) {
            match changes.recv_timeout(left) {
                Ok(change) if change.paths.iter().any(|changed| changed == path) => return true,
                Ok(_) => {}
                Err(_) => break,
            }
        }
        false
    }

    #[test]
    fn hears_of_changes_in_watched_folders_only() {
        let temp = std::env::temp_dir().join(format!("orion-watch-{}", std::process::id()));
        fs::create_dir_all(temp.join("watched/deep")).unwrap();
        fs::create_dir_all(temp.join("other")).unwrap();
        // As the app holds its folders: without symbolic links.
        let temp = fs::canonicalize(temp).unwrap();
        let watched = temp.join("watched");

        let (sender, changes) = mpsc::channel();
        let mut watcher = DiskWatcher::new(move |change| {
            sender.send(change).ok();
        })
        .unwrap();
        watcher.watch(&[watched.clone(), temp.join("missing")]);
        assert_eq!(watcher.folders(), std::slice::from_ref(&watched));

        // A new file, at the top and further down; then a change to one
        // and its removal.
        let top = watched.join("new.txt");
        fs::write(&top, "one").unwrap();
        assert!(hears_of(&changes, &top), "created");
        let deep = watched.join("deep/new.txt");
        fs::write(&deep, "one").unwrap();
        assert!(hears_of(&changes, &deep), "created further down");
        fs::write(&top, "two").unwrap();
        assert!(hears_of(&changes, &top), "changed");
        fs::remove_file(&top).unwrap();
        assert!(hears_of(&changes, &top), "removed");

        // Nothing is heard from a folder that is watched no longer.
        watcher.watch(&[temp.join("other")]);
        assert_eq!(watcher.folders(), [temp.join("other")]);
        while changes.try_recv().is_ok() {}
        fs::write(&deep, "two").unwrap();
        let other = temp.join("other/new.txt");
        fs::write(&other, "one").unwrap();
        assert!(hears_of(&changes, &other), "in the other folder");
        fs::write(&deep, "three").unwrap();
        std::thread::sleep(Duration::from_millis(300));
        let heard: Vec<DiskChange> = changes.try_iter().collect();
        assert!(
            !heard.iter().any(|change| change.paths.contains(&deep)),
            "{heard:?}"
        );

        fs::remove_dir_all(&temp).unwrap();
    }
}
