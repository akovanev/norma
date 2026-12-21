//! The setup of the orchestrator: ORCHESTRATION, a row of the list of
//! sessions under MCP SERVERS, opens a sheet over the assistant that
//! lists a default and a fallback model for each kind of work, chosen
//! from a menu of Claude Code's and Ollama's models; how many tasks of
//! each run at once; how much a model of Ollama's is given at once and
//! how many minutes;
//! Reset to defaults. What is chosen is kept in a file
//! and read back; a model no longer there is said so; Escape puts the
//! menu away, then the sheet; another conversation shown puts it away.
//!
//! Its Codex side says whether Codex is there and what it offers, and
//! its models can be chosen for the places of the Norma side.
//!
//! Its Claude Code side lists the subagents defined in files and opens
//! one in the editor, makes a new one, and gives Claude Code Norma's
//! subagents (`--agents`) once turned on.

#[cfg(unix)]
use norma::{
    app::actions::ToggleSessions,
    model::{
        agent::{Event, Provider},
        orchestration::{Pick, Slot, Store, Which, Work},
    },
    ui::assistant::{
        AGENTS_BOTTOM_PADDING, AGENTS_HEADING_HEIGHT, AGENTS_TOGGLE_WIDTH, AT_ONCE_BUTTON_WIDTH,
        AT_ONCE_COUNT_WIDTH, AT_ONCE_HEADING_HEIGHT, AT_ONCE_ROW_HEIGHT, CLAUDE_AGENT_ROW_HEIGHT,
        MENU_ROW_HEIGHT, MINUTES_WIDTH, ORCHESTRATION_COLUMNS_HEIGHT, ORCHESTRATION_ENTRY_HEIGHT,
        ORCHESTRATION_HEAD_HEIGHT, ORCHESTRATION_INTRO_HEIGHT, RESET_ROW_HEIGHT, SIDE_SWITCH_WIDTH,
        SheetSide, WORK_BUTTON_GAP, WORK_BUTTON_WIDTH, WORK_ROW_HEIGHT,
    },
};

#[cfg(unix)]
use crate::{
    assistant::{PANEL_RIGHT, ollama, said},
    codex::CODEX,
    harness::Ui,
};

/// Stands in for Claude Code as it answers `initialize`, with the models
/// the installed 2.1 offered, cut down.
#[cfg(unix)]
pub(crate) const CLAUDE: &str = r#"
while IFS= read -r line; do
  case "$line" in
    *'"initialize"'*) echo '{"type":"control_response","response":{"subtype":"success","request_id":"norma-initialize","response":{"commands":[],"models":[{"value":"default","resolvedModel":"claude-opus-5-5","displayName":"Default (recommended)"},{"value":"opus","resolvedModel":"claude-opus-5-5","displayName":"Opus 5.5"},{"value":"fable","resolvedModel":"claude-fable-5-2","displayName":"Fable 5.2"},{"value":"sonnet","resolvedModel":"claude-sonnet-5-5","displayName":"Sonnet 5.5"},{"value":"haiku","resolvedModel":"claude-haiku-5-5","displayName":"Haiku 5.5"}]}}}' ;;
  esac
done
"#;

/// The window is 560 tall; the sheet starts under the row of tabs.
#[cfg(unix)]
const SHEET_TOP: f32 = 58.;
#[cfg(unix)]
const WINDOW_HEIGHT: f32 = 560.;

#[cfg(unix)]
pub(crate) fn rows(ui: &mut Ui) -> Option<Vec<String>> {
    ui.assistant(|assistant, _, _| assistant.orchestration_rows())
}

#[cfg(unix)]
pub(crate) fn menu(ui: &mut Ui) -> Option<Vec<String>> {
    ui.assistant(|assistant, _, _| assistant.orchestration_menu())
}

#[cfg(unix)]
fn at_once(ui: &mut Ui) -> Option<(u32, u32)> {
    ui.assistant(|assistant, _, _| assistant.orchestration_at_once())
}

/// The middle of the button of `which` model of `work`.
#[cfg(unix)]
pub(crate) fn place(work: Work, which: Which) -> (f32, f32) {
    let row = Work::ALL.iter().position(|it| *it == work).unwrap();
    let y = SHEET_TOP
        + ORCHESTRATION_HEAD_HEIGHT
        + ORCHESTRATION_INTRO_HEIGHT
        + ORCHESTRATION_COLUMNS_HEIGHT
        + WORK_ROW_HEIGHT * (row as f32 + 0.5);
    let fallback = PANEL_RIGHT - 12. - WORK_BUTTON_WIDTH / 2.;
    let x = match which {
        Which::Default => fallback - WORK_BUTTON_WIDTH - WORK_BUTTON_GAP,
        Which::Fallback => fallback,
    };
    (x, y)
}

/// Opens the menu of models of a place, and clicks its row `index`: the
/// menu opens where it was clicked.
#[cfg(unix)]
fn choose(ui: &mut Ui, work: Work, which: Which, index: usize) {
    let (x, y) = place(work, which);
    ui.click(x, y);
    assert!(menu(ui).is_some(), "the menu of {work:?} {which:?}");
    ui.click(
        x + 60.,
        y + 1. + 4. + MENU_ROW_HEIGHT * (index as f32 + 0.5),
    );
}

