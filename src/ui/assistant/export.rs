//! A conversation written out to a file, as Markdown or as a PDF: what
//! was asked and what was answered, not the tools used on the way
//! (`model::chat_export`). Asked for from the menu of a conversation's
//! tab, which a right click opens.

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

/// The menu of a conversation's tab, open at a place in the window.
pub(super) struct TabMenu {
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
    /// Opens the menu of the tab of the conversation `chat`, at
    /// `position`.
    pub(super) fn open_tab_menu(
        &mut self,
        chat: ChatId,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.menu = None;
        self.tab_menu = Some(TabMenu { chat, position });
        cx.notify();
    }

    /// The items of the open menu of a tab, and whether each can be
    /// chosen: not where nothing was said.
    pub fn tab_menu(&self) -> Option<Vec<(&'static str, bool)>> {
        let menu = self.open_tab_menu_of()?;
        let able = self.has_turns(menu.chat);
        Some(
            Format::ALL
                .into_iter()
                .map(|format| (format.label(), able))
                .collect(),
        )
    }

    /// The menu of a tab, if it is open and its conversation is still
    /// there: a tab can close under its menu (a key, another folder),
    /// and a menu of nothing would only swallow the next click.
    pub(super) fn open_tab_menu_of(&self) -> Option<&TabMenu> {
        self.tab_menu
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

    /// The menu of a tab, opening downwards from where it was asked for.
    pub(super) fn render_tab_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.open_tab_menu_of()?;
        let theme = theme();
        let id = menu.chat;
        let able = self.has_turns(id);
        let items = Format::ALL.into_iter().enumerate().map(|(index, format)| {
            let item = div().id(("chat-tab-menu", index)).px_3().py_1();
            let item = if able {
                item.cursor_pointer()
                    .hover(|style| style.bg(theme.accent).text_color(theme.on_accent))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.tab_menu = None;
                        this.ask_export(id, format, window, cx);
                        cx.notify();
                    }))
            } else {
                // Nothing to write out: there, but not to be chosen.
                item.text_color(theme.text_muted)
            };
            item.child(format.label())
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
