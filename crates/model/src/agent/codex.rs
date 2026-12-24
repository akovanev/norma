//! Codex, as the user has it: OpenAI's `codex` program, run in the open
//! folder for as long as a conversation lasts, with their sign-in and
//! settings (`~/.codex/config.toml`).
//!
//! It is talked to as `codex app-server`: JSON-RPC, a message a line each
//! way, with no `"jsonrpc"` field. It is asked to `initialize`, then for
//! its models (`model/list`), then to start a thread (`thread/start`) or
//! go on with one (`thread/resume`, by the thread's id, which is what the
//! conversation is gone on with later by); each message is a turn
//! (`turn/start`), stopped by `turn/interrupt`. What it says comes as
//! notifications: a turn began and ended, the words of a message in
//! pieces and then whole (`item/agentMessage/delta`, `item/completed`), a
//! command run or a file changed (`item/started`, `item/completed`), what
//! the thread has spent (`thread/tokenUsage/updated`).
//!
//! Nothing is let run here that was not asked about: neither the
//! approval policy nor the sandbox is set, so they are the user's own
//! (as Norma starts a thread with nothing set: `on-request`, and a sandbox
//! that only reads), and what Codex asks leave for (`item/commandExecution/
//! requestApproval`, `item/fileChange/requestApproval`) is asked of the
//! user and answered `accept` or `decline`, never for the session. Every
//! other request is refused with an error, so that Codex never waits on
//! it. A dedicated reviewer starts with read-only permissions.
//!
//! The project's other folders ([`Options::also`]) are only told:
//! `thread/start` and `thread/resume` take a folder (`cwd`) and no others
//! (read from the schema of codex-cli 0.179.0; more roots to write in are
//! part of the sandbox's policy, which is the user's), so each message
//! names those that are there after what was said ([`folders_hint`]).
//! Whether Codex may write there is its sandbox's to say.
//!
//! Its MCP servers are asked of one that only looks after them
//! ([`Options::servers`]): a thread it keeps nowhere (`ephemeral`) is
//! started in the folder, which is what starts the servers, and
//! `mcpServerStatus/list` says how each is doing in it. Reaching them
//! again is `config/mcpServer/reload`, all of them whichever is named;
//! signing in is `mcpServer/oauth/login`, whose page Codex hears back
//! itself (`mcpServer/oauthLogin/completed`). How a server is reached
//! (`httpUrl`, `httpOrigin`), what it says of itself and why its tools
//! could not be listed are never read: only its name, its plugin, how it
//! is doing and how many tools it gives.
//!
//! The shapes here were read from the schema `codex app-server
//! generate-json-schema` wrote for codex-cli 0.179; of the real program
//! only `initialize`, `model/list`, `thread/start` (an ephemeral one too),
//! `mcpServerStatus/list` and `config/mcpServer/reload` were tried.

use std::{
    collections::{HashMap, VecDeque},
    io::{self, BufRead, BufReader, Write},
    path::PathBuf,
    process::{Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

use serde_json::{Map, Value, json};

use super::{
    AgentEnd, Asks, Event, Image, Inbox, Model, Options, Provider, Spent, Tool, Use, locked,
    servers::{Change, Server, SignIn},
    tool,
};
use crate::{claude_agents, orchestration::Work};

/// What is said when the program is not there.
pub const NOT_INSTALLED: &str = "Codex is not installed, or not where programs are looked for. \
     Install it (the Codex app, or `npm install -g @openai/codex`) and sign in, then try again.";

/// The key of the request that begins the talk.
const INITIALIZE: &str = "norma-initialize";
/// The key of the request that starts or resumes the thread.
const THREAD: &str = "norma-thread";
/// What the keys of the requests for the models start with.
const MODELS: &str = "norma-models-";
/// What the keys of the requests that start a turn start with.
const TURN: &str = "norma-turn-";
/// What the keys of the requests that stop one start with.
const STOP: &str = "norma-stop-";
/// What the keys of Codex's own requests are made from, here.
const ASKED: &str = "codex-";
/// What the keys of the requests for the MCP servers start with.
const SERVERS: &str = "norma-mcp-";
/// What the keys of the requests that reach them again start with: not
/// with [`SERVERS`].
pub(crate) const CHANGE: &str = "norma-mcpset-";
/// What the keys of the requests that sign in to one start with.
pub(crate) const SIGN_IN: &str = "norma-mcpauth-";
/// What the key of the reload that follows a sign-in ends with.
const AFTER_SIGN_IN: &str = "-reload";
/// How many pages of models are asked for, at most.
const MOST_PAGES: u32 = 8;
/// How many of its last lines of errors an ending that failed says.
const ERROR_LINES: usize = 8;
/// How long, at most, an ending waits for the last of its errors to be read.
const ERRORS_WAIT: Duration = Duration::from_secs(1);
/// How long the models are waited for when only they are asked for.
const MODELS_TIMEOUT: Duration = Duration::from_secs(30);
/// Where the Codex app keeps the program, on macOS.
const IN_THE_APP: &str = "/Applications/Codex.app/Contents/Resources/codex-cli/bin/codex";

fn text<'a>(value: &'a Value, field: &str) -> Option<&'a str> {
    value.get(field).and_then(Value::as_str)
}

fn number(value: &Value, field: &str) -> u64 {
    value.get(field).and_then(Value::as_u64).unwrap_or(0)
}

/// What a JSON-RPC error says, in words.
fn error_words(error: &Value) -> String {
    text(error, "message")
        .filter(|message| !message.trim().is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| "Codex refused it.".to_string())
}

// ---- The talk ----

/// What the thread that talks to the program is to do.
#[derive(Debug, PartialEq)]
pub(crate) enum Do {
    /// Write this line to the program.
    Write(String),
    /// Say this.
    Say(Event),
    /// The conversation can't go on: say [`Event::Ended`] with why, and
    /// end the program.
    End(String),
}

/// How far the talk has got.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// `initialize` was asked, and not answered yet.
    Greeting,
    /// The thread was asked for, and not given yet.
    Opening,
    /// There is a thread to start turns in.
    Ready,
}

/// One token count of Codex's, as it says them: of the whole thread, or
/// of its last call.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Count {
    input: u64,
    cached: u64,
    cache_written: u64,
    output: u64,
    total: u64,
}

impl Count {
    fn of(breakdown: &Value) -> Self {
        Self {
            input: number(breakdown, "inputTokens"),
            cached: number(breakdown, "cachedInputTokens"),
            cache_written: number(breakdown, "cacheWriteInputTokens"),
            output: number(breakdown, "outputTokens"),
            total: number(breakdown, "totalTokens"),
        }
    }

    /// What was spent from `before` to this, as a use of `model`.
    ///
    /// Codex's `inputTokens` is taken to hold the input read from its
    /// cache (`cachedInputTokens`), as OpenAI counts them, so that is
    /// taken out of the input; and its `outputTokens` to hold what the
    /// model thought. Neither was checked against the real Codex.
    fn since(&self, before: &Count, model: &str) -> Use {
        let fresh = |count: &Count| count.input.saturating_sub(count.cached);
        Use {
            model: model.to_string(),
            input: fresh(self).saturating_sub(fresh(before)),
            output: self.output.saturating_sub(before.output),
            cache_read: self.cached.saturating_sub(before.cached),
            cache_written: self.cache_written.saturating_sub(before.cache_written),
            ..Use::default()
        }
    }
}

#[derive(Default)]
struct Child {
    ended: bool,
    reported: bool,
    resolved_model: bool,
}

