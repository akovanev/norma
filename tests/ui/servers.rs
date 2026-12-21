//! The sheet of MCP servers over the assistant: opened by `/mcp` and by
//! the row of the list of sessions over History, with a Claude Code of
//! its own started in the folder and nothing said to it; filtered by what
//! is typed in it, put away by Escape, × and another conversation shown;
//! a server disconnected, connected, reached again and signed in to (one
//! the user had signed in to already, and one in the browser), a change
//! Claude Code refuses, what is done told to a conversation's own Claude
//! Code too, and the provider chosen at its head. And Codex's, chosen
//! second in that menu: listed from a Codex of the sheet's own, one reached
//! again, one signed in to in the browser, nothing of how they are
//! reached shown, and a conversation's own Codex told.

#[cfg(unix)]
use norma::{
    app::actions::ToggleSessions,
    model::agent::{Model, Provider, claude::SERVERS_AGAIN, servers::Change},
    ui::assistant::{
        AGENTS_BOTTOM, AGENTS_HEADING_HEIGHT, ENTRY_LINE_HEIGHT, ORCHESTRATION_ENTRY_HEIGHT,
        SERVER_BUTTON_WIDTH, SERVER_ROW_HEIGHT, SERVERS_ENTRY_HEIGHT, SIGN_IN_POLL,
    },
};

#[cfg(unix)]
use crate::{
    assistant::{PANEL_RIGHT, is_busy, transcript},
    harness::Ui,
};

/// Stands in for a Claude Code with MCP servers, as 2.1.348 answers
/// `mcp_status`, `mcp_toggle`, `mcp_reconnect` and `mcp_authenticate`
/// (cut down, with made-up servers): three of the user's (`alpha`, being
/// reached at first and after it is turned on; `Beta`, failed until
/// reached again; `locked`, which a policy lets nobody change), two
/// connectors of claude.ai's that say they need a sign-in (`Docs`, signed
/// in to already, so reaching it again is enough; `Mail`, which is
/// reached only once the file `signed-in` is there, as if the user had
/// signed in in the browser) and one never connected to, and, started in
/// a folder with a `.mcp.json`, the folder's own. Every toggle it is
/// asked for is written to `heard.log`.
#[cfg(unix)]
const SERVERS: &str = r#"
alpha=fresh
beta=failed
docs=needs-auth
mail=needs-auth
project=
[ -f .mcp.json ] && project=',{"name":"tracker","status":"connected","scope":"project","config":{"type":"stdio","command":"tracker"},"tools":[{"name":"find"}]}'
ok() { echo '{"type":"control_response","response":{"subtype":"success","request_id":"'"$1"'","response":'"${2:-null}"'}}'; }
no() { echo '{"type":"control_response","response":{"subtype":"error","request_id":"'"$1"'","error":"'"$2"'"}}'; }
while IFS= read -r line; do
  id=${line#*\"request_id\":\"}; id=${id%%\"*}
  name=${line#*\"serverName\":\"}; name=${name%%\"*}
  case "$line" in
    *'"initialize"'*) ok "$id" '{"commands":[{"name":"mcp","description":"Manage MCP servers"}],"models":[]}' ;;
    *'"mcp_toggle"'*)
      on=true
      case "$line" in *'"enabled":false'*) on=false ;; esac
      echo "$name $on" >> heard.log
      case "$name" in
        locked) no "$id" "locked is blocked by enterprise managed policy" ;;
        alpha) [ $on = true ] && alpha=fresh || alpha=disabled; ok "$id" ;;
        "claude.ai Mail")
          if [ $on = false ]; then mail=disabled; ok "$id"
          elif [ -f signed-in ]; then mail=connected; ok "$id"
          else mail=needs-auth; no "$id" "Server status: needs-auth"; fi ;;
        *) ok "$id" ;;
      esac ;;
    *'"mcp_reconnect"'*)
      case "$name" in
        Beta) beta=connected; ok "$id" ;;
        "claude.ai Docs") docs=connected; ok "$id" ;;
        "claude.ai Mail")
          if [ -f signed-in ]; then mail=connected; ok "$id"
          else no "$id" "Server status: needs-auth"; fi ;;
        *) ok "$id" ;;
      esac ;;
    *'"mcp_authenticate"'*) ok "$id" '{"authUrl":"https://claude.example.com/start-auth/mail","requiresUserAction":true,"callbackExpected":false}' ;;
    *'"mcp_status"'*)
      a=$alpha
      [ $alpha = fresh ] && a=pending && alpha=connected
      ok "$id" '{"mcpServers":[{"name":"alpha","status":"'$a'","scope":"user","config":{"type":"http","url":"https://alpha.example.com","headers":{"Authorization":"Bearer hidden"}},"tools":[{"name":"one"},{"name":"two"}]},{"name":"claude.ai Mail","status":"'$mail'","scope":"claudeai"},{"name":"claude.ai Docs","status":"'$docs'","scope":"claudeai"},{"name":"claude.ai Boards","status":"needs-auth","scope":"claudeai","neverConnected":true},{"name":"locked","status":"connected","scope":"user"},{"name":"Beta","status":"'$beta'","scope":"user"}'"$project"']}' ;;
    *'"type":"user"'*)
      echo '{"type":"system","subtype":"init","session_id":"s-1","model":"claude-opus-5-5"}'
      echo '{"type":"assistant","message":{"id":"m1","content":[{"type":"text","text":"hello"}]}}'
      echo '{"type":"result","subtype":"success","is_error":false}' ;;
  esac
