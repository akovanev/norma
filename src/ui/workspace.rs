//! The main window: menu bar (where the OS has none), then from the left
//! the list of sessions, the assistant, the editor and the sidebar, with
//! the terminals under the last three.

use std::{
    io,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use gpui::{
    AnyWindowHandle, App, Bounds, Context, Div, Entity, FocusHandle, MouseButton, MouseDownEvent,
    PathPromptOptions, Pixels, Point, PromptLevel, Stateful, TitlebarOptions, Window,
    WindowAppearance, WindowBounds, WindowHandle, WindowOptions, deferred, div, prelude::*, px,
    size,
};

use super::{
    alert,
    assistant::{AssistantEvent, AssistantPanel, TaskChoice},
    editor::{
        Editor, LayoutMark,
        display::{set_font_size, set_zoom, zoom},
    },
    layout::{
        ASSISTANT_MIN_WIDTH, EDITOR_MIN_HEIGHT, EDITOR_MIN_WIDTH, MENU_BAR_HEIGHT, PALETTE_TOP,
        PANEL_HEIGHT, PANEL_MIN_HEIGHT, RAIL_WIDTH, SESSIONS_MIN_WIDTH, SESSIONS_WIDTH,
        SETTINGS_SIZE, SIDEBAR_MIN_WIDTH, SIDEBAR_WIDTH,
    },
    palette::{Palette, PaletteEvent},
    projects::ProjectList,
    recent::RecentList,
    resize::{Edge, follow, grip},
    settings::{SettingsPanel, SizeOf, set_list_font_sizes},
    sidebar::{Sidebar, SidebarEvent, SidebarView},
    switcher::{Leave, Switcher},
    tasks_pane::LeftList,
    terminal::{TerminalEvent, TerminalPanel},
    theme::{is_dark, set_dark, theme},
};
use crate::app::menus::{MenuState, menus};
use crate::model::{
    chats,
    issues::{self, Entry, EntryKind},
    paths::{display_name, workspace_name},
    projects::{self, ProjectId},
    session::{self, Session},
    settings::{self, Settings, ThemeChoice},
    watch::{DiskChange, DiskWatcher},
    workspace_file,
};

/// How long changes on disk are collected for before they are looked at:
/// a program that saves a file often makes several in a row.
const DISK_CHANGES_SETTLE: Duration = Duration::from_millis(100);

/// The system pickers the workspace can show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Picker {
    OpenFolder,
    AddFolders,
    OpenWorkspace,
    SaveWorkspace,
    /// The folders of a new project (`switcher.rs`).
    ProjectFolders,
}

/// What a project takes over, once, of what was kept for its folders or
/// its workspace file before there were projects (`projects::adopt`),
/// with the stores it is kept in.
pub(crate) struct Adoption {
    pub(crate) id: ProjectId,
    pub(crate) from: session::Key,
    pub(crate) to: session::Key,
    pub(crate) sessions: Option<Arc<session::Store>>,
    pub(crate) chats: Option<Arc<chats::Store>>,
    pub(crate) issues: Option<Arc<issues::Store>>,
}

impl Adoption {
    /// Whether anything is kept anywhere to take over.
    pub(crate) fn has_stores(&self) -> bool {
        self.sessions.is_some() || self.chats.is_some() || self.issues.is_some()
    }

    /// Copies, never moves or writes over. Blocking.
    fn run(&self) -> io::Result<projects::Adopted> {
        projects::adopt(
            &self.from,
            &self.to,
            self.sessions.as_deref(),
            self.chats.as_deref(),
            self.issues.as_deref(),
        )
    }
}

/// The lines of the window that can be dragged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Dragged {
    /// Between the sidebar and the text.
    Sidebar,
    /// Between the text and the panel under it.
    Panel,
    /// Between the assistant and the text to the right of it.
    Assistant,
    /// Between the list of sessions and what is to the right of it.
    Sessions,
}

/// How wide the parts of the window are drawn, and the widest each can
/// be dragged, in a window of the size it has now. A part that is hidden
/// is 0 wide.
struct Widths {
    sessions: f32,
    most_sessions: f32,
    /// As wide as this while the editor is shown; with it hidden the
    /// assistant takes all there is.
    assistant: f32,
    most_assistant: f32,
    sidebar: f32,
    most_sidebar: f32,
}

pub struct Workspace {
    /// The workspace file the folders were opened from or last saved to.
    pub(crate) workspace_file: Option<PathBuf>,
    /// The tree of open folders, on the right.
    pub(crate) sidebar: Entity<Sidebar>,
    /// Shows the open file, to the right of the tree.
    pub(crate) editor: Entity<Editor>,
    /// Draw the menus inside the window (the OS has no global menu bar).
    pub(crate) in_window_menu: bool,
    /// No provider of the assistant is set up, as it last said: Add to
    /// Chat is greyed out and does nothing.
    no_assistant: bool,
    /// Index of the in-window menu that is dropped down, if any.
    pub(crate) open_menu: Option<usize>,
    /// The system pickers that have been shown, oldest first.
    pub(crate) pickers_shown: Vec<Picker>,
    /// Hears of changes other programs make in the open folders, once
    /// [`Workspace::watch_disk`] has been called.
    watcher: Option<Arc<Mutex<DiskWatcher>>>,
    /// Counts the times the folders to watch were set, so that when two
    /// are set close together the later one wins.
    watching: Arc<AtomicU64>,
    /// The terminals, in a panel under the text when there are any.
    pub(crate) terminals: Entity<TerminalPanel>,
    /// The conversations with a model, to the left of the text: always
    /// shown (only the UI test's harness hides it).
    pub(crate) assistant: Entity<AssistantPanel>,
    /// How wide the assistant was dragged to be, while the editor is
    /// shown beside it; until it is dragged, half of what the sessions
    /// and the sidebar leave ([`Workspace::widths`]).
    assistant_width: Option<f32>,
    /// The list of sessions is shown, at the left of the window.
    pub(crate) sessions_open: bool,
    /// How wide it is, when it is shown.
    sessions_width: f32,
    /// The editor is shown. Hiding it keeps what is open in it.
    editor_open: bool,
    /// How many times the editor had been asked to show something when
    /// it was last looked at: one more shows it if it is hidden.
    editor_asked: u64,
    /// How wide the sidebar is, when it is shown.
    sidebar_width: f32,
    /// The sidebar is shown. Hiding it keeps what it shows as it is.
    sidebar_open: bool,
    /// How tall the panel under the text is, when it is there.
    panel_height: f32,
    /// The line being dragged to resize what is on either side of it, and
    /// how far from it the pointer took hold.
    dragged: Option<(Dragged, f32)>,
    /// Which colours the user asked for.
    theme: ThemeChoice,
    /// The size the user chose for the text of files and terminals.
    font_size: u32,
    /// The sizes the user chose for the text of the sidebar and of the
    /// list of sessions (`settings::set_list_font_sizes`).
    explorer_font_size: u32,
    sessions_font_size: u32,
    /// Counts the writes of the settings asked for, so that an older one
    /// that is late does not write over a newer (`save_settings`).
    settings_turn: Arc<AtomicU64>,
    /// Where what the user chose is kept between runs, once
    /// [`Workspace::use_settings`] has been called.
    settings_file: Option<PathBuf>,
    /// The Settings window, once it has been opened. It may have been
    /// closed since.
    settings_window: Option<WindowHandle<SettingsPanel>>,
    /// Whether the Settings window was asked for and is not there yet.
    opening_settings: bool,
    /// Where what was open in each workspace (its terminals, its tabs, its
    /// zoom) is remembered between runs, once [`Workspace::use_sessions`]
    /// has been called.
    pub(crate) sessions: Option<Arc<session::Store>>,
    /// Counts what was handed over to be remembered, so that what was
    /// handed over last is what stays.
    session_turn: u64,
    /// Counts the times something else was opened, so that what is
    /// remembered of one workspace is not brought back in the next.
    session_opened: u64,
    /// What is remembered of what was just opened is being read: until it
    /// has been, there is nothing here to remember in its place.
    restoring: bool,
    /// The arrangement of the editor's tabs when it was last looked at,
    /// so that only a change of it is remembered.
    layout_mark: LayoutMark,
    /// Whether the editor's menu of a tab was open when it last changed.
    tab_menu_open: bool,
    /// The box at the top of the text that a file, a line or a place is
    /// chosen in.
    pub(crate) palette: Entity<Palette>,
    /// Counts the looks for a name, so that only the newest is answered.
    pub(crate) symbol_search: u64,
    /// What was opened lately (`recent.rs`).
    pub(crate) recent: RecentList,
    /// The projects (`projects.rs`).
    pub(crate) projects: ProjectList,
    /// The project open now; `None` is No project, which a window starts
    /// in.
    pub(crate) project: Option<ProjectId>,
    /// The project open now is taking over what was kept before there
    /// were projects: the assistant and the tasks are told no key until
    /// it is done.
    pub(crate) adopting: bool,
    /// A project, or No project, has been entered (`enter_place`). Until
    /// then nothing is remembered for No project, which a window starts
    /// in, or what was kept for it would be replaced before it was read.
    pub(crate) entered: bool,
    /// The switcher of projects, its menu, New project… and the question
    /// asked before leaving chats at work (`switcher.rs`).
    pub(crate) switcher: Switcher,
    /// Which list the left panel shows under its switch: the chats or the
    /// tasks (`tasks_pane.rs`). Not remembered; Chats as a window opens.
    pub(crate) left_list: LeftList,
    /// What of the tasks the assistant was last told (`sync_task_links`):
    /// the revision of their rows and whether they were known.
    told_tasks: Option<(u64, bool)>,
}

