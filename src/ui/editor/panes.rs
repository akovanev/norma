//! The panes that lie side by side, each with its own tabs: splitting the
//! editor in two, going from pane to pane, and moving tabs between them.

use gpui::{Context, Div, Pixels, Point, Stateful, Window, px};

use super::{Editor, FileId, Pane, PaneId, Tab};
use crate::ui::{
    layout::PANE_MIN_WIDTH,
    resize::{Edge, grip},
};

/// The line between two panes, while it is dragged.
#[derive(Debug, Clone, Copy)]
pub(super) struct PaneResize {
    /// The pane to the left of the line.
    left: PaneId,
    /// Where the pointer was when the line was taken hold of.
    from: Pixels,
    /// The shares of the panes to the left and right of it then.
    left_weight: f32,
    right_weight: f32,
}

impl Editor {
    /// A pane with no tabs, not yet among the others.
    pub(super) fn new_pane(&mut self, cx: &mut Context<Self>) -> Pane {
        let id = PaneId(self.next_id);
        self.next_id += 1;
        Pane {
            id,
            tabs: Vec::new(),
            active: 0,
            tabs_scroll: Default::default(),
            focus: cx.focus_handle(),
            // As wide as the others are on average, so that panes that
            // were never resized stay as wide as each other.
            weight: match self.panes.len() {
                0 => 1.,
                count => self.panes.iter().map(|pane| pane.weight).sum::<f32>() / count as f32,
            },
        }
    }

    // ---- Resizing ----

    /// The strip along the line between the pane at `left` and the one
    /// after it, on the side `edge` of whichever of the two it is drawn in.
    pub(super) fn render_pane_grip(
        &self,
        left: usize,
        edge: Edge,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = self.panes[left].id;
        let held = self.resizing.is_some_and(|resize| resize.left == id);
        let editor = cx.entity();
        let name = match edge {
            Edge::Left => "pane-grip-after",
            _ => "pane-grip-before",
        };
        grip((name, id.0), edge, held, move |event, _, cx| {
            editor.update(cx, |editor, cx| {
                editor.start_resizing_panes(id, event.position.x, cx)
            })
        })
    }

    /// The line to the right of the pane `left` was taken hold of at `x`.
    fn start_resizing_panes(&mut self, left: PaneId, x: Pixels, cx: &mut Context<Self>) {
        let Some(index) = self.pane_index(left) else {
            return;
        };
        let Some(right) = self.panes.get(index + 1) else {
            return;
        };
        self.resizing = Some(PaneResize {
            left,
            from: x,
            left_weight: self.panes[index].weight,
            right_weight: right.weight,
        });
        cx.notify();
    }

    /// The line being dragged goes to `position`: the pane to its left
    /// takes from the one to its right, or gives to it, and no other pane
    /// changes.
    pub(super) fn resize_panes_to(
        &mut self,
        position: Point<Pixels>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(resize) = self.resizing else {
            return;
        };
        let width = self.width.get();
        let index = self.pane_index(resize.left);
        let Some(index) = index.filter(|index| index + 1 < self.panes.len() && width > px(0.))
        else {
            self.resizing = None;
            return;
        };
        let all: f32 = self.panes.iter().map(|pane| pane.weight).sum();
        let per_pixel = all / f32::from(width);
        let both = resize.left_weight + resize.right_weight;
        let least = PANE_MIN_WIDTH * per_pixel;
        if both < 2. * least {
            // Too narrow already for either to give anything.
            return;
        }
        let moved = f32::from(position.x - resize.from) * per_pixel;
        let left = (resize.left_weight + moved).clamp(least, both - least);
        self.panes[index].weight = left;
        self.panes[index + 1].weight = both - left;
        cx.notify();
    }

    pub(super) fn stop_resizing_panes(&mut self, cx: &mut Context<Self>) {
        if self.resizing.take().is_some() {
            cx.notify();
        }
    }

    /// The share of the editor's width each pane has, from left to right;
    /// they add up to one.
    pub fn pane_shares(&self) -> Vec<f32> {
        let all: f32 = self.panes.iter().map(|pane| pane.weight).sum();
        self.panes.iter().map(|pane| pane.weight / all).collect()
    }

    /// Where in the row the pane `pane` is, if it is still there.
    pub(super) fn pane_index(&self, pane: PaneId) -> Option<usize> {
        self.panes.iter().position(|other| other.id == pane)
    }

    /// How many panes there are, side by side.
    pub fn pane_count(&self) -> usize {
        self.panes.len()
    }

    /// Which pane commands go to, counting from the left.
    pub fn active_pane(&self) -> usize {
        self.active_pane
    }

