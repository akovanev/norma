//! The assistant, to the left of the text: conversations with a model,
//! one to a tab. What the model says is drawn as Markdown as it comes,
//! each tool it uses is a card that asks the user's leave where their
//! settings do, a menu chooses the model, and what sends a message stops
//! the answer while one is coming.
//!
//! Who the model is and how it is talked to is in the model crate
//! (`model::agent`): Claude Code and Codex, as the user has them
//! installed, and the models Ollama keeps on this machine. A provider is
//! started by the first message, never by opening a folder or the panel.

mod agents;
mod attach;
mod closing;
mod commands;
pub(crate) mod composer;
mod draft;
mod effort;
pub mod export;
mod folder;
mod history;
mod markdown;
mod orchestration;
mod pictures;
mod plan;
mod presence;
mod profile;
mod said_menu;
mod search;
pub(crate) mod selection;
mod servers;
mod setup;
mod subagents;
mod tab_menu;
mod task_link;
mod usage;

pub(crate) use plan::card_button;

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    ops::Range,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use gpui::{
    Anchor, AnyElement, App, Bounds, ClickEvent, ClipboardItem, Context, Div, ElementId,
    EventEmitter, FocusHandle, FollowMode, FontWeight, HighlightStyle, ListAlignment, ListState,
    MouseButton, MouseDownEvent, ObjectFit, Pixels, Point, ScrollEvent, SharedString, Stateful,
    Task, UniformListScrollHandle, Window, anchored, canvas, deferred, div, img, list, prelude::*,
    px, relative,
};

pub use self::agents::{
    AGENT_ROW_HEIGHT, AGENTS_BOTTOM, AGENTS_BOTTOM_PADDING, AGENTS_HEADING_HEIGHT,
};
pub use self::commands::COMMAND_ROWS;
pub use self::folder::FOLDER_ROW_HEIGHT;
pub use self::history::{HISTORY_HEADING_HEIGHT, SESSION_ROW_HEIGHT};
pub use self::orchestration::{
    AGENTS_TOGGLE_WIDTH, AT_ONCE_BUTTON_WIDTH, AT_ONCE_COUNT_WIDTH, AT_ONCE_HEADING_HEIGHT,
    AT_ONCE_ROW_HEIGHT, CLAUDE_AGENT_ROW_HEIGHT, MINUTES_WIDTH, ORCHESTRATION_COLUMNS_HEIGHT,
    ORCHESTRATION_HEAD_HEIGHT, ORCHESTRATION_INTRO_HEIGHT, RESET_ROW_HEIGHT, SIDE_SWITCH_WIDTH,
    SheetSide, WORK_BUTTON_GAP, WORK_BUTTON_WIDTH, WORK_ROW_HEIGHT,
};
pub use self::profile::{
    PROFILE_HEAD_HEIGHT, PROFILE_INTRO_HEIGHT, PROFILE_ROW_HEIGHT, ProfileRow, Standing,
};
pub use self::said_menu::TaskChoice;
pub use self::servers::{
    SERVER_BUTTON_WIDTH, SERVER_ROW_HEIGHT, SERVERS_ABOUT_HEIGHT, SERVERS_SAID_HEIGHT,
    SIGN_IN_POLL, SIGN_IN_TIMEOUT,
};
pub use self::setup::{
    SETUP_ENTRY_HEIGHT, SETUP_LINE_HEIGHT, SETUP_SECTION_HEIGHT, SetupSection, setup_content,
    setup_section_center,
};
pub use self::tab_menu::TabCommand;
pub use self::task_link::TASK_REMOVED;
use self::{
    commands::Suggesting,
    composer::{Input, Layout},
    history::Listing,
    markdown::{Link, Prepared},
    pictures::{Pasted, Picture},
    selection::{Marker, Piece, Selection, Spots, place_at, word_at},
};
use super::{
    editor::display::CODE_FONT,
    icons::{self, ICON_SIZE, icon},
    layout::PANEL_HEADER_HEIGHT,
    resize::follow,
    sidebar::DraggedFile,
    theme::theme,
    zoom::{
        WheelSteps, ZoomedList, at_factor, conversation_factor, scaled, sheet_height, sheet_text,
        wheel_zooms,
    },
};
use crate::{
    app::actions::{
        AcceptCommand, Backspace, CloseCommands, CloseFile, Copy, Cut, Delete, DeleteWordLeft,
        DeleteWordRight, Find, FindNext, FindPrevious, GoToDefinition, GoToImplementations,
        GoToReferences, MoveDown, MoveLeft, MoveRight, MoveToEnd, MoveToLineEnd, MoveToLineStart,
        MoveToStart, MoveUp, MoveWordLeft, MoveWordRight, Newline, NextCommand, Paste,
        PreviousCommand, Redo, Replace, RunCommand, SelectAll, SelectDown, SelectLeft, SelectRight,
        SelectToEnd, SelectToLineEnd, SelectToLineStart, SelectToStart, SelectUp, SelectWordLeft,
        SelectWordRight, SendMessage, StopAgent, Undo,
    },
    model::{
        agent::{
            self, Asks, Command, Event, Leave, Model, Options, Provider, Session, Tool,
            agents::Agents, presence::Presences,
        },
        chats,
        code_link::{self, Target},
        orchestration::integrate::{Changes, FileChange},
        session,
        text_area::TextArea,
    },
};

/// What is said of a conversation with the orchestrator where nothing it
/// hands work to may be started (the UI test, with neither stood in).
const ORCHESTRATOR_NOT_ASKED: &str = "Nothing the orchestrator hands work to may be started here.";
/// The longest name of a tab, in characters: the start of what was first
/// said in its conversation.
/// The notice over the message once Apply or Discard turned the
/// orchestrator off.
const DEACTIVATED: &str = "Orchestrator deactivated";
/// What the empty message says after an Apply that left review findings.
const FIX_HINT: &str = "Fix review findings";
const LONGEST_TITLE: usize = 32;
/// How many lines of what a tool was given, and of what it answered, are
/// drawn; the rest is counted.
const TOOL_LINES: usize = 60;
/// How many lines of what a tool asks to be allowed are in view at once;
/// more of them scroll.
const ASKED_LINES: usize = 16;
/// How often the time beside "Working…" is drawn again.
pub const TICK: Duration = Duration::from_secs(1);
/// How tall a row of the menu of models is.
pub const MENU_ROW_HEIGHT: f32 = 26.;
/// How much of the panel's height, under its tabs, is over the message
/// while nothing was said yet.
pub const WELCOME_SHARE: f32 = 0.38;
/// The size of what is said, at 100%: the size of the panel's text.
const TEXT_SIZE: f32 = 13.;
/// How big a picture waiting to be sent is drawn over the message, and
/// the mark in its corner that takes it away.
pub const ATTACHED_SIZE: f32 = 48.;
pub const ATTACHED_REMOVE_SIZE: f32 = 16.;
/// What is said of Ollama where only `main.rs` may ask the real one.
const OLLAMA_NOT_ASKED: &str = "Ollama is not running.";
/// What the menu of models says after the name of a provider the user
/// is known not to be signed in to.
const SIGNED_OUT: &str = "signed out · see Profile";

/// What the panel tells whoever is listening.
pub enum AssistantEvent {
    /// The panel was hidden while it had the keyboard, which is free for
    /// something else.
    Left,
    /// A link in an answer leads to this place in the code, which is
    /// still to be found in the open folders.
    Follow(Target),
    /// Cmd/Ctrl and the wheel over the conversation zoom by these steps.
    Zoom(i32),
    /// What a run of the orchestrator changed is to be applied to the
    /// folder, by the editor's rules; the workspace says back what came
    /// of it (`AssistantPanel::applied`).
    Apply(Changes),
    /// A file a run changed is to be compared, as it was and as the run
    /// made it.
    Compare(PathBuf, FileChange),
    /// The file of a subagent is to be deleted as the tree deletes one:
    /// asked first, then to the Trash, its tab closed; the workspace then
    /// has the list read again (`AssistantPanel::claude_agents_changed`).
    DeleteAgent(PathBuf),
    /// The menu of what was said opened: the workspace says which tasks
    /// it can be added to (`AssistantPanel::set_task_choices`).
    AskTasks,
    /// What was said is to be added to the discussion of the task `issue`
    /// as `kind`, by `author`, from the conversation `chat` (its kept id);
    /// the workspace says back what came of it
    /// (`AssistantPanel::added_to_task`).
    AddToTask {
        issue: String,
        kind: crate::model::issues::EntryKind,
        author: String,
        text: String,
        chat: String,
    },
    /// A task is to be made of the draft of the conversation `chat` (its
    /// kept id, titled `chat_title`), drafted by `author` (`draft.rs`);
    /// the workspace says back what came of it
    /// (`AssistantPanel::draft_saved`).
    CreateTask {
        chat: String,
        chat_title: String,
        author: String,
        draft: crate::model::issues::Draft,
    },
    /// The draft of the conversation `chat` is to be added to the task
    /// `issue`; the workspace says back what came of it.
    AddDraftToTask {
        issue: String,
        chat: String,
        author: String,
        draft: crate::model::issues::Draft,
    },
    /// The task with this id, which a chat is linked to, is to be shown
    /// in its tab (`task_link.rs`).
    ShowTask(String),
}

/// What the orchestrator is called where a model is named: Norma's own,
/// not Claude Code's subagents, which the sheet's other side sets.
pub const ORCHESTRATOR: &str = "Orchestrator (Norma)";

/// Names a conversation for as long as it is there: its place among the
/// tabs shifts when one before it is closed, while its model answers
/// later.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ChatId(u64);

/// What is known of what a provider offers: its models, or its commands.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Offers<T = Vec<Model>> {
    /// Nothing: it was never asked.
    Unknown,
    /// It is being asked.
    Asking,
    Known(T),
    /// It could not be asked, and why.
    Failed(String),
}

/// How far a tool has got.
#[derive(Debug, Clone, PartialEq, Eq)]
enum ToolState {
    Running,
    /// It waits for the user's leave, asked by this request.
    Asking(String),
    Allowed,
    Denied,
    /// It was asked about and nobody answered: the turn ended first.
    Unanswered,
    Done,
    Failed,
    /// It was running when its turn was stopped.
    Stopped,
}

impl ToolState {
    fn label(&self) -> &'static str {
        match self {
            ToolState::Running => "Running",
            ToolState::Asking(_) => "Waiting",
            ToolState::Allowed => "Allowed",
            ToolState::Denied => "Denied",
            ToolState::Unanswered => "Not answered",
            ToolState::Done => "Done",
            ToolState::Failed => "Failed",
            ToolState::Stopped => "Stopped",
        }
    }
}

/// A tool the model used, as its card shows it.
struct ToolCard {
    tool: Tool,
    /// What it works on, as the head of the card says it: a path inside
    /// the open folder from there on.
    summary: SharedString,
    /// What it was given and what it answered, cut to what is drawn.
    detail: SharedString,
    /// All it was given, while it asks: what is allowed is what is shown.
    asked: Option<SharedString>,
    /// What allowing it comes to, while it asks.
    asks: Asks,
    answer: Option<SharedString>,
    state: ToolState,
    /// The card shows what the tool was given and what it answered.
    open: bool,
}

/// What is drawn of a tool, where it is in the conversation.
struct ToolView {
    /// The names of its run, which it is the first of.
    line: Option<Range<usize>>,
    /// Its card.
    card: bool,
}

/// A part of a conversation, in the order they came.
enum Part {
    /// What the user said, and the pictures said with it.
    Mine {
        text: SharedString,
        pictures: Vec<Picture>,
    },
    /// A block of what the model said, by the key the provider gave it.
    Answer {
        block: String,
        text: String,
        prepared: Prepared,
    },
    Tool(ToolCard),
    /// A line from the panel itself: that a turn was stopped, or failed.
    Note {
        text: SharedString,
        error: bool,
    },
}

/// What a tab that shows an agent's conversation shows it for: such a
/// tab is read only, has no provider of its own, and is never kept.
struct AgentOf {
    /// The conversation whose model, or one of whose agents, started it.
    parent: ChatId,
    /// The use of the tool that started it, which names it for as long
    /// as its conversation is open ([`agent::agents::Agent::tool`]).
    tool: String,
    /// It is still to do something: its tools are drawn as those of a
    /// turn under way.
    live: bool,
}

/// A picture pasted into the message, which is sent with it.
struct Attached {
    /// Names it while it is read, which is done elsewhere and ends later.
    id: u64,
    /// As it is sent and shown, once it has been read.
    picture: Option<Picture>,
}

/// One conversation.
struct Chat {
    id: ChatId,
    /// Its name in the history of the workspace, for as long as it is
    /// kept there.
    saved_id: String,
    /// When it began, and when something was last said in it.
    created: u64,
    updated: u64,
    /// The start of what was first said, for its tab.
    title: Option<SharedString>,
    provider: Provider,
    /// The model chosen; `None` for the provider's own choice.
    model: Option<Model>,
    /// How hard the model is told to think; `None` for as the provider
    /// has it set.
    effort: Option<String>,
    /// Whether each message asks Claude Code or Codex to prefer subagents
    /// (`subagents.rs`).
    subagents: bool,
    review: bool,
    /// The model the last turn ran on, as the provider names it.
    running: Option<String>,
    /// The tokens of the model's last call: what it read and wrote.
    tokens: u64,
    /// The agents the model started, while it or any of them is still
    /// at work. Not kept with the conversation.
    agents: Agents,
    /// What each agent the model started was told, said and did, by the
    /// use of the tool that started it ([`Event::Subagent`]): for as long
    /// as the conversation is open, after the agent is done too. Not kept
    /// with the conversation, nor exported.
    agent_said: HashMap<String, Vec<Event>>,
    /// The agent whose conversation this tab shows, for a tab that shows
    /// one: then it is never sent anything, kept or listed.
    agent_of: Option<AgentOf>,
    /// The provider's end of it, from the first message on.
    session: Option<Session>,
    /// The roles passed to this Codex process stay fixed until it restarts.
    codex_hint: String,
    /// Hears from the session's threads that there is news.
    _woken: Option<Task<()>>,
    /// The folder of the project it works in, once chosen or once its
    /// provider was started (`folder.rs`); until then the default one.
    folder: Option<PathBuf>,
    /// The folder its provider was started in, while it runs.
    started_in: Option<PathBuf>,
    /// The task it was started from, while it is linked (`task_link.rs`).
    task: Option<task_link::TaskLink>,
    /// What the conversation can be gone on with if its program ends.
    resume: Option<String>,
    /// Its provider was started to go on with `resume`, and has not said
    /// yet that it does.
    resuming: bool,
    /// What the user said last, with its pictures, to say again to a
    /// provider that could not go on with the conversation and was
    /// started anew.
    last_said: Option<(String, Vec<agent::Image>)>,
    resend: bool,
    parts: Vec<Part>,
    /// Which parts are in view, and how tall each is, at the zoom.
    list: ZoomedList,
    /// The model is answering.
    busy: bool,
    /// When the turn under way began, by the executor's clock (which the
    /// UI test moves): what "Working…" counts from.
    began: Option<Instant>,
    /// How long each turn that ended here took, by the part it starts
    /// at. Not kept with the conversation.
    took: HashMap<usize, Duration>,
    /// What the session had spent in all, as last heard: replaced by each
    /// `Spent`, never added to. When Claude Code is started anew (a
    /// resume, a change of model) its totals start over, and so do these.
    /// Not kept with the conversation.
    spent: Option<agent::Spent>,
    /// What had been spent when each turn that ended here ended, by the
    /// part it starts at. Not kept with the conversation.
    spent_at: HashMap<usize, agent::Spent>,
    /// The runs of tools drawn as their cards though words came after
    /// them, by the part each starts at. Not kept with the conversation.
    open_runs: HashSet<usize>,
    /// The plan the orchestrator made, while it waits to be run or is
    /// being run (`plan.rs`).
    plan: Option<plan::PlanCard>,
    /// What a run changed, while it waits to be applied or let go, or is
    /// being applied (`plan.rs`).
    changes: Option<plan::ChangesCard>,
    /// A task being drafted from it, or drafted, waiting on a card over
    /// the message (`draft.rs`). Never kept.
    draft: Option<draft::DraftCard>,
    /// It was asked to stop and has not said that it has.
    stopping: bool,
    /// The message being typed.
    message: TextArea,
    /// The pictures pasted into it, in the order they were.
    attached: Vec<Attached>,
    /// The files, folders and lines attached to it (`attach.rs`).
    files: Vec<crate::model::mention::Attachment>,
    /// Where the rows of the message were last drawn.
    layout: Rc<RefCell<Layout>>,
    /// The part of the message the system is still composing.
    composing: Option<Range<usize>>,
    /// Why the last message was not sent.
    refused: Option<SharedString>,
    /// The orchestrator was turned off by Apply or Discard: a notice over
    /// the message says so until it is dismissed, a message is sent, the
    /// provider or model changes, or the orchestrator is chosen again.
    /// Never kept.
    deactivated: bool,
    /// An Apply left review findings: the empty message says to fix them.
    /// Cleared as `deactivated` is. Never kept.
    fix_hint: bool,
    /// The row chosen in the menu of commands, and whether it was put
    /// away.
    suggesting: Suggesting,
    /// The note `/status` wrote (`usage.rs`), by its part, while the
    /// limits it says are still being asked for: written again when they
    /// come.
    status_at: Option<usize>,
    /// What is selected of what was said, to be copied. Never while
    /// something is selected in the message.
    selection: Option<Selection>,
    /// What was answered to the tools that asked, for tests: with no
    /// provider behind the conversation, nothing else hears it.
    answered: Vec<(String, bool)>,
}

/// A menu of the row under the message, open for a conversation at a
/// place in the window.
struct Menu {
    chat: ChatId,
    position: Point<Pixels>,
    kind: MenuKind,
    /// The older models are listed too.
    more: bool,
}

/// What a menu of the row under the message lists.
#[derive(Debug, Clone, PartialEq, Eq)]
enum MenuKind {
    Models,
    /// How hard the model is to think (`effort.rs`).
    Effort,
    /// The folder of the project it works in (`folder.rs`).
    Folder,
    /// The agents at work in the conversation it was opened in
    /// (`agents.rs`).
    Agents,
    /// What can be done to one agent of the orchestrator's at work, named
    /// by its id: opened by a right click on its row (`agents.rs`).
    Agent(String),
    /// What can be done to a tab, the one of `Menu::chat`: opened by a
    /// right click on it (`tab_menu.rs`).
    Tab,
    /// What can be done to what was said: opened by a right click in the
    /// conversation (`said_menu.rs`).
    Said(Box<said_menu::SaidMenu>),
}

/// A row of the menu of models.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuRow {
    /// Norma's orchestrator, which plans and hands the work out: the
    /// first row, over the providers of models.
    Orchestrator,
    /// The name of a provider, over its models.
    Provider(Provider),
    Model(Model),
    /// Why a provider has no models to list.
    Note(String),
    /// Lists the older models as well.
    More,
}

