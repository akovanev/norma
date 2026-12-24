//! The tasks (issues in the code), in the left panel under the switch's
//! Tasks (`Ui::show_tasks`): making them, their status, the context menu,
//! and keeping them for what is open; and a task in a tab of the editor,
//! its summary and its description folded away.

use norma::ui::{
    editor::issue_view::{IssuePart, IssueRequest},
    issues_view::IssueFor,
    layout::{
        SESSIONS_WIDTH, issue_fold_center_x, issue_mark_center_x, issues_add_center,
        issues_new_epic_center, issues_sort_center, nested_issue_mark_center_x,
        subtask_mark_center_x,
    },
    tasks_pane::LeftList,
};

use crate::harness::{TASKS_LEFT, TASKS_RIGHT, Ui, has_git, shortcut};

/// The left edge of the editor: the tasks are in the left panel, which is
/// shown, and the sidebar at the right hidden (`Ui::show_tasks`).
const EDITOR_LEFT: f32 = crate::harness::EDITOR_LEFT + SESSIONS_WIDTH;

fn rows(ui: &mut Ui) -> Vec<String> {
    ui.sidebar(|sidebar, _, _| sidebar.issue_rows())
}

/// Draws until the issues of what is open are read.
fn read(ui: &mut Ui) {
    ui.wait_until("the issues to be read", |ui| {
        ui.sidebar(|sidebar, _, _| sidebar.issues_known())
    });
}

fn click_add(ui: &mut Ui) {
    let (x, y) = issues_add_center(TASKS_RIGHT, ui.tasks_top());
    ui.click(x, y);
}

fn new_issue(ui: &mut Ui, title: &str) {
    click_add(ui);
    assert!(ui.sidebar(|sidebar, _, _| sidebar.issue_input().is_some()));
    ui.type_text(title);
    ui.key("enter");
}

pub fn keeping_issues() {
    let mut ui = Ui::new("issues");
    // A place of the scenario's own, never the user's.
    let store = ui.temp.join("issues");
    ui.workspace(|workspace, _, cx| workspace.use_issues(Some(store.clone()), cx));
    let root = ui.project();
    let docs = ui.docs();

    // With nothing open they are No project's, kept apart from any
    // project's.
    ui.show_tasks();
    assert_eq!(
        ui.workspace(|workspace, _, _| workspace.left_list()),
        LeftList::Tasks
    );
    read(&mut ui);
    new_issue(&mut ui, "Loose");
    assert_eq!(rows(&mut ui), ["#1 [Not started] Loose"]);
    ui.screenshot("nothing-open");

    ui.open_folders(&[&root]);
    read(&mut ui);
    assert!(rows(&mut ui).is_empty());
    ui.screenshot("none-yet");

    // Typed in the field over the list; the newest is first and selected.
    new_issue(&mut ui, "First task");
    assert_eq!(rows(&mut ui), ["#1 [Not started] First task"]);
    assert!(ui.sidebar(|sidebar, _, _| sidebar.issue_input().is_none()));
    click_add(&mut ui);
    ui.type_text("Second");
    ui.screenshot("typing");
    ui.key("enter");
    assert_eq!(
        rows(&mut ui),
        ["#2 [Not started] Second", "#1 [Not started] First task"]
    );
    assert_eq!(
        ui.sidebar(|sidebar, _, _| sidebar.selected_issue()),
        Some("#2".to_string())
    );

    // A blank title, and Escape, put the field away and make nothing.
    click_add(&mut ui);
    ui.type_text("   ");
    ui.key("enter");
    assert!(ui.sidebar(|sidebar, _, _| sidebar.issue_input().is_none()));
    click_add(&mut ui);
    ui.type_text("Never");
    ui.key("escape");
    assert!(ui.sidebar(|sidebar, _, _| sidebar.issue_input().is_none()));
    assert_eq!(rows(&mut ui).len(), 2);

    // A click on a row selects it.
    ui.click(TASKS_LEFT + 120., ui.task_row_y(1));
    assert_eq!(
        ui.sidebar(|sidebar, _, _| sidebar.selected_issue()),
        Some("#1".to_string())
    );

    // A click on the mark moves it on: in progress, then done, which goes
    // after those with something left to do.
    let mark = TASKS_LEFT + issue_mark_center_x();
    ui.click(mark, ui.task_row_y(0));
    assert_eq!(
        rows(&mut ui),
        ["#2 [In progress] Second", "#1 [Not started] First task"]
    );
    // The row was not selected by it.
    assert_eq!(
        ui.sidebar(|sidebar, _, _| sidebar.selected_issue()),
        Some("#1".to_string())
    );
    ui.click(mark, ui.task_row_y(0));
    assert_eq!(
        rows(&mut ui),
        ["#1 [Not started] First task", "#2 [Done] Second"]
    );
    assert_eq!(ui.sidebar(|sidebar, _, _| sidebar.issue_count()), 1);

    // The context menu: the statuses, Rename and Delete.
    let at = (TASKS_LEFT + 120., ui.task_row_y(0));
    ui.right_click(at.0, at.1);
    assert_eq!(
        ui.context_menu(),
        Some(vec![
            "Not started",
            "In progress",
            "Done",
            "Closed",
            "-",
            "Rename…",
            "Delete",
            "-",
            "New Subtask…",
            "New Chat from Task"
        ])
    );
    ui.screenshot("menu");
    ui.click_context_item(at, 1, 0);
    assert!(ui.context_menu().is_none());
    assert_eq!(
        rows(&mut ui),
        ["#1 [In progress] First task", "#2 [Done] Second"]
    );
    ui.right_click(at.0, at.1);
    ui.click_context_item(at, 4, 1);
    assert_eq!(
        ui.sidebar(|sidebar, _, _| sidebar
            .issue_input()
            .map(|input| input.field.text().to_string())),
        Some("First task".to_string())
    );
    ui.type_text(" renamed");
    ui.key("enter");
    assert_eq!(
        rows(&mut ui),
        ["#1 [In progress] First task renamed", "#2 [Done] Second"]
    );
    // Closed, from the menu of the second row.
    let second = (TASKS_LEFT + 120., ui.task_row_y(1));
    ui.right_click(second.0, second.1);
    ui.click_context_item(second, 3, 0);
    assert_eq!(
        rows(&mut ui),
        ["#1 [In progress] First task renamed", "#2 [Closed] Second"]
    );
    ui.screenshot("list");

    // Another folder has issues of its own: none.
    ui.open_folders(&[&docs]);
    read(&mut ui);
    assert!(rows(&mut ui).is_empty());
    // Opened again, the folder's are read back from where they are kept.
    ui.open_folders(&[&root]);
    read(&mut ui);
    assert_eq!(
        rows(&mut ui),
        ["#1 [In progress] First task renamed", "#2 [Closed] Second"]
    );

    // Deleted (what the dialog's Delete does), and gone for good.
    let id = ui.sidebar(|sidebar, _, _| sidebar.issue_id(1)).unwrap();
    ui.sidebar(|sidebar, _, cx| sidebar.delete_issue(&id, cx));
    assert_eq!(rows(&mut ui), ["#1 [In progress] First task renamed"]);
    ui.open_folders(&[&docs]);
    read(&mut ui);
    ui.open_folders(&[&root]);
    read(&mut ui);
    assert_eq!(rows(&mut ui), ["#1 [In progress] First task renamed"]);

    // A folder added is the project's: what is open is not left, and the
    // issues stay where they are kept, the project's.
    ui.workspace(|workspace, window, cx| workspace.add_folders(vec![docs.clone()], window, cx));
    read(&mut ui);
    assert_eq!(rows(&mut ui), ["#1 [In progress] First task renamed"]);
    new_issue(&mut ui, "Both");
    let both = [
        "#2 [Not started] Both",
        "#1 [In progress] First task renamed",
    ];
    assert_eq!(rows(&mut ui), both);
    // The other folder alone is a project of its own, and the two
    // together are the first project, which has them.
    ui.open_folders(&[&docs]);
    read(&mut ui);
    assert!(rows(&mut ui).is_empty());
    ui.open_folders(&[&root, &docs]);
    read(&mut ui);
    assert_eq!(rows(&mut ui), both);

    // A folder removed is the project's no more, and the issues stay.
    ui.workspace(|workspace, _, cx| {
        workspace.sidebar().update(cx, |sidebar, cx| {
            let root = sidebar
                .tree()
                .rows()
                .iter()
                .find(|row| row.depth == 0 && row.path == docs)
                .unwrap()
                .root;
            sidebar.remove_folder(root, cx);
        });
    });
    read(&mut ui);
    assert_eq!(rows(&mut ui), both);
    ui.open_folders(&[&docs]);
    read(&mut ui);
    ui.open_folders(&[&root]);
    read(&mut ui);
    assert_eq!(rows(&mut ui), both);

    // No project's are its own, as they were.
    ui.workspace(|workspace, window, cx| workspace.switch_project(None, window, cx));
    read(&mut ui);
    assert_eq!(rows(&mut ui), ["#1 [Not started] Loose"]);
}

/// What the tab of the task shown shows, once it has been made.
fn shown_lines(ui: &mut Ui) -> Vec<String> {
    ui.wait_until("the task to be drawn", |ui| {
        ui.editor(|editor, _, _| editor.issue_lines())
            .is_some_and(|lines| !lines.is_empty())
    });
    ui.editor(|editor, _, _| editor.issue_lines()).unwrap()
}

fn editing(ui: &mut Ui) -> Option<String> {
    ui.editor(|editor, _, cx| editor.issue_editing(cx))
}

fn editing_part(ui: &mut Ui) -> Option<IssuePart> {
    ui.editor(|editor, _, _| editor.issue_editing_part())
}

fn field_focused(ui: &mut Ui) -> bool {
    ui.workspace(|workspace, window, cx| {
        workspace.editor().read(cx).issue_field_focused(window, cx)
    })
}

fn shown(ui: &mut Ui) -> Option<String> {
    ui.editor(|editor, _, _| editor.issue_shown())
}

fn description_open(ui: &mut Ui) -> Option<bool> {
    ui.editor(|editor, _, _| editor.issue_description_open())
}

fn updated(ui: &mut Ui) -> u64 {
    ui.editor(|editor, _, _| editor.issue_updated()).unwrap()
}

/// Lets the clock of the wall go on, so that a change made next is
/// later than the last.
fn tick() {
    std::thread::sleep(std::time::Duration::from_millis(5));
}

/// Clicks the button `name` of the tab of the task shown.
fn click_head(ui: &mut Ui, name: &str) {
    ui.draw();
    let (x, y) = ui
        .editor(|editor, _, _| editor.issue_button(name))
        .unwrap_or_else(|| panic!("no button {name} in the tab"));
    ui.click(x, y);
}

/// Where the field being edited was painted: left, top, bottom.
fn field_bounds(ui: &mut Ui) -> (f32, f32, f32) {
    ui.draw();
    let bounds = ui
        .editor(|editor, _, _| editor.issue_spot_bounds("field"))
        .expect("no field");
    (
        f32::from(bounds.left()),
        f32::from(bounds.top()),
        f32::from(bounds.bottom()),
    )
}

/// A press in the head of the tab, beside its status: the keyboard goes to
/// the tab's body, away from a field.
fn click_beside_status(ui: &mut Ui) {
    ui.draw();
    let (_, y) = ui
        .editor(|editor, _, _| editor.issue_button("status"))
        .unwrap();
    ui.click(EDITOR_LEFT + 260., y);
}

