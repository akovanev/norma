//! What git says about the open folders: which files are changed, staged,
//! new or ignored, and on which branch. Also staging and unstaging, taking
//! changes back, committing and pushing.
//!
//! All of it asks the `git` program, so everything here is blocking; call
//! it from a background thread. Without git installed there is simply no
//! status.
//!
//! Two spellings of one place. Git names the top of the work tree with
//! symbolic links followed (`/private/var/…` for `/var/…` on macOS), while
//! the editor names files by the folder as it was opened. So everything is
//! kept by its path inside the work tree, and a path coming in may start
//! with either spelling. Paths going out ([`Entry::path`]) are spelled as
//! the opened folder is whenever that can be told, so they compare equal to
//! the editor's own; [`RepoStatus::root`] stays as git reports it.

use std::{
    borrow::Cow,
    collections::HashMap,
    fs,
    io::{self, BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

use crate::buffer::MAX_FILE_SIZE;

/// How a file differs from what git has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Change {
    /// The contents changed, or what kind of file it is.
    Modified,
    /// New, and git has been told of it. A copy counts as new.
    Added,
    Deleted,
    /// Moved or renamed; [`Entry::renamed_from`] says from where.
    Renamed,
    /// New, and git has not been told of it.
    Untracked,
    /// A merge left it for the user to settle.
    Conflicted,
}

impl Change {
    /// The letter shown next to the file, as VS Code has them.
    pub fn letter(self) -> char {
        match self {
            Change::Modified => 'M',
            Change::Added => 'A',
            Change::Deleted => 'D',
            Change::Renamed => 'R',
            Change::Untracked => 'U',
            Change::Conflicted => 'C',
        }
    }

    /// What a folder shows for this change to something inside it: a folder
    /// with a deleted or renamed file in it is a modified folder.
    fn in_folder(self) -> Change {
        match self {
            Change::Deleted | Change::Renamed => Change::Modified,
            other => other,
        }
    }

    /// Which of two changes a folder shows: the one with more weight.
    fn weight(self) -> u8 {
        match self {
            Change::Conflicted => 3,
            Change::Modified | Change::Deleted | Change::Renamed => 2,
            Change::Added => 1,
            Change::Untracked => 0,
        }
    }
}

/// One changed file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Where it is, in full. For an untracked folder with a repository of
    /// its own inside, the folder.
    pub path: PathBuf,
    /// How what is staged differs from the last commit.
    pub staged: Option<Change>,
    /// How the file on disk differs from what is staged. Untracked and
    /// conflicted files are here, never in `staged`.
    pub unstaged: Option<Change>,
    /// Where a renamed file was before.
    pub renamed_from: Option<PathBuf>,
}

impl Entry {
    /// The one change to show where there is room for one: a conflict
    /// before all, then what is not staged, then what is.
    pub fn change(&self) -> Change {
        shown(self.staged, self.unstaged).unwrap_or(Change::Modified)
    }
}

/// What the tree shows for one row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathState {
    /// Git is told to leave it alone (`.gitignore`).
    Ignored,
    Changed(Change),
}

/// What git says about one work tree, as it was when asked.
#[derive(Debug, Clone)]
pub struct RepoStatus {
    /// The top folder of the work tree, as git reports it: with symbolic
    /// links followed. Pass it to [`stage`] and [`unstage`].
    pub root: PathBuf,
    /// The branch being worked on. `None` when no branch is checked out
    /// (a detached head); `head` then says which commit.
    pub branch: Option<String>,
    /// The start of the name of the commit being worked on. `None` before
    /// the first commit.
    pub head: Option<String>,
    /// The branch elsewhere that this one follows (`origin/main`), if it
    /// follows one.
    pub upstream: Option<String>,
    /// How many commits this branch has that the one it follows has not:
    /// what a push would send.
    pub ahead: usize,
    /// How many commits the branch it follows has that this one has not.
    pub behind: usize,
    /// The branch it follows is there to count against. It is not yet
    /// right after an empty repository was cloned, or once it was deleted.
    counted: bool,
    /// Every changed file, in order of path.
    pub entries: Vec<Entry>,
    /// The folders a path may start with, each with where it is inside the
    /// work tree; the spelling to give out first.
    bases: Vec<(PathBuf, PathBuf)>,
    /// The change shown for each changed file, by its path inside the work
    /// tree.
    files: HashMap<PathBuf, Change>,
    /// The change shown for each folder with something changed inside it.
    /// The top folder is the empty path.
    folders: HashMap<PathBuf, Change>,
    /// What git reported as a whole: ignored files and folders, and
    /// untracked folders it did not look into. All inside them is the same.
    whole: HashMap<PathBuf, PathState>,
}

impl RepoStatus {
    /// The status of the work tree at `root`, of which the folder `opened`
    /// is `prefix` deep inside, from what git printed.
    fn new(root: PathBuf, opened: &Path, prefix: &Path, parsed: Parsed) -> Self {
        let mut status = Self {
            bases: bases(&root, opened, prefix),
            root,
            branch: parsed.branch,
            head: parsed.head,
            upstream: parsed.upstream,
            ahead: parsed.ahead,
            behind: parsed.behind,
            counted: parsed.counted,
            entries: Vec::new(),
            files: HashMap::new(),
            folders: HashMap::new(),
            whole: HashMap::new(),
        };
        for path in parsed.ignored {
            status.whole.insert(path, PathState::Ignored);
        }
        let mut records = parsed.records;
        records.sort_by(|a, b| a.path.cmp(&b.path));
        for record in records {
            status.add(record);
        }
        status
    }

    /// Takes in one changed file.
    fn add(&mut self, record: Record) {
        let Some(change) = shown(record.staged, record.unstaged) else {
            return;
        };
        for folder in record.path.ancestors().skip(1) {
            let inside = change.in_folder();
            match self.folders.get_mut(folder) {
                Some(known) if known.weight() >= inside.weight() => {}
                Some(known) => *known = inside,
                None => {
                    self.folders.insert(folder.to_path_buf(), inside);
                }
            }
        }
        self.entries.push(Entry {
            path: self.absolute(&record.path),
            staged: record.staged,
            unstaged: record.unstaged,
            renamed_from: record.renamed_from.map(|from| self.absolute(&from)),
        });
        if record.folder {
            self.whole.insert(record.path, PathState::Changed(change));
        } else {
            self.files.insert(record.path, change);
        }
    }

    /// What the tree shows for `path`, if anything.
    ///
    /// A file shows its own change: a conflict before all, then what is
    /// not staged, then what is. A folder shows the weightiest change of
    /// anything inside it (conflicted, then modified, which stands for
    /// deleted and renamed too, then added, then untracked). Everything in
    /// an ignored folder is ignored, the folder included.
    ///
    /// Takes a few lookups by the depth of the path, however many files
    /// are changed.
    pub fn state_of(&self, path: &Path, is_dir: bool) -> Option<PathState> {
        let path = self.relative(path)?;
        if !self.whole.is_empty() {
            let reported = path.ancestors().find_map(|at| self.whole.get(at));
            if reported.is_some() {
                return reported.copied();
            }
        }
        let path = path.as_ref();
        let change = if is_dir {
            // A folder git lists as if it were a file is a submodule.
            self.folders.get(path).or_else(|| self.files.get(path))
        } else {
            self.files.get(path)
        };
        change.copied().map(PathState::Changed)
    }

    /// The files with something staged.
    pub fn staged(&self) -> impl Iterator<Item = &Entry> {
        self.entries.iter().filter(|entry| entry.staged.is_some())
    }

    /// The files with something not staged, untracked and conflicted ones
    /// included.
    pub fn unstaged(&self) -> impl Iterator<Item = &Entry> {
        self.entries.iter().filter(|entry| entry.unstaged.is_some())
    }

    /// Whether a push has something to do: there are commits to send, or
    /// the branch has a commit and is nowhere else yet.
    pub fn can_push(&self) -> bool {
        if self.upstream.is_some() && self.counted {
            self.ahead > 0
        } else {
            self.branch.is_some() && self.head.is_some()
        }
    }

    /// Whether a pull has somewhere to pull from: the branch follows one.
    /// What it would bring is only known after asking the remote, so
    /// `behind` may say 0 and a pull still bring something.
    pub fn can_pull(&self) -> bool {
        self.upstream.is_some()
    }

    /// Whether `path` is inside this work tree (or is its top folder).
    pub fn contains(&self, path: &Path) -> bool {
        self.relative(path).is_some()
    }

    /// Where `path` is inside the work tree, for a path in either spelling
    /// of it; the empty path for the top folder. `None` for a path outside.
    pub fn relative<'a>(&self, path: &'a Path) -> Option<Cow<'a, Path>> {
        self.bases.iter().find_map(|(base, at)| {
            let rest = path.strip_prefix(base).ok()?;
            Some(if at.as_os_str().is_empty() {
                Cow::Borrowed(rest)
            } else if rest.as_os_str().is_empty() {
                Cow::Owned(at.clone())
            } else {
                Cow::Owned(at.join(rest))
            })
        })
    }

    /// The full path of what is at `relative` inside the work tree, spelled
    /// as the opened folder is where that can be told.
    fn absolute(&self, relative: &Path) -> PathBuf {
        for (base, at) in &self.bases {
            match relative.strip_prefix(at) {
                Ok(rest) if rest.as_os_str().is_empty() => return base.clone(),
                Ok(rest) => return base.join(rest),
                Err(_) => {}
            }
        }
        self.root.join(relative)
    }
}

/// The one change to show for a file.
fn shown(staged: Option<Change>, unstaged: Option<Change>) -> Option<Change> {
    if staged == Some(Change::Conflicted) {
        return staged;
    }
    unstaged.or(staged)
}

/// The folders a path in the work tree may start with, each with where it
/// is inside the work tree. First the top folder spelled as `opened` is:
/// `opened` without the `prefix` at its end. That can't be told when
/// `opened` is a link to a folder deeper in the work tree; `opened` itself
/// still can be recognised then, and comes next. Last the top folder as git
/// spells it.
fn bases(root: &Path, opened: &Path, prefix: &Path) -> Vec<(PathBuf, PathBuf)> {
    let mut bases = Vec::new();
    if opened.ends_with(prefix) {
        let mut top = opened.to_path_buf();
        for _ in prefix.components() {
            top.pop();
        }
        bases.push((top, PathBuf::new()));
    }
    for base in [
        (opened.to_path_buf(), prefix.to_path_buf()),
        (root.to_path_buf(), PathBuf::new()),
    ] {
        if !bases.contains(&base) {
            bases.push(base);
        }
    }
    bases
}

/// What git says about the work tree that `folder` is in: the whole of it,
/// also when `folder` is only a part. `None` when `folder` is not in a work
/// tree, or git is not installed. Blocking.
pub fn status(folder: &Path) -> io::Result<Option<RepoStatus>> {
    let Some((root, prefix)) = work_tree(folder)? else {
        return Ok(None);
    };
    // Untracked files are listed one by one (`all`), as the list of changes
    // shows them. Ignored ones only as far as a rule names them
    // (`matching`): an ignored folder is one line, not its every file.
    let listed = run(git(&root).args([
        "--no-optional-locks",
        "status",
        "--porcelain=v2",
        "-z",
        "--branch",
        "--ignored=matching",
        "--untracked-files=all",
    ]))?;
    let Some(listed) = listed else {
        return Ok(None);
    };
    if !listed.status.success() {
        return Err(failure(&listed));
    }
    let parsed = parse(&listed.stdout);
    Ok(Some(RepoStatus::new(root, folder, &prefix, parsed)))
}

/// The top folder of the work tree `folder` is in, as git spells it, and
/// where `folder` is inside it. `None` when it is in none, or without git.
fn work_tree(folder: &Path) -> io::Result<Option<(PathBuf, PathBuf)>> {
    let found = run(git(folder).args(["rev-parse", "--show-toplevel", "--show-prefix"]))?;
    let Some(found) = found else {
        return Ok(None);
    };
    if !found.status.success() {
        // No repository here; or one without a work tree, or the inside of
        // a `.git` folder. `LC_ALL=C` keeps the words in English.
        let said = String::from_utf8_lossy(&found.stderr);
        let no_work_tree = ["not a git repository", "must be run in a work tree"]
            .iter()
            .any(|words| said.contains(words));
        return if no_work_tree || !folder.is_dir() {
            Ok(None)
        } else {
            Err(failure(&found))
        };
    }
    // Two lines: the top folder, then the way down from it to `folder`,
    // which is empty at the top.
    let mut lines = found.stdout.split(|byte| *byte == b'\n');
    let root = lines.next().unwrap_or_default();
    let prefix = lines.next().unwrap_or_default();
    if root.is_empty() {
        return Ok(None);
    }
    Ok(Some((path_of(root), path_of(prefix))))
}

