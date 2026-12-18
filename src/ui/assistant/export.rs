//! A conversation written out to a file, as Markdown or as a PDF: what
//! was asked and what was answered, not the tools used on the way
//! (`model::chat_export`). Asked for from the menu of the button beside
//! the one of the kept chats, at the end of the row of tabs.

use std::path::PathBuf;

use gpui::{
    AnyElement, ClickEvent, Context, Pixels, Point, PromptLevel, Task, Window, anchored, deferred,
    div, prelude::*, px,
};

use super::{AssistantPanel, Chat, ChatId, Part};
use crate::{
    model::{
        chat_export::{self, Turn},
        file_ops,
    },
    ui::theme::theme,
};

/// What a conversation is written out as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Markdown,
    Pdf,
}

impl Format {
    /// In the order of the menu's items.
    pub const ALL: [Format; 2] = [Format::Markdown, Format::Pdf];

    pub fn label(self) -> &'static str {
        match self {
            Format::Markdown => "Export as Markdown…",
            Format::Pdf => "Export as PDF…",
        }
    }

    fn extension(self) -> &'static str {
        match self {
            Format::Markdown => "md",
            Format::Pdf => "pdf",
        }
    }
}

/// The menu of the button that exports, open at a place in the window
/// for the conversation that was shown.
pub(super) struct ExportMenu {
    chat: ChatId,
    position: Point<Pixels>,
}

impl Chat {
    /// What was said in it, a turn each, as it is written out.
    fn turns(&self) -> Vec<Turn> {
        Self::said(&self.parts)
            .into_iter()
            // An answer that has not begun is no turn yet.
            .filter(|(_, text)| !text.trim().is_empty())
            .map(|(mine, text)| Turn { mine, text })
            .collect()
    }
}

impl AssistantPanel {
    /// Whether there is anything to export: something was said in the
    /// conversation shown. Never in the tab of an agent, which is not the
    /// user's conversation.
    pub fn can_export(&self) -> bool {
        self.shown()
            .is_some_and(|chat| chat.agent_of.is_none() && self.has_turns(chat.id))
    }

    /// Opens the menu of the formats for the conversation being shown,
    /// at `position`, or puts it away if it is open. Nothing where
    /// there is nothing to export.
    pub(super) fn toggle_export_menu(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        self.menu = None;
        self.export_menu = match self.shown() {
            Some(chat) if self.export_menu.is_none() && self.can_export() => Some(ExportMenu {
                chat: chat.id,
                position,
            }),
            _ => None,
        };
        cx.notify();
    }

    /// The items of the open menu of formats.
    pub fn export_menu(&self) -> Option<Vec<&'static str>> {
        self.open_export_menu()?;
        Some(Format::ALL.into_iter().map(Format::label).collect())
    }

    /// The menu of formats, if it is open and its conversation is still
    /// there: a tab can close under the menu (a key, another folder),
    /// and a menu of nothing would only swallow the next click.
    pub(super) fn open_export_menu(&self) -> Option<&ExportMenu> {
        self.export_menu
            .as_ref()
            .filter(|menu| self.index_of(menu.chat).is_some())
    }

    /// Whether anything was asked or answered in the conversation `id`:
    /// what `Chat::turns` would have a turn for.
    fn has_turns(&self, id: ChatId) -> bool {
        self.index_of(id).is_some_and(|at| {
            self.chats[at].parts.iter().any(|part| match part {
                Part::Mine { text, pictures } => !text.trim().is_empty() || !pictures.is_empty(),
                Part::Answer { text, .. } => !text.trim().is_empty(),
                Part::Tool(_) | Part::Note { .. } => false,
            })
        })
    }

    /// The menu of formats, opening downwards from where it was asked
    /// for.
    pub(super) fn render_export_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.open_export_menu()?;
        let theme = theme();
        let id = menu.chat;
        let items = Format::ALL.into_iter().enumerate().map(|(index, format)| {
            div()
                .id(("chat-export-menu", index))
                .px_3()
                .py_1()
                .cursor_pointer()
                .hover(|style| style.bg(theme.accent).text_color(theme.on_accent))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.export_menu = None;
                    this.ask_export(id, format, window, cx);
                    cx.notify();
                }))
                .child(format.label())
        });
        let list = div()
            .min_w(px(160.))
            .py_1()
            .flex()
            .flex_col()
            .bg(theme.sidebar)
            .text_color(theme.text)
            .text_size(px(13.))
            .border_1()
            .border_color(theme.border)
            .rounded_sm()
            .shadow_md()
            .occlude()
            .children(items);
        // Over what the workspace covers the rest of the window with
        // while it is open; it takes no room in the row of tabs.
        Some(
            deferred(
                anchored()
                    .position(menu.position)
                    .snap_to_window_with_margin(px(4.))
                    .child(list),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }

    /// Asks where to write the conversation `id` out as `format`, and
    /// writes it there. The system's panel asks before a file that is
    /// there is replaced; the name is written as it was chosen.
    fn ask_export(
        &mut self,
        id: ChatId,
        format: Format,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(chat) = self.index_of(id).map(|at| &self.chats[at]) else {
            return;
        };
        let name = chat_export::file_name(&chat.name(), format.extension());
        let directory = self
            .folder
            .clone()
            .or_else(std::env::home_dir)
            .unwrap_or_else(|| PathBuf::from("."));
        let chosen = cx.prompt_for_new_path(&directory, Some(&name));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = chosen.await else {
                return;
            };
            let Ok(written) = this.update(cx, |this, cx| this.export_to(id, format, path, cx))
            else {
                return;
            };
            if let Err(error) = written.await {
                this.update_in(cx, |_, window, cx| {
                    // Only to be read: nothing waits for the answer.
                    drop(window.prompt(
                        PromptLevel::Critical,
                        "The conversation could not be exported.",
                        Some(&error),
                        &["OK"],
                        cx,
                    ));
                })
                .ok();
            }
        })
        .detach();
    }

    /// Writes the conversation being shown out to `path` as `format`.
    pub fn export_shown(
        &mut self,
        format: Format,
        path: PathBuf,
        cx: &mut Context<Self>,
    ) -> Task<Result<(), String>> {
        match self.shown().map(|chat| chat.id) {
            Some(id) => self.export_to(id, format, path, cx),
            None => Task::ready(Err("No conversation is shown.".to_string())),
        }
    }

    /// Writes the conversation `id` out to `path` as `format`: as it is
    /// now, made and written on a background thread. What went wrong,
    /// if anything did.
    fn export_to(
        &mut self,
        id: ChatId,
        format: Format,
        path: PathBuf,
        cx: &mut Context<Self>,
    ) -> Task<Result<(), String>> {
        let Some(chat) = self.index_of(id).map(|at| &self.chats[at]) else {
            return Task::ready(Err("The conversation was closed.".to_string()));
        };
        let (title, turns) = (chat.name().to_string(), chat.turns());
        if turns.is_empty() {
            return Task::ready(Err("Nothing was said in it.".to_string()));
        }
        cx.background_spawn(async move {
            let contents = match format {
                Format::Markdown => chat_export::markdown(&title, &turns).into_bytes(),
                // Reads the system's fonts.
                Format::Pdf => chat_export::pdf(&title, &turns),
            };
            file_ops::write_file(&path, &contents)
                .map(|_| ())
                .map_err(|error| error.to_string())
        })
    }
}