pub struct AssistantPanel {
    /// In the order of their tabs. Never empty.
    chats: Vec<Chat>,
    /// Index in `chats` of the one being shown.
    active: usize,
    /// The panel is shown. Hiding it keeps the conversations going.
    open: bool,
    next_id: u64,
    /// The project's own folder for what is not a conversation's (the
    /// sheets, `/status`, Allow all): its first folder by name, or No
    /// project's scratch folder. A conversation works in its own
    /// (`folder.rs`).
    folder: Option<PathBuf>,
    /// The project's folders, by name; none in No project.
    folders: Vec<PathBuf>,
    /// The file shown in the editor, as the workspace last said: a new
    /// conversation works in the folder of the project it is in.
    shown_file: Option<PathBuf>,
    /// Where the chip of the conversation's folder and the rows of its
    /// menu were painted last (`folder.rs`), for the test.
    folder_spots: folder::FolderSpots,
    /// What the tasks are, by id, as the workspace last said while they
    /// were known, and where the chip of a chat's task was painted last
    /// (`task_link.rs`).
    task_briefs: Option<HashMap<String, crate::model::issues::Brief>>,
    task_spots: task_link::TaskSpots,
    /// The providers as they are installed may be started. Only `main.rs`
    /// says so: a test never starts the user's own Claude Code.
    installed: bool,
    /// Which providers are set up on this machine, as far as is known
    /// (`presence.rs`): looked for only where `installed`, or said by a
    /// test. Unknown is taken as there.
    presences: Presences,
    /// The program to run as Claude Code, where Ollama is, and the
    /// program to run as Codex, instead of the real ones. For tests.
    claude_program: Option<(String, Vec<String>)>,
    ollama_host: Option<String>,
    codex_program: Option<(String, Vec<String>)>,
    /// The tools a model of Ollama's was let use in the open folders
    /// without asking again, by every conversation: until something
    /// else is opened (`leave`) or the app is quit. Kept nowhere.
    leave: Leave,
    /// The models each provider offers, as far as is known.
    claude: Offers,
    ollama: Offers,
    codex: Offers,
    /// The commands Claude Code takes: those a conversation started in
    /// the folder said, or else those one started away from it did.
    commands: Offers<Vec<Command>>,
    /// Keeps the row chosen in the menu of commands in view.
    command_scroll: UniformListScrollHandle,
    /// The conversation and the name the menu of commands was last drawn
    /// for, while it showed commands.
    command_seen: Option<(ChatId, String)>,
    /// The menu of files typed after `@` (`attach.rs`).
    mentions: attach::Mentions,
    /// The model chosen last, which new conversations start with, and
    /// how hard it was told to think.
    chosen: Option<Model>,
    chosen_effort: Option<String>,
    /// Whether the last conversation changed asked for subagents.
    chosen_subagents: bool,
    /// Agents, under the sessions, shows what it lists.
    agents_open: bool,
    /// The agent chosen in a list of them: its conversation, and the
    /// agent in it (`None` for the model itself).
    agent_chosen: Option<(ChatId, Option<String>)>,
    menu: Option<Menu>,
    /// The menu of a conversation's tab (`export.rs`).
    export_menu: Option<export::ExportMenu>,
    /// Keyboard focus of the field a message is typed in.
    focus: FocusHandle,
    /// The sheet of MCP servers, open in Setup's popup (`servers.rs`, `setup.rs`),
    /// with the Claude Code it asks, and the keyboard focus of its filter.
    servers: Option<servers::ServersSheet>,
    servers_focus: FocusHandle,
    /// The sheet that searches what was said (`search.rs`), its field's
    /// keyboard, and a place found in a conversation being opened again,
    /// to scroll to once it is shown.
    search: Option<search::SearchSheet>,
    search_focus: FocusHandle,
    pending_reveal: Option<search::Reveal>,
    /// The sheet of the orchestrator's setup, open in Setup's popup
    /// (`orchestration.rs`), the keyboard focus it takes, and the setup
    /// with where it is kept.
    orchestration: Option<orchestration::OrchestrationSheet>,
    orchestration_focus: FocusHandle,
    /// The profile, open in Setup's popup (`profile.rs`), the keyboard
    /// focus it takes, and whether the user is signed in to each
    /// provider that has an account, as far as is known: asked of their
    /// programs only where `installed`, or said by a test. Not known is
    /// taken as signed in.
    profile: Option<profile::ProfileSheet>,
    /// The section of Setup shown last, which its row opens on.
    setup_last: SetupSection,
    profile_focus: FocusHandle,
    accounts: crate::model::agent::account::Accounts,
    /// The programs are being asked whether they are signed in.
    asking_accounts: bool,
    /// How much of their limits each provider says is used (`usage.rs`),
    /// asked where `accounts` is, or said by a test; and the providers
    /// being asked.
    usages: crate::model::agent::usage::Usages,
    asking_usage: Vec<Provider>,
    orchestration_kept: orchestration::SetupKept,
    /// Where the user's own subagents of Claude Code are
    /// (`~/.claude/agents`), listed on the sheet's Claude Code side. Only
    /// `main.rs` says (`use_claude_agents`), so the UI test never reads
    /// the user's.
    user_agents: Option<PathBuf>,
    /// A selection is being dragged out in the message.
    selecting: bool,
    /// A selection is being dragged out in what was said.
    selecting_text: bool,
    /// Where the texts of the conversation were painted in the frame
    /// being shown, for the mouse.
    spots: Spots,
    /// The tasks what was said can be added to, as the workspace said them
    /// when the menu of what was said opened (`said_menu.rs`); `None`
    /// while not known.
    task_choices: Option<Vec<TaskChoice>>,
    /// Where the rows of the menu of what was said were painted last.
    said_spots: said_menu::SaidSpots,
    /// Where the buttons of a plan's card were painted (`plan.rs`).
    plan_buttons: plan::PlanButtons,
    /// The question asked before tabs of working chats close, and where
    /// its buttons and the tabs' × were painted (`closing.rs`).
    closing: Option<closing::Closing>,
    closing_spots: closing::Spots,
    /// Where the buttons of a draft's card were painted (`draft.rs`), and
    /// how many drafts were asked for, which names each.
    draft_buttons: draft::DraftButtons,
    next_draft: u64,
    /// Where each task's Edit on the plan card was painted last.
    plan_edit_buttons: plan::EditButtons,
    /// Where the × of the notice that the orchestrator was turned off was
    /// painted last.
    deactivated_button: Rc<RefCell<Option<Bounds<Pixels>>>>,
    /// Where runs of the orchestrator keep their copies, once `main.rs`
    /// says (`use_runs`).
    runs: Option<PathBuf>,
    /// The conversation whose run's changes the workspace is applying.
    applying: Option<ChatId>,
    /// Where the conversations are kept, once `main.rs` (or a test) says.
    store: Option<Arc<chats::Store>>,
    /// What is open, which the conversations are kept for.
    key: Option<session::Key>,
    /// Counts the pictures pasted, to name each.
    next_attached: u64,
    /// Counts what was handed over to be kept, so that what was handed
    /// over last is what stays.
    saving_turn: u64,
    /// The conversations kept for what is open, as far as they are known:
    /// drawn in the list of sessions, beside the panel.
    listed: Listing,
    /// History, under the open sessions, shows what it lists.
    history_open: bool,
    /// What went wrong the last time a kept conversation was opened or
    /// forgotten.
    history_error: Option<SharedString>,
    /// The kept conversations forgotten in this run, which a list read
    /// before their files were gone would still have.
    forgotten: HashSet<String>,
    /// How far Cmd/Ctrl and the wheel over the conversation have gone
    /// towards a step of zooming.
    wheel: WheelSteps,
    /// Draws the panel again each second while a turn is under way in
    /// any conversation, for the time beside "Working…".
    ticker: Option<Task<()>>,
}

impl EventEmitter<AssistantEvent> for AssistantPanel {}

impl AssistantPanel {
    pub fn new(cx: &mut Context<Self>) -> Self {
        // The conversations are kept, and their providers go with the app,
        // however it is quit.
        cx.on_app_quit(|this, _| {
            this.save_all_now();
            for chat in &mut this.chats {
                chat.session = None;
            }
            this.servers = None;
            async {}
        })
        .detach();
        let mut this = Self {
            chats: Vec::new(),
            active: 0,
            // Shown from the start; nothing is started by showing it.
            open: true,
            next_id: 0,
            folder: None,
            folders: Vec::new(),
            shown_file: None,
            folder_spots: folder::FolderSpots::default(),
            task_briefs: None,
            task_spots: task_link::TaskSpots::default(),
            installed: false,
            presences: Presences::default(),
            claude_program: None,
            ollama_host: None,
            codex_program: None,
            leave: Leave::default(),
            claude: Offers::Unknown,
            ollama: Offers::Unknown,
            codex: Offers::Unknown,
            commands: Offers::Unknown,
            command_scroll: UniformListScrollHandle::new(),
            command_seen: None,
            mentions: attach::Mentions::default(),
            chosen: None,
            chosen_effort: None,
            chosen_subagents: false,
            agents_open: false,
            agent_chosen: None,
            menu: None,
            export_menu: None,
            focus: cx.focus_handle(),
            servers: None,
            servers_focus: cx.focus_handle(),
            search: None,
            search_focus: cx.focus_handle(),
            pending_reveal: None,
            orchestration: None,
            orchestration_focus: cx.focus_handle(),
            profile: None,
            setup_last: SetupSection::Servers,
            profile_focus: cx.focus_handle(),
            accounts: Default::default(),
            asking_accounts: false,
            usages: Default::default(),
            asking_usage: Vec::new(),
            orchestration_kept: orchestration::SetupKept::default(),
            user_agents: None,
            selecting: false,
            selecting_text: false,
            spots: Spots::default(),
            task_choices: None,
            said_spots: Default::default(),
            plan_buttons: plan::PlanButtons::default(),
            closing: None,
            closing_spots: closing::Spots::default(),
            draft_buttons: draft::DraftButtons::default(),
            next_draft: 0,
            plan_edit_buttons: plan::EditButtons::default(),
            deactivated_button: Rc::default(),
            runs: None,
            applying: None,
            store: None,
            key: None,
            next_attached: 0,
            saving_turn: 0,
            listed: Listing::Unknown,
            history_open: false,
            history_error: None,
            forgotten: HashSet::new(),
            wheel: WheelSteps::default(),
            ticker: None,
        };
        let first = this.new_conversation();
        this.chats.push(first);
        this
    }

    /// A conversation in which nothing was said yet, with the model
    /// chosen last.
    fn new_conversation(&mut self) -> Chat {
        self.next_id += 1;
        let list = ListState::new(0, ListAlignment::Top, px(400.));
        // The end stays in view as the answer grows, until the user
        // scrolls away from it.
        list.set_follow_mode(FollowMode::Tail);
        let now = chats::now();
        Chat {
            id: ChatId(self.next_id),
            saved_id: chats::new_id(),
            created: now,
            updated: now,
            title: None,
            provider: self
                .chosen
                .as_ref()
                .map_or_else(|| self.first_provider(), |model| model.provider),
            model: self.chosen.clone(),
            effort: self.chosen_effort.clone(),
            subagents: self.chosen_subagents,
            review: false,
            running: None,
            tokens: 0,
            agents: Agents::default(),
            agent_said: HashMap::new(),
            agent_of: None,
            session: None,
            codex_hint: String::new(),
            _woken: None,
            folder: None,
            started_in: None,
            task: None,
            resume: None,
            resuming: false,
            last_said: None,
            resend: false,
            parts: Vec::new(),
            list: ZoomedList::new(list),
            busy: false,
            began: None,
            took: HashMap::new(),
            spent: None,
            spent_at: HashMap::new(),
            open_runs: HashSet::new(),
            plan: None,
            changes: None,
            draft: None,
            stopping: false,
            message: TextArea::default(),
            attached: Vec::new(),
            files: Vec::new(),
            layout: Rc::default(),
            composing: None,
            refused: None,
            deactivated: false,
            fix_hint: false,
            suggesting: Suggesting::default(),
            status_at: None,
            selection: None,
            answered: Vec::new(),
        }
    }

    // ---- What tests and the workspace ask ----

    /// Whether the panel is to be drawn.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// How many conversations there are.
    pub fn count(&self) -> usize {
        self.chats.len()
    }

    /// Which conversation is shown, counting from the left of the tabs.
    pub fn active(&self) -> usize {
        self.active
    }

    /// The names on the tabs.
    pub fn titles(&self) -> Vec<String> {
        self.chats
            .iter()
            .map(|chat| chat.name().to_string())
            .collect()
    }

    /// Whether the dot on each tab is green: its model is at work.
    pub fn working_dots(&self) -> Vec<bool> {
        self.chats.iter().map(Chat::working).collect()
    }

    /// Whether the model of the conversation being shown is answering.
    pub fn is_busy(&self) -> bool {
        self.shown().is_some_and(|chat| chat.busy)
    }

    /// What is said over the message of the conversation being shown
    /// while its model answers: "Working…" and for how long, as drawn;
    /// or that agents work on, once its turn is over.
    pub fn working_label(&self, cx: &App) -> Option<String> {
        let chat = self.shown()?;
        chat.active()
            .then(|| working_text(chat, cx.background_executor().now()))
    }

    /// What is said beside Copy under the last turn of the conversation
    /// being shown, if anything: how long that turn took.
    pub fn worked_label(&self) -> Option<String> {
        let chat = self.shown()?;
        let last = chat.parts.len().checked_sub(1)?;
        chat.worked_for(last)
    }

    /// What is said beside Copy under each turn of the conversation being
    /// shown that ended with tokens spent, oldest first. For tests.
    pub fn spent_labels(&self) -> Vec<String> {
        let Some(chat) = self.shown() else {
            return Vec::new();
        };
        (0..chat.parts.len())
            .filter(|&index| chat.closes_turn(index))
            .filter_map(|index| chat.spent_for(index))
            .collect()
    }

    /// Whether the panel is drawn again each second, for the time beside
    /// "Working…". For tests.
    pub fn is_ticking(&self) -> bool {
        self.ticker.is_some()
    }