/// Stages `paths`, in the work tree at `root`: what they are now is what
/// the next commit takes. Blocking.
pub fn stage(root: &Path, paths: &[PathBuf]) -> io::Result<()> {
    with_paths(root, &["add", "--"], paths)
}

/// Takes `paths` out of what is staged, in the work tree at `root`. The
/// files themselves are left as they are. For a staged rename give both
/// [`Entry::path`] and [`Entry::renamed_from`], or the removal of the old
/// name stays staged. Blocking.
pub fn unstage(root: &Path, paths: &[PathBuf]) -> io::Result<()> {
    if paths.is_empty() {
        return Ok(());
    }
    if has_commits(root)? {
        with_paths(root, &["restore", "--staged", "--"], paths)
    } else {
        // Before the first commit there is nothing to restore from; the
        // paths are taken out of the index instead. `--cached` keeps the
        // files; `-f` is for one changed again after it was staged.
        let forget = ["rm", "--cached", "-r", "-f", "-q", "--ignore-unmatch", "--"];
        with_paths(root, &forget, paths)
    }
}

/// Takes back the changes to `paths` that are not staged, in the work tree
/// at `root`: each file is again as it is staged, or as it was committed
/// when nothing of it is staged. A deleted file comes back. What was changed
/// is lost for good. Not for files git knows nothing of, which it can't
/// bring back. Blocking.
pub fn discard(root: &Path, paths: &[PathBuf]) -> io::Result<()> {
    with_paths(root, &["restore", "--worktree", "--"], paths)
}

/// Commits what is staged in the work tree at `root`, with `message`. With
/// `all`, every change is staged first, new files included, but only if
/// nothing is staged now: what the caller knew of the index may be out of
/// date, and something staged meanwhile means that only it is to go in.
/// Blocking.
pub fn commit(root: &Path, message: &str, all: bool) -> io::Result<()> {
    if all && !has_staged(root)? {
        done(git(root).args(["add", "--all"]))?;
    }
    done(git(root).args(["commit", "--quiet", "--message", message]))
}

/// Sends the commits of the branch being worked on, in the work tree at
/// `root`, to the branch it follows. A branch that follows none is sent to
/// the remote `origin`, or to the only remote there is, and follows that
/// from then on. Blocking, for as long as the network takes.
pub fn push(root: &Path) -> io::Result<()> {
    let follows = run(git(root).args(["rev-parse", "--verify", "--quiet", "@{upstream}"]))?
        .ok_or_else(no_git)?
        .status
        .success();
    if follows {
        return done(online(root).arg("push"));
    }
    let branch =
        run(git(root).args(["symbolic-ref", "--quiet", "--short", "HEAD"]))?.ok_or_else(no_git)?;
    if !branch.status.success() {
        return Err(io::Error::other("No branch is checked out to push."));
    }
    let branch = String::from_utf8_lossy(&branch.stdout).trim().to_string();
    let remotes = run(git(root).arg("remote"))?.ok_or_else(no_git)?;
    let remotes = String::from_utf8_lossy(&remotes.stdout);
    let remotes: Vec<&str> = remotes.lines().collect();
    let remote = match remotes.as_slice() {
        [only] => only,
        all => all
            .iter()
            .find(|name| **name == "origin")
            .ok_or_else(|| io::Error::other("There is no remote named origin to push to."))?,
    };
    done(online(root).args(["push", "--set-upstream", remote, &branch]))
}

/// Brings the commits of the branch followed into the branch being worked
/// on, in the work tree at `root`, only if that is a fast-forward: never a
/// merge commit and never a rebase, whatever git is set to do. When it is
/// not possible (the branches have gone apart, or a changed file is in the
/// way) nothing is changed and the error is what git says. Blocking, for as
/// long as the network takes.
pub fn pull(root: &Path) -> io::Result<()> {
    let follows = run(git(root).args(["rev-parse", "--verify", "--quiet", "@{upstream}"]))?
        .ok_or_else(no_git)?
        .status
        .success();
    if !follows {
        return Err(io::Error::other(
            "This branch follows no remote branch to pull from.",
        ));
    }
    done(online(root).args(["pull", "--ff-only", "--no-rebase"]))
}

/// How many characters of a task's title its branch's name takes, at most.
const BRANCH_SLUG: usize = 40;

/// The name of the branch for the work on the task numbered `number`
/// titled `title`: `task-12-fix-save`. The title's ASCII letters and
/// digits in lower case, each run of anything else one `-`, none at
/// either end, at most [`BRANCH_SLUG`] of them; `task-12` for a title with
/// none. Always a name git takes for a branch.
pub fn branch_name_for(number: u32, title: &str) -> String {
    let mut slug = String::new();
    for c in title.chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c.to_ascii_lowercase());
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    // All ASCII: cut anywhere.
    slug.truncate(BRANCH_SLUG);
    let slug = slug.trim_matches('-');
    if slug.is_empty() {
        format!("task-{number}")
    } else {
        format!("task-{number}-{slug}")
    }
}

/// Makes the branch `name` at the commit checked out in the work tree at
/// `root`, and switches to it (`git switch -c`). No file of the work tree
/// is written: what is changed and not committed stays as it is, carried
/// along. A name git refuses (one that is there, or not a branch's name)
/// is an error, as git says it; so is a folder in no repository. Blocking.
pub fn create_branch(root: &Path, name: &str) -> io::Result<()> {
    // Never taken for an option.
    if name.is_empty() || name.starts_with('-') {
        return Err(io::Error::other(format!("'{name}' is not a branch name.")));
    }
    done(git(root).args(["switch", "--quiet", "-c", name]))
}

/// Which of the texts git keeps of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kept {
    /// What is staged: what the next commit takes. For a file with nothing
    /// staged, that is what the last commit has.
    Index,
    /// What the last commit has.
    Head,
}

/// The text of a file as it is somewhere: as git keeps it, or on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileText {
    Text(String),
    /// Not there: a file git has not been told of, one that is deleted,
    /// one in no repository; or there is no git.
    Missing,
    /// Not text.
    Binary,
    /// Too large to be worth comparing; holds the size in bytes.
    TooLarge(u64),
}

impl FileText {
    /// What `bytes`, the whole of a file, are.
    fn of(bytes: Vec<u8>) -> Self {
        if bytes.len() as u64 > MAX_FILE_SIZE {
            return FileText::TooLarge(bytes.len() as u64);
        }
        if bytes.contains(&0) {
            return FileText::Binary;
        }
        // As a file that is opened: what is not UTF-8 is shown as "�".
        FileText::Text(match String::from_utf8(bytes) {
            Ok(text) => text,
            Err(error) => String::from_utf8_lossy(error.as_bytes()).into_owned(),
        })
    }
}