/// The talk with one `codex app-server`, as data: what each line it
/// writes and each thing asked of it come to. It does nothing itself, so
/// it is tried without a program.
pub(crate) struct Talk {
    folder: Option<String>,
    /// The project's other folders, named after each message: those of
    /// [`Options::also`] as given, since a talk looks at no disk; whoever
    /// runs it keeps to those that are there.
    also: Vec<PathBuf>,
    /// The model chosen, asked for at the start of each turn.
    model: Option<String>,
    /// How hard it is to think, asked for at the start of each turn.
    effort: Option<String>,
    /// A thread to go on with.
    resume: Option<String>,
    stage: Stage,
    /// The model the turns run on, as Codex names it.
    running: String,
    thread: Option<String>,
    /// The turn under way, once Codex has said which.
    turn: Option<String>,
    /// A turn was asked for and has not ended.
    asked_turn: bool,
    /// Stop was asked before the turn's id was known.
    stop_wanted: bool,
    /// What was said and not yet sent: before the thread was there, or
    /// while a turn was under way.
    waiting: VecDeque<(String, Vec<Image>)>,
    /// Counts the requests made, to name each.
    requests: u64,
    /// How many pages of models were asked for.
    pages: u32,
    /// The models said so far, while more pages come.
    models: Vec<Model>,
    /// Codex's requests that wait for the user, by the key they are
    /// asked by here: the id to answer with, as Codex wrote it.
    asks: HashMap<String, Value>,
    /// The changes of each change of files, by its item, for the leave
    /// asked for it, which does not say them.
    changes: HashMap<String, Value>,
    /// The words of each message, so far.
    words: HashMap<String, String>,
    /// Both activity notices and collaboration calls report the same
    /// child. A wait can also report several children in one call.
    children: HashMap<String, Child>,
    /// What the thread had spent when it last said.
    counted: Count,
    spent: Spent,
    /// Something was spent: [`Event::Spent`] is said at each turn's end.
    has_spent: bool,
    /// What went wrong in the turn, as an `error` that is not tried again
    /// said.
    failure: Option<String>,
    /// Only the models are asked for: no thread.
    models_only: bool,
    /// Only the MCP servers are looked after: a thread kept nowhere, no
    /// models, no turn.
    servers_only: bool,
    /// The servers were asked for before there was a thread to ask in.
    servers_wanted: bool,
    /// The key of the newest request for the servers, and those said by
    /// its pages so far: an answer to an older one is passed over.
    listing: Option<(String, Vec<Server>)>,
    /// How many pages of servers were asked for, for the newest request.
    server_pages: u32,
    /// The sign-ins under way: each one's key, the server's name, and the
    /// id Codex gave the attempt, once it did.
    logins: Vec<(String, String, Option<String>)>,
}

impl Talk {
    pub(crate) fn new(options: &Options) -> Self {
        Self {
            folder: options
                .folder
                .as_ref()
                .map(|folder| folder.to_string_lossy().into_owned()),
            also: options.also.clone(),
            model: options.model.clone(),
            effort: options.effort.clone(),
            resume: options.resume.clone(),
            stage: Stage::Greeting,
            running: options.model.clone().unwrap_or_default(),
            thread: None,
            turn: None,
            asked_turn: false,
            stop_wanted: false,
            waiting: VecDeque::new(),
            requests: 0,
            pages: 0,
            models: Vec::new(),
            asks: HashMap::new(),
            changes: HashMap::new(),
            words: HashMap::new(),
            children: HashMap::new(),
            counted: Count::default(),
            spent: Spent::default(),
            has_spent: false,
            failure: None,
            models_only: false,
            servers_only: options.servers,
            servers_wanted: false,
            listing: None,
            server_pages: 0,
            logins: Vec::new(),
        }
    }

    /// A talk that asks for the models alone, and starts no thread.
    pub(crate) fn models_only(mut self) -> Self {
        self.models_only = true;
        self
    }

    fn next(&mut self, what: &str) -> String {
        self.requests += 1;
        format!("{what}{}", self.requests)
    }

    /// What begins the talk.
    pub(crate) fn begin(&mut self) -> Vec<Do> {
        vec![Do::Write(request(
            INITIALIZE,
            "initialize",
            json!({
                "clientInfo": {
                    "name": "norma",
                    "title": "Norma",
                    "version": env!("CARGO_PKG_VERSION"),
                },
                "capabilities": null,
            }),
        ))]
    }

    /// The user says `words`, with `images`: a turn now, if one can be
    /// started, or once one can.
    pub(crate) fn say(&mut self, words: &str, images: &[Image]) -> Vec<Do> {
        self.waiting.push_back((words.to_string(), images.to_vec()));
        self.next_turn()
    }

    /// Starts a turn of what waits, if there is a thread and no turn.
    fn next_turn(&mut self) -> Vec<Do> {
        if self.stage != Stage::Ready || self.asked_turn {
            return Vec::new();
        }
        let (Some(thread), Some((words, images))) = (self.thread.clone(), self.waiting.pop_front())
        else {
            return Vec::new();
        };
        let mut input: Vec<Value> = images
            .iter()
            .map(|image| {
                json!({
                    "type": "image",
                    "url": format!("data:{};base64,{}", image.media_type, image.base64()),
                })
            })
            .collect();
        if !words.is_empty() || input.is_empty() {
            // The project's other folders, after what was said.
            let words = claude_agents::with_hint(&words, &folders_hint(&self.also));
            input.push(json!({"type": "text", "text": words, "text_elements": []}));
        }
        let mut params = json!({"threadId": thread, "input": input});
        if let Some(model) = &self.model {
            params["model"] = json!(model);
        }
        if let Some(effort) = &self.effort {
            params["effort"] = json!(effort);
        }
        self.asked_turn = true;
        self.stop_wanted = false;
        self.failure = None;
        let id = self.next(TURN);
        vec![Do::Write(request(&id, "turn/start", params))]
    }

    /// Stops the turn under way: at once if Codex has said which it is,
    /// else as soon as it does. What waits is not said.
    pub(crate) fn stop(&mut self) -> Vec<Do> {
        let mut done = Vec::new();
        let dropped = !self.waiting.is_empty();
        self.waiting.clear();
        if self.turn.is_some() {
            done.extend(self.interrupt());
        } else if self.asked_turn {
            self.stop_wanted = true;
        } else if dropped {
            // Nothing was begun: the turn the user began ends here.
            done.push(Do::Say(Event::TurnEnded {
                failure: Some("Stopped.".to_string()),
            }));
        }
        done
    }

    fn interrupt(&mut self) -> Vec<Do> {
        let (Some(thread), Some(turn)) = (self.thread.clone(), self.turn.clone()) else {
            return Vec::new();
        };
        self.stop_wanted = false;
        let id = self.next(STOP);
        vec![Do::Write(request(
            &id,
            "turn/interrupt",
            json!({"threadId": thread, "turnId": turn}),
        ))]
    }

    /// Goes on with `model` from the next turn on.
    pub(crate) fn set_model(&mut self, model: &str) {
        self.model = Some(model.to_string());
        self.running = model.to_string();
    }

    /// Thinks as hard as `effort` says from the next turn on, or as the
    /// user's settings say.
    pub(crate) fn set_effort(&mut self, effort: Option<&str>) {
        self.effort = effort.map(str::to_string);
    }

    /// Lets what waits for leave by `request` be done, or refuses it.
    pub(crate) fn answer(&mut self, request: &str, allowed: bool) -> Vec<Do> {
        // A question is answered once.
        let Some(id) = self.asks.remove(request) else {
            return Vec::new();
        };
        let decision = if allowed { "accept" } else { "decline" };
        vec![Do::Write(
            json!({"id": id, "result": {"decision": decision}}).to_string(),
        )]
    }