/// The − or the + of how many tasks of `provider` run at once.
#[cfg(unix)]
fn step(ui: &mut Ui, provider: Provider, more: bool) -> (f32, f32) {
    let row = ui
        .assistant(|assistant, _, _| assistant.orchestration_at_once_rows())
        .iter()
        .position(|it| *it == provider)
        .unwrap();
    let y = SHEET_TOP
        + ORCHESTRATION_HEAD_HEIGHT
        + ORCHESTRATION_INTRO_HEIGHT
        + ORCHESTRATION_COLUMNS_HEIGHT
        + WORK_ROW_HEIGHT * Work::ALL.len() as f32
        + AT_ONCE_HEADING_HEIGHT
        + AT_ONCE_ROW_HEIGHT * (row as f32 + 0.5);
    let plus = PANEL_RIGHT - 12. - AT_ONCE_BUTTON_WIDTH / 2.;
    let x = if more {
        plus
    } else {
        plus - AT_ONCE_BUTTON_WIDTH / 2. - AT_ONCE_COUNT_WIDTH - AT_ONCE_BUTTON_WIDTH / 2.
    };
    (x, y)
}

/// Where the sheet's rows end once it is scrolled to its end: in a
/// window this short its last rows are out of view until then.
#[cfg(unix)]
const SHEET_BOTTOM: f32 = WINDOW_HEIGHT - 8.;

/// Scrolls the sheet to its end.
#[cfg(unix)]
fn scroll_to_end(ui: &mut Ui) {
    ui.scroll(PANEL_RIGHT - 300., 300., 0., -600.);
}

/// The − or the + of the minutes a model of Ollama's is given, in the
/// row over Reset to defaults, the sheet scrolled to its end.
#[cfg(unix)]
fn minutes_step(more: bool) -> (f32, f32) {
    let plus = PANEL_RIGHT - 12. - AT_ONCE_BUTTON_WIDTH / 2.;
    let x = if more {
        plus
    } else {
        plus - AT_ONCE_BUTTON_WIDTH - MINUTES_WIDTH
    };
    (x, SHEET_BOTTOM - RESET_ROW_HEIGHT - AT_ONCE_ROW_HEIGHT / 2.)
}

#[cfg(unix)]
fn minutes(ui: &mut Ui) -> Option<u32> {
    ui.assistant(|assistant, _, _| assistant.orchestration_minutes())
}

/// The − or the + of what a model of Ollama's is given at once: the row
/// of CONTEXT, over the heading and the row of TIME LIMIT, the sheet
/// scrolled to its end.
#[cfg(unix)]
fn context_step(more: bool) -> (f32, f32) {
    let (x, y) = minutes_step(more);
    (x, y - AT_ONCE_ROW_HEIGHT - AT_ONCE_HEADING_HEIGHT)
}

#[cfg(unix)]
fn context(ui: &mut Ui) -> Option<Option<u32>> {
    ui.assistant(|assistant, _, _| assistant.orchestration_context())
}

/// Reset to defaults, the last thing of the sheet scrolled to its end.
#[cfg(unix)]
fn reset() -> (f32, f32) {
    (PANEL_RIGHT - 300., SHEET_BOTTOM - 16.)
}