pub fn issue_tabs() {
    let mut ui = Ui::new("issue-tabs");
    let store = ui.temp.join("issues");
    ui.workspace(|workspace, _, cx| workspace.use_issues(Some(store.clone()), cx));
    let root = ui.project();
    let docs = ui.docs();
    ui.open_folders(&[&root]);
    ui.show_tasks();
    read(&mut ui);
    new_issue(&mut ui, "First task");
    new_issue(&mut ui, "Second");
    assert_eq!(
        rows(&mut ui),
        ["#2 [Not started] Second", "#1 [Not started] First task"]
    );
    assert!(ui.tab_titles().is_empty());
    // The editor hidden, as it may be (the assistant then has its room).
    ui.toggle_assistant();
    ui.workspace(|workspace, window, cx| workspace.toggle_editor(window, cx));
    assert!(!ui.workspace(|workspace, _, _| workspace.editor_is_open()));

    // A click on a row opens the task in a tab, and shows the editor.
    ui.click(TASKS_LEFT + 120., ui.task_row_y(1));
    assert_eq!(ui.tab_titles(), ["#1 First task"]);
    assert!(ui.workspace(|workspace, _, _| workspace.editor_is_open()));
    // The assistant hidden again, for the room.
    ui.toggle_assistant();
    assert_eq!(
        ui.sidebar(|sidebar, _, _| sidebar.selected_issue()),
        Some("#1".to_string())
    );
    assert_eq!(
        shown(&mut ui).as_deref(),
        Some("#1 [Not started] First task")
    );
    // Its summary, none yet, and its description folded away under its
    // heading.
    assert_eq!(
        shown_lines(&mut ui),
        [
            "== Summary",
            "!No summary. Click Edit to write one.",
            "== Description"
        ]
    );
    assert_eq!(description_open(&mut ui), Some(false));
    assert_eq!(editing(&mut ui), None);
    assert_eq!(
        ui.editor(|editor, _, _| editor.issue_updated_label())
            .as_deref(),
        Some("Updated just now")
    );
    ui.screenshot("new-task");

    // Edit the summary: its Markdown in a field under its heading, with
    // the keyboard. The description's Edit is greyed meanwhile.
    click_head(&mut ui, "summary-edit");
    assert_eq!(editing_part(&mut ui), Some(IssuePart::Summary));
    assert_eq!(editing(&mut ui).as_deref(), Some(""));
    assert!(field_focused(&mut ui));
    assert_eq!(
        shown_lines(&mut ui),
        ["== Summary [editing]", "== Description"]
    );
    click_head(&mut ui, "description-edit");
    assert_eq!(editing_part(&mut ui), Some(IssuePart::Summary));
    assert_eq!(description_open(&mut ui), Some(false));
    ui.editor(|editor, window, cx| editor.type_in_issue("Короткий **итог** ✓", window, cx));
    ui.screenshot("editing-summary");

    // Cmd/Ctrl+S with the keyboard in the tab, not the field, keeps it.
    click_beside_status(&mut ui);
    assert!(!field_focused(&mut ui));
    let before = updated(&mut ui);
    tick();
    ui.key(shortcut('s'));
    assert_eq!(editing(&mut ui), None);
    let summary = "Короткий **итог** ✓";
    assert_eq!(
        ui.editor(|editor, _, _| editor.issue_summary()).as_deref(),
        Some(summary)
    );
    assert!(updated(&mut ui) > before);
    ui.wait_until("the summary to be drawn", |ui| {
        shown_lines(ui) == ["== Summary", "Короткий итог ✓", "== Description"]
    });
    // The description stays folded away.
    assert_eq!(description_open(&mut ui), Some(false));
    ui.screenshot("summary");

    // A click on its heading shows it; another folds it away again.
    click_head(&mut ui, "description-toggle");
    assert_eq!(description_open(&mut ui), Some(true));
    assert_eq!(
        shown_lines(&mut ui),
        [
            "== Summary",
            "Короткий итог ✓",
            "== Description",
            "!No description. Click Edit to write one."
        ]
    );
    click_head(&mut ui, "description-toggle");
    assert_eq!(description_open(&mut ui), Some(false));

    // Its Edit shows it, and the summary's Edit is greyed meanwhile.
    click_head(&mut ui, "description-edit");
    assert_eq!(description_open(&mut ui), Some(true));
    assert_eq!(editing_part(&mut ui), Some(IssuePart::Description));
    assert!(field_focused(&mut ui));
    click_head(&mut ui, "summary-edit");
    assert_eq!(editing_part(&mut ui), Some(IssuePart::Description));
    // Not folded away while it is edited.
    click_head(&mut ui, "description-toggle");
    assert_eq!(description_open(&mut ui), Some(true));
    assert!(editing(&mut ui).is_some());

    // Typed with the keys and as the system hands over letters of any
    // script.
    let (left, top, _) = field_bounds(&mut ui);
    ui.click(left + 11., top + 14.);
    assert!(field_focused(&mut ui));
    ui.editor(|editor, window, cx| editor.type_in_issue("# Заголовок", window, cx));
    ui.key("enter");
    ui.key("enter");
    ui.type_text("Plain text");
    ui.key("enter");
    ui.key("enter");
    ui.editor(|editor, window, cx| editor.type_in_issue("- one\n- `two`", window, cx));
    let text = "# Заголовок\n\nPlain text\n\n- one\n- `two`";
    assert_eq!(editing(&mut ui).as_deref(), Some(text));
    // Undo and redo are the field's own; Find does nothing there.
    ui.key(shortcut('z'));
    assert_eq!(
        editing(&mut ui).as_deref(),
        Some("# Заголовок\n\nPlain text\n\n")
    );
    ui.key(shortcut('Z'));
    assert_eq!(editing(&mut ui).as_deref(), Some(text));
    ui.key(shortcut('f'));
    assert_eq!(editing(&mut ui).as_deref(), Some(text));
    // The arrows and Shift select, and Backspace takes it.
    ui.key("shift-left");
    ui.key("shift-left");
    ui.key("backspace");
    assert_eq!(
        editing(&mut ui).as_deref(),
        Some("# Заголовок\n\nPlain text\n\n- one\n- `tw")
    );
    ui.type_text("o`");
    assert_eq!(editing(&mut ui).as_deref(), Some(text));
    ui.screenshot("editing");

    // Save keeps it, in the task and where the tasks are kept, and the
    // tab draws it under the summary.
    let before = updated(&mut ui);
    tick();
    click_head(&mut ui, "description-save");
    assert_eq!(editing(&mut ui), None);
    assert_eq!(
        ui.editor(|editor, _, _| editor.issue_description())
            .as_deref(),
        Some(text)
    );
    assert!(updated(&mut ui) > before);
    ui.wait_until("the description to be drawn", |ui| {
        shown_lines(ui)
            == [
                "== Summary",
                "Короткий итог ✓",
                "== Description",
                "# Заголовок",
                "Plain text",
                "- one\n- two",
            ]
    });
    ui.screenshot("described");

    // Escape drops what was typed.
    click_head(&mut ui, "description-edit");
    assert_eq!(editing(&mut ui).as_deref(), Some(text));
    ui.type_text(" never");
    ui.key("escape");
    assert_eq!(editing(&mut ui), None);
    assert_eq!(
        ui.editor(|editor, _, _| editor.issue_description())
            .as_deref(),
        Some(text)
    );
    // Cancel too.
    click_head(&mut ui, "description-edit");
    ui.type_text(" never");
    click_head(&mut ui, "description-cancel");
    assert_eq!(editing(&mut ui), None);
    // Cmd/Ctrl+S keeps it, as Save does.
    click_head(&mut ui, "description-edit");
    ui.type_text("!");
    ui.key(shortcut('s'));
    assert_eq!(editing(&mut ui), None);
    let text = format!("{text}!");
    assert_eq!(
        ui.editor(|editor, _, _| editor.issue_description()),
        Some(text.clone())
    );

    // A press in the field puts the caret there and leaves it the
    // keyboard; one in the head takes it, one in the margin gives it back.
    click_head(&mut ui, "description-edit");
    let (left, top, _) = field_bounds(&mut ui);
    let first_row = top + 18.;
    ui.click(left + 11., first_row);
    assert!(field_focused(&mut ui));
    ui.type_text("X");
    let typed = editing(&mut ui).unwrap();
    assert!(typed.starts_with("X# Заголовок"), "{typed:?} {top}");
    click_beside_status(&mut ui);
    assert!(!field_focused(&mut ui));
    ui.click(left + 10., top + 3.);
    assert!(field_focused(&mut ui));

    // Cmd/Ctrl+W, with the keyboard in the field or elsewhere in the tab,
    // closes nothing and drops nothing: the field has the keyboard back.
    ui.key(shortcut('w'));
    click_beside_status(&mut ui);
    ui.key(shortcut('w'));
    assert_eq!(ui.tab_titles(), ["#1 First task"]);
    assert!(editing(&mut ui).unwrap().starts_with("X# Заголовок"));
    assert!(field_focused(&mut ui));
    // Escape with the keyboard elsewhere in the tab puts it away.
    click_beside_status(&mut ui);
    ui.key("escape");
    assert_eq!(editing(&mut ui), None);

    // A Save while the tasks are being read again is refused, and says
    // so, until what is typed changes or they have been read.
    let first = ui.sidebar(|sidebar, _, _| sidebar.issue_id(1)).unwrap();
    click_head(&mut ui, "description-edit");
    ui.type_text("?");
    let refused = |ui: &mut Ui| ui.editor(|editor, _, cx| editor.issue_save_refused(cx));
    // The tasks are read again (as when the sidebar is given a place),
    // and the tab's Save heard before they are (all in one go: they are
    // read by the time the window is next drawn); then, maybe, something
    // typed. What the tab says before and after.
    let reread_and_save = |ui: &mut Ui, then_type: bool| {
        let (store, id) = (store.clone(), first.clone());
        ui.workspace(move |workspace, window, cx| {
            let editor = workspace.editor().clone();
            let text = editor.read(cx).issue_editing(cx).unwrap();
            workspace.sidebar().update(cx, |sidebar, cx| {
                sidebar.use_issues(Some(store), cx);
                sidebar.issue_requested(&IssueRequest::Describe { id, text }, cx);
            });
            editor.update(cx, |editor, cx| {
                let before = editor.issue_save_refused(cx);
                if then_type {
                    editor.type_in_issue("?", window, cx);
                }
                (before, editor.issue_save_refused(cx))
            })
        })
    };
    assert_eq!(reread_and_save(&mut ui, true), (true, false));
    read(&mut ui);
    assert_eq!(reread_and_save(&mut ui, false), (true, true));
    read(&mut ui);
    assert!(!refused(&mut ui));
    assert_eq!(editing(&mut ui), Some(format!("{text}??")));
    ui.key("escape");
    assert_eq!(editing(&mut ui), None);

    // A text taller than the field scrolls: to the caret as it is typed,
    // and with the wheel, which scrolls the field, not the tab.
    click_head(&mut ui, "description-edit");
    let long: String = (1..=80).map(|line| format!("\nline {line}")).collect();
    ui.editor(|editor, window, cx| editor.type_in_issue(&long, window, cx));
    ui.draw();
    let scroll = |ui: &mut Ui| {
        ui.editor(|editor, _, cx| editor.issue_field_scroll(cx))
            .unwrap()
    };
    assert!(scroll(&mut ui) > 0.);
    ui.screenshot("long");
    ui.key(if cfg!(target_os = "macos") {
        "cmd-up"
    } else {
        "ctrl-home"
    });
    ui.draw();
    assert_eq!(scroll(&mut ui), 0.);
    let (left, top, _) = field_bounds(&mut ui);
    ui.mouse_move_free(left + 100., top + 60.);
    ui.scroll(left + 100., top + 60., 0., -200.);
    assert!(scroll(&mut ui) > 0.);
    assert_eq!(field_bounds(&mut ui).1, top);
    ui.key("escape");
    assert_eq!(editing(&mut ui), None);

    // Split, the other pane shows the task (as shown: its description
    // too), not the field; each tab closes alone, and Close All closes
    // them all.
    click_head(&mut ui, "description-edit");
    ui.editor(|editor, window, cx| editor.split(window, cx));
    assert_eq!(ui.active_pane(), 1);
    assert_eq!(editing(&mut ui), None);
    assert_eq!(
        shown_lines(&mut ui),
        [
            "== Summary",
            "Короткий итог ✓",
            "== Description",
            "# Заголовок",
            "Plain text",
            "- one\n- two!"
        ]
    );
    ui.screenshot("split");
    ui.key(shortcut('w'));
    assert_eq!(
        ui.editor(|editor, _, _| (editor.pane_count(), editor.pane_tab_titles(0))),
        (1, vec!["#1 First task".to_string()])
    );
    assert_eq!(editing(&mut ui).as_deref(), Some(text.as_str()));
    ui.editor(|editor, window, cx| editor.close_all(window, cx));
    assert!(ui.tab_titles().is_empty());
    // Opened again, it starts as a tab does: nothing edited, the
    // description folded away.
    ui.click(TASKS_LEFT + 120., ui.task_row_y(1));
    assert_eq!(editing(&mut ui), None);
    assert_eq!(description_open(&mut ui), Some(false));

    // Another task opens a tab of its own; the first, clicked again,
    // shows the tab it has.
    ui.click(TASKS_LEFT + 120., ui.task_row_y(0));
    assert_eq!(ui.tab_titles(), ["#1 First task", "#2 Second"]);
    assert_eq!(shown(&mut ui).as_deref(), Some("#2 [Not started] Second"));
    ui.click(TASKS_LEFT + 120., ui.task_row_y(1));
    assert_eq!(ui.tab_titles(), ["#1 First task", "#2 Second"]);
    assert_eq!(
        shown(&mut ui).as_deref(),
        Some("#1 [Not started] First task")
    );

    // The status moved on in the list is the tab's; moved on in the tab,
    // the list's. Each change is a later one.
    let mark = TASKS_LEFT + issue_mark_center_x();
    let before = updated(&mut ui);
    tick();
    ui.click(mark, ui.task_row_y(1));
    assert_eq!(
        shown(&mut ui).as_deref(),
        Some("#1 [In progress] First task")
    );
    assert!(updated(&mut ui) > before);
    let before = updated(&mut ui);
    tick();
    click_head(&mut ui, "status");
    assert_eq!(
        rows(&mut ui),
        ["#2 [Not started] Second", "#1 [Done] First task"]
    );
    assert_eq!(shown(&mut ui).as_deref(), Some("#1 [Done] First task"));
    assert!(updated(&mut ui) > before);
    // A rename from the list's menu is the tab's title.
    let at = (TASKS_LEFT + 120., ui.task_row_y(1));
    let before = updated(&mut ui);
    tick();
    ui.right_click(at.0, at.1);
    ui.click_context_item(at, 4, 1);
    ui.type_text(" renamed");
    ui.key("enter");
    assert_eq!(ui.tab_titles(), ["#1 First task renamed", "#2 Second"]);
    assert!(updated(&mut ui) > before);
    ui.screenshot("followed");

    // Deleted, its tab closes, with what was being typed in it.
    ui.click(TASKS_LEFT + 120., ui.task_row_y(0));
    click_head(&mut ui, "summary-edit");
    ui.type_text("lost");
    let second = ui.sidebar(|sidebar, _, _| sidebar.issue_id(0)).unwrap();
    ui.sidebar(|sidebar, _, cx| sidebar.delete_issue(&second, cx));
    assert_eq!(ui.tab_titles(), ["#1 First task renamed"]);

    // A folder added keeps what is open, and its tabs.
    ui.workspace(|workspace, window, cx| workspace.add_folders(vec![docs.clone()], window, cx));
    read(&mut ui);
    assert_eq!(ui.tab_titles(), ["#1 First task renamed"]);

    // Something else opened closes them: they belong to what was open.
    ui.open_folders(&[&docs]);
    read(&mut ui);
    assert!(ui.tab_titles().is_empty());
    // Opened again (the project's folders, the one added too), the
    // summary and the description are read back from where they are kept.
    ui.open_folders(&[&root, &docs]);
    read(&mut ui);
    ui.click(TASKS_LEFT + 120., ui.task_row_y(0));
    assert_eq!(
        shown(&mut ui).as_deref(),
        Some("#1 [Done] First task renamed")
    );
    assert_eq!(
        ui.editor(|editor, _, _| editor.issue_description()),
        Some(text)
    );
    assert_eq!(
        ui.editor(|editor, _, _| editor.issue_summary()).as_deref(),
        Some(summary)
    );
}

