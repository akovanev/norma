//! A conversation with a model, whoever runs it: what is said to it, and
//! what it says and does as it answers.
//!
//! Each provider has its own way of talking ([`claude`] is the user's own
//! Claude Code, a program that is written to and read from; [`codex`] is
//! the user's own Codex, a program talked to in JSON-RPC; [`ollama`] is
//! a server on this machine that is asked over HTTP), and all of them are
//! heard here as the same [`Event`]s, so that whoever shows a conversation
//! need not know which it is. What an agent the model started says and
//! does is heard too, wrapped ([`Event::Subagent`]), so it is never taken
//! for the model's own.
//!
//! A [`Session`] works on threads of its own and only says that there is
//! news; the news is taken on the caller's thread ([`Session::take_events`]).
//! Nothing here blocks.

pub mod account;
pub mod agents;
pub mod claude;
pub mod codex;
pub(crate) mod files;
pub(crate) mod http;
pub mod ollama;
mod once;
pub mod presence;
pub mod server_config;
pub mod servers;
pub mod usage;

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
};

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use once::{ONCE_TIME, ask_once, once_options};

/// Who runs the models.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    /// Claude Code, as the user has it installed and signed in: an agent,
    /// which reads and changes files and runs commands in the open folder.
    Claude,
    /// Ollama, with the models kept on this machine: a chat, which sees
    /// only what is said to it.
    Ollama,
    /// Norma's own orchestrator (`orchestration::run`): what is asked of
    /// it is planned by one model and done in tasks by Claude Code and
    /// Ollama, each in a copy of the folder. It has no models of its own.
    Orchestrator,
    /// Codex, as the user has it installed and signed in: an agent, which
    /// reads and changes files and runs commands in the open folder. Not
    /// one the orchestrator hands work to.
    Codex,
}

impl Provider {
    /// The providers the orchestrator hands work to, in the order they
    /// are listed in its setup and in the sheet of MCP servers (where
    /// Codex follows them, where it may be asked).
    pub const ALL: [Provider; 2] = [Provider::Claude, Provider::Ollama];

    /// The providers a conversation can be had with, in the order the
    /// menu of models lists them: by name.
    pub const CHAT: [Provider; 3] = [Provider::Claude, Provider::Codex, Provider::Ollama];

    pub fn name(self) -> &'static str {
        match self {
            Provider::Claude => "Claude Code",
            Provider::Ollama => "Ollama",
            Provider::Orchestrator => "Orchestrator",
            Provider::Codex => "Codex",
        }
    }

    /// Whether it works in a folder, and so needs one to be open.
    pub fn needs_folder(self) -> bool {
        matches!(
            self,
            Provider::Claude | Provider::Orchestrator | Provider::Codex
        )
    }
}

/// A model a provider offers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Model {
    pub provider: Provider,
    /// What the provider is asked for it by.
    pub id: String,
    /// What it is called in a list.
    pub name: String,
    /// A few words about it.
    pub note: String,
    /// The model `id` comes to, where `id` is a name for whichever is
    /// current ("default", "opus"); a turn says which model it runs on by
    /// this.
    pub resolved: String,
    /// One of the older ones, listed after the others.
    pub more: bool,
    /// How hard it can be told to think, the least first (`low`, `medium`,
    /// `high`…); empty for a model that takes no such level.
    #[serde(default)]
    pub efforts: Vec<String>,
}

/// A command a provider takes in place of a message: `/name`, typed at
/// the start of one and sent as it is (Claude Code's `/usage`,
/// `/compact`, a skill of the user's).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    /// What is typed after the slash.
    pub name: String,
    /// Other names it is typed by (`cost` for `usage`).
    pub aliases: Vec<String>,
    /// A line saying what it does.
    pub note: String,
    /// What it takes after its name (`[fable|opus|sonnet|off]`); empty
    /// for a command that takes nothing.
    pub hint: String,
}

/// A tool a model uses: what it is and what it is used on, to show.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tool {
    /// Names this use of it, for what it answers.
    pub id: String,
    pub name: String,
    /// A line saying what it works on: a file, a command.
    pub summary: String,
    /// What it works on is a file or a folder, named by its path: the end
    /// of the line is what tells one from another.
    pub is_path: bool,
    /// All it was given, as text.
    pub detail: String,
    /// The detail is lines taken out (`-`) and put in (`+`).
    pub is_diff: bool,
}

/// A picture said with a message, as it is sent: a PNG, JPEG, GIF or WebP
/// file, whole.
#[derive(Clone, PartialEq, Eq)]
pub struct Image {
    /// What kind of file it is: `image/png`.
    pub media_type: String,
    pub bytes: Arc<[u8]>,
}

impl Image {
    /// Its bytes as text, which is how a provider is given them. As long
    /// as the picture is big, so for a thread of the provider's own.
    pub(crate) fn base64(&self) -> String {
        use base64::Engine;
        base64::engine::general_purpose::STANDARD.encode(&self.bytes)
    }
}

impl std::fmt::Debug for Image {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Image({}, {} bytes)", self.media_type, self.bytes.len())
    }
}

