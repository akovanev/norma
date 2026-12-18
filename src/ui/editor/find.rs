//! Finding text in the file being shown, and replacing it: a small bar
//! over the top right corner of the text, with the words to find, how many
//! there are, and when asked for a second row with what to put instead.

use std::ops::Range;

use gpui::{
    ClickEvent, Context, Div, FocusHandle, Hsla, KeyDownEvent, MouseButton, MouseDownEvent, Pixels,
    Stateful, Window, div, prelude::*, px,
};

use super::{Content, Editor, FileId, Pane, display::line_height, rows::row_top, shown_in};
use crate::{
    app::actions::{Copy, Cut, SelectAll},
    model::{
        buffer::{Position, Selection},
        find::{self, MAX_MATCHES, Match, Options},
        text_field::TextField,
    },
    ui::{
        field::{self, CARET_WIDTH, Spot},
        theme::theme,
    },
};

/// Height of each row of the find bar.
const ROW_HEIGHT: f32 = 34.;

/// What is being searched for, and where it was found.
pub(super) struct Find {
    /// The bar is showing.
    pub open: bool,
    /// Its second row, for replacing, is showing too.
    pub replacing: bool,
    pub field: TextField,
    /// What to put in place of what is found.
    pub replacement: TextField,
    pub options: Options,
    /// Keyboard focus of the field with what to find.
    pub focus: FocusHandle,
    /// Keyboard focus of the field with what to put instead.
    pub replace_focus: FocusHandle,
    /// Where the text of each field was painted, for the mouse.
    spot: Spot,
    replace_spot: Spot,
    /// The mouse is held since a press in a field, selecting: in the one
    /// with what to put instead if `true`.
    dragging: Option<bool>,
    /// Where the words are in the file being shown, in order.
    pub matches: Vec<Match>,
    /// What `matches` was worked out from: the file, its text at the time,
    /// and what was searched for.
    searched: Option<(FileId, u64, String, Options)>,
}

impl Find {
    pub fn new(focus: FocusHandle, replace_focus: FocusHandle) -> Self {
        Self {
            open: false,
            replacing: false,
            field: TextField::default(),
            replacement: TextField::default(),
            options: Options::default(),
            focus,
            replace_focus,
            spot: Spot::default(),
            replace_spot: Spot::default(),
            dragging: None,
            matches: Vec::new(),
            searched: None,
        }
    }

    /// One of the two fields, with where it was painted: the one with what
    /// to put instead if `replace`.
    fn field_mut(&mut self, replace: bool) -> (&mut TextField, &Spot) {
        if replace {
            (&mut self.replacement, &self.replace_spot)
        } else {
            (&mut self.field, &self.spot)
        }
    }

    /// The file that `matches` are places in, if anything was searched.
    pub fn searched_file(&self) -> Option<FileId> {
        self.searched.as_ref().map(|(file, ..)| *file)
    }

    /// How much of the top of the text the bar covers.
    fn height(&self) -> f32 {
        if self.replacing {
            ROW_HEIGHT * 2.
        } else {
            ROW_HEIGHT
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

    /// What is selected in the field with what to find, or if `replace` in
    /// the one with what to put instead; empty when nothing is.
    pub fn find_selected(&self, replace: bool) -> &str {
        if replace {
            self.find.replacement.selected_text()
        } else {
            self.find.field.selected_text()
        }
    }

    /// What to put in place of what is found.
    pub fn replacement(&self) -> &str {
        self.find.replacement.text()
    }

    /// Where in the window the byte `index` of the text of a field of the
    /// bar is drawn, once it has been. For tests, which click there.
    pub fn find_text_x(&self, replace: bool, index: usize) -> Option<f32> {
        if replace {
            self.find.replace_spot.x_of(index)
        } else {
            self.find.spot.x_of(index)
        }
    }

    /// How many places the words were found in; no more than
    /// [`MAX_MATCHES`] are counted.
    pub fn match_count(&mut self) -> usize {
        self.refresh_matches();
        self.find.matches.len()
    }

    /// Whether the row for replacing is showing.
    pub fn is_replacing(&self) -> bool {
        self.find.open && self.find.replacing
    }

    /// Whether the keyboard is in one of the fields of the find bar.
    pub(super) fn finding_has_keyboard(&self, window: &Window) -> bool {
        self.find.focus.is_focused(window) || self.find.replace_focus.is_focused(window)
    }

    /// Shows the find bar, without the row for replacing, and puts the
    /// keyboard in it. Selected text, if it is within one line, becomes
    /// what to search for.
    pub fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_find(false, window, cx);
    }

    /// Shows the find bar with its row for replacing.
    pub fn open_replace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_find(true, window, cx);
    }