/// The rows of the tree of tasks and epics.
fn tree(ui: &mut Ui) -> Vec<String> {
    ui.sidebar(|sidebar, _, _| sidebar.issue_tree_rows())
}

/// The labels of the sidebar's open menu, a tick before what is chosen.
fn menu(ui: &mut Ui) -> Option<Vec<String>> {
    ui.sidebar(|sidebar, _, _| sidebar.context_menu().map(|menu| menu.labels()))
}

fn new_epic(ui: &mut Ui, name: &str) {
    let (x, y) = issues_new_epic_center(TASKS_RIGHT, ui.tasks_top());
    ui.click(x, y);
    assert_eq!(
        ui.sidebar(|sidebar, _, _| sidebar.issue_input().map(|input| input.purpose.clone())),
        Some(IssueFor::NewEpic)
    );
    ui.type_text(name);
    ui.key("enter");
}

/// Opens the menu of the order of the epics; where it was opened.
fn open_sort(ui: &mut Ui) -> (f32, f32) {
    let at = issues_sort_center(TASKS_RIGHT, ui.tasks_top());
    ui.click(at.0, at.1);
    at
}

/// Right-clicks the row at `index`; where it was clicked.
fn row_menu(ui: &mut Ui, index: usize) -> (f32, f32) {
    let at = (TASKS_LEFT + 120., ui.task_row_y(index));
    ui.right_click(at.0, at.1);
    snapped(ui, at)
}

/// Where the menu just opened at `at` is drawn from, as the items are
/// clicked: moved up as far as it runs past the window's bottom, less
/// the margin it keeps (its border and padding, 29 a row, 9 a line).
fn snapped(ui: &mut Ui, at: (f32, f32)) -> (f32, f32) {
    let labels = ui.context_menu().unwrap_or_default();
    let lines = labels.iter().filter(|label| **label == "-").count();
    let rows = labels.len() - lines;
    let height = 10. + 29. * rows as f32 + 9. * lines as f32;
    let over = at.1 + height - (crate::harness::WINDOW_HEIGHT - 4.);
    (at.0, at.1 - over.max(0.))
}

/// The place of the row that says `line` exactly.
fn row_of(ui: &mut Ui, line: &str) -> usize {
    let rows = tree(ui);
    rows.iter()
        .position(|row| row == line)
        .unwrap_or_else(|| panic!("no row {line:?} in {rows:#?}"))
}

pub fn epics() {
    let mut ui = Ui::new("issue-epics");
    let store = ui.temp.join("issues");
    ui.workspace(|workspace, _, cx| workspace.use_issues(Some(store.clone()), cx));
    let root = ui.project();
    let docs = ui.docs();
    ui.open_folders(&[&root]);
    ui.show_tasks();
    read(&mut ui);

    // With no epic the list is as it always was: the tasks alone.
    new_issue(&mut ui, "Loose one");
    new_issue(&mut ui, "Loose two");
    assert_eq!(
        tree(&mut ui),
        ["#2 [Not started] Loose two", "#1 [Not started] Loose one"]
    );

    // New epic, from the header: shown and selected, and the tasks in
    // none under "No epic".
    new_epic(&mut ui, "Beta");
    assert_eq!(
        tree(&mut ui),
        [
            "v Beta",
            "No epic",
            "  #2 [Not started] Loose two",
            "  #1 [Not started] Loose one"
        ]
    );
    assert_eq!(
        ui.sidebar(|sidebar, _, _| sidebar.selected_epic()),
        Some("Beta".to_string())
    );
    // + with the epic selected makes the task in it.
    let beta = ui.sidebar(|sidebar, _, _| sidebar.epic_id("Beta")).unwrap();
    click_add(&mut ui);
    assert_eq!(
        ui.sidebar(|sidebar, _, _| sidebar.issue_input().map(|input| input.purpose.clone())),
        Some(IssueFor::New(Some(beta.clone())))
    );
    ui.type_text("In beta");
    ui.key("enter");
    assert_eq!(
        tree(&mut ui),
        [
            "v Beta 0/1",
            "  #3 [Not started] In beta",
            "No epic",
            "  #2 [Not started] Loose two",
            "  #1 [Not started] Loose one"
        ]
    );
    // + with that task selected goes into its epic too.
    click_add(&mut ui);
    assert_eq!(
        ui.sidebar(|sidebar, _, _| sidebar.issue_input().map(|input| input.purpose.clone())),
        Some(IssueFor::New(Some(beta.clone())))
    );
    ui.key("escape");
    // The mark of a task under an epic still moves it on.
    ui.click(TASKS_LEFT + nested_issue_mark_center_x(), ui.task_row_y(1));
    ui.click(TASKS_LEFT + nested_issue_mark_center_x(), ui.task_row_y(1));
    assert_eq!(tree(&mut ui)[..2], ["v Beta 1/1", "  #3 [Done] In beta"]);

    // A click on an epic shuts it; another opens it.
    ui.click(TASKS_LEFT + 120., ui.task_row_y(0));
    assert_eq!(tree(&mut ui)[..2], ["> Beta 1/1", "No epic"]);
    ui.click(TASKS_LEFT + 120., ui.task_row_y(0));
    assert_eq!(tree(&mut ui)[..2], ["v Beta 1/1", "  #3 [Done] In beta"]);

    // A second epic, made later, whose name comes first, capitals aside.
    tick();
    new_epic(&mut ui, "alpha");
    let two = [
        "v alpha",
        "v Beta 1/1",
        "  #3 [Done] In beta",
        "No epic",
        "  #2 [Not started] Loose two",
        "  #1 [Not started] Loose one",
    ];
    assert_eq!(tree(&mut ui), two);
    ui.screenshot("two-epics");

    // The order: by name or by when they were made, either way.
    let at = open_sort(&mut ui);
    assert_eq!(
        menu(&mut ui),
        Some(
            [
                "✓ Name A→Z",
                "Name Z→A",
                "Oldest first",
                "Newest first",
                "-",
                "Show archived"
            ]
            .map(String::from)
            .to_vec()
        )
    );
    ui.screenshot("sort-menu");
    let epic_rows = |ui: &mut Ui| -> Vec<String> {
        tree(ui)
            .into_iter()
            .filter(|row| row.starts_with("v ") || row.starts_with("> "))
            .collect()
    };
    ui.click_context_item(at, 0, 0);
    // A third, made last, so that each order is told from the others.
    tick();
    new_epic(&mut ui, "Gamma");
    assert_eq!(epic_rows(&mut ui), ["v alpha", "v Beta 1/1", "v Gamma"]);
    open_sort(&mut ui);
    ui.click_context_item(at, 1, 0);
    assert_eq!(epic_rows(&mut ui), ["v Gamma", "v Beta 1/1", "v alpha"]);
    open_sort(&mut ui);
    ui.click_context_item(at, 2, 0);
    assert_eq!(epic_rows(&mut ui), ["v Beta 1/1", "v alpha", "v Gamma"]);
    open_sort(&mut ui);
    assert_eq!(menu(&mut ui).unwrap()[2], "✓ Oldest first");
    ui.click_context_item(at, 3, 0);
    assert_eq!(epic_rows(&mut ui), ["v Gamma", "v alpha", "v Beta 1/1"]);
    open_sort(&mut ui);
    ui.click_context_item(at, 0, 0);
    let gamma = ui
        .sidebar(|sidebar, _, _| sidebar.epic_id("Gamma"))
        .unwrap();
    ui.sidebar(|sidebar, _, cx| sidebar.remove_epic(&gamma, cx));
    assert_eq!(tree(&mut ui), two);

    // A task moved by its menu: to another epic, and to none.
    let index = row_of(&mut ui, "  #2 [Not started] Loose two");
    let at = row_menu(&mut ui, index);
    assert_eq!(
        menu(&mut ui),
        Some(
            [
                "Not started",
                "In progress",
                "Done",
                "Closed",
                "-",
                "Move to alpha",
                "Move to Beta",
                "-",
                "Rename…",
                "Delete",
                "-",
                "New Subtask…",
                "New Chat from Task"
            ]
            .map(String::from)
            .to_vec()
        )
    );
    ui.screenshot("task-menu");
    ui.click_context_item(at, 4, 1);
    assert_eq!(
        tree(&mut ui),
        [
            "v alpha 0/1",
            "  #2 [Not started] Loose two",
            "v Beta 1/1",
            "  #3 [Done] In beta",
            "No epic",
            "  #1 [Not started] Loose one",
        ]
    );
    let index = row_of(&mut ui, "  #3 [Done] In beta");
    let at = row_menu(&mut ui, index);
    assert_eq!(
        menu(&mut ui).unwrap()[4..8],
        ["-", "Move to alpha", "Move to no epic", "-"].map(String::from)
    );
    ui.click_context_item(at, 5, 1);
    assert_eq!(
        tree(&mut ui),
        [
            "v alpha 0/1",
            "  #2 [Not started] Loose two",
            "v Beta",
            "No epic",
            "  #1 [Not started] Loose one",
            "  #3 [Done] In beta",
        ]
    );

    // Or dragged onto an epic.
    let (from_row, to_row) = (
        row_of(&mut ui, "  #3 [Done] In beta"),
        row_of(&mut ui, "v Beta"),
    );
    let from = (TASKS_LEFT + 120., ui.task_row_y(from_row));
    let to = (TASKS_LEFT + 120., ui.task_row_y(to_row));
    ui.drag(from, to);
    assert_eq!(
        tree(&mut ui)[2..4],
        ["v Beta 1/1", "  #3 [Done] In beta"].map(String::from)
    );

    // The epic's menu; Rename fills the field with its name.
    let at = row_menu(&mut ui, 0);
    assert_eq!(
        menu(&mut ui),
        Some(
            ["New Task…", "Rename…", "-", "Archive", "Remove…"]
                .map(String::from)
                .to_vec()
        )
    );
    ui.screenshot("epic-menu");
    ui.click_context_item(at, 1, 0);
    assert_eq!(
        ui.sidebar(|sidebar, _, _| sidebar
            .issue_input()
            .map(|input| input.field.text().to_string())),
        Some("alpha".to_string())
    );
    ui.type_text(" two");
    ui.key("enter");
    assert_eq!(tree(&mut ui)[0], "v alpha two 0/1");
    // New Task in it, from its menu.
    let at = row_menu(&mut ui, 0);
    ui.click_context_item(at, 0, 0);
    let alpha = ui
        .sidebar(|sidebar, _, _| sidebar.epic_id("alpha two"))
        .unwrap();
    assert_eq!(
        ui.sidebar(|sidebar, _, _| sidebar.issue_input().map(|input| input.purpose.clone())),
        Some(IssueFor::New(Some(alpha.clone())))
    );
    ui.key("escape");

    // The task's tab says its epic, and follows a move and a rename.
    ui.click(TASKS_LEFT + 120., ui.task_row_y(1));
    assert_eq!(ui.tab_titles(), ["#2 Loose two"]);
    let epic_shown = |ui: &mut Ui| ui.editor(|editor, _, _| editor.issue_epic_shown());
    assert_eq!(epic_shown(&mut ui).as_deref(), Some("alpha two"));
    ui.screenshot("tab-epic");
    let two_id = ui.sidebar(|sidebar, _, _| sidebar.issue_id_of(2)).unwrap();
    ui.sidebar(|sidebar, _, cx| sidebar.move_issue(&two_id, Some(&beta), cx));
    assert_eq!(epic_shown(&mut ui).as_deref(), Some("Beta"));
    let index = row_of(&mut ui, "v Beta 1/2");
    let at = row_menu(&mut ui, index);
    ui.click_context_item(at, 1, 0);
    ui.type_text(" 2");
    ui.key("enter");
    assert_eq!(epic_shown(&mut ui).as_deref(), Some("Beta 2"));
    ui.sidebar(|sidebar, _, cx| sidebar.move_issue(&two_id, None, cx));
    assert_eq!(epic_shown(&mut ui), None);
    ui.sidebar(|sidebar, _, cx| sidebar.move_issue(&two_id, Some(&alpha), cx));
    assert_eq!(
        tree(&mut ui),
        [
            "v alpha two 0/1",
            "  #2 [Not started] Loose two",
            "v Beta 2 1/1",
            "  #3 [Done] In beta",
            "No epic",
            "  #1 [Not started] Loose one",
        ]
    );

    // Archived, it and its tasks are not listed, unless the archived are
    // shown; then it is muted, and can be brought back.
    let at = row_menu(&mut ui, 0);
    ui.click_context_item(at, 2, 1);
    assert_eq!(
        tree(&mut ui),
        [
            "v Beta 2 1/1",
            "  #3 [Done] In beta",
            "No epic",
            "  #1 [Not started] Loose one",
        ]
    );
    let at = open_sort(&mut ui);
    ui.click_context_item(at, 4, 1);
    assert_eq!(
        tree(&mut ui)[..2],
        ["v alpha two (archived) 0/1", "  #2 [Not started] Loose two"]
    );
    open_sort(&mut ui);
    assert_eq!(menu(&mut ui).unwrap()[5], "✓ Show archived");
    ui.key("escape");
    ui.sidebar(|sidebar, _, cx| sidebar.close_context_menu(cx));
    ui.screenshot("archived");
    // A task of it selected, then the archived hidden: + makes a task in
    // none, not in an epic out of sight.
    ui.click(TASKS_LEFT + 120., ui.task_row_y(1));
    let at = open_sort(&mut ui);
    ui.click_context_item(at, 4, 1);
    click_add(&mut ui);
    assert_eq!(
        ui.sidebar(|sidebar, _, _| sidebar.issue_input().map(|input| input.purpose.clone())),
        Some(IssueFor::New(None))
    );
    ui.key("escape");
    open_sort(&mut ui);
    ui.click_context_item(at, 4, 1);
    let at = row_menu(&mut ui, 0);
    assert_eq!(menu(&mut ui).unwrap()[3], "Unarchive");
    ui.click_context_item(at, 2, 1);
    assert_eq!(tree(&mut ui)[0], "v alpha two 0/1");
    let at = open_sort(&mut ui);
    ui.click_context_item(at, 4, 1);
    assert_eq!(tree(&mut ui)[0], "v alpha two 0/1");

    // Kept where the tasks are, and read back.
    ui.open_folders(&[&docs]);
    read(&mut ui);
    assert!(tree(&mut ui).is_empty());
    ui.open_folders(&[&root]);
    read(&mut ui);
    let kept = [
        "v alpha two 0/1",
        "  #2 [Not started] Loose two",
        "v Beta 2 1/1",
        "  #3 [Done] In beta",
        "No epic",
        "  #1 [Not started] Loose one",
    ];
    assert_eq!(tree(&mut ui), kept);

    // Removed (what the dialog's Remove does): its tasks are kept, in no
    // epic, there and where they are kept.
    let beta = ui
        .sidebar(|sidebar, _, _| sidebar.epic_id("Beta 2"))
        .unwrap();
    ui.sidebar(|sidebar, _, cx| sidebar.remove_epic(&beta, cx));
    let removed = [
        "v alpha two 0/1",
        "  #2 [Not started] Loose two",
        "No epic",
        "  #1 [Not started] Loose one",
        "  #3 [Done] In beta",
    ];
    assert_eq!(tree(&mut ui), removed);
    ui.open_folders(&[&docs]);
    read(&mut ui);
    ui.open_folders(&[&root]);
    read(&mut ui);
    assert_eq!(tree(&mut ui), removed);

    // A folder added carries the epics with the tasks.
    ui.workspace(|workspace, window, cx| workspace.add_folders(vec![docs.clone()], window, cx));
    read(&mut ui);
    assert_eq!(tree(&mut ui), removed);
    ui.open_folders(&[&docs]);
    read(&mut ui);
    ui.open_folders(&[&root, &docs]);
    read(&mut ui);
    assert_eq!(tree(&mut ui), removed);

    // Kept nowhere, the same goes with a folder added or removed: the
    // project is the same.
    ui.workspace(|workspace, _, cx| workspace.use_issues(None, cx));
    ui.open_folders(&[&root]);
    read(&mut ui);
    assert!(tree(&mut ui).is_empty());
    new_epic(&mut ui, "Memory");
    new_issue(&mut ui, "Held");
    let held = ["v Memory 0/1", "  #1 [Not started] Held"];
    assert_eq!(tree(&mut ui), held);
    ui.workspace(|workspace, window, cx| workspace.add_folders(vec![docs.clone()], window, cx));
    read(&mut ui);
    assert_eq!(tree(&mut ui), held);
    ui.workspace(|workspace, _, cx| {
        workspace.sidebar().update(cx, |sidebar, cx| {
            let root = sidebar
                .tree()
                .rows()
                .iter()
                .find(|row| row.depth == 0 && row.path == docs)
                .unwrap()
                .root;
            sidebar.remove_folder(root, cx);
        });
    });
    read(&mut ui);
    assert_eq!(tree(&mut ui), held);
}

