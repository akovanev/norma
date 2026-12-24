//! Sizes of the fixed parts of the window.

/// How wide the sidebar is until it is dragged wider or narrower.
pub const SIDEBAR_WIDTH: f32 = 260.;
/// The rail at the window's right edge, the whole height under the menu
/// bar: the buttons of the sidebar's views (Explorer, Source Control,
/// Search) at its top, and at its foot those that hide and show the
/// sessions, the editor and the terminal.
pub const RAIL_WIDTH: f32 = 44.;
/// A button of the rail, a square, and the room between two of them.
pub const RAIL_BUTTON_SIZE: f32 = 32.;
pub(crate) const RAIL_BUTTON_GAP: f32 = 4.;
/// The room over the rail's first button and under its last, and from the
/// rail's left edge (its line is in it) to its buttons: as much is left at
/// their right.
pub(crate) const RAIL_PADDING: f32 = 6.;
/// The narrowest the sidebar is dragged to, and the line at its left.
/// (Once the room of the four buttons of the switch it had at its top,
/// whose views are on the rail and in the left panel now.)
pub(crate) const SIDEBAR_MIN_WIDTH: f32 = 161.;
pub(crate) const SIDEBAR_HEADER_HEIGHT: f32 = 30.;
/// The buttons at the right end of the row above the tree (New File, New
/// Folder): how wide and tall each is, and how far the last one is from
/// the sidebar's right edge.
pub(crate) const TREE_BUTTON_SIZE: f32 = 22.;
pub(crate) const TREE_BUTTONS_RIGHT: f32 = 8.;
/// What is always left for the text, however wide the sidebar and however
/// tall the panel under the text are dragged: a tab and the button at the
/// end of its row of tabs fit in it.
pub(crate) const EDITOR_MIN_WIDTH: f32 = 220.;
pub(crate) const EDITOR_MIN_HEIGHT: f32 = 100.;
/// The narrowest a pane of the editor is dragged to.
pub(crate) const PANE_MIN_WIDTH: f32 = 120.;
/// How tall the panel under the text is until it is dragged.
pub const PANEL_HEIGHT: f32 = 220.;
pub(crate) const PANEL_MIN_HEIGHT: f32 = 80.;
/// The row at the top of the panel, with its tabs and buttons.
pub const PANEL_HEADER_HEIGHT: f32 = 30.;
/// How wide the list of sessions, at the left of the window, is until
/// it is dragged.
pub const SESSIONS_WIDTH: f32 = 280.;
pub(crate) const SESSIONS_MIN_WIDTH: f32 = 140.;
/// How tall the row of a project's folders is, under the switcher of
/// projects at the head of the sessions (as tall as the rows of tabs):
/// there only while a project is open, so the sessions under it are that
/// much lower then (`switcher.rs`).
pub const PROJECT_CHIPS_HEIGHT: f32 = 30.;
/// How tall the switch `Chats | Tasks` is, under the switcher and the
/// chips at the head of the left panel: which list is under it.
pub const LIST_SWITCH_HEIGHT: f32 = 32.;
pub(crate) const ASSISTANT_MIN_WIDTH: f32 = 280.;
/// How tall a row of the tree, of Git and of Search is at the default size
/// of the sidebar's text; [`row_height`] is how tall it is drawn.
pub(crate) const ROW_HEIGHT: f32 = 22.;

/// How tall a row of the tree, of Git and of Search is drawn, at the size
/// of the sidebar's text chosen in Settings: [`ROW_HEIGHT`] at the default.
pub fn row_height() -> f32 {
    super::settings::explorer_height(ROW_HEIGHT)
}
pub(crate) const INDENT: f32 = 12.;
pub(crate) const MENU_BAR_HEIGHT: f32 = 28.;

/// The box at the top of the text that a file, a line or a place is
/// chosen in: how wide it is, how tall each of its rows is, how many show
/// at once, and how far below the top of the text it is.
pub const PALETTE_WIDTH: f32 = 560.;
pub const PALETTE_ROW_HEIGHT: f32 = 24.;
pub const PALETTE_ROWS: usize = 12;
pub const PALETTE_TOP: f32 = 6.;

/// How wide the button at the end of a pane's row of tabs is, and how
/// tall.
pub const TAB_BUTTON_WIDTH: f32 = 34.;

/// A button at the right end of a pane's row of tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowButton {
    Preview,
}

/// The horizontal middle of `button` in a pane's row of tabs, which ends
/// at `row_right`: the preview button, the only one there. For tests that
/// click on it.
pub fn row_button_x(row_right: f32, button: RowButton) -> f32 {
    match button {
        RowButton::Preview => row_right - TAB_BUTTON_WIDTH / 2.,
    }
}

/// A button of the rail at the window's right edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RailButton {
    /// The views of the sidebar, at the rail's top.
    Explorer,
    Git,
    Search,
    /// The parts that are hidden and shown, at its foot.
    Sessions,
    Editor,
    Terminal,
}

