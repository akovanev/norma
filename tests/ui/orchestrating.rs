//! A conversation with the orchestrator: chosen in the menu of models, or
//! begun by `/orchestrate …`; a plan made and shown on a card over the
//! message, let go with Discard plan (asked once more), and another run
//! with Run, its tasks in the Agents list, one opened in a tab of its
//! own, the folder untouched; a task's model chosen on the card.

#[cfg(unix)]
use std::path::Path;

#[cfg(unix)]
use norma::{
    app::actions::ToggleSessions,
    model::{
        agent::Provider,
        orchestration::{Pick, Slot, Which, Work},
    },
    ui::assistant::{AGENT_ROW_HEIGHT, AGENTS_BOTTOM, MENU_ROW_HEIGHT},
};

#[cfg(unix)]
use crate::{
    assistant::{MODEL, SEND, is_busy, ollama, place, titles, transcript},
    harness::{ASSISTANT_WIDTH, TEXT_LEFT, Ui, line_y},
};

/// The window is 560 tall; the first tab of the assistant is under the
/// menu bar.
#[cfg(unix)]
const WINDOW_HEIGHT: f32 = 560.;
#[cfg(unix)]
const FIRST_TAB: (f32, f32) = (30., 28. + 15.);

/// `text` as a word of the shell, whatever is in it.
#[cfg(unix)]
fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

/// Stands in for Claude Code: offers three models; asked to plan, it
/// plans two tasks that both name `x.txt`; as the worker of the first
/// it waits for `go` in `shared`, then makes `a.txt`; of the second it
/// makes `b.txt` at once.
#[cfg(unix)]
fn claude(shared: &Path) -> String {
    // As Claude Code writes the answer: the plan, in a fenced block, is
    // the text of one block, written out as JSON.
    let planned = r#"{"type":"assistant","message":{"id":"p1","content":[{"type":"text","text":"```json\n{\"summary\":\"Two files.\",\"tasks\":[{\"id\":\"a\",\"title\":\"Write a\",\"task\":\"Do TASK-A.\",\"kind\":\"medium\",\"files\":[\"x.txt\"]},{\"id\":\"b\",\"title\":\"Write b\",\"task\":\"Do TASK-B.\",\"kind\":\"medium\",\"files\":[\"x.txt\"]}]}\n```"}]}}"#;
    let shared = shared.to_string_lossy();
    format!(
        r#"
say() {{ printf '%s\n' "{{\"type\":\"assistant\",\"message\":{{\"id\":\"$1\",\"content\":[{{\"type\":\"text\",\"text\":\"$2\"}}]}}}}"; }}
done_turn() {{ echo '{{"type":"result","subtype":"success","is_error":false}}'; }}
while IFS= read -r line; do
  case "$line" in
    *'"initialize"'*)
      echo '{{"type":"control_response","response":{{"subtype":"success","request_id":"norma-initialize","response":{{"commands":[],"models":[{{"value":"opus","displayName":"Opus 5.5"}},{{"value":"sonnet","displayName":"Sonnet 5.5"}},{{"value":"haiku","displayName":"Haiku 5.5"}}]}}}}}}' ;;
    *'"type":"user"'*)
      case "$line" in
        *'Split the request above into tasks'*) printf '%s\n' {planned}; done_turn ;;
        *'Do TASK-A.'*)
          i=0; while [ ! -f '{shared}/go' ] && [ $i -lt 400 ]; do sleep 0.05; i=$((i+1)); done
          echo a > a.txt; say a "Made a."; done_turn ;;
        *'Do TASK-B.'*) echo b > b.txt; say b "Made b."; done_turn ;;
        *) say x "Hello."; done_turn ;;
      esac ;;
  esac
done
"#,
        planned = quoted(planned),
    )
}

#[cfg(unix)]
fn plan_rows(ui: &mut Ui) -> Option<Vec<String>> {
    ui.assistant(|assistant, _, _| assistant.plan_rows())
}

#[cfg(unix)]
fn label(ui: &mut Ui) -> String {
    ui.assistant(|assistant, _, _| assistant.model_label())
}

/// Clicks the card's button `name` where it is painted, once it is.
#[cfg(unix)]
fn click_plan(ui: &mut Ui, name: &str) {
    ui.wait_until(&format!("the plan's {name}"), |ui| {
        ui.assistant(|assistant, _, _| assistant.plan_button(name))
            .is_some()
    });
    let at = ui
        .assistant(|assistant, _, _| assistant.plan_button(name))
        .unwrap();
    ui.click(at.0, at.1);
}

#[cfg(unix)]
fn task_editing(ui: &mut Ui) -> Option<(usize, Option<String>)> {
    ui.assistant(|assistant, _, _| assistant.task_editing())
}

#[cfg(unix)]
fn task_edit_rows(ui: &mut Ui) -> Vec<String> {
    ui.assistant(|assistant, _, _| assistant.task_edit_rows())
        .expect("a task's models")
}

#[cfg(unix)]
fn pick(provider: Provider, id: &str, name: &str) -> Pick {
    Pick {
        provider,
        id: id.to_string(),
        name: name.to_string(),
        effort: None,
    }
}

/// Gives the task being edited to `pick`, as a click on its row does.
#[cfg(unix)]
fn choose_task_model(ui: &mut Ui, pick: Option<Pick>) {
    ui.assistant(move |assistant, _, cx| assistant.choose_task_model(pick, cx));
}

/// Puts a model of Claude Code's in each place of the setup, which
/// starts with none: Opus plans, Sonnet does medium work, Opus after it.
#[cfg(unix)]
fn set_up_models(ui: &mut Ui) {
    let claude = |id: &str, name: &str| {
        Slot::Model(Pick {
            provider: Provider::Claude,
            id: id.to_string(),
            name: name.to_string(),
            effort: None,
        })
    };
    let (opus, sonnet, haiku) = (
        claude("opus", "Opus 5.5"),
        claude("sonnet", "Sonnet 5.5"),
        claude("haiku", "Haiku 5.5"),
    );
    let places = [
        (Work::Planner, &opus, Some(&sonnet)),
        (Work::Simple, &haiku, Some(&sonnet)),
        (Work::Look, &haiku, Some(&sonnet)),
        (Work::Medium, &sonnet, Some(&opus)),
        (Work::Hard, &opus, None),
        (Work::Integrator, &opus, Some(&sonnet)),
        (Work::Review, &opus, Some(&sonnet)),
    ];
    for (work, default, fallback) in places {
        let (default, fallback) = (default.clone(), fallback.cloned());
        ui.assistant(move |assistant, _, cx| {
            assistant.choose_for(work, Which::Default, default, cx);
            if let Some(fallback) = fallback {
                assistant.choose_for(work, Which::Fallback, fallback, cx);
            }
        });
    }
}

