//! The agents a model starts, as they are listed under the sessions and
//! over the message, and how hard a model is told to think.
//!
//! What a provider says of its agents is fed to the panel as events
//! (`hear`); a shell script stands in for Claude Code where one has to
//! be started.

use norma::model::agent::{AgentEnd, Asks, Event};
use norma::ui::assistant::{
    AGENT_ROW_HEIGHT, AGENTS_BOTTOM, AGENTS_HEADING_HEIGHT, MENU_ROW_HEIGHT,
};

use crate::assistant::{
    MODEL, is_busy, place, said, ticking, titles, tool, transcript, wait, working,
};
use crate::harness::Ui;

/// A window with room for every part: the sessions, 280 wide, then the
/// assistant, up to the sidebar's 260 and the rail at the right edge
/// (the editor is hidden with nothing open in it).
const WINDOW: (f32, f32) = (1500., 700.);
const SESSIONS_WIDTH: f32 = 280.;
const PANEL_RIGHT: f32 = WINDOW.0 - norma::ui::layout::RAIL_WIDTH - 260.;
/// The button that counts the agents, while a turn is under way: left
/// of Stop, which is some 60 wide, at the right end of the row under
/// the message.
const AGENTS_BUTTON: (f32, f32) = (PANEL_RIGHT - 120., WINDOW.1 - 12. - 1. - 16.);

/// Stands in for a Claude Code that never answers.
#[cfg(unix)]
const SILENT: &str = "while IFS= read -r line; do :; done";

/// Stands in for a Claude Code whose models take levels of effort, and
/// which says the level it was started with or told since.
#[cfg(unix)]
const LEVELS: &str = r#"
effort=none
before=
for argument in "$@"; do
  [ "$before" = --effort ] && effort=$argument
  before=$argument
done
turn=0
while IFS= read -r line; do
  case "$line" in
    *'"initialize"'*) echo '{"type":"control_response","response":{"subtype":"success","request_id":"norma-initialize","response":{"commands":[],"models":[{"value":"default","displayName":"Default (recommended)","description":"Opus 5.5","resolvedModel":"claude-opus-5-5","supportedEffortLevels":["low","medium","high","xhigh","max"]},{"value":"sonnet","displayName":"Sonnet 5.5","description":"Everyday","resolvedModel":"claude-sonnet-5-5","supportedEffortLevels":["low","medium","high"]},{"value":"haiku","displayName":"Haiku 5.5","description":"Fastest","resolvedModel":"claude-haiku-5-5"}]}}}' ;;
    *'"apply_flag_settings"'*'"effortLevel":"'*) effort=${line##*\"effortLevel\":\"}; effort=${effort%%\"*} ;;
    *'"apply_flag_settings"'*) effort=default ;;
    *'"type":"user"'*)
      turn=$((turn+1))
      echo '{"type":"system","subtype":"init","session_id":"s-1","model":"claude-opus-5-5"}'
      echo '{"type":"assistant","message":{"id":"m'$turn'","content":[{"type":"text","text":"effort '$effort'"}]}}'
      echo '{"type":"result","subtype":"success","is_error":false}' ;;
  esac
done
"#;

