//! Norma's own MCP server, through which Claude Code hands a task to a
//! chain of models of Ollama's (`crate::chains`): one tool, `delegate`,
//! given the chain's name and the task. The chain's first model is asked
//! and, if it fails, the next; what the one that answered said is the
//! tool's answer, with who said it.
//!
//! It listens on this machine alone (`127.0.0.1`, a port the system
//! gives), over MCP's Streamable HTTP with plain JSON answers, for as
//! long as it is kept. A conversation's Claude Code is told where it is
//! and a key of its own ([`Server::config`], passed as `--mcp-config`);
//! a request without a key it was given, from a page in a browser
//! (`Origin`), or for another host is refused. Any program on the
//! machine can reach the port, so whatever it is sent is answered, never
//! a panic, and what is read is limited.
//!
//! A model handed a task sees only the task: no files, no tools. Each
//! connection is a thread of its own, and each task one request to
//! Ollama, which is hung up on to stop it ([`Server::cancel`]). Blocking,
//! but on threads of its own; nothing here waits on the caller.

use std::{
    collections::{HashMap, hash_map::RandomState},
    hash::{BuildHasher, Hasher},
    io::{self, BufRead, BufReader, Read, Write},
    net::{Shutdown, SocketAddr, TcpListener, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use serde_json::{Value, json};

use super::{Provider, http, locked, ollama};
use crate::chains::{Chain, Chains};

/// What Claude Code calls the server, and the tool: `mcp__norma__delegate`
/// to it.
pub const SERVER: &str = "norma";
pub const TOOL: &str = "delegate";
/// The longest head and body of a request that is read.
const LONGEST_HEAD: u64 = 16 * 1024;
const LONGEST_BODY: usize = 1024 * 1024;
/// The most connections served at once; more are refused.
const MOST_CONNECTIONS: usize = 32;
/// How long a request may take to arrive.
const READ_TIMEOUT: Duration = Duration::from_secs(30);
/// How long Claude Code is to wait for a task: a model may first have to
/// be brought into memory, and its answer may be long. Claude Code gives
/// up after 60 seconds unless told otherwise (`MCP_TOOL_TIMEOUT`).
pub const TASK_TIMEOUT: Duration = Duration::from_secs(10 * 60);
/// What a model handed a task is told first.
const TOLD: &str = "You are handed one task by Claude, an AI model working with the user \
                    in Norma, a code editor. Do the task and answer with the result alone. \
                    You can't read files or run anything: all you have is what the task says.";

/// The server, for as long as it is kept: dropping it stops it, and the
/// tasks it was handed.
pub struct Server {
    shared: Arc<Shared>,
    address: SocketAddr,
}

struct Shared {
    /// The chains as they are now: what is offered and what a task is
    /// handed to.
    chains: Mutex<Chains>,
    /// Where Ollama is, as `agent::Options::host` says it.
    host: Option<String>,
    /// The keys given out, and whom each was given to.
    keys: Mutex<HashMap<String, u64>>,
    /// The tasks under way.
    running: Mutex<Vec<Running>>,
    /// Counts the tasks, to name each.
    tasks: AtomicU64,
    connections: AtomicUsize,
    stopped: AtomicBool,
}

/// A task under way.
struct Running {
    number: u64,
    /// Whose key it came with.
    caller: u64,
    /// The id of the request that asked for it, as the caller gave it.
    request: Value,
    /// The chain it was handed to, by its id.
    chain: String,
    /// The connection to Ollama of the model working on it, to hang up
    /// on.
    asking: Option<TcpStream>,
    cancelled: bool,
}

impl Server {
    /// Starts listening, on a port of this machine the system gives.
    pub fn start(chains: Chains, host: Option<String>) -> io::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let address = listener.local_addr()?;
        let shared = Arc::new(Shared {
            chains: Mutex::new(chains),
            host,
            keys: Mutex::new(HashMap::new()),
            running: Mutex::new(Vec::new()),
            tasks: AtomicU64::new(0),
            connections: AtomicUsize::new(0),
            stopped: AtomicBool::new(false),
        });
        let listening = shared.clone();
        thread::Builder::new()
            .name("norma-mcp".into())
            .spawn(move || listen(listener, address, listening))?;
        Ok(Self { shared, address })
    }

    /// Where it listens.
    pub fn address(&self) -> SocketAddr {
        self.address
    }

    /// The chains are these from now on. A Claude Code started before
    /// was told the names there were then; a task for one no longer
    /// there is refused with the names there are.
    pub fn set_chains(&self, chains: Chains) {
        *locked(&self.shared.chains) = chains;
    }

    /// A new key, for `caller`: what it is handed tasks by.
    pub fn key_for(&self, caller: u64) -> String {
        let key = new_key();
        locked(&self.shared.keys).insert(key.clone(), caller);
        key
    }

    /// What Claude Code is given as `--mcp-config` with `key`.
    pub fn config(&self, key: &str) -> String {
        json!({
            "mcpServers": {
                SERVER: {
                    "type": "http",
                    "url": format!("http://{}/mcp", self.address),
                    "headers": {"Authorization": format!("Bearer {key}")},
                }
            }
        })
        .to_string()
    }

    /// Stops the tasks `caller` handed over; its keys still work.
    pub fn cancel(&self, caller: u64) {
        self.cancel_where(|running| running.caller == caller);
    }

    /// Stops the tasks `caller` handed over, and takes its keys back.
    pub fn forget(&self, caller: u64) {
        locked(&self.shared.keys).retain(|_, whose| *whose != caller);
        self.cancel(caller);
    }

    /// Stops the tasks handed to the chain `id`.
    pub fn cancel_chain(&self, id: &str) {
        self.cancel_where(|running| running.chain == id);
    }

    /// How many tasks are under way. For tests.
    pub fn running(&self) -> usize {
        locked(&self.shared.running).len()
    }

    fn cancel_where(&self, which: impl Fn(&Running) -> bool) {
        cancel_where(&self.shared, which);
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.shared.stopped.store(true, Ordering::SeqCst);
        cancel_where(&self.shared, |_| true);
        // What waits for the next connection is woken to see that it is
        // over.
        TcpStream::connect_timeout(&self.address, Duration::from_secs(1)).ok();
    }
}

fn cancel_where(shared: &Shared, which: impl Fn(&Running) -> bool) {
    for running in locked(&shared.running).iter_mut().filter(|it| which(it)) {
        running.cancelled = true;
        if let Some(asking) = running.asking.take() {
            asking.shutdown(Shutdown::Both).ok();
        }
    }
}

/// A key no one can guess: two hashes keyed by the system's randomness.
fn new_key() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    (0..2u64)
        .map(|part| {
            let mut hasher = RandomState::new().build_hasher();
            hasher.write_u64(part);
            hasher.write_u128(nanos);
            format!("{:016x}", hasher.finish())
        })
        .collect()
}

