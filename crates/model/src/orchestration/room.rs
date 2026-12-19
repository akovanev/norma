//! Where a run's tasks work: never in the user's folder, but each in a
//! copy of it, a git work tree of its own kept in the app's folder
//! (`runs/<run>/norma-<run>-<task>`), so that tasks side by side do not
//! write over each other, nor over what the user types.
//!
//! As a run begins, the folder is taken as it is ([`Room::open`]): a
//! commit of its tracked files with their changes (`git stash create`,
//! which changes nothing there), and the list of the files git does not
//! know of and does not ignore. A copy ([`Room::copy`]) is a work tree of
//! that commit with those files copied in (but what may hold secrets),
//! and the patches of the tasks it needs put in; what it is then is
//! noted, so that its own patch ([`Copy::patch`]) is the task's work
//! alone. None of the repository's hooks runs. Clearing away
//! ([`Room::clear`], or [`clear_away`] for what a run that never ended
//! left) takes the copies out of the repository and their folders off
//! the disk. Knows nothing about the UI. Blocking.

use std::{
    fs, io,
    path::{Component, Path, PathBuf},
};

use crate::{agent::files::is_secret, git, settings};

/// The file in a run's folder that says which repository its copies are
/// of, for clearing away what a run that never ended left.
const REPOSITORY: &str = "repository";
/// The empty folder in a run's folder that stands for where the hooks
/// are, so that none is run.
const NO_HOOKS: &str = "no-hooks";
/// The longest a copy's name is, from the task's id, in characters.
const LONGEST_NAME: usize = 40;

/// Where the runs keep their copies on this system: `runs/` beside the
/// settings file.
pub fn default_folder() -> Option<PathBuf> {
    Some(settings::default_file()?.parent()?.join("runs"))
}

/// A run's room: the folder as it was when the run began, and where its
/// copies are.
#[derive(Debug, Clone)]
pub struct Room {
    /// The top folder of the work tree the user's folder is in.
    top: PathBuf,
    /// Where the user's folder is in it: a copy's folder is as far down.
    prefix: PathBuf,
    /// The commit the copies are made of.
    commit: String,
    /// What is copied into each copy, from the top on.
    untracked: Vec<PathBuf>,
    /// The run's own folder, in the app's.
    place: PathBuf,
    /// Its name: what the copies' names start with.
    run: String,
}

/// A copy of the folder a task works in.
#[derive(Debug, Clone)]
pub struct Copy {
    /// The top of the copy's work tree.
    root: PathBuf,
    /// The copy of the user's folder: where the task's worker is started.
    folder: PathBuf,
    /// The tree it was when it was made: its patch is what differs.
    base: String,
}

/// What a task changed in its copy.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Patch {
    /// As git writes it, binary files whole.
    pub bytes: Vec<u8>,
    /// The files it changes, from the top of the work tree on.
    pub files: Vec<PathBuf>,
}

impl Patch {
    /// Whether it changes nothing.
    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }
}

/// What a name keeps of a task's id: letters, digits, `-` and `_`, the
/// rest as `-`, at most [`LONGEST_NAME`].
fn plain(id: &str) -> String {
    let plain: String = id
        .chars()
        .take(LONGEST_NAME)
        .map(|letter| {
            if letter.is_ascii_alphanumeric() || letter == '_' {
                letter
            } else {
                '-'
            }
        })
        .collect();
    if plain.is_empty() {
        "task".to_string()
    } else {
        plain
    }
}

fn said(error: io::Error) -> String {
    error.to_string()
}

impl Room {
    /// Takes the folder `project` as it is now, for the run `run`, whose
    /// copies are kept in `runs/<run>`; or why it can't be: it is in no
    /// repository, the repository has no commit, git is not there.
    pub fn open(project: &Path, runs: &Path, run: &str) -> Result<Room, String> {
        let (top, prefix) = git::top_of(project).map_err(said)?.ok_or_else(|| {
            "A run needs the folder to be in a git repository; it is in none.".to_string()
        })?;
        let commit = git::snapshot(&top).map_err(said)?;
        let untracked = git::untracked(&top).map_err(said)?;
        let run = plain(run);
        let place = runs.join(&run);
        if place.exists() {
            return Err(format!("A run called {run} is there already."));
        }
        fs::create_dir_all(place.join(NO_HOOKS)).map_err(said)?;
        fs::write(place.join(REPOSITORY), top.to_string_lossy().as_bytes()).map_err(said)?;
        Ok(Room {
            top,
            prefix,
            commit,
            untracked,
            place,
            run,
        })
    }

