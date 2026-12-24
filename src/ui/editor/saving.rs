//! Writing changes to disk, and closing files without losing any.
//!
//! Changes are saved by themselves a moment after the last one, so there is
//! normally nothing to remember to save. The exception is a file that
//! something else has changed on disk meanwhile: that is never replaced
//! without asking.

use std::{
    io,
    path::{Path, PathBuf},
    time::Duration,
};

use gpui::{AppContext, AsyncWindowContext, Context, Entity, PromptLevel, Window};

use super::{Editor, FileId, PaneId};
use crate::{
    model::{
        buffer::SavePoint,
        file_ops::{self, Stamp},
        paths::display_name,
    },
    ui::alert,
};

/// How long after the last change a file is saved.
pub const AUTO_SAVE_DELAY: Duration = Duration::from_secs(1);

/// Why the changes in a file are not being saved by themselves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveProblem {
    /// Something else changed or removed the file after it was read.
    /// Nothing is written until the user says to replace it.
    ChangedOnDisk,
    /// Writing failed; holds the reason. Tried again after the next change.
    Failed(String),
}

/// What a write is for, which decides what happens when it is done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Why {
    /// A moment has passed since the last change. Says nothing if it fails;
    /// the tab and the header show it.
    Auto,
    /// The user asked to save.
    Save,
    /// The user is closing the file, which goes once it is saved.
    Close,
    /// Other folders are being opened. The file goes if it can be saved,
    /// and stays, without a question, if it can't.
    CloseQuietly,
}

/// A write of a file to disk.
#[derive(Debug, Clone, Copy)]
pub(super) struct Write {
    /// Replace the file even if something else has changed it.
    overwrite: bool,
    why: Why,
}

/// Waits until no file under `paths` is being written by `editor`. Hold
/// them first ([`Editor::hold_writes`]), or another write may start.
pub(crate) async fn writes_settled(
    editor: &Entity<Editor>,
    paths: &[PathBuf],
    cx: &mut AsyncWindowContext,
) {
    while editor.read_with(cx, |editor, _| editor.writing_under(paths)) {
        cx.background_executor()
            .timer(Duration::from_millis(10))
            .await;
    }
}

impl Editor {
    // ---- Saving ----

