//! The setup of the orchestrator (`model::orchestration`): ORCHESTRATION,
//! a row of the list of sessions under MCP SERVERS, opens a sheet over
//! the assistant, in place of the conversation, that lists each kind of
//! work with the model that does it (Default) and the one that takes it
//! when that one can't (Fallback), each chosen from a menu of the models
//! Claude Code, Codex and Ollama offer; how many tasks of each provider may run
//! at once; how many minutes a model of Ollama's is given for one piece
//! of work; and Reset to defaults.
//!
//! Claude Code and Codex have separate switches and models for Norma's
//! chat subagents, independent of the places on the Norma side. The
//! Claude Code side also lists agents defined in files, opened in the
//! editor by a click and deleted by its × (to the Trash, asked first),
//! with New agent to make one from a template.
//!
//! Nothing runs from here: it only says what a run will use. Opening it
//! asks the providers which models they have, and starts nothing else.
//! A choice is kept as it is made, for the whole app, in a file beside
//! the settings once `main.rs` says where (`use_orchestration`); nothing
//! is changed until what was kept has been read.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use gpui::{
    AnyElement, ClickEvent, Context, Div, FocusHandle, FontWeight, KeyDownEvent, MouseButton,
    Pixels, Point, SharedString, Stateful, Window, anchored, deferred, div, prelude::*, px,
};

use super::{AssistantEvent, AssistantPanel, ChatId, MENU_ROW_HEIGHT, Offers};
use crate::{
    app::actions::{
        CloseFile, Copy, Cut, Find, FindNext, FindPrevious, GoToDefinition, GoToImplementations,
        GoToReferences, Paste, Redo, Replace, SelectAll, SendMessage, StopAgent, Undo,
    },
    model::{
        agent::{Model, Provider},
        claude_agents::{self, Definition, NormaAgent, Scope},
        code_link::Target,
        orchestration::{
            AGENT_KINDS, FEWEST_AT_ONCE, FEWEST_MINUTES, MINUTES_STEP, MOST_AT_ONCE, MOST_MINUTES,
            Offered, Pick, Setup, Slot, Store, Which, Work, context_above, context_below,
            is_offered,
        },
    },
    ui::{
        icons::{self, icon},
        settings::{sessions_height, sessions_text},
        theme::theme,
    },
};

/// Full model selection when the button's label is truncated.
struct ModelHint(String);

impl Render for ModelHint {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let theme = theme();
        div()
            .px_2()
            .py_1()
            .bg(theme.sidebar)
            .border_1()
            .border_color(theme.border)
            .rounded_sm()
            .text_color(theme.text)
            .text_size(px(12.))
            .child(self.0.clone())
    }
}

/// How tall the row of the list of sessions that opens the sheet is, at
/// the default size of the sessions' text: under MCP SERVERS, over the
/// line and Agents.
pub const ORCHESTRATION_ENTRY_HEIGHT: f32 = 28.;
/// How tall the sheet's head is, the line under it that says what the
/// sheet is for, and the row that names the two columns of buttons.
pub const ORCHESTRATION_HEAD_HEIGHT: f32 = 40.;
pub const ORCHESTRATION_INTRO_HEIGHT: f32 = 28.;
pub const ORCHESTRATION_COLUMNS_HEIGHT: f32 = 20.;
/// How tall the row of a kind of work is, and how wide each of its two
/// buttons, which are at its right end with `WORK_BUTTON_GAP` between.
pub const WORK_ROW_HEIGHT: f32 = 44.;
pub const WORK_BUTTON_WIDTH: f32 = 132.;
pub const WORK_BUTTON_GAP: f32 = 8.;
/// The heading over how many run at once (with the room over it), and
/// each of its two rows: − the count + at the right end.
pub const AT_ONCE_HEADING_HEIGHT: f32 = 36.;
pub const AT_ONCE_ROW_HEIGHT: f32 = 32.;
pub const AT_ONCE_BUTTON_WIDTH: f32 = 24.;
pub const AT_ONCE_COUNT_WIDTH: f32 = 28.;
/// How wide the minutes a model of Ollama's is given are written, between
/// their − and + (as wide as those of how many run at once): the row
/// under the heading TIME LIMIT, which are as tall as those of RUNNING AT
/// ONCE.
pub const MINUTES_WIDTH: f32 = 60.;
/// CONTEXT, a heading and a row between RUNNING AT ONCE and TIME LIMIT,
/// is as tall as theirs, and what a model of Ollama's is given at once
/// is written as wide as the minutes are: the rows over it are clicked
/// from the top of the sheet and those under it from its end, so it
/// moved neither.
/// Reset to defaults, under them, with the room over it.
pub const RESET_ROW_HEIGHT: f32 = 44.;
/// How wide each of the three buttons of the switch in the sheet's head
/// is, Norma, Claude Code then Codex, left of its ×.
pub const SIDE_SWITCH_WIDTH: f32 = 80.;
/// How tall a row of a subagent is on the Claude Code side, and how
/// wide the button that turns Norma's on and off, at the right end of
/// the row under the heading NORMA'S SUBAGENTS.
pub const CLAUDE_AGENT_ROW_HEIGHT: f32 = 40.;
/// How wide and tall the × at the right end of a subagent's row is,
/// which deletes its file.
pub const DELETE_AGENT_WIDTH: f32 = 20.;
pub const AGENTS_TOGGLE_WIDTH: f32 = 48.;
/// The room at either side of the sheet.
const SIDE: f32 = 12.;
/// The most a menu of models is tall before it scrolls.
const MENU_MOST: f32 = 320.;
/// What the sheet says it is for.
const INTRO: &str = "A model for each kind of work, and one to take over when it can't.";
const CLAUDE_INTRO: &str = "Subagents Claude Code may hand work to in a conversation.";
const CODEX_INTRO: &str = "Subagents Codex may hand work to in a conversation.";
const CODEX_NOTE: &str = "When the group is off, read-only norma-review inherits the chat model. \
    Set Codex’s task concurrency on the Norma side.";
/// What the Claude Code side means, under its intro once its link is
/// clicked: no plan, no Run,
/// and the conversation's own model is not the subagents'.
const CLAUDE_HOW: [&str; 5] = [
    "• Review uses read-only norma-review. When this group is off, it inherits the chat model.",
    "• The conversation keeps the model chosen under the message; it reads, \
     answers and decides what to hand off.",
    "• A subagent runs only the piece handed to it, on the model set here, \
     and gives back what it found. Its prompt and tools are fixed.",
    "• Nothing else to say or click: Claude Code hands work off when it fits. \
     Name one (\"use norma-look to…\") to make it, or say not to.",
    "• They work in the open folder, asking as any tool does. For a plan run \
     in copies and applied by hand, choose Orchestrator (Norma).",
];

/// Which side of the sheet is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SheetSide {
    /// Norma's own runs: a model for each kind of work.
    Norma,
    /// Claude Code's subagents.
    Claude,
    /// Codex subagents and available models.
    Codex,
}

/// The setup, and where it is kept.
pub(super) struct SetupKept {
    pub(super) setup: Setup,
    store: Option<Arc<Store>>,
    /// Whether what was kept has been read. Until it has, nothing is
    /// changed, or a setup of one choice would replace the one kept.
    loaded: bool,
    /// Counts what was handed over to be written, so that what was
    /// handed over last is what stays.
    turn: u64,
    /// Why the last change could not be kept.
    failure: Option<String>,
}

impl Default for SetupKept {
    fn default() -> Self {
        Self {
            setup: Setup::default(),
            store: None,
            // With nowhere to read from, there is nothing to wait for.
            loaded: true,
            turn: 0,
            failure: None,
        }
    }
}

/// The sheet, open over the assistant.
pub(super) struct OrchestrationSheet {
    /// The conversation it was opened over: once another is shown, it is
    /// put away.
    pub(super) chat: ChatId,
    /// The menu of models open, for which place, and where.
    choosing: Option<Choosing>,
    /// The keyboard is to go to the sheet when it is next drawn.
    focus_pending: bool,
    side: SheetSide,
    /// The subagents defined in files, once read: read again each time
    /// the Claude Code side is shown.
    agents: Option<Vec<Definition>>,
    /// Counts the readings, so that only the newest is taken.
    reading: u64,
    /// Why a new definition could not be made.
    agents_failure: Option<String>,
    /// How the Claude Code side works is shown, under its intro: opened
    /// by the link in it, so that, shut, nothing under it moves.
    how_open: bool,
}