    /// The commit the copies are made of.
    pub fn commit(&self) -> &str {
        &self.commit
    }

    /// The top folder of the user's work tree.
    pub fn top(&self) -> &Path {
        &self.top
    }

    /// Where the user's folder is in its work tree.
    pub fn prefix(&self) -> &Path {
        &self.prefix
    }

    /// The run's own folder.
    pub fn place(&self) -> &Path {
        &self.place
    }

    /// The files copied into each copy, from the top on.
    pub fn untracked(&self) -> &[PathBuf] {
        &self.untracked
    }

    /// A copy for the task `task`: the folder as the run began, the files
    /// git does not know of copied in (not those that may hold secrets),
    /// and `patches` put in, in order. Why not, if it can't be made (a
    /// patch that does not go in is one).
    pub fn copy(&self, task: &str, patches: &[&Patch]) -> Result<Copy, String> {
        let root = self
            .place
            .join(format!("{}{}-{}", git::RUN_COPY, self.run, plain(task)));
        if root.exists() {
            return Err(format!("There is a copy for {task} already."));
        }
        git::add_worktree(&self.top, &root, &self.commit, &self.place.join(NO_HOOKS))
            .map_err(said)?;
        for file in &self.untracked {
            if is_secret(file) {
                continue;
            }
            copy_file(&self.top.join(file), &root.join(file)).map_err(said)?;
        }
        for patch in patches {
            git::apply_patch(&root, &patch.bytes).map_err(|error| {
                format!("What a task it needs changed could not be put in: {error}")
            })?;
        }
        let base = git::note_tree(&root).map_err(said)?;
        Ok(Copy {
            folder: root.join(&self.prefix),
            root,
            base,
        })
    }

    /// Takes every copy out of the repository and off the disk, and the
    /// run's folder with them. What can't be taken away is said, after
    /// all that can is.
    pub fn clear(&self) -> Result<(), String> {
        clear_run(&self.place, Some(&self.top))
    }
}

impl Copy {
    /// The copy of the user's folder: where its task works.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// The top of the copy's work tree.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The tree it was when it was made: the folder as the run began, with
    /// what it was given.
    pub fn base(&self) -> &str {
        &self.base
    }

    /// What the task changed in it since it was made: what git does not
    /// ignore, and of `named` (the files the task names, from the user's
    /// folder on) those that are there, ignored or not.
    pub fn patch(&self, named: &[PathBuf]) -> Result<Patch, String> {
        let (bytes, files) =
            git::patch_since(&self.root, &self.base, &self.named(named)).map_err(said)?;
        Ok(Patch { bytes, files })
    }

    /// Of `named` (paths from the user's folder on), the files that are in
    /// the copy, from the top of its work tree on: none written in full or
    /// with `..`, and no folder (or all in it, `target/` too, would go).
    pub fn named(&self, named: &[PathBuf]) -> Vec<PathBuf> {
        let prefix = self
            .folder
            .strip_prefix(&self.root)
            .unwrap_or(Path::new(""));
        named
            .iter()
            .filter(|path| {
                !path.as_os_str().is_empty()
                    && path
                        .components()
                        .all(|part| matches!(part, Component::Normal(_) | Component::CurDir))
            })
            .map(|path| {
                prefix.join(
                    path.components()
                        .filter(|part| matches!(part, Component::Normal(_)))
                        .collect::<PathBuf>(),
                )
            })
            .filter(|path| {
                fs::symlink_metadata(self.root.join(path))
                    .is_ok_and(|about| about.is_file() || about.file_type().is_symlink())
            })
            .collect()
    }
}

