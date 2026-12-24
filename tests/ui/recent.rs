//! What was opened lately: listed in File → Open Recent and opened again
//! from it; with nothing open, the projects are cards where the text
//! would be.

use crate::harness::EDITOR_LEFT;
use std::{fs, path::Path};

use norma::{
    app::actions::{ClearRecent, OpenRecent},
    model::recent::{Entry, Recent, Store},
    ui::{
        layout,
        recent::{RECENT_LEFT, start_card_center_y},
    },
};

use crate::harness::{Ui, menu_titles};

pub fn opened_again() {
    let mut ui = Ui::new("recent");
    let project = ui.project();
    let docs = ui.docs();
    let temp = ui.temp.clone();
    // Nothing opened yet.
    assert!(recent(&mut ui).is_empty());
    ui.screenshot("nothing-yet");

    // What is opened goes on top, each once.
    ui.open_folders(&[&project]);
    ui.open_folders(&[&docs]);
    assert_eq!(
        recent(&mut ui),
        [Entry::Folders(vec![docs.clone()]), folders(&project)]
    );
    ui.open_folders(&[&project]);
    // A folder added to the open one is not something opened.
    ui.workspace(|workspace, window, cx| workspace.add_folders(vec![docs.clone()], window, cx));
    assert_eq!(recent(&mut ui), [folders(&project), folders(&docs)]);

    // With nothing open, the projects they were opened as are cards where
    // the text would be, the newest opened first.
    close_everything(&mut ui);
    assert!(ui.rows().is_empty());
    let cards: Vec<String> = ui.workspace(|workspace, _, _| {
        workspace
            .start_cards()
            .into_iter()
            .map(|card| card.0)
            .collect()
    });
    assert_eq!(cards, ["project", "docs"]);
    ui.screenshot("listed");

    // A click on one opens it again, and puts it on top of the list.
    ui.click(
        EDITOR_LEFT + RECENT_LEFT + 20.,
        start_card_center_y(1, true),
    );
    assert_eq!(ui.rows(), ["docs", "guide.md"]);
    assert_eq!(recent(&mut ui), [folders(&docs), folders(&project)]);
    // The list is not shown while something is open.
    ui.screenshot("opened");

    // Saving the folders as a workspace counts as opening it.
    let team = temp.join("team.norma-workspace");
    ui.workspace(|workspace, window, cx| workspace.save_workspace(team.clone(), window, cx))
        .unwrap();
    assert_eq!(
        recent(&mut ui),
        [
            Entry::Workspace(team.clone()),
            folders(&docs),
            folders(&project)
        ]
    );

    // The menu lists them too, under the items that were there before.
    let names = recent_menu(&mut ui);
    assert_eq!(names.len(), 4, "{names:?}");
    assert!(names[0].ends_with("team.norma-workspace"), "{names:?}");
    assert!(names[2].ends_with("project"), "{names:?}");
    assert_eq!(names[3], "Clear Recently Opened");

    // The third of them, from the menu.
    let (_, file_title_x, _) = menu_titles();
    ui.click(file_title_x, layout::MENU_BAR_CENTER_Y);
    ui.screenshot("menu");
    ui.click(file_title_x + 20., recent_menu_y(2));
    assert_eq!(ui.open_menu(), None);
    assert_eq!(ui.workspace_file(), None);
    assert_eq!(ui.rows().first().map(String::as_str), Some("project"));
    assert_eq!(recent(&mut ui)[0], folders(&project));

    // The workspace, as the menu does it.
    ui.action(OpenRecent {
        entry: Entry::Workspace(team.clone()),
    });
    assert_eq!(ui.workspace_file(), Some(team.clone()));
    assert_eq!(recent(&mut ui)[0], Entry::Workspace(team.clone()));

    // One that is no longer there is taken out of the list, and what is
    // open stays open.
    fs::remove_dir_all(&docs).unwrap();
    ui.action(OpenRecent {
        entry: folders(&docs),
    });
    assert_eq!(ui.workspace_file(), Some(team.clone()));
    assert_eq!(
        recent(&mut ui),
        [Entry::Workspace(team.clone()), folders(&project)]
    );

    // And the list can be forgotten.
    ui.action(ClearRecent);
    assert!(recent(&mut ui).is_empty());
    assert_eq!(recent_menu(&mut ui), ["Clear Recently Opened"]);
}

pub fn kept_between_runs() {
    let mut ui = Ui::new("recent-kept");
    let project = ui.project();
    let docs = ui.docs();
    let file = ui.temp.join("app/recent.json");
    let team = ui.temp.join("team.norma-workspace");
    let mut kept = Recent::default();
    kept.add(Entry::Workspace(team.clone()));
    kept.add(folders(&docs));
    Store::new(file.clone()).save(1, &kept).unwrap();

    // A folder opened before what was kept has been read, as one named on
    // the command line is, goes on top of it; nothing kept is lost.
    ui.workspace(|workspace, window, cx| {
        workspace.use_recent(Some(file.clone()), cx);
        workspace.open_folders(vec![project.clone()], window, cx);
    });
    let expected = [
        folders(&project),
        folders(&docs),
        Entry::Workspace(team.clone()),
    ];
    assert_eq!(recent(&mut ui), expected);
    assert_eq!(Store::new(file.clone()).load().entries(), expected);
    assert_eq!(recent_menu(&mut ui).len(), 4);

    // What is opened from now on is written too.
    ui.open_folders(&[&docs]);
    let read = Store::new(file.clone()).load();
    assert_eq!(read.entries()[0], folders(&docs));
    assert_eq!(read.entries().len(), 3);
}

/// Where in the File menu the entry at `index` of Open Recent is: under
/// its name, which is under the separator that follows Save Workspace As….
fn recent_menu_y(index: usize) -> f32 {
    235. + 8. + 29. * (index as f32 + 2.)
}

fn folders(folder: &Path) -> Entry {
    Entry::Folders(vec![folder.to_path_buf()])
}

fn recent(ui: &mut Ui) -> Vec<Entry> {
    ui.workspace(|workspace, _, _| workspace.recent().to_vec())
}

/// The names of the items of File → Open Recent.
fn recent_menu(ui: &mut Ui) -> Vec<String> {
    let menus = ui.cx.update(|cx| cx.get_menus()).unwrap();
    let file = menus.iter().find(|menu| menu.name == "File").unwrap();
    let submenu = file
        .items
        .iter()
        .find_map(|item| match item {
            gpui::OwnedMenuItem::Submenu(submenu) if submenu.name == "Open Recent" => Some(submenu),
            _ => None,
        })
        .expect("Open Recent");
    submenu
        .items
        .iter()
        .filter_map(|item| match item {
            gpui::OwnedMenuItem::Action { name, .. } => Some(name.to_string()),
            _ => None,
        })
        .collect()
}

/// Takes every folder out, which leaves nothing open.
fn close_everything(ui: &mut Ui) {
    ui.workspace(|workspace, _, cx| {
        let roots: Vec<_> = workspace
            .sidebar()
            .read(cx)
            .tree()
            .rows()
            .iter()
            .filter(|row| row.depth == 0)
            .map(|row| row.root)
            .collect();
        workspace.sidebar().clone().update(cx, |sidebar, cx| {
            for root in roots {
                sidebar.remove_folder(root, cx);
            }
        });
    });
}
