//! Searching what was said: a sheet over the assistant, in place of the
//! conversation and the message, as the MCP servers' is. A field, and a
//! switch between the conversation shown (This chat, Find in Chat,
//! Cmd/Ctrl+F in the assistant) and every one kept for the workspace
//! (All chats, Search All Chats…); under them each conversation found,
//! with the lines the words are in. A click on one (or Enter, Up and
//! Down choosing) shows its conversation, opened again if it was not
//! open, scrolled to the part the words are in.
//!
//! What is open is searched as it is now; what is kept, on a background
//! thread, read from disk at each question (`model::chat_search`), the
//! newest question winning. What was asked and answered is looked
//! through, not tools or notes.

use std::ops::Range;

use gpui::{
    AnyElement, ClickEvent, Context, Div, FocusHandle, KeyDownEvent, ListOffset, MouseButton,
    ScrollStrategy, SharedString, Task, UniformListScrollHandle, Window, div, prelude::*, px,
    uniform_list,
};

use super::{AssistantPanel, ChatId, Part};
use crate::{
    app::actions::{
        CloseFile, Copy, Cut, Find, FindNext, FindPrevious, GoToDefinition, GoToImplementations,
        GoToReferences, Paste, Redo, Replace, SelectAll, SendMessage, StopAgent, Undo,
    },
    model::{
        chat_search::{self, Hit},
        chats,
        text_field::TextField,
    },
    ui::{
        icons::{self, icon},
        theme::theme,
    },
};

/// How tall each row of what was found is.
pub const SEARCH_ROW_HEIGHT: f32 = 30.;

/// The sheet, while it is open.
pub(super) struct SearchSheet {
    /// The conversation shown when it opened: This chat's.
    chat: ChatId,
    all: bool,
    field: TextField,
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

    /// Puts the sheet away once the conversation it was opened over has
    /// gone, or something else was opened.
    pub(super) fn drop_stale_search(&mut self) {
        if let Some(sheet) = &self.search
            && self.index_of(sheet.chat).is_none()
        {
            self.search = None;
        }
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

    /// Asks what the field says, of the conversation the sheet was opened
    /// over or of all of them: the open ones as they are now, here; the
    /// kept ones on a background thread.
    fn ask_search(&mut self, cx: &mut Context<Self>) {
        let Some(sheet) = &mut self.search else {
            return;
        };
        sheet.asked += 1;
        let asked = sheet.asked;
        let query = sheet.field.text().trim().to_string();
        let all = sheet.all;
        let this_chat = sheet.chat;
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

    /// Shows the conversation of `group` (opened again if it is not
    /// open), scrolled to `part`, and puts the sheet away.
    fn go_to_hit(
        &mut self,
        group: usize,
        part: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(group) = self
            .search
            .as_ref()
            .and_then(|sheet| sheet.found.get(group).cloned())
        else {
            return;
        };
        self.close_search(window, cx);
        match group.open.and_then(|id| self.index_of(id)) {
            Some(index) => {
                self.show(index, window, cx);
                self.reveal_part(index, part);
            }
            None => {
                self.pending_reveal = Some((group.saved.clone(), part));
                self.open_saved(&group.saved, window, cx);
            }
        }
        cx.notify();
    }

    /// Scrolls the conversation at `index` to its part `part`.
    fn reveal_part(&mut self, index: usize, part: usize) {
        let chat = &mut self.chats[index];
        if part < chat.parts.len() {
            chat.list.pause_following_tail();
            chat.list.scroll_to(ListOffset {
                item_ix: part,
                offset_in_item: px(0.),
            });
        }
    }

    /// As the panel is drawn: a conversation opened again for a place
    /// found is scrolled to it once it is shown.
    pub(super) fn apply_pending_reveal(&mut self) {
        let Some((saved, part)) = self.pending_reveal.clone() else {
            return;
        };
        if let Some(index) = self
            .chats
            .iter()
            .position(|chat| chat.saved_id == saved)
            .filter(|index| *index == self.active)
        {
            self.pending_reveal = None;
            self.reveal_part(index, part);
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
                    let part = sheet.found[group].hits[hit].part;
                    cx.stop_propagation();
                    self.go_to_hit(group, part, window, cx);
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
            "left" => sheet.field.move_left(),
            "right" => sheet.field.move_right(),
            "home" => sheet.field.move_to_start(),
            "end" => sheet.field.move_to_end(),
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
        let header = div()
            .h(px(40.))
            .px_3()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(15.))
                    .font_weight(gpui::FontWeight::BOLD)
                    .child("Search chats"),
            )
            .child(scope("This chat", false))
            .child(scope("All chats", true))
            .child(
                div()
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
                    .child(icon(icons::CROSS, theme.text_muted).size(px(14.))),
            );
        let (before, after) = sheet.field.around_caret();
        let empty = sheet.field.text().is_empty();
        let field =
            div()
                .id("search-field")
                .mx_3()
                .h(px(30.))
                .px_2()
                .flex()
                .flex_none()
                .items_center()
                .overflow_hidden()
                .bg(theme.background)
                .border_1()
                .border_color(if focused { theme.accent } else { theme.border })
                .rounded_md()
                .cursor_text()
                .child(
                    div()
                        .flex_none()
                        .whitespace_nowrap()
                        .child(SharedString::from(before.to_string())),
                )
                .child(
                    div()
                        .flex_none()
                        .w(px(1.))
                        .h(px(14.))
                        .when(focused, |caret| caret.bg(theme.text)),
                )
                .child(
                    div()
                        .flex_none()
                        .whitespace_nowrap()
                        .child(SharedString::from(after.to_string())),
                )
                .when(empty, |field| {
                    field.child(div().flex_none().text_color(theme.text_muted).child(
                        if sheet.all {
                            "Search every chat of this workspace…"
                        } else {
                            "Search this chat…"
                        },
                    ))
                });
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
                .pt_2()
                .flex_none()
                .text_size(px(12.))
                .text_color(theme.text_muted)
                .child(SharedString::from(note))
        });
        let list = uniform_list(
            "search-rows",
            count,
            cx.processor(|this, range: Range<usize>, _, cx| this.render_search_rows(range, cx)),
        )
        .track_scroll(&sheet.scroll)
        .flex_1()
        .min_h_0()
        .mt_2();
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .pb_2()
            .text_size(px(13.))
            .text_color(theme.text)
            .track_focus(&focus)
            .key_context("ChatSearch")
            .on_key_down(cx.listener(|this, event, window, cx| {
                this.search_key_down(event, window, cx);
            }))
            .on_action(cx.listener(|this, _: &Paste, _, cx| this.paste_search(cx)))
            // What would act on the message or the file beside it does
            // nothing here.
            .on_action(|_: &Undo, _, _| {})
            .on_action(|_: &Redo, _, _| {})
            .on_action(|_: &Cut, _, _| {})
            .on_action(|_: &Copy, _, _| {})
            .on_action(|_: &SelectAll, _, _| {})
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
            .child(field)
            .children(said)
            .child(list)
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
                        let part = hit.part;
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
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.go_to_hit(group_at, part, window, cx);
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
