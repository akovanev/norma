//! The switch that has Claude Code and Codex prefer subagents: a request after each
//! message sent while it is on, never in what is shown, kept with the
//! conversation, and not there for Ollama.

use std::{fs, path::Path};

use norma::model::{
    agent::{Model, Provider},
    claude_agents,
};

use crate::assistant::{MODEL, is_busy, ollama, place, transcript};
use crate::harness::Ui;

/// Stands in for a Claude Code that writes each message it is sent into
/// the file `log`, a line each, and answers.
fn logging(log: &Path) -> String {
    format!(
        r#"
turn=0
while IFS= read -r line; do
  case "$line" in
    *'"initialize"'*) echo '{{"type":"control_response","response":{{"subtype":"success","request_id":"norma-initialize","response":{{"commands":[],"models":[]}}}}}}' ;;
    *'"type":"user"'*)
      turn=$((turn+1))
      printf '%s\n' "$line" >> '{}'
      echo '{{"type":"system","subtype":"init","session_id":"s-1","model":"claude-opus-5-5"}}'
      echo '{{"type":"assistant","message":{{"id":"m'$turn'","content":[{{"type":"text","text":"ok"}}]}}}}'
      echo '{{"type":"result","subtype":"success","is_error":false}}' ;;
  esac
done
"#,
        log.display()
    )
}

fn on(ui: &mut Ui) -> Option<bool> {
    ui.assistant(|assistant, _, _| assistant.subagents_on())
}

fn say(ui: &mut Ui, text: &str) {
    let before = transcript(ui).len();
    ui.type_text(text);
    ui.key("enter");
    ui.wait_until("the answer", |ui| {
        transcript(ui).len() == before + 2 && !is_busy(ui)
    });
}

/// The lines the provider was sent, as written.
fn sent(log: &Path) -> Vec<String> {
    fs::read_to_string(log)
        .unwrap_or_default()
        .lines()
        .map(str::to_string)
        .collect()
}

/// The files of a folder, and its subfolders, that end in `.json`.
fn json_files(folder: &Path) -> Vec<std::path::PathBuf> {
    let mut found = Vec::new();
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(json_files(&path));
        } else if path.extension().is_some_and(|end| end == "json") {
            found.push(path);
        }
    }
    found
}

/// The switch is clicked where it is, after the effort button, which is
/// after the model's whatever its name: the first place right of the
/// model's that turns it on.
fn click_switch(ui: &mut Ui) {
    for step in 0..60 {
        let at = place(ui, (MODEL.0 + 30. + 6. * step as f32, MODEL.1));
        ui.click(at.0, at.1);
        if on(ui) == Some(true) {
            return;
        }
        ui.assistant(|assistant, _, cx| assistant.close_menu(cx));
    }
    panic!("no switch of subagents beside the model's");
}

