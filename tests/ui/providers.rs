//! Which providers are set up. `main.rs` looks for Claude Code, Codex and
//! Ollama as the app starts; the UI test never does, and says it here
//! (`set_presence`). One that is not set up is not offered: not in the
//! menu of models, the sheet of MCP servers' menu of providers, nor the
//! orchestration sheet's menus, sides and rows, and Norma's starting
//! places go to what is there. With none at all the panel says what to
//! install, and nothing that needs a provider can be used; finding in
//! what was said still can.

#[cfg(unix)]
use gpui::OwnedMenuItem;
#[cfg(unix)]
use norma::{
    app::actions::{AddToChat, FindInChat, ToggleSessions},
    model::{
        agent::{Provider, account::Signed, presence::Presence},
        orchestration::{Which, Work},
    },
    ui::assistant::{
        AGENTS_BOTTOM, AGENTS_HEADING_HEIGHT, ENTRY_LINE_HEIGHT, MenuRow,
        ORCHESTRATION_ENTRY_HEIGHT, SERVERS_ENTRY_HEIGHT, SheetSide,
    },
};

#[cfg(unix)]
use crate::{
    assistant::{MODEL, SEND, ollama, place, transcript},
    codex::CODEX,
    harness::Ui,
    orchestration::{CLAUDE, menu as place_menu, place as place_of, rows},
};

/// The headings of the menu of models, and Orchestrator, top to bottom.
#[cfg(unix)]
fn headings(ui: &mut Ui) -> Option<Vec<String>> {
    let rows = ui.assistant(|assistant, _, _| assistant.menu())?;
    Some(
        rows.into_iter()
            .filter_map(|row| match row {
                MenuRow::Orchestrator => Some("Orchestrator".to_string()),
                MenuRow::Provider(provider) => Some(provider.name().to_string()),
                _ => None,
            })
            .collect(),
    )
}

#[cfg(unix)]
fn open_models(ui: &mut Ui) {
    let model = place(ui, MODEL);
    ui.click(model.0, model.1);
    ui.wait_until("the models", |ui| {
        ui.assistant(|assistant, _, _| assistant.models_are_settled())
    });
}

#[cfg(unix)]
fn close_models(ui: &mut Ui) {
    ui.assistant(|assistant, _, cx| assistant.close_menu(cx));
}

#[cfg(unix)]
fn set(ui: &mut Ui, provider: Provider, presence: Presence) {
    ui.assistant(move |assistant, _, cx| assistant.set_presence(provider, presence, cx));
}

/// The rows of the list of sessions at its bottom, in a window 560 tall:
/// MCP SERVERS over a line and ORCHESTRATION, over the line and Agents.
#[cfg(unix)]
fn entry_y(servers: bool) -> f32 {
    let orchestration =
        560. - AGENTS_BOTTOM - AGENTS_HEADING_HEIGHT - 9. - ORCHESTRATION_ENTRY_HEIGHT / 2.;
    if servers {
        orchestration
            - ORCHESTRATION_ENTRY_HEIGHT / 2.
            - ENTRY_LINE_HEIGHT
            - SERVERS_ENTRY_HEIGHT / 2.
    } else {
        orchestration
    }
}

/// Whether Chat → Add to Chat is greyed out.
#[cfg(unix)]
fn add_to_chat_disabled(ui: &mut Ui) -> bool {
    ui.workspace(|_, _, cx| {
        let menus = cx.get_menus().unwrap_or_default();
        let chat = menus
            .iter()
            .find(|menu| menu.name.as_ref() == "Chat")
            .expect("the Chat menu");
        chat.items
            .iter()
            .find_map(|item| match item {
                OwnedMenuItem::Action { name, disabled, .. } if name == "Add to Chat" => {
                    Some(*disabled)
                }
                _ => None,
            })
            .expect("Add to Chat")
    })
}