    /// Draws the panel again each second while a turn is under way in
    /// any conversation, or an agent of one still works, and not
    /// otherwise.
    fn keep_ticking(&mut self, cx: &mut Context<Self>) {
        // Called wherever what is at work may have changed: so are the
        // tabs of the agents.
        self.refresh_agent_tabs();
        let busy = self.chats.iter().any(Chat::active);
        if !busy {
            self.ticker = None;
        } else if self.ticker.is_none() {
            self.ticker = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(TICK).await;
                    let going = this.update(cx, |this, cx| {
                        if this.chats.iter().any(Chat::active) {
                            cx.notify();
                            true
                        } else {
                            this.ticker = None;
                            false
                        }
                    });
                    if !matches!(going, Ok(true)) {
                        break;
                    }
                }
            }));
        }
    }

    /// The message being typed in the conversation being shown.
    pub fn message(&self) -> String {
        self.shown()
            .map_or(String::new(), |chat| chat.message.text().to_string())
    }

    /// Where the caret is in that message, in bytes of it.
    pub fn caret(&self) -> usize {
        self.shown().map_or(0, |chat| chat.message.head())
    }

    /// Where the part at `index` of the conversation being shown was last
    /// drawn, if it is in view. For tests that click on what is in it.
    pub fn part_bounds(&self, index: usize) -> Option<gpui::Bounds<Pixels>> {
        self.shown()?.list.bounds_for_item(index)
    }

    /// What is selected in that message.
    pub fn selected_message(&self) -> String {
        self.shown().map_or(String::new(), |chat| {
            chat.message.selected_text().to_string()
        })
    }

    /// What is selected of what was said in the conversation being shown,
    /// as it would be copied.
    pub fn selected_said(&self) -> String {
        self.shown()
            .and_then(|chat| Some(chat.selection?.text(|part| chat.pieces_of(part))))
            .unwrap_or_default()
    }

    /// Why the last message was not sent, if it was not.
    pub fn refusal(&self) -> Option<String> {
        self.shown()?.refused.as_ref().map(ToString::to_string)
    }

    /// The pictures waiting to be sent with the message, in words; one
    /// still being read is "…".
    pub fn attached(&self) -> Vec<String> {
        let Some(chat) = self.shown() else {
            return Vec::new();
        };
        chat.attached
            .iter()
            .map(|attached| match &attached.picture {
                Some(picture) => picture.label(),
                None => "…".to_string(),
            })
            .collect()
    }

    /// The conversation being shown, a line for each part: who said it,
    /// then what, and the pictures said with it.
    pub fn transcript(&self) -> Vec<String> {
        let Some(chat) = self.shown() else {
            return Vec::new();
        };
        chat.parts
            .iter()
            .map(|part| match part {
                Part::Mine { text, pictures } => {
                    let mut line = format!("me: {text}");
                    for picture in pictures {
                        let kept = if picture.preview.is_some() {
                            ""
                        } else {
                            ", not kept"
                        };
                        line.push_str(&format!(" [{}{kept}]", picture.label()));
                    }
                    line
                }
                Part::Answer { text, .. } => format!("answer: {text}"),
                Part::Tool(card) => format!(
                    "tool: {} {} [{}]",
                    card.tool.name,
                    card.summary,
                    card.state.label()
                ),
                Part::Note { text, error: true } => format!("error: {text}"),
                Part::Note { text, error: false } => format!("note: {text}"),
            })
            .collect()
    }

    /// How the tools of the conversation being shown are drawn, a line
    /// for each thing drawn: `card: Read` for a card, `line: Read Edit`
    /// for the names a run of them was made into. For tests.
    pub fn drawn_tools(&self) -> Vec<String> {
        let Some(chat) = self.shown() else {
            return Vec::new();
        };
        let mut drawn = Vec::new();
        for (index, part) in chat.parts.iter().enumerate() {
            let Part::Tool(card) = part else {
                continue;
            };
            let view = chat.tool_view(index);
            if let Some(run) = view.line {
                let names: Vec<&str> = chat.parts[run]
                    .iter()
                    .filter_map(|part| match part {
                        Part::Tool(card) => Some(card.tool.name.as_str()),
                        _ => None,
                    })
                    .collect();
                drawn.push(format!("line: {}", names.join(" ")));
            }
            if view.card {
                drawn.push(format!("card: {}", card.tool.name));
            }
        }
        drawn
    }

    /// What the button that opens the menu of models says.
    pub fn model_label(&self) -> String {
        self.shown()
            .map_or(String::new(), |chat| self.label_of(chat))
    }

    /// Who provides the conversation being shown.
    pub fn shown_provider(&self) -> Option<Provider> {
        self.shown().map(|chat| chat.provider)
    }

    /// The rows of the menu of models, top to bottom, if it is open.
    pub fn menu(&self) -> Option<Vec<MenuRow>> {
        self.menu
            .as_ref()
            .filter(|menu| menu.kind == MenuKind::Models)
            .map(|menu| self.menu_rows(menu.more))
    }

    /// What was answered to the tools that asked in the conversation
    /// being shown since this was last asked: the request, and whether
    /// it was allowed. For tests.
    pub fn take_answers(&mut self) -> Vec<(String, bool)> {
        self.shown_mut()
            .map_or(Vec::new(), |chat| std::mem::take(&mut chat.answered))
    }

    /// Lets the providers be started as they are installed: the user's
    /// own Claude Code and Codex, and Ollama where it listens. Only
    /// `main.rs` calls this, so the UI test never starts any of them.
    /// Looks for each, on a background thread, starting none.
    pub fn use_installed(&mut self, cx: &mut Context<Self>) {
        self.installed = true;
        self.look_for_providers(cx);
        self.look_for_accounts(cx);
    }

    /// Runs `program` with `arguments` as Claude Code from now on.
    pub fn set_claude_program(&mut self, program: &str, arguments: &[&str]) {
        self.claude_program = Some((
            program.to_string(),
            arguments.iter().map(ToString::to_string).collect(),
        ));
        self.claude = Offers::Unknown;
    }

    /// Asks Ollama at `host` from now on.
    pub fn set_ollama_host(&mut self, host: &str) {
        self.ollama_host = Some(host.to_string());
        self.ollama = Offers::Unknown;
    }

    /// Runs `program` with `arguments` as Codex from now on (it is passed
    /// `app-server` after them).
    pub fn set_codex_program(&mut self, program: &str, arguments: &[&str]) {
        self.codex_program = Some((
            program.to_string(),
            arguments.iter().map(ToString::to_string).collect(),
        ));
        self.codex = Offers::Unknown;
    }

    /// Whether Codex may be asked at all: as it is installed, or a
    /// stand-in for it. Its models are listed only then, so where it may
    /// not be, the menu is as it was before there was a Codex.
    pub(super) fn codex_listed(&self) -> bool {
        (self.installed || self.codex_program.is_some()) && !self.is_missing(Provider::Codex)
    }

    fn shown(&self) -> Option<&Chat> {
        self.chats.get(self.active)
    }

    fn shown_mut(&mut self) -> Option<&mut Chat> {
        self.chats.get_mut(self.active)
    }

    fn index_of(&self, id: ChatId) -> Option<usize> {
        self.chats.iter().position(|chat| chat.id == id)
    }

    /// The message of the conversation `id`, for the field that draws it:
    /// its text, what is selected, where the caret is, what is being
    /// composed, and where its rows are kept.
    #[allow(clippy::type_complexity)]
    fn message_of(
        &self,
        id: ChatId,
    ) -> Option<(
        SharedString,
        Range<usize>,
        usize,
        Option<Range<usize>>,
        Rc<RefCell<Layout>>,
    )> {
        let chat = &self.chats[self.index_of(id)?];
        Some((
            SharedString::from(chat.message.text().to_string()),
            chat.message.selection(),
            chat.message.head(),
            chat.composing.clone(),
            chat.layout.clone(),
        ))
    }

    /// What the field of the conversation `id` says while it is empty.
    fn hint_of(&self, id: ChatId) -> SharedString {
        let index = self.index_of(id);
        if index.is_some_and(|index| self.chats[index].fix_hint) {
            return FIX_HINT.into();
        }
        let provider = index.map_or(Provider::Claude, |index| self.chats[index].provider);
        format!("Ask {}…", provider.name()).into()
    }

    /// What the empty message of the conversation shown says, for tests.
    pub fn message_hint(&self) -> String {
        self.hint_of(self.shown().map_or(ChatId(0), |chat| chat.id))
            .to_string()
    }

    /// The notice that the orchestrator was turned off, if the
    /// conversation shown has it, for tests.
    pub fn deactivated_notice(&self) -> Option<String> {
        self.shown()?.deactivated.then(|| DEACTIVATED.to_string())
    }

    /// The middle of the × of that notice, where it was painted last, if
    /// it is drawn, for tests.
    pub fn deactivated_button(&self) -> Option<(f32, f32)> {
        self.shown()?.deactivated.then_some(())?;
        let bounds = (*self.deactivated_button.borrow())?;
        let center = bounds.center();
        Some((f32::from(center.x), f32::from(center.y)))
    }

    /// Puts the notice that the orchestrator was turned off away, as its
    /// × does, for tests.
    pub fn dismiss_deactivated(&mut self, cx: &mut Context<Self>) {
        if let Some(chat) = self.shown_mut() {
            chat.deactivated = false;
            cx.notify();
        }
    }

    // ---- Showing, opening and closing ----

    /// Gives the message the keyboard.
    pub fn focus_message(&self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
    }

    /// Shows the panel if it is hidden, with the keyboard in the message;
    /// hides it if it is shown. The app has nothing that hides it: only
    /// the UI test's harness does, for the scenarios written for the text
    /// alone.
    pub fn toggle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.open {
            self.hide(window, cx);
        } else {
            self.open = true;
            window.focus(&self.focus, cx);
            cx.notify();
        }
    }

    /// Whether the keys typed go to the message.
    pub fn has_keyboard(&self, window: &Window) -> bool {
        self.focus.is_focused(window)
    }

    /// Hides the panel. The conversations go on. For the UI test's
    /// harness only.
    pub fn hide(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.open {
            return;
        }
        self.open = false;
        self.menu = None;
        self.selecting = false;
        self.selecting_text = false;
        if self.focus.is_focused(window) {
            cx.emit(AssistantEvent::Left);
        }
        cx.notify();
    }

    /// Shows a conversation in which nothing was said yet: the one being
    /// shown if it is such, or a new one in a tab of its own.
    pub fn new_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.fresh_chat();
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// What [`Self::new_chat`] does but give the message the keyboard:
    /// for `/new`, typed where it already is.
    fn fresh_chat(&mut self) {
        self.menu = None;
        let untouched =
            |chat: &Chat| chat.parts.is_empty() && !chat.busy && chat.agent_of.is_none();
        if !self.shown().is_some_and(untouched) {
            let chat = self.new_conversation();
            self.chats.push(chat);
            self.active = self.chats.len() - 1;
        }
        self.open = true;
        self.selecting = false;
        self.selecting_text = false;
    }

    /// Shows the conversation at `index` and gives its message the
    /// keyboard.
    pub fn show(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index >= self.chats.len() {
            return;
        }
        self.active = index;
        self.menu = None;
        self.selecting = false;
        self.selecting_text = false;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Closes the conversation at `index`, which ends its provider and
    /// whatever it was doing, and closes the tabs of its agents. Closing
    /// the tab of an agent does nothing to the agent. The last one leaves
    /// a new one behind.
    pub fn close(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= self.chats.len() {
            return;
        }
        self.menu = None;
        self.selecting = false;
        self.selecting_text = false;
        // It stays in the history, as it is now.
        self.save(index, cx);
        self.remove_chat(index);
        self.keep_ticking(cx);
        cx.notify();
    }

    /// Takes the conversation at `index` away, and the tabs of its
    /// agents with it. The one shown stays shown if it is still there;
    /// otherwise the one that took its place, or the last. The last one
    /// leaves a new one behind.
    fn remove_chat(&mut self, index: usize) {
        let id = self.chats[index].id;
        let shown = self.shown().map(|chat| chat.id);
        self.chats.retain(|chat| {
            chat.id != id && chat.agent_of.as_ref().is_none_or(|of| of.parent != id)
        });
        if self.chats.is_empty() {
            let chat = self.new_conversation();
            self.chats.push(chat);
        }
        self.active = shown
            .and_then(|shown| self.index_of(shown))
            .unwrap_or(index.min(self.chats.len() - 1));
    }

    /// Whether the tab at `index` shows an agent's conversation, read
    /// only. For tests.
    pub fn is_agent_tab(&self, index: usize) -> bool {
        self.chats
            .get(index)
            .is_some_and(|chat| chat.agent_of.is_some())
    }

    /// The tabs of the agents are drawn as at work while their agents
    /// are, and as done once they are, or once their conversation has
    /// forgotten them.
    fn refresh_agent_tabs(&mut self) {
        for at in 0..self.chats.len() {
            let Some(of) = &self.chats[at].agent_of else {
                continue;
            };
            let live = self.index_of(of.parent).is_some_and(|parent| {
                self.chats[parent]
                    .agents
                    .of_tool(&of.tool)
                    .is_some_and(|agent| agent.state.is_live())
            });
            let tab = &mut self.chats[at];
            if let Some(of) = &mut tab.agent_of
                && of.live != live
            {
                of.live = live;
                // A tool it was running when it ended was stopped with it.
                if !live {
                    tab.finish_tools();
                }
                tab.turn_changed();
            }
        }
    }

    /// What the agent started by the use of `tool` in the conversation at
    /// `index` was told, said or did: kept for the conversation, and
    /// shown in the agent's tab if it has one.
    fn heard_from_agent(&mut self, index: usize, tool: String, event: Event) {
        let parent = self.chats[index].id;
        let folder = self.folder_of(&self.chats[index]);
        let tab = self.chats.iter_mut().find(|tab| {
            tab.agent_of
                .as_ref()
                .is_some_and(|of| of.parent == parent && of.tool == tool)
        });
        if let Some(tab) = tab {
            tab.hear_from_agent(event.clone(), folder.as_deref());
        }
        self.chats[index]
            .agent_said
            .entry(tool)
            .or_default()
            .push(event);
    }

    /// The conversation what a test says is heard in: the one shown, or
    /// for the tab of an agent, the conversation that started it.
    fn hearing(&self) -> usize {
        self.shown()
            .and_then(|chat| chat.agent_of.as_ref())
            .and_then(|of| self.index_of(of.parent))
            .unwrap_or(self.active)
    }

    // ---- Saying and hearing ----

    /// Why the conversation at `index` can't be gone on with, if it can't.
    fn why_not(&self, index: usize) -> Option<String> {
        let chat = &self.chats[index];
        // A run works in copies of a project's repository: No project,
        // whose folder is a scratch one, has none.
        if chat.provider == Provider::Orchestrator
            && self.key.as_ref().is_some_and(|key| key.is_no_project())
        {
            return Some("The orchestrator works in a project: open a folder first.".to_string());
        }
        if chat.provider.needs_folder() && self.folder_of(chat).is_none() {
            return Some(format!(
                "Open a folder first: {} works in it.",
                chat.provider.name()
            ));
        }
        if chat.provider == Provider::Ollama && chat.model.is_none() {
            return Some("Choose a model first.".to_string());
        }
        None
    }

    /// Sends the message being typed, which starts a turn.
    pub fn send(&mut self, cx: &mut Context<Self>) {
        // With no provider set up there is no one to send to; what was
        // typed stays.
        if self.no_provider() {
            return;
        }
        let index = self.active;
        // Nothing is said to an agent here: its tab is read only.
        let Some(chat) = self.chats.get(index).filter(|chat| chat.agent_of.is_none()) else {
            return;
        };
        let mut text = chat.message.text().trim().to_string();
        // `/orchestrate …` hands the rest to the orchestrator: in a
        // conversation of its own, unless this is one.
        if let Some(rest) = plan::orchestrate_rest(&text).map(str::to_string) {
            if self.chats[index].provider != Provider::Orchestrator {
                let chat = &mut self.chats[index];
                chat.message.take();
                chat.suggesting = Suggesting::default();
                chat.refused = None;
                let empty = rest.is_empty();
                self.open_orchestrator(rest);
                if !empty {
                    self.send(cx);
                }
                cx.notify();
                return;
            }
            text = rest;
        }
        // Codex's commands are Norma's own, carried out here: during a
        // turn too.
        if self.local_command(index, &text, cx) {
            return;
        }
        // The servers are listed here, not by Claude Code in words: during
        // a turn too.
        if self.is_servers_command(index, &text) {
            let chat = &mut self.chats[index];
            chat.message.take();
            chat.suggesting = Suggesting::default();
            chat.refused = None;
            self.open_servers(cx);
            return;
        }
        let chat = &self.chats[index];
        // One turn at a time: what is typed meanwhile waits in the field.
        // And nothing is sent while a picture is still being read.
        let reading = chat.attached.iter().any(|one| one.picture.is_none());
        if (text.is_empty() && chat.attached.is_empty() && chat.files.is_empty())
            || chat.busy
            || reading
        {
            return;
        }
        if let Some(why) = self.why_not(index) {
            self.chats[index].refused = Some(why.into());
            cx.notify();
            return;
        }
        self.menu = None;
        let chat = &mut self.chats[index];
        chat.message.take();
        chat.suggesting = Suggesting::default();
        chat.composing = None;
        chat.refused = None;
        chat.deactivated = false;
        chat.fix_hint = false;
        if chat.title.is_none() {
            chat.title = Some(match chat.files.first() {
                _ if !text.is_empty() => title_of(&text).into(),
                Some(file) => file.short().into(),
                None => "Picture".into(),
            });
        }
        // What is attached is told after what was typed, and said so; and
        // before it, the task the chat was started from, once.
        let files = std::mem::take(&mut chat.files);
        let text = match self.take_task_block(index) {
            Some(brief) => crate::model::issues::with_task(&text, &brief),
            None => text,
        };
        let chat = &mut self.chats[index];
        let text = crate::model::mention::with_attached(&text, &files);
        // The pictures go to the provider whole; what stays to be shown
        // is the small copy of each.
        let mut pictures: Vec<Picture> = std::mem::take(&mut chat.attached)
            .into_iter()
            .filter_map(|attached| attached.picture)
            .collect();
        let images: Vec<agent::Image> = pictures
            .iter_mut()
            .filter_map(|picture| picture.image.take())
            .collect();
        chat.push(Part::Mine {
            text: text.clone().into(),
            pictures,
        });
        // While the conversation prefers subagents, what is sent has
        // the request after it; what is shown and kept does not.
        let text = self.sent_text(index, text);
        let chat = &mut self.chats[index];
        let text = if chat.carries_earlier() {
            agent::with_earlier(&chat.said_before(), &text)
        } else {
            text
        };
        chat.last_said = Some((text.clone(), images.clone()));
        chat.updated = chats::now();
        // What was just said is seen, wherever the list was scrolled to.
        chat.list.set_follow_mode(FollowMode::Tail);
        self.save(index, cx);
        cx.notify();
        if self.chats[index].session.is_none()
            && let Err(why) = self.start(index, cx)
        {
            self.chats[index].note(why, true);
            self.save(index, cx);
            return;
        }
        let now = cx.background_executor().now();
        // The orchestrator plans by the setup as it is now; a plan that
        // waited is let go for the new one.
        if self.chats[index].provider == Provider::Orchestrator {
            self.chats[index].plan = None;
            // A new plan lets go of what the last run left.
            if self.chats[index]
                .changes
                .as_ref()
                .is_some_and(|card| !card.applying)
            {
                self.chats[index].changes = None;
            }
            if let Some(session) = &self.chats[index].session {
                self.tell_run_settings(session);
            }
        }
        let chat = &mut self.chats[index];
        chat.begin(now);
        chat.stopping = false;
        if let Some(session) = &chat.session {
            session.send(&text, &images);
        }
        self.keep_ticking(cx);
    }

    /// Starts the provider of the conversation at `index`, and hears
    /// from it. Or says why it is not started.
    fn start(&mut self, index: usize, cx: &mut Context<Self>) -> Result<(), &'static str> {
        // It works in its own folder of the project from now on: the one
        // chosen, or the default one as it is now, which it keeps.
        let folder = self.folder_of(&self.chats[index]);
        if !self.folders.is_empty() {
            self.chats[index].folder = folder.clone();
        }
        let chat = &self.chats[index];
        let mut options = Options::new(chat.provider);
        options.model = chat.model.as_ref().map(|model| model.id.clone());
        options.effort = chat.effort.clone();
        options.folder = folder.clone();
        // And may reach the project's other folders, never another's
        // (each provider leaves out those that are not there). A run's
        // workers are given none.
        if chat.provider != Provider::Orchestrator {
            options.also = self.folders.clone();
        }
        options.resume = chat.resume.clone();
        options.program = match chat.provider {
            Provider::Codex => self.codex_program.clone(),
            _ => self.claude_program.clone(),
        };
        options.host = self.ollama_host.clone();
        // A run's workers on a model of Codex's are started with it.
        options.codex_program = self.codex_program.clone();
        // What was said before, but not what was just said, which is sent.
        options.history = chat.said_before();
        options.leave = self.leave.clone();
        options.reviewer = matches!(chat.provider, Provider::Claude | Provider::Codex);
        let stands_in = match chat.provider {
            Provider::Claude | Provider::Codex => options.program.is_some(),
            Provider::Ollama => options.host.is_some(),
            Provider::Orchestrator => {
                options.program.is_some()
                    || options.host.is_some()
                    || options.codex_program.is_some()
            }
        };
        if chat.provider == Provider::Orchestrator {
            options.run = Some(self.run_settings());
        }
        // Norma's subagents, on the setup's models, where it says so.
        if chat.provider == Provider::Claude {
            options.agents = self.norma_agents_json();
        } else if chat.provider == Provider::Codex {
            options.codex_roles = self.orchestration_setup().codex_roles();
        }
        let id = chat.id;
        if !stands_in && !self.installed {
            // Nothing of the user's own is started here: as if it were
            // not installed.
            return Err(match chat.provider {
                Provider::Claude => agent::claude::NOT_INSTALLED,
                Provider::Codex => agent::codex::NOT_INSTALLED,
                Provider::Ollama => OLLAMA_NOT_ASKED,
                Provider::Orchestrator => ORCHESTRATOR_NOT_ASKED,
            });
        }
        // The session's threads only say that there is news; what the
        // news is, is looked at on the main thread.
        let (woke, woken) = async_channel::bounded(1);
        if options.provider == Provider::Codex {
            self.chats[index].codex_hint = subagents::codex_hint(&options.codex_roles);
        }
        let session = Session::start(options, move || {
            woke.try_send(()).ok();
        });
        let woken = cx.spawn(async move |this, cx| {
            while woken.recv().await.is_ok() {
                if this.update(cx, |this, cx| this.woken(id, cx)).is_err() {
                    break;
                }
            }
        });
        let chat = &mut self.chats[index];
        // Both keep the conversation themselves, and may no longer have
        // it: what was said last is said again to one started anew.
        chat.resuming =
            chat.resume.is_some() && matches!(chat.provider, Provider::Claude | Provider::Codex);
        chat.session = Some(session);
        chat._woken = Some(woken);
        chat.started_in = folder;
        // What the providers offer, for routing the run's tasks when it is
        // run: asked now, as the plan is being made.
        if self.chats[index].provider == Provider::Orchestrator {
            self.ask_models(cx);
        }
        Ok(())
    }

    /// The provider of the conversation `id` said something.
    fn woken(&mut self, id: ChatId, cx: &mut Context<Self>) {
        let Some(index) = self.index_of(id) else {
            return;
        };
        let events = match &self.chats[index].session {
            Some(session) => session.take_events(),
            None => return,
        };
        let now = cx.background_executor().now();
        let mut over = false;
        for event in latest_words(events) {
            over |= self.heard(index, event, now);
        }
        // Its provider could not go on with the conversation: what was
        // said last is said again, to one started anew.
        if std::mem::take(&mut self.chats[index].resend) {
            match self.start(index, cx) {
                Ok(()) => {
                    // The same turn, going on: its clock is not started
                    // again.
                    let chat = &mut self.chats[index];
                    chat.begin(now);
                    if let (Some(session), Some((said, images))) = (&chat.session, &chat.last_said)
                    {
                        session.send(said, images);
                    }
                }
                Err(why) => self.chats[index].note(why, true),
            }
        }
        self.chats[index].tidy_agents();
        if over {
            self.save(index, cx);
        }
        self.keep_ticking(cx);
        cx.notify();
    }

    /// Takes `events` as if the provider of the conversation being shown
    /// had said them. For tests, which need no provider for this.
    pub fn hear(&mut self, events: Vec<Event>, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        // Whoever says something is answering. With the tab of an agent
        // shown, it is the conversation that started it that hears.
        let index = self.hearing();
        self.chats[index].begin(now);
        self.hear_unasked(events, cx);
    }

    /// What the user said, put in the conversation being shown without
    /// sending it anywhere: it parts the turns. For tests.
    pub fn user_said(&mut self, text: &str) {
        let index = self.hearing();
        self.chats[index].push(Part::Mine {
            text: text.into(),
            pictures: Vec::new(),
        });
    }

    /// The same, of what a provider says with no turn under way: an
    /// agent left at work in the background, or a turn the provider
    /// begins by itself. For tests.
    pub fn hear_unasked(&mut self, events: Vec<Event>, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        let index = self.hearing();
        let mut over = false;
        for event in events {
            over |= self.heard(index, event, now);
        }
        self.chats[index].tidy_agents();
        if over {
            self.save(index, cx);
        }
        self.keep_ticking(cx);
        cx.notify();
    }

    /// Takes what the provider of the conversation at `index` said. Says
    /// whether a turn, or the provider, is over.
    fn heard(&mut self, index: usize, event: Event, now: Instant) -> bool {
        // The tab of an agent has no provider, and hears nothing itself.
        if self.chats[index].agent_of.is_some() {
            return false;
        }
        // What an agent says is its own, never the model's: not heard by
        // the agents either, or a tool it uses would be taken for one.
        if let Event::Subagent { tool, event } = event {
            self.heard_from_agent(index, tool, *event);
            return false;
        }
        let folder = self.folder_of(&self.chats[index]);
        let chat = &mut self.chats[index];
        // The end of a turn that is over already is the end of nothing,
        // for the agents either.
        let stray = matches!(event, Event::TurnEnded { .. }) && !chat.busy;
        if !stray {
            chat.agents.hear(&event, now);
        }
        match event {
            Event::Tokens(tokens) => chat.tokens = tokens,
            // What is said of the agents is taken above.
            Event::AgentStarted { .. }
            | Event::AgentProgress { .. }
            | Event::AgentModel { .. }
            | Event::AgentNext { .. }
            | Event::AgentEnded { .. }
            | Event::AgentsLive(_) => {}
            // Taken above; told is said only of an agent; what is said of
            // the servers answers what the sheet of them had every
            // conversation do too (`tell_conversations`), and the sheet
            // has a Claude Code of its own to hear.
            Event::Subagent { .. }
            | Event::Told { .. }
            | Event::Servers(_)
            | Event::ServerChanged { .. }
            | Event::ServerSignIn(_) => {}
            // The totals so far, shown under the turn that ends next.
            Event::Spent(spent) => chat.spent = Some(spent),
            // What a run changed, which waits on its card.
            Event::Changed(changes) => {
                chat.changes = Some(plan::ChangesCard {
                    changes,
                    applying: false,
                });
            }
            // A plan, which waits on its card over the message.
            Event::Planned(proposal) => {
                chat.plan = Some(plan::PlanCard::new(proposal));
            }
            Event::Started {
                model,
                conversation,
            } => {
                // A turn nobody asked for: an agent that worked on in the
                // background is done, and the model goes on by itself.
                if !chat.busy && !chat.resuming {
                    chat.begin(now);
                    chat.stopping = false;
                    chat.list.set_follow_mode(FollowMode::Tail);
                }
                chat.running = Some(model);
                chat.resuming = false;
                // What was said last has been taken: its pictures need
                // not be held to be said again.
                if let Some((_, images)) = &mut chat.last_said {
                    images.clear();
                }
                chat.resume = conversation.or(chat.resume.take());
            }
            // Of the provider of the conversation, which asked.
            Event::Models(models) => match chat.provider {
                Provider::Codex => self.codex = Offers::Known(models),
                _ => self.claude = Offers::Known(models),
            },
            // Those of the folder it works in, which one asked away from
            // it does not know.
            Event::Commands(commands) => {
                self.commands = Offers::Known(commands);
            }
            Event::Said { block, text } => chat.said_in_block(block, text),
            Event::ToolUsed(tool) => {
                chat.card(tool, folder.as_deref());
            }
            Event::ToolAnswered { id, text, failed } => chat.tool_answered(&id, &text, failed),
            Event::Asked {
                request,
                tool,
                leave,
            } => {
                let covered = folder
                    .as_deref()
                    .is_some_and(|folder| self.leave.covers(folder, leave));
                // Asked while stopping: nobody is going to answer.
                if chat.stopping {
                    chat.answer(&request, false);
                    return false;
                }
                let at = chat.card(tool.clone(), folder.as_deref());
                // What is asked is what is shown: the question's own say
                // of the tool, which may say more than its use did (Codex
                // asks apart from using).
                if let Part::Tool(card) = &mut chat.parts[at]
                    && card.tool != tool
                {
                    card.summary = summary_of(&tool, folder.as_deref()).into();
                    card.detail = clipped(&tool.detail).into();
                    card.tool = tool;
                }
                // Everything is allowed in the folder (Allow all): answered
                // here, and the card says that it was.
                if covered {
                    if let Part::Tool(card) = &mut chat.parts[at] {
                        card.state = ToolState::Allowed;
                        card.asks = leave;
                    }
                    chat.list.remeasure_items(at..at + 1);
                    chat.allow_by_all(&request);
                    return false;
                }
                if let Part::Tool(card) = &mut chat.parts[at] {
                    card.state = ToolState::Asking(request);
                    card.asks = leave;
                    card.asked = Some(card.tool.detail.trim_end().replace('\t', "    ").into());
                    card.open = true;
                }
                chat.list.remeasure_items(at..at + 1);
            }
            Event::Withdrawn { request } => chat.settle(Some(&request)),
            Event::TurnEnded { failure } => {
                // The end of a turn that is over already: a stop that
                // came as it ended by itself.
                if !chat.busy {
                    return false;
                }
                // What a provider that could not go on with the
                // conversation says of it is said once, when it ends.
                if chat.resuming && !chat.stopping {
                    return false;
                }
                let stopped = chat.stopping;
                chat.end(now);
                chat.stopping = false;
                // A question its turn ended under has nobody left to
                // hear an answer, unless an agent that works on in the
                // background asked it.
                // Nor is a tool of such an agent stopped with the turn.
                if chat.agents.live() == 0 {
                    chat.settle(None);
                    chat.finish_tools();
                }
                // A run is over, or could not begin and waits again.
                if let Some(card) = &mut chat.plan
                    && card.state == plan::PlanState::Running
                {
                    if failure.is_some() && !stopped {
                        card.state = plan::PlanState::Waiting;
                    } else {
                        chat.plan = None;
                    }
                }
                if stopped {
                    chat.note("Stopped.", false);
                } else if let Some(why) = failure {
                    chat.note(&format!("The answer failed: {why}"), true);
                }
                chat.updated = chats::now();
                chat.turn_changed();
                return true;
            }
            Event::Ended { why } if chat.resuming && !chat.stopping => {
                // Claude Code no longer has the conversation (it forgets
                // old ones, and keeps them for the folder they began in).
                chat.session = None;
                chat._woken = None;
                chat.resuming = false;
                chat.resume = None;
                let why = why.lines().next().unwrap_or("").trim().to_string();
                chat.note(
                    &format!(
                        "{} could not go on with the earlier conversation{}: going on in a new one, \
                         without what was said before.",
                        chat.provider.name(),
                        if why.is_empty() {
                            String::new()
                        } else {
                            format!(" ({why})")
                        }
                    ),
                    false,
                );
                chat.resend = chat.last_said.is_some();
                if !chat.resend {
                    chat.end(now);
                }
                return true;
            }
            Event::Ended { why } => {
                chat.session = None;
                chat._woken = None;
                chat.settle(None);
                chat.finish_tools();
                let name = chat.provider.name();
                let unasked = !chat.busy;
                chat.end(now);
                chat.stopping = false;
                // One that ended between two turns with nothing to say
                // is started again by the next message.
                if !(unasked && why.is_empty()) {
                    let said = if why.is_empty() {
                        format!("{name} ended.")
                    } else {
                        why
                    };
                    chat.note(&said, true);
                }
                chat.turn_changed();
                return true;
            }
        }
        false
    }

    /// Stops the answer that is coming in the conversation being shown,
    /// and the agents at work for it.
    pub fn stop(&mut self, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        let Some(chat) = self.shown_mut() else {
            return;
        };
        if !chat.active() || chat.stopping {
            return;
        }
        // No turn is under way, only agents left at work in the
        // background: they are stopped, and say so themselves.
        if !chat.busy {
            match &chat.session {
                Some(session) => session.stop(),
                None => {
                    chat.agents.end_all(now);
                    chat.tidy_agents();
                }
            }
            self.keep_ticking(cx);
            cx.notify();
            return;
        }
        chat.stopping = true;
        // Each question still open is refused.
        let asking: Vec<String> = chat
            .parts
            .iter()
            .filter_map(|part| match part {
                Part::Tool(ToolCard {
                    state: ToolState::Asking(request),
                    ..
                }) => Some(request.clone()),
                _ => None,
            })
            .collect();
        for request in asking {
            chat.answer(&request, false);
        }
        chat.settle(None);
        match &chat.session {
            Some(session) => session.stop(),
            // Nothing is answering: there is nothing to wait for.
            None => {
                chat.end(now);
                chat.stopping = false;
                chat.note("Stopped.", false);
                chat.turn_changed();
            }
        }
        self.keep_ticking(cx);
        cx.notify();
    }

    /// Lets the tool that asked by `request` run, or refuses it.
    pub fn answer(&mut self, request: &str, allow: bool, cx: &mut Context<Self>) {
        let Some(chat) = self.shown_mut() else {
            return;
        };
        let asked = chat
            .parts
            .iter_mut()
            .enumerate()
            .find_map(|(at, part)| match part {
                Part::Tool(card) if card.state == ToolState::Asking(request.to_string()) => {
                    Some((at, card))
                }
                _ => None,
            });
        let Some((at, card)) = asked else {
            return;
        };
        card.state = if allow {
            ToolState::Allowed
        } else {
            ToolState::Denied
        };
        card.asked = None;
        card.open = false;
        chat.list.remeasure_items(at..at + 1);
        chat.answer(request, allow);
        cx.notify();
    }

    /// Lets every tool that asks in the folder run, in every conversation,
    /// without asking: what asks now (the card Allow all was clicked on,
    /// and those waiting in the other conversations) and from now on,
    /// until it is turned off (`stop_allowing_all`) or something else is
    /// opened. What may hold secrets is still asked about each time.
    /// Nothing is allowed for longer than that (`Session::allow_by_all`).
    pub fn allow_all(&mut self, cx: &mut Context<Self>) {
        let Some(folder) = self.folder.clone() else {
            return;
        };
        // Every folder of the project, whichever a conversation works in.
        for one in self.project_folders() {
            self.leave.allow_all(&one);
        }
        // That one is among those answered here.
        for chat in &mut self.chats {
            let waiting: Vec<(usize, String)> = chat
                .parts
                .iter()
                .enumerate()
                .filter_map(|(at, part)| match part {
                    Part::Tool(ToolCard {
                        state: ToolState::Asking(request),
                        asks,
                        ..
                    }) if self.leave.covers(&folder, *asks) => Some((at, request.clone())),
                    _ => None,
                })
                .collect();
            for (at, request) in waiting {
                if let Part::Tool(card) = &mut chat.parts[at] {
                    card.state = ToolState::Allowed;
                    card.asked = None;
                    card.open = false;
                }
                chat.list.remeasure_items(at..at + 1);
                chat.allow_by_all(&request);
            }
        }
        cx.notify();
    }

    /// Whether every tool that asks in the folder is allowed without
    /// asking (Allow all).
    pub fn allows_all(&self) -> bool {
        self.folder
            .as_deref()
            .is_some_and(|folder| self.leave.allows_all(folder))
    }

    /// Tools ask again in the folder, as before Allow all.
    pub fn stop_allowing_all(&mut self, cx: &mut Context<Self>) {
        for folder in self.project_folders() {
            self.leave.stop_allowing_all(&folder);
        }
        cx.notify();
    }

    /// A link in an answer was clicked: a web address opens in the
    /// browser, a file in the editor ("src/main.rs#L10" at its line).
    pub fn follow_link(&mut self, address: &str, cx: &mut Context<Self>) {
        if ["http://", "https://", "mailto:"]
            .iter()
            .any(|scheme| address.starts_with(scheme))
        {
            cx.open_url(address);
            return;
        }
        if let Some(target) = code_link::of_address(address) {
            cx.emit(AssistantEvent::Follow(target));
        }
    }

    /// A link was clicked in what was said, unless the press and the
    /// release selected some of it (a drag, a double click), which is
    /// what they were for.
    fn follow(&mut self, link: &Link, cx: &mut Context<Self>) {
        let selected = self
            .shown()
            .and_then(|chat| chat.selection)
            .is_some_and(|selection| !selection.is_empty());
        if selected {
            return;
        }
        match link {
            Link::Address(address) => self.follow_link(address, cx),
            Link::Code(target) => cx.emit(AssistantEvent::Follow(target.clone())),
        }
    }

    // ---- The models ----

    /// What the button of the models says for `chat`: the model chosen,
    /// or the one its last turn ran on, or who provides it.
    fn label_of(&self, chat: &Chat) -> String {
        // The orchestrator, and the model of Claude Code's that plans for
        // it where one was chosen.
        if chat.provider == Provider::Orchestrator {
            return match &chat.model {
                Some(model) => format!("{ORCHESTRATOR} · {}", model.name),
                None => ORCHESTRATOR.to_string(),
            };
        }
        if let Some(model) = &chat.model {
            return model.name.clone();
        }
        let Some(running) = &chat.running else {
            return chat.provider.name().to_string();
        };
        // By the name its provider gives it, not the one that stands for
        // whichever is current.
        let offers = match chat.provider {
            Provider::Codex => &self.codex,
            _ => &self.claude,
        };
        let known = match offers {
            Offers::Known(models) => models
                .iter()
                .find(|model| model.resolved == *running && model.id != "default"),
            _ => None,
        };
        known.map_or(running.clone(), |model| model.name.clone())
    }

    /// The rows of the menu of models: each provider, then its models or
    /// why it has none.
    fn menu_rows(&self, more: bool) -> Vec<MenuRow> {
        let mut rows = vec![MenuRow::Orchestrator];
        for provider in Provider::CHAT {
            let offers = match provider {
                // One that is not set up is not offered.
                _ if self.is_missing(provider) => continue,
                Provider::Claude => &self.claude,
                Provider::Ollama => &self.ollama,
                Provider::Codex if self.codex_listed() => &self.codex,
                // Not among the providers of models, or not to be asked.
                Provider::Codex | Provider::Orchestrator => continue,
            };
            rows.push(MenuRow::Provider(provider));
            match offers {
                Offers::Unknown | Offers::Asking => {
                    rows.push(MenuRow::Note(format!("Asking {}…", provider.name())));
                }
                Offers::Failed(why) => rows.push(MenuRow::Note(why.clone())),
                Offers::Known(models) if models.is_empty() => {
                    rows.push(MenuRow::Note("No models.".to_string()));
                }
                Offers::Known(models) => {
                    let older = models.iter().any(|model| model.more);
                    let mut listed: Vec<_> =
                        models.iter().filter(|model| more || !model.more).collect();
                    listed.sort_by_cached_key(|model| model.name.to_lowercase());
                    rows.extend(listed.into_iter().cloned().map(MenuRow::Model));
                    if older && !more {
                        rows.push(MenuRow::More);
                    }
                }
            }
        }
        rows
    }

    /// Opens the menu of models for the conversation being shown, at
    /// `position`, and asks the providers what they offer.
    pub fn open_menu(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        // With no provider set up there is nothing to choose.
        if self.no_provider() {
            return;
        }
        let Some(chat) = self.shown() else {
            return;
        };
        self.menu = Some(Menu {
            chat: chat.id,
            position,
            kind: MenuKind::Models,
            more: false,
        });
        self.ask_models(cx);
        cx.notify();
    }

    /// Whether the menu of models is open, or the one of the formats a
    /// conversation is exported in.
    pub fn menu_is_open(&self) -> bool {
        self.menu.is_some() || self.open_export_menu().is_some()
    }

    pub fn close_menu(&mut self, cx: &mut Context<Self>) {
        if self.menu.take().is_some() | self.export_menu.take().is_some() {
            cx.notify();
        }
    }

    /// Asks Claude Code for its models and its commands, those of the two
    /// not known yet, on a background thread: of one started away from
    /// any folder of the user's and ended at once.
    fn ask_claude(&mut self, cx: &mut Context<Self>) {
        // Not where it is known not to be set up.
        if self.is_missing(Provider::Claude) {
            return;
        }
        let models = matches!(self.claude, Offers::Unknown | Offers::Failed(_));
        let commands = matches!(self.commands, Offers::Unknown | Offers::Failed(_));
        if !models && !commands {
            return;
        }
        if self.claude_program.is_none() && !self.installed {
            let why = agent::claude::NOT_INSTALLED.to_string();
            self.claude = Offers::Failed(why.clone());
            self.commands = Offers::Failed(why);
            return;
        }
        if models {
            self.claude = Offers::Asking;
        }
        if commands {
            self.commands = Offers::Asking;
        }
        let program = self.claude_program.clone();
        cx.spawn(async move |this, cx| {
            let offered = cx
                .background_spawn(async move { agent::claude::offered(program.as_ref()) })
                .await;
            this.update(cx, |this, cx| {
                // A conversation may have said meanwhile, and its say
                // stands.
                let (models, commands) = match offered {
                    Ok(offered) => (
                        Offers::Known(offered.models),
                        Offers::Known(offered.commands),
                    ),
                    Err(error) => (
                        Offers::Failed(error.to_string()),
                        Offers::Failed(error.to_string()),
                    ),
                };
                if this.claude == Offers::Asking {
                    this.claude = models;
                }
                if this.commands == Offers::Asking {
                    this.commands = commands;
                }
                // A plan may wait for what is offered.
                this.tell_all_run_settings();
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Asks Codex for its models, on a background thread, if they are not
    /// known: of one started away from any folder of the user's and ended
    /// at once. Nothing where it may not be asked.
    fn ask_codex(&mut self, cx: &mut Context<Self>) {
        if !self.codex_listed() || matches!(self.codex, Offers::Known(_) | Offers::Asking) {
            return;
        }
        self.codex = Offers::Asking;
        let program = self.codex_program.clone();
        cx.spawn(async move |this, cx| {
            let offered = cx
                .background_spawn(async move { agent::codex::offered(program.as_ref()) })
                .await;
            this.update(cx, |this, cx| {
                // A conversation may have said meanwhile, and its say
                // stands.
                if this.codex == Offers::Asking {
                    this.codex = match offered {
                        Ok(models) => Offers::Known(models),
                        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                            Offers::Failed(agent::codex::NOT_INSTALLED.to_string())
                        }
                        Err(error) => Offers::Failed(error.to_string()),
                    };
                }
                // A plan may wait for what is offered.
                this.tell_all_run_settings();
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Asks each provider for its models, on a background thread: Claude
    /// Code and Codex once, Ollama each time, as it may have been started
    /// since.
    fn ask_models(&mut self, cx: &mut Context<Self>) {
        // What was missing may have been set up since, or signed in to
        // or out of.
        self.look_again(cx);
        self.look_for_accounts(cx);
        if matches!(self.claude, Offers::Unknown | Offers::Failed(_)) {
            self.ask_claude(cx);
        }
        self.ask_codex(cx);
        if self.ollama_host.is_none() && !self.installed {
            self.ollama = Offers::Failed(OLLAMA_NOT_ASKED.to_string());
            return;
        }
        if !matches!(self.ollama, Offers::Known(_)) {
            self.ollama = Offers::Asking;
        }
        let host = self.ollama_host.clone();
        cx.spawn(async move |this, cx| {
            let models = cx
                .background_spawn(async move { agent::ollama::models(host.as_deref()) })
                .await;
            this.update(cx, |this, cx| {
                this.ollama_answered(models.is_ok(), cx);
                this.ollama = match models {
                    Ok(models) => Offers::Known(models),
                    Err(why) => Offers::Failed(why),
                };
                // A plan may wait for what is offered.
                this.tell_all_run_settings();
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Whether the models of both providers are known, or known not to
    /// be had. For tests, which wait for it.
    pub fn models_are_settled(&self) -> bool {
        let settled = |offers: &Offers| matches!(offers, Offers::Known(_) | Offers::Failed(_));
        settled(&self.claude)
            && settled(&self.ollama)
            && (!self.codex_listed() || settled(&self.codex))
    }

    /// Goes on with `model` in the conversation being shown. A model of
    /// another provider can't go on with what this one was told: it gets
    /// a conversation of its own, unless nothing was said here yet.
    pub fn choose_model(&mut self, model: Model, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        self.chosen = Some(model.clone());
        let Some(chat) = self.shown_mut() else {
            return;
        };
        // A model of Claude Code's chosen in a conversation with the
        // orchestrator is the one that plans for it.
        let plans = chat.provider == Provider::Orchestrator && model.provider == Provider::Claude;
        if chat.provider == model.provider || plans {
            if let Some(session) = &chat.session {
                session.set_model(&model.id);
            }
            // A level the model does not take is not asked of it.
            if chat
                .effort
                .as_ref()
                .is_some_and(|effort| !model.efforts.contains(effort))
            {
                chat.effort = None;
                if let Some(session) = &chat.session {
                    session.set_effort(None);
                }
            }
            chat.model = Some(model);
            chat.refused = None;
            chat.deactivated = false;
            chat.fix_hint = false;
            let index = self.active;
            self.save(index, cx);
        } else if chat.parts.is_empty() && !chat.busy {
            chat.session = None;
            chat._woken = None;
            chat.resume = None;
            chat.running = None;
            chat.provider = model.provider;
            chat.effort = None;
            chat.model = Some(model);
            chat.refused = None;
            chat.deactivated = false;
            chat.fix_hint = false;
        } else {
            let chat = self.new_conversation();
            self.chats.push(chat);
            self.active = self.chats.len() - 1;
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }

    // ---- The message ----

    /// Changes the message being typed, and draws it again.
    fn edit(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut TextArea)) {
        if let Some(chat) = self.shown_mut() {
            chat.composing = None;
            chat.refused = None;
            // One selection at a time: the message's from now on.
            chat.selection = None;
            change(&mut chat.message);
            cx.notify();
        }
    }

    /// Moves the caret a row up or down, as the rows were last drawn.
    fn move_rows(&mut self, down: bool, select: bool, cx: &mut Context<Self>) {
        let Some(chat) = self.shown_mut() else {
            return;
        };
        chat.selection = None;
        let head = chat.message.head();
        let to = {
            let layout = chat.layout.borrow();
            if down {
                layout.below(head)
            } else {
                layout.above(head)
            }
        };
        chat.message.move_to(to, select);
        cx.notify();
    }

    fn copy(&mut self, cut: bool, cx: &mut Context<Self>) {
        let Some(chat) = self.shown_mut() else {
            return;
        };
        // What is selected of what was said, which can't be cut.
        if let Some(selection) = chat.selection.filter(|selection| !selection.is_empty()) {
            let said = selection.text(|part| chat.pieces_of(part));
            if !said.is_empty() {
                cx.write_to_clipboard(ClipboardItem::new_string(said));
            }
            return;
        }
        let selected = chat.message.selected_text().to_string();
        if selected.is_empty() {
            return;
        }
        cx.write_to_clipboard(ClipboardItem::new_string(selected));
        if cut {
            self.edit(cx, TextArea::backspace);
        }
    }

    fn paste(&mut self, cx: &mut Context<Self>) {
        let Some(item) = cx.read_from_clipboard() else {
            return;
        };
        match pictures::pasted(&item) {
            Pasted::Text(text) => {
                let text = text.replace("\r\n", "\n");
                self.edit(cx, |message| message.insert(&text));
            }
            Pasted::Picture(image) => self.attach(image, cx),
            Pasted::Nothing => {}
        }
    }

    /// Takes a pasted picture to send with the message being typed. It
    /// is read on a background thread, and is there to send once it has
    /// been.
    fn attach(&mut self, image: gpui::Image, cx: &mut Context<Self>) {
        self.next_attached += 1;
        let id = self.next_attached;
        let Some(chat) = self.shown_mut() else {
            return;
        };
        let conversation = chat.id;
        chat.refused = None;
        chat.attached.push(Attached { id, picture: None });
        let reading = cx.background_spawn(async move { pictures::prepare(image) });
        cx.spawn(async move |this, cx| {
            let read = reading.await;
            this.update(cx, |this, cx| {
                // Unless its conversation was closed or it was taken
                // away meanwhile.
                let Some(chat) = this
                    .index_of(conversation)
                    .map(|index| &mut this.chats[index])
                else {
                    return;
                };
                let Some(at) = chat.attached.iter().position(|one| one.id == id) else {
                    return;
                };
                match read {
                    Ok(picture) => chat.attached[at].picture = Some(picture),
                    Err(why) => {
                        chat.attached.remove(at);
                        chat.refused = Some(why.into());
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Takes the picture at `index` of those waiting to be sent away.
    pub fn remove_attached(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(chat) = self.shown_mut()
            && index < chat.attached.len()
        {
            chat.attached.remove(index);
            cx.notify();
        }
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        let Some(chat) = self.shown_mut() else {
            return;
        };
        chat.selection = None;
        let index = chat.layout.borrow().index_at(event.position);
        match event.click_count {
            1 => chat.message.move_to(index, event.modifiers.shift),
            2 => chat.message.select_word_at(index),
            _ => chat.message.select_all(),
        }
        self.selecting = event.click_count == 1;
        cx.notify();
    }

    fn select_to(&mut self, position: Point<Pixels>, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(chat) = self.shown_mut() {
            let index = chat.layout.borrow().index_at(position);
            chat.message.move_to(index, true);
            cx.notify();
        }
    }

    fn stop_selecting(&mut self, cx: &mut Context<Self>) {
        self.selecting = false;
        self.selecting_text = false;
        cx.notify();
    }

    // ---- Selecting what was said ----

    /// The mouse went down in the conversation: a selection begins where
    /// it is, or is carried on to there with Shift; twice takes the word,
    /// three times the whole piece of text.
    fn press_text(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // The keys are the panel's from now on, or Copy would be asked
        // of the file beside it.
        window.focus(&self.focus, cx);
        let place = place_at(&self.spots.borrow(), event.position);
        let Some(chat) = self.shown_mut() else {
            return;
        };
        // One selection at a time: none in the message.
        let head = chat.message.head();
        chat.message.move_to(head, false);
        let Some(place) = place else {
            chat.selection = None;
            cx.notify();
            return;
        };
        let pieces = chat.pieces_of(place.part);
        let text = pieces.get(place.piece).map(|piece| piece.text.clone());
        let text = text.unwrap_or_default();
        chat.selection = Some(match (event.click_count, chat.selection) {
            (1, Some(selection)) if event.modifiers.shift => Selection {
                anchor: selection.anchor,
                head: place,
            },
            (1, _) => Selection::at(place),
            (2, _) => Selection::of(place, word_at(&text, place.index)),
            _ => Selection::of(place, 0..text.len()),
        });
        self.selecting_text = event.click_count == 1;
        cx.notify();
    }

    /// The mouse moved with the button held: the selection ends where it
    /// is now. Past the top or the bottom of what is in view, more comes
    /// into view.
    fn select_text_to(&mut self, position: Point<Pixels>, _: &mut Window, cx: &mut Context<Self>) {
        let place = place_at(&self.spots.borrow(), position);
        let Some(chat) = self.shown_mut() else {
            return;
        };
        if let (Some(place), Some(selection)) = (place, &mut chat.selection) {
            selection.head = place;
        }
        let view = chat.list.viewport_bounds();
        let past = if position.y < view.top() {
            position.y - view.top()
        } else if position.y > view.bottom() {
            position.y - view.bottom()
        } else {
            px(0.)
        };
        chat.list.scroll_by(past.clamp(px(-40.), px(40.)));
        cx.notify();
    }

    fn stop_selecting_text(&mut self, cx: &mut Context<Self>) {
        self.selecting_text = false;
        cx.notify();
    }

    // ---- Drawing ----

    fn render_header(&self, cx: &mut Context<Self>) -> Div {
        let theme = theme();
        // The × of a tab: there on the tab being shown, and under the
        // mouse on the others.
        let close_button = |id: ElementId, shown: bool, group: SharedString| {
            div()
                .id(id)
                .w(px(16.))
                .h(px(16.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_sm()
                .hover(|style| style.bg(theme.hover))
                .when(!shown, |close| {
                    close
                        .invisible()
                        .group_hover(group, |style| style.visible())
                })
                .child("×")
        };
        let tab = |id: ElementId, shown: bool, group: SharedString| {
            div()
                .id(id)
                .group(group)
                .h_full()
                .flex_none()
                .pl_3()
                .pr_1()
                .flex()
                .items_center()
                .gap_1()
                .cursor_pointer()
                .border_b_2()
                .map(|tab| {
                    if shown {
                        tab.border_color(theme.accent).text_color(theme.text)
                    } else {
                        tab.border_color(theme.sidebar).text_color(theme.text_muted)
                    }
                })
        };
        let tabs = self.chats.iter().enumerate().map(|(index, chat)| {
            let shown = index == self.active;
            let id = chat.id;
            let group = SharedString::from(format!("chat-tab-{}", id.0));
            let close = close_button(("close-chat", id.0).into(), shown, group.clone())
                .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    this.request_close(vec![id], event.position(), cx);
                }))
                .child(self.close_spot(id));
            tab(("chat-tab", id.0).into(), shown, group)
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    if let Some(index) = this.index_of(id) {
                        this.show(index, window, cx);
                    }
                }))
                // A right click: Close, Close Others, Close All.
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        this.open_tab_menu(id, event.position, cx);
                    }),
                )
                // A dot before the name: green while its model works,
                // grey while it is done, not started or waiting on the
                // user. The tab of an agent has the mark of one
                // instead, green while the agent is at work.
                .child(match &chat.agent_of {
                    Some(of) => icon(
                        icons::SUBAGENT,
                        if of.live { theme.working } else { theme.idle },
                    )
                    .size(px(12.))
                    .into_any_element(),
                    None => div()
                        .w(px(6.))
                        .h(px(6.))
                        .flex_none()
                        .rounded_full()
                        .bg(if chat.working() {
                            theme.working
                        } else {
                            theme.idle
                        })
                        .into_any_element(),
                })
                .child(div().max_w(px(150.)).truncate().child(chat.name()))
                .child(close)
        });
        div()
            .h(px(PANEL_HEADER_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .bg(theme.sidebar)
            .border_b_1()
            .border_color(theme.border)
            .text_size(px(12.))
            .child(
                div()
                    .id("chat-tabs")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .overflow_x_scroll()
                    .children(tabs),
            )
            // Drawn over the window, taking no room in the row.
            .children(self.render_export_menu(cx))
            .children(self.render_closing(cx))
            .child(
                div()
                    .flex_none()
                    .px_2()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(self.render_export_button(cx))
                    .child(
                        header_button("new-chat", false)
                            .text_size(px(15.))
                            .tooltip(|_, cx| cx.new(|_| Hint("New Chat")).into())
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.new_chat(window, cx)
                            }))
                            .child("+"),
                    ),
            )
    }

    /// The button that exports the conversation being shown: it opens
    /// the menu of formats under it. Always there; greyed out, and a
    /// click does nothing, where there is nothing to export.
    fn render_export_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = theme();
        let open = self.open_export_menu().is_some();
        if !self.can_export() {
            return div()
                .id("chat-export")
                .w(px(22.))
                .h(px(22.))
                .flex()
                .items_center()
                .justify_center()
                .child(icon(icons::EXPORT, theme.text_muted.opacity(0.4)));
        }
        header_button("chat-export", open)
            .tooltip(|_, cx| cx.new(|_| Hint("Export Chat")).into())
            .on_click(cx.listener(|this, event: &ClickEvent, _, cx| {
                this.toggle_export_menu(event.position(), cx)
            }))
            .child(icon(
                icons::EXPORT,
                if open { theme.text } else { theme.text_muted },
            ))
    }

    /// What is over the message in a conversation in which nothing was
    /// said yet. It takes a set share of the panel's height and stands
    /// at the bottom of it, so the message under it starts at the same
    /// place whatever is written here, and grows downwards.
    fn render_welcome(&self, chat: &Chat, cx: &mut Context<Self>) -> Div {
        let theme = theme();
        let welcome = div()
            .h(relative(WELCOME_SHARE))
            .min_h_0()
            .overflow_hidden()
            .line_height(relative(1.5))
            .flex()
            .flex_col()
            .items_center()
            .justify_end()
            .gap_2()
            .px_6()
            .pb_3();
        // With no provider set up, what to install.
        if self.no_provider() {
            return self.render_no_provider(welcome, cx);
        }
        let about = match chat.provider {
            Provider::Claude => {
                "Claude Code works in the chat's folder: it reads and changes files and runs \
                 commands, and asks first where your settings say so."
            }
            Provider::Ollama => {
                "A model on this machine: it sees what you say to it, and nothing of the \
                 open folder."
            }
            Provider::Codex => {
                "Codex works in the chat's folder: it reads and changes files and runs \
                 commands, and asks first where your settings say so."
            }
            Provider::Orchestrator => {
                "Norma's orchestrator: what you ask is planned, then done in tasks by the \
                 models set in Setup → Orchestration, each in a copy of the folder."
            }
        };
        welcome
            .child(icon(icons::SPARKLE, theme.accent).size(px(28.)).mb_1())
            .child(
                div()
                    .text_size(sheet_text(15.))
                    .font_weight(FontWeight::MEDIUM)
                    .child("How can I help?"),
            )
            .child(
                div()
                    .max_w(px(sheet_height(300.)))
                    .text_color(theme.text_muted)
                    .text_size(sheet_text(12.))
                    .line_height(relative(1.5))
                    .child(about),
            )
    }

    /// The keys of the message, under it while nothing was said yet.
    fn render_hint(&self) -> Div {
        div()
            .flex_none()
            .px_3()
            .text_center()
            .text_color(theme().text_muted)
            .text_size(sheet_text(11.))
            .child("Enter sends · Shift+Enter starts a line · Esc stops")
    }

    /// The part at `index` of the conversation `id`, as the list asks
    /// for it.
    fn render_part(&self, id: ChatId, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = theme();
        let Some(chat) = self.index_of(id).map(|at| &self.chats[at]) else {
            return div().into_any_element();
        };
        let Some(part) = chat.parts.get(index) else {
            return div().into_any_element();
        };
        let last = index + 1 == chat.parts.len();
        let marker = Marker {
            part: index,
            selection: chat.selection,
            spots: self.spots.clone(),
        };
        // Ids inside are counted from nothing in each part.
        let row = div()
            .id(("chat-part", id.0 * 1_000_000 + index as u64))
            .w_full()
            .px(scaled(14.))
            .pt(scaled(12.))
            .when(last, |row| row.pb(scaled(14.)));
        match part {
            Part::Mine { text, pictures } => row
                .flex()
                .justify_end()
                .child(
                    div()
                        .max_w(relative(0.88))
                        .px_3()
                        .py_2()
                        .rounded_lg()
                        .bg(theme.chat_mine)
                        .flex()
                        .flex_col()
                        .gap_2()
                        .children(pictures.iter().map(render_picture))
                        // Pictures said with no words are all there is.
                        .when(!text.is_empty() || pictures.is_empty(), |said| {
                            said.child(marker.plain(0, text, Vec::new()))
                        }),
                )
                .into_any_element(),
            // Blanks, with no words yet: nothing, and no room taken.
            Part::Answer { text, .. } if text.trim().is_empty() && !chat.closes_turn(index) => {
                div().into_any_element()
            }
            Part::Answer { prepared, .. } => {
                // Under the last words of a turn that is over, a button
                // that copies all the turn said, and beside it how long
                // the turn took.
                let copy = chat.closes_turn(index).then(|| {
                    let worked = chat.worked_for(index).map(|worked| {
                        div()
                            .text_size(scaled(11.))
                            .text_color(theme.text_muted)
                            .child(worked)
                    });
                    let spent = chat.spent_for(index).map(|spent| {
                        div()
                            .id("spent-tokens")
                            .text_size(scaled(11.))
                            .text_color(theme.text_muted)
                            .child(spent)
                    });
                    div()
                        .pt_1()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .id("copy-answer")
                                .h(scaled(20.))
                                .px_1()
                                .flex()
                                .items_center()
                                .gap_1()
                                .rounded_sm()
                                .cursor_pointer()
                                .text_size(scaled(11.))
                                .text_color(theme.text_muted)
                                .hover(|style| style.bg(theme.hover).text_color(theme.text))
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    let said = this
                                        .index_of(id)
                                        .map(|at| this.chats[at].said_in_turn(index));
                                    if let Some(said) = said {
                                        cx.write_to_clipboard(ClipboardItem::new_string(said));
                                    }
                                }))
                                .child(icon(icons::COPY, theme.text_muted).size(scaled(12.)))
                                .child("Copy"),
                        )
                        .children(worked)
                        .children(spent)
                });
                row.child(prepared.render(&marker, cx))
                    .children(copy)
                    .into_any_element()
            }
            Part::Tool(card) => {
                let view = chat.tool_view(index);
                // One of a run of which another is drawn: nothing, and
                // no room taken.
                if view.line.is_none() && !view.card {
                    return div().into_any_element();
                }
                // The names stand for the whole run, to the end of the
                // conversation if it goes that far.
                let ends = view
                    .line
                    .as_ref()
                    .is_some_and(|run| run.end == chat.parts.len());
                row.when(ends && !last && !view.card, |row| row.pb(scaled(14.)))
                    .flex()
                    .flex_col()
                    .gap(scaled(8.))
                    .children(view.line.map(|run| self.render_run(id, chat, run, cx)))
                    .children(
                        view.card
                            .then(|| self.render_tool(id, index, card, &marker, cx)),
                    )
                    .into_any_element()
            }
            Part::Note { text, error } => row
                .text_size(scaled(12.))
                .text_color(if *error {
                    theme.error
                } else {
                    theme.text_muted
                })
                .child(marker.plain(0, text, Vec::new()))
                .into_any_element(),
        }
    }

    /// A run of tools that words came after: the name of each with a
    /// small mark of how it ended, on a line that a click makes into
    /// their cards and back.
    fn render_run(
        &self,
        id: ChatId,
        chat: &Chat,
        run: Range<usize>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = theme();
        let open = chat.open_runs.contains(&run.start);
        let start = run.start;
        let names = chat.parts[run].iter().filter_map(|part| {
            let Part::Tool(card) = part else {
                return None;
            };
            // Done, not done, or still at it, which has no mark yet.
            let mark = match card.state {
                ToolState::Done => Some((icons::CHECK, theme.working)),
                ToolState::Failed | ToolState::Denied => Some((icons::CROSS, theme.error)),
                ToolState::Unanswered | ToolState::Stopped => {
                    Some((icons::CROSS, theme.text_muted))
                }
                ToolState::Running | ToolState::Allowed | ToolState::Asking(_) => None,
            };
            Some(
                div()
                    .flex()
                    .items_center()
                    .gap(scaled(3.))
                    .child(SharedString::from(card.tool.name.clone()))
                    .children(mark.map(|(mark, color)| icon(mark, color).size(scaled(11.)))),
            )
        });
        div()
            .id("tool-run")
            .min_h(scaled(22.))
            .px_1()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(scaled(10.))
            .rounded_sm()
            .cursor_pointer()
            .text_size(scaled(12.))
            .text_color(theme.text_muted)
            .hover(|style| style.bg(theme.hover))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                if let Some(chat) = this.index_of(id).map(|at| &mut this.chats[at]) {
                    chat.toggle_run(start);
                    cx.notify();
                }
            }))
            .child(
                icon(
                    if open {
                        icons::CHEVRON_DOWN
                    } else {
                        icons::CHEVRON_RIGHT
                    },
                    theme.text_muted,
                )
                .size(scaled(ICON_SIZE)),
            )
            .children(names)
    }

    /// The card of a tool: what it is and what it works on; under it,
    /// when open, what it was given and what it answered; and when it
    /// asks, the buttons that answer.
    fn render_tool(
        &self,
        id: ChatId,
        index: usize,
        card: &ToolCard,
        marker: &Marker,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = theme();
        let asking = match &card.state {
            ToolState::Asking(request) => Some(request.clone()),
            _ => None,
        };
        let state_color = match card.state {
            ToolState::Failed | ToolState::Denied => theme.error,
            ToolState::Asking(_) => theme.warning,
            _ => theme.text_muted,
        };
        let head = div()
            .id("tool-head")
            .h(scaled(28.))
            .px_2()
            .flex()
            .items_center()
            .gap_1p5()
            .cursor_pointer()
            .hover(|style| style.bg(theme.hover))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                let Some(chat) = this.index_of(id).map(|at| &mut this.chats[at]) else {
                    return;
                };
                if let Some(Part::Tool(card)) = chat.parts.get_mut(index) {
                    card.open = !card.open;
                    chat.list.remeasure_items(index..index + 1);
                    cx.notify();
                }
            }))
            .child(
                icon(
                    if card.open {
                        icons::CHEVRON_DOWN
                    } else {
                        icons::CHEVRON_RIGHT
                    },
                    theme.text_muted,
                )
                .size(scaled(ICON_SIZE)),
            )
            .child(
                div()
                    .flex_none()
                    .font_weight(FontWeight::MEDIUM)
                    .child(SharedString::from(card.tool.name.clone())),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    // The end of a path is what tells a file from
                    // another; the start of anything else.
                    .map(|summary| {
                        if card.tool.is_path {
                            summary.text_ellipsis_start()
                        } else {
                            summary.text_ellipsis()
                        }
                    })
                    .font_family(CODE_FONT)
                    .text_size(scaled(11.5))
                    .text_color(theme.text_muted)
                    .child(card.summary.clone()),
            )
            .child(
                div()
                    .flex_none()
                    .text_size(scaled(11.))
                    .text_color(state_color)
                    .child(card.state.label()),
            );
        // The texts of a card are its pieces 0 and 1, as `pieces_of` has
        // them: where and what it asks, or what it was given and what it
        // answered.
        let code = |piece: usize, text: &SharedString, is_diff: bool| {
            // Lines taken out and put in, in the colours git has for them.
            let mut highlights = Vec::new();
            if is_diff {
                let mut start = 0;
                for line in text.split('\n') {
                    let color = match line.as_bytes().first() {
                        Some(b'-') => Some(theme.git_deleted),
                        Some(b'+') => Some(theme.git_added),
                        _ => None,
                    };
                    if let Some(color) = color.filter(|_| !line.is_empty()) {
                        highlights.push((
                            start..start + line.len(),
                            HighlightStyle {
                                color: Some(color),
                                ..Default::default()
                            },
                        ));
                    }
                    start += line.len() + 1;
                }
            }
            div()
                .px_2()
                .py_1p5()
                .border_t_1()
                .border_color(theme.border)
                .bg(theme.code_block)
                .font_family(CODE_FONT)
                .text_size(scaled(11.5))
                .line_height(relative(1.45))
                .child(marker.plain(piece, text, highlights))
        };
        let button = |id: &'static str, label: &'static str, primary: bool| {
            div()
                .id(id)
                .h(scaled(24.))
                .px_3()
                .flex()
                .items_center()
                .rounded_md()
                .cursor_pointer()
                .text_size(scaled(12.))
                .map(|button| {
                    if primary {
                        button
                            .bg(theme.accent)
                            .text_color(theme.on_accent)
                            .hover(|style| style.opacity(0.9))
                    } else {
                        button
                            .border_1()
                            .border_color(theme.border)
                            .hover(|style| style.bg(theme.hover))
                    }
                })
                .child(label)
        };
        div()
            .rounded_md()
            .border_1()
            .border_color(if asking.is_some() {
                theme.warning
            } else {
                theme.border
            })
            .bg(theme.sidebar)
            .overflow_hidden()
            .text_size(scaled(12.))
            .child(head)
            .map(|tool| match &card.asked {
                // While it asks: where, in full, and all it was given.
                Some(asked) => {
                    let long = asked.lines().count() > ASKED_LINES || asked.len() > 2_000;
                    tool.children(card.tool.is_path.then(|| {
                        div()
                            .px_2()
                            .py_1()
                            .border_t_1()
                            .border_color(theme.border)
                            .font_family(CODE_FONT)
                            .text_size(scaled(11.5))
                            .child(marker.plain(
                                0,
                                &SharedString::from(card.tool.summary.clone()),
                                Vec::new(),
                            ))
                    }))
                    .when(!asked.is_empty(), |tool| {
                        let all = code(1, asked, card.tool.is_diff);
                        if long {
                            tool.child(
                                div()
                                    .id("tool-asked")
                                    .max_h(scaled(ASKED_LINES as f32 * 17.))
                                    .overflow_y_scroll()
                                    // The wheel is this box's while the
                                    // mouse is over it.
                                    .on_scroll(|_, _, cx| cx.stop_propagation())
                                    .child(all),
                            )
                        } else {
                            tool.child(all)
                        }
                    })
                }
                None => tool.when(card.open, |tool| {
                    tool.when(!card.detail.is_empty(), |tool| {
                        tool.child(code(0, &card.detail, card.tool.is_diff))
                    })
                    .children(card.answer.as_ref().map(|answer| code(1, answer, false)))
                }),
            })
            // What may hold secrets is better not sent to a model: said
            // on a line of its own, so the buttons stay where they are.
            .children((asking.is_some() && card.asks == Asks::Secret).then(|| {
                div()
                    .px_2()
                    .py_1p5()
                    .border_t_1()
                    .border_color(theme.border)
                    .text_color(theme.warning)
                    .child(
                        "This may hold secrets, and would be sent to the model. \
                             Better not allowed.",
                    )
            }))
            // Every tool in the folder from now on, on a line of its own
            // over the question, so Deny and Allow stay where they are.
            // Never offered for what may hold secrets, which is asked
            // about each time.
            .children(
                (asking.is_some() && card.asks != Asks::Secret && self.folder.is_some()).then(
                    || {
                        div()
                            .px_2()
                            .py_1p5()
                            .flex()
                            .items_center()
                            .gap_2()
                            .border_t_1()
                            .border_color(theme.border)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_color(theme.text_muted)
                                    .child("Or every tool in this folder, without asking:"),
                            )
                            .child(button("allow-all-tools", "Allow all", false).on_click(
                                cx.listener(|this, _: &ClickEvent, _, cx| this.allow_all(cx)),
                            ))
                    },
                ),
            )
            .children(asking.map(|request| {
                let (allowed, denied) = (request.clone(), request);
                // What is allowed is what is said here; of a secret,
                // the button that stands out is the one that refuses.
                let (question, refuse) = match card.asks {
                    Asks::Once => (format!("Allow {} to run?", card.tool.name), false),
                    Asks::Folder => (
                        format!("Always allow {} in this folder?", card.tool.name),
                        false,
                    ),
                    Asks::Secret => (format!("Allow {} this once?", card.tool.name), true),
                };
                div()
                    .px_2()
                    .py_2()
                    .flex()
                    .items_center()
                    .gap_2()
                    .border_t_1()
                    .border_color(theme.border)
                    .child(div().flex_1().min_w_0().child(SharedString::from(question)))
                    .child(button("deny-tool", "Deny", refuse).on_click(cx.listener(
                        move |this, _: &ClickEvent, _, cx| this.answer(&denied, false, cx),
                    )))
                    .child(button("allow-tool", "Allow", !refuse).on_click(cx.listener(
                        move |this, _: &ClickEvent, _, cx| this.answer(&allowed, true, cx),
                    )))
            }))
    }

    /// The field a message is typed in, with the button of the models
    /// and the one that sends or stops under it.
    fn render_composer(&self, chat: &Chat, window: &Window, cx: &mut Context<Self>) -> Div {
        let theme = theme();
        let focused = self.focus.is_focused(window);
        let reading = chat.attached.iter().any(|one| one.picture.is_none());
        let nothing = chat.message.text().trim().is_empty()
            && chat.attached.is_empty()
            && chat.files.is_empty();
        // With no provider set up nothing can be sent, and no model
        // chosen.
        let none = self.no_provider();
        let can_send = !chat.busy && !nothing && !reading && !none;
        // With no turn under way and nothing to send, the button stops
        // the agents left at work in the background.
        let stops = chat.busy || (chat.active() && !can_send);
        // The pictures that go with the message, over it: each with a
        // mark in its corner that takes it away.
        let attached = (!chat.attached.is_empty()).then(|| {
            div()
                .px(px(10.))
                .pt_2()
                .flex()
                .flex_wrap()
                .gap_2()
                .children(chat.attached.iter().map(|one| {
                    let id = one.id;
                    div()
                        .relative()
                        .flex_none()
                        .w(px(ATTACHED_SIZE))
                        .h(px(ATTACHED_SIZE))
                        .rounded_md()
                        .border_1()
                        .border_color(theme.border)
                        .bg(theme.background)
                        .overflow_hidden()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(theme.text_muted)
                        .child(
                            match one.picture.as_ref().and_then(|it| it.preview.clone()) {
                                Some(preview) => img(preview)
                                    .size_full()
                                    .object_fit(ObjectFit::Cover)
                                    .into_any_element(),
                                // Still being read.
                                None => "…".into_any_element(),
                            },
                        )
                        .child(
                            div()
                                .id(("remove-picture", id as usize))
                                .absolute()
                                .top(px(2.))
                                .right(px(2.))
                                .w(px(ATTACHED_REMOVE_SIZE))
                                .h(px(ATTACHED_REMOVE_SIZE))
                                .rounded_full()
                                .bg(theme.sidebar)
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .text_size(px(12.))
                                .text_color(theme.text_muted)
                                .hover(|style| style.bg(theme.hover).text_color(theme.text))
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    let at = this.shown().and_then(|chat| {
                                        chat.attached.iter().position(|one| one.id == id)
                                    });
                                    if let Some(at) = at {
                                        this.remove_attached(at, cx);
                                    }
                                }))
                                .child("×"),
                        )
                }))
        });
        let field = div()
            .id("assistant-message")
            .relative()
            .px(px(10.))
            .pt_2()
            .pb_1()
            .cursor_text()
            .track_focus(&self.focus)
            // While the menu of commands shows some, the keys that move
            // through it and take from it are its own.
            .key_context(if self.suggests() || self.mentions_shown() {
                "AssistantInput CommandMenu"
            } else {
                "AssistantInput"
            })
            .on_action(cx.listener(|this, _: &PreviousCommand, _, cx| {
                if this.mentions_shown() {
                    this.move_mention(-1, cx)
                } else {
                    this.move_suggestion(-1, cx)
                }
            }))
            .on_action(cx.listener(|this, _: &NextCommand, _, cx| {
                if this.mentions_shown() {
                    this.move_mention(1, cx)
                } else {
                    this.move_suggestion(1, cx)
                }
            }))
            .on_action(cx.listener(|this, _: &AcceptCommand, window, cx| {
                if this.mentions_shown() {
                    this.accept_mention(None, window, cx)
                } else {
                    this.accept_suggestion(None, false, window, cx)
                }
            }))
            .on_action(cx.listener(|this, _: &RunCommand, window, cx| {
                // A file is put in, never sent: more is to be typed.
                if this.mentions_shown() {
                    this.accept_mention(None, window, cx)
                } else {
                    this.accept_suggestion(None, true, window, cx)
                }
            }))
            .on_action(cx.listener(|this, _: &CloseCommands, _, cx| {
                if this.mentions_shown() {
                    this.close_mentions(cx)
                } else {
                    this.close_suggestions(cx)
                }
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                if let Some(chat) = this.shown() {
                    let delta = event.delta.pixel_delta(composer::line()).y;
                    chat.layout.borrow_mut().scroll_by(-delta);
                    cx.notify();
                }
            }))
            // The keys of a text of several lines.
            .on_action(cx.listener(|this, _: &Backspace, _, cx| this.edit(cx, TextArea::backspace)))
            .on_action(cx.listener(|this, _: &Delete, _, cx| this.edit(cx, TextArea::delete)))
            .on_action(cx.listener(|this, _: &DeleteWordLeft, _, cx| {
                this.edit(cx, TextArea::delete_word_left)
            }))
            .on_action(cx.listener(|this, _: &DeleteWordRight, _, cx| {
                this.edit(cx, TextArea::delete_word_right)
            }))
            .on_action(
                cx.listener(|this, _: &Newline, _, cx| {
                    this.edit(cx, |message| message.insert("\n"))
                }),
            )
            .on_action(cx.listener(|this, _: &MoveLeft, _, cx| {
                this.edit(cx, |message| message.move_left(false))
            }))
            .on_action(cx.listener(|this, _: &MoveRight, _, cx| {
                this.edit(cx, |message| message.move_right(false))
            }))
            .on_action(cx.listener(|this, _: &SelectLeft, _, cx| {
                this.edit(cx, |message| message.move_left(true))
            }))
            .on_action(cx.listener(|this, _: &SelectRight, _, cx| {
                this.edit(cx, |message| message.move_right(true))
            }))
            .on_action(cx.listener(|this, _: &MoveWordLeft, _, cx| {
                this.edit(cx, |message| message.move_word_left(false))
            }))
            .on_action(cx.listener(|this, _: &MoveWordRight, _, cx| {
                this.edit(cx, |message| message.move_word_right(false))
            }))
            .on_action(cx.listener(|this, _: &SelectWordLeft, _, cx| {
                this.edit(cx, |message| message.move_word_left(true))
            }))
            .on_action(cx.listener(|this, _: &SelectWordRight, _, cx| {
                this.edit(cx, |message| message.move_word_right(true))
            }))
            .on_action(cx.listener(|this, _: &MoveToLineStart, _, cx| {
                this.edit(cx, |message| message.move_to_line_start(false))
            }))
            .on_action(cx.listener(|this, _: &MoveToLineEnd, _, cx| {
                this.edit(cx, |message| message.move_to_line_end(false))
            }))
            .on_action(cx.listener(|this, _: &SelectToLineStart, _, cx| {
                this.edit(cx, |message| message.move_to_line_start(true))
            }))
            .on_action(cx.listener(|this, _: &SelectToLineEnd, _, cx| {
                this.edit(cx, |message| message.move_to_line_end(true))
            }))
            .on_action(cx.listener(|this, _: &MoveToStart, _, cx| {
                this.edit(cx, |message| message.move_to_start(false))
            }))
            .on_action(cx.listener(|this, _: &MoveToEnd, _, cx| {
                this.edit(cx, |message| message.move_to_end(false))
            }))
            .on_action(cx.listener(|this, _: &SelectToStart, _, cx| {
                this.edit(cx, |message| message.move_to_start(true))
            }))
            .on_action(cx.listener(|this, _: &SelectToEnd, _, cx| {
                this.edit(cx, |message| message.move_to_end(true))
            }))
            .on_action(cx.listener(|this, _: &MoveUp, _, cx| this.move_rows(false, false, cx)))
            .on_action(cx.listener(|this, _: &MoveDown, _, cx| this.move_rows(true, false, cx)))
            .on_action(cx.listener(|this, _: &SelectUp, _, cx| this.move_rows(false, true, cx)))
            .on_action(cx.listener(|this, _: &SelectDown, _, cx| this.move_rows(true, true, cx)))
            // What the menus do to a text is done to the message, not to
            // the file beside it.
            .on_action(cx.listener(|this, _: &Undo, _, cx| this.edit(cx, TextArea::undo)))
            .on_action(cx.listener(|this, _: &Redo, _, cx| this.edit(cx, TextArea::redo)))
            .on_action(
                cx.listener(|this, _: &SelectAll, _, cx| this.edit(cx, TextArea::select_all)),
            )
            .on_action(cx.listener(|this, _: &Copy, _, cx| this.copy(false, cx)))
            .on_action(cx.listener(|this, _: &Cut, _, cx| this.copy(true, cx)))
            .on_action(cx.listener(|this, _: &Paste, _, cx| this.paste(cx)))
            .on_action(cx.listener(|this, _: &SendMessage, _, cx| this.send(cx)))
            .on_action(cx.listener(|this, _: &StopAgent, _, cx| this.stop(cx)))
            // And what means something only to a file does nothing here.
            .on_action(|_: &Find, _, _| {})
            .on_action(|_: &Replace, _, _| {})
            .on_action(|_: &FindNext, _, _| {})
            .on_action(|_: &FindPrevious, _, _| {})
            .on_action(|_: &GoToDefinition, _, _| {})
            .on_action(|_: &GoToImplementations, _, _| {})
            .on_action(|_: &GoToReferences, _, _| {})
            .on_action(|_: &CloseFile, _, _| {})
            .child(Input::message(cx.entity(), chat.id))
            .children(
                self.selecting
                    .then(|| follow(cx.entity(), Self::select_to, Self::stop_selecting)),
            );
        let model = div()
            .id("assistant-model")
            .h(px(24.))
            .min_w_0()
            .max_w(px(300.))
            .px_2()
            .flex()
            .items_center()
            .gap_1()
            .rounded_md()
            .text_size(px(12.))
            .text_color(theme.text_muted)
            .when(!none, |model| {
                model
                    .cursor_pointer()
                    .hover(|style| style.bg(theme.hover).text_color(theme.text))
                    .on_click(cx.listener(|this, event: &ClickEvent, _, cx| {
                        this.open_menu(event.position(), cx);
                    }))
            })
            .when(none, |model| model.opacity(0.5))
            .child(icon(icons::SPARKLE, theme.text_muted))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .child(SharedString::from(self.label_of(chat))),
            )
            .child(icon(icons::CHEVRON_DOWN, theme.text_muted).size(px(12.)));
        // One button: it sends, and while an answer is coming it stops.
        let send = div()
            .id("assistant-send")
            .min_w(px(28.))
            .h(px(24.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded_md()
            .map(|button| {
                if stops {
                    let stopping = chat.stopping;
                    let color = if stopping {
                        theme.text_muted
                    } else {
                        theme.error
                    };
                    // While an answer is coming: Stop, in words.
                    button
                        .px_2()
                        .gap_1()
                        .border_1()
                        .border_color(color.opacity(0.6))
                        .text_size(px(12.))
                        .text_color(color)
                        .when(!stopping, |button| {
                            button.cursor_pointer().hover(|style| style.bg(theme.hover))
                        })
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.stop(cx)))
                        .child(icon(icons::STOP, color).size(px(12.)))
                        .child(if stopping { "Stopping" } else { "Stop" })
                } else if can_send {
                    button
                        .bg(theme.accent)
                        .cursor_pointer()
                        .hover(|style| style.opacity(0.9))
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.send(cx)))
                        .child(icon(icons::SEND, theme.on_accent))
                } else {
                    button
                        .bg(theme.selected)
                        .child(icon(icons::SEND, theme.text_muted))
                }
            });
        let working = chat.active().then(|| {
            div()
                .px_1()
                .flex()
                .items_center()
                .gap_1p5()
                .text_size(px(12.))
                .text_color(theme.text_muted)
                .child(div().w(px(6.)).h(px(6.)).rounded_full().bg(theme.accent))
                .child(SharedString::from(working_text(
                    chat,
                    cx.background_executor().now(),
                )))
        });
        let refused = chat.refused.as_ref().map(|why| {
            div()
                .px_1()
                .text_size(px(12.))
                .text_color(theme.warning)
                .child(why.clone())
        });
        let field = div()
            .relative()
            .rounded_lg()
            .border_1()
            .border_color(if focused { theme.accent } else { theme.border })
            .bg(theme.sidebar)
            .flex()
            .flex_col()
            .children(self.render_commands(chat, cx))
            .children(self.render_mentions(chat, cx))
            .children(self.render_files(chat, cx))
            .children(attached)
            .child(field)
            .child(
                div()
                    .h(px(32.))
                    .px(px(6.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(model)
                            // Nothing to tell a provider that is not there.
                            .children(self.render_effort_button(chat, cx).filter(|_| !none))
                            .children(self.render_subagents_button(chat, cx).filter(|_| !none))
                            .children(self.render_review_button(chat, cx).filter(|_| !none)),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            // The first of them, so the others stay
                            // where they are clicked.
                            .children(self.render_agents_button(cx))
                            .children(self.render_allowing_all(cx))
                            .child(send),
                    ),
            );
        // That the orchestrator was turned off, just over the message,
        // with a × that puts it away.
        let deactivated = chat.deactivated.then(|| {
            let spot = self.deactivated_button.clone();
            div()
                .px_1()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .text_size(px(12.))
                .text_color(theme.text_muted)
                .child(DEACTIVATED)
                .child(
                    div()
                        .id("deactivated-dismiss")
                        .relative()
                        .size(px(16.))
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .rounded_md()
                        .cursor_pointer()
                        .hover(|style| style.bg(theme.selected))
                        .child("×")
                        // Where it is painted, for the test that clicks it.
                        .child(
                            canvas(
                                move |bounds, _, _| {
                                    *spot.borrow_mut() = Some(bounds);
                                },
                                |_, _, _, _| {},
                            )
                            .absolute()
                            .size_full(),
                        )
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.dismiss_deactivated(cx);
                        })),
                )
        });
        // Why something was not taken is over the message; while nothing
        // was said yet it is under it, so the message stays where it is.
        let (over, below) = if chat.parts.is_empty() {
            (None, refused)
        } else {
            (refused, None)
        };
        div()
            .flex_none()
            .px_3()
            .pb_3()
            .pt_1()
            .flex()
            .flex_col()
            .gap_1p5()
            .children(working)
            .children(over)
            .children(deactivated)
            .child(field)
            // The folder it works in, and the task it was started from,
            // under the box.
            .children(self.render_chips(chat, cx))
            .children(below)
    }

    /// What is under the conversation of an agent, in place of the
    /// message: whose agent it is, and that nothing is said to it here.
    /// It has the keyboard the message would have, so that what the
    /// menus do to a text is not done to the file beside it; Copy takes
    /// what is selected of the conversation.
    fn render_read_only(&self, of: &AgentOf, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = theme();
        let parent = self
            .index_of(of.parent)
            .map_or(SharedString::default(), |at| self.chats[at].name());
        div()
            .id("agent-read-only")
            .flex_none()
            .px_3()
            .py_2()
            .flex()
            .items_center()
            .gap_1p5()
            .border_t_1()
            .border_color(theme.border)
            .text_size(px(12.))
            .text_color(theme.text_muted)
            .track_focus(&self.focus)
            .key_context("AssistantInput")
            .on_action(cx.listener(|this, _: &Copy, _, cx| this.copy(false, cx)))
            .on_action(|_: &Cut, _, _| {})
            .on_action(|_: &Paste, _, _| {})
            .on_action(|_: &Undo, _, _| {})
            .on_action(|_: &Redo, _, _| {})
            .on_action(|_: &SelectAll, _, _| {})
            .on_action(|_: &SendMessage, _, _| {})
            .on_action(|_: &StopAgent, _, _| {})
            .on_action(|_: &Find, _, _| {})
            .on_action(|_: &Replace, _, _| {})
            .on_action(|_: &FindNext, _, _| {})
            .on_action(|_: &FindPrevious, _, _| {})
            .on_action(|_: &GoToDefinition, _, _| {})
            .on_action(|_: &GoToImplementations, _, _| {})
            .on_action(|_: &GoToReferences, _, _| {})
            .on_action(|_: &CloseFile, _, _| {})
            .child(icon(icons::SUBAGENT, theme.text_muted).size(px(12.)))
            .child(div().min_w_0().truncate().child(SharedString::from(format!(
                "An agent of {parent} · read only"
            ))))
    }

    /// While every tool that asks in the folder is allowed (Allow all), a
    /// mark beside the button that sends which says so, and a click on
    /// which has them ask again.
    fn render_allowing_all(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        if !self.allows_all() {
            return None;
        }
        let theme = theme();
        Some(
            div()
                .id("allowing-all")
                .h(px(24.))
                .px_2()
                .flex()
                .flex_none()
                .items_center()
                .gap_1()
                .rounded_md()
                .border_1()
                .border_color(theme.warning.opacity(0.6))
                .cursor_pointer()
                .text_size(px(12.))
                .text_color(theme.warning)
                .hover(|style| style.bg(theme.hover))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.stop_allowing_all(cx)))
                .child("All tools allowed")
                .child("×"),
        )
    }

    /// The menu of models, opening upwards from where it was asked for.
    fn render_menu(&self, menu: &Menu, most: f32, cx: &mut Context<Self>) -> AnyElement {
        let theme = theme();
        let chat = self.index_of(menu.chat).map(|at| &self.chats[at]);
        // The model in use has a tick: the one chosen, or the provider's
        // own choice where none was.
        let current = |model: &Model| {
            chat.is_some_and(|chat| {
                (chat.provider == model.provider
                    || chat.provider == Provider::Orchestrator
                        && model.provider == Provider::Claude)
                    && match &chat.model {
                        Some(chosen) => chosen.id == model.id,
                        None => model.id == "default",
                    }
            })
        };
        let rows =
            self.menu_rows(menu.more)
                .into_iter()
                .enumerate()
                .map(|(index, row)| match row {
                    MenuRow::Orchestrator => {
                        let ticked =
                            chat.is_some_and(|chat| chat.provider == Provider::Orchestrator);
                        div()
                            .id(("model-row", index))
                            .h(px(MENU_ROW_HEIGHT))
                            .px_3()
                            .flex()
                            .items_center()
                            .gap_2()
                            .cursor_pointer()
                            .hover(|style| style.bg(theme.accent).text_color(theme.on_accent))
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.choose_orchestrator(window, cx);
                            }))
                            .child(div().w(px(10.)).flex_none().child(if ticked {
                                "✓"
                            } else {
                                ""
                            }))
                            .child(div().flex_none().child(ORCHESTRATOR))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(11.))
                                    .child(if ticked {
                                        "on: click to go back to Claude Code"
                                    } else {
                                        "plans, then hands the work out"
                                    }),
                            )
                            .into_any_element()
                    }
                    MenuRow::Provider(provider) => div()
                        .h(px(MENU_ROW_HEIGHT))
                        .px_3()
                        .flex()
                        .items_center()
                        .text_size(px(11.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.text_muted)
                        .child(provider.name())
                        // Its models are still listed, but it will not
                        // answer until the user signs in.
                        .children(self.signed_out(provider).then(|| {
                            div()
                                .ml_2()
                                .font_weight(FontWeight::NORMAL)
                                .text_color(theme.warning)
                                .child(SIGNED_OUT)
                        }))
                        .into_any_element(),
                    MenuRow::Note(note) => div()
                        .px_3()
                        .py_1()
                        .text_size(px(12.))
                        .text_color(theme.text_muted)
                        .child(SharedString::from(note))
                        .into_any_element(),
                    MenuRow::More => div()
                        .id(("model-row", index))
                        .h(px(MENU_ROW_HEIGHT))
                        .pl(px(30.))
                        .pr_3()
                        .flex()
                        .items_center()
                        .cursor_pointer()
                        .text_color(theme.text_muted)
                        .hover(|style| style.bg(theme.accent).text_color(theme.on_accent))
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            if let Some(menu) = &mut this.menu {
                                menu.more = true;
                                cx.notify();
                            }
                        }))
                        .child("More models…")
                        .into_any_element(),
                    MenuRow::Model(model) => {
                        let ticked = current(&model);
                        let out = self.signed_out(model.provider);
                        let (name, note) = (
                            SharedString::from(model.name.clone()),
                            SharedString::from(model.note.clone()),
                        );
                        let group = SharedString::from(format!("model-row-{index}"));
                        div()
                            .id(("model-row", index))
                            .group(group.clone())
                            .h(px(MENU_ROW_HEIGHT))
                            .px_3()
                            .flex()
                            .items_center()
                            .gap_2()
                            .cursor_pointer()
                            .hover(|style| style.bg(theme.accent).text_color(theme.on_accent))
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.choose_model(model.clone(), window, cx);
                            }))
                            .child(div().w(px(10.)).flex_none().child(if ticked {
                                "✓"
                            } else {
                                ""
                            }))
                            .child(
                                div()
                                    .flex_none()
                                    .when(out, |name| {
                                        name.text_color(theme.text_muted)
                                            .group_hover(group.clone(), |style| {
                                                style.text_color(theme.on_accent)
                                            })
                                    })
                                    .child(name),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(11.))
                                    .text_color(theme.text_muted)
                                    .group_hover(group, |style| style.text_color(theme.on_accent))
                                    .child(note),
                            )
                            .into_any_element()
                    }
                });
        let list = div()
            .id("model-menu")
            .w(px(400.))
            // No taller than the window: a long list of models scrolls.
            .max_h(px(most))
            .overflow_y_scroll()
            .py_1()
            .flex()
            .flex_col()
            .bg(theme.sidebar)
            .text_color(theme.text)
            .text_size(px(13.))
            .border_1()
            .border_color(theme.border)
            .rounded_md()
            .shadow_md()
            .occlude()
            .children(rows);
        // Over what covers the rest of the window while it is open.
        deferred(
            anchored()
                .anchor(Anchor::BottomLeft)
                .position(menu.position)
                .snap_to_window_with_margin(px(4.))
                .child(list),
        )
        .with_priority(1)
        .into_any_element()
    }
}