/// The rows of the subtasks the tab of the task shown shows, once made.
fn subtask_rows(ui: &mut Ui) -> Option<Vec<String>> {
    ui.editor(|editor, _, _| editor.issue_subtask_rows())
}

/// Draws until the tab of the task shown has these rows of subtasks.
fn wait_for_subtasks(ui: &mut Ui, wanted: &[&str]) {
    ui.wait_until("the subtasks to be drawn", |ui| {
        subtask_rows(ui).is_some_and(|rows| rows == wanted)
    });
}

fn progress_words(ui: &mut Ui) -> Option<String> {
    ui.editor(|editor, _, _| editor.issue_subtask_progress())
}

fn subtask_lines(ui: &mut Ui, number: u32) -> Option<Vec<String>> {
    ui.editor(|editor, _, _| editor.issue_subtask_lines(number))
}

pub fn subtasks() {
    let mut ui = Ui::new("issue-subtasks");
    let store = ui.temp.join("issues");
    ui.workspace(|workspace, _, cx| workspace.use_issues(Some(store.clone()), cx));
    let root = ui.project();
    let docs = ui.docs();
    ui.open_folders(&[&root]);
    ui.show_tasks();
    read(&mut ui);
    new_issue(&mut ui, "Parent");
    new_issue(&mut ui, "Other");
    assert_eq!(
        tree(&mut ui),
        ["#2 [Not started] Other", "#1 [Not started] Parent"]
    );

    // The tab of a task has a section of its subtasks, none yet: its
    // heading alone, with Add. What the tab shows otherwise is as before.
    ui.click(TASKS_LEFT + 120., ui.task_row_y(1));
    assert_eq!(shown(&mut ui).as_deref(), Some("#1 [Not started] Parent"));
    wait_for_subtasks(&mut ui, &[]);
    assert_eq!(progress_words(&mut ui).as_deref(), Some(""));
    assert_eq!(
        shown_lines(&mut ui),
        [
            "== Summary",
            "!No summary. Click Edit to write one.",
            "== Description"
        ]
    );
    ui.screenshot("no-subtasks");

    // Add: a field of one line under the heading, with the keyboard; Enter
    // makes the subtask, with the next number, and puts the field away.
    click_head(&mut ui, "subtasks-add");
    assert_eq!(editing_part(&mut ui), Some(IssuePart::Subtasks));
    assert!(field_focused(&mut ui));
    // Only one field at a time: the summary's Edit does nothing meanwhile.
    click_head(&mut ui, "summary-edit");
    assert_eq!(editing_part(&mut ui), Some(IssuePart::Subtasks));
    // That press took the keyboard to the tab; a press in the field gives
    // it back.
    let (left, top, _) = field_bounds(&mut ui);
    ui.click(left + 11., top + 10.);
    assert!(field_focused(&mut ui));
    ui.type_text("Wire it");
    ui.screenshot("adding");
    ui.key("enter");
    assert_eq!(editing(&mut ui), None);
    wait_for_subtasks(&mut ui, &["#3 [Not started] Wire it"]);
    assert_eq!(progress_words(&mut ui).as_deref(), Some("1 not started"));
    // The tree lists it under its task, which is opened for it.
    assert_eq!(
        tree(&mut ui),
        [
            "#2 [Not started] Other",
            "#1 [Not started] Parent v 0/1",
            "  #3 [Not started] Wire it"
        ]
    );
    // Escape puts the field away and makes nothing; a blank title too.
    click_head(&mut ui, "subtasks-add");
    ui.type_text("Never");
    ui.key("escape");
    assert_eq!(editing(&mut ui), None);
    click_head(&mut ui, "subtasks-add");
    ui.type_text("   ");
    ui.key("enter");
    assert_eq!(editing(&mut ui), None);
    assert_eq!(tree(&mut ui).len(), 3);

    // New Subtask… from the menu of the task in the tree, last of it.
    let at = row_menu(&mut ui, 1);
    assert_eq!(
        menu(&mut ui).unwrap()[4..],
        [
            "-",
            "Rename…",
            "Delete",
            "-",
            "New Subtask…",
            "New Chat from Task"
        ]
        .map(String::from)
    );
    ui.click_context_item(at, 6, 2);
    assert_eq!(
        ui.sidebar(|sidebar, _, _| sidebar.issue_input().map(|input| input.purpose.clone())),
        Some(IssueFor::NewSubtask(
            ui.sidebar(|sidebar, _, _| sidebar.issue_id_of(1)).unwrap()
        ))
    );
    ui.type_text("Test it");
    ui.key("enter");
    let opened = [
        "#2 [Not started] Other",
        "#1 [Not started] Parent v 0/2",
        "  #3 [Not started] Wire it",
        "  #4 [Not started] Test it",
    ];
    assert_eq!(tree(&mut ui), opened);
    // The tab of the task follows, at once.
    wait_for_subtasks(
        &mut ui,
        &["#3 [Not started] Wire it", "#4 [Not started] Test it"],
    );
    // The count on the rail's button is of tasks, not of their subtasks.
    assert_eq!(ui.sidebar(|sidebar, _, _| sidebar.issue_count()), 2);

    // A subtask's menu: its statuses, Rename, Delete and New Chat from
    // Task; it is not moved alone, and has no subtasks.
    let at = row_menu(&mut ui, 2);
    assert_eq!(
        menu(&mut ui),
        Some(
            [
                "Not started",
                "In progress",
                "Done",
                "Closed",
                "-",
                "Rename…",
                "Delete",
                "-",
                "New Chat from Task"
            ]
            .map(String::from)
            .to_vec()
        )
    );
    ui.screenshot("subtask-menu");
    // Renamed from there, the tab of its task says so.
    ui.click_context_item(at, 4, 1);
    ui.type_text(" up");
    ui.key("enter");
    wait_for_subtasks(
        &mut ui,
        &["#3 [Not started] Wire it up", "#4 [Not started] Test it"],
    );

    // Its mark in the tree moves it on; the tab of its task shows it, and
    // how they stand.
    let mark = TASKS_LEFT + subtask_mark_center_x(false);
    ui.click(mark, ui.task_row_y(2));
    assert_eq!(tree(&mut ui)[2], "  #3 [In progress] Wire it up");
    wait_for_subtasks(
        &mut ui,
        &["#3 [In progress] Wire it up", "#4 [Not started] Test it"],
    );
    assert_eq!(
        progress_words(&mut ui).as_deref(),
        Some("1 in progress · 1 not started")
    );
    // Its mark in the tab, the tree's; twice: done.
    click_head(&mut ui, "subtask-mark-4");
    click_head(&mut ui, "subtask-mark-4");
    assert_eq!(tree(&mut ui)[3], "  #4 [Done] Test it");
    assert_eq!(tree(&mut ui)[1], "#1 [Not started] Parent v 1/2");
    assert_eq!(
        progress_words(&mut ui).as_deref(),
        Some("1 in progress · 1 done")
    );
    assert_eq!(
        ui.editor(|editor, _, _| editor.issue_progress_label())
            .as_deref(),
        Some("1/2 done")
    );
    // The task's own status is its own.
    assert_eq!(shown(&mut ui).as_deref(), Some("#1 [Not started] Parent"));

    // A click on a subtask's row shows its summary and description under
    // it, a second puts them away.
    let three = ui.sidebar(|sidebar, _, _| sidebar.issue_id_of(3)).unwrap();
    ui.sidebar(|sidebar, _, cx| {
        sidebar.summarize_issue(&three, "Короткий **итог**", cx);
        sidebar.describe_issue(&three, "Wire the *pins*.\n\n- one\n- two", cx);
    });
    assert_eq!(subtask_lines(&mut ui, 3), None);
    click_head(&mut ui, "subtask-3");
    ui.wait_until("the subtask's description to be drawn", |ui| {
        subtask_lines(ui, 3)
            .is_some_and(|lines| lines == ["Короткий итог", "Wire the pins.", "- one\n- two"])
    });
    // Several at once; one with nothing to say says so.
    click_head(&mut ui, "subtask-4");
    assert_eq!(
        subtask_lines(&mut ui, 4),
        Some(vec!["!No description.".to_string()])
    );
    ui.screenshot("tab-subtasks");
    click_head(&mut ui, "subtask-4");
    assert_eq!(subtask_lines(&mut ui, 4), None);
    assert!(subtask_lines(&mut ui, 3).is_some());
    // Its text is selected and copied as the rest is.
    ui.draw();
    let bounds = ui
        .editor(|editor, _, _| editor.issue_spot_bounds("subtask-3"))
        .unwrap();
    let below = f32::from(bounds.bottom()) + 14.;
    let left = f32::from(bounds.left()) + 40.;
    ui.double_click(left, below);
    assert!(
        !ui.editor(|editor, _, _| editor.selected_in_preview())
            .is_empty()
    );

    // Open: the subtask in a tab of its own, whose head names its task;
    // it has no subtasks of its own.
    click_head(&mut ui, "subtask-open-3");
    assert_eq!(ui.tab_titles(), ["#1 Parent", "#3 Wire it up"]);
    assert_eq!(
        shown(&mut ui).as_deref(),
        Some("#3 [In progress] Wire it up")
    );
    assert_eq!(
        ui.editor(|editor, _, _| editor.issue_parent_shown())
            .as_deref(),
        Some("#1 Parent")
    );
    assert_eq!(
        ui.sidebar(|sidebar, _, _| sidebar.selected_issue()),
        Some("#3".to_string())
    );
    assert_eq!(
        shown_lines(&mut ui),
        ["== Summary", "Короткий итог", "== Description"]
    );
    assert_eq!(subtask_rows(&mut ui), None);
    // Its Add is not there.
    assert!(
        ui.editor(|editor, _, _| editor.issue_button("subtasks-add"))
            .is_none()
    );
    ui.screenshot("subtask-tab");
    // The link goes back to its task.
    click_head(&mut ui, "parent");
    assert_eq!(shown(&mut ui).as_deref(), Some("#1 [Not started] Parent"));
    // A task renamed is renamed in the heads of its subtasks.
    let parent = ui.sidebar(|sidebar, _, _| sidebar.issue_id_of(1)).unwrap();
    let at = row_menu(&mut ui, 1);
    ui.click_context_item(at, 4, 1);
    ui.type_text(" task");
    ui.key("enter");
    ui.sidebar(|sidebar, _, cx| sidebar.reveal_issue(&three, cx));
    assert_eq!(
        ui.editor(|editor, _, _| editor.issue_parent_shown())
            .as_deref(),
        Some("#1 Parent task")
    );

    // The chevron of the task folds its subtasks away, and lists them
    // again, without opening the task.
    ui.sidebar(|sidebar, _, cx| sidebar.reveal_issue(&parent, cx));
    let fold = issue_fold_center_x(TASKS_RIGHT);
    ui.click(fold, ui.task_row_y(1));
    assert_eq!(
        tree(&mut ui),
        [
            "#2 [Not started] Other",
            "#1 [Not started] Parent task > 1/2"
        ]
    );
    ui.click(fold, ui.task_row_y(1));
    assert_eq!(tree(&mut ui).len(), 4);
    assert_eq!(ui.tab_titles(), ["#1 Parent task", "#3 Wire it up"]);
    ui.screenshot("tree-opened");

    // Under an epic too; the task moved to it takes its subtasks along,
    // and a subtask dragged is not moved alone.
    new_epic(&mut ui, "Beta");
    let beta = ui.sidebar(|sidebar, _, _| sidebar.epic_id("Beta")).unwrap();
    let index = row_of(&mut ui, "  #1 [Not started] Parent task v 1/2");
    let at = row_menu(&mut ui, index);
    assert_eq!(menu(&mut ui).unwrap()[5], "Move to Beta");
    ui.click_context_item(at, 4, 1);
    let in_beta = [
        "v Beta 0/1",
        "  #1 [Not started] Parent task v 1/2",
        "    #3 [In progress] Wire it up",
        "    #4 [Done] Test it",
        "No epic",
        "  #2 [Not started] Other",
    ];
    assert_eq!(tree(&mut ui), in_beta);
    ui.sidebar(|sidebar, _, cx| sidebar.reveal_issue(&three, cx));
    assert_eq!(
        ui.editor(|editor, _, _| editor.issue_epic_shown())
            .as_deref(),
        Some("Beta")
    );
    let from = (TASKS_LEFT + 120., ui.task_row_y(2));
    let to = (TASKS_LEFT + 120., ui.task_row_y(4));
    ui.drag(from, to);
    assert_eq!(tree(&mut ui), in_beta);
    // Its mark, under an epic's task.
    ui.click(TASKS_LEFT + subtask_mark_center_x(true), ui.task_row_y(2));
    assert_eq!(tree(&mut ui)[2], "    #3 [Done] Wire it up");
    assert_eq!(tree(&mut ui)[1], "  #1 [Not started] Parent task v 2/2");
    // The epic removed, the subtasks are in none with their task.
    ui.sidebar(|sidebar, _, cx| sidebar.remove_epic(&beta, cx));
    assert_eq!(ui.editor(|editor, _, _| editor.issue_epic_shown()), None);

    // One number for tasks and subtasks.
    new_issue(&mut ui, "Third");
    assert_eq!(tree(&mut ui)[0], "#5 [Not started] Third");

    // Kept, and read back (shut: which are opened is not remembered).
    ui.open_folders(&[&docs]);
    read(&mut ui);
    ui.open_folders(&[&root]);
    read(&mut ui);
    let kept = [
        "#5 [Not started] Third",
        "#2 [Not started] Other",
        "#1 [Not started] Parent task > 2/2",
    ];
    assert_eq!(tree(&mut ui), kept);
    ui.click(fold, ui.task_row_y(2));
    assert_eq!(
        tree(&mut ui)[3..],
        ["  #3 [Done] Wire it up", "  #4 [Done] Test it"].map(String::from)
    );
    ui.click(TASKS_LEFT + 120., ui.task_row_y(2));
    wait_for_subtasks(&mut ui, &["#3 [Done] Wire it up", "#4 [Done] Test it"]);

    // Deleted, a task takes its subtasks along, and their tabs; the
    // question says how many.
    ui.click(TASKS_LEFT + 120., ui.task_row_y(3));
    assert_eq!(ui.tab_titles(), ["#1 Parent task", "#3 Wire it up"]);
    assert_eq!(
        ui.sidebar(|sidebar, _, _| sidebar.delete_question(&three)),
        Some((
            "Delete subtask #3?".to_string(),
            "“Wire it up” will be forgotten. This can't be undone.".to_string()
        ))
    );
    assert_eq!(
        ui.sidebar(|sidebar, _, _| sidebar.delete_question(&parent)),
        Some((
            "Delete task #1 and its 2 subtasks?".to_string(),
            "“Parent task” and its 2 subtasks will be forgotten. This can't be undone.".to_string()
        ))
    );
    ui.sidebar(|sidebar, _, cx| sidebar.delete_issue(&parent, cx));
    assert_eq!(
        tree(&mut ui),
        ["#5 [Not started] Third", "#2 [Not started] Other"]
    );
    assert!(ui.tab_titles().is_empty());
    assert_eq!(
        rows(&mut ui),
        ["#5 [Not started] Third", "#2 [Not started] Other"]
    );
    ui.open_folders(&[&docs]);
    read(&mut ui);
    ui.open_folders(&[&root]);
    read(&mut ui);
    assert_eq!(
        rows(&mut ui),
        ["#5 [Not started] Third", "#2 [Not started] Other"]
    );
}