/// Says `text` to the conversation shown, and waits for its plan.
#[cfg(unix)]
fn ask_for_plan(ui: &mut Ui, text: &str) -> Vec<String> {
    ui.type_text(text);
    ui.key("enter");
    let start = std::time::Instant::now();
    while plan_rows(ui).is_none() {
        if start.elapsed() > std::time::Duration::from_secs(10) {
            panic!("no plan: {:#?} label {}", transcript(ui), label(ui));
        }
        ui.wait_until("a moment", |_| true);
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    plan_rows(ui).unwrap()
}

#[cfg(unix)]
pub fn planned_and_run() {
    let mut ui = Ui::new("orchestrating");
    let root = ui.project();
    ui.git(&root, &["init", "--quiet"]);
    ui.git(&root, &["add", "--all"]);
    ui.git(&root, &["commit", "--quiet", "--message", "first"]);
    let shared = std::env::temp_dir().join(format!(
        "norma-ui-orchestrating-marks-{}",
        std::process::id()
    ));
    std::fs::remove_dir_all(&shared).ok();
    std::fs::create_dir_all(&shared).unwrap();
    let script = claude(&shared);
    let server = ollama();
    ui.assistant(|assistant, _, _| {
        assistant.set_claude_program("/bin/sh", &["-c", &script]);
        assistant.set_ollama_host(&server);
    });
    ui.open_folders(&[&root]);
    ui.toggle_assistant();
    set_up_models(&mut ui);

    // The orchestrator is the first row of the menu of models, over the
    // providers; chosen where nothing was said, it is this conversation.
    let model = place(&mut ui, MODEL);
    ui.click(model.0, model.1);
    ui.wait_until("the models", |ui| {
        ui.assistant(|assistant, _, _| assistant.models_are_settled())
    });
    let rows = ui
        .assistant(|assistant, _, _| assistant.menu())
        .unwrap()
        .len();
    ui.screenshot("menu");
    ui.click(
        model.0 + 40.,
        model.1 - 1. - 4. - MENU_ROW_HEIGHT * (rows as f32 - 0.5),
    );
    assert_eq!(label(&mut ui), "Orchestrator (Norma)");
    assert_eq!(titles(&mut ui), ["New chat"]);
    ui.screenshot("welcome");

    // A plan, on its card: each task with the model that would do it,
    // then the one after it, and the file both would change side by
    // side. Discard plan asks once more, and only then lets it go.
    let plan = ask_for_plan(&mut ui, "Build it.");
    assert_eq!(
        plan,
        [
            "1. Write a · medium · Sonnet 5.5 → Opus 5.5",
            "2. Write b · medium · Sonnet 5.5 → Opus 5.5",
            "x.txt is changed by a and b side by side",
        ]
    );
    assert!(!is_busy(&mut ui));
    ui.screenshot("plan");
    click_plan(&mut ui, "discard");
    assert_eq!(plan_rows(&mut ui).as_ref(), Some(&plan));
    click_plan(&mut ui, "confirm-discard");
    assert_eq!(plan_rows(&mut ui), None);
    assert_eq!(
        transcript(&mut ui).last().map(String::as_str),
        Some("note: The plan was let go.")
    );

    // Another, run: its tasks are agents of the conversation, at work.
    ask_for_plan(&mut ui, "Build it again.");
    click_plan(&mut ui, "run");
    assert_eq!(plan_rows(&mut ui), None);
    // Under the conversation's own row: the first at work, the second
    // done.
    ui.wait_until("the tasks at work", |ui| {
        ui.assistant(|assistant, _, cx| assistant.agent_rows(cx))
            == [
                "● Build it. | Orchestrator (Norma) · 0s",
                "  ● Write a | Sonnet 5.5 · 0s",
                "  ✓ Write b | Sonnet 5.5 · 0s",
            ]
    });
    assert!(is_busy(&mut ui));
    ui.screenshot("running");

    // The task at work opens in a tab of its own from the Agents list,
    // which shows what it was told.
    ui.action(ToggleSessions);
    ui.assistant(|assistant, _, cx| {
        if !assistant.agents_are_open() {
            assistant.toggle_agents(cx);
        }
    });
    let rows = ui.assistant(|assistant, _, cx| assistant.agent_rows(cx));
    let at = rows.iter().position(|row| row.contains("Write a")).unwrap();
    ui.screenshot("agents");
    let y = WINDOW_HEIGHT - AGENTS_BOTTOM - AGENT_ROW_HEIGHT * ((rows.len() - at) as f32 - 0.5);
    // In a window this narrow the sessions are 140 wide.
    // A click chooses the row; a double click opens its tab.
    ui.click(60., y);
    assert_eq!(
        ui.assistant(|assistant, _, cx| assistant.chosen_agent(cx)),
        Some(at)
    );
    ui.double_click(60., y);
    ui.action(ToggleSessions);
    assert_eq!(titles(&mut ui), ["Build it.", "Write a"]);
    assert!(
        transcript(&mut ui)
            .iter()
            .any(|line| line.contains("Do TASK-A.")),
        "{:#?}",
        transcript(&mut ui)
    );
    ui.screenshot("task-tab");

    // Let go on, the run says what each task came to; the folder is as
    // it was.
    std::fs::write(shared.join("go"), "").unwrap();
    ui.click(FIRST_TAB.0, FIRST_TAB.1);
    ui.wait_until("the run's end", |ui| !is_busy(ui));
    let said = transcript(&mut ui);
    let summary = said
        .iter()
        .rev()
        .find(|line| line.starts_with("answer: **") && line.contains(" tasks done.**"))
        .unwrap();
    assert!(
        summary.starts_with("answer: **2 of 2 tasks done.**"),
        "{summary}"
    );
    assert!(
        summary.contains("● Write a (Sonnet 5.5): `a.txt`"),
        "{summary}"
    );
    assert!(!root.join("a.txt").exists());
    assert!(!root.join("b.txt").exists());
    ui.screenshot("done");

    // `/orchestrate …` typed to Claude Code begins a conversation with
    // the orchestrator, and says the rest to it.
    ui.assistant(|assistant, window, cx| assistant.new_chat(window, cx));
    assert_eq!(label(&mut ui), "Claude Code");
    let plan = ask_for_plan(&mut ui, "/orchestrate Build it once more.");
    assert_eq!(plan.len(), 3);
    assert_eq!(label(&mut ui), "Orchestrator (Norma)");
    assert_eq!(
        titles(&mut ui),
        ["Build it.", "Write a", "New chat", "Build it once more."]
    );
    ui.assistant(|assistant, _, cx| assistant.cancel_plan(cx));
    std::fs::remove_dir_all(&shared).ok();
}

/// The rows of the menu of an agent, if it is open.
#[cfg(unix)]
fn agent_menu(ui: &mut Ui) -> Option<Vec<String>> {
    ui.assistant(|assistant, _, _| assistant.agent_menu())
}

/// The rows of the lists of agents.
#[cfg(unix)]
fn agent_rows(ui: &mut Ui) -> Vec<String> {
    ui.assistant(|assistant, _, cx| assistant.agent_rows(cx))
}

/// The middle of the row of Agents, under the sessions, that names
/// `name`. In a window this narrow the sessions are 140 wide.
#[cfg(unix)]
fn agent_row(ui: &mut Ui, name: &str) -> (f32, f32) {
    let rows = agent_rows(ui);
    let at = rows
        .iter()
        .position(|row| row.contains(name))
        .unwrap_or_else(|| panic!("no row of {name} in {rows:#?}"));
    (
        60.,
        WINDOW_HEIGHT - AGENTS_BOTTOM - AGENT_ROW_HEIGHT * ((rows.len() - at) as f32 - 0.5),
    )
}

/// Clicks the item `index` of `count` of the menu of an agent opened by
/// a right click at `at`: it opens upwards from there.
#[cfg(unix)]
fn click_agent_item(ui: &mut Ui, at: (f32, f32), index: usize, count: usize) {
    ui.click(
        at.0 + 40.,
        at.1 - 1. - 4. - MENU_ROW_HEIGHT * ((count - index) as f32 - 0.5),
    );
}

/// A task at work is taken from its model and given to the next by a
/// right click on its row, then stopped alone, the rest of the run going
/// on; and the orchestrator is turned off again from the menu of models.
#[cfg(unix)]
pub fn one_task_given_on_and_stopped() {
    let mut ui = Ui::new("orchestrating-one");
    let root = ui.project();
    ui.git(&root, &["init", "--quiet"]);
    ui.git(&root, &["add", "--all"]);
    ui.git(&root, &["commit", "--quiet", "--message", "first"]);
    let shared = std::env::temp_dir().join(format!(
        "norma-ui-orchestrating-one-marks-{}",
        std::process::id()
    ));
    std::fs::remove_dir_all(&shared).ok();
    std::fs::create_dir_all(&shared).unwrap();
    // Its first task waits for a mark that never comes.
    let script = claude(&shared);
    ui.assistant(|assistant, _, _| assistant.set_claude_program("/bin/sh", &["-c", &script]));
    ui.open_folders(&[&root]);
    ui.toggle_assistant();
    set_up_models(&mut ui);
    ui.assistant(|assistant, window, cx| assistant.choose_orchestrator(window, cx));
    ask_for_plan(&mut ui, "Build it.");
    click_plan(&mut ui, "run");
    ui.wait_until("the tasks at work", |ui| {
        agent_rows(ui)
            == [
                "● Build it. | Orchestrator (Norma) · 0s",
                "  ● Write a | Sonnet 5.5 · 0s",
                "  ✓ Write b | Sonnet 5.5 · 0s",
            ]
    });
    ui.action(ToggleSessions);
    ui.assistant(|assistant, _, cx| {
        if !assistant.agents_are_open() {
            assistant.toggle_agents(cx);
        }
    });

    // Nothing can be done to the conversation's own row, nor to a task
    // that is done.
    for name in ["Build it.", "Write b"] {
        let at = agent_row(&mut ui, name);
        ui.right_click(at.0, at.1);
        assert_eq!(agent_menu(&mut ui), None, "{name}");
    }
    // The task at work: Stop, and its next model.
    let at = agent_row(&mut ui, "Write a");
    ui.right_click(at.0, at.1);
    assert_eq!(
        agent_menu(&mut ui).unwrap(),
        ["View", "Stop", "Stop and give to Opus 5.5"]
    );
    assert_eq!(
        ui.assistant(|assistant, _, cx| assistant.chosen_agent(cx)),
        Some(1)
    );
    ui.screenshot("agent-menu");
    // A click elsewhere puts it away and does nothing.
    ui.click(400., 300.);
    assert_eq!(agent_menu(&mut ui), None);
    assert!(agent_rows(&mut ui)[1].starts_with("  ● Write a | Sonnet 5.5"));

    // Given to the next: the same task, on Opus, with none after it.
    ui.right_click(at.0, at.1);
    click_agent_item(&mut ui, at, 2, 3);
    assert_eq!(agent_menu(&mut ui), None);
    ui.wait_until("the task on its next model", |ui| {
        agent_rows(ui)[1].starts_with("  ● Write a | Opus 5.5")
    });
    assert!(is_busy(&mut ui));
    let at = agent_row(&mut ui, "Write a");
    ui.right_click(at.0, at.1);
    assert_eq!(agent_menu(&mut ui).unwrap(), ["View", "Stop"]);
    ui.screenshot("agent-menu-last");

    // View opens the agent's own tab, as a double click does.
    click_agent_item(&mut ui, at, 0, 2);
    assert_eq!(agent_menu(&mut ui), None);
    assert_eq!(titles(&mut ui), ["Build it.", "Write a"]);
    ui.action(ToggleSessions);
    ui.click(FIRST_TAB.0, FIRST_TAB.1);
    ui.action(ToggleSessions);
    ui.right_click(at.0, at.1);

    // Stopped alone: the run ends, having said what the other did.
    click_agent_item(&mut ui, at, 1, 2);
    ui.wait_until("the run's end", |ui| !is_busy(ui));
    ui.action(ToggleSessions);
    let said = transcript(&mut ui);
    let summary = said
        .iter()
        .rev()
        .find(|line| line.starts_with("answer: **") && line.contains(" tasks done.**"))
        .unwrap();
    assert!(
        summary.starts_with("answer: **1 of 2 tasks done.**"),
        "{summary}"
    );
    assert!(summary.contains("■ Write a: stopped."), "{summary}");
    assert!(summary.contains("● Write b (Sonnet 5.5)"), "{summary}");
    ui.screenshot("one-stopped");

    // The orchestrator chosen again in its own conversation is turned
    // off, but not while what the run changed waits: that is applied or
    // let go first. Then it is Claude Code's, in place.
    let choose_orchestrator = |ui: &mut Ui| {
        let model = place(ui, MODEL);
        ui.click(model.0, model.1);
        ui.wait_until("the models", |ui| {
            ui.assistant(|assistant, _, _| assistant.models_are_settled())
        });
        let rows = ui
            .assistant(|assistant, _, _| assistant.menu())
            .unwrap()
            .len();
        ui.click(
            model.0 + 40.,
            model.1 - 1. - 4. - MENU_ROW_HEIGHT * (rows as f32 - 0.5),
        );
    };
    assert_eq!(label(&mut ui), "Orchestrator (Norma)");
    assert!(changes_rows(&mut ui).is_some());
    choose_orchestrator(&mut ui);
    assert_eq!(label(&mut ui), "Orchestrator (Norma)");
    assert_eq!(titles(&mut ui), ["Build it.", "Write a"]);
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.refusal())
            .as_deref(),
        Some("Apply or discard what the run changed first, then switch to another model.")
    );
    assert!(changes_rows(&mut ui).is_some());
    // Discard turns it off by itself, in place, with a notice.
    click_changes(&mut ui, "discard");
    assert_eq!(label(&mut ui), "Claude Code");
    assert_eq!(titles(&mut ui), ["Build it.", "Write a"]);
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.deactivated_notice())
            .as_deref(),
        Some("Orchestrator deactivated")
    );
    assert!(
        transcript(&mut ui)
            .last()
            .is_some_and(|line| line.starts_with("note: What the run changed was let go.")),
    );
    // Chosen again, it is on again, in place, and the notice is gone.
    choose_orchestrator(&mut ui);
    assert_eq!(label(&mut ui), "Orchestrator (Norma)");
    assert_eq!(titles(&mut ui), ["Build it.", "Write a"]);
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.deactivated_notice()),
        None
    );
    // And off again by hand, in place.
    choose_orchestrator(&mut ui);
    assert_eq!(label(&mut ui), "Claude Code");
    assert_eq!(titles(&mut ui), ["Build it.", "Write a"]);
    assert!(
        transcript(&mut ui)
            .last()
            .is_some_and(|line| line.starts_with("note: Switched.")),
    );
    std::fs::remove_dir_all(&shared).ok();
}