fn listen(listener: TcpListener, address: SocketAddr, shared: Arc<Shared>) {
    for stream in listener.incoming() {
        if shared.stopped.load(Ordering::SeqCst) {
            break;
        }
        let Ok(mut stream) = stream else {
            continue;
        };
        if shared.connections.fetch_add(1, Ordering::SeqCst) >= MOST_CONNECTIONS {
            shared.connections.fetch_sub(1, Ordering::SeqCst);
            reply(&mut stream, 503, "Service Unavailable", None);
            continue;
        }
        let serving = shared.clone();
        let started = thread::Builder::new()
            .name("norma-mcp-call".into())
            .spawn(move || {
                serve(stream, address, &serving);
                serving.connections.fetch_sub(1, Ordering::SeqCst);
            });
        if started.is_err() {
            shared.connections.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

/// A request, as far as it is read.
struct Request {
    method: String,
    path: String,
    /// By their names in small letters.
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

/// Reads a request; or what to answer when it can't be.
fn read(stream: &TcpStream) -> Result<Request, (u16, &'static str)> {
    const BAD: (u16, &str) = (400, "Bad Request");
    let mut from = BufReader::new(stream.try_clone().map_err(|_| BAD)?);
    let mut head = from.by_ref().take(LONGEST_HEAD);
    let mut line = String::new();
    head.read_line(&mut line).map_err(|_| BAD)?;
    let mut parts = line.split_whitespace();
    let (Some(method), Some(path)) = (parts.next(), parts.next()) else {
        return Err(BAD);
    };
    let (method, path) = (method.to_string(), path.to_string());
    let mut headers = HashMap::new();
    loop {
        line.clear();
        let read = head.read_line(&mut line).map_err(|_| BAD)?;
        if read == 0 {
            // The head was cut off, or longer than is read.
            return Err((431, "Request Header Fields Too Large"));
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_string());
        }
    }
    let mut body = Vec::new();
    if method == "POST" {
        if headers.contains_key("transfer-encoding") {
            return Err((411, "Length Required"));
        }
        let length: usize = headers
            .get("content-length")
            .ok_or((411, "Length Required"))?
            .parse()
            .map_err(|_| BAD)?;
        if length > LONGEST_BODY {
            return Err((413, "Content Too Large"));
        }
        body.resize(length, 0);
        from.read_exact(&mut body).map_err(|_| BAD)?;
    }
    Ok(Request {
        method,
        path,
        headers,
        body,
    })
}

/// Writes an answer, which is the last thing on the connection.
fn reply(stream: &mut TcpStream, status: u16, reason: &str, body: Option<&Value>) {
    let body = body.map(Value::to_string).unwrap_or_default();
    let kind = if body.is_empty() {
        String::new()
    } else {
        "Content-Type: application/json\r\n".to_string()
    };
    let allow = if status == 405 { "Allow: POST\r\n" } else { "" };
    write!(
        stream,
        "HTTP/1.1 {status} {reason}\r\n{kind}{allow}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .ok();
    stream.flush().ok();
}

/// Answers one connection: one request.
fn serve(mut stream: TcpStream, address: SocketAddr, shared: &Shared) {
    stream.set_read_timeout(Some(READ_TIMEOUT)).ok();
    let request = match read(&stream) {
        Ok(request) => request,
        Err((status, reason)) => {
            reply(&mut stream, status, reason, None);
            // What is left unread is read and dropped, a little and not
            // for long: closed with it unread, the connection would be
            // reset, and the answer lost on the way.
            stream.shutdown(Shutdown::Write).ok();
            stream.set_read_timeout(Some(Duration::from_secs(1))).ok();
            io::copy(
                &mut (&stream).take(LONGEST_HEAD + LONGEST_BODY as u64),
                &mut io::sink(),
            )
            .ok();
            return;
        }
    };
    // Only for this machine's own address, and never from a page: a page
    // in a browser may be made to reach it under another name.
    let host = request.headers.get("host").map(String::as_str);
    let port = address.port();
    let ours = [format!("127.0.0.1:{port}"), format!("localhost:{port}")];
    if !host.is_some_and(|host| ours.iter().any(|ours| ours == host))
        || request.headers.contains_key("origin")
    {
        return reply(&mut stream, 403, "Forbidden", None);
    }
    let caller = request
        .headers
        .get("authorization")
        .and_then(|value| value.strip_prefix("Bearer "))
        .and_then(|key| locked(&shared.keys).get(key.trim()).copied());
    let Some(caller) = caller else {
        return reply(&mut stream, 401, "Unauthorized", None);
    };
    if request.path != "/mcp" {
        return reply(&mut stream, 404, "Not Found", None);
    }
    if request.method != "POST" {
        // No stream of news: there is none to say.
        return reply(&mut stream, 405, "Method Not Allowed", None);
    }
    let Ok(message) = serde_json::from_slice::<Value>(&request.body) else {
        let error = failure(Value::Null, -32700, "The request is not JSON.");
        return reply(&mut stream, 400, "Bad Request", Some(&error));
    };
    match answer(shared, caller, &message) {
        Some(answer) => reply(&mut stream, 200, "OK", Some(&answer)),
        None => reply(&mut stream, 202, "Accepted", None),
    }
}

fn failure(id: Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

/// What a message of JSON-RPC is answered; nothing for a notification.
fn answer(shared: &Shared, caller: u64, message: &Value) -> Option<Value> {
    let Some(method) = message.get("method").and_then(Value::as_str) else {
        return Some(failure(
            message.get("id").cloned().unwrap_or(Value::Null),
            -32600,
            "Not a request.",
        ));
    };
    let params = message.get("params").unwrap_or(&Value::Null);
    let Some(id) = message.get("id").cloned() else {
        // A task Claude Code no longer waits for is stopped.
        if method == "notifications/cancelled"
            && let Some(request) = params.get("requestId")
        {
            cancel_where(shared, |running| {
                running.caller == caller && running.request == *request
            });
        }
        return None;
    };
    let result = match method {
        "initialize" => json!({
            "protocolVersion": params
                .get("protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or("2025-06-18"),
            "capabilities": {"tools": {"listChanged": false}},
            "serverInfo": {"name": SERVER, "version": env!("CARGO_PKG_VERSION")},
            "instructions": instructions(&locked(&shared.chains)),
        }),
        "ping" => json!({}),
        "tools/list" => json!({"tools": [tool(&locked(&shared.chains))]}),
        "tools/call" if params.get("name").and_then(Value::as_str) == Some(TOOL) => {
            let arguments = params.get("arguments").unwrap_or(&Value::Null);
            delegate(shared, caller, &id, arguments)
        }
        "tools/call" => return Some(failure(id, -32602, "No such tool.")),
        _ => return Some(failure(id, -32601, "Not something this server does.")),
    };
    Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
}

/// What Claude Code is told of the server as it starts, which it keeps
/// in view: a tool may be out of view until looked for, and the chains
/// are what says when to hand a task over.
fn instructions(chains: &Chains) -> String {
    format!(
        "The user set up chains of models running on their own machine (Ollama) for you to \
         hand tasks to with the `{TOOL}` tool of this server, where they fit what the chain is \
         for. Prefer doing that to doing such a task yourself. The model sees only the task \
         text, so put in it everything needed, and check what it answers.\n\n{}",
        chain_list(chains)
    )
}

/// The chains, a line each: the name, the models and what it is for.
fn chain_list(chains: &Chains) -> String {
    let listed: Vec<String> = chains
        .all()
        .iter()
        .map(|chain| match chain.description.is_empty() {
            true => format!("- \"{}\" ({})", chain.name, chain.shown_models()),
            false => format!(
                "- \"{}\" ({}): {}",
                chain.name,
                chain.shown_models(),
                chain.description
            ),
        })
        .collect();
    format!("The chains:\n{}", listed.join("\n"))
}

/// The tool, as it is offered: what each chain is for is what tells
/// Claude Code when to hand it a task.
fn tool(chains: &Chains) -> Value {
    let names: Vec<&str> = chains
        .all()
        .iter()
        .map(|chain| chain.name.as_str())
        .collect();
    json!({
        "name": TOOL,
        "title": "Hand a task to a model on this machine",
        "description": format!(
            "Hands a self-contained task to a model running on the user's machine (Ollama), \
             through one of the chains of models the user made: the chain's first model \
             answers, the next if it fails. Use it for work the user meant for these models, \
             as each chain's description says. The model sees only the task: it can't read \
             files or run anything, so put in the task all it needs. It may be slow, and it is \
             less able than you: check what it answers.\n\n{}",
            chain_list(chains)
        ),
        "inputSchema": {
            "type": "object",
            "properties": {
                "chain": {
                    "type": "string",
                    "description": "The name of the chain to hand the task to.",
                    "enum": names,
                },
                "task": {
                    "type": "string",
                    "description": "The task, with everything needed to do it.",
                },
            },
            "required": ["chain", "task"],
        },
    })
}

/// A tool's answer of `text`.
fn said(text: &str, is_error: bool) -> Value {
    json!({"content": [{"type": "text", "text": text}], "isError": is_error})
}

/// Hands a task to a chain: its models are asked in order until one
/// answers.
fn delegate(shared: &Shared, caller: u64, request: &Value, arguments: &Value) -> Value {
    let text = |field: &str| {
        arguments
            .get(field)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
    };
    let (Some(name), Some(task)) = (text("chain"), text("task")) else {
        return said(
            "Say which chain (`chain`) and what the task is (`task`).",
            true,
        );
    };
    let chain: Option<Chain> = locked(&shared.chains).named(name).cloned();
    let Some(chain) = chain else {
        let names: Vec<String> = locked(&shared.chains)
            .all()
            .iter()
            .map(|chain| format!("\"{}\"", chain.name))
            .collect();
        return said(
            &match names.is_empty() {
                true => format!("There is no chain called \"{name}\": there are none now."),
                false => format!(
                    "There is no chain called \"{name}\". The chains: {}.",
                    names.join(", ")
                ),
            },
            true,
        );
    };
    let number = shared.tasks.fetch_add(1, Ordering::SeqCst) + 1;
    locked(&shared.running).push(Running {
        number,
        caller,
        request: request.clone(),
        chain: chain.id.clone(),
        asking: None,
        cancelled: false,
    });
    let mut failed: Vec<String> = Vec::new();
    let mut answer = None;
    for link in &chain.models {
        if is_cancelled(shared, number) {
            break;
        }
        if link.provider != Provider::Ollama {
            failed.push(format!("{}: not a model of Ollama's", link.name));
            continue;
        }
        match ask(shared, number, &link.id, task) {
            Ok(text) => {
                answer = Some((link.name.clone(), text));
                break;
            }
            Err(why) => failed.push(format!("{}: {why}", link.name)),
        }
    }
    let cancelled = is_cancelled(shared, number);
    locked(&shared.running).retain(|running| running.number != number);
    if cancelled {
        return said("Stopped.", true);
    }
    match answer {
        Some((model, text)) => {
            let who = match failed.is_empty() {
                true => format!("(Answered by {model}, of the chain \"{}\".)", chain.name),
                false => format!(
                    "(Answered by {model}, of the chain \"{}\", after {}.)",
                    chain.name,
                    failed.join("; ")
                ),
            };
            json!({
                "content": [{"type": "text", "text": text}, {"type": "text", "text": who}],
                "isError": false,
            })
        }
        None => said(
            &format!(
                "No model of the chain \"{}\" answered ({}). Do the task another way.",
                chain.name,
                failed.join("; ")
            ),
            true,
        ),
    }
}

fn is_cancelled(shared: &Shared, number: u64) -> bool {
    locked(&shared.running)
        .iter()
        .any(|running| running.number == number && running.cancelled)
}

/// Asks the model `model` of Ollama's to do `task`, and gives what it
/// said; or why it did not.
fn ask(shared: &Shared, number: u64, model: &str, task: &str) -> Result<String, String> {
    let address = ollama::address(shared.host.as_deref());
    let body = json!({
        "model": model,
        "messages": [
            {"role": "system", "content": TOLD},
            {"role": "user", "content": task},
        ],
        "stream": false,
    })
    .to_string();
    let connection = http::connect(&address).map_err(|error| ollama::explain(&address, &error))?;
    // Kept to hang up on; a task stopped meanwhile is not asked.
    {
        let mut running = locked(&shared.running);
        let Some(this) = running.iter_mut().find(|it| it.number == number) else {
            return Err("stopped".to_string());
        };
        if this.cancelled {
            return Err("stopped".to_string());
        }
        this.asking = connection.try_clone().ok();
    }
    let response = http::ask(connection, &address, "POST", "/api/chat", Some(&body))
        .map_err(|error| ollama::explain(&address, &error))?;
    let status = response.status;
    let text = response
        .text()
        .map_err(|error| ollama::explain(&address, &error))?;
    if status != 200 {
        return Err(ollama::refusal(status, &text));
    }
    let said: Value = serde_json::from_str(&text).map_err(|_| "it said no JSON".to_string())?;
    if let Some(error) = said.get("error").and_then(Value::as_str) {
        return Err(error.to_string());
    }
    let answer = said
        .get("message")
        .and_then(|message| message.get("content"))
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if answer.is_empty() {
        return Err("it said nothing".to_string());
    }
    Ok(answer.to_string())
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::{
        super::http::testing::{nobody, whole},
        *,
    };
    use crate::agent::http::testing::serve as stand_in;
    use crate::chains::Link;

    fn link(id: &str) -> Link {
        Link {
            provider: Provider::Ollama,
            id: id.to_string(),
            name: id.strip_suffix(":latest").unwrap_or(id).to_string(),
        }
    }

    fn chains(of: &[(&str, &str, &[&str])]) -> Chains {
        let mut chains = Chains::default();
        for (id, name, models) in of {
            assert!(chains.put(Chain {
                id: id.to_string(),
                name: name.to_string(),
                description: format!("for {name}"),
                models: models.iter().map(|model| link(model)).collect(),
            }));
        }
        chains
    }

    /// Stands in for Ollama: `broken` fails to load, `slow` answers
    /// only once told to by the test (or never), the rest say which
    /// model they are and what they were asked.
    fn ollama(slow: Option<mpsc::Receiver<()>>) -> String {
        let slow = Mutex::new(slow);
        stand_in(move |asked, stream| {
            let said: Value = serde_json::from_str(&asked.body).unwrap();
            let model = said["model"].as_str().unwrap().to_string();
            assert_eq!(said["stream"], false);
            assert_eq!(said["messages"][0]["role"], "system");
            let task = said["messages"][1]["content"].as_str().unwrap().to_string();
            match model.as_str() {
                "broken:latest" => whole(
                    stream,
                    "500 Internal Server Error",
                    r#"{"error":"model failed to load"}"#,
                ),
                "silent:latest" => whole(
                    stream,
                    "200 OK",
                    r#"{"message":{"content":"  "},"done":true}"#,
                ),
                "slow:latest" => {
                    if let Some(go) = locked(&slow).take() {
                        go.recv().ok();
                    }
                    whole(
                        stream,
                        "200 OK",
                        r#"{"message":{"content":"late"},"done":true}"#,
                    );
                }
                _ => whole(
                    stream,
                    "200 OK",
                    &json!({"message": {"content": format!("{model} did: {task}")}, "done": true})
                        .to_string(),
                ),
            }
        })
    }

    /// Posts `body` to the server at `address`, with these headers, and
    /// gives the status and what came back.
    fn post(address: SocketAddr, headers: &[(&str, String)], body: &str) -> (u16, String) {
        let mut stream = TcpStream::connect(address).unwrap();
        let mut head = format!("POST /mcp HTTP/1.1\r\nContent-Length: {}\r\n", body.len());
        for (name, value) in headers {
            head.push_str(&format!("{name}: {value}\r\n"));
        }
        head.push_str("\r\n");
        stream.write_all(head.as_bytes()).unwrap();
        stream.write_all(body.as_bytes()).unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        let status = answer
            .split_whitespace()
            .nth(1)
            .and_then(|status| status.parse().ok())
            .unwrap_or(0);
        let body = answer
            .split_once("\r\n\r\n")
            .map_or(String::new(), |(_, body)| body.to_string());
        (status, body)
    }

    fn headers(address: SocketAddr, key: &str) -> Vec<(&'static str, String)> {
        vec![
            ("Host", address.to_string()),
            ("Authorization", format!("Bearer {key}")),
            ("Accept", "application/json, text/event-stream".to_string()),
        ]
    }

    fn call(server: &Server, key: &str, id: u64, method: &str, params: Value) -> Value {
        let body = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        let (status, body) = post(
            server.address(),
            &headers(server.address(), key),
            &body.to_string(),
        );
        assert_eq!(status, 200, "{body}");
        serde_json::from_str(&body).unwrap()
    }

    fn texts(answer: &Value) -> Vec<String> {
        answer["result"]["content"]
            .as_array()
            .unwrap()
            .iter()
            .map(|part| part["text"].as_str().unwrap().to_string())
            .collect()
    }

    #[test]
    fn claude_code_is_told_where_it_is_with_a_key() {
        let server = Server::start(Chains::default(), None).unwrap();
        let key = server.key_for(7);
        assert_eq!(key.len(), 32);
        assert_ne!(key, server.key_for(7));
        let config: Value = serde_json::from_str(&server.config(&key)).unwrap();
        let norma = &config["mcpServers"]["norma"];
        assert_eq!(norma["type"], "http");
        assert_eq!(
            norma["url"],
            format!("http://127.0.0.1:{}/mcp", server.address().port())
        );
        assert_eq!(norma["headers"]["Authorization"], format!("Bearer {key}"));
    }

    #[test]
    fn it_says_what_it_is_and_offers_the_chains() {
        let server = Server::start(
            chains(&[("a", "Local first", &["qwen:latest", "llama3.2:3b"])]),
            None,
        )
        .unwrap();
        let key = server.key_for(1);
        let started = call(
            &server,
            &key,
            0,
            "initialize",
            json!({"protocolVersion": "2025-11-25"}),
        );
        assert_eq!(started["result"]["protocolVersion"], "2025-11-25");
        assert_eq!(started["result"]["serverInfo"]["name"], "norma");
        // What it is told to keep in view names the chains and what each
        // is for.
        let told = started["result"]["instructions"].as_str().unwrap();
        assert!(told.contains("`delegate`"), "{told}");
        assert!(
            told.contains("- \"Local first\" (qwen → llama3.2:3b): for Local first"),
            "{told}"
        );
        // What Claude Code asks first, which this server does not know.
        let probe = call(&server, &key, 1, "server/discover", json!({}));
        assert_eq!(probe["error"]["code"], -32601);
        let tools = call(&server, &key, 2, "tools/list", json!({}));
        let tool = &tools["result"]["tools"][0];
        assert_eq!(tool["name"], "delegate");
        let description = tool["description"].as_str().unwrap();
        assert!(
            description.contains("- \"Local first\" (qwen → llama3.2:3b): for Local first"),
            "{description}"
        );
        assert_eq!(
            tool["inputSchema"]["properties"]["chain"]["enum"],
            json!(["Local first"])
        );
        // Changed, the chains are offered as they are.
        server.set_chains(chains(&[("b", "Other", &["qwen:latest"])]));
        let tools = call(&server, &key, 3, "tools/list", json!({}));
        assert_eq!(
            tools["result"]["tools"][0]["inputSchema"]["properties"]["chain"]["enum"],
            json!(["Other"])
        );
        // A notification is taken and not answered.
        let (status, body) = post(
            server.address(),
            &headers(server.address(), &key),
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        );
        assert_eq!((status, body.as_str()), (202, ""));
    }

    #[test]
    fn a_task_is_answered_by_the_first_model_that_can() {
        let host = ollama(None);
        let server = Server::start(
            chains(&[
                ("a", "Local first", &["qwen:latest", "llama3.2:3b"]),
                (
                    "b",
                    "Broken first",
                    &["broken:latest", "silent:latest", "qwen:latest"],
                ),
                ("c", "All broken", &["broken:latest", "silent:latest"]),
            ]),
            Some(host),
        )
        .unwrap();
        let key = server.key_for(1);
        let task = |chain: &str| json!({"name": "delegate", "arguments": {"chain": chain, "task": "sum 2 and 2"}});
        let answer = call(&server, &key, 1, "tools/call", task("local FIRST"));
        assert_eq!(answer["result"]["isError"], false);
        assert_eq!(
            texts(&answer),
            [
                "qwen:latest did: sum 2 and 2",
                "(Answered by qwen, of the chain \"Local first\".)"
            ]
        );
        // One that fails, or says nothing, is followed by the next.
        let answer = call(&server, &key, 2, "tools/call", task("Broken first"));
        assert_eq!(
            texts(&answer)[1],
            "(Answered by qwen, of the chain \"Broken first\", after broken: model failed to \
             load; silent: it said nothing.)"
        );
        let answer = call(&server, &key, 3, "tools/call", task("All broken"));
        assert_eq!(answer["result"]["isError"], true);
        assert_eq!(
            texts(&answer),
            [
                "No model of the chain \"All broken\" answered (broken: model failed to load; \
              silent: it said nothing). Do the task another way."
            ]
        );
        // A chain that is not there is said so, with those that are.
        let answer = call(&server, &key, 4, "tools/call", task("Gone"));
        assert_eq!(
            texts(&answer),
            [
                "There is no chain called \"Gone\". The chains: \"Local first\", \"Broken first\", \
              \"All broken\"."
            ]
        );
        let answer = call(
            &server,
            &key,
            5,
            "tools/call",
            json!({"name": "delegate", "arguments": {"chain": "Local first"}}),
        );
        assert_eq!(answer["result"]["isError"], true);
        let answer = call(&server, &key, 6, "tools/call", json!({"name": "other"}));
        assert_eq!(answer["error"]["code"], -32602);
        assert_eq!(server.running(), 0);
    }

    #[test]
    fn ollama_not_there_is_said_so() {
        let (host, _free) = nobody();
        let server =
            Server::start(chains(&[("a", "Local", &["qwen:latest"])]), Some(host)).unwrap();
        let key = server.key_for(1);
        let answer = call(
            &server,
            &key,
            1,
            "tools/call",
            json!({"name": "delegate", "arguments": {"chain": "Local", "task": "x"}}),
        );
        assert_eq!(answer["result"]["isError"], true);
        assert!(texts(&answer)[0].contains("is not running"), "{answer}");
    }

    #[test]
    fn a_task_is_stopped_by_its_caller_or_by_claude_code() {
        for how in ["caller", "notification", "chain", "forget", "drop"] {
            let (go, wait) = mpsc::channel();
            let host = ollama(Some(wait));
            let mut server = Some(
                Server::start(
                    chains(&[("a", "Slow", &["slow:latest", "qwen:latest"])]),
                    Some(host),
                )
                .unwrap(),
            );
            let live = server.as_ref().unwrap();
            let key = live.key_for(9);
            let address = live.address();
            let (said, heard) = mpsc::channel();
            let headers = headers(address, &key);
            thread::spawn(move || {
                let body = json!({"jsonrpc": "2.0", "id": 41, "method": "tools/call",
                    "params": {"name": "delegate", "arguments": {"chain": "Slow", "task": "x"}}});
                said.send(post(address, &headers, &body.to_string())).ok();
            });
            let start = std::time::Instant::now();
            while live.running() == 0 || locked(&live.shared.running)[0].asking.is_none() {
                assert!(start.elapsed() < Duration::from_secs(10), "never asked");
                thread::sleep(Duration::from_millis(10));
            }
            match how {
                "caller" => live.cancel(9),
                "notification" => {
                    // Another caller's notification stops nothing.
                    let other = live.key_for(10);
                    let cancel = r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":41}}"#;
                    post(address, &headers_of(address, &other), cancel);
                    assert!(heard.recv_timeout(Duration::from_millis(200)).is_err());
                    post(address, &headers_of(address, &key), cancel);
                }
                "chain" => live.cancel_chain("a"),
                "forget" => live.forget(9),
                _ => {
                    server.take();
                }
            }
            if how == "drop" {
                // Nobody is left to answer; the connection is closed.
                let (status, _) = heard.recv_timeout(Duration::from_secs(10)).unwrap();
                assert!(status == 200 || status == 0, "{how}: {status}");
            } else {
                let (status, body) = heard.recv_timeout(Duration::from_secs(10)).unwrap();
                assert_eq!(status, 200, "{how}");
                let answer: Value = serde_json::from_str(&body).unwrap();
                // Stopped, the next model is not asked.
                assert_eq!(texts(&answer), ["Stopped."], "{how}");
                assert_eq!(server.as_ref().unwrap().running(), 0);
            }
            go.send(()).ok();
            if how == "forget" {
                let (status, _) = post(
                    address,
                    &headers_of(address, &key),
                    r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#,
                );
                assert_eq!(status, 401);
            }
        }
    }

    fn headers_of(address: SocketAddr, key: &str) -> Vec<(&'static str, String)> {
        headers(address, key)
    }

    #[test]
    fn what_is_not_from_claude_code_is_refused() {
        let server = Server::start(Chains::default(), None).unwrap();
        let address = server.address();
        let key = server.key_for(1);
        let ping = r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#;
        let status = |headers: &[(&str, String)], body: &str| post(address, headers, body).0;
        assert_eq!(status(&headers(address, &key), ping), 200);
        // No key, or one never given out.
        assert_eq!(status(&[("Host", address.to_string())], ping), 401);
        assert_eq!(status(&headers(address, "0123"), ping), 401);
        // Another host, or a page.
        let mut elsewhere = headers(address, &key);
        elsewhere[0].1 = format!("evil.example:{}", address.port());
        assert_eq!(status(&elsewhere, ping), 403);
        let mut page = headers(address, &key);
        page.push(("Origin", "https://evil.example".to_string()));
        assert_eq!(status(&page, ping), 403);
        let mut local = headers(address, &key);
        local[0].1 = format!("localhost:{}", address.port());
        assert_eq!(status(&local, ping), 200);
        // What is not JSON-RPC.
        let (code, body) = post(address, &headers(address, &key), "not json");
        assert_eq!(code, 400);
        assert_eq!(
            serde_json::from_str::<Value>(&body).unwrap()["error"]["code"],
            -32700
        );
        let (_, body) = post(address, &headers(address, &key), "[1, 2]");
        assert_eq!(
            serde_json::from_str::<Value>(&body).unwrap()["error"]["code"],
            -32600
        );
        let (_, body) = post(address, &headers(address, &key), r#"{"id":3,"method":7}"#);
        assert_eq!(
            serde_json::from_str::<Value>(&body).unwrap()["error"]["code"],
            -32600
        );
        // A stream of news is not offered.
        let mut stream = TcpStream::connect(address).unwrap();
        write!(
            stream,
            "GET /mcp HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer {key}\r\n\r\n"
        )
        .unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        assert!(answer.starts_with("HTTP/1.1 405"), "{answer}");
        // Too much is not read.
        let mut stream = TcpStream::connect(address).unwrap();
        write!(
            stream,
            "POST /mcp HTTP/1.1\r\nHost: {address}\r\nContent-Length: {}\r\n\r\n",
            LONGEST_BODY + 1
        )
        .unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        assert!(answer.starts_with("HTTP/1.1 413"), "{answer}");
        let mut stream = TcpStream::connect(address).unwrap();
        let long = "x".repeat(LONGEST_HEAD as usize + 10);
        write!(stream, "POST /mcp HTTP/1.1\r\nX-Long: {long}\r\n\r\n").ok();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).ok();
        assert!(answer.starts_with("HTTP/1.1 431"), "{answer}");
        // Whatever bytes come, it answers and goes on.
        for junk in [
            "\r\n\r\n",
            "GET\r\n\r\n",
            "\u{0}\u{1}\u{2}",
            "POST /mcp HTTP/1.1\r\n\r\n",
        ] {
            let mut stream = TcpStream::connect(address).unwrap();
            stream.write_all(junk.as_bytes()).ok();
            stream.shutdown(Shutdown::Write).ok();
            let mut answer = String::new();
            stream.read_to_string(&mut answer).ok();
            assert!(answer.starts_with("HTTP/1.1 4"), "{junk:?}: {answer}");
        }
        assert_eq!(status(&headers(address, &key), ping), 200);
    }

    #[test]
    fn a_dropped_server_listens_no_more() {
        let server = Server::start(Chains::default(), None).unwrap();
        let address = server.address();
        drop(server);
        let start = std::time::Instant::now();
        while TcpStream::connect_timeout(&address, Duration::from_millis(200)).is_ok() {
            assert!(start.elapsed() < Duration::from_secs(5), "still listening");
            thread::sleep(Duration::from_millis(20));
        }
    }
}
