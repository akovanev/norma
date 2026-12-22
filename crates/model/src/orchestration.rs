//! How the orchestrator hands out work: for each kind of work (planning,
//! the tasks of a plan by how hard they are, putting the changes
//! together) the model that does it by default, and the one that takes it
//! when that one can't; how many tasks of each provider may run at
//! once; how many minutes a model of Ollama's is given for one piece
//! of work, and how many tokens at once. The user sets it in the sheet ORCHESTRATION opens. Knows nothing
//! about the UI.
//!
//! What is not set is as Norma starts it ([`Slot::Start`]), worked out
//! from the models offered when it is asked ([`Setup::resolve`]), so a
//! setup that was never touched follows what the providers offer.
//!
//! Kept in the app's own folder beside the settings, as JSON:
//!
//! ```json
//! {
//!   "work": {
//!     "simple": {
//!       "default": { "provider": "ollama", "id": "qwen3.6:latest", "name": "qwen3.6" },
//!       "fallback": null
//!     }
//!   },
//!   "at_once": { "claude": 3, "ollama": 1 },
//!   "ollama_minutes": 20,
//!   "ollama_context": 64,
//!   "claude_agents": true,
//!   "agent_models": {
//!     "simple": { "provider": "claude", "id": "sonnet", "name": "Sonnet 5.5", "effort": "high" }
//!   }
//! }
//! ```
//!
//! A place that is missing is as Norma starts it, and `null` is none; a
//! model's `"effort"` is there only when one was chosen. A
//! file that is missing, or that can't be understood, is the setup as
//! Norma starts it; a part of it that can't be understood is passed over,
//! and the rest is kept.

pub mod integrate;
pub mod plan;
pub mod room;
pub mod route;
pub mod run;
pub mod schedule;
pub mod verify;

use std::{
    fs, io,
    path::PathBuf,
    sync::{Mutex, PoisonError},
    time::Duration,
};

use serde_json::{Map, Value, json};

use crate::{
    agent::{Model, Provider},
    file_ops, settings,
};

/// A kind of work the orchestrator hands out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Work {
    /// Splits what the user asked for into tasks.
    Planner,
    /// A task the planner said is simple.
    Simple,
    /// A task that only reads, to find something out.
    Look,
    /// A task of medium difficulty.
    Medium,
    /// A hard task.
    Hard,
    /// Puts the tasks' changes together and settles what collided.
    Integrator,
    /// Reviews the combined changes before they are offered.
    Review,
}

impl Work {
    /// In the order they are listed.
    pub const ALL: [Work; 7] = [
        Work::Planner,
        Work::Simple,
        Work::Look,
        Work::Medium,
        Work::Hard,
        Work::Integrator,
        Work::Review,
    ];

    /// What names it in the file.
    pub fn key(self) -> &'static str {
        match self {
            Work::Planner => "planner",
            Work::Simple => "simple",
            Work::Look => "look",
            Work::Medium => "medium",
            Work::Hard => "hard",
            Work::Integrator => "integrator",
            Work::Review => "review",
        }
    }

    /// What it is called in the sheet.
    pub fn name(self) -> &'static str {
        match self {
            Work::Planner => "Planner",
            Work::Simple => "Simple tasks",
            Work::Look => "Looking only",
            Work::Medium => "Medium tasks",
            Work::Hard => "Hard tasks",
            Work::Integrator => "Integrator",
            Work::Review => "Review",
        }
    }

    /// A few words on what it is.
    pub fn note(self) -> &'static str {
        match self {
            Work::Planner => "Splits the request into tasks",
            Work::Simple => "Small, plain changes",
            Work::Look => "Reads the code, changes nothing",
            Work::Medium => "Changes that need some thought",
            Work::Hard => "Design, and the tricky parts",
            Work::Integrator => "Puts the changes together",
            Work::Review => "Reviews the combined changes before Apply",
        }
    }
}

/// Which of a kind of work's two models.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Which {
    /// The one that does the work.
    Default,
    /// The one that takes it when the default can't be asked or failed.
    Fallback,
}

impl Which {
    pub const BOTH: [Which; 2] = [Which::Default, Which::Fallback];

    fn key(self) -> &'static str {
        match self {
            Which::Default => "default",
            Which::Fallback => "fallback",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Which::Default => "Default",
            Which::Fallback => "Fallback",
        }
    }
}

/// A model chosen: whose it is, what its provider is asked for it by,
/// what it was called when it was chosen, to show while its provider
/// is not there to say, and how hard it is to think (one of the levels
/// the model listed, [`Model::efforts`]; none is as its provider has it).
///
/// Two picks are equal only with the same effort; whether they are the
/// same model is [`Pick::same_model`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pick {
    pub provider: Provider,
    pub id: String,
    pub name: String,
    pub effort: Option<String>,
}

impl Pick {
    /// `model`, thinking as its provider has it.
    pub fn of(model: &Model) -> Self {
        Self {
            provider: model.provider,
            id: model.id.clone(),
            name: model.name.clone(),
            effort: None,
        }
    }

    /// Whether it is `model`, whatever the effort.
    pub fn is(&self, model: &Model) -> bool {
        self.provider == model.provider && self.id == model.id
    }

    /// Whether the two are the same model, whatever the effort.
    pub fn same_model(&self, other: &Pick) -> bool {
        self.provider == other.provider && self.id == other.id
    }

    /// The same model thinking as hard as `effort` says.
    pub fn with_effort(mut self, effort: Option<String>) -> Self {
        self.effort = effort;
        self
    }