    /// Saves the file being shown a moment from now, unless it is changed
    /// again first. Call after every change to the text.
    pub(super) fn schedule_auto_save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.file().map(|file| file.id) else {
            return;
        };
        let Some(file) = self.file_by_id_mut(id) else {
            return;
        };
        // Replacing the wait that was going on cancels it.
        file.auto_save = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(AUTO_SAVE_DELAY).await;
                let done = this.update_in(cx, |this, window, cx| this.auto_save(id, window, cx));
                if !matches!(done, Ok(false)) {
                    break;
                }
            }
        }));
    }

    /// Saves the file `id` if it has changes and nothing stands in the way.
    /// Gives `false` if it should be tried again in a moment.
    fn auto_save(&mut self, id: FileId, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let shown = self.file().is_some_and(|file| file.id == id);
        let Some(file) = self.file_by_id(id) else {
            return true;
        };
        if !file.is_dirty() || file.problem == Some(SaveProblem::ChangedOnDisk) {
            return true;
        }
        // Half of an accented letter is not worth writing.
        if shown && self.composing.is_some() {
            return false;
        }
        let write = Write {
            overwrite: false,
            why: Why::Auto,
        };
        self.start_write(id, write, window, cx);
        true
    }

    /// Saves the file being shown now. Asks first if the file has been
    /// changed on disk by something else since it was read.
    pub fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A task's summary or description being edited is what is saved.
        if self.save_issue_in_active(cx) {
            return;
        }
        if let Some(id) = self.file().map(|file| file.id) {
            let write = Write {
                overwrite: false,
                why: Why::Save,
            };
            self.start_write(id, write, window, cx);
        }
    }

    /// Writes the file being shown to disk, whatever is there now.
    pub fn write(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.file().map(|file| file.id) {
            self.overwrite(id, Why::Save, window, cx);
        }
    }

    fn overwrite(&mut self, id: FileId, why: Why, window: &mut Window, cx: &mut Context<Self>) {
        let write = Write {
            overwrite: true,
            why,
        };
        self.start_write(id, write, window, cx);
    }

    /// Writes the file `id` to disk on a background thread.
    fn start_write(
        &mut self,
        id: FileId,
        write: Write,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let held = self
            .file_by_id(id)
            .is_some_and(|file| self.is_held(&file.path));
        let Some(file) = self.file_by_id_mut(id) else {
            return;
        };
        if file.writing || held {
            // One at a time: two writes of a file could finish in the wrong
            // order and leave the older text on disk. This one starts when
            // the other is done, or the file is let go, unless something
            // the user asked for is waiting already.
            if write.why != Why::Auto || file.next_write.is_none() {
                file.next_write = Some(write);
            }
            return;
        }
        let path = file.path.clone();
        let known = file.stamp;
        let Some(buffer) = file.buffer_mut() else {
            return;
        };
        if buffer.read_only().is_some() {
            return;
        }
        let contents = buffer.to_file_contents();
        let point = buffer.save_point();
        file.writing = true;

        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    if write.overwrite {
                        file_ops::write_file(&path, contents.as_bytes()).map(Some)
                    } else {
                        file_ops::write_file_if_unchanged(&path, contents.as_bytes(), known)
                    }
                })
                .await;
            this.update_in(cx, |this, window, cx| {
                this.finish_write(id, write.why, point, result, window, cx)
            })
            .ok();
        })
        .detach();
    }

    /// Takes in how a write of the file `id` went: `None` for a file that
    /// was left alone because something else had changed it.
    fn finish_write(
        &mut self,
        id: FileId,
        why: Why,
        point: SavePoint,
        result: io::Result<Option<Stamp>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(file) = self.file_by_id_mut(id) else {
            // Closed meanwhile.
            return;
        };
        file.writing = false;
        let next = file.next_write.take();
        let read_again = std::mem::take(&mut file.read_again);
        match result {
            Ok(Some(stamp)) => {
                file.stamp = Some(stamp);
                file.problem = None;
                if let Some(buffer) = file.buffer_mut() {
                    buffer.mark_saved(point);
                }
            }
            Ok(None) => file.problem = Some(SaveProblem::ChangedOnDisk),
            Err(error) => file.problem = Some(SaveProblem::Failed(error.to_string())),
        }
        let name = display_name(&file.path);
        let dirty = file.is_dirty();
        let problem = file.problem.clone();
        cx.notify();

        match (why, problem) {
            (Why::Auto, _) | (Why::Save, None) => {}
            (Why::Save, Some(SaveProblem::ChangedOnDisk)) => self.ask_to_overwrite(id, window, cx),
            (Why::Save, Some(SaveProblem::Failed(reason))) => alert(
                &format!("“{name}” could not be saved."),
                &reason,
                window,
                cx,
            ),
            // Typed in while it was being saved: it stays open.
            (Why::Close | Why::CloseQuietly, None) if dirty => {}
            (Why::Close | Why::CloseQuietly, None) => return self.remove(id, cx),
            (Why::Close, Some(_)) => self.ask_to_close(id, window, cx),
            (Why::CloseQuietly, Some(_)) => {}
        }

        match next {
            Some(write) if write.why == Why::Auto => {
                self.auto_save(id, window, cx);
            }
            Some(write) => self.start_write(id, write, window, cx),
            None => {}
        }
        if read_again {
            self.load(id, cx);
        }
    }

    // ---- Holding writes back ----

    /// Whether the file at `path` is under something that is held.
    fn is_held(&self, path: &Path) -> bool {
        self.held.iter().any(|held| path.starts_with(held))
    }

    /// Starts no write of a file under `paths` until they are let go with
    /// [`Editor::release_writes`]: something else is about to write or
    /// move them. A write already going on goes on; wait for it with
    /// [`Editor::writing_under`] before touching the files.
    pub fn hold_writes(&mut self, paths: &[PathBuf]) {
        self.held.extend_from_slice(paths);
    }

    /// Whether a file under `paths` is being written right now.
    pub fn writing_under(&self, paths: &[PathBuf]) -> bool {
        self.files
            .iter()
            .any(|file| file.writing && paths.iter().any(|path| file.path.starts_with(path)))
    }

    /// Lets go of what [`Editor::hold_writes`] held, and starts the writes
    /// that waited for it.
    pub fn release_writes(
        &mut self,
        paths: &[PathBuf],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for path in paths {
            if let Some(index) = self.held.iter().position(|held| held == path) {
                self.held.remove(index);
            }
        }
        let waiting: Vec<FileId> = self
            .files
            .iter()
            .filter(|file| file.next_write.is_some() && !file.writing && !self.is_held(&file.path))
            .map(|file| file.id)
            .collect();
        for id in waiting {
            let Some(write) = self
                .file_by_id_mut(id)
                .and_then(|file| file.next_write.take())
            else {
                continue;
            };
            if write.why == Why::Auto {
                self.auto_save(id, window, cx);
            } else {
                self.start_write(id, write, window, cx);
            }
        }
    }

    // ---- Taking changes back ----
    // ---- Taking changes back ----

    /// Gives up what is not saved in the open files at `paths`, which are
    /// about to be put back as git has them: nothing more of what was
    /// typed is written, by itself or after the write going on. Follow it
    /// with [`Editor::read_again`] once the files are as they should be.
    pub fn drop_changes(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        for file in &mut self.files {
            if !paths.contains(&file.path) {
                continue;
            }
            file.auto_save = None;
            file.next_write = None;
            file.problem = None;
            if let Some(buffer) = file.buffer_mut() {
                let point = buffer.save_point();
                buffer.mark_saved(point);
            }
        }
        cx.notify();
    }

    /// Reads the open files at `paths` again from disk, where something
    /// has just put other text. One that is being written is read when
    /// that is done.
    pub fn read_again(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        let ids: Vec<FileId> = self
            .files
            .iter_mut()
            .filter(|file| paths.contains(&file.path))
            .map(|file| {
                file.read_again = file.writing;
                file.id
            })
            .collect();
        for id in ids {
            self.load(id, cx);
        }
    }

    /// Asks whether to save over what something else has written to the
    /// file `id`, and does if the answer is yes.
    fn ask_to_overwrite(&mut self, id: FileId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(file) = self.file_by_id(id) else {
            return;
        };
        let answer = window.prompt(
            PromptLevel::Warning,
            &format!(
                "“{}” has been changed on disk since you opened it.",
                display_name(&file.path)
            ),
            Some("Saving will replace those changes with yours."),
            &["Overwrite", "Cancel"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if answer.await == Ok(0) {
                this.update_in(cx, |this, window, cx| {
                    this.overwrite(id, Why::Save, window, cx)
                })
                .ok();
            }
        })
        .detach();
    }

    // ---- Closing ----

    /// Closes the file `id` in every pane, saving its changes first. If they can't be
    /// saved the file stays open and the user is asked what to do.
    pub fn close(&mut self, id: FileId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(file) = self.file_by_id(id) else {
            return;
        };
        if !file.is_dirty() {
            return self.remove(id, cx);
        }
        if file.problem == Some(SaveProblem::ChangedOnDisk) {
            return self.ask_to_close(id, window, cx);
        }
        let write = Write {
            overwrite: false,
            why: Why::Close,
        };
        self.start_write(id, write, window, cx);
    }

    /// Closes the tab of the file `id` in the pane `pane`. While another
    /// pane shows the file too, only the tab goes; the last tab of a file
    /// closes it, see [`Editor::close`].
    pub fn close_tab(
        &mut self,
        pane: PaneId,
        id: FileId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A tab that shows a view (what changed in a file, a preview)
        // has nothing to save.
        if self.is_view(id) {
            if let Some(pane) = self.pane_index(pane) {
                self.close_view_tab(pane, id, cx);
            }
            return;
        }
        let tabs = self
            .panes
            .iter()
            .filter(|pane| pane.tab_of(id).is_some())
            .count();
        if tabs < 2 {
            return self.close(id, window, cx);
        }
        if let Some(pane) = self.pane_index(pane) {
            self.take_tab(pane, id);
            cx.notify();
        }
    }

    /// Closes the tab being shown in the active pane; see
    /// [`Editor::close_tab`].
    pub fn close_shown(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Closing would drop what is typed in a task's field.
        if self.keeps_issue_draft(window, cx) {
            return;
        }
        let pane = &self.panes[self.active_pane];
        if let Some(id) = pane.tab().map(|tab| tab.file) {
            self.close_tab(pane.id, id, window, cx);
        }
    }

    /// Closes every file, saving first. A file whose changes can't be saved
    /// stays open, marked in its tab.
    pub fn close_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_views(cx);
        let ids: Vec<FileId> = self.files.iter().map(|file| file.id).collect();
        for id in ids {
            let Some(file) = self.file_by_id(id) else {
                continue;
            };
            if !file.is_dirty() {
                self.remove(id, cx);
            } else if file.problem != Some(SaveProblem::ChangedOnDisk) {
                let write = Write {
                    overwrite: false,
                    why: Why::CloseQuietly,
                };
                self.start_write(id, write, window, cx);
            }
        }
    }

    /// Closes the file `id` without saving the changes in it.
    pub fn discard(&mut self, id: FileId, cx: &mut Context<Self>) {
        self.remove(id, cx);
    }

    /// Asks what to do with the file `id`, which is being closed with
    /// changes that could not be saved.
    fn ask_to_close(&mut self, id: FileId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(file) = self.file_by_id(id) else {
            return;
        };
        let name = display_name(&file.path);
        let (message, detail, can_overwrite) = match &file.problem {
            Some(SaveProblem::Failed(reason)) => (
                format!("“{name}” could not be saved."),
                format!("{reason}\n\nYour changes will be lost if you close it."),
                false,
            ),
            _ => (
                format!("“{name}” has been changed on disk since you opened it."),
                "Overwrite replaces those changes with yours. Discard Changes closes \
                 the file and loses yours."
                    .to_string(),
                true,
            ),
        };
        let buttons: &[&str] = if can_overwrite {
            &["Overwrite", "Discard Changes", "Cancel"]
        } else {
            &["Discard Changes", "Cancel"]
        };
        let answer = window.prompt(PromptLevel::Warning, &message, Some(&detail), buttons, cx);
        cx.spawn_in(window, async move |this, cx| {
            let Ok(answer) = answer.await else { return };
            this.update_in(cx, |this, window, cx| match (can_overwrite, answer) {
                (true, 0) => this.overwrite(id, Why::Close, window, cx),
                (true, 1) | (false, 0) => this.discard(id, cx),
                _ => {}
            })
            .ok();
        })
        .detach();
    }

    // ---- Quitting ----

    /// Whether a file is being written to disk right now.
    pub fn is_writing(&self) -> bool {
        self.files.iter().any(|file| file.writing)
    }

    /// Saves what the last moment's changes have not had time to save,
    /// waiting for each file. For when the app is about to quit. A file
    /// that something else has changed on disk is left alone and stays
    /// unsaved.
    pub fn save_before_quit(&mut self, cx: &mut Context<Self>) {
        for file in &mut self.files {
            if !file.is_dirty() || file.problem == Some(SaveProblem::ChangedOnDisk) {
                continue;
            }
            let known = file.stamp;
            let path = file.path.clone();
            let Some(buffer) = file.buffer_mut() else {
                continue;
            };
            let point = buffer.save_point();
            let contents = buffer.to_file_contents();
            match file_ops::write_file_if_unchanged(&path, contents.as_bytes(), known) {
                Ok(Some(stamp)) => {
                    buffer.mark_saved(point);
                    file.stamp = Some(stamp);
                    file.problem = None;
                }
                Ok(None) => file.problem = Some(SaveProblem::ChangedOnDisk),
                Err(error) => file.problem = Some(SaveProblem::Failed(error.to_string())),
            }
        }
        cx.notify();
    }

    /// Saves every file with unsaved changes over whatever is on disk,
    /// waiting for each. For when the user, asked on quitting, chose to.
    /// Stops at the first file that fails, and says which.
    pub fn save_all(&mut self, cx: &mut Context<Self>) -> Result<(), (PathBuf, io::Error)> {
        for file in self.files.iter_mut().filter(|file| file.is_dirty()) {
            let path = file.path.clone();
            let Some(buffer) = file.buffer_mut() else {
                continue;
            };
            let point = buffer.save_point();
            match file_ops::write_file(&path, buffer.to_file_contents().as_bytes()) {
                Ok(stamp) => {
                    buffer.mark_saved(point);
                    file.stamp = Some(stamp);
                    file.problem = None;
                }
                Err(error) => return Err((path, error)),
            }
        }
        cx.notify();
        Ok(())
    }

    /// The app is quitting and what is unsaved is to stay that way.
    pub fn quit_unsaved(&mut self) {
        self.quitting_unsaved = true;
    }
}
