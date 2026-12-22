//! A run's work put together, and then into the user's folder.
//!
//! The patches of the tasks that were done go, in the order they ended,
//! into one more copy, the copy of the whole ([`put_together`]); one that
//! does not go in (it collides with what went in before it) is taken out
//! again and named, for the integrator to settle later. What the copy of
//! the whole then differs in from the folder as the run began is the
//! run's [`Changes`]: each file with its text before and after.
//!
//! Applying them ([`apply`]) looks at each file as it is now (the text
//! being typed, for an open file with unsaved changes): one still as the
//! run began is given the run's text; one changed meanwhile is merged
//! with it by three ways where the two changes are apart, and left as it
//! is, and said so, where they are not; a file the run deleted goes to
//! the Trash only if it is as it was. Nothing is ever written over what
//! the user did. Knows nothing about the UI. Blocking.

use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
};

use super::{
    room::{Copy, Patch, Room},
    verify::{Delivered, Ran, Verdict},
};
use crate::{
    file_ops,
    git::{self, Since},
};

/// A file the run changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileChange {
    /// Where it is, from the top of the repository on.
    pub path: PathBuf,
    /// What it was as the run began; `None` for a file the run made.
    pub before: Option<Vec<u8>>,
    /// What the run made of it; `None` for a file the run deleted.
    pub after: Option<Vec<u8>>,
}

impl FileChange {
    /// `A`, `M` or `D`, as git says it.
    pub fn letter(&self) -> char {
        match (&self.before, &self.after) {
            (None, _) => 'A',
            (_, None) => 'D',
            _ => 'M',
        }
    }

    /// Its two texts, where both sides are text (or not there).
    pub fn texts(&self) -> Option<(Option<String>, Option<String>)> {
        let text = |side: &Option<Vec<u8>>| match side {
            None => Some(None),
            Some(bytes) => String::from_utf8(bytes.clone()).ok().map(Some),
        };
        Some((text(&self.before)?, text(&self.after)?))
    }
}

/// What a run changed, put together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Changes {
    /// The top of the repository the paths are from.
    pub top: PathBuf,
    pub files: Vec<FileChange>,
    /// The tasks whose work did not go in with the rest, by title, and
    /// why.
    pub left_out: Vec<(String, String)>,
    /// The tasks whose work is offered with the changes, and what Norma
    /// found of each itself: a patch that went in as it was written is
    /// verified, unless something else of the task is in doubt; one that
    /// collided and was given to the integrator is whatever the result
    /// shows of it ([`super::verify::delivered`]).
    pub delivered: Vec<Delivered>,
    /// The commands the integrator ran on the result, each with how it
    /// ended; `None` where no integrator worked on it.
    pub commands: Option<Vec<Ran>>,
    /// How many findings the review of the whole made (0 where there was
    /// none, or it found nothing).
    pub findings: usize,
}

impl Changes {
    /// The file `change` is, in full.
    pub fn path_of(&self, change: &FileChange) -> PathBuf {
        self.top.join(&change.path)
    }
}

/// The copy of the whole put together: the copy, what it changes, and
/// which of the patches it was made of did not go in (their places among
/// them).
pub struct Together {
    pub whole: Copy,
    pub changes: Changes,
    pub left: Vec<usize>,
}

/// The copy of the whole: the patches of `done` (a title and its patch
/// each, in the order the tasks ended) put in one after another, each
/// that does not go in taken out again and named with why. And what the
/// whole changes. `named` is the files the tasks name (from the user's
/// folder on), which are carried even where git ignores them.
pub fn put_together(
    room: &Room,
    done: &[(String, &Patch)],
    named: &[PathBuf],
) -> Result<Together, String> {
    let whole = room.copy("whole", &[])?;
    let mut left_out = Vec::new();
    let mut left = Vec::new();
    let mut delivered = Vec::new();
    for (at, (title, patch)) in done.iter().enumerate() {
        let before = git::note_tree(whole.root()).map_err(|error| error.to_string())?;
        if let Err(error) = git::apply_patch(whole.root(), &patch.bytes) {
            git::restore_tree(whole.root(), &before, &whole.named(named))
                .map_err(|error| error.to_string())?;
            left_out.push((title.clone(), first_line(&error.to_string())));
            left.push(at);
        } else {
            delivered.push(Delivered {
                title: title.clone(),
                collided: false,
                verdict: Verdict::Verified(WENT_IN.to_string()),
            });
        }
    }
    let files = changes_of(&whole, named)?;
    Ok(Together {
        whole,
        changes: Changes {
            top: room.top().to_path_buf(),
            files,
            left_out,
            delivered,
            commands: None,
            findings: 0,
        },
        left,
    })
}