    fn show_find(&mut self, replacing: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some((tab, file)) = self.shown() else {
            return;
        };
        if file.buffer().is_none() {
            return;
        }
        if tab.selection.start().line == tab.selection.end().line
            && let Some(selected) = self.selected_text()
        {
            self.find.field = TextField::new(&selected);
            // All of it is selected, so that typing takes its place.
            self.find.field.select_all();
        }
        self.find.open = true;
        self.find.replacing = replacing;
        window.focus(&self.find.focus, cx);
        cx.notify();
    }

    /// Hides the find bar and gives the keyboard back to the text.
    pub fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.find.open {
            return;
        }
        self.find.open = false;
        self.find.dragging = None;
        self.forget_matches();
        window.focus(&self.panes[self.active_pane].focus, cx);
        cx.notify();
    }

    /// Sets what to search for, as typing it in the bar does, and selects
    /// the first place it is found from the selection on.
    pub fn set_find_query(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.find.field = TextField::new(query);
        self.find_from_selection(window, cx);
    }

    /// Sets what to put in place of what is found, as typing it in the bar
    /// does.
    pub fn set_replacement(&mut self, text: &str, cx: &mut Context<Self>) {
        self.find.replacement = TextField::new(text);
        cx.notify();
    }

    /// Puts the replacement in place of the selected text if that is one
    /// of the places found, and selects the next place either way: so the
    /// first press shows what the second will replace.
    pub fn replace_next(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.refresh_matches();
        if let Some(index) = self.selected_match() {
            let found = self.find.matches[index - 1].clone();
            let with = self.find.replacement.text().to_string();
            // Each replacement is its own undo step.
            self.close_undo_group();
            self.edit(window, cx, |buffer, _| {
                buffer.replace(found.start(), found.end(), &with)
            });
            self.close_undo_group();
        }
        self.find_next(window, cx);
    }

    /// Puts the replacement in every place the words are, however many, as
    /// one undo step. Returns how many there were.
    pub fn replace_all(&mut self, window: &mut Window, cx: &mut Context<Self>) -> usize {
        let query = self.find.field.text();
        let with = self.find.replacement.text();
        let options = self.find.options;
        let Some((tab, file)) = shown_in(&mut self.panes, self.active_pane, &mut self.files) else {
            return 0;
        };
        let id = file.id;
        let Content::Text(buffer) = &mut file.content else {
            return 0;
        };
        if buffer.read_only().is_some() {
            return 0;
        }
        // All of them, not only as many as the bar counts.
        let places: Vec<(usize, Range<usize>)> =
            find::find_up_to(buffer, query, options, usize::MAX)
                .into_iter()
                .map(|found| (found.line, found.range))
                .collect();
        if places.is_empty() {
            return 0;
        }
        buffer.close_undo_group();
        let caret = buffer.replace_each(&places, with);
        tab.selection = Selection::caret(caret);
        self.forget_gesture();
        self.clamp_selections(id);
        self.reveal_caret(window, cx);
        self.schedule_auto_save(window, cx);
        cx.notify();
        places.len()
    }

    /// Selects the next place the words are, after the selection, going
    /// round from the end of the file to the start.
    pub fn find_next(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(from) = self.selection().map(|selection| selection.end()) else {
            return;
        };
        self.refresh_matches();
        let index = find::next_from(&self.find.matches, from);
        self.select_match(index, window, cx);
    }

    /// Selects the place the words are before the selection, going round
    /// from the start of the file to the end.
    pub fn find_previous(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(from) = self.selection().map(|selection| selection.start()) else {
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
        let Some(from) = self.selection().map(|selection| selection.start()) else {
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
        let Some((tab, file)) = shown_in(&mut self.panes, self.active_pane, &mut self.files) else {
            return;
        };
        let Content::Text(buffer) = &mut file.content else {
            return;
        };
        buffer.close_undo_group();
        tab.selection = found.selection();
        self.selecting = false;
        self.composing = None;
        self.goal = None;
        // A place that is out of view, or under the bar, is brought to the
        // middle, where the lines around it can be seen too.
        tab.rows.refresh(buffer, cx);
        let scroll = tab.scroll.0.borrow().base_handle.clone();
        let height = scroll.bounds().size.height;
        let mut offset = scroll.offset();
        let (row, _) = tab.rows.place_of(buffer, found.start(), window, cx);
        let top = row_top(row);
        let bar = px(self.find.height());
        let hidden = top < -offset.y + bar || top + px(line_height()) > -offset.y + height;
        if hidden && height > px(0.) {
            offset.y = (height / 2. - top).min(px(0.));
            scroll.set_offset(offset);
        }
        self.reveal_caret(window, cx);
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
            .panes
            .get(self.active_pane)
            .and_then(Pane::tab)
            .and_then(|tab| self.files.iter().find(|file| file.id == tab.file))
            .and_then(|file| Some((file.id, file.buffer()?)));
        let Some((id, buffer)) = shown else {
            find.matches.clear();
            find.searched = None;
            return;
        };
        let up_to_date = find
            .searched
            .as_ref()
            .is_some_and(|(file, revision, text, options)| {
                *file == id
                    && *revision == buffer.revision()
                    && text == query
                    && *options == find.options
            });
        if up_to_date {
            return;
        }
        find.matches = find::find_all(buffer, query, find.options);
        find.searched = Some((id, buffer.revision(), query.to_string(), find.options));
    }

    /// Which of the matches is the selected text, counting from 1, if one
    /// is.
    fn selected_match(&self) -> Option<usize> {
        let selection = self.selection()?;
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

    /// A key pressed in one of the fields of the bar: the one with what to
    /// put instead if `replace`, else the one with what to find.
    fn field_key_down(
        &mut self,
        replace: bool,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let keystroke = &event.keystroke;
        let modifiers = keystroke.modifiers;
        // Ctrl+Alt is how some keyboards type characters; plain Ctrl or the
        // platform key means a shortcut.
        let is_shortcut = modifiers.platform || (modifiers.control && !modifiers.alt);
        let field = if replace {
            &mut self.find.replacement
        } else {
            &mut self.find.field
        };
        // Whether what the field holds was changed.
        let mut changed = false;
        match keystroke.key.as_str() {
            "enter" if replace && is_shortcut => {
                self.replace_all(window, cx);
            }
            "enter" if replace => self.replace_next(window, cx),
            "enter" if modifiers.shift => self.find_previous(window, cx),
            "enter" => self.find_next(window, cx),
            "escape" => self.close_find(window, cx),
            // Moving the caret or the selection changes nothing found.
            key if field::move_key(field, key, modifiers.shift) => {}
            // Tab goes from one field to the other.
            "tab" if self.find.replacing => {
                let other = if replace {
                    &self.find.focus
                } else {
                    &self.find.replace_focus
                };
                window.focus(other, cx);
            }
            "tab" => return,
            "backspace" => {
                field.backspace();
                changed = true;
            }
            "delete" => {
                field.delete();
                changed = true;
            }
            _ => match &keystroke.key_char {
                Some(typed) if !is_shortcut => {
                    field.insert(typed);
                    changed = true;
                }
                _ => return,
            },
        }
        if changed && !replace {
            self.find_from_selection(window, cx);
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// A press in one of the fields: the keyboard goes to it and the caret
    /// where the press was; twice selects a word, three times everything.
    /// It is not a press on the text under the bar.
    fn field_mouse_down(
        &mut self,
        replace: bool,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let focus = if replace {
            &self.find.replace_focus
        } else {
            &self.find.focus
        };
        window.focus(focus, cx);
        let (field, spot) = self.find.field_mut(replace);
        let dragging = field::press(field, spot, event);
        self.find.dragging = dragging.then_some(replace);
        cx.stop_propagation();
        cx.notify();
    }

    /// The mouse moved with the button held since a press in a field.
    fn field_drag_to(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let Some(replace) = self.find.dragging else {
            return;
        };
        let (field, spot) = self.find.field_mut(replace);
        field::drag_to(field, spot, x);
        cx.notify();
    }

    fn field_stop_dragging(&mut self, cx: &mut Context<Self>) {
        self.find.dragging = None;
        cx.notify();
    }

    /// Cuts what is selected in one of the fields.
    fn cut_in_field(&mut self, replace: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (field, _) = self.find.field_mut(replace);
        if field::cut(field, cx) && !replace {
            self.find_from_selection(window, cx);
        }
        cx.notify();
    }

    /// Types what is on the clipboard, up to its first line break, into
    /// the field of the find bar that has the keyboard, in place of what
    /// is selected there.
    pub(super) fn paste_into_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            return;
        };
        let line = text.lines().next().unwrap_or_default();
        if self.find.replace_focus.is_focused(window) {
            self.find.replacement.insert(line);
            cx.notify();
        } else {
            self.find.field.insert(line);
            self.find_from_selection(window, cx);
        }
    }

    /// One of the two fields of the bar.
    fn render_field(
        &self,
        replace: bool,
        border: Hsla,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = theme();
        let (id, field, focus, hint) = if replace {
            (
                "replace-input",
                &self.find.replacement,
                &self.find.replace_focus,
                "Replace",
            )
        } else {
            ("find-input", &self.find.field, &self.find.focus, "Find")
        };
        let focused = focus.is_focused(window);
        let (before, after) = field::parts(field, focused);
        let empty = field.text().is_empty();
        let spot = if replace {
            &self.find.replace_spot
        } else {
            &self.find.spot
        };
        div()
            .id(id)
            .track_focus(focus)
            .key_context("FindInput")
            .on_key_down(cx.listener(move |this, event, window, cx| {
                this.field_key_down(replace, event, window, cx)
            }))
            // What is selected is the field's own to cut and copy.
            .on_action(
                cx.listener(move |this, _: &Cut, window, cx| {
                    this.cut_in_field(replace, window, cx)
                }),
            )
            .on_action(cx.listener(move |this, _: &Copy, _, cx| {
                let (field, _) = this.find.field_mut(replace);
                field::copy(field, cx);
            }))
            .on_action(cx.listener(move |this, _: &SelectAll, _, cx| {
                this.find.field_mut(replace).0.select_all();
                cx.notify();
            }))
            // A click puts the keyboard and the caret in this field, not
            // in the text under the bar.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event, window, cx| {
                    this.field_mouse_down(replace, event, window, cx)
                }),
            )
            .w(px(180.))
            .h(px(24.))
            .px_1()
            .flex()
            .items_center()
            .overflow_hidden()
            .bg(theme.background)
            .border_1()
            .border_color(if focused { theme.accent } else { border })
            .rounded_sm()
            .cursor_text()
            // Leaves where the text starts, for the mouse.
            .child(field::measure(spot, field, CARET_WIDTH))
            .child(before)
            .child(
                div()
                    .flex_none()
                    .w(px(CARET_WIDTH))
                    .h(px(14.))
                    .when(focused, |caret| caret.bg(theme.text)),
            )
            .child(after)
            // Says what the field is for while there is nothing in it.
            .when(empty, |field| {
                field.child(div().flex_none().text_color(theme.text_muted).child(hint))
            })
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
        // A button that is `on` is lit, and stays lit under the mouse, so
        // that it shows what a click did.
        let toggle = |id: &'static str, label: &'static str, on: bool| {
            let hovered = if on { theme.accent } else { theme.hover };
            div()
                .id(id)
                .min_w(px(22.))
                .h(px(22.))
                // One letter or sign fits as it is; a word gets some room.
                .when(label.chars().count() > 2, |button| button.px_1p5())
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded_sm()
                .cursor_pointer()
                .when(on, |button| {
                    button.bg(theme.accent).text_color(theme.on_accent)
                })
                .hover(|style| style.bg(hovered))
                .child(label)
        };
        let button = |id: &'static str, label: &'static str| toggle(id, label, false);
        let row = || div().h(px(ROW_HEIGHT)).flex().items_center().gap_1();
        let find_border = if nothing_found {
            theme.warning
        } else {
            theme.border
        };

        let find_row = row()
            .child(self.render_field(false, find_border, window, cx))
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
                toggle("find-case", "Aa", self.find.options.case_sensitive).on_click(cx.listener(
                    |this, _: &ClickEvent, window, cx| this.toggle_find_case(window, cx),
                )),
            )
            .child(
                toggle("find-word", "W", self.find.options.whole_word).on_click(cx.listener(
                    |this, _: &ClickEvent, window, cx| this.toggle_find_whole_word(window, cx),
                )),
            )
            .child(button("find-previous", "↑").on_click(
                cx.listener(|this, _: &ClickEvent, window, cx| this.find_previous(window, cx)),
            ))
            .child(button("find-next", "↓").on_click(
                cx.listener(|this, _: &ClickEvent, window, cx| this.find_next(window, cx)),
            ))
            .child(button("find-close", "×").on_click(
                cx.listener(|this, _: &ClickEvent, window, cx| this.close_find(window, cx)),
            ));
        let replace_row = self.find.replacing.then(|| {
            row()
                .child(self.render_field(true, theme.border, window, cx))
                .child(button("replace-one", "Replace").on_click(
                    cx.listener(|this, _: &ClickEvent, window, cx| this.replace_next(window, cx)),
                ))
                .child(button("replace-all", "All").on_click(cx.listener(
                    |this, _: &ClickEvent, window, cx| {
                        this.replace_all(window, cx);
                    },
                )))
        });

        div()
            .id("find-bar")
            .absolute()
            .top_0()
            .right(px(20.))
            .px_2()
            .flex()
            .flex_col()
            .bg(theme.sidebar)
            .border_1()
            .border_color(theme.border)
            .rounded_b_sm()
            .cursor_default()
            .occlude()
            // A click on the bar is not a click on the text under it, and
            // leaves the keyboard in the bar.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    if !this.finding_has_keyboard(window) {
                        window.focus(&this.find.focus, cx);
                    }
                    cx.stop_propagation();
                }),
            )
            .child(find_row)
            .children(replace_row)
            // Hears the mouse all over the window while it selects in a
            // field.
            .children(self.find.dragging.is_some().then(|| {
                field::follow_drag(cx.entity(), Self::field_drag_to, Self::field_stop_dragging)
            }))
    }

    /// Switches between telling capitals from small letters and not.
    pub fn toggle_find_case(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find.options.case_sensitive = !self.find.options.case_sensitive;
        self.find_from_selection(window, cx);
    }

    /// Switches between finding the words anywhere and only where they are
    /// not part of a longer word.
    pub fn toggle_find_whole_word(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find.options.whole_word = !self.find.options.whole_word;
        self.find_from_selection(window, cx);
    }
}