done
"#;

#[cfg(unix)]
fn rows(ui: &mut Ui) -> Option<Vec<String>> {
    ui.assistant(|assistant, _, _| assistant.servers_rows())
}

/// The row of the server shown as `name`, as the list says it.
#[cfg(unix)]
fn row(ui: &mut Ui, name: &str) -> String {
    rows(ui)
        .unwrap_or_default()
        .into_iter()
        .find(|row| row.starts_with(&format!("{name} · ")))
        .unwrap_or_default()
}

#[cfg(unix)]
fn note(ui: &mut Ui) -> Option<String> {
    ui.assistant(|assistant, _, _| assistant.servers_note())
}

#[cfg(unix)]
fn message(ui: &mut Ui) -> String {
    ui.assistant(|assistant, _, _| assistant.message())
}

#[cfg(unix)]
fn buttons(ui: &mut Ui, name: &str) -> Option<Vec<&'static str>> {
    ui.assistant(|assistant, _, _| assistant.server_buttons(name))
}

#[cfg(unix)]
fn change(ui: &mut Ui, name: &str, change: Change) {
    ui.assistant(|assistant, _, cx| assistant.change_server(name, change, cx));
}

/// Waits for the row of `name` to say `what`, the clock moved on so that
/// a server being reached is asked about again.
#[cfg(unix)]
fn wait_for_row(ui: &mut Ui, name: &str, what: &str) {
    let wanted = format!("{name} · {what}");
    ui.wait_until(&wanted.clone(), |ui| {
        if row(ui, name) == wanted {
            return true;
        }
        ui.cx.advance_clock(SERVERS_AGAIN);
        false
    });
}

/// Clicks the last button of the row `row` of the list, with no note
/// over it: under the head (40 tall) and the filter (30), 8 down.
#[cfg(unix)]
fn click_row_button(ui: &mut Ui, row: usize) {
    let x = PANEL_RIGHT - 12. - SERVER_BUTTON_WIDTH / 2.;
    let y = 58. + 40. + 30. + 8. + SERVER_ROW_HEIGHT * (row as f32 + 0.5);
    ui.click(x, y);
}

/// The × at the right of the sheet's head, and the button of the
/// providers left of it.
#[cfg(unix)]
const CLOSE: (f32, f32) = (PANEL_RIGHT - 12. - 12., 28. + 30. + 20.);
#[cfg(unix)]
const PROVIDER: (f32, f32) = (CLOSE.0 - 12. - 8. - 20., CLOSE.1);