/// Copies the file `from` to `to`, and the folders it is in; a link as a
/// link where links can be made, passed over elsewhere. One no longer
/// there is passed over.
fn copy_file(from: &Path, to: &Path) -> io::Result<()> {
    let Ok(about) = fs::symlink_metadata(from) else {
        return Ok(());
    };
    if let Some(folder) = to.parent() {
        fs::create_dir_all(folder)?;
    }
    if about.file_type().is_symlink() {
        #[cfg(unix)]
        std::os::unix::fs::symlink(fs::read_link(from)?, to)?;
        return Ok(());
    }
    if about.is_file() {
        fs::copy(from, to)?;
    }
    Ok(())
}

/// Takes the copies in the run's folder `place` out of the repository at
/// `top` (or the one its folder names) and off the disk, then the folder.
fn clear_run(place: &Path, top: Option<&Path>) -> Result<(), String> {
    let named = fs::read_to_string(place.join(REPOSITORY))
        .ok()
        .map(|top| PathBuf::from(top.trim()));
    let top = top.map(Path::to_path_buf).or(named);
    let mut failed = Vec::new();
    if let Ok(entries) = fs::read_dir(place) {
        for entry in entries.flatten() {
            let path = entry.path();
            let is_copy = entry
                .file_name()
                .to_string_lossy()
                .starts_with(git::RUN_COPY);
            if !is_copy {
                continue;
            }
            // Taken out by git where it can be, and off the disk anyway.
            if let Some(top) = &top {
                git::remove_worktree(top, &path).ok();
            }
            if path.exists()
                && let Err(error) = fs::remove_dir_all(&path)
            {
                failed.push(format!("{}: {error}", path.display()));
            }
        }
    }
    // What git keeps of copies whose folders are gone is forgotten.
    if let Some(top) = &top
        && top.exists()
    {
        git::prune_worktrees(top).ok();
    }
    if place.exists()
        && let Err(error) = fs::remove_dir_all(place)
    {
        failed.push(format!("{}: {error}", place.display()));
    }
    if failed.is_empty() {
        Ok(())
    } else {
        Err(format!("Could not take away {}", failed.join("; ")))
    }
}