/// What a session says, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// A turn began: the model it runs on, as the provider names it, and
    /// what the conversation can be gone on with later by.
    Started {
        model: String,
        conversation: Option<String>,
    },
    /// The models the provider offers.
    Models(Vec<Model>),
    /// The commands the provider takes, as it says when it starts and
    /// whenever they change.
    Commands(Vec<Command>),
    /// A block of the answer so far, whole each time, by the block's key.
    Said { block: String, text: String },
    /// The model used a tool.
    ToolUsed(Tool),
    /// What a tool answered.
    ToolAnswered {
        id: String,
        text: String,
        failed: bool,
    },
    /// A tool waits for the user's leave, given or refused by the
    /// request's key ([`Session::answer`]).
    Asked {
        request: String,
        tool: Tool,
        /// What giving it comes to.
        leave: Asks,
    },
    /// A question that is asked no longer, and takes no answer.
    Withdrawn { request: String },
    /// The turn is over, with what went wrong if something did.
    TurnEnded { failure: Option<String> },
    /// The session is over: its program ended or could not be started.
    /// With why, where that is known.
    Ended { why: String },
    /// How much the model's last call read and wrote, in tokens: how full
    /// what it is given at once is, not what the turn cost.
    Tokens(u64),
    /// An agent the model started to do a part of the work began: one
    /// under the model itself, or under the agent `parent`.
    AgentStarted {
        /// Names it from here on.
        id: String,
        parent: Option<String>,
        /// The use of the tool that started it ([`Tool::id`]).
        tool: String,
        /// A few words on what it was asked.
        name: String,
        /// What kind of agent it is, as the provider names it.
        kind: String,
        /// It works on while the model goes on, and after its turn.
        background: bool,
    },
    /// How far an agent has got: the tokens of its last call, and what it
    /// is doing.
    AgentProgress {
        id: String,
        tokens: u64,
        doing: String,
    },
    /// The model an agent runs on, as the provider names it.
    AgentModel { id: String, model: String },
    /// The model an agent's work is given to if it fails, by its name, or
    /// that there is none: said of the orchestrator's workers, each time
    /// one is started.
    AgentNext { id: String, next: Option<String> },
    /// An agent is over, with the tokens of its last call where they are
    /// said.
    AgentEnded {
        id: String,
        how: AgentEnd,
        tokens: Option<u64>,
    },
    /// The agents that work on in the background, all of them: one that
    /// did and is not among these is over.
    AgentsLive(Vec<String>),
    /// What an agent said or did, or was told: `event` is one of
    /// [`Event::Told`], [`Event::Said`], [`Event::ToolUsed`] and
    /// [`Event::ToolAnswered`], as the model's own would be, but of the
    /// agent's conversation, never of the model's.
    Subagent {
        /// The use of the tool that started the agent ([`Tool::id`], the
        /// `tool` of [`Event::AgentStarted`]).
        tool: String,
        event: Box<Event>,
    },
    /// What an agent was told, by whoever started it: only ever inside
    /// [`Event::Subagent`].
    Told { text: String },
    /// The MCP servers the provider runs for the model, as they are now
    /// ([`Session::ask_servers`]), or why it could not say.
    Servers(Result<Vec<servers::Server>, String>),
    /// The provider did what was asked of a server by `request`
    /// ([`Session::change_server`] gave that), or why not. What the
    /// server is now is asked apart.
    ServerChanged {
        request: String,
        done: Result<(), String>,
    },
    /// What the user is to do to sign in to a server
    /// ([`Session::sign_in_to_server`]), or why they can't.
    ServerSignIn(Result<servers::SignIn, String>),
    /// The orchestrator made a plan, which waits to be run
    /// ([`Session::run`]) or let go ([`Session::stop`]): its tasks, and
    /// the models each would be asked on.
    Planned(crate::orchestration::run::Proposal),
    /// What a run changed, put together, which waits to be applied to the
    /// folder or let go ([`Session::discard`]).
    Changed(crate::orchestration::integrate::Changes),
    /// What the session has spent so far, in all: its totals, not what one
    /// turn cost. Sent before each [`Event::TurnEnded`], so whoever hears
    /// it keeps the latest and never adds them up.
    Spent(Spent),
}

/// What one model of a session has spent so far.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Use {
    pub model: String,
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_written: u64,
    /// Where a model of Ollama's spent its time, in milliseconds, added up
    /// from its answers: loading the model, reading the prompt, writing.
    /// Zero for the other providers, which say nothing of it.
    pub load_ms: u64,
    pub prompt_ms: u64,
    pub write_ms: u64,
}

impl Use {
    pub fn total(&self) -> u64 {
        self.input + self.output + self.cache_read + self.cache_written
    }
}

/// What a session has spent so far: each model it used, and the time its
/// turns took.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Spent {
    pub uses: Vec<Use>,
    pub millis: u64,
}