/// Stands in for a Claude Code that starts an agent in the background
/// and one that starts another, ends its turn, and goes on by itself
/// once the one in the background is done (when the file `go` is
/// there): the lines Claude Code 2.1.348 wrote of that, cut down.
#[cfg(unix)]
const RECORDED: &str = r#"
while IFS= read -r line; do
  case "$line" in
    *'"type":"user"'*)
      cat <<'LINES'
{"type":"system","subtype":"init","session_id":"s-1","model":"claude-haiku-5-5"}
{"type":"stream_event","event":{"type":"message_start","message":{"id":"msg_1","usage":{"input_tokens":2,"cache_creation_input_tokens":16183,"cache_read_input_tokens":14122,"output_tokens":3}}},"parent_tool_use_id":null}
{"type":"assistant","message":{"model":"claude-haiku-5-5","id":"msg_1","content":[{"type":"tool_use","id":"toolu_bg","name":"Agent","input":{"description":"Background sleep and echo","prompt":"Run sleep","run_in_background":true}}]},"parent_tool_use_id":null}
{"type":"system","subtype":"background_tasks_changed","tasks":[{"task_id":"a222","task_type":"local_agent","subagent_type":"general-purpose","description":"Background sleep and echo"}]}
{"type":"system","subtype":"task_started","task_id":"a222","tool_use_id":"toolu_bg","description":"Background sleep and echo","subagent_type":"general-purpose","is_backgrounded":true,"spawn_depth":1,"task_type":"local_agent"}
{"type":"user","message":{"role":"user","content":[{"tool_use_id":"toolu_bg","type":"tool_result","content":[{"type":"text","text":"Async agent launched successfully."}]}]},"parent_tool_use_id":null}
{"type":"assistant","message":{"model":"claude-haiku-5-5","id":"msg_1","content":[{"type":"tool_use","id":"toolu_fg","name":"Agent","input":{"description":"Nested subagent then OUTER reply","prompt":"Start one"}}]},"parent_tool_use_id":null}
{"type":"system","subtype":"task_started","task_id":"ad0d","tool_use_id":"toolu_fg","description":"Nested subagent then OUTER reply","subagent_type":"general-purpose","is_backgrounded":false,"spawn_depth":1,"task_type":"local_agent"}
{"type":"user","message":{"role":"user","content":[{"type":"text","text":"Start one"}]},"parent_tool_use_id":"toolu_fg","agent_id":"ad0d"}
{"type":"assistant","message":{"model":"claude-haiku-5-5","id":"msg_2","content":[{"type":"tool_use","id":"toolu_sh","name":"Bash","input":{"command":"sleep 6; echo bg"}}]},"parent_tool_use_id":"toolu_bg","agent_id":"a222"}
{"type":"system","subtype":"task_progress","task_id":"a222","tool_use_id":"toolu_bg","description":"Running Sleep 6 seconds then echo bg","usage":{"total_tokens":27470,"tool_uses":1,"duration_ms":1135},"last_tool_name":"Bash"}
{"type":"system","subtype":"task_progress","task_id":"ad0d","tool_use_id":"toolu_fg","description":"Reply with INNER","usage":{"total_tokens":29615,"tool_uses":1,"duration_ms":1331},"last_tool_name":"Agent"}
{"type":"assistant","message":{"model":"claude-haiku-5-5","id":"msg_3","content":[{"type":"tool_use","id":"toolu_in","name":"Agent","input":{"description":"Reply with INNER"}}]},"parent_tool_use_id":"toolu_fg","agent_id":"ad0d"}
{"type":"system","subtype":"task_started","task_id":"a52e","tool_use_id":"toolu_in","description":"Reply with INNER","subagent_type":"general-purpose","is_backgrounded":false,"spawn_depth":2,"parent_task_id":"ad0d","task_type":"local_agent"}
{"type":"system","subtype":"task_updated","task_id":"a52e","patch":{"status":"completed"}}
{"type":"system","subtype":"task_notification","task_id":"a52e","tool_use_id":"toolu_in","status":"completed","summary":"INNER","usage":{"total_tokens":45227,"tool_uses":0,"duration_ms":1003}}
{"type":"user","message":{"role":"user","content":[{"tool_use_id":"toolu_in","type":"tool_result","content":"INNER"}]},"parent_tool_use_id":"toolu_fg","agent_id":"ad0d"}
{"type":"system","subtype":"task_updated","task_id":"ad0d","patch":{"status":"completed"}}
{"type":"system","subtype":"task_notification","task_id":"ad0d","tool_use_id":"toolu_fg","status":"completed","summary":"OUTER","usage":{"total_tokens":52724,"tool_uses":1,"duration_ms":3508}}
{"type":"user","message":{"role":"user","content":[{"tool_use_id":"toolu_fg","type":"tool_result","content":[{"type":"text","text":"OUTER"}]}]},"parent_tool_use_id":null,"tool_use_result":{"status":"completed","agentId":"ad0d","resolvedModel":"claude-haiku-5-5"}}
{"type":"assistant","message":{"model":"claude-haiku-5-5","id":"msg_4","content":[{"type":"text","text":"first done"}]},"parent_tool_use_id":null}
{"type":"result","subtype":"success","is_error":false}
{"type":"system","subtype":"task_started","task_id":"bous","owned_by_subagent":true,"tool_use_id":"toolu_sh","description":"Sleep 6 seconds then echo bg","is_backgrounded":false,"parent_task_id":"a222","task_type":"local_bash"}
LINES
      while [ ! -e go ]; do sleep 0.05; done
      cat <<'LINES'
{"type":"system","subtype":"task_notification","task_id":"bous","owned_by_subagent":true,"tool_use_id":"toolu_sh","status":"completed","summary":"Sleep","duration_ms":6036}
{"type":"user","message":{"role":"user","content":[{"tool_use_id":"toolu_sh","type":"tool_result","content":"bg"}]},"parent_tool_use_id":"toolu_bg","agent_id":"a222"}
{"type":"assistant","message":{"model":"claude-haiku-5-5","id":"msg_5","content":[{"type":"text","text":"BG"}]},"parent_tool_use_id":"toolu_bg","agent_id":"a222"}
{"type":"system","subtype":"task_updated","task_id":"a222","patch":{"status":"completed"}}
{"type":"system","subtype":"task_notification","task_id":"a222","tool_use_id":"toolu_bg","status":"completed","summary":"BG","usage":{"total_tokens":50297,"tool_uses":1,"duration_ms":10324}}
{"type":"system","subtype":"background_tasks_changed","tasks":[]}
{"type":"system","subtype":"init","session_id":"s-1","model":"claude-haiku-5-5"}
{"type":"assistant","message":{"model":"claude-haiku-5-5","id":"msg_6","content":[{"type":"text","text":"The background agent finished."}]},"parent_tool_use_id":null}
{"type":"result","subtype":"success","is_error":false,"origin":{"kind":"task-notification"}}
LINES
      ;;
  esac
done
"#;

fn rows(ui: &mut Ui) -> Vec<String> {
    ui.assistant(|assistant, _, cx| assistant.agent_rows(cx))
}

/// How many agents the button over the message counts: those of the
/// conversation shown.
fn active(ui: &mut Ui) -> usize {
    ui.assistant(|assistant, _, cx| assistant.active_agents(cx))
}