fn discussion(ui: &mut Ui) -> Option<Vec<String>> {
    ui.editor(|editor, _, _| editor.issue_discussion_rows())
}

/// Draws until the discussion of the task shown is drawn as `wanted`.
fn wait_for_discussion(ui: &mut Ui, wanted: &[&str]) {
    ui.wait_until("the discussion to be drawn", |ui| {
        discussion(ui).is_some_and(|rows| rows == wanted)
    });
}

fn discussion_note(ui: &mut Ui) -> Option<String> {
    ui.editor(|editor, _, _| editor.issue_discussion_note())
}

/// Moves the mouse over the head of the entry at `index` (so its buttons
/// show) and clicks its button `name` (`edit`, `delete`, `cancel`,
/// `confirm`).
fn click_entry(ui: &mut Ui, index: usize, name: &str) {
    ui.draw();
    let (x, y) = ui
        .editor(|editor, _, _| editor.issue_button(&format!("entry-{index}")))
        .expect("no such entry");
    ui.mouse_move_free(x, y);
    ui.draw();
    click_head(ui, &format!("entry-{name}-{index}"));
}

/// The file the discussion of the task `id` is kept in, under `store`:
/// beside the task's own file.
fn thread_file(store: &std::path::Path, id: &str) -> std::path::PathBuf {
    let folder = std::fs::read_dir(store)
        .unwrap()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .find(|folder| folder.join(format!("{id}.json")).exists())
        .expect("the task's own file");
    folder.join("threads").join(format!("{id}.json"))
}

