//! The folder of the project a chat works in: the chip under the
//! message, its default (the folder of the file shown, else the first by
//! name), its menu, which keeps the choice with the chat and starts the
//! provider anew in the folder chosen; the project's other folders handed
//! to Claude Code (`--add-dir`); and `@` listing the files of all of them.

use std::{fs, path::Path};

use gpui::{Pixels, Point};

use crate::assistant::{is_busy, transcript};
use crate::harness::Ui;

/// A stand-in for Claude Code that writes where it was started and what
/// it was given into `log`, a line each, then answers each message (by
/// an id of its process's own, as each answer of Claude Code's has).
#[cfg(unix)]
fn stand_in(ui: &Ui, log: &Path) -> String {
    let script = ui.temp.join("claude.sh");
    fs::write(
        &script,
        format!(
            r#"log='{}'
echo "start" >> "$log"
echo "pwd=$(pwd -P)" >> "$log"
for a in "$@"; do echo "arg=$a" >> "$log"; done
turn=0
while IFS= read -r line; do
  case "$line" in
    *'"type":"user"'*)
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

/// What each start of the stand-in was given: where it ran, and its
/// arguments.
fn starts(log: &Path) -> Vec<(String, Vec<String>)> {
    let mut starts: Vec<(String, Vec<String>)> = Vec::new();
    for line in fs::read_to_string(log).unwrap_or_default().lines() {
        if line == "start" {
            starts.push((String::new(), Vec::new()));
        } else if let Some(start) = starts.last_mut() {
            if let Some(pwd) = line.strip_prefix("pwd=") {
                start.0 = pwd.to_string();
            } else if let Some(arg) = line.strip_prefix("arg=") {
                start.1.push(arg.to_string());
            }
        }
    }
    starts
}

/// The folders given with `--add-dir`, in order.
fn added(args: &[String]) -> Vec<String> {
    args.windows(2)
        .filter(|pair| pair[0] == "--add-dir")
        .map(|pair| pair[1].clone())
        .collect()
}

fn chip(ui: &mut Ui) -> Option<String> {
    ui.assistant(|assistant, _, _| assistant.folder_chip())
}

fn at(point: Point<Pixels>) -> (f32, f32) {
    (f32::from(point.x), f32::from(point.y))
}

/// Opens the menu of folders from the chip.
fn open_menu(ui: &mut Ui) -> Vec<(String, bool)> {
    ui.draw();
    let center = ui
        .assistant(|assistant, _, _| assistant.folder_chip_center())
        .expect("the chip painted");
    let (x, y) = at(center);
    ui.click(x, y);
    ui.assistant(|assistant, _, _| assistant.folder_menu())
        .expect("the menu of folders open")
}

/// Chooses the row `index` of the open menu of folders.
fn choose(ui: &mut Ui, index: usize) {
    ui.draw();
    let center = ui
        .assistant(|assistant, _, _| assistant.folder_row_center(index))
        .expect("the row painted");
    let (x, y) = at(center);
    ui.click(x, y);
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.folder_menu()),
        None
    );
}

fn say(ui: &mut Ui, text: &str) {
    let before = transcript(ui).len();
    ui.type_text(text);
    ui.key("enter");
    ui.wait_until("the answer", |ui| {
        transcript(ui).len() >= before + 2 && !is_busy(ui)
    });
}

