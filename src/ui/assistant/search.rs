//! Searching what was said: a panel at the top of the assistant, under
//! its row of tabs, with the conversation drawn under it as ever and the
//! message at the bottom. A field (with a selection, `ui::field`), and a
//! switch between the conversation shown (This chat, Find in Chat,
//! Cmd/Ctrl+F in the assistant) and every one kept for the workspace
//! (All chats, Search All Chats…); under them each conversation found,
//! with the lines the words are in, in a list at most about 40% of the
//! panel's height. A click on one (or Enter, Up and Down choosing) shows
//! its conversation, opened again if it was not open, scrolled to the
//! part the words are in, with the words selected (the conversation's
//! own selection, so Copy takes them); the panel stays, with the
//! keyboard in its field, until Escape or ×.
//!
//! What is open is searched as it is now; what is kept, on a background
//! thread, read from disk at each question (`model::chat_search`), the
//! newest question winning. What was asked and answered is looked
//! through, not tools or notes.

use std::ops::Range;

use gpui::{
    AnyElement, ClickEvent, Context, Div, FocusHandle, KeyDownEvent, ListOffset, MouseButton,
    MouseDownEvent, Pixels, ScrollStrategy, SharedString, Task, UniformListScrollHandle, Window,
    div, prelude::*, px, relative, uniform_list,
};

use super::{
    AssistantPanel, Chat, ChatId, Part,
    selection::{Place, Selection},
};
use crate::{
    app::actions::{
        CloseFile, Copy, Cut, Find, FindNext, FindPrevious, GoToDefinition, GoToImplementations,
        GoToReferences, Paste, Redo, Replace, SelectAll, SendMessage, StopAgent, Undo,
    },
    model::{
        chat_search::{self, Hit},
        chats,
        find::{Needle, Options},
        text_field::TextField,
    },
    ui::{
        field::{self, CARET_WIDTH, Spot},
        icons::{self, icon},
        theme::theme,
    },
};

/// How tall each row of what was found is.
pub const SEARCH_ROW_HEIGHT: f32 = 30.;

/// At most this share of the panel's height is the panel of the search.
const MOST_OF_THE_PANEL: f32 = 0.4;

/// The panel of the search, while it is open.
pub(super) struct SearchSheet {
    /// The conversation This chat searched last: the one shown then.
    chat: ChatId,
    all: bool,
    field: TextField,
    /// Where the field's text was painted, for the mouse.
    spot: Spot,
    /// A selection is being dragged out in the field.
    dragging: bool,
    focus_pending: bool,
    /// Counts the questions, so that only the newest answer is taken.
    asked: u64,
    task: Option<Task<()>>,
    /// What was found, and for what.
    found: Vec<Group>,
    for_query: String,
    searching: bool,
    /// The row of a place chosen with the keys.
    chosen: usize,
    scroll: UniformListScrollHandle,
}

/// One conversation found.
#[derive(Clone)]
struct Group {
    /// The tab it is open in, if it is.
    open: Option<ChatId>,
    /// Its name among those kept.
    saved: String,
    title: SharedString,
    updated: u64,
    hits: Vec<Hit>,
    more: bool,
}

/// A place to go to in a conversation that is being opened again: its
/// name among those kept, the place, and what was looked for then.
pub(super) struct Reveal {
    saved: String,
    hit: Hit,
    query: String,
}

/// A row of what was found.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Row {
    Head(usize),
    Hit(usize, usize),
    More(usize),
}

impl SearchSheet {
    fn rows(&self) -> Vec<Row> {
        let mut rows = Vec::new();
        for (at, group) in self.found.iter().enumerate() {
            rows.push(Row::Head(at));
            rows.extend((0..group.hits.len()).map(|hit| Row::Hit(at, hit)));
            if group.more {
                rows.push(Row::More(at));
            }
        }
        rows
    }

    /// The places, in the order they are listed, as rows.
    fn hit_rows(&self) -> Vec<usize> {
        self.rows()
            .iter()
            .enumerate()
            .filter(|(_, row)| matches!(row, Row::Hit(..)))
            .map(|(at, _)| at)
            .collect()
    }
}

