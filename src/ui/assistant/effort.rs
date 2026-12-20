//! How hard the model of a conversation is told to think: a button
//! beside the model's, under the message, and its menu of the levels
//! that model takes (`Model::efforts`: low, medium, high…), with
//! Default for as the provider has it set.
//!
//! Only for a provider whose models say which levels they take: Claude
//! Code and Codex. Claude Code is told as it is started
//! (`Options::effort`) and, once it runs, for the turns to come
//! (`Session::set_effort`); Codex with each turn it is asked for. Nothing
//! of the user's own settings is written.

use gpui::{
    Anchor, AnyElement, ClickEvent, Context, Div, Pixels, Point, SharedString, Stateful, Window,
    anchored, deferred, div, prelude::*, px,
};

use super::{AssistantPanel, Chat, MENU_ROW_HEIGHT, Menu, MenuKind, Offers};
use crate::{
    model::agent::Provider,
    ui::{
        icons::{self, icon},
        theme::theme,
    },
};

/// What the button says while no level is chosen.
const NOT_CHOSEN: &str = "Effort";

/// A level as it is shown.
pub(super) fn name(effort: &str) -> String {
    match effort {
        "xhigh" => "X-High".to_string(),
        _ => {
            let mut letters = effort.chars();
            match letters.next() {
                Some(first) => first.to_uppercase().chain(letters).collect(),
                None => String::new(),
            }
        }
    }
}

impl AssistantPanel {
    /// The levels the model of `chat` takes: `None` where it takes none
    /// (so there is no button), and no levels while they are not known.
    fn efforts_of(&self, chat: &Chat) -> Option<Vec<String>> {
        let offers = match chat.provider {
            Provider::Claude => &self.claude,
            Provider::Codex => &self.codex,
            Provider::Ollama | Provider::Orchestrator => return None,
        };
        // As the model chosen said itself, or else as the list of
        // models says of it; with none chosen, of the provider's choice.
        if let Some(model) = chat
            .model
            .as_ref()
            .filter(|model| !model.efforts.is_empty())
        {
            return Some(model.efforts.clone());
        }
        let Offers::Known(models) = offers else {
            return Some(Vec::new());
        };
        let found = match (&chat.model, chat.provider) {
            (Some(model), _) => models.iter().find(|known| known.id == model.id),
            (None, Provider::Claude) => models.iter().find(|known| known.id == "default"),
            // Codex has no name for its default: the model its turns ran
            // on, or else the first it lists, which is its default.
            (None, _) => chat
                .running
                .as_ref()
                .and_then(|running| models.iter().find(|known| known.resolved == *running))
                .or(models.first()),
        };
        found
            .map(|model| model.efforts.clone())
            .filter(|efforts| !efforts.is_empty())
    }

    /// What the button of the levels says in the conversation being
    /// shown, if it has the button.
    pub fn effort_label(&self) -> Option<String> {
        let chat = self.shown()?;
        self.efforts_of(chat)?;
        Some(chat.effort.as_deref().map_or(NOT_CHOSEN.to_string(), name))
    }

    /// The rows of the menu of levels, top to bottom, if it is open:
    /// `None` for Default, and a note while the levels are not known.
    pub fn effort_menu(&self) -> Option<Vec<Result<Option<String>, String>>> {
        let menu = self
            .menu
            .as_ref()
            .filter(|menu| menu.kind == MenuKind::Effort)?;
        let chat = &self.chats[self.index_of(menu.chat)?];
        Some(self.effort_rows(chat))
    }

    fn effort_rows(&self, chat: &Chat) -> Vec<Result<Option<String>, String>> {
        match self.efforts_of(chat) {
            Some(efforts) if !efforts.is_empty() => std::iter::once(None)
                .chain(efforts.into_iter().map(Some))
                .map(Ok)
                .collect(),
            Some(_) => vec![Err(match &self.claude {
                Offers::Failed(why) => why.clone(),
                _ => format!("Asking {}…", chat.provider.name()),
            })],
            None => vec![Err("This model takes no level.".to_string())],
        }
    }

