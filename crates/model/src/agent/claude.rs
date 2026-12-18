//! Claude Code, as the user has it: the `claude` program, run in the open
//! folder for as long as a conversation lasts, with their sign-in and
//! settings.
//!
//! It is talked to in its streaming JSON (`--input-format stream-json
//! --output-format stream-json`), a message a line each way. The words of
//! a block come in pieces, then whole while the block is still open, so
//! the whole replaces the pieces. What a subagent says and does is left
//! out. A tool the user's settings do not allow asks through here
//! (`--permission-prompt-tool stdio`): nothing is ever allowed that was
//! not asked about. The tools that ask in screens of the terminal's own
//! are turned off, as nothing here could answer them.

use std::{
    collections::{HashMap, VecDeque},
    io::{self, BufRead, BufReader, Write},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

use serde_json::{Value, json};

use super::{Event, Image, Inbox, Model, Options, Provider, locked, shown_answer, tool};

/// The tools that ask the user in the terminal's own screens.
const TERMINAL_TOOLS: &str = "AskUserQuestion,EnterPlanMode,ExitPlanMode";
/// The key of the request for what Claude Code offers, which its answer
/// carries back.
const INITIALIZE: &str = "norma-initialize";
/// How many of its last lines of errors an ending that failed says.
const ERROR_LINES: usize = 8;
/// How long, at most, an ending waits for the last of its errors to be read.
const ERRORS_WAIT: Duration = Duration::from_secs(1);
/// How long the models are waited for when only they are asked for.
const MODELS_TIMEOUT: Duration = Duration::from_secs(30);

/// What is said when the program is not there.
pub const NOT_INSTALLED: &str = "Claude Code is not installed, or not where programs are looked for. \
     Install it and sign in (run `claude` once in a terminal), then try again.";

// ---- The wire ----

/// Reads what one `claude` writes, in order.
#[derive(Default)]
pub(crate) struct Wire {
    /// The words of the block that is open, so far.
    words: String,
    /// The message being streamed.
    message: Option<String>,
    /// The key of the block that is open, when it is one of words.
    open: Option<String>,
    /// Counts the blocks that came whole with no pieces before them.
    whole: u64,
}

/// What a line says.
#[derive(Debug, PartialEq)]
pub(crate) enum Heard {
    Event(Event),
    /// A tool asks the user's leave: the request, the tool's use and what
    /// it was given, which the answer hands back.
    Asked {
        request: String,
        id: String,
        name: String,
        input: Value,
    },
    /// A request nothing here answers, which is refused so that Claude
    /// Code never waits on it.
    Unknown {
        request: String,
    },
}

fn text<'a>(value: &'a Value, field: &str) -> Option<&'a str> {
    value.get(field).and_then(Value::as_str)
}

impl Wire {
    /// What a line of output says; nothing for a line that is no JSON
    /// object, or says nothing a conversation shows.
    pub(crate) fn read(&mut self, line: &str) -> Vec<Heard> {
        let Ok(said) = serde_json::from_str::<Value>(line) else {
            return Vec::new();
        };
        let kind = text(&said, "type").unwrap_or("");
        match kind {
            "control_response" => return offer(said.get("response")),
            "control_request" => {
                return match text(&said, "request_id") {
                    Some(request) => vec![asked(request, said.get("request"))],
                    None => Vec::new(),
                };
            }
            "control_cancel_request" => {
                return text(&said, "request_id")
                    .map(|request| {
                        Heard::Event(Event::Withdrawn {
                            request: request.to_string(),
                        })
                    })
                    .into_iter()
                    .collect();
            }
            _ => {}
        }
        // What a subagent says and does is its own.
        if text(&said, "parent_tool_use_id").is_some() {
            return Vec::new();
        }
        let events = match kind {
            "system" if text(&said, "subtype") == Some("init") => text(&said, "model")
                .map(|model| Event::Started {
                    model: model.to_string(),
                    conversation: text(&said, "session_id").map(str::to_string),
                })
                .into_iter()
                .collect(),
            // A skill or plugin was added or taken away meanwhile.
            "system" if text(&said, "subtype") == Some("commands_changed") => {
                commands(said.get("commands")).into_iter().collect()
            }
            "stream_event" => self.streamed(said.get("event")),
            "assistant" => self.whole(said.get("message")),
            "user" => answers(said.get("message")),
            "result" => vec![ended(&said)],
            _ => Vec::new(),
        };
        events.into_iter().map(Heard::Event).collect()
    }

    fn streamed(&mut self, streamed: Option<&Value>) -> Vec<Event> {
        let Some(streamed) = streamed else {
            return Vec::new();
        };
        match text(streamed, "type") {
            Some("message_start") => {
                self.message = streamed
                    .get("message")
                    .and_then(|message| text(message, "id"))
                    .map(str::to_string);
                self.open = None;
            }
            Some("content_block_start") => {
                self.words.clear();
                let is_words = streamed
                    .get("content_block")
                    .and_then(|block| text(block, "type"))
                    == Some("text");
                self.open = is_words.then(|| {
                    let message = self.message.as_deref().unwrap_or("");
                    let index = streamed.get("index").and_then(Value::as_u64).unwrap_or(0);
                    format!("{message}/{index}")
                });
            }
            Some("content_block_delta") => {
                let more = streamed.get("delta").and_then(|delta| text(delta, "text"));
                if let (Some(open), Some(more)) = (&self.open, more)
                    && !more.is_empty()
                {
                    self.words.push_str(more);
                    return vec![Event::Said {
                        block: open.clone(),
                        text: self.words.clone(),
                    }];
                }
            }
            Some("content_block_stop") => self.open = None,
            _ => {}
        }
        Vec::new()
    }