#[cfg(unix)]
pub fn set_up() {
    let mut ui = Ui::new("orchestration");
    let root = ui.project();
    let server = ollama();
    ui.assistant(|assistant, _, _| {
        assistant.set_claude_program("/bin/sh", &["-c", CLAUDE]);
        assistant.set_ollama_host(&server);
    });
    ui.open_folders(&[&root]);
    ui.toggle_assistant();

    // What was kept: a model of Ollama's that is no longer there does the
    // simple tasks.
    let folder =
        std::env::temp_dir().join(format!("norma-ui-orchestration-{}", std::process::id()));
    std::fs::remove_dir_all(&folder).ok();
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("orchestration.json");
    std::fs::write(
        &file,
        r#"{"work":{"simple":{"default":{"provider":"ollama","id":"gone:1b","name":"gone"}}}}"#,
    )
    .unwrap();
    let kept = file.clone();
    ui.assistant(move |assistant, _, cx| assistant.use_orchestration(Some(kept), cx));
    ui.wait_until("what was kept read", |ui| {
        ui.assistant(|assistant, _, _| assistant.orchestration_loaded())
    });

    // The row under MCP SERVERS, at the bottom of the list of sessions,
    // over the line and Agents, opens the sheet.
    ui.action(ToggleSessions);
    ui.screenshot("the-row");
    ui.click(
        60.,
        WINDOW_HEIGHT
            - AGENTS_BOTTOM_PADDING
            - AGENTS_HEADING_HEIGHT
            - 9.
            - ORCHESTRATION_ENTRY_HEIGHT / 2.,
    );
    ui.action(ToggleSessions);
    assert!(rows(&mut ui).is_some(), "the sheet is open");
    ui.wait_until("the models", |ui| {
        ui.assistant(|assistant, _, _| assistant.models_are_settled())
    });
    assert_eq!(
        rows(&mut ui).unwrap(),
        [
            "Planner · Opus 5.5 · Sonnet 5.5",
            "Simple tasks · gone (not there) · Haiku 5.5",
            "Looking only · Haiku 5.5 · Sonnet 5.5",
            "Medium tasks · Sonnet 5.5 · Opus 5.5",
            "Hard tasks · Opus 5.5 · none",
            "Integrator · Opus 5.5 · Sonnet 5.5",
            "Review · Opus 5.5 · Sonnet 5.5",
        ]
    );
    assert_eq!(at_once(&mut ui), Some((3, 1)));
    ui.screenshot("sheet");

    // The menu of a default: Norma's own choice, then each provider's
    // models. A local model is chosen for the simple tasks.
    let (x, y) = place(Work::Simple, Which::Default);
    ui.click(x, y);
    assert_eq!(
        menu(&mut ui).unwrap(),
        [
            "Norma's choice · llama3.2:3b",
            "Claude Code",
            "Default (recommended)",
            "Opus 5.5",
            "Fable 5.2",
            "Sonnet 5.5",
            "Haiku 5.5",
            "Ollama",
            "llama3.2:3b",
            "qwen",
        ]
    );
    ui.screenshot("menu");
    // A heading is not chosen, and leaves the menu open.
    ui.click(x + 60., y + 1. + 4. + MENU_ROW_HEIGHT * 1.5);
    assert!(menu(&mut ui).is_some());
    ui.click(x + 60., y + 1. + 4. + MENU_ROW_HEIGHT * 9.5);
    assert_eq!(menu(&mut ui), None);
    assert_eq!(rows(&mut ui).unwrap()[1], "Simple tasks · qwen · Haiku 5.5");

    // A fallback can be none.
    choose(&mut ui, Work::Planner, Which::Fallback, 1);
    assert_eq!(rows(&mut ui).unwrap()[0], "Planner · Opus 5.5 · none");
    // And any model of either provider can go in any place, Fable too.
    choose(&mut ui, Work::Look, Which::Default, 4);
    assert_eq!(
        rows(&mut ui).unwrap()[2],
        "Looking only · Fable 5.2 · Sonnet 5.5"
    );

    // Escape puts the menu away first, then the sheet.
    let (x, y) = place(Work::Look, Which::Fallback);
    ui.click(x, y);
    assert!(menu(&mut ui).is_some());
    ui.key("escape");
    assert_eq!(menu(&mut ui), None);
    assert!(rows(&mut ui).is_some());
    // So does a press on the sheet, which chooses nothing.
    ui.click(x, y);
    assert!(menu(&mut ui).is_some());
    ui.click(
        PANEL_RIGHT - 300.,
        SHEET_TOP + ORCHESTRATION_HEAD_HEIGHT / 2.,
    );
    assert_eq!(menu(&mut ui), None);
    assert_eq!(
        rows(&mut ui).unwrap()[2],
        "Looking only · Fable 5.2 · Sonnet 5.5"
    );

    // How many run at once, from one to eight: Ollama's − does nothing
    // at one.
    let (x, y) = step(&mut ui, Provider::Claude, true);
    ui.click(x, y);
    assert_eq!(at_once(&mut ui), Some((4, 1)));
    let (x, y) = step(&mut ui, Provider::Ollama, false);
    ui.click(x, y);
    assert_eq!(at_once(&mut ui), Some((4, 1)));
    let (x, y) = step(&mut ui, Provider::Ollama, true);
    ui.click(x, y);
    assert_eq!(at_once(&mut ui), Some((4, 2)));
    ui.screenshot("chosen");

    // How long a model of Ollama's is given for a task: 20 minutes as
    // Norma starts it, five at a time, never under five.
    assert_eq!(minutes(&mut ui), Some(20));
    scroll_to_end(&mut ui);
    let (x, y) = minutes_step(true);
    ui.click(x, y);
    assert_eq!(minutes(&mut ui), Some(25));
    let (x, y) = minutes_step(false);
    for _ in 0..6 {
        ui.click(x, y);
    }
    assert_eq!(minutes(&mut ui), Some(5));
    let (x, y) = minutes_step(true);
    ui.click(x, y);
    assert_eq!(minutes(&mut ui), Some(10));
    ui.screenshot("minutes");

    // How much a model of Ollama's is given at once: as Ollama has it
    // as Norma starts it, then 8k, 16k… a size at a time, and back; a −
    // on "auto" does nothing.
    assert_eq!(context(&mut ui), Some(None));
    let (x, y) = context_step(false);
    ui.click(x, y);
    assert_eq!(context(&mut ui), Some(None));
    let (x, y) = context_step(true);
    for _ in 0..4 {
        ui.click(x, y);
    }
    assert_eq!(context(&mut ui), Some(Some(64)));
    for _ in 0..2 {
        ui.click(x, y);
    }
    assert_eq!(context(&mut ui), Some(Some(256)));
    // Up to a million (1024k), and no further.
    for _ in 0..3 {
        ui.click(x, y);
    }
    assert_eq!(context(&mut ui), Some(Some(1024)));
    ui.screenshot("context-most");
    let (x, y) = context_step(false);
    ui.click(x, y);
    assert_eq!(context(&mut ui), Some(Some(512)));
    // The minutes are where they were.
    assert_eq!(minutes(&mut ui), Some(10));
    ui.screenshot("context");

    // It is kept as it is chosen, and read back as it was.
    let store = Store::new(file.clone());
    let setup = ui.assistant(|assistant, _, _| assistant.orchestration_setup());
    ui.wait_until("the setup kept", |_| store.load() == setup);
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.orchestration_failure()),
        None
    );

    // Reset to defaults puts back what Norma starts with, which follows
    // what is offered: Ollama's first model (by name) for the simple
    // tasks.
    let (x, y) = reset();
    ui.click(x, y);
    assert_eq!(
        rows(&mut ui).unwrap(),
        [
            "Planner · Opus 5.5 · Sonnet 5.5",
            "Simple tasks · llama3.2:3b · Haiku 5.5",
            "Looking only · Haiku 5.5 · Sonnet 5.5",
            "Medium tasks · Sonnet 5.5 · Opus 5.5",
            "Hard tasks · Opus 5.5 · none",
            "Integrator · Opus 5.5 · Sonnet 5.5",
            "Review · Opus 5.5 · Sonnet 5.5",
        ]
    );
    assert_eq!(at_once(&mut ui), Some((3, 1)));
    assert_eq!(minutes(&mut ui), Some(20));
    assert_eq!(context(&mut ui), Some(None));
    ui.wait_until("the reset kept", |_| store.load().is_as_started());

    // Escape puts the sheet away and gives the keyboard to the message.
    assert!(ui.assistant(|assistant, window, _| assistant.orchestration_focused(window)));
    ui.key("escape");
    assert_eq!(rows(&mut ui), None);
    assert!(ui.assistant(|assistant, window, _| assistant.has_keyboard(window)));

    // Another conversation shown puts it away too; the setup stays. (A
    // new chat over one in which nothing was said is the same one.)
    ui.assistant(|assistant, _, cx| {
        assistant.hear(
            vec![said("o-1", "Hello."), Event::TurnEnded { failure: None }],
            cx,
        );
    });
    ui.assistant(|assistant, _, cx| assistant.open_orchestration(cx));
    assert!(rows(&mut ui).is_some());
    ui.assistant(|assistant, window, cx| assistant.new_chat(window, cx));
    assert_eq!(rows(&mut ui), None);
    assert!(
        ui.assistant(|assistant, _, _| assistant.orchestration_setup())
            .is_as_started()
    );
    std::fs::remove_dir_all(&folder).ok();
}

