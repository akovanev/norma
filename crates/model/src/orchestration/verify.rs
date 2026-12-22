//! What Norma checks of a run's work itself, apart from what the workers
//! say of it.
//!
//! A worker that ended well has finished; that is all its end says. What
//! is here is worked out without asking any model: whether the changes a
//! task made are in the result put together ([`delivered`]: the lines it
//! added are there and the lines it took out are gone, counted against
//! the file as the task found it), which of the files its plan named it
//! left alone ([`untouched`]), which places a report names that are not
//! in the project ([`cited`]), and how the commands a worker ran ended
//! ([`Ran`], [`commands_note`]).
//!
//! A [`Verdict`] is never more than that: `Verified` says the work is
//! where it should be, not that it is right. Knows nothing about the UI.
//! [`cited`] reads the disk. Whatever the text, an answer, not a panic.

use std::{
    collections::HashMap,
    fs,
    path::{Component, Path, PathBuf},
};

use crate::code_link::{self, Target};

/// What Norma found when it checked something itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// It was checked, and it holds: what was checked.
    Verified(String),
    /// It can't be told either way: why.
    Inconclusive(String),
    /// It was checked, and it does not hold: what is wrong.
    Failed(String),
}

impl Verdict {
    /// What was checked, or what is in doubt or wrong.
    pub fn why(&self) -> &str {
        match self {
            Verdict::Verified(why) | Verdict::Inconclusive(why) | Verdict::Failed(why) => why,
        }
    }

    /// As it is said in a word or two.
    pub fn label(&self) -> &'static str {
        match self {
            Verdict::Verified(_) => "verified",
            Verdict::Inconclusive(_) => "not verified",
            Verdict::Failed(_) => "failed",
        }
    }

    /// Its mark: a tick only for what was verified.
    pub fn mark(&self) -> &'static str {
        match self {
            Verdict::Verified(_) => "✓",
            Verdict::Inconclusive(_) => "?",
            Verdict::Failed(_) => "✗",
        }
    }

    pub fn is_verified(&self) -> bool {
        matches!(self, Verdict::Verified(_))
    }

    /// The mark, the label and why: `? not verified: …`.
    pub fn said(&self) -> String {
        format!("{} {}: {}", self.mark(), self.label(), self.why())
    }
}

/// A task whose work is offered with the result, and what Norma found
/// of it: whether its changes are there, and what else is in doubt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Delivered {
    pub title: String,
    /// Its work collided with the rest and was given to the integrator,
    /// whose work was kept: whether it was brought in is the verdict.
    pub collided: bool,
    pub verdict: Verdict,
}

/// A command a worker ran, and how it ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ran {
    pub line: String,
    /// Whether it ended with an error, as its tool said; `None` when
    /// nothing was heard of its end.
    pub failed: Option<bool>,
}

/// The commands of `ran`, each once, as it ended the last time it was
/// run: one that failed and passed when run again has passed.
pub fn last_runs(ran: &[Ran]) -> Vec<Ran> {
    let mut last: Vec<Ran> = Vec::new();
    for run in ran {
        match last.iter_mut().find(|kept| kept.line == run.line) {
            Some(kept) => kept.failed = run.failed,
            None => last.push(run.clone()),
        }
    }
    last
}

/// The commands of `ran` that ended with an error the last time they
/// were run, as they are said: `` `cargo test` ``.
pub fn failed_commands(ran: &[Ran]) -> Vec<String> {
    last_runs(ran)
        .iter()
        .filter(|run| run.failed == Some(true))
        .map(|run| format!("`{}`", one_line(&run.line)))
        .collect()
}

/// A command on one line, cut where it is long.
fn one_line(text: &str) -> String {
    let line = text.lines().next().unwrap_or("").trim();
    let mut cut: String = line.chars().take(80).collect();
    if cut.len() < line.len() || text.trim().lines().count() > 1 {
        cut.push('…');
    }
    cut
}