impl AssistantPanel {
    /// Opens the sheet over the conversation shown, searching it (`all`
    /// false) or every conversation, with the keyboard in its field; or,
    /// open already, switches it to that.
    pub fn open_search(&mut self, all: bool, cx: &mut Context<Self>) {
        let Some(chat) = self
            .shown()
            .filter(|chat| chat.agent_of.is_none())
            .map(|chat| chat.id)
        else {
            return;
        };
        self.menu = None;
        self.servers = None;
        self.orchestration = None;
        self.profile = None;
        match &mut self.search {
            Some(sheet) => {
                sheet.all = all;
                sheet.focus_pending = true;
            }
            None => {
                self.search = Some(SearchSheet {
                    chat,
                    all,
                    field: TextField::default(),
                    spot: Spot::default(),
                    dragging: false,
                    focus_pending: true,
                    asked: 0,
                    task: None,
                    found: Vec::new(),
                    for_query: String::new(),
                    searching: false,
                    chosen: 0,
                    scroll: UniformListScrollHandle::new(),
                })
            }
        }
        self.ask_search(cx);
        cx.notify();
    }

    pub fn close_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.search.take().is_some() {
            window.focus(&self.focus, cx);
            cx.notify();
        }
    }

    pub(super) fn search_is_open(&self) -> bool {
        self.search.is_some()
    }

    /// Once the conversation This chat searched has gone (a kept one
    /// opened in its tab takes its place), This chat is the one shown;
    /// with none to search, the panel is put away.
    pub(super) fn drop_stale_search(&mut self) {
        let Some(chat) = self.search.as_ref().map(|sheet| sheet.chat) else {
            return;
        };
        if self.index_of(chat).is_some() {
            return;
        }
        match self.searchable_shown() {
            Some(shown) => {
                if let Some(sheet) = &mut self.search {
                    sheet.chat = shown;
                }
            }
            None => self.search = None,
        }
    }

    /// The conversation shown, unless it is the tab of an agent.
    fn searchable_shown(&self) -> Option<ChatId> {
        self.shown()
            .filter(|chat| chat.agent_of.is_none())
            .map(|chat| chat.id)
    }

    /// Types `text` into the field, up to its first line break. For tests
    /// and Paste.
    pub fn type_search(&mut self, text: &str, cx: &mut Context<Self>) {
        if let Some(sheet) = &mut self.search {
            sheet.field.insert(text.lines().next().unwrap_or_default());
            self.ask_search(cx);
            cx.notify();
        }
    }

    /// What was found, a line for each row: `# title` over each
    /// conversation, then its places as `part: snippet`. `None` while the
    /// sheet is shut. For tests.
    pub fn search_rows(&self) -> Option<Vec<String>> {
        let sheet = self.search.as_ref()?;
        Some(
            sheet
                .rows()
                .into_iter()
                .map(|row| match row {
                    Row::Head(group) => format!("# {}", sheet.found[group].title),
                    Row::Hit(group, hit) => {
                        let hit = &sheet.found[group].hits[hit];
                        format!("{}: {}", hit.part, hit.snippet)
                    }
                    Row::More(_) => "…".to_string(),
                })
                .collect(),
        )
    }

    /// Whether the newest question is answered. For tests.
    pub fn search_settled(&self) -> bool {
        self.search.as_ref().is_some_and(|sheet| !sheet.searching)
    }

    /// What is typed in the field, and what of it is selected. For tests.
    pub fn search_field(&self) -> Option<(String, String)> {
        let sheet = self.search.as_ref()?;
        Some((
            sheet.field.text().to_string(),
            sheet.field.selected_text().to_string(),
        ))
    }

    /// Where in the window the byte `index` of the field's text was
    /// drawn. For tests, which click there.
    pub fn search_text_x(&self, index: usize) -> Option<f32> {
        self.search.as_ref()?.spot.x_of(index)
    }

    /// The middle of the field, in the window. For tests.
    pub fn search_field_y(&self) -> Option<f32> {
        self.search.as_ref()?.spot.y_middle()
    }

    /// Where the middle of the row `row` of what was found is in the
    /// window, as the list was last drawn. For tests, which click there.
    pub fn search_row_at(&self, row: usize) -> Option<(f32, f32)> {
        let sheet = self.search.as_ref()?;
        let state = sheet.scroll.0.borrow();
        let bounds = state.base_handle.bounds();
        let offset = state.base_handle.offset();
        Some((
            f32::from(bounds.left()) + 120.,
            f32::from(bounds.top() + offset.y) + SEARCH_ROW_HEIGHT * (row as f32 + 0.5),
        ))
    }

    /// The parts of the conversation shown whose texts were painted in
    /// the last frame: what of it is in view. For tests.
    pub fn parts_in_view(&self) -> Vec<usize> {
        let mut parts: Vec<usize> = self.spots.borrow().iter().map(|spot| spot.part()).collect();
        parts.dedup();
        parts
    }

    /// Whether the keyboard is in the field. For tests.
    pub fn search_has_keyboard(&self, window: &Window) -> bool {
        self.search_focus.is_focused(window)
    }

    /// Asks what the field says, of the conversation the sheet was opened
    /// over or of all of them: the open ones as they are now, here; the
    /// kept ones on a background thread.
    fn ask_search(&mut self, cx: &mut Context<Self>) {
        let shown = self.searchable_shown();
        let Some(sheet) = &mut self.search else {
            return;
        };
        sheet.asked += 1;
        let asked = sheet.asked;
        let query = sheet.field.text().trim().to_string();
        let all = sheet.all;
        let this_chat = shown.unwrap_or(sheet.chat);
        sheet.chat = this_chat;
        if query.is_empty() {
            sheet.found.clear();
            sheet.for_query.clear();
            sheet.searching = false;
            sheet.task = None;
            return;
        }
        // The open ones, as they are now.
        let mut open = Vec::new();
        for chat in &self.chats {
            if chat.agent_of.is_some() || (!all && chat.id != this_chat) {
                continue;
            }
            let texts = chat
                .parts
                .iter()
                .enumerate()
                .filter_map(|(at, part)| match part {
                    Part::Mine { text, .. } => Some((at, true, text.as_ref())),
                    Part::Answer { text, .. } => Some((at, false, text.as_str())),
                    _ => None,
                });
            let (hits, more) = chat_search::hits_in(texts, &query, chat_search::MOST_IN_ONE);
            if hits.is_empty() {
                continue;
            }
            open.push(Group {
                open: Some(chat.id),
                saved: chat.saved_id.clone(),
                title: chat.title.clone().unwrap_or_else(|| "New chat".into()),
                updated: chat.updated,
                hits,
                more,
            });
        }
        let store = self.store.clone().filter(|_| all);
        let key = self.key.clone();
        let skip: Vec<String> = self
            .chats
            .iter()
            .map(|chat| chat.saved_id.clone())
            .collect();
        let Some(sheet) = &mut self.search else {
            return;
        };
        let (Some(store), Some(key)) = (store, key) else {
            sheet.found = open;
            sheet.for_query = query;
            sheet.searching = false;
            sheet.task = None;
            sheet.chosen = 0;
            return;
        };
        sheet.searching = true;
        let question = query.clone();
        let kept =
            cx.background_spawn(async move { chat_search::search(&store, &key, &question, &skip) });
        sheet.task = Some(cx.spawn(async move |this, cx| {
            let kept = kept.await;
            this.update(cx, |this, cx| {
                let Some(sheet) = &mut this.search else {
                    return;
                };
                if sheet.asked != asked {
                    return;
                }
                let mut found = open;
                found.extend(kept.into_iter().map(|kept| Group {
                    open: None,
                    saved: kept.id,
                    title: kept.title.into(),
                    updated: kept.updated,
                    hits: kept.hits,
                    more: kept.more,
                }));
                sheet.found = found;
                sheet.for_query = query;
                sheet.searching = false;
                sheet.chosen = 0;
                sheet.scroll.scroll_to_item(0, ScrollStrategy::Top);
                cx.notify();
            })
            .ok();
        }));
    }

    /// Shows the conversation of the place `hit` of `group` (opened again
    /// if it is not open), scrolled to the part it is in, with the words
    /// selected. The panel stays, with the keyboard, and what was found
    /// stays as it was, so a second click of a double click is on the
    /// same row and does it again, which changes nothing.
    fn go_to_hit(&mut self, group: usize, hit: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sheet) = &mut self.search else {
            return;
        };
        let Some(found) = sheet.found.get(group).cloned() else {
            return;
        };
        let Some(place) = found.hits.get(hit).cloned() else {
            return;
        };
        let rows = sheet.rows();
        if let Some(chosen) = sheet
            .hit_rows()
            .iter()
            .position(|row| rows[*row] == Row::Hit(group, hit))
        {
            sheet.chosen = chosen;
        }
        sheet.focus_pending = true;
        let query = sheet.for_query.clone();
        // A kept one may have been opened since it was found.
        let open = found.open.and_then(|id| self.index_of(id)).or_else(|| {
            self.chats
                .iter()
                .position(|chat| chat.saved_id == found.saved)
        });
        match open {
            Some(index) => {
                self.show(index, window, cx);
                self.reveal_hit(index, &place, &query);
            }
            None => {
                self.pending_reveal = Some(Reveal {
                    saved: found.saved.clone(),
                    hit: place,
                    query,
                });
                self.open_saved(&found.saved, window, cx);
            }
        }
        cx.notify();
    }

    /// Scrolls the conversation at `index` to the part of `hit`, and
    /// selects the words there.
    fn reveal_hit(&mut self, index: usize, hit: &Hit, query: &str) {
        let chat = &mut self.chats[index];
        if hit.part >= chat.parts.len() {
            return;
        }
        chat.list.pause_following_tail();
        chat.list.scroll_to(ListOffset {
            item_ix: hit.part,
            offset_in_item: px(0.),
        });
        // One selection at a time: none in the message.
        let head = chat.message.head();
        chat.message.move_to(head, false);
        chat.selection = selection_of(chat, hit, query);
    }

    /// As the panel is drawn: a conversation opened again for a place
    /// found is scrolled to it once it is shown, the words selected, and
    /// the keyboard goes back to the field.
    pub(super) fn apply_pending_reveal(&mut self) {
        let Some(saved) = self
            .pending_reveal
            .as_ref()
            .map(|reveal| reveal.saved.clone())
        else {
            return;
        };
        if let Some(index) = self
            .chats
            .iter()
            .position(|chat| chat.saved_id == saved)
            .filter(|index| *index == self.active)
            && let Some(reveal) = self.pending_reveal.take()
        {
            self.reveal_hit(index, &reveal.hit, &reveal.query);
            if let Some(sheet) = &mut self.search {
                sheet.focus_pending = true;
            }
        }
    }

    /// The part the conversation shown is scrolled to. For tests.
    pub fn scrolled_to_part(&self) -> Option<usize> {
        self.shown()
            .map(|chat| chat.list.logical_scroll_top().item_ix)
    }

    fn search_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(sheet) = &mut self.search else {
            return;
        };
        let keystroke = &event.keystroke;
        let modifiers = keystroke.modifiers;
        let is_shortcut = modifiers.platform || (modifiers.control && !modifiers.alt);
        let hits = sheet.hit_rows();
        let mut changed = false;
        match keystroke.key.as_str() {
            "escape" => {
                self.close_search(window, cx);
                cx.stop_propagation();
                return;
            }
            "enter" => {
                let rows = sheet.rows();
                if let Some(Row::Hit(group, hit)) = hits.get(sheet.chosen).map(|row| rows[*row]) {
                    cx.stop_propagation();
                    self.go_to_hit(group, hit, window, cx);
                }
                return;
            }
            "down" if !hits.is_empty() => {
                sheet.chosen = (sheet.chosen + 1) % hits.len();
                sheet
                    .scroll
                    .scroll_to_item(hits[sheet.chosen], ScrollStrategy::Nearest);
            }
            "up" if !hits.is_empty() => {
                sheet.chosen = (sheet.chosen + hits.len() - 1) % hits.len();
                sheet
                    .scroll
                    .scroll_to_item(hits[sheet.chosen], ScrollStrategy::Nearest);
            }
            // Moving the caret or the selection asks nothing again.
            key if field::move_key(&mut sheet.field, key, modifiers.shift) => {}
            "backspace" => {
                sheet.field.backspace();
                changed = true;
            }
            "delete" => {
                sheet.field.delete();
                changed = true;
            }
            "tab" | "up" | "down" => {}
            _ => match &keystroke.key_char {
                Some(typed) if !is_shortcut => {
                    sheet.field.insert(typed);
                    changed = true;
                }
                _ => return,
            },
        }
        if changed {
            self.ask_search(cx);
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn paste_search(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.type_search(&text, cx);
        }
    }

    /// Copy in the panel: what is selected in the field, or, with nothing
    /// selected there, what is selected of the conversation (the words a
    /// place found was gone to).
    fn copy_in_search(&mut self, cx: &mut Context<Self>) {
        let copied = self
            .search
            .as_ref()
            .is_some_and(|sheet| field::copy(&sheet.field, cx));
        if !copied {
            self.copy(false, cx);
        }
    }

    /// A press in the field: the keyboard goes to it and the caret where
    /// the press was; twice selects a word, three times everything.
    fn search_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.search_focus, cx);
        if let Some(sheet) = &mut self.search {
            sheet.dragging = field::press(&mut sheet.field, &sheet.spot, event);
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// The mouse moved with the button held since a press in the field.
    fn search_drag_to(&mut self, x: Pixels, cx: &mut Context<Self>) {
        if let Some(sheet) = &mut self.search {
            field::drag_to(&mut sheet.field, &sheet.spot, x);
            cx.notify();
        }
    }

    fn search_stop_dragging(&mut self, cx: &mut Context<Self>) {
        if let Some(sheet) = &mut self.search {
            sheet.dragging = false;
            cx.notify();
        }
    }

    /// Switches what is searched.
    pub fn set_search_all(&mut self, all: bool, cx: &mut Context<Self>) {
        if let Some(sheet) = &mut self.search
            && sheet.all != all
        {
            sheet.all = all;
            self.ask_search(cx);
            cx.notify();
        }
    }

    // ---- Drawing ----

    /// The panel, at the top of the assistant: the field, This chat and
    /// All chats, ×, what was found and the list of it. The list is as
    /// tall as its rows, scrolling inside once the panel would be more
    /// than [`MOST_OF_THE_PANEL`] of the assistant's height.
    pub(super) fn render_search(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let theme = theme();
        let focus: FocusHandle = self.search_focus.clone();
        let Some(sheet) = self.search.as_mut() else {
            return div();
        };
        if std::mem::take(&mut sheet.focus_pending) {
            window.focus(&focus, cx);
        }
        let sheet = &*sheet;
        let focused = focus.is_focused(window);
        let scope = |label: &'static str, all: bool| {
            let on = sheet.all == all;
            div()
                .id(SharedString::from(format!("search-scope-{all}")))
                .h(px(24.))
                .px_2()
                .flex()
                .flex_none()
                .items_center()
                .rounded_md()
                .cursor_pointer()
                .text_size(px(12.))
                .map(|button| {
                    if on {
                        button.bg(theme.selected).text_color(theme.text)
                    } else {
                        button
                            .text_color(theme.text_muted)
                            .hover(|style| style.bg(theme.hover))
                    }
                })
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.set_search_all(all, cx);
                }))
                .child(label)
        };
        let close = div()
            .id("search-close")
            .size(px(24.))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded_md()
            .cursor_pointer()
            .hover(|style| style.bg(theme.hover))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.close_search(window, cx);
            }))
            .child(icon(icons::CROSS, theme.text_muted).size(px(14.)));
        let (before, after) = field::parts(&sheet.field, focused);
        let empty = sheet.field.text().is_empty();
        let field = div()
            .id("search-field")
            .flex_1()
            .min_w_0()
            .h(px(28.))
            .px_2()
            .flex()
            .items_center()
            .overflow_hidden()
            .bg(theme.background)
            .border_1()
            .border_color(if focused { theme.accent } else { theme.border })
            .rounded_md()
            .cursor_text()
            .on_mouse_down(MouseButton::Left, cx.listener(Self::search_mouse_down))
            // Leaves where the text starts, for the mouse.
            .child(field::measure(
                &sheet.spot,
                &sheet.field,
                if focused { CARET_WIDTH } else { 0. },
            ))
            .child(before)
            .children(focused.then(|| {
                div()
                    .flex_none()
                    .w(px(CARET_WIDTH))
                    .h(px(14.))
                    .bg(theme.text)
            }))
            .child(after)
            .children(empty.then(|| {
                div()
                    .flex_none()
                    .whitespace_nowrap()
                    .text_color(theme.text_muted)
                    .child(if sheet.all {
                        "Search every chat of this workspace…"
                    } else {
                        "Search this chat…"
                    })
            }))
            // Hears the mouse all over the window while it selects.
            .children(sheet.dragging.then(|| {
                field::follow_drag(
                    cx.entity(),
                    Self::search_drag_to,
                    Self::search_stop_dragging,
                )
            }));
        let header = div()
            .h(px(40.))
            .px_3()
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .child(field)
            .child(div().w(px(4.)).flex_none())
            .child(scope("This chat", false))
            .child(scope("All chats", true))
            .child(close);
        let count = sheet.rows().len();
        let note = if sheet.field.text().trim().is_empty() {
            None
        } else if sheet.searching && sheet.found.is_empty() {
            Some("Searching…".to_string())
        } else if count == 0 {
            Some("Nothing found.".to_string())
        } else {
            let places: usize = sheet.found.iter().map(|group| group.hits.len()).sum();
            Some(format!(
                "{places} place{} in {} chat{}",
                if places == 1 { "" } else { "s" },
                sheet.found.len(),
                if sheet.found.len() == 1 { "" } else { "s" },
            ))
        };
        let said = note.map(|note| {
            div()
                .px_3()
                .pb_1()
                .flex_none()
                .text_size(px(12.))
                .text_color(theme.text_muted)
                .child(SharedString::from(note))
        });
        // As tall as its rows, and less when the panel may not be: it
        // scrolls inside then.
        let list = (count > 0).then(|| {
            uniform_list(
                "search-rows",
                count,
                cx.processor(|this, range: Range<usize>, _, cx| this.render_search_rows(range, cx)),
            )
            .track_scroll(&sheet.scroll)
            .w_full()
            .h(px(SEARCH_ROW_HEIGHT * count as f32))
            .flex_shrink(1.)
            .min_h_0()
        });
        div()
            .flex_none()
            .max_h(relative(MOST_OF_THE_PANEL))
            .flex()
            .flex_col()
            .pb_1()
            .bg(theme.sidebar)
            .border_b_1()
            .border_color(theme.border)
            .text_size(px(13.))
            .text_color(theme.text)
            .track_focus(&focus)
            .key_context("ChatSearch")
            .on_key_down(cx.listener(|this, event, window, cx| {
                this.search_key_down(event, window, cx);
            }))
            .on_action(cx.listener(|this, _: &Paste, _, cx| this.paste_search(cx)))
            // What is selected in the field is its own to cut and copy;
            // with nothing there, Copy takes what is selected of the
            // conversation under it.
            .on_action(cx.listener(|this, _: &Cut, _, cx| {
                let cut = this
                    .search
                    .as_mut()
                    .is_some_and(|sheet| field::cut(&mut sheet.field, cx));
                if cut {
                    this.ask_search(cx);
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, _: &Copy, _, cx| this.copy_in_search(cx)))
            .on_action(cx.listener(|this, _: &SelectAll, _, cx| {
                if let Some(sheet) = &mut this.search {
                    sheet.field.select_all();
                    cx.notify();
                }
            }))
            // What would act on the message or the file beside it does
            // nothing here.
            .on_action(|_: &Undo, _, _| {})
            .on_action(|_: &Redo, _, _| {})
            .on_action(|_: &SendMessage, _, _| {})
            .on_action(|_: &StopAgent, _, _| {})
            .on_action(|_: &Find, _, _| {})
            .on_action(|_: &Replace, _, _| {})
            .on_action(|_: &FindNext, _, _| {})
            .on_action(|_: &FindPrevious, _, _| {})
            .on_action(|_: &GoToDefinition, _, _| {})
            .on_action(|_: &GoToImplementations, _, _| {})
            .on_action(|_: &GoToReferences, _, _| {})
            .on_action(|_: &CloseFile, _, _| {})
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| window.focus(&this.search_focus, cx)),
            )
            .child(header)
            .children(said)
            .children(list)
    }

    fn render_search_rows(
        &mut self,
        range: Range<usize>,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let theme = theme();
        let Some(sheet) = &self.search else {
            return Vec::new();
        };
        let rows = sheet.rows();
        let hits = sheet.hit_rows();
        let chosen = hits.get(sheet.chosen).copied();
        let now = chats::now();
        range
            .filter_map(|at| {
                let row = *rows.get(at)?;
                let base = div()
                    .id(("search-row", at))
                    .w_full()
                    .h(px(SEARCH_ROW_HEIGHT))
                    .px_3()
                    .flex()
                    .items_center()
                    .gap_2();
                Some(match row {
                    Row::Head(group) => {
                        let group = &sheet.found[group];
                        base.pt_2()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .child(group.title.clone()),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .text_size(px(11.))
                                    .text_color(theme.text_muted)
                                    .child(SharedString::from(if group.open.is_some() {
                                        "open".to_string()
                                    } else {
                                        chats::ago(group.updated, now)
                                    })),
                            )
                            .into_any_element()
                    }
                    Row::More(_) => base
                        .pl_6()
                        .text_size(px(12.))
                        .text_color(theme.text_muted)
                        .child("More in this chat…")
                        .into_any_element(),
                    Row::Hit(group_at, hit_at) => {
                        let hit = &sheet.found[group_at].hits[hit_at];
                        let is_chosen = chosen == Some(at);
                        let before = SharedString::from(hit.snippet[..hit.range.start].to_string());
                        let found = SharedString::from(hit.snippet[hit.range.clone()].to_string());
                        let after = SharedString::from(hit.snippet[hit.range.end..].to_string());
                        base.pl_6()
                            .cursor_pointer()
                            .text_size(px(12.))
                            .map(|row| {
                                if is_chosen {
                                    row.bg(theme.selected)
                                } else {
                                    row.hover(|style| style.bg(theme.hover))
                                }
                            })
                            // Once is enough; the second click of a double
                            // click goes to the same place again.
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.go_to_hit(group_at, hit_at, window, cx);
                            }))
                            .child(
                                div()
                                    .flex_none()
                                    .w(px(34.))
                                    .text_size(px(11.))
                                    .text_color(theme.text_muted)
                                    .child(if hit.mine { "You" } else { "AI" }),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .child(
                                        div()
                                            .flex_none()
                                            .text_color(theme.text_muted)
                                            .child(before),
                                    )
                                    .child(
                                        div()
                                            .flex_none()
                                            .font_weight(gpui::FontWeight::BOLD)
                                            .text_color(theme.accent)
                                            .child(found),
                                    )
                                    .child(
                                        div().flex_none().text_color(theme.text_muted).child(after),
                                    ),
                            )
                            .into_any_element()
                    }
                })
            })
            .collect()
    }
}