impl Render for AssistantPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme();
        // Where the texts are is said again as this frame is painted.
        self.spots.borrow_mut().clear();
        self.refresh_commands(cx);
        self.refresh_mentions(cx);
        self.drop_stale_search();
        self.apply_pending_reveal();
        self.drop_stale_agent_menu();
        let panel = div()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.background)
            .border_r_1()
            .border_color(theme.border)
            // A file or folder of the tree dropped here is attached.
            .drag_over::<DraggedFile>(|style, _, _, _| style.bg(super::theme::theme().hover))
            .on_drop(cx.listener(|this, dragged: &DraggedFile, window, cx| {
                this.drop_file(dragged, window, cx);
            }))
            .child(self.render_header(cx))
            // The search of what was said is at the top, the conversation
            // under it as ever.
            .children(
                (self.search_is_open() && self.shown().is_some())
                    .then(|| self.render_search(window, cx)),
            );
        if self.shown().is_none() {
            return panel;
        }
        let menu = self.menu.as_ref().map(|menu| {
            let most = (f32::from(window.viewport_size().height) - 16.).max(MENU_ROW_HEIGHT * 4.);
            match &menu.kind {
                MenuKind::Models => self.render_menu(menu, most, cx),
                MenuKind::Effort => self.render_effort_menu(menu, most, cx),
                MenuKind::Folder => self.render_folder_menu(menu, most, cx),
                MenuKind::Agents => self.render_agents_menu(menu, most, cx),
                MenuKind::Agent(agent) => self.render_agent_menu(menu, agent, cx),
                MenuKind::Tab => self.render_tab_menu(menu, cx),
                MenuKind::Said(said) => self.render_said_menu(menu, said, cx),
            }
        });
        let Some(chat) = self.shown() else {
            return panel;
        };
        if chat.parts.is_empty() && chat.agent_of.is_none() {
            // Nothing said yet: the message is in the middle, under what
            // says what it is for, not alone at the bottom.
            return panel
                .child(self.render_welcome(chat, cx))
                .child(self.render_composer(chat, window, cx))
                .child(self.render_hint())
                .child(div().flex_1().min_h_0())
                .children(menu);
        }
        let conversation: Stateful<Div> = div()
            .id(("chat", chat.id.0))
            .flex_1()
            .min_h_0()
            .line_height(relative(1.5));
        let conversation =
            {
                let (view, id) = (cx.entity(), chat.id);
                let zooming = cx.entity();
                let factor = conversation_factor();
                conversation
                    .relative()
                    .cursor_text()
                    // What was said is drawn at the zoom and the size of
                    // the code font, not the buttons and tabs around it.
                    .child(at_factor(
                        factor,
                        div().size_full().text_size(scaled(TEXT_SIZE)).child(
                            list(chat.list.at(factor), move |index, _, cx: &mut App| {
                                view.update(cx, |this, cx| this.render_part(id, index, cx))
                            })
                            .size_full(),
                        ),
                    ))
                    .child(wheel_zooms(move |event, _, cx| {
                        zooming.update(cx, |this, cx| {
                            let steps = this.wheel.of(event);
                            if steps != 0 {
                                cx.emit(AssistantEvent::Zoom(steps));
                            }
                        })
                    }))
                    // What was said is selected with the mouse, and a
                    // right click opens what can be done with it.
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::press_text))
                    .on_mouse_down(MouseButton::Right, cx.listener(Self::said_right_click))
                    .children(self.selecting_text.then(|| {
                        follow(cx.entity(), Self::select_text_to, Self::stop_selecting_text)
                    }))
            };
        // The tab of an agent is read only: a note where the message
        // would be.
        let under = match &chat.agent_of {
            Some(of) => self.render_read_only(of, cx).into_any_element(),
            None => self.render_composer(chat, window, cx).into_any_element(),
        };
        // A plan that waits is over the message, and so are what a run
        // changed.
        let plan = self.render_plan(cx);
        let changes = self.render_changes(cx);
        let draft = self.render_draft(cx);
        panel
            .child(conversation)
            .children(draft)
            .children(plan)
            .children(changes)
            .child(under)
            .children(menu)
    }
}

