//! A task's branch and links, a section of its tab (tasks and subtasks
//! alike), between its subtasks and its description: a heading, BRANCH &
//! LINKS, with Add link, which opens a field of one line for an address
//! (key context `SubtaskTitle`: Enter adds it, named by
//! `pull_requests::title_of`; one that is not `http` or `https` is refused
//! under the field, `BAD_LINK`); the row of the branch; a row for each link;
//! and under them Find pull requests, or the hint to install `gh`.
//!
//! The branch's row: with none, "No branch." with Create branch (the name
//! `git::branch_name_for` gives, asked on the row first, since it switches
//! the work tree to it: "Create and switch to task-12-fix-save? Cancel
//! Create") and Use current (the branch the repository has checked out,
//! by name; git does nothing); with one, its name, "(current)" while the
//! repository has it checked out, and × which forgets it (the branch
//! itself stays). A link's row: its title (a click opens it in the
//! browser, `http` and `https` only, looked at again then), its address,
//! and × under the mouse, which takes it away. Find pull requests asks
//! `gh` for those of the branch (`pull_requests::find`) and links those not
//! linked, titled `PR #12 Fix save · merged`; what it came to is said under
//! it.
//!
//! As the rest of the tab, nothing here is done by the editor: each is an
//! `IssueRequest` the sidebar hears, which keeps the tasks and asks git
//! and `gh`, on background threads, through its own queue. What the rows
//! need of git (is the first folder in a repository, which branch it has
//! checked out, is git busy) and whether `gh` is there is what the sidebar
//! last said (`set_issue_git`), never asked here. How many items the
//! section has depends on the links alone (`preview::make_issue`); a row
//! whose height changes (Find there or not, what it came to) is measured
//! again in every tab of its task (`remeasure_links`).

use gpui::{
    AnyElement, App, ClickEvent, Context, Div, SharedString, Stateful, div, prelude::*, relative,
};

use super::{
    Editor, FileId, PaneId, display::CODE_FONT, issue_view::IssueRequest, preview::Preview,
};
use crate::{
    model::{git, pull_requests},
    ui::{
        icons::{SOURCE_CONTROL, icon},
        theme::theme,
        zoom::scaled,
    },
};

/// What is said in place of Find pull requests for a task with a branch
/// where `gh` is not there.
pub(super) const GH_HINT: &str = "Install the GitHub CLI (gh) to find a branch's pull requests.";

/// What the sidebar knows of git and of `gh`, as the rows of the tasks'
/// branches need it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IssueGit {
    /// The first folder is in a repository.
    pub repository: bool,
    /// The branch that repository has checked out; none on a detached
    /// head, or with no repository.
    pub branch: Option<String>,
    /// Git is doing something that takes a while (a commit, a push, a
    /// pull, a branch being made): no branch is made meanwhile.
    pub busy: bool,
    /// The `gh` program was found (or a stand-in given).
    pub gh: bool,
}

/// What a found pull request's state is written as at the end of its
/// link's title.
const STATES: [&str; 3] = ["open", "merged", "closed"];

/// A link's title and the state at its end, if it is a pull request's
/// that has one: `PR #12 Fix · merged` is `PR #12 Fix` and `merged`. A
/// pasted link named `example.com · merged` keeps its name whole.
fn title_and_state(title: &str) -> (&str, Option<&str>) {
    match title.rsplit_once(" · ") {
        Some((head, state)) if title.starts_with("PR #") && STATES.contains(&state) => {
            (head, Some(state))
        }
        _ => (title, None),
    }
}

impl Editor {
    /// What the sidebar knows of git and of `gh` is `git` now: the rows of
    /// the tasks' branches say so.
    pub fn set_issue_git(&mut self, git: IssueGit, cx: &mut Context<Self>) {
        if self.issue_git == git {
            return;
        }
        // Find, or the hint, is there or not.
        let gh = self.issue_git.gh != git.gh;
        self.issue_git = git;
        if gh {
            self.remeasure_links(None);
        }
        cx.notify();
    }