/// The middle of `button` of the rail in a window `window` wide and tall:
/// measured from the window's right edge, and from under the menu bar for
/// the views, from the window's bottom edge for the three at the foot.
/// For tests that click on them.
pub const fn rail_button_center(
    button: RailButton,
    window: (f32, f32),
    in_window_menu: bool,
) -> (f32, f32) {
    let step = RAIL_BUTTON_SIZE + RAIL_BUTTON_GAP;
    let x = window.0 - RAIL_WIDTH + RAIL_PADDING + RAIL_BUTTON_SIZE / 2.;
    // A view by how many are over it, one at the foot by how many are
    // under it.
    let (view, others) = match button {
        RailButton::Explorer => (true, 0.),
        RailButton::Git => (true, 1.),
        RailButton::Search => (true, 2.),
        RailButton::Sessions => (false, 2.),
        RailButton::Editor => (false, 1.),
        RailButton::Terminal => (false, 0.),
    };
    let middle = RAIL_PADDING + step * others + RAIL_BUTTON_SIZE / 2.;
    let y = if view {
        let menu_bar = if in_window_menu { MENU_BAR_HEIGHT } else { 0. };
        menu_bar + middle
    } else {
        window.1 - middle
    };
    (x, y)
}

/// The Settings window, which is not resized: room for the themes and
/// three groups of − and +.
pub const SETTINGS_SIZE: (f32, f32) = (440., 486.);
pub(crate) const SETTINGS_PADDING: f32 = 20.;
/// The name of a group of settings, and the line under it that says what
/// they are for.
pub(crate) const SETTINGS_HEADING_HEIGHT: f32 = 24.;
pub(crate) const SETTINGS_NOTE_HEIGHT: f32 = 28.;
pub(crate) const SETTINGS_ROW_HEIGHT: f32 = 30.;

/// Vertical centre of the row of the theme at `index` in the Settings
/// window. For tests that click on them.
pub fn settings_row_center_y(index: usize) -> f32 {
    SETTINGS_PADDING
        + SETTINGS_HEADING_HEIGHT
        + SETTINGS_NOTE_HEIGHT
        + SETTINGS_ROW_HEIGHT * (index as f32 + 0.5)
}

/// Room between one group of settings and the next.
pub(crate) const SETTINGS_GROUP_GAP: f32 = 16.;
/// The buttons that make the font smaller and larger, and the size shown
/// between them.
pub(crate) const SETTINGS_STEP_WIDTH: f32 = 28.;
pub(crate) const SETTINGS_VALUE_WIDTH: f32 = 44.;
/// Room at the left of a row of the Settings window, inside it.
pub(crate) const SETTINGS_ROW_PADDING: f32 = 8.;

/// The middle of the button in the Settings window that makes the font
/// of files and of the assistant's conversation smaller, or larger with
/// `larger`, under the themes. For tests that click on them.
pub fn settings_font_button(larger: bool) -> (f32, f32) {
    settings_size_button(crate::ui::settings::SizeOf::Code, larger)
}

/// The middle of the button in the Settings window that makes the text
/// `of` smaller, or larger with `larger`: the groups of − and + are under
/// the themes, one under the other, in the order of `SizeOf::ALL`. For
/// tests that click on them.
pub fn settings_size_button(of: crate::ui::settings::SizeOf, larger: bool) -> (f32, f32) {
    use crate::ui::settings::{SizeOf, THEMES};
    let group = SETTINGS_GROUP_GAP + SETTINGS_HEADING_HEIGHT + SETTINGS_NOTE_HEIGHT;
    let index = SizeOf::ALL
        .iter()
        .position(|listed| *listed == of)
        .unwrap_or(0);
    let y =
        settings_row_center_y(THEMES.len()) + group + (group + SETTINGS_ROW_HEIGHT) * index as f32;
    let mut x = SETTINGS_PADDING + SETTINGS_ROW_PADDING + SETTINGS_STEP_WIDTH / 2.;
    if larger {
        x += SETTINGS_STEP_WIDTH + SETTINGS_VALUE_WIDTH;
    }
    (x, y)
}

/// Vertical centre of the tree row at `index`, before any scrolling, at the
/// size of the sidebar's text chosen. For tests that click on rows.
pub fn row_center_y(index: usize, in_window_menu: bool) -> f32 {
    let menu_bar = if in_window_menu { MENU_BAR_HEIGHT } else { 0. };
    menu_bar + SIDEBAR_HEADER_HEIGHT + row_height() * (index as f32 + 0.5)
}

/// The middle of the button at `index` of the row above the tree (0 is New
/// File, 1 is New Folder), in a sidebar whose right edge is at
/// `sidebar_right`. For tests that click on them.
pub fn tree_button_center(index: usize, sidebar_right: f32, in_window_menu: bool) -> (f32, f32) {
    let menu_bar = if in_window_menu { MENU_BAR_HEIGHT } else { 0. };
    let from_right = TREE_BUTTONS_RIGHT + TREE_BUTTON_SIZE * (1.5 - index as f32);
    (
        sidebar_right - from_right,
        menu_bar + SIDEBAR_HEADER_HEIGHT / 2.,
    )
}

