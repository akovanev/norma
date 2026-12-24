//! The rail at the window's right edge: a button for each view of the
//! sidebar at its top, and at its foot those that hide and show the list
//! of sessions, the editor and the panel of terminals.

use std::fs;

use norma::ui::{
    layout::{self, RailButton},
    sidebar::SidebarView,
};

use crate::harness::{SIDEBAR_RIGHT, Ui, WINDOW_HEIGHT, WINDOW_WIDTH, has_git, rail};

const VIEWS: [(RailButton, SidebarView); 4] = [
    (RailButton::Explorer, SidebarView::Explorer),
    (RailButton::Git, SidebarView::Git),
    (RailButton::Search, SidebarView::Search),
    (RailButton::Tasks, SidebarView::Issues),
];

/// Shows the view of `button` in the sidebar, unless it is the one shown
/// (a click on that one would hide the sidebar).
fn show(ui: &mut Ui, button: RailButton) {
    if !ui.rail_entry(button).lit {
        ui.click_rail(button);
    }
    assert_eq!(lit(ui), [button]);
}

/// Which of the views' buttons are lit, from the top down.
fn lit(ui: &mut Ui) -> Vec<RailButton> {
    VIEWS
        .iter()
        .map(|(button, _)| *button)
        .filter(|button| ui.rail_entry(*button).lit)
        .collect()
}