/// How many Agents under the sessions counts: those of every
/// conversation.
fn all_active(ui: &mut Ui) -> usize {
    ui.assistant(|assistant, _, cx| assistant.all_active_agents(cx))
}

fn hear(ui: &mut Ui, events: Vec<Event>) {
    ui.assistant(|assistant, _, cx| assistant.hear(events, cx));
    ui.draw();
}

fn hear_unasked(ui: &mut Ui, events: Vec<Event>) {
    ui.assistant(|assistant, _, cx| assistant.hear_unasked(events, cx));
    ui.draw();
}

/// The model uses the tool that starts an agent.
fn asked_for(id: &str, name: &str) -> Event {
    Event::ToolUsed(tool(id, "Agent", name, "{}", false))
}

fn started(id: &str, parent: Option<&str>, tool: &str, name: &str, background: bool) -> Event {
    Event::AgentStarted {
        id: id.to_string(),
        parent: parent.map(str::to_string),
        tool: tool.to_string(),
        name: name.to_string(),
        kind: "general-purpose".to_string(),
        background,
    }
}

fn ended(id: &str, how: AgentEnd, tokens: u64) -> Event {
    Event::AgentEnded {
        id: id.to_string(),
        how,
        tokens: Some(tokens),
    }
}

fn answered(id: &str) -> Event {
    Event::ToolAnswered {
        id: id.to_string(),
        text: "done".to_string(),
        failed: false,
    }
}

/// The heading of Agents, the last thing of the list of sessions, with
/// `rows` rows shown under it.
fn agents_heading(rows: usize) -> (f32, f32) {
    (
        60.,
        WINDOW.1 - AGENTS_BOTTOM - AGENT_ROW_HEIGHT * rows as f32 - AGENTS_HEADING_HEIGHT / 2.,
    )
}

/// The row at `index` of the `rows` listed under the sessions.
fn agent_row(index: usize, rows: usize) -> (f32, f32) {
    (
        SESSIONS_WIDTH / 2.,
        WINDOW.1 - AGENTS_BOTTOM - AGENT_ROW_HEIGHT * ((rows - index) as f32 - 0.5),
    )
}

/// The row at `index` of the `rows` of the menu over the message,
/// opened from the button.
fn menu_row(index: usize, rows: usize) -> (f32, f32) {
    (
        AGENTS_BUTTON.0 + 80.,
        AGENTS_BUTTON.1 - 1. - 4. - AGENT_ROW_HEIGHT * ((rows - index) as f32 - 0.5),
    )
}

/// Says `text` in the conversation being shown, to a Claude Code that
/// never answers.
#[cfg(unix)]
fn say(ui: &mut Ui, text: &str) {
    ui.assistant(|assistant, window, cx| assistant.focus_message(window, cx));
    ui.type_text(text);
    ui.key("enter");
    assert!(is_busy(ui));
}