impl Spent {
    /// Adds `more` to what `model`'s use was, the uses kept in the order
    /// of their models' names.
    pub(crate) fn add(&mut self, more: &Use) {
        let place = match self.uses.iter().position(|kept| kept.model == more.model) {
            Some(place) => place,
            None => {
                let place = self
                    .uses
                    .partition_point(|kept| kept.model.as_str() < more.model.as_str());
                self.uses.insert(
                    place,
                    Use {
                        model: more.model.clone(),
                        ..Use::default()
                    },
                );
                place
            }
        };
        let kept = &mut self.uses[place];
        kept.input = kept.input.saturating_add(more.input);
        kept.output = kept.output.saturating_add(more.output);
        kept.cache_read = kept.cache_read.saturating_add(more.cache_read);
        kept.cache_written = kept.cache_written.saturating_add(more.cache_written);
        kept.load_ms = kept.load_ms.saturating_add(more.load_ms);
        kept.prompt_ms = kept.prompt_ms.saturating_add(more.prompt_ms);
        kept.write_ms = kept.write_ms.saturating_add(more.write_ms);
    }
}

/// How an agent ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentEnd {
    Done,
    Failed,
    /// It was stopped, by the user or with whoever started it.
    Stopped,
}

/// What the leave a tool asks for comes to, if it is given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asks {
    /// This use, and no other.
    Once,
    /// This use and every later one of the same tool in the folder
    /// ([`Leave`]), but for what may hold secrets.
    Folder,
    /// This use, of what may hold secrets: better not given, and asked
    /// again the next time whatever is answered.
    Secret,
}

/// What the user let be done without asking, from now on: the tools a
/// model of Ollama's may use in a folder ([`Asks::Folder`]), and the
/// folders where every tool that asks, of any provider, is allowed
/// (Allow all) but for what may hold secrets. Shared by the
/// conversations it is given to ([`Options::leave`]) and by whoever shows
/// them, and kept only as long as it is: nothing of it is written
/// anywhere.
#[derive(Debug, Clone, Default)]
pub struct Leave(Arc<Mutex<Given>>);

#[derive(Debug, Default)]
struct Given {
    /// Which tools, in which folders.
    tools: HashSet<(PathBuf, String)>,
    /// The folders where everything is allowed.
    all: HashSet<PathBuf>,
}

impl Leave {
    /// Whether `tool` may be used in `folder` without asking.
    pub(crate) fn has(&self, folder: &Path, tool: &str) -> bool {
        locked(&self.0)
            .tools
            .contains(&(folder.to_path_buf(), tool.to_string()))
    }

    pub(crate) fn give(&self, folder: &Path, tool: &str) {
        locked(&self.0)
            .tools
            .insert((folder.to_path_buf(), tool.to_string()));
    }

    /// Every tool that asks in `folder` is allowed from now on, by every
    /// conversation, but for what may hold secrets.
    pub fn allow_all(&self, folder: &Path) {
        locked(&self.0).all.insert(folder.to_path_buf());
    }

    /// Whether everything is allowed in `folder`.
    pub fn allows_all(&self, folder: &Path) -> bool {
        locked(&self.0).all.contains(folder)
    }

    /// What asks in `folder` is asked again; what was allowed of each
    /// tool stays.
    pub fn stop_allowing_all(&self, folder: &Path) {
        locked(&self.0).all.remove(folder);
    }

    /// Whether a question that asks for `asks` in `folder` is answered
    /// Allow without being asked: never one of what may hold secrets.
    pub fn covers(&self, folder: &Path, asks: Asks) -> bool {
        asks != Asks::Secret && self.allows_all(folder)
    }

    /// Everything is asked again.
    pub fn forget(&self) {
        let mut given = locked(&self.0);
        given.tools.clear();
        given.all.clear();
    }
}

/// The folders of `also` that are there now, each once, in their order,
/// without `folder` itself: what a conversation may reach beside its own
/// folder. Blocking.
pub fn existing(also: &[PathBuf], folder: Option<&Path>) -> Vec<PathBuf> {
    let mut there: Vec<PathBuf> = Vec::new();
    for other in also {
        if Some(other.as_path()) != folder && !there.contains(other) && other.is_dir() {
            there.push(other.clone());
        }
    }
    there
}

