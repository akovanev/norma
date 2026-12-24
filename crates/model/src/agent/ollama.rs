//! Ollama: the models kept on this machine, served by a program of its
//! own that is asked over HTTP (`ollama serve`, or the Ollama app).
//!
//! A chat that can look: a model here is told the path of the open
//! folder first (as the system) and, if it uses tools, is given three
//! that change nothing ([`super::files`]): listing a folder, reading a
//! file, looking for text, each use asked of the user. A model that
//! uses no tools sees only what is said to it. The server keeps nothing of a
//! conversation, so each turn sends all of it so far. A turn is one
//! request whose answer comes a line of JSON at a time; hanging up is what
//! stops it.

use std::{
    collections::HashSet,
    io,
    net::{Shutdown, TcpStream},
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::Duration,
};

use serde_json::{Value, json};

use super::{
    Asks, Event, Image, Inbox, Leave, Model, Options, Provider, Spent, Use, files, http, locked,
};

/// The port Ollama listens on unless told another.
const PORT: u16 = 11434;

/// Where Ollama is: where `told` says, or where the user's settings say
/// (`OLLAMA_HOST`), or on this machine.
fn address(told: Option<&str>) -> String {
    let from_settings = std::env::var("OLLAMA_HOST").ok();
    let told = told.or(from_settings.as_deref()).unwrap_or("");
    http::address(told, PORT)
}

/// Why Ollama could not be asked, in words for the user.
fn explain(address: &str, error: &io::Error) -> String {
    match error.kind() {
        io::ErrorKind::ConnectionRefused | io::ErrorKind::TimedOut | io::ErrorKind::NotFound => {
            format!(
                "Ollama is not running at {address}. Start it with `ollama serve`, or open the Ollama app."
            )
        }
        _ => format!("Ollama at {address}: {error}"),
    }
}

/// What a server said went wrong, from the body of its answer.
fn refusal(status: u16, body: &str) -> String {
    let said = serde_json::from_str::<Value>(body).ok();
    let error = said
        .as_ref()
        .and_then(|said| said.get("error"))
        .and_then(Value::as_str)
        .map(str::to_string);
    error.unwrap_or_else(|| format!("Ollama answered {status}"))
}

/// Whether what the server refused with says that what it was sent is
/// more than the model takes at once: Ollama 0.40 says "request (6030
/// tokens) exceeds the available context size (512 tokens)" with
/// `truncate` off, and "the prompt is longer than the context length…"
/// with `shift` off too.
fn does_not_fit(refusal: &str) -> bool {
    let refusal = refusal.to_lowercase();
    refusal.contains("context size") || refusal.contains("context length")
}

/// The models Ollama has on this machine. Blocking.
pub fn models(host: Option<&str>) -> Result<Vec<Model>, String> {
    let address = address(host);
    let response = http::send(&address, "GET", "/api/tags", None)
        .map_err(|error| explain(&address, &error))?;
    let status = response.status;
    let body = response.text().map_err(|error| explain(&address, &error))?;
    if status != 200 {
        return Err(refusal(status, &body));
    }
    let said: Value = serde_json::from_str(&body).map_err(|error| error.to_string())?;
    let text = |value: &Value, field: &str| {
        value
            .get(field)
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };
    let mut models: Vec<Model> = said
        .get("models")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|model| {
            let id = text(model, "name");
            if id.is_empty() {
                return None;
            }
            // How big it is and how it was made smaller: "8.2B · Q4_K_M".
            let details = model.get("details").unwrap_or(&Value::Null);
            let note = [
                text(details, "parameter_size"),
                text(details, "quantization_level"),
            ]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
            Some(Model {
                provider: Provider::Ollama,
                // "qwen:latest" is called "qwen".
                name: id.strip_suffix(":latest").unwrap_or(&id).to_string(),
                id,
                note,
                resolved: String::new(),
                more: false,
                // Its models are told to think or not in ways of their
                // own, a model each: no level is offered.
                efforts: Vec::new(),
            })
        })
        .collect();
    models.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(models)
}

struct Shared {
    inbox: Arc<Inbox>,
    address: String,
    model: Mutex<String>,
    /// The folder the user works in: what the model is told of first,
    /// and what its tools look at.
    folder: Mutex<Option<PathBuf>>,
    /// The other folders of the project ([`Options::also`]), which the
    /// model is told of too and its tools look in: never those of a
    /// task of a run, which works in its copy alone.
    also: Mutex<Vec<PathBuf>>,
    /// What the user let the tools do without asking.
    leave: Leave,
    /// The tools may change files: a task of a run ([`Options::writes`]).
    writes: bool,
    /// What no longer fits is refused, not cut ([`Options::whole`]).
    whole: bool,
    /// How many tokens the model is given at once ([`Options::context`]).
    context: Option<u32>,
    /// The most bytes one read gives ([`Options::most_read`]).
    most_read: Option<usize>,
    /// The models that said they use no tools: they are given none.
    without_tools: Mutex<HashSet<String>>,
    /// What was said so far, as the server is sent it: messages of the
    /// user, the model (with the tools it called) and the tools.
    said: Mutex<Vec<Value>>,
    /// The connection of the turn under way, to hang up on.
    turn: Mutex<Option<TcpStream>>,
    /// The use of a tool that waits for the user's leave.
    asking: Mutex<Asking>,
    /// The user answered, or the turn was stopped.
    answered: Condvar,
    /// The turn under way was asked to stop.
    stopped: AtomicBool,
    /// Counts the turns, to name the answer of each.
    turns: AtomicU64,
    /// What the session has spent so far: every answer's counts, by model.
    spent: Mutex<Spent>,
}

#[derive(Default)]
struct Asking {
    request: Option<String>,
    allowed: Option<bool>,
    /// What was allowed is the tool's in the folder from now on: not when
    /// it was allowed by Allow all, which may be turned off.
    keep: bool,
}

/// Counts the uses of tools, to name each: by one conversation after
/// another too, which may be shown as one.
static USES: AtomicU64 = AtomicU64::new(0);

/// How many times in one turn a model is answered by its tools before
/// it has to say something: the last time it is asked, it is given no
/// tools and told to answer. A look through a project is many uses,
/// and none of them waits for the user once its tool is allowed.
/// How long Ollama keeps a worker's model in memory after a request.
const KEEP_ALIVE: &str = "30m";
/// What a worker with tools is told, since all it reads is sent again
/// with every round.
const SPARING: &str = " Everything you read is sent to the model again in every round, \
     so prefer search_text with context, and read_file with from_line and lines, \
     to reading whole files.";
const MOST_ROUNDS: usize = 100;
/// What a model is told when it has used its tools that many times.
const ENOUGH: &str = "(From the editor, not the user: you have used your tools enough for \
                      one turn. Answer now from what you have found, without using tools. \
                      Say so if there is more to look at.)";

/// A conversation with a model of Ollama's.
pub(crate) struct Chat {
    shared: Arc<Shared>,
}

impl Chat {
    pub(crate) fn start(options: Options, inbox: Arc<Inbox>) -> Self {
        Self {
            shared: Arc::new(Shared {
                inbox,
                address: address(options.host.as_deref()),
                model: Mutex::new(options.model.unwrap_or_default()),
                folder: Mutex::new(options.folder),
                also: Mutex::new(match options.writes {
                    true => Vec::new(),
                    false => options.also,
                }),
                leave: options.leave,
                writes: options.writes,
                whole: options.whole,
                context: options.context,
                most_read: options.most_read,
                without_tools: Mutex::new(HashSet::new()),
                said: Mutex::new(
                    options
                        .history
                        .into_iter()
                        .map(|(mine, text)| {
                            json!({"role": if mine { "user" } else { "assistant" }, "content": text})
                        })
                        .collect(),
                ),
                turn: Mutex::new(None),
                asking: Mutex::new(Asking::default()),
                answered: Condvar::new(),
                stopped: AtomicBool::new(false),
                turns: AtomicU64::new(0),
                spent: Mutex::new(Spent::default()),
            }),
        }
    }