    /// Its name, with the effort after it where one is set: `Opus 5.5 ·
    /// high`.
    pub fn label(&self) -> String {
        match &self.effort {
            Some(effort) => format!("{} · {effort}", self.name),
            None => self.name.clone(),
        }
    }

    fn to_json(&self) -> Value {
        let mut kept = json!({
            "provider": match self.provider {
                Provider::Claude => "claude",
                Provider::Ollama => "ollama",
                Provider::Orchestrator => "orchestrator",
                Provider::Codex => "codex",
            },
            "id": self.id,
            "name": self.name,
        });
        if let Some(effort) = &self.effort {
            kept["effort"] = json!(effort);
        }
        kept
    }

    fn from_json(value: &Value) -> Option<Self> {
        let provider = match value.get("provider")?.as_str()? {
            "claude" => Provider::Claude,
            "ollama" => Provider::Ollama,
            "codex" => Provider::Codex,
            _ => return None,
        };
        let id = value.get("id")?.as_str()?.trim();
        if id.is_empty() {
            return None;
        }
        let name = value
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .unwrap_or(id);
        let effort = value
            .get("effort")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|effort| !effort.is_empty())
            .map(str::to_string);
        Some(Self {
            provider,
            id: id.to_string(),
            name: name.to_string(),
            effort,
        })
    }
}

/// What a place holds.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Slot {
    /// As it starts: for a place of a run, no model; for a subagent,
    /// the chat's model.
    #[default]
    Start,
    /// A subagent not given (a place of a run holds none as `Start`).
    Nothing,
    /// The model the user chose.
    Model(Pick),
}

impl Slot {
    /// Whether the two hold the same choice, whatever the effort of a
    /// model: for the tick of a menu of models.
    pub fn same_choice(&self, other: &Slot) -> bool {
        match (self, other) {
            (Slot::Model(one), Slot::Model(other)) => one.same_model(other),
            (one, other) => one == other,
        }
    }
}

/// A role Codex is given as a conversation of its is started: for which
/// kind of work, the model (none: the conversation's), and how hard it
/// is to think (none: as Codex has it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodexRole {
    pub work: Work,
    pub model: Option<String>,
    pub effort: Option<String>,
}

/// The fewest and the most tasks of one provider that may run at once.
pub const FEWEST_AT_ONCE: u32 = 1;
pub const MOST_AT_ONCE: u32 = 8;

/// How many tasks of `provider` may run at once, as Norma starts it: one
/// for Ollama, whose model answers one at a time unless its server is set
/// otherwise, and three for Claude Code.
pub fn starting_at_once(provider: Provider) -> u32 {
    match provider {
        Provider::Claude => 3,
        // Codex is given tasks where the user chose one of its models,
        // or where Norma starts with it (Claude Code not set up); one at
        // a time, as each asks leave as the user's own settings say. The
        // orchestrator has no models.
        Provider::Ollama | Provider::Orchestrator | Provider::Codex => 1,
    }
}

/// The least and the most minutes a model of Ollama's may be given for one
/// piece of work, the minutes it is given as Norma starts it, and how many
/// a − or a + takes or adds.
pub const FEWEST_MINUTES: u32 = 5;
pub const MOST_MINUTES: u32 = 240;
pub const STARTING_MINUTES: u32 = 20;
pub const MINUTES_STEP: u32 = 5;

/// What a model of Ollama's may be given at once, in thousands of tokens
/// (of 1,024): the sizes a − or a + goes through. Under the first is
/// "as Ollama has it", which is how Norma starts.
pub const CONTEXTS: [u32; 8] = [8, 16, 32, 64, 128, 256, 512, 1024];

/// The size a + goes to from `context` (none: as Ollama has it), or the
/// same when there is none larger.
pub fn context_above(context: Option<u32>) -> Option<u32> {
    match context {
        None => CONTEXTS.first().copied(),
        Some(now) => CONTEXTS
            .iter()
            .copied()
            .find(|size| *size > now)
            .or(context),
    }
}

/// The size a − goes to from `context`: under the smallest, as Ollama
/// has it.
pub fn context_below(context: Option<u32>) -> Option<u32> {
    let now = context?;
    CONTEXTS.iter().copied().rfind(|size| *size < now)
}

/// What the models of a provider are known to be, for working out what a
/// place holds.
#[derive(Debug, Clone, Copy)]
pub enum Offered<'a> {
    /// Not known: not asked yet, or being asked.
    Unknown,
    /// The provider can't be asked now: asking it failed, or it may not
    /// be asked here. Norma's starting places go on naming its models
    /// as before (a Claude Code that failed to answer may answer later).
    Absent,
    /// The provider was looked for and is not set up on this machine
    /// (`agent::presence`): Norma's starting places pass it over for one
    /// that is there, and a model of it is not there to be asked.
    Missing,
    Known(&'a [Model]),
}

/// The setup: a default and a fallback for each kind of work, how many
/// tasks of each provider may run at once, and how long a model of
/// Ollama's is given for one piece of work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Setup {
    /// By [`Work::ALL`], then [`Which::BOTH`].
    slots: [[Slot; 2]; Work::ALL.len()],
    claude_at_once: u32,
    ollama_at_once: u32,
    codex_at_once: u32,
    /// In seconds, so that a test need not wait a minute; set and kept
    /// in minutes.
    ollama_seconds: u64,
    /// One of [`CONTEXTS`]; as Ollama has it without.
    ollama_context: Option<u32>,
    /// Whether a conversation of Claude Code's is given Norma's
    /// subagents (`claude_agents`): off as Norma starts.
    claude_agents: bool,
    codex_agents: bool,
    codex_agent_slots: [Slot; AGENT_KINDS.len()],
    /// The model of each of those, by [`AGENT_KINDS`]: their own, apart
    /// from the places of a run; a model of Claude Code's only.
    agent_slots: [Slot; AGENT_KINDS.len()],
}