/// The agents a model starts are listed under it, each under the one
/// that started it, with its model, tokens and time: under the sessions
/// and, of the conversation shown, in the menu of the button that counts
/// them. A double click on a model shows its conversation.
#[cfg(unix)]
pub fn tree() {
    let mut ui = Ui::as_started_in("agents-tree", WINDOW.0, WINDOW.1);
    let root = ui.project();
    ui.assistant(|assistant, _, _| assistant.set_claude_program("/bin/sh", &["-c", SILENT]));
    ui.open_folders(&[&root]);
    let shown = |ui: &mut Ui| ui.assistant(|assistant, _, _| assistant.active());
    let chosen = |ui: &mut Ui| ui.assistant(|assistant, _, cx| assistant.chosen_agent(cx));
    assert!(rows(&mut ui).is_empty());
    assert_eq!(active(&mut ui), 0);

    // A model at work is an agent by itself.
    say(&mut ui, "Find the lexer");
    assert_eq!(rows(&mut ui), ["● Find the lexer | Claude Code · 0s"]);
    // It asks for two agents, which have not begun.
    hear(
        &mut ui,
        vec![
            said("m1/0", "Two agents will look."),
            Event::Tokens(30_310),
            asked_for("t1", "Look for the lexer"),
            asked_for("t2", "Check the tests"),
        ],
    );
    assert_eq!(
        rows(&mut ui),
        [
            "● Find the lexer | Claude Code · 30.3k tokens · 0s",
            "  ○ Look for the lexer | ",
            "  ○ Check the tests | ",
        ]
    );
    assert_eq!(active(&mut ui), 3);
    // They begin, one of them in the background, and one starts an
    // agent of its own.
    hear(
        &mut ui,
        vec![
            started("a1", None, "t1", "Look for the lexer", false),
            started("a2", None, "t2", "Check the tests", true),
            answered("t2"),
            started("a3", Some("a1"), "t7", "Read syntax.rs", false),
            Event::AgentModel {
                id: "a1".to_string(),
                model: "claude-haiku-5-5".to_string(),
            },
            Event::AgentProgress {
                id: "a1".to_string(),
                tokens: 29_590,
                doing: "Searching for lexers".to_string(),
            },
        ],
    );
    wait(&mut ui, 5);
    assert_eq!(
        rows(&mut ui),
        [
            "● Find the lexer | Claude Code · 30.3k tokens · 5s",
            "  ● Look for the lexer | claude-haiku-5-5 · 29.6k tokens · 5s · Searching for lexers",
            "    ● Read syntax.rs | 5s",
            "  ● Check the tests | 5s",
        ]
    );
    assert_eq!(active(&mut ui), 4);

    // Under the sessions, Agents says how many, and lists them once its
    // heading is clicked.
    assert!(!ui.assistant(|assistant, _, _| assistant.agents_are_open()));
    ui.screenshot("heading");
    let heading = agents_heading(0);
    ui.click(heading.0, heading.1);
    assert!(ui.assistant(|assistant, _, _| assistant.agents_are_open()));
    ui.screenshot("listed");
    // A click chooses a row and shows nothing else.
    assert_eq!(chosen(&mut ui), None);
    let row = agent_row(2, 4);
    ui.click(row.0, row.1);
    assert_eq!(chosen(&mut ui), Some(2));

    // Those of another conversation are listed after, in the order of
    // the tabs. A conversation with none at work has no button that
    // counts them, whatever the others have.
    ui.assistant(|assistant, window, cx| assistant.new_chat(window, cx));
    ui.draw();
    assert_eq!(active(&mut ui), 0);
    assert_eq!(all_active(&mut ui), 4);
    ui.screenshot("new-chat-counts-none");
    say(&mut ui, "Second task");
    assert_eq!(active(&mut ui), 1);
    assert_eq!(titles(&mut ui), ["Find the lexer", "Second task"]);
    assert_eq!(rows(&mut ui).len(), 5);
    assert_eq!(rows(&mut ui)[4], "● Second task | Claude Code · 0s");
    assert_eq!(shown(&mut ui), 1);
    // A double click on a model shows its conversation, with the
    // keyboard in its message.
    let row = agent_row(0, 5);
    ui.double_click(row.0, row.1);
    assert_eq!(shown(&mut ui), 0);
    assert_eq!(chosen(&mut ui), Some(0));
    assert!(ui.assistant(|assistant, window, _| assistant.has_keyboard(window)));

    // One that is done stays, marked so, while the others work.
    hear(&mut ui, vec![ended("a3", AgentEnd::Done, 45_227)]);
    assert_eq!(rows(&mut ui)[2], "    ✓ Read syntax.rs | 45.2k tokens · 5s");
    assert_eq!(active(&mut ui), 3);
    assert_eq!(all_active(&mut ui), 4);
    ui.screenshot("one-done");

    // The button over the message counts those of the conversation
    // shown, and lists their rows, not those of the other.
    assert!(!ui.assistant(|assistant, _, _| assistant.agents_menu_is_open()));
    let button = place(&mut ui, AGENTS_BUTTON);
    ui.click(button.0, button.1);
    assert!(ui.assistant(|assistant, _, _| assistant.agents_menu_is_open()));
    assert_eq!(
        ui.assistant(|assistant, _, cx| assistant.shown_agent_rows(cx)),
        rows(&mut ui)[..4]
    );
    ui.screenshot("menu");
    // A click in it chooses; a double click on the model shows its
    // conversation and puts the menu away.
    let row = place(&mut ui, menu_row(3, 4));
    ui.click(row.0, row.1);
    assert_eq!(chosen(&mut ui), Some(3));
    assert!(ui.assistant(|assistant, _, _| assistant.agents_menu_is_open()));
    let row = place(&mut ui, menu_row(0, 4));
    ui.double_click(row.0, row.1);
    assert_eq!(shown(&mut ui), 0);
    assert_eq!(chosen(&mut ui), Some(0));
    assert!(!ui.assistant(|assistant, _, _| assistant.agents_menu_is_open()));
    // A click elsewhere puts it away too.
    let button = place(&mut ui, AGENTS_BUTTON);
    ui.click(button.0, button.1);
    assert!(ui.assistant(|assistant, _, _| assistant.agents_menu_is_open()));
    ui.click(WINDOW.0 - 400., 300.);
    assert!(!ui.assistant(|assistant, _, _| assistant.agents_menu_is_open()));

    // A conversation that is closed takes its agents with it.
    ui.assistant(|assistant, _, cx| assistant.close(0, cx));
    ui.draw();
    assert_eq!(rows(&mut ui), ["● Second task | Claude Code · 0s"]);
    ui.assistant(|assistant, _, cx| assistant.close(0, cx));
    ui.draw();
    assert!(rows(&mut ui).is_empty());
    assert!(!ticking(&mut ui));
    // With none at work the button is not there, and the list says so.
    ui.screenshot("none");
}

