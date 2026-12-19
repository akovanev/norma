//! The chains of models: MODEL CHAINS, a row of the list of sessions
//! under MCP SERVERS, opens the sheet of them; one is made in its form (a
//! name, a description, a model and a fallback chosen from what Ollama
//! has, a model that is not there greyed out), changed and taken out, and
//! kept in a file. While there are chains, a conversation's Claude Code
//! is given Norma's own MCP server, through which it hands a chain a
//! task: the first model answers, the next when it fails.

#[cfg(unix)]
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    path::Path,
    thread,
};

#[cfg(unix)]
use norma::{
    app::actions::{NewChat, ToggleSessions},
    model::agent::{Model, Provider},
    ui::assistant::{
        AGENTS_BOTTOM_PADDING, AGENTS_HEADING_HEIGHT, CHAIN_BUTTON_WIDTH, CHAIN_ROW_HEIGHT,
        CHAINS_ENTRY_HEIGHT, ENTRY_LINE_HEIGHT, FORM_ROW_HEIGHT, MENU_ROW_HEIGHT, Slot,
    },
};
#[cfg(unix)]
use serde_json::{Value, json};

#[cfg(unix)]
use crate::{
    assistant::{PANEL_RIGHT, is_busy, transcript},
    harness::Ui,
};

/// Stands in for Ollama: lists `broken` and `qwen`; a chat with
/// `broken` fails as a model that can't be loaded does, and `qwen`
/// answers with what it was asked.
#[cfg(unix)]
fn ollama() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else {
                break;
            };
            thread::spawn(move || answer(stream));
        }
    });
    address
}

#[cfg(unix)]
fn answer(mut stream: TcpStream) {
    let mut from = BufReader::new(stream.try_clone().unwrap());
    let mut first = String::new();
    from.read_line(&mut first).unwrap();
    let mut length = 0;
    loop {
        let mut header = String::new();
        from.read_line(&mut header).unwrap();
        if header.trim().is_empty() {
            break;
        }
        if let Some(value) = header.to_ascii_lowercase().strip_prefix("content-length:") {
            length = value.trim().parse().unwrap();
        }
    }
    let mut body = vec![0; length];
    from.read_exact(&mut body).unwrap();
    let mut whole = |status: &str, said: &str| {
        write!(
            stream,
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\n\r\n{said}",
            said.len()
        )
        .ok();
    };
    if first.starts_with("GET /api/tags") {
        whole(
            "200 OK",
            r#"{"models":[{"name":"qwen:latest","details":{"parameter_size":"4B"}},{"name":"broken:latest","details":{}}]}"#,
        );
        return;
    }
    let asked: Value = serde_json::from_slice(&body).unwrap();
    if asked["model"] == "broken:latest" {
        whole(
            "500 Internal Server Error",
            r#"{"error":"model failed to load"}"#,
        );
        return;
    }
    let task = asked["messages"].as_array().unwrap().last().unwrap()["content"]
        .as_str()
        .unwrap()
        .to_string();
    whole(
        "200 OK",
        &json!({"message": {"content": format!("qwen did: {task}")}, "done": true}).to_string(),
    );
}

/// Stands in for Claude Code: writes what it was started with, each
/// argument on a line, to `args-N` in the folder, N counting the
/// starts, and how long it waits for a tool to `timeout-N`; answers
/// each message.
#[cfg(unix)]
const CLAUDE: &str = r#"
n=1; while [ -e args-$n ]; do n=$((n+1)); done
printf '%s\n' "$@" > args-$n
printf '%s' "$MCP_TOOL_TIMEOUT" > timeout-$n
while IFS= read -r line; do
  case "$line" in
    *'"type":"user"'*)
      echo '{"type":"system","subtype":"init","session_id":"s-'$n'","model":"claude-opus-5-5"}'
      echo '{"type":"assistant","message":{"id":"m'$n'","content":[{"type":"text","text":"ok"}]}}'
      echo '{"type":"result","subtype":"success","is_error":false}' ;;
  esac
done
"#;