#[cfg(unix)]
pub fn request() {
    let mut ui = Ui::new("subagents-toggle");
    let root = ui.project();
    let log = ui.temp.join("sent.log");
    let kept = ui.temp.join("chats");
    let server = ollama();
    ui.workspace(|workspace, _, cx| workspace.use_chats(Some(kept.clone()), cx));
    let script = logging(&log);
    ui.assistant(|assistant, _, _| {
        assistant.set_claude_program("/bin/sh", &["-c", &script]);
        assistant.set_ollama_host(&server);
    });
    ui.open_folders(&[&root]);
    ui.toggle_assistant();

    // Off to begin with: the message goes as typed.
    assert_eq!(on(&mut ui), Some(false));
    say(&mut ui, "first");
    let lines = sent(&log);
    assert_eq!(lines.len(), 1);
    assert!(lines[0].contains(r#""text":"first""#), "{}", lines[0]);
    assert!(!lines[0].contains("subagents"), "{}", lines[0]);

    // A click on the switch turns it on; the next message carries the
    // request, the part shown only what was typed.
    click_switch(&mut ui);
    ui.screenshot("on");
    say(&mut ui, "second");
    let lines = sent(&log);
    assert_eq!(lines.len(), 2);
    let hint = claude_agents::prefer_hint(false);
    let wanted = format!("second\\n\\n{}", hint.replace('"', "\\\""));
    assert!(lines[1].contains(&wanted), "{}", lines[1]);
    assert_eq!(transcript(&mut ui)[2], "me: second");

    // A command is sent as it was typed.
    say(&mut ui, "/cost");
    let lines = sent(&log);
    assert!(lines[2].contains(r#""text":"/cost""#), "{}", lines[2]);

    // It is kept with the conversation.
    let files = json_files(&kept);
    assert_eq!(files.len(), 1);
    let text = fs::read_to_string(&files[0]).unwrap();
    assert!(text.contains(r#""subagents":true"#) || text.contains(r#""subagents": true"#));
    assert!(!text.contains("prefer") && !text.contains("Agent tool"));

    // Off again: nothing is added.
    ui.assistant(|assistant, _, cx| assistant.set_subagents(false, cx));
    say(&mut ui, "third");
    assert!(!sent(&log)[3].contains("subagents"));

    // A new conversation starts with the one chosen last.
    ui.assistant(|assistant, _, cx| assistant.set_subagents(true, cx));
    ui.assistant(|assistant, window, cx| assistant.new_chat(window, cx));
    assert_eq!(on(&mut ui), Some(true));

    // Ollama has no such switch, and is sent no request.
    ui.assistant(|assistant, window, cx| {
        assistant.choose_model(
            Model {
                provider: Provider::Ollama,
                id: "llama3.2:3b".to_string(),
                name: "llama3.2:3b".to_string(),
                note: String::new(),
                resolved: String::new(),
                more: false,
                efforts: Vec::new(),
            },
            window,
            cx,
        )
    });
    ui.draw();
    assert_eq!(on(&mut ui), None);
    ui.screenshot("ollama");

    // Codex gets just the roles configured when the process started.
    let setup = ui.temp.join("orchestration.json");
    fs::write(
        &setup,
        r#"{"codex_agents":true,"codex_agent_models":{"hard":null}}"#,
    )
    .unwrap();
    let codex_log = ui.temp.join("codex.log");
    let script = crate::codex::CODEX.replace(
        "turn=$((turn+1))",
        &format!(
            "turn=$((turn+1))\nprintf '%s\\n' \"$line\" >> '{}'",
            codex_log.display()
        ),
    );
    ui.assistant(|assistant, window, cx| {
        assistant.use_orchestration(Some(setup), cx);
        assistant.set_codex_program("/bin/sh", &["-c", &script]);
        assistant.choose_model(
            Model {
                provider: Provider::Codex,
                id: "gpt-6-luna".into(),
                name: "GPT-6-Luna".into(),
                note: String::new(),
                resolved: String::new(),
                more: false,
                efforts: Vec::new(),
            },
            window,
            cx,
        );
        assistant.set_subagents(true, cx);
    });
    ui.wait_until("Codex roles", |ui| {
        ui.assistant(|assistant, _, _| assistant.orchestration_loaded())
    });
    say(&mut ui, "first");
    assert_eq!(transcript(&mut ui)[0], "me: first");
    ui.assistant(|assistant, _, cx| assistant.use_orchestration(None, cx));
    say(&mut ui, "second");
    ui.assistant(|assistant, _, cx| assistant.set_subagents(false, cx));
    say(&mut ui, "third");
    let lines = sent(&codex_log);
    assert_eq!(lines.len(), 3);
    for line in &lines[..2] {
        assert!(
            line.contains("spawn subagents") && line.contains("in parallel"),
            "{line}"
        );
        assert!(
            line.contains("norma-simple") && line.contains("norma-look"),
            "{line}"
        );
        assert!(
            !line.contains("norma-hard") && !line.contains("norma-review"),
            "{line}"
        );
    }
    assert!(lines[2].contains(r#""text":"third""#), "{}", lines[2]);
}
