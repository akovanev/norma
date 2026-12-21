//! Codex in the assistant: its models in the menu, and a conversation.
//!
//! The user's own Codex is never started here: a shell script stands in
//! for `codex app-server`, answering what it reads as the schema of
//! codex-cli 0.179 says it would.

use norma::model::agent::Provider;
use norma::model::agent::presence::Presence;
use norma::ui::assistant::{MENU_ROW_HEIGHT, MenuRow};

use crate::assistant::{MODEL, SEND, card_button, is_busy, place, transcript};
use crate::harness::Ui;

/// Stands in for Codex. It lists two models, starts one thread, and
/// answers each turn by the model it was asked for: "tool" in a message
/// makes it ask leave to run a command, "slow" makes it start an answer
/// that only an interrupt ends.
#[cfg(unix)]
pub const CODEX: &str = r#"
model=gpt-6-luna
turn=0
note() { echo '{"method":"'$1'","params":{"threadId":"t-1"'$2'}}'; }
message() { note item/completed ',"turnId":"u-'$turn'","item":{"type":"agentMessage","id":"m-'$turn'-'$1'","text":"'"$2"'"}'; }
ended() { note turn/completed ',"turn":{"id":"u-'$turn'","status":"'$1'","durationMs":1200}'; }
while IFS= read -r line; do
  case "$line" in
    *'"method":"initialize"'*) echo '{"id":"norma-initialize","result":{"userAgent":"stand-in"}}' ;;
    *'"method":"model/list"'*) echo '{"id":"norma-models-1","result":{"data":[{"id":"gpt-6-luna","model":"gpt-6-luna","displayName":"GPT-6-Luna","description":"Fast and affordable model for easier tasks.","hidden":false,"isDefault":true,"supportedReasoningEfforts":[{"reasoningEffort":"low"},{"reasoningEffort":"medium"},{"reasoningEffort":"high"}]},{"id":"gpt-5.6-luna","model":"gpt-5.6-luna","displayName":"GPT-5.6-Luna","description":"Legacy fast model for simpler tasks.","hidden":false,"supportedReasoningEfforts":[]}],"nextCursor":null}}' ;;
    *'"method":"thread/start"'*) echo '{"id":"norma-thread","result":{"thread":{"id":"t-1"},"model":"gpt-6-luna"}}' ;;
    *'"method":"turn/start"'*)
      turn=$((turn+1))
      case "$line" in *'"model":"gpt-5.6-luna"'*) model=gpt-5.6-luna ;; *'"model":"gpt-6-luna"'*) model=gpt-6-luna ;; esac
      note turn/started ',"turn":{"id":"u-'$turn'","status":"inProgress"}'
      case "$line" in
        *slow*) for child in docs code; do
                  note item/completed ',"turnId":"u-'$turn'","item":{"type":"collabAgentToolCall","id":"spawn-'$child'","tool":"spawnAgent","status":"completed","receiverThreadIds":["'$child'"],"prompt":"Check '$child'","model":"gpt-6-luna","agentsStates":{"'$child'":{"status":"running"}}}'
                done
                note item/agentMessage/delta ',"turnId":"u-'$turn'","itemId":"m-'$turn'","delta":"One, two"' ;;
        *tool*) note item/started ',"turnId":"u-'$turn'","item":{"type":"commandExecution","id":"c-'$turn'","command":"ls -la","status":"inProgress"}'
                echo '{"id":'$turn',"method":"item/commandExecution/requestApproval","params":{"threadId":"t-1","turnId":"u-'$turn'","itemId":"c-'$turn'","command":"ls -la"}}' ;;
        *) message 1 "Hello **there**, from $model"
           note thread/tokenUsage/updated ',"turnId":"u-'$turn'","tokenUsage":{"total":{"totalTokens":'$((turn*1500))',"inputTokens":'$((turn*1000))',"cachedInputTokens":0,"cacheWriteInputTokens":0,"outputTokens":'$((turn*500))'},"last":{"totalTokens":1500}}'
           ended completed ;;
      esac ;;
    *'"decision":"accept"'*)
      note item/completed ',"turnId":"u-'$turn'","item":{"type":"commandExecution","id":"c-'$turn'","command":"ls -la","status":"completed","aggregatedOutput":"README.md","exitCode":0}'
      message 2 "It ran."; ended completed ;;
    *'"decision":"decline"'*) message 2 "It did not run."; ended completed ;;
    *'"method":"turn/interrupt"'*) ended interrupted ;;
  esac
