//! Norma: a small code editor.
//!
//! - [`model`] holds the logic and data, with no dependency on the UI. It is
//!   a crate of its own, `norma-model`, so that it cannot come to depend on
//!   it.
//! - [`ui`] draws the window and turns input into calls on the model.
//! - [`app`] wires up the actions, menus and shortcuts.

pub mod app;
pub mod ui;

pub use app::init;
pub use norma_model as model;