/// What is said of the commands run on the result put together, and
/// whether it is a warning: `None` when nobody worked on the result, else
/// what the integrator ran there. Never that checks passed: which
/// commands are checks is not known.
pub fn commands_note(ran: Option<&[Ran]>) -> (bool, String) {
    let Some(ran) = ran else {
        return (
            true,
            "No command was run on the result put together: no test or build confirms it."
                .to_string(),
        );
    };
    let last = last_runs(ran);
    if last.is_empty() {
        return (
            true,
            "The integrator ran no command on the result: no test or build confirms it."
                .to_string(),
        );
    }
    let failed = failed_commands(ran);
    let unknown = unheard(ran);
    let count = match last.len() {
        1 => "1 command".to_string(),
        many => format!("{many} commands"),
    };
    let mut note = format!("The integrator ran {count} on the result");
    if !failed.is_empty() {
        note.push_str(&format!(
            "; ended with an error and not run again: {}.",
            failed.join(", ")
        ));
    } else if unknown == 0 {
        note.push_str(
            " and none ended with an error. Whether they were the project's checks is not \
             known.",
        );
    } else {
        note.push('.');
    }
    if unknown > 0 {
        note.push_str(&format!(" How {unknown} of them ended was not heard."));
    }
    (!failed.is_empty() || unknown > 0, note)
}

/// How many of the commands of `ran` were not heard to end, the last
/// time they were run.
pub fn unheard(ran: &[Ran]) -> usize {
    last_runs(ran)
        .iter()
        .filter(|run| run.failed.is_none())
        .count()
}

/// One file a task changed: as the task found it, as the task left it,
/// and as it is in the result. `None` is a file that is not there.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Sides {
    pub path: PathBuf,
    pub base: Option<Vec<u8>>,
    pub task: Option<Vec<u8>>,
    pub now: Option<Vec<u8>>,
}

/// How many times each line of `text` is in it: blank lines aside, and
/// whatever blanks a line ends with.
fn counts(text: &str) -> HashMap<&str, usize> {
    let mut counts = HashMap::new();
    for line in text.lines() {
        let line = line.trim_end();
        if !line.trim().is_empty() {
            *counts.entry(line).or_insert(0) += 1;
        }
    }
    counts
}

/// The lines of `bytes` counted, if they are text.
fn text(bytes: &[u8]) -> Option<HashMap<&str, usize>> {
    std::str::from_utf8(bytes).ok().map(counts)
}

/// Of one file: how many lines the task added or took out, and how many
/// of those are so in the result. A file that is not text, one the task
/// deleted, and a change of blank lines or of order alone count as one.
fn file_delivery(side: &Sides) -> (usize, usize) {
    let Some(task) = &side.task else {
        return (1, usize::from(side.now.is_none()));
    };
    let Some(now) = &side.now else {
        return (1, 0);
    };
    let whole = (1, usize::from(now == task));
    let base = match &side.base {
        None => Some(HashMap::new()),
        Some(base) => text(base),
    };
    let (Some(base), Some(task), Some(now)) = (base, text(task), text(now)) else {
        return whole;
    };
    let of = |counts: &HashMap<&str, usize>, line: &str| counts.get(line).copied().unwrap_or(0);
    let (mut wanted, mut met) = (0, 0);
    for (line, in_task) in &task {
        let in_base = of(&base, line);
        if *in_task > in_base {
            let added = in_task - in_base;
            wanted += added;
            met += added.min(of(&now, line).saturating_sub(in_base));
        }
    }
    for (line, in_base) in &base {
        let in_task = of(&task, line);
        if *in_base > in_task {
            let taken = in_base - in_task;
            wanted += taken;
            met += taken.min(in_base.saturating_sub(of(&now, line)));
        }
    }
    if wanted == 0 { whole } else { (wanted, met) }
}

/// The paths of `paths` as they are said, at most three of them.
fn named(paths: &[&Path]) -> String {
    let mut said: Vec<String> = paths
        .iter()
        .take(3)
        .map(|path| format!("`{}`", path.to_string_lossy().replace('\\', "/")))
        .collect();
    if paths.len() > 3 {
        said.push(format!("and {} more", paths.len() - 3));
    }
    said.join(", ")
}