impl Chat {
    /// What was said in it before what was said last, which is being
    /// sent: whether the user said it, and what. The words of the model
    /// in one turn are one answer.
    fn said_before(&self) -> Vec<(bool, String)> {
        Self::said(&self.parts[..self.parts.len().saturating_sub(1)])
    }

    /// Whether what was said before is written over the message being
    /// sent (`agent::with_earlier`), for a model that was not there: the
    /// orchestrator's planner always (it starts afresh for each plan);
    /// Claude Code or Codex when started with nothing of their own to go
    /// on with (no `resume`) in a conversation a model already answered
    /// in, as one switched to them from another provider. Never Ollama,
    /// which is sent what was said as it is (`Options::history`).
    fn carries_earlier(&self) -> bool {
        let answered = |chat: &Chat| {
            chat.parts[..chat.parts.len().saturating_sub(1)]
                .iter()
                .any(|part| matches!(part, Part::Answer { .. }))
        };
        match self.provider {
            Provider::Orchestrator => answered(self),
            Provider::Claude | Provider::Codex => {
                self.session.is_none() && self.resume.is_none() && answered(self)
            }
            Provider::Ollama => false,
        }
    }

    /// What was said in `parts`, a turn each: whether the user said it,
    /// and what. Not the tools used, nor the panel's own notes.
    fn said(parts: &[Part]) -> Vec<(bool, String)> {
        let mut said: Vec<(bool, String)> = Vec::new();
        for part in parts {
            match part {
                // Pictures are not kept to be said again; ones said with
                // no words are still a turn of the user's.
                Part::Mine { text, pictures } if text.is_empty() && !pictures.is_empty() => {
                    said.push((true, "(a picture)".to_string()));
                }
                Part::Mine { text, .. } => said.push((true, text.to_string())),
                Part::Answer { text, .. } => match said.last_mut() {
                    Some((false, answer)) => {
                        answer.push_str("\n\n");
                        answer.push_str(text);
                    }
                    _ => said.push((false, text.clone())),
                },
                Part::Tool(_) | Part::Note { .. } => {}
            }
        }
        said
    }

