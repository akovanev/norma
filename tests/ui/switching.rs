//! The switcher of projects at the head of the sessions: its menu, New
//! project…, the chips of a project's folders, the start screen's cards
//! with nothing open, and the question asked before leaving chats at
//! work.

use std::path::PathBuf;

use norma::ui::workspace::Picker;

use crate::{assistant::said, harness::Ui};

/// The middle of what the switcher painted as `name` in the last frame.
fn spot(ui: &mut Ui, name: &str) -> (f32, f32) {
    ui.draw();
    ui.workspace(|workspace, _, _| workspace.project_spot(name))
        .unwrap_or_else(|| panic!("nothing painted as {name}"))
}

fn click(ui: &mut Ui, name: &str) {
    let (x, y) = spot(ui, name);
    ui.click(x, y);
    ui.draw();
}

fn title(ui: &mut Ui) -> String {
    ui.workspace(|workspace, _, _| workspace.switcher_title())
}

fn chips(ui: &mut Ui) -> Option<Vec<String>> {
    ui.workspace(|workspace, _, _| workspace.project_chips())
}

fn menu(ui: &mut Ui) -> Vec<String> {
    ui.workspace(|workspace, _, _| workspace.project_menu_items())
}

fn roots(ui: &mut Ui) -> Vec<PathBuf> {
    ui.sidebar(|sidebar, _, _| sidebar.tree().roots().to_vec())
}

fn question(ui: &mut Ui) -> Option<String> {
    ui.workspace(|workspace, _, _| workspace.leave_question())
}

