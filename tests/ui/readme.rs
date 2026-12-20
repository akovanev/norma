//! The picture at the top of the README: the whole window as the app
//! starts, with a conversation of Claude Code's that runs three agents in
//! parallel, a source file of this repository beside it and the agents at
//! work listed under the sessions.
//!
//! Nothing is written unless `NORMA_SCREENSHOTS=<dir>` is set, and then
//! one file, `<dir>/readme-picture.png`. The `readme-screenshot` skill runs it and copies the result
//! to `assets/screenshots/norma.png`.

use norma::model::agent::{AgentEnd, Event};

use crate::assistant::{said, tool};
use crate::harness::Ui;

/// Logical pixels; the headless window draws at twice that.
const WINDOW: (f32, f32) = (1700., 1000.);

fn hear(ui: &mut Ui, events: Vec<Event>) {
    ui.assistant(|assistant, _, cx| assistant.hear(events, cx));
    ui.draw();
}

fn agent(id: &str, tool: &str, name: &str) -> Event {
    Event::AgentStarted {
        id: id.to_string(),
        parent: None,
        tool: tool.to_string(),
        name: name.to_string(),
        kind: "general-purpose".to_string(),
        background: false,
    }
}

fn model(id: &str, model: &str) -> Event {
    Event::AgentModel {
        id: id.to_string(),
        model: model.to_string(),
    }
}

fn progress(id: &str, tokens: u64, doing: &str) -> Event {
    Event::AgentProgress {
        id: id.to_string(),
        tokens,
        doing: doing.to_string(),
    }
}

fn asked_for(id: &str, name: &str) -> Event {
    Event::ToolUsed(tool(id, "Agent", name, "{}", false))
}

pub fn picture() {
    let mut ui = Ui::as_started_in("readme", WINDOW.0, WINDOW.1);
    // This repository itself, so the tree and the code are real.
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    ui.open_folders(&[&root]);
    ui.click_row("crates");
    let file = root.join("crates/model/src/agent/agents.rs");
    ui.editor(|editor, _, cx| editor.open(file, cx));
    ui.wait_until("the file is shown", |ui| !ui.lines().is_empty());

    ui.assistant(|assistant, _, _| {
        assistant.user_said("Check the three lexers for panics on odd input, in parallel.")
    });
    hear(
        &mut ui,
        vec![
            said(
                "m1/0",
                "I will look at each lexer on its own, with three agents at once.\n\n\
                 1. **Rust** (`crates/model/src/syntax/rust.rs`)\n\
                 2. **Go** (`crates/model/src/syntax/go.rs`)\n\
                 3. **Shell** (`crates/model/src/syntax/shell.rs`)",
            ),
            Event::Tokens(31_400),
            asked_for("t1", "Read the Rust lexer"),
            asked_for("t2", "Read the Go lexer"),
            asked_for("t3", "Read the shell lexer"),
            agent("a1", "t1", "Read the Rust lexer"),
            agent("a2", "t2", "Read the Go lexer"),
            agent("a3", "t3", "Read the shell lexer"),
            model("a1", "claude-haiku-5-5"),
            model("a2", "claude-haiku-5-5"),
            model("a3", "claude-sonnet-5-5"),
            progress("a1", 48_200, "Reading rust.rs"),
            progress("a2", 36_900, "Searching for unwrap"),
            progress("a3", 61_300, "Reading shell.rs"),
        ],
    );
    ui.cx.advance_clock(std::time::Duration::from_secs(42));
    hear(
        &mut ui,
        vec![Event::AgentEnded {
            id: "a2".to_string(),
            how: AgentEnd::Done,
            tokens: Some(52_700),
        }],
    );
    ui.assistant(|assistant, _, cx| {
        if !assistant.agents_are_open() {
            assistant.toggle_agents(cx);
        }
    });
    ui.draw();
    ui.screenshot("picture");
}