    /// Says `words`, with `images`, and has the model answer, on a thread
    /// of its own, which is also where the pictures are made into text.
    pub(crate) fn send(&self, words: &str, images: &[Image]) {
        let shared = self.shared.clone();
        shared.stopped.store(false, Ordering::SeqCst);
        let number = shared.turns.fetch_add(1, Ordering::SeqCst) + 1;
        let turning = shared.clone();
        let (words, images) = (words.to_string(), images.to_vec());
        let started = thread::Builder::new().name("ollama".into()).spawn(move || {
            locked(&turning.said).push(user_message(&words, &images));
            turn(&turning, number);
        });
        if let Err(error) = started {
            shared
                .inbox
                .push(Event::Spent(locked(&shared.spent).clone()));
            shared.inbox.push(Event::TurnEnded {
                failure: Some(error.to_string()),
            });
        }
    }

    pub(crate) fn stop(&self) {
        self.shared.stopped.store(true, Ordering::SeqCst);
        if let Some(turn) = locked(&self.shared.turn).take() {
            turn.shutdown(Shutdown::Both).ok();
        }
        // A turn that waits for the user's leave waits no longer. The
        // lock is taken so that it is not told between looking and
        // waiting.
        let _asking = locked(&self.shared.asking);
        self.shared.answered.notify_all();
    }

    /// The next turns are answered by `model`, which is told all that
    /// was said so far as any other would be.
    pub(crate) fn set_model(&self, model: &str) {
        *locked(&self.shared.model) = model.to_string();
    }

    /// The next requests are told that the user works in `folder`, and
    /// their tools look there.
    pub(crate) fn set_folder(&self, folder: Option<&Path>) {
        *locked(&self.shared.folder) = folder.map(Path::to_path_buf);
    }

    /// The next requests are told that the project has the folders
    /// `also` beside the one the user works in, and their tools look
    /// there too. Not a task of a run's.
    pub(crate) fn set_also(&self, also: &[PathBuf]) {
        if !self.shared.writes {
            *locked(&self.shared.also) = also.to_vec();
        }
    }

    /// Lets the tool that asked by `request` run, or refuses it; allowed,
    /// and with `keep`, the tool may be used in the folder from now on.
    /// An answer to anything but what is asked now is nobody's.
    pub(crate) fn answer(&self, request: &str, allow: bool, keep: bool) {
        let mut asking = locked(&self.shared.asking);
        if asking.request.as_deref() == Some(request) {
            asking.allowed = Some(allow);
            asking.keep = keep;
            self.shared.answered.notify_all();
        }
    }
}

impl Drop for Chat {
    fn drop(&mut self) {
        self.stop();
    }
}

/// What a model is told of the folder the user works in: its path, and
/// what it can do there, so that it neither makes up what is in it nor
/// says it can't look; and of the project's other folders, `also`, each
/// by its path in full, which is how its tools reach them.
fn system(folder: &Path, also: &[PathBuf], tools: bool, writes: bool, worker: bool) -> String {
    let can = if tools && writes {
        "You can list its folders, read its files and search them, and \
         change its files (edit_file, write_file, create_file) with your \
         tools, which the user is asked to allow; you cannot run \
         commands. Paths are from that folder on. Read a file before you \
         change it."
    } else if tools {
        "You can list its folders, read its files and search them with \
         your tools, which the user is asked to allow; you \
         cannot change anything or run commands. Paths are from that \
         folder on."
    } else {
        "You cannot read its files or run commands: you see only what the \
         user writes to you."
    };
    let sparing = if tools && worker { SPARING } else { "" };
    let others = if also.is_empty() {
        String::new()
    } else {
        let named = also
            .iter()
            .map(|other| other.display().to_string())
            .collect::<Vec<_>>()
            .join(", ");
        let (these, reach) = match also.len() {
            1 => ("this folder", "Give a path in it in full"),
            _ => ("these folders", "Give a path in one of them in full"),
        };
        let reach = if tools {
            format!(
                " {reach}; a search with no path looks through {} alone.",
                folder.display()
            )
        } else {
            String::new()
        };
        format!(" The project also has {these}: {named}.{reach}")
    };
    format!(
        "The user is working in the folder {} in Norma, a code editor. {can}{others}{sparing}",
        folder.display()
    )
}

/// What the user says, as the server is sent it: the pictures are an
/// array of base64 beside the words, and left out when there are none.
fn user_message(words: &str, images: &[Image]) -> Value {
    let mut message = json!({"role": "user", "content": words});
    if !images.is_empty() {
        message["images"] = images.iter().map(Image::base64).collect();
    }
    message
}

/// One turn: asks for an answer to all that was said, and says it as it
/// comes.
fn turn(shared: &Shared, number: u64) {
    let model = locked(&shared.model).clone();
    let failure = if model.is_empty() {
        Some("Choose a model first.".to_string())
    } else {
        converse(shared, &model, number).err()
    };
    locked(&shared.turn).take();
    // A turn that was stopped did not fail.
    let failure = failure.filter(|_| !shared.stopped.load(Ordering::SeqCst));

    // What was spent, failed or stopped too: whatever was counted.
    shared
        .inbox
        .push(Event::Spent(locked(&shared.spent).clone()));
    shared.inbox.push(Event::TurnEnded { failure });
}

/// Asks for an answer, and for another after each time the model used
/// its tools instead, until it has only something to say.
fn converse(shared: &Shared, model: &str, number: u64) -> Result<(), String> {
    let stopped = || shared.stopped.load(Ordering::SeqCst) || shared.inbox.is_closed();
    for round in 0..MOST_ROUNDS {
        // The folder as it is now: what the model is told is where its
        // tools look.
        let folder = locked(&shared.folder).clone();
        // And the project's other folders that are there now.
        let also = super::existing(&locked(&shared.also).clone(), folder.as_deref());
        // Each answer is a block of its own, or the one after a tool
        // would take the place of the one before it.
        let block = match round {
            0 => format!("ollama-{number}"),
            _ => format!("ollama-{number}-{}", round + 1),
        };
        let mut answer = String::new();
        let mut calls = Vec::new();
        let asked = ask(
            shared,
            model,
            folder.as_deref().map(|folder| (folder, also.as_slice())),
            // The last time, it can only answer.
            round + 1 < MOST_ROUNDS,
            &block,
            &mut answer,
            &mut calls,
        );
        // Calls that are not going to be answered are not kept: every
        // one that is said has to have its answer said after it.
        if asked.is_err() || stopped() {
            calls.clear();
        }
        // What it got to say is part of the conversation, stopped or not.
        if !answer.is_empty() || !calls.is_empty() {
            let mut message = json!({"role": "assistant", "content": answer});
            if !calls.is_empty() {
                message["tool_calls"] = Value::Array(calls.clone());
            }
            locked(&shared.said).push(message);
        }
        asked?;
        if calls.is_empty() {
            return Ok(());
        }
        for call in &calls {
            let function = &call["function"];
            let name = function["name"].as_str().unwrap_or("");
            let arguments = &function["arguments"];
            let answer = use_tool(shared, folder.as_deref(), &also, name, arguments);
            let mut message = json!({"role": "tool", "tool_name": name, "content": answer});
            if let Some(id) = call.get("id") {
                message["tool_call_id"] = id.clone();
            }
            locked(&shared.said).push(message);
        }
        if stopped() {
            return Ok(());
        }
    }
    Err("It used its tools too many times without an answer.".to_string())
}