    /// What a line the program wrote comes to; nothing for a line that
    /// is no JSON object, or says nothing a conversation shows.
    pub(crate) fn heard(&mut self, line: &str) -> Vec<Do> {
        let Ok(said) = serde_json::from_str::<Value>(line) else {
            return Vec::new();
        };
        if !said.is_object() {
            return Vec::new();
        }
        let id = said.get("id").filter(|id| id.is_string() || id.is_number());
        match (text(&said, "method"), id) {
            (Some(method), Some(id)) => self.asked(method, id.clone(), said.get("params")),
            (Some(method), None) => self.told(method, said.get("params").unwrap_or(&Value::Null)),
            (None, Some(id)) => match (said.get("error"), id.as_str()) {
                (Some(error), Some(id)) => self.refused(id, error),
                (None, Some(id)) => self.answered(id, said.get("result").unwrap_or(&Value::Null)),
                _ => Vec::new(),
            },
            (None, None) => Vec::new(),
        }
    }

    /// What one of our requests was answered with.
    fn answered(&mut self, id: &str, result: &Value) -> Vec<Do> {
        if id == INITIALIZE {
            if self.stage != Stage::Greeting {
                return Vec::new();
            }
            self.stage = Stage::Opening;
            let mut done = vec![Do::Write(json!({"method": "initialized"}).to_string())];
            if !self.servers_only {
                done.extend(self.ask_models(None));
            }
            if !self.models_only {
                done.push(Do::Write(self.open()));
            }
            return done;
        }
        if id == THREAD {
            let thread = result
                .get("thread")
                .and_then(|thread| text(thread, "id"))
                .filter(|thread| !thread.is_empty());
            let Some(thread) = thread else {
                return vec![Do::End("Codex gave no thread to talk in.".to_string())];
            };
            self.thread = Some(thread.to_string());
            if let Some(model) = text(result, "model").filter(|model| !model.is_empty()) {
                self.running = model.to_string();
            }
            self.stage = Stage::Ready;
            if std::mem::take(&mut self.servers_wanted) {
                return self.list_servers(None);
            }
            return self.next_turn();
        }
        if id.starts_with(SERVERS) {
            return self.servers_answered(id, result);
        }
        if let Some(login) = id.strip_suffix(AFTER_SIGN_IN)
            && login.starts_with(SIGN_IN)
        {
            // Reached again once signed in: done.
            return vec![Do::Say(Event::ServerChanged {
                request: login.to_string(),
                done: Ok(()),
            })];
        }
        if id.starts_with(CHANGE) {
            return vec![Do::Say(Event::ServerChanged {
                request: id.to_string(),
                done: Ok(()),
            })];
        }
        if id.starts_with(SIGN_IN) {
            return self.sign_in_answered(id, result);
        }
        if id.starts_with(MODELS) {
            self.models
                .extend(models(result.get("data")).unwrap_or_default());
            if let Some(cursor) = text(result, "nextCursor").filter(|cursor| !cursor.is_empty())
                && self.pages < MOST_PAGES
            {
                return self.ask_models(Some(cursor.to_string()));
            }
            return vec![Do::Say(Event::Models(std::mem::take(&mut self.models)))];
        }
        if id.starts_with(TURN)
            && let Some(turn) = result.get("turn").and_then(|turn| text(turn, "id"))
            && self.asked_turn
            && self.turn.is_none()
        {
            self.turn = Some(turn.to_string());
            if self.stop_wanted {
                return self.interrupt();
            }
        }
        Vec::new()
    }

    /// What one of our requests was refused with.
    fn refused(&mut self, id: &str, error: &Value) -> Vec<Do> {
        let why = error_words(error);
        if id == INITIALIZE {
            return vec![Do::End(format!("Codex could not be started: {why}"))];
        }
        if id == THREAD {
            // A thread that is gone ends the session with why, and the
            // conversation goes on in a new one.
            return vec![Do::End(why)];
        }
        if id.starts_with(MODELS) {
            let models = std::mem::take(&mut self.models);
            return vec![Do::Say(Event::Models(models))];
        }
        if id.starts_with(SERVERS) {
            if self.listing.as_ref().is_some_and(|(key, _)| key == id) {
                self.listing = None;
                return vec![Do::Say(Event::Servers(Err(why)))];
            }
            return Vec::new();
        }
        if let Some(login) = id.strip_suffix(AFTER_SIGN_IN)
            && login.starts_with(SIGN_IN)
        {
            return vec![Do::Say(Event::ServerChanged {
                request: login.to_string(),
                done: Err(why),
            })];
        }
        if id.starts_with(CHANGE) {
            return vec![Do::Say(Event::ServerChanged {
                request: id.to_string(),
                done: Err(why),
            })];
        }
        if id.starts_with(SIGN_IN) {
            self.logins.retain(|(key, _, _)| key != id);
            return vec![Do::Say(Event::ServerSignIn(Err(why)))];
        }
        if id.starts_with(TURN) && self.asked_turn {
            self.asked_turn = false;
            self.stop_wanted = false;
            let mut done = vec![Do::Say(Event::TurnEnded { failure: Some(why) })];
            done.extend(self.next_turn());
            return done;
        }
        Vec::new()
    }

    fn ask_models(&mut self, cursor: Option<String>) -> Vec<Do> {
        self.pages += 1;
        let id = self.next(MODELS);
        let params = match cursor {
            Some(cursor) => json!({"cursor": cursor}),
            None => json!({}),
        };
        vec![Do::Write(request(&id, "model/list", params))]
    }

    /// The request that starts the thread, or goes on with the one given.
    fn open(&self) -> String {
        let mut params = Map::new();
        if let Some(thread) = &self.resume {
            params.insert("threadId".into(), json!(thread));
        }
        if let Some(folder) = &self.folder {
            params.insert("cwd".into(), json!(folder));
        }
        if let Some(model) = &self.model {
            params.insert("model".into(), json!(model));
        }
        if self.servers_only {
            params.insert("ephemeral".into(), json!(true));
        }
        let method = match self.resume {
            Some(_) => "thread/resume",
            None => "thread/start",
        };
        request(THREAD, method, Value::Object(params))
    }

    /// What a notification says.
    fn told(&mut self, method: &str, params: &Value) -> Vec<Do> {
        // What is said of another thread (an agent's) is not the model's.
        if let Some(thread) = text(params, "threadId")
            && self.thread.as_deref() != Some(thread)
        {
            return Vec::new();
        }
        match method {
            "turn/started" => {
                if let Some(turn) = params.get("turn").and_then(|turn| text(turn, "id")) {
                    self.turn = Some(turn.to_string());
                }
                let mut done = vec![Do::Say(Event::Started {
                    model: self.running.clone(),
                    conversation: self.thread.clone(),
                })];
                if self.stop_wanted {
                    done.extend(self.interrupt());
                }
                done
            }
            "turn/completed" => self.turn_ended(params.get("turn").unwrap_or(&Value::Null)),
            "error" => {
                if params.get("willRetry").and_then(Value::as_bool) != Some(true) {
                    self.failure = params
                        .get("error")
                        .filter(|error| error.is_object())
                        .map(error_words);
                }
                Vec::new()
            }
            "item/agentMessage/delta" => {
                let (Some(item), Some(delta)) = (text(params, "itemId"), text(params, "delta"))
                else {
                    return Vec::new();
                };
                if delta.is_empty() {
                    return Vec::new();
                }
                let words = self.words.entry(item.to_string()).or_default();
                words.push_str(delta);
                vec![Do::Say(Event::Said {
                    block: block(item),
                    text: words.clone(),
                })]
            }
            "item/started" => self.item_started(params.get("item").unwrap_or(&Value::Null)),
            "item/fileChange/patchUpdated" => {
                if let (Some(item), Some(changes)) = (text(params, "itemId"), params.get("changes"))
                {
                    self.changes.insert(item.to_string(), changes.clone());
                }
                Vec::new()
            }
            "item/completed" => self.item_completed(params.get("item").unwrap_or(&Value::Null)),
            "thread/tokenUsage/updated" => {
                let Some(usage) = params.get("tokenUsage") else {
                    return Vec::new();
                };
                let mut done = Vec::new();
                if let Some(total) = usage.get("total") {
                    let total = Count::of(total);
                    let used = total.since(&self.counted, &self.running);
                    self.counted = total;
                    self.spent.add(&used);
                    self.has_spent = true;
                }
                if let Some(last) = usage.get("last") {
                    let last = Count::of(last);
                    if last.total > 0 {
                        done.push(Do::Say(Event::Tokens(last.total)));
                    }
                }
                done
            }
            "mcpServer/oauthLogin/completed" => self.signed_in(params),
            "serverRequest/resolved" => {
                let request = params.get("requestId").map(asked_key);
                match request.filter(|request| self.asks.remove(request).is_some()) {
                    Some(request) => vec![Do::Say(Event::Withdrawn { request })],
                    None => Vec::new(),
                }
            }
            _ => Vec::new(),
        }
    }

