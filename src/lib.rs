pub mod document;
pub mod file_ops;
pub mod file_tree;
pub mod file_view;
pub mod menus;
pub mod text_field;
pub mod tree_actions;
pub mod workspace;
pub mod workspace_file;

use gpui::{App, Context, Window};
use workspace::{
    AddFolder, Copy, OpenFolder, OpenWorkspace, Quit, SaveWorkspace, SaveWorkspaceAs, SelectAll,
    Workspace,
};

/// Sets up the menus, keyboard shortcuts and the actions behind them.
///
/// The actions are registered on the app, not on a view, so the menu items
/// and shortcuts work no matter what has keyboard focus.
pub fn init(cx: &mut App) {
    cx.bind_keys(menus::key_bindings());
    cx.set_menus(menus::menus());

    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.on_action(|_: &OpenFolder, cx| {
        in_workspace(cx, |workspace, window, cx| {
            workspace.prompt_for_folder(window, cx)
        })
    });
    cx.on_action(|_: &AddFolder, cx| {
        in_workspace(cx, |workspace, window, cx| {
            workspace.prompt_to_add_folders(window, cx)
        })
    });
    cx.on_action(|_: &OpenWorkspace, cx| {
        in_workspace(cx, |workspace, window, cx| {
            workspace.prompt_to_open_workspace(window, cx)
        })
    });
    cx.on_action(|_: &SaveWorkspace, cx| {
        in_workspace(cx, |workspace, window, cx| {
            workspace.save_workspace_or_prompt(window, cx)
        })
    });
    cx.on_action(|_: &SaveWorkspaceAs, cx| {
        in_workspace(cx, |workspace, window, cx| {
            workspace.prompt_to_save_workspace(window, cx)
        })
    });
    cx.on_action(|_: &Copy, cx| in_workspace(cx, |workspace, _, cx| workspace.copy(cx)));
    cx.on_action(|_: &SelectAll, cx| in_workspace(cx, |workspace, _, cx| workspace.select_all(cx)));
}

/// Runs `update` on the workspace window, once the current event is over.
///
/// Deferred because an action can arrive while the window is in the middle of
/// handling the click or key press that triggered it, and a window cannot be
/// updated again until that has finished.
fn in_workspace(
    cx: &mut App,
    update: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static,
) {
    cx.defer(|cx| {
        let workspace = cx
            .windows()
            .into_iter()
            .find_map(|window| window.downcast::<Workspace>());
        if let Some(workspace) = workspace {
            workspace.update(cx, update).ok();
        }
    });
}