/// The kinds of work Norma gives Claude Code a subagent for: the tasks of
/// a plan and independent review. The conversation's own model plans and puts the work together.
pub const AGENT_KINDS: [Work; 5] = [
    Work::Simple,
    Work::Look,
    Work::Medium,
    Work::Hard,
    Work::Review,
];

fn agent_index(work: Work) -> Option<usize> {
    AGENT_KINDS.iter().position(|it| *it == work)
}

impl Default for Setup {
    fn default() -> Self {
        Self {
            slots: Default::default(),
            claude_at_once: starting_at_once(Provider::Claude),
            ollama_at_once: starting_at_once(Provider::Ollama),
            codex_at_once: starting_at_once(Provider::Codex),
            ollama_seconds: u64::from(STARTING_MINUTES) * 60,
            ollama_context: None,
            claude_agents: false,
            codex_agents: false,
            codex_agent_slots: Default::default(),
            agent_slots: Default::default(),
        }
    }
}

fn index(work: Work) -> usize {
    Work::ALL.iter().position(|it| *it == work).unwrap_or(0)
}

fn side(which: Which) -> usize {
    match which {
        Which::Default => 0,
        Which::Fallback => 1,
    }
}

impl Setup {
    /// What the place holds, as it was set: none ([`Slot::Start`]) until
    /// a model is chosen.
    pub fn slot(&self, work: Work, which: Which) -> &Slot {
        &self.slots[index(work)][side(which)]
    }

    /// Puts `slot` in the place. A place holds a model or none: none is
    /// kept one way, as it starts.
    pub fn set(&mut self, work: Work, which: Which, slot: Slot) {
        self.slots[index(work)][side(which)] = match slot {
            Slot::Nothing => Slot::Start,
            slot => slot,
        };
    }

    /// How many tasks of `provider` may run at once.
    pub fn at_once(&self, provider: Provider) -> u32 {
        match provider {
            Provider::Claude => self.claude_at_once,
            Provider::Ollama => self.ollama_at_once,
            Provider::Codex => self.codex_at_once,
            Provider::Orchestrator => 1,
        }
    }

    /// Lets `count` tasks of `provider` run at once, kept between
    /// [`FEWEST_AT_ONCE`] and [`MOST_AT_ONCE`].
    pub fn set_at_once(&mut self, provider: Provider, count: u32) {
        let count = count.clamp(FEWEST_AT_ONCE, MOST_AT_ONCE);
        match provider {
            Provider::Claude => self.claude_at_once = count,
            Provider::Ollama => self.ollama_at_once = count,
            Provider::Codex => self.codex_at_once = count,
            Provider::Orchestrator => {}
        }
    }

    /// How many minutes a model of Ollama's is given for one piece of
    /// work (a plan, a task, putting the work together) before it is
    /// taken to have failed: a model too large for the machine goes on
    /// for hours.
    pub fn ollama_minutes(&self) -> u32 {
        (self.ollama_seconds / 60).min(u64::from(MOST_MINUTES)) as u32
    }

    /// Gives a model of Ollama's `minutes` for one piece of work, kept
    /// between [`FEWEST_MINUTES`] and [`MOST_MINUTES`].
    pub fn set_ollama_minutes(&mut self, minutes: u32) {
        self.ollama_seconds = u64::from(minutes.clamp(FEWEST_MINUTES, MOST_MINUTES)) * 60;
    }

    /// The same as a time.
    pub fn ollama_limit(&self) -> Duration {
        Duration::from_secs(self.ollama_seconds)
    }

    /// How much a model of Ollama's is given at once for a piece of
    /// work, in thousands of tokens, one of [`CONTEXTS`]; none is as
    /// Ollama has it set. More takes more memory: Ollama's own choice
    /// goes by what the machine has.
    pub fn ollama_context(&self) -> Option<u32> {
        self.ollama_context
    }

    /// Gives a model of Ollama's `context` thousand tokens at once: the
    /// largest of [`CONTEXTS`] that is no more, and as Ollama has it for
    /// none or for less than the smallest.
    pub fn set_ollama_context(&mut self, context: Option<u32>) {
        self.ollama_context =
            context.and_then(|asked| CONTEXTS.iter().copied().rfind(|size| *size <= asked));
    }

    /// The same in tokens, as Ollama is told it (`num_ctx`).
    pub fn ollama_tokens(&self) -> Option<u32> {
        self.ollama_context.map(|thousands| thousands * 1024)
    }

    /// Whether a conversation of Claude Code's is given a subagent for
    /// each kind of task, on the model this setup has for it
    /// (`claude_agents::norma_agents`), as it is started.
    pub fn claude_agents(&self) -> bool {
        self.claude_agents
    }

    pub fn set_claude_agents(&mut self, on: bool) {
        self.claude_agents = on;
    }

    pub fn codex_agents(&self) -> bool {
        self.codex_agents
    }

    pub fn set_codex_agents(&mut self, on: bool) {
        self.codex_agents = on;
    }

    /// Codex inherits the conversation model unless explicitly pinned.
    pub fn codex_agent_slot(&self, work: Work) -> &Slot {
        agent_index(work).map_or(&Slot::Nothing, |at| &self.codex_agent_slots[at])
    }