/// Stands in for Claude Code that says whether it was told what was said
/// before: planning, a task named `With what was said` or `Alone`; in a
/// conversation, `I was told.` or `Hello.`.
#[cfg(unix)]
fn claude_told() -> String {
    let plan = |title: &str| {
        quoted(&format!(
            r#"{{"type":"assistant","message":{{"id":"p1","content":[{{"type":"text","text":"```json\n{{\"summary\":\"One.\",\"tasks\":[{{\"id\":\"a\",\"title\":\"{title}\",\"task\":\"Do it.\",\"kind\":\"medium\"}}]}}\n```"}}]}}}}"#
        ))
    };
    format!(
        r#"
say() {{ printf '%s\n' "{{\"type\":\"assistant\",\"message\":{{\"id\":\"$1\",\"content\":[{{\"type\":\"text\",\"text\":\"$2\"}}]}}}}"; }}
done_turn() {{ echo '{{"type":"result","subtype":"success","is_error":false}}'; }}
while IFS= read -r line; do
  case "$line" in
    *'"initialize"'*)
      echo '{{"type":"control_response","response":{{"subtype":"success","request_id":"norma-initialize","response":{{"commands":[],"models":[{{"value":"opus","displayName":"Opus 5.5"}},{{"value":"sonnet","displayName":"Sonnet 5.5"}},{{"value":"haiku","displayName":"Haiku 5.5"}}]}}}}}}' ;;
    *'"type":"user"'*)
      case "$line" in
        *'<earlier>'*'Review it.'*'Split the request above into tasks'*) printf '%s\n' {told}; done_turn ;;
        *'Split the request above into tasks'*) printf '%s\n' {alone}; done_turn ;;
        *'<earlier>'*'Review it.'*'Add tasks.'*'Fix it.'*) say t "I was told."; done_turn ;;
        *) say x "Hello."; done_turn ;;
      esac ;;
  esac