#[derive(Debug, Clone)]
struct Choosing {
    work: Work,
    /// Which model of the kind of work of a run; none for the model of
    /// the kind's subagent on a provider side.
    which: Option<Which>,
    position: Point<Pixels>,
    /// The model chosen whose effort is chosen next: the menu's second
    /// step, for a model that lists levels of effort.
    effort_of: Option<Model>,
}

/// A row of the menu of models.
#[derive(Debug, Clone, PartialEq)]
enum MenuRow {
    /// As Norma starts the place, and the model that comes to now.
    Start(Option<Pick>),
    /// No model: for a fallback only.
    Nothing,
    Inherit,
    /// Omit a subagent.
    NotGiven,
    Heading(Provider),
    Model(Model),
    /// Why a provider lists none.
    Note(String),
    /// The head of the step that chooses a model's effort: its name.
    Title(String),
    /// The model of the step with an effort, or with none: as its
    /// provider has it.
    Effort(Pick),
}

impl MenuRow {
    fn label(&self) -> String {
        match self {
            MenuRow::Start(pick) => format!(
                "Norma's choice · {}",
                pick.as_ref()
                    .map_or("none found", |pick| pick.name.as_str())
            ),
            MenuRow::Nothing => "None".to_string(),
            MenuRow::Inherit => "Inherit chat model".to_string(),
            MenuRow::NotGiven => "Not given".to_string(),
            MenuRow::Heading(provider) => provider.name().to_string(),
            MenuRow::Model(model) => model.name.clone(),
            MenuRow::Note(note) => note.clone(),
            MenuRow::Title(title) => title.clone(),
            MenuRow::Effort(pick) => pick
                .effort
                .clone()
                .unwrap_or_else(|| "Default effort".to_string()),
        }
    }

    /// What choosing it puts in the place; nothing for a heading or a
    /// note.
    fn slot(&self) -> Option<Slot> {
        match self {
            MenuRow::Start(_) | MenuRow::Inherit => Some(Slot::Start),
            MenuRow::Nothing | MenuRow::NotGiven => Some(Slot::Nothing),
            MenuRow::Model(model) => Some(Slot::Model(Pick::of(model))),
            MenuRow::Effort(pick) => Some(Slot::Model(pick.clone())),
            MenuRow::Heading(_) | MenuRow::Note(_) | MenuRow::Title(_) => None,
        }
    }

    /// Whether it is ticked while the place holds `current`: a model
    /// whatever its effort, an effort only as it is.
    fn ticked(&self, current: &Slot) -> bool {
        match (self, current) {
            (MenuRow::Effort(pick), Slot::Model(now)) => {
                pick.same_model(now) && pick.effort == now.effort
            }
            (MenuRow::Effort(_), _) => false,
            (row, current) => row.slot().is_some_and(|slot| slot.same_choice(current)),
        }
    }
}

impl OrchestrationSheet {
    /// Goes back to the Norma side if the side shown is not among
    /// `sides`: its provider is no longer set up.
    pub(super) fn leave_missing_side(&mut self, sides: &[SheetSide]) {
        if !sides.contains(&self.side) {
            self.side = SheetSide::Norma;
            self.choosing = None;
        }
    }
}

impl AssistantPanel {
    // ---- What tests ask ----

    /// The rows of the sheet, if it is open on the Norma side: `Planner · Opus 5.5 ·
    /// Sonnet 5.5`, a model not offered now marked `(not there)`, and no
    /// model `none`.
    pub fn orchestration_rows(&self) -> Option<Vec<String>> {
        if self.shown_orchestration()?.side != SheetSide::Norma {
            return None;
        }
        Some(
            Work::ALL
                .iter()
                .map(|work| {
                    let shown = |which| {
                        let (text, there) = self.place_shown(*work, which);
                        if there {
                            text
                        } else {
                            format!("{text} (not there)")
                        }
                    };
                    format!(
                        "{} · {} · {}",
                        work.name(),
                        shown(Which::Default),
                        shown(Which::Fallback)
                    )
                })
                .collect(),
        )
    }

    /// How many tasks of Claude Code and of Ollama may run at once, if
    /// the sheet is open.
    pub fn orchestration_at_once(&self) -> Option<(u32, u32)> {
        self.shown_orchestration()?;
        let setup = &self.orchestration_kept.setup;
        Some((
            setup.at_once(Provider::Claude),
            setup.at_once(Provider::Ollama),
        ))
    }

    /// The sides of the sheet's switch: those of a provider that is not
    /// set up are not there.
    pub fn orchestration_sides(&self) -> Vec<SheetSide> {
        [SheetSide::Norma, SheetSide::Claude, SheetSide::Codex]
            .into_iter()
            .filter(|side| match side {
                SheetSide::Norma => true,
                SheetSide::Claude => !self.is_missing(Provider::Claude),
                SheetSide::Codex => !self.is_missing(Provider::Codex),
            })
            .collect()
    }

    /// The providers with a row under RUNNING AT ONCE on the Norma side:
    /// those set up, by name (Claude Code, Codex, Ollama), Codex only
    /// where it may be asked. Ollama's CONTEXT and TIME LIMIT are there
    /// with its.
    pub fn orchestration_at_once_rows(&self) -> Vec<Provider> {
        [Provider::Claude, Provider::Codex, Provider::Ollama]
            .into_iter()
            .filter(|provider| match provider {
                Provider::Codex => self.codex_listed(),
                other => !self.is_missing(*other),
            })
            .collect()
    }

    /// How many minutes a model of Ollama's is given for one piece of
    /// work, if the sheet is open.
    pub fn orchestration_minutes(&self) -> Option<u32> {
        self.shown_orchestration()?;
        Some(self.orchestration_kept.setup.ollama_minutes())
    }

    /// How many thousand tokens a model of Ollama's is given at once
    /// (none: as Ollama has it), if the sheet is open.
    pub fn orchestration_context(&self) -> Option<Option<u32>> {
        self.shown_orchestration()?;
        Some(self.orchestration_kept.setup.ollama_context())
    }

    /// The rows of the menu of models, if one is open.
    pub fn orchestration_menu(&self) -> Option<Vec<String>> {
        let choosing = self.shown_orchestration()?.choosing.as_ref()?;
        Some(
            self.sheet_menu_rows(choosing)
                .iter()
                .map(MenuRow::label)
                .collect(),
        )
    }

    /// The setup as it is now.
    pub fn orchestration_setup(&self) -> Setup {
        self.orchestration_kept.setup.clone()
    }

    /// Why the last change could not be kept, if it could not.
    pub fn orchestration_failure(&self) -> Option<String> {
        self.orchestration_kept.failure.clone()
    }

    /// Whether the sheet has the keyboard.
    pub fn orchestration_focused(&self, window: &Window) -> bool {
        self.orchestration_focus.is_focused(window)
    }

    /// Whether what was kept has been read. For tests, which wait for it.
    pub fn orchestration_loaded(&self) -> bool {
        self.orchestration_kept.loaded
    }

    // ---- Keeping ----