    pub fn set_codex_agent_slot(&mut self, work: Work, slot: Slot) {
        if let Some(at) = agent_index(work) {
            self.codex_agent_slots[at] = match slot {
                Slot::Model(pick) if pick.provider != Provider::Codex => Slot::Start,
                slot => slot,
            };
        }
    }

    /// Only enabled roles are passed to an interactive Codex process.
    pub fn codex_roles(&self) -> Vec<CodexRole> {
        AGENT_KINDS
            .into_iter()
            .filter(|_| self.codex_agents)
            .filter_map(|work| match self.codex_agent_slot(work) {
                Slot::Nothing => None,
                Slot::Start => Some(CodexRole {
                    work,
                    model: None,
                    effort: None,
                }),
                Slot::Model(pick) => Some(CodexRole {
                    work,
                    model: Some(pick.id.clone()),
                    effort: pick.effort.clone(),
                }),
            })
            .collect()
    }

    /// What the subagent of `work` is set to run on (none for a kind
    /// that has no subagent): inherit the chat model, omit, or pin a model.
    pub fn agent_slot(&self, work: Work) -> &Slot {
        const NONE: &Slot = &Slot::Nothing;
        agent_index(work).map_or(NONE, |at| &self.agent_slots[at])
    }

    /// Sets what the subagent of `work` runs on. Only a model of Claude
    /// Code's can be pinned; another is taken as inheritance.
    pub fn set_agent_slot(&mut self, work: Work, slot: Slot) {
        let Some(at) = agent_index(work) else {
            return;
        };
        self.agent_slots[at] = match slot {
            Slot::Model(pick) if pick.provider != Provider::Claude => Slot::Start,
            slot => slot,
        };
    }

    /// The model to pass to Claude Code for the subagent of `work`,
    /// including its `inherit` value, or none when it is not given.
    pub fn resolve_agent(&self, work: Work, claude: Offered) -> Option<Pick> {
        match self.agent_slot(work) {
            Slot::Nothing => None,
            Slot::Model(pick) => Some(pick.clone()),
            Slot::Start if matches!(claude, Offered::Missing) => None,
            Slot::Start => Some(Pick {
                provider: Provider::Claude,
                id: "inherit".into(),
                name: "Inherit chat model".into(),
                effort: None,
            }),
        }
    }

    /// For the tests of a run, which can't wait minutes.
    #[cfg(test)]
    pub(crate) fn set_ollama_seconds(&mut self, seconds: u64) {
        self.ollama_seconds = seconds;
    }

    /// Whether everything is as Norma starts it.
    pub fn is_as_started(&self) -> bool {
        *self == Setup::default()
    }

    /// The model the place comes to: the one chosen, or none. Every
    /// place starts with none.
    pub fn resolve(&self, work: Work, which: Which) -> Option<Pick> {
        match self.slot(work, which) {
            Slot::Start | Slot::Nothing => None,
            Slot::Model(pick) => Some(pick.clone()),
        }
    }

    /// The setup as JSON, as it is kept.
    pub fn to_json(&self) -> Value {
        let mut work = Map::new();
        for kind in Work::ALL {
            let mut place = Map::new();
            for which in Which::BOTH {
                if let Slot::Model(pick) = self.slot(kind, which) {
                    place.insert(which.key().to_string(), pick.to_json());
                }
            }
            if !place.is_empty() {
                work.insert(kind.key().to_string(), Value::Object(place));
            }
        }
        let mut kept = json!({
            "work": work,
            "at_once": {
                "claude": self.claude_at_once,
                "ollama": self.ollama_at_once,
                "codex": self.codex_at_once,
            },
            "ollama_minutes": self.ollama_minutes(),
        });
        if let Some(context) = self.ollama_context {
            kept["ollama_context"] = json!(context);
        }
        if self.claude_agents {
            kept["claude_agents"] = json!(true);
        }
        if self.codex_agents {
            kept["codex_agents"] = json!(true);
        }
        for (key, slots) in [
            ("agent_models", &self.agent_slots),
            ("codex_agent_models", &self.codex_agent_slots),
        ] {
            let mut agents = Map::new();
            for (kind, slot) in AGENT_KINDS.into_iter().zip(slots) {
                let value = match slot {
                    Slot::Start => continue,
                    Slot::Nothing => Value::Null,
                    Slot::Model(pick) => pick.to_json(),
                };
                agents.insert(kind.key().to_string(), value);
            }
            if !agents.is_empty() {
                kept[key] = Value::Object(agents);
            }
        }
        kept
    }