/// A turn that ends leaves the agents in the background at work: the
/// conversation is listed until they are done, can be stopped, and its
/// model may go on by itself.
pub fn background() {
    let mut ui = Ui::as_started_in("agents-background", WINDOW.0, WINDOW.1);
    let root = ui.project();
    ui.open_folders(&[&root]);
    let dots = |ui: &mut Ui| ui.assistant(|assistant, _, _| assistant.working_dots());
    let answers = |ui: &mut Ui| ui.assistant(|assistant, _, _| assistant.take_answers());
    let edit = || tool("t9", "Write", "src/a.rs", "hi", false);

    hear(
        &mut ui,
        vec![
            asked_for("t1", "Front"),
            started("a1", None, "t1", "Front", false),
            asked_for("t2", "Back"),
            started("a2", None, "t2", "Back", true),
            answered("t2"),
            ended("a1", AgentEnd::Done, 52_393),
            answered("t1"),
            said("m1/0", "The first is done."),
            Event::TurnEnded { failure: None },
        ],
    );
    // The turn is over; the one in the background works on, and the
    // model waits for it.
    assert!(!is_busy(&mut ui));
    assert_eq!(
        rows(&mut ui),
        [
            "○ New chat | Claude Code",
            "  ✓ Front | 52.4k tokens · 0s",
            "  ● Back | 0s",
        ]
    );
    assert_eq!(active(&mut ui), 2);
    assert_eq!(dots(&mut ui), [true]);
    assert_eq!(working(&mut ui).as_deref(), Some("Agents at work…"));
    assert!(ticking(&mut ui));
    wait(&mut ui, 3);
    assert_eq!(rows(&mut ui)[2], "  ● Back | 3s");
    ui.screenshot("at-work");

    // What it asks once the turn is over is asked here, and answered.
    hear_unasked(
        &mut ui,
        vec![Event::Asked {
            request: "r1".to_string(),
            tool: edit(),
            leave: Asks::Once,
        }],
    );
    assert!(!is_busy(&mut ui));
    assert_eq!(dots(&mut ui), [false]);
    ui.screenshot("asks");
    ui.assistant(|assistant, _, cx| assistant.answer("r1", true, cx));
    assert_eq!(answers(&mut ui), [("r1".to_string(), true)]);
    assert_eq!(dots(&mut ui), [true]);

    // It is done: nothing is left at work, and nothing is listed.
    hear_unasked(
        &mut ui,
        vec![
            ended("a2", AgentEnd::Done, 50_297),
            Event::AgentsLive(Vec::new()),
        ],
    );
    assert!(rows(&mut ui).is_empty());
    assert_eq!(dots(&mut ui), [false]);
    assert_eq!(working(&mut ui), None);
    assert!(!ticking(&mut ui));
    // The model goes on by itself with what the agent found: a turn
    // nobody asked for, which ends as any other.
    hear_unasked(
        &mut ui,
        vec![
            Event::Started {
                model: "claude-opus-5-5".to_string(),
                conversation: None,
            },
            said("m2/0", "The second is done too."),
        ],
    );
    assert!(is_busy(&mut ui));
    assert_eq!(rows(&mut ui), ["● New chat | claude-opus-5-5 · 0s"]);
    hear_unasked(&mut ui, vec![Event::TurnEnded { failure: None }]);
    assert!(!is_busy(&mut ui));
    assert!(rows(&mut ui).is_empty());
    assert_eq!(
        transcript(&mut ui).last().map(String::as_str),
        Some("answer: The second is done too.")
    );

    // A question a turn ends under stays asked while an agent in the
    // background may have asked it, and is settled when none is left.
    hear(
        &mut ui,
        vec![
            asked_for("t3", "Writer"),
            started("a3", None, "t3", "Writer", true),
            answered("t3"),
            Event::Asked {
                request: "r2".to_string(),
                tool: edit(),
                leave: Asks::Once,
            },
            Event::TurnEnded { failure: None },
        ],
    );
    assert_eq!(rows(&mut ui).len(), 2);
    hear_unasked(&mut ui, vec![ended("a3", AgentEnd::Stopped, 0)]);
    assert!(rows(&mut ui).is_empty());
    ui.assistant(|assistant, _, cx| assistant.answer("r2", true, cx));
    assert!(answers(&mut ui).is_empty());

    // Stop, with no turn under way, stops the agents left at work.
    hear(
        &mut ui,
        vec![
            asked_for("t4", "Sleeper"),
            started("a4", None, "t4", "Sleeper", true),
            answered("t4"),
            Event::TurnEnded { failure: None },
        ],
    );
    assert_eq!(active(&mut ui), 2);
    ui.screenshot("stop");
    ui.assistant(|assistant, _, cx| assistant.stop(cx));
    ui.draw();
    assert!(rows(&mut ui).is_empty());
    assert_eq!(dots(&mut ui), [false]);
    assert!(!ticking(&mut ui));
}