    /// Keeps the setup in `file`, and reads what is kept there now. Only
    /// `main.rs` says where, so the UI test never reads or writes the
    /// user's.
    pub fn use_orchestration(&mut self, file: Option<PathBuf>, cx: &mut Context<Self>) {
        let Some(file) = file else {
            self.orchestration_kept = SetupKept::default();
            return;
        };
        let store = Arc::new(Store::new(file));
        self.orchestration_kept = SetupKept {
            store: Some(store.clone()),
            loaded: false,
            ..SetupKept::default()
        };
        cx.spawn(async move |this, cx| {
            let setup = cx.background_spawn(async move { store.load() }).await;
            this.update(cx, |this, cx| {
                this.orchestration_kept.setup = setup;
                this.orchestration_kept.loaded = true;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Changes the setup by `change`, and keeps it: not before what was
    /// kept has been read.
    fn change_setup(&mut self, change: impl FnOnce(&mut Setup), cx: &mut Context<Self>) {
        let kept = &mut self.orchestration_kept;
        if !kept.loaded {
            return;
        }
        let before = kept.setup.clone();
        change(&mut kept.setup);
        if kept.setup == before {
            return;
        }
        kept.turn += 1;
        cx.notify();
        let Some(store) = kept.store.clone() else {
            return;
        };
        let turn = kept.turn;
        let setup = kept.setup.clone();
        cx.spawn(async move |this, cx| {
            let saved = cx
                .background_spawn(async move { store.save(turn, &setup) })
                .await;
            this.update(cx, |this, cx| {
                // Only the newest says whether it was kept.
                if this.orchestration_kept.turn == turn {
                    this.orchestration_kept.failure = saved
                        .err()
                        .map(|error| format!("The setup could not be kept: {error}"));
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Puts `slot` in the place of `which` model of `work`.
    pub fn choose_for(&mut self, work: Work, which: Which, slot: Slot, cx: &mut Context<Self>) {
        if let Some(sheet) = &mut self.orchestration {
            sheet.choosing = None;
        }
        self.change_setup(|setup| setup.set(work, which, slot), cx);
        cx.notify();
    }

    /// Puts `slot` in the place of the model of the subagent of `work`
    /// for the provider on the open sheet.
    pub fn choose_agent_model(&mut self, work: Work, slot: Slot, cx: &mut Context<Self>) {
        if let Some(sheet) = &mut self.orchestration {
            sheet.choosing = None;
        }
        if self.orchestration_side() == Some(SheetSide::Codex) {
            self.change_setup(|setup| setup.set_codex_agent_slot(work, slot), cx);
        } else {
            self.change_setup(|setup| setup.set_agent_slot(work, slot), cx);
        }
        cx.notify();
    }

    /// Lets `count` tasks of `provider` run at once.
    pub fn set_at_once(&mut self, provider: Provider, count: u32, cx: &mut Context<Self>) {
        self.change_setup(|setup| setup.set_at_once(provider, count), cx);
    }

    /// Gives a model of Ollama's `minutes` for one piece of work.
    pub fn set_ollama_minutes(&mut self, minutes: u32, cx: &mut Context<Self>) {
        self.change_setup(|setup| setup.set_ollama_minutes(minutes), cx);
    }

    /// Gives a model of Ollama's `context` thousand tokens at once; as
    /// Ollama has it for none.
    pub fn set_ollama_context(&mut self, context: Option<u32>, cx: &mut Context<Self>) {
        self.change_setup(|setup| setup.set_ollama_context(context), cx);
    }

    /// Puts everything back as Norma starts it.
    pub fn reset_orchestration(&mut self, cx: &mut Context<Self>) {
        self.change_setup(|setup| *setup = Setup::default(), cx);
    }

    // ---- Claude Code's subagents ----

    /// Lists the user's own subagents from `folder` (`~/.claude/agents`).
    /// Only `main.rs` says where, so the UI test never reads the user's.
    pub fn use_claude_agents(&mut self, folder: Option<PathBuf>) {
        self.user_agents = folder;
    }

    /// Which side of the sheet is shown, if it is open.
    pub fn orchestration_side(&self) -> Option<SheetSide> {
        Some(self.shown_orchestration()?.side)
    }

    /// Norma's subagents as the setup has them now.
    fn norma_agents(&self) -> Vec<NormaAgent> {
        claude_agents::norma_agents(
            &self.orchestration_kept.setup,
            self.offered_of(Provider::Claude, &self.claude),
        )
    }

    /// What a conversation of Claude Code's is given as `--agents` as it
    /// is started: Norma's subagents, where the setup says so.
    pub(super) fn norma_agents_json(&self) -> Option<String> {
        if !self.orchestration_kept.setup.claude_agents() {
            return None;
        }
        claude_agents::agents_json(&self.norma_agents())
    }

    fn agent_model_label(&self, work: Work, codex: bool) -> String {
        let setup = &self.orchestration_kept.setup;
        let slot = if codex {
            setup.codex_agent_slot(work)
        } else {
            setup.agent_slot(work)
        };
        match slot {
            Slot::Start => MenuRow::Inherit.label(),
            Slot::Model(pick) => pick.label(),
            Slot::Nothing if work == Work::Review => MenuRow::Inherit.label(),
            Slot::Nothing => MenuRow::NotGiven.label(),
        }
    }

    /// The provider's subagents as shown on the sheet.
    pub fn norma_agent_rows(&self) -> Option<Vec<String>> {
        let side = self.orchestration_side()?;
        (side != SheetSide::Norma).then(|| {
            AGENT_KINDS
                .into_iter()
                .map(|work| {
                    format!(
                        "{} · {}",
                        claude_agents::name_of(work),
                        self.agent_model_label(work, side == SheetSide::Codex)
                    )
                })
                .collect()
        })
    }

    /// The subagents defined in files, as the sheet lists them, once
    /// read, if it is open on the Claude Code side: `reviewer · sonnet ·
    /// Read, Grep · folder`.
    pub fn claude_agent_rows(&self) -> Option<Vec<String>> {
        let sheet = self.shown_orchestration()?;
        if sheet.side != SheetSide::Claude {
            return None;
        }
        Some(
            sheet
                .agents
                .as_ref()?
                .iter()
                .map(|agent| {
                    format!(
                        "{} · {} · {} · {}",
                        agent.name,
                        agent.model.as_deref().unwrap_or("inherit"),
                        agent.tools.as_deref().unwrap_or("all tools"),
                        match agent.scope {
                            Scope::Folder => "folder",
                            Scope::User => "user",
                        }
                    )
                })
                .collect(),
        )
    }

    /// Why a new definition could not be made, if it could not.
    pub fn claude_agents_failure(&self) -> Option<String> {
        self.shown_orchestration()?.agents_failure.clone()
    }

    /// Shows `side` of the sheet; the Claude Code side reads the
    /// subagents' files again.
    pub fn show_orchestration_side(&mut self, side: SheetSide, cx: &mut Context<Self>) {
        let missing = !self.orchestration_sides().contains(&side);
        let Some(sheet) = &mut self.orchestration else {
            return;
        };
        if missing {
            return;
        }
        sheet.choosing = None;
        sheet.side = side;
        if side == SheetSide::Claude {
            self.read_claude_agents(cx);
        }
        cx.notify();
    }

    /// Reads the subagents of the open folder and the user's, on a
    /// background thread.
    fn read_claude_agents(&mut self, cx: &mut Context<Self>) {
        let Some(sheet) = &mut self.orchestration else {
            return;
        };
        sheet.reading += 1;
        let reading = sheet.reading;
        let folder = self.folder.clone();
        let user = self.user_agents.clone();
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn(
                    async move { claude_agents::list(folder.as_deref(), user.as_deref()) },
                )
                .await;
            this.update(cx, |this, cx| {
                if let Some(sheet) = &mut this.orchestration
                    && sheet.reading == reading
                {
                    sheet.agents = Some(found);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Gives conversations of Claude Code's started from now on Norma's
    /// subagents, or not.
    pub fn set_claude_agents(&mut self, on: bool, cx: &mut Context<Self>) {
        self.change_setup(|setup| setup.set_claude_agents(on), cx);
    }

    /// Makes a new subagent in the open folder's `.claude/agents/` from a
    /// template, opens it in the editor, and lists it.
    pub fn new_claude_agent(&mut self, cx: &mut Context<Self>) {
        let Some(folder) = self.folder.clone() else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let made = cx
                .background_spawn(async move { claude_agents::new_file(&folder) })
                .await;
            this.update(cx, |this, cx| {
                let failure = match made {
                    Ok(path) => {
                        this.open_claude_agent(&path, cx);
                        None
                    }
                    Err(error) => Some(format!("The agent could not be made: {error}")),
                };
                if let Some(sheet) = &mut this.orchestration {
                    sheet.agents_failure = failure;
                }
                this.read_claude_agents(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Reads the subagents again, if the Claude Code side is shown: one
    /// was deleted.
    pub fn claude_agents_changed(&mut self, cx: &mut Context<Self>) {
        if self
            .orchestration
            .as_ref()
            .is_some_and(|sheet| sheet.side == SheetSide::Claude)
        {
            self.read_claude_agents(cx);
        }
    }

    /// Opens the file of a subagent in the editor.
    fn open_claude_agent(&mut self, path: &Path, cx: &mut Context<Self>) {
        cx.emit(AssistantEvent::Follow(Target::File {
            path: path.to_string_lossy().into_owned(),
            line: None,
            column: None,
            end: None,
        }));
    }

    // ---- Opening, closing ----

    pub(super) fn shown_orchestration(&self) -> Option<&OrchestrationSheet> {
        let shown = self.shown()?.id;
        self.orchestration
            .as_ref()
            .filter(|sheet| sheet.chat == shown)
    }

    /// Opens the sheet over the assistant, in place of the sheet of MCP
    /// servers if that was open, and asks the providers for their models.
    pub fn open_orchestration(&mut self, cx: &mut Context<Self>) {
        if self.no_provider() {
            return;
        }
        let Some(chat) = self.shown().map(|chat| chat.id) else {
            return;
        };
        self.menu = None;
        self.servers = None;
        self.search = None;
        self.orchestration = Some(OrchestrationSheet {
            chat,
            choosing: None,
            focus_pending: true,
            side: SheetSide::Norma,
            agents: None,
            reading: 0,
            agents_failure: None,
            how_open: false,
        });
        self.ask_models(cx);
        cx.notify();
    }

    /// Puts the sheet away once the conversation it was opened over is
    /// no longer shown (another tab, a new chat, a session opened).
    pub(super) fn drop_stale_orchestration(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.shown().map(|chat| chat.id);
        if self
            .orchestration
            .as_ref()
            .is_some_and(|sheet| Some(sheet.chat) != shown)
        {
            self.orchestration = None;
            if self.orchestration_focus.is_focused(window) {
                window.focus(&self.focus, cx);
            }
        }
    }

    /// Puts the sheet away and gives the keyboard back to the message.
    pub fn close_orchestration(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.orchestration.take().is_some() {
            window.focus(&self.focus, cx);
            cx.notify();
        }
    }

    fn orchestration_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(sheet) = &mut self.orchestration else {
            return;
        };
        if event.keystroke.key != "escape" {
            return;
        }
        // The menu of models first, then the sheet.
        if sheet.choosing.take().is_none() {
            self.close_orchestration(window, cx);
        }
        cx.stop_propagation();
        cx.notify();
    }

    // ---- What is shown ----

    /// What the place shows, and whether its model is there to be asked
    /// (or not known not to be).
    fn place_shown(&self, work: Work, which: Which) -> (String, bool) {
        let claude = self.offered_of(Provider::Claude, &self.claude);
        let ollama = self.offered_of(Provider::Ollama, &self.ollama);
        let codex = self.codex_offered();
        let setup = &self.orchestration_kept.setup;
        match setup.resolve(work, which, claude, ollama, codex) {
            Some(pick) => {
                let there = is_offered(&pick, claude, ollama, codex).unwrap_or(true);
                (pick.label(), there)
            }
            None => ("none".to_string(), true),
        }
    }

    /// What Codex's models are known to be: none where it may not be
    /// asked.
    pub(super) fn codex_offered(&self) -> Offered<'_> {
        if self.codex_listed() {
            self.offered_of(Provider::Codex, &self.codex)
        } else if self.is_missing(Provider::Codex) {
            Offered::Missing
        } else {
            Offered::Absent
        }
    }

    /// The rows of the menu as it is now: of its models, or, once a
    /// model that lists levels of effort was chosen, its name, Default
    /// effort and each of its levels.
    fn sheet_menu_rows(&self, choosing: &Choosing) -> Vec<MenuRow> {
        let Some(model) = &choosing.effort_of else {
            return self.menu_rows_for(choosing.work, choosing.which);
        };
        let pick = Pick::of(model);
        let mut rows = vec![
            MenuRow::Title(format!("{} · effort", model.name)),
            MenuRow::Effort(pick.clone()),
        ];
        rows.extend(
            self.efforts_for(model, choosing.which)
                .into_iter()
                .map(|effort| MenuRow::Effort(pick.clone().with_effort(Some(effort)))),
        );
        rows
    }

    /// The levels of effort `model` may be given in the place being
    /// chosen for: those it lists, and for a subagent of Claude Code's
    /// only those Claude Code takes in `--agents`, which refuses them all
    /// for one it does not.
    fn efforts_for(&self, model: &Model, which: Option<Which>) -> Vec<String> {
        let claude_agent = which.is_none()
            && model.provider == Provider::Claude
            && self.orchestration_side() != Some(SheetSide::Codex);
        model
            .efforts
            .iter()
            .filter(|effort| !claude_agent || claude_agents::takes_agent_effort(effort))
            .cloned()
            .collect()
    }

    /// The rows of the menu of models for a place: as Norma starts it,
    /// None for a fallback, then each provider's models or why it has
    /// none.
    fn menu_rows_for(&self, work: Work, which: Option<Which>) -> Vec<MenuRow> {
        let Some(which) = which else {
            return self.agent_menu_rows(work);
        };
        let start = {
            let mut setup = self.orchestration_kept.setup.clone();
            setup.set(work, which, Slot::Start);
            setup.resolve(
                work,
                which,
                self.offered_of(Provider::Claude, &self.claude),
                self.offered_of(Provider::Ollama, &self.ollama),
                self.codex_offered(),
            )
        };
        let mut rows = vec![MenuRow::Start(start)];
        if which == Which::Fallback {
            rows.push(MenuRow::Nothing);
        }
        // By the providers' names: Claude Code, Codex (only where it may
        // be asked), Ollama.
        for provider in Provider::CHAT {
            let offers = match provider {
                // One that is not set up is not offered.
                _ if self.is_missing(provider) => continue,
                Provider::Claude => &self.claude,
                Provider::Ollama => &self.ollama,
                Provider::Codex if self.codex_listed() => &self.codex,
                // Not among the providers of models, or not to be asked.
                Provider::Orchestrator | Provider::Codex => continue,
            };
            rows.extend(models_rows(provider, offers));
        }
        rows
    }

    /// Each provider accepts only its own models.
    fn agent_menu_rows(&self, work: Work) -> Vec<MenuRow> {
        let codex = self.orchestration_side() == Some(SheetSide::Codex);
        let mut rows = vec![MenuRow::Inherit];
        if work != Work::Review {
            rows.push(MenuRow::NotGiven);
        }
        if codex {
            rows.extend(models_rows(Provider::Codex, &self.codex));
        } else {
            rows.extend(models_rows(Provider::Claude, &self.claude));
        }
        rows
    }

    // ---- Drawing ----

    /// The row of the list of sessions that opens the sheet, and puts it
    /// away again: under MCP SERVERS.
    pub(super) fn render_orchestration_entry(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = theme();
        let open = self.shown_orchestration().is_some();
        // With no provider set up there is nothing to hand work to.
        let none = self.no_provider();
        div()
            .id("orchestration-entry")
            .h(px(sessions_height(ORCHESTRATION_ENTRY_HEIGHT)))
            .mx_2()
            .px_2()
            .flex()
            .flex_none()
            .items_center()
            .rounded_md()
            .text_size(sessions_text(11.))
            .font_weight(FontWeight::BOLD)
            .text_color(theme.text_muted)
            .when(open, |row| row.bg(theme.selected))
            .when(none, |row| row.opacity(0.5))
            .when(!none, |row| {
                row.cursor_pointer()
                    .hover(|style| style.bg(theme.hover))
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        if this.shown_orchestration().is_some() {
                            this.close_orchestration(window, cx);
                        } else {
                            this.open_orchestration(cx);
                        }
                    }))
            })
            .child("ORCHESTRATION")
    }

    /// The sheet, in place of the conversation and the message.
    pub(super) fn render_orchestration(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = theme();
        let focus: FocusHandle = self.orchestration_focus.clone();
        let Some(sheet) = self.orchestration.as_mut() else {
            return div();
        };
        if std::mem::take(&mut sheet.focus_pending) {
            window.focus(&focus, cx);
        }
        let choosing = sheet.choosing.clone();
        let side = sheet.side;
        let switch = div()
            .flex()
            .flex_none()
            .rounded_md()
            .border_1()
            .border_color(theme.border)
            .children(
                // The side of a provider that is not set up is not there.
                self.orchestration_sides()
                    .into_iter()
                    .map(|it| {
                        (
                            it,
                            match it {
                                SheetSide::Norma => "Norma",
                                SheetSide::Claude => "Claude Code",
                                SheetSide::Codex => "Codex",
                            },
                        )
                    })
                    .map(|(it, name)| {
                        let shown = it == side;
                        div()
                            .id(SharedString::from(format!("orchestration-side-{name}")))
                            .w(px(SIDE_SWITCH_WIDTH - 1.))
                            .h(px(22.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_md()
                            .text_size(px(12.))
                            .text_color(if shown { theme.text } else { theme.text_muted })
                            .when(shown, |button| button.bg(theme.selected))
                            .when(!shown, |button| {
                                button
                                    .cursor_pointer()
                                    .hover(|style| style.bg(theme.hover))
                                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                        this.show_orchestration_side(it, cx);
                                    }))
                            })
                            .child(name)
                    }),
            );
        let header = div()
            .h(px(ORCHESTRATION_HEAD_HEIGHT))
            .px(px(SIDE))
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(15.))
                    .font_weight(FontWeight::BOLD)
                    .child("Orchestration"),
            )
            .child(switch)
            .child(
                div()
                    .id("orchestration-close")
                    .size(px(24.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|style| style.bg(theme.hover))
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.close_orchestration(window, cx);
                    }))
                    .child(icon(icons::CROSS, theme.text_muted).size(px(14.))),
            );
        let intro = div()
            .h(px(ORCHESTRATION_INTRO_HEIGHT))
            .px(px(SIDE))
            .flex()
            .flex_none()
            .items_center()
            .text_size(px(12.))
            .text_color(theme.text_muted)
            .gap_2()
            .child(div().min_w_0().truncate().child(match side {
                SheetSide::Norma => INTRO,
                SheetSide::Claude => CLAUDE_INTRO,
                SheetSide::Codex => CODEX_INTRO,
            }))
            .when(side == SheetSide::Claude, |intro| {
                let open = self
                    .orchestration
                    .as_ref()
                    .is_some_and(|sheet| sheet.how_open);
                intro.child(
                    div()
                        .id("orchestration-how")
                        .flex_none()
                        .cursor_pointer()
                        .text_color(theme.accent)
                        .hover(|style| style.underline())
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            if let Some(sheet) = &mut this.orchestration {
                                sheet.how_open = !sheet.how_open;
                                cx.notify();
                            }
                        }))
                        .child(if open {
                            "How it works ▾"
                        } else {
                            "How it works ▸"
                        }),
                )
            });
        let column = |name: &'static str| {
            div()
                .w(px(WORK_BUTTON_WIDTH))
                .flex_none()
                .pl_1()
                .child(name)
        };
        let columns = div()
            .h(px(ORCHESTRATION_COLUMNS_HEIGHT))
            .px(px(SIDE))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(WORK_BUTTON_GAP))
            .text_size(px(11.))
            .font_weight(FontWeight::BOLD)
            .text_color(theme.text_muted)
            .child(div().flex_1())
            .child(column("DEFAULT"))
            .child(column("FALLBACK"));
        let rows: Vec<_> = Work::ALL
            .iter()
            .map(|work| self.render_work_row(*work, cx))
            .collect();
        let at_once_heading = div()
            .h(px(AT_ONCE_HEADING_HEIGHT))
            .px(px(SIDE))
            .pt_3()
            .flex()
            .flex_none()
            .items_center()
            .text_size(px(11.))
            .font_weight(FontWeight::BOLD)
            .text_color(theme.text_muted)
            .child("RUNNING AT ONCE");
        let at_once: Vec<_> = self
            .orchestration_at_once_rows()
            .into_iter()
            .map(|provider| self.render_at_once_row(provider, cx))
            .collect();
        // What is Ollama's alone is not there without it.
        let ollama = !self.is_missing(Provider::Ollama);
        let context_heading = div()
            .h(px(AT_ONCE_HEADING_HEIGHT))
            .px(px(SIDE))
            .pt_3()
            .flex()
            .flex_none()
            .items_center()
            .text_size(px(11.))
            .font_weight(FontWeight::BOLD)
            .text_color(theme.text_muted)
            .child("CONTEXT");
        let context = self.render_context_row(cx);
        let limit_heading = div()
            .h(px(AT_ONCE_HEADING_HEIGHT))
            .px(px(SIDE))
            .pt_3()
            .flex()
            .flex_none()
            .items_center()
            .text_size(px(11.))
            .font_weight(FontWeight::BOLD)
            .text_color(theme.text_muted)
            .child("TIME LIMIT");
        let limit = self.render_limit_row(cx);
        let as_started = self.orchestration_kept.setup.is_as_started();
        let reset = div()
            .h(px(RESET_ROW_HEIGHT))
            .px(px(SIDE))
            .pt_3()
            .flex()
            .flex_none()
            .items_center()
            .child(
                div()
                    .id("orchestration-reset")
                    .h(px(26.))
                    .px_3()
                    .flex()
                    .items_center()
                    .rounded_md()
                    .border_1()
                    .border_color(theme.border)
                    .text_size(px(12.))
                    .text_color(if as_started {
                        theme.text_muted
                    } else {
                        theme.text
                    })
                    .when(!as_started, |button| {
                        button
                            .cursor_pointer()
                            .hover(|style| style.bg(theme.hover))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.reset_orchestration(cx);
                            }))
                    })
                    .child("Reset to defaults"),
            );
        let failure = self.orchestration_kept.failure.clone().map(|failure| {
            div()
                .px(px(SIDE))
                .pt_2()
                .text_size(px(12.))
                .text_color(theme.error)
                .child(SharedString::from(failure))
        });
        let body = match side {
            SheetSide::Norma => div()
                .id("orchestration-body")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .child(columns)
                .children(rows)
                .when(!at_once.is_empty(), |body| body.child(at_once_heading))
                .children(at_once)
                .when(ollama, |body| {
                    body.child(context_heading)
                        .child(context)
                        .child(limit_heading)
                        .child(limit)
                })
                .child(reset)
                .children(failure),
            SheetSide::Claude => self.render_claude_side(cx).children(failure),
            SheetSide::Codex => self.render_codex_side(cx).children(failure),
        };
        let menu = choosing.map(|choosing| self.render_models_menu(choosing, cx));
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .pb_2()
            .text_size(px(13.))
            .text_color(theme.text)
            .track_focus(&focus)
            .key_context("OrchestrationSheet")
            .on_key_down(cx.listener(|this, event, window, cx| {
                this.orchestration_key_down(event, window, cx);
            }))
            // What would act on the message or the file beside it does
            // nothing here.
            .on_action(|_: &Undo, _, _| {})
            .on_action(|_: &Redo, _, _| {})
            .on_action(|_: &Cut, _, _| {})
            .on_action(|_: &Copy, _, _| {})
            .on_action(|_: &Paste, _, _| {})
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
            // A press anywhere in it keeps the keyboard in the sheet, and
            // puts the menu of models away (a press in the menu does not
            // come this far).
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    window.focus(&this.orchestration_focus, cx);
                    if let Some(sheet) = &mut this.orchestration
                        && sheet.choosing.take().is_some()
                    {
                        cx.notify();
                    }
                }),
            )
            .child(header)
            .child(intro)
            .child(body)
            .children(menu)
    }

    /// The row of a kind of work: its name and what it is, and the two
    /// buttons that open the menu of models for its places.
    fn render_work_row(&self, work: Work, cx: &mut Context<Self>) -> Div {
        let theme = theme();
        let choosing = self
            .orchestration
            .as_ref()
            .and_then(|sheet| sheet.choosing.as_ref());
        let buttons = Which::BOTH.map(|which| {
            let (text, there) = self.place_shown(work, which);
            let hint = text.clone();
            let none = text == "none";
            let open = choosing.is_some_and(|it| it.work == work && it.which == Some(which));
            div()
                .id(SharedString::from(format!(
                    "orchestration-{}-{}",
                    work.key(),
                    which.name()
                )))
                .w(px(WORK_BUTTON_WIDTH))
                .h(px(26.))
                .px_2()
                .flex()
                .flex_none()
                .items_center()
                .gap_1()
                .rounded_md()
                .border_1()
                .border_color(if open { theme.accent } else { theme.border })
                .cursor_pointer()
                .hover(|style| style.bg(theme.hover))
                .text_size(px(12.))
                .text_color(if there && !none {
                    theme.text
                } else {
                    theme.text_muted
                })
                .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                    if let Some(sheet) = &mut this.orchestration {
                        let same = sheet
                            .choosing
                            .as_ref()
                            .is_some_and(|it| it.work == work && it.which == Some(which));
                        sheet.choosing = (!same).then(|| Choosing {
                            work,
                            which: Some(which),
                            position: event.position(),
                            effort_of: None,
                        });
                        cx.notify();
                    }
                }))
                .tooltip(move |_, cx| cx.new(|_| ModelHint(hint.clone())).into())
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(SharedString::from(if none {
                            "None".to_string()
                        } else {
                            text
                        })),
                )
                .child(icon(icons::CHEVRON_DOWN, theme.text_muted).size(px(12.)))
        });
        let [default, fallback] = buttons;
        div()
            .h(px(WORK_ROW_HEIGHT))
            .px(px(SIDE))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(WORK_BUTTON_GAP))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(div().truncate().child(work.name()))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(11.))
                            .text_color(theme.text_muted)
                            .child(work.note()),
                    ),
            )
            .child(default)
            .child(fallback)
    }

    /// How many tasks of `provider` may run at once: − the count +.
    fn render_at_once_row(&self, provider: Provider, cx: &mut Context<Self>) -> Div {
        let theme = theme();
        let count = self.orchestration_kept.setup.at_once(provider);
        let step = |label: &'static str, to: u32, live: bool| {
            div()
                .id(SharedString::from(format!(
                    "orchestration-at-once-{}-{label}",
                    provider.name()
                )))
                .w(px(AT_ONCE_BUTTON_WIDTH))
                .h(px(24.))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded_md()
                .border_1()
                .border_color(theme.border)
                .text_color(if live { theme.text } else { theme.text_muted })
                .when(live, |button| {
                    button
                        .cursor_pointer()
                        .hover(|style| style.bg(theme.hover))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.set_at_once(provider, to, cx);
                        }))
                })
                .child(label)
        };
        div()
            .h(px(AT_ONCE_ROW_HEIGHT))
            .px(px(SIDE))
            .flex()
            .flex_none()
            .items_center()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(SharedString::from(format!("{} tasks", provider.name()))),
            )
            .child(step("−", count.saturating_sub(1), count > FEWEST_AT_ONCE))
            .child(
                div()
                    .w(px(AT_ONCE_COUNT_WIDTH))
                    .flex()
                    .flex_none()
                    .justify_center()
                    .child(SharedString::from(count.to_string())),
            )
            .child(step("+", count + 1, count < MOST_AT_ONCE))
    }

    /// How long a model of Ollama's is given for one piece of work: − the
    /// minutes +, a step at a time. One that takes longer has failed, and
    /// its work goes to the fallback.
    fn render_limit_row(&self, cx: &mut Context<Self>) -> Div {
        let theme = theme();
        let minutes = self.orchestration_kept.setup.ollama_minutes();
        let step = |label: &'static str, to: u32, live: bool| {
            div()
                .id(SharedString::from(format!("orchestration-minutes-{label}")))
                .w(px(AT_ONCE_BUTTON_WIDTH))
                .h(px(24.))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded_md()
                .border_1()
                .border_color(theme.border)
                .text_color(if live { theme.text } else { theme.text_muted })
                .when(live, |button| {
                    button
                        .cursor_pointer()
                        .hover(|style| style.bg(theme.hover))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.set_ollama_minutes(to, cx);
                        }))
                })
                .child(label)
        };
        div()
            .h(px(AT_ONCE_ROW_HEIGHT))
            .px(px(SIDE))
            .flex()
            .flex_none()
            .items_center()
            .child(div().flex_none().mr_2().child("Ollama, each task"))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(11.))
                    .text_color(theme.text_muted)
                    .child("then it goes to the fallback"),
            )
            .child(step(
                "−",
                minutes.saturating_sub(MINUTES_STEP),
                minutes > FEWEST_MINUTES,
            ))
            .child(
                div()
                    .w(px(MINUTES_WIDTH))
                    .flex()
                    .flex_none()
                    .justify_center()
                    .child(SharedString::from(format!("{minutes} min"))),
            )
            .child(step("+", minutes + MINUTES_STEP, minutes < MOST_MINUTES))
    }

    /// How much a model of Ollama's is given at once for a piece of
    /// work: − the size +, through the sizes there are, with "auto"
    /// (as Ollama has it) under the smallest. What no longer fits is
    /// refused, and the work goes to the fallback.
    fn render_context_row(&self, cx: &mut Context<Self>) -> Div {
        let theme = theme();
        let context = self.orchestration_kept.setup.ollama_context();
        let step = |label: &'static str, to: Option<u32>| {
            let live = to != context;
            div()
                .id(SharedString::from(format!("orchestration-context-{label}")))
                .w(px(AT_ONCE_BUTTON_WIDTH))
                .h(px(24.))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded_md()
                .border_1()
                .border_color(theme.border)
                .text_color(if live { theme.text } else { theme.text_muted })
                .when(live, |button| {
                    button
                        .cursor_pointer()
                        .hover(|style| style.bg(theme.hover))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.set_ollama_context(to, cx);
                        }))
                })
                .child(label)
        };
        let size = match context {
            Some(thousands) if thousands % 1024 == 0 => format!("{}M", thousands / 1024),
            Some(thousands) => format!("{thousands}k"),
            None => "auto".to_string(),
        };
        div()
            .h(px(AT_ONCE_ROW_HEIGHT))
            .px(px(SIDE))
            .flex()
            .flex_none()
            .items_center()
            .child(div().flex_none().mr_2().child("Ollama, tokens at once"))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(11.))
                    .text_color(theme.text_muted)
                    .child("more takes more memory"),
            )
            .child(step("−", context_below(context)))
            .child(
                div()
                    .w(px(MINUTES_WIDTH))
                    .flex()
                    .flex_none()
                    .justify_center()
                    .child(SharedString::from(size)),
            )
            .child(step("+", context_above(context)))
    }

    fn render_norma_agents(&self, codex: bool, cx: &mut Context<Self>) -> Div {
        let theme = theme();
        let setup = &self.orchestration_kept.setup;
        let on = if codex {
            setup.codex_agents()
        } else {
            setup.claude_agents()
        };
        let toggle = div()
            .h(px(AT_ONCE_ROW_HEIGHT))
            .px(px(SIDE))
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .child(div().flex_none().child(if codex {
                "Give them to Codex"
            } else {
                "Give them to Claude Code"
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(11.))
                    .text_color(theme.text_muted)
                    .child("in conversations started from now on"),
            )
            .child(
                div()
                    .id(if codex {
                        "orchestration-codex-agents"
                    } else {
                        "orchestration-claude-agents"
                    })
                    .w(px(AGENTS_TOGGLE_WIDTH))
                    .h(px(24.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .rounded_md()
                    .border_1()
                    .border_color(if on { theme.accent } else { theme.border })
                    .when(on, |button| {
                        button.bg(theme.accent).text_color(theme.on_accent)
                    })
                    .cursor_pointer()
                    .hover(|style| style.opacity(0.85))
                    .text_size(px(12.))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        if codex {
                            this.change_setup(|setup| setup.set_codex_agents(!on), cx);
                        } else {
                            this.set_claude_agents(!on, cx);
                        }
                    }))
                    .child(if on { "On" } else { "Off" }),
            );
        let norma = AGENT_KINDS.into_iter().map(|work| {
            let model = self.agent_model_label(work, codex);
            let given = on
                && !matches!(
                    if codex {
                        setup.codex_agent_slot(work)
                    } else {
                        setup.agent_slot(work)
                    },
                    Slot::Nothing
                );
            div()
                .h(px(CLAUDE_AGENT_ROW_HEIGHT))
                .px(px(SIDE))
                .flex()
                .flex_none()
                .items_center()
                .gap_2()
                .text_color(if given { theme.text } else { theme.text_muted })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(div().truncate().child(claude_agents::name_of(work)))
                        .child(
                            div()
                                .truncate()
                                .text_size(px(11.))
                                .text_color(theme.text_muted)
                                .child(work.name()),
                        ),
                )
                .child(self.render_agent_model_button(work, model, given, cx))
        });
        div()
            .flex()
            .flex_none()
            .flex_col()
            .child(toggle)
            .children(norma)
    }

    /// The Claude Code side: Norma's subagents, whether they are given,
    /// on which models; then those defined in the folder's files and the
    /// user's, each opened by a click.
    fn render_claude_side(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = theme();
        let heading = |name: &'static str, place: Option<String>| {
            div()
                .h(px(AT_ONCE_HEADING_HEIGHT))
                .px(px(SIDE))
                .pt_3()
                .flex()
                .flex_none()
                .items_center()
                .gap_2()
                .text_size(px(11.))
                .child(
                    div()
                        .flex_none()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.text_muted)
                        .child(name),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(theme.text_muted)
                        .child(SharedString::from(place.unwrap_or_default())),
                )
        };
        let sheet = self.orchestration.as_ref();
        let how_open = sheet.is_some_and(|sheet| sheet.how_open);
        let has_folder = self.folder.is_some();
        let new_agent = div()
            .id("orchestration-new-agent")
            .h(px(22.))
            .px_2()
            .flex()
            .flex_none()
            .items_center()
            .rounded_md()
            .border_1()
            .border_color(theme.border)
            .text_size(px(11.))
            .text_color(if has_folder {
                theme.text
            } else {
                theme.text_muted
            })
            .when(has_folder, |button| {
                button
                    .cursor_pointer()
                    .hover(|style| style.bg(theme.hover))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.new_claude_agent(cx);
                    }))
            })
            .child("New agent");
        let folder_rows = if has_folder {
            self.listed_agents(Scope::Folder, cx)
        } else {
            vec![
                self.render_agents_note("No folder is open.")
                    .into_any_element(),
            ]
        };
        let failure = sheet
            .and_then(|sheet| sheet.agents_failure.clone())
            .map(|failure| {
                div()
                    .px(px(SIDE))
                    .pt_2()
                    .text_size(px(12.))
                    .text_color(theme.error)
                    .child(SharedString::from(failure))
            });
        let user_place = self
            .user_agents
            .as_ref()
            .map(|_| "~/.claude/agents".to_string());
        div()
            .id("orchestration-claude-body")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .when(how_open, |body| {
                body.child(
                    div()
                        .px(px(SIDE))
                        .pt_1()
                        .pb_2()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .text_size(px(12.))
                        .text_color(theme.text_muted)
                        .border_b_1()
                        .border_color(theme.border)
                        .children(CLAUDE_HOW.iter().map(|line| div().child(*line))),
                )
            })
            .child(heading(
                "NORMA'S SUBAGENTS",
                Some("models of their own, Claude Code's only".to_string()),
            ))
            .child(self.render_norma_agents(false, cx))
            .child(heading("THIS FOLDER", Some(".claude/agents".to_string())).child(new_agent))
            .children(folder_rows)
            .children(failure)
            .child(heading("YOURS", user_place))
            .children(if self.user_agents.is_some() {
                self.listed_agents(Scope::User, cx)
            } else {
                vec![self.render_agents_note("Not looked at.").into_any_element()]
            })
            .child(heading(
                "MODELS",
                Some("choose above for a subagent or on the Norma side for a task".to_string()),
            ))
            .children(self.render_offered_models(Some(&self.claude)))
            .child(
                div()
                    .px(px(SIDE))
                    .pt_3()
                    .text_size(px(11.))
                    .text_color(theme.text_muted)
                    .child(
                        "Claude Code's own (Explore, Plan, general-purpose…) are always \
                         there. Claude Code reads these as it starts.",
                    ),
            )
    }

    /// How Codex is here, in words: whether it is there, and what it
    /// offers.
    pub fn codex_status(&self) -> Option<String> {
        self.shown_orchestration()?;
        Some(if !self.codex_listed() {
            "Not looked at.".to_string()
        } else {
            match &self.codex {
                Offers::Unknown | Offers::Asking => "Asking Codex…".to_string(),
                Offers::Failed(why) => why.clone(),
                Offers::Known(models) if models.is_empty() => "No models.".to_string(),
                Offers::Known(models) => format!(
                    "Installed · {} model{}",
                    models.len(),
                    if models.len() == 1 { "" } else { "s" }
                ),
            }
        })
    }

    /// The Codex side: whether Codex is there, the models it offers (to
    /// be chosen for a place on the Norma side) and what Norma leaves to
    /// it. How many of its tasks run at once is on the Norma side.
    fn render_codex_side(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = theme();
        let heading = |name: &'static str, place: &'static str| {
            div()
                .h(px(AT_ONCE_HEADING_HEIGHT))
                .px(px(SIDE))
                .pt_3()
                .flex()
                .flex_none()
                .items_center()
                .gap_2()
                .text_size(px(11.))
                .child(
                    div()
                        .flex_none()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.text_muted)
                        .child(name),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(theme.text_muted)
                        .child(place),
                )
        };
        let status = self.codex_status().unwrap_or_default();
        let there = self.codex_listed() && matches!(self.codex, Offers::Known(_));
        let models = self.render_offered_models(self.codex_listed().then_some(&self.codex));
        div()
            .id("orchestration-codex-body")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .child(heading("CODEX", ""))
            .child(
                div()
                    .h(px(AT_ONCE_ROW_HEIGHT))
                    .px(px(SIDE))
                    .flex()
                    .flex_none()
                    .items_center()
                    .text_color(if there { theme.text } else { theme.text_muted })
                    .child(div().min_w_0().truncate().child(SharedString::from(status))),
            )
            .child(heading("NORMA'S SUBAGENTS", "Codex models only"))
            .child(self.render_norma_agents(true, cx))
            .child(heading(
                "MODELS",
                "choose above for a subagent or on the Norma side for a task",
            ))
            .children(models)
            .child(
                div()
                    .px(px(SIDE))
                    .pt_3()
                    .text_size(px(11.))
                    .text_color(theme.text_muted)
                    .child(CODEX_NOTE),
            )
    }

    /// The rows of the models a provider offers, as its side of the sheet
    /// lists them: each name with its note, and the levels of effort it
    /// takes. Claude Code's `default` and older models are left out.
    fn render_offered_models(&self, offers: Option<&Offers>) -> Vec<AnyElement> {
        let theme = theme();
        let listed: Vec<&Model> = match offers {
            Some(Offers::Known(models)) => models
                .iter()
                .filter(|model| !model.more && model.id != "default")
                .collect(),
            _ => Vec::new(),
        };
        if listed.is_empty() {
            let note = match offers {
                Some(Offers::Unknown | Offers::Asking) => "Asking…",
                _ => "None to choose.",
            };
            return vec![self.render_agents_note(note).into_any_element()];
        }
        listed
            .into_iter()
            .map(|model| {
                div()
                    .h(px(CLAUDE_AGENT_ROW_HEIGHT))
                    .px(px(SIDE))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .truncate()
                                    .child(SharedString::from(model.name.clone())),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(11.))
                                    .text_color(theme.text_muted)
                                    .child(SharedString::from(model.note.clone())),
                            ),
                    )
                    .child(
                        div()
                            .flex_none()
                            .max_w(px(230.))
                            .truncate()
                            .text_size(px(12.))
                            .text_color(theme.text_muted)
                            .child(SharedString::from(model.efforts.join(" · "))),
                    )
                    .into_any_element()
            })
            .collect()
    }

    /// The rows of the subagents defined in files of `scope`, or a line
    /// that says there are none, or that they are being read.
    fn listed_agents(&self, scope: Scope, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(read) = self
            .orchestration
            .as_ref()
            .and_then(|sheet| sheet.agents.as_ref())
        else {
            return vec![self.render_agents_note("Reading…").into_any_element()];
        };
        let rows: Vec<_> = read
            .iter()
            .filter(|agent| agent.scope == scope)
            .enumerate()
            .map(|(index, agent)| self.render_claude_agent(index, agent, cx))
            .collect();
        if rows.is_empty() {
            vec![self.render_agents_note("None.").into_any_element()]
        } else {
            rows
        }
    }

    /// The button of the model of one of Norma's subagents, which opens
    /// the menu of its provider's models: as wide as a place of a
    /// run's, at the row's right end.
    fn render_agent_model_button(
        &self,
        work: Work,
        model: String,
        given: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = theme();
        let hint = model.clone();
        let open = self
            .orchestration
            .as_ref()
            .and_then(|sheet| sheet.choosing.as_ref())
            .is_some_and(|it| it.work == work && it.which.is_none());
        div()
            .id(SharedString::from(format!(
                "orchestration-agent-{}",
                work.key()
            )))
            .w(px(WORK_BUTTON_WIDTH))
            .h(px(26.))
            .px_2()
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .rounded_md()
            .border_1()
            .border_color(if open { theme.accent } else { theme.border })
            .cursor_pointer()
            .hover(|style| style.bg(theme.hover))
            .text_size(px(12.))
            .text_color(if given { theme.text } else { theme.text_muted })
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                if let Some(sheet) = &mut this.orchestration {
                    let same = sheet
                        .choosing
                        .as_ref()
                        .is_some_and(|it| it.work == work && it.which.is_none());
                    sheet.choosing = (!same).then(|| Choosing {
                        work,
                        which: None,
                        position: event.position(),
                        effort_of: None,
                    });
                    cx.notify();
                }
            }))
            .tooltip(move |_, cx| cx.new(|_| ModelHint(hint.clone())).into())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(SharedString::from(model)),
            )
            .child(icon(icons::CHEVRON_DOWN, theme.text_muted).size(px(12.)))
    }

    /// A line in place of a list of subagents.
    fn render_agents_note(&self, note: &'static str) -> Div {
        div()
            .h(px(AT_ONCE_ROW_HEIGHT))
            .px(px(SIDE))
            .flex()
            .flex_none()
            .items_center()
            .text_size(px(12.))
            .text_color(theme().text_muted)
            .child(note)
    }

    /// The row of a subagent defined in a file: its name and model, and
    /// what it is for; a click opens its file.
    fn render_claude_agent(
        &self,
        index: usize,
        agent: &Definition,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = theme();
        let path = agent.path.clone();
        let deleted = agent.path.clone();
        let scope = match agent.scope {
            Scope::Folder => "folder",
            Scope::User => "user",
        };
        let detail = match &agent.tools {
            Some(tools) => format!("{} · {tools}", agent.model.as_deref().unwrap_or("inherit")),
            None => agent.model.clone().unwrap_or_else(|| "inherit".to_string()),
        };
        let group = SharedString::from(format!("claude-agent-{scope}-{index}"));
        // Shown under the mouse, as the ×s of the history are.
        let delete = div()
            .id(SharedString::from(format!(
                "claude-agent-delete-{scope}-{index}"
            )))
            .w(px(DELETE_AGENT_WIDTH))
            .h(px(DELETE_AGENT_WIDTH))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded_sm()
            .text_color(theme.text_muted)
            .invisible()
            .group_hover(group.clone(), |style| style.visible())
            .hover(|style| style.bg(theme.selected).text_color(theme.text))
            .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                cx.emit(AssistantEvent::DeleteAgent(deleted.clone()));
            }))
            .child("×");
        div()
            .id(group.clone())
            .group(group)
            .h(px(CLAUDE_AGENT_ROW_HEIGHT))
            .mx_1()
            .px(px(SIDE - 4.))
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .rounded_md()
            .cursor_pointer()
            .hover(|style| style.bg(theme.hover))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.open_claude_agent(&path, cx);
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .truncate()
                            .child(SharedString::from(agent.name.clone())),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(11.))
                            .text_color(theme.text_muted)
                            .child(SharedString::from(agent.description.clone())),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .max_w(px(230.))
                    .truncate()
                    .text_size(px(12.))
                    .text_color(theme.text_muted)
                    .child(SharedString::from(detail)),
            )
            .child(delete)
            .into_any_element()
    }

    /// The menu of models for a place, under where it was asked for.
    fn render_models_menu(&self, choosing: Choosing, cx: &mut Context<Self>) -> AnyElement {
        let theme = theme();
        let Choosing { work, which, .. } = choosing.clone();
        let setup = &self.orchestration_kept.setup;
        let current = match which {
            Some(which) => setup.slot(work, which),
            None if self.orchestration_side() == Some(SheetSide::Codex) => {
                setup.codex_agent_slot(work)
            }
            None => setup.agent_slot(work),
        }
        .clone();
        let rows = self
            .sheet_menu_rows(&choosing)
            .into_iter()
            .enumerate()
            .map(|(index, row)| {
                let base = div()
                    .id(("orchestration-model", index))
                    .h(px(MENU_ROW_HEIGHT))
                    .px_3()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_2();
                let label = SharedString::from(row.label());
                match row.slot() {
                    None => {
                        let heading = matches!(row, MenuRow::Heading(_) | MenuRow::Title(_));
                        base.text_size(px(if heading { 11. } else { 12. }))
                            .text_color(theme.text_muted)
                            .when(heading, |row| row.font_weight(FontWeight::BOLD))
                            // Not chosen, and not a press on the sheet
                            // behind either.
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .child(div().min_w_0().truncate().child(label))
                    }
                    Some(slot) => {
                        let ticked = row.ticked(&current);
                        // A model that lists levels of effort leaves the
                        // menu open on them.
                        let step = match &row {
                            MenuRow::Model(model) if !self.efforts_for(model, which).is_empty() => {
                                Some(model.clone())
                            }
                            _ => None,
                        };
                        base.cursor_pointer()
                            .hover(|style| style.bg(theme.accent).text_color(theme.on_accent))
                            // The sheet behind is not told of the press,
                            // which would put the menu away before the
                            // click.
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                if let Some(model) = &step {
                                    if let Some(choosing) = this
                                        .orchestration
                                        .as_mut()
                                        .and_then(|sheet| sheet.choosing.as_mut())
                                    {
                                        choosing.effort_of = Some(model.clone());
                                        cx.notify();
                                    }
                                    return;
                                }
                                match which {
                                    Some(which) => this.choose_for(work, which, slot.clone(), cx),
                                    None => this.choose_agent_model(work, slot.clone(), cx),
                                }
                            }))
                            .child(div().w(px(10.)).flex_none().child(if ticked {
                                "✓"
                            } else {
                                ""
                            }))
                            .child(div().min_w_0().truncate().child(label))
                    }
                }
            });
        let list = div()
            .id("orchestration-models")
            .w(px(240.))
            .max_h(px(MENU_MOST))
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
        deferred(
            anchored()
                .position(choosing.position)
                .snap_to_window_with_margin(px(4.))
                .child(list),
        )
        .with_priority(1)
        .into_any_element()
    }
}

/// A provider's heading in the menu of models, and under it its models
/// (the newer first, then the older, as the menu of models has them), or
/// why it has none.
fn models_rows(provider: Provider, offers: &Offers) -> Vec<MenuRow> {
    let mut rows = vec![MenuRow::Heading(provider)];
    match offers {
        Offers::Unknown | Offers::Asking => {
            rows.push(MenuRow::Note(format!("Asking {}…", provider.name())));
        }
        Offers::Failed(why) => rows.push(MenuRow::Note(why.clone())),
        Offers::Known(models) if models.is_empty() => {
            rows.push(MenuRow::Note("No models.".to_string()));
        }
        Offers::Known(models) => {
            let newer = models.iter().filter(|model| !model.more);
            let older = models.iter().filter(|model| model.more);
            rows.extend(newer.chain(older).cloned().map(MenuRow::Model));
        }
    }
    rows
}