#[cfg(unix)]
fn model(id: &str, name: &str) -> Model {
    Model {
        provider: Provider::Ollama,
        id: id.to_string(),
        name: name.to_string(),
        note: String::new(),
        resolved: String::new(),
        more: false,
        efforts: Vec::new(),
    }
}

#[cfg(unix)]
fn rows(ui: &mut Ui) -> Option<Vec<String>> {
    ui.assistant(|assistant, _, _| assistant.chains_rows())
}

#[cfg(unix)]
fn note(ui: &mut Ui) -> Option<String> {
    ui.assistant(|assistant, _, _| assistant.chains_note())
}

#[cfg(unix)]
fn form(ui: &mut Ui) -> Option<[String; 4]> {
    ui.assistant(|assistant, _, _| assistant.chain_form())
}

#[cfg(unix)]
fn picker(ui: &mut Ui) -> Option<Vec<String>> {
    ui.assistant(|assistant, _, _| assistant.chain_picker())
}

/// The id of the chain called `name`.
#[cfg(unix)]
fn id_of(ui: &mut Ui, name: &str) -> String {
    ui.assistant(|assistant, _, _| assistant.chains())
        .into_iter()
        .find(|chain| chain.name == name)
        .unwrap_or_else(|| panic!("no chain called {name}"))
        .id
}

/// Makes a chain through the form, by what its buttons call.
#[cfg(unix)]
fn make(ui: &mut Ui, name: &str, first: &Model, fallback: Option<&Model>) {
    ui.assistant(|assistant, _, cx| {
        assistant.add_chain(cx);
        assistant.type_in_chain(name, cx);
        assistant.pick_chain_model(Slot::Model, Some(first), cx);
        assistant.pick_chain_model(Slot::Fallback, fallback, cx);
        assistant.save_chain(cx);
    });
    assert!(form(ui).is_none(), "{name} was not kept: {:?}", note(ui));
}

/// The sheet is under the menu bar (28) and the row of tabs (30); its
/// head is 40 tall.
#[cfg(unix)]
const SHEET_TOP: f32 = 28. + 30.;
/// Add, left of the × at the right of the sheet's head.
#[cfg(unix)]
const ADD: (f32, f32) = (
    PANEL_RIGHT - 12. - 24. - 8. - CHAIN_BUTTON_WIDTH / 2.,
    SHEET_TOP + 20.,
);

/// The last button of the row `row` of the list (Delete), or the one
/// before it (Edit), with no note over the list: under the head, 8 down.
#[cfg(unix)]
fn row_button(row: usize, edit: bool) -> (f32, f32) {
    let delete = PANEL_RIGHT - 12. - CHAIN_BUTTON_WIDTH / 2.;
    let x = if edit {
        delete - CHAIN_BUTTON_WIDTH - 8.
    } else {
        delete
    };
    (
        x,
        SHEET_TOP + 40. + 8. + CHAIN_ROW_HEIGHT * (row as f32 + 0.5),
    )
}

/// The field or the button of the part `part` of the form (the name,
/// the description, the model, the fallback): under what it is called.
#[cfg(unix)]
fn form_part(part: usize) -> (f32, f32) {
    (
        100.,
        SHEET_TOP + 40. + 8. + FORM_ROW_HEIGHT * part as f32 + 20. + 14.,
    )
}

/// Save, at the right under the form and what it says, or Cancel left
/// of it.
#[cfg(unix)]
fn form_button(save: bool) -> (f32, f32) {
    let right = PANEL_RIGHT - 12. - CHAIN_BUTTON_WIDTH / 2.;
    let x = if save {
        right
    } else {
        right - CHAIN_BUTTON_WIDTH - 8.
    };
    (x, SHEET_TOP + 40. + 8. + FORM_ROW_HEIGHT * 4. + 20. + 14.)
}

/// The row `row` of the menu opened by a click on the part `part` of the
/// form: it opens downwards from where it was clicked.
#[cfg(unix)]
fn pick(part: usize, row: usize) -> (f32, f32) {
    let from = form_part(part);
    (
        from.0 + 40.,
        from.1 + 1. + 4. + MENU_ROW_HEIGHT * (row as f32 + 0.5),
    )
}

