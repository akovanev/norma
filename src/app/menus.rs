//! Application menus and keyboard shortcuts.

use gpui::{KeyBinding, Menu, MenuItem, NoAction, OsAction};

use super::actions::*;
use crate::model::recent::Entry;

/// What the menus show with a tick, and what was opened lately.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MenuState {
    pub word_wrap: bool,
    pub wrap_tabs: bool,
    /// File → Open Recent, newest first.
    pub recent: Vec<Entry>,
    /// No provider of the assistant is set up: what gives it something
    /// (Add to Chat) or asks its model (Create Task from Chat) is greyed
    /// out. Finding in chats stays.
    pub no_assistant: bool,
}

pub fn key_bindings() -> Vec<KeyBinding> {
    let mac = cfg!(target_os = "macos");
    // The main modifier is Cmd on macOS and Ctrl elsewhere.
    let main = |mac_keys: &'static str, other_keys: &'static str| {
        if mac { mac_keys } else { other_keys }
    };
    let save = main("cmd-s", "ctrl-s");
    let undo = main("cmd-z", "ctrl-z");
    let redo = main("cmd-shift-z", "ctrl-y");
    let cut = main("cmd-x", "ctrl-x");
    let copy = main("cmd-c", "ctrl-c");
    let paste = main("cmd-v", "ctrl-v");
    let select_all = main("cmd-a", "ctrl-a");

    let mut bindings = vec![
        KeyBinding::new(main("cmd-o", "ctrl-o"), OpenFolder, None),
        KeyBinding::new(save, Save, None),
        KeyBinding::new(main("cmd-w", "ctrl-w"), CloseFile, None),
        KeyBinding::new("ctrl-tab", NextTab, None),
        KeyBinding::new("ctrl-shift-tab", PreviousTab, None),
        KeyBinding::new(main("cmd-alt-right", "ctrl-pagedown"), NextTab, None),
        KeyBinding::new(main("cmd-alt-left", "ctrl-pageup"), PreviousTab, None),
        KeyBinding::new(undo, Undo, None),
        KeyBinding::new(redo, Redo, None),
        KeyBinding::new(cut, Cut, None),
        KeyBinding::new(copy, Copy, None),
        KeyBinding::new(paste, Paste, None),
        KeyBinding::new(select_all, SelectAll, None),
        KeyBinding::new(main("cmd-f", "ctrl-f"), Find, None),
        KeyBinding::new(main("cmd-shift-j", "ctrl-shift-j"), SearchChats, None),
        KeyBinding::new(
            main("cmd-shift-t", "ctrl-shift-t"),
            CreateTaskFromChat,
            None,
        ),
        KeyBinding::new(main("cmd-alt-f", "ctrl-h"), Replace, None),
        KeyBinding::new(main("cmd-g", "f3"), FindNext, None),
        KeyBinding::new(main("cmd-shift-g", "shift-f3"), FindPrevious, None),
        KeyBinding::new("alt-z", ToggleWordWrap, None),
        KeyBinding::new(main("cmd-alt-[", "ctrl-shift-["), Fold, None),
        KeyBinding::new(main("cmd-alt-]", "ctrl-shift-]"), Unfold, None),
        KeyBinding::new(main("cmd-k cmd-0", "ctrl-k ctrl-0"), FoldAll, None),
        KeyBinding::new(main("cmd-k cmd-j", "ctrl-k ctrl-j"), UnfoldAll, None),
        KeyBinding::new(main("cmd-\\", "ctrl-\\"), SplitEditor, None),
        KeyBinding::new(main("cmd-k v", "ctrl-k v"), OpenPreviewToSide, None),
        KeyBinding::new("ctrl-`", ToggleTerminal, None),
        KeyBinding::new("ctrl-shift-`", NewTerminal, None),
        KeyBinding::new(main("cmd-shift-e", "ctrl-shift-e"), ShowExplorer, None),
        KeyBinding::new("ctrl-shift-g", ShowGit, None),
        KeyBinding::new(main("cmd-shift-f", "ctrl-shift-f"), FindInFiles, None),
        KeyBinding::new(main("cmd-,", "ctrl-,"), OpenSettings, None),
        KeyBinding::new(main("cmd-alt-b", "ctrl-alt-b"), ToggleSessions, None),
        KeyBinding::new(main("cmd-shift-b", "ctrl-shift-b"), ToggleEditor, None),
        KeyBinding::new(main("cmd-b", "ctrl-b"), ToggleSidebar, None),
        // As VS Code has them. On macOS Ctrl+Shift+- comes as Ctrl+_.
        KeyBinding::new(main("ctrl--", "alt-left"), GoBack, None),
        KeyBinding::new(main("ctrl-_", "alt-right"), GoForward, None),
        KeyBinding::new(main("cmd-p", "ctrl-p"), GoToFile, None),
        // Cmd/Ctrl and = or + (Shift and =, which macOS reports as +).
        KeyBinding::new(main("cmd-=", "ctrl-="), ZoomIn, None),
        KeyBinding::new(main("cmd-+", "ctrl-+"), ZoomIn, None),
        KeyBinding::new(main("cmd--", "ctrl--"), ZoomOut, None),
        KeyBinding::new(main("cmd-0", "ctrl-0"), ResetZoom, None),
        KeyBinding::new("f12", GoToDefinition, None),
        KeyBinding::new(main("cmd-f12", "ctrl-f12"), GoToImplementations, None),
        KeyBinding::new("shift-f12", GoToReferences, None),
        KeyBinding::new("ctrl-g", GoToLine, None),
        // Two keys, one after the other.
        KeyBinding::new(
            main("cmd-k cmd-right", "ctrl-k ctrl-right"),
            FocusNextPane,
            None,
        ),
        KeyBinding::new(
            main("cmd-k cmd-left", "ctrl-k ctrl-left"),
            FocusPreviousPane,
            None,
        ),
    ];
    if mac {
        bindings.push(KeyBinding::new("cmd-q", Quit, None));
    } else {
        bindings.push(KeyBinding::new("ctrl-shift-z", Redo, None));
    }

    // While a name is being typed in the sidebar, the shortcuts that act on
    // the text of the file do nothing instead.
    let typing_a_name = Some("NameInput");
    for keys in [undo, redo, cut, copy, paste, select_all] {
        bindings.push(KeyBinding::new(keys, NoAction, typing_a_name));
    }

    // While typing what to find, undoing does nothing; cutting, copying
    // and selecting all are the field's own, and pasting goes into it.
    for keys in [undo, redo] {
        bindings.push(KeyBinding::new(keys, NoAction, Some("FindInput")));
    }
    // And in the box Go to File and Go to Line are typed in, where pasting
    // goes into the box.
    for keys in [undo, redo, cut, copy, select_all] {
        bindings.push(KeyBinding::new(keys, NoAction, Some("PaletteInput")));
    }
    // And in the name of a new project, where pasting goes into the name.
    for keys in [undo, redo, cut, copy, select_all] {
        bindings.push(KeyBinding::new(keys, NoAction, Some("NewProjectForm")));
    }
    // And while typing the message of a commit, where pasting goes into
    // the message.
    for keys in [undo, redo, cut, copy, select_all] {
        bindings.push(KeyBinding::new(keys, NoAction, Some("CommitMessage")));
    }
    // And while typing the title of an issue, where pasting goes into
    // the title.
    for keys in [undo, redo, cut, copy, select_all] {
        bindings.push(KeyBinding::new(keys, NoAction, Some("IssueInput")));
    }
    // And in the field of Find in Files, which cuts, copies, pastes and
    // selects all in its own text.
    for keys in [undo, redo] {
        bindings.push(KeyBinding::new(keys, NoAction, Some("SearchInput")));
    }

    // In a terminal the keys are the shell's. Where the main modifier is
    // Ctrl, that is all of the shortcuts above: Ctrl+C there stops a
    // program. Copy and paste are then on Ctrl+Shift, as terminals have it.
    let terminal = Some("Terminal");
    if !mac {
        for keys in [
            "ctrl-o", "ctrl-s", "ctrl-w", "ctrl-f", "ctrl-h", "ctrl-\\", "ctrl-b", undo, redo, cut,
            copy, paste, select_all,
        ] {
            bindings.push(KeyBinding::new(keys, NoAction, terminal));
        }
        bindings.push(KeyBinding::new("ctrl-shift-c", Copy, terminal));
        bindings.push(KeyBinding::new("ctrl-shift-v", Paste, terminal));
        // Ctrl+P is the shell's history, Alt and the arrows go by words,
        // and Ctrl+Shift+F is whatever the program running there makes of
        // it.
        // The keys that zoom are the shell's there too (Ctrl+- is below,
        // for every system): Cmd zooms on macOS.
        for keys in [
            "ctrl-p",
            "ctrl-shift-f",
            "ctrl-shift-j",
            "ctrl-shift-t",
            "alt-left",
            "alt-right",
            "ctrl-=",
            "ctrl-+",
            "ctrl-0",
        ] {
            bindings.push(KeyBinding::new(keys, NoAction, terminal));
        }
    }
    // Ctrl+G and Ctrl+- mean something to programs in a terminal (nano's
    // help, Emacs's quit), on macOS too, and F12 and its kin are the
    // shell's there as well.
    for keys in [
        "ctrl-g",
        "ctrl--",
        "ctrl-_",
        "f12",
        "shift-f12",
        main("cmd-f12", "ctrl-f12"),
    ] {
        bindings.push(KeyBinding::new(keys, NoAction, terminal));
    }

    // The Settings window is closed as a file is, or with Escape. The
    // shortcuts that change the text do nothing there: the file is in the
    // window behind it.
    let settings = Some("Settings");
    for keys in [undo, redo, cut, copy, paste, select_all] {
        bindings.push(KeyBinding::new(keys, NoAction, settings));
    }
    bindings.push(KeyBinding::new(
        main("cmd-w", "ctrl-w"),
        CloseSettings,
        settings,
    ));
    bindings.push(KeyBinding::new("escape", CloseSettings, settings));

    // Keys that mean something only while the text has the focus.
    let editor = Some("Editor");
    bindings.extend(caret_bindings(editor, mac));
    bindings.extend([
        KeyBinding::new("enter", Newline, editor),
        KeyBinding::new("shift-enter", Newline, editor),
        KeyBinding::new("tab", Indent, editor),
        KeyBinding::new("shift-tab", Outdent, editor),
        KeyBinding::new("escape", CloseFind, editor),
        KeyBinding::new("pageup", PageUp, editor),
        KeyBinding::new("pagedown", PageDown, editor),
        KeyBinding::new("shift-pageup", SelectPageUp, editor),
        KeyBinding::new("shift-pagedown", SelectPageDown, editor),
        KeyBinding::new(if mac { "cmd-l" } else { "ctrl-l" }, AddToChat, editor),
        // In the editor Find is the file's; in the assistant, the chat's.
        KeyBinding::new(
            if mac { "cmd-f" } else { "ctrl-f" },
            FindInChat,
            Some("AssistantInput"),
        ),
    ]);

    // A message to the assistant is typed with the same keys, except
    // that Enter sends it and Escape stops the answer.
    let message = Some("AssistantInput");
    bindings.extend(caret_bindings(message, mac));
    bindings.extend([
        KeyBinding::new("enter", SendMessage, message),
        KeyBinding::new("shift-enter", Newline, message),
        KeyBinding::new("escape", StopAgent, message),
    ]);
    // The summary or description of a task is typed with the same keys, except
    // that Escape puts it away unkept and Cmd/Ctrl+Enter keeps it, as
    // Save does.
    let issue_text = Some("IssueText");
    bindings.extend(caret_bindings(issue_text, mac));
    bindings.extend([
        KeyBinding::new("enter", Newline, issue_text),
        KeyBinding::new("shift-enter", Newline, issue_text),
        KeyBinding::new("escape", CancelEdit, issue_text),
        KeyBinding::new(main("cmd-enter", "ctrl-enter"), ConfirmEdit, issue_text),
    ]);
    // The title of a new subtask, typed in its task's tab, is one line:
    // Enter adds it, as Save does, and Escape puts it away.
    let subtask_title = Some("SubtaskTitle");
    bindings.extend(caret_bindings(subtask_title, mac));
    bindings.extend([
        KeyBinding::new("enter", ConfirmEdit, subtask_title),
        KeyBinding::new("shift-enter", ConfirmEdit, subtask_title),
        KeyBinding::new("escape", CancelEdit, subtask_title),
        KeyBinding::new(main("cmd-enter", "ctrl-enter"), ConfirmEdit, subtask_title),
    ]);
    // And in the rest of a task's tab, while its field is without the
    // keyboard: the field still open is put away or kept.
    let issue = Some("Issue");
    bindings.extend([
        KeyBinding::new("escape", CancelEdit, issue),
        KeyBinding::new(main("cmd-enter", "ctrl-enter"), ConfirmEdit, issue),
    ]);
    // While the menu of commands over the message shows some, the arrows
    // move through it, Tab and Enter take from it and Escape puts it
    // away. After those of the message, so these win.
    let commands = Some("CommandMenu");
    bindings.extend([
        KeyBinding::new("up", PreviousCommand, commands),
        KeyBinding::new("down", NextCommand, commands),
        KeyBinding::new("tab", AcceptCommand, commands),
        KeyBinding::new("enter", RunCommand, commands),
        KeyBinding::new("escape", CloseCommands, commands),
    ]);
    bindings
}