pub fn switching() {
    // Wide enough for the sessions, the assistant, the editor and the
    // sidebar side by side.
    let mut ui = Ui::as_started_in("switching", 1500., 800.);
    let project = ui.project();
    let docs = ui.docs();

    // A window starts in No project, with no chips and no projects.
    assert_eq!(title(&mut ui), "No project");
    assert_eq!(chips(&mut ui), None);
    assert_eq!(
        menu(&mut ui),
        ["✓ No project", "New project…", "Open folder…"]
    );

    // Folders opened are projects, the newest opened first.
    ui.open_folders(&[&project]);
    ui.open_folders(&[&docs]);
    assert_eq!(title(&mut ui), "docs");
    assert_eq!(chips(&mut ui), Some(vec!["docs".to_string()]));

    // The menu lists them, the open one ticked; the other is chosen.
    click(&mut ui, "switcher");
    assert!(ui.workspace(|workspace, _, _| workspace.project_menu_is_open()));
    assert_eq!(
        menu(&mut ui),
        [
            "✓ docs",
            "project",
            "No project",
            "New project…",
            "Open folder…"
        ]
    );
    ui.screenshot("menu");
    click(&mut ui, "menu-project-1");
    assert!(!ui.workspace(|workspace, _, _| workspace.project_menu_is_open()));
    assert_eq!(title(&mut ui), "project");
    assert_eq!(roots(&mut ui), std::slice::from_ref(&project));
    // The open one chosen again changes nothing.
    click(&mut ui, "switcher");
    click(&mut ui, "menu-project-0");
    assert_eq!(title(&mut ui), "project");

    // + asks for a folder as Add Folder… does; one added is a chip.
    click(&mut ui, "chip-add");
    assert_eq!(ui.pickers_shown().last(), Some(&Picker::AddFolders));
    ui.workspace(|workspace, window, cx| workspace.add_folders(vec![docs.clone()], window, cx));
    assert_eq!(
        chips(&mut ui),
        Some(vec!["docs".to_string(), "project".to_string()])
    );
    ui.screenshot("chips");
    // × detaches it: out of the project and the tree, still on disk.
    click(&mut ui, "chip-remove-0");
    assert_eq!(chips(&mut ui), Some(vec!["project".to_string()]));
    assert_eq!(roots(&mut ui), std::slice::from_ref(&project));
    assert!(docs.exists());
    // The last one too: the project is left with none.
    click(&mut ui, "chip-remove-0");
    assert_eq!(chips(&mut ui), Some(Vec::new()));
    assert!(roots(&mut ui).is_empty());
    assert_eq!(title(&mut ui), "project");
    ui.workspace(|workspace, window, cx| workspace.add_folders(vec![project.clone()], window, cx));
    assert_eq!(chips(&mut ui), Some(vec!["project".to_string()]));

    // New project…: a blank name is refused, in plain words.
    click(&mut ui, "switcher");
    click(&mut ui, "menu-new");
    assert!(ui.workspace(|workspace, _, _| workspace.new_project_form().is_some()));
    click(&mut ui, "form-create");
    let form = ui.workspace(|workspace, _, _| workspace.new_project_form());
    assert_eq!(form.unwrap().2.as_deref(), Some("A project needs a name."));
    // A folder added names it after itself while nothing was typed.
    click(&mut ui, "form-add-folder");
    assert_eq!(ui.pickers_shown().last(), Some(&Picker::ProjectFolders));
    ui.workspace(|workspace, _, cx| workspace.add_new_project_folders(vec![docs.clone()], cx));
    let form = ui.workspace(|workspace, _, _| workspace.new_project_form());
    assert_eq!(form.unwrap().0, "docs 2");
    // Typed over, it is the name typed.
    for _ in 0.."docs 2".len() {
        ui.key("backspace");
    }
    ui.type_text("Team");
    let form = ui.workspace(|workspace, _, _| workspace.new_project_form());
    assert_eq!(
        form.unwrap(),
        ("Team".to_string(), vec![docs.clone()], None)
    );
    ui.screenshot("new-project");
    click(&mut ui, "form-create");
    assert!(ui.workspace(|workspace, _, _| workspace.new_project_form().is_none()));
    assert_eq!(title(&mut ui), "Team");
    assert_eq!(roots(&mut ui), std::slice::from_ref(&docs));
    assert_eq!(chips(&mut ui), Some(vec!["docs".to_string()]));
    // Escape puts the form away with nothing made.
    click(&mut ui, "switcher");
    click(&mut ui, "menu-new");
    ui.type_text("Nope");
    ui.key("escape");
    assert!(ui.workspace(|workspace, _, _| workspace.new_project_form().is_none()));
    assert_eq!(menu(&mut ui).len(), 3 + 3);

    // No project: nothing open, and the start screen lists the projects.
    click(&mut ui, "switcher");
    click(&mut ui, "menu-none");
    assert_eq!(title(&mut ui), "No project");
    assert_eq!(chips(&mut ui), None);
    assert!(roots(&mut ui).is_empty());
    let cards: Vec<String> = ui.workspace(|workspace, _, _| {
        workspace
            .start_cards()
            .into_iter()
            .map(|card| card.0)
            .collect()
    });
    assert_eq!(cards, ["Team", "project", "docs"]);
    ui.screenshot("start");
    // A card opens its project.
    click(&mut ui, "card-1");
    assert_eq!(title(&mut ui), "project");
    assert_eq!(roots(&mut ui), std::slice::from_ref(&project));

    // While a chat works, leaving asks first, in place.
    ui.assistant(|assistant, _, cx| assistant.hear(vec![said("w/0", "Looking…")], cx));
    assert_eq!(ui.assistant(|assistant, _, _| assistant.working_chats()), 1);
    click(&mut ui, "switcher");
    click(&mut ui, "menu-none");
    assert_eq!(
        question(&mut ui).as_deref(),
        Some("Switch project? A chat is working and will be stopped.")
    );
    assert_eq!(title(&mut ui), "project");
    ui.screenshot("asking");
    // Keep working keeps everything.
    click(&mut ui, "leave-keep");
    assert_eq!(question(&mut ui), None);
    assert_eq!(title(&mut ui), "project");
    assert_eq!(ui.assistant(|assistant, _, _| assistant.working_chats()), 1);
    // Opening folders asks too; Switch goes, and the chat stops.
    ui.open_folders(&[&docs]);
    assert!(question(&mut ui).is_some());
    assert_eq!(title(&mut ui), "project");
    click(&mut ui, "leave-switch");
    assert_eq!(question(&mut ui), None);
    // Of the two projects of just these folders, the one opened last.
    assert_eq!(title(&mut ui), "Team");
    assert_eq!(roots(&mut ui), std::slice::from_ref(&docs));
    assert_eq!(ui.assistant(|assistant, _, _| assistant.working_chats()), 0);
}