    // ---- The MCP servers ----

    /// Asks how the MCP servers are doing in the thread: once there is
    /// one, if there is not yet.
    pub(crate) fn ask_servers(&mut self) -> Vec<Do> {
        if self.stage != Stage::Ready {
            self.servers_wanted = true;
            return Vec::new();
        }
        self.list_servers(None)
    }

    fn list_servers(&mut self, cursor: Option<String>) -> Vec<Do> {
        let id = self.next(SERVERS);
        let mut params = json!({"detail": "toolsAndAuthOnly"});
        if let Some(thread) = &self.thread {
            params["threadId"] = json!(thread);
        }
        match cursor {
            Some(cursor) => {
                params["cursor"] = json!(cursor);
                self.server_pages += 1;
                if let Some((key, _)) = &mut self.listing {
                    *key = id.clone();
                }
            }
            None => {
                self.server_pages = 1;
                self.listing = Some((id.clone(), Vec::new()));
            }
        }
        vec![Do::Write(request(&id, "mcpServerStatus/list", params))]
    }

    fn servers_answered(&mut self, id: &str, result: &Value) -> Vec<Do> {
        let Some((key, listed)) = &mut self.listing else {
            return Vec::new();
        };
        if key != id {
            return Vec::new();
        }
        listed.extend(servers(result.get("data")));
        if let Some(cursor) = text(result, "nextCursor").filter(|cursor| !cursor.is_empty())
            && self.server_pages < MOST_PAGES
        {
            return self.list_servers(Some(cursor.to_string()));
        }
        let listed = self.listing.take().map(|(_, listed)| listed);
        vec![Do::Say(Event::Servers(Ok(listed.unwrap_or_default())))]
    }

    /// Does `change` to the server `name`, asked by `key`: reaching it
    /// again reloads all of them (Codex reaches none alone); signing in
    /// asks for the page to sign in on. Codex's servers are not turned
    /// off or on here, and that is said as refused.
    pub(crate) fn change_server(&mut self, key: &str, name: &str, change: Change) -> Vec<Do> {
        let refused = |why: &str| {
            vec![Do::Say(Event::ServerChanged {
                request: key.to_string(),
                done: Err(why.to_string()),
            })]
        };
        if self.stage == Stage::Greeting {
            return refused("Codex has not started yet.");
        }
        match change {
            Change::Reconnect => vec![Do::Write(request(
                key,
                "config/mcpServer/reload",
                Value::Null,
            ))],
            Change::SignIn => {
                self.logins.push((key.to_string(), name.to_string(), None));
                vec![Do::Write(request(
                    key,
                    "mcpServer/oauth/login",
                    json!({"name": name}),
                ))]
            }
            Change::Enable | Change::Disable => {
                refused("Codex's servers are turned on and off in its own settings.")
            }
        }
    }

    /// Where the user signs in: Codex hears the page come back itself.
    fn sign_in_answered(&mut self, id: &str, result: &Value) -> Vec<Do> {
        let Some(login) = self.logins.iter_mut().find(|(key, _, _)| key == id) else {
            return Vec::new();
        };
        login.2 = text(result, "loginId").map(str::to_string);
        let url = text(result, "authorizationUrl")
            .filter(|url| !url.is_empty())
            .map(str::to_string);
        if url.is_none() {
            self.logins.retain(|(key, _, _)| key != id);
            return vec![Do::Say(Event::ServerSignIn(Err(
                "Codex gave no page to sign in on.".to_string(),
            )))];
        }
        vec![Do::Say(Event::ServerSignIn(Ok(SignIn {
            url,
            hears: true,
        })))]
    }

    /// The user signed in to a server, or could not: once they have, the
    /// servers are reached again, and then the sign-in is done.
    fn signed_in(&mut self, params: &Value) -> Vec<Do> {
        let name = text(params, "name").unwrap_or("");
        let attempt = text(params, "loginId");
        let Some(at) = self.logins.iter().position(|(_, server, id)| {
            server == name
                && match (attempt, id) {
                    (Some(attempt), Some(id)) => attempt == id,
                    _ => true,
                }
        }) else {
            return Vec::new();
        };
        let (key, _, _) = self.logins.remove(at);
        if params.get("success").and_then(Value::as_bool) == Some(true) {
            return vec![Do::Write(request(
                &format!("{key}{AFTER_SIGN_IN}"),
                "config/mcpServer/reload",
                Value::Null,
            ))];
        }
        let why = text(params, "error")
            .filter(|why| !why.trim().is_empty())
            .unwrap_or("The sign-in was not finished.");
        vec![Do::Say(Event::ServerChanged {
            request: key,
            done: Err(why.to_string()),
        })]
    }

    fn turn_ended(&mut self, turn: &Value) -> Vec<Do> {
        let error = turn
            .get("error")
            .filter(|error| error.is_object())
            .map(error_words);
        let failure = match text(turn, "status") {
            Some("completed") => None,
            Some("interrupted") => Some(error.unwrap_or_else(|| "Stopped.".to_string())),
            _ => Some(
                error
                    .or_else(|| self.failure.take())
                    .unwrap_or_else(|| "The turn failed.".to_string()),
            ),
        };
        self.spent.millis = self.spent.millis.saturating_add(number(turn, "durationMs"));
        self.turn = None;
        self.asked_turn = false;
        self.stop_wanted = false;
        self.failure = None;
        self.words.clear();
        self.children.clear();
        self.changes.clear();
        let mut done = Vec::new();
        if self.has_spent {
            done.push(Do::Say(Event::Spent(self.spent.clone())));
        }
        done.push(Do::Say(Event::TurnEnded { failure }));
        done.extend(self.next_turn());
        done
    }

