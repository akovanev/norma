//! What a run of the orchestrator changed, reaching the folder: compared
//! file by file in the editor, and applied by the editor's rules, as git
//! discards are (`git_view::discard`). Before anything is written, no
//! write of the editor's is to land on those files (`hold_writes`), and
//! the one going on is waited for (`writes_settled`); a file open with
//! unsaved changes is taken as it is being typed, so that what was typed
//! is merged with the run's change, not lost; then the files written are
//! read again, what was typed in them no longer to be saved over them
//! (`drop_changes`), and the writes let go. A file the run deleted goes
//! through the sidebar's Trash. What came of each file is said back to
//! the assistant.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use gpui::{AppContext, Context, Window};

use super::{
    editor::{DiffSource, GivenTexts, writes_settled},
    workspace::Workspace,
};
use crate::model::{
    git::Change,
    orchestration::integrate::{self, Applied, Changes, FileChange},
};

impl Workspace {
    /// Asks whether to delete the file of a subagent (`path`), and if so
    /// moves it to the Trash as the tree's Delete does, then has the
    /// sheet list the subagents again. The question is the system's, so
    /// a test calls [`Self::delete_agent`] instead.
    pub fn confirm_delete_agent(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let assistant = self.assistant.clone();
        self.sidebar.update(cx, |sidebar, cx| {
            sidebar.confirm_delete_then(
                path,
                move |cx| assistant.update(cx, |assistant, cx| assistant.claude_agents_changed(cx)),
                window,
                cx,
            )
        });
    }

    /// Deletes the file of a subagent without asking, as
    /// [`Self::confirm_delete_agent`] does once the answer is yes.
    pub fn delete_agent(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let assistant = self.assistant.clone();
        self.sidebar.update(cx, |sidebar, cx| {
            sidebar.delete_then(
                path,
                move |cx| assistant.update(cx, |assistant, cx| assistant.claude_agents_changed(cx)),
                window,
                cx,
            )
        });
    }

    /// Shows `change`, a file of the repository at `top` a run changed,
    /// as it was and as the run made it, in the editor.
    pub(crate) fn compare_run_change(
        &mut self,
        top: &Path,
        change: &FileChange,
        cx: &mut Context<Self>,
    ) {
        let texts = change.texts();
        let source = DiffSource {
            root: top.to_path_buf(),
            path: top.join(&change.path),
            inside: change.path.clone(),
            renamed_from: None,
            staged: false,
            change: match change.letter() {
                'A' => Change::Added,
                'D' => Change::Deleted,
                _ => Change::Modified,
            },
            given: Some(GivenTexts {
                binary: texts.is_none(),
                before: texts.as_ref().and_then(|(before, _)| before.clone()),
                after: texts.and_then(|(_, after)| after),
                title: "Run".to_string(),
                sides: "As it was ↔ As the run made it".to_string(),
            }),
        };
        self.editor
            .update(cx, |editor, cx| editor.open_diff(source, cx));
    }

    /// Applies `changes` to the folder, by the editor's rules, and says
    /// back to the assistant what came of each file.
    pub(crate) fn apply_run(
        &mut self,
        changes: Changes,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let paths: Vec<PathBuf> = changes
            .files
            .iter()
            .map(|change| changes.path_of(change))
            .collect();
        self.editor
            .update(cx, |editor, _| editor.hold_writes(&paths));
        let editor = self.editor.clone();
        let trash = self.sidebar.read(cx).trash;
        cx.spawn_in(window, async move |this, cx| {
            writes_settled(&editor, &paths, cx).await;
            // What is being typed in an open file is what it is now; how
            // far it had got is noted, to tell whether it was typed in
            // while the changes were applied.
            let (typed, revisions) = editor.read_with(cx, |editor, _| {
                let typed: HashMap<PathBuf, Vec<u8>> = editor
                    .unsaved_texts()
                    .into_iter()
                    .filter(|(path, _)| paths.contains(path))
                    .map(|(path, text)| (path, text.into_bytes()))
                    .collect();
                let revisions: HashMap<PathBuf, Option<u64>> = typed
                    .keys()
                    .map(|path| (path.clone(), editor.revision_of(path)))
                    .collect();
                (typed, revisions)
            });
            let asked = typed.clone();
            let applied = cx
                .background_spawn(async move { integrate::apply(&changes, &asked, trash) })
                .await;
            this.update_in(cx, |this, window, cx| {
                let written: Vec<PathBuf> = applied
                    .iter()
                    .filter(|(_, applied)| matches!(applied, Applied::Written { .. }))
                    .map(|(path, _)| path.clone())
                    .collect();
                this.editor.update(cx, |editor, cx| {
                    // A file typed in while this went on keeps what is
                    // typed: it is not read again, and saving it later
                    // finds the file changed on disk and asks, as it does
                    // of any.
                    let typed_since = |path: &PathBuf| {
                        revisions
                            .get(path)
                            .is_some_and(|before| *before != editor.revision_of(path))
                    };
                    let written: Vec<PathBuf> = written
                        .iter()
                        .filter(|path| !typed_since(path))
                        .cloned()
                        .collect();
                    // What was typed is in what was written: nothing more
                    // of it is saved over it.
                    let typed_written: Vec<PathBuf> = written
                        .iter()
                        .filter(|path| typed.contains_key(*path))
                        .cloned()
                        .collect();
                    editor.drop_changes(&typed_written, cx);
                    editor.read_again(&written, cx);
                    editor.release_writes(&paths, window, cx);
                });
                for (path, applied) in &applied {
                    if *applied == Applied::Trashed {
                        this.sidebar
                            .update(cx, |sidebar, cx| sidebar.deleted(path, cx));
                    }
                }
                // What was made is in its folder.
                let mut folders: Vec<&Path> =
                    written.iter().filter_map(|path| path.parent()).collect();
                folders.sort_unstable();
                folders.dedup();
                this.sidebar.update(cx, |sidebar, cx| {
                    for folder in folders {
                        sidebar.refresh(folder, cx);
                    }
                    sidebar.refresh_git(cx);
                });
                this.assistant()
                    .clone()
                    .update(cx, |assistant, cx| assistant.applied(applied, cx));
            })
            .ok();
        })
        .detach();
    }
}
