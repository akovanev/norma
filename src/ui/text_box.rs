//! A field of several lines in a view of its own: the text of an issue's
//! description as it is edited. What the text is, is in the model
//! (`model::text_area`, with its undo); it is drawn by the element the
//! assistant's message is drawn with (`assistant::composer::Input`), and
//! takes typed text from the system as that does, so that dead keys and
//! input methods work.
//!
//! It takes all the room it is given and scrolls when its text is taller;
//! or, given rows (`with_rows`), it is as tall as its text between the
//! least and the most, and scrolls past that. A wheel it scrolls with goes
//! no further, to what is around it; one that has nothing left to scroll
//! there does. Its key context is given by whoever makes it (`IssueText`), never
//! `Editor`: the keys that move the caret are bound there
//! (`menus::caret_bindings`), and what the menus do to a text (Undo, Cut,
//! Copy, Paste, Select All) is done to this one. What means something only
//! to a file (Find, Replace, Go to…, Close File) does nothing here. What
//! saves or puts it away is for whoever holds it, around it.

use std::{cell::RefCell, ops::Range, rc::Rc};

use gpui::{
    Bounds, ClipboardItem, Context, EntityInputHandler, FocusHandle, MouseButton, MouseDownEvent,
    Pixels, Point, ScrollEvent, SharedString, UTF16Selection, Window, div, prelude::*,
};

use super::{
    assistant::composer::{self, Input, Layout, Typed, Typing},
    resize::follow,
};
use crate::app::actions::{
    Backspace, CloseFile, Copy, Cut, Delete, DeleteWordLeft, DeleteWordRight, Find, FindNext,
    FindPrevious, GoToDefinition, GoToImplementations, GoToReferences, MoveDown, MoveLeft,
    MoveRight, MoveToEnd, MoveToLineEnd, MoveToLineStart, MoveToStart, MoveUp, MoveWordLeft,
    MoveWordRight, Newline, Paste, Redo, Replace, SelectAll, SelectDown, SelectLeft, SelectRight,
    SelectToEnd, SelectToLineEnd, SelectToLineStart, SelectToStart, SelectUp, SelectWordLeft,
    SelectWordRight, Undo,
};
use crate::model::text_area::TextArea;

pub struct TextBox {
    text: TextArea,
    /// What is still being composed with an input method.
    composing: Option<Range<usize>>,
    /// Where its rows were last drawn.
    layout: Rc<RefCell<Layout>>,
    focus: FocusHandle,
    /// A selection is being dragged out with the mouse.
    selecting: bool,
    /// What it says while it is empty.
    hint: SharedString,
    /// Its key context.
    context: &'static str,
    /// How many rows it shows at the least and the most; `None` takes all
    /// the room it is given.
    rows: Option<(f32, f32)>,
}

impl TextBox {
    /// A field holding `text`, the caret at its end, in the key context
    /// `context`.
    pub fn new(
        text: &str,
        hint: impl Into<SharedString>,
        context: &'static str,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            text: TextArea::with_text(text),
            composing: None,
            layout: Rc::default(),
            focus: cx.focus_handle(),
            selecting: false,
            hint: hint.into(),
            context,
            rows: None,
        }
    }

    /// As tall as its text, between `least` and `most` rows.
    pub fn with_rows(mut self, least: f32, most: f32) -> Self {
        self.rows = Some((least, most));
        self
    }

    /// What has the keyboard while it does.
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus.clone()
    }

    pub fn text(&self) -> &str {
        self.text.text()
    }

    /// Gives it the keyboard.
    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
    }

    pub fn is_focused(&self, window: &Window) -> bool {
        self.focus.is_focused(window)
    }

    /// How far down its text is scrolled, in pixels, as last drawn.
    pub fn scrolled(&self) -> f32 {
        f32::from(self.layout.borrow().scrolled())
    }

    /// Changes the text, and draws it again.
    fn edit(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut TextArea)) {
        self.composing = None;
        change(&mut self.text);
        cx.notify();
    }

    /// Moves the caret a row up or down, as the rows were last drawn.
    fn move_rows(&mut self, down: bool, select: bool, cx: &mut Context<Self>) {
        let head = self.text.head();
        let to = {
            let layout = self.layout.borrow();
            if down {
                layout.below(head)
            } else {
                layout.above(head)
            }
        };
        self.edit(cx, |text| text.move_to(to, select));
    }

    fn copy(&mut self, cut: bool, cx: &mut Context<Self>) {
        let selected = self.text.selected_text().to_string();
        if selected.is_empty() {
            return;
        }
        cx.write_to_clipboard(ClipboardItem::new_string(selected));
        if cut {
            self.edit(cx, TextArea::backspace);
        }
    }

    fn paste(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            let text = text.replace("\r\n", "\n");
            self.edit(cx, |area| area.insert(&text));
        }
    }

    /// A press: the keyboard comes here and the caret where the press
    /// was; twice takes the word, three times everything. Not a press on
    /// what is under it.
    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        let index = self.layout.borrow().index_at(event.position);
        self.composing = None;
        match event.click_count {
            1 => self.text.move_to(index, event.modifiers.shift),
            2 => self.text.select_word_at(index),
            _ => self.text.select_all(),
        }
        self.selecting = event.click_count == 1;
        cx.stop_propagation();
        cx.notify();
    }

    fn select_to(&mut self, position: Point<Pixels>, _: &mut Window, cx: &mut Context<Self>) {
        let index = self.layout.borrow().index_at(position);
        self.text.move_to(index, true);
        cx.notify();
    }

    fn stop_selecting(&mut self, cx: &mut Context<Self>) {
        self.selecting = false;
        cx.notify();
    }
}