    /// The texts of the part at `part`, in the order they are drawn, as
    /// they are copied. A card's are two, there or not, as it is drawn
    /// now: where and what it asks, or, open, what it was given and what
    /// it answered.
    fn pieces_of(&self, part: usize) -> Vec<Piece> {
        match self.parts.get(part) {
            Some(Part::Mine { text, .. }) | Some(Part::Note { text, .. }) => {
                vec![Piece::new(text.clone(), "")]
            }
            Some(Part::Answer { prepared, .. }) => prepared.pieces().to_vec(),
            // One that is not drawn as a card has no texts.
            Some(Part::Tool(_)) if !self.tool_view(part).card => {
                vec![Piece::new("", ""), Piece::new("", "\n")]
            }
            Some(Part::Tool(card)) => {
                let (first, second) = match &card.asked {
                    Some(asked) => {
                        let path = if card.tool.is_path {
                            SharedString::from(card.tool.summary.clone())
                        } else {
                            SharedString::default()
                        };
                        (path, asked.clone())
                    }
                    None if card.open => {
                        (card.detail.clone(), card.answer.clone().unwrap_or_default())
                    }
                    None => Default::default(),
                };
                vec![Piece::new(first, ""), Piece::new(second, "\n")]
            }
            None => Vec::new(),
        }
    }