/// One use of a tool, asked of the user first unless the tool was
/// allowed in the folder before and this reaches nothing that may hold
/// secrets: what the model is answered, whatever comes of it.
fn use_tool(
    shared: &Shared,
    folder: Option<&Path>,
    also: &[PathBuf],
    name: &str,
    arguments: &Value,
) -> String {
    let id = format!("ollama-use-{}", USES.fetch_add(1, Ordering::SeqCst) + 1);
    // Some models give the arguments as the text of an object.
    let read;
    let arguments = match arguments.as_str().map(serde_json::from_str::<Value>) {
        Some(Ok(given)) => {
            read = given;
            &read
        }
        _ => arguments,
    };
    let failed = |why: String| {
        shared
            .inbox
            .push(Event::ToolUsed(super::tool(&id, name, arguments)));
        shared.inbox.push(Event::ToolAnswered {
            id: id.clone(),
            text: why.clone(),
            failed: true,
        });
        why
    };
    let Some(folder) = folder else {
        return failed("No folder is open.".to_string());
    };
    let call = match files::prepare_in(folder, also, name, arguments, shared.writes) {
        Ok(call) => call.reading(shared.most_read),
        Err(why) => return failed(why),
    };
    let done = |call: &files::Call| {
        let answer = call.run();
        let failed = answer.is_err();
        let text = answer.unwrap_or_else(|why| why);
        shared.inbox.push(Event::ToolAnswered {
            id: id.clone(),
            text: super::shown_answer(&text),
            failed,
        });
        text
    };
    // Only a look is let be done again in the folder without asking: a
    // change is asked about each time.
    if call.asks() == Asks::Folder && shared.leave.has(call.root(), call.title) {
        if shared.stopped.load(Ordering::SeqCst) {
            return "The user stopped before this was done.".to_string();
        }
        shared
            .inbox
            .push(Event::ToolUsed(super::tool(&id, call.title, &call.shown)));
        return done(&call);
    }
    // Asked before it is said to be, so that no answer comes too early
    // to be taken.
    *locked(&shared.asking) = Asking {
        request: Some(id.clone()),
        allowed: None,
        keep: false,
    };
    shared.inbox.push(Event::Asked {
        request: id.clone(),
        tool: super::tool(&id, call.title, &call.shown),
        leave: call.asks(),
    });
    let allowed = {
        let mut asking = locked(&shared.asking);
        loop {
            if shared.stopped.load(Ordering::SeqCst) || shared.inbox.is_closed() {
                break None;
            }
            if let Some(allowed) = asking.allowed {
                break Some((allowed, asking.keep));
            }
            // Woken by an answer or a stop; looks again now and then
            // for whoever listened having gone without either.
            asking = shared
                .answered
                .wait_timeout(asking, Duration::from_millis(250))
                .map(|(asking, _)| asking)
                .unwrap_or_else(|poisoned| poisoned.into_inner().0);
        }
    };
    *locked(&shared.asking) = Asking::default();
    match allowed {
        None => "The user stopped before allowing this.".to_string(),
        Some((false, _)) => "The user did not allow this.".to_string(),
        Some((true, keep)) => {
            // A secret is asked about each time, and so is a change.
            if keep && call.asks() == Asks::Folder {
                shared.leave.give(call.root(), call.title);
            }
            done(&call)
        }
    }
}

/// One request: what the model says is said as it comes, under `block`,
/// and the tools it calls are left in `calls`.
fn ask(
    shared: &Shared,
    model: &str,
    place: Option<(&Path, &[PathBuf])>,
    may_use_tools: bool,
    block: &str,
    answer: &mut String,
    calls: &mut Vec<Value>,
) -> Result<(), String> {
    let address = &shared.address;
    let mut response = loop {
        let tools = place.is_some() && !locked(&shared.without_tools).contains(model);
        // Told to answer, it is not told that it can't look: it has.
        let enough = tools && !may_use_tools;
        let messages: Vec<Value> = place
            .iter()
            .map(
                |(folder, also)| json!({"role": "system", "content": system(folder, also, tools, shared.writes, shared.whole)}),
            )
            .chain(locked(&shared.said).iter().cloned())
            .chain(enough.then(|| json!({"role": "user", "content": ENOUGH})))
            .collect();
        let mut body = json!({"model": model, "messages": messages, "stream": true});
        if tools && may_use_tools {
            let several = place.is_some_and(|(_, also)| !also.is_empty());
            body["tools"] = files::offered(shared.writes, several);
        }
        if shared.whole {
            // Refused with why, where Ollama would leave out the start
            // of what was said and answer what is left.
            body["truncate"] = json!(false);
            body["shift"] = json!(false);
        }
        if let Some(context) = shared.context {
            body["options"] = json!({"num_ctx": context});
        }
        if shared.whole {
            // A worker's model stays in memory between its requests, or
            // Ollama unloads a large one after five idle minutes.
            body["keep_alive"] = json!(KEEP_ALIVE);
        }
        let body = body.to_string();
        let connection = http::connect(address).map_err(|error| explain(address, &error))?;
        // Kept from before the answer begins, which may be long in coming
        // while the model is brought into memory: a stop hangs up then too.
        *locked(&shared.turn) = connection.try_clone().ok();
        if shared.stopped.load(Ordering::SeqCst) {
            return Ok(());
        }
        let response = http::ask(connection, address, "POST", "/api/chat", Some(&body))
            .map_err(|error| explain(address, &error))?;
        if response.status == 200 {
            break response;
        }
        let status = response.status;
        let refusal = refusal(status, &response.text().unwrap_or_default());
        if shared.whole && does_not_fit(&refusal) {
            return Err(format!(
                "What it was given no longer fits in what the model takes at once. Ollama \
                 said: {refusal}"
            ));
        }
        // A model that uses no tools is asked again without them, and
        // not offered them any more.
        if tools && refusal.contains("does not support tools") {
            locked(&shared.without_tools).insert(model.to_string());
            continue;
        }
        // After what the server refused, the pictures said so far are
        // not said again: a model that can't see refuses a conversation
        // with one in it (the one just said, or one said to another
        // model before), and would refuse every turn after. A server
        // that could not be reached refused nothing.
        for said in locked(&shared.said).iter_mut() {
            if let Some(said) = said.as_object_mut() {
                said.remove("images");
            }
        }
        return Err(refusal);
    };
    let mut line = String::new();
    loop {
        match response.read_line(&mut line) {
            Ok(true) => {}
            Ok(false) => break,
            Err(error) => return Err(explain(address, &error)),
        }
        let Ok(said) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if let Some(error) = said.get("error").and_then(Value::as_str) {
            return Err(error.to_string());
        }
        let message = said.get("message");
        let more = message
            .and_then(|message| message.get("content"))
            .and_then(Value::as_str)
            .unwrap_or("");
        if !more.is_empty() {
            answer.push_str(more);
            shared.inbox.push(Event::Said {
                block: block.to_string(),
                text: answer.clone(),
            });
        }
        if let Some(called) = message
            .and_then(|message| message.get("tool_calls"))
            .and_then(Value::as_array)
        {
            calls.extend(called.iter().cloned());
        }
        if said.get("done").and_then(Value::as_bool) == Some(true) {
            count(shared, model, &said);
            break;
        }
    }
    Ok(())
}

/// Adds what the last chunk of an answer says it took to what the session
/// has spent: what was read and written, and how long it took, in all and
/// in loading the model, reading the prompt and writing (given in
/// nanoseconds). The totals are said as an `Event::Spent` each time.
fn count(shared: &Shared, model: &str, done: &Value) {
    let number = |field: &str| done.get(field).and_then(Value::as_u64).unwrap_or(0);
    let millis = |field: &str| number(field) / 1_000_000;
    let mut spent = locked(&shared.spent);
    spent.add(&Use {
        model: model.to_string(),
        input: number("prompt_eval_count"),
        output: number("eval_count"),
        load_ms: millis("load_duration"),
        prompt_ms: millis("prompt_eval_duration"),
        write_ms: millis("eval_duration"),
        ..Use::default()
    });
    spent.millis = spent.millis.saturating_add(millis("total_duration"));
    // The totals so far, said at once: a worker that is cut off before its
    // turn ends (timed out, stopped) still has what its answers cost.
    let totals = spent.clone();
    drop(spent);
    shared.inbox.push(Event::Spent(totals));
}

#[cfg(test)]
mod tests {
    use std::{fs, io::Read, sync::mpsc};

    use super::{
        super::{Session, http::testing::*},
        *,
    };

    /// What is heard until `done`, but what was spent, which is looked at
    /// by a test of its own (`what_is_spent_is_said_before_the_turn_ends`).
    fn wait_for(
        session: &Session,
        woken: &mpsc::Receiver<()>,
        done: impl FnMut(&[Event]) -> bool,
    ) -> Vec<Event> {
        let mut events = wait_for_all(session, woken, done);
        events.retain(|event| !matches!(event, Event::Spent(_)));
        events
    }

