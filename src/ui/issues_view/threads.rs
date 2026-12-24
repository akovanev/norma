//! The discussions of the tasks, kept by the sidebar with the tasks
//! (`Issues::threads`), and pushed to the tabs that show them
//! (`Editor::set_issue_thread`): the editor only holds copies.
//!
//! A discussion is read, on a background thread, when a tab of its task
//! is opened, or when something is added to it from a chat; it is kept at
//! hand while a tab shows it, and let go when its last tab closes
//! (`IssueRequest::Closed`) once nothing of it is still being written.
//! Without a place to keep the tasks, discussions are in memory, like the
//! tasks, and never let go while what is open stays.
//!
//! Nothing is changed in a discussion until it has been read whole: one
//! being read can't be added to (what comes from a chat meanwhile waits,
//! `ThreadSlot::pending`), and one that can't be read is never written,
//! so its file stays as it is. A reading taken late is dropped unless the
//! slot it was asked for still waits for it (`ThreadSlot::ask`), so it
//! never replaces a change made since. Every change is saved on a
//! background thread with the tasks' rising turn (a discussion emptied
//! has its file deleted, as of that turn), and is activity on the task:
//! its `updated` moves, and it is saved too.

use std::sync::Arc;

use gpui::{AppContext, Context};

use crate::{
    model::issues::{self, Entry, Thread},
    ui::{editor::issue_view::Discussion, sidebar::Sidebar},
};

/// Where a discussion stands.
pub(super) enum ThreadState {
    Reading,
    Known(Thread),
    /// It could not be read: never written.
    Unreadable,
}

/// A discussion kept at hand.
pub(super) struct ThreadSlot {
    pub(super) state: ThreadState,
    /// Names this slot among all made: a reading or a write that ends
    /// later is taken only by the slot it was for.
    pub(super) ask: u64,
    /// What was added from a chat while it was being read, added once it
    /// is.
    pending: Vec<Entry>,
    /// How many of its writes are still going on: it is not let go
    /// before they are done, or a reading could miss them.
    in_flight: usize,
}

impl ThreadSlot {
    fn discussion(&self) -> Discussion {
        match &self.state {
            ThreadState::Reading => Discussion::Reading,
            ThreadState::Known(thread) => Discussion::Known(thread.clone()),
            ThreadState::Unreadable => Discussion::Unreadable,
        }
    }
}

impl Sidebar {
    /// The discussion of the task `id` is wanted by a tab: told to the
    /// editor as it is known, and read if it is not at hand.
    pub(crate) fn want_thread(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.issues.threads.contains_key(id) {
            self.push_thread(id, cx);
            return;
        }
        self.start_thread(id, Vec::new(), cx);
    }

    /// Makes a slot for the discussion of `id`, with `pending` to add once
    /// it is known, and reads it (where the tasks are kept) or takes it as
    /// empty (in memory).
    fn start_thread(&mut self, id: &str, pending: Vec<Entry>, cx: &mut Context<Self>) {
        let issues = &mut self.issues;
        issues.thread_asks += 1;
        let ask = issues.thread_asks;
        let (store, key) = match (issues.store.clone(), issues.key.clone()) {
            (Some(store), Some(key)) => (store, key),
            _ => {
                issues.threads.insert(
                    id.to_string(),
                    ThreadSlot {
                        state: ThreadState::Known(Thread::default()),
                        ask,
                        pending: Vec::new(),
                        in_flight: 0,
                    },
                );
                for entry in pending {
                    self.change_thread(
                        id,
                        |thread| {
                            thread.add(entry);
                            true
                        },
                        cx,
                    );
                }
                self.push_thread(id, cx);
                return;
            }
        };
        issues.threads.insert(
            id.to_string(),
            ThreadSlot {
                state: ThreadState::Reading,
                ask,
                pending,
                in_flight: 0,
            },
        );
        self.push_thread(id, cx);
        let asked = self.issues.asked;
        let issue_id = id.to_string();
        let reading = cx.background_spawn(async move { store.load_thread(&key, &issue_id) });
        let id = id.to_string();
        cx.spawn(async move |this, cx| {
            let read = reading.await;
            this.update(cx, |this, cx| this.thread_read(&id, asked, ask, read, cx))
                .ok();
        })
        .detach();
    }