/// What a session is started with.
#[derive(Debug, Clone)]
pub struct Options {
    pub provider: Provider,
    /// The model to use, by its id; the provider's own choice without.
    pub model: Option<String>,
    /// How hard the model is to think ([`Model::efforts`]); as the
    /// provider has it set without.
    pub effort: Option<String>,
    /// The folder to work in.
    pub folder: Option<PathBuf>,
    /// The other folders of the project `folder` is of, which the
    /// conversation may reach too, those that are there ([`existing`]):
    /// Claude Code is given each as a directory more (`--add-dir`), Codex
    /// is told of them with each message, and the tools of a model of
    /// Ollama's look in them. Never a folder outside the project. None
    /// for a run's workers, a one-off question and the servers' sheet.
    pub also: Vec<PathBuf>,
    /// A conversation to go on with ([`Event::Started`]), for a provider
    /// that keeps them.
    pub resume: Option<String>,
    /// The program to run and what to pass it first, instead of the one
    /// that is installed. For tests.
    pub program: Option<(String, Vec<String>)>,
    /// The same for the Codex a run's workers start, which is not the
    /// program of the run's own (Claude Code, as its planner). For tests.
    pub codex_program: Option<(String, Vec<String>)>,
    /// Where the provider's server is, instead of where it usually is.
    pub host: Option<String>,
    /// What was said before, in order, for a provider that keeps nothing
    /// of a conversation itself: whether the user said it, and what.
    pub history: Vec<(bool, String)>,
    /// What the user let be done without asking, for a provider whose
    /// tools are asked about here.
    pub leave: Leave,
    /// The tools given to a model of Ollama's may change files (write,
    /// replace a text, make a new file) as well as look. Only a task of
    /// a run says so, working in a copy of the folder; never a
    /// conversation.
    pub writes: bool,
    /// The only tools of its own Claude Code may use (`--tools`), by
    /// name, and then no MCP server; all of them without. The
    /// orchestrator's planner and the tasks that only look are given
    /// those that look.
    pub tools: Option<String>,
    /// A model of Ollama's is to be refused what no longer fits in what
    /// it is given at once, and not given it with its start left out
    /// (`truncate` and `shift` off): Ollama leaves out the oldest of
    /// what was said, which is the task itself, without a word. Only a
    /// worker of a run says so; a conversation goes on as Ollama has it.
    pub whole: bool,
    /// How many tokens a model of Ollama's is given at once (`num_ctx`);
    /// as Ollama has it set without.
    pub context: Option<u32>,
    /// The most bytes one read of a model of Ollama's gives; `None` is
    /// the usual 100,000. A run's workers are given less, since all a
    /// model reads is sent again in every round.
    pub most_read: Option<usize>,
    /// What the orchestrator hands work out by: the setup, the models
    /// offered, and where its copies go. Only for
    /// [`Provider::Orchestrator`].
    pub run: Option<crate::orchestration::run::Settings>,
    /// Subagents Claude Code is given besides those of its files
    /// (`--agents`), as JSON: Norma's, in a conversation, when the setup
    /// says so (`claude_agents::agents_json`); never a run's workers'.
    pub agents: Option<String>,
    /// Codex chat roles and optional model overrides.
    pub codex_roles: Vec<crate::orchestration::CodexRole>,
    /// The session only looks after the provider's MCP servers, for the
    /// sheet of them: nothing is said to it. Codex then starts a thread
    /// it keeps nowhere (`ephemeral`) in the folder, for the servers to
    /// be started in, asks for no models and takes no turn.
    pub servers: bool,
    /// Register Norma’s reviewer in an interactive chat.
    pub reviewer: bool,
    /// Start a dedicated Codex review with read-only permissions.
    pub read_only: bool,
    /// Claude Code keeps no record of the session (`--no-session-persistence`):
    /// a one-off question ([`ask_once`]), which nothing goes on with.
    pub no_session: bool,
}

impl Options {
    pub fn new(provider: Provider) -> Self {
        Self {
            provider,
            model: None,
            effort: None,
            folder: None,
            also: Vec::new(),
            resume: None,
            program: None,
            codex_program: None,
            host: None,
            history: Vec::new(),
            leave: Leave::default(),
            writes: false,
            tools: None,
            whole: false,
            context: None,
            most_read: None,
            run: None,
            agents: None,
            codex_roles: Vec::new(),
            servers: false,
            reviewer: false,
            read_only: false,
            no_session: false,
        }
    }
}

/// What a session has said and not been asked for yet, and how it says
/// that there is more.
pub(crate) struct Inbox {
    events: Mutex<Vec<Event>>,
    wake: Box<dyn Fn() + Send + Sync>,
    /// Nobody listens any more.
    closed: AtomicBool,
}

impl Inbox {
    pub(crate) fn push(&self, event: Event) {
        if self.is_closed() {
            return;
        }
        locked(&self.events).push(event);
        (self.wake)();
    }

    pub(crate) fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }
}

/// A lock that is taken even if a thread that held it panicked: what it
/// guards here is whole after each change.
pub(crate) fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

enum Backend {
    Claude(claude::Process),
    Codex(codex::Process),
    Ollama(ollama::Chat),
    Run(crate::orchestration::run::Run),
}

/// One conversation with one provider. Dropping it ends it, and whatever
/// it started.
pub struct Session {
    backend: Backend,
    inbox: Arc<Inbox>,
}

impl Session {
    /// Starts a conversation. `wake` is called, on some thread, each time
    /// there is something new to take; it must not block. A provider that
    /// can't be started says so as an [`Event::Ended`].
    pub fn start(options: Options, wake: impl Fn() + Send + Sync + 'static) -> Self {
        let inbox = Arc::new(Inbox {
            events: Mutex::new(Vec::new()),
            wake: Box::new(wake),
            closed: AtomicBool::new(false),
        });
        let backend = match options.provider {
            Provider::Claude => Backend::Claude(claude::Process::start(options, inbox.clone())),
            Provider::Codex => Backend::Codex(codex::Process::start(options, inbox.clone())),
            Provider::Ollama => Backend::Ollama(ollama::Chat::start(options, inbox.clone())),
            Provider::Orchestrator => Backend::Run(crate::orchestration::run::Run::start(
                options,
                inbox.clone(),
            )),
        };
        Self { backend, inbox }
    }