    /// Opens the menu of levels for the conversation being shown, at
    /// `position`, and asks Claude Code what its models take if that is
    /// not known.
    pub fn open_effort_menu(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(chat) = self.shown() else {
            return;
        };
        self.menu = Some(Menu {
            chat: chat.id,
            position,
            kind: MenuKind::Effort,
            more: false,
        });
        if matches!(self.claude, Offers::Unknown | Offers::Failed(_)) {
            self.ask_claude(cx);
        }
        cx.notify();
    }

    /// Has the model of the conversation being shown think as hard as
    /// `effort` says from its next turn on, or as its provider has it
    /// set. New conversations start with the same.
    pub fn choose_effort(
        &mut self,
        effort: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu = None;
        self.chosen_effort = effort.clone();
        let Some(chat) = self.shown_mut() else {
            return;
        };
        if chat.effort != effort {
            if let Some(session) = &chat.session {
                session.set_effort(effort.as_deref());
            }
            chat.effort = effort;
            let index = self.active;
            self.save(index, cx);
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// The button of the levels, beside the model's: there for a model
    /// that takes them.
    pub(super) fn render_effort_button(
        &self,
        chat: &Chat,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        self.efforts_of(chat)?;
        let theme = theme();
        let label = chat.effort.as_deref().map_or(NOT_CHOSEN.to_string(), name);
        Some(
            div()
                .id("assistant-effort")
                .h(px(24.))
                .px_2()
                .flex()
                .flex_none()
                .items_center()
                .gap_1()
                .rounded_md()
                .cursor_pointer()
                .text_size(px(12.))
                .text_color(theme.text_muted)
                .hover(|style| style.bg(theme.hover).text_color(theme.text))
                .on_click(cx.listener(|this, event: &ClickEvent, _, cx| {
                    this.open_effort_menu(event.position(), cx);
                }))
                .child(SharedString::from(label))
                .child(icon(icons::CHEVRON_DOWN, theme.text_muted).size(px(12.))),
        )
    }

    /// The menu of levels, opening upwards from where it was asked for.
    pub(super) fn render_effort_menu(
        &self,
        menu: &Menu,
        most: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = theme();
        let chat = self.index_of(menu.chat).map(|at| &self.chats[at]);
        let rows = chat.map_or(Vec::new(), |chat| self.effort_rows(chat));
        let current = chat.and_then(|chat| chat.effort.clone());
        let rows = rows.into_iter().enumerate().map(|(index, row)| match row {
            Err(note) => div()
                .px_3()
                .py_1()
                .text_size(px(12.))
                .text_color(theme.text_muted)
                .child(SharedString::from(note))
                .into_any_element(),
            Ok(effort) => {
                let ticked = effort == current;
                let label = effort.as_deref().map_or("Default".to_string(), name);
                div()
                    .id(("effort-row", index))
                    .h(px(MENU_ROW_HEIGHT))
                    .px_3()
                    .flex()
                    .items_center()
                    .gap_2()
                    .cursor_pointer()
                    .hover(|style| style.bg(theme.accent).text_color(theme.on_accent))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.choose_effort(effort.clone(), window, cx);
                    }))
                    .child(
                        div()
                            .w(px(10.))
                            .flex_none()
                            .child(if ticked { "✓" } else { "" }),
                    )
                    .child(SharedString::from(label))
                    .into_any_element()
            }
        });
        let list = div()
            .id("effort-menu")
            .w(px(160.))
            .max_h(px(most))
            .overflow_y_scroll()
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
                .anchor(Anchor::BottomLeft)
                .position(menu.position)
                .snap_to_window_with_margin(px(4.))
                .child(list),
        )
        .with_priority(1)
        .into_any_element()
    }
}
