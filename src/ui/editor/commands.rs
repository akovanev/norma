//! What the keyboard, mouse and menus do to the text: moving the caret,
//! selecting, editing, the clipboard, undo and redo.

use gpui::{
    ClipboardItem, Context, DispatchPhase, Div, Entity, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, Window, prelude::*, px,
};

use super::{
    Content, Editor, OpenFile,
    display::{CHAR_WIDTH, LINE_HEIGHT, display_text, gutter_width, shape, source_offset, x_of},
};
use crate::{
    app::actions::*,
    model::buffer::{Buffer, Position, Selection},
};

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
    /// Makes `area` respond to the mouse and to the editor's key bindings.
    pub(super) fn handle_commands(&self, area: Div, cx: &mut Context<Self>) -> Div {
        let mut area = area
            .on_mouse_down(MouseButton::Left, cx.listener(Self::start_selecting))
            .on_action(cx.listener(|this, _: &Backspace, window, cx| this.backspace(window, cx)))
            .on_action(cx.listener(|this, _: &Delete, window, cx| this.delete(window, cx)))
            .on_action(cx.listener(|this, _: &Newline, window, cx| this.newline(window, cx)))
            .on_action(cx.listener(|this, _: &Indent, window, cx| this.indent(window, cx)));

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
        let Some(file) = self.files.get_mut(self.active) else {
            return;
        };
        let Content::Text(buffer) = &mut file.content else {
            return;
        };
        let selection = file.selection;
        let head = selection.head;

        // Up and down keep to the column they started from, even across
        // lines too short to reach it.
        let vertical = matches!(
            motion,
            Motion::Up | Motion::Down | Motion::PageUp | Motion::PageDown
        );
        let column = if vertical {
            *self.goal_column.get_or_insert_with(|| buffer.column(head))
        } else {
            self.goal_column = None;
            0
        };
        let page = {
            let height = file.scroll.0.borrow().base_handle.bounds().size.height;
            ((height / px(LINE_HEIGHT)) as isize - 1).max(1)
        };

        let target = match motion {
            // With text selected, left and right go to that end of it.
            Motion::Left if !extend && !selection.is_empty() => selection.start(),
            Motion::Right if !extend && !selection.is_empty() => selection.end(),
            Motion::Left => buffer.left(head),
            Motion::Right => buffer.right(head),
            Motion::WordLeft => buffer.word_left(head),
            Motion::WordRight => buffer.word_right(head),
            Motion::LineStart => buffer.line_start(head.line),
            Motion::LineEnd => buffer.line_end(head.line),
            Motion::Start => Position::default(),
            Motion::End => buffer.end(),
            Motion::Up => buffer.vertically(head, -1, column),
            Motion::Down => buffer.vertically(head, 1, column),
            Motion::PageUp => buffer.vertically(head, -page, column),
            Motion::PageDown => buffer.vertically(head, page, column),
        };
        buffer.close_undo_group();
        file.selection = if extend {
            Selection {
                anchor: selection.anchor,
                head: target,
            }
        } else {
            Selection::caret(target)
        };
        self.composing = None;
        self.reveal_caret(window);
        cx.notify();
    }

    /// Selects the whole of the file.
    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        let Some(file) = self.files.get_mut(self.active) else {
            return;
        };
        let Some(end) = file.buffer().map(Buffer::end) else {
            return;
        };
        file.selection = Selection {
            anchor: Position::default(),
            head: end,
        };
        cx.notify();
    }

    fn start_selecting(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        let Some(file) = self.files.get_mut(self.active) else {
            return;
        };
        let Some(position) = position_at(file, event.position, window) else {
            return;
        };
        file.selection = if event.modifiers.shift {
            // Shift+click extends the selection from where it started.
            Selection {
                anchor: file.selection.anchor,
                head: position,
            }
        } else {
            Selection::caret(position)
        };
        if let Some(buffer) = file.buffer_mut() {
            buffer.close_undo_group();
        }
        self.selecting = true;
        self.composing = None;
        self.goal_column = None;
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
        let Some(file) = self.files.get_mut(self.active) else {
            return;
        };
        let Some(position) = position_at(file, event.position, window) else {
            return;
        };
        if file.selection.head != position {
            file.selection.head = position;
            cx.notify();
        }
    }

    /// Scrolls so that the caret can be seen.
    pub(super) fn reveal_caret(&mut self, window: &mut Window) {
        let Some(file) = self.files.get(self.active) else {
            return;
        };
        let Some(buffer) = file.buffer() else { return };
        let head = file.selection.head;
        let scroll = file.scroll.0.borrow().base_handle.clone();
        let view = scroll.bounds().size;
        if view.height <= px(0.) {
            // Not drawn yet.
            return;
        }
        let mut offset = scroll.offset();

        let top = px(LINE_HEIGHT) * head.line as f32;
        let bottom = top + px(LINE_HEIGHT);
        if top < -offset.y {
            offset.y = -top;
        } else if bottom > -offset.y + view.height {
            offset.y = view.height - bottom;
        }

        // Keep a little of the line on either side of the caret in view.
        let gutter = gutter_width(buffer.line_count());
        let margin = px(CHAR_WIDTH * 2.);
        let x = gutter + x_of(buffer.line(head.line), head.offset, window);
        if x - margin < gutter - offset.x {
            offset.x = (gutter + margin - x).min(px(0.));
        } else if x + margin > view.width - offset.x {
            offset.x = view.width - x - margin;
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
        let Some(file) = self.files.get_mut(self.active) else {
            return;
        };
        let Content::Text(buffer) = &mut file.content else {
            return;
        };
        if buffer.read_only().is_some() {
            return;
        }
        let caret = change(buffer, file.selection);
        file.selection = Selection::caret(caret);
        self.goal_column = None;
        self.composing = None;
        self.reveal_caret(window);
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
        let Some(file) = self.files.get_mut(self.active) else {
            return;
        };
        let Some(selection) = file.buffer_mut().and_then(step) else {
            return;
        };
        file.selection = selection;
        self.goal_column = None;
        self.composing = None;
        self.reveal_caret(window);
        self.schedule_auto_save(window, cx);
        cx.notify();
    }

    // ---- The clipboard ----

    /// Puts the selected text on the clipboard.
    pub fn copy(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = self.file().and_then(OpenFile::selected_text) {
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
        if let Some(text) = self.file().and_then(OpenFile::selected_text) {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            self.insert("", window, cx);
        }
    }

    /// Types what is on the clipboard.
    pub fn paste(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.find.focus.is_focused(window) {
            return self.paste_into_find(window, cx);
        }
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            // Pasting is always its own undo step.
            if let Some(buffer) = self
                .files
                .get_mut(self.active)
                .and_then(OpenFile::buffer_mut)
            {
                buffer.close_undo_group();
            }
            self.insert(&text, window, cx);
            if let Some(buffer) = self
                .files
                .get_mut(self.active)
                .and_then(OpenFile::buffer_mut)
            {
                buffer.close_undo_group();
            }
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

/// The place in the text that is under `point` in the window.
pub(super) fn position_at(
    file: &OpenFile,
    point: Point<Pixels>,
    window: &mut Window,
) -> Option<Position> {
    let buffer = file.buffer()?;
    let (bounds, scrolled) = {
        let scroll = file.scroll.0.borrow();
        (scroll.base_handle.bounds(), scroll.base_handle.offset())
    };

    let y = point.y - bounds.top() - scrolled.y;
    if y < px(0.) {
        return Some(Position::default());
    }
    let line = (y / px(LINE_HEIGHT)) as usize;
    if line >= buffer.line_count() {
        return Some(buffer.end());
    }

    let text = buffer.line(line);
    let x = point.x - bounds.left() - scrolled.x - gutter_width(buffer.line_count());
    let display = shape(display_text(text), window).closest_index_for_x(x.max(px(0.)));
    Some(Position::new(line, source_offset(text, display)))
}