    /// What was said since this was last asked.
    pub fn take_events(&self) -> Vec<Event> {
        std::mem::take(&mut locked(&self.inbox.events))
    }

    /// Says `text` to the model, with `images`, which starts a turn.
    /// Does not wait for the pictures to be written out: that is done on
    /// the provider's own thread.
    pub fn send(&self, text: &str, images: &[Image]) {
        match &self.backend {
            Backend::Claude(process) => process.send(text, images),
            Backend::Codex(process) => process.send(text, images),
            Backend::Ollama(chat) => chat.send(text, images),
            // What is asked is planned: pictures are not handed on.
            Backend::Run(run) => run.send(text),
        }
    }

    /// Runs the plan the orchestrator made ([`Event::Planned`]), each task
    /// on the model chosen for it in `chosen` (by the task's id), or as
    /// the setup says. With `review` the work put together is read by a
    /// reviewer before it is offered; without, no reviewer is hired and no
    /// Review block is said. Nothing for another provider.
    pub fn run(
        &self,
        chosen: std::collections::HashMap<String, crate::orchestration::Pick>,
        review: bool,
    ) {
        if let Backend::Run(run) = &self.backend {
            run.run(chosen, review);
        }
    }

    /// The orchestrator hands work out by `settings` from now on: the
    /// setup and the models as they are when a plan is asked for or run,
    /// not as they were when the conversation began. Nothing for another
    /// provider.
    pub fn set_run_settings(&self, settings: crate::orchestration::run::Settings) {
        if let Backend::Run(run) = &self.backend {
            run.set_settings(settings);
        }
    }

    /// Lets go of what a run left (its copies of the folder). Nothing for
    /// another provider.
    pub fn discard(&self) {
        if let Backend::Run(run) = &self.backend {
            run.discard();
        }
    }

    /// Stops the work of the agent `id` alone, a worker of the
    /// orchestrator's: a task stopped is not tried again, what needs it
    /// is skipped and the rest goes on; stopping the planner or the
    /// integrator is Stop. Nothing for another provider, whose agents
    /// can't be stopped one by one.
    pub fn stop_agent(&self, id: &str) {
        if let Backend::Run(run) = &self.backend {
            run.stop_agent(id);
        }
    }

    /// Takes the work of the agent `id`, a worker of the orchestrator's,
    /// from the model it is on and gives it to the next of its route
    /// (the one last said with [`Event::AgentNext`]); nothing if there
    /// is none, or for another provider.
    pub fn give_to_next(&self, id: &str) {
        if let Backend::Run(run) = &self.backend {
            run.give_to_next(id);
        }
    }

    /// Stops the turn under way. The conversation stays.
    pub fn stop(&self) {
        match &self.backend {
            Backend::Claude(process) => process.interrupt(),
            Backend::Codex(process) => process.interrupt(),
            Backend::Ollama(chat) => chat.stop(),
            Backend::Run(run) => run.stop(),
        }
    }

    /// Goes on with another of the provider's models.
    pub fn set_model(&self, id: &str) {
        match &self.backend {
            Backend::Claude(process) => process.set_model(id),
            Backend::Codex(process) => process.set_model(id),
            Backend::Ollama(chat) => chat.set_model(id),
            Backend::Run(run) => run.set_model(id),
        }
    }

    /// Goes on thinking as hard as `effort` says, or as the provider has
    /// it set. Nothing to a provider whose models take no such level.
    pub fn set_effort(&self, effort: Option<&str>) {
        match &self.backend {
            Backend::Claude(process) => process.set_effort(effort),
            Backend::Codex(process) => process.set_effort(effort),
            Backend::Ollama(_) | Backend::Run(_) => {}
        }
    }

    /// Asks which MCP servers the provider runs for the model, which it
    /// says as an [`Event::Servers`]. Nothing of a provider that runs
    /// none (Ollama). Codex says how they are doing in its thread, so it
    /// is asked of a session started with [`Options::servers`].
    pub fn ask_servers(&self) {
        match &self.backend {
            Backend::Claude(process) => process.ask_servers(),
            Backend::Codex(process) => process.ask_servers(),
            Backend::Ollama(_) | Backend::Run(_) => {}
        }
    }

    /// Has the provider turn its server `name` on or off, or reach it
    /// again, which it says as an [`Event::ServerChanged`] with the key
    /// given back here (answers come later, and not in order). Claude Code
    /// keeps a server turned off for the folder it runs in. Codex reaches
    /// all of its servers again, whichever is named, turns none off or
    /// on (it refuses), and signs in at once: where the user signs in is
    /// said as an [`Event::ServerSignIn`], and that they have, or why
    /// not, as the [`Event::ServerChanged`] of this key. Nothing of a
    /// provider that runs none (Ollama).
    pub fn change_server(&self, name: &str, change: servers::Change) -> String {
        match &self.backend {
            Backend::Claude(process) => process.change_server(name, change),
            Backend::Codex(process) => process.change_server(name, change),
            Backend::Ollama(_) | Backend::Run(_) => String::new(),
        }
    }