/// Each provider that is not set up is gone from what offers it, and
/// Norma's starting places go to what is there.
#[cfg(unix)]
pub fn one_not_set_up_is_not_offered() {
    let mut ui = Ui::new("providers-missing");
    let root = ui.project();
    let server = ollama();
    ui.assistant(|assistant, _, _| {
        assistant.set_claude_program("/bin/sh", &["-c", CLAUDE]);
        assistant.set_ollama_host(&server);
        assistant.set_codex_program("/bin/sh", &["-c", CODEX]);
    });
    ui.open_folders(&[&root]);
    ui.toggle_assistant();

    // Nothing said of them: each is offered.
    open_models(&mut ui);
    assert_eq!(
        headings(&mut ui).unwrap(),
        ["Orchestrator", "Claude Code", "Codex", "Ollama"]
    );
    close_models(&mut ui);

    // Signed out is not missing: Codex keeps its heading, which says so,
    // and every row.
    let rows_of =
        |ui: &mut Ui| ui.assistant(|assistant, _, _| assistant.menu().map(|rows| rows.len()));
    open_models(&mut ui);
    let before = rows_of(&mut ui);
    ui.assistant(|assistant, _, cx| assistant.set_signed(Provider::Codex, Signed::Out, cx));
    ui.screenshot("codex-signed-out-menu");
    assert_eq!(rows_of(&mut ui), before);
    assert_eq!(
        headings(&mut ui).unwrap(),
        ["Orchestrator", "Claude Code", "Codex", "Ollama"]
    );
    close_models(&mut ui);
    ui.assistant(|assistant, _, cx| assistant.set_signed(Provider::Codex, Signed::Unknown, cx));

    // Ollama not set up: not in the menu of models, nor the servers'
    // menu of providers, nor RUNNING AT ONCE.
    set(&mut ui, Provider::Ollama, Presence::Missing);
    open_models(&mut ui);
    ui.screenshot("no-ollama-menu");
    assert_eq!(
        headings(&mut ui).unwrap(),
        ["Orchestrator", "Claude Code", "Codex"]
    );
    close_models(&mut ui);
    let providers = ui.assistant(|assistant, _, _| assistant.servers_providers());
    assert_eq!(providers, [Provider::Claude, Provider::Codex]);
    ui.assistant(|assistant, _, cx| assistant.open_orchestration(cx));
    ui.wait_until("the models", |ui| {
        ui.assistant(|assistant, _, _| assistant.models_are_settled())
    });
    let at_once = ui.assistant(|assistant, _, _| assistant.orchestration_at_once_rows());
    assert_eq!(at_once, [Provider::Claude, Provider::Codex]);
    // Every place starts with no model, whoever is there.
    assert_eq!(rows(&mut ui).unwrap()[1], "Simple tasks · none · none");
    // The menu of a place has no section of Ollama's.
    let (x, y) = place_of(Work::Planner, Which::Default);
    ui.click(x, y);
    let menu = place_menu(&mut ui).expect("the menu of a place");
    assert!(menu.iter().all(|row| !row.contains("qwen")), "{menu:?}");
    assert!(menu.iter().any(|row| row == "Opus 5.5"), "{menu:?}");
    ui.key("escape");
    ui.screenshot("no-ollama-sheet");
    ui.key("escape");

    // Claude Code not set up either: the conversation, in which nothing
    // was said, is Codex's; the places still hold none, and Codex's
    // models are offered for them.
    set(&mut ui, Provider::Claude, Presence::Missing);
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.shown_provider()),
        Some(Provider::Codex)
    );
    open_models(&mut ui);
    assert_eq!(headings(&mut ui).unwrap(), ["Orchestrator", "Codex"]);
    close_models(&mut ui);
    ui.assistant(|assistant, _, cx| assistant.open_orchestration(cx));
    ui.wait_until("the models", |ui| {
        ui.assistant(|assistant, _, _| assistant.models_are_settled())
    });
    ui.screenshot("codex-only-sheet");
    assert_eq!(
        rows(&mut ui).unwrap(),
        [
            "Planner · none · none",
            "Simple tasks · none · none",
            "Looking only · none · none",
            "Medium tasks · none · none",
            "Hard tasks · none · none",
            "Integrator · none · none",
            "Review · none · none",
        ]
    );
    // No Claude Code side, and only Codex's row under RUNNING AT ONCE.
    let sides = ui.assistant(|assistant, _, _| assistant.orchestration_sides());
    assert_eq!(sides, [SheetSide::Norma, SheetSide::Codex]);
    ui.assistant(|assistant, _, cx| assistant.show_orchestration_side(SheetSide::Claude, cx));
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.orchestration_side()),
        Some(SheetSide::Norma)
    );
    assert!(
        ui.assistant(|assistant, _, _| assistant.orchestration_at_once_rows()) == [Provider::Codex]
    );
    let (x, y) = place_of(Work::Medium, Which::Fallback);
    ui.click(x, y);
    let menu = place_menu(&mut ui).expect("the menu of a place");
    assert!(menu.iter().all(|row| row != "Opus 5.5"), "{menu:?}");
    assert!(menu.iter().any(|row| row == "GPT-5.6-Luna"), "{menu:?}");
    ui.key("escape");
    ui.key("escape");

    // The servers' sheet starts no Claude Code: it opens on Codex's,
    // the only provider there, and its menu offers only that.
    ui.assistant(|assistant, _, cx| assistant.open_servers(cx));
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.servers_provider()),
        Some(Provider::Codex)
    );
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.servers_providers()),
        [Provider::Codex]
    );
    ui.assistant(|assistant, window, cx| assistant.close_servers(window, cx));

    // Set up again (it was installed since): offered again.
    set(&mut ui, Provider::Claude, Presence::There);
    open_models(&mut ui);
    assert_eq!(
        headings(&mut ui).unwrap(),
        ["Orchestrator", "Claude Code", "Codex"]
    );
    close_models(&mut ui);
    // Still nothing is greyed out while any is there.
    assert!(!ui.workspace(|workspace, _, _| workspace.no_assistant()));
}

