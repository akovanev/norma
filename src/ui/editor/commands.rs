//! What the keyboard, mouse and menus do to the text: moving the caret,
//! selecting, editing, the clipboard, undo and redo.

use gpui::{
    App, ClipboardItem, Context, DispatchPhase, Div, Entity, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, Window, prelude::*, px,
};

use super::{
    Content, Editor, Goal, OpenFile, PaneId, Tab,
    display::{char_width, gutter_width, line_height},
    folding::fold_mark_at,
    rows::{Rows, row_top},
    shown_in,
};
use crate::{
    app::actions::*,
    model::buffer::{Buffer, Position, Selection},
};

/// What a double click (a word) or a triple click (a line) selected, for
/// a drag that goes on from it to take whole words or lines.
#[derive(Clone, Copy)]
pub(super) struct Whole {
    lines: bool,
    start: Position,
    end: Position,
}

impl Whole {
    /// The word or line at `position` in `buffer`, which `rows` shows.
    fn at(lines: bool, rows: &Rows, buffer: &Buffer, position: Position) -> Self {
        if !lines {
            let (start, end) = buffer.word_at(position);
            return Self { lines, start, end };
        }
        let (start, mut end) = buffer.line_at(position.line);
        // A line takes what is folded away under it, up to the next line
        // in view: the caret is never left in a line that is folded away.
        if end.line != start.line {
            end = match rows.in_view_near(end.line, true) {
                Some(next) => Position::new(next, 0),
                None => buffer.line_end(start.line),
            };
        }
        Self { lines, start, end }
    }

    /// The selection from this one to the word or line at `position`,
    /// which keeps this one whole whichever way the mouse went.
    fn extended_to(self, rows: &Rows, buffer: &Buffer, position: Position) -> Selection {
        let there = Self::at(self.lines, rows, buffer, position);
        if there.start < self.start {
            Selection {
                anchor: self.end,
                head: there.start,
            }
        } else {
            Selection {
                anchor: self.start,
                head: there.end.max(self.end),
            }
        }
    }
}

/// A way of moving the caret.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Motion {
    Left,
    Right,
    WordLeft,
    WordRight,
    LineStart,
    LineEnd,
    Start,
    End,
    Up,
    Down,
    PageUp,
    PageDown,
}