done
"#,
        told = plan("With what was said"),
        alone = plan("Alone"),
    )
}

/// The orchestrator turned on and off in a conversation in which
/// something was said: in place, each time told what was said before.
#[cfg(unix)]
pub fn switched_in_place() {
    let mut ui = Ui::new("orchestrating-switched");
    let root = ui.project();
    let script = claude_told();
    ui.assistant(|assistant, _, _| assistant.set_claude_program("/bin/sh", &["-c", &script]));
    ui.open_folders(&[&root]);
    ui.toggle_assistant();
    set_up_models(&mut ui);
    let answered = |ui: &mut Ui| {
        ui.wait_until("the answer", |ui| {
            !is_busy(ui)
                && transcript(ui)
                    .last()
                    .is_some_and(|line| line.starts_with("answer: "))
        });
        transcript(ui).last().cloned().unwrap()
    };

    // Said to Claude Code, which needs nothing of before.
    ui.type_text("Review it.");
    ui.key("enter");
    assert_eq!(answered(&mut ui), "answer: Hello.");

    // The orchestrator chosen: this conversation, not a new one, and its
    // planner is told what was said.
    ui.assistant(|assistant, window, cx| assistant.choose_orchestrator(window, cx));
    assert_eq!(label(&mut ui), "Orchestrator (Norma)");
    assert_eq!(titles(&mut ui), ["Review it."]);
    assert!(
        transcript(&mut ui)
            .last()
            .is_some_and(|line| line.starts_with("note: Switched.")),
        "{:?}",
        transcript(&mut ui)
    );
    let plan = ask_for_plan(&mut ui, "Add tasks.");
    assert_eq!(
        plan,
        ["1. With what was said · medium · Sonnet 5.5 → Opus 5.5"]
    );
    ui.screenshot("switched-on");

    // Turned off with the plan waiting: Claude Code again, here, told
    // all of it with the next message.
    ui.assistant(|assistant, window, cx| assistant.choose_orchestrator(window, cx));
    assert_eq!(label(&mut ui), "Claude Code");
    assert_eq!(titles(&mut ui), ["Review it."]);
    assert_eq!(plan_rows(&mut ui), None);
    ui.type_text("Fix it.");
    ui.key("enter");
    assert_eq!(answered(&mut ui), "answer: I was told.");
    // Once going, it keeps the conversation itself: told nothing again.
    ui.type_text("More.");
    ui.key("enter");
    assert_eq!(answered(&mut ui), "answer: Hello.");
    ui.screenshot("switched-off");
}

/// Stands in for Claude Code whose plan changes the project four ways:
/// a line put at the end of `notes.txt`, the first line of `README.md`
/// changed, `b.txt` made and `tabs.go` deleted, a task each.
#[cfg(unix)]
fn claude_changes() -> String {
    let task = |id: &str, word: &str| {
        format!(
            r#"{{\"id\":\"{id}\",\"title\":\"Task {id}\",\"task\":\"Do {word}.\",\"kind\":\"medium\"}}"#
        )
    };
    let tasks = [
        task("notes", "TASK-NOTES"),
        task("readme", "TASK-README"),
        task("new", "TASK-NEW"),
        task("gone", "TASK-GONE"),
    ]
    .join(",");
    let planned = format!(
        r#"{{"type":"assistant","message":{{"id":"p1","content":[{{"type":"text","text":"```json\n{{\"summary\":\"Four changes.\",\"tasks\":[{tasks}]}}\n```"}}]}}}}"#
    );
    format!(
        r##"
say() {{ printf '%s\n' "{{\"type\":\"assistant\",\"message\":{{\"id\":\"$1\",\"content\":[{{\"type\":\"text\",\"text\":\"$2\"}}]}}}}"; }}
done_turn() {{ echo '{{"type":"result","subtype":"success","is_error":false}}'; }}
while IFS= read -r line; do
  case "$line" in
    *'"initialize"'*)
      echo '{{"type":"control_response","response":{{"subtype":"success","request_id":"norma-initialize","response":{{"commands":[],"models":[{{"value":"opus","displayName":"Opus 5.5"}},{{"value":"sonnet","displayName":"Sonnet 5.5"}},{{"value":"haiku","displayName":"Haiku 5.5"}}]}}}}}}' ;;
    *'"type":"user"'*)
      case "$line" in
        *'Split the request above into tasks'*) printf '%s\n' {planned}; done_turn ;;
        *'Do TASK-NOTES.'*) echo "by the run" >> notes.txt; say n "Added a line."; done_turn ;;
        *'Do TASK-README.'*) awk 'NR==1{{print "# Norma, by the run"; next}}{{print}}' README.md > r.tmp && mv r.tmp README.md
          say r "Renamed it."; done_turn ;;
        *'Do TASK-NEW.'*) echo b > b.txt; say b "Made b."; done_turn ;;
        *'Do TASK-GONE.'*) rm -f tabs.go; say g "Deleted it."; done_turn ;;
        *'<earlier>'*'Change things.'*'tasks done.'*'Fix it.'*) say t "Told of the run."; done_turn ;;
        *) say x "Hello."; done_turn ;;
      esac ;;
  esac