/// The sheet: made, changed, refused, taken out and kept.
#[cfg(unix)]
pub fn made() {
    let mut ui = Ui::new("chains");
    let root = ui.project();
    let file = ui.temp.join("kept/chains.json");
    let server = ollama();
    ui.workspace(|workspace, _, cx| workspace.use_chains(Some(file.clone()), cx));
    ui.assistant(|assistant, _, _| assistant.set_ollama_host(&server));
    ui.open_folders(&[&root]);
    ui.toggle_assistant();

    // The row of the list of sessions, under MCP SERVERS and over Agents
    // with a line each side, opens the sheet, which has the keyboard and
    // asks Ollama what it has.
    ui.action(ToggleSessions);
    ui.screenshot("the-row");
    ui.click(
        60.,
        560. - AGENTS_BOTTOM_PADDING
            - AGENTS_HEADING_HEIGHT
            - ENTRY_LINE_HEIGHT
            - CHAINS_ENTRY_HEIGHT / 2.,
    );
    ui.action(ToggleSessions);
    ui.wait_until("the chains read and the models", |ui| {
        note(ui).is_some_and(|note| note.starts_with("No chains yet"))
            && ui.assistant(|assistant, _, _| assistant.chain_models_are_settled())
    });
    assert_eq!(rows(&mut ui), Some(Vec::new()));
    assert!(ui.assistant(|assistant, window, _| assistant.chains_focused(window)));
    ui.screenshot("empty");

    // Add shows the form, where a name is typed, Tab goes to the
    // description, and each model is chosen from a menu of what Ollama
    // has: Claude Code is the one handing tasks over.
    ui.click(ADD.0, ADD.1);
    assert_eq!(form(&mut ui), Some(Default::default()));
    assert_eq!(rows(&mut ui), None);
    assert_eq!(note(&mut ui).as_deref(), Some("Give it a name."));
    ui.type_text("Local first");
    assert_eq!(note(&mut ui).as_deref(), Some("Choose its model."));
    ui.key("tab");
    ui.type_text("short summaries");
    let at = form_part(2);
    ui.click(at.0, at.1);
    assert_eq!(picker(&mut ui).unwrap(), ["[Ollama]", "broken", "qwen"]);
    ui.screenshot("models");
    let qwen = pick(2, 2);
    ui.click(qwen.0, qwen.1);
    assert_eq!(picker(&mut ui), None);
    assert_eq!(note(&mut ui), None);
    // The fallback may be none, which is first in its menu.
    let at = form_part(3);
    ui.click(at.0, at.1);
    assert_eq!(
        picker(&mut ui).unwrap(),
        ["None", "[Ollama]", "broken", "qwen"]
    );
    let broken = pick(3, 2);
    ui.click(broken.0, broken.1);
    assert_eq!(
        form(&mut ui).unwrap(),
        ["Local first", "short summaries", "qwen", "broken"]
    );
    ui.screenshot("form");
    let save = form_button(true);
    ui.click(save.0, save.1);
    assert_eq!(
        rows(&mut ui).unwrap(),
        ["Local first · qwen → broken · short summaries"]
    );

    // Edit shows it in the form as it is; Enter keeps what was changed,
    // where it was.
    let edit = row_button(0, true);
    ui.click(edit.0, edit.1);
    assert_eq!(
        form(&mut ui).unwrap(),
        ["Local first", "short summaries", "qwen", "broken"]
    );
    ui.type_text(" now");
    ui.key("enter");
    assert_eq!(
        rows(&mut ui).unwrap(),
        ["Local first now · qwen → broken · short summaries"]
    );

    // A name another chain has is not kept, capitals aside: Save does
    // nothing, and Escape puts the form away, not the sheet.
    ui.click(ADD.0, ADD.1);
    ui.type_text("LOCAL FIRST NOW");
    ui.assistant(|assistant, _, cx| {
        assistant.pick_chain_model(Slot::Model, Some(&model("qwen:latest", "qwen")), cx)
    });
    assert_eq!(
        note(&mut ui).as_deref(),
        Some("Another chain has that name.")
    );
    ui.click(save.0, save.1);
    assert!(form(&mut ui).is_some());
    // The same model twice is no fallback.
    ui.key("backspace");
    ui.assistant(|assistant, _, cx| {
        assistant.pick_chain_model(Slot::Fallback, Some(&model("qwen:latest", "qwen")), cx)
    });
    assert_eq!(
        note(&mut ui).as_deref(),
        Some("The fallback is the same model.")
    );
    ui.key("escape");
    assert_eq!(rows(&mut ui).map(|rows| rows.len()), Some(1));
    // Cancel does the same.
    ui.click(ADD.0, ADD.1);
    let cancel = form_button(false);
    ui.click(cancel.0, cancel.1);
    assert_eq!(rows(&mut ui).map(|rows| rows.len()), Some(1));

    // One whose model Ollama no longer has: greyed out in the list and
    // in the menu of its form, where a click on it chooses nothing.
    make(&mut ui, "Gone", &model("gone:latest", "gone"), None);
    assert_eq!(
        rows(&mut ui).unwrap(),
        [
            "Local first now · qwen → broken · short summaries",
            "Gone · (gone)"
        ]
    );
    ui.screenshot("listed");
    let id = id_of(&mut ui, "Gone");
    ui.assistant(|assistant, _, cx| assistant.edit_chain(&id, cx));
    assert_eq!(form(&mut ui).unwrap()[2], "(gone)");
    let at = form_part(2);
    ui.click(at.0, at.1);
    assert_eq!(
        picker(&mut ui).unwrap(),
        ["[Ollama]", "broken", "qwen", "(gone)"]
    );
    ui.screenshot("not-there");
    let greyed = pick(2, 3);
    ui.click(greyed.0, greyed.1);
    assert_eq!(form(&mut ui).unwrap()[2], "(gone)");
    ui.key("escape");
    ui.key("escape");
    assert!(form(&mut ui).is_none());

    // Delete asks for a second click, which takes the chain out.
    let delete = row_button(1, false);
    ui.click(delete.0, delete.1);
    assert_eq!(rows(&mut ui).map(|rows| rows.len()), Some(2));
    ui.screenshot("sure");
    ui.click(delete.0, delete.1);
    assert_eq!(rows(&mut ui).map(|rows| rows.len()), Some(1));

    // They are written to their file as they change, and read back by
    // whoever is told where it is.
    ui.wait_until("the chains written", |_| {
        std::fs::read_to_string(&file)
            .is_ok_and(|kept| kept.contains("\"Local first now\"") && !kept.contains("\"Gone\""))
    });
    // × puts the sheet away, and the keyboard is the message's.
    ui.click(PANEL_RIGHT - 12. - 12., SHEET_TOP + 20.);
    assert_eq!(rows(&mut ui), None);
    assert!(!ui.assistant(|assistant, window, _| assistant.chains_focused(window)));
    ui.assistant(|assistant, _, cx| assistant.use_chains(Some(file.clone()), cx));
    ui.wait_until("the chains read again", |ui| {
        ui.assistant(|assistant, _, _| assistant.chains().len()) == 1
    });
}