#[cfg(unix)]
pub fn listed() {
    let mut ui = Ui::new("servers");
    let root = ui.project();
    std::fs::write(root.join(".mcp.json"), "{}").unwrap();
    let heard = |what: &str| {
        std::fs::read_to_string(root.join("heard.log"))
            .unwrap_or_default()
            .lines()
            .filter(|line| *line == what)
            .count()
    };
    ui.assistant(|assistant, _, _| assistant.set_claude_program("/bin/sh", &["-c", SERVERS]));
    ui.open_folders(&[&root]);
    ui.toggle_assistant();

    // Typed to Claude Code, `/mcp` opens the sheet and is not sent. No
    // conversation has started: the sheet has a Claude Code of its own,
    // in the folder, so the folder's servers are listed and every one
    // can be changed.
    ui.type_text("/mcp");
    ui.key("enter");
    assert_eq!(message(&mut ui), "");
    assert!(transcript(&mut ui).is_empty());
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.servers_provider()),
        Some(Provider::Claude)
    );
    assert!(ui.assistant(|assistant, _, _| assistant.servers_are_asked_of_their_own()));
    ui.wait_until("the servers", |ui| {
        rows(ui).is_some_and(|rows| !rows.is_empty())
    });
    assert_eq!(
        rows(&mut ui).unwrap(),
        [
            "User (3)",
            "alpha · Connecting… · 2 tools",
            "Beta · Failed",
            "locked · Connected",
            "Project (1)",
            "tracker · Connected · 1 tool",
            "claude.ai (2)",
            "Docs · Needs sign-in",
            "Mail · Needs sign-in",
        ]
    );
    wait_for_row(&mut ui, "alpha", "Connected · 2 tools");
    assert_eq!(note(&mut ui), None);
    assert_eq!(buttons(&mut ui, "alpha"), Some(vec!["Disconnect"]));
    assert_eq!(
        buttons(&mut ui, "Beta"),
        Some(vec!["Reconnect", "Disconnect"])
    );
    assert_eq!(
        buttons(&mut ui, "claude.ai Mail"),
        Some(vec!["Sign in", "Disconnect"])
    );
    assert!(ui.assistant(|assistant, window, _| assistant.servers_focused(window)));
    ui.screenshot("listed");

    // What is typed filters them, and goes nowhere else.
    ui.type_text("MA");
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.servers_filter())
            .as_deref(),
        Some("MA")
    );
    assert_eq!(
        rows(&mut ui).unwrap(),
        ["claude.ai (1)", "Mail · Needs sign-in"]
    );
    assert_eq!(message(&mut ui), "");
    ui.screenshot("filtered");
    ui.type_text("zz");
    assert!(rows(&mut ui).unwrap().is_empty());
    assert_eq!(note(&mut ui).as_deref(), Some("No server matches."));
    for _ in 0..4 {
        ui.key("backspace");
    }
    assert_eq!(rows(&mut ui).unwrap().len(), 9);

    // A click on Disconnect turns a server off, and the list asked again
    // says so; Connect turns it on, followed while it is being reached.
    click_row_button(&mut ui, 1);
    wait_for_row(&mut ui, "alpha", "Disconnected · 2 tools");
    assert_eq!(buttons(&mut ui, "alpha"), Some(vec!["Connect"]));
    assert_eq!(heard("alpha false"), 1);
    ui.screenshot("disconnected");
    click_row_button(&mut ui, 1);
    wait_for_row(&mut ui, "alpha", "Connected · 2 tools");
    assert_eq!(heard("alpha true"), 1);
    // One that failed is reached again.
    change(&mut ui, "Beta", Change::Reconnect);
    wait_for_row(&mut ui, "Beta", "Connected");
    assert_eq!(buttons(&mut ui, "Beta"), Some(vec!["Disconnect"]));
    // What Claude Code refuses is said, and the server stays as it was.
    change(&mut ui, "locked", Change::Disable);
    ui.wait_until("the refusal", |ui| note(ui).is_some());
    assert_eq!(
        note(&mut ui).as_deref(),
        Some("Could not disconnect locked: locked is blocked by enterprise managed policy")
    );
    assert_eq!(row(&mut ui, "locked"), "locked · Connected");
    ui.screenshot("refused");

    // Signing in to one the user had signed in to already is reaching it
    // again: no page is opened.
    change(&mut ui, "claude.ai Docs", Change::SignIn);
    wait_for_row(&mut ui, "Docs", "Connected");
    assert_eq!(note(&mut ui), None);
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.servers_sign_in()),
        None
    );
    // To one that can't be reached, the page Claude Code names is opened
    // and the server waited for; Cancel waits no longer.
    let signing_in = |ui: &mut Ui| ui.assistant(|assistant, _, _| assistant.servers_sign_in());
    change(&mut ui, "claude.ai Mail", Change::SignIn);
    ui.wait_until("the page to sign in on", |ui| signing_in(ui).is_some());
    assert_eq!(
        signing_in(&mut ui),
        Some((
            "claude.ai Mail".to_string(),
            "https://claude.example.com/start-auth/mail".to_string()
        ))
    );
    assert_eq!(row(&mut ui, "Mail"), "Mail · Waiting for sign-in…");
    assert_eq!(buttons(&mut ui, "claude.ai Mail"), Some(vec!["Cancel"]));
    ui.screenshot("signing-in");
    // Nothing else is changed meanwhile.
    change(&mut ui, "alpha", Change::Disable);
    assert_eq!(row(&mut ui, "alpha"), "alpha · Connected · 2 tools");
    ui.assistant(|assistant, _, cx| assistant.cancel_sign_in(cx));
    assert_eq!(signing_in(&mut ui), None);
    assert_eq!(row(&mut ui, "Mail"), "Mail · Needs sign-in");
    // Once the user has signed in, the server is reached, and the wait
    // is over.
    change(&mut ui, "claude.ai Mail", Change::SignIn);
    ui.wait_until("the page again", |ui| signing_in(ui).is_some());
    std::fs::write(root.join("signed-in"), "").unwrap();
    ui.wait_until("Mail signed in to", |ui| {
        if row(ui, "Mail") == "Mail · Connected" {
            return true;
        }
        ui.cx.advance_clock(SIGN_IN_POLL);
        false
    });
    assert_eq!(signing_in(&mut ui), None);
    assert_eq!(buttons(&mut ui, "claude.ai Mail"), Some(vec!["Disconnect"]));
    // One connected that waits for a sign-in is on all the same: that is
    // no failure, and its row offers the sign-in.
    std::fs::remove_file(root.join("signed-in")).unwrap();
    change(&mut ui, "claude.ai Mail", Change::Disable);
    wait_for_row(&mut ui, "Mail", "Disconnected");
    change(&mut ui, "claude.ai Mail", Change::Enable);
    wait_for_row(&mut ui, "Mail", "Needs sign-in");
    assert_eq!(note(&mut ui), None);

    // The provider is chosen at the head: Ollama runs none, and nothing
    // is started for it.
    ui.click(PROVIDER.0, PROVIDER.1);
    ui.screenshot("providers");
    ui.click(PROVIDER.0 + 40., PROVIDER.1 + 4. + 26. * 1.5);
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.servers_provider()),
        Some(Provider::Ollama)
    );
    assert_eq!(rows(&mut ui), Some(Vec::new()));
    assert!(
        note(&mut ui)
            .unwrap()
            .starts_with("Ollama runs no MCP servers")
    );
    assert!(!ui.assistant(|assistant, _, _| assistant.servers_are_asked_of_their_own()));
    ui.screenshot("ollama");
    // Back to Claude Code, one is started anew.
    ui.assistant(|assistant, _, cx| assistant.choose_servers_provider(Provider::Claude, cx));
    ui.wait_until("the servers again", |ui| {
        rows(ui).is_some_and(|rows| rows.len() == 9)
    });

    // Escape puts it away, its Claude Code ends, and the keyboard is the
    // message's again. Nothing was said.
    ui.key("escape");
    assert_eq!(rows(&mut ui), None);
    assert!(!ui.assistant(|assistant, _, _| assistant.servers_are_asked_of_their_own()));
    assert!(ui.assistant(|assistant, window, _| assistant.has_keyboard(window)));
    assert!(transcript(&mut ui).is_empty());

    // With a conversation under way, the row of the list of sessions
    // opens the sheet, and what is done there is told to the
    // conversation's own Claude Code too.
    ui.type_text("hi");
    ui.key("enter");
    ui.wait_until("the answer", |ui| transcript(ui).len() == 2 && !is_busy(ui));
    ui.action(ToggleSessions);
    ui.screenshot("the-row");
    // Over a line, ORCHESTRATION, the line and Agents, at the bottom of the
    // window (560 tall).
    ui.click(
        60.,
        560. - AGENTS_BOTTOM
            - AGENTS_HEADING_HEIGHT
            - 9.
            - ORCHESTRATION_ENTRY_HEIGHT
            - ENTRY_LINE_HEIGHT
            - SERVERS_ENTRY_HEIGHT / 2.,
    );
    ui.action(ToggleSessions);
    ui.wait_until("the servers from the row", |ui| {
        rows(ui).is_some_and(|rows| !rows.is_empty())
    });
    wait_for_row(&mut ui, "alpha", "Connected · 2 tools");
    let before = heard("alpha false");
    change(&mut ui, "alpha", Change::Disable);
    wait_for_row(&mut ui, "alpha", "Disconnected · 2 tools");
    ui.wait_until("the conversation told", |_| {
        heard("alpha false") == before + 2
    });
    assert_eq!(transcript(&mut ui).len(), 2);
    // × puts it away.
    ui.click(CLOSE.0, CLOSE.1);
    assert_eq!(rows(&mut ui), None);
    assert!(ui.assistant(|assistant, window, _| assistant.has_keyboard(window)));

    // `/mcp` is taken during a turn too; and once another conversation
    // is shown the sheet is put away, the keyboard the message's.
    ui.assistant(|assistant, _, cx| assistant.hear(Vec::new(), cx));
    assert!(is_busy(&mut ui));
    ui.type_text("/mcp");
    ui.key("enter");
    assert!(rows(&mut ui).is_some());
    assert_eq!(message(&mut ui), "");
    ui.assistant(|assistant, window, cx| assistant.new_chat(window, cx));
    ui.draw();
    assert_eq!(rows(&mut ui), None);
    assert!(!ui.assistant(|assistant, _, _| assistant.servers_are_asked_of_their_own()));
    assert!(ui.assistant(|assistant, window, _| assistant.has_keyboard(window)));
}