/// Whether the changes a task made to `files` are in the result: all of
/// the lines it added there and all it took out gone is verified; none
/// is failed; some is inconclusive, since lines that collide may have
/// been rewritten to fit, or left out.
pub fn delivered(files: &[Sides]) -> Verdict {
    if files.is_empty() {
        return Verdict::Inconclusive("It changed no file to look for.".to_string());
    }
    let (mut wanted, mut met) = (0, 0);
    let mut short = Vec::new();
    for side in files {
        let (file_wanted, file_met) = file_delivery(side);
        wanted += file_wanted;
        met += file_met;
        if file_met < file_wanted {
            short.push(side.path.as_path());
        }
    }
    let lines = |count: usize| match count {
        1 => "1 line".to_string(),
        many => format!("{many} lines"),
    };
    if met == wanted {
        Verdict::Verified(format!(
            "The {} it added or took out {} so in the result.",
            lines(wanted),
            if wanted == 1 { "is" } else { "are" }
        ))
    } else if met == 0 {
        Verdict::Failed(format!(
            "None of the {} it added or took out is so in the result ({}).",
            lines(wanted),
            named(&short)
        ))
    } else {
        Verdict::Inconclusive(format!(
            "{} of the {} it added or took out are not so in the result ({}): rewritten to \
             fit, or left out.",
            wanted - met,
            lines(wanted),
            named(&short)
        ))
    }
}