    fn whole(&mut self, whole: Option<&Value>) -> Vec<Event> {
        let Some(whole) = whole else {
            return Vec::new();
        };
        let id = text(whole, "id");
        let mut events = Vec::new();
        for block in blocks(whole) {
            match text(block, "type") {
                Some("text") => {
                    let Some(words) = text(block, "text").filter(|words| !words.is_empty()) else {
                        continue;
                    };
                    // The block that is open is the one this is the whole
                    // of; any other came with no pieces before it.
                    let block = match &self.open {
                        Some(open) if id.is_some() && id == self.message.as_deref() => open.clone(),
                        _ => {
                            self.whole += 1;
                            format!("{}/whole-{}", id.unwrap_or(""), self.whole)
                        }
                    };
                    events.push(Event::Said {
                        block,
                        text: words.to_string(),
                    });
                }
                Some("tool_use") => {
                    if let (Some(used), Some(name)) = (text(block, "id"), text(block, "name")) {
                        let input = block.get("input").unwrap_or(&Value::Null);
                        events.push(Event::ToolUsed(tool(used, name, input)));
                    }
                }
                _ => {}
            }
        }
        events
    }
}

fn blocks(message: &Value) -> impl Iterator<Item = &Value> {
    message
        .get("content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

/// What the tools of a turn answered.
fn answers(answered: Option<&Value>) -> Vec<Event> {
    let Some(answered) = answered else {
        return Vec::new();
    };
    blocks(answered)
        .filter(|block| text(block, "type") == Some("tool_result"))
        .filter_map(|block| {
            let id = text(block, "tool_use_id")?;
            let content = block.get("content");
            let answer = match content.and_then(Value::as_array) {
                Some(parts) => parts
                    .iter()
                    .filter_map(|part| text(part, "text"))
                    .collect::<Vec<_>>()
                    .join("\n"),
                None => content.and_then(Value::as_str).unwrap_or("").to_string(),
            };
            Some(Event::ToolAnswered {
                id: id.to_string(),
                text: shown_answer(&answer),
                failed: block.get("is_error").and_then(Value::as_bool) == Some(true),
            })
        })
        .collect()
}

fn ended(result: &Value) -> Event {
    if result.get("is_error").and_then(Value::as_bool) != Some(true) {
        return Event::TurnEnded { failure: None };
    }
    let errors = result
        .get("errors")
        .and_then(Value::as_array)
        .map(|errors| {
            errors
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join("\n")
        })
        .filter(|errors| !errors.is_empty());
    let failure = text(result, "result")
        .map(str::to_string)
        .or(errors)
        .or_else(|| text(result, "subtype").map(str::to_string))
        .unwrap_or_default();
    Event::TurnEnded {
        failure: Some(failure),
    }
}

fn asked(request: &str, asked: Option<&Value>) -> Heard {
    let request = request.to_string();
    let Some(asked) = asked else {
        return Heard::Unknown { request };
    };
    match (
        text(asked, "subtype"),
        text(asked, "tool_name"),
        asked.get("input"),
    ) {
        (Some("can_use_tool"), Some(name), Some(input)) if input.is_object() => Heard::Asked {
            id: text(asked, "tool_use_id").unwrap_or(&request).to_string(),
            request,
            name: name.to_string(),
            input: input.clone(),
        },
        _ => Heard::Unknown { request },
    }
}

/// The commands and the models Claude Code says it offers, in its answer
/// to [`INITIALIZE`]: the commands first.
fn offer(answered: Option<&Value>) -> Vec<Heard> {
    let Some(answered) = answered else {
        return Vec::new();
    };
    if text(answered, "request_id") != Some(INITIALIZE) {
        return Vec::new();
    }
    let body = answered.get("response");
    let commands = commands(body.and_then(|body| body.get("commands")));
    let models = models(body.and_then(|body| body.get("models")));
    commands
        .into_iter()
        .chain(models)
        .map(Heard::Event)
        .collect()
}

/// The commands in a list Claude Code wrote, but those it keeps for
/// itself (`__name`).
fn commands(listed: Option<&Value>) -> Option<Event> {
    let commands = listed?
        .as_array()?
        .iter()
        .filter_map(|command| {
            let name = text(command, "name").filter(|name| !name.is_empty())?;
            if name.starts_with("__") || name.contains(char::is_whitespace) {
                return None;
            }
            let aliases = command
                .get("aliases")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .filter(|alias| !alias.is_empty() && !alias.contains(char::is_whitespace))
                .map(str::to_string)
                .collect();
            // The short note where there is one; of a long one, the first
            // line.
            let note = text(command, "menuDescription")
                .or_else(|| text(command, "description"))
                .unwrap_or("")
                .lines()
                .next()
                .unwrap_or("")
                .trim()
                .to_string();
            Some(super::Command {
                name: name.to_string(),
                aliases,
                note,
                hint: text(command, "argumentHint")
                    .unwrap_or("")
                    .trim()
                    .to_string(),
            })
        })
        .collect();
    Some(Event::Commands(commands))
}

/// The models in the answer to [`INITIALIZE`].
fn models(listed: Option<&Value>) -> Option<Event> {
    let models = listed?
        .as_array()?
        .iter()
        .filter_map(|model| {
            let id = text(model, "value").filter(|id| !id.is_empty())?;
            Some(Model {
                provider: Provider::Claude,
                id: id.to_string(),
                name: text(model, "displayName").unwrap_or(id).to_string(),
                note: text(model, "description").unwrap_or("").to_string(),
                resolved: text(model, "resolvedModel").unwrap_or("").to_string(),
                more: model.get("overflow").and_then(Value::as_bool) == Some(true),
            })
        })
        .collect();
    Some(Event::Models(models))
}

// ---- What is written ----

/// What the user says: the pictures first, each whole as base64, then
/// the words, if there are any (a block of no words is refused).
fn message(words: &str, images: &[Image]) -> String {
    let mut content: Vec<Value> = images
        .iter()
        .map(|image| {
            json!({
                "type": "image",
                "source": {
                    "type": "base64",
                    "media_type": image.media_type,
                    "data": image.base64(),
                },
            })
        })
        .collect();
    if !words.is_empty() || content.is_empty() {
        content.push(json!({"type": "text", "text": words}));
    }
    json!({
        "type": "user",
        "message": {"role": "user", "content": content},
    })
    .to_string()
}

fn request(id: &str, request: Value) -> String {
    json!({"type": "control_request", "request_id": id, "request": request}).to_string()
}

fn initialize() -> String {
    request(INITIALIZE, json!({"subtype": "initialize"}))
}

fn answer(request: &str, answer: Value) -> String {
    json!({
        "type": "control_response",
        "response": {"subtype": "success", "request_id": request, "response": answer},
    })
    .to_string()
}

/// Lets a tool run as it was asked.
fn allow(request: &str, input: &Value) -> String {
    answer(request, json!({"behavior": "allow", "updatedInput": input}))
}

/// Refuses a tool, saying why to the model.
fn deny(request: &str, why: &str) -> String {
    answer(request, json!({"behavior": "deny", "message": why}))
}

/// Says that a request is one nothing here knows.
fn refuse(request: &str) -> String {
    json!({
        "type": "control_response",
        "response": {
            "subtype": "error",
            "request_id": request,
            "error": "Not supported by this client",
        },
    })
    .to_string()
}

// ---- The program ----

/// The `claude` program, where it is installed: on the path programs are
/// looked for along, or else where its installers put it (an app started
/// from the Dock is not given the path a terminal has).
pub fn find() -> Option<PathBuf> {
    let names: &[&str] = if cfg!(windows) {
        &["claude.exe", "claude.cmd"]
    } else {
        &["claude"]
    };
    let on_path = std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).collect::<Vec<_>>())
        .unwrap_or_default();
    let home = std::env::home_dir();
    let usual = [".local/bin", ".claude/local", ".npm-global/bin"]
        .into_iter()
        .filter_map(|folder| Some(home.as_ref()?.join(folder)))
        .chain(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
    on_path
        .into_iter()
        .chain(usual)
        .flat_map(|folder| names.iter().map(move |name| folder.join(name)))
        .find(|program| program.is_file())
}

/// The command that runs Claude Code as a conversation is held with it.
fn command(options: &Options) -> io::Result<Command> {
    let (program, first) = match &options.program {
        Some((program, first)) => (PathBuf::from(program), first.clone()),
        None => (
            find().ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, NOT_INSTALLED))?,
            Vec::new(),
        ),
    };
    let mut command = Command::new(program);
    command.args(first).args([
        "--print",
        "--verbose",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--include-partial-messages",
        "--permission-prompt-tool",
        "stdio",
        "--disallowedTools",
        TERMINAL_TOOLS,
    ]);
    if let Some(model) = &options.model {
        command.args(["--model", model]);
    }
    if let Some(resume) = &options.resume {
        command.args(["--resume", resume]);
    }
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
    // No window of its own for a program without one.
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    Ok(command)
}