/// Where the words of `hit` are in what is drawn of its part, as a
/// selection: in what the user said, the text is drawn as it is; in an
/// answer, the marks of Markdown are not drawn, so the place is the one
/// of the same rank (`Hit::nth`) among those in the pieces drawn, or the
/// last of them if there are fewer. `None` if the words are not drawn
/// there at all (in the address of a link, say), or the part says
/// something else now.
fn selection_of(chat: &Chat, hit: &Hit, query: &str) -> Option<Selection> {
    let start = |piece: usize| Place {
        part: hit.part,
        piece,
        index: 0,
    };
    match chat.parts.get(hit.part)? {
        Part::Mine { text, .. } => text
            .get(hit.at.clone())
            .is_some()
            .then(|| Selection::of(start(0), hit.at.clone())),
        Part::Answer { .. } => {
            let needle = Needle::new(query.trim(), Options::default());
            let mut places = Vec::new();
            for (piece, drawn) in chat.pieces_of(hit.part).iter().enumerate() {
                let text = drawn.text.as_ref();
                for line in text.lines() {
                    let offset = line.as_ptr() as usize - text.as_ptr() as usize;
                    needle.each_in(line, |range| {
                        places.push((piece, offset + range.start..offset + range.end));
                        places.len() <= hit.nth
                    });
                    if places.len() > hit.nth {
                        break;
                    }
                }
                if places.len() > hit.nth {
                    break;
                }
            }
            let (piece, range) = places.get(hit.nth).or(places.last())?.clone();
            Some(Selection::of(start(piece), range))
        }
        _ => None,
    }
}