pub fn discussions() {
    use norma::model::issues::{Entry, EntryKind};

    let mut ui = Ui::new("issue-discussions");
    let store = ui.temp.join("issues");
    ui.workspace(|workspace, _, cx| workspace.use_issues(Some(store.clone()), cx));
    let root = ui.project();
    let docs = ui.docs();
    ui.open_folders(&[&root]);
    ui.show_tasks();
    read(&mut ui);
    new_issue(&mut ui, "Parent");
    let parent = ui.sidebar(|sidebar, _, _| sidebar.issue_id_of(1)).unwrap();

    // The tab of a task has its discussion last, none yet: its heading,
    // with Add note, and a note under it. What the tab shows otherwise is
    // as before.
    ui.click(TASKS_LEFT + 120., ui.task_row_y(0));
    wait_for_discussion(&mut ui, &[]);
    assert_eq!(discussion_note(&mut ui).as_deref(), Some("No notes yet."));
    assert_eq!(
        shown_lines(&mut ui),
        [
            "== Summary",
            "!No summary. Click Edit to write one.",
            "== Description"
        ]
    );

    // Add note: a field under the heading, with the keyboard; Save adds
    // the note, by "You", and the task is changed.
    click_head(&mut ui, "discussion-add");
    assert_eq!(editing_part(&mut ui), Some(IssuePart::Discussion));
    assert!(field_focused(&mut ui));
    // One field at a time: the summary's Edit does nothing meanwhile.
    click_head(&mut ui, "summary-edit");
    assert_eq!(editing_part(&mut ui), Some(IssuePart::Discussion));
    let (left, top, _) = field_bounds(&mut ui);
    ui.click(left + 11., top + 10.);
    ui.editor(|editor, window, cx| editor.type_in_issue("Заметка **one** ✓", window, cx));
    ui.screenshot("note-field");
    let before = updated(&mut ui);
    tick();
    click_head(&mut ui, "discussion-save");
    assert_eq!(editing(&mut ui), None);
    wait_for_discussion(&mut ui, &["You · note: Заметка **one** ✓"]);
    assert_eq!(discussion_note(&mut ui), None);
    assert_eq!(
        ui.editor(|editor, _, _| editor.issue_discussion_count()),
        Some("1 entry".to_string())
    );
    assert!(updated(&mut ui) > before);

    // A blank note adds nothing; Escape drops what was typed.
    click_head(&mut ui, "discussion-add");
    ui.type_text("   ");
    ui.key(if cfg!(target_os = "macos") {
        "cmd-enter"
    } else {
        "ctrl-enter"
    });
    assert_eq!(editing(&mut ui), None);
    click_head(&mut ui, "discussion-add");
    ui.type_text("never");
    ui.key("escape");
    assert_eq!(editing(&mut ui), None);
    wait_for_discussion(&mut ui, &["You · note: Заметка **one** ✓"]);

    // Edit, under the mouse on the entry's head: its text in a field in
    // its place; Cmd/Ctrl+S keeps it.
    click_entry(&mut ui, 0, "edit");
    assert_eq!(editing_part(&mut ui), Some(IssuePart::Discussion));
    assert_eq!(editing(&mut ui).as_deref(), Some("Заметка **one** ✓"));
    assert!(field_focused(&mut ui));
    assert_eq!(
        discussion(&mut ui).unwrap(),
        ["You · note: Заметка **one** ✓ [editing]"]
    );
    ui.type_text(" edited");
    ui.key(shortcut('s'));
    assert_eq!(editing(&mut ui), None);
    wait_for_discussion(&mut ui, &["You · note: Заметка **one** ✓ edited"]);

    // Delete asks on the entry's head: Cancel keeps it, Delete takes it.
    click_head(&mut ui, "discussion-add");
    ui.type_text("second");
    click_head(&mut ui, "discussion-save");
    wait_for_discussion(
        &mut ui,
        &["You · note: Заметка **one** ✓ edited", "You · note: second"],
    );
    click_entry(&mut ui, 1, "delete");
    assert_eq!(
        discussion(&mut ui).unwrap()[1],
        "You · note: second [Delete?]"
    );
    ui.screenshot("asking");
    click_head(&mut ui, "entry-cancel-1");
    assert_eq!(discussion(&mut ui).unwrap()[1], "You · note: second");
    click_entry(&mut ui, 1, "delete");
    let before = updated(&mut ui);
    tick();
    click_head(&mut ui, "entry-confirm-1");
    wait_for_discussion(&mut ui, &["You · note: Заметка **one** ✓ edited"]);
    assert!(updated(&mut ui) > before);

    // A finding and a review from chats sit beside it, by their models;
    // only the user's own note has Edit.
    let added = |ui: &mut Ui, kind: EntryKind, author: &'static str, text: &'static str| {
        let id = parent.clone();
        ui.sidebar(move |sidebar, _, cx| {
            let entry = Entry::from_model(kind, author, text, Some("chat-1"));
            sidebar.add_entry_from_chat(&id, entry, cx)
        })
    };
    assert_eq!(
        added(&mut ui, EntryKind::Finding, "Opus 5.5", "A race in `save`."),
        Ok(())
    );
    assert_eq!(
        added(
            &mut ui,
            EntryKind::Review,
            "GPT-6-Luna",
            "Looks right; one nit."
        ),
        Ok(())
    );
    let three = [
        "You · note: Заметка **one** ✓ edited",
        "Opus 5.5 · finding: A race in `save`.",
        "GPT-6-Luna · review: Looks right; one nit.",
    ];
    wait_for_discussion(&mut ui, &three);
    assert_eq!(
        ui.editor(|editor, _, _| editor.issue_discussion_count()),
        Some("3 entries".to_string())
    );
    ui.draw();
    assert!(
        ui.editor(|editor, _, _| editor.issue_button("entry-edit-1"))
            .is_none()
    );
    // The mouse away, so that no buttons show in the picture.
    ui.mouse_move_free(EDITOR_LEFT + 5., 300.);
    ui.screenshot("discussion");

    // Kept where the tasks are: closed, it is let go; opened again, read
    // back; and after something else was opened too.
    ui.editor(|editor, window, cx| editor.close_all(window, cx));
    assert!(!ui.sidebar(|sidebar, _, _| sidebar.thread_at_hand(1)));
    ui.click(TASKS_LEFT + 120., ui.task_row_y(0));
    wait_for_discussion(&mut ui, &three);
    ui.open_folders(&[&docs]);
    read(&mut ui);
    ui.open_folders(&[&root]);
    read(&mut ui);
    ui.click(TASKS_LEFT + 120., ui.task_row_y(0));
    wait_for_discussion(&mut ui, &three);

    // A subtask has a discussion of its own. Emptied, its file goes; a
    // note added after that is kept all the same.
    click_head(&mut ui, "subtasks-add");
    ui.type_text("Child");
    ui.key("enter");
    let child = ui.sidebar(|sidebar, _, _| sidebar.issue_id_of(2)).unwrap();
    let opened = child.clone();
    ui.sidebar(move |sidebar, _, cx| sidebar.reveal_issue(&opened, cx));
    assert_eq!(shown(&mut ui).as_deref(), Some("#2 [Not started] Child"));
    wait_for_discussion(&mut ui, &[]);
    click_head(&mut ui, "discussion-add");
    ui.type_text("on the child");
    click_head(&mut ui, "discussion-save");
    wait_for_discussion(&mut ui, &["You · note: on the child"]);
    let child_file = thread_file(&store, &child);
    ui.wait_until("the child's discussion to be kept", |_| child_file.exists());
    click_entry(&mut ui, 0, "delete");
    click_head(&mut ui, "entry-confirm-0");
    wait_for_discussion(&mut ui, &[]);
    ui.wait_until("the emptied discussion's file to go", |_| {
        !child_file.exists()
    });
    click_head(&mut ui, "discussion-add");
    ui.type_text("again");
    click_head(&mut ui, "discussion-save");
    wait_for_discussion(&mut ui, &["You · note: again"]);
    ui.wait_until("the new note to be kept", |_| {
        std::fs::read_to_string(&child_file).is_ok_and(|text| text.contains("again"))
    });

    // One that can't be read says so, adds nothing, and its file is left
    // byte for byte.
    ui.editor(|editor, window, cx| editor.close_all(window, cx));
    let parent_file = thread_file(&store, &parent);
    let garbage = "{\"entries\": [{\"kind\": \"poll\"}]";
    std::fs::write(&parent_file, garbage).unwrap();
    ui.click(TASKS_LEFT + 120., ui.task_row_y(0));
    ui.wait_until("the discussion to be read", |ui| {
        discussion_note(ui).as_deref() == Some("The discussion could not be read.")
    });
    click_head(&mut ui, "discussion-add");
    assert_eq!(editing_part(&mut ui), None);
    assert!(added(&mut ui, EntryKind::Finding, "Opus 5.5", "lost").is_err());
    ui.screenshot("unreadable");
    assert_eq!(std::fs::read_to_string(&parent_file).unwrap(), garbage);

    // Deleted, a task's discussion goes with it, and its subtasks'.
    std::fs::write(&parent_file, "{}").unwrap();
    ui.sidebar(|sidebar, _, cx| sidebar.delete_issue(&parent, cx));
    ui.wait_until("the discussions to be deleted", |_| {
        !parent_file.exists() && !child_file.exists()
    });
}

fn said_rows(ui: &mut Ui) -> Option<Vec<String>> {
    ui.assistant(|assistant, _, _| assistant.said_menu_rows())
}

/// Right-clicks the middle of the part `index` of the conversation shown,
/// a little in from its left: the menu of what was said opens there.
fn right_click_part(ui: &mut Ui, index: usize) {
    ui.draw();
    let bounds = ui
        .assistant(|assistant, _, _| assistant.part_bounds(index))
        .expect("the part in view");
    let (x, y) = (f32::from(bounds.left()) + 40., f32::from(bounds.center().y));
    ui.right_click(x, y);
    ui.draw();
}

/// Clicks the row of the menu of what was said that says `label`.
fn click_said(ui: &mut Ui, label: &str) {
    ui.draw();
    let (x, y) = ui
        .assistant(|assistant, _, _| assistant.said_menu_item(label))
        .unwrap_or_else(|| panic!("no row {label} in the menu"));
    ui.click(x, y);
}

/// Shows the tab of the task at row `index` of the list, with the
/// assistant hidden for the room, and draws until its discussion is
/// `wanted`; then shows the assistant again.
fn discussion_of_row(ui: &mut Ui, index: usize, wanted: &[&str]) {
    ui.toggle_assistant();
    ui.click(TASKS_LEFT + 120., ui.task_row_y(index));
    wait_for_discussion(ui, wanted);
    ui.toggle_assistant();
}

pub fn from_the_assistant() {
    use norma::model::agent::Event;

    let mut ui = Ui::new("issue-from-chats");
    let store = ui.temp.join("issues");
    ui.workspace(|workspace, _, cx| workspace.use_issues(Some(store.clone()), cx));
    let root = ui.project();
    ui.open_folders(&[&root]);
    ui.show_tasks();
    read(&mut ui);
    ui.toggle_assistant();
    let answer = |block: &str, text: &str| Event::Said {
        block: block.to_string(),
        text: text.to_string(),
    };
    let model = |name: &str| Event::Started {
        model: name.to_string(),
        conversation: None,
    };
    ui.assistant(|assistant, _, cx| {
        assistant.hear(
            vec![
                model("Opus 5.5"),
                answer("a1", "The race is in `save`: two writes **cross**."),
                Event::TurnEnded { failure: None },
            ],
            cx,
        )
    });

    // With no tasks, only Copy does anything.
    right_click_part(&mut ui, 0);
    assert_eq!(
        said_rows(&mut ui).unwrap(),
        [
            "Copy",
            "Add to task as finding… (off)",
            "Add to task as review… (off)",
            "Create task from this…"
        ]
    );
    click_said(&mut ui, "Add to task as finding…");
    assert_eq!(said_rows(&mut ui).unwrap()[0], "Copy");
    click_said(&mut ui, "Copy");
    assert_eq!(said_rows(&mut ui), None);
    assert_eq!(
        ui.clipboard().as_deref(),
        Some("The race is in `save`: two writes **cross**.")
    );

    // With tasks: the tasks not over, each with its subtasks under it.
    ui.toggle_assistant();
    new_issue(&mut ui, "Parent");
    let parent = ui.sidebar(|sidebar, _, _| sidebar.issue_id_of(1)).unwrap();
    let id = parent.clone();
    ui.sidebar(move |sidebar, _, cx| sidebar.add_subtask(&id, "Child", cx));
    new_issue(&mut ui, "Other");
    new_issue(&mut ui, "Over");
    let over = ui.sidebar(|sidebar, _, _| sidebar.issue_id_of(4)).unwrap();
    ui.sidebar(move |sidebar, _, cx| {
        sidebar.set_issue_status(&over, norma::model::issues::Status::Done, cx)
    });
    ui.toggle_assistant();
    right_click_part(&mut ui, 0);
    assert_eq!(
        said_rows(&mut ui).unwrap(),
        [
            "Copy",
            "Add to task as finding…",
            "Add to task as review…",
            "Create task from this…"
        ]
    );
    ui.screenshot("chat-menu");
    click_said(&mut ui, "Add to task as finding…");
    assert_eq!(
        said_rows(&mut ui).unwrap(),
        ["#3 Other", "#1 Parent", "  #2 Child"]
    );
    ui.screenshot("chat-menu-tasks");
    // The whole answer, as its Markdown was written, by the model that
    // said it; its discussion was not at hand, and is read for it.
    click_said(&mut ui, "#1 Parent");
    assert_eq!(said_rows(&mut ui), None);
    let first = "Opus 5.5 · finding: The race is in `save`: two writes **cross**.";
    let parent_row = row_of(&mut ui, "#1 [Not started] Parent v 0/1");
    discussion_of_row(&mut ui, parent_row, &[first]);

    // With the task's tab shown, it is first; with a selection, only what
    // is selected is added.
    let bounds = ui
        .assistant(|assistant, _, _| assistant.part_bounds(0))
        .unwrap();
    // On the first word, "The".
    ui.double_click(
        f32::from(bounds.left()) + 14. + 10.,
        f32::from(bounds.top()) + 12. + 9.,
    );
    let selected = ui.assistant(|assistant, _, _| assistant.selected_said());
    assert_eq!(selected, "The");
    right_click_part(&mut ui, 0);
    click_said(&mut ui, "Add to task as finding…");
    assert_eq!(
        said_rows(&mut ui).unwrap(),
        ["#1 Parent", "  #2 Child", "#3 Other"]
    );
    click_said(&mut ui, "#1 Parent");
    let second = format!("Opus 5.5 · finding: {selected}");

    // A review made with another model, from its own conversation: by its
    // name, beside the finding. And a message of the user's own is by
    // them.
    ui.assistant(|assistant, window, cx| assistant.new_chat(window, cx));
    ui.assistant(|assistant, _, cx| {
        assistant.user_said("Is the fix right?");
        assistant.hear(
            vec![
                model("GPT-6-Luna"),
                answer("b1", "Yes; one nit in the test."),
                Event::TurnEnded { failure: None },
            ],
            cx,
        )
    });
    right_click_part(&mut ui, 1);
    click_said(&mut ui, "Add to task as review…");
    click_said(&mut ui, "#1 Parent");
    right_click_part(&mut ui, 0);
    click_said(&mut ui, "Add to task as finding…");
    click_said(&mut ui, "#1 Parent");
    ui.toggle_assistant();
    wait_for_discussion(
        &mut ui,
        &[
            first,
            &second,
            "GPT-6-Luna · review: Yes; one nit in the test.",
            "You · finding: Is the fix right?",
        ],
    );
    ui.mouse_move_free(EDITOR_LEFT + 5., 300.);
    ui.screenshot("discussion");
    // The tab shown, its discussion is told at once: the sidebar has
    // all four.
    assert_eq!(
        ui.sidebar(|sidebar, _, _| sidebar.thread_rows(1))
            .map(|rows| rows.len()),
        Some(4)
    );

    // A note being edited stays as a folder is added, which leaves the
    // project and its discussions as they are.
    click_head(&mut ui, "discussion-add");
    ui.type_text("mine");
    click_head(&mut ui, "discussion-save");
    // Down to it: it is under the bottom of the window.
    ui.mouse_move_free(EDITOR_LEFT + 200., 300.);
    ui.scroll(EDITOR_LEFT + 200., 300., 0., -2000.);
    click_entry(&mut ui, 4, "edit");
    ui.type_text(" too");
    let docs = ui.docs();
    ui.workspace(|workspace, window, cx| workspace.add_folders(vec![docs], window, cx));
    read(&mut ui);
    ui.wait_until("the discussion with the note", |ui| {
        discussion(ui).is_some_and(|rows| rows.len() == 5)
    });
    assert_eq!(editing(&mut ui).as_deref(), Some("mine too"));
    assert_eq!(
        discussion(&mut ui).unwrap()[4],
        "You · note: mine [editing]"
    );
    ui.key(shortcut('s'));
    wait_for_discussion(
        &mut ui,
        &[
            first,
            &second,
            "GPT-6-Luna · review: Yes; one nit in the test.",
            "You · finding: Is the fix right?",
            "You · note: mine too",
        ],
    );
}