/// The middle of the button of `side` in the switch of the sheet's head,
/// left of its ×.
#[cfg(unix)]
fn side_button(side: SheetSide) -> (f32, f32) {
    let codex = PANEL_RIGHT - 12. - 24. - 8. - SIDE_SWITCH_WIDTH / 2.;
    let x = match side {
        SheetSide::Norma => codex - 2. * SIDE_SWITCH_WIDTH,
        SheetSide::Claude => codex - SIDE_SWITCH_WIDTH,
        SheetSide::Codex => codex,
    };
    (x, SHEET_TOP + ORCHESTRATION_HEAD_HEIGHT / 2.)
}

/// Where the Claude Code side's rows start: under the heading NORMA'S
/// SUBAGENTS and the row of its On and Off.
#[cfg(unix)]
const CLAUDE_ROWS_TOP: f32 = SHEET_TOP
    + ORCHESTRATION_HEAD_HEIGHT
    + ORCHESTRATION_INTRO_HEIGHT
    + AT_ONCE_HEADING_HEIGHT
    + AT_ONCE_ROW_HEIGHT;

/// The Claude Code side of the sheet: Norma's subagents on the models of
/// the Norma side, turned on and given to Claude Code as it is started;
/// the subagents of the folder and the user's, one opened by a click; a
/// new one made from a template.
#[cfg(unix)]
pub fn claude_side() {
    let mut ui = Ui::new("orchestration-claude");
    let root = ui.project();
    // A subagent of the folder's and one of the user's.
    let agents = root.join(".claude/agents");
    std::fs::create_dir_all(&agents).unwrap();
    std::fs::write(
        agents.join("reviewer.md"),
        "---\nname: reviewer\ndescription: Reviews a diff.\nmodel: sonnet\ntools: Read, Grep\n---\nReview.\n",
    )
    .unwrap();
    let folder =
        std::env::temp_dir().join(format!("norma-ui-claude-agents-{}", std::process::id()));
    std::fs::remove_dir_all(&folder).ok();
    let user = folder.join("user-agents");
    std::fs::create_dir_all(&user).unwrap();
    std::fs::write(user.join("mine.md"), "---\ndescription: Mine.\n---\n").unwrap();
    // Claude Code stands in, writing down what it was started with.
    let arguments = folder.join("arguments");
    let script = format!(
        "printf '%s\\n' \"$@\" '--' >> '{}'\n{CLAUDE}",
        arguments.display()
    );
    let server = ollama();
    ui.assistant(|assistant, _, _| {
        assistant.set_claude_program("/bin/sh", &["-c", &script, "claude"]);
        assistant.set_ollama_host(&server);
        assistant.use_claude_agents(Some(user.clone()));
    });
    ui.open_folders(&[&root]);
    ui.toggle_assistant();

    ui.assistant(|assistant, _, cx| assistant.open_orchestration(cx));
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.orchestration_side()),
        Some(SheetSide::Norma)
    );
    ui.wait_until("the models", |ui| {
        ui.assistant(|assistant, _, _| assistant.models_are_settled())
    });
    let (x, y) = side_button(SheetSide::Claude);
    ui.click(x, y);
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.orchestration_side()),
        Some(SheetSide::Claude)
    );
    assert_eq!(rows(&mut ui), None, "the Norma side is not shown");
    let listed = |ui: &mut Ui| ui.assistant(|assistant, _, _| assistant.claude_agent_rows());
    ui.wait_until("the subagents read", |ui| listed(ui).is_some());
    assert_eq!(
        listed(&mut ui).unwrap(),
        [
            "reviewer · sonnet · Read, Grep · folder",
            "mine · inherit · all tools · user"
        ]
    );
    // Norma's are off and inherit the chat model by default.
    let norma = |ui: &mut Ui| {
        ui.assistant(|assistant, _, _| assistant.norma_agent_rows())
            .unwrap()
    };
    assert_eq!(
        norma(&mut ui),
        [
            "norma-simple · Inherit chat model",
            "norma-look · Inherit chat model",
            "norma-medium · Inherit chat model",
            "norma-hard · Inherit chat model",
            "norma-review · Inherit chat model",
        ]
    );
    let on = |ui: &mut Ui| {
        ui.assistant(|assistant, _, _| assistant.orchestration_setup())
            .claude_agents()
    };
    assert!(!on(&mut ui));
    ui.screenshot("claude-side");

    // The model of a subagent is chosen on its row, from Claude Code's
    // models, the chat model, or not given at all.
    let agent_button = |row: usize| {
        (
            PANEL_RIGHT - 12. - WORK_BUTTON_WIDTH / 2.,
            CLAUDE_ROWS_TOP + CLAUDE_AGENT_ROW_HEIGHT * (row as f32 + 0.5),
        )
    };
    let (x, y) = agent_button(0);
    ui.click(x, y);
    assert_eq!(
        menu(&mut ui).unwrap(),
        [
            "Inherit chat model",
            "Not given",
            "Claude Code",
            "Default (recommended)",
            "Opus 5.5",
            "Fable 5.2",
            "Sonnet 5.5",
            "Haiku 5.5",
        ]
    );
    ui.screenshot("claude-agent-menu");
    ui.click(x + 60., y + 1. + 4. + MENU_ROW_HEIGHT * 6.5);
    assert_eq!(menu(&mut ui), None);
    let (x, y) = agent_button(3);
    ui.click(x, y);
    ui.click(x + 60., y + 1. + 4. + MENU_ROW_HEIGHT * 1.5);
    assert_eq!(
        norma(&mut ui),
        [
            "norma-simple · Sonnet 5.5",
            "norma-look · Inherit chat model",
            "norma-medium · Inherit chat model",
            "norma-hard · Not given",
            "norma-review · Inherit chat model",
        ]
    );
    // The menu can restore inheritance after an explicit model choice.
    let (x, y) = agent_button(0);
    ui.click(x, y);
    ui.click(x + 60., y + 1. + 4. + MENU_ROW_HEIGHT * 0.5);
    assert_eq!(norma(&mut ui)[0], "norma-simple · Inherit chat model");
    ui.click(x, y);
    ui.click(x + 60., y + 1. + 4. + MENU_ROW_HEIGHT * 6.5);
    // The Norma side is as it was.
    let setup = ui.assistant(|assistant, _, _| assistant.orchestration_setup());
    assert_eq!(*setup.slot(Work::Hard, Which::Default), Slot::Start);

    // A click on the folder's subagent opens its file.
    ui.click(
        PANEL_RIGHT - 200.,
        CLAUDE_ROWS_TOP
            + CLAUDE_AGENT_ROW_HEIGHT * 5.
            + AT_ONCE_HEADING_HEIGHT
            + CLAUDE_AGENT_ROW_HEIGHT / 2.,
    );
    let shown = |ui: &mut Ui| ui.editor(|editor, _, _| editor.file().map(|file| file.path.clone()));
    ui.wait_until("the subagent's file shown", |ui| {
        shown(ui) == Some(agents.join("reviewer.md"))
    });

    // New agent, at the right of the heading THIS FOLDER, makes one from
    // a template, opens it and lists it.
    ui.click(
        PANEL_RIGHT - 12. - 20.,
        CLAUDE_ROWS_TOP + CLAUDE_AGENT_ROW_HEIGHT * 5. + AT_ONCE_HEADING_HEIGHT - 12.,
    );
    ui.wait_until("the new subagent shown", |ui| {
        shown(ui) == Some(agents.join("new-agent.md"))
    });
    ui.wait_until("the new subagent listed", |ui| {
        listed(ui).is_some_and(|rows| rows.len() == 3)
    });
    assert_eq!(
        listed(&mut ui).unwrap()[0],
        "new-agent · sonnet · Read, Grep, Glob · folder"
    );
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.claude_agents_failure()),
        None
    );

    // Under the mouse a row has a × that deletes its file, as the tree's
    // Delete does (asked first, in the system's dialog, which the test
    // can't answer, so what it calls is called): the file goes, its tab
    // closes and the list is read again.
    ui.mouse_move_free(
        PANEL_RIGHT - 200.,
        CLAUDE_ROWS_TOP
            + CLAUDE_AGENT_ROW_HEIGHT * 5.
            + AT_ONCE_HEADING_HEIGHT
            + CLAUDE_AGENT_ROW_HEIGHT / 2.,
    );
    ui.screenshot("claude-agent-delete");
    let made = agents.join("new-agent.md");
    ui.workspace(|workspace, window, cx| workspace.delete_agent(made.clone(), window, cx));
    ui.wait_until("the deleted subagent gone from the list", |ui| {
        listed(ui).is_some_and(|rows| rows.len() == 2)
    });
    assert!(!made.exists());
    assert_ne!(shown(&mut ui), Some(made));
    assert_eq!(
        listed(&mut ui).unwrap()[0],
        "reviewer · sonnet · Read, Grep · folder"
    );

    // On, kept with the setup.
    ui.click(
        PANEL_RIGHT - 12. - AGENTS_TOGGLE_WIDTH / 2.,
        CLAUDE_ROWS_TOP - AT_ONCE_ROW_HEIGHT / 2.,
    );
    assert!(on(&mut ui));
    ui.screenshot("claude-side-on");

    // How it works opens under the intro, by the link in it, and shuts.
    let how = (
        24. + 380.,
        SHEET_TOP + ORCHESTRATION_HEAD_HEIGHT + ORCHESTRATION_INTRO_HEIGHT / 2.,
    );
    ui.click(how.0, how.1);
    ui.screenshot("claude-side-how");
    ui.click(how.0, how.1);

    // Back to the Norma side, as it was.
    let (x, y) = side_button(SheetSide::Norma);
    ui.click(x, y);
    assert_eq!(rows(&mut ui).unwrap()[0], "Planner · Opus 5.5 · Sonnet 5.5");
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.norma_agent_rows()),
        None
    );

    // A conversation of Claude Code's started now is given them.
    ui.key("escape");
    assert_eq!(rows(&mut ui), None);
    ui.assistant(|assistant, window, cx| assistant.focus_message(window, cx));
    ui.type_text("Hello");
    ui.key("enter");
    let given = |ui: &mut Ui| {
        let _ = ui;
        let written = std::fs::read_to_string(&arguments).unwrap_or_default();
        let lines: Vec<_> = written.lines().map(str::to_string).collect();
        lines
            .iter()
            .position(|line| line == "--agents")
            .map(|at| lines[at + 1].clone())
    };
    ui.wait_until("Claude Code started with Norma's subagents", |ui| {
        given(ui).is_some()
    });
    // Each agent's own object, as written.
    let json = given(&mut ui).unwrap();
    let agent = |name: &str| {
        let start = json.find(&format!("\"{name}\":{{")).unwrap();
        let end = start + json[start..].find('}').unwrap();
        json[start..end].to_string()
    };
    assert!(
        agent("norma-simple").contains(r#""model":"sonnet""#),
        "{json}"
    );
    assert!(!json.contains("norma-hard"), "{json}");
    assert!(
        agent("norma-review").contains(r#""model":"inherit""#),
        "{json}"
    );
    assert!(
        agent("norma-look").contains(r#""tools":["Read","Grep","Glob"]"#),
        "{json}"
    );
    std::fs::remove_dir_all(&folder).ok();
}

/// Codex's models are offered to the places of the Norma side where
/// Codex may be asked, one can be chosen and is not marked as gone, its
/// own side says what it offers, and how many of its tasks run at once
/// is a row of the Norma side.
#[cfg(unix)]
pub fn codex_side() {
    let mut ui = Ui::new("orchestration-codex");
    let root = ui.project();
    let server = ollama();
    ui.assistant(|assistant, _, _| {
        assistant.set_claude_program("/bin/sh", &["-c", CLAUDE]);
        assistant.set_ollama_host(&server);
    });
    ui.open_folders(&[&root]);
    ui.toggle_assistant();

    // Where Codex may not be asked, the menu of a place has no Codex.
    ui.assistant(|assistant, _, cx| assistant.open_orchestration(cx));
    ui.wait_until("the models", |ui| {
        ui.assistant(|assistant, _, _| assistant.models_are_settled())
    });
    let (x, y) = place(Work::Medium, Which::Fallback);
    ui.click(x, y);
    assert!(!menu(&mut ui).unwrap().contains(&"Codex".to_string()));
    ui.click(x, y);
    let (x, y) = side_button(SheetSide::Codex);
    ui.click(x, y);
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.codex_status()),
        Some("Not looked at.".to_string())
    );

    // Where it may, its models come between Claude Code's and Ollama's,
    // the providers in the order of their names.
    ui.assistant(|assistant, _, _| assistant.set_codex_program("/bin/sh", &["-c", CODEX]));
    let (x, y) = side_button(SheetSide::Norma);
    ui.click(x, y);
    ui.assistant(|assistant, _, cx| assistant.open_orchestration(cx));
    ui.wait_until("the models", |ui| {
        ui.assistant(|assistant, _, _| assistant.models_are_settled())
    });
    let (x, y) = place(Work::Medium, Which::Fallback);
    ui.click(x, y);
    let rows = menu(&mut ui).unwrap();
    let codex = rows.iter().position(|row| row == "Codex").unwrap();
    assert_eq!(
        rows[codex..],
        [
            "Codex",
            "GPT-6-Luna",
            "GPT-5.6-Luna",
            "Ollama",
            "llama3.2:3b",
            "qwen"
        ],
        "{rows:?}"
    );
    assert!(rows[..codex].contains(&"Claude Code".to_string()));
    ui.click(x, y);

    // One is chosen for a place, and is there.
    let luna = Pick {
        provider: Provider::Codex,
        id: "gpt-6-luna".to_string(),
        name: "GPT-6-Luna".to_string(),
        effort: None,
    };
    let chosen = luna.clone();
    ui.assistant(move |assistant, _, cx| {
        assistant.choose_for(Work::Medium, Which::Fallback, Slot::Model(chosen), cx);
    });
    let medium = rows_of(&mut ui, Work::Medium);
    assert!(medium.ends_with("GPT-6-Luna"), "{medium}");
    // One it no longer offers is said so.
    let gone = Pick {
        provider: Provider::Codex,
        id: "gone".to_string(),
        name: "Gone".to_string(),
        effort: None,
    };
    ui.assistant(move |assistant, _, cx| {
        assistant.choose_for(Work::Hard, Which::Fallback, Slot::Model(gone), cx);
    });
    let hard = rows_of(&mut ui, Work::Hard);
    assert!(hard.ends_with("Gone (not there)"), "{hard}");

    // Its own side.
    let (x, y) = side_button(SheetSide::Codex);
    ui.click(x, y);
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.orchestration_side()),
        Some(SheetSide::Codex)
    );
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.codex_status()),
        Some("Installed · 2 models".to_string())
    );
    let top = CLAUDE_ROWS_TOP + AT_ONCE_HEADING_HEIGHT + AT_ONCE_ROW_HEIGHT;
    ui.click(
        PANEL_RIGHT - 12. - AGENTS_TOGGLE_WIDTH / 2.,
        top - AT_ONCE_ROW_HEIGHT / 2.,
    );
    let x = PANEL_RIGHT - 12. - WORK_BUTTON_WIDTH / 2.;
    let y = top + CLAUDE_AGENT_ROW_HEIGHT / 2.;
    ui.click(x, y);
    assert_eq!(
        menu(&mut ui).unwrap(),
        [
            "Inherit chat model",
            "Not given",
            "Codex",
            "GPT-6-Luna",
            "GPT-5.6-Luna"
        ]
    );
    ui.click(x + 60., y + 1. + 4. + MENU_ROW_HEIGHT * 3.5);
    // It lists levels of effort: the menu stays, on them.
    assert_eq!(
        menu(&mut ui).unwrap(),
        [
            "GPT-6-Luna · effort",
            "Default effort",
            "low",
            "medium",
            "high"
        ]
    );
    ui.click(x + 60., y + 1. + 4. + MENU_ROW_HEIGHT * 1.5);
    assert_eq!(menu(&mut ui), None);
    let setup = ui.assistant(|assistant, _, _| assistant.orchestration_setup());
    assert!(setup.codex_agents());
    assert_eq!(
        setup.codex_agent_slot(Work::Simple),
        &Slot::Model(luna.clone())
    );
    assert_eq!(setup.agent_slot(Work::Simple), &Slot::Start);
    ui.screenshot("codex-side");
    // Its side has no count of tasks at once: that is on the Norma side,
    // a row under RUNNING AT ONCE, between Claude Code's and Ollama's.
    let (x, y) = side_button(SheetSide::Norma);
    ui.click(x, y);
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.orchestration_at_once_rows()),
        [Provider::Claude, Provider::Codex, Provider::Ollama]
    );
    let (plus, y) = step(&mut ui, Provider::Codex, true);
    let count = |ui: &mut Ui| {
        ui.assistant(|assistant, _, _| assistant.orchestration_setup())
            .at_once(Provider::Codex)
    };
    assert_eq!(count(&mut ui), 1);
    ui.click(plus, y);
    assert_eq!(count(&mut ui), 2);
    // The choice is the setup's, as the others are.
    let setup = ui.assistant(|assistant, _, _| assistant.orchestration_setup());
    assert_eq!(
        setup.slot(Work::Medium, Which::Fallback),
        &Slot::Model(luna)
    );
}