/// The text git keeps of the file at `file`, a path inside `folder`, which
/// is any folder of a work tree. An error only for what git should have
/// been able to tell and could not. Blocking.
pub fn file_text(folder: &Path, file: &Path, kept: Kept) -> io::Result<FileText> {
    // Git's own way of naming a file in the index or in a commit, from the
    // folder it is run in. It separates folders with `/` on every system.
    let inside: Vec<Cow<str>> = file
        .components()
        .map(|part| part.as_os_str().to_string_lossy())
        .collect();
    let name = format!(
        "{}:./{}",
        match kept {
            Kept::Index => "",
            Kept::Head => "HEAD",
        },
        inside.join("/")
    );
    // The names are given a line each.
    if name.contains('\n') || inside.is_empty() {
        return Ok(FileText::Missing);
    }
    // Asked this way, git says of a file it does not have that it is
    // missing, in so many words whatever the language, and that is not a
    // failure.
    let mut command = git(folder);
    command
        .args(["cat-file", "--batch"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(FileText::Missing),
        Err(error) => return Err(error),
    };
    if let Some(mut names) = child.stdin.take() {
        // Git may have given up already; what it said tells why.
        names.write_all(name.as_bytes()).ok();
        names.write_all(b"\n").ok();
    }
    let Some(said) = child.stdout.take() else {
        return Ok(FileText::Missing);
    };
    let mut said = BufReader::new(said);
    // "<name of the object> <kind> <size>", a line break, then that many
    // bytes; or "<what was asked for> missing".
    let mut heading = Vec::new();
    said.read_until(b'\n', &mut heading)?;
    if heading.is_empty() {
        // Not a word: git gave up, and said why where errors go.
        drop(said);
        let output = child.wait_with_output()?;
        let why = String::from_utf8_lossy(&output.stderr);
        let nothing_kept =
            output.status.success() || why.contains("not a git repository") || !folder.is_dir();
        return if nothing_kept {
            Ok(FileText::Missing)
        } else {
            Err(failure(&output))
        };
    }
    let heading = String::from_utf8_lossy(&heading);
    let mut words = heading.trim_end().rsplitn(3, ' ');
    let size = words.next().and_then(|size| size.parse::<u64>().ok());
    let text = match (size, words.next()) {
        // A file too large to compare is not read at all, and of one that
        // is not text only the start.
        (Some(size), Some("blob")) if size > MAX_FILE_SIZE => Ok(FileText::TooLarge(size)),
        (Some(size), Some("blob")) => text_from(&mut said, size),
        // Missing, or a folder, or a repository inside this one.
        _ => Ok(FileText::Missing),
    };
    // Whatever git still has to say is not waited for.
    drop(said);
    child.kill().ok();
    child.wait().ok();
    text
}

/// How much of the start of a text is looked at to tell that it is not
/// one, before the rest is read.
const SNIFF_LEN: u64 = 8 * 1024;

/// Reads a file of `size` bytes from `from` and says what it is.
fn text_from(mut from: impl Read, size: u64) -> io::Result<FileText> {
    let mut bytes = Vec::with_capacity(size as usize);
    from.by_ref()
        .take(SNIFF_LEN.min(size))
        .read_to_end(&mut bytes)?;
    if bytes.contains(&0) {
        return Ok(FileText::Binary);
    }
    let rest = size.saturating_sub(bytes.len() as u64);
    from.take(rest).read_to_end(&mut bytes)?;
    Ok(FileText::of(bytes))
}

/// The text of the file at `path` as it is on disk. Blocking.
pub fn working_text(path: &Path) -> io::Result<FileText> {
    let size = match fs::metadata(path) {
        Ok(found) if found.is_file() => found.len(),
        // A folder has no text: a repository inside this one is listed as
        // if it were a file.
        Ok(_) => return Ok(FileText::Missing),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(FileText::Missing),
        Err(error) => return Err(error),
    };
    if size > MAX_FILE_SIZE {
        return Ok(FileText::TooLarge(size));
    }
    match fs::File::open(path) {
        Ok(file) => text_from(file, size),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(FileText::Missing),
        Err(error) => Err(error),
    }
}

// ---- Copies of a work tree, for a run of the orchestrator ----

/// What the folder of each copy a run makes starts with, and so the name
/// git keeps it by under `.git/worktrees`.
pub const RUN_COPY: &str = "norma-";

/// The top folder of the work tree `folder` is in, and where `folder` is
/// inside it; `None` when it is in none. Blocking.
pub fn top_of(folder: &Path) -> io::Result<Option<(PathBuf, PathBuf)>> {
    work_tree(folder)
}

/// A commit of the work tree at `top` as it is now: its tracked files
/// with what was changed in them, staged or not (`stash create`, which
/// keeps it nowhere: no stash, no branch, nothing in the folder changes).
/// The commit checked out when nothing was changed; an error for a
/// repository with no commit yet. Blocking.
pub fn snapshot(top: &Path) -> io::Result<String> {
    if !has_commits(top)? {
        return Err(io::Error::other("The repository has no commit yet."));
    }
    // A commit needs a name to be made by, whatever the user has set up:
    // it is never shown, nor kept.
    let made = run(git(top)
        .args(["-c", "user.name=Norma", "-c", "user.email=norma@localhost"])
        .args(["stash", "create"]))?
    .ok_or_else(no_git)?;
    if !made.status.success() {
        return Err(failure(&made));
    }
    let commit = String::from_utf8_lossy(&made.stdout).trim().to_string();
    if !commit.is_empty() {
        return Ok(commit);
    }
    let head =
        run(git(top).args(["rev-parse", "--verify", "HEAD^{commit}"]))?.ok_or_else(no_git)?;
    if !head.status.success() {
        return Err(failure(&head));
    }
    Ok(String::from_utf8_lossy(&head.stdout).trim().to_string())
}

/// The files of the work tree at `top` that git does not know of and
/// does not ignore, from `top` on. Blocking.
pub fn untracked(top: &Path) -> io::Result<Vec<PathBuf>> {
    let listed = run(git(top).args(["ls-files", "--others", "--exclude-standard", "-z"]))?
        .ok_or_else(no_git)?;
    if !listed.status.success() {
        return Err(failure(&listed));
    }
    Ok(listed
        .stdout
        .split(|byte| *byte == 0)
        .filter(|name| !name.is_empty())
        .map(path_of)
        .collect())
}

/// Adds a work tree of the repository at `top` at `at`, of `commit`,
/// on no branch, with none of the repository's hooks run (`no_hooks`, an
/// empty folder, stands for where they are). Blocking.
pub fn add_worktree(top: &Path, at: &Path, commit: &str, no_hooks: &Path) -> io::Result<()> {
    let mut hooks = std::ffi::OsString::from("core.hooksPath=");
    hooks.push(no_hooks);
    done(
        git(top)
            .arg("-c")
            .arg(hooks)
            .args(["worktree", "add", "--detach", "--quiet"])
            .arg(at)
            .arg(commit),
    )
}

/// Takes the work tree at `at` out of the repository at `top`, and its
/// folder with it, whatever is in it. Blocking.
pub fn remove_worktree(top: &Path, at: &Path) -> io::Result<()> {
    done(
        git(top)
            .args(["worktree", "remove", "--force", "--force"])
            .arg(at),
    )
}

/// Forgets the work trees of the repository at `top` whose folders are
/// gone. Blocking.
pub fn prune_worktrees(top: &Path) -> io::Result<()> {
    done(git(top).args(["worktree", "prune"]))
}

/// Stages all there is in the work tree at `at` (what is ignored aside),
/// and says the tree that is now. Blocking.
pub fn note_tree(at: &Path) -> io::Result<String> {
    done(git(at).args(["add", "--all"]))?;
    let tree = run(git(at).arg("write-tree"))?.ok_or_else(no_git)?;
    if !tree.status.success() {
        return Err(failure(&tree));
    }
    Ok(String::from_utf8_lossy(&tree.stdout).trim().to_string())
}

/// Stages all there is in the work tree at `at` that git does not
/// ignore, and of `also` (paths from the top on) what is there, ignored
/// or not.
fn add_all(at: &Path, also: &[PathBuf]) -> io::Result<()> {
    done(git(at).args(["add", "--all"]))?;
    let there: Vec<&PathBuf> = also
        .iter()
        .filter(|path| at.join(path).symlink_metadata().is_ok())
        .collect();
    if there.is_empty() {
        return Ok(());
    }
    done(git(at).args(["add", "--force", "--"]).args(there))
}

/// What differs in the work tree at `at` from `tree` (what is ignored
/// aside, but the files of `also`, from the top on, that are there): a
/// patch that binary files are whole in, and the files it changes, from
/// the top on. Whatever the user set up for diffs, a patch is written one
/// way. Blocking.
pub fn patch_since(at: &Path, tree: &str, also: &[PathBuf]) -> io::Result<(Vec<u8>, Vec<PathBuf>)> {
    add_all(at, also)?;
    let plain = [
        "diff",
        "--cached",
        "--no-color",
        "--no-ext-diff",
        "--no-renames",
        "--src-prefix=a/",
        "--dst-prefix=b/",
    ];
    let patch = run(git(at).args(plain).arg("--binary").arg(tree))?.ok_or_else(no_git)?;
    if !patch.status.success() {
        return Err(failure(&patch));
    }
    let names =
        run(git(at).args(plain).args(["--name-only", "-z"]).arg(tree))?.ok_or_else(no_git)?;
    if !names.status.success() {
        return Err(failure(&names));
    }
    let files = names
        .stdout
        .split(|byte| *byte == 0)
        .filter(|name| !name.is_empty())
        .map(path_of)
        .collect();
    Ok((patch.stdout, files))
}

/// Puts `patch` into the work tree at `at`, by three ways where it does
/// not go in as it is (git has what it was made from). What git says is
/// the error where it can't be put in, or only with conflicts. Nothing for
/// an empty patch. Blocking.
pub fn apply_patch(at: &Path, patch: &[u8]) -> io::Result<()> {
    if patch.is_empty() {
        return Ok(());
    }
    let mut child = match git(at)
        .args(["apply", "--3way", "--whitespace=nowarn", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(child) => child,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Err(no_git()),
        Err(error) => return Err(error),
    };
    // Written on a thread of its own, so that git saying a lot while it
    // reads waits for nobody.
    let mut stdin = child.stdin.take().ok_or_else(no_git)?;
    let patch = patch.to_vec();
    let writer = std::thread::spawn(move || stdin.write_all(&patch));
    let output = child.wait_with_output()?;
    writer.join().ok();
    if output.status.success() {
        Ok(())
    } else {
        Err(failure(&output))
    }
}

/// Puts the work tree at `at` back as the tree `tree` has it, its index
/// too: what a patch that did not go in left is taken away, and so is
/// every file made since that git does not ignore, staged or not (staged
/// first, so that the reset takes it away), and those of `also` (from the
/// top on) made since, ignored or not. Blocking.
pub fn restore_tree(at: &Path, tree: &str, also: &[PathBuf]) -> io::Result<()> {
    add_all(at, also)?;
    done(git(at).args(["read-tree", "--reset", "-u", tree]))
}

/// How a file differs from a tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Since {
    Added,
    Changed,
    Deleted,
}

/// The files of the work tree at `at` that differ from `tree` (what is
/// ignored aside, but the files of `also`, from the top on, that are
/// there), from the top on, and how: renames as a file taken away and one
/// put in. Blocking.
pub fn changed_since(at: &Path, tree: &str, also: &[PathBuf]) -> io::Result<Vec<(PathBuf, Since)>> {
    add_all(at, also)?;
    let listed = run(git(at)
        .args(["diff", "--cached", "--no-renames", "--name-status", "-z"])
        .arg(tree))?
    .ok_or_else(no_git)?;
    if !listed.status.success() {
        return Err(failure(&listed));
    }
    let mut fields = listed.stdout.split(|byte| *byte == 0);
    let mut changed = Vec::new();
    while let (Some(status), Some(name)) = (fields.next(), fields.next()) {
        let since = match status.first() {
            Some(b'A') => Since::Added,
            Some(b'D') => Since::Deleted,
            Some(_) => Since::Changed,
            None => continue,
        };
        changed.push((path_of(name), since));
    }
    Ok(changed)
}

/// The bytes of the file `path` (from the top on) in the tree `tree` of
/// the repository the work tree at `at` is of. Blocking.
pub fn blob(at: &Path, tree: &str, path: &Path) -> io::Result<Vec<u8>> {
    let name = path.to_string_lossy().replace('\\', "/");
    let read = run(git(at)
        .args(["cat-file", "blob"])
        .arg(format!("{tree}:{name}")))?
    .ok_or_else(no_git)?;
    if !read.status.success() {
        return Err(failure(&read));
    }
    Ok(read.stdout)
}

/// `current` and `other`, two texts made of `base`, put together by three
/// ways (`git merge-file`): `None` where both changed the same lines, or
/// the texts are not ones git merges (binary). Blocking.
pub fn merge_file(current: &[u8], base: &[u8], other: &[u8]) -> io::Result<Option<Vec<u8>>> {
    static COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let place = std::env::temp_dir().join(format!(
        "norma-merge-{}-{}",
        std::process::id(),
        COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    fs::create_dir_all(&place)?;
    let written = (|| {
        fs::write(place.join("current"), current)?;
        fs::write(place.join("base"), base)?;
        fs::write(place.join("other"), other)?;
        run(git(&place).args(["merge-file", "-p", "current", "base", "other"]))?.ok_or_else(no_git)
    })();
    fs::remove_dir_all(&place).ok();
    let merged = written?;
    // The count of what collided; below nothing, it could not be merged.
    Ok(match merged.status.code() {
        Some(0) => Some(merged.stdout),
        _ => None,
    })
}

/// A git command to run in `folder` that talks to another machine. There
/// is no terminal to ask for a name or a password in: without one that is
/// kept somewhere, the command fails instead of waiting for ever.
fn online(folder: &Path) -> Command {
    let mut command = git(folder);
    command.env("GIT_TERMINAL_PROMPT", "0");
    command
}

/// Runs `command` to its end; an error says what git said if it failed.
fn done(command: &mut Command) -> io::Result<()> {
    let output = run(command)?.ok_or_else(no_git)?;
    if output.status.success() {
        Ok(())
    } else {
        Err(failure(&output))
    }
}

/// Whether anything is staged in the work tree at `root`. Before the first
/// commit, against nothing.
fn has_staged(root: &Path) -> io::Result<bool> {
    let output = run(git(root).args(["diff", "--cached", "--quiet", "--no-ext-diff"]))?
        .ok_or_else(no_git)?;
    // 1 says that something differs; anything else is a failure.
    match output.status.code() {
        Some(0) => Ok(false),
        Some(1) => Ok(true),
        _ => Err(failure(&output)),
    }
}

/// Whether the work tree at `root` has a commit yet.
fn has_commits(root: &Path) -> io::Result<bool> {
    let asked = run(git(root).args(["rev-parse", "--verify", "--quiet", "HEAD"]))?;
    asked
        .map(|output| output.status.success())
        .ok_or_else(no_git)
}

/// Runs the git command `args` on `paths`, a part of them at a time so that
/// no command line gets too long for the system.
fn with_paths(root: &Path, args: &[&str], paths: &[PathBuf]) -> io::Result<()> {
    /// Windows takes about 32,000 characters in all.
    const MOST: usize = 16_000;
    let mut rest = paths;
    while !rest.is_empty() {
        let mut length = 0;
        let mut count = 0;
        for path in rest {
            length += path.as_os_str().len() + 3;
            if count > 0 && length > MOST {
                break;
            }
            count += 1;
        }
        let (now, later) = rest.split_at(count);
        rest = later;
        // A path is a name, not a pattern: `a[1].txt` means itself.
        done(git(root).arg("--literal-pathspecs").args(args).args(now))?;
    }
    Ok(())
}

/// A git command to run in `folder`.
fn git(folder: &Path) -> Command {
    let mut command = Command::new("git");
    command
        .arg("-C")
        .arg(folder)
        .stdin(Stdio::null())
        // Only looking: don't take the lock that a commit or a rebase in a
        // terminal may be waiting for.
        .env("GIT_OPTIONAL_LOCKS", "0")
        // Messages in English, since some are read here.
        .env("LC_ALL", "C");
    // Set when the editor is started by git itself (from a hook, say); they
    // would point every command at that repository.
    for name in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"] {
        command.env_remove(name);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        /// `CREATE_NO_WINDOW`: no console window flashes up.
        const NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(NO_WINDOW);
    }
    // Tests must not depend on how git is set up on the machine.
    #[cfg(test)]
    command
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "Norma Test")
        .env("GIT_AUTHOR_EMAIL", "test@norma.invalid")
        .env("GIT_COMMITTER_NAME", "Norma Test")
        .env("GIT_COMMITTER_EMAIL", "test@norma.invalid");
    command
}

/// Runs `command` to its end. `None` when git is not installed.
fn run(command: &mut Command) -> io::Result<Option<Output>> {
    match command.output() {
        Ok(output) => Ok(Some(output)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// The error for a git command that failed: what git said.
fn failure(output: &Output) -> io::Error {
    // Some things are said where the answers go: that there is nothing to
    // commit, for one.
    let said = if output.stderr.iter().all(u8::is_ascii_whitespace) {
        String::from_utf8_lossy(&output.stdout)
    } else {
        String::from_utf8_lossy(&output.stderr)
    };
    let said = said.trim();
    if said.is_empty() {
        io::Error::other(format!("git failed ({})", output.status))
    } else {
        io::Error::other(said.to_string())
    }
}

/// The error for a command that can't do without git.
fn no_git() -> io::Error {
    io::Error::new(io::ErrorKind::NotFound, "git is not installed")
}

/// The path git printed as `bytes`. Git separates folders with `/` on
/// every system.
fn path_of(bytes: &[u8]) -> PathBuf {
    #[cfg(unix)]
    {
        // Any bytes can be a name here, not only text.
        use std::os::unix::ffi::OsStrExt;
        PathBuf::from(std::ffi::OsStr::from_bytes(bytes))
    }
    #[cfg(not(unix))]
    {
        // Taken apart and put together again, to have the system's own
        // separators.
        Path::new(String::from_utf8_lossy(bytes).as_ref())
            .components()
            .collect()
    }
}

/// What git printed about a work tree, with paths as git gives them: from
/// the top of the work tree.
#[derive(Debug, Default, PartialEq, Eq)]
struct Parsed {
    branch: Option<String>,
    head: Option<String>,
    upstream: Option<String>,
    ahead: usize,
    behind: usize,
    /// The counts were given: the branch followed is there.
    counted: bool,
    records: Vec<Record>,
    /// Ignored files and folders.
    ignored: Vec<PathBuf>,
}

/// One changed file, as git printed it.
#[derive(Debug, PartialEq, Eq)]
struct Record {
    path: PathBuf,
    staged: Option<Change>,
    unstaged: Option<Change>,
    renamed_from: Option<PathBuf>,
    /// An untracked folder that git did not look into, because it holds a
    /// repository of its own.
    folder: bool,
}

/// How many letters of a commit's name are kept.
const SHORT_NAME: usize = 7;

/// Reads the output of `git status --porcelain=v2 -z --branch`. Records
/// end with a NUL byte, and paths are written as they are. A record that
/// makes no sense is left out.
fn parse(output: &[u8]) -> Parsed {
    let mut parsed = Parsed::default();
    let mut records = output.split(|byte| *byte == 0);
    while let Some(record) = records.next() {
        let Some((kind, rest)) = record.split_first() else {
            continue;
        };
        let rest = rest.strip_prefix(b" ").unwrap_or(rest);
        match kind {
            b'#' => header(rest, &mut parsed),
            // `XY sub mH mI mW hH hI path`
            b'1' => parsed.records.extend(changed(rest, 8, None)),
            // `XY sub mH mI mW hH hI Xscore path`, and the path it had
            // before as a record of its own.
            b'2' => {
                let from = records.next().map(path_of);
                parsed.records.extend(changed(rest, 9, from));
            }
            // `XY sub m1 m2 m3 mW h1 h2 h3 path`
            b'u' => parsed
                .records
                .extend(changed(rest, 10, None).map(|record| Record {
                    staged: None,
                    unstaged: Some(Change::Conflicted),
                    ..record
                })),
            b'?' if !rest.is_empty() => parsed.records.push(Record {
                path: path_of(rest.strip_suffix(b"/").unwrap_or(rest)),
                staged: None,
                unstaged: Some(Change::Untracked),
                renamed_from: None,
                folder: rest.ends_with(b"/"),
            }),
            b'!' if !rest.is_empty() => parsed
                .ignored
                .push(path_of(rest.strip_suffix(b"/").unwrap_or(rest))),
            _ => {}
        }
    }
    parsed
}

/// Reads a `# branch.…` line, without its `# `.
fn header(line: &[u8], parsed: &mut Parsed) {
    if let Some(name) = line.strip_prefix(b"branch.oid ") {
        let short = &name[..name.len().min(SHORT_NAME)];
        parsed.head = (name != b"(initial)").then(|| String::from_utf8_lossy(short).into_owned());
    } else if let Some(branch) = line.strip_prefix(b"branch.head ") {
        parsed.branch =
            (branch != b"(detached)").then(|| String::from_utf8_lossy(branch).into_owned());
    } else if let Some(upstream) = line.strip_prefix(b"branch.upstream ") {
        parsed.upstream = Some(String::from_utf8_lossy(upstream).into_owned());
    } else if let Some(counts) = line.strip_prefix(b"branch.ab ") {
        // `+3 -1`: three to send, one to fetch.
        let counts = String::from_utf8_lossy(counts);
        let count = |sign: char| {
            counts
                .split(' ')
                .find_map(|part| part.strip_prefix(sign)?.parse().ok())
                .unwrap_or(0)
        };
        parsed.ahead = count('+');
        parsed.behind = count('-');
        parsed.counted = true;
    }
}

/// Reads the record of a changed file, which has `fields` fields separated
/// by a space, the path last. A path may have spaces of its own.
fn changed(record: &[u8], fields: usize, renamed_from: Option<PathBuf>) -> Option<Record> {
    let mut parts = record.splitn(fields, |byte| *byte == b' ');
    let letters = parts.next()?;
    let path = parts.last()?;
    let &[staged, unstaged] = letters else {
        return None;
    };
    if path.is_empty() || record.iter().filter(|byte| **byte == b' ').count() + 1 < fields {
        return None;
    }
    Some(Record {
        path: path_of(path),
        staged: change_of(staged),
        unstaged: change_of(unstaged),
        renamed_from,
        folder: false,
    })
}

/// The change one letter of git's stands for; `.` is no change.
fn change_of(letter: u8) -> Option<Change> {
    match letter {
        // `T`: the kind of file changed (a file became a link, say).
        b'M' | b'T' => Some(Change::Modified),
        b'A' | b'C' => Some(Change::Added),
        b'D' => Some(Change::Deleted),
        b'R' => Some(Change::Renamed),
        b'U' => Some(Change::Conflicted),
        _ => None,
    }
}

/// Whether a change to `path`, as heard from the disk, can change the
/// status without any file of the work tree changing: git's own notes of
/// what is staged (`.git/index`), of what is checked out (`.git/HEAD`), of
/// where the branches are (`.git/refs/…`, `.git/packed-refs`) and of what
/// to ignore (`.git/info/exclude`), or the `.git` folder itself coming or
/// going. Not the rest of what git keeps there, which changes all the time.
pub fn is_status_file(path: &Path) -> bool {
    let mut names = path.components().map(|part| part.as_os_str());
    if !names.any(|name| name == ".git") {
        return false;
    }
    let inside: Vec<&str> = names.map(|name| name.to_str().unwrap_or("")).collect();
    // The index and head of a linked work tree are kept one level down;
    // but the copies a run makes are its own (`orchestration::room`, all
    // named `norma-…`), and what their tasks stage is no news.
    let inside = match inside.as_slice() {
        ["worktrees", name, ..] if name.starts_with(RUN_COPY) => return false,
        ["worktrees", _, rest @ ..] => rest,
        all => all,
    };
    // A lock file is git in the middle of writing the file it locks.
    if inside.last().is_some_and(|name| name.ends_with(".lock")) {
        return false;
    }
    matches!(
        inside,
        [] | ["index" | "HEAD" | "packed-refs"] | ["info", "exclude"] | ["refs", ..]
    )
}

#[cfg(test)]
pub(crate) mod tests {
    use std::fs;

    use super::*;

    fn path(text: &str) -> PathBuf {
        PathBuf::from(text)
    }

    /// The status of a work tree at `/repo`, opened there, from what git
    /// would have printed.
    fn status_from(output: &[u8]) -> RepoStatus {
        RepoStatus::new(
            path("/repo"),
            Path::new("/repo"),
            Path::new(""),
            parse(output),
        )
    }

    fn changed(state: Option<PathState>) -> Option<Change> {
        match state {
            Some(PathState::Changed(change)) => Some(change),
            _ => None,
        }
    }

    const ZEROS: &str = "0000000000000000000000000000000000000000";
    const ONES: &str = "1111111111111111111111111111111111111111";

    /// A record for an ordinary changed file.
    fn ordinary(letters: &str, path: &str) -> String {
        format!("1 {letters} N... 100644 100644 100644 {ZEROS} {ONES} {path}\0")
    }

    #[test]
    fn letters_are_as_in_vs_code() {
        let letters: String = [
            Change::Modified,
            Change::Added,
            Change::Deleted,
            Change::Renamed,
            Change::Untracked,
            Change::Conflicted,
        ]
        .map(Change::letter)
        .iter()
        .collect();
        assert_eq!(letters, "MADRUC");
    }

    #[test]
    fn parses_every_kind_of_record() {
        let output = [
            "# branch.oid 0123456789abcdef0123456789abcdef01234567\0".to_string(),
            "# branch.head feature/x\0".to_string(),
            "# branch.upstream origin/feature/x\0".to_string(),
            "# branch.ab +1 -2\0".to_string(),
            ordinary(".M", "src/main.rs"),
            ordinary("MM", "with space and more.txt"),
            ordinary("A.", "new.txt"),
            ordinary(".D", "gone.txt"),
            ordinary("T.", "link"),
            format!(
                "2 R. N... 100644 100644 100644 {ZEROS} {ONES} R100 to dir/b c.txt\0from/a b.txt\0"
            ),
            format!("2 C. N... 100644 100644 100644 {ZEROS} {ONES} C75 copy.txt\0new.txt\0"),
            format!(
                "u UU N... 100644 100644 100644 100644 {ZEROS} {ONES} {ONES} both changed.txt\0"
            ),
            format!("u AA N... 000000 100644 100644 100644 {ZEROS} {ONES} {ONES} both added.txt\0"),
            "? untracked file.txt\0".to_string(),
            "? nested/\0".to_string(),
            "! target/\0".to_string(),
            "! debug.log\0".to_string(),
        ]
        .concat();
        let parsed = parse(output.as_bytes());

        assert_eq!(parsed.branch.as_deref(), Some("feature/x"));
        assert_eq!(parsed.head.as_deref(), Some("0123456"));
        assert_eq!(parsed.upstream.as_deref(), Some("origin/feature/x"));
        assert_eq!((parsed.ahead, parsed.behind), (1, 2));
        assert_eq!(parsed.ignored, [path("target"), path("debug.log")]);

        let record = |path: &str, staged, unstaged| Record {
            path: PathBuf::from(path),
            staged,
            unstaged,
            renamed_from: None,
            folder: false,
        };
        use Change::*;
        let expected = [
            record("src/main.rs", None, Some(Modified)),
            record("with space and more.txt", Some(Modified), Some(Modified)),
            record("new.txt", Some(Added), None),
            record("gone.txt", None, Some(Deleted)),
            record("link", Some(Modified), None),
            Record {
                renamed_from: Some(path("from/a b.txt")),
                ..record("to dir/b c.txt", Some(Renamed), None)
            },
            Record {
                renamed_from: Some(path("new.txt")),
                ..record("copy.txt", Some(Added), None)
            },
            record("both changed.txt", None, Some(Conflicted)),
            record("both added.txt", None, Some(Conflicted)),
            record("untracked file.txt", None, Some(Untracked)),
            Record {
                folder: true,
                ..record("nested", None, Some(Untracked))
            },
        ];
        assert_eq!(parsed.records, expected);
    }

    #[test]
    fn parses_a_head_without_a_branch_or_without_a_commit() {
        let detached = parse(b"# branch.oid abcdef0123456789\0# branch.head (detached)\0");
        assert_eq!(detached.branch, None);
        assert_eq!(detached.head.as_deref(), Some("abcdef0"));

        let unborn = parse(b"# branch.oid (initial)\0# branch.head main\0");
        assert_eq!(unborn.branch.as_deref(), Some("main"));
        assert_eq!(unborn.head, None);

        assert_eq!(parse(b""), Parsed::default());
    }

    #[test]
    fn records_that_make_no_sense_are_left_out() {
        let output = [
            "1 .M N... 100644 too few fields\0",
            "1 .MM N... 100644 100644 100644 a b three letters\0",
            "1\0",
            "?\0",
            "? \0",
            "x what is this\0",
            "\0",
            "2 R. N... 100644 100644 100644 a b R100 cut short",
        ]
        .concat();
        let parsed = parse(output.as_bytes());
        // The last one is whole but for the path it had before.
        assert_eq!(parsed.records.len(), 1);
        assert_eq!(parsed.records[0].path, path("cut short"));
        assert_eq!(parsed.records[0].renamed_from, None);
    }

    #[cfg(unix)]
    #[test]
    fn a_name_that_is_not_text_is_kept_as_it_is() {
        use std::os::unix::ffi::OsStrExt;
        let parsed = parse(b"? caf\xe9/\xff.txt\0");
        let name = parsed.records[0].path.as_os_str().as_bytes();
        assert_eq!(name, b"caf\xe9/\xff.txt");

        let status = RepoStatus::new(path("/repo"), Path::new("/repo"), Path::new(""), parsed);
        let folder = Path::new("/repo").join(std::ffi::OsStr::from_bytes(b"caf\xe9"));
        assert_eq!(
            status.state_of(&folder, true),
            Some(PathState::Changed(Change::Untracked))
        );
    }

    #[test]
    fn a_file_shows_its_own_change_and_a_folder_the_weightiest_inside() {
        let output = [
            ordinary(".M", "a/deep/modified.txt"),
            ordinary("A.", "a/added.txt"),
            ordinary("AM", "b/added then modified.txt"),
            ordinary("M.", "b/staged.txt"),
            ordinary("A.", "c/added.txt"),
            "? c/new.txt\0".to_string(),
            "? d/x/new.txt\0".to_string(),
            ordinary("D.", "e/gone.txt"),
            format!("u UU N... 100644 100644 100644 100644 {ZEROS} {ONES} {ONES} f/g/fight.txt\0"),
            ordinary(".M", "f/modified.txt"),
            format!(
                "2 R. N... 100644 100644 100644 {ZEROS} {ONES} R100 h/new name.txt\0old/name.txt\0"
            ),
        ]
        .concat();
        let status = status_from(output.as_bytes());
        let file = |path: &str| changed(status.state_of(Path::new(path), false));
        let folder = |path: &str| changed(status.state_of(Path::new(path), true));
        use Change::*;

        assert_eq!(file("/repo/a/deep/modified.txt"), Some(Modified));
        assert_eq!(file("/repo/a/added.txt"), Some(Added));
        // What is not staged shows before what is.
        assert_eq!(file("/repo/b/added then modified.txt"), Some(Modified));
        assert_eq!(file("/repo/b/staged.txt"), Some(Modified));
        assert_eq!(file("/repo/c/new.txt"), Some(Untracked));
        assert_eq!(file("/repo/e/gone.txt"), Some(Deleted));
        assert_eq!(file("/repo/f/g/fight.txt"), Some(Conflicted));
        assert_eq!(file("/repo/h/new name.txt"), Some(Renamed));
        assert_eq!(file("/repo/a/untouched.txt"), None);
        assert_eq!(file("/repo/old/name.txt"), None);

        assert_eq!(folder("/repo/a/deep"), Some(Modified));
        assert_eq!(folder("/repo/a"), Some(Modified));
        assert_eq!(folder("/repo/b"), Some(Modified));
        assert_eq!(folder("/repo/c"), Some(Added));
        assert_eq!(folder("/repo/d"), Some(Untracked));
        assert_eq!(folder("/repo/d/x"), Some(Untracked));
        // A folder is never deleted or renamed, only modified.
        assert_eq!(folder("/repo/e"), Some(Modified));
        assert_eq!(folder("/repo/f/g"), Some(Conflicted));
        assert_eq!(folder("/repo/f"), Some(Conflicted));
        assert_eq!(folder("/repo/h"), Some(Modified));
        assert_eq!(folder("/repo"), Some(Conflicted));
        assert_eq!(folder("/repo/untouched"), None);
        assert_eq!(folder("/repo/old"), None);
        // A folder is not a file. A folder listed as a file is a submodule.
        assert_eq!(file("/repo/a"), None);
        assert_eq!(folder("/repo/a/added.txt"), Some(Added));
        // Elsewhere.
        assert_eq!(status.state_of(Path::new("/other/a"), true), None);
        assert_eq!(status.state_of(Path::new("/repository/a"), true), None);

        let paths: Vec<&Path> = status.entries.iter().map(|e| e.path.as_path()).collect();
        let mut sorted = paths.clone();
        sorted.sort();
        assert_eq!(paths, sorted);
        assert_eq!(status.staged().count(), 6);
        assert_eq!(status.unstaged().count(), 6);
        let renamed = status.entries.last().unwrap();
        assert_eq!(renamed.renamed_from, Some(path("/repo/old/name.txt")));
        assert_eq!(renamed.change(), Renamed);
    }

    #[test]
    fn all_inside_an_ignored_or_unread_folder_is_as_the_folder() {
        let output = [
            "? nested/\0".to_string(),
            ordinary(".M", "src/main.rs"),
            "! target/\0".to_string(),
            "! src/debug.log\0".to_string(),
            "! docs/out/\0".to_string(),
        ]
        .concat();
        let status = status_from(output.as_bytes());
        let state = |path: &str, is_dir| status.state_of(Path::new(path), is_dir);
        let ignored = Some(PathState::Ignored);
        let untracked = Some(PathState::Changed(Change::Untracked));

        assert_eq!(state("/repo/target", true), ignored);
        assert_eq!(state("/repo/target/debug", true), ignored);
        assert_eq!(state("/repo/target/debug/deep/norma", false), ignored);
        assert_eq!(state("/repo/src/debug.log", false), ignored);
        assert_eq!(state("/repo/docs/out/index.html", false), ignored);
        // An ignored file is not a change to its folder.
        assert_eq!(state("/repo/docs", true), None);
        assert_eq!(
            state("/repo/src", true).and_then(|s| changed(Some(s))),
            Some(Change::Modified)
        );
        assert_eq!(state("/repo/targets", true), None);

        assert_eq!(state("/repo/nested", true), untracked);
        assert_eq!(state("/repo/nested/src", true), untracked);
        assert_eq!(state("/repo/nested/src/lib.rs", false), untracked);
        // The folder is in the list of changes, as one line.
        let entry = status.unstaged().next().unwrap();
        assert_eq!(entry.path, path("/repo/nested"));
        assert_eq!(entry.unstaged, Some(Change::Untracked));
    }

    #[test]
    fn a_path_may_be_spelled_as_git_or_as_the_opened_folder() {
        // `/link` is another name of `/real`, and `sub` of the work tree is
        // what was opened.
        let output = [ordinary(".M", "sub/in.txt"), ordinary(".M", "out.txt")].concat();
        let status = RepoStatus::new(
            path("/real/repo"),
            Path::new("/link/repo/sub"),
            Path::new("sub"),
            parse(output.as_bytes()),
        );
        let modified = Some(PathState::Changed(Change::Modified));
        for spelling in ["/link/repo", "/real/repo"] {
            let at = |rest: &str| Path::new(spelling).join(rest);
            assert_eq!(status.state_of(&at("sub/in.txt"), false), modified);
            assert_eq!(status.state_of(&at("out.txt"), false), modified);
            assert_eq!(status.state_of(&at("sub"), true), modified);
            assert_eq!(status.state_of(Path::new(spelling), true), modified);
            assert!(status.contains(&at("sub/any.txt")));
            assert!(status.contains(Path::new(spelling)));
            assert_eq!(status.relative(&at("sub/x")).unwrap(), Path::new("sub/x"));
        }
        assert!(!status.contains(Path::new("/link")));
        assert!(!status.contains(Path::new("/link/repo2/sub")));
        // Given out as the opened folder is spelled.
        let paths: Vec<&Path> = status.entries.iter().map(|e| e.path.as_path()).collect();
        assert_eq!(
            paths,
            [
                Path::new("/link/repo/out.txt"),
                Path::new("/link/repo/sub/in.txt")
            ]
        );
        assert_eq!(status.root, path("/real/repo"));

        // The opened folder is itself a link to deep in the work tree: only
        // what is inside it can be spelled its way.
        let status = RepoStatus::new(
            path("/real/repo"),
            Path::new("/shortcut"),
            Path::new("sub"),
            parse(output.as_bytes()),
        );
        assert_eq!(
            status.state_of(Path::new("/shortcut/in.txt"), false),
            modified
        );
        assert_eq!(status.state_of(Path::new("/shortcut"), true), modified);
        assert_eq!(
            status.state_of(Path::new("/real/repo/sub/in.txt"), false),
            modified
        );
        assert_eq!(
            status.relative(Path::new("/shortcut")).unwrap(),
            Path::new("sub")
        );
        let paths: Vec<&Path> = status.entries.iter().map(|e| e.path.as_path()).collect();
        assert_eq!(
            paths,
            [
                Path::new("/real/repo/out.txt"),
                Path::new("/shortcut/in.txt")
            ]
        );
    }

    #[test]
    fn two_changes_of_one_text_are_merged_where_they_are_apart() {
        if run(Command::new("git").arg("--version")).unwrap().is_none() {
            return;
        }
        let base = b"one\ntwo\nthree\nfour\n";
        let mine = b"ONE\ntwo\nthree\nfour\n";
        let theirs = b"one\ntwo\nthree\nFOUR\n";
        assert_eq!(
            merge_file(mine, base, theirs).unwrap().as_deref(),
            Some(&b"ONE\ntwo\nthree\nFOUR\n"[..])
        );
        // Both changed the same line.
        assert_eq!(
            merge_file(mine, base, b"Uno\ntwo\nthree\nfour\n").unwrap(),
            None
        );
        // Lines ending in \r\n stay so.
        assert_eq!(
            merge_file(b"A\r\nb\r\nc\r\n", b"a\r\nb\r\nc\r\n", b"a\r\nb\r\nC\r\n")
                .unwrap()
                .as_deref(),
            Some(&b"A\r\nb\r\nC\r\n"[..])
        );
    }

    #[test]
    fn tells_what_can_change_the_status() {
        for yes in [
            "/repo/.git",
            "/repo/.git/index",
            "/repo/.git/HEAD",
            "/repo/.git/packed-refs",
            "/repo/.git/refs/heads/main",
            "/repo/.git/refs/heads/feature/x",
            "/repo/.git/refs/remotes/origin/main",
            "/repo/.git/info/exclude",
            "/repo/.git/worktrees/other/index",
            "/repo/.git/worktrees/other/HEAD",
            "/repo/sub/module/.git/index",
        ] {
            assert!(is_status_file(Path::new(yes)), "{yes}");
        }
        for no in [
            "/repo/.git/index.lock",
            "/repo/.git/HEAD.lock",
            "/repo/.git/refs/heads/main.lock",
            "/repo/.git/packed-refs.lock",
            "/repo/.git/objects/ab/cdef",
            "/repo/.git/objects/pack/pack-1.idx",
            "/repo/.git/logs/HEAD",
            "/repo/.git/logs/refs/heads/main",
            "/repo/.git/FETCH_HEAD",
            "/repo/.git/ORIG_HEAD",
            "/repo/.git/COMMIT_EDITMSG",
            "/repo/.git/config",
            "/repo/.git/hooks/pre-commit",
            "/repo/.git/worktrees/other/index.lock",
            "/repo/.git/worktrees/other/logs/HEAD",
            "/repo/.git/worktrees/norma-1a2b-login/index",
            "/repo/.git/worktrees/norma-1a2b-login/HEAD",
            "/repo/.gitignore",
            "/repo/src/index",
            "/repo/HEAD",
            "/repo/refs/heads/main",
            "/repo",
        ] {
            assert!(!is_status_file(Path::new(no)), "{no}");
        }
    }

    // From here on, real repositories.

    /// Runs git in `folder` as the tests' own user; says whether it worked.
    pub(crate) fn run_git(folder: &Path, args: &[&str]) -> bool {
        let output = git(folder)
            .args(["-c", "user.name=Norma Test"])
            .args(["-c", "user.email=test@norma.invalid"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .output()
            .unwrap();
        output.status.success()
    }

    /// Runs git in `folder`, which must work.
    pub(crate) fn do_git(folder: &Path, args: &[&str]) {
        assert!(run_git(folder, args), "git {args:?}");
    }

    pub(crate) fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    /// An empty folder for the test `name`; `None`, with a note, when there
    /// is no git to test with. As the app holds its folders: without
    /// symbolic links.
    pub(crate) fn temp_dir(name: &str) -> Option<PathBuf> {
        if run(Command::new("git").arg("--version")).unwrap().is_none() {
            eprintln!("git is not installed: `{name}` is not tested");
            return None;
        }
        let dir = std::env::temp_dir().join(format!("norma-git-{name}-{}", std::process::id()));
        fs::remove_dir_all(&dir).ok();
        fs::create_dir_all(&dir).unwrap();
        Some(fs::canonicalize(dir).unwrap())
    }

    /// A repository for the test `name`, on the branch `main`, without a
    /// commit.
    pub(crate) fn empty_repo(name: &str) -> Option<PathBuf> {
        let dir = temp_dir(name)?;
        do_git(&dir, &["init", "--quiet", "--initial-branch=main"]);
        Some(dir)
    }

    /// A repository for the test `name` with `files` (path and text) in its
    /// one commit.
    pub(crate) fn repo(name: &str, files: &[(&str, &str)]) -> Option<PathBuf> {
        let dir = empty_repo(name)?;
        for (path, text) in files {
            write(&dir.join(path), text);
        }
        commit_all(&dir, "first");
        Some(dir)
    }

    pub(crate) fn commit_all(dir: &Path, message: &str) {
        do_git(dir, &["add", "--all"]);
        do_git(dir, &["commit", "--quiet", "--message", message]);
    }

    /// The entries as path inside `dir`, staged and unstaged change.
    fn listed<'a>(
        status: &'a RepoStatus,
        dir: &Path,
    ) -> Vec<(&'a str, Option<Change>, Option<Change>)> {
        status
            .entries
            .iter()
            .map(|entry| {
                let inside = entry.path.strip_prefix(dir).unwrap();
                (inside.to_str().unwrap(), entry.staged, entry.unstaged)
            })
            .collect()
    }

    #[test]
    fn the_text_git_keeps_of_a_file() {
        let files = [
            ("a.txt", "one\ntwo\n"),
            ("src/deep/b c.txt", "deep\n"),
            ("image.bin", "a\0b"),
        ];
        let Some(dir) = repo("texts", &files) else {
            return;
        };
        let text = |text: &str| FileText::Text(text.to_string());
        let a = Path::new("a.txt");
        // Changed, staged, changed again: three texts of one file.
        write(&dir.join("a.txt"), "one\nstaged\n");
        do_git(&dir, &["add", "a.txt"]);
        write(&dir.join("a.txt"), "one\nworking\n");
        assert_eq!(file_text(&dir, a, Kept::Head).unwrap(), text("one\ntwo\n"));
        assert_eq!(
            file_text(&dir, a, Kept::Index).unwrap(),
            text("one\nstaged\n")
        );
        assert_eq!(
            working_text(&dir.join("a.txt")).unwrap(),
            text("one\nworking\n")
        );

        // Asked from the folder the file is in, or from the top.
        let deep = dir.join("src/deep");
        assert_eq!(
            file_text(&deep, Path::new("b c.txt"), Kept::Index).unwrap(),
            text("deep\n")
        );
        assert_eq!(
            file_text(&dir, Path::new("src/deep/b c.txt"), Kept::Head).unwrap(),
            text("deep\n")
        );

        // A file git has not been told of, and one that is not there.
        write(&dir.join("new.txt"), "new\n");
        let new = Path::new("new.txt");
        assert_eq!(
            file_text(&dir, new, Kept::Index).unwrap(),
            FileText::Missing
        );
        assert_eq!(file_text(&dir, new, Kept::Head).unwrap(), FileText::Missing);
        do_git(&dir, &["add", "new.txt"]);
        assert_eq!(file_text(&dir, new, Kept::Index).unwrap(), text("new\n"));
        assert_eq!(file_text(&dir, new, Kept::Head).unwrap(), FileText::Missing);
        let nowhere = Path::new("nowhere.txt");
        assert_eq!(
            file_text(&dir, nowhere, Kept::Index).unwrap(),
            FileText::Missing
        );
        assert_eq!(working_text(&dir.join(nowhere)).unwrap(), FileText::Missing);

        // A deleted file is still kept; a folder is not a file.
        fs::remove_file(dir.join("src/deep/b c.txt")).unwrap();
        fs::remove_dir(&deep).unwrap();
        assert_eq!(
            file_text(&dir, Path::new("src/deep/b c.txt"), Kept::Index).unwrap(),
            text("deep\n")
        );
        assert_eq!(
            file_text(&deep, Path::new("b c.txt"), Kept::Index).unwrap(),
            FileText::Missing
        );
        assert_eq!(
            file_text(&dir, Path::new("src"), Kept::Index).unwrap(),
            FileText::Missing
        );
        assert_eq!(working_text(&dir.join("src")).unwrap(), FileText::Missing);

        // What is not text, also when that shows only far into it.
        let mut late = vec![b'a'; SNIFF_LEN as usize * 2];
        late.push(0);
        fs::write(dir.join("late.bin"), &late).unwrap();
        do_git(&dir, &["add", "late.bin"]);
        let late = Path::new("late.bin");
        assert_eq!(
            file_text(&dir, late, Kept::Index).unwrap(),
            FileText::Binary
        );
        assert_eq!(working_text(&dir.join(late)).unwrap(), FileText::Binary);
        // A long text is read whole.
        let long = "a line of text\n".repeat(20_000);
        write(&dir.join("long.txt"), &long);
        do_git(&dir, &["add", "long.txt"]);
        let kept = file_text(&dir, Path::new("long.txt"), Kept::Index).unwrap();
        assert_eq!(kept, FileText::Text(long));
        let image = Path::new("image.bin");
        assert_eq!(
            file_text(&dir, image, Kept::Index).unwrap(),
            FileText::Binary
        );
        assert_eq!(working_text(&dir.join(image)).unwrap(), FileText::Binary);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn git_keeps_no_text_outside_a_repository_or_before_a_commit() {
        let Some(dir) = temp_dir("no-texts") else {
            return;
        };
        write(&dir.join("a.txt"), "one\n");
        let a = Path::new("a.txt");
        assert_eq!(file_text(&dir, a, Kept::Index).unwrap(), FileText::Missing);
        assert_eq!(file_text(&dir, a, Kept::Head).unwrap(), FileText::Missing);
        assert_eq!(
            file_text(&dir.join("missing"), a, Kept::Index).unwrap(),
            FileText::Missing
        );
        // A repository without a commit has an index and no head.
        do_git(&dir, &["init", "--quiet", "--initial-branch=main"]);
        do_git(&dir, &["add", "a.txt"]);
        assert_eq!(
            file_text(&dir, a, Kept::Index).unwrap(),
            FileText::Text("one\n".to_string())
        );
        assert_eq!(file_text(&dir, a, Kept::Head).unwrap(), FileText::Missing);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_folder_outside_any_repository_has_no_status() {
        let Some(dir) = temp_dir("outside") else {
            return;
        };
        assert!(status(&dir).unwrap().is_none());
        assert!(status(&dir.join("missing")).unwrap().is_none());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_clean_repository_has_no_entries() {
        let Some(dir) = repo("clean", &[("a.txt", "one\n"), ("src/b.txt", "two\n")]) else {
            return;
        };
        let status = status(&dir).unwrap().unwrap();
        assert_eq!(status.root, dir);
        assert_eq!(status.branch.as_deref(), Some("main"));
        assert_eq!(status.head.as_ref().map(String::len), Some(SHORT_NAME));
        assert!(status.entries.is_empty());
        assert_eq!(status.state_of(&dir.join("a.txt"), false), None);
        assert_eq!(status.state_of(&dir.join("src"), true), None);
        assert_eq!(status.state_of(&dir, true), None);
        assert!(status.contains(&dir.join("src/b.txt")));
        assert!(!status.contains(dir.parent().unwrap()));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn lists_what_is_changed_staged_new_deleted_and_renamed() {
        let files = [
            ("modified.txt", "one\n"),
            ("staged.txt", "one\n"),
            ("both.txt", "one\n"),
            ("deleted.txt", "one\n"),
            ("old name.txt", "a text long enough to be known again\n"),
            ("src/deep/untouched.txt", "one\n"),
        ];
        let Some(dir) = repo("changes", &files) else {
            return;
        };
        write(&dir.join("modified.txt"), "two\n");
        write(&dir.join("staged.txt"), "two\n");
        write(&dir.join("both.txt"), "two\n");
        do_git(&dir, &["add", "staged.txt", "both.txt"]);
        write(&dir.join("both.txt"), "three\n");
        fs::remove_file(dir.join("deleted.txt")).unwrap();
        do_git(&dir, &["mv", "old name.txt", "src/new name.txt"]);
        write(&dir.join("src/deep/untracked.txt"), "new\n");
        write(&dir.join("added.txt"), "new\n");
        do_git(&dir, &["add", "added.txt"]);

        let status = status(&dir).unwrap().unwrap();
        use Change::*;
        let expected = [
            ("added.txt", Some(Added), None),
            ("both.txt", Some(Modified), Some(Modified)),
            ("deleted.txt", None, Some(Deleted)),
            ("modified.txt", None, Some(Modified)),
            ("src/deep/untracked.txt", None, Some(Untracked)),
            ("src/new name.txt", Some(Renamed), None),
            ("staged.txt", Some(Modified), None),
        ];
        assert_eq!(listed(&status, &dir), expected);
        let renamed = &status.entries[5];
        assert_eq!(renamed.renamed_from, Some(dir.join("old name.txt")));

        let staged: Vec<&Path> = status.staged().map(|e| e.path.as_path()).collect();
        let expected = ["added.txt", "both.txt", "src/new name.txt", "staged.txt"];
        assert_eq!(staged, expected.map(|name| dir.join(name)));
        assert_eq!(status.unstaged().count(), 4);

        let folder = |path: &str| changed(status.state_of(&dir.join(path), true));
        let file = |path: &str| changed(status.state_of(&dir.join(path), false));
        assert_eq!(file("both.txt"), Some(Modified));
        assert_eq!(file("deleted.txt"), Some(Deleted));
        assert_eq!(file("src/new name.txt"), Some(Renamed));
        assert_eq!(file("src/deep/untracked.txt"), Some(Untracked));
        assert_eq!(file("src/deep/untouched.txt"), None);
        assert_eq!(folder("src/deep"), Some(Untracked));
        assert_eq!(folder("src"), Some(Modified));
        assert_eq!(folder(""), Some(Modified));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn ignored_files_and_folders_are_told_apart_from_changes() {
        let files = [
            (".gitignore", "target/\n*.log\n"),
            ("src/main.rs", "fn main() {}\n"),
        ];
        let Some(dir) = repo("ignored", &files) else {
            return;
        };
        // A file git was made to take although its folder is ignored.
        write(&dir.join("target/kept.txt"), "one\n");
        do_git(&dir, &["add", "--force", "target/kept.txt"]);
        do_git(&dir, &["commit", "--quiet", "--message", "kept"]);
        write(&dir.join("target/kept.txt"), "two\n");
        write(&dir.join("target/debug/norma"), "built\n");
        write(&dir.join("src/debug.log"), "said\n");
        write(&dir.join("src/new.rs"), "new\n");

        let status = status(&dir).unwrap().unwrap();
        let state = |path: &str, is_dir| status.state_of(&dir.join(path), is_dir);
        let ignored = Some(PathState::Ignored);
        assert_eq!(state("target/debug", true), ignored);
        assert_eq!(state("target/debug/norma", false), ignored);
        assert_eq!(state("src/debug.log", false), ignored);
        assert_eq!(state("src/main.rs", false), None);
        assert_eq!(changed(state("src", true)), Some(Change::Untracked));
        // With a tracked file in it, the folder is not ignored as a whole.
        assert_eq!(
            changed(state("target/kept.txt", false)),
            Some(Change::Modified)
        );
        assert_eq!(changed(state("target", true)), Some(Change::Modified));
        // Nothing ignored is in the list of changes.
        let expected = [
            ("src/new.rs", None, Some(Change::Untracked)),
            ("target/kept.txt", None, Some(Change::Modified)),
        ];
        assert_eq!(listed(&status, &dir), expected);

        // Without it, it is.
        do_git(&dir, &["rm", "--quiet", "--force", "target/kept.txt"]);
        do_git(&dir, &["commit", "--quiet", "--message", "gone"]);
        let status = super::status(&dir).unwrap().unwrap();
        assert_eq!(status.state_of(&dir.join("target"), true), ignored);
        assert_eq!(
            status.state_of(&dir.join("target/debug/norma"), false),
            ignored
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn untracked_files_are_listed_one_by_one_but_a_repository_inside_as_one() {
        let Some(dir) = repo("untracked", &[("a.txt", "one\n")]) else {
            return;
        };
        write(&dir.join("new/deep/one.txt"), "new\n");
        write(&dir.join("new/two.txt"), "new\n");
        fs::create_dir_all(dir.join("nested")).unwrap();
        do_git(&dir.join("nested"), &["init", "--quiet"]);
        write(&dir.join("nested/src/lib.rs"), "new\n");

        let status = status(&dir).unwrap().unwrap();
        let untracked = Some(Change::Untracked);
        let expected = [
            ("nested", None, untracked),
            ("new/deep/one.txt", None, untracked),
            ("new/two.txt", None, untracked),
        ];
        assert_eq!(listed(&status, &dir), expected);
        let state = |path: &str, is_dir| changed(status.state_of(&dir.join(path), is_dir));
        assert_eq!(state("new", true), untracked);
        assert_eq!(state("new/deep", true), untracked);
        assert_eq!(state("nested", true), untracked);
        assert_eq!(state("nested/src", true), untracked);
        assert_eq!(state("nested/src/lib.rs", false), untracked);
        assert_eq!(state("", true), untracked);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_conflict_shows_before_all_else() {
        let Some(dir) = repo(
            "conflict",
            &[("src/fight.txt", "one\n"), ("calm.txt", "one\n")],
        ) else {
            return;
        };
        do_git(&dir, &["checkout", "--quiet", "-b", "other"]);
        write(&dir.join("src/fight.txt"), "theirs\n");
        write(&dir.join("calm.txt"), "theirs\n");
        commit_all(&dir, "theirs");
        do_git(&dir, &["checkout", "--quiet", "main"]);
        write(&dir.join("src/fight.txt"), "ours\n");
        commit_all(&dir, "ours");
        assert!(
            !run_git(&dir, &["merge", "--quiet", "other"]),
            "no conflict"
        );

        let status = status(&dir).unwrap().unwrap();
        use Change::*;
        let expected = [
            ("calm.txt", Some(Modified), None),
            ("src/fight.txt", None, Some(Conflicted)),
        ];
        assert_eq!(listed(&status, &dir), expected);
        let fight = dir.join("src/fight.txt");
        assert_eq!(changed(status.state_of(&fight, false)), Some(Conflicted));
        assert_eq!(
            changed(status.state_of(&dir.join("src"), true)),
            Some(Conflicted)
        );
        assert_eq!(changed(status.state_of(&dir, true)), Some(Conflicted));

        // Staging it says the conflict is settled.
        write(&fight, "settled\n");
        stage(&status.root, std::slice::from_ref(&fight)).unwrap();
        let status = super::status(&dir).unwrap().unwrap();
        assert_eq!(
            listed(&status, &dir)[1],
            ("src/fight.txt", Some(Modified), None)
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_folder_inside_a_repository_shows_the_whole_of_it() {
        let files = [("sub/deep/in.txt", "one\n"), ("out.txt", "one\n")];
        let Some(dir) = repo("subfolder", &files) else {
            return;
        };
        write(&dir.join("sub/deep/in.txt"), "two\n");
        write(&dir.join("out.txt"), "two\n");

        let status = status(&dir.join("sub/deep")).unwrap().unwrap();
        assert_eq!(status.root, dir);
        let modified = Some(Change::Modified);
        let expected = [
            ("out.txt", None, modified),
            ("sub/deep/in.txt", None, modified),
        ];
        assert_eq!(listed(&status, &dir), expected);
        assert_eq!(
            changed(status.state_of(&dir.join("sub/deep"), true)),
            modified
        );
        assert!(status.contains(&dir.join("out.txt")));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_opened_through_a_link_keeps_its_spelling() {
        let Some(dir) = temp_dir("link") else {
            return;
        };
        let real = dir.join("real");
        fs::create_dir_all(&real).unwrap();
        do_git(&real, &["init", "--quiet", "--initial-branch=main"]);
        write(&real.join("sub/a.txt"), "one\n");
        write(&real.join("b.txt"), "one\n");
        commit_all(&real, "first");
        write(&real.join("sub/a.txt"), "two\n");
        write(&real.join("b.txt"), "two\n");
        let link = dir.join("link");
        std::os::unix::fs::symlink(&real, &link).unwrap();

        // Opened by the link, at the top and further down.
        for opened in [link.clone(), link.join("sub")] {
            let status = status(&opened).unwrap().unwrap();
            assert_eq!(status.root, real);
            let modified = Some(PathState::Changed(Change::Modified));
            for top in [&link, &real] {
                assert_eq!(status.state_of(&top.join("sub/a.txt"), false), modified);
                assert_eq!(status.state_of(&top.join("sub"), true), modified);
                assert_eq!(status.state_of(top, true), modified);
                assert!(status.contains(&top.join("b.txt")));
            }
            let paths: Vec<&Path> = status.entries.iter().map(|e| e.path.as_path()).collect();
            assert_eq!(paths, [link.join("b.txt"), link.join("sub/a.txt")]);

            // Git takes the paths in the link's spelling too.
            let paths: Vec<PathBuf> = status.entries.iter().map(|e| e.path.clone()).collect();
            stage(&status.root, &paths).unwrap();
            let staged = super::status(&opened).unwrap().unwrap();
            assert_eq!(staged.staged().count(), 2);
            assert_eq!(staged.unstaged().count(), 0);
            unstage(&status.root, &paths).unwrap();
            let unstaged = super::status(&opened).unwrap().unwrap();
            assert_eq!(unstaged.staged().count(), 0);
            assert_eq!(unstaged.unstaged().count(), 2);
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_repository_without_a_commit_has_a_status_and_takes_staging() {
        let Some(dir) = empty_repo("unborn") else {
            return;
        };
        let empty = status(&dir).unwrap().unwrap();
        assert_eq!(empty.branch.as_deref(), Some("main"));
        assert_eq!(empty.head, None);
        assert!(empty.entries.is_empty());

        let (a, b) = (dir.join("a.txt"), dir.join("src/b.txt"));
        write(&a, "one\n");
        write(&b, "one\n");
        let untracked = Some(Change::Untracked);
        let new = status(&dir).unwrap().unwrap();
        let expected = [("a.txt", None, untracked), ("src/b.txt", None, untracked)];
        assert_eq!(listed(&new, &dir), expected);

        stage(&new.root, &[a.clone(), b.clone()]).unwrap();
        // Changed again after it was staged.
        write(&a, "two\n");
        let staged = status(&dir).unwrap().unwrap();
        use Change::*;
        let expected = [
            ("a.txt", Some(Added), Some(Modified)),
            ("src/b.txt", Some(Added), None),
        ];
        assert_eq!(listed(&staged, &dir), expected);

        unstage(&new.root, &[a.clone(), b.clone()]).unwrap();
        let unstaged = status(&dir).unwrap().unwrap();
        let expected = [("a.txt", None, untracked), ("src/b.txt", None, untracked)];
        assert_eq!(listed(&unstaged, &dir), expected);
        // The files are as they were.
        assert_eq!(fs::read_to_string(&a).unwrap(), "two\n");
        assert_eq!(fs::read_to_string(&b).unwrap(), "one\n");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn stages_and_unstages_changes_new_files_deletions_and_renames() {
        let files = [
            ("modified.txt", "one\n"),
            ("deleted.txt", "one\n"),
            ("old.txt", "a text long enough to be known again\n"),
            ("odd [1]*.txt", "one\n"),
            ("odd 1x.txt", "one\n"),
        ];
        let Some(dir) = repo("staging", &files) else {
            return;
        };
        let at = |name: &str| dir.join(name);
        write(&at("modified.txt"), "two\n");
        fs::remove_file(at("deleted.txt")).unwrap();
        write(&at("new.txt"), "new\n");
        fs::rename(at("old.txt"), at("new name.txt")).unwrap();
        write(&at("odd [1]*.txt"), "two\n");
        write(&at("odd 1x.txt"), "two\n");

        use Change::*;
        let before = status(&dir).unwrap().unwrap();
        let expected = [
            ("deleted.txt", None, Some(Deleted)),
            ("modified.txt", None, Some(Modified)),
            ("new name.txt", None, Some(Untracked)),
            ("new.txt", None, Some(Untracked)),
            ("odd 1x.txt", None, Some(Modified)),
            ("odd [1]*.txt", None, Some(Modified)),
            ("old.txt", None, Some(Deleted)),
        ];
        assert_eq!(listed(&before, &dir), expected);

        // A name is not a pattern: only the file named is staged.
        stage(&before.root, &[at("odd [1]*.txt")]).unwrap();
        let one = status(&dir).unwrap().unwrap();
        let staged: Vec<&Path> = one.staged().map(|e| e.path.as_path()).collect();
        assert_eq!(staged, [at("odd [1]*.txt")]);

        let all: Vec<PathBuf> = before.entries.iter().map(|e| e.path.clone()).collect();
        stage(&before.root, &all).unwrap();
        let staged = status(&dir).unwrap().unwrap();
        let expected = [
            ("deleted.txt", Some(Deleted), None),
            ("modified.txt", Some(Modified), None),
            ("new name.txt", Some(Renamed), None),
            ("new.txt", Some(Added), None),
            ("odd 1x.txt", Some(Modified), None),
            ("odd [1]*.txt", Some(Modified), None),
        ];
        assert_eq!(listed(&staged, &dir), expected);
        let renamed = &staged.entries[2];
        assert_eq!(renamed.renamed_from, Some(at("old.txt")));

        // Back again; a rename with the name it had before.
        let mut all: Vec<PathBuf> = staged.entries.iter().map(|e| e.path.clone()).collect();
        all.extend(staged.entries.iter().filter_map(|e| e.renamed_from.clone()));
        unstage(&staged.root, &all).unwrap();
        let after = status(&dir).unwrap().unwrap();
        assert_eq!(after.entries, before.entries);
        assert_eq!(fs::read_to_string(at("modified.txt")).unwrap(), "two\n");
        assert!(!at("deleted.txt").exists());

        // Nothing to do is not an error; a file git knows nothing of is.
        stage(&before.root, &[]).unwrap();
        unstage(&before.root, &[]).unwrap();
        assert!(stage(&before.root, &[at("missing.txt")]).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn discards_changes_and_deletions_but_not_what_is_staged() {
        let files = [
            ("modified.txt", "one\n"),
            ("deleted.txt", "one\n"),
            ("both.txt", "one\n"),
            ("odd [1]*.txt", "one\n"),
            ("untouched.txt", "one\n"),
        ];
        let Some(dir) = repo("discard", &files) else {
            return;
        };
        let at = |name: &str| dir.join(name);
        write(&at("modified.txt"), "two\n");
        fs::remove_file(at("deleted.txt")).unwrap();
        write(&at("both.txt"), "two\n");
        do_git(&dir, &["add", "both.txt"]);
        write(&at("both.txt"), "three\n");
        write(&at("odd [1]*.txt"), "two\n");
        write(&at("untouched.txt"), "two\n");
        write(&at("new.txt"), "new\n");

        let paths = ["modified.txt", "deleted.txt", "both.txt", "odd [1]*.txt"].map(at);
        discard(&dir, &paths).unwrap();
        assert_eq!(fs::read_to_string(at("modified.txt")).unwrap(), "one\n");
        assert_eq!(fs::read_to_string(at("deleted.txt")).unwrap(), "one\n");
        assert_eq!(fs::read_to_string(at("odd [1]*.txt")).unwrap(), "one\n");
        // What was staged is what the file goes back to.
        assert_eq!(fs::read_to_string(at("both.txt")).unwrap(), "two\n");
        // Only the files named.
        assert_eq!(fs::read_to_string(at("untouched.txt")).unwrap(), "two\n");
        use Change::*;
        let expected = [
            ("both.txt", Some(Modified), None),
            ("new.txt", None, Some(Untracked)),
            ("untouched.txt", None, Some(Modified)),
        ];
        assert_eq!(listed(&status(&dir).unwrap().unwrap(), &dir), expected);

        // A file git knows nothing of can't be brought back, and is left.
        discard(&dir, &[]).unwrap();
        assert!(discard(&dir, &[at("new.txt")]).is_err());
        assert_eq!(fs::read_to_string(at("new.txt")).unwrap(), "new\n");
        fs::remove_dir_all(&dir).unwrap();
    }

    /// The messages of the commits of `dir`, newest first.
    fn messages(dir: &Path, of: &str) -> Vec<String> {
        let output = git(dir).args(["log", "--format=%s", of]).output().unwrap();
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .map(str::to_string)
            .collect()
    }

    #[test]
    fn commits_what_is_staged_or_everything() {
        let Some(dir) = repo("commit", &[("a.txt", "one\n"), ("b.txt", "one\n")]) else {
            return;
        };
        write(&dir.join("a.txt"), "two\n");
        write(&dir.join("b.txt"), "two\n");
        write(&dir.join("new.txt"), "new\n");
        // Nothing is staged: there is nothing to commit.
        assert!(commit(&dir, "nothing", false).is_err());

        stage(&dir, &[dir.join("a.txt")]).unwrap();
        commit(&dir, "only a, with \"quotes\" -and a dash", false).unwrap();
        assert_eq!(
            messages(&dir, "HEAD"),
            ["only a, with \"quotes\" -and a dash", "first"]
        );
        use Change::*;
        let expected = [
            ("b.txt", None, Some(Modified)),
            ("new.txt", None, Some(Untracked)),
        ];
        assert_eq!(listed(&status(&dir).unwrap().unwrap(), &dir), expected);

        // Staged since the caller last looked: only that goes in, even
        // when asked for everything.
        stage(&dir, &[dir.join("b.txt")]).unwrap();
        commit(&dir, "only b", true).unwrap();
        assert_eq!(messages(&dir, "HEAD").len(), 3);
        let expected = [("new.txt", None, Some(Untracked))];
        assert_eq!(listed(&status(&dir).unwrap().unwrap(), &dir), expected);

        commit(&dir, "the rest", true).unwrap();
        assert_eq!(messages(&dir, "HEAD").len(), 4);
        assert!(status(&dir).unwrap().unwrap().entries.is_empty());
        // A message is needed.
        write(&dir.join("a.txt"), "three\n");
        assert!(commit(&dir, "", true).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn pushes_to_the_branch_followed_or_to_origin() {
        let Some(top) = temp_dir("push") else {
            return;
        };
        let remote = top.join("remote.git");
        fs::create_dir_all(&remote).unwrap();
        do_git(
            &remote,
            &["init", "--quiet", "--bare", "--initial-branch=main"],
        );
        let dir = top.join("work");
        fs::create_dir_all(&dir).unwrap();
        do_git(&dir, &["init", "--quiet", "--initial-branch=main"]);
        write(&dir.join("a.txt"), "one\n");
        commit_all(&dir, "first");

        // Nowhere to push to.
        let before = status(&dir).unwrap().unwrap();
        assert_eq!(before.upstream, None);
        assert!(before.can_push());
        assert!(push(&dir).is_err());

        // The first push makes the branch follow the one it was sent to.
        do_git(&dir, &["remote", "add", "origin", remote.to_str().unwrap()]);
        push(&dir).unwrap();
        assert_eq!(messages(&remote, "main"), ["first"]);
        let pushed = status(&dir).unwrap().unwrap();
        assert_eq!(pushed.upstream.as_deref(), Some("origin/main"));
        assert_eq!((pushed.ahead, pushed.behind), (0, 0));
        assert!(!pushed.can_push());

        write(&dir.join("a.txt"), "two\n");
        commit(&dir, "second", true).unwrap();
        let ahead = status(&dir).unwrap().unwrap();
        assert_eq!(ahead.ahead, 1);
        assert!(ahead.can_push());
        push(&dir).unwrap();
        assert_eq!(messages(&remote, "main"), ["second", "first"]);
        assert_eq!(status(&dir).unwrap().unwrap().ahead, 0);

        // With no branch checked out there is nothing to send.
        do_git(&dir, &["checkout", "--quiet", "--detach"]);
        assert!(!status(&dir).unwrap().unwrap().can_push());
        assert!(push(&dir).is_err());
        fs::remove_dir_all(&top).unwrap();
    }

    fn do_git_output(dir: &Path, args: &[&str]) -> String {
        let output = git(dir).args(args).output().unwrap();
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    }

    #[test]
    fn pulls_only_what_fast_forwards() {
        let Some(top) = temp_dir("pull") else {
            return;
        };
        let remote = top.join("remote.git");
        fs::create_dir_all(&remote).unwrap();
        do_git(
            &remote,
            &["init", "--quiet", "--bare", "--initial-branch=main"],
        );
        let dir = top.join("work");
        fs::create_dir_all(&dir).unwrap();
        do_git(&dir, &["init", "--quiet", "--initial-branch=main"]);
        write(&dir.join("a.txt"), "one\n");
        commit_all(&dir, "first");

        // No remote branch is followed: nothing to pull from.
        assert!(!status(&dir).unwrap().unwrap().can_pull());
        let error = pull(&dir).unwrap_err();
        assert!(error.to_string().contains("follows no remote branch"));

        do_git(&dir, &["remote", "add", "origin", remote.to_str().unwrap()]);
        push(&dir).unwrap();
        assert!(status(&dir).unwrap().unwrap().can_pull());

        // Another clone sends a commit.
        let other = top.join("other");
        do_git(
            &top,
            &[
                "clone",
                "--quiet",
                remote.to_str().unwrap(),
                other.to_str().unwrap(),
            ],
        );
        write(&other.join("b.txt"), "from elsewhere\n");
        commit_all(&other, "second");
        push(&other).unwrap();

        pull(&dir).unwrap();
        assert_eq!(messages(&dir, "main"), ["second", "first"]);
        assert_eq!(
            fs::read_to_string(dir.join("b.txt")).unwrap(),
            "from elsewhere\n"
        );
        let pulled = status(&dir).unwrap().unwrap();
        assert_eq!((pulled.ahead, pulled.behind), (0, 0));
        // Nothing new is no failure.
        pull(&dir).unwrap();

        // The branches go apart: a commit on each side. Nothing is merged
        // or moved, and git's own words are the error.
        write(&other.join("c.txt"), "theirs\n");
        commit_all(&other, "theirs");
        push(&other).unwrap();
        write(&dir.join("d.txt"), "mine\n");
        commit_all(&dir, "mine");
        let head = do_git_output(&dir, &["rev-parse", "HEAD"]);
        let error = pull(&dir).unwrap_err();
        assert!(!error.to_string().is_empty());
        assert_eq!(do_git_output(&dir, &["rev-parse", "HEAD"]), head);
        assert_eq!(messages(&dir, "main"), ["mine", "second", "first"]);
        assert!(!dir.join("c.txt").exists());
        // Even where git is set to rebase.
        do_git(&dir, &["config", "pull.rebase", "true"]);
        assert!(pull(&dir).is_err());
        assert_eq!(do_git_output(&dir, &["rev-parse", "HEAD"]), head);
        fs::remove_dir_all(&top).unwrap();
    }

    #[test]
    fn pushes_the_first_commit_to_an_empty_repository_that_was_cloned() {
        let Some(top) = temp_dir("push-empty") else {
            return;
        };
        let remote = top.join("remote.git");
        fs::create_dir_all(&remote).unwrap();
        do_git(
            &remote,
            &["init", "--quiet", "--bare", "--initial-branch=main"],
        );
        do_git(&top, &["clone", "--quiet", "remote.git", "work"]);
        let dir = top.join("work");
        // Nothing to send before the first commit.
        assert!(!status(&dir).unwrap().unwrap().can_push());
        write(&dir.join("a.txt"), "one\n");
        commit_all(&dir, "first");

        // The branch follows one that is not there yet, so git has
        // nothing to count against.
        let before = status(&dir).unwrap().unwrap();
        assert_eq!(before.upstream.as_deref(), Some("origin/main"));
        assert_eq!(before.ahead, 0);
        assert!(before.can_push());
        push(&dir).unwrap();
        assert_eq!(messages(&remote, "main"), ["first"]);
        assert!(!status(&dir).unwrap().unwrap().can_push());
        fs::remove_dir_all(&top).unwrap();
    }

    #[test]
    fn many_paths_are_staged_a_part_at_a_time() {
        let Some(dir) = empty_repo("many") else {
            return;
        };
        let long = "a-rather-long-name-to-fill-the-command-line-sooner";
        let paths: Vec<PathBuf> = (0..400)
            .map(|number| dir.join(format!("{long}/{long}-{number}.txt")))
            .collect();
        for path in &paths {
            write(path, "one\n");
        }
        stage(&dir, &paths).unwrap();
        let status = status(&dir).unwrap().unwrap();
        assert_eq!(status.staged().count(), 400);
        assert_eq!(status.unstaged().count(), 0);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_head_without_a_branch_is_named_by_its_commit() {
        let Some(dir) = repo("detached", &[("a.txt", "one\n")]) else {
            return;
        };
        do_git(&dir, &["checkout", "--quiet", "--detach"]);
        let status = status(&dir).unwrap().unwrap();
        assert_eq!(status.branch, None);
        assert_eq!(status.head.as_ref().map(String::len), Some(SHORT_NAME));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn ignored_files_named_are_carried_and_no_others() {
        let Some(dir) = repo(
            "named",
            &[
                ("a.txt", "a\n"),
                (".gitignore", "investigations/\ntarget/\n"),
            ],
        ) else {
            return;
        };
        let tree = note_tree(&dir).unwrap();
        write(&dir.join("investigations/r.md"), "report\n");
        write(&dir.join("target/x"), "built\n");
        let named = [
            PathBuf::from("investigations/r.md"),
            PathBuf::from("investigations/missing.md"),
        ];
        // Not named, nothing ignored is in the patch.
        assert!(patch_since(&dir, &tree, &[]).unwrap().1.is_empty());
        // Named, the report is; what is not there is passed over.
        let (patch, files) = patch_since(&dir, &tree, &named).unwrap();
        assert_eq!(files, [PathBuf::from("investigations/r.md")]);
        assert!(String::from_utf8_lossy(&patch).contains("+report"));
        assert_eq!(
            changed_since(&dir, &tree, &named).unwrap(),
            [(PathBuf::from("investigations/r.md"), Since::Added)]
        );
        // Put back, it is taken away, and one named and made since,
        // staged by nothing before; what was not named stays.
        write(&dir.join("investigations/missing.md"), "late\n");
        restore_tree(&dir, &tree, &named).unwrap();
        assert!(!dir.join("investigations/r.md").exists());
        assert!(!dir.join("investigations/missing.md").exists());
        assert!(dir.join("target/x").exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_tasks_branch_is_named_from_its_number_and_title() {
        assert_eq!(branch_name_for(12, "Fix save"), "task-12-fix-save");
        assert_eq!(
            branch_name_for(3, "  --Fix: the `save` (again)!!  "),
            "task-3-fix-the-save-again"
        );
        assert_eq!(branch_name_for(4, "a/b..c.lock"), "task-4-a-b-c-lock");
        assert_eq!(branch_name_for(5, "Ünïcödé ok"), "task-5-n-c-d-ok");
        // No ASCII letter or digit at all.
        assert_eq!(branch_name_for(6, "Сохранение 😀"), "task-6");
        assert_eq!(branch_name_for(7, ""), "task-7");
        assert_eq!(branch_name_for(8, "-.-"), "task-8");
        assert_eq!(branch_name_for(9, "2024 plan"), "task-9-2024-plan");
        // At most so long, and no dash left at the end of what was cut.
        let long = branch_name_for(10, &"abc ".repeat(40));
        assert!(long.len() <= "task-10-".len() + BRANCH_SLUG, "{long}");
        assert!(!long.ends_with('-'), "{long}");
        assert_eq!(
            branch_name_for(11, &format!("{} tail", "x".repeat(39))),
            format!("task-11-{}", "x".repeat(39))
        );
    }

    #[test]
    fn every_tasks_branch_is_a_name_git_takes() {
        let Some(dir) = temp_dir("branch-names") else {
            return;
        };
        for (number, title) in [
            (1, "Fix save"),
            (2, "a/b..c.lock"),
            (3, "@{-1}"),
            (4, "-x"),
            (5, "HEAD"),
            (6, "Сохранение"),
            (7, "~^:?*[\\ end."),
            (8, &"Long title with words ".repeat(5)),
        ] {
            let name = branch_name_for(number, title);
            assert!(
                run_git(&dir, &["check-ref-format", "--branch", &name]),
                "{title:?} gave {name:?}"
            );
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_branch_is_made_and_switched_to_with_what_is_changed_carried_along() {
        let Some(dir) = repo("create-branch", &[("a.txt", "one\n"), ("b.txt", "two\n")]) else {
            return;
        };
        // Changed, staged and new, as they are on disk.
        write(&dir.join("a.txt"), "one\r\nchanged\n");
        write(&dir.join("b.txt"), "two\nstaged\n");
        do_git(&dir, &["add", "b.txt"]);
        write(&dir.join("new.txt"), "new\n");
        create_branch(&dir, "task-1-fix-save").unwrap();
        let after = status(&dir).unwrap().unwrap();
        assert_eq!(after.branch.as_deref(), Some("task-1-fix-save"));
        assert_eq!(fs::read(dir.join("a.txt")).unwrap(), b"one\r\nchanged\n");
        assert_eq!(fs::read(dir.join("b.txt")).unwrap(), b"two\nstaged\n");
        assert_eq!(fs::read(dir.join("new.txt")).unwrap(), b"new\n");
        assert_eq!(
            listed(&after, &dir),
            [
                ("a.txt", None, Some(Change::Modified)),
                ("b.txt", Some(Change::Modified), None),
                ("new.txt", None, Some(Change::Untracked)),
            ]
        );
        // A name that is there is refused, as git says it; nothing moves.
        let error = create_branch(&dir, "main").unwrap_err().to_string();
        assert!(error.contains("already exists"), "{error}");
        let still = status(&dir).unwrap().unwrap();
        assert_eq!(still.branch.as_deref(), Some("task-1-fix-save"));
        // So is one taken for an option, or one git does not take.
        assert!(create_branch(&dir, "-x").is_err());
        assert!(create_branch(&dir, "").is_err());
        assert!(create_branch(&dir, "a..b").is_err());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_branch_is_made_before_the_first_commit_too_but_not_outside_a_repository() {
        let Some(dir) = empty_repo("create-branch-unborn") else {
            return;
        };
        create_branch(&dir, "task-2").unwrap();
        assert_eq!(
            status(&dir).unwrap().unwrap().branch.as_deref(),
            Some("task-2")
        );
        fs::remove_dir_all(&dir).unwrap();
        let Some(dir) = temp_dir("create-branch-nowhere") else {
            return;
        };
        let error = create_branch(&dir, "task-3").unwrap_err().to_string();
        assert!(error.contains("not a git repository"), "{error}");
        fs::remove_dir_all(&dir).unwrap();
    }
}