done
"#;

fn menu(ui: &mut Ui) -> Vec<String> {
    ui.assistant(|assistant, _, _| assistant.menu())
        .expect("the menu of models")
        .into_iter()
        .map(|row| match row {
            MenuRow::Orchestrator => "Orchestrator".to_string(),
            MenuRow::Provider(provider) => format!("[{}]", provider.name()),
            MenuRow::Model(model) => model.name,
            MenuRow::Note(note) => format!("({note})"),
            MenuRow::More => "More…".to_string(),
        })
        .collect()
}

fn open_menu(ui: &mut Ui) {
    let model = place(ui, MODEL);
    ui.click(model.0, model.1);
    ui.wait_until("the models", |ui| {
        ui.assistant(|assistant, _, _| assistant.models_are_settled())
    });
}

/// Where to click the row `from_end` rows above the last of the menu of
/// models (0 for the last): the menu opens upwards from its button, and
/// Codex's models are at its bottom, under the notes of the others, which
/// are of other heights.
fn last_rows(ui: &mut Ui, from_end: usize) -> (f32, f32) {
    let model = place(ui, MODEL);
    (
        model.0 + 40.,
        model.1 - 1. - 4. - MENU_ROW_HEIGHT * (from_end as f32 + 0.5),
    )
}

fn label(ui: &mut Ui) -> String {
    ui.assistant(|assistant, _, _| assistant.model_label())
}