    /// The pull requests of the task `id` are being found (`finding`), or
    /// what that came to is `note`: a text, and whether it is a failure.
    pub fn set_issue_links_note(
        &mut self,
        id: &str,
        finding: bool,
        note: Option<(String, bool)>,
        cx: &mut Context<Self>,
    ) {
        let Some(view) = self.issue_view(id) else {
            return;
        };
        if let Some(doc) = self.issue_doc_mut(view) {
            doc.finding = finding;
            doc.links_note = note;
        }
        self.remeasure_links(Some(view));
        cx.notify();
    }

    /// Why the branch of the task `id` could not be made, as git said it,
    /// or nothing to say any more.
    pub fn set_issue_branch_error(
        &mut self,
        id: &str,
        error: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let Some(view) = self.issue_view(id) else {
            return;
        };
        if let Some(doc) = self.issue_doc_mut(view)
            && doc.branch_error != error
        {
            doc.branch_error = error;
            cx.notify();
        }
    }

    fn issue_doc_mut(&mut self, view: FileId) -> Option<&mut super::issue_view::IssueDoc> {
        match &mut self.previews.iter_mut().find(|p| p.id() == view)?.source {
            super::preview::Source::Issue(doc) => Some(doc),
            super::preview::Source::File(_) => None,
        }
    }

    /// The task shown by the preview `view` was given a branch, or lost
    /// it: what its tabs asked of the branch's row is over, and the rows
    /// are measured again.
    pub(super) fn branch_changed(&mut self, view: FileId) {
        for tab in self.panes.iter_mut().flat_map(|pane| &mut pane.tabs) {
            if tab.file == view {
                tab.branch_asking = false;
            }
        }
        self.remeasure_links(Some(view));
    }

    /// Measures again the items of the branch and links of the task shown
    /// by `view` (of every task with none), in each tab of it.
    fn remeasure_links(&self, view: Option<FileId>) {
        for tab in self.panes.iter().flat_map(|pane| &pane.tabs) {
            if view.is_some_and(|view| view != tab.file) {
                continue;
            }
            let Some(items) = self.preview_by_id(tab.file).and_then(Preview::links_items) else {
                continue;
            };
            if let Some(list) = &tab.list {
                let shown = list.item_count();
                let items = items.start.min(shown)..items.end.min(shown);
                if !items.is_empty() {
                    list.remeasure_items(items);
                }
            }
        }
    }

    /// Create branch on the row of the branch in the pane `pane` (`true`):
    /// the row asks first; its Cancel (`false`) puts the question away.
    fn ask_create_branch(&mut self, pane: PaneId, asking: bool, cx: &mut Context<Self>) {
        let Some(index) = self.pane_index(pane) else {
            return;
        };
        let pane = &mut self.panes[index];
        let active = pane.active;
        if let Some(tab) = pane.tabs.get_mut(active) {
            tab.branch_asking = asking;
            cx.notify();
        }
    }

    /// Create, as asked, on the row of the branch in the pane `pane`: the
    /// branch `name` is asked of the sidebar, which makes it and switches
    /// to it.
    fn create_branch(&mut self, pane: PaneId, name: String, cx: &mut Context<Self>) {
        let Some((index, id)) = self.issue_tab_in(pane) else {
            return;
        };
        let active = self.panes[index].active;
        if let Some(tab) = self.panes[index].tabs.get_mut(active) {
            tab.branch_asking = false;
        }
        cx.emit(IssueRequest::CreateBranch { id, name });
        cx.notify();
    }

    /// Opens `url` in the user's browser, if it is a link (looked at again
    /// now, whatever it was when it was kept).
    fn open_issue_link(&mut self, url: &str, cx: &mut Context<Self>) {
        if !pull_requests::is_link(url) {
            return;
        }
        self.opened_link = Some(url.to_string());
        cx.open_url(url);
    }