done
"##,
        planned = quoted(&planned),
    )
}

#[cfg(unix)]
fn changes_rows(ui: &mut Ui) -> Option<Vec<String>> {
    ui.assistant(|assistant, _, _| assistant.changes_rows())
}

/// Clicks the button `name` of the card of what a run changed, where it
/// was painted.
#[cfg(unix)]
fn click_changes(ui: &mut Ui, name: &str) {
    let at = ui
        .assistant(|assistant, _, _| assistant.changes_button(name))
        .unwrap_or_else(|| panic!("the changes' {name}"));
    ui.click(at.0, at.1);
}

/// Runs a plan asked for with `text`, and waits for what it changed.
#[cfg(unix)]
fn run_for_changes(ui: &mut Ui, text: &str) -> Vec<String> {
    ask_for_plan(ui, text);
    click_plan(ui, "run");
    ui.wait_until("what the run changed", |ui| {
        changes_rows(ui).is_some() && !is_busy(ui)
    });
    changes_rows(ui).unwrap()
}

#[cfg(unix)]
pub fn changes_applied_and_discarded() {
    let mut ui = Ui::new("orchestrating-changes");
    let root = ui.project();
    ui.git(&root, &["init", "--quiet"]);
    ui.git(&root, &["add", "--all"]);
    ui.git(&root, &["commit", "--quiet", "--message", "first"]);
    let script = claude_changes();
    ui.assistant(|assistant, _, _| assistant.set_claude_program("/bin/sh", &["-c", &script]));
    ui.open_folders(&[&root]);
    ui.toggle_assistant();
    set_up_models(&mut ui);
    ui.assistant(|assistant, window, cx| assistant.choose_orchestrator(window, cx));
    // The run reviews only where the switch is on, read at Run.
    ui.assistant(|assistant, _, cx| assistant.set_review(true, cx));

    // What the run changed waits on a card: each file, as git says it.
    let rows = run_for_changes(&mut ui, "Change things.");
    assert_eq!(rows, ["M README.md", "A b.txt", "M notes.txt", "D tabs.go"]);
    ui.screenshot("changes");
    // A file compared: as it was, and as the run made it.
    ui.assistant(|assistant, _, cx| assistant.compare_change(2, cx));
    assert_eq!(ui.tab_titles(), ["notes.txt ↔ Run"]);
    ui.wait_until("the comparison", |ui| {
        ui.diff_rows()
            .is_some_and(|rows| rows.first().is_some_and(|row| !row.starts_with('!')))
    });
    let rows = ui.diff_rows().unwrap();
    // The one line put in; nothing taken out.
    let changed: Vec<&String> = rows
        .iter()
        .filter(|row| row.starts_with(['+', '-']))
        .collect();
    assert_eq!(changed, ["+by the run"]);
    ui.screenshot("compared");

    // Meanwhile: README.md is changed on disk where the run changed it,
    // and notes.txt is open, with something typed at its top.
    let readme = "# Mine\n\n\tindented with a tab\nlast line";
    std::fs::write(root.join("README.md"), readme).unwrap();
    ui.click_row("notes.txt");
    // Into its first line, beside the assistant, and to the line's start.
    ui.click(ASSISTANT_WIDTH + TEXT_LEFT + 60., line_y(0));
    ui.key("home");
    ui.type_text("TYPED ");
    assert!(ui.is_dirty(&root.join("notes.txt")));

    // Applied: what was typed and the run's line are both in notes.txt,
    // shown and on disk; README.md is left as it is, and said so; b.txt
    // is made and tabs.go put in the Trash.
    click_changes(&mut ui, "apply");
    ui.wait_until("the changes applied", |ui| {
        transcript(ui)
            .last()
            .is_some_and(|line| line.contains("Applied:"))
    });
    assert_eq!(
        transcript(&mut ui).last().unwrap(),
        "error: Applied: 2 files written, 1 put in the Trash. Merged with what was there: \
         notes.txt. Left as they are: README.md: It was changed meanwhile where the run \
         changed it too."
    );
    assert_eq!(changes_rows(&mut ui), None);
    let notes = std::fs::read_to_string(root.join("notes.txt")).unwrap();
    assert!(notes.starts_with("TYPED note 1 "), "{notes}");
    assert!(notes.ends_with("\nby the run\n"));
    ui.wait_until("notes.txt read again", |ui| {
        !ui.is_dirty(&root.join("notes.txt"))
    });
    let lines = ui.lines();
    assert!(lines[0].starts_with("TYPED note 1 "));
    assert!(lines.iter().any(|line| line == "by the run"));
    assert_eq!(
        std::fs::read_to_string(root.join("README.md")).unwrap(),
        readme
    );
    assert_eq!(std::fs::read_to_string(root.join("b.txt")).unwrap(), "b\n");
    assert!(!root.join("tabs.go").exists());
    // The run is over: the conversation is Claude Code's again, with a
    // notice over the message. The stand-in reviewer answers with no
    // table, which counts as a finding, so the message says to fix it.
    assert_eq!(label(&mut ui), "Claude Code");
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.deactivated_notice())
            .as_deref(),
        Some("Orchestrator deactivated")
    );
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.message_hint()),
        "Fix review findings"
    );
    ui.screenshot("applied");
    // Its × puts the notice away.
    let cross = ui
        .assistant(|assistant, _, _| assistant.deactivated_button())
        .expect("the notice's ×");
    ui.click(cross.0, cross.1);
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.deactivated_notice()),
        None
    );
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.deactivated_button()),
        None
    );

    // Another run's changes let go: nothing in the folder changes. The
    // orchestrator is chosen again for it, and the keyboard goes back to
    // the message, in its box over the buttons.
    let notes = std::fs::read_to_string(root.join("notes.txt")).unwrap();
    ui.assistant(|assistant, window, cx| assistant.choose_orchestrator(window, cx));
    assert_eq!(label(&mut ui), "Orchestrator (Norma)");
    ui.click(100., SEND.1 - 40.);
    let rows = run_for_changes(&mut ui, "Change things again.");
    assert!(rows.contains(&"M notes.txt".to_string()), "{rows:#?}");
    click_changes(&mut ui, "discard");
    assert_eq!(changes_rows(&mut ui), None);
    assert_eq!(
        transcript(&mut ui).last().map(String::as_str),
        Some("note: What the run changed was let go.")
    );
    // Discard turns it off too, with the notice.
    assert_eq!(label(&mut ui), "Claude Code");
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.deactivated_notice())
            .as_deref(),
        Some("Orchestrator deactivated")
    );
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.message_hint()),
        "Ask Claude Code…"
    );
    // The notice is not for the typing to clear, but choosing the
    // orchestrator again does.
    ui.type_text("x");
    assert!(
        ui.assistant(|assistant, _, _| assistant.deactivated_notice())
            .is_some()
    );
    ui.key("backspace");
    ui.assistant(|assistant, window, cx| assistant.choose_orchestrator(window, cx));
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.deactivated_notice()),
        None
    );
    assert_eq!(label(&mut ui), "Orchestrator (Norma)");
    assert_eq!(
        std::fs::read_to_string(root.join("notes.txt")).unwrap(),
        notes
    );

    // What the integrator brought in is named first on the card, with
    // what Norma found of it, then what was left out after all, then the
    // command it ran that failed.
    let heard = norma::model::orchestration::integrate::Changes {
        top: root.clone(),
        files: vec![norma::model::orchestration::integrate::FileChange {
            path: "README.md".into(),
            before: Some(b"# Norma\n".to_vec()),
            after: Some(b"# Norma, put together\n".to_vec()),
        }],
        left_out: vec![("Task late".to_string(), "It collided.".to_string())],
        delivered: vec![
            norma::model::orchestration::verify::Delivered {
                title: "Task readme".to_string(),
                collided: true,
                verdict: norma::model::orchestration::verify::Verdict::Inconclusive(
                    "1 of the 2 lines it added or took out are not so in the result.".to_string(),
                ),
            },
            norma::model::orchestration::verify::Delivered {
                title: "Task clean".to_string(),
                collided: false,
                verdict: norma::model::orchestration::verify::Verdict::Verified(
                    "Its patch went into the result as it was written.".to_string(),
                ),
            },
        ],
        commands: Some(vec![norma::model::orchestration::verify::Ran {
            line: "cargo test".to_string(),
            failed: Some(true),
        }]),
        findings: 1,
    };
    ui.assistant(|assistant, _, cx| {
        assistant.hear(
            vec![
                norma::model::agent::Event::Changed(heard),
                norma::model::agent::Event::TurnEnded { failure: None },
            ],
            cx,
        )
    });
    let rows = changes_rows(&mut ui).expect("the card of the changes");
    assert_eq!(rows[0], "M README.md");
    // The integrator having ended well is not said as the work being
    // in: what Norma found of it is, and a task verified has no line.
    assert_eq!(
        rows[1],
        "“Task readme” collided and was given to the integrator; not verified: 1 of the 2 \
         lines it added or took out are not so in the result."
    );
    assert!(rows[2].contains("Task late"), "{rows:#?}");
    assert!(
        rows[3].contains("ended with an error") && rows[3].contains("`cargo test`"),
        "{rows:#?}"
    );
    assert_eq!(rows.len(), 4, "{rows:#?}");
    ui.screenshot("integrated");
    // Applied with a review finding left: Claude Code, in this
    // conversation, with the notice and a hint to fix what was found.
    click_changes(&mut ui, "apply");
    ui.wait_until("the changes applied", |ui| {
        transcript(ui)
            .last()
            .is_some_and(|line| line.contains("Applied:"))
    });
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.model_label()),
        "Claude Code"
    );
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.deactivated_notice())
            .as_deref(),
        Some("Orchestrator deactivated")
    );
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.message_hint()),
        "Fix review findings"
    );
    ui.screenshot("deactivated");
    assert_eq!(titles(&mut ui).len(), 1, "{:?}", titles(&mut ui));
    // Told what the runs said with the next message, which takes the
    // notice and the hint away.
    ui.type_text("Fix it.");
    assert!(
        ui.assistant(|assistant, _, _| assistant.deactivated_notice())
            .is_some()
    );
    ui.key("enter");
    ui.wait_until("the answer", |ui| {
        !is_busy(ui)
            && transcript(ui)
                .last()
                .is_some_and(|line| line.starts_with("answer: "))
    });
    assert_eq!(
        transcript(&mut ui).last().map(String::as_str),
        Some("answer: Told of the run.")
    );
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.deactivated_notice()),
        None
    );
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.message_hint()),
        "Ask Claude Code…"
    );
}

