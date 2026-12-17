//! Finding text in the file being shown: a small bar over the top right
//! corner of the text, with the words to find and how many there are.

use gpui::{
    ClickEvent, Context, Div, FocusHandle, KeyDownEvent, MouseButton, SharedString, Stateful,
    Window, div, prelude::*, px,
};

use super::{Content, Editor, FileId, display::LINE_HEIGHT};

/// Height of the find bar.
const BAR_HEIGHT: f32 = 34.;
use crate::{
    model::{
        buffer::Position,
        find::{self, MAX_MATCHES, Match},
        text_field::TextField,
    },
    ui::theme::theme,
};

/// What is being searched for, and where it was found.
pub(super) struct Find {
    /// The bar is showing.
    pub open: bool,
    pub field: TextField,
    pub case_sensitive: bool,
    /// Keyboard focus of the field in the bar.
    pub focus: FocusHandle,
    /// Where the words are in the file being shown, in order.
    pub matches: Vec<Match>,
    /// What `matches` was worked out from: the file, its text at the time,
    /// and what was searched for.
    searched: Option<(FileId, u64, String, bool)>,
}

impl Find {
    pub fn new(focus: FocusHandle) -> Self {
        Self {
            open: false,
            field: TextField::default(),
            case_sensitive: false,
            focus,
            matches: Vec::new(),
            searched: None,
        }
    }
}

impl Editor {
    /// Whether the find bar is showing.
    pub fn is_finding(&self) -> bool {
        self.find.open
    }

    /// What is being searched for.
    pub fn find_query(&self) -> &str {
        self.find.field.text()
    }

    /// How many places the words were found in; no more than
    /// [`MAX_MATCHES`] are counted.
    pub fn match_count(&mut self) -> usize {
        self.refresh_matches();
        self.find.matches.len()
    }