/// Ends the program `pid` and everything it started.
fn end(pid: u32) {
    // The program leads a process group of its own, named after it.
    // SAFETY: sending a signal touches no memory of this process.
    #[cfg(unix)]
    unsafe {
        libc::kill(-(pid as libc::pid_t), libc::SIGTERM);
    }
    // Elsewhere it ends when what it reads from is closed.
    #[cfg(not(unix))]
    let _ = pid;
}

/// What is written to the program, or the end of writing.
enum Out {
    Line(String),
    /// What the user says, made into a line by the thread that writes:
    /// pictures are long.
    Said {
        words: String,
        images: Vec<Image>,
    },
    Close,
}

struct Shared {
    inbox: Arc<Inbox>,
    /// What each tool that waits for leave was given, by its request.
    asks: Mutex<HashMap<String, Value>>,
    /// The number of the program, once it runs; 0 before.
    pid: AtomicU32,
    /// The program has ended: its number may be something else's by now.
    exited: AtomicBool,
    /// Counts the requests made, to name each.
    requests: AtomicU64,
}

/// A running Claude Code and the conversation held with it.
pub(crate) struct Process {
    out: mpsc::Sender<Out>,
    shared: Arc<Shared>,
}

impl Process {
    /// Starts Claude Code off this thread. That it could not be started
    /// is said as the end of the session.
    pub(crate) fn start(options: Options, inbox: Arc<Inbox>) -> Self {
        let (out, written) = mpsc::channel();
        let shared = Arc::new(Shared {
            inbox,
            asks: Mutex::new(HashMap::new()),
            pid: AtomicU32::new(0),
            exited: AtomicBool::new(false),
            requests: AtomicU64::new(0),
        });
        // What it offers is asked first.
        out.send(Out::Line(initialize())).ok();
        let (running, replies) = (shared.clone(), out.clone());
        let started = thread::Builder::new()
            .name("claude".into())
            .spawn(move || run(&options, &running, written, replies));
        if let Err(error) = started {
            shared.inbox.push(Event::Ended {
                why: error.to_string(),
            });
        }
        Self { out, shared }
    }

    fn write(&self, line: String) {
        self.out.send(Out::Line(line)).ok();
    }

    fn next_request(&self, what: &str) -> String {
        let number = self.shared.requests.fetch_add(1, Ordering::SeqCst) + 1;
        format!("norma-{what}-{number}")
    }

    pub(crate) fn send(&self, words: &str, images: &[Image]) {
        self.out
            .send(Out::Said {
                words: words.to_string(),
                images: images.to_vec(),
            })
            .ok();
    }

    pub(crate) fn interrupt(&self) {
        let id = self.next_request("stop");
        self.write(request(&id, json!({"subtype": "interrupt"})));
    }

    pub(crate) fn set_model(&self, model: &str) {
        let id = self.next_request("model");
        self.write(request(
            &id,
            json!({"subtype": "set_model", "model": model}),
        ));
    }

