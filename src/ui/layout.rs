//! Sizes of the fixed parts of the window.

/// How wide the sidebar is until it is dragged wider or narrower.
pub const SIDEBAR_WIDTH: f32 = 260.;
pub(crate) const SIDEBAR_MIN_WIDTH: f32 = 140.;
/// The row at the top of the sidebar that switches between the folders and
/// what git says.
pub const SIDEBAR_SWITCH_HEIGHT: f32 = 30.;
pub(crate) const SIDEBAR_HEADER_HEIGHT: f32 = 30.;
/// The buttons at the right end of the row above the tree (New File, New
/// Folder): how wide and tall each is, and how far the last one is from
/// the sidebar's right edge.
pub(crate) const TREE_BUTTON_SIZE: f32 = 22.;
pub(crate) const TREE_BUTTONS_RIGHT: f32 = 8.;
/// What is always left for the text, however wide the sidebar and however
/// tall the panel under the text are dragged: the buttons at the end of
/// its row of tabs fit in it (six of them and a line, 213).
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
pub(crate) const TAB_BUTTON_HEIGHT: f32 = 30.;
/// The room at each side of the line between the split button of the
/// last pane and the buttons that hide and show the parts around the
/// text. The line itself is 1 wide.
pub(crate) const TAB_DIVIDER_MARGIN: f32 = 4.;

/// A button at the right end of the last pane's row of tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowButton {
    Preview,
    Split,
    Sessions,
    Editor,
    Terminal,
    Sidebar,
}

/// The horizontal middle of `button` in the last pane's row of tabs,
/// which ends at `row_right`: the preview button, the split button, a
/// line, then the sessions', the editor's, the terminal's and the
/// sidebar's, in the order of the parts they hide. (The other panes end
/// with their preview and split buttons.) While the editor is hidden the
/// last four are at the end of the assistant's row of tabs, which then
/// ends where the editor's did. For tests that click on them.
pub fn row_button_x(row_right: f32, button: RowButton) -> f32 {
    let from_right = match button {
        RowButton::Sidebar => 0.,
        RowButton::Terminal => 1.,
        RowButton::Editor => 2.,
        RowButton::Sessions => 3.,
        RowButton::Split => 4.,
        RowButton::Preview => 5.,
    };
    let divider = if matches!(button, RowButton::Split | RowButton::Preview) {
        1. + 2. * TAB_DIVIDER_MARGIN
    } else {
        0.
    };
    row_right - divider - TAB_BUTTON_WIDTH * (from_right + 0.5)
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
    menu_bar + SIDEBAR_SWITCH_HEIGHT + SIDEBAR_HEADER_HEIGHT + row_height() * (index as f32 + 0.5)
}

/// The middle of the button at `index` of the row above the tree (0 is New
/// File, 1 is New Folder), in a sidebar whose right edge is at
/// `sidebar_right`. For tests that click on them.
pub fn tree_button_center(index: usize, sidebar_right: f32, in_window_menu: bool) -> (f32, f32) {
    let menu_bar = if in_window_menu { MENU_BAR_HEIGHT } else { 0. };
    let from_right = TREE_BUTTONS_RIGHT + TREE_BUTTON_SIZE * (1.5 - index as f32);
    (
        sidebar_right - from_right,
        menu_bar + SIDEBAR_SWITCH_HEIGHT + SIDEBAR_HEADER_HEIGHT / 2.,
    )
}

/// Vertical centre of the in-window menu bar.
pub const MENU_BAR_CENTER_Y: f32 = MENU_BAR_HEIGHT / 2.;