/// Stands in for Codex with MCP servers, as the schema of codex-cli 0.179
/// says `codex app-server` answers `mcpServerStatus/list`,
/// `config/mcpServer/reload` and `mcpServer/oauth/login` (with made-up
/// servers): `tracker`, connected, reached at an address with a token in
/// it; `broken`, failed until reloaded; `mail`, which needs a sign-in
/// until the file `signed-in` is there, when Codex hears the page come
/// back (`mcpServer/oauthLogin/completed`); and a plugin's, `apps`,
/// turned off. It answers a turn of a conversation with a word. Every
/// reload and sign-in it is asked for, and each thread it starts, is
/// written to `heard.log`.
#[cfg(unix)]
const CODEX_SERVERS: &str = r#"
broken=failed
note() { echo '{"method":"'$1'","params":{"threadId":"t-1"'$2'}}'; }
while IFS= read -r line; do
  id=${line#*\"id\":\"}; id=${id%%\"*}
  case "$line" in
    *'"method":"initialize"'*) echo '{"id":"norma-initialize","result":{"userAgent":"stand-in"}}' ;;
    *'"method":"model/list"'*) echo '{"id":"'$id'","result":{"data":[],"nextCursor":null}}' ;;
    *'"method":"thread/start"'*)
      case "$line" in *'"ephemeral":true'*) echo "thread ephemeral" >> heard.log ;; *) echo "thread kept" >> heard.log ;; esac
      echo '{"id":"norma-thread","result":{"thread":{"id":"t-1"},"model":"gpt-6-luna"}}' ;;
    *'"method":"mcpServerStatus/list"'*)
      mail='"authStatus":"notLoggedIn","runtimeStatus":"authenticationRequired"'
      [ -f signed-in ] && mail='"authStatus":"oAuth","runtimeStatus":"connected"'
      echo '{"id":"'$id'","result":{"data":[{"name":"tracker","authStatus":"bearerToken","runtimeStatus":"connected","httpUrl":"https://tracker.example.com/mcp?token=hidden-token","httpOrigin":"https://tracker.example.com","pluginId":null,"tools":{"find":{"name":"find","inputSchema":{}},"file":{"name":"file","inputSchema":{}}},"resources":[],"resourceTemplates":[]},{"name":"broken","authStatus":"unsupported","runtimeStatus":"'$broken'","toolsError":"refused at https://hidden.example.com","tools":{},"resources":[],"resourceTemplates":[]},{"name":"mail",'"$mail"',"tools":{},"resources":[],"resourceTemplates":[]},{"name":"apps","authStatus":"unsupported","runtimeStatus":"disabled","pluginId":"apps@openai-bundled","tools":{},"resources":[],"resourceTemplates":[]}],"nextCursor":null}}' ;;
    *'"method":"config/mcpServer/reload"'*)
      echo "reload" >> heard.log
      broken=connected
      echo '{"id":"'$id'","result":{}}' ;;
    *'"method":"mcpServer/oauth/login"'*)
      echo "login mail" >> heard.log
      echo '{"id":"'$id'","result":{"authorizationUrl":"https://auth.example.com/mail","loginId":"l-1"}}'
      ( while [ ! -f signed-in ]; do sleep 0.05; done
        echo '{"method":"mcpServer/oauthLogin/completed","params":{"name":"mail","loginId":"l-1","success":true}}' ) & ;;
    *'"method":"turn/start"'*)
      note turn/started ',"turn":{"id":"u-1","status":"inProgress"}'
      note item/completed ',"turnId":"u-1","item":{"type":"agentMessage","id":"m-1","text":"hello"}'
      note turn/completed ',"turn":{"id":"u-1","status":"completed"}' ;;
  esac