    /// The stable key for an agent tab is its thread, not the individual
    /// tool call, which changes between spawn, wait and follow-up.
    fn collaboration(&mut self, item: &Value) -> Vec<Do> {
        let activity = text(item, "agentThreadId");
        let tool = text(item, "tool");
        let states = item.get("agentsStates").and_then(Value::as_object);
        let mut ids = Vec::new();
        if let Some(id) = activity {
            ids.push(id);
        } else {
            for id in item
                .get("receiverThreadIds")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .chain(
                    states
                        .into_iter()
                        .flat_map(|states| states.keys().map(String::as_str)),
                )
            {
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
        }
        let mut done = Vec::new();
        for id in ids {
            if id.is_empty() || Some(id) == self.thread.as_deref() {
                continue;
            }
            let state = states
                .and_then(|states| states.get(id))
                .unwrap_or(&Value::Null);
            let status = text(state, "status").or_else(|| text(item, "kind"));
            let spawn = tool == Some("spawnAgent");
            let end = match (status, tool, text(item, "status")) {
                (Some("completed"), _, _) => Some(AgentEnd::Done),
                (Some("errored" | "notFound"), _, _) => Some(AgentEnd::Failed),
                (Some("interrupted" | "shutdown"), _, _)
                | (_, Some("closeAgent" | "interruptAgent"), Some("completed")) => {
                    Some(AgentEnd::Stopped)
                }
                (_, Some("spawnAgent"), Some("failed")) => Some(AgentEnd::Failed),
                (_, Some("spawnAgent"), Some("interrupted")) => Some(AgentEnd::Stopped),
                _ => None,
            };
            let follow = matches!(tool, Some("followupTask" | "resumeAgent" | "sendInput"));
            let prompt = text(item, "prompt").filter(|p| !p.is_empty());
            let fresh = !self.children.contains_key(id);
            if fresh
                && !spawn
                && !follow
                && !matches!(status, Some("running" | "pendingInit" | "started"))
            {
                continue;
            }
            let child = self.children.entry(id.to_string()).or_default();
            if fresh || (child.ended && (follow || status == Some("started")) && end.is_none()) {
                *child = Child::default();
                let name = text(item, "agentPath")
                    .and_then(|path| path.rsplit('/').next())
                    .filter(|name| !name.is_empty())
                    .or(prompt)
                    .unwrap_or(id);
                done.push(Do::Say(Event::AgentStarted {
                    id: id.into(),
                    tool: id.into(),
                    parent: None,
                    name: name
                        .lines()
                        .next()
                        .unwrap_or(id)
                        .chars()
                        .take(100)
                        .collect(),
                    kind: "Codex".into(),
                    background: false,
                }));
            }
            if let Some(model) = text(item, "model").filter(|model| !model.is_empty())
                && (activity.is_some() || !child.resolved_model)
            {
                child.resolved_model = activity.is_some();
                done.push(Do::Say(Event::AgentModel {
                    id: id.into(),
                    model: model.into(),
                }));
            }
            let tab = |event| {
                Do::Say(Event::Subagent {
                    tool: id.into(),
                    event: Box::new(event),
                })
            };
            if let Some(prompt) = prompt {
                done.push(tab(Event::Told {
                    text: prompt.into(),
                }));
            }
            if let Some(how) = end {
                if !child.reported
                    && let Some(message) = text(state, "message").filter(|m| !m.is_empty())
                {
                    child.reported = true;
                    done.push(tab(Event::Said {
                        block: block(text(item, "id").unwrap_or(id)),
                        text: message.into(),
                    }));
                }
                if !child.ended {
                    child.ended = true;
                    done.push(Do::Say(Event::AgentEnded {
                        id: id.into(),
                        how,
                        tokens: None,
                    }));
                }
            }
        }
        done
    }

    fn item_started(&mut self, item: &Value) -> Vec<Do> {
        let Some(id) = text(item, "id") else {
            return Vec::new();
        };
        let used = match text(item, "type") {
            Some("subAgentActivity") if text(item, "kind") == Some("started") => {
                return self.collaboration(item);
            }
            Some("commandExecution") => Some(command_tool(id, item, self.folder.as_deref())),
            Some("fileChange") => {
                let changes = item.get("changes").cloned().unwrap_or(Value::Null);
                self.changes.insert(id.to_string(), changes.clone());
                Some(change_tool(id, &changes))
            }
            Some("mcpToolCall") => Some(tool(
                id,
                &format!(
                    "{}: {}",
                    text(item, "server").unwrap_or(""),
                    text(item, "tool").unwrap_or("")
                ),
                item.get("arguments").unwrap_or(&Value::Null),
            )),
            Some("dynamicToolCall") => Some(tool(
                id,
                text(item, "tool").unwrap_or("Tool"),
                item.get("arguments").unwrap_or(&Value::Null),
            )),
            Some("webSearch") => Some(tool(
                id,
                "WebSearch",
                &json!({"query": text(item, "query").unwrap_or("")}),
            )),
            Some("imageView") => Some(tool(
                id,
                "ViewImage",
                &json!({"path": text(item, "path").unwrap_or("")}),
            )),
            _ => None,
        };
        used.map(|used| Do::Say(Event::ToolUsed(used)))
            .into_iter()
            .collect()
    }

    fn item_completed(&mut self, item: &Value) -> Vec<Do> {
        let Some(id) = text(item, "id") else {
            return Vec::new();
        };
        let status = text(item, "status");
        let ok = matches!(status, Some("completed") | None);
        let answered = |text: String, failed: bool| {
            vec![Do::Say(Event::ToolAnswered {
                id: id.to_string(),
                text: super::shown_answer(&text),
                failed,
            })]
        };
        match text(item, "type") {
            Some("collabAgentToolCall" | "subAgentActivity") => self.collaboration(item),
            Some("agentMessage") => {
                let words = text(item, "text").unwrap_or("");
                self.words.insert(id.to_string(), words.to_string());
                if words.is_empty() {
                    return Vec::new();
                }
                vec![Do::Say(Event::Said {
                    block: block(id),
                    text: words.to_string(),
                })]
            }
            Some("commandExecution") => {
                let output = text(item, "aggregatedOutput").unwrap_or("").to_string();
                let exit = item.get("exitCode").and_then(Value::as_i64);
                let output = match (status, output.is_empty()) {
                    (Some("declined"), true) => "Declined.".to_string(),
                    (_, true) => exit.map_or(String::new(), |exit| format!("Exit code {exit}")),
                    _ => output,
                };
                answered(output, !ok || exit.is_some_and(|exit| exit != 0))
            }
            Some("fileChange") => {
                self.changes.remove(id);
                let said = match status {
                    Some("completed") => "Done.",
                    Some("declined") => "Declined.",
                    _ => "It could not be done.",
                };
                answered(said.to_string(), !ok)
            }
            Some("mcpToolCall") => {
                let error = item.get("error").and_then(|error| text(error, "message"));
                let said = match error {
                    Some(error) => error.to_string(),
                    None => item
                        .get("result")
                        .and_then(|result| result.get("content"))
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .filter_map(|part| text(part, "text"))
                        .collect::<Vec<_>>()
                        .join("\n"),
                };
                answered(said, !ok || error.is_some())
            }
            Some("dynamicToolCall") => {
                let said = item
                    .get("contentItems")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|part| text(part, "text"))
                    .collect::<Vec<_>>()
                    .join("\n");
                let failed = item.get("success").and_then(Value::as_bool) == Some(false);
                answered(said, !ok || failed)
            }
            Some("webSearch" | "imageView") => answered(String::new(), false),
            _ => Vec::new(),
        }
    }

    /// What one of Codex's requests comes to: a question for the user,
    /// or a refusal written at once.
    fn asked(&mut self, method: &str, id: Value, params: Option<&Value>) -> Vec<Do> {
        let params = params.unwrap_or(&Value::Null);
        let request = asked_key(&id);
        let item = text(params, "itemId").unwrap_or("");
        let used = match method {
            "item/commandExecution/requestApproval" => {
                // One command may ask more than once (a retry outside the
                // sandbox, each part of a line): each is a card of its own.
                let card = match text(params, "approvalId") {
                    Some(approval) => format!("{item}/{approval}"),
                    None => item.to_string(),
                };
                command_approval(&card, params, self.folder.as_deref())
            }
            "item/fileChange/requestApproval" => {
                change_approval(item, params, self.changes.get(item))
            }
            _ => {
                return vec![Do::Write(
                    json!({
                        "id": id,
                        "error": {"code": -32601, "message": "Not supported by this client"},
                    })
                    .to_string(),
                )];
            }
        };
        self.asks.insert(request.clone(), id);
        vec![Do::Say(Event::Asked {
            request,
            tool: used,
            leave: Asks::Once,
        })]
    }
}