/// Codex's models are listed under the others where it may be asked,
/// and a conversation is had with one: an answer, a command that asks
/// leave, a turn stopped.
#[cfg(unix)]
pub fn talking_to_codex() {
    let mut ui = Ui::new("assistant-codex");
    let root = ui.project();
    ui.open_folders(&[&root]);
    ui.click_row("README.md");
    ui.toggle_assistant();

    // Where Codex may not be asked, it is not listed at all.
    open_menu(&mut ui);
    assert!(!menu(&mut ui).contains(&"[Codex]".to_string()));
    ui.assistant(|assistant, _, cx| assistant.close_menu(cx));

    ui.assistant(|assistant, _, _| assistant.set_codex_program("/bin/sh", &["-c", CODEX]));
    open_menu(&mut ui);
    let rows = menu(&mut ui);
    // The providers are in the order of their names.
    let codex = rows.iter().position(|row| row == "[Codex]").unwrap();
    assert_eq!(
        rows[codex..],
        [
            "[Codex]",
            "GPT-5.6-Luna",
            "GPT-6-Luna",
            "[Ollama]",
            "(Ollama is not running.)"
        ],
        "{rows:?}"
    );
    assert!(rows[..codex].contains(&"[Claude Code]".to_string()));
    ui.screenshot("menu");
    // With Ollama not set up, Codex's models are the last rows, clicked
    // from the bottom.
    ui.assistant(|assistant, _, cx| {
        assistant.close_menu(cx);
        assistant.set_presence(Provider::Ollama, Presence::Missing, cx);
    });
    open_menu(&mut ui);

    // A model of Codex's chosen before anything is said is what the
    // conversation is had with.
    let luna = last_rows(&mut ui, 0);
    ui.click(luna.0, luna.1);
    assert!(!ui.assistant(|assistant, _, _| assistant.menu_is_open()));
    assert_eq!(label(&mut ui), "GPT-6-Luna");
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.shown_provider()),
        Some(Provider::Codex)
    );
    // It says how hard it can think.
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.effort_label()),
        Some("Effort".to_string())
    );
    ui.type_text("say hello");
    ui.key("enter");
    ui.wait_until("the answer", |ui| transcript(ui).len() == 2 && !is_busy(ui));
    assert_eq!(
        transcript(&mut ui)[1],
        "answer: Hello **there**, from gpt-6-luna"
    );
    ui.screenshot("answered");

    // A command asks leave first, and runs once allowed.
    ui.type_text("use a tool");
    ui.key("enter");
    ui.wait_until("the command to ask", |ui| {
        transcript(ui)
            .last()
            .is_some_and(|last| last == "tool: Bash ls -la [Waiting]")
    });
    assert!(is_busy(&mut ui));
    ui.screenshot("asks");
    let allow = card_button(&mut ui, 3, 26.);
    ui.click(allow.0, allow.1);
    ui.wait_until("the command to have run", |ui| !is_busy(ui));
    assert_eq!(
        transcript(&mut ui)[3..],
        ["tool: Bash ls -la [Done]", "answer: It ran."]
    );

    // Another model of Codex's goes on with the same conversation.
    open_menu(&mut ui);
    let older = last_rows(&mut ui, 1);
    ui.click(older.0, older.1);
    assert_eq!(label(&mut ui), "GPT-5.6-Luna");
    ui.type_text("say hello");
    ui.key("enter");
    ui.wait_until("the answer", |ui| transcript(ui).len() == 7 && !is_busy(ui));
    assert_eq!(
        transcript(&mut ui)[6],
        "answer: Hello **there**, from gpt-5.6-luna"
    );

    // Stop interrupts the turn under way.
    ui.type_text("be slow");
    ui.key("enter");
    ui.wait_until("the answer to begin", |ui| {
        transcript(ui)
            .last()
            .is_some_and(|last| last == "answer: One, two")
    });
    // The parent and both concurrent children count while the turn runs.
    assert_eq!(ui.assistant(|panel, _, cx| panel.active_agents(cx)), 3);
    let rows = ui.assistant(|panel, _, cx| panel.shown_agent_rows(cx));
    for name in ["Check docs", "Check code"] {
        assert!(
            rows.iter()
                .any(|row| row.contains(name) && row.contains("GPT-6-Luna")),
            "{rows:?}"
        );
    }
    let send = place(&mut ui, SEND);
    ui.click(send.0, send.1);
    ui.wait_until("the answer to stop", |ui| !is_busy(ui));
    assert_eq!(transcript(&mut ui).last().unwrap(), "note: Stopped.");
    ui.screenshot("stopped");
}