    /// Takes in a reading of the discussion of `id`, if the slot it was
    /// asked for still waits for it and nothing else was opened meanwhile.
    fn thread_read(
        &mut self,
        id: &str,
        asked: u64,
        ask: u64,
        read: std::io::Result<Thread>,
        cx: &mut Context<Self>,
    ) {
        if self.issues.asked != asked {
            return;
        }
        let Some(slot) = self.issues.threads.get_mut(id) else {
            return;
        };
        if slot.ask != ask || !matches!(slot.state, ThreadState::Reading) {
            return;
        }
        let pending = std::mem::take(&mut slot.pending);
        match read {
            Ok(thread) => {
                slot.state = ThreadState::Known(thread);
                if !pending.is_empty() {
                    self.change_thread(
                        id,
                        |thread| {
                            thread.entries.extend(pending);
                            true
                        },
                        cx,
                    );
                }
            }
            Err(error) => {
                slot.state = ThreadState::Unreadable;
                if !pending.is_empty() {
                    let number = self.issue_number(id);
                    self.issues.error = Some(format!(
                        "The discussion of #{number} could not be read ({error}); nothing \
                         was added to it."
                    ));
                }
            }
        }
        self.push_thread(id, cx);
        self.let_thread_go(id, cx);
        cx.notify();
    }

    /// The number of the task `id`, as it is shown, or 0.
    fn issue_number(&self, id: &str) -> u32 {
        self.issues
            .list
            .iter()
            .find(|issue| issue.id == id)
            .map_or(0, |issue| issue.number)
    }

    /// Tells the editor the discussion of `id` as it is kept.
    fn push_thread(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(discussion) = self.issues.threads.get(id).map(ThreadSlot::discussion) else {
            return;
        };
        self.editor
            .update(cx, |editor, cx| editor.set_issue_thread(id, discussion, cx));
    }

