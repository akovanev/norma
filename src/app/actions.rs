//! Everything the user can ask the app to do from a menu or a shortcut.

use gpui::actions;

// Reach the app wherever the keyboard focus is.
actions!(
    norma,
    [
        OpenFolder,
        AddFolder,
        OpenWorkspace,
        SaveWorkspace,
        SaveWorkspaceAs,
        Quit,
        Save,
        CloseFile,
        NextTab,
        PreviousTab,
        Undo,
        Redo,
        Cut,
        Copy,
        Paste,
        SelectAll,
        Find,
        Replace,
        FindNext,
        FindPrevious,
        CloseFind,
        ToggleWordWrap,
        ToggleWrapTabs,
        SplitEditor,
        FocusNextPane,
        FocusPreviousPane,
        OpenSettings,
        NewTerminal,
        ToggleTerminal,
        ShowExplorer,
        ShowGit,
        FindInFiles,
        ToggleSessions,
        ToggleEditor,
        NewChat,
        ToggleSidebar
    ]
);

// In the assistant, while a message is being typed.
actions!(
    assistant,
    [
        SendMessage,
        StopAgent,
        // The menu of commands over the message.
        PreviousCommand,
        NextCommand,
        AcceptCommand,
        RunCommand,
        CloseCommands
    ]
);

// In the Settings window, which is closed by keys of its own.
actions!(settings, [CloseSettings]);

// Keys in the editor, which only mean something while it has the focus.
actions!(
    editor,
    [
        Backspace,
        Delete,
        DeleteWordLeft,
        DeleteWordRight,
        Newline,
        Indent,
        Outdent,
        MoveLeft,
        MoveRight,
        MoveWordLeft,
        MoveWordRight,
        MoveToLineStart,
        MoveToLineEnd,
        MoveToStart,
        MoveToEnd,
        MoveUp,
        MoveDown,
        PageUp,
        PageDown,
        SelectLeft,
        SelectRight,
        SelectWordLeft,
        SelectWordRight,
        SelectToLineStart,
        SelectToLineEnd,
        SelectToStart,
        SelectToEnd,
        SelectUp,
        SelectDown,
        SelectPageUp,
        SelectPageDown
    ]
);

// Going from place to place: the Go menu. They reach the app wherever the
// keyboard focus is, as the first ones do.
actions!(
    norma,
    [
        GoBack,
        GoForward,
        GoToFile,
        GoToDefinition,
        GoToImplementations,
        GoToReferences,
        GoToLine
    ]
);

// The Chat menu: lines of the file shown given to the assistant's
// message (the selection's, or the part under the caret,
// `editor/chat.rs`), and searching what was said (`assistant/search.rs`).
actions!(
    norma,
    [AddToChat, CreateTaskFromChat, FindInChat, SearchChats]
);

// Folding parts of the text away under their first line. They reach the
// app wherever the keyboard focus is, as the first ones do.
actions!(norma, [Fold, Unfold, FoldAll, UnfoldAll]);

// Drawing the text larger and smaller, in every window: View → Zoom. They
// reach the app wherever the keyboard focus is, as the first ones do.
actions!(norma, [ZoomIn, ZoomOut, ResetZoom]);

// Showing a file as a document beside it: Markdown, or an API's spec.
actions!(norma, [OpenPreviewToSide]);

// What was opened lately: File → Open Recent. They reach the app wherever
// the keyboard focus is, as the first ones do.
actions!(norma, [ClearRecent]);

// What a field of several lines in a tab does with what was typed in
// it (an issue's description): keeps it, or puts it away unkept.
actions!(norma, [ConfirmEdit, CancelEdit]);

/// Opens again what was opened lately: one item of File → Open Recent.
/// Carries the entry itself, not its place in the list, which may have
/// changed by the time the action is handled.
#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = norma, no_json)]
pub struct OpenRecent {
    pub entry: crate::model::recent::Entry,
}