/// Codex's commands are Norma's own: typing `/` to Codex shows them,
/// `/status` says the model, folder, account and limits with no turn and
/// nothing said to Codex, written again when the limits come; `/mcp`
/// opens the servers sheet on Codex without starting Claude Code; `/new`
/// opens a new conversation.
#[cfg(unix)]
pub fn codex_commands() {
    use norma::model::agent::account::{Account, Signed};
    use norma::model::agent::usage::{Limit, Usage};

    let mut ui = Ui::new("assistant-codex-commands");
    let root = ui.project();
    ui.open_folders(&[&root]);
    ui.toggle_assistant();
    let marks = root.with_file_name("marks");
    std::fs::create_dir_all(&marks).unwrap();
    let codex_mark = marks.join("codex");
    let claude_mark = marks.join("claude");
    let codex = format!("touch '{}'\n{CODEX}", codex_mark.display());
    let claude = format!("touch '{}'; sleep 5", claude_mark.display());
    ui.assistant(|assistant, _, cx| {
        assistant.set_codex_program("/bin/sh", &["-c", &codex]);
        assistant.set_presence(Provider::Ollama, Presence::Missing, cx);
        assistant.set_signed(
            Provider::Codex,
            Signed::In(Account {
                how: Some("ChatGPT account".to_string()),
                who: Some("zoë@example.com".to_string()),
                plan: Some("plus".to_string()),
            }),
            cx,
        );
    });
    // Its models are asked of a Codex of their own, ended at once.
    open_menu(&mut ui);
    let luna = last_rows(&mut ui, 0);
    ui.click(luna.0, luna.1);
    assert_eq!(label(&mut ui), "GPT-6-Luna");
    std::fs::remove_file(&codex_mark).ok();
    // A Claude Code that marks it was started, for /mcp.
    ui.assistant(|assistant, _, _| assistant.set_claude_program("/bin/sh", &["-c", &claude]));

    // The menu lists Norma's commands for Codex, known without asking.
    ui.type_text("/");
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.command_rows()),
        Some((
            vec![
                "/mcp".to_string(),
                "/new".to_string(),
                "/status".to_string()
            ],
            Some(0)
        ))
    );
    ui.screenshot("menu");
    ui.type_text("st");
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.command_rows()),
        Some((vec!["/status".to_string()], Some(0)))
    );

    // Enter puts it in and carries it out: a note, no turn.
    ui.key("enter");
    let said = transcript(&mut ui);
    assert_eq!(said.len(), 1, "{said:?}");
    let status = &said[0];
    assert!(status.starts_with("note: Codex status\n"), "{status}");
    assert!(status.contains("\nModel: GPT-6-Luna\n"), "{status}");
    assert!(
        status.contains(&format!("\nFolder: {}\n", root.display())),
        "{status}"
    );
    assert!(
        status.contains("\nAccount: signed in · ChatGPT account · plus\n"),
        "{status}"
    );
    assert!(!status.contains("zoë"), "whose it is is never said");
    assert!(status.ends_with("\nLimits: not known"), "{status}");
    assert!(!is_busy(&mut ui));
    assert_eq!(ui.assistant(|assistant, _, _| assistant.message()), "");
    // The limits come: the note is written again in place.
    assert!(ui.assistant(|assistant, _, _| assistant.status_waiting()));
    ui.assistant(|assistant, _, cx| {
        assistant.set_usage(
            Provider::Codex,
            Usage::Known(vec![
                Limit {
                    label: "5h".to_string(),
                    used_percent: 73,
                    resets: Some("in 1h 48m".to_string()),
                    resets_at: None,
                },
                Limit {
                    label: "week".to_string(),
                    used_percent: 11,
                    resets: None,
                    resets_at: None,
                },
            ]),
            cx,
        );
    });
    let said = transcript(&mut ui);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(
        said[0].ends_with("\nLimits:\n  5h: 73% used · resets in 1h 48m\n  week: 11% used"),
        "{}",
        said[0]
    );
    assert!(!ui.assistant(|assistant, _, _| assistant.status_waiting()));
    ui.screenshot("status");
    // Typed whole, as it is, it is carried out too.
    ui.type_text("/status");
    ui.key("escape");
    ui.key("enter");
    assert_eq!(transcript(&mut ui).len(), 2);
    assert!(!is_busy(&mut ui));

    std::thread::sleep(std::time::Duration::from_millis(300));
    ui.draw();
    assert!(!codex_mark.exists(), "nothing was said to Codex");

    // /mcp opens the servers sheet on Codex's, and no Claude Code.
    ui.type_text("/mcp");
    ui.key("escape");
    ui.key("enter");
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.servers_provider()),
        Some(Provider::Codex)
    );
    ui.key("escape");
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.servers_provider()),
        None
    );

    // /new opens a conversation of its own.
    let before = crate::assistant::titles(&mut ui).len();
    ui.type_text("/new");
    ui.key("escape");
    ui.key("enter");
    assert_eq!(crate::assistant::titles(&mut ui).len(), before + 1);
    assert!(transcript(&mut ui).is_empty());

    // Given time to start, had anything been started: no Codex was said
    // anything, and no Claude Code was started for /mcp (the sheet's
    // own Codex starts in it, so only Claude Code's mark is looked at
    // past it; Codex's is looked at before).
    std::thread::sleep(std::time::Duration::from_millis(300));
    ui.draw();
    assert!(!claude_mark.exists(), "no Claude Code was started");
}