#[cfg(unix)]
pub fn chosen_and_kept() {
    let mut ui = Ui::new("chat-folder");
    let alpha = ui.temp.join("alpha");
    let beta = ui.temp.join("beta");
    fs::create_dir_all(alpha.join("src")).unwrap();
    fs::create_dir_all(&beta).unwrap();
    fs::write(alpha.join("a.txt"), "a\n").unwrap();
    fs::write(beta.join("b.txt"), "b\n").unwrap();
    let alpha = fs::canonicalize(&alpha).unwrap();
    let beta = fs::canonicalize(&beta).unwrap();
    let kept = ui.temp.join("chats");
    let log = ui.temp.join("claude.log");
    ui.workspace(|workspace, _, cx| workspace.use_chats(Some(kept.clone()), cx));
    let script = stand_in(&ui, &log);
    ui.assistant(|assistant, _, _| assistant.set_claude_program("/bin/sh", &[&script]));
    // Opened in the other order: the first is the first by name.
    ui.open_folders(&[&beta, &alpha]);
    ui.toggle_assistant();

    // A new chat works in the project's first folder, then in the folder
    // of the file the editor shows.
    assert_eq!(chip(&mut ui).as_deref(), Some("alpha"));
    ui.click_row("b.txt");
    assert_eq!(chip(&mut ui).as_deref(), Some("beta"));
    ui.screenshot("default");

    // The menu lists the project's folders, the one it works in ticked;
    // one chosen stays, whatever the editor shows.
    assert_eq!(
        open_menu(&mut ui),
        [("alpha".to_string(), false), ("beta".to_string(), true)]
    );
    ui.screenshot("menu");
    choose(&mut ui, 0);
    assert_eq!(chip(&mut ui).as_deref(), Some("alpha"));
    ui.click_row("a.txt");
    ui.click_row("b.txt");
    assert_eq!(chip(&mut ui).as_deref(), Some("alpha"));

    // `@` lists the files of every folder, by their folder's name; one of
    // another folder than the chat's is written in full.
    ui.assistant(|assistant, window, cx| assistant.focus_message(window, cx));
    ui.type_text("see @");
    ui.wait_until("the files of both folders", |ui| {
        ui.assistant(|assistant, _, _| assistant.mention_rows())
            .is_some_and(|(rows, _)| {
                rows.contains(&"alpha/a.txt".to_string())
                    && rows.contains(&"beta/b.txt".to_string())
            })
    });
    ui.type_text("b.t");
    ui.wait_until("b.txt first", |ui| {
        ui.assistant(|assistant, _, _| assistant.mention_rows())
            .is_some_and(|(rows, _)| rows.first().map(String::as_str) == Some("beta/b.txt"))
    });
    ui.key("tab");
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.message()),
        format!("see @{} ", beta.join("b.txt").display())
    );
    ui.key(if cfg!(target_os = "macos") {
        "cmd-a"
    } else {
        "ctrl-a"
    });
    ui.key("backspace");

    // Sent: Claude Code is started in the chat's folder and given the
    // project's other folder.
    say(&mut ui, "hello");
    let first = starts(&log);
    assert_eq!(first.len(), 1);
    assert_eq!(Path::new(&first[0].0), alpha);
    assert_eq!(added(&first[0].1), [beta.display().to_string()]);
    ui.screenshot("answered");

    // Kept with the chat.
    ui.assistant(|assistant, _, _| assistant.save_all_now());
    let written: String = fs::read_dir(&kept)
        .unwrap()
        .flat_map(|key| fs::read_dir(key.unwrap().path()).unwrap())
        .map(|file| fs::read_to_string(file.unwrap().path()).unwrap())
        .collect();
    assert!(
        written.contains(&format!("\"folder\": \"{}\"", alpha.display()))
            || written.contains(&format!("\"folder\":\"{}\"", alpha.display())),
        "{written}"
    );

    // Another folder for a chat that started: its Claude Code starts
    // anew there with the next message, not going on with the old
    // conversation, and a note says so.
    open_menu(&mut ui);
    choose(&mut ui, 1);
    assert_eq!(chip(&mut ui).as_deref(), Some("beta"));
    assert_eq!(
        transcript(&mut ui).last().map(String::as_str),
        Some(
            "note: Works in beta now: Claude Code starts anew there with the next message, \
             and what was said goes with it."
        )
    );
    say(&mut ui, "again");
    let second = starts(&log);
    assert_eq!(second.len(), 2);
    assert_eq!(Path::new(&second[1].0), beta);
    assert_eq!(added(&second[1].1), [alpha.display().to_string()]);
    assert!(
        !second[1].1.contains(&"--resume".to_string()),
        "{:?}",
        second[1].1
    );

    // In No project there is no chip: it works in the scratch folder.
    ui.workspace(|workspace, window, cx| workspace.switch_project(None, window, cx));
    ui.draw();
    assert_eq!(
        ui.workspace(|workspace, _, _| workspace.current_project().cloned()),
        None
    );
    assert_eq!(chip(&mut ui), None);
}

