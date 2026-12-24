//! Chats started from a task: New Chat from Task, last of a task's menu,
//! and Chat in its tab's head; the chip under the message (`#1 title`, a
//! click showing the task's tab, × unlinking); the task's block carried
//! by the first message only, and kept; the mark in the tree of a task
//! that has chats, open or kept; and a task deleted under its chat.

use std::{fs, path::Path};

use gpui::{Pixels, Point};
use norma::model::issues::Brief;
use norma::ui::{assistant::TASK_REMOVED, layout::issues_add_center};

use crate::assistant::{is_busy, transcript};
use crate::harness::{TASKS_LEFT, TASKS_RIGHT, Ui};

/// The first line of a task's block, as the model writes it.
const HEAD: &str = "This chat is about a task of the project's tracker:";

/// A stand-in for Claude Code that writes each line it is given into
/// `log` (with `printf`, so nothing in it is read as an escape), then
/// answers each message.
#[cfg(unix)]
fn stand_in(ui: &Ui, log: &Path) -> String {
    let script = ui.temp.join("claude.sh");
    fs::write(
        &script,
        format!(
            r#"log='{}'
turn=0
while IFS= read -r line; do
  case "$line" in
    *'"type":"user"'*)
      printf '%s\n' "$line" >> "$log"
      turn=$((turn+1))
      echo '{{"type":"system","subtype":"init","session_id":"s-1","model":"claude-opus-5-5"}}'
      echo '{{"type":"assistant","message":{{"id":"m'$$-$turn'","content":[{{"type":"text","text":"Done"}}]}}}}'
      echo '{{"type":"result","subtype":"success","is_error":false}}' ;;
  esac
done
"#,
            log.display()
        ),
    )
    .unwrap();
    script.display().to_string()
}

/// The messages the stand-in was sent, in order.
fn sent(log: &Path) -> Vec<String> {
    fs::read_to_string(log)
        .unwrap_or_default()
        .lines()
        .map(String::from)
        .collect()
}

fn say(ui: &mut Ui, text: &str) {
    ui.assistant(|assistant, window, cx| assistant.focus_message(window, cx));
    let before = transcript(ui).len();
    ui.type_text(text);
    ui.key("enter");
    ui.wait_until("the answer", |ui| {
        transcript(ui).len() >= before + 2 && !is_busy(ui)
    });
}

fn chip(ui: &mut Ui) -> Option<String> {
    ui.assistant(|assistant, _, _| assistant.task_chip())
}

fn tree(ui: &mut Ui) -> Vec<String> {
    ui.sidebar(|sidebar, _, _| sidebar.issue_tree_rows())
}

fn at(point: Point<Pixels>) -> (f32, f32) {
    (f32::from(point.x), f32::from(point.y))
}

