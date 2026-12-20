//! The menu of a tab of the assistant, opened by a right click on it:
//! Close, Close Others, Close All. Each closes through `close`, as the ×
//! does, so a conversation is kept as it is, its provider ended, and the
//! tabs of its agents go with it; the last one closed leaves a new one.
//!
//! It is the panel's `Menu`, of the kind `Tab`, named by the tab's
//! `ChatId`, so the workspace's cover closes it. It opens downwards from
//! the click, its rows `MENU_ROW_HEIGHT` tall, clicked by position in
//! `tests/ui/assistant.rs` (`tab_menu_item`).

use gpui::{
    Anchor, AnyElement, ClickEvent, Context, Pixels, Point, SharedString, anchored, deferred, div,
    prelude::*, px,
};

use super::{AssistantPanel, ChatId, MENU_ROW_HEIGHT, Menu, MenuKind};
use crate::ui::theme::theme;

/// What the menu of a tab does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabCommand {
    Close,
    CloseOthers,
    CloseAll,
}

impl TabCommand {
    pub const ALL: [TabCommand; 3] = [Self::Close, Self::CloseOthers, Self::CloseAll];

    pub fn label(self) -> &'static str {
        match self {
            Self::Close => "Close",
            Self::CloseOthers => "Close Others",
            Self::CloseAll => "Close All",
        }
    }
}

impl AssistantPanel {
    /// Opens the menu of the tab of `chat` at `position`.
    pub(super) fn open_tab_menu(
        &mut self,
        chat: ChatId,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.export_menu = None;
        self.menu = Some(Menu {
            chat,
            position,
            kind: MenuKind::Tab,
            more: false,
        });
        cx.notify();
    }

    /// The tab whose menu is open, counted from the left. For tests.
    pub fn tab_menu(&self) -> Option<usize> {
        let menu = self.menu.as_ref()?;
        (menu.kind == MenuKind::Tab)
            .then(|| self.index_of(menu.chat))
            .flatten()
    }

    /// Does what was chosen in the menu of the tab of `chat`.
    pub(super) fn run_tab_command(
        &mut self,
        chat: ChatId,
        command: TabCommand,
        cx: &mut Context<Self>,
    ) {
        self.menu = None;
        let Some(index) = self.index_of(chat) else {
            cx.notify();
            return;
        };
        let closing: Vec<ChatId> = match command {
            TabCommand::Close => vec![chat],
            TabCommand::CloseOthers => {
                // The tab of an agent stays with its conversation, which
                // closing would take it away with.
                let parent = self.chats[index].agent_of.as_ref().map(|of| of.parent);
                self.chats
                    .iter()
                    .map(|other| other.id)
                    .filter(|id| *id != chat && Some(*id) != parent)
                    .collect()
            }
            TabCommand::CloseAll => self.chats.iter().map(|other| other.id).collect(),
        };
        for id in closing {
            // One may have gone with a conversation closed before it.
            if let Some(at) = self.index_of(id) {
                self.close(at, cx);
            }
        }
        cx.notify();
    }

    /// The menu of a tab, opening downwards from where it was asked for.
    pub(super) fn render_tab_menu(&self, menu: &Menu, cx: &mut Context<Self>) -> AnyElement {
        let theme = theme();
        let chat = menu.chat;
        let rows = TabCommand::ALL.into_iter().map(|command| {
            div()
                .id(SharedString::from(format!(
                    "chat-tab-menu-{}",
                    command.label()
                )))
                .h(px(MENU_ROW_HEIGHT))
                .px_3()
                .flex()
                .items_center()
                .cursor_pointer()
                .hover(|style| style.bg(theme.accent).text_color(theme.on_accent))
                .child(command.label())
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.run_tab_command(chat, command, cx);
                }))
        });
        let list = div()
            .id("chat-tab-menu")
            .w(px(160.))
            .py_1()
            .flex()
            .flex_col()
            .bg(theme.sidebar)
            .text_color(theme.text)
            .text_size(px(13.))
            .border_1()
            .border_color(theme.border)
            .rounded_md()
            .shadow_md()
            .occlude()
            .children(rows);
        deferred(
            anchored()
                .anchor(Anchor::TopLeft)
                .position(menu.position)
                .snap_to_window_with_margin(px(4.))
                .child(list),
        )
        .with_priority(1)
        .into_any_element()
    }
}