done
"#;

#[cfg(unix)]
pub fn codex() {
    let mut ui = Ui::new("servers-codex");
    let root = ui.project();
    let heard = |what: &str| {
        std::fs::read_to_string(root.join("heard.log"))
            .unwrap_or_default()
            .lines()
            .filter(|line| *line == what)
            .count()
    };
    ui.assistant(|assistant, _, _| assistant.set_claude_program("/bin/sh", &["-c", SERVERS]));
    ui.open_folders(&[&root]);
    ui.toggle_assistant();

    // Where Codex may not be asked, the menu of providers has no row of
    // its.
    ui.type_text("/mcp");
    ui.key("enter");
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.servers_providers()),
        [Provider::Claude, Provider::Ollama]
    );
    ui.key("escape");

    // Where it may, it is the second row, between Claude Code and Ollama.
    ui.assistant(|assistant, _, _| {
        assistant.set_codex_program("/bin/sh", &["-c", CODEX_SERVERS]);
    });
    ui.type_text("/mcp");
    ui.key("enter");
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.servers_providers()),
        [Provider::Claude, Provider::Codex, Provider::Ollama]
    );
    ui.click(PROVIDER.0, PROVIDER.1);
    ui.screenshot("providers");
    ui.click(PROVIDER.0 + 40., PROVIDER.1 + 4. + 26. * 1.5);
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.servers_provider()),
        Some(Provider::Codex)
    );
    // A Codex of the sheet's own, in a thread kept nowhere, says how its
    // servers are doing; nothing of how they are reached is shown, and
    // none can be turned off or on.
    assert!(ui.assistant(|assistant, _, _| assistant.servers_are_asked_of_their_own()));
    ui.wait_until("Codex's servers", |ui| {
        rows(ui).is_some_and(|rows| !rows.is_empty())
    });
    assert_eq!(
        rows(&mut ui).unwrap(),
        [
            "Configured (3)",
            "broken · Failed",
            "mail · Needs sign-in",
            "tracker · Connected · 2 tools",
            "Plugins (1)",
            "apps · Disconnected",
        ]
    );
    assert_eq!(heard("thread ephemeral"), 1);
    assert_eq!(heard("thread kept"), 0);
    assert!(
        rows(&mut ui)
            .unwrap()
            .iter()
            .all(|row| !row.contains("hidden") && !row.contains("example"))
    );
    assert_eq!(note(&mut ui), None);
    assert_eq!(buttons(&mut ui, "tracker"), Some(vec![]));
    assert_eq!(buttons(&mut ui, "broken"), Some(vec!["Reconnect"]));
    assert_eq!(buttons(&mut ui, "mail"), Some(vec!["Sign in"]));
    assert_eq!(buttons(&mut ui, "apps"), Some(vec![]));
    ui.screenshot("listed");

    // Reconnect reloads them, and the list asked again says so.
    click_row_button(&mut ui, 1);
    wait_for_row(&mut ui, "broken", "Connected");
    assert_eq!(heard("reload"), 1);
    assert_eq!(note(&mut ui), None);

    // Signing in opens the page Codex names at once, and waits for Codex
    // to hear it come back; then the servers are reached again.
    let signing_in = |ui: &mut Ui| ui.assistant(|assistant, _, _| assistant.servers_sign_in());
    change(&mut ui, "mail", Change::SignIn);
    ui.wait_until("the page to sign in on", |ui| signing_in(ui).is_some());
    assert_eq!(
        signing_in(&mut ui),
        Some((
            "mail".to_string(),
            "https://auth.example.com/mail".to_string()
        ))
    );
    assert_eq!(row(&mut ui, "mail"), "mail · Waiting for sign-in…");
    assert_eq!(buttons(&mut ui, "mail"), Some(vec!["Cancel"]));
    ui.screenshot("signing-in");
    // It is not reached again to find out meanwhile.
    ui.cx.advance_clock(SIGN_IN_POLL * 3);
    ui.draw();
    assert_eq!(heard("reload"), 1);
    std::fs::write(root.join("signed-in"), "").unwrap();
    wait_for_row(&mut ui, "mail", "Connected");
    assert_eq!(signing_in(&mut ui), None);
    assert_eq!(heard("login mail"), 1);
    assert_eq!(heard("reload"), 2);
    assert_eq!(note(&mut ui), None);
    ui.key("escape");
    assert!(!ui.assistant(|assistant, _, _| assistant.servers_are_asked_of_their_own()));

    // With a conversation of Codex's under way, what is done in the sheet
    // is told to its own Codex too, which reloads its servers.
    let model = Model {
        provider: Provider::Codex,
        id: "gpt-6-luna".to_string(),
        name: "GPT-6-Luna".to_string(),
        note: String::new(),
        resolved: "gpt-6-luna".to_string(),
        more: false,
        efforts: Vec::new(),
    };
    ui.assistant(|assistant, window, cx| assistant.choose_model(model, window, cx));
    ui.type_text("hi");
    ui.key("enter");
    ui.wait_until("the answer", |ui| transcript(ui).len() == 2 && !is_busy(ui));
    assert_eq!(heard("thread kept"), 1);
    ui.assistant(|assistant, _, cx| assistant.open_servers(cx));
    ui.assistant(|assistant, _, cx| assistant.choose_servers_provider(Provider::Codex, cx));
    ui.wait_until("Codex's servers again", |ui| {
        rows(ui).is_some_and(|rows| !rows.is_empty())
    });
    std::fs::remove_file(root.join("signed-in")).unwrap();
    change(&mut ui, "broken", Change::Reconnect);
    ui.wait_until("the conversation told", |_| heard("reload") == 4);
    assert_eq!(transcript(&mut ui).len(), 2);
}