/// Stands in for Claude Code asked for a draft: answers with one, in a
/// fenced block after a word, its title of letters of several bytes.
const DRAFTING: &str = r##"
while IFS= read -r line; do
  case "$line" in
    *'"type":"user"'*'Reply with one JSON object'*)
      printf '%s\n' '{"type":"system","subtype":"init","session_id":"d-1","model":"claude-opus-5-5"}'
      printf '%s\n' '{"type":"assistant","message":{"id":"d1","content":[{"type":"text","text":"Here it is.\n```json\n{\"title\": \"Réparer l’écriture\", \"summary\": \"Two writes cross in save.\", \"description\": \"Write through a temporary file in `save()`.\\nKeep its permissions.\", \"subtasks\": [\"Write atomically\", \"Test two saves at once\"]}\n```"}]}}'
      printf '%s\n' '{"type":"result","subtype":"success","is_error":false}' ;;
  esac
done
"##;

/// Answers a draft with words and no task.
const PROSE: &str = r##"
while IFS= read -r line; do
  case "$line" in
    *'"type":"user"'*)
      printf '%s\n' '{"type":"assistant","message":{"id":"p1","content":[{"type":"text","text":"I would rather talk about it first."}]}}'
      printf '%s\n' '{"type":"result","subtype":"success","is_error":false}' ;;
  esac
done
"##;

fn create_task_keys() -> &'static str {
    if cfg!(target_os = "macos") {
        "cmd-shift-t"
    } else {
        "ctrl-shift-t"
    }
}

fn draft_card(ui: &mut Ui) -> Option<Vec<String>> {
    ui.assistant(|assistant, _, _| assistant.draft_card())
}

fn click_draft(ui: &mut Ui, name: &str) {
    ui.draw();
    let (x, y) = ui
        .assistant(|assistant, _, _| assistant.draft_button(name))
        .unwrap_or_else(|| panic!("no button {name} on the card"));
    ui.click(x, y);
    ui.draw();
}

fn wait_for_draft(ui: &mut Ui, first: &str) {
    ui.wait_until("the draft", |ui| {
        draft_card(ui).is_some_and(|lines| lines[0].starts_with(first))
    });
}

/// Whether Chat → Create Task from Chat is greyed out.
fn create_task_disabled(ui: &mut Ui) -> bool {
    ui.workspace(|_, _, cx| {
        let menus = cx.get_menus().unwrap_or_default();
        let chat = menus
            .iter()
            .find(|menu| menu.name.as_ref() == "Chat")
            .expect("the Chat menu");
        chat.items
            .iter()
            .find_map(|item| match item {
                gpui::OwnedMenuItem::Action { name, disabled, .. }
                    if name == "Create Task from Chat" =>
                {
                    Some(*disabled)
                }
                _ => None,
            })
            .expect("Create Task from Chat")
    })
}

#[cfg(unix)]
pub fn drafted_from_the_chat() {
    use norma::model::agent::{Event, Provider, presence::Presence};

    let mut ui = Ui::new("issue-drafts");
    let store = ui.temp.join("issues");
    ui.workspace(|workspace, _, cx| workspace.use_issues(Some(store.clone()), cx));
    ui.toggle_assistant();
    let say = |ui: &mut Ui| {
        ui.assistant(|assistant, _, cx| {
            assistant.user_said("We must fix saving.");
            assistant.hear(
                vec![
                    Event::Started {
                        model: "Opus 5.5".to_string(),
                        conversation: None,
                    },
                    Event::Said {
                        block: "a1".to_string(),
                        text: "The race is in save: two writes cross.".to_string(),
                    },
                    Event::TurnEnded { failure: None },
                ],
                cx,
            )
        });
    };
    let refusal = |ui: &mut Ui| ui.assistant(|assistant, _, _| assistant.refusal());

    // Nothing said, nothing to draft from. In No project there are tasks
    // too: what refuses then is that no Claude Code is set up here.
    ui.key(create_task_keys());
    ui.draw();
    assert_eq!(draft_card(&mut ui), None);
    assert_eq!(
        refusal(&mut ui).as_deref(),
        Some("Nothing was said yet to draft a task from.")
    );
    say(&mut ui);
    ui.key(create_task_keys());
    ui.draw();
    assert_eq!(draft_card(&mut ui), None);
    assert!(
        refusal(&mut ui).is_some_and(|refusal| refusal.starts_with("Claude Code is not installed")),
        "{:?}",
        refusal(&mut ui)
    );

    let root = ui.project();
    ui.open_folders(&[&root]);
    ui.toggle_assistant();
    ui.show_tasks();
    read(&mut ui);
    ui.toggle_assistant();
    say(&mut ui);
    assert!(!create_task_disabled(&mut ui));
    let parts = ui.assistant(|assistant, _, _| assistant.transcript());
    assert_eq!(parts.len(), 2);

    // A model that does not answer: the card says it asks, until Cancel.
    ui.assistant(|assistant, _, _| {
        assistant.set_claude_program("/bin/sh", &["-c", "cat >/dev/null"])
    });
    ui.key(create_task_keys());
    ui.draw();
    assert_eq!(
        draft_card(&mut ui).unwrap(),
        ["Drafting a task with Opus 5.5…"]
    );
    let source = ui
        .assistant(|assistant, _, _| assistant.draft_source())
        .unwrap();
    assert_eq!(
        source,
        "**User:**\nWe must fix saving.\n\n**Assistant:**\nThe race is in save: two writes cross."
    );
    // One at a time.
    ui.key(create_task_keys());
    ui.draw();
    assert_eq!(
        refusal(&mut ui).as_deref(),
        Some("A task is already being drafted in this chat.")
    );
    ui.screenshot("asking");
    click_draft(&mut ui, "cancel");
    assert_eq!(draft_card(&mut ui), None);

    // Drafted: the title, the summary, the subtasks, the description's
    // length; nothing added to the conversation.
    ui.assistant(|assistant, _, _| assistant.set_claude_program("/bin/sh", &["-c", DRAFTING]));
    ui.key(create_task_keys());
    wait_for_draft(&mut ui, "Réparer");
    assert_eq!(
        draft_card(&mut ui).unwrap(),
        [
            "Réparer l’écriture",
            "Summary: Two writes cross in save.",
            "- Write atomically",
            "- Test two saves at once",
            "Description: 2 lines",
        ]
    );
    click_draft(&mut ui, "description");
    ui.screenshot("draft");
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.transcript()),
        parts
    );

    // Create task: the task, its subtasks, a note of where it came from,
    // and its tab shown; the card goes.
    click_draft(&mut ui, "create");
    ui.wait_until("the task to be made", |ui| {
        ui.sidebar(|sidebar, _, _| sidebar.issue_brief(3)).is_some()
    });
    assert_eq!(draft_card(&mut ui), None);
    assert_eq!(
        ui.sidebar(|sidebar, _, _| sidebar.issue_brief(1)).unwrap(),
        (
            "Réparer l’écriture".to_string(),
            "Two writes cross in save.".to_string(),
            "Write through a temporary file in `save()`.\nKeep its permissions.".to_string(),
            None
        )
    );
    let sub = |ui: &mut Ui, number| {
        ui.sidebar(move |sidebar, _, _| sidebar.issue_brief(number))
            .map(|(title, _, _, parent)| (title, parent))
    };
    assert_eq!(
        sub(&mut ui, 2),
        Some(("Write atomically".to_string(), Some(1)))
    );
    assert_eq!(
        sub(&mut ui, 3),
        Some(("Test two saves at once".to_string(), Some(1)))
    );
    let first = ui.sidebar(|sidebar, _, _| sidebar.issue_id_of(1));
    assert_eq!(ui.editor(|editor, _, _| editor.active_issue_id()), first);
    ui.wait_until("the note", |ui| {
        ui.sidebar(|sidebar, _, _| sidebar.thread_rows(1))
            .is_some_and(|rows| rows == ["Opus 5.5 · note: Drafted from the chat “Chat”."])
    });
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.transcript()),
        parts
    );

    // From the menu of what was said, of what is selected: only that is
    // told. Then added to the task, as a finding, its subtasks under it.
    let bounds = ui
        .assistant(|assistant, _, _| assistant.part_bounds(1))
        .unwrap();
    ui.double_click(
        f32::from(bounds.left()) + 14. + 10.,
        f32::from(bounds.top()) + 12. + 9.,
    );
    let selected = ui.assistant(|assistant, _, _| assistant.selected_said());
    assert_eq!(selected, "The");
    right_click_part(&mut ui, 1);
    click_said(&mut ui, "Create task from this…");
    wait_for_draft(&mut ui, "Réparer");
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.draft_source())
            .as_deref(),
        Some("The")
    );
    click_draft(&mut ui, "add");
    assert_eq!(
        said_rows(&mut ui).unwrap(),
        [
            "#1 Réparer l’écriture",
            "  #2 Write atomically",
            "  #3 Test two saves at once"
        ]
    );
    ui.screenshot("add-to");
    click_said(&mut ui, "#1 Réparer l’écriture");
    ui.wait_until("the finding", |ui| {
        ui.sidebar(|sidebar, _, _| sidebar.thread_rows(1))
            .is_some_and(|rows| rows.len() == 2)
    });
    assert_eq!(draft_card(&mut ui), None);
    assert_eq!(
        ui.sidebar(|sidebar, _, _| sidebar.thread_rows(1)).unwrap()[1],
        "Opus 5.5 · finding: **Réparer l’écriture**\n\nTwo writes cross in save.\n\n\
         Write through a temporary file in `save()`.\nKeep its permissions.\n\n\
         Subtasks:\n- Write atomically\n- Test two saves at once"
    );
    assert_eq!(
        sub(&mut ui, 4),
        Some(("Write atomically".to_string(), Some(1)))
    );
    assert_eq!(
        sub(&mut ui, 5),
        Some(("Test two saves at once".to_string(), Some(1)))
    );

    // Discard lets it go, and makes nothing.
    ui.key(create_task_keys());
    wait_for_draft(&mut ui, "Réparer");
    click_draft(&mut ui, "discard");
    assert_eq!(draft_card(&mut ui), None);
    assert!(ui.sidebar(|sidebar, _, _| sidebar.issue_brief(6)).is_none());

    // An answer that is no task: why, with Try again and Dismiss.
    ui.assistant(|assistant, _, _| assistant.set_claude_program("/bin/sh", &["-c", PROSE]));
    ui.key(create_task_keys());
    wait_for_draft(&mut ui, "Failed");
    assert_eq!(
        draft_card(&mut ui).unwrap(),
        ["Failed: The answer holds no task as JSON."]
    );
    ui.screenshot("failed");
    ui.assistant(|assistant, _, _| assistant.set_claude_program("/bin/sh", &["-c", DRAFTING]));
    click_draft(&mut ui, "retry");
    wait_for_draft(&mut ui, "Réparer");
    click_draft(&mut ui, "discard");
    ui.assistant(|assistant, _, _| assistant.set_claude_program("/bin/sh", &["-c", PROSE]));
    ui.key(create_task_keys());
    wait_for_draft(&mut ui, "Failed");
    click_draft(&mut ui, "dismiss");
    assert_eq!(draft_card(&mut ui), None);
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.transcript()),
        parts
    );

    // With no provider set up the item is greyed and the keys do nothing.
    for provider in [Provider::Claude, Provider::Ollama, Provider::Codex] {
        ui.assistant(move |assistant, _, cx| {
            assistant.set_presence(provider, Presence::Missing, cx)
        });
    }
    ui.draw();
    assert!(create_task_disabled(&mut ui));
    ui.key(create_task_keys());
    ui.draw();
    assert_eq!(draft_card(&mut ui), None);
}