    pub(crate) fn answer(&self, request: &str, allowed: bool) {
        // A question is answered once.
        let Some(input) = locked(&self.shared.asks).remove(request) else {
            return;
        };
        self.write(if allowed {
            allow(request, &input)
        } else {
            deny(request, "The user refused this.")
        });
    }
}

impl Drop for Process {
    /// Ends Claude Code and everything it started. Does not wait for it.
    fn drop(&mut self) {
        self.interrupt();
        self.out.send(Out::Close).ok();
        let pid = self.shared.pid.load(Ordering::SeqCst);
        if pid != 0 && !self.shared.exited.load(Ordering::SeqCst) {
            end(pid);
        }
    }
}

/// Runs Claude Code to its end: starts it, has what it writes read on a
/// thread of its own, and writes to it what is handed over.
fn run(
    options: &Options,
    shared: &Arc<Shared>,
    written: mpsc::Receiver<Out>,
    replies: mpsc::Sender<Out>,
) {
    let spawned = command(options).and_then(|mut command| command.spawn());
    let mut child = match spawned {
        Ok(child) => child,
        Err(error) => {
            let why = match error.kind() {
                io::ErrorKind::NotFound => NOT_INSTALLED.to_string(),
                _ => format!("Claude Code could not be started: {error}"),
            };
            shared.inbox.push(Event::Ended { why });
            return;
        }
    };
    shared.pid.store(child.id(), Ordering::SeqCst);
    // Nobody may be listening any more by the time it has started.
    if shared.inbox.is_closed() {
        end(child.id());
    }
    let (Some(mut input), Some(output), Some(errors)) =
        (child.stdin.take(), child.stdout.take(), child.stderr.take())
    else {
        return;
    };
    let last_errors = Arc::new(Mutex::new(VecDeque::new()));
    let keeping = last_errors.clone();
    // Says when all the program wrote to its errors has been kept, so its
    // end is not said before the reason for it is read.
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
        hear(
            child,
            output,
            &hearing,
            &replies,
            &last_errors,
            &errors_done,
        )
    });
    for out in written {
        let line = match out {
            Out::Line(line) => line,
            Out::Said { words, images } => message(&words, &images),
            Out::Close => break,
        };
        let wrote = input
            .write_all(line.as_bytes())
            .and_then(|()| input.write_all(b"\n"))
            .and_then(|()| input.flush());
        // It ended under the write: its end is said by the hearing.
        if wrote.is_err() {
            break;
        }
    }
    // Letting go of `input` here is what tells the program to end.
}

/// Reads what the program writes until it ends, and says that it did.
fn hear(
    mut child: Child,
    output: impl io::Read,
    shared: &Shared,
    replies: &mpsc::Sender<Out>,
    last_errors: &Mutex<VecDeque<String>>,
    errors_done: &mpsc::Receiver<()>,
) {
    let mut wire = Wire::default();
    let reply = |line: String| {
        replies.send(Out::Line(line)).ok();
    };
    for line in BufReader::new(output).lines().map_while(Result::ok) {
        for heard in wire.read(&line) {
            match heard {
                Heard::Event(event) => shared.inbox.push(event),
                Heard::Unknown { request } => reply(refuse(&request)),
                Heard::Asked { request, name, .. }
                    if TERMINAL_TOOLS.split(',').any(|tool| tool == name) =>
                {
                    reply(deny(
                        &request,
                        "This chat has no screen for this tool: ask in the words of your answer instead.",
                    ));
                }
                Heard::Asked {
                    request,
                    id,
                    name,
                    input,
                } => {
                    let tool = tool(&id, &name, &input);
                    locked(&shared.asks).insert(request.clone(), input);
                    shared.inbox.push(Event::Asked {
                        request,
                        tool,
                        leave: super::Asks::Once,
                    });
                }
            }
        }
    }
    child.wait().ok();
    shared.exited.store(true, Ordering::SeqCst);
    replies.send(Out::Close).ok();
    // The errors are read on a thread of their own, which may not have
    // caught up yet; something the program started may keep them open
    // after it ended, so not for long.
    errors_done.recv_timeout(ERRORS_WAIT).ok();
    let why = locked(last_errors)
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join("\n");
    shared.inbox.push(Event::Ended {
        why: why.trim().to_string(),
    });
}

/// What Claude Code offers, as one started away from any folder of the
/// user's says it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Offered {
    pub models: Vec<Model>,
    /// Its own commands and the user's: not those of a folder, which only
    /// one started there knows.
    pub commands: Vec<super::Command>,
}