/// A path as it is compared: its plain parts, with `/` between them.
fn plain(path: &Path) -> String {
    path.components()
        .filter_map(|part| match part {
            Component::Normal(part) => Some(part.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// Of `expected` (the files a task's plan named for it, from the user's
/// folder on), those that are not among `changed` (the files it changed,
/// from the top of its work tree on, where the user's folder is at
/// `prefix`).
pub fn untouched(expected: &[String], changed: &[PathBuf], prefix: &Path) -> Vec<String> {
    let changed: Vec<String> = changed.iter().map(|path| plain(path)).collect();
    let mut left: Vec<String> = Vec::new();
    for file in expected {
        let from_top = plain(&prefix.join(file));
        if !from_top.is_empty() && !changed.contains(&from_top) && !left.contains(file) {
            left.push(file.clone());
        }
    }
    left
}

/// The files a report names in code (`` `src/a.rs:12` ``): how many, and
/// those that are in none of `folders` (or whose line is past the file's
/// end), as they are said. Blocking.
pub fn cited(report: &str, folders: &[&Path]) -> (usize, Vec<String>) {
    let mut seen: Vec<&str> = Vec::new();
    let mut missing = Vec::new();
    for (at, code) in report.split('`').enumerate() {
        if at % 2 == 0 || code.contains('\n') || seen.contains(&code) {
            continue;
        }
        let Some(Target::File { path, line, .. }) = code_link::of_code(code) else {
            continue;
        };
        seen.push(code);
        let written = Path::new(&path);
        let found = if written.is_absolute() {
            written.is_file().then(|| written.to_path_buf())
        } else {
            folders
                .iter()
                .map(|folder| folder.join(written))
                .find(|path| path.is_file())
        };
        match (found, line) {
            (None, _) => missing.push(format!("`{code}`")),
            (Some(found), Some(line)) => {
                let lines =
                    fs::read(&found).map_or(0, |bytes| bytes.split(|byte| *byte == b'\n').count());
                if line > lines {
                    missing.push(format!("`{code}` (the file has {lines} lines)"));
                }
            }
            (Some(_), None) => {}
        }
    }
    (seen.len(), missing)
}

/// What is said of a report: it is taken on its word, with what there is
/// to go by: `tools`, how many tools its worker used, and the places it
/// names (`cited`). Never verified: nothing checks what a report says.
pub fn report_verdict(tools: usize, cited: &(usize, Vec<String>)) -> Verdict {
    let mut why = "What a report says is not checked.".to_string();
    if tools == 0 {
        why.push_str(" Its worker used no tool, so it may not have looked.");
    }
    match cited {
        (0, _) => why.push_str(" It names no file to look for."),
        (count, missing) if missing.is_empty() => why.push_str(&match count {
            1 => " The file it names is there.".to_string(),
            many => format!(" The {many} places it names are there."),
        }),
        (count, missing) => why.push_str(&format!(
            " Of the {count} it names, not in the project: {}.",
            missing.join(", ")
        )),
    }
    Verdict::Inconclusive(why)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn side(path: &str, base: Option<&str>, task: Option<&str>, now: Option<&str>) -> Sides {
        let bytes = |text: Option<&str>| text.map(|text| text.as_bytes().to_vec());
        Sides {
            path: PathBuf::from(path),
            base: bytes(base),
            task: bytes(task),
            now: bytes(now),
        }
    }

    #[test]
    fn work_that_is_all_in_the_result_is_verified() {
        // Its line is there beside another task's, and the line it took
        // out is gone.
        let verdict = delivered(&[side(
            "README.md",
            Some("hi\n"),
            Some("by two\n"),
            Some("by one\nby two\n"),
        )]);
        assert_eq!(
            verdict,
            Verdict::Verified("The 2 lines it added or took out are so in the result.".to_string())
        );
        // A new file, and one deleted.
        assert!(
            delivered(&[
                side("new.rs", None, Some("fn a() {}\n"), Some("fn a() {}\n")),
                side("old.rs", Some("x\n"), None, None),
            ])
            .is_verified()
        );
        // Line endings and blanks at the end of a line do not matter.
        assert!(
            delivered(&[side("a", Some("1\n"), Some("1\n2\n"), Some("1\r\n2  \r\n"))])
                .is_verified()
        );
    }

    #[test]
    fn work_that_is_not_in_the_result_has_failed() {
        // The integrator made another file and left this one alone.
        let verdict = delivered(&[side(
            "README.md",
            Some("hi\n"),
            Some("by two\n"),
            Some("hi\n"),
        )]);
        assert!(
            matches!(&verdict, Verdict::Failed(why) if why.contains("None of the 2 lines") && why.contains("`README.md`")),
            "{verdict:?}"
        );
        // A file it made that is not there, one it deleted that still is.
        assert!(matches!(
            delivered(&[side("new.rs", None, Some("a\n"), None)]),
            Verdict::Failed(_)
        ));
        assert!(matches!(
            delivered(&[side("old.rs", Some("a\n"), None, Some("a\n"))]),
            Verdict::Failed(_)
        ));
    }

    #[test]
    fn work_that_is_partly_in_the_result_is_not_verified() {
        // Of three lines added, one was left out.
        let verdict = delivered(&[
            side("a.rs", Some("1\n"), Some("1\n2\n3\n"), Some("1\n2\n3\n")),
            side("b.rs", Some("x\n"), Some("x\ny\n"), Some("x\n")),
        ]);
        assert!(
            matches!(&verdict, Verdict::Inconclusive(why) if why.starts_with("1 of the 3 lines") && why.contains("`b.rs`") && !why.contains("a.rs")),
            "{verdict:?}"
        );
        assert_eq!(verdict.label(), "not verified");
        assert_eq!(verdict.mark(), "?");
        // A line that was there already does not stand for one added.
        assert!(!delivered(&[side("a", Some("}\n"), Some("}\n}\n"), Some("}\n"))]).is_verified());
        // Nor does a line the result still has stand for one taken out.
        assert!(
            !delivered(&[side("a", Some("a\na\n"), Some("a\n"), Some("a\na\n"))]).is_verified()
        );
    }

    #[test]
    fn what_is_not_text_is_compared_whole() {
        let bytes = |bytes: &[u8]| Some(bytes.to_vec());
        let picture = |now: &[u8]| Sides {
            path: PathBuf::from("a.png"),
            base: bytes(&[0xff, 0x00]),
            task: bytes(&[0xff, 0x01]),
            now: bytes(now),
        };
        assert!(delivered(&[picture(&[0xff, 0x01])]).is_verified());
        assert!(matches!(
            delivered(&[picture(&[0xff, 0x02])]),
            Verdict::Failed(_)
        ));
        // Blank lines alone: the same bytes, or not.
        assert!(delivered(&[side("a", Some("1\n"), Some("1\n\n"), Some("1\n\n"))]).is_verified());
        assert!(!delivered(&[side("a", Some("1\n"), Some("1\n\n"), Some("1\n"))]).is_verified());
        assert!(matches!(delivered(&[]), Verdict::Inconclusive(_)));
    }

    #[test]
    fn a_command_counts_as_it_ended_last() {
        let ran = |line: &str, failed| Ran {
            line: line.to_string(),
            failed,
        };
        // Failed, fixed, passed: not a failure. Failed last: one.
        let fixed = [
            ran("cargo test", Some(true)),
            ran("cargo build", Some(false)),
            ran("cargo test", Some(false)),
        ];
        assert!(failed_commands(&fixed).is_empty());
        let (warn, note) = commands_note(Some(&fixed));
        assert!(!warn);
        assert!(note.contains("ran 2 commands"), "{note}");
        assert!(!note.contains("passed"), "{note}");
        let broken = [
            ran("cargo test", Some(false)),
            ran("cargo test", Some(true)),
        ];
        assert_eq!(failed_commands(&broken), ["`cargo test`"]);
        let (warn, note) = commands_note(Some(&broken));
        assert!(warn);
        assert!(note.contains("`cargo test`"), "{note}");
        // One whose end was not heard is not one that ended well.
        let unknown = [ran("cargo build", Some(false)), ran("cargo test", None)];
        let (warn, note) = commands_note(Some(&unknown));
        assert!(warn);
        assert!(!note.contains("none ended with an error"), "{note}");
        assert!(
            note.contains("How 1 of them ended was not heard."),
            "{note}"
        );
        // None run, by the integrator or at all, is said, as a warning.
        assert!(commands_note(Some(&[])).0);
        assert!(commands_note(None).0);
        // A long command of several lines is cut, between letters.
        let long = format!("{}\nmore", "é".repeat(200));
        let said = failed_commands(&[ran(&long, Some(true))]);
        assert!(said[0].ends_with("…`"), "{said:?}");
    }

    #[test]
    fn the_files_a_plan_named_that_were_left_alone_are_told() {
        let expected = ["src/a.rs".to_string(), "./src/b.rs".to_string()];
        let changed = [PathBuf::from("app/src/a.rs"), PathBuf::from("app/c.rs")];
        assert_eq!(
            untouched(&expected, &changed, Path::new("app")),
            ["./src/b.rs"]
        );
        assert!(untouched(&expected[..1], &changed, Path::new("app")).is_empty());
        assert!(untouched(&[String::new()], &changed, Path::new("")).is_empty());
    }

    #[test]
    fn a_report_is_never_verified_and_says_what_it_names_that_is_not_there() {
        let dir = std::env::temp_dir().join(format!("norma-verify-{}", std::process::id()));
        fs::remove_dir_all(&dir).ok();
        fs::create_dir_all(dir.join("src")).unwrap();
        fs::write(dir.join("src/a.rs"), "one\ntwo\n").unwrap();
        let report = "It is in `src/a.rs:2`, used by `src/gone.rs` and `src/a.rs:90`; see \
                      `src/a.rs:2` and `draw()`.";
        let found = cited(report, &[&dir]);
        assert_eq!(found.0, 3);
        assert_eq!(found.1.len(), 2, "{found:?}");
        assert!(found.1[0].contains("src/gone.rs"));
        assert!(found.1[1].contains("src/a.rs:90"));
        let verdict = report_verdict(3, &found);
        assert!(
            matches!(&verdict, Verdict::Inconclusive(why) if why.contains("not in the project") && why.contains("gone.rs")),
            "{verdict:?}"
        );
        // All there, or nothing named, or no tool used: still not verified.
        let good = report_verdict(2, &cited("See `src/a.rs:1`.", &[&dir]));
        assert!(
            matches!(&good, Verdict::Inconclusive(why) if why.contains("is there")),
            "{good:?}"
        );
        let bare = report_verdict(0, &cited("It is 42.", &[&dir]));
        assert!(
            matches!(&bare, Verdict::Inconclusive(why) if why.contains("used no tool") && why.contains("names no file")),
            "{bare:?}"
        );
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn every_start_of_a_report_is_read() {
        let report = "Читаю `src/é.rs:1` — и `a.rs` ``` `b.rs:2\n` `c.rs#L3` é";
        let folder = std::env::temp_dir();
        for end in 0..=report.len() {
            if report.is_char_boundary(end) {
                cited(&report[..end], &[&folder]);
            }
        }
    }
}