fn branch_row(ui: &mut Ui) -> Option<String> {
    ui.editor(|editor, _, _| editor.issue_branch_row())
}

fn wait_for_branch(ui: &mut Ui, wanted: &str) {
    ui.wait_until(&format!("the branch's row to say {wanted}"), |ui| {
        branch_row(ui).as_deref() == Some(wanted)
    });
}

fn link_rows(ui: &mut Ui) -> Option<Vec<String>> {
    ui.editor(|editor, _, _| editor.issue_link_rows())
}

fn wait_for_links(ui: &mut Ui, wanted: &[&str]) {
    ui.wait_until("the links to be drawn", |ui| {
        link_rows(ui).is_some_and(|rows| rows == wanted)
    });
}

fn links_foot(ui: &mut Ui) -> Option<String> {
    ui.editor(|editor, _, _| editor.issue_links_foot())
}

fn wait_for_foot(ui: &mut Ui, wanted: &str) {
    ui.wait_until(&format!("under the links to be said {wanted}"), |ui| {
        links_foot(ui).as_deref() == Some(wanted)
    });
}

/// The branch git has checked out in `folder`.
fn checked_out(folder: &std::path::Path) -> String {
    let output = std::process::Command::new("git")
        .current_dir(folder)
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

/// A stand-in for `gh` that writes what it is asked to `log` and says
/// `said` (or fails, saying `said` on its errors, with `fails`).
fn stand_in_gh(ui: &Ui, name: &str, said: &str, fails: bool) -> std::path::PathBuf {
    let script = ui.temp.join(format!("{name}.sh"));
    let log = ui.temp.join(format!("{name}.log"));
    let answer = if fails {
        format!("printf '%s\\n' '{said}' >&2\nexit 1\n")
    } else {
        format!("cat <<'EOF'\n{said}\nEOF\n")
    };
    std::fs::write(
        &script,
        format!(
            "for a in \"$@\"; do printf '%s\\n' \"$a\" >> '{}'; done\n{answer}",
            log.display()
        ),
    )
    .unwrap();
    script
}

const GH_HINT: &str = "Install the GitHub CLI (gh) to find a branch's pull requests.";

pub fn branches_and_links() {
    let mut ui = Ui::new("issue-links");
    let store = ui.temp.join("issues");
    ui.workspace(|workspace, _, cx| workspace.use_issues(Some(store.clone()), cx));
    let root = ui.project();
    ui.open_folders(&[&root]);
    ui.show_tasks();
    read(&mut ui);
    new_issue(&mut ui, "Fix save");
    ui.click(TASKS_LEFT + 120., ui.task_row_y(0));
    assert_eq!(shown(&mut ui).as_deref(), Some("#1 [Not started] Fix save"));

    // The section is there, between the subtasks and the description:
    // no branch, no links, nothing under them; what the tab shows
    // otherwise is as before.
    wait_for_branch(&mut ui, "No branch.");
    assert_eq!(link_rows(&mut ui), Some(Vec::new()));
    assert_eq!(links_foot(&mut ui).as_deref(), Some(""));
    assert_eq!(
        shown_lines(&mut ui),
        [
            "== Summary",
            "!No summary. Click Edit to write one.",
            "== Description"
        ]
    );
    ui.screenshot("empty");

    // In no repository, Create branch and Use current are greyed: a click
    // does nothing.
    click_head(&mut ui, "branch-create");
    assert_eq!(branch_row(&mut ui).as_deref(), Some("No branch."));
    click_head(&mut ui, "branch-use");
    ui.draw();
    assert_eq!(branch_row(&mut ui).as_deref(), Some("No branch."));

    // Links need no repository. Add link: a field of one line, with the
    // keyboard; Enter adds the address, named from it.
    let pull = "https://github.com/acme/app/pull/123";
    click_head(&mut ui, "link-add");
    assert_eq!(editing_part(&mut ui), Some(IssuePart::Links));
    assert!(field_focused(&mut ui));
    ui.type_text(pull);
    ui.key("enter");
    assert_eq!(editing(&mut ui), None);
    wait_for_links(&mut ui, &[&format!("PR #123 <{pull}>")]);

    // What is not http or https is refused under the field, which stays.
    for bad in ["javascript:alert(1)", "file:///etc/passwd"] {
        click_head(&mut ui, "link-add");
        ui.type_text(bad);
        ui.key("enter");
        assert_eq!(editing(&mut ui).as_deref(), Some(bad));
        assert!(ui.editor(|editor, _, cx| editor.issue_link_refused(cx)));
        if bad.starts_with("javascript") {
            ui.screenshot("refused");
        }
        // Typing on: no longer said.
        ui.type_text("x");
        assert!(!ui.editor(|editor, _, cx| editor.issue_link_refused(cx)));
        ui.key("escape");
        assert_eq!(editing(&mut ui), None);
    }
    // One there already adds nothing, and the field goes.
    click_head(&mut ui, "link-add");
    ui.type_text(pull);
    ui.key("enter");
    assert_eq!(editing(&mut ui), None);
    ui.draw();
    assert_eq!(link_rows(&mut ui).unwrap(), [format!("PR #123 <{pull}>")]);
    // A click on its title opens it in the browser.
    click_head(&mut ui, "link-0");
    assert_eq!(
        ui.editor(|editor, _, _| editor.opened_link()).as_deref(),
        Some(pull)
    );

    if !has_git() {
        println!("     (no git here: the branch is not tested)");
        return;
    }
    // A repository, all of it committed; git is heard to change.
    let saved = root.join("save.txt");
    std::fs::write(&saved, "kept\r\nas is\n").unwrap();
    ui.git(&root, &["init"]);
    ui.git(&root, &["add", "."]);
    ui.git(&root, &["commit", "-m", "first"]);
    ui.disk_changed(&[root.join(".git/HEAD")]);
    ui.wait_until("git to say the branch", |ui| {
        ui.sidebar(|sidebar, _, _| sidebar.current_branch().map(str::to_string))
            .as_deref()
            == Some("main")
    });

    // Use current: the branch checked out, by name; the tree marks the
    // task being worked on. With no gh, a hint where Find would be.
    click_head(&mut ui, "branch-use");
    wait_for_branch(&mut ui, "main (current)");
    assert_eq!(tree(&mut ui), ["#1 [Not started] Fix save (on branch)"]);
    wait_for_foot(&mut ui, GH_HINT);
    // × forgets it; the branch itself stays.
    click_head(&mut ui, "branch-forget");
    wait_for_branch(&mut ui, "No branch.");
    assert_eq!(tree(&mut ui), ["#1 [Not started] Fix save"]);
    assert_eq!(checked_out(&root), "main");
    wait_for_foot(&mut ui, "");

    // Create branch asks first, on the row; Cancel makes none.
    std::fs::write(&saved, "changed\r\nnot committed\n").unwrap();
    click_head(&mut ui, "branch-create");
    assert_eq!(
        branch_row(&mut ui).as_deref(),
        Some("Create and switch to task-1-fix-save?")
    );
    ui.screenshot("create-question");
    click_head(&mut ui, "branch-cancel");
    assert_eq!(branch_row(&mut ui).as_deref(), Some("No branch."));
    assert_eq!(checked_out(&root), "main");
    // Create: git is on it, what was changed is carried along as it was,
    // and Source Control follows.
    click_head(&mut ui, "branch-create");
    click_head(&mut ui, "branch-confirm");
    wait_for_branch(&mut ui, "task-1-fix-save (current)");
    assert_eq!(checked_out(&root), "task-1-fix-save");
    assert_eq!(
        std::fs::read(&saved).unwrap(),
        b"changed\r\nnot committed\n"
    );
    ui.wait_until("Source Control to say the branch", |ui| {
        ui.git_rows()
            .first()
            .is_some_and(|row| row.ends_with(" on task-1-fix-save"))
    });
    assert_eq!(ui.editor(|editor, _, _| editor.issue_branch_error()), None);

    // A branch whose name is there already: git's words under the head,
    // and the task keeps no branch.
    ui.git(&root, &["branch", "task-2-other"]);
    new_issue(&mut ui, "Other");
    ui.click(TASKS_LEFT + 120., ui.task_row_y(0));
    assert_eq!(shown(&mut ui).as_deref(), Some("#2 [Not started] Other"));
    wait_for_branch(&mut ui, "No branch.");
    click_head(&mut ui, "branch-create");
    click_head(&mut ui, "branch-confirm");
    ui.wait_until("git's error", |ui| {
        ui.editor(|editor, _, _| editor.issue_branch_error())
            .is_some_and(|error| error.contains("already exists"))
    });
    assert_eq!(branch_row(&mut ui).as_deref(), Some("No branch."));
    assert_eq!(checked_out(&root), "task-1-fix-save");
    ui.screenshot("create-refused");

    // Back to the first. Find pull requests, with a stand-in for gh that
    // lists two, one linked already: the other is added, with its state.
    ui.click(TASKS_LEFT + 120., ui.task_row_y(1));
    assert_eq!(shown(&mut ui).as_deref(), Some("#1 [Not started] Fix save"));
    let second = "https://github.com/acme/app/pull/124";
    let listed = format!(
        r#"[{{"number":123,"title":"Fix save","url":"{pull}","state":"OPEN"}},{{"number":124,"title":"Speed up save","url":"{second}","state":"MERGED"}}]"#
    );
    let gh = stand_in_gh(&ui, "gh", &listed, false);
    let gh_path = gh.display().to_string();
    ui.sidebar(|sidebar, _, cx| sidebar.set_gh_program(Some(("/bin/sh", &[gh_path.as_str()])), cx));
    wait_for_foot(&mut ui, "[Find pull requests]");
    click_head(&mut ui, "links-find");
    wait_for_foot(&mut ui, "[Find pull requests] 1 added");
    wait_for_links(
        &mut ui,
        &[
            &format!("PR #123 <{pull}>"),
            &format!("PR #124 Speed up save · merged <{second}>"),
        ],
    );
    // It was asked for the branch's pull requests.
    let asked = std::fs::read_to_string(ui.temp.join("gh.log")).unwrap();
    assert!(asked.contains("--head\ntask-1-fix-save\n"), "{asked}");
    ui.screenshot("with-links");

    // One that fails: what it said.
    let failing = stand_in_gh(
        &ui,
        "gh-failing",
        "gh: To get started, run: gh auth login",
        true,
    );
    let failing_path = failing.display().to_string();
    ui.sidebar(|sidebar, _, cx| {
        sidebar.set_gh_program(Some(("/bin/sh", &[failing_path.as_str()])), cx)
    });
    click_head(&mut ui, "links-find");
    wait_for_foot(
        &mut ui,
        "[Find pull requests] gh: To get started, run: gh auth login",
    );
    // With none: the hint, no button.
    ui.sidebar(|sidebar, _, cx| sidebar.set_gh_program(None, cx));
    wait_for_foot(&mut ui, GH_HINT);
    ui.draw();
    assert!(
        ui.editor(|editor, _, _| editor.issue_button("links-find"))
            .is_none()
    );

    // × on a link, under the mouse, takes it away, with no question.
    ui.draw();
    let (x, y) = ui
        .editor(|editor, _, _| editor.issue_button("link-1"))
        .unwrap();
    ui.mouse_move_free(x, y);
    ui.draw();
    click_head(&mut ui, "link-remove-1");
    wait_for_links(&mut ui, &[&format!("PR #123 <{pull}>")]);

    // A subtask has the section too.
    let one = ui.sidebar(|sidebar, _, _| sidebar.issue_id_of(1)).unwrap();
    assert!(ui.sidebar(|sidebar, _, cx| sidebar.add_subtask(&one, "Sub", cx)));
    let three = ui.sidebar(|sidebar, _, _| sidebar.issue_id_of(3)).unwrap();
    ui.sidebar(|sidebar, _, cx| sidebar.reveal_issue(&three, cx));
    assert_eq!(shown(&mut ui).as_deref(), Some("#3 [Not started] Sub"));
    wait_for_branch(&mut ui, "No branch.");
    assert_eq!(link_rows(&mut ui), Some(Vec::new()));
    assert_eq!(
        shown_lines(&mut ui),
        [
            "== Summary",
            "!No summary. Click Edit to write one.",
            "== Description"
        ]
    );

    // Everything is kept: read again from where it is kept, the first
    // task has its branch and link.
    ui.workspace(|workspace, _, cx| workspace.use_issues(Some(store.clone()), cx));
    read(&mut ui);
    ui.sidebar(|sidebar, _, cx| sidebar.reveal_issue(&one, cx));
    assert_eq!(shown(&mut ui).as_deref(), Some("#1 [Not started] Fix save"));
    wait_for_branch(&mut ui, "task-1-fix-save (current)");
    wait_for_links(&mut ui, &[&format!("PR #123 <{pull}>")]);
}
