//! Application-wide setup: actions, menus and keyboard shortcuts.

pub mod actions;
pub mod menus;

use crate::ui::{editor::Editor, workspace::Workspace};
use actions::*;
use gpui::{App, Context, Window};

/// Sets up the menus, keyboard shortcuts and the actions behind them.
///
/// The actions are registered on the app, not on a view, so the menu items
/// and shortcuts work no matter what has keyboard focus.
pub fn init(cx: &mut App) {
    cx.bind_keys(menus::key_bindings());
    cx.set_menus(menus::menus(false, false));

    cx.on_action(|_: &Quit, cx| {
        in_workspace(cx, |workspace, window, cx| {
            if workspace.may_close(window, cx) {
                cx.quit();
            }
        })
    });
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

    // Editing commands go to the editor wherever the focus is, so that they
    // work from the menu bar too.
    cx.on_action(|_: &Save, cx| in_editor(cx, |editor, window, cx| editor.save(window, cx)));
    cx.on_action(|_: &CloseFile, cx| {
        in_editor(cx, |editor, window, cx| editor.close_shown(window, cx))
    });
    cx.on_action(|_: &NextTab, cx| in_editor(cx, |editor, _, cx| editor.show_neighbour(1, cx)));
    cx.on_action(|_: &PreviousTab, cx| {
        in_editor(cx, |editor, _, cx| editor.show_neighbour(-1, cx))
    });
    cx.on_action(|_: &Undo, cx| in_editor(cx, |editor, window, cx| editor.undo(window, cx)));
    cx.on_action(|_: &Redo, cx| in_editor(cx, |editor, window, cx| editor.redo(window, cx)));
    cx.on_action(|_: &Cut, cx| in_editor(cx, |editor, window, cx| editor.cut(window, cx)));
    cx.on_action(|_: &Copy, cx| in_editor(cx, |editor, _, cx| editor.copy(cx)));
    cx.on_action(|_: &Paste, cx| in_editor(cx, |editor, window, cx| editor.paste(window, cx)));
    cx.on_action(|_: &SelectAll, cx| in_editor(cx, |editor, _, cx| editor.select_all(cx)));
    cx.on_action(|_: &Find, cx| in_editor(cx, |editor, window, cx| editor.open_find(window, cx)));
    cx.on_action(|_: &Replace, cx| {
        in_editor(cx, |editor, window, cx| editor.open_replace(window, cx))
    });
    cx.on_action(|_: &FindNext, cx| {
        in_editor(cx, |editor, window, cx| editor.find_next(window, cx))
    });
    cx.on_action(|_: &FindPrevious, cx| {
        in_editor(cx, |editor, window, cx| editor.find_previous(window, cx))
    });
    cx.on_action(|_: &CloseFind, cx| {
        in_editor(cx, |editor, window, cx| editor.close_find(window, cx))
    });

    // How the editor is laid out. The two that are on or off show it with
    // a tick in the menu, which is made again when they change.
    cx.on_action(|_: &ToggleWordWrap, cx| {
        in_editor(cx, |editor, _, cx| {
            editor.toggle_word_wrap(cx);
            cx.set_menus(menus::menus(editor.wraps_words(), editor.wraps_tabs()));
        })
    });
    cx.on_action(|_: &ToggleWrapTabs, cx| {
        in_editor(cx, |editor, _, cx| {
            editor.toggle_wrap_tabs(cx);
            cx.set_menus(menus::menus(editor.wraps_words(), editor.wraps_tabs()));
        })
    });
    cx.on_action(|_: &SplitEditor, cx| {
        in_editor(cx, |editor, window, cx| editor.split(window, cx))
    });
    cx.on_action(|_: &FocusNextPane, cx| {
        in_editor(cx, |editor, window, cx| {
            editor.focus_neighbour_pane(1, window, cx)
        })
    });
    cx.on_action(|_: &FocusPreviousPane, cx| {
        in_editor(cx, |editor, window, cx| {
            editor.focus_neighbour_pane(-1, window, cx)
        })
    });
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

/// Runs `update` on the editor of the workspace window, once the current
/// event is over.
fn in_editor(
    cx: &mut App,
    update: impl FnOnce(&mut Editor, &mut Window, &mut Context<Editor>) + 'static,
) {
    in_workspace(cx, |workspace, window, cx| {
        workspace
            .editor()
            .clone()
            .update(cx, |editor, cx| update(editor, window, cx));
    });
}