/// Stands in for Claude Code as [`claude`] does, but neither task waits:
/// each writes down what its Claude Code was started with in `marks`.
#[cfg(unix)]
fn claude_noting(marks: &Path) -> String {
    let planned = r#"{"type":"assistant","message":{"id":"p1","content":[{"type":"text","text":"```json\n{\"summary\":\"Two files.\",\"tasks\":[{\"id\":\"a\",\"title\":\"Write a\",\"task\":\"Do TASK-A.\",\"kind\":\"medium\",\"files\":[\"x.txt\"]},{\"id\":\"b\",\"title\":\"Write b\",\"task\":\"Do TASK-B.\",\"kind\":\"medium\",\"files\":[\"x.txt\"]}]}\n```"}]}}"#;
    let marks = marks.to_string_lossy();
    format!(
        r#"
say() {{ printf '%s\n' "{{\"type\":\"assistant\",\"message\":{{\"id\":\"$1\",\"content\":[{{\"type\":\"text\",\"text\":\"$2\"}}]}}}}"; }}
done_turn() {{ echo '{{"type":"result","subtype":"success","is_error":false}}'; }}
while IFS= read -r line; do
  case "$line" in
    *'"initialize"'*)
      echo '{{"type":"control_response","response":{{"subtype":"success","request_id":"norma-initialize","response":{{"commands":[],"models":[{{"value":"opus","displayName":"Opus 5.5"}},{{"value":"sonnet","displayName":"Sonnet 5.5"}},{{"value":"haiku","displayName":"Haiku 5.5"}}]}}}}}}' ;;
    *'"type":"user"'*)
      case "$line" in
        *'Split the request above into tasks'*) printf '%s\n' {planned}; done_turn ;;
        *'Do TASK-A.'*) printf '%s\n' "$*" > '{marks}/task-a'; echo a > a.txt; say a "Made a."; done_turn ;;
        *'Do TASK-B.'*) printf '%s\n' "$*" > '{marks}/task-b'; echo b > b.txt; say b "Made b."; done_turn ;;
        *) say x "Hello."; done_turn ;;
      esac ;;
  esac
done
"#,
        planned = quoted(planned),
    )
}