    /// Whether lines too long for their pane carry on on the next row.
    pub fn wraps_words(&self) -> bool {
        self.word_wrap
    }

    /// Switches between wrapping long lines and scrolling sideways to see
    /// the rest of them. The text itself is not changed either way.
    pub fn toggle_word_wrap(&mut self, cx: &mut Context<Self>) {
        self.word_wrap = !self.word_wrap;
        self.goal = None;
        cx.notify();
    }

    /// How many rows the file being shown takes, as it was last drawn: its
    /// lines, or more when long ones are wrapped. For tests.
    pub fn row_count(&self) -> usize {
        self.shown()
            .and_then(|(tab, file)| Some(tab.rows.count(file.buffer()?)))
            .unwrap_or(0)
    }

    /// How far the text of the active pane is scrolled, down and sideways,
    /// as it was last drawn. For tests.
    pub fn scrolled(&self) -> (f32, f32) {
        self.panes[self.active_pane]
            .tab()
            .map(|tab| {
                let offset = tab.scroll.0.borrow().base_handle.offset();
                (-f32::from(offset.y), -f32::from(offset.x))
            })
            .unwrap_or_default()
    }

    /// Splits the editor: a new pane to the right of the active one shows
    /// the same file at the same place, and takes the keyboard. Both show
    /// the one text; a change in either is a change in both.
    pub fn split(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Whatever the tab shows: a file, or what changed in one.
        let Some(tab) = self.panes[self.active_pane].tab() else {
            return;
        };
        let mut copy = Tab::new(tab.file);
        copy.selection = tab.selection;
        copy.issue_open = tab.issue_open;
        copy.subtasks_open = tab.subtasks_open.clone();
        let scrolled = tab.scroll.0.borrow().base_handle.offset();
        copy.scroll.0.borrow().base_handle.set_offset(scrolled);

        let mut pane = self.new_pane(cx);
        pane.tabs.push(copy);
        let index = self.active_pane + 1;
        self.panes.insert(index, pane);
        self.focus_pane_at(index, window, cx);
    }

    /// Makes the pane `pane` the one commands go to, and gives its text the
    /// keyboard.
    pub(super) fn focus_pane(&mut self, pane: PaneId, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(index) = self.pane_index(pane) {
            self.focus_pane_at(index, window, cx);
        }
    }

    /// Whether the keys typed go to the editor: to a text, or to its find
    /// bar.
    pub fn has_keyboard(&self, window: &Window, cx: &gpui::App) -> bool {
        self.finding_has_keyboard(window)
            || self
                .panes
                .iter()
                .any(|pane| pane.focus.contains_focused(window, cx))
    }

    /// Makes the pane at `index`, counting from the left, the one commands
    /// go to.
    pub fn focus_pane_at(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pane) = self.panes.get(index) else {
            return;
        };
        window.focus(&pane.focus, cx);
        if index != self.active_pane {
            self.active_pane = index;
            self.forget_gesture();
            // It may have been changed by something else since it was read.
            if let Some(id) = self.file().map(|file| file.id) {
                self.reload_if_changed(id, cx);
            }
        }
        cx.notify();
    }

    /// Goes `step` panes to the right of the active one (to the left if
    /// negative), going round at the ends.
    pub fn focus_neighbour_pane(
        &mut self,
        step: isize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let count = self.panes.len() as isize;
        let index = (self.active_pane as isize + step).rem_euclid(count) as usize;
        self.focus_pane_at(index, window, cx);
    }

    /// Moves the tab of the file `id` from the pane `from` to the place
    /// `to` among the tabs of the pane `into`, which shows it and becomes
    /// the active one. If that pane has a tab for the file already, the one
    /// moved just goes.
    pub(super) fn move_tab_to_pane(
        &mut self,
        id: FileId,
        from: PaneId,
        into: PaneId,
        to: usize,
        cx: &mut Context<Self>,
    ) {
        if from == into {
            return;
        }
        let Some(source) = self.pane_index(from) else {
            return;
        };
        if self.pane_index(into).is_none() {
            return;
        }
        let Some(tab) = self.take_tab(source, id) else {
            return;
        };
        // The pane it came from may have gone, and shifted the others.
        let Some(target) = self.pane_index(into) else {
            return;
        };
        let pane = &mut self.panes[target];
        let index = match pane.tab_of(id) {
            Some(index) => index,
            None => {
                let index = to.min(pane.tabs.len());
                pane.tabs.insert(index, tab);
                index
            }
        };
        // Shown even if it is where the pane's shown tab was.
        self.active_pane = target;
        self.panes[target].active = index;
        self.forget_gesture();
        self.refocus = true;
        self.panes[target].tabs_scroll.scroll_to_item(index);
        cx.notify();
    }
}