/// The models and the commands Claude Code offers, asked of one started
/// for this alone, away from any folder of the user's, and ended as soon
/// as it has said. Blocking.
pub fn offered(program: Option<&(String, Vec<String>)>) -> io::Result<Offered> {
    let mut options = Options::new(Provider::Claude);
    options.program = program.cloned();
    options.folder = Some(std::env::temp_dir());
    let mut child = command(&options)?.spawn()?;
    let pid = child.id();
    let (Some(mut input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
        return Err(io::Error::other("Claude Code has nothing to write to"));
    };
    let (found, finding) = mpsc::channel();
    thread::spawn(move || {
        let mut wire = Wire::default();
        let mut commands = Vec::new();
        for line in BufReader::new(output).lines().map_while(Result::ok) {
            for heard in wire.read(&line) {
                match heard {
                    // Said before the models, in the same answer.
                    Heard::Event(Event::Commands(said)) => commands = said,
                    Heard::Event(Event::Models(models)) => {
                        found.send(Offered { models, commands }).ok();
                        return;
                    }
                    _ => {}
                }
            }
        }
    });
    let asked = input
        .write_all(initialize().as_bytes())
        .and_then(|()| input.write_all(b"\n"))
        .and_then(|()| input.flush());
    let offered = match asked {
        Ok(()) => finding
            .recv_timeout(MODELS_TIMEOUT)
            .map_err(|_| io::Error::other("Claude Code did not say which models it has")),
        Err(error) => Err(error),
    };
    drop(input);
    end(pid);
    child.kill().ok();
    child.wait().ok();
    offered
}

#[cfg(test)]
mod tests {
    use super::*;

    fn events(wire: &mut Wire, lines: &[&str]) -> Vec<Event> {
        lines
            .iter()
            .flat_map(|line| wire.read(line))
            .map(|heard| match heard {
                Heard::Event(event) => event,
                other => panic!("{other:?}"),
            })
            .collect()
    }

    fn said(block: &str, text: &str) -> Event {
        Event::Said {
            block: block.to_string(),
            text: text.to_string(),
        }
    }

    // The lines below are as Claude Code 2.1 wrote them, cut down to what
    // is read, with made-up ids.

    #[test]
    fn a_turn_starts_with_its_model() {
        let mut wire = Wire::default();
        let heard = events(
            &mut wire,
            &[
                r#"{"type":"system","subtype":"init","cwd":"/work","session_id":"session-1","tools":["Bash"],"model":"claude-haiku-5-5","permissionMode":"default"}"#,
                r#"{"type":"system","subtype":"status","status":"requesting","session_id":"session-1"}"#,
                r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed"}}"#,
            ],
        );
        assert_eq!(
            heard,
            [Event::Started {
                model: "claude-haiku-5-5".to_string(),
                conversation: Some("session-1".to_string()),
            }]
        );
    }

    #[test]
    fn words_come_in_pieces_then_whole() {
        let mut wire = Wire::default();
        let heard = events(
            &mut wire,
            &[
                r#"{"type":"stream_event","event":{"type":"message_start","message":{"model":"claude-haiku-5-5","id":"msg_1","role":"assistant","content":[]}},"parent_tool_use_id":null}"#,
                // What it thinks is not shown.
                r#"{"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":"","signature":""}}}"#,
                r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"hm"}}}"#,
                r#"{"type":"stream_event","event":{"type":"content_block_stop","index":0}}"#,
                r#"{"type":"stream_event","event":{"type":"content_block_start","index":1,"content_block":{"type":"text","text":""}}}"#,
                r#"{"type":"stream_event","event":{"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"**Ran"}}}"#,
                r#"{"type":"stream_event","event":{"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":" it.**"}}}"#,
                r#"{"type":"assistant","message":{"model":"claude-haiku-5-5","id":"msg_1","role":"assistant","content":[{"type":"text","text":"**Ran it.**"}]},"parent_tool_use_id":null}"#,
                r#"{"type":"stream_event","event":{"type":"content_block_stop","index":1}}"#,
                r#"{"type":"stream_event","event":{"type":"message_stop"}}"#,
                r#"{"type":"result","subtype":"success","is_error":false,"result":"**Ran it.**","stop_reason":"end_turn"}"#,
            ],
        );
        assert_eq!(
            heard,
            [
                said("msg_1/1", "**Ran"),
                said("msg_1/1", "**Ran it.**"),
                // The whole is the same block, not one more.
                said("msg_1/1", "**Ran it.**"),
                Event::TurnEnded { failure: None },
            ]
        );
    }

    #[test]
    fn words_that_come_whole_alone_are_blocks_of_their_own() {
        let mut wire = Wire::default();
        let line = r#"{"type":"assistant","message":{"id":"msg_2","content":[{"type":"text","text":"one"},{"type":"text","text":"two"}]}}"#;
        assert_eq!(
            events(&mut wire, &[line]),
            [said("msg_2/whole-1", "one"), said("msg_2/whole-2", "two")]
        );
    }

    #[test]
    fn a_tool_is_used_asks_and_answers() {
        let mut wire = Wire::default();
        let used = wire.read(
            r#"{"type":"assistant","message":{"id":"msg_1","content":[{"type":"tool_use","id":"toolu_1","name":"Bash","input":{"command":"echo hi > a.txt","description":"Write hi"},"caller":{"type":"direct"}}]},"parent_tool_use_id":null}"#,
        );
        let [Heard::Event(Event::ToolUsed(tool))] = used.as_slice() else {
            panic!("{used:?}");
        };
        assert_eq!(
            (tool.id.as_str(), tool.name.as_str(), tool.summary.as_str()),
            ("toolu_1", "Bash", "echo hi > a.txt")
        );

        let asked = wire.read(
            r#"{"type":"control_request","request_id":"request-1","request":{"subtype":"can_use_tool","tool_name":"Bash","display_name":"Bash","input":{"command":"echo hi > a.txt","description":"Write hi"},"permission_suggestions":[],"tool_use_id":"toolu_1"}}"#,
        );
        let [
            Heard::Asked {
                request,
                id,
                name,
                input,
            },
        ] = asked.as_slice()
        else {
            panic!("{asked:?}");
        };
        assert_eq!(
            (request.as_str(), id.as_str(), name.as_str()),
            ("request-1", "toolu_1", "Bash")
        );
        // It runs as it was asked: what it was given is handed back.
        let allowed: Value = serde_json::from_str(&allow(request, input)).unwrap();
        assert_eq!(allowed["type"], "control_response");
        assert_eq!(allowed["response"]["subtype"], "success");
        assert_eq!(allowed["response"]["request_id"], "request-1");
        assert_eq!(allowed["response"]["response"]["behavior"], "allow");
        assert_eq!(
            allowed["response"]["response"]["updatedInput"]["command"],
            "echo hi > a.txt"
        );
        let denied: Value = serde_json::from_str(&deny(request, "No.")).unwrap();
        assert_eq!(denied["response"]["response"]["behavior"], "deny");
        assert_eq!(denied["response"]["response"]["message"], "No.");

        let answered = events(
            &mut wire,
            &[
                r#"{"type":"user","message":{"role":"user","content":[{"tool_use_id":"toolu_1","type":"tool_result","content":"(Bash completed with no output)","is_error":false}]},"parent_tool_use_id":null}"#,
                r#"{"type":"user","message":{"role":"user","content":[{"tool_use_id":"toolu_2","type":"tool_result","content":[{"type":"text","text":"line 1"},{"type":"text","text":"line 2"}],"is_error":true}]}}"#,
            ],
        );
        assert_eq!(
            answered,
            [
                Event::ToolAnswered {
                    id: "toolu_1".to_string(),
                    text: "(Bash completed with no output)".to_string(),
                    failed: false,
                },
                Event::ToolAnswered {
                    id: "toolu_2".to_string(),
                    text: "line 1\nline 2".to_string(),
                    failed: true,
                },
            ]
        );
    }

    #[test]
    fn requests_nothing_here_answers_are_told_apart() {
        let mut wire = Wire::default();
        assert_eq!(
            wire.read(r#"{"type":"control_request","request_id":"r-2","request":{"subtype":"hook_callback"}}"#),
            [Heard::Unknown {
                request: "r-2".to_string()
            }]
        );
        let refused: Value = serde_json::from_str(&refuse("r-2")).unwrap();
        assert_eq!(refused["response"]["subtype"], "error");
        assert_eq!(refused["response"]["request_id"], "r-2");
        assert_eq!(
            events(
                &mut wire,
                &[r#"{"type":"control_cancel_request","request_id":"r-3"}"#]
            ),
            [Event::Withdrawn {
                request: "r-3".to_string()
            }]
        );
    }

    #[test]
    fn a_turn_that_is_stopped_or_fails_says_so() {
        let mut wire = Wire::default();
        let heard = events(
            &mut wire,
            &[
                r#"{"type":"control_response","response":{"subtype":"success","request_id":"norma-stop-1","response":{"still_queued":[]}}}"#,
                r#"{"type":"user","message":{"role":"user","content":[{"type":"text","text":"[Request interrupted by user]"}]},"parent_tool_use_id":null}"#,
                r#"{"type":"result","subtype":"error_during_execution","is_error":true,"stop_reason":null,"errors":["[ede_diagnostic] result_type=user"]}"#,
                r#"{"type":"result","subtype":"success","is_error":true,"result":"Credit balance is too low"}"#,
            ],
        );
        assert_eq!(
            heard,
            [
                Event::TurnEnded {
                    failure: Some("[ede_diagnostic] result_type=user".to_string())
                },
                Event::TurnEnded {
                    failure: Some("Credit balance is too low".to_string())
                },
            ]
        );
    }

    #[test]
    fn what_a_subagent_says_is_left_out() {
        let mut wire = Wire::default();
        let line = r#"{"type":"assistant","message":{"id":"msg_9","content":[{"type":"text","text":"inner"}]},"parent_tool_use_id":"toolu_7"}"#;
        assert_eq!(wire.read(line), []);
        assert_eq!(wire.read("not json"), []);
        assert_eq!(wire.read("[1, 2]"), []);
        assert_eq!(wire.read(""), []);
    }

    #[test]
    fn the_models_it_offers() {
        let mut wire = Wire::default();
        let line = r#"{"type":"control_response","response":{"subtype":"success","request_id":"norma-initialize","response":{"commands":[],"models":[{"value":"default","resolvedModel":"claude-opus-5-5","displayName":"Default (recommended)","description":"Opus 5.5 · For complex work"},{"value":"haiku","resolvedModel":"claude-haiku-5-5","displayName":"Haiku 5.5","description":"Fastest"},{"value":"claude-opus-4-6","displayName":"Opus 4.6","overflow":true},{"displayName":"No value"}]}}}"#;
        let heard = events(&mut wire, &[line]);
        let [Event::Commands(commands), Event::Models(models)] = heard.as_slice() else {
            panic!("{heard:?}");
        };
        assert!(commands.is_empty());
        let shown: Vec<_> = models
            .iter()
            .map(|model| {
                (
                    model.id.as_str(),
                    model.name.as_str(),
                    model.resolved.as_str(),
                    model.more,
                )
            })
            .collect();
        assert_eq!(
            shown,
            [
                ("default", "Default (recommended)", "claude-opus-5-5", false),
                ("haiku", "Haiku 5.5", "claude-haiku-5-5", false),
                ("claude-opus-4-6", "Opus 4.6", "", true),
            ]
        );
        assert_eq!(models[0].note, "Opus 5.5 · For complex work");
        // The answer to any other request is not an offer.
        let other = r#"{"type":"control_response","response":{"subtype":"success","request_id":"norma-model-2","response":{}}}"#;
        assert_eq!(wire.read(other), []);
    }

    #[test]
    fn what_is_written_is_a_line_each() {
        for line in [
            message("two\nlines \"quoted\"", &[]),
            initialize(),
            request("norma-stop-1", json!({"subtype": "interrupt"})),
        ] {
            assert!(!line.contains('\n'), "{line}");
            serde_json::from_str::<Value>(&line).unwrap();
        }
        let sent: Value = serde_json::from_str(&message("hello", &[])).unwrap();
        assert_eq!(sent["type"], "user");
        assert_eq!(sent["message"]["content"][0]["text"], "hello");
    }

    fn picture() -> Image {
        Image {
            media_type: "image/png".to_string(),
            bytes: std::sync::Arc::from(&b"\x89PNG\r\n\x1a\n\xff"[..]),
        }
    }

    #[test]
    fn a_picture_is_said_before_the_words_as_base64() {
        // As Claude Code 2.1.348 took it, and said what was in the picture.
        let line = message("what is this?", &[picture()]);
        assert!(!line.contains('\n'), "{line}");
        let sent: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(
            sent["message"]["content"],
            json!([
                {
                    "type": "image",
                    "source": {
                        "type": "base64",
                        "media_type": "image/png",
                        "data": "iVBORw0KGgr/",
                    },
                },
                {"type": "text", "text": "what is this?"},
            ])
        );
        // A picture with no words is said alone.
        let sent: Value = serde_json::from_str(&message("", &[picture()])).unwrap();
        let content = sent["message"]["content"].as_array().unwrap();
        assert_eq!(content.len(), 1);
        assert_eq!(content[0]["type"], "image");
    }

    #[cfg(unix)]
    #[test]
    fn the_program_is_written_a_picture() {
        use super::super::Session;
        // Says whether the message it read had a picture in it, in
        // whichever order its fields were written.
        let script = r#"
while IFS= read -r line; do
  case "$line" in
    *'"type":"image"'*'"data":"iVBORw0KGgr/"'*|*'"data":"iVBORw0KGgr/"'*'"type":"image"'*) echo '{"type":"assistant","message":{"id":"m1","content":[{"type":"text","text":"a picture"}]}}'; echo '{"type":"result","subtype":"success","is_error":false}' ;;
    *'"type":"user"'*) echo '{"type":"assistant","message":{"id":"m2","content":[{"type":"text","text":"only words"}]}}'; echo '{"type":"result","subtype":"success","is_error":false}' ;;
  esac
done
"#;
        let (wake, woken) = mpsc::channel();
        let session = Session::start(stand_in(script), move || {
            wake.send(()).ok();
        });
        let turn_ended = |events: &[Event]| {
            events
                .iter()
                .any(|event| matches!(event, Event::TurnEnded { .. }))
        };
        session.send("look", &[picture()]);
        let heard = wait_for(&session, &woken, turn_ended);
        assert!(
            matches!(&heard[0], Event::Said { text, .. } if text == "a picture"),
            "{heard:?}"
        );
        session.send("and now", &[]);
        let heard = wait_for(&session, &woken, turn_ended);
        assert!(
            matches!(&heard[0], Event::Said { text, .. } if text == "only words"),
            "{heard:?}"
        );
    }

    /// A stand-in for Claude Code: a shell script that answers what it
    /// reads as Claude Code would.
    #[cfg(unix)]
    fn stand_in(script: &str) -> Options {
        let mut options = Options::new(Provider::Claude);
        options.program = Some((
            "/bin/sh".to_string(),
            vec!["-c".to_string(), script.to_string()],
        ));
        options
    }

    #[cfg(unix)]
    fn wait_for(
        session: &super::super::Session,
        woken: &mpsc::Receiver<()>,
        mut done: impl FnMut(&[Event]) -> bool,
    ) -> Vec<Event> {
        let mut events = Vec::new();
        let start = std::time::Instant::now();
        while !done(&events) {
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "waited too long; heard {events:?}"
            );
            woken.recv_timeout(Duration::from_millis(50)).ok();
            events.extend(session.take_events());
        }
        events
    }

    #[cfg(unix)]
    #[test]
    fn a_conversation_with_the_program() {
        use super::super::Session;
        // Answers a message with a tool that asks leave, then says what
        // it was answered, and ends its turn.
        let script = r#"
while IFS= read -r line; do
  case "$line" in
    *'"initialize"'*) echo '{"type":"control_response","response":{"subtype":"success","request_id":"norma-initialize","response":{"models":[{"value":"default","displayName":"Default"}]}}}' ;;
    *'"type":"user"'*)
      echo '{"type":"system","subtype":"init","session_id":"s-1","model":"stand-in-1"}'
      echo '{"type":"control_request","request_id":"ask-1","request":{"subtype":"can_use_tool","tool_name":"Bash","input":{"command":"ls"},"tool_use_id":"toolu_1"}}'
      echo '{"type":"control_request","request_id":"odd-1","request":{"subtype":"something_new"}}' ;;
    *'"behavior":"allow"'*) echo '{"type":"assistant","message":{"id":"m1","content":[{"type":"text","text":"allowed"}]}}'; echo '{"type":"result","subtype":"success","is_error":false}' ;;
    *'"behavior":"deny"'*) echo '{"type":"assistant","message":{"id":"m1","content":[{"type":"text","text":"denied"}]}}'; echo '{"type":"result","subtype":"success","is_error":false}' ;;
    *'"error":"Not supported by this client"'*) echo '{"type":"assistant","message":{"id":"m0","content":[{"type":"text","text":"refused odd-1"}]}}' ;;
    *'"interrupt"'*) echo '{"type":"result","subtype":"error_during_execution","is_error":true,"errors":["stopped"]}' ;;
  esac