    /// The setup in `value`, as it is kept: what can't be understood is
    /// as Norma starts it.
    pub fn from_json(value: &Value) -> Self {
        let mut setup = Setup::default();
        if let Some(work) = value.get("work").and_then(Value::as_object) {
            for kind in Work::ALL {
                let Some(place) = work.get(kind.key()).and_then(Value::as_object) else {
                    continue;
                };
                for which in Which::BOTH {
                    let slot = match place.get(which.key()) {
                        None => Slot::Start,
                        Some(Value::Null) => Slot::Nothing,
                        Some(pick) => Pick::from_json(pick).map_or(Slot::Start, Slot::Model),
                    };
                    setup.set(kind, which, slot);
                }
            }
        }
        if let Some(at_once) = value.get("at_once") {
            for provider in [Provider::Claude, Provider::Ollama, Provider::Codex] {
                let key = match provider {
                    Provider::Claude => "claude",
                    Provider::Ollama => "ollama",
                    Provider::Codex => "codex",
                    Provider::Orchestrator => continue,
                };
                if let Some(count) = at_once.get(key).and_then(Value::as_u64) {
                    setup.set_at_once(provider, count.min(u64::from(u32::MAX)) as u32);
                }
            }
        }
        if let Some(minutes) = value.get("ollama_minutes").and_then(Value::as_u64) {
            setup.set_ollama_minutes(minutes.min(u64::from(u32::MAX)) as u32);
        }
        if let Some(context) = value.get("ollama_context").and_then(Value::as_u64) {
            setup.set_ollama_context(Some(context.min(u64::from(u32::MAX)) as u32));
        }
        if let Some(on) = value.get("claude_agents").and_then(Value::as_bool) {
            setup.set_claude_agents(on);
        }
        setup.codex_agents = value
            .get("codex_agents")
            .and_then(Value::as_bool)
            .unwrap_or_default();
        for (key, set) in [
            (
                "agent_models",
                Setup::set_agent_slot as fn(&mut Setup, Work, Slot),
            ),
            ("codex_agent_models", Setup::set_codex_agent_slot),
        ] {
            let Some(agents) = value.get(key).and_then(Value::as_object) else {
                continue;
            };
            for kind in AGENT_KINDS {
                let slot = match agents.get(kind.key()) {
                    None => Slot::Start,
                    Some(Value::Null) => Slot::Nothing,
                    Some(pick) => Pick::from_json(pick).map_or(Slot::Start, Slot::Model),
                };
                set(&mut setup, kind, slot);
            }
        }
        setup
    }
}

/// Whether `pick` is among what its provider offers now: `None` while
/// that is not known.
pub fn is_offered(pick: &Pick, claude: Offered, ollama: Offered, codex: Offered) -> Option<bool> {
    let offered = match pick.provider {
        Provider::Claude => claude,
        Provider::Ollama => ollama,
        Provider::Codex => codex,
        // It has no models.
        Provider::Orchestrator => Offered::Absent,
    };
    match offered {
        Offered::Unknown => None,
        Offered::Absent | Offered::Missing => Some(false),
        Offered::Known(models) => Some(models.iter().any(|model| pick.is(model))),
    }
}

/// Where the setup is kept on this system, if it says where such things
/// go: `orchestration.json` beside the settings file.
pub fn default_file() -> Option<PathBuf> {
    Some(
        settings::default_file()?
            .parent()?
            .join("orchestration.json"),
    )
}

/// The file the setup is kept in, and how new what was written there last
/// is.
///
/// Reading and writing block, so they are for a background thread; any
/// number may run at once, in any order.
#[derive(Debug)]
pub struct Store {
    file: PathBuf,
    /// The turn of the newest setup written, so that an older one that
    /// arrives late does not replace it.
    written: Mutex<u64>,
}

impl Store {
    pub fn new(file: PathBuf) -> Self {
        Self {
            file,
            written: Mutex::new(0),
        }
    }

    /// The setup that is kept; as Norma starts it if there is none to be
    /// had.
    pub fn load(&self) -> Setup {
        let json = {
            // Not while the file is being written.
            let _written = self.written.lock().unwrap_or_else(PoisonError::into_inner);
            fs::read_to_string(&self.file)
        };
        json.ok()
            .and_then(|json| serde_json::from_str::<Value>(&json).ok())
            .map(|value| Setup::from_json(&value))
            .unwrap_or_default()
    }