/// What Claude Code itself writes of its agents, read from a program:
/// a turn that ends with one agent still at work in the background,
/// and the turn Claude Code begins by itself when that one is done.
#[cfg(unix)]
pub fn recorded() {
    let mut ui = Ui::as_started_in("agents-recorded", WINDOW.0, WINDOW.1);
    let root = ui.project();
    ui.assistant(|assistant, _, _| assistant.set_claude_program("/bin/sh", &["-c", RECORDED]));
    ui.open_folders(&[&root]);
    let dots = |ui: &mut Ui| ui.assistant(|assistant, _, _| assistant.working_dots());
    ui.assistant(|assistant, window, cx| assistant.focus_message(window, cx));
    ui.type_text("Start two agents");
    ui.key("enter");
    ui.wait_until("the end of the turn", |ui| {
        !is_busy(ui)
            && transcript(ui)
                .iter()
                .any(|said| said.contains("first done"))
    });
    // The turn is over and the one in the background works on: still
    // green, still listed, under a model that waits. A command it runs
    // is no agent.
    assert_eq!(dots(&mut ui), [true]);
    assert_eq!(
        rows(&mut ui),
        [
            "○ Start two agents | claude-haiku-5-5 · 30.3k tokens",
            "  ● Background sleep and echo | claude-haiku-5-5 · 27.5k tokens · 0s · Running Sleep 6 seconds then echo bg",
            "  ✓ Nested subagent then OUTER reply | claude-haiku-5-5 · 52.7k tokens · 0s",
            "    ✓ Reply with INNER | 45.2k tokens · 0s",
        ]
    );
    assert_eq!(active(&mut ui), 2);
    assert_eq!(working(&mut ui).as_deref(), Some("Agents at work…"));
    ui.screenshot("turn-over");
    // What an agent said and did, read from the program, is in its tab.
    let heading = agents_heading(0);
    ui.click(heading.0, heading.1);
    let row = agent_row(1, 4);
    ui.double_click(row.0, row.1);
    assert_eq!(
        titles(&mut ui),
        ["Start two agents", "Background sleep and echo"]
    );
    assert_eq!(
        transcript(&mut ui),
        ["tool: Bash sleep 6; echo bg [Running]"]
    );
    let row = agent_row(2, 4);
    ui.double_click(row.0, row.1);
    assert_eq!(
        transcript(&mut ui),
        ["me: Start one", "tool: Agent Reply with INNER [Done]"]
    );
    ui.assistant(|assistant, window, cx| assistant.show(0, window, cx));
    ui.draw();

    // It is done, and Claude Code goes on by itself: a turn that begins
    // and ends here too, after which nothing is listed.
    std::fs::write(root.join("go"), "").unwrap();
    ui.wait_until("the turn nobody asked for", |ui| {
        !is_busy(ui)
            && transcript(ui)
                .iter()
                .any(|said| said.contains("The background agent finished."))
    });
    assert!(rows(&mut ui).is_empty());
    assert_eq!(dots(&mut ui), [false, false, false]);
    assert_eq!(working(&mut ui), None);
    assert!(!ticking(&mut ui));
    ui.screenshot("all-done");
    // Its tab followed it to its end, and stays.
    ui.assistant(|assistant, window, cx| assistant.show(1, window, cx));
    ui.draw();
    assert_eq!(
        transcript(&mut ui),
        ["tool: Bash sleep 6; echo bg [Done]", "answer: BG"]
    );
    ui.screenshot("agent-tab");
}

/// The rows of the menu of levels, as text.
#[cfg(unix)]
fn levels(ui: &mut Ui) -> Option<Vec<String>> {
    ui.assistant(|assistant, _, _| assistant.effort_menu())
        .map(|rows| {
            rows.into_iter()
                .map(|row| match row {
                    Ok(Some(level)) => level,
                    Ok(None) => "Default".to_string(),
                    Err(note) => format!("({note})"),
                })
                .collect()
        })
}

/// Opens the menu of levels from its button, which is after the
/// model's, however wide that is: the first place right of the model's
/// that opens it. Gives the place.
#[cfg(unix)]
fn open_levels(ui: &mut Ui) -> (f32, f32) {
    for step in 0..40 {
        let at = place(ui, (MODEL.0 + 30. + 6. * step as f32, MODEL.1));
        ui.click(at.0, at.1);
        if levels(ui).is_some() {
            ui.wait_until("the levels", |ui| {
                levels(ui).is_some_and(|rows| !rows[0].starts_with("(Asking"))
            });
            return at;
        }
        ui.assistant(|assistant, _, cx| assistant.close_menu(cx));
    }
    panic!("no button of levels beside the model's");
}

/// Clicks the row at `index` of the `rows` of the menu opened at `at`.
#[cfg(unix)]
fn click_level(ui: &mut Ui, at: (f32, f32), index: usize, rows: usize) {
    let from_bottom = (rows - index) as f32 - 0.5;
    ui.click(at.0 + 30., at.1 - 1. - 4. - MENU_ROW_HEIGHT * from_bottom);
}

