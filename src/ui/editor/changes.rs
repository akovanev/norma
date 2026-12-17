//! Which lines of an open file differ from what git has staged, for the
//! marks beside the line numbers.
//!
//! Git is asked for the staged text on a background thread, one file at a
//! time (and in turn with what the tabs that compare want of it), when a
//! file is read and when git's answers may have changed. The
//! text being edited is compared with it on a background thread too, each
//! time it has changed; what comes back for a text that is no longer the
//! one shown is dropped.

use std::{path::Path, sync::Arc, time::Duration};

use gpui::{AppContext, Context};

use super::{Editor, FileId, OpenFile};
use crate::model::{
    diff::LineMarks,
    git::{self, FileText, Kept},
};

/// A file of more lines than this is compared only once nothing has been
/// typed in it for a moment: taking a copy of it to compare is not free.
const MANY_LINES: usize = 50_000;
const LARGE_FILE_DELAY: Duration = Duration::from_millis(300);

/// What is known of how an open file differs from what git has staged.
/// Kept once for the file, however many tabs show it.
#[derive(Default)]
pub(super) struct Changes {
    /// The text git has staged. `None` when there is none to compare with:
    /// a new file, one in no repository, one that is not text, no git.
    base: Option<Arc<str>>,
    /// Git has answered since the file was opened.
    asked: bool,
    /// The lines that differ, as last worked out.
    marks: LineMarks,
    /// The revision of the text that `marks` are for, if they are for the
    /// text and the `base` there are now.
    marked: Option<u64>,
    /// The text is being compared right now.
    comparing: bool,
    /// Counts the texts the file has held: one that is read again starts
    /// its revisions over, so they alone don't tell two texts apart.
    generation: u64,
}

impl Changes {
    /// The lines that differ, as last worked out.
    pub fn marks(&self) -> &LineMarks {
        &self.marks
    }

    /// Counts the texts the file has held; see `generation`.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// The file was read again: what is being worked out is for the text
    /// it held before. The marks stay until there are new ones, since most
    /// of the time they will be the same.
    pub fn reloaded(&mut self) {
        self.generation += 1;
        self.marked = None;
        self.comparing = false;
    }
}

impl Editor {
    /// Takes in that what git says may have changed. `listed` says whether
    /// git lists the file at a path as changed.
    ///
    /// Git is asked again for the staged text of the open files that could
    /// have another now: the ones it lists, and the ones that differ from
    /// what it had. A file that is as git has it, and that git does not
    /// list, has changed neither here nor there.
    pub fn git_changed(&mut self, listed: impl Fn(&Path) -> bool, cx: &mut Context<Self>) {
        let wanted: Vec<FileId> = self
            .files
            .iter()
            .filter(|file| file.buffer().is_some())
            .filter(|file| {
                !file.changes.asked
                    || !file.changes.marks.is_empty()
                    || file.is_dirty()
                    || listed(&file.path)
            })
            .map(|file| file.id)
            .collect();
        for id in wanted {
            self.want_base(id, cx);
        }
    }

    /// Asks git for the staged text of the file `id`, after what it is
    /// being asked already.
    pub(super) fn want_base(&mut self, id: FileId, cx: &mut Context<Self>) {
        if !self.bases_wanted.contains(&id) {
            self.bases_wanted.push(id);
        }
        self.ask_git(cx);
    }

