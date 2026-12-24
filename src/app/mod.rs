//! Application-wide setup: actions, menus and keyboard shortcuts.

pub mod actions;
mod icon;
pub mod menus;
mod shell_path;
mod system_menu;

pub use icon::show_in_dock;
pub use shell_path::take_shell_path;
pub use system_menu::keep_edit_menu_plain;

use crate::model::symbols::Query;
use crate::ui::{
    editor::Editor, settings::SettingsPanel, sidebar::SidebarView, workspace::Workspace,
};
use actions::*;
use gpui::{App, Context, Window};

/// Sets up the menus, keyboard shortcuts and the actions behind them.
///
/// The actions are registered on the app, not on a view, so the menu items
/// and shortcuts work no matter what has keyboard focus.
pub fn init(cx: &mut App) {
    cx.bind_keys(menus::key_bindings());
    cx.set_menus(menus::menus(menus::MenuState::default()));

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
    cx.on_action(|open: &OpenRecent, cx| {
        let entry = open.entry.clone();
        in_workspace(cx, |workspace, window, cx| {
            workspace.open_recent(entry, window, cx)
        })
    });
    cx.on_action(|_: &ClearRecent, cx| {
        in_workspace(cx, |workspace, _, cx| workspace.clear_recent(cx))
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
        in_workspace(cx, |workspace, _, cx| {
            let editor = workspace.editor().clone();
            editor.update(cx, |editor, cx| editor.toggle_word_wrap(cx));
            workspace.update_menus(cx);
        })
    });
    cx.on_action(|_: &ToggleWrapTabs, cx| {
        in_workspace(cx, |workspace, _, cx| {
            let editor = workspace.editor().clone();
            editor.update(cx, |editor, cx| editor.toggle_wrap_tabs(cx));
            workspace.update_menus(cx);
        })
    });

    // Zooming the text, in every window. Not through `in_editor`: from
    // the Settings window too, where nothing is typed by it.
    cx.on_action(|_: &ZoomIn, cx| in_zoom(cx, |editor, cx| editor.zoom(1, cx)));
    cx.on_action(|_: &ZoomOut, cx| in_zoom(cx, |editor, cx| editor.zoom(-1, cx)));
    cx.on_action(|_: &ResetZoom, cx| in_zoom(cx, |editor, cx| editor.reset_zoom(cx)));

    // Folding parts of the text away.
    cx.on_action(|_: &Fold, cx| in_editor(cx, |editor, window, cx| editor.fold(window, cx)));
    cx.on_action(|_: &Unfold, cx| in_editor(cx, |editor, window, cx| editor.unfold(window, cx)));
    cx.on_action(|_: &FoldAll, cx| in_editor(cx, |editor, window, cx| editor.fold_all(window, cx)));
    cx.on_action(|_: &UnfoldAll, cx| {
        in_editor(cx, |editor, window, cx| editor.unfold_all(window, cx))
    });

    // Going from place to place.
    cx.on_action(|_: &GoBack, cx| in_editor(cx, |editor, window, cx| editor.go_back(window, cx)));
    cx.on_action(|_: &GoForward, cx| {
        in_editor(cx, |editor, window, cx| editor.go_forward(window, cx))
    });
    cx.on_action(|_: &AddToChat, cx| {
        in_workspace(cx, |workspace, window, cx| {
            workspace.add_to_chat(window, cx)
        })
    });
    cx.on_action(|_: &CreateTaskFromChat, cx| {
        in_workspace(cx, |workspace, _, cx| workspace.create_task_from_chat(cx))
    });
    cx.on_action(|_: &FindInChat, cx| {
        in_workspace(cx, |workspace, _, cx| workspace.search_chats(false, cx))
    });
    cx.on_action(|_: &SearchChats, cx| {
        in_workspace(cx, |workspace, _, cx| workspace.search_chats(true, cx))
    });
    cx.on_action(|_: &GoToFile, cx| {
        in_workspace(cx, |workspace, window, cx| workspace.go_to_file(window, cx))
    });
    cx.on_action(|_: &GoToLine, cx| {
        in_workspace(cx, |workspace, window, cx| workspace.go_to_line(window, cx))
    });
    cx.on_action(|_: &GoToDefinition, cx| {
        in_workspace(cx, |workspace, window, cx| {
            workspace.go_to_symbol(Query::Definitions, window, cx)
        })
    });
    cx.on_action(|_: &GoToImplementations, cx| {
        in_workspace(cx, |workspace, window, cx| {
            workspace.go_to_symbol(Query::Implementations, window, cx)
        })
    });
    cx.on_action(|_: &GoToReferences, cx| {
        in_workspace(cx, |workspace, window, cx| {
            workspace.go_to_symbol(Query::References, window, cx)
        })
    });

    // What the sidebar shows, and the panel under the text.
    cx.on_action(|_: &ShowExplorer, cx| {
        in_workspace(cx, |workspace, _, cx| {
            workspace.show_in_sidebar(SidebarView::Explorer, cx)
        })
    });
    cx.on_action(|_: &ShowGit, cx| {
        in_workspace(cx, |workspace, _, cx| {
            workspace.show_in_sidebar(SidebarView::Git, cx)
        })
    });
    cx.on_action(|_: &FindInFiles, cx| {
        in_workspace(cx, |workspace, window, cx| {
            workspace.find_in_files(window, cx)
        })
    });
    cx.on_action(|_: &NewTerminal, cx| {
        in_workspace(cx, |workspace, window, cx| {
            workspace.new_terminal(window, cx)
        })
    });
    cx.on_action(|_: &ToggleTerminal, cx| {
        in_workspace(cx, |workspace, window, cx| {
            workspace.toggle_terminal(window, cx)
        })
    });

    // The parts of the window that are hidden and shown, and the
    // assistant, which is always there.
    cx.on_action(|_: &ToggleSessions, cx| {
        in_workspace(cx, |workspace, window, cx| {
            workspace.toggle_sessions(window, cx)
        })
    });
    cx.on_action(|_: &ToggleEditor, cx| {
        in_workspace(cx, |workspace, window, cx| {
            workspace.toggle_editor(window, cx)
        })
    });
    cx.on_action(|_: &NewChat, cx| {
        in_workspace(cx, |workspace, window, cx| workspace.new_chat(window, cx))
    });
    cx.on_action(|_: &ToggleSidebar, cx| {
        in_workspace(cx, |workspace, window, cx| {
            workspace.toggle_sidebar(window, cx)
        })
    });

    // What the user chooses for the whole app, in a window of its own.
    cx.on_action(|_: &OpenSettings, cx| {
        in_workspace(cx, |workspace, _, cx| workspace.open_settings(cx))
    });
    cx.on_action(|_: &SplitEditor, cx| {
        in_editor(cx, |editor, window, cx| editor.split(window, cx))
    });
    cx.on_action(|_: &OpenPreviewToSide, cx| {
        in_editor(cx, |editor, _, cx| editor.open_preview(cx))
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
/// event is over, whichever window is in front.
fn in_zoom(cx: &mut App, update: impl FnOnce(&mut Editor, &mut Context<Editor>) + 'static) {
    in_workspace(cx, |workspace, _, cx| {
        workspace
            .editor()
            .clone()
            .update(cx, |editor, cx| update(editor, cx));
    });
}

/// Runs `update` on the editor of the workspace window, once the current
/// event is over. Not while the Settings window is the one in front:
/// Undo chosen from the menu bar there is not meant for the file behind
/// it. (The shortcuts are stopped earlier, by the key bindings.) And not
/// while the editor is hidden: nothing is done to a text out of view.
fn in_editor(
    cx: &mut App,
    update: impl FnOnce(&mut Editor, &mut Window, &mut Context<Editor>) + 'static,
) {
    // What was the active window may have been closed since.
    let in_settings = cx.active_window().is_some_and(|window| {
        window.downcast::<SettingsPanel>().is_some() && cx.windows().contains(&window)
    });
    if in_settings {
        return;
    }
    in_workspace(cx, |workspace, window, cx| {
        if !workspace.editor_is_open() {
            return;
        }
        workspace
            .editor()
            .clone()
            .update(cx, |editor, cx| update(editor, window, cx));
    });
}
