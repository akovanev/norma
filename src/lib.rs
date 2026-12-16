//! Orion: a small code editor.
//!
//! - [`model`] holds the logic and data, with no dependency on the UI.
//! - [`ui`] draws the window and turns input into calls on the model.
//! - [`app`] wires up the actions, menus and shortcuts.

pub mod app;
pub mod model;
pub mod ui;

pub use app::init;
