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
/// the sidebar's right edge, the line along it included.
pub(crate) const TREE_BUTTON_SIZE: f32 = 22.;
pub(crate) const TREE_BUTTONS_RIGHT: f32 = 9.;
/// What is always left for the text, however wide the sidebar and however
/// tall the panel under the text are dragged.
pub(crate) const EDITOR_MIN_WIDTH: f32 = 200.;
pub(crate) const EDITOR_MIN_HEIGHT: f32 = 100.;
/// The narrowest a pane of the editor is dragged to.
pub(crate) const PANE_MIN_WIDTH: f32 = 120.;
/// How tall the panel under the text is until it is dragged.
pub const PANEL_HEIGHT: f32 = 220.;
pub(crate) const PANEL_MIN_HEIGHT: f32 = 80.;
/// The row at the top of the panel, with its tabs and buttons.
pub const PANEL_HEADER_HEIGHT: f32 = 30.;
/// How wide the assistant, to the right of the text, is until it is
/// dragged.
pub const ASSISTANT_WIDTH: f32 = 380.;
pub(crate) const ASSISTANT_MIN_WIDTH: f32 = 280.;
pub(crate) const ROW_HEIGHT: f32 = 22.;
pub(crate) const INDENT: f32 = 12.;
pub(crate) const MENU_BAR_HEIGHT: f32 = 28.;

/// The box at the top of the text that a file, a line or a place is
/// chosen in: how wide it is, how tall each of its rows is, how many show
/// at once, and how far below the top of the text it is.
pub const PALETTE_WIDTH: f32 = 560.;
pub const PALETTE_ROW_HEIGHT: f32 = 24.;
pub const PALETTE_ROWS: usize = 12;
pub const PALETTE_TOP: f32 = 6.;

/// How wide the button at the end of a pane's row of tabs is.
pub const TAB_BUTTON_WIDTH: f32 = 34.;

/// The Settings window, which is not resized.
pub const SETTINGS_SIZE: (f32, f32) = (440., 230.);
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

/// Vertical centre of the tree row at `index`, before any scrolling. For
/// tests that click on rows.
pub fn row_center_y(index: usize, in_window_menu: bool) -> f32 {
    let menu_bar = if in_window_menu { MENU_BAR_HEIGHT } else { 0. };
    menu_bar + SIDEBAR_SWITCH_HEIGHT + SIDEBAR_HEADER_HEIGHT + ROW_HEIGHT * (index as f32 + 0.5)
}

/// The middle of the button at `index` of the row above the tree (0 is New
/// File, 1 is New Folder), in a sidebar `sidebar_width` wide. For tests
/// that click on them.
pub fn tree_button_center(index: usize, sidebar_width: f32, in_window_menu: bool) -> (f32, f32) {
    let menu_bar = if in_window_menu { MENU_BAR_HEIGHT } else { 0. };
    let from_right = TREE_BUTTONS_RIGHT + TREE_BUTTON_SIZE * (1.5 - index as f32);
    (
        sidebar_width - from_right,
        menu_bar + SIDEBAR_SWITCH_HEIGHT + SIDEBAR_HEADER_HEIGHT / 2.,
    )
}

/// Vertical centre of the in-window menu bar.
pub const MENU_BAR_CENTER_Y: f32 = MENU_BAR_HEIGHT / 2.;