fn request(id: &str, method: &str, params: Value) -> String {
    json!({"id": id, "method": method, "params": params}).to_string()
}

/// The key a request of Codex's is asked of the user by: its id, which
/// may be a number or a text.
fn asked_key(id: &Value) -> String {
    match id {
        Value::String(id) => format!("{ASKED}{id}"),
        other => format!("{ASKED}{other}"),
    }
}

/// The key of the block of words of a message.
fn block(item: &str) -> String {
    format!("codex-{item}")
}

/// A command as it is shown: in the shape of Claude Code's Bash, with
/// its folder where that is not the open one.
fn command_tool(id: &str, item: &Value, folder: Option<&str>) -> Tool {
    let mut input = Map::new();
    input.insert("command".into(), json!(text(item, "command").unwrap_or("")));
    if let Some(cwd) = text(item, "cwd").filter(|cwd| Some(*cwd) != folder) {
        input.insert("cwd".into(), json!(cwd));
    }
    tool(id, "Bash", &Value::Object(input))
}

/// The leave a command asks for, as it is shown: all of what it says but
/// the ids and the times, so a question that says more than a command is
/// shown whole.
fn command_approval(id: &str, params: &Value, folder: Option<&str>) -> Tool {
    let mut input = Map::new();
    if let Some(command) = text(params, "command") {
        input.insert("command".into(), json!(command));
    }
    if let Some(reason) = text(params, "reason").filter(|reason| !reason.is_empty()) {
        input.insert("description".into(), json!(reason));
    }
    if let Some(cwd) = text(params, "cwd").filter(|cwd| Some(*cwd) != folder) {
        input.insert("cwd".into(), json!(cwd));
    }
    if let Some(kind) = text(params, "kind").filter(|kind| *kind != "command") {
        input.insert("kind".into(), json!(kind));
    }
    for field in ["networkApprovalContext", "proposedNetworkPolicyAmendments"] {
        if let Some(value) = params.get(field).filter(|value| !value.is_null()) {
            input.insert(field.into(), value.clone());
        }
    }
    if input.is_empty() {
        return tool(id, "Bash", params);
    }
    tool(id, "Bash", &Value::Object(input))
}

/// A change of files as it is shown: each file's path and its changes, as
/// a diff.
fn change_tool(id: &str, changes: &Value) -> Tool {
    let listed: Vec<&Value> = changes.as_array().into_iter().flatten().collect();
    let path = |change: &Value| text(change, "path").unwrap_or("").to_string();
    let kind = |change: &Value| {
        change
            .get("kind")
            .and_then(|kind| text(kind, "type"))
            .unwrap_or("update")
            .to_string()
    };
    let summary = match listed.as_slice() {
        [one] => path(one),
        many => format!("{} files", many.len()),
    };
    let detail = listed
        .iter()
        .map(|change| {
            let moved = change
                .get("kind")
                .and_then(|kind| text(kind, "move_path"))
                .map(|to| format!(" → {to}"))
                .unwrap_or_default();
            format!(
                "{} {}{moved}\n{}",
                kind(change),
                path(change),
                text(change, "diff").unwrap_or("").trim_end()
            )
        })
        .collect::<Vec<_>>()
        .join("\n\n");
    Tool {
        id: id.to_string(),
        name: "Edit".to_string(),
        summary,
        is_path: listed.len() == 1,
        detail,
        is_diff: true,
    }
}

/// The leave a change of files asks for: the changes its item said, and
/// whatever more the question says; all it says, whole, if the item was
/// not heard.
fn change_approval(item: &str, params: &Value, changes: Option<&Value>) -> Tool {
    let mut more = Map::new();
    for field in ["reason", "grantRoot"] {
        if let Some(value) = params.get(field).filter(|value| !value.is_null()) {
            more.insert(field.into(), value.clone());
        }
    }
    let Some(changes) = changes.filter(|changes| changes.as_array().is_some_and(|c| !c.is_empty()))
    else {
        return tool(item, "Edit", params);
    };
    let mut shown = change_tool(item, changes);
    // What it asks beyond the changes (to write under a folder from now
    // on) is said over them.
    if more.contains_key("grantRoot") {
        shown.detail = format!(
            "{}\n\n{}",
            serde_json::to_string_pretty(&Value::Object(more)).unwrap_or_default(),
            shown.detail
        );
    }
    shown
}

/// The MCP servers in an answer to `mcpServerStatus/list`: what is shown
/// of each, never how it is reached (`httpUrl`, `httpOrigin`), what it
/// says of itself (`serverInfo`) or why its tools could not be listed
/// (`toolsError`, only whether it says so). How it is doing is said in
/// the words [`Server::health`] knows: as it is in the thread
/// (`runtimeStatus`), or, where that is not known, by whether it needs a
/// sign-in or its tools could not be listed, else as still being reached.
fn servers(listed: Option<&Value>) -> Vec<Server> {
    listed
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|server| {
            let name = text(server, "name").filter(|name| !name.is_empty())?;
            let signed_out = text(server, "authStatus") == Some("notLoggedIn");
            let failed = server
                .get("toolsError")
                .is_some_and(|error| !error.is_null());
            let status = match text(server, "runtimeStatus") {
                Some("connected") => "connected",
                Some("authenticationRequired") => "needs-auth",
                Some("failed" | "cancelled") if signed_out => "needs-auth",
                Some("failed" | "cancelled") => "failed",
                Some("disabled") => "disabled",
                Some("starting" | "notStarted") => "pending",
                Some(_) => "other",
                None if signed_out => "needs-auth",
                None if failed => "failed",
                None => "pending",
            };
            let plugin = server
                .get("pluginId")
                .is_some_and(|plugin| !plugin.is_null());
            Some(Server {
                name: name.to_string(),
                scope: "codex".to_string(),
                source: if plugin { "plugin" } else { "" }.to_string(),
                status: status.to_string(),
                tools: server
                    .get("tools")
                    .and_then(Value::as_object)
                    .map_or(0, Map::len),
                toggles: false,
            })
        })
        .collect()
}

/// The models in an answer to `model/list`, the one Codex marks as its
/// default (`isDefault`) first, the rest as listed: Norma's starting
/// places take the first.
fn models(listed: Option<&Value>) -> Option<Vec<Model>> {
    let mut listed: Vec<&Value> = listed?.as_array()?.iter().collect();
    listed.sort_by_key(|model| model.get("isDefault").and_then(Value::as_bool) != Some(true));
    let models = listed
        .into_iter()
        .filter(|model| model.get("hidden").and_then(Value::as_bool) != Some(true))
        .filter_map(|model| {
            let id = text(model, "id")
                .or_else(|| text(model, "model"))
                .filter(|id| !id.is_empty())?;
            Some(Model {
                provider: Provider::Codex,
                id: id.to_string(),
                name: text(model, "displayName")
                    .filter(|name| !name.is_empty())
                    .unwrap_or(id)
                    .to_string(),
                note: text(model, "description").unwrap_or("").to_string(),
                resolved: text(model, "model").unwrap_or(id).to_string(),
                more: false,
                efforts: model
                    .get("supportedReasoningEfforts")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|effort| text(effort, "reasoningEffort"))
                    .map(str::to_string)
                    .collect(),
            })
        })
        .collect();
    Some(models)
}

// ---- The program ----