done
echo 'bye' >&2
"#;
        let (wake, woken) = mpsc::channel();
        let session = Session::start(stand_in(script), move || {
            wake.send(()).ok();
        });
        let offered = wait_for(&session, &woken, |events| !events.is_empty());
        assert!(matches!(
            offered.as_slice(),
            [Event::Models(models)] if models[0].id == "default"
        ));

        session.send("list the files", &[]);
        let heard = wait_for(&session, &woken, |events| {
            events
                .iter()
                .any(|event| matches!(event, Event::Asked { .. }))
                && events
                    .iter()
                    .any(|event| matches!(event, Event::Said { .. }))
        });
        assert!(matches!(&heard[0], Event::Started { model, conversation }
            if model == "stand-in-1" && conversation.as_deref() == Some("s-1")));
        let Some(Event::Asked { request, tool, .. }) = heard
            .iter()
            .find(|event| matches!(event, Event::Asked { .. }))
        else {
            panic!("{heard:?}");
        };
        assert_eq!((request.as_str(), tool.summary.as_str()), ("ask-1", "ls"));
        // What nothing here knows was refused by itself.
        assert!(
            heard.contains(&said("m0/whole-1", "refused odd-1")),
            "{heard:?}"
        );

        session.answer("ask-1", true);
        // Answered once: a second answer is not sent.
        session.answer("ask-1", false);
        let heard = wait_for(&session, &woken, |events| {
            events
                .iter()
                .any(|event| matches!(event, Event::TurnEnded { .. }))
        });
        assert_eq!(
            heard,
            [
                said("m1/whole-2", "allowed"),
                Event::TurnEnded { failure: None }
            ]
        );

        session.stop();
        let heard = wait_for(&session, &woken, |events| !events.is_empty());
        assert_eq!(
            heard,
            [Event::TurnEnded {
                failure: Some("stopped".to_string())
            }]
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_program_that_ends_says_why() {
        use super::super::Session;
        let (wake, woken) = mpsc::channel();
        let session = Session::start(stand_in("echo 'not signed in' >&2; exit 3"), move || {
            wake.send(()).ok();
        });
        let heard = wait_for(&session, &woken, |events| !events.is_empty());
        assert_eq!(
            heard,
            [Event::Ended {
                why: "not signed in".to_string()
            }]
        );

        // One that is not there says how to get it.
        let mut options = Options::new(Provider::Claude);
        options.program = Some(("/no/such/claude".to_string(), Vec::new()));
        let (wake, woken) = mpsc::channel();
        let session = Session::start(options, move || {
            wake.send(()).ok();
        });
        let heard = wait_for(&session, &woken, |events| !events.is_empty());
        assert_eq!(
            heard,
            [Event::Ended {
                why: NOT_INSTALLED.to_string()
            }]
        );
    }

    #[cfg(unix)]
    #[test]
    fn dropping_the_session_ends_the_program_and_what_it_started() {
        use super::super::Session;
        let folder = std::env::temp_dir().join(format!("norma-claude-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        // The program starts another, and both say they are there.
        // Each becomes its `sleep` (`exec`): one started after the pid was
        // written, as the group is ended, would be missed and live on.
        let script = "sh -c 'echo $$ > child.pid; exec sleep 600' & echo $$ > own.pid; while IFS= read -r line; do :; done; exec sleep 600";
        let mut options = stand_in(script);
        options.folder = Some(folder.clone());
        let session = Session::start(options, || {});
        let read = |name: &str| -> Option<i32> {
            std::fs::read_to_string(folder.join(name))
                .ok()?
                .trim()
                .parse()
                .ok()
        };
        let start = std::time::Instant::now();
        let (own, child) = loop {
            if let (Some(own), Some(child)) = (read("own.pid"), read("child.pid")) {
                break (own, child);
            }
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "the program never started"
            );
            thread::sleep(Duration::from_millis(20));
        };
        // SAFETY: asking whether a process is there touches no memory.
        let alive = |pid: i32| unsafe { libc::kill(pid, 0) } == 0;
        assert!(alive(own) && alive(child));
        drop(session);
        let start = std::time::Instant::now();
        while alive(own) || alive(child) {
            assert!(start.elapsed() < Duration::from_secs(20), "still running");
            thread::sleep(Duration::from_millis(20));
        }
        std::fs::remove_dir_all(&folder).ok();
    }

    #[cfg(unix)]
    #[test]
    fn the_models_and_commands_alone_are_asked_of_a_program_that_is_then_ended() {
        let script = r#"while IFS= read -r line; do case "$line" in *'"initialize"'*) echo '{"type":"control_response","response":{"subtype":"success","request_id":"norma-initialize","response":{"commands":[{"name":"usage","description":"Show usage","argumentHint":"","aliases":["cost"]}],"models":[{"value":"opus","displayName":"Opus"}]}}}' ;; esac; done"#;
        let program = (
            "/bin/sh".to_string(),
            vec!["-c".to_string(), script.to_string()],
        );
        let offered = offered(Some(&program)).unwrap();
        assert_eq!(offered.models.len(), 1);
        assert_eq!(offered.models[0].name, "Opus");
        assert_eq!(offered.commands.len(), 1);
        assert_eq!(offered.commands[0].aliases, ["cost"]);
        let missing = ("/no/such/claude".to_string(), Vec::new());
        assert!(super::offered(Some(&missing)).is_err());
    }

    #[test]
    fn the_commands_it_takes() {
        let mut wire = Wire::default();
        // As Claude Code 2.1 lists them, cut down.
        let line = r#"{"type":"control_response","response":{"subtype":"success","request_id":"norma-initialize","response":{"commands":[{"name":"usage","description":"Show session cost, plan usage","argumentHint":"","aliases":["cost","stats"],"builtin":true},{"name":"advisor","description":"Let Claude consult a stronger model","argumentHint":"[fable|opus|sonnet|off]","builtin":true},{"name":"simplify","description":"Review the changed code for reuse.\nMore lines.","menuDescription":"Clean up the changed code","argumentHint":"[<target>]"},{"name":"__remote-workflow","description":"Kept for itself"},{"name":""},{"description":"No name"}],"models":[]}}}"#;
        let heard = events(&mut wire, &[line]);
        let [Event::Commands(commands), Event::Models(models)] = heard.as_slice() else {
            panic!("{heard:?}");
        };
        assert!(models.is_empty());
        let shown: Vec<_> = commands
            .iter()
            .map(|command| {
                (
                    command.name.as_str(),
                    command.aliases.join(","),
                    command.note.as_str(),
                    command.hint.as_str(),
                )
            })
            .collect();
        assert_eq!(
            shown,
            [
                (
                    "usage",
                    "cost,stats".to_string(),
                    "Show session cost, plan usage",
                    ""
                ),
                (
                    "advisor",
                    String::new(),
                    "Let Claude consult a stronger model",
                    "[fable|opus|sonnet|off]"
                ),
                (
                    "simplify",
                    String::new(),
                    "Clean up the changed code",
                    "[<target>]"
                ),
            ]
        );
        // And again whenever they change.
        let changed = r#"{"type":"system","subtype":"commands_changed","commands":[{"name":"compact","description":"Free up context"}],"session_id":"s-1"}"#;
        let heard = events(&mut wire, &[changed]);
        assert!(matches!(
            heard.as_slice(),
            [Event::Commands(commands)] if commands.len() == 1 && commands[0].name == "compact"
        ));
    }
}