    /// The tools that came one after another with nothing said between
    /// them, of which the part at `index` is one: a run.
    fn run_of(&self, index: usize) -> Range<usize> {
        // An answer with no words in it (a model may say blanks between
        // two tools) does not part them.
        let apart = |part: &Part| match part {
            Part::Tool(_) => false,
            Part::Answer { text, .. } => !text.trim().is_empty(),
            _ => true,
        };
        let is_tool = |part: &Part| matches!(part, Part::Tool(_));
        let start = self.parts[..index]
            .iter()
            .rposition(apart)
            .map_or(0, |at| at + 1);
        let end = self.parts[index..]
            .iter()
            .position(apart)
            .map_or(self.parts.len(), |at| index + at);
        // From its first tool to its last.
        let first = self.parts[start..end]
            .iter()
            .position(is_tool)
            .map_or(index, |at| start + at);
        let last = self.parts[start..end]
            .iter()
            .rposition(is_tool)
            .map_or(index, |at| start + at);
        first..last + 1
    }

    /// How the tool at `index` is drawn. While its run is the last thing
    /// of a turn under way, only the latest of the run is, as its card:
    /// each new one takes the place of the one before. Once words came
    /// after the run, or its turn is over, the run is one line of names,
    /// drawn by its first part, and the cards only if it was opened. One
    /// that asks is always drawn: what is allowed is what is shown.
    fn tool_view(&self, index: usize) -> ToolView {
        let run = self.run_of(index);
        let asks = matches!(
            &self.parts[index],
            Part::Tool(card) if matches!(card.state, ToolState::Asking(_))
        );
        // Words that have not come yet are no words.
        let live = self.under_way()
            && self.parts[run.end..]
                .iter()
                .all(|part| matches!(part, Part::Answer { text, .. } if text.trim().is_empty()));
        if live {
            return ToolView {
                line: None,
                card: asks || index + 1 == run.end,
            };
        }
        ToolView {
            card: asks || self.open_runs.contains(&run.start),
            line: (index == run.start).then_some(run),
        }
    }