/// The `codex` program, where it is installed: on the path programs are
/// looked for along, or else where its installers put it (an app started
/// from the Dock is not given the path a terminal has), the Codex app's
/// own last.
pub fn find() -> Option<PathBuf> {
    let names: &[&str] = if cfg!(windows) {
        &["codex.exe", "codex.cmd"]
    } else {
        &["codex"]
    };
    let on_path = std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).collect::<Vec<_>>())
        .unwrap_or_default();
    let home = std::env::home_dir();
    let usual = [".local/bin", ".npm-global/bin"]
        .into_iter()
        .filter_map(|folder| Some(home.as_ref()?.join(folder)))
        .chain(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
    on_path
        .into_iter()
        .chain(usual)
        .flat_map(|folder| names.iter().map(move |name| folder.join(name)))
        .chain(cfg!(target_os = "macos").then(|| PathBuf::from(IN_THE_APP)))
        .find(|program| program.is_file())
}

/// What Codex is told after a message of the project's other folders,
/// `also`, each by its path in full: it is started in one folder and its
/// protocol takes no others. Nothing for none. Whether it may write
/// there is its own sandbox's to say, which Norma never sets.
pub fn folders_hint(also: &[PathBuf]) -> String {
    if also.is_empty() {
        return String::new();
    }
    let named = also
        .iter()
        .map(|folder| format!("`{}`", folder.display()))
        .collect::<Vec<_>>()
        .join(", ");
    let (these, them) = match also.len() {
        1 => ("this folder", "it"),
        _ => ("these folders", "them"),
    };
    format!(
        "(From the editor, not the user: the project you work in also has {these}, beside \
         the one you were started in: {named}. Reach {them} by the paths in full when the \
         work needs it, and nothing outside the project's folders.)"
    )
}

/// The config file of one role Codex is given (`agents.<name>.config_file`):
/// the text of it, whoever writes it.
pub fn role_toml(work: Work, model: Option<&str>, effort: Option<&str>) -> String {
    use std::fmt::Write as _;
    let mut text = String::new();
    let _ = writeln!(text, "name = {}", json!(claude_agents::name_of(work)));
    let _ = writeln!(
        text,
        "description = {}",
        json!(claude_agents::description_of(work))
    );
    let _ = writeln!(
        text,
        "developer_instructions = {}",
        json!(claude_agents::prompt_of(work))
    );
    if matches!(work, Work::Look | Work::Review) {
        text.push_str("sandbox_mode = \"read-only\"\napproval_policy = \"never\"\n");
    }
    if let Some(model) = model {
        let _ = writeln!(text, "model = {}", json!(model));
    }
    // One of the levels the model advertised, as it was chosen.
    if let Some(effort) = effort.filter(|effort| !effort.trim().is_empty()) {
        let _ = writeln!(text, "model_reasoning_effort = {}", json!(effort));
    }
    text
}

/// Keep the files alive until Codex exits. An unpinned role inherits
/// the chat model and editing roles keep the user's permissions.
struct Role {
    work: Work,
    file: tempfile::NamedTempFile,
}

fn roles(options: &Options) -> io::Result<Vec<Role>> {
    let mut roles = Vec::new();
    let mut add = |work, model: Option<&str>, effort: Option<&str>| -> io::Result<()> {
        let mut file = tempfile::Builder::new()
            .prefix("norma-agent-")
            .suffix(".toml")
            .tempfile()?;
        file.write_all(role_toml(work, model, effort).as_bytes())?;
        roles.push(Role { work, file });
        Ok(())
    };
    for role in &options.codex_roles {
        add(role.work, role.model.as_deref(), role.effort.as_deref())?;
    }
    // Review can be switched on mid-conversation.
    if options.reviewer
        && !options
            .codex_roles
            .iter()
            .any(|role| role.work == Work::Review)
    {
        add(Work::Review, None, None)?;
    }
    Ok(roles)
}

/// How many agents of a conversation given Norma's roles may work at
/// once, and the key Codex takes it by.
pub const AGENT_THREADS: u32 = 6;
pub const AGENT_THREADS_KEY: &str = "agents.max_concurrent_threads_per_session";

/// Whether a Codex config sets that limit itself, by either of its names:
/// given twice, Codex drops every role ("duplicate field").
pub fn limits_agents(config: &str) -> bool {
    config.lines().any(|line| {
        let line = line.trim_start();
        !line.starts_with('#')
            && (line.contains("max_threads") || line.contains("max_concurrent_threads_per_session"))
    })
}

/// Whether the user's own Codex config sets the limit: then it is theirs.
fn user_limits_agents() -> bool {
    let home = std::env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".codex")));
    home.and_then(|home| std::fs::read_to_string(home.join("config.toml")).ok())
        .is_some_and(|config| limits_agents(&config))
}

/// The command that runs `codex app-server` in the folder of `options`.
fn command(options: &Options, roles: &[Role]) -> io::Result<Command> {
    let (program, first) = match &options.program {
        Some((program, first)) => (PathBuf::from(program), first.clone()),
        None => (
            find().ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, NOT_INSTALLED))?,
            Vec::new(),
        ),
    };
    let mut command = Command::new(program);
    command.args(first);
    for role in roles {
        let name = claude_agents::name_of(role.work);
        command.args([
            "-c",
            &format!(
                "agents.{name}.description={}",
                json!(claude_agents::description_of(role.work))
            ),
            "-c",
            &format!("agents.{name}.config_file={}", json!(role.file.path())),
        ]);
    }
    // Codex lets three agents work at once as it comes, and refuses the
    // fourth ("agent thread limit reached").
    if !roles.is_empty() && !user_limits_agents() {
        command.args(["-c", &format!("{AGENT_THREADS_KEY}={AGENT_THREADS}")]);
    }
    if options.read_only {
        command.args([
            "-c",
            "sandbox_mode=\"read-only\"",
            "-c",
            "approval_policy=\"never\"",
        ]);
    }
    command.arg("app-server");
    if let Some(folder) = &options.folder {
        command.current_dir(folder);
    }
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // A group of its own, to end it with everything it started.
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    Ok(command)
}

/// What the thread that talks to the program is handed.
enum In {
    /// A line the program wrote.
    Heard(String),
    /// The program's output ended, with the last of its errors.
    Gone(String),
    Said {
        words: String,
        images: Vec<Image>,
    },
    Stop,
    Model(String),
    Effort(Option<String>),
    Answer(String, bool),
    Servers,
    ChangeServer {
        key: String,
        name: String,
        change: Change,
    },
    Close,
}

struct Shared {
    inbox: Arc<Inbox>,
    /// The number of the program, once it runs; 0 before.
    pid: AtomicU32,
    /// The program has ended: its number may be something else's by now.
    exited: AtomicBool,
    /// Counts the changes of servers asked, to key each.
    requests: AtomicU64,
}

/// A running `codex app-server` and the conversation held with it.
pub(crate) struct Process {
    to: mpsc::Sender<In>,
    shared: Arc<Shared>,
}

impl Process {
    /// Starts Codex off this thread. That it could not be started is said
    /// as the end of the session.
    pub(crate) fn start(options: Options, inbox: Arc<Inbox>) -> Self {
        let (to, from) = mpsc::channel();
        let shared = Arc::new(Shared {
            inbox,
            pid: AtomicU32::new(0),
            exited: AtomicBool::new(false),
            requests: AtomicU64::new(0),
        });
        let (running, heard) = (shared.clone(), to.clone());
        let started = thread::Builder::new()
            .name("codex".into())
            .spawn(move || run(&options, &running, from, heard));
        if let Err(error) = started {
            shared.inbox.push(Event::Ended {
                why: error.to_string(),
            });
        }
        Self { to, shared }
    }