    /// Keeps `setup`. `turn` says how new it is: one with a lower turn
    /// than the last one written is dropped.
    pub fn save(&self, turn: u64, setup: &Setup) -> io::Result<()> {
        // Held while writing, so that two writes are one after the other.
        let mut written = self.written.lock().unwrap_or_else(PoisonError::into_inner);
        if *written > turn {
            return Ok(());
        }
        if let Some(folder) = self.file.parent() {
            fs::create_dir_all(folder)?;
        }
        let mut json = serde_json::to_string_pretty(&setup.to_json())?;
        json.push('\n');
        file_ops::write_file(&self.file, json.as_bytes())?;
        *written = turn;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(provider: Provider, id: &str, name: &str, more: bool) -> Model {
        Model {
            provider,
            id: id.to_string(),
            name: name.to_string(),
            note: String::new(),
            resolved: String::new(),
            more,
            efforts: Vec::new(),
        }
    }

    /// What the installed Claude Code 2.1 offered, cut down.
    fn claude_models() -> Vec<Model> {
        vec![
            model(Provider::Claude, "default", "Default (recommended)", false),
            model(Provider::Claude, "opus", "Opus 5.5", false),
            model(Provider::Claude, "fable", "Fable 5.2", false),
            model(Provider::Claude, "sonnet", "Sonnet 5.5", false),
            model(Provider::Claude, "haiku", "Haiku 5.5", false),
            model(Provider::Claude, "claude-opus-4-8", "Opus 4.8", true),
        ]
    }

    fn ollama_models() -> Vec<Model> {
        vec![
            model(Provider::Ollama, "qwen3.6:latest", "qwen3.6", false),
            model(Provider::Ollama, "llama3.2:3b", "llama3.2:3b", false),
        ]
    }

    fn names(setup: &Setup) -> Vec<String> {
        Work::ALL
            .iter()
            .map(|work| {
                let shown = |which| {
                    setup
                        .resolve(*work, which)
                        .map_or("none".to_string(), |pick| pick.name)
                };
                format!(
                    "{}: {} / {}",
                    work.key(),
                    shown(Which::Default),
                    shown(Which::Fallback)
                )
            })
            .collect()
    }

    fn temp_file(name: &str) -> PathBuf {
        let folder =
            std::env::temp_dir().join(format!("norma-orchestration-{name}-{}", std::process::id()));
        fs::remove_dir_all(&folder).ok();
        folder.join("nested/orchestration.json")
    }

    #[test]
    fn a_setup_never_touched_has_no_models() {
        let setup = Setup::default();
        assert!(setup.is_as_started());
        assert_eq!(
            names(&setup),
            [
                "planner: none / none",
                "simple: none / none",
                "look: none / none",
                "medium: none / none",
                "hard: none / none",
                "integrator: none / none",
                "review: none / none",
            ]
        );
        assert_eq!(setup.at_once(Provider::Claude), 3);
        assert_eq!(setup.at_once(Provider::Ollama), 1);
    }

    #[test]
    fn what_is_chosen_stands_and_none_is_as_it_started() {
        let claude = claude_models();
        let ollama = ollama_models();
        let mut setup = Setup::default();
        setup.set(
            Work::Hard,
            Which::Fallback,
            Slot::Model(Pick::of(&claude[2])),
        );
        setup.set(
            Work::Medium,
            Which::Default,
            Slot::Model(Pick::of(&ollama[1])),
        );
        assert!(!setup.is_as_started());
        let shown = names(&setup);
        assert_eq!(shown[0], "planner: none / none");
        assert_eq!(shown[3], "medium: llama3.2:3b / none");
        assert_eq!(shown[4], "hard: none / Fable 5.2");
        // None is kept one way, so a place set back is as it started.
        setup.set(Work::Hard, Which::Fallback, Slot::Nothing);
        setup.set(Work::Medium, Which::Default, Slot::Start);
        assert_eq!(setup.slot(Work::Hard, Which::Fallback), &Slot::Start);
        assert!(setup.is_as_started());
    }

    #[test]
    fn whether_a_model_is_there_is_told_by_its_provider() {
        let claude = claude_models();
        let ollama = ollama_models();
        let fable = Pick::of(&claude[2]);
        let gone = Pick {
            provider: Provider::Ollama,
            id: "gone:1b".to_string(),
            name: "gone".to_string(),
            effort: None,
        };
        assert_eq!(
            is_offered(
                &fable,
                Offered::Known(&claude),
                Offered::Unknown,
                Offered::Absent
            ),
            Some(true)
        );
        assert_eq!(
            is_offered(&fable, Offered::Unknown, Offered::Absent, Offered::Absent),
            None
        );
        assert_eq!(
            is_offered(
                &gone,
                Offered::Known(&claude),
                Offered::Known(&ollama),
                Offered::Absent
            ),
            Some(false)
        );
        assert_eq!(
            is_offered(
                &gone,
                Offered::Known(&claude),
                Offered::Absent,
                Offered::Absent
            ),
            Some(false)
        );
    }

    #[test]
    fn how_many_at_once_is_kept_within_bounds() {
        let mut setup = Setup::default();
        setup.set_at_once(Provider::Claude, 0);
        assert_eq!(setup.at_once(Provider::Claude), FEWEST_AT_ONCE);
        setup.set_at_once(Provider::Ollama, 99);
        assert_eq!(setup.at_once(Provider::Ollama), MOST_AT_ONCE);
        setup.set_at_once(Provider::Ollama, 2);
        assert_eq!(setup.at_once(Provider::Ollama), 2);
    }

    #[test]
    fn the_context_of_ollama_is_one_of_its_sizes_or_ollamas_own() {
        let mut setup = Setup::default();
        assert_eq!(setup.ollama_context(), None);
        assert_eq!(setup.ollama_tokens(), None);
        assert!(setup.to_json().get("ollama_context").is_none());
        // − and + go through the sizes, and stop at the ends.
        let mut sizes = Vec::new();
        let mut context = None;
        while context_above(context) != context {
            context = context_above(context);
            sizes.push(context.unwrap());
        }
        assert_eq!(sizes, CONTEXTS);
        while context.is_some() {
            assert_eq!(context_above(context_below(context)), context);
            context = context_below(context);
        }
        assert_eq!(context_below(None), None);
        // Whatever is asked for, a size there is.
        for (asked, kept) in [
            (0, None),
            (7, None),
            (8, Some(8)),
            (100, Some(64)),
            (1000, Some(512)),
        ] {
            setup.set_ollama_context(Some(asked));
            assert_eq!(setup.ollama_context(), kept);
        }
        setup.set_ollama_context(Some(u32::MAX));
        assert_eq!(setup.ollama_tokens(), Some(1024 * 1024));
        assert!(!setup.is_as_started());
        assert_eq!(setup.to_json()["ollama_context"], 1024);
        assert_eq!(Setup::from_json(&setup.to_json()), setup);
        setup.set_ollama_context(None);
        assert!(setup.is_as_started());
        let odd = json!({ "ollama_context": "large" });
        assert_eq!(Setup::from_json(&odd).ollama_context(), None);
    }

    #[test]
    fn the_minutes_of_ollama_are_kept_within_bounds() {
        let mut setup = Setup::default();
        assert_eq!(setup.ollama_minutes(), STARTING_MINUTES);
        assert_eq!(setup.ollama_limit(), Duration::from_secs(20 * 60));
        setup.set_ollama_minutes(0);
        assert_eq!(setup.ollama_minutes(), FEWEST_MINUTES);
        setup.set_ollama_minutes(100_000);
        assert_eq!(setup.ollama_minutes(), MOST_MINUTES);
        setup.set_ollama_minutes(45);
        assert_eq!(Setup::from_json(&setup.to_json()), setup);
        assert_eq!(setup.to_json()["ollama_minutes"], 45);
        assert!(!setup.is_as_started());
        // A file from before them, or one that says nonsense, reads 20.
        let old = json!({ "at_once": { "claude": 2 }, "ollama_minutes": "long" });
        assert_eq!(Setup::from_json(&old).ollama_minutes(), STARTING_MINUTES);
    }

    #[test]
    fn claude_codes_subagents_are_off_until_turned_on() {
        let mut setup = Setup::default();
        assert!(!setup.claude_agents());
        assert!(setup.to_json().get("claude_agents").is_none());
        setup.set_claude_agents(true);
        assert!(!setup.is_as_started());
        assert_eq!(setup.to_json()["claude_agents"], true);
        assert_eq!(Setup::from_json(&setup.to_json()), setup);
        // A file from before it, or one that says nonsense, reads off.
        let odd = json!({ "claude_agents": "yes" });
        assert!(!Setup::from_json(&odd).claude_agents());
    }

    #[test]
    fn claude_codes_subagents_have_models_of_their_own() {
        let claude = claude_models();
        let ollama = ollama_models();
        let mut setup = Setup::default();
        let names = |setup: &Setup| -> Vec<String> {
            AGENT_KINDS
                .iter()
                .map(|work| {
                    setup
                        .resolve_agent(*work, Offered::Known(&claude))
                        .map_or("none".to_string(), |pick| pick.name)
                })
                .collect()
        };
        assert_eq!(names(&setup), ["Inherit chat model"; 5]);
        // Apart from the places of a run: Ollama there changes nothing.
        setup.set(
            Work::Simple,
            Which::Default,
            Slot::Model(Pick::of(&ollama[0])),
        );
        assert_eq!(names(&setup)[0], "Inherit chat model");
        // A model, not given, and never one of Ollama's.
        setup.set_agent_slot(Work::Simple, Slot::Model(Pick::of(&claude[3])));
        setup.set_agent_slot(Work::Hard, Slot::Nothing);
        setup.set_agent_slot(Work::Look, Slot::Model(Pick::of(&ollama[0])));
        assert_eq!(
            names(&setup),
            [
                "Sonnet 5.5",
                "Inherit chat model",
                "Inherit chat model",
                "none",
                "Inherit chat model"
            ]
        );
        assert_eq!(*setup.agent_slot(Work::Look), Slot::Start);
        // No subagent for the planner; setting one does nothing.
        setup.set_agent_slot(Work::Planner, Slot::Model(Pick::of(&claude[1])));
        assert_eq!(*setup.agent_slot(Work::Planner), Slot::Nothing);
        setup.set_agent_slot(Work::Review, Slot::Model(Pick::of(&claude[3])));
        // Kept and read back; a file from before them reads as started.
        assert!(!setup.is_as_started());
        assert_eq!(Setup::from_json(&setup.to_json()), setup);
        assert!(Setup::from_json(&json!({})).agent_slot(Work::Simple) == &Slot::Start);
        // Inheritance also works before Claude Code lists its models.
        let fresh = Setup::default();
        assert_eq!(
            fresh
                .resolve_agent(Work::Medium, Offered::Unknown)
                .unwrap()
                .id,
            "inherit"
        );
    }

    #[test]
    fn it_is_written_and_read_back() {
        let claude = claude_models();
        let ollama = ollama_models();
        let mut setup = Setup::default();
        setup.set(
            Work::Simple,
            Which::Default,
            Slot::Model(Pick::of(&ollama[0])),
        );
        setup.set(Work::Simple, Which::Fallback, Slot::Nothing);
        setup.set(
            Work::Integrator,
            Which::Default,
            Slot::Model(Pick::of(&claude[2])),
        );
        setup.set_at_once(Provider::Claude, 5);
        // A model of Codex's, and how many of its tasks run at once.
        let luna = Pick {
            provider: Provider::Codex,
            id: "gpt-6-luna".to_string(),
            name: "GPT-6-Luna".to_string(),
            effort: None,
        };
        setup.set(Work::Medium, Which::Fallback, Slot::Model(luna.clone()));
        setup.set_at_once(Provider::Codex, 2);
        let read = Setup::from_json(&setup.to_json());
        assert_eq!(read, setup);
        assert_eq!(read.slot(Work::Medium, Which::Fallback), &Slot::Model(luna));
        assert_eq!(read.at_once(Provider::Codex), 2);
        // What was never set, or set to none, is not written.
        let json = setup.to_json();
        assert!(json["work"].get("planner").is_none());
        assert!(json["work"]["simple"].get("fallback").is_none());
        // A file that wrote none as null reads it as none.
        let old = json!({"work": {"planner": {"fallback": null}}});
        assert_eq!(Setup::from_json(&old), Setup::default());
        assert_eq!(json["at_once"]["ollama"], 1);
        assert_eq!(Setup::default().to_json()["work"], json!({}));
    }

    #[test]
    fn what_cant_be_understood_is_as_norma_starts_it() {
        let value: Value = serde_json::from_str(
            r#"{
                "work": {
                    "planner": { "default": { "provider": "openai", "id": "gpt" }, "fallback": 7 },
                    "simple": { "default": { "provider": "ollama", "id": "  " } },
                    "look": "haiku",
                    "medium": { "default": { "provider": "claude", "id": "fable" } },
                    "nonsense": { "default": null }
                },
                "at_once": { "claude": "many", "ollama": 1000000 }
            }"#,
        )
        .unwrap();
        let setup = Setup::from_json(&value);
        assert_eq!(*setup.slot(Work::Planner, Which::Default), Slot::Start);
        assert_eq!(*setup.slot(Work::Planner, Which::Fallback), Slot::Start);
        assert_eq!(*setup.slot(Work::Simple, Which::Default), Slot::Start);
        assert_eq!(*setup.slot(Work::Look, Which::Default), Slot::Start);
        // A name left out is the id.
        assert_eq!(
            *setup.slot(Work::Medium, Which::Default),
            Slot::Model(Pick {
                provider: Provider::Claude,
                id: "fable".to_string(),
                name: "fable".to_string(),
                effort: None,
            })
        );
        assert_eq!(setup.at_once(Provider::Claude), 3);
        assert_eq!(setup.at_once(Provider::Ollama), MOST_AT_ONCE);
        assert_eq!(Setup::from_json(&json!("no")), Setup::default());
    }