    /// Shows the cards of the run the part at `index` is in, or only
    /// their names again.
    fn toggle_run(&mut self, index: usize) {
        if !matches!(self.parts.get(index), Some(Part::Tool(_))) {
            return;
        }
        let run = self.run_of(index);
        if !self.open_runs.remove(&run.start) {
            self.open_runs.insert(run.start);
        }
        self.list.remeasure_items(run);
    }

    /// The run of tools that ends just before the part at `at` is drawn
    /// otherwise from now on.
    fn remeasure_run_before(&mut self, at: usize) {
        // Words that have not come yet are no words.
        let blank =
            |part: &Part| matches!(part, Part::Answer { text, .. } if text.trim().is_empty());
        let mut at = at;
        while at > 0 && blank(&self.parts[at - 1]) {
            at -= 1;
        }
        if at > 0 && matches!(self.parts[at - 1], Part::Tool(_)) {
            let run = self.run_of(at - 1);
            self.list.remeasure_items(run);
        }
    }

    /// A tool still running when its turn is over was stopped with it.
    fn finish_tools(&mut self) {
        for (at, part) in self.parts.iter_mut().enumerate() {
            if let Part::Tool(card) = part
                && matches!(card.state, ToolState::Running | ToolState::Allowed)
            {
                card.state = ToolState::Stopped;
                self.list.remeasure_items(at..at + 1);
            }
        }
    }

    /// Whether anything was said in it, or it was started.
    fn is_begun(&self) -> bool {
        !self.parts.is_empty() || self.session.is_some()
    }

    /// The parts of the turn the part at `index` is in: from what the
    /// user said before it to what they said next.
    fn turn_of(&self, index: usize) -> Range<usize> {
        let is_mine = |part: &Part| matches!(part, Part::Mine { .. });
        let start = self.parts[..index.min(self.parts.len())]
            .iter()
            .rposition(is_mine)
            .map_or(0, |at| at + 1);
        let end = self.parts[start..]
            .iter()
            .position(is_mine)
            .map_or(self.parts.len(), |at| start + at);
        start..end
    }

    /// Whether the part at `index` is the last words of a turn that is
    /// over.
    fn closes_turn(&self, index: usize) -> bool {
        let turn = self.turn_of(index);
        let is_answer = |part: &Part| matches!(part, Part::Answer { .. });
        let last_words = self.parts[turn.clone()]
            .iter()
            .rposition(is_answer)
            .map(|at| turn.start + at);
        last_words == Some(index) && (turn.end < self.parts.len() || !self.under_way())
    }

    /// All the model said in the turn the part at `index` is in.
    fn said_in_turn(&self, index: usize) -> String {
        self.parts[self.turn_of(index)]
            .iter()
            .filter_map(|part| match part {
                Part::Answer { text, .. } => Some(text.trim()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n\n")
    }

    /// The turn under way began or ended: its parts may be drawn taller
    /// or less tall than they were.
    fn turn_changed(&mut self) {
        let turn = self.turn_of(self.parts.len());
        self.list.remeasure_items(turn);
    }

    /// Whether something is under way in it: a turn, or an agent of an
    /// earlier turn that works on in the background.
    fn active(&self) -> bool {
        self.busy || self.agents.live() > 0
    }

    /// Once neither the model nor any agent it started is at work, the
    /// agents are forgotten, and a question one of them left open, which
    /// nobody is there to hear the answer to, is settled.
    fn tidy_agents(&mut self) {
        if self.active() || self.agents.is_empty() {
            return;
        }
        self.agents.clear();
        self.settle(None);
        self.finish_tools();
    }

    /// Whether its model is at work: a turn is under way, or an agent of
    /// one works on, and no tool waits for the user to answer.
    fn working(&self) -> bool {
        self.active()
            && !self.parts[self.turn_of(self.parts.len()).start..]
                .iter()
                .any(|part| matches!(part, Part::Tool(card) if matches!(card.state, ToolState::Asking(_))))
    }

    /// A turn is under way, from `now` if it was not already.
    fn begin(&mut self, now: Instant) {
        // The tools at its end are drawn as those of a turn under way.
        if !self.busy {
            self.busy = true;
            self.turn_changed();
        }
        self.began.get_or_insert(now);
    }

    /// The turn under way is over: how long it took is kept for it.
    fn end(&mut self, now: Instant) {
        self.busy = false;
        // The tools at its end are drawn as those of a turn that is over.
        self.turn_changed();
        let start = self.turn_of(self.parts.len()).start;
        if let Some(began) = self.began.take() {
            self.took
                .insert(start, now.saturating_duration_since(began));
        }
        if let Some(spent) = self.spent.clone() {
            self.spent_at.insert(start, spent);
        }
    }

    /// What is said beside Copy after the time: what the session had
    /// spent when the turn the part at `index` is in ended, each model
    /// with its tokens.
    fn spent_for(&self, index: usize) -> Option<String> {
        let spent = self.spent_at.get(&self.turn_of(index).start)?;
        if spent.uses.is_empty() {
            return None;
        }
        let uses: Vec<String> = spent
            .uses
            .iter()
            .map(|one| format!("{} {}", one.model, agent::tokens(one.total())))
            .collect();
        Some(uses.join(" · "))
    }

    /// What is said beside "Working…": how long the turn has been under
    /// way.
    fn working_for(&self, now: Instant) -> Option<String> {
        let began = self.began.filter(|_| self.busy)?;
        Some(agent::took(now.saturating_duration_since(began).as_secs()))
    }

    /// What is said beside Copy under the last words of the turn the
    /// part at `index` is in: how long it took, if it took a second or
    /// more and ended here.
    fn worked_for(&self, index: usize) -> Option<String> {
        let took = self.took.get(&self.turn_of(index).start)?;
        (took.as_secs() > 0).then(|| format!("Worked for {}", agent::took(took.as_secs())))
    }

    /// What its tab says.
    fn name(&self) -> SharedString {
        self.title.clone().unwrap_or("New chat".into())
    }

    /// Adds a part after the others.
    fn push(&mut self, part: Part) -> usize {
        let at = self.parts.len();
        self.parts.push(part);
        self.list.splice(at..at, 1);
        // The tools before it give way to it: to a newer tool, or to
        // words.
        self.remeasure_run_before(at);
        at
    }

    fn note(&mut self, text: &str, error: bool) {
        self.push(Part::Note {
            text: SharedString::from(text.to_string()),
            error,
        });
    }

    /// The card of the tool used as `id`, and where it is.
    fn card_of(&mut self, id: &str) -> Option<(usize, &mut ToolCard)> {
        self.parts
            .iter_mut()
            .enumerate()
            .rev()
            .find_map(|(at, part)| match part {
                Part::Tool(card) if card.tool.id == id => Some((at, card)),
                _ => None,
            })
    }

    /// Where the card of `tool` is, made now if it has none yet.
    fn card(&mut self, tool: Tool, folder: Option<&Path>) -> usize {
        if let Some((at, _)) = self.card_of(&tool.id) {
            return at;
        }
        self.push(Part::Tool(ToolCard {
            summary: summary_of(&tool, folder).into(),
            asked: None,
            asks: Asks::Once,
            detail: clipped(&tool.detail).into(),
            tool,
            answer: None,
            state: ToolState::Running,
            open: false,
        }))
    }

    /// The block of words `block` is `text` now: a new answer, or more
    /// of one.
    fn said_in_block(&mut self, block: String, text: String) {
        let known = self
            .parts
            .iter()
            .rposition(|part| matches!(part, Part::Answer { block: known, .. } if *known == block));
        let Some(at) = known else {
            self.push(Part::Answer {
                prepared: markdown::prepare(&text),
                block,
                text,
            });
            return;
        };
        if let Part::Answer {
            text: shown,
            prepared,
            ..
        } = &mut self.parts[at]
            && *shown != text
        {
            let was_blank = shown.trim().is_empty();
            *prepared = markdown::prepare(&text);
            *shown = text;
            self.list.remeasure_items(at..at + 1);
            // Its first words: the tools before it are drawn as their
            // names from now on.
            if was_blank {
                self.turn_changed();
            }
        }
    }

    /// The tool used as `id` answered `text`.
    fn tool_answered(&mut self, id: &str, text: &str, failed: bool) {
        if let Some((at, card)) = self.card_of(id) {
            card.answer = (!text.is_empty()).then(|| clipped(text).into());
            card.state = if failed {
                ToolState::Failed
            } else {
                ToolState::Done
            };
            self.list.remeasure_items(at..at + 1);
        }
    }

    /// What its agent was told, said or did, for the tab of an agent:
    /// what it was told is drawn as what the user says in any other.
    fn hear_from_agent(&mut self, event: Event, folder: Option<&Path>) {
        match event {
            Event::Told { text } => {
                self.push(Part::Mine {
                    text: text.into(),
                    pictures: Vec::new(),
                });
            }
            Event::Said { block, text } => self.said_in_block(block, text),
            Event::ToolUsed(tool) => {
                self.card(tool, folder);
            }
            Event::ToolAnswered { id, text, failed } => self.tool_answered(&id, &text, failed),
            _ => return,
        }
        // What is drawn of the tools before, and the button that copies
        // under the last words, follow what came last.
        self.turn_changed();
    }

    /// A turn is under way in it: for the tab of an agent, while the
    /// agent is still to do something.
    fn under_way(&self) -> bool {
        self.busy || self.agent_of.as_ref().is_some_and(|of| of.live)
    }

    /// Tells the provider whether the tool of `request` may run.
    fn answer(&mut self, request: &str, allow: bool) {
        match &self.session {
            Some(session) => session.answer(request, allow),
            None => self.answered.push((request.to_string(), allow)),
        }
    }

    /// Tells the provider that the tool of `request` may run because
    /// everything is allowed in the folder: this use alone.
    fn allow_by_all(&mut self, request: &str) {
        match &self.session {
            Some(session) => session.allow_by_all(request),
            None => self.answered.push((request.to_string(), true)),
        }
    }

    /// Takes the question of `request` away, or every question, as one
    /// nobody answered.
    fn settle(&mut self, request: Option<&str>) {
        for (at, part) in self.parts.iter_mut().enumerate() {
            if let Part::Tool(card) = part
                && let ToolState::Asking(asked) = &card.state
                && request.is_none_or(|request| request == asked)
            {
                card.state = ToolState::Unanswered;
                card.asked = None;
                card.open = false;
                self.list.remeasure_items(at..at + 1);
            }
        }
    }
}

/// A small square button in the row of tabs, lit while `on`.
/// A picture said with a message: its small copy, at the size it has
/// from what is known of it, so that nothing changes height when it is
/// first drawn. Of one whose conversation was kept and opened again,
/// only what it was.
/// What is said over the message while the model of `chat` answers, on
/// one line, so that nothing moves as the time grows.
fn working_text(chat: &Chat, now: Instant) -> String {
    let doing = if chat.stopping {
        "Stopping…"
    } else if chat.busy {
        "Working…"
    } else {
        // The turn is over, and agents work on in the background.
        "Agents at work…"
    };
    match chat.working_for(now) {
        Some(time) => format!("{doing} {time}"),
        None => doing.to_string(),
    }
}

fn render_picture(picture: &Picture) -> AnyElement {
    let theme = theme();
    let (width, height) = picture.shown_size();
    match &picture.preview {
        Some(preview) => img(preview.clone())
            .w(scaled(width))
            .h(scaled(height))
            .flex_none()
            .rounded_md()
            .into_any_element(),
        None => div()
            .px_2()
            .py_1()
            .rounded_md()
            .border_1()
            .border_color(theme.border)
            .text_size(scaled(11.))
            .text_color(theme.text_muted)
            .child(SharedString::from(format!(
                "Picture · {} · not kept",
                picture.label()
            )))
            .into_any_element(),
    }
}

fn header_button(id: &'static str, on: bool) -> Stateful<Div> {
    let theme = theme();
    div()
        .id(id)
        .w(px(22.))
        .h(px(22.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_sm()
        .text_color(theme.text_muted)
        .cursor_pointer()
        .when(on, |button| button.bg(theme.selected))
        .hover(|style| style.bg(theme.hover).text_color(theme.text))
}

/// A line of words shown under the mouse.
pub(crate) struct Hint(pub &'static str);

impl Render for Hint {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let theme = theme();
        div()
            .max_w(px(280.))
            .px_2()
            .py_1()
            .bg(theme.sidebar)
            .border_1()
            .border_color(theme.border)
            .rounded_sm()
            .text_size(px(12.))
            .text_color(theme.text)
            .child(self.0)
    }
}

/// What a tool works on, as the head of its card says it: a path inside
/// `folder` is said from there on.
fn summary_of(tool: &Tool, folder: Option<&Path>) -> String {
    if tool.is_path
        && let Some(folder) = folder
        && let Ok(inside) = Path::new(&tool.summary).strip_prefix(folder)
        && !inside.as_os_str().is_empty()
    {
        return inside.to_string_lossy().into_owned();
    }
    tool.summary.clone()
}

/// Of the words of a block that came several times in a row, only the
/// last: each is the whole block so far, and each would be read again.
fn latest_words(events: Vec<Event>) -> Vec<Event> {
    let mut kept: Vec<Event> = Vec::with_capacity(events.len());
    for event in events {
        if let (Some(Event::Said { block: before, .. }), Event::Said { block, .. }) =
            (kept.last(), &event)
            && before == block
        {
            kept.pop();
        }
        kept.push(event);
    }
    kept
}

/// The name of a tab for a conversation that began with `text`.
fn title_of(text: &str) -> String {
    let line = text.lines().next().unwrap_or("").trim();
    if line.chars().count() <= LONGEST_TITLE {
        return line.to_string();
    }
    let cut: String = line.chars().take(LONGEST_TITLE).collect();
    format!("{}…", cut.trim_end())
}

/// `text` as far as it is drawn in a card, with tabs as blanks and the
/// lines that are left out counted.
fn clipped(text: &str) -> String {
    let text = text.trim_end().replace('\t', "    ");
    let lines = text.lines().count();
    if lines <= TOOL_LINES {
        return text;
    }
    let shown: Vec<&str> = text.lines().take(TOOL_LINES).collect();
    format!("{}\n… {} more lines", shown.join("\n"), lines - TOOL_LINES)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tab_is_named_by_the_start_of_what_was_first_said() {
        assert_eq!(title_of("Fix the bug"), "Fix the bug");
        assert_eq!(title_of("  first line\nsecond"), "first line");
        assert_eq!(
            title_of("Explain how the editor saves a file that changed on disk"),
            "Explain how the editor saves a f…"
        );
        assert_eq!(title_of("ünïcödé ".repeat(8).as_str()).chars().count(), 32);
    }

    #[test]
    fn a_path_in_the_open_folder_is_said_from_there_on() {
        let tool = |summary: &str, is_path: bool| Tool {
            id: "t".to_string(),
            name: "Edit".to_string(),
            summary: summary.to_string(),
            is_path,
            detail: String::new(),
            is_diff: false,
        };
        let folder = Path::new("/work/norma");
        let said = |summary: &str, is_path: bool, folder: Option<&Path>| {
            summary_of(&tool(summary, is_path), folder)
        };
        assert_eq!(
            said("/work/norma/src/ui/a.rs", true, Some(folder)),
            "src/ui/a.rs"
        );
        // Outside it, and with no folder, in full.
        assert_eq!(said("/etc/hosts", true, Some(folder)), "/etc/hosts");
        assert_eq!(said("/work/norma/a.rs", true, None), "/work/norma/a.rs");
        assert_eq!(said("/work/norma", true, Some(folder)), "/work/norma");
        // A command is not a path, whatever it starts with.
        assert_eq!(
            said("/work/norma/run.sh --all", false, Some(folder)),
            "/work/norma/run.sh --all"
        );
    }

    #[test]
    fn of_words_that_came_several_times_in_a_row_the_last_are_kept() {
        let said = |block: &str, text: &str| Event::Said {
            block: block.to_string(),
            text: text.to_string(),
        };
        let ended = || Event::TurnEnded { failure: None };
        let kept = latest_words(vec![
            said("a", "1"),
            said("a", "12"),
            said("b", "x"),
            said("a", "123"),
            ended(),
            said("a", "1234"),
            said("a", "12345"),
        ]);
        // Not across anything else: the order of the parts is the order
        // they first came in.
        assert_eq!(
            kept,
            [
                said("a", "12"),
                said("b", "x"),
                said("a", "123"),
                ended(),
                said("a", "12345")
            ]
        );
        assert!(latest_words(Vec::new()).is_empty());
    }

    #[test]
    fn a_long_text_in_a_card_is_cut_and_counted() {
        assert_eq!(clipped("a\n\tb\n"), "a\n    b");
        let long: String = (1..=100).map(|n| format!("line {n}\n")).collect();
        let shown = clipped(&long);
        assert_eq!(shown.lines().count(), TOOL_LINES + 1);
        assert!(shown.ends_with("… 40 more lines"), "{shown}");
    }
}
