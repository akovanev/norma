//! Everything the user can ask the app to do from a menu or a shortcut.

use gpui::actions;

// Reach the app wherever the keyboard focus is.
actions!(
    orion,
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
        UseSystemTheme,
        UseDarkTheme,
        UseLightTheme,
        NewTerminal,
        ToggleTerminal,
        ShowExplorer,
        ShowGit
    ]
);

// Keys in the editor, which only mean something while it has the focus.
actions!(
    editor,
    [
        Backspace,
        Delete,
        Newline,
        Indent,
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