    /// Shows the find bar and puts the keyboard in it. Selected text, if it
    /// is within one line, becomes what to search for.
    pub fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(file) = self.file() else {
            return;
        };
        if file.buffer().is_none() {
            return;
        }
        if file.selection.start().line == file.selection.end().line
            && let Some(selected) = file.selected_text()
        {
            self.find.field = TextField::new(&selected);
        }
        self.find.open = true;
        window.focus(&self.find.focus, cx);
        cx.notify();
    }

    /// Hides the find bar and gives the keyboard back to the text.
    pub fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.find.open {
            return;
        }
        self.find.open = false;
        self.forget_matches();
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Sets what to search for, as typing it in the bar does, and selects
    /// the first place it is found from the selection on.
    pub fn set_find_query(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.find.field = TextField::new(query);
        self.find_from_selection(window, cx);
    }

    /// Selects the next place the words are, after the selection, going
    /// round from the end of the file to the start.
    pub fn find_next(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(from) = self.file().map(|file| file.selection.end()) else {
            return;
        };
        self.refresh_matches();
        let index = find::next_from(&self.find.matches, from);
        self.select_match(index, window, cx);
    }

    /// Selects the place the words are before the selection, going round
    /// from the start of the file to the end.
    pub fn find_previous(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(from) = self.file().map(|file| file.selection.start()) else {
            return;
        };
        self.refresh_matches();
        let index = find::previous_from(&self.find.matches, from);
        self.select_match(index, window, cx);
    }

    /// Selects the first place the words are from the start of the
    /// selection on, so that the selection stays put while more of what it
    /// starts with is typed.
    fn find_from_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(from) = self.file().map(|file| file.selection.start()) else {
            return;
        };
        self.refresh_matches();
        let index = find::next_from(&self.find.matches, from);
        self.select_match(index, window, cx);
    }

    fn select_match(&mut self, index: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        let Some(found) = index.map(|index| self.find.matches[index].clone()) else {
            return;
        };
        let Some(file) = self.files.get_mut(self.active) else {
            return;
        };
        let Content::Text(buffer) = &mut file.content else {
            return;
        };
        buffer.close_undo_group();
        file.selection = found.selection();
        self.selecting = false;
        self.composing = None;
        self.goal_column = None;
        // A place that is out of view, or under the bar, is brought to the
        // middle, where the lines around it can be seen too.
        let scroll = file.scroll.0.borrow().base_handle.clone();
        let height = scroll.bounds().size.height;
        let mut offset = scroll.offset();
        let top = px(LINE_HEIGHT) * found.line as f32;
        let hidden = top < -offset.y + px(BAR_HEIGHT) || top + px(LINE_HEIGHT) > -offset.y + height;
        if hidden && height > px(0.) {
            offset.y = (height / 2. - top).min(px(0.));
            scroll.set_offset(offset);
        }
        self.reveal_caret(window);
    }

    /// Drops what was found; it is searched for again when next needed.
    pub(super) fn forget_matches(&mut self) {
        self.find.matches.clear();
        self.find.searched = None;
    }

    /// Searches the file being shown again if it, its text or what is
    /// searched for is not what was searched last.
    pub(super) fn refresh_matches(&mut self) {
        let find = &mut self.find;
        let query = find.field.text();
        let shown = self
            .files
            .get(self.active)
            .and_then(|file| Some((file.id, file.buffer()?)));
        let Some((id, buffer)) = shown else {
            find.matches.clear();
            find.searched = None;
            return;
        };
        let up_to_date = find
            .searched
            .as_ref()
            .is_some_and(|(file, revision, text, case)| {
                *file == id
                    && *revision == buffer.revision()
                    && text == query
                    && *case == find.case_sensitive
            });
        if up_to_date {
            return;
        }
        find.matches = find::find_all(buffer, query, find.case_sensitive);
        find.searched = Some((
            id,
            buffer.revision(),
            query.to_string(),
            find.case_sensitive,
        ));
    }

    /// Which of the matches is the selected text, counting from 1, if one
    /// is.
    fn selected_match(&self) -> Option<usize> {
        let selection = self.file()?.selection;
        let start: Position = selection.start();
        let index = self
            .find
            .matches
            .partition_point(|found| found.start() < start);
        let found = self.find.matches.get(index)?;
        (found.start() == start && found.end() == selection.end()).then_some(index + 1)
    }

    /// What the bar says about how many places were found. For tests too.
    pub fn find_summary(&mut self) -> String {
        self.refresh_matches();
        let count = self.find.matches.len();
        let total = if count == MAX_MATCHES {
            format!("{count}+")
        } else {
            count.to_string()
        };
        if self.find.field.text().is_empty() {
            String::new()
        } else if count == 0 {
            "No results".to_string()
        } else {
            match self.selected_match() {
                Some(index) => format!("{index} of {total}"),
                None => format!("{total} found"),
            }
        }
    }

    fn find_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let modifiers = keystroke.modifiers;
        // Ctrl+Alt is how some keyboards type characters; plain Ctrl or the
        // platform key means a shortcut.
        let is_shortcut = modifiers.platform || (modifiers.control && !modifiers.alt);
        let field = &mut self.find.field;
        match keystroke.key.as_str() {
            "enter" if modifiers.shift => self.find_previous(window, cx),
            "enter" => self.find_next(window, cx),
            "escape" => self.close_find(window, cx),
            "left" => field.move_left(),
            "right" => field.move_right(),
            "home" => field.move_to_start(),
            "end" => field.move_to_end(),
            "tab" => return,
            "backspace" => {
                field.backspace();
                self.find_from_selection(window, cx);
            }
            "delete" => {
                field.delete();
                self.find_from_selection(window, cx);
            }
            _ => match &keystroke.key_char {
                Some(typed) if !is_shortcut => {
                    field.insert(typed);
                    self.find_from_selection(window, cx);
                }
                _ => return,
            },
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// Types what is on the clipboard, up to its first line break, into the
    /// find bar.
    pub(super) fn paste_into_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            return;
        };
        let line = text.lines().next().unwrap_or_default();
        self.find.field.insert(line);
        self.find_from_selection(window, cx);
    }

    /// The find bar, to lay over the top right corner of the text.
    pub(super) fn render_find(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = theme();
        let summary = self.find_summary();
        let nothing_found = self.find.matches.is_empty() && !self.find.field.text().is_empty();
        let focused = self.find.focus.is_focused(window);
        let (before, after) = self.find.field.around_caret();
        let button = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .w(px(22.))
                .h(px(22.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded_sm()
                .cursor_pointer()
                .hover(|style| style.bg(theme.hover))
                .child(label)
        };
        div()
            .id("find-bar")
            .absolute()
            .top_0()
            .right(px(20.))
            .h(px(BAR_HEIGHT))
            .px_2()
            .flex()
            .items_center()
            .gap_1()
            .bg(theme.sidebar)
            .border_1()
            .border_color(theme.border)
            .rounded_b_sm()
            .cursor_default()
            .occlude()
            // A click on the bar is not a click on the text under it.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    window.focus(&this.find.focus, cx);
                    cx.stop_propagation();
                }),
            )
            .child(
                div()
                    .id("find-input")
                    .track_focus(&self.find.focus)
                    .key_context("FindInput")
                    .on_key_down(cx.listener(Self::find_key_down))
                    .w(px(180.))
                    .h(px(24.))
                    .px_1()
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .bg(theme.background)
                    .border_1()
                    .border_color(if nothing_found {
                        theme.warning
                    } else if focused {
                        theme.accent
                    } else {
                        theme.border
                    })
                    .rounded_sm()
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
                    ),
            )
            .child(
                div()
                    .w(px(76.))
                    .flex_none()
                    .px_1()
                    .text_size(px(11.))
                    .text_color(theme.text_muted)
                    .whitespace_nowrap()
                    .child(summary),
            )
            .child(
                button("find-case", "Aa")
                    .when(self.find.case_sensitive, |button| {
                        button.bg(theme.accent).text_color(gpui::white())
                    })
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.toggle_find_case(window, cx)
                    })),
            )
            .child(button("find-previous", "↑").on_click(
                cx.listener(|this, _: &ClickEvent, window, cx| this.find_previous(window, cx)),
            ))
            .child(button("find-next", "↓").on_click(
                cx.listener(|this, _: &ClickEvent, window, cx| this.find_next(window, cx)),
            ))
            .child(button("find-close", "×").on_click(
                cx.listener(|this, _: &ClickEvent, window, cx| this.close_find(window, cx)),
            ))
    }

    /// Switches between telling capitals from small letters and not.
    pub fn toggle_find_case(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find.case_sensitive = !self.find.case_sensitive;
        self.find_from_selection(window, cx);
    }
}