/// A task's model chosen on the plan card: Edit, shown under the mouse,
/// opens the models under its row, one provider at a time; one picked is
/// the task's at once, and the card shows what will run; As the setup
/// says takes the choice away; Done closes; Run gives the task to the
/// model chosen.
#[cfg(unix)]
pub fn a_tasks_model_edited() {
    let mut ui = Ui::new("orchestrating-edit");
    let root = ui.project();
    ui.git(&root, &["init", "--quiet"]);
    ui.git(&root, &["add", "--all"]);
    ui.git(&root, &["commit", "--quiet", "--message", "first"]);
    let marks = std::env::temp_dir().join(format!(
        "norma-ui-orchestrating-edit-marks-{}",
        std::process::id()
    ));
    std::fs::remove_dir_all(&marks).ok();
    std::fs::create_dir_all(&marks).unwrap();
    let script = claude_noting(&marks);
    let server = ollama();
    ui.assistant(|assistant, _, _| {
        // `claude` is `$0`, so all Norma gives is in `$*`.
        assistant.set_claude_program("/bin/sh", &["-c", &script, "claude"]);
        assistant.set_ollama_host(&server);
    });
    ui.open_folders(&[&root]);
    ui.toggle_assistant();
    set_up_models(&mut ui);
    ui.assistant(|assistant, window, cx| assistant.choose_orchestrator(window, cx));
    let plan = ask_for_plan(&mut ui, "Build it.");
    assert_eq!(plan[0], "1. Write a · medium · Sonnet 5.5 → Opus 5.5");
    assert_eq!(task_editing(&mut ui), None);

    // Edit shows under the mouse over its row, and opens the models
    // under it, on the provider of the model the task would go to,
    // nothing picked but the setup.
    let edit = ui
        .assistant(|assistant, _, _| assistant.plan_task_edit_button(0))
        .expect("the first task's Edit");
    ui.mouse_move_free(edit.0 - 120., edit.1);
    ui.wait_until("the row under the mouse", |_| true);
    ui.click(edit.0, edit.1);
    assert_eq!(task_editing(&mut ui), Some((0, None)));
    ui.wait_until("the models", |ui| {
        ui.assistant(|assistant, _, _| assistant.models_are_settled())
    });
    assert_eq!(
        task_edit_rows(&mut ui),
        [
            "[Claude Code] Ollama",
            "As the setup says",
            "Opus 5.5",
            "Sonnet 5.5",
            "Haiku 5.5"
        ]
    );
    // While it is open the card's own buttons are not drawn.
    ui.draw();
    for name in ["run", "discard"] {
        assert_eq!(
            ui.assistant(|assistant, _, _| assistant.plan_button(name)),
            None
        );
    }

    // Haiku picked: the task goes to it first at once, then to the
    // fallback of its kind, and the editor stays.
    choose_task_model(&mut ui, Some(pick(Provider::Claude, "haiku", "Haiku 5.5")));
    assert_eq!(
        task_editing(&mut ui),
        Some((0, Some("Haiku 5.5".to_string())))
    );
    let saved = plan_rows(&mut ui).unwrap();
    assert_eq!(
        saved,
        [
            "1. Write a · medium · Haiku 5.5 → Opus 5.5",
            "2. Write b · medium · Sonnet 5.5 → Opus 5.5",
            "x.txt is changed by a and b side by side",
        ]
    );
    ui.screenshot("task-edit");
    // Done closes it; what was chosen stays.
    click_plan(&mut ui, "task-done");
    assert_eq!(task_editing(&mut ui), None);
    assert_eq!(plan_rows(&mut ui).unwrap(), saved);

    // Edited again, it starts from what was chosen.
    ui.assistant(|assistant, _, cx| assistant.edit_task(0, cx));
    assert_eq!(
        task_editing(&mut ui),
        Some((0, Some("Haiku 5.5".to_string())))
    );
    // Only one task is edited at a time; As the setup says takes a
    // choice away again.
    ui.assistant(|assistant, _, cx| assistant.edit_task(1, cx));
    assert_eq!(task_editing(&mut ui), Some((1, None)));
    choose_task_model(&mut ui, Some(pick(Provider::Claude, "opus", "Opus 5.5")));
    assert_eq!(
        plan_rows(&mut ui).unwrap()[1],
        "2. Write b · medium · Opus 5.5"
    );
    choose_task_model(&mut ui, None);
    assert_eq!(task_editing(&mut ui), Some((1, None)));
    assert_eq!(plan_rows(&mut ui).unwrap(), saved);
    ui.assistant(|assistant, _, cx| assistant.close_task_edit(cx));
    assert_eq!(task_editing(&mut ui), None);

    // Run: each task's Claude Code is started on its model.
    click_plan(&mut ui, "run");
    assert_eq!(plan_rows(&mut ui), None);
    ui.wait_until("the run's end", |ui| {
        !is_busy(ui)
            && transcript(ui)
                .iter()
                .any(|line| line.starts_with("answer: **") && line.contains(" tasks done.**"))
    });
    let said = transcript(&mut ui);
    let summary = said
        .iter()
        .rev()
        .find(|line| line.starts_with("answer: **") && line.contains(" tasks done.**"))
        .unwrap();
    assert!(
        summary.starts_with("answer: **2 of 2 tasks done.**"),
        "{summary}"
    );
    assert!(summary.contains("● Write a (Haiku 5.5)"), "{summary}");
    assert!(summary.contains("● Write b (Sonnet 5.5)"), "{summary}");
    let started = |task: &str| std::fs::read_to_string(marks.join(task)).unwrap_or_default();
    assert!(
        started("task-a").contains("--model haiku"),
        "{}",
        started("task-a")
    );
    assert!(
        started("task-b").contains("--model sonnet"),
        "{}",
        started("task-b")
    );
    std::fs::remove_dir_all(&marks).ok();
}