impl Editor {
    /// Makes `area`, the text of the pane `pane`, respond to the mouse and
    /// to the editor's key bindings. The keys reach it only while it has
    /// the keyboard, which makes its pane the active one.
    pub(super) fn handle_commands(&self, pane: PaneId, area: Div, cx: &mut Context<Self>) -> Div {
        let mut area = area
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event, window, cx| {
                    this.start_selecting(pane, event, window, cx)
                }),
            )
            // The right button opens the menu of the text (`chat.rs`).
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event, window, cx| {
                    cx.stop_propagation();
                    this.open_text_menu(pane, event, window, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &Backspace, window, cx| this.backspace(window, cx)))
            .on_action(cx.listener(|this, _: &Delete, window, cx| this.delete(window, cx)))
            .on_action(cx.listener(|this, _: &DeleteWordLeft, window, cx| {
                this.edit(window, cx, Buffer::delete_word_left)
            }))
            .on_action(cx.listener(|this, _: &DeleteWordRight, window, cx| {
                this.edit(window, cx, Buffer::delete_word_right)
            }))
            .on_action(cx.listener(|this, _: &Newline, window, cx| this.newline(window, cx)))
            .on_action(cx.listener(|this, _: &Indent, window, cx| this.indent(window, cx)))
            .on_action(cx.listener(|this, _: &Outdent, window, cx| this.outdent(window, cx)));

        // Each motion has an action that moves the caret and one that
        // extends the selection.
        macro_rules! motions {
            ($($move:ident, $select:ident => $motion:ident;)*) => {$(
                area = area
                    .on_action(cx.listener(|this, _: &$move, window, cx| {
                        this.move_caret(Motion::$motion, false, window, cx)
                    }))
                    .on_action(cx.listener(|this, _: &$select, window, cx| {
                        this.move_caret(Motion::$motion, true, window, cx)
                    }));
            )*};
        }
        motions! {
            MoveLeft, SelectLeft => Left;
            MoveRight, SelectRight => Right;
            MoveWordLeft, SelectWordLeft => WordLeft;
            MoveWordRight, SelectWordRight => WordRight;
            MoveToLineStart, SelectToLineStart => LineStart;
            MoveToLineEnd, SelectToLineEnd => LineEnd;
            MoveToStart, SelectToStart => Start;
            MoveToEnd, SelectToEnd => End;
            MoveUp, SelectUp => Up;
            MoveDown, SelectDown => Down;
            PageUp, SelectPageUp => PageUp;
            PageDown, SelectPageDown => PageDown;
        }
        area
    }

    // ---- Moving and selecting ----

    fn move_caret(
        &mut self,
        motion: Motion,
        extend: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((tab, file)) = shown_in(&mut self.panes, self.active_pane, &mut self.files) else {
            return;
        };
        let Content::Text(buffer) = &mut file.content else {
            return;
        };
        tab.rows.refresh(buffer, cx);
        let selection = tab.selection;
        let head = selection.head;
        let page = {
            let height = tab.scroll.0.borrow().base_handle.bounds().size.height;
            ((height / px(line_height())) as isize - 1).max(1)
        };
        let rows_down = match motion {
            Motion::Up => Some(-1),
            Motion::Down => Some(1),
            Motion::PageUp => Some(-page),
            Motion::PageDown => Some(page),
            _ => None,
        };

        let target = match (motion, rows_down) {
            // Up and down keep to the place across the row they started
            // from, even over rows too short to reach it. Through wrapped
            // lines they go a row at a time, as the text is seen, and over
            // what is folded away.
            (_, Some(rows_down)) if tab.rows.differ_from_lines() => {
                let (row, x) = tab.rows.place_of(buffer, head, window, cx);
                let x = match self.goal {
                    Some(Goal::X(x)) => x,
                    _ => x,
                };
                self.goal = Some(Goal::X(x));
                let last = tab.rows.count(buffer).saturating_sub(1);
                let to = row as isize + rows_down;
                if to < 0 && row == 0 {
                    Position::default()
                } else if to > last as isize && row == last {
                    buffer.end()
                } else {
                    let to = to.clamp(0, last as isize) as usize;
                    tab.rows.position_at(buffer, to, x, window, cx)
                }
            }
            (_, Some(lines_down)) => {
                let column = match self.goal {
                    Some(Goal::Column(column)) => column,
                    _ => buffer.column(head),
                };
                self.goal = Some(Goal::Column(column));
                buffer.vertically(head, lines_down, column)
            }
            // With text selected, left and right go to that end of it.
            (Motion::Left, _) if !extend && !selection.is_empty() => selection.start(),
            (Motion::Right, _) if !extend && !selection.is_empty() => selection.end(),
            (Motion::Left, _) => buffer.left(head),
            (Motion::Right, _) => buffer.right(head),
            (Motion::WordLeft, _) => buffer.word_left(head),
            (Motion::WordRight, _) => buffer.word_right(head),
            // With a line wrapped onto several rows, Home and End go to the
            // ends of the row the caret is on, and from there to the ends
            // of the line.
            (Motion::LineStart, _) => match tab.rows.row_ends(buffer, head, cx) {
                Some((start, _)) if start != head => start,
                _ => buffer.line_start(head.line),
            },
            (Motion::LineEnd, _) => match tab.rows.row_ends(buffer, head, cx) {
                Some((_, end)) if end != head => end,
                _ => buffer.line_end(head.line),
            },
            (Motion::Start, _) => Position::default(),
            (Motion::End, _) => buffer.end(),
            (Motion::Up | Motion::Down | Motion::PageUp | Motion::PageDown, None) => head,
        };
        if rows_down.is_none() {
            self.goal = None;
        }
        // The caret goes past what is folded away, not into it: on to the
        // line after, or back to the end of the line it is under.
        let forward = target > head;
        let target = match tab.rows.in_view_near(target.line, forward) {
            Some(line) if line == target.line => target,
            Some(line) if forward => Position::new(line, 0),
            Some(line) => buffer.line_end(line),
            None => match tab.rows.in_view_near(target.line, false) {
                Some(line) => buffer.line_end(line),
                None => head,
            },
        };
        buffer.close_undo_group();
        tab.selection = if extend {
            Selection {
                anchor: selection.anchor,
                head: target,
            }
        } else {
            Selection::caret(target)
        };
        self.composing = None;
        self.reveal_caret(window, cx);
        cx.notify();
    }

    /// Selects the whole of the file.
    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        let Some((tab, file)) = shown_in(&mut self.panes, self.active_pane, &mut self.files) else {
            return;
        };
        let Some(end) = file.buffer().map(Buffer::end) else {
            return;
        };
        tab.selection = Selection {
            anchor: Position::default(),
            head: end,
        };
        cx.notify();
    }

    fn start_selecting(
        &mut self,
        pane: PaneId,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus_pane(pane, window, cx);
        let Some((tab, file)) = shown_in(&mut self.panes, self.active_pane, &mut self.files) else {
            return;
        };
        let Some(buffer) = file.buffer_mut() else {
            return;
        };
        // A click on the mark beside a line folds it, or unfolds it.
        if let Some(line) = fold_mark_at(tab, buffer, event.position, cx) {
            return self.toggle_fold(line, cx);
        }
        let position = position_at(tab, buffer, event.position, window, cx);
        // A double click selects the word under the mouse, a triple click
        // the line; dragging on from there takes whole words or lines.
        self.selecting_whole = match event.click_count {
            _ if event.modifiers.shift => None,
            2 => Some(Whole::at(false, &tab.rows, buffer, position)),
            count if count >= 3 => Some(Whole::at(true, &tab.rows, buffer, position)),
            _ => None,
        };
        tab.selection = match self.selecting_whole {
            Some(whole) => Selection {
                anchor: whole.start,
                head: whole.end,
            },
            // Shift+click extends the selection from where it started.
            None if event.modifiers.shift => Selection {
                anchor: tab.selection.anchor,
                head: position,
            },
            None => Selection::caret(position),
        };
        buffer.close_undo_group();
        self.selecting = true;
        self.composing = None;
        self.goal = None;
        cx.notify();
    }

    fn continue_selecting(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.selecting {
            return;
        }
        // The button was released where the window could not see it.
        if event.pressed_button != Some(MouseButton::Left) {
            self.selecting = false;
            return;
        }
        let Some((tab, file)) = shown_in(&mut self.panes, self.active_pane, &mut self.files) else {
            return;
        };
        let Some(buffer) = file.buffer() else {
            return;
        };
        let position = position_at(tab, buffer, event.position, window, cx);
        let selection = match self.selecting_whole {
            Some(whole) => whole.extended_to(&tab.rows, buffer, position),
            None => Selection {
                anchor: tab.selection.anchor,
                head: position,
            },
        };
        if tab.selection != selection {
            tab.selection = selection;
            cx.notify();
        }
    }

    /// Scrolls so that the caret can be seen.
    pub(super) fn reveal_caret(&mut self, window: &mut Window, cx: &App) {
        let Some((tab, file)) = shown_in(&mut self.panes, self.active_pane, &mut self.files) else {
            return;
        };
        let Some(buffer) = file.buffer() else { return };
        // Wherever the caret was put, it is to be seen: a line that is
        // folded away is shown again.
        tab.rows
            .reveal(buffer, buffer.clamp(tab.selection.head).line, cx);
        let scroll = tab.scroll.0.borrow().base_handle.clone();
        let view = scroll.bounds().size;
        if view.height <= px(0.) {
            // Not drawn yet.
            return;
        }
        let mut offset = scroll.offset();
        let (row, x) = tab.rows.place_of(buffer, tab.selection.head, window, cx);

        let top = row_top(row);
        let bottom = top + px(line_height());
        if top < -offset.y {
            offset.y = -top;
        } else if bottom > -offset.y + view.height {
            offset.y = view.height - bottom;
        }

        // Keep a little of the line on either side of the caret in view.
        // Wrapped lines are never wider than the view.
        if !tab.rows.wraps() {
            let gutter = gutter_width(buffer.line_count());
            let margin = px(char_width() * 2.);
            let x = gutter + x;
            if x - margin < gutter - offset.x {
                offset.x = (gutter + margin - x).min(px(0.));
            } else if x + margin > view.width - offset.x {
                offset.x = view.width - x - margin;
            }
        }
        scroll.set_offset(offset);
    }

    // ---- Editing ----

    /// Changes the text with `change`, which is given the buffer and the
    /// selection and returns where the caret goes. Does nothing to a file
    /// that is read-only.
    pub(super) fn edit(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Buffer, Selection) -> Position,
    ) {
        self.edit_selecting(window, cx, |buffer, selection| {
            Selection::caret(change(buffer, selection))
        });
    }

    /// As [`Editor::edit`], but `change` returns the whole selection to
    /// leave, not only the caret.
    fn edit_selecting(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Buffer, Selection) -> Selection,
    ) {
        let Some((tab, file)) = shown_in(&mut self.panes, self.active_pane, &mut self.files) else {
            return;
        };
        let Content::Text(buffer) = &mut file.content else {
            return;
        };
        if buffer.read_only().is_some() {
            return;
        }
        let id = file.id;
        tab.selection = change(buffer, tab.selection);
        self.goal = None;
        self.composing = None;
        // Another pane showing this file may have its caret where there
        // is no text any more.
        self.clamp_selections(id);
        self.reveal_caret(window, cx);
        self.schedule_auto_save(window, cx);
        cx.notify();
    }

    /// Types `text` in place of the selection.
    pub fn insert(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.edit(window, cx, |buffer, selection| {
            buffer.replace(selection.start(), selection.end(), text)
        });
    }

    fn backspace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.edit(window, cx, |buffer, selection| {
            let start = if selection.is_empty() {
                buffer.left(selection.head)
            } else {
                selection.start()
            };
            buffer.replace(start, selection.end(), "")
        });
    }

    fn delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.edit(window, cx, |buffer, selection| {
            let end = if selection.is_empty() {
                buffer.right(selection.head)
            } else {
                selection.end()
            };
            buffer.replace(selection.start(), end, "")
        });
    }

    /// Starts a new line, indented like the one it is typed on.
    fn newline(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.edit(window, cx, |buffer, selection| {
            let start = selection.start();
            let before = &buffer.line(start.line)[..start.offset];
            let indent_len = before.len() - before.trim_start_matches([' ', '\t']).len();
            let text = format!("{}{}", buffer.line_break(), &before[..indent_len]);
            buffer.replace(start, selection.end(), &text)
        });
    }

    fn indent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.edit(window, cx, |buffer, selection| {
            let indent = buffer.indent();
            buffer.replace(selection.start(), selection.end(), indent)
        });
    }

    /// Takes a level of indent from each line the selection touches,
    /// keeping the same text selected.
    fn outdent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.edit_selecting(window, cx, |buffer, selection| buffer.outdent(selection));
    }

    pub fn undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.undo_or_redo(Buffer::undo, window, cx);
    }

    pub fn redo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.undo_or_redo(Buffer::redo, window, cx);
    }

    fn undo_or_redo(
        &mut self,
        step: fn(&mut Buffer) -> Option<Selection>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((tab, file)) = shown_in(&mut self.panes, self.active_pane, &mut self.files) else {
            return;
        };
        let id = file.id;
        let Some(selection) = file.buffer_mut().and_then(step) else {
            return;
        };
        tab.selection = selection;
        self.goal = None;
        self.composing = None;
        self.clamp_selections(id);
        self.reveal_caret(window, cx);
        self.schedule_auto_save(window, cx);
        cx.notify();
    }

    // ---- The clipboard ----

    /// Puts the selected text on the clipboard.
    pub fn copy(&mut self, cx: &mut Context<Self>) {
        // A preview shown in the active pane: what is selected of it,
        // nothing of any file.
        let preview = self
            .panes
            .get(self.active_pane)
            .filter(|pane| {
                pane.tab()
                    .is_some_and(|tab| self.preview_by_id(tab.file).is_some())
            })
            .map(|pane| pane.id);
        if let Some(pane) = preview {
            self.copy_preview(pane, cx);
            return;
        }
        if let Some(text) = self.selected_text() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    /// Moves the selected text to the clipboard.
    pub fn cut(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let read_only = self
            .file()
            .and_then(OpenFile::buffer)
            .is_none_or(|buffer| buffer.read_only().is_some());
        if read_only {
            return;
        }
        if let Some(text) = self.selected_text() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            self.insert("", window, cx);
        }
    }

    /// Types what is on the clipboard.
    pub fn paste(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.finding_has_keyboard(window) {
            return self.paste_into_find(window, cx);
        }
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            // Pasting is always its own undo step.
            self.close_undo_group();
            self.insert(&text, window, cx);
            self.close_undo_group();
        }
    }

    /// Makes the next change to the file being shown a new undo step.
    pub(super) fn close_undo_group(&mut self) {
        let shown = shown_in(&mut self.panes, self.active_pane, &mut self.files);
        if let Some(buffer) = shown.and_then(|(_, file)| file.buffer_mut()) {
            buffer.close_undo_group();
        }
    }
}

