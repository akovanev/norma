//! Sizes of the fixed parts of the window.

/// How wide the sidebar is until it is dragged wider or narrower.
pub const SIDEBAR_WIDTH: f32 = 260.;
pub(crate) const SIDEBAR_MIN_WIDTH: f32 = 140.;
/// The row at the top of the sidebar that switches between the folders and
/// what git says.
pub const SIDEBAR_SWITCH_HEIGHT: f32 = 30.;
pub(crate) const SIDEBAR_HEADER_HEIGHT: f32 = 30.;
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
pub(crate) const ROW_HEIGHT: f32 = 22.;
pub(crate) const INDENT: f32 = 12.;
pub(crate) const MENU_BAR_HEIGHT: f32 = 28.;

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

/// Vertical centre of the in-window menu bar.
pub const MENU_BAR_CENTER_Y: f32 = MENU_BAR_HEIGHT / 2.;
