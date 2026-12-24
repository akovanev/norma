//! A task drafted by a model from a conversation (the assistant's draft
//! card, `assistant/draft.rs`), made or added to a task here, where the
//! tasks are kept. The workspace hands each on, and tells the assistant
//! what came of it.

use gpui::Context;

use crate::{
    model::issues::{self, Draft, Entry, EntryKind, Issue},
    ui::sidebar::Sidebar,
};

impl Sidebar {
    /// Makes a task of `draft`, with the next number, in no epic, and its
    /// subtasks after it, numbered on; a note by `author` in its
    /// discussion says it was drafted from the conversation `chat` titled
    /// `chat_title`; and shows it in the editor. Its id, or why not.
    pub fn create_from_draft(
        &mut self,
        draft: &Draft,
        author: &str,
        chat: &str,
        chat_title: &str,
        cx: &mut Context<Self>,
    ) -> Result<String, String> {
        if !self.issues.editable() {
            return Err("The tasks are not known yet.".to_string());
        }
        let number = issues::next_number(&self.issues.list);
        let issue = draft.into_issue(number);
        let id = issue.id.clone();
        let subtasks = subtasks_of(draft, &issue, number + 1);
        if !subtasks.is_empty() {
            self.issues.opened.insert(id.clone());
        }
        let mut made = vec![issue];
        made.extend(subtasks);
        self.keep_issues(made, cx);
        let note = Entry::from_model(
            EntryKind::Note,
            author,
            &format!("Drafted from the chat “{chat_title}”."),
            Some(chat),
        );
        // A note that can't be added leaves the task made all the same.
        if let Err(why) = self.add_entry_from_chat(&id, note, cx) {
            self.issues.error = Some(why);
        }
        self.reveal_issue(&id, cx);
        Ok(id)
    }

    /// Adds `draft` to the task `id`: a finding by `author` from the
    /// conversation `chat` in its discussion, saying all of it, and, for
    /// a task that is not a subtask, its subtasks as subtasks of the task
    /// (a subtask has them in the finding alone).
    pub fn add_draft_to(
        &mut self,
        id: &str,
        draft: &Draft,
        author: &str,
        chat: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if !self.issues.editable() {
            return Err("The tasks are not known yet.".to_string());
        }
        let Some(task) = self.issues.get(id).cloned() else {
            return Err("That task is no longer there.".to_string());
        };
        let finding = Entry::from_model(
            EntryKind::Finding,
            author,
            &draft.as_entry_text(),
            Some(chat),
        );
        self.add_entry_from_chat(id, finding, cx)?;
        let subtasks = subtasks_of(draft, &task, issues::next_number(&self.issues.list));
        if !subtasks.is_empty() {
            self.issues.opened.insert(task.id.clone());
            if let Some(epic) = &task.epic {
                self.issues.shut.remove(epic);
            }
            self.keep_issues(subtasks, cx);
        }
        Ok(())
    }

    /// The task numbered `number`: its title, its summary, its description
    /// and the number of the task it is a subtask of. For tests.
    pub fn issue_brief(&self, number: u32) -> Option<(String, String, String, Option<u32>)> {
        let issue = self
            .issues
            .list
            .iter()
            .find(|issue| issue.number == number)?;
        let parent = issue
            .parent
            .as_deref()
            .and_then(|id| self.issues.get(id))
            .map(|parent| parent.number);
        Some((
            issue.title.clone(),
            issue.summary.clone(),
            issue.description.clone(),
            parent,
        ))
    }
}

/// The subtasks of `draft` for `parent`, numbered from `first` on; none
/// for a parent that is a subtask itself.
fn subtasks_of(draft: &Draft, parent: &Issue, first: u32) -> Vec<Issue> {
    draft
        .subtasks
        .iter()
        .zip(first..)
        .filter_map(|(title, number)| Issue::new_subtask(number, title, parent))
        .collect()
}