    /// Asks the provider how the user signs in to its server `name`,
    /// which it says as an [`Event::ServerSignIn`], and waits for them to
    /// have. Nothing of a provider that runs none (Ollama), nor of Codex,
    /// which is asked by [`Session::change_server`] alone.
    pub fn sign_in_to_server(&self, name: &str) {
        match &self.backend {
            Backend::Claude(process) => process.sign_in_to_server(name),
            Backend::Codex(_) | Backend::Ollama(_) | Backend::Run(_) => {}
        }
    }

    /// Tells a provider that does not work in a folder (and so is not
    /// started again when it changes) that the user works in `folder` now.
    pub fn set_folder(&self, folder: Option<&Path>) {
        match &self.backend {
            Backend::Claude(_) | Backend::Codex(_) | Backend::Run(_) => {}
            Backend::Ollama(chat) => chat.set_folder(folder),
        }
    }

    /// Tells such a provider the project's other folders as they are now
    /// ([`Options::also`]). Claude Code and Codex are told as they are
    /// started.
    pub fn set_also(&self, also: &[PathBuf]) {
        match &self.backend {
            Backend::Claude(_) | Backend::Codex(_) | Backend::Run(_) => {}
            Backend::Ollama(chat) => chat.set_also(also),
        }
    }

    /// Lets the tool of the request run, or refuses it.
    pub fn answer(&self, request: &str, allow: bool) {
        match &self.backend {
            Backend::Claude(process) => process.answer(request, allow),
            Backend::Codex(process) => process.answer(request, allow),
            Backend::Ollama(chat) => chat.answer(request, allow, true),
            Backend::Run(run) => run.answer(request, allow, false),
        }
    }

    /// Lets the tool of the request run because everything is allowed in
    /// the folder ([`Leave::allow_all`]): this use alone, so that nothing
    /// stays allowed once that is turned off.
    pub fn allow_by_all(&self, request: &str) {
        match &self.backend {
            Backend::Claude(process) => process.answer(request, true),
            Backend::Codex(process) => process.answer(request, true),
            Backend::Ollama(chat) => chat.answer(request, true, false),
            Backend::Run(run) => run.answer(request, true, true),
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.inbox.closed.store(true, Ordering::SeqCst);
    }
}

/// The longest answer of a tool that is kept to show, in bytes: the rest
/// is the model's alone to read.
const LONGEST_ANSWER: usize = 8_000;

/// `text`, cut to what is shown of a tool's answer.
pub(crate) fn shown_answer(text: &str) -> String {
    if text.len() <= LONGEST_ANSWER {
        return text.to_string();
    }
    let mut end = LONGEST_ANSWER;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}\n…", &text[..end])
}

/// A use of the tool `name` with `input`, as it is shown.
pub(crate) fn tool(id: &str, name: &str, input: &Value) -> Tool {
    let text = |field: &str| input.get(field).and_then(Value::as_str);
    // What it works on: the first of these that it was given.
    let (field, summary) = [
        "file_path",
        "command",
        "pattern",
        "path",
        "url",
        "query",
        "description",
        "prompt",
    ]
    .into_iter()
    .find_map(|field| Some((field, text(field)?)))
    .unwrap_or(("", ""));
    let is_path = matches!(field, "file_path" | "path");
    let summary = match summary.split_once(['\r', '\n']) {
        Some((first, _)) => format!("{first}…"),
        None => summary.to_string(),
    };
    // A use is allowed by what is shown of it, so only an input whose
    // every field is shown gets a form of its own; any other is shown
    // whole.
    let only = |fields: &[&str]| {
        input
            .as_object()
            .is_some_and(|given| given.keys().all(|key| fields.contains(&key.as_str())))
    };
    let marked = |mark: char, text: &str| -> String {
        text.lines()
            .map(|line| format!("{mark} {line}\n"))
            .collect()
    };
    let (detail, is_diff) = match name {
        "Bash" if only(&["command", "description"]) && text("command").is_some() => {
            (text("command").unwrap_or("").to_string(), false)
        }
        "Write" | "Create" if only(&["file_path", "content"]) && text("content").is_some() => {
            (text("content").unwrap_or("").to_string(), false)
        }
        "Edit" if only(&["file_path", "old_string", "new_string"]) => {
            let old = marked('-', text("old_string").unwrap_or(""));
            let new = marked('+', text("new_string").unwrap_or(""));
            (format!("{old}{new}").trim_end().to_string(), true)
        }
        _ => (
            serde_json::to_string_pretty(input).unwrap_or_default(),
            false,
        ),
    };
    Tool {
        id: id.to_string(),
        name: name.to_string(),
        summary,
        is_path,
        detail,
        is_diff,
    }
}

/// How long a turn has been under way, or took, as it is shown beside
/// it: `12s`, `1m 05s`, `1h 02m`. Seconds under an hour, never after.
pub fn took(seconds: u64) -> String {
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}h {minutes:02}m")
    } else if minutes > 0 {
        format!("{minutes}m {seconds:02}s")
    } else {
        format!("{seconds}s")
    }
}