    #[test]
    fn the_newest_setup_written_stays() {
        let file = temp_file("newest");
        let store = Store::new(file.clone());
        // Nothing kept yet: as Norma starts it.
        assert_eq!(store.load(), Setup::default());
        let mut older = Setup::default();
        older.set_at_once(Provider::Claude, 2);
        let mut newer = Setup::default();
        newer.set_at_once(Provider::Claude, 6);
        store.save(2, &newer).unwrap();
        store.save(1, &older).unwrap();
        assert_eq!(store.load(), newer);
        fs::write(&file, "not json").unwrap();
        assert_eq!(store.load(), Setup::default());
        fs::remove_dir_all(file.parent().unwrap().parent().unwrap()).ok();
    }

    #[test]
    fn claude_codes_subagents_are_none_without_it() {
        let setup = Setup::default();
        for work in AGENT_KINDS {
            assert_eq!(setup.resolve_agent(work, Offered::Missing), None);
            assert!(setup.resolve_agent(work, Offered::Absent).is_some());
        }
        let fable = Pick::of(&claude_models()[2]);
        assert_eq!(
            is_offered(&fable, Offered::Missing, Offered::Missing, Offered::Missing),
            Some(false)
        );
    }

    #[test]
    fn only_what_was_set_is_kept() {
        let setup = Setup::default();
        let kept = setup.to_json();
        assert_eq!(kept["work"], json!({}));
        assert!(kept.get("agent_models").is_none());
        assert_eq!(Setup::from_json(&kept), setup);
    }

