//! Files given to the assistant with a message.
//!
//! - A file typed after `@` (`@src/ma`): a menu over the message, as the
//!   commands' is, of the files of all the project's folders it could
//!   be, best first (`model::mention`), labelled from their folder's name
//!   when there are several. Up and Down choose, Tab and Enter put `@path`
//!   in the message (`mention::complete_file`: from the conversation's
//!   folder on when the file is in it, else in full, never the label),
//!   Escape puts it away until the message changes. The path stays in the
//!   text, as Claude Code reads it in its own prompt.
//! - Files, folders and lines attached (dragged from the tree, or taken
//!   from the editor): chips over the message, each with a mark that
//!   takes it away, sent as a list after what was typed
//!   (`mention::with_attached`).
//!
//! Nothing is read here but the names of the files: the model reads them
//! with its own tools, asking as it always does.
//!
//! The menu is read from the message and its caret as it is drawn, never
//! kept open or shut. The files are listed on a background thread once
//! for the project's folders, and matched on one at each change of what is typed,
//! the newest winning.

use std::{ops::Range, path::PathBuf, sync::Arc};

use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, ScrollStrategy, SharedString, Task,
    UniformListScrollHandle, Window, deferred, div, prelude::*, px, uniform_list,
};

use super::{AssistantPanel, Chat, MENU_ROW_HEIGHT};
use crate::{
    model::{
        file_list::{self, Listed},
        mention::{self, Attachment},
    },
    ui::{sidebar::DraggedFile, theme::theme},
};

/// How many rows of the menu are in view at once; more of them scroll.
pub const MENTION_ROWS: usize = 8;

/// What the panel keeps of the menu of files.
#[derive(Default)]
pub(super) struct Mentions {
    /// The folders the files were listed for, and them, once read.
    folders: Vec<PathBuf>,
    listed: Option<Arc<Vec<Listed>>>,
    listing: Option<Task<()>>,
    /// What was typed the files found are for, and them.
    found: Option<(String, Vec<Listed>)>,
    /// What is being matched now; a newer question drops the task.
    asked: Option<String>,
    matching: Option<Task<()>>,
    /// The row chosen, for the name `for_typed`; the first for any other.
    chosen: usize,
    for_typed: String,
    /// The message as it was when the menu was put away.
    dismissed: Option<String>,
    pub(super) scroll: UniformListScrollHandle,
}

/// What the menu of files shows.
pub(super) enum MentionView<'a> {
    Note(&'static str),
    Found {
        found: &'a [Listed],
        chosen: usize,
        at: Range<usize>,
    },
}