/// What is verified of a patch git put into the whole as it was written.
pub const WENT_IN: &str = "Its patch went into the result as it was written.";

/// The first line of what git said, which says it.
fn first_line(said: &str) -> String {
    said.lines().next().unwrap_or(said).trim().to_string()
}

/// What the copy `copy` changed since it was made, each file with its
/// two texts: of what git ignores, only the files of `named` (from the
/// user's folder on).
pub fn changes_of(copy: &Copy, named: &[PathBuf]) -> Result<Vec<FileChange>, String> {
    let said = |error: io::Error| error.to_string();
    let base = copy.base();
    let mut files = Vec::new();
    for (path, since) in git::changed_since(copy.root(), base, &copy.named(named)).map_err(said)? {
        let before = match since {
            Since::Added => None,
            _ => Some(git::blob(copy.root(), base, &path).map_err(said)?),
        };
        let after = match since {
            Since::Deleted => None,
            _ => Some(fs::read(copy.root().join(&path)).map_err(said)?),
        };
        files.push(FileChange {
            path,
            before,
            after,
        });
    }
    Ok(files)
}

/// What became of a file when the changes were applied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Applied {
    /// The run's text was written (merged with what was typed or changed
    /// meanwhile, where it was).
    Written { merged: bool },
    /// The run deleted it, and it went to the Trash.
    Trashed,
    /// It was already as the run had it.
    AsItIs,
    /// It was left as it is, with why.
    Left(String),
}

/// What is to be done to one file, given what it is now.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Step {
    Write(Vec<u8>, bool),
    Trash,
    Nothing,
    Leave(String),
}

fn step(before: Option<&[u8]>, after: Option<&[u8]>, now: Option<&[u8]>) -> Step {
    match (before, after, now) {
        (_, after, now) if after == now => Step::Nothing,
        (Some(before), Some(after), Some(now)) if before == now => {
            Step::Write(after.to_vec(), false)
        }
        (Some(before), Some(after), Some(now)) => match git::merge_file(now, before, after) {
            Ok(Some(merged)) => Step::Write(merged, true),
            Ok(None) => {
                Step::Leave("It was changed meanwhile where the run changed it too.".to_string())
            }
            Err(error) => Step::Leave(format!("It could not be merged: {error}")),
        },
        (Some(_), Some(_), None) => Step::Leave("It was deleted meanwhile.".to_string()),
        (None, Some(after), None) => Step::Write(after.to_vec(), false),
        (None, Some(_), Some(_)) => {
            Step::Leave("A file of that name was made meanwhile.".to_string())
        }
        (Some(before), None, Some(now)) if before == now => Step::Trash,
        (Some(_), None, Some(_)) => Step::Leave("It was changed meanwhile.".to_string()),
        // Gone, as the run had it: nothing to do, met by the first arm.
        (_, None, None) | (None, None, Some(_)) => Step::Nothing,
    }
}

