//! The setup of the orchestrator: ORCHESTRATION, a row of the list of
//! sessions under MCP SERVERS, opens a sheet over the assistant that
//! lists a default and a fallback model for each kind of work, chosen
//! from a menu of Claude Code's and Ollama's models; how many tasks of
//! each run at once; how much a model of Ollama's is given at once and
//! how many minutes;
//! Reset to defaults. What is chosen is kept in a file
//! and read back; a model no longer there is said so; Escape puts the
//! menu away, then the sheet; another conversation shown puts it away.

#[cfg(unix)]
use norma::{
    app::actions::ToggleSessions,
    model::{
        agent::{Event, Provider},
        orchestration::{Store, Which, Work},
    },
    ui::assistant::{
        AGENTS_BOTTOM_PADDING, AGENTS_HEADING_HEIGHT, AT_ONCE_BUTTON_WIDTH, AT_ONCE_COUNT_WIDTH,
        AT_ONCE_HEADING_HEIGHT, AT_ONCE_ROW_HEIGHT, MENU_ROW_HEIGHT, MINUTES_WIDTH,
        ORCHESTRATION_COLUMNS_HEIGHT, ORCHESTRATION_ENTRY_HEIGHT, ORCHESTRATION_HEAD_HEIGHT,
        ORCHESTRATION_INTRO_HEIGHT, RESET_ROW_HEIGHT, WORK_BUTTON_GAP, WORK_BUTTON_WIDTH,
        WORK_ROW_HEIGHT,
    },
};

#[cfg(unix)]
use crate::{
    assistant::{PANEL_RIGHT, ollama, said},
    harness::Ui,
};

/// Stands in for Claude Code as it answers `initialize`, with the models
/// the installed 2.1 offered, cut down.
#[cfg(unix)]
const CLAUDE: &str = r#"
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
fn rows(ui: &mut Ui) -> Option<Vec<String>> {
    ui.assistant(|assistant, _, _| assistant.orchestration_rows())
}

#[cfg(unix)]
fn menu(ui: &mut Ui) -> Option<Vec<String>> {
    ui.assistant(|assistant, _, _| assistant.orchestration_menu())
}

#[cfg(unix)]
fn at_once(ui: &mut Ui) -> Option<(u32, u32)> {
    ui.assistant(|assistant, _, _| assistant.orchestration_at_once())
}

/// The middle of the button of `which` model of `work`.
#[cfg(unix)]
fn place(work: Work, which: Which) -> (f32, f32) {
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
fn step(provider: Provider, more: bool) -> (f32, f32) {
    let row = Provider::ALL.iter().position(|it| *it == provider).unwrap();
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
    let (x, y) = step(Provider::Claude, true);
    ui.click(x, y);
    assert_eq!(at_once(&mut ui), Some((4, 1)));
    let (x, y) = step(Provider::Ollama, false);
    ui.click(x, y);
    assert_eq!(at_once(&mut ui), Some((4, 1)));
    let (x, y) = step(Provider::Ollama, true);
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