/// How hard a model thinks is chosen from a button beside the model's:
/// the levels that model takes. Claude Code is started with it, and
/// told of a change.
#[cfg(unix)]
pub fn effort() {
    let mut ui = Ui::new("agents-effort");
    let root = ui.project();
    ui.assistant(|assistant, _, _| assistant.set_claude_program("/bin/sh", &["-c", LEVELS]));
    ui.open_folders(&[&root]);
    ui.toggle_assistant();
    let label = |ui: &mut Ui| ui.assistant(|assistant, _, _| assistant.effort_label());
    let last = |ui: &mut Ui| transcript(ui).last().cloned().unwrap_or_default();
    let say = |ui: &mut Ui, text: &str| {
        let before = transcript(ui).len();
        ui.type_text(text);
        ui.key("enter");
        ui.wait_until("the answer", |ui| {
            transcript(ui).len() == before + 2 && !is_busy(ui)
        });
    };

    // The button is there before the models are known: nothing chosen.
    assert_eq!(label(&mut ui).as_deref(), Some("Effort"));
    let at = open_levels(&mut ui);
    assert_eq!(
        levels(&mut ui).unwrap(),
        ["Default", "low", "medium", "high", "xhigh", "max"]
    );
    ui.screenshot("levels");
    click_level(&mut ui, at, 3, 6);
    assert_eq!(levels(&mut ui), None);
    assert_eq!(label(&mut ui).as_deref(), Some("High"));
    assert!(ui.assistant(|assistant, window, _| assistant.has_keyboard(window)));
    // Claude Code is started with it.
    say(&mut ui, "one");
    assert_eq!(last(&mut ui), "answer: effort high");
    ui.screenshot("chosen");

    // A change is told to the one that runs.
    let at = open_levels(&mut ui);
    click_level(&mut ui, at, 5, 6);
    assert_eq!(label(&mut ui).as_deref(), Some("Max"));
    say(&mut ui, "two");
    assert_eq!(last(&mut ui), "answer: effort max");
    // Default is as Claude Code has it set.
    let at = open_levels(&mut ui);
    click_level(&mut ui, at, 0, 6);
    assert_eq!(label(&mut ui).as_deref(), Some("Effort"));
    say(&mut ui, "three");
    assert_eq!(last(&mut ui), "answer: effort default");

    // A new conversation starts with what was chosen last.
    ui.assistant(|assistant, window, cx| {
        assistant.choose_effort(Some("max".to_string()), window, cx);
        assistant.new_chat(window, cx);
    });
    assert_eq!(label(&mut ui).as_deref(), Some("Max"));
    // A model that does not take the level is not asked for it, and one
    // that takes none has no button.
    let model = |ui: &mut Ui, id: &str| {
        let models = ui.assistant(|assistant, _, _| assistant.menu());
        assert!(models.is_none());
        ui.assistant(|assistant, window, cx| {
            assistant.open_menu(gpui::point(gpui::px(40.), gpui::px(400.)), cx);
            let rows = assistant.menu().unwrap();
            let model = rows
                .into_iter()
                .find_map(|row| match row {
                    norma::ui::assistant::MenuRow::Model(model) if model.id == id => Some(model),
                    _ => None,
                })
                .unwrap();
            assistant.choose_model(model, window, cx);
        });
        ui.draw();
    };
    model(&mut ui, "sonnet");
    assert_eq!(label(&mut ui).as_deref(), Some("Effort"));
    let at = open_levels(&mut ui);
    assert_eq!(
        levels(&mut ui).unwrap(),
        ["Default", "low", "medium", "high"]
    );
    click_level(&mut ui, at, 1, 4);
    assert_eq!(label(&mut ui).as_deref(), Some("Low"));
    model(&mut ui, "haiku");
    assert_eq!(label(&mut ui), None);
    ui.screenshot("no-levels");
}

/// What an agent was told, said or did, as Claude Code says it of the
/// agent started by the use of the tool `tool`.
fn of_agent(tool: &str, event: Event) -> Event {
    Event::Subagent {
        tool: tool.to_string(),
        event: Box::new(event),
    }
}

fn told(text: &str) -> Event {
    Event::Told {
        text: text.to_string(),
    }
}

fn drawn_tools(ui: &mut Ui) -> Vec<String> {
    ui.assistant(|assistant, _, _| assistant.drawn_tools())
}

fn agent_tabs(ui: &mut Ui) -> Vec<bool> {
    ui.assistant(|assistant, _, _| {
        (0..assistant.count())
            .map(|index| assistant.is_agent_tab(index))
            .collect()
    })
}