/// How tall a row of the list of issues is at the default size of the
/// sessions' text; [`issue_row_height`] is how tall it is drawn. The
/// tasks are in the left panel, under the switch `Chats | Tasks`, so they
/// are at the size chosen for the sessions.
pub const ISSUE_ROW_HEIGHT: f32 = ROW_HEIGHT;
/// The row of the order of the epics, New epic and + over the tasks.
pub const TASKS_HEADER_HEIGHT: f32 = 30.;
/// The status mark at the left of a row of issues: the room before it,
/// and how wide the part that is clicked is.
pub(crate) const ISSUE_MARK_LEFT: f32 = 6.;
pub(crate) const ISSUE_MARK_WIDTH: f32 = 20.;

/// How tall a row of the list of issues is drawn, at the size of the
/// sessions' text chosen: [`ISSUE_ROW_HEIGHT`] at the default.
pub fn issue_row_height() -> f32 {
    super::settings::sessions_height(ISSUE_ROW_HEIGHT)
}

/// Vertical centre of the row of issues at `index`, before any scrolling
/// and while no title is being typed over the list, in a list of tasks
/// whose top (the top of the row of its buttons, under the switch) is at
/// `top`. For tests that click on rows.
pub fn issue_row_center_y(index: usize, top: f32) -> f32 {
    top + TASKS_HEADER_HEIGHT + issue_row_height() * (index as f32 + 0.5)
}

/// The middle of the status mark of a row of issues, from the left
/// panel's left edge. For tests that click on it.
pub const fn issue_mark_center_x() -> f32 {
    ISSUE_MARK_LEFT + ISSUE_MARK_WIDTH / 2.
}

/// How much further in a task is under an epic (or under "No epic").
pub(crate) const ISSUE_INDENT: f32 = INDENT;

/// The middle of the status mark of a task under an epic, from the left
/// panel's left edge. For tests that click on it.
pub const fn nested_issue_mark_center_x() -> f32 {
    issue_mark_center_x() + ISSUE_INDENT
}

/// The room right of the chevron at the right end of a row of a task with
/// subtasks.
pub(crate) const ISSUE_FOLD_RIGHT: f32 = 8.;

/// The middle of the chevron at the right end of the row of a task with
/// subtasks, in a list whose right edge (inside the left panel's line)
/// is at `right`. For tests that click on it.
pub const fn issue_fold_center_x(right: f32) -> f32 {
    right - ISSUE_FOLD_RIGHT - ISSUE_MARK_WIDTH / 2.
}

/// The middle of the status mark of a subtask under a task in a list of
/// tasks alone (with `nested`, under an epic's task), from the left
/// panel's left edge. For tests that click on it.
pub const fn subtask_mark_center_x(nested: bool) -> f32 {
    issue_mark_center_x() + ISSUE_INDENT * if nested { 2. } else { 1. }
}

/// The middle of the button at `index` from the left of the two at the
/// right end of the row over the tasks (0 is New epic, 1 is +), in a list
/// whose right edge is at `right` and top at `top`.
fn tasks_button_center(index: usize, right: f32, top: f32) -> (f32, f32) {
    let from_right = TREE_BUTTONS_RIGHT + TREE_BUTTON_SIZE * (1.5 - index as f32);
    (right - from_right, top + TASKS_HEADER_HEIGHT / 2.)
}

/// The middle of the + (New task) at the right of the row over the
/// tasks, in a list whose right edge is at `right` and top at `top`. For
/// tests that click on it.
pub fn issues_add_center(right: f32, top: f32) -> (f32, f32) {
    tasks_button_center(1, right, top)
}

/// The middle of New epic, left of the +. For tests that click on it.
pub fn issues_new_epic_center(right: f32, top: f32) -> (f32, f32) {
    tasks_button_center(0, right, top)
}

/// How wide the button that orders the epics is, left of New epic, and
/// the room between them.
pub(crate) const ISSUES_SORT_WIDTH: f32 = 64.;
pub(crate) const ISSUES_SORT_GAP: f32 = 4.;

/// The middle of the button that orders the epics, left of New epic. For
/// tests that click on it.
pub fn issues_sort_center(right: f32, top: f32) -> (f32, f32) {
    let (_, y) = tasks_button_center(0, right, top);
    let right = right - TREE_BUTTONS_RIGHT - 2. * TREE_BUTTON_SIZE - ISSUES_SORT_GAP;
    (right - ISSUES_SORT_WIDTH / 2., y)
}

/// Vertical centre of the in-window menu bar.
pub const MENU_BAR_CENTER_Y: f32 = MENU_BAR_HEIGHT / 2.;