impl Typing for TextBox {
    type Key = ();

    fn typed(&self, _: (), window: &Window) -> Option<Typed> {
        Some(Typed {
            text: SharedString::from(self.text.text().to_string()),
            selection: self.text.selection(),
            head: self.text.head(),
            marked: self.composing.clone(),
            layout: self.layout.clone(),
            focused: self.focus.is_focused(window),
            hint: self.hint.clone(),
        })
    }

    fn typing_focus(&self) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for TextBox {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("text-box")
            .map(|field| {
                if self.rows.is_some() {
                    field.w_full()
                } else {
                    field.size_full()
                }
            })
            .cursor_text()
            .track_focus(&self.focus)
            .key_context(self.context)
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                let delta = event.delta.pixel_delta(composer::line()).y;
                let mut layout = this.layout.borrow_mut();
                let before = layout.scrolled();
                layout.scroll_by(-delta);
                // Scrolled here, not also the list it may be in.
                if layout.scrolled() != before {
                    cx.stop_propagation();
                }
                drop(layout);
                cx.notify();
            }))
            // The keys of a text of several lines.
            .on_action(cx.listener(|this, _: &Backspace, _, cx| this.edit(cx, TextArea::backspace)))
            .on_action(cx.listener(|this, _: &Delete, _, cx| this.edit(cx, TextArea::delete)))
            .on_action(cx.listener(|this, _: &DeleteWordLeft, _, cx| {
                this.edit(cx, TextArea::delete_word_left)
            }))
            .on_action(cx.listener(|this, _: &DeleteWordRight, _, cx| {
                this.edit(cx, TextArea::delete_word_right)
            }))
            .on_action(cx.listener(|this, _: &Newline, _, cx| this.edit(cx, |t| t.insert("\n"))))
            .on_action(
                cx.listener(|this, _: &MoveLeft, _, cx| this.edit(cx, |t| t.move_left(false))),
            )
            .on_action(
                cx.listener(|this, _: &MoveRight, _, cx| this.edit(cx, |t| t.move_right(false))),
            )
            .on_action(
                cx.listener(|this, _: &SelectLeft, _, cx| this.edit(cx, |t| t.move_left(true))),
            )
            .on_action(
                cx.listener(|this, _: &SelectRight, _, cx| this.edit(cx, |t| t.move_right(true))),
            )
            .on_action(cx.listener(|this, _: &MoveWordLeft, _, cx| {
                this.edit(cx, |t| t.move_word_left(false))
            }))
            .on_action(cx.listener(|this, _: &MoveWordRight, _, cx| {
                this.edit(cx, |t| t.move_word_right(false))
            }))
            .on_action(cx.listener(|this, _: &SelectWordLeft, _, cx| {
                this.edit(cx, |t| t.move_word_left(true))
            }))
            .on_action(cx.listener(|this, _: &SelectWordRight, _, cx| {
                this.edit(cx, |t| t.move_word_right(true))
            }))
            .on_action(cx.listener(|this, _: &MoveToLineStart, _, cx| {
                this.edit(cx, |t| t.move_to_line_start(false))
            }))
            .on_action(cx.listener(|this, _: &MoveToLineEnd, _, cx| {
                this.edit(cx, |t| t.move_to_line_end(false))
            }))
            .on_action(cx.listener(|this, _: &SelectToLineStart, _, cx| {
                this.edit(cx, |t| t.move_to_line_start(true))
            }))
            .on_action(cx.listener(|this, _: &SelectToLineEnd, _, cx| {
                this.edit(cx, |t| t.move_to_line_end(true))
            }))
            .on_action(
                cx.listener(|this, _: &MoveToStart, _, cx| {
                    this.edit(cx, |t| t.move_to_start(false))
                }),
            )
            .on_action(
                cx.listener(|this, _: &MoveToEnd, _, cx| this.edit(cx, |t| t.move_to_end(false))),
            )
            .on_action(cx.listener(|this, _: &SelectToStart, _, cx| {
                this.edit(cx, |t| t.move_to_start(true))
            }))
            .on_action(
                cx.listener(|this, _: &SelectToEnd, _, cx| this.edit(cx, |t| t.move_to_end(true))),
            )
            .on_action(cx.listener(|this, _: &MoveUp, _, cx| this.move_rows(false, false, cx)))
            .on_action(cx.listener(|this, _: &MoveDown, _, cx| this.move_rows(true, false, cx)))
            .on_action(cx.listener(|this, _: &SelectUp, _, cx| this.move_rows(false, true, cx)))
            .on_action(cx.listener(|this, _: &SelectDown, _, cx| this.move_rows(true, true, cx)))
            // What the menus do to a text is done to this one, not to the
            // file beside it.
            .on_action(cx.listener(|this, _: &Undo, _, cx| this.edit(cx, TextArea::undo)))
            .on_action(cx.listener(|this, _: &Redo, _, cx| this.edit(cx, TextArea::redo)))
            .on_action(
                cx.listener(|this, _: &SelectAll, _, cx| this.edit(cx, TextArea::select_all)),
            )
            .on_action(cx.listener(|this, _: &Copy, _, cx| this.copy(false, cx)))
            .on_action(cx.listener(|this, _: &Cut, _, cx| this.copy(true, cx)))
            .on_action(cx.listener(|this, _: &Paste, _, cx| this.paste(cx)))
            // And what means something only to a file does nothing here.
            .on_action(|_: &Find, _, _| {})
            .on_action(|_: &Replace, _, _| {})
            .on_action(|_: &FindNext, _, _| {})
            .on_action(|_: &FindPrevious, _, _| {})
            .on_action(|_: &GoToDefinition, _, _| {})
            .on_action(|_: &GoToImplementations, _, _| {})
            .on_action(|_: &GoToReferences, _, _| {})
            // Closing the tab would drop what is typed.
            .on_action(|_: &CloseFile, _, _| {})
            .child(Input {
                holder: cx.entity(),
                key: (),
                rows: self.rows,
            })
            .children(
                self.selecting
                    .then(|| follow(cx.entity(), Self::select_to, Self::stop_selecting)),
            )
    }
}

impl EntityInputHandler for TextBox {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        adjusted_range: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        Some(composer::text_for_range(
            &self.text,
            range_utf16,
            adjusted_range,
        ))
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(composer::selected_range(&self.text))
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        composer::marked_range(&self.text, &self.composing)
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.composing = None;
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        composer::replace_text(&mut self.text, &mut self.composing, range_utf16, text);
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        composer::replace_and_mark(
            &mut self.text,
            &mut self.composing,
            range_utf16,
            new_text,
            new_selected_range_utf16,
        );
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        _element_bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        Some(composer::bounds_for_range(
            &self.text,
            &self.layout.borrow(),
            range_utf16,
        ))
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        Some(composer::index_for_point(
            &self.text,
            &self.layout.borrow(),
            point,
        ))
    }

    fn accepts_text_input(&self, _: &mut Window, _: &mut Context<Self>) -> bool {
        true
    }
}