/// A double click on an agent shows what it was told, said and did in a
/// tab of its own, marked as an agent's: read only, following the agent
/// as it goes on, counting nothing of its own, and closed with the
/// conversation that started it.
pub fn tabs() {
    let mut ui = Ui::as_started_in("agents-tabs", WINDOW.0, WINDOW.1);
    let root = ui.project();
    ui.open_folders(&[&root]);
    let shown = |ui: &mut Ui| ui.assistant(|assistant, _, _| assistant.active());
    let show = |ui: &mut Ui, index: usize| {
        ui.assistant(|assistant, window, cx| assistant.show(index, window, cx));
        ui.draw();
    };
    hear(
        &mut ui,
        vec![
            said("m1/0", "Two agents will look."),
            asked_for("t1", "Look for the lexer"),
            started("a1", None, "t1", "Look for the lexer", false),
            asked_for("t2", "Check the tests"),
            started("a2", None, "t2", "Check the tests", false),
            of_agent("t1", told("Find where the lexer is, in src.")),
            of_agent("t1", said("sub-1", "Looking in src.")),
            of_agent(
                "t1",
                Event::ToolUsed(tool("s1", "Grep", "lexer", "lexer", false)),
            ),
            of_agent("t2", told("Run the tests of the lexer.")),
        ],
    );
    let parent = transcript(&mut ui);
    assert_eq!(active(&mut ui), 3);
    // What the agents say is theirs, never the model's.
    assert!(!parent.iter().any(|part| part.contains("Looking in src")));

    // A double click on the agent under the sessions opens its tab, after
    // its conversation's, with the mark of an agent.
    let heading = agents_heading(0);
    ui.click(heading.0, heading.1);
    let row = agent_row(1, 3);
    ui.double_click(row.0, row.1);
    assert_eq!(shown(&mut ui), 1);
    assert_eq!(titles(&mut ui), ["New chat", "Look for the lexer"]);
    assert_eq!(agent_tabs(&mut ui), [false, true]);
    assert_eq!(
        transcript(&mut ui),
        [
            "me: Find where the lexer is, in src.",
            "answer: Looking in src.",
            "tool: Grep lexer [Running]",
        ]
    );
    // The agent is at work: its latest tool is drawn as its card.
    assert_eq!(drawn_tools(&mut ui), ["card: Grep"]);
    // It counts nothing of its own, has no dot of a model at work, and
    // nothing in it is exported.
    assert_eq!(active(&mut ui), 0);
    assert_eq!(all_active(&mut ui), 3);
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.working_dots()),
        [true, false]
    );
    assert!(!ui.assistant(|assistant, _, _| assistant.can_export()));
    ui.screenshot("agent-tab");

    // It is read only: what is typed goes nowhere, and Enter sends
    // nothing.
    ui.type_text("hello");
    ui.key("enter");
    assert_eq!(ui.assistant(|assistant, _, _| assistant.message()), "");
    assert_eq!(transcript(&mut ui).len(), 3);
    assert!(!is_busy(&mut ui));

    // It follows the agent as it goes on.
    hear(
        &mut ui,
        vec![
            of_agent(
                "t1",
                Event::ToolAnswered {
                    id: "s1".to_string(),
                    text: "src/model/syntax.rs".to_string(),
                    failed: false,
                },
            ),
            of_agent("t1", said("sub-2", "It is in `syntax.rs`.")),
        ],
    );
    assert_eq!(shown(&mut ui), 1);
    assert_eq!(
        transcript(&mut ui),
        [
            "me: Find where the lexer is, in src.",
            "answer: Looking in src.",
            "tool: Grep lexer [Done]",
            "answer: It is in `syntax.rs`.",
        ]
    );
    // Words came after the tool: it is a line of names now.
    assert_eq!(drawn_tools(&mut ui), ["line: Grep"]);
    ui.screenshot("agent-tab-more");

    // The conversation that started it is as it was, and counts its
    // agents as before.
    show(&mut ui, 0);
    assert_eq!(transcript(&mut ui), parent);
    assert_eq!(active(&mut ui), 3);
    ui.screenshot("parent");

    // From the menu over the message, the other agent's tab: after the
    // first, the conversation's agents' together.
    let button = place(&mut ui, AGENTS_BUTTON);
    ui.click(button.0, button.1);
    assert!(ui.assistant(|assistant, _, _| assistant.agents_menu_is_open()));
    let row = place(&mut ui, menu_row(2, 3));
    ui.double_click(row.0, row.1);
    assert!(!ui.assistant(|assistant, _, _| assistant.agents_menu_is_open()));
    assert_eq!(shown(&mut ui), 2);
    assert_eq!(
        titles(&mut ui),
        ["New chat", "Look for the lexer", "Check the tests"]
    );
    assert_eq!(transcript(&mut ui), ["me: Run the tests of the lexer."]);
    // A double click on one whose tab is open shows that tab.
    let row = agent_row(1, 3);
    ui.double_click(row.0, row.1);
    assert_eq!(shown(&mut ui), 1);
    assert_eq!(ui.assistant(|assistant, _, _| assistant.count()), 3);

    // Closing the tab of an agent does nothing to it, and it opens again
    // with all that was heard of it.
    ui.assistant(|assistant, _, cx| assistant.close(1, cx));
    ui.draw();
    assert_eq!(titles(&mut ui), ["New chat", "Check the tests"]);
    assert_eq!(all_active(&mut ui), 3);
    let row = agent_row(1, 3);
    ui.double_click(row.0, row.1);
    assert_eq!(shown(&mut ui), 2);
    assert_eq!(
        titles(&mut ui),
        ["New chat", "Check the tests", "Look for the lexer"]
    );
    assert_eq!(transcript(&mut ui).len(), 4);

    // Its agent is done and the turn is over: nothing is at work and
    // nothing listed, but the tab stays, with what the agent did.
    show(&mut ui, 0);
    hear(
        &mut ui,
        vec![
            ended("a1", AgentEnd::Done, 30_000),
            answered("t1"),
            ended("a2", AgentEnd::Done, 20_000),
            answered("t2"),
            said("m1/1", "Both are done."),
            Event::TurnEnded { failure: None },
        ],
    );
    assert!(rows(&mut ui).is_empty());
    assert!(!ticking(&mut ui));
    show(&mut ui, 2);
    assert_eq!(transcript(&mut ui).len(), 4);
    assert_eq!(drawn_tools(&mut ui), ["line: Grep"]);
    ui.screenshot("agent-done");

    // Closing the conversation closes the tabs of its agents, and none
    // of another.
    ui.assistant(|assistant, window, cx| assistant.new_chat(window, cx));
    ui.assistant(|assistant, _, cx| assistant.close(0, cx));
    ui.draw();
    assert_eq!(titles(&mut ui), ["New chat"]);
    assert_eq!(agent_tabs(&mut ui), [false]);
}
