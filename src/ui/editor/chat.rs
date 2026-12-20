//! Lines of a file given to the assistant: Add to Chat, from the menu a
//! right click on the text opens, the Go menu or Cmd/Ctrl+L. What is
//! given is the selection's lines, or with nothing selected (or a right
//! click outside the selection) the part under the line clicked (or the
//! caret's), as folding has it (`fold::region_end`, by indent: a method
//! with its body), and the word there, its name. The workspace hands them
//! to the assistant (`Workspace::add_to_chat`), which attaches them.
//!
//! The menu is the editor's, as the menu of a tab is, and the workspace
//! covers the window around it (`tab_menu_is_open` counts it too).

use std::path::PathBuf;

use gpui::{
    AnyElement, ClickEvent, Context, MouseDownEvent, Pixels, Point, SharedString, Window, anchored,
    deferred, div, prelude::*, px,
};

use super::{Editor, FileId, PaneId, commands::position_at, shown_in};
use crate::{
    app::actions::AddToChat,
    model::{buffer::Position, fold},
    ui::{menu_bar::shortcut_of, theme::theme},
};

/// The menu of the text, open: the tab, by its pane and file, where it
/// was right-clicked, and the place in the text there.
#[derive(Debug, Clone, Copy)]
pub(super) struct TextMenu {
    pane: PaneId,
    file: FileId,
    position: Point<Pixels>,
    at: Position,
}

/// Lines of a file to give to the assistant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatLines {
    pub path: PathBuf,
    /// From 1, both counted in.
    pub lines: (usize, usize),
    /// The word the lines were taken for, with nothing selected.
    pub name: Option<String>,
}

impl Editor {
    /// Opens the menu of the text at the right click `event` in `pane`.
    pub(super) fn open_text_menu(
        &mut self,
        pane: PaneId,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus_pane(pane, window, cx);
        // Its one item gives lines to the assistant, which has no
        // provider to give them to.
        if !self.chat_available {
            return;
        }
        let active = self.active_pane;
        let Some((tab, file)) = shown_in(&mut self.panes, active, &mut self.files) else {
            return;
        };
        let id = tab.file;
        let Some(buffer) = file.buffer_mut() else {
            return;
        };
        let at = position_at(tab, buffer, event.position, window, cx);
        self.text_menu = Some(TextMenu {
            pane,
            file: id,
            position: event.position,
            at,
        });
        cx.notify();
    }

    /// Whether the assistant has a provider to give lines to.
    pub fn set_chat_available(&mut self, available: bool) {
        self.chat_available = available;
        if !available {
            self.text_menu = None;
        }
    }

    pub(super) fn text_menu_exists(&self) -> bool {
        self.text_menu.is_some_and(|menu| {
            self.pane_index(menu.pane)
                .and_then(|pane| self.panes[pane].tab())
                .is_some_and(|tab| tab.file == menu.file)
        })
    }

    /// The lines Add to Chat gives, of the file shown in the active pane:
    /// those of the place the menu of the text was opened at, if it is,
    /// else of the caret. Puts the menu away.
    pub fn take_chat_lines(&mut self, cx: &mut Context<Self>) -> Option<ChatLines> {
        let menu = self.text_menu.take();
        cx.notify();
        let (tab, file) = self.shown()?;
        let buffer = file.buffer()?;
        let at = menu
            .filter(|menu| menu.file == tab.file)
            .map(|menu| menu.at);
        let selection = tab.selection;
        let within = |at: Position| selection.start() <= at && at <= selection.end();
        if !selection.is_empty() && at.is_none_or(within) {
            let (start, end) = (selection.start(), selection.end());
            // A selection that ends at the start of a line does not take it.
            let last = if end.offset == 0 && end.line > start.line {
                end.line - 1
            } else {
                end.line
            };
            return Some(ChatLines {
                path: file.path.clone(),
                lines: (start.line + 1, last + 1),
                name: None,
            });
        }
        let at = at.unwrap_or(selection.head);
        let line = at.line.min(buffer.line_count().saturating_sub(1));
        let mut end = fold::region_end(buffer, line).unwrap_or(line);
        // Folding leaves the closing bracket in view; the model is given
        // it, when it is at the indent of the line the part is under.
        if end > line && end + 1 < buffer.line_count() {
            let indent = |text: &str| text.len() - text.trim_start().len();
            let next = buffer.line(end + 1);
            if indent(next) == indent(buffer.line(line))
                && next.trim_start().starts_with(['}', ')', ']'])
            {
                end += 1;
            }
        }
        let (from, to) = buffer.word_at(at);
        let name = (from.line == to.line && from.offset < to.offset)
            .then(|| buffer.line(from.line)[from.offset..to.offset].to_string())
            .filter(|word| word.chars().any(|c| c.is_alphanumeric() || c == '_'));
        Some(ChatLines {
            path: file.path.clone(),
            lines: (line + 1, end + 1),
            name,
        })
    }

    /// The menu of the text right-clicked, if it is in the pane at
    /// `pane_index`.
    pub(super) fn render_text_menu(
        &self,
        pane_index: usize,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let menu = self.text_menu?;
        if menu.pane != self.panes[pane_index].id || !self.text_menu_exists() {
            return None;
        }
        let theme = theme();
        let item = div()
            .id(SharedString::from(format!(
                "text-menu-{}-chat",
                menu.pane.0
            )))
            .px_3()
            .py_1()
            .cursor_pointer()
            .hover(|style| style.bg(theme.accent).text_color(theme.on_accent))
            .flex()
            .gap_6()
            .on_click(cx.listener(|_, _: &ClickEvent, window, cx| {
                // The workspace takes the lines, and the menu with them.
                window.dispatch_action(Box::new(AddToChat), cx);
            }))
            .child(div().flex_1().child("Add to Chat"))
            .children(shortcut_of(&AddToChat, cx).map(|keys| {
                div()
                    .flex_none()
                    .text_color(theme.text_muted)
                    .child(SharedString::from(keys))
            }));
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
            .child(item);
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
}