    /// A button of the section, noted where it was painted as `name`.
    fn links_button(
        &self,
        pane: PaneId,
        name: SharedString,
        label: SharedString,
        strong: bool,
        enabled: bool,
    ) -> Stateful<Div> {
        let theme = theme();
        div()
            .id(SharedString::from(format!("{name}-{}", pane.0)))
            .relative()
            .h(scaled(20.))
            .px_2()
            .flex_none()
            .flex()
            .items_center()
            .rounded_sm()
            .border_1()
            .text_size(scaled(11.))
            .map(|button| match (strong, enabled) {
                (true, true) => button
                    .cursor_pointer()
                    .bg(theme.accent)
                    .border_color(theme.accent)
                    .text_color(theme.on_accent),
                (false, true) => button
                    .cursor_pointer()
                    .border_color(theme.border)
                    .text_color(theme.text)
                    .hover(|style| style.bg(theme.hover)),
                (_, false) => button
                    .border_color(theme.border)
                    .text_color(theme.text_muted)
                    .opacity(0.6),
            })
            .child(label)
            .child(self.issue_spot(pane, name))
    }

    /// The row of the branch of the task in the pane `pane`: "No branch."
    /// with Create branch and Use current; the question Create branch
    /// asks; or the branch's name, "(current)" and ×.
    pub(super) fn render_branch_row(&self, pane: PaneId, cx: &mut Context<Self>) -> AnyElement {
        let theme = theme();
        let Some(tab) = self
            .pane_index(pane)
            .and_then(|index| self.panes[index].tab())
        else {
            return div().into_any_element();
        };
        let Some(doc) = self.preview_by_id(tab.file).and_then(Preview::issue) else {
            return div().into_any_element();
        };
        let git = &self.issue_git;
        let issue = &doc.issue;
        let row = div()
            .relative()
            .h(scaled(28.))
            .flex()
            .items_center()
            .gap_2()
            .child(icon(SOURCE_CONTROL, theme.text_muted));
        let row = match (&issue.branch, tab.branch_asking) {
            (Some(name), _) => {
                let current = git.repository && git.branch.as_deref() == Some(name.as_str());
                let id = issue.id.clone();
                row.child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_family(CODE_FONT)
                        .text_size(scaled(12.))
                        .child(SharedString::from(name.clone())),
                )
                .when(current, |row| {
                    row.child(
                        div()
                            .flex_none()
                            .text_size(scaled(11.))
                            .text_color(theme.text_muted)
                            .child("(current)"),
                    )
                })
                .child(div().flex_1())
                .child(
                    self.links_button(pane, "branch-forget".into(), "×".into(), false, true)
                        .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            cx.emit(IssueRequest::ForgetBranch(id.clone()));
                        })),
                )
            }
            (None, true) => {
                let name = git::branch_name_for(issue.number, &issue.title);
                let enabled = git.repository && !git.busy;
                row.child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_color(theme.warning)
                        .child(SharedString::from(format!("Create and switch to {name}?"))),
                )
                .child(div().flex_1())
                .child(
                    self.links_button(pane, "branch-cancel".into(), "Cancel".into(), false, true)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            this.ask_create_branch(pane, false, cx);
                        })),
                )
                .child(
                    self.links_button(
                        pane,
                        "branch-confirm".into(),
                        "Create".into(),
                        true,
                        enabled,
                    )
                    .on_click(cx.listener(
                        move |this, _: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            if enabled {
                                this.create_branch(pane, name.clone(), cx);
                            }
                        },
                    )),
                )
            }
            (None, false) => {
                let create = git.repository && !git.busy;
                let current = git.repository && git.branch.is_some();
                let id = issue.id.clone();
                row.child(
                    div()
                        .flex_none()
                        .text_color(theme.text_muted)
                        .child("No branch."),
                )
                .child(div().flex_1())
                .child(
                    self.links_button(
                        pane,
                        "branch-create".into(),
                        "Create branch".into(),
                        false,
                        create,
                    )
                    .on_click(cx.listener(
                        move |this, _: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            if create {
                                this.ask_create_branch(pane, true, cx);
                            }
                        },
                    )),
                )
                .child(
                    self.links_button(
                        pane,
                        "branch-use".into(),
                        "Use current".into(),
                        false,
                        current,
                    )
                    .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        if current {
                            cx.emit(IssueRequest::UseBranch(id.clone()));
                        }
                    })),
                )
            }
        };
        row.into_any_element()
    }

    /// The row of the link to `url` of the task in the pane `pane`, the
    /// item `item`: its title (a click opens it), the state of a pull
    /// request found, its address, and × under the mouse. Nothing for one
    /// no longer there: the items are made again a moment after the copy
    /// changes.
    pub(super) fn render_link_row(
        &self,
        pane: PaneId,
        item: usize,
        url: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = theme();
        let Some(tab) = self
            .pane_index(pane)
            .and_then(|index| self.panes[index].tab())
        else {
            return div().into_any_element();
        };
        let Some(preview) = self.preview_by_id(tab.file) else {
            return div().into_any_element();
        };
        let Some(doc) = preview.issue() else {
            return div().into_any_element();
        };
        let Some(link) = doc.issue.links.iter().find(|link| link.url == url) else {
            return div().into_any_element();
        };
        let number = preview
            .link_urls()
            .iter()
            .position(|shown| *shown == url)
            .unwrap_or(0);
        let (title, state) = if link.title.is_empty() {
            (link.url.as_str(), None)
        } else {
            title_and_state(&link.title)
        };
        let group = SharedString::from(format!("link-{}-{item}", pane.0));
        let (opened, removed, id) = (url.to_string(), url.to_string(), doc.issue.id.clone());
        let remove = format!("link-remove-{number}");
        div()
            .id(("link-row", item))
            .group(group.clone())
            .relative()
            .h(scaled(26.))
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .id(("link-title", item))
                    .relative()
                    .min_w_0()
                    .max_w(relative(0.6))
                    .truncate()
                    .cursor_pointer()
                    .text_color(theme.link)
                    .hover(|style| style.text_color(theme.text))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        this.open_issue_link(&opened, cx);
                    }))
                    .child(SharedString::from(title.to_string()))
                    .child(self.issue_spot(pane, format!("link-{number}"))),
            )
            .children(state.map(|state| {
                div()
                    .flex_none()
                    .text_size(scaled(11.))
                    .text_color(theme.text_muted)
                    .child(SharedString::from(state.to_string()))
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(scaled(11.))
                    .text_color(theme.text_muted)
                    .child(SharedString::from(link.url.clone())),
            )
            .child(
                // Noted where it was painted around it, so that one shown
                // only under the mouse is still found.
                div()
                    .relative()
                    .flex_none()
                    .child(self.issue_spot(pane, remove.clone()))
                    .child(
                        self.links_button(pane, remove.into(), "×".into(), false, true)
                            .invisible()
                            .group_hover(group, |style| style.visible())
                            .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                                cx.stop_propagation();
                                cx.emit(IssueRequest::RemoveLink {
                                    id: id.clone(),
                                    url: removed.clone(),
                                });
                            })),
                    ),
            )
            .into_any_element()
    }

    /// What is under the links of the task in the pane `pane`: nothing
    /// with no branch; the hint to install `gh` where it is not there;
    /// else Find pull requests (Finding… while it runs) and what it last
    /// came to.
    pub(super) fn render_links_foot(&self, pane: PaneId, cx: &mut Context<Self>) -> AnyElement {
        let theme = theme();
        let Some(tab) = self
            .pane_index(pane)
            .and_then(|index| self.panes[index].tab())
        else {
            return div().into_any_element();
        };
        let Some(doc) = self.preview_by_id(tab.file).and_then(Preview::issue) else {
            return div().into_any_element();
        };
        if doc.issue.branch.is_none() {
            return div().into_any_element();
        }
        if !self.issue_git.gh {
            return div()
                .pt_1()
                .text_size(scaled(11.))
                .text_color(theme.text_muted)
                .child(GH_HINT)
                .into_any_element();
        }
        let finding = doc.finding;
        let id = doc.issue.id.clone();
        let label = if finding {
            "Finding…"
        } else {
            "Find pull requests"
        };
        let note = doc.links_note.as_ref().map(|(note, failed)| {
            div()
                .text_size(scaled(11.))
                .text_color(if *failed {
                    theme.warning
                } else {
                    theme.text_muted
                })
                .child(SharedString::from(note.clone()))
        });
        div()
            .pt_1()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div().flex().child(
                    self.links_button(pane, "links-find".into(), label.into(), false, !finding)
                        .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            if !finding {
                                cx.emit(IssueRequest::FindPullRequests(id.clone()));
                            }
                        })),
                ),
            )
            .children(note)
            .into_any_element()
    }

    // ---- For tests ----

    /// What the row of the branch of the task shown in the active pane
    /// says, once made: `No branch.`, `task-1-fix (current)`, `task-1-fix`,
    /// or the question, `Create and switch to task-1-fix?`.
    pub fn issue_branch_row(&self) -> Option<String> {
        let (tab, preview) = self.active_issue()?;
        preview.links_heading()?;
        let issue = &preview.issue()?.issue;
        Some(match (&issue.branch, tab.branch_asking) {
            (Some(name), _) => {
                let git = &self.issue_git;
                if git.repository && git.branch.as_deref() == Some(name.as_str()) {
                    format!("{name} (current)")
                } else {
                    name.clone()
                }
            }
            (None, true) => format!(
                "Create and switch to {}?",
                git::branch_name_for(issue.number, &issue.title)
            ),
            (None, false) => "No branch.".to_string(),
        })
    }

    /// The rows of the links of the task shown in the active pane, once
    /// made, `title <address>` each.
    pub fn issue_link_rows(&self) -> Option<Vec<String>> {
        let (_, preview) = self.active_issue()?;
        preview.links_heading()?;
        let doc = preview.issue()?;
        Some(
            preview
                .link_urls()
                .into_iter()
                .filter_map(|url| doc.issue.links.iter().find(|link| link.url == url))
                .map(|link| format!("{} <{}>", link.title, link.url))
                .collect(),
        )
    }

    /// What is under the links of the task shown in the active pane:
    /// empty with no branch, the hint with no `gh`, else `[Find pull
    /// requests]` (or `[Finding…]`) and what it came to after a blank.
    pub fn issue_links_foot(&self) -> Option<String> {
        let (_, preview) = self.active_issue()?;
        preview.links_heading()?;
        let doc = preview.issue()?;
        if doc.issue.branch.is_none() {
            return Some(String::new());
        }
        if !self.issue_git.gh {
            return Some(GH_HINT.to_string());
        }
        let button = if doc.finding {
            "[Finding…]"
        } else {
            "[Find pull requests]"
        };
        Some(match &doc.links_note {
            Some((note, _)) => format!("{button} {note}"),
            None => button.to_string(),
        })
    }

    /// Why the branch of the task shown in the active pane could not be
    /// made, as its head says it.
    pub fn issue_branch_error(&self) -> Option<String> {
        self.active_issue()?.1.issue()?.branch_error.clone()
    }

    /// Whether the field of a link in the active pane says what is typed is
    /// not a link.
    pub fn issue_link_refused(&self, cx: &App) -> bool {
        self.active_issue()
            .and_then(|(tab, _)| tab.issue_edit.as_ref())
            .is_some_and(|edit| {
                edit.bad_link
                    .as_deref()
                    .is_some_and(|bad| bad == edit.field.read(cx).text())
            })
    }

    /// The last link of a task opened in the browser.
    pub fn opened_link(&self) -> Option<String> {
        self.opened_link.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::title_and_state;

    #[test]
    fn only_a_pull_requests_title_has_a_state() {
        assert_eq!(
            title_and_state("PR #12 Fix · merged"),
            ("PR #12 Fix", Some("merged"))
        );
        assert_eq!(title_and_state("PR #12 Fix"), ("PR #12 Fix", None));
        assert_eq!(
            title_and_state("example.com · merged"),
            ("example.com · merged", None)
        );
        assert_eq!(
            title_and_state("PR #3 A · b · open"),
            ("PR #3 A · b", Some("open"))
        );
    }
}