/// Clears away what runs that never ended left in `runs` (the app was
/// quit or crashed during them): each run's copies, out of its repository
/// and off the disk. The runs there are listed first, and only those are
/// cleared: one begun meanwhile is not touched. For as the app starts.
/// Says how many runs were cleared away.
pub fn clear_away(runs: &Path) -> usize {
    let Ok(entries) = fs::read_dir(runs) else {
        return 0;
    };
    let left: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    left.iter()
        .filter(|place| clear_run(place, None).is_ok())
        .count()
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use super::*;
    use crate::git::tests::{commit_all, do_git, empty_repo, repo, write};

    /// What git says of `args` in `folder`, as text.
    fn said_by(folder: &Path, args: &[&str]) -> String {
        let output = Command::new("git")
            .arg("-C")
            .arg(folder)
            .args(args)
            .env(
                "GIT_CONFIG_GLOBAL",
                if cfg!(windows) { "NUL" } else { "/dev/null" },
            )
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap();
        String::from_utf8_lossy(&output.stdout).into_owned()
    }

    fn read(path: &Path) -> String {
        fs::read_to_string(path).unwrap_or_else(|error| format!("({error})"))
    }

    fn runs(name: &str) -> PathBuf {
        let runs = std::env::temp_dir().join(format!("norma-runs-{name}-{}", std::process::id()));
        fs::remove_dir_all(&runs).ok();
        runs
    }

    /// A repository with a commit, then changes of the user's not
    /// committed: one staged, one not, a file deleted, a new file, one
    /// that may hold secrets, and one that is ignored.
    fn worked_on(name: &str) -> Option<PathBuf> {
        let dir = repo(
            name,
            &[
                ("a.txt", "one\ntwo\n"),
                ("b.txt", "bee\n"),
                ("gone.txt", "gone\n"),
                (".gitignore", "target/\n"),
            ],
        )?;
        write(&dir.join("a.txt"), "one\ntwo, changed\n");
        write(&dir.join("b.txt"), "bee, staged\n");
        do_git(&dir, &["add", "b.txt"]);
        fs::remove_file(dir.join("gone.txt")).unwrap();
        write(&dir.join("new/c.txt"), "new\n");
        write(&dir.join(".env"), "KEY=1\n");
        write(&dir.join("target/built"), "built\n");
        Some(dir)
    }

    #[test]
    fn a_copy_is_the_folder_as_it_is_and_the_folder_is_left_as_it_was() {
        let Some(dir) = worked_on("as-it-is") else {
            return;
        };
        let status = said_by(&dir, &["status", "--porcelain=v2", "--untracked-files=all"]);
        let runs = runs("as-it-is");
        let room = Room::open(&dir, &runs, "run1").unwrap();
        let copy = room.copy("look", &[]).unwrap();
        // Outside the folder, under the run's.
        assert!(copy.root().starts_with(room.place()));
        assert_eq!(copy.folder(), copy.root());
        assert_eq!(read(&copy.folder().join("a.txt")), "one\ntwo, changed\n");
        assert_eq!(read(&copy.folder().join("b.txt")), "bee, staged\n");
        assert!(!copy.folder().join("gone.txt").exists());
        assert_eq!(read(&copy.folder().join("new/c.txt")), "new\n");
        // Not what may hold secrets, nor what is ignored.
        assert!(!copy.folder().join(".env").exists());
        assert!(!copy.folder().join("target").exists());
        // Nothing the user had changed, staged or not, is touched, and
        // no stash or branch is left.
        assert_eq!(
            said_by(&dir, &["status", "--porcelain=v2", "--untracked-files=all"]),
            status
        );
        assert_eq!(said_by(&dir, &["stash", "list"]), "");
        assert_eq!(said_by(&dir, &["branch", "--list"]).lines().count(), 1);
        assert_eq!(read(&dir.join("a.txt")), "one\ntwo, changed\n");
        // A copy that nothing was done in has no patch.
        assert!(copy.patch(&[]).unwrap().is_empty());
        room.clear().unwrap();
        assert!(!room.place().exists());
        assert_eq!(said_by(&dir, &["worktree", "list"]).lines().count(), 1);
        assert_eq!(
            said_by(&dir, &["status", "--porcelain=v2", "--untracked-files=all"]),
            status
        );
    }

    #[test]
    fn a_patch_is_the_tasks_own_work_and_goes_into_what_needs_it() {
        let Some(dir) = worked_on("own-work") else {
            return;
        };
        let runs = runs("own-work");
        let room = Room::open(&dir, &runs, "run2").unwrap();
        // A changes a file and adds a binary one.
        let a = room.copy("a", &[]).unwrap();
        write(&a.folder().join("a.txt"), "one\ntwo, changed\nthree by A\n");
        fs::write(a.folder().join("logo.bin"), [0u8, 159, 146, 150, 0, 1]).unwrap();
        let a_patch = a.patch(&[]).unwrap();
        assert_eq!(
            a_patch.files,
            [PathBuf::from("a.txt"), PathBuf::from("logo.bin")]
        );
        // B needs A: its copy has A's work, and its patch is its own.
        let b = room.copy("b", &[&a_patch]).unwrap();
        assert_eq!(
            read(&b.folder().join("a.txt")),
            "one\ntwo, changed\nthree by A\n"
        );
        assert_eq!(
            fs::read(b.folder().join("logo.bin")).unwrap(),
            [0u8, 159, 146, 150, 0, 1]
        );
        write(&b.folder().join("new/d.txt"), "by B\n");
        fs::remove_file(b.folder().join("b.txt")).unwrap();
        let b_patch = b.patch(&[]).unwrap();
        assert_eq!(
            b_patch.files,
            [PathBuf::from("b.txt"), PathBuf::from("new/d.txt")]
        );
        // The copy of the whole has both.
        let whole = room.copy("whole", &[&a_patch, &b_patch]).unwrap();
        assert_eq!(
            read(&whole.folder().join("a.txt")),
            "one\ntwo, changed\nthree by A\n"
        );
        assert_eq!(read(&whole.folder().join("new/d.txt")), "by B\n");
        assert!(!whole.folder().join("b.txt").exists());
        // The new file the user had is there, not in any patch.
        assert_eq!(read(&whole.folder().join("new/c.txt")), "new\n");
        assert!(whole.patch(&[]).unwrap().is_empty());
        // The user's folder has none of it.
        assert_eq!(read(&dir.join("a.txt")), "one\ntwo, changed\n");
        assert!(!dir.join("logo.bin").exists());
        room.clear().unwrap();
    }

    #[test]
    fn patches_that_collide_are_said_to() {
        let Some(dir) = worked_on("collide") else {
            return;
        };
        let runs = runs("collide");
        let room = Room::open(&dir, &runs, "run3").unwrap();
        let one = room.copy("one", &[]).unwrap();
        write(&one.folder().join("a.txt"), "one\ntwo, by one\n");
        let two = room.copy("two", &[]).unwrap();
        write(&two.folder().join("a.txt"), "one\ntwo, by two\n");
        let (one, two) = (one.patch(&[]).unwrap(), two.patch(&[]).unwrap());
        let refused = room.copy("whole", &[&one, &two]).unwrap_err();
        assert!(
            refused.starts_with("What a task it needs changed could not be put in"),
            "{refused}"
        );
        assert!(refused.contains("conflict"), "{refused}");
        // Changes to different parts of one file go in together.
        let three = room.copy("three", &[]).unwrap();
        write(&three.folder().join("a.txt"), "zero\none\ntwo, changed\n");
        let both = room
            .copy("both", &[&one, &three.patch(&[]).unwrap()])
            .unwrap();
        assert_eq!(
            read(&both.folder().join("a.txt")),
            "zero\none\ntwo, by one\n"
        );
        room.clear().unwrap();
        assert_eq!(said_by(&dir, &["worktree", "list"]).lines().count(), 1);
    }

    #[test]
    fn a_folder_inside_its_repository_is_copied_as_far_down() {
        let Some(dir) = repo(
            "inside",
            &[("app/src/main.rs", "fn main() {}\n"), ("docs/a.md", "a\n")],
        ) else {
            return;
        };
        let runs = runs("inside");
        let room = Room::open(&dir.join("app"), &runs, "run4").unwrap();
        assert_eq!(room.prefix(), Path::new("app/"));
        let copy = room.copy("t", &[]).unwrap();
        assert_eq!(copy.folder(), copy.root().join("app/"));
        assert_eq!(read(&copy.folder().join("src/main.rs")), "fn main() {}\n");
        // The rest of the repository is in the copy too.
        assert_eq!(read(&copy.root().join("docs/a.md")), "a\n");
        write(&copy.folder().join("src/lib.rs"), "\n");
        assert_eq!(
            copy.patch(&[]).unwrap().files,
            [PathBuf::from("app/src/lib.rs")]
        );
        room.clear().unwrap();
    }

    #[test]
    fn no_hook_of_the_repository_is_run() {
        let Some(dir) = repo("hooks", &[("a.txt", "a\n")]) else {
            return;
        };
        let hook = dir.join(".git/hooks/post-checkout");
        write(&hook, "#!/bin/sh\ntouch \"$PWD/hooked\"\n");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let runs = runs("hooks");
        let room = Room::open(&dir, &runs, "run5").unwrap();
        let copy = room.copy("t", &[]).unwrap();
        assert!(!copy.root().join("hooked").exists());
        assert!(!dir.join("hooked").exists());
        room.clear().unwrap();
    }

    #[test]
    fn a_run_needs_a_repository_with_a_commit() {
        let runs = runs("refused");
        let plain = std::env::temp_dir().join(format!("norma-not-a-repo-{}", std::process::id()));
        fs::create_dir_all(&plain).unwrap();
        if let Err(refused) = Room::open(&plain, &runs, "r") {
            // Unless the temp folder itself is in a repository.
            assert_eq!(
                refused,
                "A run needs the folder to be in a git repository; it is in none."
            );
        }
        let Some(empty) = empty_repo("no-commit") else {
            return;
        };
        write(&empty.join("a.txt"), "a\n");
        assert_eq!(
            Room::open(&empty, &runs, "r").unwrap_err(),
            "The repository has no commit yet."
        );
        // Nothing was left for it.
        assert!(!runs.join("r").exists());
        // A folder with nothing changed is taken as its commit.
        commit_all(&empty, "first");
        let room = Room::open(&empty, &runs, "r").unwrap();
        assert_eq!(
            room.commit(),
            said_by(&empty, &["rev-parse", "HEAD"]).trim()
        );
        room.clear().unwrap();
    }

    #[test]
    fn what_a_run_that_never_ended_left_is_cleared_away() {
        let Some(dir) = worked_on("crashed") else {
            return;
        };
        let runs = runs("crashed");
        {
            // A run whose app was quit with copies made, one worked in.
            let room = Room::open(&dir, &runs, "lost").unwrap();
            let copy = room.copy("a", &[]).unwrap();
            write(&copy.folder().join("a.txt"), "half done\n");
            room.copy("b", &[]).unwrap();
        }
        assert_eq!(said_by(&dir, &["worktree", "list"]).lines().count(), 3);
        assert_eq!(clear_away(&runs), 1);
        assert!(!runs.join("lost").exists());
        assert_eq!(said_by(&dir, &["worktree", "list"]).lines().count(), 1);
        assert_eq!(read(&dir.join("a.txt")), "one\ntwo, changed\n");
        assert_eq!(clear_away(&runs), 0);
        assert_eq!(clear_away(&runs.join("nothing")), 0);
    }

    #[test]
    fn a_copys_name_is_plain_and_kept_once() {
        assert_eq!(plain("login form/ё"), "login-form--");
        assert_eq!(plain(""), "task");
        assert_eq!(plain(&"x".repeat(100)).len(), LONGEST_NAME);
        let Some(dir) = repo("names", &[("a.txt", "a\n")]) else {
            return;
        };
        let runs = runs("names");
        let room = Room::open(&dir, &runs, "run6").unwrap();
        let copy = room.copy("login form", &[]).unwrap();
        let name = copy
            .root()
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        assert_eq!(name, "norma-run6-login-form");
        // What git keeps of it is passed over by the watcher.
        assert!(!git::is_status_file(
            &dir.join(".git/worktrees").join(&name).join("index")
        ));
        assert_eq!(
            room.copy("login form", &[]).unwrap_err(),
            "There is a copy for login form already."
        );
        assert_eq!(
            Room::open(&dir, &runs, "run6").unwrap_err(),
            "A run called run6 is there already."
        );
        room.clear().unwrap();
    }

    #[test]
    fn ignored_files_a_task_names_are_in_its_patch_and_no_others() {
        let Some(dir) = repo(
            "room-named",
            &[
                ("app/a.txt", "a\n"),
                (".gitignore", "investigations/\ntarget/\n"),
            ],
        ) else {
            return;
        };
        let runs = runs("named");
        let room = Room::open(&dir.join("app"), &runs, "run7").unwrap();
        let report = PathBuf::from("investigations/r.md");
        // Written and not named: nothing changed.
        let quiet = room.copy("quiet", &[]).unwrap();
        write(&quiet.folder().join(&report), "report\n");
        assert!(quiet.patch(&[]).unwrap().is_empty());
        // Named, beside a build that is not: only the report, from the
        // top on; paths with `..`, in full or not there are passed over.
        let task = room.copy("task", &[]).unwrap();
        write(&task.folder().join(&report), "report\n");
        write(&task.folder().join("target/x"), "built\n");
        write(&task.root().join("investigations/up.md"), "up\n");
        let named = [
            report.clone(),
            PathBuf::from("../investigations/up.md"),
            task.folder().join("target/x"),
            PathBuf::from("investigations/none.md"),
            PathBuf::from("target"),
        ];
        let patch = task.patch(&named).unwrap();
        assert_eq!(patch.files, [PathBuf::from("app/investigations/r.md")]);
        // What needs it gets it, and changes it as a file git knows.
        let next = room.copy("next", &[&patch]).unwrap();
        assert_eq!(read(&next.folder().join(&report)), "report\n");
        write(&next.folder().join(&report), "report, more\n");
        assert_eq!(
            next.patch(&[]).unwrap().files,
            [PathBuf::from("app/investigations/r.md")]
        );
        room.clear().unwrap();
    }
}