    /// Changes the discussion of the task `id` as `change` says, if it can
    /// be changed now (the tasks known, the task there, its discussion read
    /// whole); `change` says whether it changed anything. A change is
    /// saved, the task's `updated` moves, and the tabs are told. Says
    /// whether it could be changed.
    fn change_thread(
        &mut self,
        id: &str,
        change: impl FnOnce(&mut Thread) -> bool,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.issues.editable() {
            return false;
        }
        let Some(mut issue) = self.issues.list.iter().find(|i| i.id == id).cloned() else {
            return false;
        };
        let Some(slot) = self.issues.threads.get_mut(id) else {
            return false;
        };
        let ThreadState::Known(thread) = &mut slot.state else {
            return false;
        };
        if !change(thread) {
            return true;
        }
        let thread = thread.clone();
        let ask = slot.ask;
        issue.touch();
        self.keep_issue(issue, cx);
        self.push_thread(id, cx);
        let issues = &mut self.issues;
        let (Some(store), Some(key)) = (issues.store.clone(), issues.key.clone()) else {
            return true;
        };
        issues.turn += 1;
        let turn = issues.turn;
        if let Some(slot) = issues.threads.get_mut(id) {
            slot.in_flight += 1;
        }
        let issue_id = id.to_string();
        let saving = write_thread(store, key, turn, issue_id, thread, cx);
        let id = id.to_string();
        cx.spawn(async move |this, cx| {
            let result = saving.await;
            this.update(cx, |this, cx| {
                if let Some(slot) = this.issues.threads.get_mut(&id)
                    && slot.ask == ask
                {
                    slot.in_flight = slot.in_flight.saturating_sub(1);
                }
                if let Err(error) = result {
                    this.issues.error = Some(format!("A discussion could not be kept: {error}"));
                }
                this.let_thread_go(&id, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        true
    }

    /// Lets the discussion of `id` go if no tab shows it, nothing of it is
    /// being read or written, and it is kept somewhere it can be read
    /// again from.
    fn let_thread_go(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.issues.store.is_none() || self.editor.read(cx).shows_issue(id) {
            return;
        }
        let Some(slot) = self.issues.threads.get(id) else {
            return;
        };
        if slot.in_flight == 0
            && slot.pending.is_empty()
            && !matches!(slot.state, ThreadState::Reading)
        {
            self.issues.threads.remove(id);
        }
    }

    /// The last tab of the task `id` closed.
    pub(crate) fn thread_closed(&mut self, id: &str, cx: &mut Context<Self>) {
        self.let_thread_go(id, cx);
    }

    /// A note saying `text` is added to the discussion of the task `id`,
    /// as typed in its tab; a blank one adds nothing. Says whether the
    /// field may go: not while the tasks or the discussion are being read.
    pub(crate) fn add_note(&mut self, id: &str, text: &str, cx: &mut Context<Self>) -> bool {
        if text.trim().is_empty() {
            return self.issues.editable();
        }
        let note = Entry::note(text);
        self.change_thread(
            id,
            |thread| {
                thread.add(note);
                true
            },
            cx,
        )
    }

    /// The entry `entry` of the discussion of the task `id` is given the
    /// text `text`; a blank text changes nothing. Says whether the field
    /// may go.
    pub(crate) fn edit_entry(
        &mut self,
        id: &str,
        entry: &str,
        text: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        if text.trim().is_empty() {
            return self.issues.editable();
        }
        self.change_thread(id, |thread| thread.edit(entry, text), cx)
    }

    /// The entry `entry` is taken out of the discussion of the task `id`.
    pub(crate) fn delete_entry(&mut self, id: &str, entry: &str, cx: &mut Context<Self>) {
        if !self.change_thread(id, |thread| thread.remove(entry), cx) {
            self.issues.error = Some("The entry could not be deleted now.".to_string());
            cx.notify();
        }
    }

    /// `entry` (a finding or a review, from a chat) is added to the
    /// discussion of the task `id`: at once if it is known, once it has
    /// been read if it is not. What can't be done is said, as the answer.
    pub fn add_entry_from_chat(
        &mut self,
        id: &str,
        entry: Entry,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if !self.issues.editable() {
            return Err("The tasks are not known yet.".to_string());
        }
        let number = self.issue_number(id);
        if self.issues.list.iter().all(|issue| issue.id != id) {
            return Err("That task is no longer there.".to_string());
        }
        match self.issues.threads.get_mut(id).map(|slot| &mut slot.state) {
            None => {
                self.start_thread(id, vec![entry], cx);
                Ok(())
            }
            Some(ThreadState::Reading) => {
                if let Some(slot) = self.issues.threads.get_mut(id) {
                    slot.pending.push(entry);
                }
                Ok(())
            }
            Some(ThreadState::Unreadable) => Err(format!(
                "The discussion of #{number} could not be read, so nothing was added to it."
            )),
            Some(ThreadState::Known(_)) => {
                if self.change_thread(
                    id,
                    |thread| {
                        thread.add(entry);
                        true
                    },
                    cx,
                ) {
                    Ok(())
                } else {
                    Err(format!("Nothing could be added to #{number} now."))
                }
            }
        }
    }

    /// Forgets the discussions kept at hand, as what is open changes; and
    /// reads again those the tabs still show, once the tasks are known.
    pub(super) fn forget_threads(&mut self) {
        self.issues.threads.clear();
    }

    /// Reads the discussions of the tasks the tabs show that are not at
    /// hand: after the tasks are read again.
    pub(super) fn want_shown_threads(&mut self, cx: &mut Context<Self>) {
        let shown = self.editor.read(cx).shown_issue_ids();
        for id in shown {
            if self.issues.list.iter().any(|issue| issue.id == id) {
                self.want_thread(&id, cx);
            }
        }
    }

    /// The entries of the discussion of the task numbered `number` kept at
    /// hand, `you · note: text` each; `None` while it is not. For tests.
    pub fn thread_rows(&self, number: u32) -> Option<Vec<String>> {
        let id = self.issue_id_of(number)?;
        match &self.issues.threads.get(&id)?.state {
            ThreadState::Known(thread) => Some(
                thread
                    .entries
                    .iter()
                    .map(|entry| {
                        format!("{} · {}: {}", entry.author, entry.kind_label(), entry.text)
                    })
                    .collect(),
            ),
            _ => None,
        }
    }

    /// Whether the discussion of the task numbered `number` is kept at
    /// hand. For tests.
    pub fn thread_at_hand(&self, number: u32) -> bool {
        self.issue_id_of(number)
            .is_some_and(|id| self.issues.threads.contains_key(&id))
    }
}

/// Writes `thread` as the discussion of `issue_id` for `key`, as of
/// `turn`, on a background thread; deletes its file if it has no entries.
fn write_thread(
    store: Arc<issues::Store>,
    key: crate::model::session::Key,
    turn: u64,
    issue_id: String,
    thread: Thread,
    cx: &mut Context<Sidebar>,
) -> gpui::Task<std::io::Result<()>> {
    cx.background_spawn(async move {
        if thread.entries.is_empty() {
            store.delete_thread(turn, &key, &issue_id)
        } else {
            store.save_thread(turn, &key, &issue_id, &thread)
        }
    })
}