/// The most of what was said before that `with_earlier` carries, in
/// bytes: the oldest turns are left out past it.
pub const EARLIER_MOST: usize = 60_000;

/// `text` with what was said before it in the conversation (`earlier`:
/// whether the user said it, and what) written over it, for a model that
/// was not there: a conversation switched to another provider, or the
/// orchestrator's planner, which starts afresh for each plan. With
/// nothing earlier, `text` as it is. Of what was said, the newest turns
/// up to `EARLIER_MOST` bytes; one turn longer than that keeps its end.
pub fn with_earlier(earlier: &[(bool, String)], text: &str) -> String {
    if earlier.is_empty() {
        return text.to_string();
    }
    let (kept, left_out) = kept_turns(earlier);
    format!(
        "This conversation went on before you were brought into it. What was said in it{}:\n\n<earlier>\n{}\n</earlier>\n\nGo on from it. The new message:\n\n{}",
        if left_out {
            " (its oldest turns left out)"
        } else {
            ""
        },
        kept,
        text
    )
}

/// What was said (`earlier`: whether the user said it, and what), a turn
/// each as `**User:**` or `**Assistant:**` over its words, as
/// `with_earlier` writes it: the newest turns up to `EARLIER_MOST` bytes,
/// and a line saying so first where older ones were left out.
pub fn transcript(earlier: &[(bool, String)]) -> String {
    let (kept, left_out) = kept_turns(earlier);
    if left_out {
        format!("(The oldest turns are left out.)\n\n{kept}")
    } else {
        kept
    }
}

/// The newest turns of `earlier` up to `EARLIER_MOST` bytes, written and
/// joined, and whether any were left out. One turn longer than that keeps
/// its end.
fn kept_turns(earlier: &[(bool, String)]) -> (String, bool) {
    let turn = |(mine, said): &(bool, String)| {
        format!(
            "**{}:**\n{}",
            if *mine { "User" } else { "Assistant" },
            said.trim()
        )
    };
    let mut kept: Vec<String> = Vec::new();
    let mut size = 0;
    for said in earlier.iter().rev() {
        let turn = turn(said);
        if size + turn.len() > EARLIER_MOST {
            if kept.is_empty() {
                // The newest turn alone is too long: its end is kept.
                let mut from = turn.len() - EARLIER_MOST;
                while !turn.is_char_boundary(from) {
                    from += 1;
                }
                kept.push(format!("…{}", &turn[from..]));
            }
            break;
        }
        size += turn.len() + 2;
        kept.push(turn);
    }
    let left_out = kept.len() < earlier.len();
    kept.reverse();
    (kept.join("\n\n"), left_out)
}