    fn wait_for_all(
        session: &Session,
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

    fn session(address: &str, model: &str) -> (Session, mpsc::Receiver<()>) {
        let mut options = Options::new(Provider::Ollama);
        options.host = Some(address.to_string());
        options.model = Some(model.to_string());
        let (wake, woken) = mpsc::channel();
        let session = Session::start(options, move || {
            wake.send(()).ok();
        });
        (session, woken)
    }

    fn turn_ended(events: &[Event]) -> bool {
        events
            .iter()
            .any(|event| matches!(event, Event::TurnEnded { .. }))
    }

    #[test]
    fn a_one_off_has_no_folder_and_no_tools() {
        let address = serve(|asked, stream| {
            let said: Value = serde_json::from_str(&asked.body).unwrap();
            // Nothing to look with, and nothing said of a folder.
            assert!(said.get("tools").is_none(), "{said}");
            assert!(!asked.body.contains("working in the folder"), "{said}");
            assert_eq!(said["messages"].as_array().unwrap().len(), 1, "{said}");
            chunked_head(stream);
            chunk(
                stream,
                "{\"message\":{\"content\":\"{\\\"title\\\": \"},\"done\":false}\n",
            );
            chunk(
                stream,
                "{\"message\":{\"content\":\"\\\"T\\\"}\"},\"done\":true}\n",
            );
            chunk(stream, "");
        });
        let options = super::super::once_options(
            Provider::Ollama,
            Some("qwen".to_string()),
            None,
            None,
            Some(address),
        );
        let said = super::super::ask_once(
            options,
            "Draft it.",
            Duration::from_secs(20),
            &std::sync::atomic::AtomicBool::new(false),
        );
        assert_eq!(said.as_deref(), Ok("{\"title\": \"T\"}"));
    }

    #[test]
    fn the_models_on_this_machine() {
        let address = serve(|asked, stream| {
            assert_eq!(asked.line, "GET /api/tags HTTP/1.1");
            whole(
                stream,
                "200 OK",
                r#"{"models":[{"name":"qwen3.6:latest","model":"qwen3.6:latest","size":23940000000,"details":{"family":"qwen3","parameter_size":"36.0B","quantization_level":"Q4_K_M"}},{"name":"llama3.2:3b","details":{}},{"name":""}]}"#,
            );
        });
        let models = models(Some(&address)).unwrap();
        let shown: Vec<_> = models
            .iter()
            .map(|model| (model.id.as_str(), model.name.as_str(), model.note.as_str()))
            .collect();
        assert_eq!(
            shown,
            [
                ("llama3.2:3b", "llama3.2:3b", ""),
                ("qwen3.6:latest", "qwen3.6", "36.0B · Q4_K_M"),
            ]
        );
    }

    #[test]
    fn a_worker_is_refused_what_does_not_fit_and_a_conversation_is_not() {
        // The server as Ollama 0.40 answers a request too long for it,
        // when told not to cut it.
        let address = serve(|asked, stream| {
            let said: Value = serde_json::from_str(&asked.body).unwrap();
            if said["model"] == "talk" {
                // A conversation is sent as it always was.
                assert!(said.get("truncate").is_none(), "{said}");
                assert!(said.get("shift").is_none(), "{said}");
                assert!(said.get("options").is_none(), "{said}");
                assert!(said.get("keep_alive").is_none(), "{said}");
                chunked_head(stream);
                chunk(stream, "{\"message\":{\"content\":\"Hi\"},\"done\":true}\n");
                chunk(stream, "");
                return;
            }
            assert_eq!(said["truncate"], false);
            assert_eq!(said["shift"], false);
            // A worker's model is kept in memory between its requests.
            assert_eq!(said["keep_alive"], "30m");
            if said["model"] == "sized" {
                assert_eq!(said["options"]["num_ctx"], 65_536);
            } else {
                assert!(said.get("options").is_none(), "{said}");
            }
            whole(
                stream,
                "400 Bad Request",
                r#"{"error":"request (6030 tokens) exceeds the available context size (512 tokens), try increasing it"}"#,
            );
        });
        let (session, woken) = session(&address, "talk");
        session.send("hello", &[]);
        let heard = wait_for(&session, &woken, turn_ended);
        assert!(
            matches!(heard.last(), Some(Event::TurnEnded { failure: None })),
            "{heard:?}"
        );
        for (model, context) in [("worker", None), ("sized", Some(65_536))] {
            let mut options = Options::new(Provider::Ollama);
            options.host = Some(address.clone());
            options.model = Some(model.to_string());
            options.whole = true;
            options.context = context;
            let (wake, woken) = mpsc::channel();
            let session = Session::start(options, move || {
                wake.send(()).ok();
            });
            session.send("hello", &[]);
            let heard = wait_for(&session, &woken, turn_ended);
            let Some(Event::TurnEnded { failure: Some(why) }) = heard.last() else {
                panic!("{heard:?}");
            };
            assert_eq!(
                why,
                "What it was given no longer fits in what the model takes at once. Ollama \
                 said: request (6030 tokens) exceeds the available context size (512 \
                 tokens), try increasing it"
            );
        }
    }

    #[test]
    fn no_server_says_how_to_start_one() {
        let (address, _free) = nobody();
        let error = models(Some(&address)).unwrap_err();
        assert!(error.contains("ollama serve"), "{error}");

        let (session, woken) = session(&address, "qwen");
        session.send("hello", &[]);
        let heard = wait_for(&session, &woken, turn_ended);
        let [Event::TurnEnded { failure: Some(why) }] = heard.as_slice() else {
            panic!("{heard:?}");
        };
        assert!(why.contains("is not running"), "{why}");
    }

    #[test]
    fn a_turn_is_said_as_it_comes_and_the_next_knows_of_it() {
        let address = serve(|asked, stream| {
            let said: Value = serde_json::from_str(&asked.body).unwrap();
            assert_eq!(said["model"], "qwen");
            assert_eq!(said["stream"], true);
            let messages = said["messages"].as_array().unwrap();
            chunked_head(stream);
            if messages.len() == 1 {
                assert_eq!(messages[0]["role"], "user");
                assert_eq!(messages[0]["content"], "hello");
                // What it thinks is not part of what it says.
                chunk(
                    stream,
                    "{\"message\":{\"role\":\"assistant\",\"content\":\"\",\"thinking\":\"hm\"},\"done\":false}\n",
                );
                chunk(
                    stream,
                    "{\"message\":{\"role\":\"assistant\",\"content\":\"Hi\"},\"done\":false}\n",
                );
                chunk(
                    stream,
                    "{\"message\":{\"role\":\"assistant\",\"content\":\" there\"},\"done\":false}\n",
                );
                chunk(
                    stream,
                    "{\"message\":{\"role\":\"assistant\",\"content\":\"\"},\"done\":true,\"done_reason\":\"stop\"}\n",
                );
            } else {
                // All that was said so far comes with the next turn.
                let roles: Vec<_> = messages
                    .iter()
                    .map(|message| message["role"].as_str().unwrap())
                    .collect();
                assert_eq!(roles, ["user", "assistant", "user"]);
                assert_eq!(messages[1]["content"], "Hi there");
                chunk(
                    stream,
                    "{\"message\":{\"content\":\"Again\"},\"done\":true}\n",
                );
            }
            chunk(stream, "");
        });
        let (session, woken) = session(&address, "qwen");
        session.send("hello", &[]);
        let said = |block: &str, text: &str| Event::Said {
            block: block.to_string(),
            text: text.to_string(),
        };
        assert_eq!(
            wait_for(&session, &woken, turn_ended),
            [
                said("ollama-1", "Hi"),
                said("ollama-1", "Hi there"),
                Event::TurnEnded { failure: None },
            ]
        );
        session.send("and again", &[]);
        assert_eq!(
            wait_for(&session, &woken, turn_ended),
            [
                said("ollama-2", "Again"),
                Event::TurnEnded { failure: None }
            ]
        );
    }

    #[test]
    fn what_is_spent_is_said_before_the_turn_ends() {
        // A tool called, then an answer: two rounds, each with its counts.
        let address = serve(|asked, stream| {
            let said: Value = serde_json::from_str(&asked.body).unwrap();
            let last = said["messages"].as_array().unwrap().last().unwrap();
            chunked_head(stream);
            let done = if last["role"] == "user" {
                json!({
                    "message": {"content": "", "tool_calls": [
                        {"function": {"name": "read_file", "arguments": {"path": "a"}}}
                    ]},
                    "done": true,
                    "prompt_eval_count": 100,
                    "eval_count": 10,
                    "total_duration": 1_500_000_000u64,
                    "load_duration": 400_000_000u64,
                    "prompt_eval_duration": 700_000_000u64,
                    "eval_duration": 300_000_000u64,
                })
            } else {
                json!({
                    "message": {"content": "done"},
                    "done": true,
                    "prompt_eval_count": 200,
                    "eval_count": 20,
                    "total_duration": 500_000_000u64,
                    "load_duration": 100_000_000u64,
                    "prompt_eval_duration": 250_000_000u64,
                    "eval_duration": 120_000_000u64,
                })
            };
            chunk(stream, &format!("{done}\n"));
            chunk(stream, "");
        });
        let (session, woken) = session(&address, "qwen");
        session.send("look", &[]);
        let events = wait_for_all(&session, &woken, turn_ended);
        let spent: Vec<_> = events
            .iter()
            .filter_map(|event| match event {
                Event::Spent(spent) => Some(spent.clone()),
                _ => None,
            })
            .collect();
        let total = Spent {
            uses: vec![Use {
                model: "qwen".to_string(),
                input: 300,
                output: 30,
                // Added up across the two answers.
                load_ms: 500,
                prompt_ms: 950,
                write_ms: 420,
                ..Use::default()
            }],
            millis: 2000,
        };
        // Said after each answer (the totals so far), and once more as the
        // turn ends.
        let first = Spent {
            uses: vec![Use {
                model: "qwen".to_string(),
                input: 100,
                output: 10,
                load_ms: 400,
                prompt_ms: 700,
                write_ms: 300,
                ..Use::default()
            }],
            millis: 1500,
        };
        assert_eq!(spent, [first, total.clone(), total], "{events:?}");
        let n = events.len();
        assert!(matches!(events[n - 2], Event::Spent(_)), "{events:?}");
        assert_eq!(events[n - 1], Event::TurnEnded { failure: None });
    }

    #[test]
    fn a_conversation_of_before_is_gone_on_with() {
        let address = serve(|asked, stream| {
            let said: Value = serde_json::from_str(&asked.body).unwrap();
            let roles: Vec<String> = said["messages"]
                .as_array()
                .unwrap()
                .iter()
                .map(|message| {
                    format!(
                        "{}:{}",
                        message["role"].as_str().unwrap(),
                        message["content"].as_str().unwrap()
                    )
                })
                .collect();
            chunked_head(stream);
            chunk(
                stream,
                &format!(
                    "{{\"message\":{{\"content\":\"{}\"}},\"done\":true}}\n",
                    roles.join("|")
                ),
            );
            chunk(stream, "");
        });
        let mut options = Options::new(Provider::Ollama);
        options.host = Some(address);
        options.model = Some("qwen".to_string());
        options.history = vec![(true, "hi".to_string()), (false, "hello".to_string())];
        let (wake, woken) = mpsc::channel();
        let session = Session::start(options, move || {
            wake.send(()).ok();
        });
        session.send("again", &[]);
        assert_eq!(
            wait_for(&session, &woken, turn_ended)[0],
            Event::Said {
                block: "ollama-1".to_string(),
                text: "user:hi|assistant:hello|user:again".to_string(),
            }
        );
    }

    /// A server whose model reads `path` when first asked, and then
    /// says what it was told: the system, a bar, what the tool answered.
    fn reader(path: &'static str) -> String {
        serve(move |asked, stream| {
            let said: Value = serde_json::from_str(&asked.body).unwrap();
            let messages = said["messages"].as_array().unwrap();
            chunked_head(stream);
            let line = match messages.iter().find(|message| message["role"] == "tool") {
                None if said.get("tools").is_some() => json!({
                    "message": {"content": "", "tool_calls": [
                        {"id": "call_1", "function": {"name": "read_file", "arguments": {"path": path}}}
                    ]},
                    "done": false,
                }),
                answered => {
                    let system = match &messages[0] {
                        first if first["role"] == "system" => first["content"].as_str().unwrap(),
                        _ => "nothing",
                    };
                    let answered = answered.map_or("no tool", |tool| {
                        assert_eq!(tool["tool_name"], "read_file");
                        assert_eq!(tool["tool_call_id"], "call_1");
                        tool["content"].as_str().unwrap()
                    });
                    json!({"message": {"content": format!("{system}|{answered}")}, "done": false})
                }
            };
            chunk(stream, &format!("{line}\n"));
            chunk(stream, "{\"message\":{\"content\":\"\"},\"done\":true}\n");
            chunk(stream, "");
        })
    }

    fn in_folder(address: String, folder: &Path) -> (Session, mpsc::Receiver<()>) {
        let mut options = Options::new(Provider::Ollama);
        options.host = Some(address);
        options.model = Some("qwen".to_string());
        options.folder = Some(folder.to_path_buf());
        let (wake, woken) = mpsc::channel();
        let session = Session::start(options, move || {
            wake.send(()).ok();
        });
        (session, woken)
    }

    fn asked(events: &[Event]) -> bool {
        events
            .iter()
            .any(|event| matches!(event, Event::Asked { .. }))
    }

    /// What was said last, after the bar.
    fn last_said(events: &[Event]) -> (String, String) {
        let said = events.iter().rev().find_map(|event| match event {
            Event::Said { text, .. } => Some(text.clone()),
            _ => None,
        });
        let said = said.unwrap_or_else(|| panic!("nothing said in {events:?}"));
        let (system, answered) = said.split_once('|').unwrap();
        (system.to_string(), answered.to_string())
    }

    #[test]
    fn the_model_is_told_the_folder_first() {
        let dir = files::tests::project("told");
        let root = dir.join("project");
        // A model that never uses its tools.
        let address = serve(|asked, stream| {
            let said: Value = serde_json::from_str(&asked.body).unwrap();
            let first = &said["messages"][0];
            let told = if first["role"] == "system" {
                first["content"].as_str().unwrap().replace('"', "'")
            } else {
                "nothing".to_string()
            };
            let tools = said["tools"].as_array().map_or(0, Vec::len);
            chunked_head(stream);
            chunk(
                stream,
                &format!("{{\"message\":{{\"content\":\"{told}|{tools}\"}},\"done\":true}}\n"),
            );
            chunk(stream, "");
        });
        let (session, woken) = in_folder(address, &root);
        let told = || last_said(&wait_for(&session, &woken, turn_ended));
        session.send("where am I?", &[]);
        let (system, tools) = told();
        assert!(system.contains(&*root.to_string_lossy()), "{system}");
        assert!(system.contains("You can list its folders"), "{system}");
        assert_eq!(tools, "3");
        // Another folder replaces it; none takes it and the tools away.
        session.set_folder(Some(&dir));
        session.send("and now?", &[]);
        let (system, _) = told();
        assert!(system.contains(&*dir.to_string_lossy()) && !system.contains("project"));
        session.set_folder(None);
        session.send("and now?", &[]);
        assert_eq!(told(), ("nothing".to_string(), "0".to_string()));
    }

    #[test]
    fn the_model_is_told_every_folder_of_the_project() {
        let folder = Path::new("/project");
        let also = [PathBuf::from("/other/api"), PathBuf::from("/other/wéb")];
        // With none, what it is told is as it always was.
        let alone = system(folder, &[], true, false, false);
        assert!(!alone.contains("also has"), "{alone}");
        let words = system(folder, &also, true, false, false);
        assert_eq!(
            words,
            format!(
                "{alone} The project also has these folders: /other/api, /other/wéb. Give a \
                 path in one of them in full; a search with no path looks through /project \
                 alone."
            )
        );
        let words = system(folder, &also[..1], true, false, true);
        assert!(
            words.contains(" The project also has this folder: /other/api. Give a path in it"),
            "{words}"
        );
        assert!(words.ends_with("to reading whole files."), "{words}");
        // One that can't look is told where they are, not how to look.
        let words = system(folder, &also, false, false, false);
        assert!(
            words.ends_with("these folders: /other/api, /other/wéb."),
            "{words}"
        );
    }

    /// The tools look in the project's other folders as they are now:
    /// one given later is reached from the next message on, asked about
    /// as a use in the folder it is in.
    #[test]
    fn a_file_of_another_folder_of_the_project_is_read() {
        let dir = files::tests::project("ollama-also");
        let root = dir.join("project");
        let other = dir.join("other");
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(other.join("notes.md"), "of the other\n").unwrap();
        let notes = other.join("notes.md").to_string_lossy().into_owned();
        let (session, woken) = in_folder(looker("read_file", json!({"path": notes})), &root);
        // Not a folder of the project's yet: refused, and not asked about.
        session.send("read it", &[]);
        let (events, request) = until_asked(&session, &woken);
        assert_eq!(request, None, "{events:?}");
        let (_, answered) = last_said(&events);
        assert_eq!(answered, format!("{notes} is outside the open folder."));

        session.set_also(&[other.clone(), dir.join("gone")]);
        session.send("read it", &[]);
        let events = wait_for(&session, &woken, asked);
        let [
            Event::Asked {
                request,
                tool,
                leave,
            },
        ] = &events[..]
        else {
            panic!("heard {events:?}");
        };
        assert_eq!((tool.name.as_str(), *leave), ("Read", Asks::Folder));
        assert_eq!(tool.summary, notes);
        session.answer(request, true);
        let events = wait_for(&session, &woken, turn_ended);
        assert_eq!(last_said(&events).1, "of the other\n");
        // Taken away again, it is no longer reached.
        session.set_also(&[]);
        session.send("read it", &[]);
        let (events, request) = until_asked(&session, &woken);
        assert_eq!(request, None, "{events:?}");
        std::fs::remove_dir_all(dir).ok();
    }

    /// A task of a run has its copy alone, whatever it is started with.
    #[test]
    fn a_task_of_a_run_looks_in_its_copy_alone() {
        let dir = files::tests::project("ollama-also-writes");
        let root = dir.join("project");
        let notes = dir.join("secret.txt").to_string_lossy().into_owned();
        let mut options = Options::new(Provider::Ollama);
        options.host = Some(looker("read_file", json!({"path": notes})));
        options.model = Some("qwen".to_string());
        options.folder = Some(root);
        options.also = vec![dir.clone()];
        options.writes = true;
        let (wake, woken) = mpsc::channel();
        let session = Session::start(options, move || {
            wake.send(()).ok();
        });
        session.set_also(std::slice::from_ref(&dir));
        session.send("read it", &[]);
        let (events, request) = until_asked(&session, &woken);
        assert_eq!(request, None, "{events:?}");
        assert_eq!(
            last_said(&events).1,
            format!("{notes} is outside the open folder.")
        );
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn only_a_worker_with_tools_is_told_to_read_sparingly() {
        let folder = Path::new("/project");
        let sparing = |tools, writes, worker| {
            system(folder, &[], tools, writes, worker).contains("search_text with context")
        };
        assert!(sparing(true, false, true));
        assert!(sparing(true, true, true));
        assert!(!sparing(true, false, false));
        assert!(!sparing(true, true, false));
        assert!(!sparing(false, false, true));
        // The names it uses are the tools'.
        let words = system(folder, &[], true, false, true);
        assert!(
            words.contains("read_file with from_line and lines"),
            "{words}"
        );
    }

    #[test]
    fn a_file_is_read_once_the_user_allows_it() {
        let dir = files::tests::project("allowed");
        let root = dir.join("project");
        let (session, woken) = in_folder(reader("README.md"), &root);
        session.send("what does the readme say?", &[]);
        let events = wait_for(&session, &woken, asked);
        // What is asked is the file in full, and nothing is read yet.
        let [
            Event::Asked {
                request,
                tool,
                leave,
            },
        ] = &events[..]
        else {
            panic!("heard {events:?}");
        };
        assert_eq!(tool.name, "Read");
        assert_eq!(*leave, Asks::Folder);
        assert_eq!(tool.summary, root.join("README.md").to_string_lossy());
        assert!(tool.is_path);
        // An answer to something else is nobody's.
        session.answer("another", true);
        session.answer(request, true);
        let events = wait_for(&session, &woken, turn_ended);
        assert_eq!(
            events[0],
            Event::ToolAnswered {
                id: tool.id.clone(),
                text: "# Norma\nA small édítor.\n".to_string(),
                failed: false,
            }
        );
        // The answer after the tool is a block of its own.
        let Event::Said { block, .. } = &events[1] else {
            panic!("heard {events:?}");
        };
        assert_eq!(block, "ollama-1-2");
        let (system, answered) = last_said(&events);
        assert!(system.contains("You can list its folders"));
        assert_eq!(answered, "# Norma\nA small édítor.\n");
        assert_eq!(events.last(), Some(&Event::TurnEnded { failure: None }));
    }

    /// A server whose model uses the tool `name` with `arguments` each
    /// time the user says something, and then says what it answered.
    fn looker(name: &'static str, arguments: Value) -> String {
        serve(move |asked, stream| {
            let said: Value = serde_json::from_str(&asked.body).unwrap();
            let last = said["messages"].as_array().unwrap().last().unwrap();
            chunked_head(stream);
            let line = if last["role"] == "user" {
                json!({
                    "message": {"content": "", "tool_calls": [
                        {"function": {"name": name, "arguments": arguments}}
                    ]},
                    "done": false,
                })
            } else {
                json!({"message": {"content": format!("|{}", last["content"].as_str().unwrap())}, "done": false})
            };
            chunk(stream, &format!("{line}\n"));
            chunk(stream, "{\"message\":{\"content\":\"\"},\"done\":true}\n");
            chunk(stream, "");
        })
    }

    /// What is heard until the turn ends or something is asked, and the
    /// request if it was.
    fn until_asked(session: &Session, woken: &mpsc::Receiver<()>) -> (Vec<Event>, Option<String>) {
        let events = wait_for(session, woken, |events| asked(events) || turn_ended(events));
        let request = events.iter().find_map(|event| match event {
            Event::Asked { request, .. } => Some(request.clone()),
            _ => None,
        });
        (events, request)
    }

    #[test]
    fn a_tool_allowed_in_a_folder_is_not_asked_about_again() {
        let dir = files::tests::project("leave");
        let root = dir.join("project");
        let leave = Leave::default();
        let start = |address: String| {
            let mut options = Options::new(Provider::Ollama);
            options.host = Some(address);
            options.model = Some("qwen".to_string());
            options.folder = Some(root.clone());
            options.leave = leave.clone();
            let (wake, woken) = mpsc::channel();
            let session = Session::start(options, move || {
                wake.send(()).ok();
            });
            (session, woken)
        };
        let (session, woken) = start(looker("read_file", json!({"path": "README.md"})));
        // Refused, it is asked again; allowed, it is not.
        session.send("read it", &[]);
        let (_, request) = until_asked(&session, &woken);
        session.answer(&request.unwrap(), false);
        wait_for(&session, &woken, turn_ended);
        session.send("read it", &[]);
        let (_, request) = until_asked(&session, &woken);
        session.answer(&request.unwrap(), true);
        wait_for(&session, &woken, turn_ended);
        session.send("read it again", &[]);
        let (events, request) = until_asked(&session, &woken);
        assert_eq!(request, None, "{events:?}");
        // The use is still shown, with what it was given in full.
        let Event::ToolUsed(tool) = &events[0] else {
            panic!("heard {events:?}");
        };
        assert_eq!(tool.name, "Read");
        assert_eq!(tool.summary, root.join("README.md").to_string_lossy());
        assert!(matches!(
            &events[1],
            Event::ToolAnswered { failed: false, .. }
        ));
        assert_eq!(last_said(&events).1, "# Norma\nA small édítor.\n");

        // Nor in another conversation given the same leave, of another
        // file; another tool is.
        let (other, other_woken) = start(looker("read_file", json!({"path": "src/main.rs"})));
        other.send("read it", &[]);
        let (events, request) = until_asked(&other, &other_woken);
        assert_eq!(request, None, "{events:?}");
        let (lister, lister_woken) = start(looker("list_folder", json!({})));
        lister.send("list it", &[]);
        let (events, request) = until_asked(&lister, &lister_woken);
        assert!(matches!(
            &events[..],
            [Event::Asked { leave: Asks::Folder, tool, .. }] if tool.name == "List"
        ));
        lister.answer(&request.unwrap(), true);
        wait_for(&lister, &lister_woken, turn_ended);

        // Forgotten, everything is asked again.
        leave.forget();
        session.send("and again", &[]);
        let (_, request) = until_asked(&session, &woken);
        assert!(request.is_some());
    }

    /// A session of a model of Ollama's in `folder` whose tools may
    /// change files, as a task of a run's are.
    fn writing(address: String, folder: &Path, writes: bool) -> (Session, mpsc::Receiver<()>) {
        let mut options = Options::new(Provider::Ollama);
        options.host = Some(address);
        options.model = Some("qwen".to_string());
        options.folder = Some(folder.to_path_buf());
        options.writes = writes;
        let (wake, woken) = mpsc::channel();
        let session = Session::start(options, move || {
            wake.send(()).ok();
        });
        (session, woken)
    }

    #[test]
    fn a_change_is_asked_about_each_time_and_made_once_allowed() {
        let dir = files::tests::project("ollama-writes");
        let root = dir.join("project");
        let edit = json!({"path": "README.md", "old_text": "small", "new_text": "smaller"});
        let (session, woken) = writing(looker("edit_file", edit.clone()), &root, true);
        session.send("make it smaller", &[]);
        let (events, request) = until_asked(&session, &woken);
        let [Event::Asked { tool, leave, .. }] = &events[..] else {
            panic!("heard {events:?}");
        };
        // Shown as what goes and what comes, and asked for this once.
        assert_eq!(tool.name, "Edit");
        assert!(tool.is_diff);
        assert_eq!(tool.detail, "- small\n+ smaller");
        assert_eq!(*leave, Asks::Once);
        // Nothing is changed before it is allowed.
        assert_eq!(
            fs::read_to_string(root.join("README.md")).unwrap(),
            "# Norma\nA small édítor.\n"
        );
        session.answer(&request.unwrap(), true);
        let events = wait_for(&session, &woken, turn_ended);
        assert_eq!(last_said(&events).1, "Replaced it.");
        assert_eq!(
            fs::read_to_string(root.join("README.md")).unwrap(),
            "# Norma\nA smaller édítor.\n"
        );
        // Allowed once, it is asked about again.
        session.send("again", &[]);
        let (_, request) = until_asked(&session, &woken);
        let request = request.expect("asked again");
        // Refused, nothing changes, and the model is told.
        session.answer(&request, false);
        let events = wait_for(&session, &woken, turn_ended);
        assert_eq!(last_said(&events).1, "The user did not allow this.");
        assert_eq!(
            fs::read_to_string(root.join("README.md")).unwrap(),
            "# Norma\nA smaller édítor.\n"
        );

        // Where it may not change files, there is no such tool: it is
        // not offered, and a call of it is refused without asking.
        let (looking, looking_woken) = writing(looker("edit_file", edit), &root, false);
        looking.send("make it smaller", &[]);
        let (events, request) = until_asked(&looking, &looking_woken);
        assert_eq!(request, None, "{events:?}");
        assert_eq!(last_said(&events).1, "There is no tool called edit_file.");
        assert_eq!(
            fs::read_to_string(root.join("README.md")).unwrap(),
            "# Norma\nA smaller édítor.\n"
        );
    }

    #[test]
    fn a_model_that_may_change_files_is_told_so_and_given_the_tools() {
        let dir = files::tests::project("ollama-told-writes");
        let root = dir.join("project");
        let address = serve(|asked, stream| {
            let said: Value = serde_json::from_str(&asked.body).unwrap();
            let system = said["messages"][0]["content"]
                .as_str()
                .unwrap()
                .replace('"', "'");
            let tools = said["tools"].as_array().map_or(0, Vec::len);
            chunked_head(stream);
            chunk(
                stream,
                &format!("{{\"message\":{{\"content\":\"{system}|{tools}\"}},\"done\":true}}\n"),
            );
            chunk(stream, "");
        });
        let (session, woken) = writing(address.clone(), &root, true);
        session.send("hi", &[]);
        let (system, tools) = last_said(&wait_for(&session, &woken, turn_ended));
        assert!(system.contains("change its files (edit_file"), "{system}");
        assert!(!system.contains("cannot change"), "{system}");
        assert_eq!(tools, "6");
        let (session, woken) = writing(address, &root, false);
        session.send("hi", &[]);
        let (system, tools) = last_said(&wait_for(&session, &woken, turn_ended));
        assert!(system.contains("cannot change anything"), "{system}");
        assert_eq!(tools, "3");
    }

    #[test]
    fn a_tool_allowed_by_allow_all_is_not_kept_allowed() {
        let dir = files::tests::project("allow-all");
        let root = dir.join("project");
        let (session, woken) = in_folder(looker("read_file", json!({"path": "README.md"})), &root);
        // Allowed by Allow all, it runs...
        session.send("read it", &[]);
        let (_, request) = until_asked(&session, &woken);
        session.allow_by_all(&request.unwrap());
        let events = wait_for(&session, &woken, turn_ended);
        assert_eq!(last_said(&events).1, "# Norma\nA small édítor.\n");
        // ...and is asked about again, once that is turned off.
        session.send("read it again", &[]);
        let (events, request) = until_asked(&session, &woken);
        assert!(request.is_some(), "{events:?}");
    }

    #[test]
    fn a_model_that_only_uses_its_tools_is_told_to_answer() {
        let dir = files::tests::project("enough");
        let root = dir.join("project");
        // Reads for as long as it has something to read with.
        let address = serve(|asked, stream| {
            let said: Value = serde_json::from_str(&asked.body).unwrap();
            chunked_head(stream);
            let line = if said.get("tools").is_some() {
                json!({
                    "message": {"content": "", "tool_calls": [
                        {"function": {"name": "read_file", "arguments": {"path": "README.md"}}}
                    ]},
                    "done": false,
                })
            } else {
                let last = said["messages"].as_array().unwrap().last().unwrap();
                assert_eq!(last["role"], "user");
                let told = if last["content"] == ENOUGH {
                    "enough"
                } else {
                    "not told"
                };
                let system = said["messages"][0]["content"].as_str().unwrap();
                assert!(system.contains("You can list its folders"), "{system}");
                json!({"message": {"content": format!("|{told}")}, "done": false})
            };
            chunk(stream, &format!("{line}\n"));
            chunk(stream, "{\"message\":{\"content\":\"\"},\"done\":true}\n");
            chunk(stream, "");
        });
        let mut options = Options::new(Provider::Ollama);
        options.host = Some(address);
        options.model = Some("qwen".to_string());
        options.folder = Some(root.clone());
        options.leave.give(&root.canonicalize().unwrap(), "Read");
        let (wake, woken) = mpsc::channel();
        let session = Session::start(options, move || {
            wake.send(()).ok();
        });
        session.send("look around", &[]);
        let events = wait_for(&session, &woken, turn_ended);
        let used = events
            .iter()
            .filter(|event| matches!(event, Event::ToolUsed(_)))
            .count();
        assert_eq!(used, MOST_ROUNDS - 1);
        assert_eq!(last_said(&events).1, "enough");
        assert_eq!(events.last(), Some(&Event::TurnEnded { failure: None }));
        // What it was told is not part of the conversation: the next
        // turn has its tools again.
        session.send("and again", &[]);
        let events = wait_for(&session, &woken, turn_ended);
        assert!(matches!(events[0], Event::ToolUsed(_)), "{events:?}");
    }

    #[test]
    fn a_secret_is_asked_about_each_time() {
        let dir = files::tests::project("secrets");
        let root = dir.join("project");
        fs::write(root.join(".env"), "KEY=norma-key\n").unwrap();
        // Two conversations with one leave between them.
        let leave = Leave::default();
        let start = |address: String| {
            let mut options = Options::new(Provider::Ollama);
            options.host = Some(address);
            options.model = Some("qwen".to_string());
            options.folder = Some(root.clone());
            options.leave = leave.clone();
            let (wake, woken) = mpsc::channel();
            let session = Session::start(options, move || {
                wake.send(()).ok();
            });
            (session, woken)
        };
        let (session, woken) = start(looker("read_file", json!({"path": ".env"})));
        for _ in 0..2 {
            session.send("read it", &[]);
            let (events, request) = until_asked(&session, &woken);
            assert!(
                matches!(
                    &events[..],
                    [Event::Asked {
                        leave: Asks::Secret,
                        ..
                    }]
                ),
                "{events:?}"
            );
            session.answer(&request.unwrap(), true);
            let events = wait_for(&session, &woken, turn_ended);
            assert_eq!(last_said(&events).1, "KEY=norma-key\n");
        }
        // Allowing it allowed nothing else either.
        let (reader, reader_woken) = start(looker("read_file", json!({"path": "README.md"})));
        reader.send("read it", &[]);
        assert!(until_asked(&reader, &reader_woken).1.is_some());
    }

    #[test]
    fn a_use_the_user_refuses_is_not_made() {
        let dir = files::tests::project("refused");
        let (session, woken) = in_folder(reader("README.md"), &dir.join("project"));
        session.send("what does the readme say?", &[]);
        let events = wait_for(&session, &woken, asked);
        let [Event::Asked { request, .. }] = &events[..] else {
            panic!("heard {events:?}");
        };
        session.answer(request, false);
        let events = wait_for(&session, &woken, turn_ended);
        assert_eq!(last_said(&events).1, "The user did not allow this.");
        assert!(
            !events
                .iter()
                .any(|event| matches!(event, Event::ToolAnswered { .. }))
        );
    }

    #[test]
    fn a_file_outside_the_folder_is_not_asked_for() {
        let dir = files::tests::project("escape");
        let (session, woken) = in_folder(reader("../secret.txt"), &dir.join("project"));
        session.send("what is the secret?", &[]);
        let events = wait_for(&session, &woken, turn_ended);
        assert!(!asked(&events), "{events:?}");
        let refusal = "../secret.txt is outside the open folder.";
        assert!(matches!(&events[0], Event::ToolUsed(tool) if tool.name == "read_file"));
        assert!(matches!(
            &events[1],
            Event::ToolAnswered { text, failed: true, .. } if text == refusal
        ));
        assert_eq!(last_said(&events).1, refusal);
    }

    #[test]
    fn a_turn_is_stopped_while_it_asks() {
        let dir = files::tests::project("stopped");
        let (session, woken) = in_folder(reader("README.md"), &dir.join("project"));
        session.send("what does the readme say?", &[]);
        wait_for(&session, &woken, asked);
        let start = std::time::Instant::now();
        session.stop();
        assert_eq!(
            wait_for(&session, &woken, turn_ended),
            [Event::TurnEnded { failure: None }]
        );
        assert!(start.elapsed() < Duration::from_secs(5));
        // The conversation goes on, the model told what came of its call.
        session.send("never mind", &[]);
        let events = wait_for(&session, &woken, turn_ended);
        assert_eq!(
            last_said(&events).1,
            "The user stopped before allowing this."
        );
    }

    #[test]
    fn a_model_that_uses_no_tools_is_given_none() {
        let dir = files::tests::project("no-tools");
        let offered = Arc::new(AtomicU64::new(0));
        let counted = offered.clone();
        let address = serve(move |asked, stream| {
            let said: Value = serde_json::from_str(&asked.body).unwrap();
            if said.get("tools").is_some() {
                counted.fetch_add(1, Ordering::SeqCst);
                whole(
                    stream,
                    "400 Bad Request",
                    r#"{"error":"registry.ollama.ai/library/qwen:latest does not support tools"}"#,
                );
                return;
            }
            let system = said["messages"][0]["content"].as_str().unwrap();
            chunked_head(stream);
            chunk(
                stream,
                &format!("{{\"message\":{{\"content\":\"{system}|plain\"}},\"done\":true}}\n"),
            );
            chunk(stream, "");
        });
        let (session, woken) = in_folder(address, &dir.join("project"));
        for _ in 0..2 {
            session.send("hello", &[]);
            let events = wait_for(&session, &woken, turn_ended);
            let (system, answered) = last_said(&events);
            assert!(system.contains("You cannot read its files"), "{system}");
            assert_eq!(answered, "plain");
        }
        // Offered once, and not again.
        assert_eq!(offered.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn pictures_are_said_as_base64_and_dropped_when_refused() {
        // As Ollama 0.40 does: a model that sees takes `images` beside the
        // words; one that does not answers 400, in these words.
        let address = serve(|asked, stream| {
            let said: Value = serde_json::from_str(&asked.body).unwrap();
            let messages = said["messages"].as_array().unwrap();
            let pictures: Vec<&Value> = messages
                .iter()
                .filter(|message| message.get("images").is_some())
                .collect();
            if said["model"] == "blind" && !pictures.is_empty() {
                return whole(
                    stream,
                    "400 Bad Request",
                    r#"{"error":"Multimodal data provided, but model does not support multimodal requests."}"#,
                );
            }
            let seen = match pictures.as_slice() {
                [] => "no picture".to_string(),
                [message] => format!(
                    "{} with {}",
                    message["content"].as_str().unwrap(),
                    message["images"]
                ),
                _ => "several".to_string(),
            }
            .replace('"', "'");
            chunked_head(stream);
            chunk(
                stream,
                &format!("{{\"message\":{{\"content\":\"{seen}\"}},\"done\":true}}\n"),
            );
            chunk(stream, "");
        });
        let picture = Image {
            media_type: "image/png".to_string(),
            bytes: Arc::from(&b"\x89PNG\r\n\x1a\n\xff"[..]),
        };
        let told = |events: Vec<Event>| match events.as_slice() {
            [Event::Said { text, .. }, Event::TurnEnded { failure: None }] => text.clone(),
            other => panic!("heard {other:?}"),
        };
        let (session, woken) = session(&address, "seeing");
        session.send("look", std::slice::from_ref(&picture));
        assert_eq!(
            told(wait_for(&session, &woken, turn_ended)),
            "look with ['iVBORw0KGgr/']"
        );
        // It is part of the conversation: the next turn says it again,
        // with the message it came with.
        session.send("and again", &[]);
        assert_eq!(
            told(wait_for(&session, &woken, turn_ended)),
            "look with ['iVBORw0KGgr/']"
        );

        // What a model that can't see says of it is shown, and the
        // conversation goes on without the picture.
        let (session, woken) = self::session(&address, "blind");
        session.send("look", std::slice::from_ref(&picture));
        assert_eq!(
            wait_for(&session, &woken, turn_ended),
            [Event::TurnEnded {
                failure: Some(
                    "Multimodal data provided, but model does not support multimodal requests."
                        .to_string()
                )
            }]
        );
        session.send("in words, then", &[]);
        assert_eq!(told(wait_for(&session, &woken, turn_ended)), "no picture");
    }

    #[test]
    fn a_turn_is_stopped_by_hanging_up() {
        let address = serve(|_, stream| {
            chunked_head(stream);
            chunk(
                stream,
                "{\"message\":{\"content\":\"One\"},\"done\":false}\n",
            );
            // Goes on for as long as someone listens.
            let mut rest = [0; 1];
            let _ = stream.read_exact(&mut rest);
        });
        let (session, woken) = session(&address, "qwen");
        session.send("count", &[]);
        wait_for(&session, &woken, |events| !events.is_empty());
        session.stop();
        // Stopped, not failed.
        assert_eq!(
            wait_for(&session, &woken, turn_ended),
            [Event::TurnEnded { failure: None }]
        );
    }

    #[test]
    fn a_turn_is_stopped_before_its_answer_begins() {
        // A model that is being brought into memory: the request is
        // taken, and nothing comes back for as long as someone waits.
        let (taken, asked) = mpsc::channel();
        let address = serve(move |_, stream| {
            taken.send(()).ok();
            let mut rest = [0; 1];
            let _ = stream.read_exact(&mut rest);
        });
        let (session, woken) = session(&address, "big");
        session.send("hello", &[]);
        asked.recv_timeout(Duration::from_secs(20)).unwrap();
        let start = std::time::Instant::now();
        session.stop();
        assert_eq!(
            wait_for(&session, &woken, turn_ended),
            [Event::TurnEnded { failure: None }]
        );
        assert!(start.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn what_the_server_refuses_is_said_in_its_words() {
        let address = serve(|_, stream| {
            whole(
                stream,
                "404 Not Found",
                r#"{"error":"model 'nope' not found"}"#,
            );
        });
        let (session, woken) = session(&address, "nope");
        session.send("hello", &[]);
        assert_eq!(
            wait_for(&session, &woken, turn_ended),
            [Event::TurnEnded {
                failure: Some("model 'nope' not found".to_string())
            }]
        );
        // An error in the middle of an answer, and no model at all.
        let address = serve(|_, stream| {
            chunked_head(stream);
            chunk(stream, "{\"error\":\"out of memory\"}\n");
            chunk(stream, "");
        });
        let (session, woken) = self::session(&address, "");
        session.send("hello", &[]);
        assert_eq!(
            wait_for(&session, &woken, turn_ended),
            [Event::TurnEnded {
                failure: Some("Choose a model first.".to_string())
            }]
        );
        session.set_model("big");
        session.send("hello", &[]);
        assert_eq!(
            wait_for(&session, &woken, turn_ended),
            [Event::TurnEnded {
                failure: Some("out of memory".to_string())
            }]
        );
    }
}