/// The application menus. macOS shows them in the system menu bar; elsewhere
/// the workspace draws them at the top of the window. `state` is what is
/// on, which those items show with a tick.
pub fn menus(state: MenuState) -> Vec<Menu> {
    let mut file = vec![
        MenuItem::action("Open Folder…", OpenFolder),
        MenuItem::action("Add Folder to Workspace…", AddFolder),
        MenuItem::separator(),
        MenuItem::action("Save", Save),
        MenuItem::action("Close File", CloseFile),
        MenuItem::separator(),
        MenuItem::action("Open Workspace…", OpenWorkspace),
        MenuItem::action("Save Workspace", SaveWorkspace),
        MenuItem::action("Save Workspace As…", SaveWorkspaceAs),
        // Last, so that the items above stay where they are.
        MenuItem::separator(),
        MenuItem::submenu(Menu::new("Open Recent").items(recent_items(&state.recent))),
    ];
    let edit = Menu::new("Edit").items([
        MenuItem::os_action("Undo", Undo, OsAction::Undo),
        MenuItem::os_action("Redo", Redo, OsAction::Redo),
        MenuItem::separator(),
        MenuItem::os_action("Cut", Cut, OsAction::Cut),
        MenuItem::os_action("Copy", Copy, OsAction::Copy),
        MenuItem::os_action("Paste", Paste, OsAction::Paste),
        MenuItem::os_action("Select All", SelectAll, OsAction::SelectAll),
        MenuItem::separator(),
        MenuItem::action("Find…", Find),
        MenuItem::action("Replace…", Replace),
        MenuItem::action("Find Next", FindNext),
        MenuItem::action("Find Previous", FindPrevious),
        MenuItem::separator(),
        MenuItem::action("Find in Files", FindInFiles),
    ]);
    let view = Menu::new("View").items([
        MenuItem::action("Word Wrap", ToggleWordWrap).checked(state.word_wrap),
        MenuItem::action("Wrap Tabs", ToggleWrapTabs).checked(state.wrap_tabs),
        MenuItem::separator(),
        MenuItem::action("Fold", Fold),
        MenuItem::action("Unfold", Unfold),
        MenuItem::action("Fold All", FoldAll),
        MenuItem::action("Unfold All", UnfoldAll),
        MenuItem::separator(),
        MenuItem::action("Split Editor Right", SplitEditor),
        MenuItem::action("Open Preview to the Side", OpenPreviewToSide),
        MenuItem::separator(),
        MenuItem::action("Sidebar", ToggleSidebar),
        MenuItem::action("Explorer", ShowExplorer),
        MenuItem::action("Source Control", ShowGit),
        MenuItem::action("Terminal", ToggleTerminal),
        MenuItem::action("Sessions", ToggleSessions),
        MenuItem::action("Editor", ToggleEditor),
        // Last, so that the items above stay where they are.
        MenuItem::separator(),
        MenuItem::action("Zoom In", ZoomIn),
        MenuItem::action("Zoom Out", ZoomOut),
        MenuItem::action("Reset Zoom", ResetZoom),
    ]);
    let go = Menu::new("Go").items([
        MenuItem::action("Back", GoBack),
        MenuItem::action("Forward", GoForward),
        MenuItem::separator(),
        MenuItem::action("Go to File…", GoToFile),
        MenuItem::separator(),
        MenuItem::action("Go to Definition", GoToDefinition),
        MenuItem::action("Go to Implementations", GoToImplementations),
        MenuItem::action("Go to References", GoToReferences),
        MenuItem::separator(),
        MenuItem::action("Go to Line…", GoToLine),
    ]);
    // After Go, so that the menus before it stay where they are.
    let chat = Menu::new("Chat").items([
        MenuItem::action("Add to Chat", AddToChat).disabled(state.no_assistant),
        MenuItem::separator(),
        MenuItem::action("Find in Chat…", FindInChat),
        MenuItem::action("Search All Chats…", SearchChats),
        // Last, so that the items above stay where they are.
        MenuItem::separator(),
        MenuItem::action("Create Task from Chat", CreateTaskFromChat).disabled(state.no_assistant),
    ]);
    let settings = MenuItem::action("Settings…", OpenSettings);
    if cfg!(target_os = "macos") {
        vec![
            // On macOS the first menu is the application menu, which is
            // where the settings are looked for.
            Menu::new("Norma").items([
                settings,
                MenuItem::separator(),
                MenuItem::action("Quit Norma", Quit),
            ]),
            Menu::new("File").items(file),
            edit,
            view,
            go,
            chat,
        ]
    } else {
        // Without an application menu, they are at the end of File.
        file.extend([
            MenuItem::separator(),
            settings,
            MenuItem::separator(),
            MenuItem::action("Exit", Quit),
        ]);
        vec![Menu::new("File").items(file), edit, view, go, chat]
    }
}