/// The plan card's editor lists each provider's models, one provider at
/// a time, and a model of any is a task's at once, with its effort;
/// Discard plan asks before it lets the plan go, and neither it nor Run
/// is drawn while a task's models are open.
#[cfg(unix)]
pub fn every_providers_models_and_a_safe_discard() {
    let mut ui = Ui::new("orchestrating-card");
    let root = ui.project();
    ui.git(&root, &["init", "--quiet"]);
    ui.git(&root, &["add", "--all"]);
    ui.git(&root, &["commit", "--quiet", "--message", "first"]);
    let marks = std::env::temp_dir().join(format!(
        "norma-ui-orchestrating-card-marks-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&marks).unwrap();
    let script = claude_noting(&marks);
    let server = ollama();
    ui.assistant(|assistant, _, _| {
        assistant.set_claude_program("/bin/sh", &["-c", &script, "claude"]);
        assistant.set_codex_program("/bin/sh", &["-c", crate::codex::CODEX]);
        assistant.set_ollama_host(&server);
    });
    ui.open_folders(&[&root]);
    ui.toggle_assistant();
    set_up_models(&mut ui);
    ui.assistant(|assistant, window, cx| assistant.choose_orchestrator(window, cx));
    let plan = ask_for_plan(&mut ui, "Build it.");
    let button = |ui: &mut Ui, name: &'static str| {
        ui.draw();
        ui.assistant(move |assistant, _, _| assistant.plan_button(name))
    };
    assert!(button(&mut ui, "run").is_some());
    assert!(button(&mut ui, "discard").is_some());

    // A task's models: a segment for each provider, Claude Code's shown
    // first, as the task would go to Sonnet.
    ui.assistant(|assistant, _, cx| assistant.edit_task(0, cx));
    ui.wait_until("the models", |ui| {
        ui.assistant(|assistant, _, _| assistant.models_are_settled())
    });
    let rows = task_edit_rows(&mut ui);
    assert_eq!(rows[0], "[Claude Code] Codex Ollama");
    assert!(rows.contains(&"Sonnet 5.5".to_string()), "{rows:#?}");
    // Neither Discard plan nor Run is drawn while they are open.
    assert_eq!(button(&mut ui, "run"), None);
    assert_eq!(button(&mut ui, "discard"), None);
    assert!(button(&mut ui, "task-done").is_some());

    // Codex's, and the levels of effort of the one chosen under it.
    ui.assistant(|assistant, _, cx| assistant.show_task_edit_provider(Provider::Codex, cx));
    let rows = task_edit_rows(&mut ui);
    assert_eq!(rows[0], "Claude Code [Codex] Ollama");
    assert!(rows.contains(&"GPT-6-Luna".to_string()), "{rows:#?}");
    assert!(!rows.contains(&"Sonnet 5.5".to_string()), "{rows:#?}");
    let luna = pick(Provider::Codex, "gpt-6-luna", "GPT-6-Luna");
    choose_task_model(&mut ui, Some(luna.clone()));
    assert!(
        task_edit_rows(&mut ui).contains(&"effort: [Default] low medium high".to_string()),
        "{:#?}",
        task_edit_rows(&mut ui)
    );
    choose_task_model(&mut ui, Some(luna.with_effort(Some("high".to_string()))));
    assert_eq!(
        task_editing(&mut ui),
        Some((0, Some("GPT-6-Luna · high".to_string())))
    );
    assert!(
        task_edit_rows(&mut ui).contains(&"effort: Default low medium [high]".to_string()),
        "{:#?}",
        task_edit_rows(&mut ui)
    );
    assert_eq!(
        plan_rows(&mut ui).unwrap()[0],
        "1. Write a · medium · GPT-6-Luna → Opus 5.5"
    );
    ui.screenshot("codex");

    // Ollama's; one picked is what the task goes to first.
    ui.assistant(|assistant, _, cx| assistant.show_task_edit_provider(Provider::Ollama, cx));
    let rows = task_edit_rows(&mut ui);
    assert_eq!(rows[0], "Claude Code Codex [Ollama]");
    assert!(rows.contains(&"qwen".to_string()), "{rows:#?}");
    assert!(rows.contains(&"llama3.2:3b".to_string()), "{rows:#?}");
    choose_task_model(&mut ui, Some(pick(Provider::Ollama, "qwen:latest", "qwen")));
    assert_eq!(
        plan_rows(&mut ui).unwrap()[0],
        "1. Write a · medium · qwen → Opus 5.5"
    );
    ui.screenshot("editor");
    // Opened again, it is on the provider of the model chosen.
    click_plan(&mut ui, "task-done");
    ui.assistant(|assistant, _, cx| assistant.edit_task(0, cx));
    assert_eq!(task_edit_rows(&mut ui)[0], "Claude Code Codex [Ollama]");
    click_plan(&mut ui, "task-done");
    assert_eq!(task_editing(&mut ui), None);
    let chosen = plan_rows(&mut ui).unwrap();
    assert_ne!(chosen, plan);

    // Discard plan only asks; Keep keeps the plan as it was.
    let asks = |ui: &mut Ui| ui.assistant(|assistant, _, _| assistant.plan_asks_discard());
    click_plan(&mut ui, "discard");
    assert!(asks(&mut ui));
    assert_eq!(plan_rows(&mut ui).as_ref(), Some(&chosen));
    assert_eq!(button(&mut ui, "run"), None);
    assert_eq!(button(&mut ui, "discard"), None);
    ui.screenshot("confirm");
    click_plan(&mut ui, "keep");
    assert!(!asks(&mut ui));
    assert_eq!(plan_rows(&mut ui).as_ref(), Some(&chosen));
    assert!(button(&mut ui, "run").is_some());
    // Asked again and answered Discard, the plan is let go.
    click_plan(&mut ui, "discard");
    assert!(asks(&mut ui));
    click_plan(&mut ui, "confirm-discard");
    assert_eq!(plan_rows(&mut ui), None);
    assert_eq!(
        transcript(&mut ui).last().map(String::as_str),
        Some("note: The plan was let go.")
    );
    std::fs::remove_dir_all(&marks).ok();
}

/// The Review switch in a conversation with the orchestrator: there,
/// off as other chats start, read at Run; a run with it off says no
/// review and still what it spent, one with it on has the reviewer.
#[cfg(unix)]
pub fn review_switch() {
    let mut ui = Ui::new("orchestrating-review");
    let root = ui.project();
    ui.git(&root, &["init", "--quiet"]);
    ui.git(&root, &["add", "--all"]);
    ui.git(&root, &["commit", "--quiet", "--message", "first"]);
    let script = claude_changes();
    ui.assistant(|assistant, _, _| assistant.set_claude_program("/bin/sh", &["-c", &script]));
    ui.open_folders(&[&root]);
    ui.toggle_assistant();
    set_up_models(&mut ui);
    let review = |ui: &mut Ui| ui.assistant(|assistant, _, _| assistant.review_on());
    let subagents = |ui: &mut Ui| ui.assistant(|assistant, _, _| assistant.subagents_on());
    assert_eq!(review(&mut ui), Some(false));
    assert_eq!(subagents(&mut ui), Some(false));
    ui.assistant(|assistant, window, cx| assistant.choose_orchestrator(window, cx));
    assert_eq!(label(&mut ui), "Orchestrator (Norma)");
    // The switch is there, off; the Subagents switch is not.
    assert_eq!(review(&mut ui), Some(false));
    assert_eq!(subagents(&mut ui), None);

    // Off: no review block, the Spent table all the same.
    run_for_changes(&mut ui, "Change things.");
    let said = transcript(&mut ui);
    // (the review's block, `planN-review-findings`, is the line that
    // starts "**Review**").
    assert!(
        !said
            .iter()
            .any(|line| line.starts_with("answer: **Review**")),
        "{said:#?}"
    );
    let spent = said
        .iter()
        .find(|line| line.contains("**Spent**"))
        .unwrap_or_else(|| panic!("no Spent: {said:#?}"));
    assert!(!spent.contains("-review"), "{spent}");
    // Review is as it was.
    assert_eq!(review(&mut ui), Some(false));
    click_changes(&mut ui, "discard");
    assert_eq!(label(&mut ui), "Claude Code");
    assert_eq!(review(&mut ui), Some(false));

    // Turned on while the plan waits: read when Run is clicked.
    ui.assistant(|assistant, window, cx| assistant.choose_orchestrator(window, cx));
    ask_for_plan(&mut ui, "Change things again.");
    ui.assistant(|assistant, _, cx| assistant.set_review(true, cx));
    assert_eq!(review(&mut ui), Some(true));
    click_plan(&mut ui, "run");
    ui.wait_until("what the run changed", |ui| {
        changes_rows(ui).is_some() && !is_busy(ui)
    });
    let said = transcript(&mut ui);
    assert!(
        said.iter()
            .any(|line| line.starts_with("answer: **Review**")),
        "{said:#?}"
    );
    let spent = said
        .iter()
        .rev()
        .find(|line| line.contains("**Spent**"))
        .unwrap();
    assert!(spent.contains("-review"), "{spent}");
    // The switch is kept with the conversation after Discard.
    click_changes(&mut ui, "discard");
    assert_eq!(review(&mut ui), Some(true));
}
