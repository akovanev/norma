//! The panes that lie side by side, each with its own tabs: splitting the
//! editor in two, going from pane to pane, and moving tabs between them.

use gpui::{Context, Window};

use super::{Editor, FileId, Pane, PaneId, Tab};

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
        }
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

    /// Splits the editor: a new pane to the right of the active one shows
    /// the same file at the same place, and takes the keyboard. Both show
    /// the one text; a change in either is a change in both.
    pub fn split(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((tab, _)) = self.shown() else {
            return;
        };
        let mut copy = Tab::new(tab.file);
        copy.selection = tab.selection;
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