/// What Claude Code was started with the `n`th time: the arguments, and
/// how long it was told to wait for a tool.
#[cfg(unix)]
fn started(root: &Path, n: usize) -> (Vec<String>, String) {
    let args = std::fs::read_to_string(root.join(format!("args-{n}"))).unwrap_or_default();
    let timeout = std::fs::read_to_string(root.join(format!("timeout-{n}"))).unwrap_or_default();
    (args.lines().map(str::to_string).collect(), timeout)
}

/// Posts a message of JSON-RPC to Norma's own server, as Claude Code
/// would with `key`: the status, and what came back.
#[cfg(unix)]
fn post(address: SocketAddr, key: &str, message: &Value) -> (u16, Value) {
    let body = message.to_string();
    let mut stream = TcpStream::connect(address).unwrap();
    write!(
        stream,
        "POST /mcp HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer {key}\r\n\
         Accept: application/json, text/event-stream\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    let status = answer
        .split_whitespace()
        .nth(1)
        .and_then(|status| status.parse().ok())
        .unwrap_or(0);
    let body = answer.split_once("\r\n\r\n").map_or("", |(_, body)| body);
    (status, serde_json::from_str(body).unwrap_or(Value::Null))
}

/// A conversation's Claude Code is given Norma's own server while there
/// are chains, with a key of its own, and hands a chain a task through
/// it; closing the conversation takes the key back.
#[cfg(unix)]
pub fn delegated() {
    let mut ui = Ui::new("chains-delegated");
    let root = ui.project();
    let server = ollama();
    ui.assistant(|assistant, _, _| {
        assistant.set_claude_program("/bin/sh", &["-c", CLAUDE]);
        assistant.set_ollama_host(&server);
    });
    ui.open_folders(&[&root]);
    ui.toggle_assistant();

    // With no chains, Claude Code is started as before.
    ui.type_text("hello");
    ui.key("enter");
    ui.wait_until("the answer", |ui| transcript(ui).len() == 2 && !is_busy(ui));
    let (args, timeout) = started(&root, 1);
    assert!(!args.iter().any(|arg| arg == "--mcp-config"), "{args:?}");
    // Norma sets no timeout without chains: Claude Code sees what this
    // process was given, which is whatever the user's shell has set.
    let inherited = std::env::var("MCP_TOOL_TIMEOUT").unwrap_or_default();
    assert_eq!(timeout, inherited);
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.delegate_address()),
        None
    );

    // With one, a conversation begun after is given the server.
    ui.assistant(|assistant, _, cx| assistant.open_chains(cx));
    make(
        &mut ui,
        "Broken first",
        &model("broken:latest", "broken"),
        Some(&model("qwen:latest", "qwen")),
    );
    ui.key("escape");
    ui.action(NewChat);
    ui.type_text("hello again");
    ui.key("enter");
    ui.wait_until("the second answer", |ui| {
        transcript(ui).len() == 2 && !is_busy(ui)
    });
    let (args, timeout) = started(&root, 2);
    let at = args
        .iter()
        .position(|arg| arg == "--mcp-config")
        .expect("the server");
    let config: Value = serde_json::from_str(&args[at + 1]).unwrap();
    let norma = &config["mcpServers"]["norma"];
    let address = ui
        .assistant(|assistant, _, _| assistant.delegate_address())
        .unwrap();
    assert_eq!(norma["url"], format!("http://{address}/mcp"));
    let key = norma["headers"]["Authorization"]
        .as_str()
        .unwrap()
        .strip_prefix("Bearer ")
        .unwrap()
        .to_string();
    // Told to wait ten minutes for a task, not Claude Code's sixty seconds.
    assert_eq!(timeout, "600000");

    // It offers the chains, and a task is handed to the first model that
    // can do it.
    let call = |id: u64, method: &str, params: Value| json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
    let (status, tools) = post(address, &key, &call(1, "tools/list", json!({})));
    assert_eq!(status, 200);
    assert_eq!(
        tools["result"]["tools"][0]["inputSchema"]["properties"]["chain"]["enum"],
        json!(["Broken first"])
    );
    let task = call(
        2,
        "tools/call",
        json!({"name": "delegate", "arguments": {"chain": "Broken first", "task": "sum it"}}),
    );
    let (_, answer) = post(address, &key, &task);
    let texts: Vec<&str> = answer["result"]["content"]
        .as_array()
        .unwrap()
        .iter()
        .map(|part| part["text"].as_str().unwrap())
        .collect();
    assert_eq!(
        texts,
        [
            "qwen did: sum it",
            "(Answered by qwen, of the chain \"Broken first\", after broken: model failed to \
             load.)"
        ]
    );

    // A chain made later is offered too, as it is when asked.
    ui.assistant(|assistant, _, cx| assistant.open_chains(cx));
    make(&mut ui, "Quick", &model("qwen:latest", "qwen"), None);
    ui.key("escape");
    let (_, tools) = post(address, &key, &call(3, "tools/list", json!({})));
    assert_eq!(
        tools["result"]["tools"][0]["inputSchema"]["properties"]["chain"]["enum"],
        json!(["Broken first", "Quick"])
    );

    // Closing the conversation takes its key back.
    ui.assistant(|assistant, _, cx| assistant.close(1, cx));
    let (status, _) = post(address, &key, &call(4, "ping", json!({})));
    assert_eq!(status, 401);
}