/// Keeps a selection that is being dragged following the mouse, wherever in
/// the window it goes. Call while painting; it lasts for one frame.
pub(super) fn follow_mouse(editor: Entity<Editor>, window: &mut Window) {
    let on_move = editor.clone();
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
        if phase == DispatchPhase::Bubble {
            on_move.update(cx, |editor, cx| {
                editor.continue_selecting(event, window, cx)
            });
        }
    });
    window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
        if phase == DispatchPhase::Bubble {
            editor.update(cx, |editor, _| editor.selecting = false);
        }
    });
}

/// The place in the text of `tab`, which shows `buffer`, that is under
/// `point` in the window.
pub(super) fn position_at(
    tab: &mut Tab,
    buffer: &Buffer,
    point: Point<Pixels>,
    window: &mut Window,
    cx: &App,
) -> Position {
    tab.rows.refresh(buffer, cx);
    let (bounds, scrolled) = {
        let scroll = tab.scroll.0.borrow();
        (scroll.base_handle.bounds(), scroll.base_handle.offset())
    };

    let y = point.y - bounds.top() - scrolled.y;
    if y < px(0.) {
        return Position::default();
    }
    let row = (y / px(line_height())) as usize;
    if row >= tab.rows.count(buffer) {
        return buffer.end();
    }
    let x = point.x - bounds.left() - scrolled.x - gutter_width(buffer.line_count());
    tab.rows.position_at(buffer, row, x, window, cx)
}