    pub(crate) fn send(&self, words: &str, images: &[Image]) {
        self.to
            .send(In::Said {
                words: words.to_string(),
                images: images.to_vec(),
            })
            .ok();
    }

    pub(crate) fn interrupt(&self) {
        self.to.send(In::Stop).ok();
    }

    pub(crate) fn set_model(&self, model: &str) {
        self.to.send(In::Model(model.to_string())).ok();
    }

    pub(crate) fn set_effort(&self, effort: Option<&str>) {
        self.to.send(In::Effort(effort.map(str::to_string))).ok();
    }

    pub(crate) fn answer(&self, request: &str, allowed: bool) {
        self.to.send(In::Answer(request.to_string(), allowed)).ok();
    }

    /// Asks how its MCP servers are doing: said as an [`Event::Servers`].
    pub(crate) fn ask_servers(&self) {
        self.to.send(In::Servers).ok();
    }

    /// Does `change` to its server `name`: said as an
    /// [`Event::ServerChanged`] with the key given back (and, to sign in,
    /// an [`Event::ServerSignIn`] first).
    pub(crate) fn change_server(&self, name: &str, change: Change) -> String {
        let number = self.shared.requests.fetch_add(1, Ordering::SeqCst) + 1;
        let key = match change {
            Change::SignIn => format!("{SIGN_IN}{number}"),
            _ => format!("{CHANGE}{number}"),
        };
        self.to
            .send(In::ChangeServer {
                key: key.clone(),
                name: name.to_string(),
                change,
            })
            .ok();
        key
    }
}

impl Drop for Process {
    /// Ends Codex and everything it started. Does not wait for it.
    fn drop(&mut self) {
        self.to.send(In::Close).ok();
        let pid = self.shared.pid.load(Ordering::SeqCst);
        if pid != 0 && !self.shared.exited.load(Ordering::SeqCst) {
            super::claude::end(pid);
        }
    }
}

/// Runs Codex to its end: starts it, has what it writes read on a thread
/// of its own, and talks to it from here.
fn run(options: &Options, shared: &Arc<Shared>, from: mpsc::Receiver<In>, to: mpsc::Sender<In>) {
    let roles = match roles(options) {
        Ok(roles) => roles,
        Err(error) => {
            shared.inbox.push(Event::Ended {
                why: format!("Could not prepare Codex subagents: {error}"),
            });
            return;
        }
    };
    let spawned = command(options, &roles).and_then(|mut command| command.spawn());
    let mut child = match spawned {
        Ok(child) => child,
        Err(error) => {
            let why = match error.kind() {
                io::ErrorKind::NotFound => NOT_INSTALLED.to_string(),
                _ => format!("Codex could not be started: {error}"),
            };
            shared.inbox.push(Event::Ended { why });
            return;
        }
    };
    let pid = child.id();
    shared.pid.store(pid, Ordering::SeqCst);
    // Nobody may be listening any more by the time it has started.
    if shared.inbox.is_closed() {
        super::claude::end(pid);
    }
    let (Some(mut input), Some(output), Some(errors)) =
        (child.stdin.take(), child.stdout.take(), child.stderr.take())
    else {
        return;
    };
    let last_errors = Arc::new(Mutex::new(VecDeque::new()));
    let keeping = last_errors.clone();
    let (errors_read, errors_done) = mpsc::channel::<()>();
    thread::spawn(move || {
        for line in BufReader::new(errors).lines().map_while(Result::ok) {
            let mut kept = locked(&keeping);
            kept.push_back(line);
            if kept.len() > ERROR_LINES {
                kept.pop_front();
            }
        }
        drop(errors_read);
    });
    let hearing = shared.clone();
    thread::spawn(move || {
        for line in BufReader::new(output).lines().map_while(Result::ok) {
            if to.send(In::Heard(line)).is_err() {
                break;
            }
        }
        child.wait().ok();
        hearing.exited.store(true, Ordering::SeqCst);
        errors_done.recv_timeout(ERRORS_WAIT).ok();
        let why = locked(&last_errors)
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join("\n");
        to.send(In::Gone(why.trim().to_string())).ok();
    });
    let mut talk = Talk::new(options);
    let folder = options.folder.as_deref();
    talk.also = super::existing(&options.also, folder);
    let mut todo = talk.begin();
    loop {
        for done in todo.drain(..) {
            match done {
                Do::Write(line) => {
                    let wrote = input
                        .write_all(line.as_bytes())
                        .and_then(|()| input.write_all(b"\n"))
                        .and_then(|()| input.flush());
                    // It ended under the write: its end is said when its
                    // output ends.
                    if wrote.is_err() {
                        break;
                    }
                }
                Do::Say(event) => shared.inbox.push(event),
                Do::End(why) => {
                    shared.inbox.push(Event::Ended { why });
                    if !shared.exited.load(Ordering::SeqCst) {
                        super::claude::end(pid);
                    }
                    return;
                }
            }
        }
        let Ok(next) = from.recv() else {
            return;
        };
        todo = match next {
            In::Heard(line) => talk.heard(&line),
            In::Gone(why) => {
                shared.inbox.push(Event::Ended { why });
                return;
            }
            In::Said { words, images } => {
                // Those that are there now: one may have gone since.
                talk.also = super::existing(&options.also, folder);
                talk.say(&words, &images)
            }
            In::Stop => talk.stop(),
            In::Model(model) => {
                talk.set_model(&model);
                Vec::new()
            }
            In::Effort(effort) => {
                talk.set_effort(effort.as_deref());
                Vec::new()
            }
            In::Answer(request, allowed) => talk.answer(&request, allowed),
            In::Servers => talk.ask_servers(),
            In::ChangeServer { key, name, change } => talk.change_server(&key, &name, change),
            // Letting go of `input` is what tells the program to end.
            In::Close => return,
        };
    }
}

/// The models Codex offers, asked of one started for this alone, away
/// from any folder of the user's, and ended as soon as it has said.
/// Blocking.
pub fn offered(program: Option<&(String, Vec<String>)>) -> io::Result<Vec<Model>> {
    let mut options = Options::new(Provider::Codex);
    options.program = program.cloned();
    options.folder = Some(std::env::temp_dir());
    let mut child = command(&options, &[])?.spawn()?;
    let pid = child.id();
    let (Some(mut input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
        return Err(io::Error::other("Codex has nothing to write to"));
    };
    let (lines, hearing) = mpsc::channel();
    thread::spawn(move || {
        for line in BufReader::new(output).lines().map_while(Result::ok) {
            if lines.send(line).is_err() {
                return;
            }
        }
    });
    // Only the greeting and the models: no thread is asked for.
    let mut talk = Talk::new(&options).models_only();
    let mut found = None;
    let mut todo = talk.begin();
    let deadline = std::time::Instant::now() + MODELS_TIMEOUT;
    'talk: loop {
        for done in todo.drain(..) {
            match done {
                Do::Write(line) => {
                    let wrote = input
                        .write_all(line.as_bytes())
                        .and_then(|()| input.write_all(b"\n"))
                        .and_then(|()| input.flush());
                    if wrote.is_err() {
                        break 'talk;
                    }
                }
                Do::Say(Event::Models(models)) => {
                    found = Some(Ok(models));
                    break 'talk;
                }
                Do::End(why) => {
                    found = Some(Err(io::Error::other(why)));
                    break 'talk;
                }
                Do::Say(_) => {}
            }
        }
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        match hearing.recv_timeout(left) {
            Ok(line) => todo = talk.heard(&line),
            Err(_) => break,
        }
    }
    drop(input);
    super::claude::end(pid);
    child.kill().ok();
    child.wait().ok();
    found.unwrap_or_else(|| Err(io::Error::other("Codex did not say which models it has")))
}

#[cfg(test)]
mod tests;