/// The items of File → Open Recent: what was opened lately, each by
/// its name and where it is, then the item that forgets them.
fn recent_items(recent: &[Entry]) -> Vec<MenuItem> {
    let home = std::env::home_dir();
    let mut items: Vec<MenuItem> = recent
        .iter()
        .map(|entry| {
            let open = OpenRecent {
                entry: entry.clone(),
            };
            // The name first: a long path is cut at its end.
            let label = format!("{} — {}", entry.name(), entry.location(home.as_deref()));
            MenuItem::action(label, open)
        })
        .collect();
    if !items.is_empty() {
        items.push(MenuItem::separator());
    }
    items.push(MenuItem::action("Clear Recently Opened", ClearRecent).disabled(recent.is_empty()));
    items
}

/// The keys that move the caret and delete, wherever text of several
/// lines is typed: in a file, and in a message to the assistant.
fn caret_bindings(context: Option<&'static str>, mac: bool) -> Vec<KeyBinding> {
    let mut bindings = vec![
        KeyBinding::new("backspace", Backspace, context),
        KeyBinding::new("shift-backspace", Backspace, context),
        KeyBinding::new("delete", Delete, context),
        KeyBinding::new("left", MoveLeft, context),
        KeyBinding::new("right", MoveRight, context),
        KeyBinding::new("up", MoveUp, context),
        KeyBinding::new("down", MoveDown, context),
        KeyBinding::new("shift-left", SelectLeft, context),
        KeyBinding::new("shift-right", SelectRight, context),
        KeyBinding::new("shift-up", SelectUp, context),
        KeyBinding::new("shift-down", SelectDown, context),
        KeyBinding::new("home", MoveToLineStart, context),
        KeyBinding::new("end", MoveToLineEnd, context),
        KeyBinding::new("shift-home", SelectToLineStart, context),
        KeyBinding::new("shift-end", SelectToLineEnd, context),
    ];
    if mac {
        bindings.extend([
            KeyBinding::new("alt-backspace", DeleteWordLeft, context),
            KeyBinding::new("alt-delete", DeleteWordRight, context),
            KeyBinding::new("alt-left", MoveWordLeft, context),
            KeyBinding::new("alt-right", MoveWordRight, context),
            KeyBinding::new("alt-shift-left", SelectWordLeft, context),
            KeyBinding::new("alt-shift-right", SelectWordRight, context),
            KeyBinding::new("cmd-left", MoveToLineStart, context),
            KeyBinding::new("cmd-right", MoveToLineEnd, context),
            KeyBinding::new("cmd-shift-left", SelectToLineStart, context),
            KeyBinding::new("cmd-shift-right", SelectToLineEnd, context),
            KeyBinding::new("cmd-up", MoveToStart, context),
            KeyBinding::new("cmd-down", MoveToEnd, context),
            KeyBinding::new("cmd-shift-up", SelectToStart, context),
            KeyBinding::new("cmd-shift-down", SelectToEnd, context),
        ]);
    } else {
        bindings.extend([
            KeyBinding::new("ctrl-backspace", DeleteWordLeft, context),
            KeyBinding::new("ctrl-delete", DeleteWordRight, context),
            KeyBinding::new("ctrl-left", MoveWordLeft, context),
            KeyBinding::new("ctrl-right", MoveWordRight, context),
            KeyBinding::new("ctrl-shift-left", SelectWordLeft, context),
            KeyBinding::new("ctrl-shift-right", SelectWordRight, context),
            KeyBinding::new("ctrl-home", MoveToStart, context),
            KeyBinding::new("ctrl-end", MoveToEnd, context),
            KeyBinding::new("ctrl-shift-home", SelectToStart, context),
            KeyBinding::new("ctrl-shift-end", SelectToEnd, context),
        ]);
    }
    bindings
}