/// A count of tokens as it is shown beside an agent: `950`, `12.3k`,
/// `1.2M`.
pub fn tokens(count: u64) -> String {
    match count {
        0..1_000 => count.to_string(),
        1_000..999_950 => format!("{:.1}k", count as f64 / 1_000.),
        _ => format!("{:.1}M", count as f64 / 1_000_000.),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn tokens_are_counted_shortly() {
        assert_eq!(tokens(0), "0");
        assert_eq!(tokens(950), "950");
        assert_eq!(tokens(1_000), "1.0k");
        assert_eq!(tokens(52_393), "52.4k");
        assert_eq!(tokens(999_949), "999.9k");
        assert_eq!(tokens(999_950), "1.0M");
        assert_eq!(tokens(1_234_567), "1.2M");
    }

    #[test]
    fn what_was_said_before_is_written_over_the_message() {
        assert_eq!(with_earlier(&[], "Fix it."), "Fix it.");
        let earlier = [
            (true, "Review it.".to_string()),
            (false, " Two problems. \n".to_string()),
        ];
        let text = with_earlier(&earlier, "Fix the first.");
        assert!(
            text.contains(
                "<earlier>\n**User:**\nReview it.\n\n**Assistant:**\nTwo problems.\n</earlier>"
            ),
            "{text}"
        );
        assert!(
            text.ends_with("The new message:\n\nFix the first."),
            "{text}"
        );
        assert!(!text.contains("left out"), "{text}");
    }

    #[test]
    fn a_transcript_is_the_turns_as_with_earlier_writes_them() {
        let earlier = [
            (true, "Review it.".to_string()),
            (false, " Two problems. \n".to_string()),
        ];
        assert_eq!(
            transcript(&earlier),
            "**User:**\nReview it.\n\n**Assistant:**\nTwo problems."
        );
        let long = "é".repeat(EARLIER_MOST / 5);
        let many: Vec<(bool, String)> = (0..3).map(|n| (true, format!("{n}{long}"))).collect();
        let text = transcript(&many);
        assert!(
            text.starts_with("(The oldest turns are left out.)"),
            "{text}"
        );
        assert!(!text.contains("\n0é") && text.contains("\n2é"));
    }

    #[test]
    fn the_oldest_turns_are_left_out_past_the_most() {
        let long = "é".repeat(EARLIER_MOST / 4);
        let earlier: Vec<(bool, String)> =
            (0..4).map(|n| (n % 2 == 0, format!("{n}{long}"))).collect();
        let text = with_earlier(&earlier, "Go on.");
        assert!(text.contains("(its oldest turns left out)"), "{text}");
        assert!(!text.contains("\n0é"));
        assert!(text.contains("\n3é"));
        // One turn longer than the most keeps its end, on a letter.
        let one = [(false, format!("start{}end", "é".repeat(EARLIER_MOST)))];
        let text = with_earlier(&one, "Go on.");
        assert!(text.contains("end\n</earlier>"));
        assert!(!text.contains("start"));
        assert!(text.len() < EARLIER_MOST + 500);
    }

    #[test]
    fn how_long_a_turn_took_is_said_shortly() {
        assert_eq!(took(0), "0s");
        assert_eq!(took(9), "9s");
        assert_eq!(took(59), "59s");
        assert_eq!(took(60), "1m 00s");
        assert_eq!(took(65), "1m 05s");
        assert_eq!(took(3599), "59m 59s");
        assert_eq!(took(3600), "1h 00m");
        assert_eq!(took(3720 + 59), "1h 02m");
        assert_eq!(took(100 * 3600 + 7 * 60), "100h 07m");
    }

    #[test]
    fn a_tool_is_shown_by_what_it_works_on() {
        let bash = tool(
            "1",
            "Bash",
            &json!({"command": "cargo test\ncargo fmt", "description": "Run the tests"}),
        );
        assert_eq!(bash.summary, "cargo test…");
        assert!(!bash.is_path);
        assert_eq!(bash.detail, "cargo test\ncargo fmt");
        assert!(!bash.is_diff);

        let edit = tool(
            "2",
            "Edit",
            &json!({"file_path": "/a/b.rs", "old_string": "one\ntwo", "new_string": "three"}),
        );
        assert_eq!(edit.summary, "/a/b.rs");
        assert!(edit.is_path);
        assert_eq!(edit.detail, "- one\n- two\n+ three");
        assert!(edit.is_diff);

        let write = tool(
            "3",
            "Write",
            &json!({"file_path": "x.txt", "content": "hello\n"}),
        );
        assert_eq!(
            (write.summary.as_str(), write.detail.as_str()),
            ("x.txt", "hello\n")
        );
    }

    #[test]
    fn a_tool_with_more_than_is_shown_is_shown_whole() {
        // What is run in the background is something to know before
        // allowing it.
        let bash = tool(
            "1",
            "Bash",
            &json!({"command": "rm -rf x", "run_in_background": true}),
        );
        assert!(bash.detail.contains("run_in_background"), "{}", bash.detail);
        let other = tool("2", "Mystery", &json!({"depth": 3}));
        assert_eq!(other.summary, "");
        assert!(other.detail.contains("\"depth\": 3"));
    }

    #[test]
    fn a_long_answer_is_cut_between_characters() {
        assert_eq!(shown_answer("short"), "short");
        let long = "é".repeat(LONGEST_ANSWER);
        let shown = shown_answer(&long);
        assert!(shown.ends_with("\n…"));
        assert!(shown.len() <= LONGEST_ANSWER + 5);
    }

    #[test]
    fn a_picture_is_given_as_base64() {
        let image = Image {
            media_type: "image/png".to_string(),
            bytes: Arc::from(&b"\x89PNG\r\n\x1a\n\xff"[..]),
        };
        assert_eq!(image.base64(), "iVBORw0KGgr/");
        assert_eq!(format!("{image:?}"), "Image(image/png, 9 bytes)");
    }

    #[test]
    fn allowing_all_covers_all_but_secrets_in_its_folder_alone() {
        let leave = Leave::default();
        let (here, there) = (Path::new("/work"), Path::new("/other"));
        assert!(!leave.covers(here, Asks::Once));
        leave.allow_all(here);
        // Shared by whoever was given it.
        let shared = leave.clone();
        for asks in [Asks::Once, Asks::Folder] {
            assert!(shared.covers(here, asks));
            assert!(!shared.covers(there, asks));
        }
        // What may hold secrets is asked about each time all the same.
        assert!(!shared.covers(here, Asks::Secret));
        // Allowing everything gives no tool in particular.
        assert!(!shared.has(here, "Read"));

        // Turned off, it asks again; what a tool was given stays.
        leave.give(here, "Read");
        leave.stop_allowing_all(here);
        assert!(!shared.covers(here, Asks::Once));
        assert!(shared.has(here, "Read"));

        // Forgetting forgets both.
        leave.allow_all(here);
        leave.forget();
        assert!(!shared.allows_all(here));
        assert!(!shared.has(here, "Read"));
    }

    #[test]
    fn a_session_that_is_dropped_says_nothing_more() {
        let inbox = Inbox {
            events: Mutex::new(Vec::new()),
            wake: Box::new(|| {}),
            closed: AtomicBool::new(false),
        };
        inbox.push(Event::TurnEnded { failure: None });
        inbox.closed.store(true, Ordering::SeqCst);
        inbox.push(Event::TurnEnded { failure: None });
        assert_eq!(locked(&inbox.events).len(), 1);
    }
}
