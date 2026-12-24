//! The switch `Chats | Tasks` at the head of the left panel: the chats as
//! they always were, or the tasks, which were a view of the sidebar, with
//! the count of those not over on its segment.

use norma::ui::{
    layout::{issue_mark_center_x, issues_add_center},
    tasks_pane::LeftList,
};

use crate::harness::{TASKS_LEFT, TASKS_RIGHT, Ui};

fn list(ui: &mut Ui) -> LeftList {
    ui.workspace(|workspace, _, _| workspace.left_list())
}

fn count(ui: &mut Ui) -> usize {
    ui.workspace(|workspace, _, cx| workspace.tasks_count(cx))
}

fn click_spot(ui: &mut Ui, name: &str) {
    let spot = name.to_string();
    let (x, y) = ui
        .workspace(move |workspace, _, _| workspace.project_spot(&spot))
        .unwrap_or_else(|| panic!("nothing painted as {name}"));
    ui.click(x, y);
}

fn new_task(ui: &mut Ui, title: &str) {
    let (x, y) = issues_add_center(TASKS_RIGHT, ui.tasks_top());
    ui.click(x, y);
    assert!(ui.sidebar(|sidebar, _, _| sidebar.issue_input().is_some()));
    ui.type_text(title);
    ui.key("enter");
}

pub fn switch() {
    let mut ui = Ui::new("tasks-switch");
    let store = ui.temp.join("issues");
    ui.workspace(|workspace, _, cx| workspace.use_issues(Some(store.clone()), cx));
    let root = ui.project();
    let docs = ui.docs();
    ui.open_folders(&[&root]);
    ui.workspace(|workspace, window, cx| workspace.toggle_sessions(window, cx));

    // Chats as a window opens: the sessions, and nothing of the tasks.
    assert_eq!(list(&mut ui), LeftList::Chats);
    assert!(ui.workspace(|workspace, _, _| workspace.project_spot("list-tasks").is_some()));
    ui.screenshot("chats");

    // Tasks: the tree of tasks under the switch, read for it.
    click_spot(&mut ui, "list-tasks");
    assert_eq!(list(&mut ui), LeftList::Tasks);
    ui.wait_until("the tasks to be read", |ui| {
        ui.sidebar(|sidebar, _, _| sidebar.issues_known())
    });
    assert_eq!(count(&mut ui), 0);
    new_task(&mut ui, "First");
    new_task(&mut ui, "Second");
    assert_eq!(
        ui.sidebar(|sidebar, _, _| sidebar.issue_rows()),
        ["#2 [Not started] Second", "#1 [Not started] First"]
    );
    // The segment counts those not over.
    assert_eq!(count(&mut ui), 2);
    ui.click(TASKS_LEFT + issue_mark_center_x(), ui.task_row_y(0));
    ui.click(TASKS_LEFT + issue_mark_center_x(), ui.task_row_y(0));
    assert_eq!(
        ui.sidebar(|sidebar, _, _| sidebar.issue_rows()),
        ["#1 [Not started] First", "#2 [Done] Second"]
    );
    assert_eq!(count(&mut ui), 1);
    ui.screenshot("tasks");

    // A click on a task opens its tab, and shows the editor that was
    // hidden.
    ui.toggle_assistant();
    ui.workspace(|workspace, window, cx| workspace.toggle_editor(window, cx));
    assert!(!ui.workspace(|workspace, _, _| workspace.editor_is_open()));
    ui.click(TASKS_LEFT + 120., ui.task_row_y(0));
    assert_eq!(ui.tab_titles(), ["#1 First"]);
    assert!(ui.workspace(|workspace, _, _| workspace.editor_is_open()));
    ui.toggle_assistant();
    ui.screenshot("opened");

    // A task's menu, over the panel, with the cover the workspace draws.
    let at = (TASKS_LEFT + 120., ui.task_row_y(0));
    ui.right_click(at.0, at.1);
    assert!(ui.context_menu().is_some());
    // Hiding the sidebar at the right leaves it be.
    ui.action(norma::app::actions::ToggleSidebar);
    assert!(ui.context_menu().is_some());
    ui.action(norma::app::actions::ToggleSidebar);
    ui.screenshot("menu");
    // Chats puts it away, and the field of a title.
    ui.workspace(|workspace, window, cx| workspace.show_left_list(LeftList::Chats, window, cx));
    assert!(ui.context_menu().is_none());
    click_spot(&mut ui, "list-tasks");
    let (x, y) = issues_add_center(TASKS_RIGHT, ui.tasks_top());
    ui.click(x, y);
    assert!(ui.sidebar(|sidebar, _, _| sidebar.issue_input().is_some()));
    let keyboard = |ui: &mut Ui| {
        ui.workspace(|workspace, window, cx| workspace.tasks_have_keyboard(window, cx))
    };
    assert!(keyboard(&mut ui));
    // Hiding the sidebar at the right leaves the field the keyboard.
    ui.action(norma::app::actions::ToggleSidebar);
    assert!(keyboard(&mut ui));
    ui.action(norma::app::actions::ToggleSidebar);
    click_spot(&mut ui, "list-chats");
    assert_eq!(list(&mut ui), LeftList::Chats);
    assert!(ui.sidebar(|sidebar, _, _| sidebar.issue_input().is_none()));
    assert!(!keyboard(&mut ui));
    // Nothing covers the window then: the switch is clicked at once.
    click_spot(&mut ui, "list-tasks");
    assert_eq!(list(&mut ui), LeftList::Tasks);

    // Hiding the sessions hides it all, and what is open over it; shown
    // again, the choice is as it was.
    ui.right_click(at.0, at.1);
    assert!(ui.context_menu().is_some());
    ui.workspace(|workspace, window, cx| workspace.toggle_sessions(window, cx));
    assert!(ui.context_menu().is_none());
    // The tasks are read for the count with the panel hidden too.
    ui.open_folders(&[&docs]);
    ui.wait_until("the other folder's tasks to be read", |ui| {
        ui.sidebar(|sidebar, _, _| sidebar.issues_known())
    });
    assert_eq!(count(&mut ui), 0);
    ui.open_folders(&[&root]);
    ui.wait_until("the tasks to be counted again", |ui| count(ui) == 1);
    ui.workspace(|workspace, window, cx| workspace.toggle_sessions(window, cx));
    assert_eq!(list(&mut ui), LeftList::Tasks);
    ui.screenshot("again");
}