impl AssistantPanel {
    /// The name being typed after `@` in the message of `chat`, and where,
    /// while the menu of files may be open there.
    fn mention_typed<'a>(&self, chat: &'a Chat) -> Option<(&'a str, Range<usize>)> {
        if chat.agent_of.is_some() || self.project_folders().is_empty() {
            return None;
        }
        let message = &chat.message;
        if !message.selection().is_empty() || chat.composing.is_some() {
            return None;
        }
        if self.mentions.dismissed.as_deref() == Some(message.text()) {
            return None;
        }
        mention::typed(message.text(), message.head())
    }

    /// What the menu of files over the message of `chat` shows, if it is
    /// open. While a newer name is matched, the files found for the last
    /// stay.
    pub(super) fn mention_view<'a>(&'a self, chat: &Chat) -> Option<MentionView<'a>> {
        let (typed, at) = self.mention_typed(chat)?;
        let Some((for_typed, found)) = &self.mentions.found else {
            return Some(MentionView::Note("Listing the files…"));
        };
        if found.is_empty() {
            return (for_typed != typed).then_some(MentionView::Note("Looking…"));
        }
        let chosen = if self.mentions.for_typed == typed {
            self.mentions.chosen.min(found.len() - 1)
        } else {
            0
        };
        Some(MentionView::Found { found, chosen, at })
    }

    /// Whether the menu of files shows files, which the keys then move
    /// through.
    pub(super) fn mentions_shown(&self) -> bool {
        self.shown()
            .is_some_and(|chat| matches!(self.mention_view(chat), Some(MentionView::Found { .. })))
    }

    /// The rows of the menu of files, as their paths, with the one
    /// chosen; or what it says instead. `None` while it is closed. For
    /// tests.
    pub fn mention_rows(&self) -> Option<(Vec<String>, Option<usize>)> {
        match self.mention_view(self.shown()?)? {
            MentionView::Note(note) => Some((vec![note.to_string()], None)),
            MentionView::Found { found, chosen, .. } => Some((
                found.iter().map(|file| file.label.clone()).collect(),
                Some(chosen),
            )),
        }
    }

    /// As the panel is drawn: lists the folder's files if a name is
    /// typed after `@` and they are not known, and matches what is typed
    /// if it was not.
    pub(super) fn refresh_mentions(&mut self, cx: &mut Context<Self>) {
        if let Some(chat) = self.shown()
            && self
                .mentions
                .dismissed
                .as_deref()
                .is_some_and(|dismissed| dismissed != chat.message.text())
        {
            self.mentions.dismissed = None;
        }
        let Some(typed) = self
            .shown()
            .and_then(|chat| self.mention_typed(chat))
            .map(|(typed, _)| typed.to_string())
        else {
            return;
        };
        let folders = self.project_folders();
        if self.mentions.folders != folders {
            self.mentions = Mentions {
                folders: folders.clone(),
                scroll: self.mentions.scroll.clone(),
                ..Mentions::default()
            };
        }
        let Some(listed) = self.mentions.listed.clone() else {
            if self.mentions.listing.is_none() && !folders.is_empty() {
                let reading = cx.background_spawn(async move { file_list::list(&folders) });
                self.mentions.listing = Some(cx.spawn(async move |this, cx| {
                    let files = reading.await;
                    this.update(cx, |this, cx| {
                        this.mentions.listed = Some(Arc::new(files));
                        this.mentions.listing = None;
                        cx.notify();
                    })
                    .ok();
                }));
            }
            return;
        };
        let known = self
            .mentions
            .found
            .as_ref()
            .is_some_and(|(found, _)| *found == typed);
        if known || self.mentions.asked.as_deref() == Some(typed.as_str()) {
            return;
        }
        self.mentions.asked = Some(typed.clone());
        let question = typed.clone();
        let matching = cx.background_spawn(async move {
            mention::matching(&listed, &question)
                .into_iter()
                .cloned()
                .collect::<Vec<_>>()
        });
        self.mentions.matching = Some(cx.spawn(async move |this, cx| {
            let found = matching.await;
            this.update(cx, |this, cx| {
                if this.mentions.asked.as_deref() == Some(typed.as_str()) {
                    this.mentions.found = Some((typed, found));
                    this.mentions.asked = None;
                    this.mentions.scroll.scroll_to_item(0, ScrollStrategy::Top);
                    cx.notify();
                }
            })
            .ok();
        }));
    }

    /// Chooses the file `by` rows down (up, if less than nothing), round
    /// from one end to the other.
    pub(super) fn move_mention(&mut self, by: isize, cx: &mut Context<Self>) {
        let Some(chat) = self.shown() else {
            return;
        };
        let Some(MentionView::Found { found, chosen, at }) = self.mention_view(chat) else {
            return;
        };
        let count = found.len() as isize;
        let chosen = (chosen as isize + by).rem_euclid(count) as usize;
        let typed = chat.message.text()[at.start + 1..at.end].to_string();
        self.mentions.chosen = chosen;
        self.mentions.for_typed = typed;
        self.mentions
            .scroll
            .scroll_to_item(chosen, ScrollStrategy::Nearest);
        cx.notify();
    }

    /// Puts the file at `row` of the menu (the one chosen, without) in
    /// the message as `@path`.
    pub(super) fn accept_mention(
        &mut self,
        row: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(chat) = self.shown() else {
            return;
        };
        let Some(MentionView::Found { found, chosen, at }) = self.mention_view(chat) else {
            return;
        };
        let Some(file) = found.get(row.unwrap_or(chosen)) else {
            return;
        };
        let folder = self.folder_of(chat);
        let (text, caret) =
            mention::complete_file(chat.message.text(), at, file, folder.as_deref());
        // What is written is from that folder on, so it is the chat's.
        self.pin_folder();
        self.edit(cx, |message| {
            // Through `replace`, so that Undo takes it back.
            let all = 0..message.text().len();
            message.replace(all, &text);
            message.move_to(caret.min(text.len()), false);
        });
        window.focus(&self.focus, cx);
    }

    /// Puts the menu of files away until the message changes.
    pub(super) fn close_mentions(&mut self, cx: &mut Context<Self>) {
        if let Some(chat) = self.shown() {
            self.mentions.dismissed = Some(chat.message.text().to_string());
            cx.notify();
        }
    }

    /// The menu of files over the message of `chat`, if it is open, as
    /// the menu of commands is drawn.
    pub(super) fn render_mentions(
        &self,
        chat: &Chat,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let theme = theme();
        let body = match self.mention_view(chat)? {
            MentionView::Note(note) => div()
                .px_3()
                .py_1()
                .text_size(px(12.))
                .text_color(theme.text_muted)
                .child(note)
                .into_any_element(),
            MentionView::Found { found, .. } => {
                let count = found.len();
                uniform_list(
                    "mention-rows",
                    count,
                    cx.processor(|this, range: Range<usize>, _window, cx| {
                        this.render_mention_rows(range, cx)
                    }),
                )
                .track_scroll(&self.mentions.scroll)
                .w_full()
                .h(px(MENU_ROW_HEIGHT * count.min(MENTION_ROWS) as f32))
                .into_any_element()
            }
        };
        let menu = div()
            .id("mention-menu")
            .absolute()
            .left(px(-1.))
            .right(px(-1.))
            .bottom_full()
            .mb_1()
            .py_1()
            .bg(theme.sidebar)
            .text_color(theme.text)
            .text_size(px(13.))
            .border_1()
            .border_color(theme.border)
            .rounded_md()
            .shadow_md()
            .occlude()
            .child(body);
        Some(deferred(menu).with_priority(1).into_any_element())
    }

    /// The rows of the menu of files in `range`, read from the panel as
    /// they are drawn: the name, then its folder.
    fn render_mention_rows(
        &mut self,
        range: Range<usize>,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let theme = theme();
        let Some(MentionView::Found { found, chosen, .. }) =
            self.shown().and_then(|chat| self.mention_view(chat))
        else {
            return Vec::new();
        };
        range
            .filter_map(|index| {
                let file = found.get(index)?;
                let is_chosen = index == chosen;
                let (text, muted) = if is_chosen {
                    (theme.on_accent, theme.on_accent)
                } else {
                    (theme.text, theme.text_muted)
                };
                let name = SharedString::from(file.label[file.name_start..].to_string());
                let folder = SharedString::from(
                    file.label[..file.name_start]
                        .trim_end_matches('/')
                        .to_string(),
                );
                Some(
                    div()
                        .id(("mention-row", index))
                        .w_full()
                        .h(px(MENU_ROW_HEIGHT))
                        .px_3()
                        .flex()
                        .items_center()
                        .gap_2()
                        .cursor_pointer()
                        .text_color(text)
                        .map(|row| {
                            if is_chosen {
                                row.bg(theme.accent)
                            } else {
                                row.hover(|style| style.bg(theme.hover))
                            }
                        })
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.accept_mention(Some(index), window, cx);
                        }))
                        .child(
                            div()
                                .flex_none()
                                .font_weight(FontWeight::MEDIUM)
                                .child(name),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(11.))
                                .text_color(muted)
                                .child(folder),
                        )
                        .into_any_element(),
                )
            })
            .collect()
    }

    // ---- Attached files ----

    /// Attaches a file, a folder or lines of a file to the message of the
    /// conversation shown, once; and gives the message the keyboard. An
    /// agent's tab takes nothing. Whether it was attached.
    pub fn attach_file(
        &mut self,
        attachment: Attachment,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.shown().is_none_or(|chat| chat.agent_of.is_some()) {
            return false;
        }
        // Its label is from the chat's folder on, so that is the chat's.
        self.pin_folder();
        let Some(chat) = self.shown_mut() else {
            return false;
        };
        chat.refused = None;
        if !chat.files.contains(&attachment) {
            chat.files.push(attachment);
        }
        window.focus(&self.focus, cx);
        cx.notify();
        true
    }

    /// A file or folder dragged from the tree and dropped on the panel:
    /// attached, named from the open folder on (in full if outside it).
    pub fn drop_file(
        &mut self,
        dragged: &DraggedFile,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let attachment = self.attachment_of(dragged.path.clone(), dragged.folder, None, None);
        self.attach_file(attachment, window, cx);
    }

    /// What `path` is attached as: named from the folder the
    /// conversation shown works in on, with `/`, or in full when it is
    /// outside it.
    pub fn attachment_of(
        &self,
        path: PathBuf,
        folder: bool,
        lines: Option<(usize, usize)>,
        name: Option<String>,
    ) -> Attachment {
        let root = self
            .shown()
            .and_then(|chat| self.folder_of(chat))
            .or_else(|| self.folder.clone());
        let label = label_of(&path, root.as_deref());
        Attachment {
            path,
            label,
            folder,
            lines,
            name,
        }
    }

    /// What is attached to the message of the conversation shown, as the
    /// chips say it. For tests.
    pub fn attached_files(&self) -> Vec<String> {
        self.shown()
            .map(|chat| chat.files.iter().map(Attachment::short).collect())
            .unwrap_or_default()
    }

    /// Takes the attached file at `index` away.
    pub fn remove_file(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(chat) = self.shown_mut()
            && index < chat.files.len()
        {
            chat.files.remove(index);
            cx.notify();
        }
    }

    /// The chips of what is attached to the message of `chat`, over it,
    /// each with a mark that takes it away.
    pub(super) fn render_files(&self, chat: &Chat, cx: &mut Context<Self>) -> Option<AnyElement> {
        if chat.files.is_empty() {
            return None;
        }
        let theme = theme();
        let chips = chat.files.iter().enumerate().map(|(index, file)| {
            div()
                .id(("attached-file", index))
                .h(px(22.))
                .pl_2()
                .pr_1()
                .flex()
                .items_center()
                .gap_1()
                .rounded_md()
                .border_1()
                .border_color(theme.border)
                .bg(theme.background)
                .text_size(px(12.))
                .text_color(theme.text)
                .child(SharedString::from(file.short()))
                .child(
                    div()
                        .id(("remove-file", index))
                        .px_1()
                        .rounded_sm()
                        .cursor_pointer()
                        .text_color(theme.text_muted)
                        .hover(|style| style.bg(theme.hover))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.remove_file(index, cx);
                        }))
                        .child("×"),
                )
        });
        Some(
            div()
                .px(px(10.))
                .pt_2()
                .flex()
                .flex_wrap()
                .gap_1()
                .children(chips)
                .into_any_element(),
        )
    }
}

/// How `path` is named to the model: from `root` on, with `/`, or in full
/// when it is outside it.
pub(super) fn label_of(path: &std::path::Path, root: Option<&std::path::Path>) -> String {
    root.and_then(|root| path.strip_prefix(root).ok())
        .filter(|inside| !inside.as_os_str().is_empty())
        .map(|inside| {
            inside
                .components()
                .map(|part| part.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/")
        })
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}
