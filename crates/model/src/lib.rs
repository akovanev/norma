//! What the app knows and does, independent of how it is shown. Nothing in
//! here uses the UI framework, so all of it can be tested without a window.

pub mod buffer;
pub mod diff;
pub mod file_icon;
pub mod file_ops;
pub mod file_tree;
pub mod find;
pub mod fold;
pub mod git;
pub mod paths;
pub mod session;
pub mod settings;
pub mod syntax;
pub mod terminal;
pub mod text_field;
pub mod watch;
pub mod workspace_file;
pub mod wrap;
