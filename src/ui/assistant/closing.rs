//! Closing tabs of working chats: asked in place first.
//!
//! The × of a tab and Close, Close Others and Close All of its menu go
//! through `request_close`. A chat that is `Chat::active` (a turn under
//! way or an agent at work) or whose run's changes wait to be applied or
//! let go is not closed at once: a row opens under the tab,
//! `Keep open · Close this chat? · Close`, with Keep open where the click
//! was, so a double click keeps it. No system dialog. Several tabs to
//! close are asked about once. What is confirmed closes through `close`,
//! as the × always did, so nothing else changes.
//!
//! Where the buttons were painted is noted for `tests/ui/` (`closing_button`,
//! `tab_close_button`).

use std::{cell::RefCell, collections::HashMap, rc::Rc};

use gpui::{
    Anchor, AnyElement, Bounds, ClickEvent, Context, Pixels, Point, anchored, canvas, deferred,
    div, prelude::*, px,
};

use super::{AssistantPanel, ChatId, plan::card_button};
use crate::ui::theme::theme;

/// The question that waits: every tab that is to close, and why it asks.
pub(super) struct Closing {
    /// All the tabs to close, those that ask and those that don't.
    ids: Vec<ChatId>,
    /// How many of them are at work.
    working: usize,
    /// How many have a run's changes waiting.
    changes: usize,
    /// Where the click was.
    at: Point<Pixels>,
}

/// Where the buttons of the question and the × of each tab were painted.
#[derive(Default, Clone)]
pub(super) struct Spots {
    buttons: Rc<RefCell<HashMap<&'static str, Bounds<Pixels>>>>,
    tabs: Rc<RefCell<HashMap<u64, Bounds<Pixels>>>>,
}

fn middle(bounds: Bounds<Pixels>) -> (f32, f32) {
    let center = bounds.center();
    (f32::from(center.x), f32::from(center.y))
}

impl Closing {
    /// What is asked: whether it is about one chat or several, and why.
    fn question(&self) -> String {
        if self.ids.len() == 1 {
            return if self.changes > 0 {
                "Close this chat? Its run's changes wait to be applied.".to_string()
            } else {
                "Close this chat?".to_string()
            };
        }
        let mut text = format!("Close {} chats?", self.ids.len());
        if self.working > 0 {
            text.push_str(&format!(" {} working.", self.working));
        }
        if self.changes > 0 {
            text.push_str(&format!(
                " {} with a run's changes waiting to be applied.",
                self.changes
            ));
        }
        text
    }
}

impl AssistantPanel {
    /// Closes the tabs of `ids`, asking first in place if one is at work
    /// or has changes waiting; `at` is where the click was.
    pub(super) fn request_close(
        &mut self,
        ids: Vec<ChatId>,
        at: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let ids: Vec<ChatId> = ids
            .into_iter()
            .filter(|id| self.index_of(*id).is_some())
            .collect();
        let (mut working, mut changes) = (0, 0);
        for chat in self.chats.iter().filter(|chat| ids.contains(&chat.id)) {
            working += usize::from(chat.active());
            changes += usize::from(chat.changes.is_some());
        }
        if working == 0 && changes == 0 {
            self.closing = None;
            self.close_ids(&ids, cx);
            return;
        }
        self.menu = None;
        self.closing = Some(Closing {
            ids,
            working,
            changes,
            at,
        });
        cx.notify();
    }

    /// Closes each of `ids` that is still there.
    fn close_ids(&mut self, ids: &[ChatId], cx: &mut Context<Self>) {
        for id in ids {
            // One may have gone with a conversation closed before it.
            if let Some(at) = self.index_of(*id) {
                self.close(at, cx);
            }
        }
        cx.notify();
    }

    /// Close, on the question: the tabs asked about close.
    pub fn confirm_close(&mut self, cx: &mut Context<Self>) {
        if let Some(closing) = self.closing.take() {
            self.close_ids(&closing.ids, cx);
        }
    }

    /// Keep open, on the question: nothing closes.
    pub fn keep_open(&mut self, cx: &mut Context<Self>) {
        if self.closing.take().is_some() {
            cx.notify();
        }
    }

    /// How many conversations are at work now (`Chat::active`): what
    /// leaving for another project asks about (`switcher.rs`).
    pub fn working_chats(&self) -> usize {
        self.chats.iter().filter(|chat| chat.active()).count()
    }

    /// Whether a question about closing tabs is shown.
    pub fn asks_close(&self) -> bool {
        self.closing.is_some()
    }

    /// The question as it is drawn, if it is.
    pub fn close_question(&self) -> Option<String> {
        Some(self.closing.as_ref()?.question())
    }

    /// The middle of the button `keep-open` or `close-chat` of the
    /// question, where it was painted last.
    pub fn closing_button(&self, name: &str) -> Option<(f32, f32)> {
        self.closing.as_ref()?;
        self.closing_spots
            .buttons
            .borrow()
            .get(name)
            .map(|b| middle(*b))
    }

    /// The middle of the × of the tab at `index`, where it was painted
    /// last.
    pub fn tab_close_button(&self, index: usize) -> Option<(f32, f32)> {
        let id = self.chats.get(index)?.id;
        self.closing_spots
            .tabs
            .borrow()
            .get(&id.0)
            .map(|b| middle(*b))
    }

    /// Notes where the × of the tab of `id` is painted.
    pub(super) fn close_spot(&self, id: ChatId) -> impl IntoElement + use<> {
        let spots = self.closing_spots.tabs.clone();
        canvas(
            move |bounds, _, _| {
                spots.borrow_mut().insert(id.0, bounds);
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full()
    }

    fn button_spot(&self, name: &'static str) -> impl IntoElement + use<> {
        let spots = self.closing_spots.buttons.clone();
        canvas(
            move |bounds, _, _| {
                spots.borrow_mut().insert(name, bounds);
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full()
    }

    /// The question, a row under the tab clicked, over the window.
    pub(super) fn render_closing(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        // Tabs that went meanwhile are not asked about.
        let closing = self
            .closing
            .as_ref()
            .filter(|closing| closing.ids.iter().any(|id| self.index_of(*id).is_some()))?;
        let theme = theme();
        self.closing_spots.buttons.borrow_mut().clear();
        // Keep open is where the click was: its middle under the pointer.
        let position = Point::new(closing.at.x - px(44.), closing.at.y + px(12.));
        let row = div()
            .id("closing-question")
            .p_1()
            .flex()
            .items_center()
            .gap_2()
            .bg(theme.sidebar)
            .text_color(theme.text)
            .text_size(px(12.))
            .border_1()
            .border_color(theme.border)
            .rounded_md()
            .shadow_md()
            .occlude()
            .child(
                card_button("keep-open", "Keep open", false)
                    .child(self.button_spot("keep-open"))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.keep_open(cx))),
            )
            .child(div().max_w(px(300.)).child(closing.question()))
            .child(
                card_button("close-chat", "Close", false)
                    .border_color(theme.error)
                    .text_color(theme.error)
                    .child(self.button_spot("close-chat"))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.confirm_close(cx))),
            );
        Some(
            deferred(
                anchored()
                    .anchor(Anchor::TopLeft)
                    .position(position)
                    .snap_to_window_with_margin(px(4.))
                    .child(row),
            )
            .with_priority(2)
            .into_any_element(),
        )
    }
}