/// The row of `work` as the Norma side says it.
#[cfg(unix)]
fn rows_of(ui: &mut Ui, work: Work) -> String {
    let (x, y) = side_button(SheetSide::Norma);
    ui.click(x, y);
    let index = Work::ALL.iter().position(|it| *it == work).unwrap();
    rows(ui).unwrap().remove(index)
}

/// Stands in for Claude Code with models that list levels of effort:
/// Opus all of them and one Claude Code does not take for a subagent
/// (`ultra`), Sonnet none.
#[cfg(unix)]
const CLAUDE_EFFORTS: &str = r#"
while IFS= read -r line; do
  case "$line" in
    *'"initialize"'*) echo '{"type":"control_response","response":{"subtype":"success","request_id":"norma-initialize","response":{"commands":[],"models":[{"value":"default","resolvedModel":"claude-opus-5-5","displayName":"Default (recommended)"},{"value":"opus","resolvedModel":"claude-opus-5-5","displayName":"Opus 5.5","supportedEffortLevels":["low","medium","high","xhigh","max","ultra"]},{"value":"sonnet","resolvedModel":"claude-sonnet-5-5","displayName":"Sonnet 5.5"},{"value":"haiku","resolvedModel":"claude-haiku-5-5","displayName":"Haiku 5.5"}]}}}' ;;
  esac