    /// Asks git what is wanted of it: the staged texts of open files, and
    /// the texts of the comparisons that are open. On a background thread,
    /// one question after the other; what is wanted while it is at it is
    /// asked when it is done.
    pub(super) fn ask_git(&mut self, cx: &mut Context<Self>) {
        if self.asking_git {
            return;
        }
        let bases: Vec<_> = std::mem::take(&mut self.bases_wanted)
            .into_iter()
            .filter_map(|id| {
                let file = self.file_by_id(id)?;
                file.buffer()?;
                Some((id, file.path.clone(), file.changes.base.clone()))
            })
            .collect();
        let diffs: Vec<_> = std::mem::take(&mut self.diffs_wanted)
            .into_iter()
            .filter_map(|id| self.diff_question(id))
            .collect();
        if bases.is_empty() && diffs.is_empty() {
            return;
        }
        self.asking_git = true;
        cx.spawn(async move |this, cx| {
            let (bases, diffs) = cx
                .background_spawn(async move {
                    let bases: Vec<_> = bases
                        .into_iter()
                        .map(|(id, path, known)| {
                            let base = staged_text(&path);
                            // Compared here, not on the main thread. `None`
                            // for a text that is the one known already.
                            let news = (base.as_deref() != known.as_deref()).then_some(base);
                            (id, path, news)
                        })
                        .collect();
                    let diffs: Vec<_> = diffs
                        .into_iter()
                        .map(|question| question.answer())
                        .collect();
                    (bases, diffs)
                })
                .await;
            this.update(cx, |this, cx| {
                this.asking_git = false;
                for (id, path, news) in bases {
                    let Some(file) = this.file_by_id_mut(id) else {
                        // Closed meanwhile.
                        continue;
                    };
                    if file.path != path {
                        // Renamed meanwhile: that was another file's text.
                        this.bases_wanted.push(id);
                        continue;
                    }
                    file.changes.asked = true;
                    if let Some(base) = news {
                        if base.is_none() {
                            file.changes.marks = LineMarks::default();
                        }
                        file.changes.base = base;
                        file.changes.marked = None;
                    }
                }
                for (id, read) in diffs {
                    this.show_diff(id, read, cx);
                }
                this.ask_git(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Works out again which lines of the file `id` differ from what git
    /// has staged, if its text or that has changed since they were. On a
    /// background thread, one comparison of a file at a time. Called as
    /// the file is drawn: it costs nothing when nothing has changed.
    pub(super) fn mark_changes(&mut self, id: FileId, cx: &mut Context<Self>) {
        let Some(file) = self.file_by_id_mut(id) else {
            return;
        };
        let Some(buffer) = file.buffer() else {
            return;
        };
        let changes = &file.changes;
        if changes.base.is_none() || changes.comparing || changes.marked == Some(buffer.revision())
        {
            return;
        }
        // Typing is what comes in a run; a text that was just read, or has
        // another text to be compared with, is compared at once.
        let slow = buffer.line_count() > MANY_LINES && changes.marked.is_some();
        let generation = changes.generation;
        file.changes.comparing = true;
        cx.spawn(async move |this, cx| {
            if slow {
                cx.background_executor().timer(LARGE_FILE_DELAY).await;
            }
            // The text as it is now, which may be later than when this was
            // asked for.
            let taken = this.update(cx, |this, _| {
                let file = this.file_by_id_mut(id)?;
                if file.changes.generation != generation {
                    return None;
                }
                let taken = file
                    .buffer()
                    .zip(file.changes.base.clone())
                    .map(|(buffer, base)| (base, buffer.to_file_contents(), buffer.revision()));
                if taken.is_none() {
                    file.changes.comparing = false;
                }
                taken
            });
            let Ok(Some((base, text, revision))) = taken else {
                return;
            };
            let compared = base.clone();
            let marks = cx
                .background_spawn(async move { LineMarks::between(&compared, &text) })
                .await;
            this.update(cx, |this, cx| {
                let Some(file) = this.file_by_id_mut(id) else {
                    return;
                };
                let changes = &mut file.changes;
                if changes.generation != generation {
                    // Read again meanwhile; that text is compared by itself.
                    return;
                }
                changes.comparing = false;
                let same_base = changes
                    .base
                    .as_ref()
                    .is_some_and(|now| Arc::ptr_eq(now, &base));
                if same_base {
                    changes.marks = marks;
                    changes.marked = Some(revision);
                }
                // Drawn again with the marks; and compared again then, if
                // the text has changed meanwhile.
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// What the gutter marks beside each row of the file shown in the pane
    /// at `pane`, counting from the left: `|` for a line that is changed,
    /// `-` where lines are gone, `+` for both and `.` for neither. For
    /// tests.
    pub fn row_changes(&self, pane: usize) -> String {
        let Some(id) = self.panes.get(pane).map(|pane| pane.id) else {
            return String::new();
        };
        let count = self
            .shown_at(pane)
            .and_then(|(tab, file)| Some(tab.rows.count(file.buffer()?)))
            .unwrap_or(0);
        self.row_marks(id, 0..count)
            .iter()
            .map(|mark| {
                let gone = mark.deleted_above || mark.deleted_below;
                match (mark.changed, gone) {
                    (true, true) => '+',
                    (true, false) => '|',
                    (false, true) => '-',
                    (false, false) => '.',
                }
            })
            .collect()
    }

    /// Whether the marks of the file being shown are for its text as it is
    /// now, or there is nothing to compare it with. For tests, to wait for
    /// them.
    pub fn changes_are_marked(&self) -> bool {
        self.file().is_none_or(|file| {
            let changes = &file.changes;
            let settled = changes.base.is_none()
                || changes.marked == file.buffer().map(|buffer| buffer.revision());
            changes.asked && settled && !self.asking_git
        })
    }
}

impl OpenFile {
    /// The lines that differ from what git has staged, as last worked out.
    pub(super) fn marks(&self) -> &LineMarks {
        self.changes.marks()
    }
}

/// The text git has staged of the file at `path`, if there is one to
/// compare with. Blocking.
fn staged_text(path: &Path) -> Option<Arc<str>> {
    // Asked from the folder the file is in, so that nothing needs to be
    // known of the repository.
    let folder = path.parent()?;
    let name = Path::new(path.file_name()?);
    match git::file_text(folder, name, Kept::Index) {
        Ok(FileText::Text(text)) => Some(text.into()),
        // No marks for what can't be compared, and nothing said: git says
        // what is wrong with it where it is asked to do something.
        Ok(FileText::Missing | FileText::Binary | FileText::TooLarge(_)) | Err(_) => None,
    }
}
