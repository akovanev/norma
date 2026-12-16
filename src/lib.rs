pub mod document;
pub mod file_tree;
pub mod file_view;
pub mod menus;
pub mod workspace;

use gpui::App;
use workspace::{OpenFolder, Quit, Workspace};

/// Sets up the menus, keyboard shortcuts and the actions behind them.
///
/// The actions are registered on the app, not on a view, so the menu items
/// and shortcuts work no matter what has keyboard focus.
pub fn init(cx: &mut App) {
    cx.bind_keys(menus::key_bindings());
    cx.set_menus(menus::menus());

    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.on_action(|_: &OpenFolder, cx| {
        // Deferred: the action can arrive while the window is in the middle
        // of handling the click or key press that triggered it, and a window
        // cannot be updated again until that has finished.
        cx.defer(|cx| {
            let workspace = cx
                .windows()
                .into_iter()
                .find_map(|window| window.downcast::<Workspace>());
            if let Some(workspace) = workspace {
                workspace
                    .update(cx, |workspace, window, cx| {
                        workspace.prompt_for_folder(window, cx)
                    })
                    .ok();
            }
        });
    });
}