#[cfg(unix)]
pub fn started_from_a_task() {
    let mut ui = Ui::new("task-chats");
    let issues = ui.temp.join("issues");
    let kept = ui.temp.join("chats");
    let log = ui.temp.join("claude.log");
    ui.workspace(|workspace, _, cx| {
        workspace.use_issues(Some(issues.clone()), cx);
        workspace.use_chats(Some(kept.clone()), cx);
    });
    let script = stand_in(&ui, &log);
    ui.assistant(|assistant, _, _| assistant.set_claude_program("/bin/sh", &[&script]));
    let root = ui.project();
    ui.open_folders(&[&root]);
    ui.show_tasks();
    ui.wait_until("the tasks to be read", |ui| {
        ui.sidebar(|sidebar, _, _| sidebar.issues_known())
    });
    let (x, y) = issues_add_center(TASKS_RIGHT, ui.tasks_top());
    ui.click(x, y);
    ui.type_text("Fix save");
    ui.key("enter");
    let id = ui
        .sidebar(|sidebar, _, _| sidebar.issue_id(0))
        .expect("the task");
    let task = id.clone();
    ui.sidebar(move |sidebar, _, cx| {
        assert!(sidebar.summarize_issue(&task, "Saving loses the last line.", cx));
        assert!(sidebar.describe_issue(&task, "Steps:\n1. Type.\n2. Save.", cx));
    });
    ui.toggle_assistant();
    assert_eq!(tree(&mut ui), ["#1 [Not started] Fix save"]);

    // New Chat from Task, last of the task's menu.
    let row = (TASKS_LEFT + 120., ui.task_row_y(0));
    ui.right_click(row.0, row.1);
    let menu = ui.context_menu().expect("the menu");
    assert_eq!(
        &menu[menu.len() - 3..],
        ["-", "New Subtask…", "New Chat from Task"]
    );
    ui.click_context_item(row, 7, 2);
    assert!(ui.context_menu().is_none());
    ui.draw();
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.linked_task()),
        Some(id.clone())
    );
    assert_eq!(chip(&mut ui).as_deref(), Some("#1 Fix save"));
    assert_eq!(tree(&mut ui), ["#1 [Not started] Fix save (chats)"]);
    ui.screenshot("linked");

    // The first message carries the task's block, said and kept; the
    // second nothing more.
    say(&mut ui, "hello");
    let first = transcript(&mut ui)[0].clone();
    let block = Brief {
        number: 1,
        title: "Fix save".into(),
        summary: "Saving loses the last line.".into(),
        description: "Steps:\n1. Type.\n2. Save.".into(),
    }
    .block();
    assert_eq!(first, format!("me: hello\n\n{block}"));
    say(&mut ui, "again");
    let messages = sent(&log);
    assert_eq!(messages.len(), 2);
    assert!(messages[0].contains(HEAD), "{}", messages[0]);
    assert!(messages[0].contains("Saving loses the last line."));
    assert!(!messages[1].contains(HEAD), "{}", messages[1]);
    assert_eq!(chip(&mut ui).as_deref(), Some("#1 Fix save"));
    ui.screenshot("told");

    // A click on the chip shows the task's tab.
    ui.draw();
    let (x, y) = at(ui
        .assistant(|assistant, _, _| assistant.task_chip_center())
        .expect("the chip painted"));
    ui.click(x, y);
    assert_eq!(ui.tab_titles(), ["#1 Fix save"]);

    // Closed, the chat is kept with its task, and the task keeps its
    // mark; opened again, it is linked and has told it already.
    ui.assistant(|assistant, _, _| assistant.save_all_now());
    let written: String = fs::read_dir(&kept)
        .unwrap()
        .flat_map(|key| fs::read_dir(key.unwrap().path()).unwrap())
        .map(|file| fs::read_to_string(file.unwrap().path()).unwrap())
        .collect();
    assert!(
        written.contains(&format!("\"task\":\"{id}\""))
            || written.contains(&format!("\"task\": \"{id}\"")),
        "{written}"
    );
    ui.assistant(|assistant, _, cx| {
        let index = assistant.active();
        assistant.close(index, cx)
    });
    ui.draw();
    assert_eq!(chip(&mut ui), None);
    ui.wait_until("the kept chats to be listed", |ui| {
        ui.assistant(|assistant, _, _| assistant.history_is_settled())
    });
    ui.draw();
    assert_eq!(tree(&mut ui), ["#1 [Not started] Fix save (chats)"]);
    let saved = ui
        .assistant(|assistant, _, _| assistant.history_ids())
        .unwrap()[0]
        .clone();
    ui.wait_until("the chat opened again", |ui| {
        ui.assistant(|assistant, window, cx| assistant.open_saved(&saved, window, cx));
        !transcript(ui).is_empty()
    });
    ui.draw();
    assert_eq!(chip(&mut ui).as_deref(), Some("#1 Fix save"));
    say(&mut ui, "third");
    assert!(!sent(&log).last().unwrap().contains(HEAD));

    // × unlinks it, with no question: the task stays, and has no mark.
    ui.draw();
    let (x, y) = at(ui
        .assistant(|assistant, _, _| assistant.task_unlink_center())
        .expect("the × painted"));
    ui.click(x, y);
    assert_eq!(chip(&mut ui), None);
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.linked_task()),
        None
    );
    ui.draw();
    assert_eq!(tree(&mut ui), ["#1 [Not started] Fix save"]);
    ui.screenshot("unlinked");

    // Chat in the task's tab starts another, linked.
    ui.draw();
    let (x, y) = ui
        .editor(|editor, _, _| editor.issue_button("chat"))
        .expect("Chat in the head");
    ui.click(x, y);
    ui.draw();
    assert_eq!(transcript(&mut ui), Vec::<String>::new());
    assert_eq!(chip(&mut ui).as_deref(), Some("#1 Fix save"));
    assert_eq!(tree(&mut ui), ["#1 [Not started] Fix save (chats)"]);

    // The task deleted: the chip says so, and nothing is told of it.
    let task = id.clone();
    ui.sidebar(move |sidebar, _, cx| sidebar.delete_issue(&task, cx));
    ui.draw();
    assert_eq!(chip(&mut ui).as_deref(), Some(TASK_REMOVED));
    ui.screenshot("removed");
    say(&mut ui, "after");
    assert!(!sent(&log).last().unwrap().contains(HEAD));
    assert_eq!(transcript(&mut ui)[0], "me: after");
}
