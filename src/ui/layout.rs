//! Sizes of the fixed parts of the window.

pub(crate) const SIDEBAR_WIDTH: f32 = 260.;
pub(crate) const SIDEBAR_HEADER_HEIGHT: f32 = 30.;
pub(crate) const ROW_HEIGHT: f32 = 22.;
pub(crate) const INDENT: f32 = 12.;
pub(crate) const MENU_BAR_HEIGHT: f32 = 28.;

/// Vertical centre of the tree row at `index`, before any scrolling. For
/// tests that click on rows.
pub fn row_center_y(index: usize, in_window_menu: bool) -> f32 {
    let menu_bar = if in_window_menu { MENU_BAR_HEIGHT } else { 0. };
    menu_bar + SIDEBAR_HEADER_HEIGHT + ROW_HEIGHT * (index as f32 + 0.5)
}

/// Vertical centre of the in-window menu bar.
pub const MENU_BAR_CENTER_Y: f32 = MENU_BAR_HEIGHT / 2.;