pub fn buttons() {
    let mut ui = Ui::new("rail");
    let sidebar = |ui: &mut Ui| ui.workspace(|workspace, _, _| workspace.sidebar_is_open());
    let view = |ui: &mut Ui| ui.sidebar(|sidebar, _, _| sidebar.view());

    // Where the buttons are: 44 from the window's right edge, the views
    // under the menu bar, the three that hide and show at the bottom.
    assert_eq!(layout::RAIL_WIDTH, 44.);
    assert_eq!(rail(RailButton::Explorer), (WINDOW_WIDTH - 22., 28. + 22.));
    assert_eq!(rail(RailButton::Tasks).1, 28. + 22. + 3. * 36.);
    assert_eq!(
        rail(RailButton::Terminal),
        (WINDOW_WIDTH - 22., WINDOW_HEIGHT - 22.)
    );
    assert_eq!(rail(RailButton::Sessions).1, WINDOW_HEIGHT - 22. - 2. * 36.);

    // It is there with no folder open: the view shown is lit, a click on
    // another shows that one, and nothing counts anything.
    assert!(sidebar(&mut ui));
    assert_eq!(lit(&mut ui), [RailButton::Explorer]);
    ui.click_rail(RailButton::Search);
    assert_eq!(view(&mut ui), SidebarView::Search);
    assert_eq!(lit(&mut ui), [RailButton::Search]);
    ui.click_rail(RailButton::Explorer);
    assert_eq!(view(&mut ui), SidebarView::Explorer);
    for (button, _) in VIEWS {
        assert_eq!(ui.rail_entry(button).count, 0, "{button:?}");
    }
    ui.screenshot("no-folder");

    // A folder with two files changed since its commit, and a place of
    // the scenario's own for its tasks.
    let store = ui.temp.join("issues");
    ui.workspace(|workspace, _, cx| workspace.use_issues(Some(store.clone()), cx));
    let root = ui.project();
    let docs = ui.docs();
    let git = has_git();
    if git {
        ui.git(&root, &["init"]);
        ui.git(&root, &["add", "."]);
        ui.git(&root, &["commit", "-m", "first"]);
        fs::write(root.join("README.md"), "# Norma\n\nchanged\n").unwrap();
        fs::write(root.join("src/new.rs"), "// new\n").unwrap();
    } else {
        println!("     (no git here: its count is not looked at)");
    }
    ui.open_folders(&[&root]);
    ui.click_row("README.md");

    // Each view's button shows the sidebar on that view and is the one
    // lit; the lit one hides the sidebar, and then none is lit; a click
    // on any shows the sidebar again, on that view.
    for (button, shown) in VIEWS {
        // Another than the one shown now.
        let other = if button == RailButton::Explorer {
            RailButton::Search
        } else {
            RailButton::Explorer
        };
        show(&mut ui, other);
        ui.click_rail(button);
        assert!(sidebar(&mut ui), "{button:?}");
        assert_eq!(view(&mut ui), shown);
        assert_eq!(lit(&mut ui), [button]);
        ui.click_rail(button);
        assert!(!sidebar(&mut ui), "{button:?}");
        assert!(lit(&mut ui).is_empty());
        // What it showed is kept while it is hidden.
        assert_eq!(view(&mut ui), shown);
        ui.click_rail(button);
        assert!(sidebar(&mut ui), "{button:?}");
        assert_eq!(view(&mut ui), shown);
        assert_eq!(lit(&mut ui), [button]);
        // Hidden, another button shows it on its own view.
        ui.click_rail(button);
        assert!(!sidebar(&mut ui));
        ui.click_rail(other);
        assert!(sidebar(&mut ui));
        assert_eq!(lit(&mut ui), [other]);
    }
    // The keys and the menu still hide and show it, whatever is lit.
    ui.action(norma::app::actions::ToggleSidebar);
    assert!(!sidebar(&mut ui) && lit(&mut ui).is_empty());
    ui.action(norma::app::actions::ToggleSidebar);
    assert_eq!(lit(&mut ui), [RailButton::Explorer]);

    // Source Control counts the changed files in a badge.
    if git {
        ui.wait_until("the changed files to be counted", |ui| {
            ui.rail_entry(RailButton::Git).count == 2
        });
    }
    // Tasks counts those not over.
    ui.click_rail(RailButton::Tasks);
    ui.wait_until("the tasks to be read", |ui| {
        ui.sidebar(|sidebar, _, _| sidebar.issues_known())
    });
    assert_eq!(ui.rail_entry(RailButton::Tasks).count, 0);
    for title in ["First task", "Second task"] {
        let (x, y) = layout::issues_add_center(SIDEBAR_RIGHT, true);
        ui.click(x, y);
        ui.type_text(title);
        ui.key("enter");
    }
    assert_eq!(ui.rail_entry(RailButton::Tasks).count, 2);
    assert_eq!(ui.rail_entry(RailButton::Explorer).count, 0);
    assert_eq!(ui.rail_entry(RailButton::Search).count, 0);
    ui.screenshot("counts");
    // The counts are there while the sidebar is hidden too, and the
    // tasks of what is opened then are read for theirs.
    ui.click_rail(RailButton::Tasks);
    assert!(!sidebar(&mut ui));
    assert_eq!(ui.rail_entry(RailButton::Tasks).count, 2);
    ui.open_folders(&[&docs]);
    ui.wait_until("the other folder's tasks to be read", |ui| {
        ui.sidebar(|sidebar, _, _| sidebar.issues_known())
    });
    assert_eq!(ui.rail_entry(RailButton::Tasks).count, 0);
    ui.open_folders(&[&root]);
    ui.wait_until("the tasks to be counted again", |ui| {
        ui.rail_entry(RailButton::Tasks).count == 2
    });
    assert!(!sidebar(&mut ui));
    ui.screenshot("hidden-sidebar");
    ui.click_rail(RailButton::Explorer);
    ui.click_row("README.md");

    // The three at the foot hide and show their parts, and their icons
    // follow: filled while the part is shown, outlined while it is not.
    let filled = |ui: &mut Ui, button| {
        let entry = ui.rail_entry(button);
        assert_eq!(entry.lit, !entry.icon.ends_with("-off.svg"), "{entry:?}");
        // What a click would do is said under the mouse.
        let verb = if entry.lit { "Hide" } else { "Show" };
        assert!(entry.hint.starts_with(verb), "{entry:?}");
        entry.lit
    };
    let sessions = |ui: &mut Ui| ui.workspace(|workspace, _, _| workspace.sessions_are_open());
    assert!(!sessions(&mut ui) && !filled(&mut ui, RailButton::Sessions));
    assert_eq!(
        ui.rail_entry(RailButton::Sessions).icon,
        "icons/panel-left-off.svg"
    );
    ui.click_rail(RailButton::Sessions);
    assert!(sessions(&mut ui) && filled(&mut ui, RailButton::Sessions));
    assert_eq!(
        ui.rail_entry(RailButton::Sessions).icon,
        "icons/panel-left.svg"
    );
    ui.click_rail(RailButton::Sessions);
    assert!(!sessions(&mut ui) && !filled(&mut ui, RailButton::Sessions));

    // The panel of terminals ends where the rail begins: its button is
    // where it was while the panel is shown.
    let terminal = |ui: &mut Ui| ui.terminals(|terminals, _, _| terminals.is_open());
    // A plain shell, never the one of whoever runs the test.
    ui.terminals(|terminals, _, _| terminals.set_program("/bin/sh", &[]));
    assert!(!terminal(&mut ui) && !filled(&mut ui, RailButton::Terminal));
    ui.click_rail(RailButton::Terminal);
    assert!(terminal(&mut ui) && filled(&mut ui, RailButton::Terminal));
    assert_eq!(
        ui.rail_entry(RailButton::Terminal).icon,
        "icons/panel-bottom.svg"
    );
    ui.screenshot("terminal");
    ui.click_rail(RailButton::Terminal);
    assert!(!terminal(&mut ui) && !filled(&mut ui, RailButton::Terminal));

    // The editor is hidden only while the assistant is there to take its
    // room (the harness hid it): until then its button does nothing.
    let editor = |ui: &mut Ui| ui.workspace(|workspace, _, _| workspace.editor_is_open());
    assert!(editor(&mut ui) && filled(&mut ui, RailButton::Editor));
    ui.click_rail(RailButton::Editor);
    assert!(editor(&mut ui) && filled(&mut ui, RailButton::Editor));
    ui.toggle_assistant();
    ui.click_rail(RailButton::Editor);
    assert!(!editor(&mut ui) && !filled(&mut ui, RailButton::Editor));
    assert_eq!(
        ui.rail_entry(RailButton::Editor).icon,
        "icons/panel-center-off.svg"
    );
    // The rail is where it was with the editor hidden, and its buttons
    // do as before.
    ui.screenshot("editor-hidden");
    ui.click_rail(RailButton::Git);
    assert_eq!(lit(&mut ui), [RailButton::Git]);
    assert!(!editor(&mut ui));
    ui.click_rail(RailButton::Editor);
    assert!(editor(&mut ui) && filled(&mut ui, RailButton::Editor));
    assert_eq!(ui.tabs(), ["README.md"]);
    ui.screenshot("all");
}