/// Applies `changes`: each file as it is now on disk, or, for one in
/// `typed`, as its text is being typed (by its path in full). Files the
/// run deleted go through `trash`. Says what became of each file, by its
/// path in full, in the order of `changes`.
pub fn apply(
    changes: &Changes,
    typed: &HashMap<PathBuf, Vec<u8>>,
    trash: fn(&Path) -> io::Result<()>,
) -> Vec<(PathBuf, Applied)> {
    changes
        .files
        .iter()
        .map(|change| {
            let path = changes.path_of(change);
            let now = match typed.get(&path) {
                Some(text) => Some(text.clone()),
                None => fs::read(&path).ok(),
            };
            let applied = match step(
                change.before.as_deref(),
                change.after.as_deref(),
                now.as_deref(),
            ) {
                Step::Nothing => Applied::AsItIs,
                Step::Leave(why) => Applied::Left(why),
                Step::Write(text, merged) => {
                    let written = path
                        .parent()
                        .map_or(Ok(()), fs::create_dir_all)
                        .and_then(|()| file_ops::write_file(&path, &text).map(|_| ()));
                    match written {
                        Ok(()) => Applied::Written { merged },
                        Err(error) => Applied::Left(format!("It could not be written: {error}")),
                    }
                }
                Step::Trash => match trash(&path) {
                    Ok(()) => Applied::Trashed,
                    Err(error) => {
                        Applied::Left(format!("It could not be put in the Trash: {error}"))
                    }
                },
            };
            (path, applied)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::tests::{repo, write};

    fn runs(name: &str) -> PathBuf {
        let runs =
            std::env::temp_dir().join(format!("norma-integrate-{name}-{}", std::process::id()));
        fs::remove_dir_all(&runs).ok();
        runs
    }

    fn read(path: &Path) -> String {
        fs::read_to_string(path).unwrap_or_else(|error| format!("({error})"))
    }

    fn delete(path: &Path) -> io::Result<()> {
        fs::remove_file(path)
    }

    #[test]
    fn what_comes_of_a_file_depends_on_what_it_is_now() {
        let step = |before: Option<&str>, after: Option<&str>, now: Option<&str>| {
            step(
                before.map(str::as_bytes),
                after.map(str::as_bytes),
                now.map(str::as_bytes),
            )
        };
        let write = |text: &str, merged| Step::Write(text.as_bytes().to_vec(), merged);
        // As it was: the run's text.
        assert_eq!(
            step(Some("a\n"), Some("b\n"), Some("a\n")),
            write("b\n", false)
        );
        // Already as the run had it.
        assert_eq!(step(Some("a\n"), Some("b\n"), Some("b\n")), Step::Nothing);
        // Changed meanwhile, apart from the run's change: merged.
        assert_eq!(
            step(
                Some("1\n2\n3\n4\n"),
                Some("1\n2\n3\nfour\n"),
                Some("one\n2\n3\n4\n")
            ),
            write("one\n2\n3\nfour\n", true)
        );
        // Where the run changed it too: left.
        assert!(matches!(
            step(Some("1\n"), Some("2\n"), Some("3\n")),
            Step::Leave(why) if why.contains("where the run changed it too")
        ));
        assert!(matches!(step(Some("a"), Some("b"), None), Step::Leave(_)));
        // A new file: made, unless one is there.
        assert_eq!(step(None, Some("new"), None), write("new", false));
        assert!(matches!(
            step(None, Some("new"), Some("theirs")),
            Step::Leave(_)
        ));
        // Deleted by the run: to the Trash only if it is as it was.
        assert_eq!(step(Some("a"), None, Some("a")), Step::Trash);
        assert!(matches!(
            step(Some("a"), None, Some("changed")),
            Step::Leave(_)
        ));
        assert_eq!(step(Some("a"), None, None), Step::Nothing);
    }

    #[test]
    fn the_work_is_put_together_and_what_collides_left_out() {
        let Some(dir) = repo(
            "integrate-whole",
            &[("a.txt", "1\n2\n3\n4\n5\n6\n7\n8\n"), ("gone.txt", "bye\n")],
        ) else {
            return;
        };
        let runs = runs("whole");
        let room = Room::open(&dir, &runs, "r").unwrap();
        // One changes the top of a.txt, one its end and adds a file, one
        // deletes a file, and one changes the top again, otherwise.
        let top = room.copy("top", &[]).unwrap();
        write(&top.folder().join("a.txt"), "ONE\n2\n3\n4\n5\n6\n7\n8\n");
        let end = room.copy("end", &[]).unwrap();
        write(&end.folder().join("a.txt"), "1\n2\n3\n4\n5\n6\n7\nEIGHT\n");
        write(&end.folder().join("new/b.txt"), "b\n");
        let gone = room.copy("gone", &[]).unwrap();
        fs::remove_file(gone.folder().join("gone.txt")).unwrap();
        let clash = room.copy("clash", &[]).unwrap();
        write(&clash.folder().join("a.txt"), "uno\n2\n3\n4\n5\n6\n7\n8\n");
        let patches = [
            top.patch(&[]).unwrap(),
            end.patch(&[]).unwrap(),
            gone.patch(&[]).unwrap(),
            clash.patch(&[]).unwrap(),
        ];
        let done: Vec<(String, &Patch)> = ["Top", "End", "Gone", "Clash"]
            .iter()
            .zip(&patches)
            .map(|(title, patch)| (title.to_string(), patch))
            .collect();
        let together = put_together(&room, &done, &[]).unwrap();
        let (whole, changes) = (together.whole, together.changes);
        assert_eq!(together.left, [3]);
        assert_eq!(
            read(&whole.folder().join("a.txt")),
            "ONE\n2\n3\n4\n5\n6\n7\nEIGHT\n"
        );
        assert_eq!(changes.left_out.len(), 1);
        assert_eq!(changes.left_out[0].0, "Clash");
        let listed: Vec<(String, char)> = changes
            .files
            .iter()
            .map(|change| (change.path.to_string_lossy().into_owned(), change.letter()))
            .collect();
        assert_eq!(
            listed,
            [
                ("a.txt".to_string(), 'M'),
                ("gone.txt".to_string(), 'D'),
                ("new/b.txt".to_string(), 'A'),
            ]
        );
        let a = &changes.files[0];
        assert_eq!(
            a.texts(),
            Some((
                Some("1\n2\n3\n4\n5\n6\n7\n8\n".to_string()),
                Some("ONE\n2\n3\n4\n5\n6\n7\nEIGHT\n".to_string())
            ))
        );
        // The user's folder has none of it yet.
        assert_eq!(read(&dir.join("a.txt")), "1\n2\n3\n4\n5\n6\n7\n8\n");

        // Applied: the user changed the middle of a.txt meanwhile, and is
        // typing in it (lines apart from the run's: git takes changes on
        // lines next to each other for one that collides); gone.txt is as
        // it was; b.txt is new.
        write(&dir.join("a.txt"), "1\n2\n3\nfour\n5\n6\n7\n8\n");
        let typed = HashMap::from([(
            dir.join("a.txt"),
            b"1\n2\n3\nfour\nfive\n6\n7\n8\n".to_vec(),
        )]);
        let applied = apply(&changes, &typed, delete);
        assert_eq!(
            applied,
            [
                (dir.join("a.txt"), Applied::Written { merged: true }),
                (dir.join("gone.txt"), Applied::Trashed),
                (dir.join("new/b.txt"), Applied::Written { merged: false }),
            ]
        );
        assert_eq!(
            read(&dir.join("a.txt")),
            "ONE\n2\n3\nfour\nfive\n6\n7\nEIGHT\n"
        );
        assert!(!dir.join("gone.txt").exists());
        assert_eq!(read(&dir.join("new/b.txt")), "b\n");
        // Applied again, everything is as the run had it, or gone.
        let again = apply(&changes, &HashMap::new(), delete);
        assert_eq!(again[2].1, Applied::AsItIs);
        room.clear().unwrap();
    }

    #[test]
    fn what_was_changed_meanwhile_where_the_run_changed_it_is_left() {
        let Some(dir) = repo("integrate-left", &[("a.txt", "a\n"), ("b.txt", "b\n")]) else {
            return;
        };
        let runs = runs("left");
        let room = Room::open(&dir, &runs, "r").unwrap();
        let task = room.copy("t", &[]).unwrap();
        write(&task.folder().join("a.txt"), "run\n");
        fs::remove_file(task.folder().join("b.txt")).unwrap();
        let patch = task.patch(&[]).unwrap();
        let changes = put_together(&room, &[("T".to_string(), &patch)], &[])
            .unwrap()
            .changes;
        write(&dir.join("a.txt"), "mine\n");
        write(&dir.join("b.txt"), "mine too\n");
        let applied = apply(&changes, &HashMap::new(), delete);
        assert!(matches!(&applied[0].1, Applied::Left(why) if why.contains("changed meanwhile")));
        assert!(matches!(&applied[1].1, Applied::Left(_)));
        assert_eq!(read(&dir.join("a.txt")), "mine\n");
        assert_eq!(read(&dir.join("b.txt")), "mine too\n");
        room.clear().unwrap();
    }

    #[test]
    fn an_ignored_file_a_task_names_reaches_the_folder() {
        let Some(dir) = repo(
            "integrate-named",
            &[("a.txt", "a\n"), (".gitignore", "investigations/\n")],
        ) else {
            return;
        };
        let runs = runs("named");
        let room = Room::open(&dir, &runs, "r").unwrap();
        let named = [PathBuf::from("investigations/r.md")];
        let task = room.copy("t", &[]).unwrap();
        write(&task.folder().join("investigations/r.md"), "report\n");
        let patch = task.patch(&named).unwrap();
        let together = put_together(&room, &[("T".to_string(), &patch)], &named).unwrap();
        assert!(together.left.is_empty());
        let changes = together.changes;
        assert_eq!(changes.files.len(), 1);
        assert_eq!(changes.files[0].path, PathBuf::from("investigations/r.md"));
        assert_eq!(changes.files[0].letter(), 'A');
        assert!(!dir.join("investigations").exists());
        let applied = apply(&changes, &HashMap::new(), delete);
        assert_eq!(
            applied,
            [(
                dir.join("investigations/r.md"),
                Applied::Written { merged: false }
            )]
        );
        assert_eq!(read(&dir.join("investigations/r.md")), "report\n");
        room.clear().unwrap();
    }
}