/// A chat goes on in its folder as folders are added to the project, and
/// in another once its own is taken out; opened again, it works where it
/// was kept and goes on with its conversation there.
#[cfg(unix)]
pub fn follows_the_project() {
    let mut ui = Ui::new("chat-folder-follows");
    let alpha = ui.temp.join("alpha");
    let beta = ui.temp.join("beta");
    fs::create_dir_all(&alpha).unwrap();
    fs::create_dir_all(&beta).unwrap();
    fs::write(beta.join("b.txt"), "b\n").unwrap();
    let alpha = fs::canonicalize(&alpha).unwrap();
    let beta = fs::canonicalize(&beta).unwrap();
    let kept = ui.temp.join("chats");
    let log = ui.temp.join("claude.log");
    ui.workspace(|workspace, _, cx| workspace.use_chats(Some(kept.clone()), cx));
    let script = stand_in(&ui, &log);
    ui.assistant(|assistant, _, _| assistant.set_claude_program("/bin/sh", &[&script]));
    ui.open_folders(&[&beta]);
    ui.toggle_assistant();
    assert_eq!(chip(&mut ui).as_deref(), Some("beta"));
    say(&mut ui, "hello");
    assert_eq!(starts(&log).len(), 1);
    assert!(added(&starts(&log)[0].1).is_empty());

    // A folder added, first by name: the chat stays where it is, and its
    // Claude Code goes on.
    ui.workspace(|workspace, window, cx| workspace.add_folders(vec![alpha.clone()], window, cx));
    ui.draw();
    assert_eq!(chip(&mut ui).as_deref(), Some("beta"));
    say(&mut ui, "again");
    assert_eq!(starts(&log).len(), 1);

    // Its folder taken out of the project: it works in the other, says
    // so, and its Claude Code starts anew there, not going on with the
    // conversation of the folder it left.
    ui.workspace(|workspace, _, cx| {
        let roots: Vec<_> = workspace
            .sidebar()
            .read(cx)
            .tree()
            .rows()
            .iter()
            .filter(|row| row.depth == 0 && row.name.as_ref() == "beta")
            .map(|row| row.root)
            .collect();
        workspace.sidebar().clone().update(cx, |sidebar, cx| {
            for root in roots {
                sidebar.remove_folder(root, cx);
            }
        });
    });
    ui.draw();
    assert_eq!(chip(&mut ui).as_deref(), Some("alpha"));
    assert_eq!(
        transcript(&mut ui).last().map(String::as_str),
        Some("note: beta is no longer in the project: this chat works in alpha now.")
    );
    say(&mut ui, "third");
    let third = starts(&log);
    assert_eq!(third.len(), 2);
    assert_eq!(Path::new(&third[1].0), alpha);
    assert!(
        !third[1].1.contains(&"--resume".to_string()),
        "{:?}",
        third[1].1
    );

    // Kept, left and opened again: in alpha, going on with what Claude
    // Code keeps for it there.
    ui.assistant(|assistant, _, cx| assistant.leave(cx));
    ui.draw();
    let id = fs::read_dir(&kept)
        .unwrap()
        .flat_map(|key| fs::read_dir(key.unwrap().path()).unwrap())
        .filter_map(|file| {
            let path = file.unwrap().path();
            let text = fs::read_to_string(&path).ok()?;
            text.contains("third")
                .then(|| path.file_stem().unwrap().to_string_lossy().into_owned())
        })
        .next()
        .expect("the chat kept");
    ui.wait_until("the chat kept, read", |ui| {
        ui.assistant(|assistant, window, cx| assistant.open_saved(&id, window, cx));
        !transcript(ui).is_empty()
    });
    assert_eq!(chip(&mut ui).as_deref(), Some("alpha"));
    say(&mut ui, "fourth");
    let fourth = starts(&log);
    assert_eq!(fourth.len(), 3);
    assert_eq!(Path::new(&fourth[2].0), alpha);
    assert!(
        fourth[2]
            .1
            .windows(2)
            .any(|pair| pair[0] == "--resume" && pair[1] == "s-1")
    );
}