    #[test]
    fn an_effort_is_kept_only_where_it_was_set() {
        let claude = claude_models();
        let opus = Pick::of(&claude[1]);
        let high = opus.clone().with_effort(Some("high".to_string()));
        assert_eq!(high.label(), "Opus 5.5 · high");
        assert_eq!(opus.label(), "Opus 5.5");
        // The same model, whatever its effort, but not the same choice.
        assert!(high.same_model(&opus));
        assert_ne!(high, opus);
        assert!(Slot::Model(high.clone()).same_choice(&Slot::Model(opus.clone())));
        assert!(!Slot::Model(high.clone()).same_choice(&Slot::Start));

        let mut setup = Setup::default();
        setup.set(Work::Hard, Which::Default, Slot::Model(high.clone()));
        setup.set(Work::Look, Which::Default, Slot::Model(opus.clone()));
        setup.set_agent_slot(
            Work::Medium,
            Slot::Model(Pick::of(&claude[3]).with_effort(Some("max".to_string()))),
        );
        setup.set_codex_agent_slot(
            Work::Simple,
            Slot::Model(
                Pick::of(&model(Provider::Codex, "gpt-6-luna", "GPT-6-Luna", false))
                    .with_effort(Some("low".to_string())),
            ),
        );
        assert!(!setup.is_as_started());
        let json = setup.to_json();
        assert_eq!(json["work"]["hard"]["default"]["effort"], "high");
        // Written only when set.
        assert!(json["work"]["look"]["default"].get("effort").is_none());
        assert_eq!(json["agent_models"]["medium"]["effort"], "max");
        assert_eq!(json["codex_agent_models"]["simple"]["effort"], "low");
        assert_eq!(Setup::from_json(&json), setup);

        // A file from before efforts reads as it did; an effort that is
        // no word is none.
        let old = json!({"work": {"hard": {"default": {"provider": "claude", "id": "opus", "name": "Opus 5.5"}}}});
        assert_eq!(
            Setup::from_json(&old).slot(Work::Hard, Which::Default),
            &Slot::Model(opus.clone())
        );
        let blank = json!({"work": {"hard": {"default": {"provider": "claude", "id": "opus", "name": "Opus 5.5", "effort": "  "}}}});
        assert_eq!(
            Setup::from_json(&blank).slot(Work::Hard, Which::Default),
            &Slot::Model(opus.clone())
        );
        let number = json!({"work": {"hard": {"default": {"provider": "claude", "id": "opus", "effort": 3}}}});
        assert!(matches!(
            Setup::from_json(&number).slot(Work::Hard, Which::Default),
            Slot::Model(Pick { effort: None, .. })
        ));

        // A role of Codex's carries its effort.
        setup.set_codex_agents(true);
        let simple = setup
            .codex_roles()
            .into_iter()
            .find(|role| role.work == Work::Simple)
            .unwrap();
        assert_eq!(simple.model.as_deref(), Some("gpt-6-luna"));
        assert_eq!(simple.effort.as_deref(), Some("low"));

        // Reset is as Norma starts, efforts and all.
        setup = Setup::default();
        assert!(setup.is_as_started());
    }

    #[test]
    fn a_model_with_an_effort_is_offered_as_the_model_is() {
        let claude = claude_models();
        let high = Pick::of(&claude[1]).with_effort(Some("high".to_string()));
        assert_eq!(
            is_offered(
                &high,
                Offered::Known(&claude),
                Offered::Absent,
                Offered::Absent
            ),
            Some(true)
        );
    }
}