/// With no provider set up the panel says what to install, and nothing
/// that needs one does anything: Send, the menu of models, MCP SERVERS,
/// ORCHESTRATION, Add to Chat. Finding in what was said still opens.
#[cfg(unix)]
pub fn none_set_up() {
    let mut ui = Ui::new("providers-none");
    let root = ui.project();
    ui.open_folders(&[&root]);
    ui.click_row("README.md");
    ui.toggle_assistant();
    assert!(!add_to_chat_disabled(&mut ui));
    let before = place(&mut ui, SEND);

    for provider in [Provider::Claude, Provider::Ollama, Provider::Codex] {
        set(&mut ui, provider, Presence::Missing);
    }
    ui.screenshot("none");
    assert!(ui.workspace(|workspace, _, _| workspace.no_assistant()));
    assert!(add_to_chat_disabled(&mut ui));

    // The message is where it was, and what is typed stays: Enter and
    // Send send nothing.
    assert_eq!(place(&mut ui, SEND), before);
    ui.type_text("hello");
    ui.key("enter");
    let send = place(&mut ui, SEND);
    ui.click(send.0, send.1);
    assert!(transcript(&mut ui).is_empty());
    assert_eq!(ui.assistant(|assistant, _, _| assistant.message()), "hello");
    // No menu of models.
    let model = place(&mut ui, MODEL);
    ui.click(model.0, model.1);
    assert!(ui.assistant(|assistant, _, _| assistant.menu()).is_none());

    // MCP SERVERS and ORCHESTRATION open nothing.
    ui.action(ToggleSessions);
    ui.screenshot("none-sessions");
    ui.click(60., entry_y(true));
    ui.click(60., entry_y(false));
    ui.action(ToggleSessions);
    assert!(
        ui.assistant(|assistant, _, _| assistant.servers_provider())
            .is_none()
    );
    assert!(rows(&mut ui).is_none());

    // Add to Chat gives nothing, from the menu's action or the keys.
    ui.action(AddToChat);
    assert!(
        ui.assistant(|assistant, _, _| assistant.attached_files())
            .is_empty()
    );

    // Find in Chat reads only what was kept: it still opens.
    ui.action(FindInChat);
    assert!(
        ui.assistant(|assistant, _, _| assistant.search_rows())
            .is_some()
    );
    ui.key("escape");

    // Ollama started meanwhile: everything is there again.
    set(&mut ui, Provider::Ollama, Presence::There);
    assert!(!ui.workspace(|workspace, _, _| workspace.no_assistant()));
    assert!(!add_to_chat_disabled(&mut ui));
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.shown_provider()),
        Some(Provider::Ollama)
    );
    ui.action(AddToChat);
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.attached_files())
            .len(),
        1
    );
}
