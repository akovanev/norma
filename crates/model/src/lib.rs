//! What the app knows and does, independent of how it is shown. Nothing in
//! here uses the UI framework, so all of it can be tested without a window.

pub mod agent;
pub mod buffer;
pub mod chat_export;
pub mod chats;
pub mod code_link;
pub mod diff;
pub mod file_icon;
pub mod file_list;
pub mod file_ops;
pub mod file_tree;
pub mod find;
pub mod fold;
pub mod follow;
pub mod fuzzy;
pub mod git;
pub mod history;
pub mod markdown;
pub mod mermaid;
pub mod openapi;
pub mod orchestration;
pub mod paths;
pub mod recent;
pub mod session;
pub mod settings;
pub mod slash;
pub mod svg;
pub mod symbols;
pub mod syntax;
pub mod terminal;
pub mod text_area;
pub mod text_field;
pub mod text_search;
pub mod watch;
pub mod workspace_file;
pub mod wrap;