done
"#;

/// A model that lists levels of effort is chosen for a place in two
/// steps: the model, then how hard it is to think (or as Claude Code has
/// it), which its button says; Escape on the second step changes
/// nothing. A subagent of Claude Code's is offered only the levels
/// Claude Code takes for one.
#[cfg(unix)]
pub fn efforts() {
    let mut ui = Ui::new("orchestration-efforts");
    let root = ui.project();
    let server = ollama();
    ui.assistant(|assistant, _, _| {
        assistant.set_claude_program("/bin/sh", &["-c", CLAUDE_EFFORTS]);
        assistant.set_ollama_host(&server);
    });
    ui.open_folders(&[&root]);
    ui.toggle_assistant();
    ui.assistant(|assistant, _, cx| assistant.open_orchestration(cx));
    ui.wait_until("the models", |ui| {
        ui.assistant(|assistant, _, _| assistant.models_are_settled())
    });

    // Opus for the looks: its levels follow, all it lists.
    let (x, y) = place(Work::Look, Which::Default);
    ui.click(x, y);
    assert_eq!(
        menu(&mut ui).unwrap()[..6],
        [
            "Norma's choice · Haiku 5.5",
            "Claude Code",
            "Default (recommended)",
            "Opus 5.5",
            "Sonnet 5.5",
            "Haiku 5.5"
        ]
    );
    let row = |index: usize| {
        (
            x + 60.,
            y + 1. + 4. + MENU_ROW_HEIGHT * (index as f32 + 0.5),
        )
    };
    let (rx, ry) = row(3);
    ui.click(rx, ry);
    assert_eq!(
        menu(&mut ui).unwrap(),
        [
            "Opus 5.5 · effort",
            "Default effort",
            "low",
            "medium",
            "high",
            "xhigh",
            "max",
            "ultra"
        ]
    );
    ui.screenshot("effort-step");
    let (rx, ry) = row(4);
    ui.click(rx, ry);
    assert_eq!(menu(&mut ui), None);
    assert_eq!(
        rows(&mut ui).unwrap()[2],
        "Looking only · Opus 5.5 · high · Sonnet 5.5"
    );
    let high = Pick {
        provider: Provider::Claude,
        id: "opus".to_string(),
        name: "Opus 5.5".to_string(),
        effort: Some("high".to_string()),
    };
    let setup = ui.assistant(|assistant, _, _| assistant.orchestration_setup());
    assert_eq!(
        setup.slot(Work::Look, Which::Default),
        &Slot::Model(high.clone())
    );
    ui.screenshot("effort-chosen");

    // Escape on the second step puts the menu away and changes nothing.
    ui.click(x, y);
    let (rx, ry) = row(3);
    ui.click(rx, ry);
    assert!(menu(&mut ui).unwrap()[0].ends_with("· effort"));
    ui.key("escape");
    assert_eq!(menu(&mut ui), None);
    assert!(rows(&mut ui).is_some(), "the sheet stays");
    let setup = ui.assistant(|assistant, _, _| assistant.orchestration_setup());
    assert_eq!(
        setup.slot(Work::Look, Which::Default),
        &Slot::Model(high.clone())
    );
    // A model that lists none is chosen at once, as before.
    ui.click(x, y);
    let (rx, ry) = row(4);
    ui.click(rx, ry);
    assert_eq!(menu(&mut ui), None);
    assert_eq!(
        rows(&mut ui).unwrap()[2],
        "Looking only · Sonnet 5.5 · Sonnet 5.5"
    );

    // A subagent of Claude Code's is offered only the levels Claude
    // Code takes in `--agents`.
    let (sx, sy) = side_button(SheetSide::Claude);
    ui.click(sx, sy);
    let (x, y) = (
        PANEL_RIGHT - 12. - WORK_BUTTON_WIDTH / 2.,
        CLAUDE_ROWS_TOP + CLAUDE_AGENT_ROW_HEIGHT / 2.,
    );
    ui.click(x, y);
    assert_eq!(menu(&mut ui).unwrap()[4], "Opus 5.5");
    ui.click(x + 60., y + 1. + 4. + MENU_ROW_HEIGHT * 4.5);
    assert_eq!(
        menu(&mut ui).unwrap(),
        [
            "Opus 5.5 · effort",
            "Default effort",
            "low",
            "medium",
            "high",
            "xhigh",
            "max"
        ]
    );
    ui.screenshot("agent-effort-step");
    ui.click(x + 60., y + 1. + 4. + MENU_ROW_HEIGHT * 6.5);
    assert_eq!(menu(&mut ui), None);
    let agents = ui
        .assistant(|assistant, _, _| assistant.norma_agent_rows())
        .unwrap();
    assert_eq!(agents[0], "norma-simple · Opus 5.5 · max");
    let setup = ui.assistant(|assistant, _, _| assistant.orchestration_setup());
    assert_eq!(
        setup.agent_slot(Work::Simple),
        &Slot::Model(Pick {
            effort: Some("max".to_string()),
            ..high
        })
    );
    ui.screenshot("agent-effort-chosen");
}
