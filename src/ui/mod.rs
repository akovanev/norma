//! The window and everything drawn in it.

pub mod assistant;
pub mod editor;
mod field;
pub mod git_view;
pub mod icons;
pub mod issues_view;
pub mod layout;
mod markdown_view;
mod menu_bar;
mod navigate;
pub mod palette;
pub mod projects;
pub mod recent;
mod resize;
mod run_changes;
pub mod search_view;
pub mod settings;
pub mod sidebar;
pub mod sides;
mod switcher;
pub mod tasks_pane;
pub mod terminal;
pub mod text_box;
pub(crate) mod theme;
pub mod tree_actions;
pub mod workspace;
pub(crate) mod zoom;

use gpui::{Context, PromptLevel, Window};

/// Tells the user about something that went wrong, in a system alert.
pub(crate) fn alert<T: 'static>(
    message: &str,
    detail: &str,
    window: &mut Window,
    cx: &mut Context<T>,
) {
    let answer = window.prompt(PromptLevel::Critical, message, Some(detail), &["OK"], cx);
    // Nothing depends on the answer, but the alert is kept waited on until
    // it is closed.
    cx.spawn(async move |_, _| {
        answer.await.ok();
    })
    .detach();
}