impl Workspace {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let editor = cx.new(Editor::new);
        // Another program may have changed the open files while the window
        // was behind it.
        cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.editor
                    .update(cx, |editor, cx| editor.reload_changed(cx));
            }
        })
        .detach();
        // What is open in it is remembered when tabs are opened, closed,
        // moved or switched, or the zoom changes: not at every key.
        let mut had_tabs = false;
        cx.observe_in(&editor, window, move |this, editor, window, cx| {
            let mark = editor.read(cx).layout_mark();
            if mark != this.layout_mark {
                this.layout_mark = mark;
                // Include restored tabs, but leave an explicitly hidden editor
                // alone when its existing tabs change.
                let has_tabs = editor.read(cx).has_tabs();
                if has_tabs != had_tabs {
                    had_tabs = has_tabs;
                    if has_tabs {
                        this.show_editor(cx);
                    } else {
                        this.update_empty_editor(window, cx);
                    }
                }
                this.save_session(true, cx);
            }
            // The menu of a tab needs the rest of the window covered while
            // it is open, which is drawn here.
            let menu = editor.read(cx).tab_menu_is_open();
            if menu != this.tab_menu_open {
                this.tab_menu_open = menu;
                cx.notify();
            }
            // A file opened from anywhere (the tree, a search, a link
            // in an answer) is seen: the editor is shown if it is
            // hidden.
            // A new conversation works in the folder of the file shown.
            let shown = editor.read(cx).file().map(|file| file.path.clone());
            this.assistant.update(cx, |assistant, cx| {
                assistant.set_shown_file(shown.as_deref(), cx)
            });
            let asked = editor.read(cx).asked();
            if asked != this.editor_asked {
                this.editor_asked = asked;
                this.show_editor(cx);
            }
        })
        .detach();
        let sidebar = cx.new(|cx| Sidebar::new(editor.clone(), cx));
        // The sidebar's menu needs the rest of the window covered while it
        // is open, which is drawn here.
        cx.observe(&sidebar, |this, _, cx| {
            this.sync_task_links(cx);
            cx.notify()
        })
        .detach();
        cx.subscribe_in(
            &sidebar,
            window,
            |this, _, event: &SidebarEvent, window, cx| match event {
                SidebarEvent::FoldersChanged => {
                    // A folder removed in the tree is the project's no more.
                    this.folders_are_the_projects(cx);
                    window.set_window_title(&this.title(cx));
                    this.watch_folders(cx);
                    this.update_empty_editor(window, cx);
                    // The same terminals, of other folders now.
                    this.save_session(false, cx);
                }
                SidebarEvent::KeyboardLeft => this.focus_text(window, cx),
                SidebarEvent::ChatFromTask(id) => this.chat_from_task(id.clone(), window, cx),
            },
        )
        .detach();
        let terminals = cx.new(TerminalPanel::new);
        // The panel takes room from the text when it has a terminal, and
        // the rail's button that hides and shows it says which it would
        // do.
        cx.observe(&terminals, |_, _, cx| cx.notify()).detach();
        cx.subscribe_in(
            &terminals,
            window,
            |this, _, event: &TerminalEvent, window, cx| match event {
                TerminalEvent::Left(ended) => {
                    this.keyboard_left_terminal(ended.as_ref(), window, cx)
                }
                TerminalEvent::Changed => this.save_session(true, cx),
            },
        )
        .detach();
        let assistant = cx.new(AssistantPanel::new);
        // What it shows is drawn here too (the list of sessions).
        cx.observe(&assistant, |this, assistant, cx| {
            this.tell_no_assistant(assistant.read(cx).no_provider(), cx);
            this.sync_task_links(cx);
            cx.notify();
        })
        .detach();
        cx.subscribe_in(
            &assistant,
            window,
            |this, _, event: &AssistantEvent, window, cx| match event {
                // The keys go back to the text.
                AssistantEvent::Left => this.focus_text(window, cx),
                AssistantEvent::Follow(target) => this.follow_code_link(target.clone(), window, cx),
                AssistantEvent::Zoom(steps) => {
                    this.editor.update(cx, |editor, cx| editor.zoom(*steps, cx))
                }
                AssistantEvent::Apply(changes) => this.apply_run(changes.clone(), window, cx),
                AssistantEvent::Compare(top, change) => this.compare_run_change(top, change, cx),
                AssistantEvent::AskTasks => this.tell_task_choices(cx),
                AssistantEvent::AddToTask {
                    issue,
                    kind,
                    author,
                    text,
                    chat,
                } => this.add_to_task(issue, *kind, author, text, chat, cx),
                AssistantEvent::CreateTask {
                    chat,
                    chat_title,
                    author,
                    draft,
                } => this.create_drafted_task(chat, chat_title, author, draft, cx),
                AssistantEvent::AddDraftToTask {
                    issue,
                    chat,
                    author,
                    draft,
                } => this.add_draft_to_task(issue, chat, author, draft, cx),
                AssistantEvent::ShowTask(id) => this
                    .sidebar
                    .update(cx, |sidebar, cx| sidebar.reveal_issue(id, cx)),
                AssistantEvent::DeleteAgent(path) => {
                    this.confirm_delete_agent(path.clone(), window, cx)
                }
            },
        )
        .detach();
        let palette = cx.new(Palette::new);
        // It is drawn over the top of the text, so the text is shown.
        cx.observe(&palette, |this, palette, cx| {
            if palette.read(cx).is_open() {
                this.show_editor(cx);
            }
            cx.notify()
        })
        .detach();
        cx.subscribe_in(
            &palette,
            window,
            |this, _, event: &PaletteEvent, window, cx| this.palette_chose(event, window, cx),
        )
        .detach();
        // However the app is quit, the terminals are there the next time.
        cx.on_app_quit(|this, cx| {
            this.save_session_now(cx);
            async {}
        })
        .detach();
        // With no choice of its own, the app goes dark and light with the
        // system.
        cx.observe_window_appearance(window, |this, _, cx| this.apply_theme(cx))
            .detach();
        let mut this = Self {
            workspace_file: None,
            sidebar,
            editor,
            // NORMA_MENU_BAR=1 forces the in-window menu on macOS, to work on
            // it without a Windows machine.
            in_window_menu: !cfg!(target_os = "macos")
                || std::env::var_os("NORMA_MENU_BAR").is_some(),
            no_assistant: false,
            open_menu: None,
            pickers_shown: Vec::new(),
            watcher: None,
            watching: Arc::new(AtomicU64::new(0)),
            terminals,
            assistant,
            assistant_width: None,
            sessions_open: true,
            sessions_width: SESSIONS_WIDTH,
            editor_open: true,
            editor_asked: 0,
            sidebar_width: SIDEBAR_WIDTH,
            sidebar_open: true,
            panel_height: PANEL_HEIGHT,
            dragged: None,
            theme: ThemeChoice::default(),
            font_size: settings::DEFAULT_FONT_SIZE,
            explorer_font_size: settings::DEFAULT_LIST_FONT_SIZE,
            sessions_font_size: settings::DEFAULT_LIST_FONT_SIZE,
            settings_turn: Arc::new(AtomicU64::new(0)),
            settings_file: None,
            settings_window: None,
            opening_settings: false,
            sessions: None,
            session_turn: 0,
            session_opened: 0,
            restoring: false,
            layout_mark: LayoutMark::default(),
            tab_menu_open: false,
            palette,
            symbol_search: 0,
            recent: RecentList::default(),
            projects: ProjectList::default(),
            project: None,
            adopting: false,
            entered: false,
            switcher: Switcher::new(cx.focus_handle()),
            left_list: LeftList::Chats,
            told_tasks: None,
        };
        this.apply_theme(cx);
        // The zoom is remembered for each workspace, and starts at none.
        set_zoom(100);
        this.apply_font_size(cx);
        // A window starts in No project.
        this.tell_place(cx);
        this
    }

    /// Shows the folders, or what git says of them, in the sidebar.
    pub fn show_in_sidebar(&mut self, view: SidebarView, cx: &mut Context<Self>) {
        self.sidebar
            .update(cx, |sidebar, cx| sidebar.show(view, cx));
        if !self.sidebar_open {
            self.sidebar_open = true;
            cx.notify();
        }
    }

    /// Whether the sidebar is shown.
    pub fn sidebar_is_open(&self) -> bool {
        self.sidebar_open
    }

    /// Hides the sidebar if it is shown, and shows it if it is hidden.
    /// The keyboard leaves it for the text when it goes.
    pub fn toggle_sidebar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sidebar_open = !self.sidebar_open;
        if !self.sidebar_open {
            // A menu of the tasks is the left panel's, which stays.
            self.sidebar
                .update(cx, |sidebar, cx| sidebar.close_tree_menu(cx));
            // The field of a task's title is in the left panel, which
            // stays.
            let elsewhere = self.terminals.read(cx).has_keyboard(window)
                || self.assistant.read(cx).has_keyboard(window)
                || self.tasks_have_keyboard(window, cx);
            if !elsewhere {
                self.focus_text(window, cx);
            }
        }
        cx.notify();
    }

    /// Whether the list of sessions is shown. The keyboard is in it only
    /// while the field of a task's title is open there (`tasks_pane.rs`).
    pub fn sessions_are_open(&self) -> bool {
        self.sessions_open
    }

    /// Hides the list of sessions if it is shown, and shows it if it is
    /// hidden. Hidden, the field of a task's title goes, and the keyboard
    /// it had goes back to the text.
    pub fn toggle_sessions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sessions_open = !self.sessions_open;
        if !self.sessions_open {
            // The tasks go with the panel, and what was open over them.
            self.put_tasks_away(window, cx);
        }
        cx.notify();
    }

    /// Whether the editor is shown.
    pub fn editor_is_open(&self) -> bool {
        self.editor_open
    }

    /// Hides the editor if it is shown, and shows it if it is hidden.
    /// What is open in it stays open; the assistant takes its room, and
    /// the keyboard if the text had it.
    pub fn toggle_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.editor_open {
            self.show_editor(cx);
            return;
        }
        // Something is always between the sessions and the sidebar. (The
        // assistant is hidden only by the UI test's harness.)
        if !self.assistant.read(cx).is_open() {
            return;
        }
        self.editor_open = false;
        self.editor
            .update(cx, |editor, cx| editor.close_tab_menu(cx));
        self.palette.update(cx, |palette, cx| palette.dismiss(cx));
        if self.editor.read(cx).has_keyboard(window, cx) {
            self.focus_text(window, cx);
        }
        cx.notify();
    }

    /// Shows the editor if it is hidden.
    fn show_editor(&mut self, cx: &mut Context<Self>) {
        if !self.editor_open {
            self.editor_open = true;
            cx.notify();
        }
    }

    /// An empty editor shows recent entries until a folder or workspace opens.
    fn update_empty_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.editor.read(cx).has_tabs() {
            return;
        }
        if self.workspace_file.is_none() && self.sidebar.read(cx).tree().roots().is_empty() {
            self.show_editor(cx);
        } else if self.editor_open {
            self.toggle_editor(window, cx);
        }
    }

    /// Gives the keyboard to the text: the file's, or, while the editor
    /// is hidden, the message to the assistant.
    pub(crate) fn focus_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.editor_open {
            self.editor.update(cx, |editor, cx| {
                editor.focus_pane_at(editor.active_pane(), window, cx)
            });
        } else {
            self.assistant
                .update(cx, |assistant, cx| assistant.focus_message(window, cx));
        }
    }

    /// The assistant says whether no provider of it is set up: the menus
    /// are made again, and the text's menu let open, only when that
    /// changes (the assistant is heard every second of a turn).
    fn tell_no_assistant(&mut self, none: bool, cx: &mut Context<Self>) {
        if self.no_assistant == none {
            return;
        }
        self.no_assistant = none;
        self.editor
            .update(cx, |editor, _| editor.set_chat_available(!none));
        self.update_menus(cx);
    }

    /// Whether no provider of the assistant is set up, as the menus have
    /// it. For tests.
    pub fn no_assistant(&self) -> bool {
        self.no_assistant
    }

    // ---- Terminals ----

    /// The terminals, in the panel under the text.
    pub fn terminals(&self) -> &Entity<TerminalPanel> {
        &self.terminals
    }

    /// Opens one more terminal in the panel under the text.
    pub fn new_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.terminals
            .update(cx, |terminals, cx| terminals.new_terminal(window, cx));
    }

    /// Shows or hides the panel under the text.
    pub fn toggle_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.terminals
            .update(cx, |terminals, cx| terminals.toggle(window, cx));
    }

    /// A terminal that may have had the keyboard is gone, or hidden: the
    /// keys go to the next one, or back to the text.
    fn keyboard_left_terminal(
        &mut self,
        ended: Option<&FocusHandle>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let open = self.terminals.read(cx).is_open();
        if open && ended.is_some_and(|ended| !ended.is_focused(window)) {
            // Something else has the keyboard, and keeps it.
            return;
        }
        if open {
            self.terminals.update(cx, |terminals, cx| {
                terminals.show(terminals.active(), window, cx)
            });
        } else {
            self.focus_text(window, cx);
        }
    }

    // ---- The assistant ----

    /// The conversations with a model, to the left of the text.
    pub fn assistant(&self) -> &Entity<AssistantPanel> {
        &self.assistant
    }

    /// Lets the assistant start the providers as they are installed: the
    /// user's own Claude Code, and Ollama. Only `main.rs` calls this, so
    /// the UI test never starts either.
    pub fn use_agents(&mut self, cx: &mut Context<Self>) {
        self.assistant
            .update(cx, |assistant, cx| assistant.use_installed(cx));
    }

    /// Shows the assistant with a conversation in which nothing was said
    /// yet.
    pub fn new_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.assistant
            .update(cx, |assistant, cx| assistant.new_chat(window, cx));
    }

    /// Keeps the conversations with the assistant in `folder`, one folder
    /// of them for each workspace. Only `main.rs` calls this with the
    /// app's own folder, so the UI test never touches what is kept for
    /// whoever runs it.
    pub fn use_chats(&mut self, folder: Option<PathBuf>, cx: &mut Context<Self>) {
        self.assistant
            .update(cx, |assistant, _| assistant.use_history(folder));
    }

    /// Keeps the setup of the orchestrator in `file`. Only `main.rs`
    /// calls this with the app's own file, so the UI test never touches
    /// what is kept for whoever runs it.
    pub fn use_orchestration(&mut self, file: Option<PathBuf>, cx: &mut Context<Self>) {
        self.assistant
            .update(cx, |assistant, cx| assistant.use_orchestration(file, cx));
    }

    /// Lists the user's own subagents of Claude Code from `folder` on the
    /// sheet of the orchestration. Only `main.rs` calls this, so the UI
    /// test never reads the user's.
    pub fn use_claude_agents(&mut self, folder: Option<PathBuf>, cx: &mut Context<Self>) {
        self.assistant
            .update(cx, |assistant, _| assistant.use_claude_agents(folder));
    }

    /// Keeps the copies the orchestrator's runs make in `folder`, and
    /// clears away what runs that never ended left there. Only `main.rs`
    /// calls this, so the UI test never touches what is kept for whoever
    /// runs it.
    pub fn use_runs(&mut self, folder: Option<PathBuf>, cx: &mut Context<Self>) {
        self.assistant
            .update(cx, |assistant, cx| assistant.use_runs(folder, cx));
    }

    /// Keeps the issues of each workspace, and of each set of folders
    /// opened without one, in `folder`. Only `main.rs` calls this with the
    /// app's own folder, so the UI test never touches what is kept for
    /// whoever runs it; without it they are kept in memory, for what is
    /// open, while the app runs.
    pub fn use_issues(&mut self, folder: Option<PathBuf>, cx: &mut Context<Self>) {
        self.sidebar
            .update(cx, |sidebar, cx| sidebar.use_issues(folder, cx));
    }

    /// Lets the user's own GitHub CLI (`gh`) be looked for and run, to find
    /// the pull requests of a task's branch. Only `main.rs` calls this, so
    /// the UI test never runs the user's own (it gives a stand-in, through
    /// the sidebar's `set_gh_program`).
    pub fn use_gh(&mut self, cx: &mut Context<Self>) {
        self.sidebar.update(cx, |sidebar, cx| sidebar.use_gh(cx));
    }

    // ---- Remembering what was open ----

    /// Remembers the terminals, the panes and tabs of the editor and the
    /// zoom of each workspace, and of each set of folders opened without
    /// one, in a file of its own in `folder`, and brings them back when it
    /// is opened again. Only `main.rs` calls this with the app's own
    /// folder, so the UI test never touches what is remembered for
    /// whoever runs it. Without it, terminals stay as they are when
    /// something else is opened, and the zoom too.
    pub fn use_sessions(&mut self, folder: Option<PathBuf>) {
        self.sessions = folder.map(|folder| Arc::new(session::Store::new(folder)));
    }

    /// What is remembered is remembered for: the project open, or No
    /// project.
    fn session_key(&self, _: &App) -> Option<session::Key> {
        Some(self.key())
    }

    /// The terminals and the panel they are in, the panes of the editor
    /// and the zoom, as they are now.
    fn session(&self, cx: &App) -> Session {
        let (panes, active_pane) = self.editor.read(cx).layout();
        Session {
            height: Some(self.panel_height),
            panes,
            active_pane,
            zoom: Some(zoom()),
            ..self.terminals.read(cx).session()
        }
    }

    /// What to remember now and what for, if there is anything to
    /// remember it for, with its turn. Nothing (no terminals, no tabs, no
    /// zoom) is only something to remember if `none_counts`: when the
    /// last terminal or tab was just closed, and not when there was
    /// nothing to begin with, or what is remembered of folders that were
    /// just added would be forgotten.
    fn session_to_save(
        &mut self,
        none_counts: bool,
        cx: &App,
    ) -> Option<(Arc<session::Store>, u64, session::Key, Session)> {
        if self.restoring || !self.entered {
            return None;
        }
        let store = self.sessions.clone()?;
        let key = self.session_key(cx)?;
        let session = self.session(cx);
        if session.is_empty() && !none_counts {
            return None;
        }
        self.session_turn += 1;
        Some((store, self.session_turn, key, session))
    }

    /// Remembers what is open as it is now, for the next time it is
    /// opened. Written on a background thread.
    fn save_session(&mut self, none_counts: bool, cx: &mut Context<Self>) {
        let Some((store, turn, key, session)) = self.session_to_save(none_counts, cx) else {
            return;
        };
        // Not being able to remember them is no reason to bother the
        // user.
        cx.background_spawn(async move {
            store.save(turn, &key, &session).ok();
        })
        .detach();
    }

    /// The same, written before this returns. For when the app is about
    /// to quit and nothing started now would be waited for.
    pub fn save_session_now(&mut self, cx: &mut Context<Self>) {
        if let Some((store, turn, key, session)) = self.session_to_save(false, cx) {
            store.save(turn, &key, &session).ok();
        }
    }

    /// What is open is about to be left for something else: gives what
    /// to remember of it (its terminals, tabs and zoom), and ends the
    /// terminals.
    pub(crate) fn leave_session(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Option<(u64, session::Key, Session)> {
        // The conversations with the assistant are kept, and end.
        self.assistant
            .update(cx, |assistant, cx| assistant.leave(cx));
        // The issues are kept as they are; what is opened next has its
        // own, not a copy of these.
        self.sidebar
            .update(cx, |sidebar, cx| sidebar.leave_issues(cx));
        // Where the caret was in what is left is not gone back to, and a
        // look for a name under way there is not answered.
        self.symbol_search += 1;
        self.palette.update(cx, |palette, cx| palette.dismiss(cx));
        self.editor.update(cx, |editor, _| editor.forget_places());
        // Without a place to remember them, the terminals stay.
        self.sessions.as_ref()?;
        let leaving = self.session_to_save(false, cx);
        // Nothing of what is opened next is remembered until what was
        // remembered of it has been brought back.
        self.restoring = true;
        self.terminals
            .update(cx, |terminals, cx| terminals.close_all(cx));
        leaving.map(|(_, turn, key, session)| (turn, key, session))
    }

    /// Something else has been opened: remembers what was `left`, and
    /// brings back the terminals, the tabs and the zoom that were there
    /// when what is open now was last open. A file of what was left that
    /// is still being saved (and closed) is waited for first, so that its
    /// closing does not take a tab brought back for the same file.
    ///
    /// A project that takes over what was kept before there were projects
    /// (`adoption`) does it first, on the same background task, before
    /// anything is read for it; then the assistant and the tasks are told
    /// its key.
    pub(crate) fn enter_session(
        &mut self,
        left: Option<(u64, session::Key, Session)>,
        adoption: Option<Adoption>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let store = self.sessions.clone();
        if store.is_none() && adoption.is_none() {
            return;
        }
        let remembers = store.is_some();
        // Nothing of what was opened is remembered until what was
        // remembered of it has been brought back.
        if remembers {
            self.restoring = true;
        }
        self.session_opened += 1;
        let opened = self.session_opened;
        let key = self.session_key(cx);
        let editor = self.editor.clone();
        cx.spawn_in(window, async move |this, cx| {
            let (adopted, remembered) = cx
                .background_spawn(async move {
                    // In this order: it may be the same that is opened
                    // again.
                    if let (Some(store), Some((turn, key, session))) = (&store, left) {
                        store.save(turn, &key, &session).ok();
                    }
                    let adopted = adoption.map(|adoption| (adoption.id.clone(), adoption.run()));
                    let remembered = store.and_then(|store| key.and_then(|key| store.load(&key)));
                    (adopted, remembered)
                })
                .await;
            while editor.read_with(cx, |editor, _| editor.is_writing()) {
                cx.background_executor()
                    .timer(Duration::from_millis(10))
                    .await;
            }
            this.update_in(cx, |this, window, cx| {
                // Taken over is taken over, whatever was opened since; one
                // that failed is tried again the next time.
                if let Some((id, Ok(_))) = &adopted
                    && this.projects.list.set_adopted(id, true)
                {
                    this.save_projects(cx);
                }
                // Unless something else again was opened meanwhile.
                if this.session_opened != opened {
                    return;
                }
                if adopted.is_some() {
                    this.adopting = false;
                    this.tell_place(cx);
                }
                if !remembers {
                    return;
                }
                this.restoring = false;
                // A workspace that was not zoomed is not.
                let percent = remembered.as_ref().and_then(|session| session.zoom);
                if set_zoom(percent.unwrap_or(100)) {
                    cx.refresh_windows();
                }
                let Some(mut session) = remembered else {
                    return;
                };
                if let Some(height) = session.height {
                    this.panel_height = height.max(PANEL_MIN_HEIGHT);
                }
                let panes = std::mem::take(&mut session.panes);
                let active_pane = session.active_pane;
                this.editor.update(cx, |editor, cx| {
                    editor.restore(panes, active_pane, window, cx)
                });
                this.terminals
                    .update(cx, |terminals, cx| terminals.restore(session, window, cx));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    // ---- Sizes ----

    /// How wide the sidebar was last dragged to be.
    pub fn sidebar_width(&self) -> f32 {
        self.sidebar_width
    }

    /// How tall the panel under the text was last dragged to be.
    pub fn panel_height(&self) -> f32 {
        self.panel_height
    }

    /// How wide the assistant was last dragged to be: `None` until it is
    /// dragged, while it takes half of what the sessions and the sidebar
    /// leave.
    pub fn assistant_width(&self) -> Option<f32> {
        self.assistant_width
    }

    /// Takes the assistant's width as if it had been dragged to it, or,
    /// with `None`, back to half of what there is.
    pub fn set_assistant_width(&mut self, width: Option<f32>, cx: &mut Context<Self>) {
        self.assistant_width = width;
        cx.notify();
    }

    /// How wide the list of sessions was last dragged to be.
    pub fn sessions_width(&self) -> f32 {
        self.sessions_width
    }

    /// How wide the parts are drawn in a window of this size: as they
    /// were dragged, but each no wider than leaves the assistant and the
    /// text some room. The rail at the right edge is given its room
    /// first, which it always has; then the sidebar, then the sessions,
    /// then the assistant, which until it is dragged takes half of what
    /// the sessions and the sidebar leave (the text the other half).
    fn widths(&self, window: &Window, cx: &App) -> Widths {
        // What the rail leaves: `window_width` is that from here on.
        let window_width = (f32::from(window.viewport_size().width) - RAIL_WIDTH).max(0.);
        let text = if self.editor_open {
            EDITOR_MIN_WIDTH
        } else {
            0.
        };
        let assistant = if self.assistant.read(cx).is_open() {
            ASSISTANT_MIN_WIDTH
        } else {
            0.
        };
        let sessions = if self.sessions_open {
            SESSIONS_MIN_WIDTH
        } else {
            0.
        };
        let most_sidebar = (window_width - text - assistant - sessions).max(SIDEBAR_MIN_WIDTH);
        let sidebar = if self.sidebar_open {
            self.sidebar_width.min(most_sidebar)
        } else {
            0.
        };
        let most_sessions = (window_width - sidebar - text - assistant).max(SESSIONS_MIN_WIDTH);
        let sessions = if self.sessions_open {
            self.sessions_width.min(most_sessions)
        } else {
            0.
        };
        let most_assistant = (window_width - sessions - sidebar - text).max(ASSISTANT_MIN_WIDTH);
        let assistant = self
            .assistant_width
            .unwrap_or_else(|| ((window_width - sessions - sidebar) / 2.).max(ASSISTANT_MIN_WIDTH));
        Widths {
            sessions,
            most_sessions,
            assistant: assistant.min(most_assistant),
            most_assistant,
            sidebar,
            most_sidebar,
        }
    }

    /// The tallest the panel can be in a window of this size.
    fn most_panel(&self, window: &Window) -> f32 {
        let menu_bar = if self.in_window_menu {
            MENU_BAR_HEIGHT
        } else {
            0.
        };
        let window_height = f32::from(window.viewport_size().height);
        (window_height - menu_bar - EDITOR_MIN_HEIGHT).max(PANEL_MIN_HEIGHT)
    }

    /// A strip to take hold of the line `dragged` by.
    fn render_grip(
        &self,
        id: &'static str,
        edge: Edge,
        dragged: Dragged,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let held = self.dragged.is_some_and(|(held, _)| held == dragged);
        let workspace = cx.entity();
        grip(id, edge, held, move |event, window, cx| {
            workspace.update(cx, |this, cx| {
                // How far from the line it was taken hold of, so that the
                // line does not jump to the pointer.
                // From where the line is drawn, which a narrow window
                // may have kept short of the width.
                let widths = this.widths(window, cx);
                let offset = match dragged {
                    // Its right edge is where the rail begins.
                    Dragged::Sidebar => {
                        f32::from(window.viewport_size().width - event.position.x)
                            - RAIL_WIDTH
                            - widths.sidebar
                    }
                    Dragged::Panel => {
                        f32::from(window.viewport_size().height - event.position.y)
                            - this.panel_height
                    }
                    Dragged::Assistant => {
                        f32::from(event.position.x) - widths.sessions - widths.assistant
                    }
                    Dragged::Sessions => f32::from(event.position.x) - widths.sessions,
                };
                this.dragged = Some((dragged, offset));
                cx.notify();
            })
        })
    }

    /// The line being dragged goes to `position`.
    fn drag_to(&mut self, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let widths = self.widths(window, cx);
        match self.dragged {
            Some((Dragged::Sidebar, offset)) => {
                let from_right = f32::from(window.viewport_size().width - position.x) - RAIL_WIDTH;
                self.sidebar_width =
                    (from_right - offset).clamp(SIDEBAR_MIN_WIDTH, widths.most_sidebar);
            }
            Some((Dragged::Panel, offset)) => {
                let from_bottom = f32::from(window.viewport_size().height - position.y);
                self.panel_height =
                    (from_bottom - offset).clamp(PANEL_MIN_HEIGHT, self.most_panel(window));
            }
            // Its left edge is where the sessions end.
            Some((Dragged::Assistant, offset)) => {
                self.assistant_width = Some(
                    (f32::from(position.x) - widths.sessions - offset)
                        .clamp(ASSISTANT_MIN_WIDTH, widths.most_assistant),
                );
            }
            Some((Dragged::Sessions, offset)) => {
                self.sessions_width = (f32::from(position.x) - offset)
                    .clamp(SESSIONS_MIN_WIDTH, widths.most_sessions);
            }
            None => return,
        }
        cx.notify();
    }

    fn stop_dragging(&mut self, cx: &mut Context<Self>) {
        if let Some((dragged, _)) = self.dragged.take() {
            // How tall the panel is, is remembered with its terminals.
            if dragged == Dragged::Panel {
                self.save_session(false, cx);
            }
            cx.notify();
        }
    }

    // ---- Settings ----

    /// Starts from `settings`, and keeps what the user chooses from now on
    /// in `file`. Only `main.rs` calls this, so the UI test never touches
    /// the settings of whoever runs it.
    pub fn use_settings(
        &mut self,
        file: Option<PathBuf>,
        settings: Settings,
        cx: &mut Context<Self>,
    ) {
        self.settings_file = file;
        self.theme = settings.theme;
        self.font_size = settings.font_size;
        self.explorer_font_size = settings.explorer_font_size;
        self.sessions_font_size = settings.sessions_font_size;
        self.apply_theme(cx);
        self.apply_font_size(cx);
    }

    /// Shows the Settings window: the one that is open, brought to the
    /// front, or a new one.
    pub fn open_settings(&mut self, cx: &mut Context<Self>) {
        if self.opening_settings {
            return;
        }
        let shown = self.settings_window.is_some_and(|open| {
            open.update(cx, |_, window, _| window.activate_window())
                .is_ok()
        });
        if shown {
            return;
        }
        let (width, height) = SETTINGS_SIZE;
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(width), px(height)),
                cx,
            ))),
            titlebar: Some(TitlebarOptions {
                title: Some("Settings".into()),
                ..Default::default()
            }),
            is_resizable: false,
            is_minimizable: false,
            ..Default::default()
        };
        let workspace = cx.weak_entity();
        let opening = cx.open_window(options, move |window, cx| {
            cx.new(|cx| SettingsPanel::new(workspace, window, cx))
        });
        self.opening_settings = true;
        cx.spawn(async move |this, cx| {
            let opened = opening.await;
            this.update(cx, |this, _| {
                this.opening_settings = false;
                this.settings_window = opened.ok();
            })
            .ok();
        })
        .detach();
    }

    /// The Settings window, if it is open.
    pub fn settings_window(&self, cx: &App) -> Option<AnyWindowHandle> {
        let open: AnyWindowHandle = self.settings_window?.into();
        cx.windows().contains(&open).then_some(open)
    }

    /// Which colours the user asked for.
    pub fn theme_choice(&self) -> ThemeChoice {
        self.theme
    }

    /// Whether the window is drawn in the dark colours.
    pub fn is_dark(&self) -> bool {
        is_dark()
    }

    /// Draws the app in the colours of `theme` from now on, and remembers
    /// the choice for the next run.
    pub fn set_theme(&mut self, theme: ThemeChoice, cx: &mut Context<Self>) {
        self.theme = theme;
        self.apply_theme(cx);
        self.save_settings(cx);
    }

    /// The size the user chose for the text of files and terminals.
    pub fn font_size(&self) -> u32 {
        self.font_size
    }

    /// Draws the text of files and terminals at `size` from now on (kept
    /// to the sizes there are), and remembers it for the next run.
    pub fn set_font_size(&mut self, size: u32, cx: &mut Context<Self>) {
        let size = size.clamp(*settings::FONT_SIZES.start(), *settings::FONT_SIZES.end());
        if size == self.font_size {
            return;
        }
        self.font_size = size;
        self.apply_font_size(cx);
        self.save_settings(cx);
    }

    /// The size the user chose for the text `of`.
    pub fn size_of(&self, of: SizeOf) -> u32 {
        match of {
            SizeOf::Code => self.font_size,
            SizeOf::Explorer => self.explorer_font_size,
            SizeOf::Sessions => self.sessions_font_size,
        }
    }

    /// Draws the text `of` at `size` from now on (kept to the sizes there
    /// are), and remembers it for the next run.
    pub fn set_size_of(&mut self, of: SizeOf, size: u32, cx: &mut Context<Self>) {
        let list = |size: u32| {
            size.clamp(
                *settings::LIST_FONT_SIZES.start(),
                *settings::LIST_FONT_SIZES.end(),
            )
        };
        let (kept, size) = match of {
            SizeOf::Code => return self.set_font_size(size, cx),
            SizeOf::Explorer => (&mut self.explorer_font_size, list(size)),
            SizeOf::Sessions => (&mut self.sessions_font_size, list(size)),
        };
        if *kept == size {
            return;
        }
        *kept = size;
        self.apply_font_size(cx);
        self.save_settings(cx);
    }

    fn apply_font_size(&mut self, cx: &mut Context<Self>) {
        set_font_size(self.font_size as f32);
        set_list_font_sizes(self.explorer_font_size, self.sessions_font_size);
        // Every part of every window reads the size as it is drawn.
        cx.refresh_windows();
    }

    /// Writes what the user chose to the settings file, if there is one,
    /// on a background thread. The newest choice wins.
    fn save_settings(&mut self, cx: &mut Context<Self>) {
        let Some(file) = self.settings_file.clone() else {
            return;
        };
        let settings = Settings {
            theme: self.theme,
            font_size: self.font_size,
            explorer_font_size: self.explorer_font_size,
            sessions_font_size: self.sessions_font_size,
        };
        let turns = self.settings_turn.clone();
        let turn = turns.fetch_add(1, Ordering::SeqCst) + 1;
        // One write at a time, and only if no newer one was asked for
        // since: clicks in a row would otherwise land in any order.
        static WRITING: Mutex<()> = Mutex::new(());
        // Not being able to remember the choice is no reason to bother the
        // user: it holds until the app is closed.
        cx.background_spawn(async move {
            let _writing = WRITING.lock();
            if turns.load(Ordering::SeqCst) == turn {
                settings::save(&file, &settings).ok();
            }
        })
        .detach();
    }

    /// Brings the colours in line with the choice and, when that leaves
    /// it to the system, with the system.
    fn apply_theme(&mut self, cx: &mut Context<Self>) {
        // The frames of the windows follow the choice too (on macOS; other
        // systems keep theirs).
        cx.set_window_appearance(match self.theme {
            ThemeChoice::System => None,
            ThemeChoice::Dark => Some(WindowAppearance::Dark),
            ThemeChoice::Light => Some(WindowAppearance::Light),
        });
        let system_is_dark = matches!(
            cx.window_appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        );
        set_dark(self.theme.is_dark(system_is_dark));
        // Every part of every window reads the colours as it is drawn.
        cx.refresh_windows();
    }

    /// Makes the menus again, for the ticks in them to show what is on.
    pub(crate) fn update_menus(&self, cx: &mut Context<Self>) {
        let editor = self.editor.read(cx);
        cx.set_menus(menus(MenuState {
            word_wrap: editor.wraps_words(),
            wrap_tabs: editor.wraps_tabs(),
            recent: self.recent().to_vec(),
            no_assistant: self.no_assistant,
        }));
        cx.notify();
    }

    // ---- Changes on disk ----

    /// Starts watching the open folders for changes other programs make,
    /// so that the tree and the open files keep up with the disk. If the
    /// system won't let them be watched, the app works as without: files
    /// are looked at again when the window comes to the front.
    pub fn watch_disk(&mut self, cx: &mut Context<Self>) {
        if self.watcher.is_some() {
            return;
        }
        // The watcher reports on a thread of its own; this brings what it
        // says to the main thread.
        let (heard, changes) = async_channel::unbounded();
        let Ok(watcher) = DiskWatcher::new(move |change| {
            heard.try_send(change).ok();
        }) else {
            return;
        };
        self.watcher = Some(Arc::new(Mutex::new(watcher)));
        cx.spawn(async move |this, cx| {
            while let Ok(mut change) = changes.recv().await {
                cx.background_executor().timer(DISK_CHANGES_SETTLE).await;
                while let Ok(more) = changes.try_recv() {
                    change.merge(more);
                }
                let taken = this.update(cx, |this, cx| this.disk_changed(&change, cx));
                if taken.is_err() {
                    break;
                }
            }
        })
        .detach();
        self.watch_folders(cx);
    }

    /// Watches the folders that are open now, and no others.
    fn watch_folders(&mut self, cx: &mut Context<Self>) {
        let folders = self.folders(cx);
        // New terminals start in the first of them.
        let first = folders.first().cloned();
        self.terminals
            .update(cx, |terminals, _| terminals.set_folder(first.clone()));
        // And the assistant works in it (in No project, in the scratch
        // folder), and keeps what is said for the project; and the issues
        // are the project's.
        self.tell_place(cx);
        let Some(watcher) = self.watcher.clone() else {
            return;
        };
        let turn = self.watching.fetch_add(1, Ordering::SeqCst) + 1;
        let latest = self.watching.clone();
        // Starting to watch a folder may read the disk.
        cx.background_spawn(async move {
            let Ok(mut watcher) = watcher.lock() else {
                return;
            };
            // Unless the folders were set again while this was waiting.
            if latest.load(Ordering::SeqCst) == turn {
                watcher.watch(&folders);
            }
        })
        .detach();
    }

    /// Takes in changes that something else made on disk. The watcher
    /// calls this; so can a test, which has no need to wait for it.
    pub fn disk_changed(&mut self, change: &DiskChange, cx: &mut Context<Self>) {
        self.sidebar
            .update(cx, |sidebar, cx| sidebar.disk_changed(change, cx));
        self.editor
            .update(cx, |editor, cx| editor.disk_changed(change, cx));
    }

    /// Tells the assistant what the tasks are, when they changed or became
    /// known or not, for the chips of chats started from one; and the
    /// sidebar which tasks have chats, for their marks. Each side is drawn
    /// again only when what it is told changed, so the two observers that
    /// call this do not wake each other for ever.
    fn sync_task_links(&mut self, cx: &mut Context<Self>) {
        let sidebar = self.sidebar.read(cx);
        let told = (sidebar.issues_revision(), sidebar.task_briefs_known());
        if self.told_tasks != Some(told) {
            self.told_tasks = Some(told);
            let briefs = sidebar.task_briefs();
            self.assistant
                .update(cx, |assistant, cx| assistant.set_task_briefs(briefs, cx));
        }
        let with_chats = self.assistant.read(cx).tasks_with_chats();
        self.sidebar.update(cx, |sidebar, cx| {
            sidebar.set_tasks_with_chats(with_chats, cx)
        });
    }

    /// Starts a new chat in the assistant, linked to the task `id`.
    fn chat_from_task(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.told_tasks = None;
        self.sync_task_links(cx);
        self.assistant
            .update(cx, |assistant, cx| assistant.chat_from_task(id, window, cx));
    }

    /// Tells the assistant which tasks what was said can be added to: the
    /// sidebar's, the task of the tab shown in the editor first. The panel
    /// never keeps them.
    fn tell_task_choices(&mut self, cx: &mut Context<Self>) {
        let first = self.editor.read(cx).active_issue_id();
        let choices = self.sidebar.read(cx).task_choices(first.as_deref());
        let choices = choices.map(|rows| {
            rows.into_iter()
                .map(|(id, label, subtask)| TaskChoice { id, label, subtask })
                .collect()
        });
        self.assistant
            .update(cx, |assistant, cx| assistant.set_task_choices(choices, cx));
    }

    /// Adds what was said in a conversation to the discussion of the task
    /// `issue`, through the sidebar, which keeps them; the assistant is
    /// told what came of it.
    fn add_to_task(
        &mut self,
        issue: &str,
        kind: EntryKind,
        author: &str,
        text: &str,
        chat: &str,
        cx: &mut Context<Self>,
    ) {
        let entry = Entry::from_model(kind, author, text, Some(chat));
        let result = self.sidebar.update(cx, |sidebar, cx| {
            sidebar.add_entry_from_chat(issue, entry, cx)
        });
        self.assistant
            .update(cx, |assistant, cx| assistant.added_to_task(result, cx));
    }

    /// Makes a task of a draft of the conversation `chat` (its kept id),
    /// through the sidebar, which keeps the tasks and shows the new one;
    /// the assistant is told what came of it.
    fn create_drafted_task(
        &mut self,
        chat: &str,
        chat_title: &str,
        author: &str,
        draft: &crate::model::issues::Draft,
        cx: &mut Context<Self>,
    ) {
        let result = self.sidebar.update(cx, |sidebar, cx| {
            sidebar
                .create_from_draft(draft, author, chat, chat_title, cx)
                .map(|_| ())
        });
        self.assistant
            .update(cx, |assistant, cx| assistant.draft_saved(chat, result, cx));
    }

    /// Adds a draft of the conversation `chat` to the task `issue`, through
    /// the sidebar; the assistant is told what came of it.
    fn add_draft_to_task(
        &mut self,
        issue: &str,
        chat: &str,
        author: &str,
        draft: &crate::model::issues::Draft,
        cx: &mut Context<Self>,
    ) {
        let result = self.sidebar.update(cx, |sidebar, cx| {
            sidebar.add_draft_to(issue, draft, author, chat, cx)
        });
        self.assistant
            .update(cx, |assistant, cx| assistant.draft_saved(chat, result, cx));
    }

    /// The tree of open folders.
    pub fn sidebar(&self) -> &Entity<Sidebar> {
        &self.sidebar
    }

    /// The folders that are open.
    pub fn folders(&self, cx: &App) -> Vec<PathBuf> {
        self.sidebar.read(cx).tree().roots().to_vec()
    }

    /// The workspace file the folders were opened from or last saved to.
    pub fn workspace_file(&self) -> Option<&Path> {
        self.workspace_file.as_deref()
    }

    /// Index of the in-window menu that is dropped down, if any.
    pub fn open_menu(&self) -> Option<usize> {
        self.open_menu
    }

    /// The editor, which shows the open file to the right of the tree.
    pub fn palette(&self) -> &Entity<Palette> {
        &self.palette
    }

    pub fn editor(&self) -> &Entity<Editor> {
        &self.editor
    }

    /// The system pickers that have been shown, oldest first.
    pub fn pickers_shown(&self) -> &[Picker] {
        &self.pickers_shown
    }

    /// Whether the menus are drawn inside the window. Defaults to what the
    /// platform needs.
    pub fn set_in_window_menu(&mut self, in_window_menu: bool, cx: &mut Context<Self>) {
        self.in_window_menu = in_window_menu;
        cx.notify();
    }

    /// Opens what was named on the command line: a workspace file, or any
    /// number of folders.
    pub fn open_paths(&mut self, paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        let workspace = paths
            .iter()
            .find(|path| workspace_file::is_workspace_file(path));
        if let Some(file) = workspace {
            let opened = self.open_workspace_or_explain(file.clone(), window, cx);
            // One that can't be read leaves the window in No project, as
            // it would be given nothing.
            if !opened && !self.entered {
                self.switch_project(None, window, cx);
            }
        } else {
            // Which of them are folders is asked of the disk, so not on
            // this thread.
            cx.spawn_in(window, async move |this, cx| {
                let folders: Vec<PathBuf> = cx
                    .background_spawn(async move {
                        paths.into_iter().filter(|path| path.is_dir()).collect()
                    })
                    .await;
                this.update_in(cx, |this, window, cx| {
                    if !folders.is_empty() {
                        this.open_folders(folders, window, cx)
                    } else if !this.entered {
                        // Given nothing that opens, as given nothing.
                        this.switch_project(None, window, cx)
                    }
                })
                .ok();
            })
            .detach();
        }
    }

    /// Shows the system folder picker and opens the chosen folder in place
    /// of what is open now.
    pub fn prompt_for_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picker = Picker::OpenFolder;
        self.prompt_for_paths(picker, window, cx, |this, folders, window, cx| {
            this.open_folders(folders, window, cx)
        });
    }

    /// Shows the system folder picker and adds the chosen folders to the
    /// ones that are open.
    pub fn prompt_to_add_folders(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picker = Picker::AddFolders;
        self.prompt_for_paths(picker, window, cx, |this, folders, window, cx| {
            this.add_folders(folders, window, cx)
        });
    }

    /// Shows the system file picker and opens the chosen workspace file.
    pub fn prompt_to_open_workspace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picker = Picker::OpenWorkspace;
        self.prompt_for_paths(picker, window, cx, |this, mut files, window, cx| {
            if let Some(file) = files.pop() {
                this.open_workspace_or_explain(file, window, cx);
            }
        });
    }

    /// Asks where to save, then writes the open folders to a workspace file.
    pub fn prompt_to_save_workspace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pickers_shown.push(Picker::SaveWorkspace);
        // Start next to the current workspace file, or in the first folder,
        // or with nothing open in the home folder.
        let directory = self
            .workspace_file
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_path_buf)
            .or_else(|| self.folders(cx).into_iter().next())
            .or_else(std::env::home_dir)
            .unwrap_or_else(|| PathBuf::from("."));
        let suggested = self
            .workspace_file
            .as_deref()
            .map(display_name)
            .unwrap_or(format!("workspace.{}", workspace_file::EXTENSION));
        let chosen = cx.prompt_for_new_path(&directory, Some(&suggested));
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(file))) = chosen.await {
                // The panel asked about the name as typed. With the
                // extension added it may be a file that is there, which
                // nobody was asked about.
                let replaced = cx
                    .background_spawn({
                        let file = file.clone();
                        async move { workspace_file::replaced_unasked(&file) }
                    })
                    .await;
                if let Some(replaced) = replaced {
                    let answer = this.update_in(cx, |_, window, cx| {
                        window.prompt(
                            PromptLevel::Warning,
                            &format!("Replace “{}”?", display_name(&replaced)),
                            Some("A workspace with this name is already there."),
                            &["Replace", "Cancel"],
                            cx,
                        )
                    });
                    let Ok(answer) = answer else {
                        return;
                    };
                    if answer.await != Ok(0) {
                        return;
                    }
                }
                this.update_in(cx, |this, window, cx| {
                    if let Err(error) = this.save_workspace(file, window, cx) {
                        this.explain(
                            "The workspace could not be saved.",
                            &error.to_string(),
                            window,
                            cx,
                        );
                    }
                })
                .ok();
            }
        })
        .detach();
    }

    /// Shows the system picker for folders, or for one file, and passes what
    /// was chosen to `then`.
    pub(crate) fn prompt_for_paths(
        &mut self,
        picker: Picker,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, Vec<PathBuf>, &mut Window, &mut Context<Self>) + 'static,
    ) {
        self.pickers_shown.push(picker);
        let file = picker == Picker::OpenWorkspace;
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: file,
            directories: !file,
            multiple: !file,
            prompt: None,
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = chosen.await {
                this.update_in(cx, |this, window, cx| then(this, paths, window, cx))
                    .ok();
            }
        })
        .detach();
    }

    /// Opens `folders` in place of what is open now, as their project:
    /// the one of exactly these folders, or a new one named after the
    /// first (`Projects::for_folders`). Once the projects are known.
    pub fn open_folders(
        &mut self,
        folders: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.when_projects_known(
            move |this, window, cx| this.open_project_of(folders, false, window, cx),
            window,
            cx,
        );
    }

    /// Finds or makes the project of `folders` and enters it, once what
    /// is open may be left (`confirm_leave`). With `keep_tabs`, the
    /// editor's tabs stay.
    fn open_project_of(
        &mut self,
        folders: Vec<PathBuf>,
        keep_tabs: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if folders.is_empty() {
            return;
        }
        self.confirm_leave(Leave::Folders(folders, keep_tabs), window, cx);
    }

    /// Adds `folders` to the ones that are open, and to the project: what
    /// is kept for it stays where it is. A folder that is open already is
    /// not added twice. In No project, which has no folders, the folders
    /// are opened as their project, the files open staying open.
    pub fn add_folders(
        &mut self,
        folders: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.project.is_none() {
            self.when_projects_known(
                move |this, window, cx| this.open_project_of(folders, true, window, cx),
                window,
                cx,
            );
            return;
        }
        // Folders added to some that are open are not something opened.
        let opened = self.folders(cx).is_empty();
        self.sidebar
            .update(cx, |sidebar, cx| sidebar.add_folders(folders, cx));
        self.folders_are_the_projects(cx);
        self.workspace_changed(window, cx);
        if opened {
            self.remember_opened(cx);
        }
    }

    /// Opens the folders listed in the workspace file `file` in place of
    /// what is open now, as the project made of it (made now if there is
    /// none), whose folders are those the file lists. Nothing changes if
    /// the file can't be read.
    pub fn open_workspace(
        &mut self,
        file: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> io::Result<()> {
        let folders = workspace_file::load(&file)?;
        self.when_projects_known(
            move |this, window, cx| {
                this.confirm_leave(Leave::WorkspaceFile(file, folders), window, cx);
            },
            window,
            cx,
        );
        Ok(())
    }

    /// Saves to the workspace file that is open, or asks where to save when
    /// the folders have not been saved as a workspace yet.
    pub fn save_workspace_or_prompt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(file) = self.workspace_file.clone() else {
            return self.prompt_to_save_workspace(window, cx);
        };
        if let Err(error) = self.save_workspace(file, window, cx) {
            self.explain(
                "The workspace could not be saved.",
                &error.to_string(),
                window,
                cx,
            );
        }
    }

    /// Writes the open folders to the workspace file `file`, adding the
    /// workspace extension to its name if it is missing. The project open
    /// is the one of that file from now on: what is kept for it stays.
    pub fn save_workspace(
        &mut self,
        file: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> io::Result<()> {
        // No project has no folders to save, and is no project to be one
        // of a file.
        if self.project.is_none() {
            return Err(io::Error::other(
                "There is no project to save: open a folder first.",
            ));
        }
        let file = workspace_file::with_extension(file);
        workspace_file::save(&file, &self.folders(cx))?;
        self.workspace_file = Some(file.clone());
        if let Some(id) = self.project.clone()
            && self.projects.list.set_workspace_file(&id, Some(file))
        {
            self.save_projects(cx);
        }
        self.workspace_changed(window, cx);
        self.remember_opened(cx);
        Ok(())
    }

    pub(crate) fn open_workspace_or_explain(
        &mut self,
        file: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let name = display_name(&file);
        if let Err(error) = self.open_workspace(file, window, cx) {
            self.explain(
                &format!("The workspace “{name}” could not be opened."),
                &error.to_string(),
                window,
                cx,
            );
            return false;
        }
        true
    }

    /// Tells the user about something that went wrong.
    pub(crate) fn explain(
        &self,
        message: &str,
        detail: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        alert(message, detail, window, cx);
    }

    /// Closes every folder, the workspace and the open files.
    pub(crate) fn close_folders(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.workspace_file = None;
        self.sidebar
            .update(cx, |sidebar, cx| sidebar.close_folders(cx));
        // A file whose changes can't be saved stays open in its tab.
        self.editor
            .update(cx, |editor, cx| editor.close_all(window, cx));
    }

    /// Shows the name of the workspace, or of its folders, wherever it is
    /// shown, after either changed.
    pub(crate) fn workspace_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.workspace_file.as_deref().map(workspace_name);
        self.sidebar
            .update(cx, |sidebar, cx| sidebar.set_workspace_name(name, cx));
        window.set_window_title(&self.title(cx));
        self.watch_folders(cx);
        self.update_empty_editor(window, cx);
        // The terminals are remembered for what is open now.
        self.save_session(false, cx);
        cx.notify();
    }

    /// The window title: the workspace, or else the folders that are open.
    pub(crate) fn title(&self, cx: &App) -> String {
        let name = match &self.workspace_file {
            Some(file) => workspace_name(file),
            None => self
                .folders(cx)
                .iter()
                .map(|root| display_name(root))
                .collect::<Vec<_>>()
                .join(", "),
        };
        if name.is_empty() {
            "Norma".to_string()
        } else {
            format!("{name} — Norma")
        }
    }

    /// Shows the file at `path` next to the tree.
    pub fn open_file(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.editor.update(cx, |editor, cx| editor.open(path, cx));
    }

    // ---- Quitting ----

    /// Whether the window may close now. Changes not yet saved are saved
    /// first. If some can't be, or a save is still going on, it may not: the user is asked what to do
    /// with them, and the app quits afterwards unless they cancel.
    pub fn may_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // A save that is going on is waited for: saving the same file again
        // right now could leave the older of the two on disk.
        if self.editor.read(cx).is_writing() {
            cx.spawn_in(window, async move |this, cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(20))
                        .await;
                    let writing = this.update(cx, |this, cx| this.editor.read(cx).is_writing());
                    if !matches!(writing, Ok(true)) {
                        break;
                    }
                }
                this.update_in(cx, |this, window, cx| {
                    if this.may_close(window, cx) {
                        cx.quit();
                    }
                })
                .ok();
            })
            .detach();
            return false;
        }
        let unsaved = self.editor.update(cx, |editor, cx| {
            editor.save_before_quit(cx);
            editor.unsaved_paths()
        });
        if unsaved.is_empty() {
            // The window goes before the app is told to quit.
            self.save_session_now(cx);
            return true;
        }
        let names: Vec<String> = unsaved.iter().map(|path| display_name(path)).collect();
        let message = match names.as_slice() {
            [name] => format!("The changes you made to “{name}” could not be saved."),
            names => format!(
                "The changes you made to these {} files could not be saved.",
                names.len()
            ),
        };
        let detail = format!(
            "{}\n\nSomething else changed them on disk, or they could not be written. \
             Save All replaces what is on disk with your changes; otherwise your \
             changes will be lost.",
            names.join("\n")
        );
        let answer = window.prompt(
            PromptLevel::Warning,
            &message,
            Some(&detail),
            &["Save All", "Don't Save", "Cancel"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| match answer.await {
            Ok(0) => {
                this.update_in(cx, |this, window, cx| this.save_all_and_quit(window, cx))
                    .ok();
            }
            Ok(1) => {
                this.update_in(cx, |this, _, cx| this.quit_unsaved(cx)).ok();
            }
            _ => {}
        })
        .detach();
        false
    }

    /// Quits, leaving unsaved what could not be saved.
    pub fn quit_unsaved(&mut self, cx: &mut Context<Self>) {
        self.editor.update(cx, |editor, _| editor.quit_unsaved());
        cx.quit();
    }

    /// Saves every file with unsaved changes and quits. If one can't be
    /// saved, says so and stays open.
    pub fn save_all_and_quit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.editor.update(cx, |editor, cx| editor.save_all(cx)) {
            Ok(()) => cx.quit(),
            Err((path, error)) => self.explain(
                &format!("“{}” could not be saved.", display_name(&path)),
                &error.to_string(),
                window,
                cx,
            ),
        }
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme();
        // What was dragged out is kept, but never shown wider or taller
        // than a window that has since been made smaller has room for.
        let widths = self.widths(window, cx);
        let assistant_open = self.assistant.read(cx).is_open();
        let (editor_open, sessions_open, sidebar_open) =
            (self.editor_open, self.sessions_open, self.sidebar_open);
        let panel_height = self
            .terminals
            .read(cx)
            .is_open()
            .then(|| self.panel_height.min(self.most_panel(window)));
        let palette_open = self.palette.read(cx).is_open();
        // Where the switcher's parts are painted is noted again.
        self.switcher.clear_spots();
        let menu_open = palette_open
            || self.switcher.menu_is_open()
            || self.open_menu.is_some()
            || self.sidebar.read(cx).context_menu().is_some()
            || self.terminals.read(cx).menu_is_open()
            || self.assistant.read(cx).menu_is_open()
            || self.editor.read(cx).tab_menu_is_open();
        // The sessions are the assistant's kept conversations, drawn in
        // a part of the window of their own.
        // The count on the switch's Tasks, and what the assistant offers
        // of them, need the tasks read, whether or not they are shown.
        self.sidebar
            .update(cx, |sidebar, cx| sidebar.list_issues(cx));
        let sessions = sessions_open.then(|| {
            // Its head is the switcher of projects, the workspace's, and
            // the switch that chooses the list under it.
            let head = div()
                .flex_none()
                .flex()
                .flex_col()
                .child(self.render_switcher(cx))
                .child(self.render_list_switch(cx))
                .into_any_element();
            let body = (self.left_list == LeftList::Tasks).then(|| self.render_tasks(window, cx));
            let list = self.assistant.update(cx, |assistant, cx| {
                assistant.render_sessions(head, body, cx)
            });
            div()
                .relative()
                .w(px(widths.sessions))
                .flex_none()
                .h_full()
                .child(list)
                .child(self.render_grip("sessions-grip", Edge::Right, Dragged::Sessions, cx))
        });
        // As wide as it was dragged beside the editor; with the editor
        // hidden, all there is up to the sidebar.
        let assistant = assistant_open.then(|| {
            div()
                .relative()
                .h_full()
                .map(|part| {
                    if editor_open {
                        part.w(px(widths.assistant)).flex_none()
                    } else {
                        part.flex_1().min_w_0()
                    }
                })
                .child(self.assistant.clone())
                .when(sessions_open, |part| {
                    part.child(self.render_grip(
                        "assistant-grip-left",
                        Edge::Left,
                        Dragged::Sessions,
                        cx,
                    ))
                })
                .when(editor_open, |part| {
                    part.child(self.render_grip(
                        "assistant-grip",
                        Edge::Right,
                        Dragged::Assistant,
                        cx,
                    ))
                })
                .when(!editor_open && sidebar_open, |part| {
                    part.child(self.render_grip(
                        "assistant-grip-right",
                        Edge::Right,
                        Dragged::Sidebar,
                        cx,
                    ))
                })
        });
        // The editor fills what the others leave.
        let editor = editor_open.then(|| {
            div()
                .relative()
                .flex_1()
                .min_w_0()
                .h_full()
                .flex()
                .child(self.editor.clone())
                // With nothing open, what was opened lately, over the
                // text.
                .children(self.render_recent(cx))
                .when(sidebar_open, |part| {
                    part.child(self.render_grip("editor-grip", Edge::Right, Dragged::Sidebar, cx))
                })
                .when(assistant_open, |part| {
                    part.child(self.render_grip(
                        "editor-grip-left",
                        Edge::Left,
                        Dragged::Assistant,
                        cx,
                    ))
                })
                .when(!assistant_open && sessions_open, |part| {
                    part.child(self.render_grip(
                        "editor-grip-left",
                        Edge::Left,
                        Dragged::Sessions,
                        cx,
                    ))
                })
                // Over the top of the text, above the cover that puts
                // it away when the rest is clicked.
                .when(palette_open, |part| {
                    part.child(
                        deferred(
                            div()
                                .absolute()
                                .top(px(PALETTE_TOP))
                                .left_0()
                                .right_0()
                                .px_2()
                                .flex()
                                .justify_center()
                                .child(self.palette.clone()),
                        )
                        .with_priority(1),
                    )
                })
        });
        let sidebar = sidebar_open.then(|| {
            div()
                .relative()
                .w(px(widths.sidebar))
                .flex_none()
                .h_full()
                .child(self.sidebar.clone())
                .child(self.render_grip("sidebar-grip", Edge::Left, Dragged::Sidebar, cx))
        });
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(theme.background)
            .text_color(theme.text)
            .text_size(px(13.))
            .when(self.in_window_menu, |root| {
                root.child(self.render_menu_bar(cx))
            })
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    // The sessions are at the left, the whole height of
                    // the window.
                    .children(sessions)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .flex()
                            .flex_col()
                            // The assistant, the editor and the sidebar,
                            // side by side.
                            .child(
                                div()
                                    .relative()
                                    .flex_1()
                                    .min_h_0()
                                    .flex()
                                    .children(assistant)
                                    .children(editor)
                                    .children(sidebar)
                                    .children(panel_height.map(|_| {
                                        self.render_grip(
                                            "parts-grip-bottom",
                                            Edge::Bottom,
                                            Dragged::Panel,
                                            cx,
                                        )
                                    })),
                            )
                            // The terminals, under the three of them.
                            .children(panel_height.map(|height| {
                                div()
                                    .relative()
                                    .h(px(height))
                                    .flex_none()
                                    .child(self.terminals.clone())
                                    .child(self.render_grip(
                                        "panel-grip",
                                        Edge::Top,
                                        Dragged::Panel,
                                        cx,
                                    ))
                            })),
                    )
                    // The rail is at the right edge, the whole height: the
                    // terminals are not under it.
                    .child(self.render_rail(cx)),
            )
            // Hears the mouse all over the window while a line is dragged.
            .children(
                self.dragged
                    .is_some()
                    .then(|| follow(cx.entity(), Self::drag_to, Self::stop_dragging)),
            )
            // Setup, over a cover of its own: the whole window under it.
            .children(
                self.assistant
                    .update(cx, |assistant, cx| assistant.render_setup(window, cx)),
            )
            // The menu of projects, the form of a new one, and the
            // question asked before leaving chats at work.
            .children(self.render_project_menu(cx))
            .children(self.render_new_project(window, cx))
            .children(self.render_leaving(cx))
            .when(menu_open, |root| {
                // Covers the window under the open menu, so a click anywhere
                // else closes the menu instead of reaching the UI.
                let close = || {
                    cx.listener(|this, _: &MouseDownEvent, _window, cx| {
                        this.open_menu = None;
                        this.switcher.close_menu();
                        this.sidebar
                            .update(cx, |sidebar, cx| sidebar.close_context_menu(cx));
                        this.terminals
                            .update(cx, |terminals, cx| terminals.close_menu(cx));
                        this.assistant
                            .update(cx, |assistant, cx| assistant.close_menu(cx));
                        this.editor
                            .update(cx, |editor, cx| editor.close_tab_menu(cx));
                        this.palette.update(cx, |palette, cx| palette.dismiss(cx));
                        cx.notify();
                    })
                };
                root.child(deferred(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .occlude()
                        .on_mouse_down(MouseButton::Left, close())
                        .on_mouse_down(MouseButton::Right, close()),
                ))
            })
    }
}
