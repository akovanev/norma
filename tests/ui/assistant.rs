//! The assistant, to the left of the text.
//!
//! Neither the user's own Claude Code nor their Ollama is ever started
//! here: a shell script stands in for the one, and a server in this
//! program for the other.

use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    thread,
    time::Duration,
};

use norma::app::actions::{
    NewChat, Paste, SelectAll, ToggleEditor, ToggleSessions, ToggleSidebar, Undo,
};
use norma::model::agent::{Asks, Command, Event, Model, Provider, Spent, Tool, Use};
use norma::ui::assistant::COMMAND_ROWS;
use norma::ui::assistant::{
    ATTACHED_REMOVE_SIZE, ATTACHED_SIZE, AssistantPanel, FOLDER_ROW_HEIGHT, MENU_ROW_HEIGHT,
    MenuRow, WELCOME_SHARE,
};

use norma::ui::assistant::{HISTORY_HEADING_HEIGHT, SESSION_ROW_HEIGHT};
use norma::ui::layout::{RailButton, rail_button_center};

use crate::harness::{ASSISTANT_WIDTH, EDITOR_RIGHT, SIDEBAR_LEFT, SIDEBAR_RIGHT, Ui, shortcut};

/// The window, and the panel in it: as wide as the harness takes it to
/// have been dragged, all that the text's 220 leave beside the
/// sidebar's 260 and the rail's 44.
const WINDOW: (f32, f32) = (900., 560.);
const PANEL_WIDTH: f32 = ASSISTANT_WIDTH;
const PANEL_LEFT: f32 = 0.;
pub(crate) const PANEL_RIGHT: f32 = PANEL_LEFT + PANEL_WIDTH;
/// The row of tabs: under the menu bar.
const TABS_Y: f32 = 28. + 15.;
const FIRST_TAB: (f32, f32) = (PANEL_LEFT + 30., TABS_Y);
/// The button at the right end of the row of tabs: a new chat.
const NEW_CHAT: (f32, f32) = (PANEL_RIGHT - 8. - 11., TABS_Y);
/// The button that sends and stops, and the one of the models, in the
/// row under the message.
pub(crate) const SEND: (f32, f32) = (PANEL_RIGHT - 12. - 1. - 6. - 14., WINDOW.1 - 12. - 1. - 16.);
pub(crate) const MODEL: (f32, f32) = (PANEL_LEFT + 12. + 1. + 6. + 30., SEND.1);
/// Somewhere in the message.
const MESSAGE: (f32, f32) = (PANEL_LEFT + 100., WINDOW.1 - 12. - 1. - 32. - 24.);

/// The bottom edge of the box the message is in, of two rows: near the
/// bottom of the window once something was said (over the chip of the
/// folder it works in, in a project), and before that under
/// the welcome, which starts under the tabs and takes its share of the
/// panel's height (the whole of it, tabs and all), so the box grows
/// downwards with its pictures.
fn box_bottom(ui: &mut Ui) -> f32 {
    if !transcript(ui).is_empty() {
        // In a project the folder it works in is under the box.
        let chip = ui.assistant(|assistant, _, _| assistant.folder_chip().is_some());
        return WINDOW.1 - 12. - if chip { FOLDER_ROW_HEIGHT } else { 0. };
    }
    let pictures = ui.assistant(|assistant, _, _| assistant.attached().len());
    let top = 28. + 30. + (WINDOW.1 - 28.) * WELCOME_SHARE + 4.;
    let pictures = if pictures > 0 { 8. + ATTACHED_SIZE } else { 0. };
    top + 1. + pictures + (8. + 2. * 20. + 4.) + 32. + 1.
}

/// Where `at`, a place measured for a message at the bottom of the
/// window, is now.
pub(crate) fn place(ui: &mut Ui, at: (f32, f32)) -> (f32, f32) {
    (at.0, at.1 - (WINDOW.1 - 12. - box_bottom(ui)))
}

fn click_at(ui: &mut Ui, at: (f32, f32)) {
    let at = place(ui, at);
    ui.click(at.0, at.1);
}

/// An answer as a model writes one.
const ANSWER: &str = "## How saving works\n\nA change is saved **by itself** a second after the last one, in `saving.rs`. \
It never replaces a file that *something else* changed: see [the rules](CLAUDE.md) or <https://example.com/docs>.\n\n\
1. The text is written to a file beside the real one.\n2. That file takes the place of the real one:\n   - only if the real one is as it was read,\n   - and ~~never~~ not otherwise.\n\n\
```rust\n/// Writes `text` unless the file changed.\npub fn write_if_unchanged(path: &Path, text: &str) -> io::Result<()> {\n    let stamp = Stamp::of(path)?; // size, time, which file\n    fs::write(path, text)\n}\n```\n\n\
| Case | Saved |\n|------|-------|\n| Unchanged on disk | yes |\n| Changed by `git` | **no** |\n\n\
> Only one write per file runs at a time.\n\n- [x] Auto-save\n- [ ] A setting for its delay\n";

/// Stands in for Claude Code: answers what it reads as Claude Code would.
/// It takes `/cost` and `/advisor opus`. "tool" in a message makes it ask
/// to use one, "slow" makes it start an
/// answer that only an interrupt ends, and a picture makes it say so.
#[cfg(unix)]
const CLAUDE: &str = r#"
case "$*" in *"--model haiku"*) model=claude-haiku-5-5 ;; *) model=claude-opus-5-5 ;; esac
case "$*" in *"--resume s-1"*) resumed=" (resumed)" ;; *) resumed="" ;; esac
# As Claude Code does with a conversation it no longer has.
if [ -n "$resumed" ] && [ -e .forget ]; then
  echo '{"type":"result","subtype":"error_during_execution","is_error":true,"errors":["no conversation"]}'
  echo 'No conversation found with session ID: s-1' >&2
  exit 1
fi
init() { echo '{"type":"system","subtype":"init","session_id":"s-1","model":"'$model'"}'; }
say() { echo '{"type":"assistant","message":{"id":"'$1'","content":[{"type":"text","text":"'"$2"'"}]}}'; }
done_turn() { echo '{"type":"result","subtype":"success","is_error":false}'; }
turn=0
while IFS= read -r line; do
  case "$line" in
    *'"initialize"'*) echo '{"type":"control_response","response":{"subtype":"success","request_id":"norma-initialize","response":{"commands":[{"name":"usage","description":"Show session cost, plan usage","argumentHint":"","aliases":["cost","stats"]},{"name":"advisor","description":"Let Claude consult a stronger model","argumentHint":"[fable|opus|sonnet|off]"},{"name":"compact","description":"Free up context by summarizing the conversation so far","argumentHint":"<optional custom summarization instructions>"},{"name":"context","description":"Show current context usage","argumentHint":""},{"name":"code-review","description":"Review the current diff","argumentHint":"[low|medium|high]","aliases":["review"]},{"name":"__remote-workflow","description":"Kept for itself"}],"models":[{"value":"default","displayName":"Default (recommended)","description":"Opus 5.5","resolvedModel":"claude-opus-5-5"},{"value":"opus","displayName":"Opus 5.5","description":"For complex work","resolvedModel":"claude-opus-5-5"},{"value":"haiku","displayName":"Haiku 5.5","description":"Fastest","resolvedModel":"claude-haiku-5-5"},{"value":"claude-opus-4-6","displayName":"Opus 4.6","description":"Older","overflow":true}]}}}' ;;
    *'"set_model"'*) case "$line" in *'"opus"'*) model=claude-opus-5-5 ;; *'"haiku"'*) model=claude-haiku-5-5 ;; esac ;;
    *'"type":"user"'*)
      turn=$((turn+1)); init
      case "$line" in
        *'"type":"image"'*) say m$turn "A picture, from $model"; done_turn ;;
        *'"text":"/cost"'*) say m$turn "Usage: 3% of the session"; done_turn ;;
        *'"text":"/advisor opus"'*) say m$turn "Advisor: Opus"; done_turn ;;
        *slow*) echo '{"type":"stream_event","event":{"type":"message_start","message":{"id":"m'$turn'"}}}'
                echo '{"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}}'
                echo '{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"One, two"}}}' ;;
        *tool*) echo '{"type":"assistant","message":{"id":"m'$turn'","content":[{"type":"tool_use","id":"toolu_'$turn'","name":"Bash","input":{"command":"ls -la"}}]}}'
                echo '{"type":"control_request","request_id":"ask-'$turn'","request":{"subtype":"can_use_tool","tool_name":"Bash","input":{"command":"ls -la"},"tool_use_id":"toolu_'$turn'"}}' ;;
        *) say m$turn "Hello **there**, from $model$resumed"; done_turn ;;
      esac ;;
    *'"behavior":"allow"'*) echo '{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"toolu_'$turn'","content":"README.md"}]}}'; say a$turn 'It ran.'; done_turn ;;
    *'"behavior":"deny"'*) say d$turn 'It did not run.'; done_turn ;;
    *'"interrupt"'*) echo '{"type":"result","subtype":"error_during_execution","is_error":true,"errors":["interrupted"]}' ;;
  esac
done
"#;

/// Stands in for Ollama: lists two models and answers a chat a piece at a
/// time. Gives the address it listens at.
pub(crate) fn ollama() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else {
                break;
            };
            thread::spawn(move || answer(stream));
        }
    });
    address
}

fn answer(mut stream: TcpStream) {
    let mut from = BufReader::new(stream.try_clone().unwrap());
    let mut first = String::new();
    from.read_line(&mut first).unwrap();
    let mut length = 0;
    loop {
        let mut header = String::new();
        from.read_line(&mut header).unwrap();
        if header.trim().is_empty() {
            break;
        }
        if let Some(value) = header.to_ascii_lowercase().strip_prefix("content-length:") {
            length = value.trim().parse().unwrap();
        }
    }
    let mut body = vec![0; length];
    from.read_exact(&mut body).unwrap();
    let body = String::from_utf8(body).unwrap();
    if first.starts_with("GET /api/tags") {
        let models = r#"{"models":[{"name":"qwen:latest","details":{"parameter_size":"4B","quantization_level":"Q4_0"}},{"name":"llama3.2:3b","details":{"parameter_size":"3.2B"}}]}"#;
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{models}",
            models.len()
        )
        .ok();
        return;
    }
    // The messages that came with pictures. As Ollama 0.40 answers for
    // a model that can't see: qwen here.
    let pictures = body.matches("\"images\":[").count();
    if pictures > 0 && body.contains("\"model\":\"qwen:latest\"") {
        let refusal = r#"{"error":"Multimodal data provided, but model does not support multimodal requests."}"#;
        write!(
            stream,
            "HTTP/1.1 400 Bad Request\r\nContent-Length: {}\r\n\r\n{refusal}",
            refusal.len()
        )
        .ok();
        return;
    }
    let shown = match pictures {
        0 => String::new(),
        _ => format!(", shown {pictures}"),
    };
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n"
    )
    .ok();
    let mut chunk = |text: &str| {
        write!(stream, "{:x}\r\n{text}\r\n", text.len()).ok();
        stream.flush().ok();
    };
    // Which model was asked, and how much it was told.
    let model = if body.contains("\"model\":\"qwen:latest\"") {
        "qwen"
    } else {
        "another"
    };
    // What was said, not where the user is (the system message, which
    // the model's own tests look at).
    let told = body.matches("\"role\"").count() - body.matches("\"role\":\"system\"").count();
    // Asked to read, it uses the tool it was given for that; answered
    // by the tool (the last message is its), it says something.
    let last = body.rfind("\"role\":\"").map_or("", |at| &body[at + 8..]);
    // Which file is what was said last.
    let reads = if last.contains("read the env") {
        Some(".env")
    } else if body.contains("read the readme") {
        Some("README.md")
    } else {
        None
    };
    if let Some(path) = reads.filter(|_| body.contains("\"tools\"") && !last.starts_with("tool")) {
        chunk(&format!(
            "{{\"message\":{{\"content\":\"\",\"tool_calls\":[{{\"id\":\"c1\",\"function\":\
             {{\"name\":\"read_file\",\"arguments\":{{\"path\":\"{path}\"}}}}}}]}},\"done\":true}}\n"
        ));
        chunk("");
        return;
    }
    chunk("{\"message\":{\"content\":\"Hi from \"},\"done\":false}\n");
    chunk(&format!(
        "{{\"message\":{{\"content\":\"`{model}`, told {told}{shown}.\"}},\"done\":true}}\n"
    ));
    chunk("");
}

pub(crate) fn tool(id: &str, name: &str, summary: &str, detail: &str, is_diff: bool) -> Tool {
    Tool {
        id: id.to_string(),
        name: name.to_string(),
        summary: summary.to_string(),
        is_path: summary.contains('/'),
        detail: detail.to_string(),
        is_diff,
    }
}

pub(crate) fn said(block: &str, text: &str) -> Event {
    Event::Said {
        block: block.to_string(),
        text: text.to_string(),
    }
}

pub(crate) fn transcript(ui: &mut Ui) -> Vec<String> {
    ui.assistant(|assistant, _, _| assistant.transcript())
}

fn message(ui: &mut Ui) -> String {
    ui.assistant(|assistant, _, _| assistant.message())
}

pub(crate) fn is_busy(ui: &mut Ui) -> bool {
    ui.assistant(|assistant, _, _| assistant.is_busy())
}

pub(crate) fn titles(ui: &mut Ui) -> Vec<String> {
    ui.assistant(|assistant, _, _| assistant.titles())
}

/// How tall the line of names a run of tools is made into is, and the
/// gap between it and a card under it.
const RUN_LINE: f32 = 22.;
const RUN_GAP: f32 = 8.;

/// Where to click a button at the right of the bottom row of the card in
/// the part at `index`: `from_right` from the card's right edge.
pub(crate) fn card_button(ui: &mut Ui, index: usize, from_right: f32) -> (f32, f32) {
    let bounds = ui
        .assistant(|assistant, _, _| assistant.part_bounds(index))
        .expect("the part is in view");
    let last = ui.assistant(|assistant, _, _| assistant.transcript().len()) == index + 1;
    // The part's own room around the card, the card's line, the row's.
    let below = if last { 14. } else { 0. };
    (
        f32::from(bounds.right()) - 14. - 1. - 8. - from_right,
        f32::from(bounds.bottom()) - below - 1. - 8. - 12.,
    )
}

/// What a model says and does is drawn. No provider is needed for this,
/// so it is tried on every system.
pub fn drawing() {
    let mut ui = Ui::new("assistant-drawing");
    let root = ui.project();
    ui.open_folders(&[&root]);
    ui.click_row("README.md");
    assert!(!ui.assistant(|assistant, _, _| assistant.is_open()));

    // View → Assistant shows it, with the keyboard in the message.
    ui.toggle_assistant();
    assert!(ui.assistant(|assistant, _, _| assistant.is_open()));
    assert_eq!(titles(&mut ui), ["New chat"]);
    ui.screenshot("empty");
    ui.type_text("how does saving work");
    assert_eq!(message(&mut ui), "how does saving work");
    assert_eq!(ui.lines()[0], "# Norma");

    let edit = || {
        tool(
            "t2",
            "Edit",
            "src/ui/editor/saving.rs",
            "- const DELAY: u64 = 1;\n+ const DELAY: u64 = 2;",
            true,
        )
    };
    ui.assistant(|assistant, _, cx| {
        assistant.hear(
            vec![
                said("m1/0", "I'll look at how the editor saves."),
                Event::ToolUsed(tool(
                    "t1",
                    "Read",
                    "src/ui/editor/saving.rs",
                    "{\n  \"file_path\": \"src/ui/editor/saving.rs\"\n}",
                    false,
                )),
                Event::ToolAnswered {
                    id: "t1".to_string(),
                    text: "//! Auto-save, Save, closing, quitting.\n\nuse std::time::Duration;"
                        .to_string(),
                    failed: false,
                },
                Event::ToolUsed(edit()),
                Event::Asked {
                    request: "r1".to_string(),
                    tool: edit(),
                    leave: Asks::Once,
                },
            ],
            cx,
        )
    });
    assert_eq!(
        transcript(&mut ui),
        [
            "answer: I'll look at how the editor saves.",
            "tool: Read src/ui/editor/saving.rs [Done]",
            "tool: Edit src/ui/editor/saving.rs [Waiting]",
        ]
    );
    ui.screenshot("asking");

    // What a card shows is selected like the rest: of the one that asks,
    // where and what it would do; of one that is open, what it was given
    // and what it answered.
    let across = |ui: &mut Ui, index: usize, under: f32| {
        let bounds = ui
            .assistant(|assistant, _, _| assistant.part_bounds(index))
            .expect("the part is in view");
        let (left, right) = (f32::from(bounds.left()), f32::from(bounds.right()));
        let (top, bottom) = (f32::from(bounds.top()), f32::from(bounds.bottom()));
        // From the row under the card's head, before its text.
        ui.drag(
            (left + 16., top + 12. + under + 28. + 12.),
            (right - 16., bottom - 2.),
        );
        ui.assistant(|assistant, _, _| assistant.selected_said())
    };
    let asked = across(&mut ui, 2, 0.);
    assert_eq!(
        asked,
        "src/ui/editor/saving.rs\n- const DELAY: u64 = 1;\n+ const DELAY: u64 = 2;"
    );
    // The two are a run of tools with nothing said after them: only the
    // latest is drawn, and the one before it takes no room.
    let drawn = |ui: &mut Ui| ui.assistant(|assistant, _, _| assistant.drawn_tools());
    assert_eq!(drawn(&mut ui), ["card: Edit"]);
    let hidden = ui
        .assistant(|assistant, _, _| assistant.part_bounds(1))
        .unwrap();
    assert_eq!(f32::from(hidden.size.height), 0.);

    // The card that asks has two buttons. Deny is the left one.
    let deny = card_button(&mut ui, 2, 53. + 8. + 28.);
    ui.click(deny.0, deny.1);
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.take_answers()),
        [("r1".to_string(), false)]
    );
    assert_eq!(
        transcript(&mut ui)[2],
        "tool: Edit src/ui/editor/saving.rs [Denied]"
    );
    // Asked again, and allowed this time.
    ui.assistant(|assistant, _, cx| {
        assistant.hear(
            vec![Event::Asked {
                request: "r2".to_string(),
                tool: edit(),
                leave: Asks::Once,
            }],
            cx,
        )
    });
    let allow = card_button(&mut ui, 2, 26.);
    ui.click(allow.0, allow.1);
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.take_answers()),
        [("r2".to_string(), true)]
    );
    assert_eq!(
        transcript(&mut ui)[2],
        "tool: Edit src/ui/editor/saving.rs [Allowed]"
    );

    // A tool that asks shows where and all of what it would do: a path
    // inside the open folder from there on in its head, in full under
    // it, and every line it was given, in a box that scrolls.
    let lines: String = (1..=200).map(|n| format!("line {n}\n")).collect();
    let write = Tool {
        id: "t3".to_string(),
        name: "Write".to_string(),
        summary: root.join("src/ui/main.rs").display().to_string(),
        is_path: true,
        detail: lines,
        is_diff: false,
    };
    ui.assistant(|assistant, _, cx| {
        assistant.hear(
            vec![Event::Asked {
                request: "r3".to_string(),
                tool: write,
                leave: Asks::Once,
            }],
            cx,
        )
    });
    assert_eq!(
        transcript(&mut ui)[3],
        "tool: Write src/ui/main.rs [Waiting]"
    );
    ui.screenshot("asking-long");
    let asking = ui
        .assistant(|assistant, _, _| assistant.part_bounds(3))
        .unwrap();
    let height = f32::from(asking.size.height);
    // With the line of Allow all over Deny and Allow.
    assert!((365. ..475.).contains(&height), "{height}");
    // The wheel over the box moves what is in it, not the conversation.
    let top = f32::from(asking.top());
    ui.scroll(PANEL_LEFT + 100., top + 200., 0., -300.);
    let after = ui
        .assistant(|assistant, _, _| assistant.part_bounds(3))
        .unwrap();
    assert_eq!(f32::from(after.top()), top);
    ui.screenshot("asking-long-scrolled");
    let deny = card_button(&mut ui, 3, 53. + 8. + 28.);
    ui.click(deny.0, deny.1);
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.take_answers()),
        [("r3".to_string(), false)]
    );
    let denied = ui
        .assistant(|assistant, _, _| assistant.part_bounds(3))
        .unwrap();
    assert!(f32::from(denied.size.height) < 60., "{denied:?}");

    // A click on the head of a card shows what the tool was given and
    // what it answered.
    assert_eq!(drawn(&mut ui), ["card: Write"]);
    let read = ui
        .assistant(|assistant, _, _| assistant.part_bounds(3))
        .unwrap();
    let height = f32::from(read.size.height);
    ui.click(
        f32::from(read.left()) + 100.,
        f32::from(read.top()) + 12. + 15.,
    );
    let opened = ui
        .assistant(|assistant, _, _| assistant.part_bounds(3))
        .unwrap();
    assert!(f32::from(opened.size.height) > height + 60., "{opened:?}");
    ui.screenshot("card-open");

    ui.assistant(|assistant, _, cx| {
        assistant.hear(
            vec![
                Event::ToolAnswered {
                    id: "t2".to_string(),
                    text: "The file was updated.".to_string(),
                    failed: false,
                },
                said("m2/0", "## How saving"),
                said("m2/0", ANSWER),
                Event::TurnEnded { failure: None },
            ],
            cx,
        )
    });
    // The same block grew: it is one part, not two. The end is in view.
    assert_eq!(transcript(&mut ui).len(), 5);
    assert!(transcript(&mut ui)[4].ends_with("A setting for its delay\n"));
    ui.screenshot("answer");
    let last = ui
        .assistant(|assistant, _, _| assistant.part_bounds(4))
        .unwrap();
    assert!(f32::from(last.bottom()) < WINDOW.1 - 80., "{last:?}");

    // Under the last words of a turn that is over, Copy copies all it
    // said.
    ui.clear_clipboard();
    ui.click(
        f32::from(last.left()) + 14. + 20.,
        f32::from(last.bottom()) - 14. - 10.,
    );
    let copied = ui.clipboard().expect("the turn was copied");
    assert!(copied.starts_with("I'll look at how the editor saves.\n\n## How saving works"));
    assert!(copied.ends_with("- [ ] A setting for its delay"));

    // Scrolled back up, the start of the answer. The wheel is the
    // conversation's over a block of code too, whose long lines move
    // sideways only by a sideways movement.
    ui.scroll(PANEL_LEFT + 100., 190., 0., 420.);
    let scrolled = ui
        .assistant(|assistant, _, _| assistant.part_bounds(4))
        .unwrap();
    assert!(
        f32::from(scrolled.top()) > f32::from(last.top()) + 200.,
        "{scrolled:?} {last:?}"
    );
    ui.screenshot("answer-top");

    // Now that words came after them the tools are their names on a
    // line, where the first was.
    assert_eq!(drawn(&mut ui), ["line: Read Edit Write"]);
    ui.screenshot("tools-line");
    // A click on the line shows the cards under it, the first closed;
    // that one is opened by a click on its head.
    let in_part = |ui: &mut Ui, down: f32| {
        let bounds = ui
            .assistant(|assistant, _, _| assistant.part_bounds(1))
            .unwrap();
        (
            f32::from(bounds.left()) + 60.,
            f32::from(bounds.top()) + 12. + down,
        )
    };
    let line = in_part(&mut ui, RUN_LINE / 2.);
    ui.click(line.0, line.1);
    assert_eq!(
        drawn(&mut ui),
        [
            "line: Read Edit Write",
            "card: Read",
            "card: Edit",
            "card: Write"
        ]
    );
    let head = in_part(&mut ui, RUN_LINE + RUN_GAP + 14.);
    ui.click(head.0, head.1);
    assert_eq!(
        across(&mut ui, 1, RUN_LINE + RUN_GAP),
        "{\n  \"file_path\": \"src/ui/editor/saving.rs\"\n}\n\
         //! Auto-save, Save, closing, quitting.\n\nuse std::time::Duration;"
    );
    ui.screenshot("card-selected");
    ui.click(head.0, head.1);
    // And the line alone again.
    ui.click(line.0, line.1);
    assert_eq!(drawn(&mut ui), ["line: Read Edit Write"]);

    // A link to a file opens it beside the conversation.
    ui.assistant(|assistant, _, cx| assistant.follow_link("src/main.rs#L3", cx));
    ui.wait_until("the file to be open", |ui| {
        ui.tabs() == ["README.md", "main.rs"]
    });

    // A turn that fails says so; one that ends its program too.
    ui.assistant(|assistant, _, cx| {
        assistant.hear(
            vec![
                Event::TurnEnded {
                    failure: Some("Credit balance is too low".to_string()),
                },
                Event::Ended {
                    why: "not signed in".to_string(),
                },
            ],
            cx,
        )
    });
    assert_eq!(
        transcript(&mut ui)[5..],
        [
            "error: The answer failed: Credit balance is too low",
            "error: not signed in",
        ]
    );

    // A list of models longer than the window is tall scrolls in it.
    let many: Vec<Model> = (1..=30)
        .map(|n| Model {
            provider: Provider::Claude,
            id: format!("model-{n}"),
            name: format!("Model {n}"),
            note: "One of many".to_string(),
            resolved: String::new(),
            more: n > 3,
            efforts: Vec::new(),
        })
        .collect();
    ui.assistant(|assistant, _, cx| {
        assistant.hear(
            vec![Event::Models(many), Event::TurnEnded { failure: None }],
            cx,
        )
    });
    open_menu(&mut ui);
    assert_eq!(menu(&mut ui).len(), 1 + 1 + 3 + 1 + 2);
    let more = menu_row(&mut ui, 5, 8);
    ui.click(more.0, more.1);
    assert_eq!(menu(&mut ui).len(), 1 + 1 + 30 + 2);
    ui.screenshot("menu-long");
    ui.click(100., 300.);
    assert!(!ui.assistant(|assistant, _, _| assistant.menu_is_open()));

    // Blanks a model says between two tools do not part them: the
    // newer still takes the place of the older, and once the turn is
    // over the two are one line.
    ui.assistant(|assistant, _, cx| {
        assistant.hear(
            vec![
                Event::ToolUsed(tool("t5", "Grep", "DELAY", "DELAY", false)),
                said("m3/0", "\n\n"),
                Event::ToolUsed(tool("t6", "Bash", "cargo test", "cargo test", false)),
            ],
            cx,
        )
    });
    assert_eq!(drawn(&mut ui), ["line: Read Edit Write", "card: Bash"]);
    ui.assistant(|assistant, _, cx| assistant.hear(vec![Event::TurnEnded { failure: None }], cx));
    assert_eq!(drawn(&mut ui), ["line: Read Edit Write", "line: Grep Bash"]);

    // In the light colours.
    ui.workspace(|workspace, _, cx| {
        workspace.set_theme(norma::model::settings::ThemeChoice::Light, cx)
    });
    ui.screenshot("light");
}

/// A message is typed as a text of several lines is, and nothing typed
/// in it reaches the file beside it.
pub fn typing() {
    let mut ui = Ui::new("assistant-typing");
    let root = ui.project();
    ui.open_folders(&[&root]);
    ui.click_row("README.md");
    ui.toggle_assistant();
    let caret = |ui: &mut Ui| ui.assistant(|assistant, _, _| assistant.caret());
    let selected = |ui: &mut Ui| ui.assistant(|assistant, _, _| assistant.selected_message());

    // Shift+Enter starts a line.
    ui.type_text("hello world");
    ui.key("shift-enter");
    ui.type_text("second");
    assert_eq!(message(&mut ui), "hello world\nsecond");
    // The arrows go by characters and by rows, Home and End by lines.
    // (The letters are not all as wide: the row above is met near where
    // the caret was, not at the same count of letters.)
    ui.key("up");
    assert!((5..=8).contains(&caret(&mut ui)), "{}", caret(&mut ui));
    ui.key("home");
    assert_eq!(caret(&mut ui), 0);
    ui.type_text("X");
    assert_eq!(message(&mut ui), "Xhello world\nsecond");
    ui.key("down");
    assert!((14..=15).contains(&caret(&mut ui)), "{}", caret(&mut ui));
    ui.key("end");
    ui.key("shift-left");
    ui.key("shift-left");
    assert_eq!(selected(&mut ui), "nd");
    ui.key("backspace");
    assert_eq!(message(&mut ui), "Xhello world\nseco");
    ui.key("left");
    ui.key("delete");
    assert_eq!(message(&mut ui), "Xhello world\nsec");
    ui.key(if cfg!(target_os = "macos") {
        "alt-left"
    } else {
        "ctrl-left"
    });
    assert_eq!(caret(&mut ui), 13);

    // Select All, Copy, Cut, Paste, Undo and Redo are the message's.
    ui.key(shortcut('a'));
    assert_eq!(selected(&mut ui), "Xhello world\nsec");
    assert_eq!(ui.copy().as_deref(), Some("Xhello world\nsec"));
    ui.key(shortcut('x'));
    assert_eq!(message(&mut ui), "");
    ui.key(shortcut('v'));
    ui.key(shortcut('v'));
    assert_eq!(message(&mut ui), "Xhello world\nsecXhello world\nsec");
    ui.key(shortcut('z'));
    assert_eq!(message(&mut ui), "Xhello world\nsec");
    ui.key(shortcut('Z'));
    assert_eq!(message(&mut ui), "Xhello world\nsecXhello world\nsec");
    ui.screenshot("lines");
    // From the menus too, and not the file's.
    ui.action(Undo);
    ui.action(SelectAll);
    assert_eq!(selected(&mut ui), "Xhello world\nsec");
    ui.action(Paste);
    assert_eq!(message(&mut ui), "Xhello world\nsec");
    assert_eq!(ui.lines()[0], "# Norma");
    assert_eq!(ui.selected(), None);
    // The key that closes a file closes nothing from here.
    ui.key(shortcut('w'));
    assert_eq!(ui.tabs(), ["README.md"]);
    assert_eq!(titles(&mut ui), ["New chat"]);

    // A long message wraps, and the field grows with it as far as it
    // goes; Up and Down go by the rows as they are drawn.
    ui.key(shortcut('a'));
    let long = "word ".repeat(30);
    ui.type_text(long.trim_end());
    assert_eq!(message(&mut ui), long.trim_end());
    ui.key("up");
    let row_above = caret(&mut ui);
    assert!(row_above > 0 && row_above < long.len() - 20, "{row_above}");
    ui.screenshot("wrapped");

    // A click puts the caret where it lands; a second selects the word;
    // dragging selects.
    ui.key(shortcut('a'));
    ui.type_text("alpha beta gamma");
    let field_top = place(&mut ui, (0., WINDOW.1 - 12. - 1. - 32. - 4. - 40.)).1;
    let text_left = PANEL_LEFT + 12. + 1. + 10.;
    ui.click(text_left + 2., field_top + 10.);
    assert_eq!(caret(&mut ui), 0);
    ui.click(PANEL_RIGHT - 30., field_top + 10.);
    assert_eq!(caret(&mut ui), 16);
    ui.double_click(text_left + 50., field_top + 10.);
    assert_eq!(selected(&mut ui), "beta");
    ui.drag(
        (text_left + 2., field_top + 10.),
        (PANEL_RIGHT - 30., field_top + 10.),
    );
    assert_eq!(selected(&mut ui), "alpha beta gamma");

    // Text the system composes replaces itself until it is done.
    ui.key(shortcut('a'));
    ui.assistant(|assistant, window, cx| {
        use gpui::EntityInputHandler;
        assistant.replace_and_mark_text_in_range(None, "´", None, window, cx);
        assert_eq!(assistant.marked_text_range(window, cx), Some(0..1));
        assistant.replace_and_mark_text_in_range(None, "é", None, window, cx);
        assistant.unmark_text(window, cx);
        assistant.replace_text_in_range(None, "t😀", window, cx);
        assert_eq!(assistant.marked_text_range(window, cx), None);
        let selection = assistant.selected_text_range(false, window, cx).unwrap();
        // Counted as the system counts: the face is two.
        assert_eq!(selection.range, 4..4);
    });
    assert_eq!(message(&mut ui), "ét😀");

    // With the panel hidden (which only the harness does) the keys are
    // the file's again.
    ui.toggle_assistant();
    assert!(!ui.assistant(|assistant, _, _| assistant.is_open()));
    ui.type_text("y");
    assert_eq!(ui.lines()[0], "y# Norma");
    // Shown again, the message is as it was left.
    ui.toggle_assistant();
    assert!(ui.assistant(|assistant, _, _| assistant.is_open()));
    assert_eq!(message(&mut ui), "ét😀");
    ui.type_text("z");
    assert_eq!(message(&mut ui), "ét😀z");
    // A click in the text takes the keyboard back there.
    ui.click(PANEL_RIGHT + 36. + 30., crate::harness::line_y(3));
    ui.type_text("q");
    assert_eq!(message(&mut ui), "ét😀z");
    assert!(ui.lines()[3].contains('q'));
}

/// The panel is as wide as it is dragged to be, beside the sidebar and
/// the terminals; another folder is another conversation.
pub fn layout() {
    let mut ui = Ui::new("assistant-layout");
    let width = |ui: &mut Ui| ui.workspace(|workspace, _, _| workspace.assistant_width());
    let sidebar = |ui: &mut Ui| ui.workspace(|workspace, _, _| workspace.sidebar_width());

    // With no folder open there is nowhere for Claude Code to work.
    ui.action(NewChat);
    assert!(ui.assistant(|assistant, _, _| assistant.is_open()));
    ui.type_text("hello");
    ui.key("enter");
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.refusal())
            .as_deref(),
        Some("Open a folder first: Claude Code works in it.")
    );
    assert_eq!(message(&mut ui), "hello");
    assert!(transcript(&mut ui).is_empty());
    ui.screenshot("no-folder");

    let root = ui.project();
    ui.open_folders(&[&root]);
    ui.click_row("README.md");
    // What was typed is still there, and the keyboard is the tree's now.
    assert_eq!(message(&mut ui), "hello");
    click_at(&mut ui, MESSAGE);
    // Nothing of the user's own is started by a test: as if Claude Code
    // were not installed.
    ui.key("enter");
    assert_eq!(transcript(&mut ui).len(), 2);
    assert_eq!(transcript(&mut ui)[0], "me: hello");
    assert!(transcript(&mut ui)[1].starts_with("error: Claude Code is not installed"));
    assert!(!is_busy(&mut ui));

    // The panel is as wide as the harness took it to be dragged, and
    // dragged from there.
    assert_eq!(width(&mut ui), Some(PANEL_WIDTH));
    ui.drag((PANEL_RIGHT - 1., 300.), (PANEL_RIGHT - 41., 300.));
    assert_eq!(width(&mut ui), Some(PANEL_WIDTH - 40.));
    // The text keeps some room (220 beside the sidebar's 260 and the
    // rail).
    ui.drag((PANEL_RIGHT - 40. + 1., 300.), (600., 300.));
    assert_eq!(width(&mut ui), Some(PANEL_WIDTH));
    ui.drag((PANEL_RIGHT - 1., 300.), (50., 300.));
    assert_eq!(width(&mut ui), Some(280.));
    // And so does the panel, when the sidebar is dragged wider: its
    // line stops where the panel's 280 and the text's 220 end.
    ui.drag((SIDEBAR_LEFT - 1., 300.), (200., 300.));
    assert_eq!(sidebar(&mut ui), SIDEBAR_RIGHT - 220. - 280.);
    ui.drag((280. + 220. - 1., 300.), (SIDEBAR_LEFT - 1., 300.));
    assert_eq!(sidebar(&mut ui), 260.);
    ui.drag((280. + 1., 300.), (PANEL_RIGHT + 1., 300.));
    assert_eq!(width(&mut ui), Some(PANEL_WIDTH));

    // The terminals are under the panel, the text and the sidebar.
    ui.terminals(|terminals, window, cx| terminals.show_output(b"$ cargo test", window, cx));
    ui.screenshot("with-terminal");
    ui.terminals(|terminals, window, cx| terminals.close(0, window, cx));

    // A conversation is about the folder it began in: another folder
    // leaves a new one, with what was being typed.
    click_at(&mut ui, MESSAGE);
    ui.type_text("next");
    let docs = ui.docs();
    ui.open_folders(&[&docs]);
    assert!(transcript(&mut ui).is_empty());
    assert_eq!(titles(&mut ui), ["New chat"]);
    assert_eq!(message(&mut ui), "next");
}

/// A conversation with Claude Code, as a stand-in plays it: what is sent,
/// what comes back, a tool that asks, and stopping.
#[cfg(unix)]
pub fn talking() {
    let mut ui = Ui::new("assistant-talking");
    let root = ui.project();
    ui.open_folders(&[&root]);
    ui.click_row("README.md");
    ui.assistant(|assistant, _, _| assistant.set_claude_program("/bin/sh", &["-c", CLAUDE]));
    ui.toggle_assistant();

    // Enter sends; the tab is named by what was first said.
    ui.type_text("say hello");
    ui.key("enter");
    assert_eq!(message(&mut ui), "");
    assert_eq!(transcript(&mut ui)[0], "me: say hello");
    ui.wait_until("the answer", |ui| transcript(ui).len() == 2 && !is_busy(ui));
    assert_eq!(
        transcript(&mut ui)[1],
        "answer: Hello **there**, from claude-opus-5-5"
    );
    assert_eq!(titles(&mut ui), ["say hello"]);
    // The model it ran on, by the name Claude Code has for it.
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.model_label()),
        "Opus 5.5"
    );
    ui.screenshot("answered");

    // The button sends too. A tool that asks waits for the answer.
    ui.type_text("use a tool");
    click_at(&mut ui, SEND);
    ui.wait_until("the tool to ask", |ui| {
        transcript(ui)
            .last()
            .is_some_and(|last| last == "tool: Bash ls -la [Waiting]")
    });
    assert!(is_busy(&mut ui));
    ui.screenshot("tool-asks");
    let allow = card_button(&mut ui, 3, 26.);
    ui.click(allow.0, allow.1);
    ui.wait_until("the tool to have run", |ui| !is_busy(ui));
    assert_eq!(
        transcript(&mut ui)[3..],
        ["tool: Bash ls -la [Done]", "answer: It ran."]
    );

    // While an answer is coming the same button stops it.
    ui.type_text("be slow");
    ui.key("enter");
    ui.wait_until("the answer to begin", |ui| {
        transcript(ui)
            .last()
            .is_some_and(|last| last == "answer: One, two")
    });
    assert!(is_busy(&mut ui));
    // What is typed meanwhile waits in the field: Enter sends nothing.
    ui.type_text("and then");
    ui.key("enter");
    assert_eq!(message(&mut ui), "and then");
    ui.screenshot("working");
    click_at(&mut ui, SEND);
    ui.wait_until("the answer to stop", |ui| !is_busy(ui));
    assert_eq!(transcript(&mut ui).last().unwrap(), "note: Stopped.");
    assert_eq!(transcript(&mut ui).len(), 8);

    // So does Escape, and Assistant → Stop; a tool that was asking is
    // refused.
    ui.key(shortcut('a'));
    ui.type_text("use a tool again");
    ui.key("enter");
    ui.wait_until("the tool to ask", |ui| {
        transcript(ui)
            .last()
            .is_some_and(|last| last == "tool: Bash ls -la [Waiting]")
    });
    ui.key("escape");
    ui.wait_until("the turn to stop", |ui| !is_busy(ui));
    let all = transcript(&mut ui);
    assert!(
        all.contains(&"tool: Bash ls -la [Not answered]".to_string()),
        "{all:#?}"
    );
    assert_eq!(all.last().unwrap(), "note: Stopped.");
    ui.type_text("be slow");
    ui.key("enter");
    ui.wait_until("the answer to begin", is_busy);
    // Stop, in words, where Send was: a click a little further left than
    // Send's middle is on it too.
    ui.screenshot("stop-button");
    click_at(&mut ui, (SEND.0 - 20., SEND.1));
    ui.wait_until("the answer to stop", |ui| !is_busy(ui));
    ui.screenshot("stopped");

    // The + opens a conversation of its own in a tab of its own; a click
    // on a tab shows its conversation.
    ui.click(NEW_CHAT.0, NEW_CHAT.1);
    assert_eq!(titles(&mut ui), ["say hello", "New chat"]);
    assert_eq!(ui.assistant(|assistant, _, _| assistant.active()), 1);
    assert!(transcript(&mut ui).is_empty());
    ui.type_text("say hello again");
    ui.key("enter");
    ui.wait_until("the second answer", |ui| {
        transcript(ui).len() == 2 && !is_busy(ui)
    });
    assert_eq!(titles(&mut ui), ["say hello", "say hello again"]);
    ui.screenshot("two-tabs");
    ui.click(FIRST_TAB.0, FIRST_TAB.1);
    assert_eq!(ui.assistant(|assistant, _, _| assistant.active()), 0);
    assert_eq!(transcript(&mut ui)[0], "me: say hello");
    // Its × closes it, which ends its Claude Code; the last one closed
    // leaves a new one.
    ui.assistant(|assistant, _, cx| assistant.close(0, cx));
    assert_eq!(titles(&mut ui), ["say hello again"]);
    assert_eq!(transcript(&mut ui)[0], "me: say hello again");
    ui.assistant(|assistant, _, cx| assistant.close(0, cx));
    assert_eq!(titles(&mut ui), ["New chat"]);
    assert!(transcript(&mut ui).is_empty());
}

fn menu(ui: &mut Ui) -> Vec<String> {
    ui.assistant(|assistant, _, _| assistant.menu())
        .expect("the menu of models")
        .into_iter()
        .map(|row| match row {
            MenuRow::Orchestrator => "Orchestrator".to_string(),
            MenuRow::Provider(provider) => format!("[{}]", provider.name()),
            MenuRow::Model(model) => model.name,
            MenuRow::Note(note) => format!("({note})"),
            MenuRow::More => "More…".to_string(),
        })
        .collect()
}

/// Where to click the row at `index` of the menu of models with `rows`
/// rows of the usual height, opened from the button.
fn menu_row(ui: &mut Ui, index: usize, rows: usize) -> (f32, f32) {
    let from_bottom = (rows - index) as f32 - 0.5;
    let model = place(ui, MODEL);
    (
        model.0 + 40.,
        model.1 - 1. - 4. - MENU_ROW_HEIGHT * from_bottom,
    )
}

fn open_menu(ui: &mut Ui) {
    click_at(ui, MODEL);
    ui.wait_until("the models", |ui| {
        ui.assistant(|assistant, _, _| assistant.models_are_settled())
    });
}

fn label(ui: &mut Ui) -> String {
    ui.assistant(|assistant: &mut AssistantPanel, _, _| assistant.model_label())
}

/// The menu of models: those of Claude Code and those of Ollama, and a
/// conversation with each.
#[cfg(unix)]
pub fn models() {
    let mut ui = Ui::new("assistant-models");
    let root = ui.project();
    ui.open_folders(&[&root]);
    ui.click_row("README.md");
    let server = ollama();
    ui.assistant(|assistant, _, _| {
        assistant.set_claude_program("/bin/sh", &["-c", CLAUDE]);
        assistant.set_ollama_host(&server);
    });
    ui.toggle_assistant();
    assert_eq!(label(&mut ui), "Claude Code");

    // The button under the message opens the menu, which asks each
    // provider what it has.
    open_menu(&mut ui);
    assert_eq!(
        menu(&mut ui),
        [
            "Orchestrator",
            "[Claude Code]",
            "Default (recommended)",
            "Haiku 5.5",
            "Opus 5.5",
            "More…",
            "[Ollama]",
            "llama3.2:3b",
            "qwen",
        ]
    );
    ui.screenshot("menu");
    // A click outside closes it and does nothing else.
    ui.click_row("notes.txt");
    assert!(!ui.assistant(|assistant, _, _| assistant.menu_is_open()));
    assert_eq!(ui.tabs(), ["README.md"]);

    // The older models are listed when asked for.
    open_menu(&mut ui);
    let more = menu_row(&mut ui, 5, 9);
    ui.click(more.0, more.1);
    assert_eq!(menu(&mut ui)[4], "Opus 4.6");
    ui.screenshot("menu-more");
    ui.workspace(|workspace, _, cx| {
        workspace
            .assistant()
            .update(cx, |assistant, cx| assistant.close_menu(cx))
    });

    // A model chosen before anything is said is what Claude Code is
    // started with.
    open_menu(&mut ui);
    let haiku = menu_row(&mut ui, 3, 9);
    ui.click(haiku.0, haiku.1);
    assert!(!ui.assistant(|assistant, _, _| assistant.menu_is_open()));
    assert_eq!(label(&mut ui), "Haiku 5.5");
    ui.type_text("say hello");
    ui.key("enter");
    ui.wait_until("the answer", |ui| transcript(ui).len() == 2 && !is_busy(ui));
    assert_eq!(
        transcript(&mut ui)[1],
        "answer: Hello **there**, from claude-haiku-5-5"
    );
    // One chosen later is what the same conversation goes on with.
    open_menu(&mut ui);
    let opus = menu_row(&mut ui, 4, 9);
    ui.click(opus.0, opus.1);
    assert_eq!(label(&mut ui), "Opus 5.5");
    ui.type_text("say hello");
    ui.key("enter");
    ui.wait_until("the answer", |ui| transcript(ui).len() == 4 && !is_busy(ui));
    assert_eq!(
        transcript(&mut ui)[3],
        "answer: Hello **there**, from claude-opus-5-5"
    );
    assert_eq!(titles(&mut ui).len(), 1);

    // A model of another provider can't go on with what Claude Code was
    // told: it gets a conversation of its own.
    open_menu(&mut ui);
    let qwen = menu_row(&mut ui, 8, 9);
    ui.click(qwen.0, qwen.1);
    assert_eq!(titles(&mut ui), ["say hello", "New chat"]);
    assert_eq!(ui.assistant(|assistant, _, _| assistant.active()), 1);
    assert_eq!(label(&mut ui), "qwen");
    ui.type_text("hello");
    ui.key("enter");
    ui.wait_until("the answer", |ui| transcript(ui).len() == 2 && !is_busy(ui));
    assert_eq!(transcript(&mut ui)[1], "answer: Hi from `qwen`, told 1.");
    // The next turn is told all that was said so far, by another model
    // if another is chosen.
    ui.assistant(|assistant, window, cx| {
        assistant.choose_model(
            Model {
                provider: Provider::Ollama,
                id: "llama3.2:3b".to_string(),
                name: "llama3.2:3b".to_string(),
                note: String::new(),
                resolved: String::new(),
                more: false,
                efforts: Vec::new(),
            },
            window,
            cx,
        )
    });
    assert_eq!(titles(&mut ui).len(), 2);
    ui.type_text("more");
    ui.key("enter");
    ui.wait_until("the answer", |ui| transcript(ui).len() == 4 && !is_busy(ui));
    assert_eq!(transcript(&mut ui)[3], "answer: Hi from `another`, told 3.");
    ui.screenshot("ollama");

    // A new conversation starts with the model chosen last, and where
    // nothing was said yet another provider's model takes its place.
    ui.action(NewChat);
    assert_eq!(titles(&mut ui).len(), 3);
    assert_eq!(label(&mut ui), "llama3.2:3b");
    open_menu(&mut ui);
    let default = menu_row(&mut ui, 2, 9);
    ui.click(default.0, default.1);
    assert_eq!(titles(&mut ui).len(), 3);
    assert_eq!(label(&mut ui), "Default (recommended)");
}

/// A provider that is not there says so where its models would be.
pub fn no_providers() {
    let mut ui = Ui::new("assistant-none");
    let root = ui.project();
    ui.open_folders(&[&root]);
    // A program that is not there, and a port nothing listens at.
    let free = TcpListener::bind("127.0.0.1:0").unwrap();
    let nobody = free.local_addr().unwrap().to_string();
    drop(free);
    ui.assistant(|assistant, _, _| {
        assistant.set_claude_program("/no/such/claude", &[]);
        assistant.set_ollama_host(&nobody);
    });
    ui.toggle_assistant();
    open_menu(&mut ui);
    let rows = menu(&mut ui);
    assert_eq!(rows.len(), 5, "{rows:#?}");
    assert_eq!(rows[0], "Orchestrator");
    assert_eq!(rows[1], "[Claude Code]");
    assert_eq!(rows[3], "[Ollama]");
    assert!(rows[4].contains("ollama serve"), "{rows:#?}");
    ui.screenshot("menu");
    // A click beside it puts it away.
    ui.click(100., 500.);
    assert!(!ui.assistant(|assistant, _, _| assistant.menu_is_open()));

    // A message to a program that is not there says how to get it.
    click_at(&mut ui, MESSAGE);
    ui.type_text("hello");
    ui.key("enter");
    ui.wait_until("the refusal", |ui| {
        transcript(ui).len() == 2 && !is_busy(ui)
    });
    assert!(
        transcript(&mut ui)[1].starts_with("error: Claude Code is not installed"),
        "{:#?}",
        transcript(&mut ui)
    );
}

/// Where Allow all is on a card that asks: at the right of the line
/// over the one of Deny and Allow, which stay where they were.
fn allow_all_button(ui: &mut Ui, index: usize) -> (f32, f32) {
    let (x, y) = card_button(ui, index, 37.);
    // Half the row of Deny and Allow, its line, half the row of Allow all.
    (x, y - 20. - 1. - 18.)
}
/// The mark that says everything is allowed, left of the button that
/// sends, which turns it off.
const ALLOWING_ALL: (f32, f32) = (SEND.0 - 14. - 8. - 30., SEND.1);

/// Allow all on a card: that request, and every later one in the folder,
/// of Claude Code and of Ollama, in every conversation, is answered
/// Allow without asking, but for what may hold secrets; until it is
/// turned off or another folder is opened.
#[cfg(unix)]
pub fn allowing_all() {
    let mut ui = Ui::new("assistant-allowing-all");
    let root = ui.project();
    std::fs::write(root.join(".env"), "KEY=norma-key\n").unwrap();
    ui.open_folders(&[&root]);
    ui.click_row("README.md");
    let address = ollama();
    ui.assistant(|assistant, _, _| {
        assistant.set_claude_program("/bin/sh", &["-c", CLAUDE]);
        assistant.set_ollama_host(&address);
    });
    ui.toggle_assistant();
    let allows_all = |ui: &mut Ui| ui.assistant(|assistant, _, _| assistant.allows_all());
    let asking = |ui: &mut Ui| {
        transcript(ui)
            .last()
            .is_some_and(|last| last.ends_with("[Waiting]"))
    };

    // Claude Code asks; Allow all lets it run.
    ui.type_text("use a tool");
    ui.key("enter");
    ui.wait_until("the tool to ask", asking);
    ui.screenshot("asking");
    let all = allow_all_button(&mut ui, 1);
    ui.click(all.0, all.1);
    ui.wait_until("the tool to have run", |ui| !is_busy(ui));
    assert_eq!(
        transcript(&mut ui)[1..],
        ["tool: Bash ls -la [Done]", "answer: It ran."]
    );
    assert!(allows_all(&mut ui));

    // The next request is answered without asking: the card says what
    // ran.
    ui.type_text("use a tool again");
    ui.key("enter");
    ui.wait_until("the tool to have run", |ui| {
        transcript(ui).len() == 6 && !is_busy(ui)
    });
    assert_eq!(
        transcript(&mut ui)[4..],
        ["tool: Bash ls -la [Done]", "answer: It ran."]
    );
    ui.screenshot("allowed");

    // So is a model of Ollama's, in another conversation: but what may
    // hold secrets is still asked about, and has no Allow all.
    ui.assistant(|assistant, window, cx| {
        assistant.new_chat(window, cx);
        assistant.choose_model(
            Model {
                provider: Provider::Ollama,
                id: "qwen:latest".to_string(),
                name: "qwen".to_string(),
                note: String::new(),
                resolved: String::new(),
                more: false,
                efforts: Vec::new(),
            },
            window,
            cx,
        );
    });
    click_at(&mut ui, MESSAGE);
    ui.type_text("read the readme");
    ui.key("enter");
    ui.wait_until("the answer", |ui| transcript(ui).len() == 3 && !is_busy(ui));
    assert_eq!(transcript(&mut ui)[1], "tool: Read README.md [Done]");
    ui.type_text("read the env");
    ui.key("enter");
    ui.wait_until("the question", asking);
    assert_eq!(transcript(&mut ui)[4], "tool: Read .env [Waiting]");
    ui.screenshot("secret");
    // Where Allow all would be is the question: nothing is answered.
    let all = allow_all_button(&mut ui, 4);
    ui.click(all.0, all.1);
    assert!(asking(&mut ui));
    let deny = card_button(&mut ui, 4, 53. + 8. + 28.);
    ui.click(deny.0, deny.1);
    ui.wait_until("the answer", |ui| transcript(ui).len() == 6 && !is_busy(ui));
    assert_eq!(transcript(&mut ui)[4], "tool: Read .env [Denied]");

    // The mark beside Send turns it off: Ollama asks again (what ran
    // under it was allowed that once), and so does Claude Code.
    ui.screenshot("mark");
    click_at(&mut ui, ALLOWING_ALL);
    assert!(!allows_all(&mut ui));
    ui.type_text("read the readme again");
    ui.key("enter");
    ui.wait_until("the question", asking);
    assert_eq!(transcript(&mut ui)[7], "tool: Read README.md [Waiting]");
    let deny = card_button(&mut ui, 7, 53. + 8. + 28.);
    ui.click(deny.0, deny.1);
    ui.wait_until("the answer", |ui| transcript(ui).len() == 9 && !is_busy(ui));
    ui.assistant(|assistant, window, cx| assistant.show(0, window, cx));
    ui.type_text("use a tool once more");
    ui.key("enter");
    ui.wait_until("the tool to ask", asking);
    assert_eq!(transcript(&mut ui)[7], "tool: Bash ls -la [Waiting]");
    let deny = card_button(&mut ui, 7, 53. + 8. + 28.);
    ui.click(deny.0, deny.1);
    ui.wait_until("the answer", |ui| !is_busy(ui));

    // Questions already waiting in other conversations are answered by
    // it too, but for what may hold secrets.
    let asked = |request: &str, id: &str, leave: Asks| Event::Asked {
        request: request.to_string(),
        tool: tool(id, "Bash", "make", "make", false),
        leave,
    };
    ui.assistant(|assistant, window, cx| {
        assistant.new_chat(window, cx);
        assistant.hear(
            vec![
                asked("r1", "t1", Asks::Once),
                asked("r2", "t2", Asks::Secret),
            ],
            cx,
        );
        assistant.new_chat(window, cx);
        assistant.hear(vec![asked("r3", "t3", Asks::Folder)], cx);
    });
    let all = allow_all_button(&mut ui, 0);
    ui.click(all.0, all.1);
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.take_answers()),
        [("r3".to_string(), true)]
    );
    let other = ui.assistant(|assistant, _, _| assistant.titles().len() - 2);
    ui.assistant(|assistant, window, cx| assistant.show(other, window, cx));
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.take_answers()),
        [("r1".to_string(), true)]
    );
    assert_eq!(
        transcript(&mut ui),
        ["tool: Bash make [Allowed]", "tool: Bash make [Waiting]"]
    );
    ui.screenshot("others-answered");

    // Another folder opened, everything is asked again. With chats at
    // work, it asks first.
    ui.open_folders(&[&root]);
    assert!(ui.workspace(|workspace, _, _| workspace.leave_question().is_some()));
    ui.workspace(|workspace, window, cx| workspace.confirm_switch(window, cx));
    assert!(!allows_all(&mut ui));
    ui.assistant(|assistant, _, cx| assistant.hear(vec![asked("r4", "t4", Asks::Once)], cx));
    assert_eq!(transcript(&mut ui), ["tool: Bash make [Waiting]"]);
}

/// A model of Ollama's reads a file of the open folder, once the user
/// allows it: asked once for the folder, and each time for what may
/// hold secrets.
pub fn reading() {
    let mut ui = Ui::new("assistant-reading");
    let root = ui.project();
    std::fs::write(root.join(".env"), "KEY=norma-key\n").unwrap();
    ui.open_folders(&[&root]);
    let address = ollama();
    ui.assistant(|assistant, _, _| assistant.set_ollama_host(&address));
    ui.toggle_assistant();
    let choose = |ui: &mut Ui| {
        ui.assistant(|assistant, window, cx| {
            assistant.choose_model(
                Model {
                    provider: Provider::Ollama,
                    id: "qwen:latest".to_string(),
                    name: "qwen".to_string(),
                    note: String::new(),
                    resolved: String::new(),
                    more: false,
                    efforts: Vec::new(),
                },
                window,
                cx,
            )
        });
    };
    choose(&mut ui);
    let asking = |ui: &mut Ui| {
        transcript(ui)
            .last()
            .is_some_and(|last| last.ends_with("[Waiting]"))
    };
    let deny_of = |ui: &mut Ui, index: usize| card_button(ui, index, 53. + 8. + 28.);
    click_at(&mut ui, MESSAGE);
    ui.type_text("read the readme");
    ui.key("enter");
    ui.wait_until("the question", asking);
    // The file is named from the open folder on; nothing is read yet.
    assert_eq!(
        transcript(&mut ui),
        ["me: read the readme", "tool: Read README.md [Waiting]"]
    );
    assert!(is_busy(&mut ui));
    ui.screenshot("asking");
    // Refused, the model is told so and the turn goes on.
    let deny = deny_of(&mut ui, 1);
    ui.click(deny.0, deny.1);
    ui.wait_until("the answer", |ui| transcript(ui).len() == 3 && !is_busy(ui));
    assert_eq!(
        transcript(&mut ui)[1..],
        [
            "tool: Read README.md [Denied]",
            "answer: Hi from `qwen`, told 3."
        ]
    );

    // What was refused is asked again, and allowed this time.
    ui.type_text("read the readme again");
    ui.key("enter");
    ui.wait_until("the question", asking);
    let allow = card_button(&mut ui, 4, 26.);
    ui.click(allow.0, allow.1);
    ui.wait_until("the answer", |ui| transcript(ui).len() == 6 && !is_busy(ui));
    // Told what was asked, that it called the tool, and what it read.
    assert_eq!(
        transcript(&mut ui)[4..],
        [
            "tool: Read README.md [Done]",
            "answer: Hi from `qwen`, told 7."
        ]
    );
    ui.screenshot("read");

    // Allowed in the folder, reading is not asked about again.
    ui.type_text("read the readme once more");
    ui.key("enter");
    ui.wait_until("the answer", |ui| transcript(ui).len() == 9 && !is_busy(ui));
    assert_eq!(
        transcript(&mut ui)[7..],
        [
            "tool: Read README.md [Done]",
            "answer: Hi from `qwen`, told 11."
        ]
    );

    // What may hold secrets is: with a warning, each time, whatever
    // was answered before.
    ui.type_text("read the env");
    ui.key("enter");
    ui.wait_until("the question", asking);
    assert_eq!(transcript(&mut ui)[10], "tool: Read .env [Waiting]");
    ui.screenshot("secret");
    let allow = card_button(&mut ui, 10, 26.);
    ui.click(allow.0, allow.1);
    ui.wait_until("the answer", |ui| {
        transcript(ui).len() == 12 && !is_busy(ui)
    });
    assert_eq!(transcript(&mut ui)[10], "tool: Read .env [Done]");
    ui.type_text("read the env again");
    ui.key("enter");
    ui.wait_until("the question", asking);
    let deny = deny_of(&mut ui, 13);
    ui.click(deny.0, deny.1);
    ui.wait_until("the answer", |ui| {
        transcript(ui).len() == 15 && !is_busy(ui)
    });
    assert_eq!(transcript(&mut ui)[13], "tool: Read .env [Denied]");

    // Stop while it asks ends the turn at once.
    ui.type_text("read the env once more");
    ui.key("enter");
    ui.wait_until("the question", asking);
    click_at(&mut ui, SEND);
    ui.wait_until("the stop", |ui| !is_busy(ui));
    assert_eq!(
        transcript(&mut ui)[16..],
        ["tool: Read .env [Not answered]", "note: Stopped."]
    );

    // Another conversation of the same folder reads without asking.
    ui.assistant(|assistant, window, cx| assistant.new_chat(window, cx));
    ui.type_text("read the readme");
    ui.key("enter");
    ui.wait_until("the answer", |ui| transcript(ui).len() == 3 && !is_busy(ui));
    assert_eq!(transcript(&mut ui)[1], "tool: Read README.md [Done]");

    // Opened again, the folder is asked about again.
    ui.open_folders(&[&root]);
    choose(&mut ui);
    click_at(&mut ui, MESSAGE);
    ui.type_text("read the readme");
    ui.key("enter");
    ui.wait_until("the question", asking);
}

/// The middle of the row at `index` of the list of kept chats.
/// A picture, red on the left and blue on the right, as a file.
#[cfg(unix)]
fn picture_file(width: u32, height: u32, format: image::ImageFormat) -> Vec<u8> {
    let pixels = image::RgbImage::from_fn(width, height, |x, _| {
        if x < width / 2 {
            image::Rgb([220, 40, 40])
        } else {
            image::Rgb([40, 80, 220])
        }
    });
    let mut bytes = Vec::new();
    image::DynamicImage::ImageRgb8(pixels)
        .write_to(&mut std::io::Cursor::new(&mut bytes), format)
        .unwrap();
    bytes
}

#[cfg(unix)]
fn attached(ui: &mut Ui) -> Vec<String> {
    ui.assistant(|assistant, _, _| assistant.attached())
}

/// The mark that takes away the picture at `index` of those over a
/// message of two rows or fewer: in its top right corner.
#[cfg(unix)]
fn remove_picture(ui: &mut Ui, index: usize) -> (f32, f32) {
    // Up from the bottom: the box's edge, the row of buttons, the field.
    let top = WINDOW.1 - 12. - 1. - 32. - (8. + 2. * 20. + 4.) - ATTACHED_SIZE;
    let left = PANEL_LEFT + 12. + 1. + 10. + index as f32 * (ATTACHED_SIZE + 8.);
    let inset = 1. + 2. + ATTACHED_REMOVE_SIZE / 2.;
    place(ui, (left + ATTACHED_SIZE - inset, top + inset))
}

#[cfg(unix)]
pub fn pictures() {
    use gpui::ImageFormat;

    let mut ui = Ui::new("assistant-pictures");
    let root = ui.project();
    let kept = ui.temp.join("chats");
    let server = ollama();
    ui.workspace(|workspace, _, cx| workspace.use_chats(Some(kept.clone()), cx));
    ui.assistant(|assistant, _, _| {
        assistant.set_claude_program("/bin/sh", &["-c", CLAUDE]);
        assistant.set_ollama_host(&server);
    });
    ui.open_folders(&[&root]);
    ui.click_row("README.md");
    ui.toggle_assistant();
    let lines_before = ui.lines();

    // A picture on the clipboard is pasted over the message, not into
    // it, and is read in the background.
    ui.type_text("what is this");
    ui.copy_picture(
        ImageFormat::Png,
        picture_file(600, 300, image::ImageFormat::Png),
    );
    ui.key(shortcut('v'));
    ui.wait_until("the picture to be read", |ui| {
        attached(ui) == ["PNG · 600 × 300"]
    });
    assert_eq!(message(&mut ui), "what is this");
    // As Windows hands one over, a bitmap: it is sent as a PNG.
    ui.copy_picture(
        ImageFormat::Bmp,
        picture_file(20, 10, image::ImageFormat::Bmp),
    );
    ui.action(Paste);
    ui.wait_until("the second to be read", |ui| {
        attached(ui) == ["PNG · 600 × 300", "PNG · 20 × 10"]
    });
    ui.screenshot("attached");

    // What is no picture is refused in words, and the others stay.
    ui.copy_picture(ImageFormat::Png, b"not a picture".to_vec());
    ui.key(shortcut('v'));
    ui.wait_until("the refusal", |ui| {
        ui.assistant(|assistant, _, _| assistant.refusal())
            .is_some()
    });
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.refusal()).unwrap(),
        "The picture on the clipboard could not be read."
    );
    assert_eq!(attached(&mut ui).len(), 2);

    // The mark in its corner takes one away.
    let second = remove_picture(&mut ui, 1);
    ui.click(second.0, second.1);
    assert_eq!(attached(&mut ui), ["PNG · 600 × 300"]);

    // Text is pasted into the message, as it was.
    ui.workspace(|_, _, cx| {
        cx.write_to_clipboard(gpui::ClipboardItem::new_string("?".to_string()))
    });
    ui.key(shortcut('v'));
    assert_eq!(message(&mut ui), "what is this?");
    assert_eq!(attached(&mut ui).len(), 1);

    // It is sent with the message, and shown in what was said.
    ui.key("enter");
    assert_eq!(message(&mut ui), "");
    assert!(attached(&mut ui).is_empty());
    assert_eq!(
        transcript(&mut ui)[0],
        "me: what is this? [PNG · 600 × 300]"
    );
    ui.wait_until("the answer", |ui| transcript(ui).len() == 2 && !is_busy(ui));
    assert_eq!(
        transcript(&mut ui)[1],
        "answer: A picture, from claude-opus-5-5"
    );
    ui.screenshot("sent");

    // A picture is enough to send; the button sends it too.
    ui.copy_picture(
        ImageFormat::Jpeg,
        picture_file(90, 200, image::ImageFormat::Jpeg),
    );
    ui.key(shortcut('v'));
    ui.wait_until("the picture to be read", |ui| {
        attached(ui) == ["JPEG · 90 × 200"]
    });
    click_at(&mut ui, SEND);
    ui.wait_until("the answer", |ui| transcript(ui).len() == 4 && !is_busy(ui));
    assert_eq!(
        transcript(&mut ui)[2..],
        [
            "me:  [JPEG · 90 × 200]",
            "answer: A picture, from claude-opus-5-5"
        ]
    );
    // Words alone are words alone again.
    ui.type_text("say hello");
    ui.key("enter");
    ui.wait_until("the answer", |ui| transcript(ui).len() == 6 && !is_busy(ui));
    assert_eq!(
        transcript(&mut ui)[5],
        "answer: Hello **there**, from claude-opus-5-5"
    );
    ui.screenshot("alone");

    // A chat that was kept and is opened again says what the pictures
    // were: they are not kept themselves.
    ui.assistant(|assistant, _, cx| assistant.close(0, cx));
    ui.wait_until("the list of chats", |ui| !history(ui).is_empty());
    open_session(&mut ui, 0);
    ui.wait_until("the chat to be opened", |ui| !transcript(ui).is_empty());
    assert_eq!(
        transcript(&mut ui)[..3],
        [
            "me: what is this? [PNG · 600 × 300, not kept]",
            "answer: A picture, from claude-opus-5-5",
            "me:  [JPEG · 90 × 200, not kept]",
        ]
    );
    ui.screenshot("kept");
    // When Claude Code no longer has the conversation and what was said
    // last is said again to a new one, its picture is said again too.
    std::fs::write(root.join(".forget"), "").unwrap();
    click_at(&mut ui, MESSAGE);
    ui.key(shortcut('v'));
    ui.wait_until("the picture to be read", |ui| attached(ui).len() == 1);
    ui.type_text("again");
    ui.key("enter");
    ui.wait_until("the answer", |ui| transcript(ui).len() == 9 && !is_busy(ui));
    let all = transcript(&mut ui);
    assert_eq!(all[6], "me: again [JPEG · 90 × 200]");
    assert!(
        all[7].starts_with("note: Claude Code could not go on"),
        "{all:#?}"
    );
    assert_eq!(all[8], "answer: A picture, from claude-opus-5-5");

    // A model of Ollama's that sees is sent it as well.
    ui.action(NewChat);
    open_menu(&mut ui);
    let llama = menu_row(&mut ui, 7, 9);
    ui.click(llama.0, llama.1);
    assert_eq!(label(&mut ui), "llama3.2:3b");
    ui.copy_picture(
        ImageFormat::Png,
        picture_file(64, 64, image::ImageFormat::Png),
    );
    ui.key(shortcut('v'));
    ui.wait_until("the picture to be read", |ui| attached(ui).len() == 1);
    ui.type_text("and this");
    ui.key("enter");
    ui.wait_until("the answer", |ui| transcript(ui).len() == 2 && !is_busy(ui));
    assert_eq!(
        transcript(&mut ui),
        [
            "me: and this [PNG · 64 × 64]",
            "answer: Hi from `another`, told 1, shown 1."
        ]
    );

    // One that does not says so in the server's words, and the
    // conversation goes on without the picture.
    ui.action(NewChat);
    open_menu(&mut ui);
    let qwen = menu_row(&mut ui, 8, 9);
    ui.click(qwen.0, qwen.1);
    assert_eq!(label(&mut ui), "qwen");
    ui.key(shortcut('v'));
    ui.wait_until("the picture to be read", |ui| attached(ui).len() == 1);
    ui.type_text("and this");
    ui.key("enter");
    ui.wait_until("the refusal", |ui| {
        transcript(ui).len() == 2 && !is_busy(ui)
    });
    assert_eq!(
        transcript(&mut ui)[1],
        "error: The answer failed: Multimodal data provided, but model does not support \
         multimodal requests."
    );
    ui.type_text("in words then");
    ui.key("enter");
    ui.wait_until("the answer", |ui| transcript(ui).len() == 4 && !is_busy(ui));
    assert_eq!(transcript(&mut ui)[3], "answer: Hi from `qwen`, told 2.");
    ui.screenshot("refused");

    // Nothing of this was typed into the file beside it.
    assert_eq!(ui.lines(), lines_before);
}

/// How wide the list of sessions is in this window: what the sidebar's
/// 260, the assistant's least (280) and the text's (220) leave of 900,
/// which is its own least.
const SESSIONS_WIDTH: f32 = 140.;

/// Where the list of sessions starts: under the menu bar, the head of
/// the list (the switcher of projects, a project's folders while one is
/// open, and the switch `Chats | Tasks`) and its padding.
fn sessions_top(ui: &mut Ui) -> f32 {
    28. + ui.workspace(|workspace, _, _| workspace.sessions_head_height()) + 8.
}

/// The heading of History, under the rows of the open sessions.
fn history_heading(ui: &mut Ui) -> (f32, f32) {
    let (open, _) = ui.assistant(|assistant, _, _| assistant.session_rows());
    (
        60.,
        sessions_top(ui) + SESSION_ROW_HEIGHT * open.len() as f32 + HISTORY_HEADING_HEIGHT / 2.,
    )
}

/// The row of the session at `index` of the list of all of them, the
/// newest first, at the left of the window: among the open ones, or
/// under the heading of History, which is opened for it.
fn session_row(ui: &mut Ui, index: usize) -> (f32, f32) {
    let id = ui
        .assistant(|assistant, _, _| assistant.history_ids())
        .unwrap()[index]
        .clone();
    let (open, closed) = ui.assistant(|assistant, _, _| assistant.session_rows());
    let top = sessions_top(ui);
    if let Some(at) = open.iter().position(|open| *open == id) {
        return (60., top + SESSION_ROW_HEIGHT * (at as f32 + 0.5));
    }
    if !ui.assistant(|assistant, _, _| assistant.history_is_open()) {
        let heading = history_heading(ui);
        ui.click(heading.0, heading.1);
        assert!(ui.assistant(|assistant, _, _| assistant.history_is_open()));
    }
    let at = closed.iter().position(|closed| *closed == id).unwrap();
    (
        60.,
        top + SESSION_ROW_HEIGHT * (open.len() + at) as f32
            + HISTORY_HEADING_HEIGHT
            + SESSION_ROW_HEIGHT / 2.,
    )
}

/// Shows the list of sessions, which the harness hides, for `look`,
/// once it has been read, and hides it again: the scenarios click in an
/// assistant that starts at the window's left edge.
fn with_sessions<R>(ui: &mut Ui, look: impl FnOnce(&mut Ui) -> R) -> R {
    ui.action(ToggleSessions);
    assert!(ui.workspace(|workspace, _, _| workspace.sessions_are_open()));
    ui.wait_until("the list of sessions", |ui| {
        ui.assistant(|assistant, _, _| assistant.history_is_settled())
    });
    let seen = look(ui);
    ui.action(ToggleSessions);
    seen
}

/// The titles of the sessions listed, the newest first.
fn history(ui: &mut Ui) -> Vec<String> {
    with_sessions(ui, |ui| {
        ui.assistant(|assistant, _, _| assistant.history())
            .unwrap_or_default()
    })
}

/// Clicks the session at `index` of the list.
fn open_session(ui: &mut Ui, index: usize) {
    with_sessions(ui, |ui| {
        let row = session_row(ui, index);
        ui.click(row.0, row.1);
    });
}

/// The chats of a workspace are kept with it: listed, opened again and
/// gone on with, by Claude Code and by Ollama, and deleted.
#[cfg(unix)]
pub fn history_kept() {
    let mut ui = Ui::new("assistant-history");
    let root = ui.project();
    let docs = ui.docs();
    let kept = ui.temp.join("chats");
    let server = ollama();
    ui.workspace(|workspace, _, cx| workspace.use_chats(Some(kept.clone()), cx));
    ui.assistant(|assistant, _, _| {
        assistant.set_claude_program("/bin/sh", &["-c", CLAUDE]);
        assistant.set_ollama_host(&server);
    });
    ui.open_folders(&[&root]);
    ui.click_row("README.md");
    ui.toggle_assistant();

    // Nothing said, nothing kept.
    assert_eq!(history(&mut ui), Vec::<String>::new());
    with_sessions(&mut ui, |ui| ui.screenshot("empty"));

    ui.type_text("say hello");
    ui.key("enter");
    ui.wait_until("the answer", |ui| transcript(ui).len() == 2 && !is_busy(ui));
    // A chat with Ollama, in a tab of its own.
    open_menu(&mut ui);
    let qwen = menu_row(&mut ui, 8, 9);
    ui.click(qwen.0, qwen.1);
    ui.type_text("hello");
    ui.key("enter");
    ui.wait_until("the answer", |ui| transcript(ui).len() == 2 && !is_busy(ui));
    assert_eq!(transcript(&mut ui)[1], "answer: Hi from `qwen`, told 1.");
    assert_eq!(titles(&mut ui), ["say hello", "hello"]);

    // The sessions list them, the newest first.
    assert_eq!(history(&mut ui), ["hello", "say hello"]);
    with_sessions(&mut ui, |ui| ui.screenshot("listed"));
    // Each is a file of its own, in a folder for what is open.
    ui.wait_until("the chats to be written", |_| {
        let folders: Vec<_> = std::fs::read_dir(&kept).unwrap().collect();
        folders.len() == 1
            && std::fs::read_dir(folders[0].as_ref().unwrap().path())
                .unwrap()
                .count()
                == 2
    });

    // Another folder has chats of its own: none yet. What was open ends.
    ui.open_folders(&[&docs]);
    assert_eq!(titles(&mut ui), ["New chat"]);
    assert_eq!(history(&mut ui), Vec::<String>::new());

    // Back in the first, they are there, and one is opened by a click,
    // in place of the chat in which nothing was said.
    ui.open_folders(&[&root]);
    assert_eq!(history(&mut ui), ["hello", "say hello"]);
    open_session(&mut ui, 1);
    ui.wait_until("the chat to be opened", |ui| !transcript(ui).is_empty());
    assert_eq!(titles(&mut ui), ["say hello"]);
    assert_eq!(
        transcript(&mut ui),
        [
            "me: say hello",
            "answer: Hello **there**, from claude-opus-5-5"
        ]
    );
    ui.screenshot("opened");
    // What is said next goes on with the same conversation of Claude
    // Code's.
    click_at(&mut ui, MESSAGE);
    ui.type_text("say hello");
    ui.key("enter");
    ui.wait_until("the answer", |ui| transcript(ui).len() == 4 && !is_busy(ui));
    assert_eq!(
        transcript(&mut ui)[3],
        "answer: Hello **there**, from claude-opus-5-5 (resumed)"
    );
    // Kept as it is at the instant the app quits, an answer under way
    // and all.
    ui.type_text("be slow");
    ui.key("enter");
    ui.wait_until("the answer to begin", |ui| {
        transcript(ui)
            .last()
            .is_some_and(|last| last == "answer: One, two")
    });
    ui.assistant(|assistant, _, _| assistant.save_all_now());
    let written = std::fs::read_dir(&kept)
        .unwrap()
        .flat_map(|folder| std::fs::read_dir(folder.unwrap().path()).unwrap())
        .map(|file| std::fs::read_to_string(file.unwrap().path()).unwrap())
        .collect::<String>();
    assert!(written.contains("One, two"), "{written}");
    // The empty editor has closed, so Stop is next to the sidebar.
    click_at(&mut ui, (EDITOR_RIGHT - PANEL_RIGHT + SEND.0, SEND.1));
    ui.wait_until("the answer to stop", |ui| !is_busy(ui));
    // It was said last: it is first now.
    assert_eq!(history(&mut ui), ["say hello", "hello"]);
    // A click on one that is open shows its tab.
    open_session(&mut ui, 0);
    assert_eq!(titles(&mut ui), ["say hello"]);
    assert_eq!(transcript(&mut ui).len(), 7);

    // When Claude Code no longer has the conversation, the chat goes on
    // in a new one, with what was said last said again.
    std::fs::write(root.join(".forget"), "").unwrap();
    ui.assistant(|assistant, _, cx| assistant.close(0, cx));
    assert_eq!(history(&mut ui)[0], "say hello");
    open_session(&mut ui, 0);
    ui.wait_until("the chat to be opened", |ui| !transcript(ui).is_empty());
    let before = transcript(&mut ui).len();
    click_at(&mut ui, MESSAGE);
    ui.type_text("say hello");
    ui.key("enter");
    ui.wait_until("the answer", |ui| {
        transcript(ui).len() == before + 3 && !is_busy(ui)
    });
    let all = transcript(&mut ui);
    assert!(
        all[before + 1].starts_with(
            "note: Claude Code could not go on with the earlier conversation (No conversation found"
        ),
        "{all:#?}"
    );
    assert_eq!(
        all[before + 2],
        "answer: Hello **there**, from claude-opus-5-5"
    );
    std::fs::remove_file(root.join(".forget")).unwrap();
    ui.screenshot("gone-on-anew");

    // The chat with Ollama goes on with all that was said in it.
    open_session(&mut ui, 1);
    ui.wait_until("the chat to be opened", |ui| titles(ui).len() == 2);
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.model_label()),
        "qwen"
    );
    click_at(&mut ui, MESSAGE);
    ui.type_text("more");
    ui.key("enter");
    ui.wait_until("the answer", |ui| transcript(ui).len() == 4 && !is_busy(ui));
    assert_eq!(transcript(&mut ui)[3], "answer: Hi from `qwen`, told 3.");

    // Closing a tab keeps its chat; deleting one forgets it and closes
    // its tab.
    ui.assistant(|assistant, _, cx| assistant.close(0, cx));
    assert_eq!(titles(&mut ui), ["hello"]);
    assert_eq!(history(&mut ui), ["hello", "say hello"]);
    let ids = ui
        .assistant(|assistant, _, _| assistant.history_ids())
        .unwrap();
    ui.assistant(|assistant, _, cx| assistant.delete_saved(&ids[0], cx));
    assert_eq!(history(&mut ui), ["say hello"]);
    assert_eq!(titles(&mut ui), ["New chat"]);
    ui.screenshot("deleted");
    ui.open_folders(&[&docs]);
    ui.open_folders(&[&root]);
    assert_eq!(history(&mut ui), ["say hello"]);
}

/// The sidebar, the list of sessions, the editor and the panel under
/// them are hidden and shown by buttons, by the menu and by keys; the
/// assistant by nothing.
pub fn hiding_sides() {
    let mut ui = Ui::new("assistant-sides");
    let root = ui.project();
    ui.open_folders(&[&root]);
    ui.click_row("README.md");
    let sidebar = |ui: &mut Ui| ui.workspace(|workspace, _, _| workspace.sidebar_is_open());
    let assistant = |ui: &mut Ui| ui.assistant(|assistant, _, _| assistant.is_open());
    assert!(sidebar(&mut ui) && !assistant(&mut ui));

    // The button of the rail that is lit, the view shown, hides it.
    assert!(ui.rail_entry(RailButton::Explorer).lit);
    ui.click_rail(RailButton::Explorer);
    assert!(!sidebar(&mut ui));
    assert!(!ui.rail_entry(RailButton::Explorer).lit);
    // The text has the room, and the keyboard.
    ui.type_text("x");
    assert_eq!(ui.lines()[0], "x# Norma");
    ui.screenshot("no-sidebar");
    // The same button, where it was, shows it again.
    ui.click_rail(RailButton::Explorer);
    assert!(sidebar(&mut ui));
    // So do the keys, the menu, and showing the Explorer or Git.
    let toggle = if cfg!(target_os = "macos") {
        "cmd-b"
    } else {
        "ctrl-b"
    };
    ui.key(toggle);
    assert!(!sidebar(&mut ui));
    ui.key(toggle);
    assert!(sidebar(&mut ui));
    ui.action(ToggleSidebar);
    assert!(!sidebar(&mut ui));
    ui.action(norma::app::actions::ShowGit);
    assert!(sidebar(&mut ui));
    ui.action(norma::app::actions::ShowExplorer);

    // The first button at the rail's foot shows the list of sessions,
    // at the other side of the window, and hides it; the text is
    // narrower for it, and keeps the keyboard.
    let sessions = |ui: &mut Ui| ui.workspace(|workspace, _, _| workspace.sessions_are_open());
    assert!(!sessions(&mut ui));
    ui.click_rail(RailButton::Sessions);
    assert!(sessions(&mut ui));
    assert!(ui.rail_entry(RailButton::Sessions).lit);
    ui.screenshot("sessions");
    ui.click_rail(RailButton::Sessions);
    assert!(!sessions(&mut ui));
    ui.type_text("y");
    assert_eq!(ui.lines()[0], "xy# Norma");

    // The last button of the rail shows and hides the panel under the
    // text, with a first terminal in it.
    let terminal = |ui: &mut Ui| ui.terminals(|terminals, _, _| terminals.is_open());
    // A plain shell, never the one of whoever runs the test.
    ui.terminals(|terminals, _, _| terminals.set_program("/bin/sh", &[]));
    assert!(!terminal(&mut ui));
    ui.click_rail(RailButton::Terminal);
    assert!(terminal(&mut ui));
    ui.screenshot("terminal");
    ui.click_rail(RailButton::Terminal);
    assert!(!terminal(&mut ui));

    // Both hidden: the text has the whole window.
    ui.action(ToggleSidebar);
    ui.screenshot("both-hidden");
    // The rail is there with no file open too: all three are hidden
    // and shown from it.
    ui.close_tab(0);
    assert!(ui.tabs().is_empty());
    ui.screenshot("nothing-open");
    ui.click_rail(RailButton::Explorer);
    assert!(sidebar(&mut ui));
    ui.click_rail(RailButton::Explorer);
    assert!(!sidebar(&mut ui));
    ui.click_rail(RailButton::Sessions);
    assert!(sessions(&mut ui));
    ui.click_rail(RailButton::Sessions);
    assert!(!sessions(&mut ui));
    ui.click_rail(RailButton::Terminal);
    assert!(terminal(&mut ui));
    ui.click_rail(RailButton::Terminal);
    assert!(!terminal(&mut ui));
    ui.click_row("README.md");
    ui.toggle_assistant();
    assert!(assistant(&mut ui));
    // The assistant is no wider for the sidebar being hidden.
    assert_eq!(
        ui.workspace(|workspace, _, _| workspace.assistant_width()),
        Some(PANEL_WIDTH)
    );
    ui.screenshot("sidebar-hidden");
    ui.action(ToggleSidebar);
    ui.click_row("README.md");

    // The editor is hidden by its button, the second at the rail's
    // foot: the assistant takes its room, and the keyboard.
    let editor = |ui: &mut Ui| ui.workspace(|workspace, _, _| workspace.editor_is_open());
    // (The text has the keyboard: a row of the tree was clicked last.)
    ui.click(PANEL_RIGHT + 36. + 30., crate::harness::line_y(3));
    let lines = ui.lines();
    ui.click_rail(RailButton::Editor);
    assert!(!editor(&mut ui) && assistant(&mut ui));
    assert!(ui.assistant(|assistant, window, _| assistant.has_keyboard(window)));
    ui.type_text("to the assistant");
    assert_eq!(message(&mut ui), "to the assistant");
    assert_eq!(ui.lines(), lines);
    ui.screenshot("editor-hidden");
    // What would be done to the text is not done to one out of view.
    ui.action(SelectAll);
    ui.action(norma::app::actions::Cut);
    assert_eq!(ui.lines(), lines);
    // It stays hidden while the files change by themselves: a save, a
    // change made by something else.
    ui.wait_for_auto_save();
    std::fs::write(root.join("README.md"), "# Changed\n").unwrap();
    ui.disk_changed(&[root.join("README.md")]);
    ui.wait_until("the file to be read again", |ui| {
        ui.lines()[0] == "# Changed"
    });
    assert!(!editor(&mut ui));
    // Escape in Find in Files gives the keyboard to the message.
    ui.action(norma::app::actions::FindInFiles);
    assert!(!ui.assistant(|assistant, window, _| assistant.has_keyboard(window)));
    ui.key("escape");
    assert!(ui.assistant(|assistant, window, _| assistant.has_keyboard(window)));
    assert!(!editor(&mut ui));
    ui.action(norma::app::actions::ShowExplorer);
    // The other buttons do as before.
    ui.click_rail(RailButton::Sessions);
    assert!(sessions(&mut ui));
    ui.screenshot("editor-hidden-sessions");
    ui.click_rail(RailButton::Sessions);
    assert!(!sessions(&mut ui));
    ui.click_rail(RailButton::Terminal);
    assert!(terminal(&mut ui));
    ui.screenshot("editor-hidden-terminal");
    ui.click_rail(RailButton::Terminal);
    assert!(!terminal(&mut ui));
    // The same button shows the editor again, as it was.
    ui.click_rail(RailButton::Editor);
    assert!(editor(&mut ui));
    assert_eq!(ui.tabs(), ["README.md"]);
    // So do the menu and the keys.
    ui.action(ToggleEditor);
    assert!(!editor(&mut ui));
    let toggle = if cfg!(target_os = "macos") {
        "cmd-shift-b"
    } else {
        "ctrl-shift-b"
    };
    ui.key(toggle);
    assert!(editor(&mut ui));
    ui.key(toggle);
    assert!(!editor(&mut ui));

    // A file clicked in the tree is shown: the editor comes back for
    // it.
    ui.click_row("notes.txt");
    assert!(editor(&mut ui));
    assert_eq!(ui.tabs(), ["README.md", "notes.txt"]);
    // So it does for Go to File.
    ui.action(ToggleEditor);
    assert!(!editor(&mut ui));
    ui.action(norma::app::actions::GoToFile);
    assert!(editor(&mut ui));
    ui.key("escape");
    ui.screenshot("editor-back");
    ui.action(norma::app::actions::CloseFile);
    assert!(editor(&mut ui));
    ui.action(norma::app::actions::CloseFile);
    assert!(!editor(&mut ui));
    ui.click_row("README.md");
    assert!(editor(&mut ui));
}

/// In a window with room for them, the parts are as wide as they start:
/// the sessions, the assistant with half of what the sessions and the
/// sidebar leave, the text with the other half, the sidebar, and the rail
/// at the right edge; and the panel under the three before the rail.
pub fn parts() {
    use norma::ui::layout::{RAIL_WIDTH, SESSIONS_WIDTH, SIDEBAR_WIDTH};
    let (window_width, height) = (1700., 900.);
    // What the rail leaves the other parts.
    let width = window_width - RAIL_WIDTH;
    let rail = |button| rail_button_center(button, (window_width, height), true);
    let mut ui = Ui::as_started_in("assistant-parts", window_width, height);
    assert!(ui.workspace(|workspace, _, _| workspace.editor_is_open()));
    let root = ui.project();
    ui.open_folders(&[&root]);
    assert!(!ui.workspace(|workspace, _, _| workspace.editor_is_open()));
    let row = ui.row_y("README.md");
    ui.click(width - SIDEBAR_WIDTH + 60., row);
    let half = (width - SESSIONS_WIDTH - SIDEBAR_WIDTH) / 2.;
    let editor_left = SESSIONS_WIDTH + half;
    ui.screenshot("all");
    // Not dragged yet.
    assert_eq!(
        ui.workspace(|workspace, _, _| workspace.assistant_width()),
        None
    );
    // A click in the text, where it is now, puts the caret there.
    ui.click(editor_left + 36. + 8. * 3., crate::harness::line_y(0));
    ui.type_text("x");
    assert_eq!(ui.lines()[0], "# Nxorma");
    // With the sessions hidden the assistant takes half of what the
    // sidebar alone leaves.
    ui.action(norma::app::actions::ToggleSessions);
    let hidden_left = (width - SIDEBAR_WIDTH) / 2.;
    ui.click(hidden_left + 36. + 8. * 4., crate::harness::line_y(0));
    ui.type_text("y");
    assert_eq!(ui.lines()[0], "# Nxyorma");
    ui.screenshot("sessions-hidden");
    ui.action(norma::app::actions::ToggleSessions);
    // The line between the assistant and the text drags the assistant,
    // whose left edge is where the sessions end.
    ui.drag((editor_left - 1., 300.), (editor_left - 101., 300.));
    assert_eq!(
        ui.workspace(|workspace, _, _| workspace.assistant_width()),
        Some(half - 100.)
    );
    // The panel starts where the sessions end.
    ui.terminals(|terminals, _, _| terminals.set_program("/bin/sh", &[]));
    let terminal = rail(RailButton::Terminal);
    ui.click(terminal.0, terminal.1);
    assert!(ui.terminals(|terminals, _, _| terminals.is_open()));
    ui.screenshot("terminal");
    // With the editor hidden the assistant has its room.
    let editor = rail(RailButton::Editor);
    ui.click(editor.0, editor.1);
    assert!(!ui.workspace(|workspace, _, _| workspace.editor_is_open()));
    ui.screenshot("editor-hidden");
    ui.click(editor.0, editor.1);
    assert!(ui.workspace(|workspace, _, _| workspace.editor_is_open()));
    assert_eq!(
        ui.workspace(|workspace, _, _| workspace.assistant_width()),
        Some(half - 100.)
    );
    // The terminal still has the keyboard; Close File there closes the
    // terminal. Give it back to the text to close its last tab.
    ui.click(editor_left + 40., crate::harness::line_y(0));
    ui.action(norma::app::actions::CloseFile);
    assert!(!ui.workspace(|workspace, _, _| workspace.editor_is_open()));
    ui.workspace(|workspace, _, cx| {
        workspace.sidebar().update(cx, |sidebar, cx| {
            let root = sidebar.tree().rows()[0].root;
            sidebar.remove_folder(root, cx);
        });
    });
    assert!(ui.workspace(|workspace, _, _| workspace.editor_is_open()));
}

/// What was said is selected with the mouse and copied.
pub fn selecting() {
    let mut ui = Ui::new("assistant-selecting");
    let root = ui.project();
    ui.open_folders(&[&root]);
    ui.click_row("README.md");
    ui.toggle_assistant();
    ui.assistant(|assistant, _, cx| {
        assistant.hear(
            vec![
                said("m1/0", "Saved **by itself**, a second after."),
                said("m2/0", ANSWER),
            ],
            cx,
        )
    });
    let selected = |ui: &mut Ui| ui.assistant(|assistant, _, _| assistant.selected_said());
    let part = |ui: &mut Ui, index: usize| {
        let bounds = ui
            .assistant(|assistant, _, _| assistant.part_bounds(index))
            .expect("the part is in view");
        (
            f32::from(bounds.left()),
            f32::from(bounds.top()),
            f32::from(bounds.bottom()),
        )
    };
    assert_eq!(selected(&mut ui), "");
    // The end is what is in view: back to the start.
    ui.scroll(PANEL_LEFT + 100., 200., 0., 5000.);

    // A drag along the first answer, from before its text to past it (clear of the
    // strip that resizes the panel, at its right edge):
    // all of it, without the marks of Markdown.
    let (left, top, _) = part(&mut ui, 0);
    let line = top + 12. + 9.;
    ui.drag((left + 8., line), (PANEL_RIGHT - 8., line));
    assert_eq!(selected(&mut ui), "Saved by itself, a second after.");
    assert_eq!(
        ui.copy().as_deref(),
        Some("Saved by itself, a second after.")
    );
    // Nothing of it reached the file beside the panel.
    assert_eq!(ui.selected(), None);

    // Twice on a word takes the word; Shift and a click carries on from
    // where the selection began.
    ui.double_click(left + 14. + 20., line);
    assert_eq!(selected(&mut ui), "Saved");
    ui.shift_click(PANEL_RIGHT - 8., line);
    assert_eq!(selected(&mut ui), "Saved by itself, a second after.");

    // From the first answer down into the second: both, a line left
    // empty between them and between the blocks, the items of a list
    // with their marks.
    let (_, _, first_bottom) = part(&mut ui, 0);
    ui.drag((left + 8., line), (PANEL_RIGHT - 8., first_bottom + 250.));
    let both = selected(&mut ui);
    assert!(
        both.starts_with(
            "Saved by itself, a second after.\n\nHow saving works\n\nA change is saved by itself"
        ),
        "{both}"
    );
    assert!(
        both.contains("\n\n1. The text is written to a file beside the real one.\n2. That file"),
        "{both}"
    );
    ui.screenshot("selected");
    assert_eq!(ui.copy(), Some(both.clone()));

    // Dragged past the bottom of what is in view, more comes into view
    // and is selected: down to the end.
    let bottom = MESSAGE.1 - 60.;
    ui.mouse_down(left + 8., line, false);
    for _ in 0..60 {
        ui.mouse_move(PANEL_RIGHT - 8., bottom + 80.);
    }
    ui.mouse_move(PANEL_RIGHT - 8., bottom);
    ui.mouse_up(PANEL_RIGHT - 8., bottom);
    let all = selected(&mut ui);
    ui.screenshot("selected-to-the-end");
    assert!(all.starts_with(&both[..40]), "{all}");
    assert!(
        all.contains("\n\nCase\tSaved\nUnchanged on disk\tyes\nChanged by git\tno\n\n"),
        "{all}"
    );
    assert!(
        all.ends_with("> Only one write per file runs at a time.\n\n- [x] Auto-save\n- [ ] A setting for its delay"),
        "{all}"
    );

    // One selection at a time: a click in the message ends this one, and
    // what is typed there is the message's to copy.
    click_at(&mut ui, MESSAGE);
    assert_eq!(selected(&mut ui), "");
    ui.type_text("mine");
    ui.key(shortcut('a'));
    assert_eq!(ui.copy().as_deref(), Some("mine"));
    assert_eq!(ui.lines()[0], "# Norma");
}

/// The list of sessions is at the left of the window, the whole height
/// of it: the panel under the text does not run under it. A click on
/// one shows it in the assistant; the one shown stands out.
#[cfg(unix)]
pub fn sessions() {
    let mut ui = Ui::new("assistant-sessions");
    let root = ui.project();
    let kept = ui.temp.join("chats");
    ui.workspace(|workspace, _, cx| workspace.use_chats(Some(kept.clone()), cx));
    ui.assistant(|assistant, _, _| assistant.set_claude_program("/bin/sh", &["-c", CLAUDE]));
    ui.open_folders(&[&root]);
    ui.click_row("README.md");
    ui.toggle_assistant();
    let active = |ui: &mut Ui| ui.assistant(|assistant, _, _| assistant.active());
    ui.type_text("say hello");
    ui.key("enter");
    ui.wait_until("the answer", |ui| transcript(ui).len() == 2 && !is_busy(ui));
    ui.click(NEW_CHAT.0, NEW_CHAT.1);
    ui.type_text("say hello again");
    ui.key("enter");
    ui.wait_until("the answer", |ui| transcript(ui).len() == 2 && !is_busy(ui));
    assert_eq!(titles(&mut ui), ["say hello", "say hello again"]);
    assert_eq!(active(&mut ui), 1);

    // Shown, the list is read and drawn at the left, and the assistant
    // starts where it ends. Nothing typed goes to it.
    ui.action(ToggleSessions);
    ui.wait_until("the list of sessions", |ui| {
        ui.assistant(|assistant, _, _| {
            assistant.history()
                == Some(vec!["say hello again".to_string(), "say hello".to_string()])
        })
    });
    ui.type_text(" typed");
    assert_eq!(message(&mut ui), " typed");
    ui.screenshot("listed");
    // A click on the older one shows its tab.
    let older = session_row(&mut ui, 1);
    ui.click(older.0, older.1);
    assert_eq!(active(&mut ui), 0);
    assert!(ui.assistant(|assistant, window, _| assistant.has_keyboard(window)));
    ui.screenshot("older-shown");

    // The panel under the text runs under the assistant, the text and
    // the sidebar, not under the sessions: a click low in the list
    // still reaches the list, and one beside it the terminal.
    ui.terminals(|terminals, _, _| terminals.set_program("/bin/sh", &[]));
    ui.action(norma::app::actions::ToggleTerminal);
    assert!(ui.terminals(|terminals, window, _| terminals.has_keyboard(window)));
    ui.screenshot("with-terminal");
    let newer = session_row(&mut ui, 0);
    ui.click(newer.0, newer.1);
    assert_eq!(active(&mut ui), 1);
    ui.click(SESSIONS_WIDTH + 40., WINDOW.1 - 40.);
    assert!(ui.terminals(|terminals, window, _| terminals.has_keyboard(window)));
    ui.click(WINDOW.0 - 40., WINDOW.1 - 40.);
    assert!(ui.terminals(|terminals, window, _| terminals.has_keyboard(window)));
    ui.action(norma::app::actions::ToggleTerminal);

    // A session whose tab is closed goes under History, which shows
    // only its heading until that is clicked.
    let closed = |ui: &mut Ui| ui.assistant(|assistant, _, _| assistant.closed_history());
    let history_open = |ui: &mut Ui| ui.assistant(|assistant, _, _| assistant.history_is_open());
    assert_eq!(closed(&mut ui), Vec::<String>::new());
    ui.assistant(|assistant, _, cx| assistant.close(0, cx));
    assert_eq!(titles(&mut ui), ["say hello again"]);
    assert_eq!(closed(&mut ui), ["say hello"]);
    assert!(!history_open(&mut ui));
    ui.screenshot("history-closed");
    let heading = history_heading(&mut ui);
    ui.click(heading.0, heading.1);
    assert!(history_open(&mut ui));
    ui.screenshot("history-open");
    // A click on one there opens it in a tab again: it is a session.
    let row = session_row(&mut ui, 1);
    ui.click(row.0, row.1);
    ui.wait_until("the chat to be opened", |ui| titles(ui).len() == 2);
    assert_eq!(closed(&mut ui), Vec::<String>::new());
    assert_eq!(active(&mut ui), 1);
    // Clear all forgets what History lists, never one that is open. (It
    // asks first, in a dialog of the system's; this is what it then
    // does.)
    ui.assistant(|assistant, _, cx| assistant.close(0, cx));
    assert_eq!(closed(&mut ui), ["say hello again"]);
    ui.assistant(|assistant, _, cx| assistant.clear_history(cx));
    assert_eq!(closed(&mut ui), Vec::<String>::new());
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.history()),
        Some(vec!["say hello".to_string()])
    );
    assert_eq!(titles(&mut ui), ["say hello"]);
    ui.wait_until("the chat to be deleted", |_| {
        std::fs::read_dir(&kept)
            .unwrap()
            .flat_map(|folder| std::fs::read_dir(folder.unwrap().path()).unwrap())
            .count()
            == 1
    });
    ui.screenshot("history-cleared");
    let heading = history_heading(&mut ui);
    ui.click(heading.0, heading.1);
    assert!(!history_open(&mut ui));

    // The line along the list drags it, never narrower than its least,
    // nor wider than leaves the others their least.
    ui.drag((SESSIONS_WIDTH - 1., 300.), (40., 300.));
    assert_eq!(
        ui.workspace(|workspace, _, _| workspace.sessions_width()),
        140.
    );
    ui.action(ToggleSidebar);
    ui.drag((SESSIONS_WIDTH - 1., 300.), (300., 300.));
    assert_eq!(
        ui.workspace(|workspace, _, _| workspace.sessions_width()),
        301.
    );
    ui.screenshot("wider");
    ui.drag((300., 300.), (WINDOW.0 - 10., 300.));
    assert_eq!(
        ui.workspace(|workspace, _, _| workspace.sessions_width()),
        SIDEBAR_RIGHT - 280. - 220.
    );
    ui.action(ToggleSidebar);
    // The menu and the keys hide it and show it.
    let shown = |ui: &mut Ui| ui.workspace(|workspace, _, _| workspace.sessions_are_open());
    let toggle = if cfg!(target_os = "macos") {
        "cmd-alt-b"
    } else {
        "ctrl-alt-b"
    };
    ui.key(toggle);
    assert!(!shown(&mut ui));
    ui.key(toggle);
    assert!(shown(&mut ui));
}

/// Code in an answer that names a file, a line or a name is a link to
/// that place in the open folders; so is a Markdown link to a file.
pub fn links() {
    let mut ui = Ui::new("assistant-links");
    let root = ui.project();
    let code = ui.code();
    std::fs::write(
        root.join("src/ui/view.rs"),
        "struct View;\n\nimpl View {\n    fn draw(&self) {}\n}\n",
    )
    .unwrap();
    std::fs::write(
        code.join("other.py"),
        "class Other:\n    def draw(self):\n        pass\n",
    )
    .unwrap();
    ui.open_folders(&[&root, &code]);
    ui.click_row("README.md");
    ui.toggle_assistant();
    // Each in an answer of its own, so that each starts a part.
    let links = [
        "`notes.txt:3` has the third note.",
        "`lib.rs:13:9` is in the other folder.",
        "`View::draw` draws it.",
        "`greet()` says hello.",
        "`draw()` is in two places.",
        "`src/gone.rs` is nowhere.",
        "[The readme](README.md#L3) and `true` and `cargo test`.",
        "`src/ui` is a folder.",
        "`other.py`, in `draw()`.",
    ];
    ui.assistant(|assistant, _, cx| {
        let events = links
            .iter()
            .enumerate()
            .map(|(index, text)| said(&format!("m{index}/0"), text))
            .collect();
        assistant.hear(events, cx)
    });
    // Back to the start.
    ui.scroll(PANEL_LEFT + 100., 200., 0., 5000.);
    ui.screenshot("links");
    // A little way into the first words of part `index`.
    let start = |ui: &mut Ui, index: usize| {
        let bounds = ui
            .assistant(|assistant, _, _| assistant.part_bounds(index))
            .expect("the part is in view");
        (
            f32::from(bounds.left()) + 20.,
            f32::from(bounds.top()) + 12. + 9.,
        )
    };
    let shown = |ui: &mut Ui| {
        ui.editor(|editor, _, _| {
            editor.file().map(|file| {
                file.path
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
            })
        })
    };
    let palette = |ui: &mut Ui| {
        ui.workspace(|workspace, _, cx| {
            let palette = workspace.palette().read(cx);
            palette
                .is_open()
                .then(|| (palette.title().to_string(), palette.rows()))
        })
    };

    // A path and a line: the file, at the line.
    let (x, y) = start(&mut ui, 0);
    ui.click(x, y);
    ui.wait_until("notes.txt to be shown", |ui| {
        shown(ui).as_deref() == Some("notes.txt") && ui.caret() == (2, 0)
    });
    // A file of the other folder, by its name, at a line and a column.
    let (x, y) = start(&mut ui, 1);
    ui.click(x, y);
    ui.wait_until("lib.rs to be shown", |ui| {
        shown(ui).as_deref() == Some("lib.rs") && ui.caret() == (12, 8)
    });
    ui.screenshot("followed-path");
    // A member of a type: where the type is, though another is declared
    // with that name too.
    let (x, y) = start(&mut ui, 2);
    ui.click(x, y);
    ui.wait_until("view.rs to be shown", |ui| {
        shown(ui).as_deref() == Some("view.rs") && ui.caret() == (3, 7)
    });
    // And Back goes back to where the caret was.
    ui.action(norma::app::actions::GoBack);
    assert_eq!(shown(&mut ui).as_deref(), Some("lib.rs"));
    assert_eq!(ui.caret(), (12, 8));
    // A function, declared once.
    let (x, y) = start(&mut ui, 3);
    ui.click(x, y);
    ui.wait_until("app.py to be shown", |ui| {
        shown(ui).as_deref() == Some("app.py") && ui.caret() == (13, 8)
    });
    // Declared twice: the places to choose from.
    let (x, y) = start(&mut ui, 4);
    ui.click(x, y);
    ui.wait_until("the places of draw", |ui| palette(ui).is_some());
    let (title, rows) = palette(&mut ui).unwrap();
    assert_eq!(title, "2 definitions of ‘draw’");
    assert_eq!(rows.len(), 2, "{rows:?}");
    ui.screenshot("followed-name");
    ui.key("escape");
    // A file that is nowhere says so.
    let (x, y) = start(&mut ui, 5);
    ui.click(x, y);
    ui.wait_until("no file", |ui| palette(ui).is_some());
    assert_eq!(
        palette(&mut ui).unwrap().0,
        "No file or folder ‘src/gone.rs’ in the open folders"
    );
    ui.key("escape");
    // A Markdown link with a line.
    let (x, y) = start(&mut ui, 6);
    ui.click(x, y);
    ui.wait_until("README.md at line 3", |ui| {
        shown(ui).as_deref() == Some("README.md") && ui.caret() == (2, 1)
    });
    // A folder: selected and opened in the tree, the sidebar shown for it.
    ui.action(norma::app::actions::ToggleSidebar);
    let (x, y) = start(&mut ui, 7);
    ui.click(x, y);
    ui.wait_until("src/ui to be opened in the tree", |ui| {
        ui.selected_row().as_deref() == Some("ui")
            && ui.sidebar(|sidebar, _, _| {
                sidebar
                    .tree()
                    .rows()
                    .iter()
                    .any(|row| row.name.as_ref() == "view.rs")
            })
    });
    assert!(ui.workspace(|workspace, _, _| workspace.sidebar_is_open()));
    assert_eq!(shown(&mut ui).as_deref(), Some("README.md"));
    ui.screenshot("followed-folder");
    // A name after a file: where that file declares it, though another
    // does too. The name is past the file's and the words between.
    let (x, y) = start(&mut ui, 8);
    ui.click(x + 100., y);
    ui.wait_until("draw of other.py", |ui| {
        shown(ui).as_deref() == Some("other.py") && ui.caret() == (1, 8)
    });
    ui.action(norma::app::actions::GoBack);

    // A drag along a link selects it and goes nowhere.
    let (x, y) = start(&mut ui, 0);
    ui.drag((x, y), (x + 30., y));
    assert!(
        !ui.assistant(|assistant, _, _| assistant.selected_said())
            .is_empty()
    );
    for _ in 0..5 {
        ui.draw();
    }
    assert_eq!(shown(&mut ui).as_deref(), Some("README.md"));

    // A range of lines is selected whole, as a triple click selects a
    // line: to the start of the line after the last.
    let selection = |ui: &mut Ui| {
        ui.editor(|editor, _, _| {
            let selection = editor.selection().unwrap();
            (
                (selection.anchor.line, selection.anchor.offset),
                (selection.head.line, selection.head.offset),
            )
        })
    };
    ui.assistant(|assistant, _, cx| assistant.follow_link("notes.txt#L10-L12", cx));
    ui.wait_until("lines 10 to 12 of notes.txt", |ui| {
        shown(ui).as_deref() == Some("notes.txt") && selection(ui) == ((9, 0), (12, 0))
    });
    let notes = std::fs::read_to_string(root.join("notes.txt")).unwrap();
    let lines: String = notes.split_inclusive('\n').skip(9).take(3).collect();
    assert_eq!(ui.selected(), Some(lines));
    // Past the end of the file: to its end. Written backwards: the same.
    ui.assistant(|assistant, _, cx| assistant.follow_link("README.md#L3-L99", cx));
    ui.wait_until("README.md from line 3 to its end", |ui| {
        shown(ui).as_deref() == Some("README.md") && selection(ui) == ((2, 0), (3, 9))
    });
    ui.assistant(|assistant, _, cx| assistant.follow_link("README.md:2-1", cx));
    ui.wait_until("lines 1 and 2 of README.md", |ui| {
        selection(ui) == ((0, 0), (2, 0))
    });
    // Back goes to where the caret was, the end of the range before.
    ui.action(norma::app::actions::GoBack);
    assert_eq!(ui.caret(), (3, 9));
    ui.action(norma::app::actions::GoBack);
    assert_eq!(shown(&mut ui).as_deref(), Some("notes.txt"));
    assert_eq!(ui.caret(), (12, 0));
}

/// The rows of the menu of commands over the message, and the one
/// chosen; `None` while it is closed.
fn command_rows(ui: &mut Ui) -> Option<(Vec<String>, Option<usize>)> {
    ui.assistant(|assistant, _, _| assistant.command_rows())
}

/// Where to click the row at `index` of the menu of commands with `rows`
/// rows, over a message at the bottom of the window: the menu's bottom is
/// 4 over the top of the box (86 tall), inside its border and padding.
fn command_row(index: usize, rows: usize) -> (f32, f32) {
    let rows = rows.min(COMMAND_ROWS);
    let last_bottom = WINDOW.1 - 12. - 86. - 4. - 1. - 4.;
    (
        PANEL_LEFT + 12. + 40.,
        last_bottom - MENU_ROW_HEIGHT * ((rows - index) as f32 - 0.5),
    )
}

/// The commands of Claude Code, suggested as one is typed at the start
/// of a message, and sent as it is.
#[cfg(unix)]
pub fn commands() {
    let mut ui = Ui::new("assistant-commands");
    let root = ui.project();
    ui.open_folders(&[&root]);
    ui.click_row("README.md");
    ui.assistant(|assistant, _, _| assistant.set_claude_program("/bin/sh", &["-c", CLAUDE]));
    ui.toggle_assistant();

    // A slash at the start asks Claude Code what it takes, and lists it
    // all, by name: not what it keeps for itself.
    ui.type_text("/");
    ui.wait_until("the commands", |ui| {
        command_rows(ui).is_some_and(|(_, chosen)| chosen.is_some())
    });
    assert_eq!(
        command_rows(&mut ui),
        Some((
            vec![
                "/advisor".to_string(),
                "/code-review".to_string(),
                "/compact".to_string(),
                "/context".to_string(),
                "/usage".to_string(),
            ],
            Some(0)
        ))
    );
    ui.screenshot("all");

    // What is typed after it narrows them, best first: `cost` is another
    // name of `usage`.
    ui.type_text("co");
    let (rows, chosen) = command_rows(&mut ui).unwrap();
    assert_eq!(rows, ["/code-review", "/compact", "/context", "/usage"]);
    assert_eq!(chosen, Some(0));
    // The arrows choose, round from one end to the other, and leave the
    // caret where it is.
    ui.key("down");
    assert_eq!(command_rows(&mut ui).unwrap().1, Some(1));
    ui.key("up");
    ui.key("up");
    assert_eq!(command_rows(&mut ui).unwrap().1, Some(3));
    assert_eq!(ui.assistant(|assistant, _, _| assistant.caret()), 3);
    ui.screenshot("narrowed");
    // Tab puts it in the message, with a space, and the menu goes.
    ui.key("tab");
    assert_eq!(message(&mut ui), "/usage ");
    assert_eq!(command_rows(&mut ui), None);
    // Undo takes it back.
    ui.action(Undo);
    assert_eq!(message(&mut ui), "/co");

    // Escape puts the menu away, and stops nothing; typing brings it back.
    ui.key("escape");
    assert_eq!(command_rows(&mut ui), None);
    assert_eq!(message(&mut ui), "/co");
    ui.type_text("m");
    assert_eq!(command_rows(&mut ui).unwrap().0, ["/compact"]);
    // Past the name, and anywhere but the start, there is no menu.
    ui.type_text(" now");
    assert_eq!(command_rows(&mut ui), None);
    ui.key(shortcut('a'));
    ui.key("backspace");
    ui.type_text("say /co");
    assert_eq!(command_rows(&mut ui), None);
    ui.key(shortcut('a'));
    ui.key("backspace");

    // Enter on a command that takes nothing sends it as it was typed, and
    // Claude Code answers it.
    ui.type_text("/cost");
    assert_eq!(command_rows(&mut ui).unwrap().0[0], "/usage");
    ui.key("enter");
    assert_eq!(message(&mut ui), "");
    ui.wait_until("the usage", |ui| transcript(ui).len() == 2 && !is_busy(ui));
    assert_eq!(
        transcript(&mut ui),
        ["me: /cost", "answer: Usage: 3% of the session"]
    );

    // On one that takes more, Enter puts it in the message, and the next
    // sends it with what was typed after it.
    ui.type_text("/adv");
    ui.key("enter");
    assert_eq!(message(&mut ui), "/advisor ");
    assert!(!is_busy(&mut ui));
    ui.type_text("opus");
    ui.key("enter");
    ui.wait_until("the advisor", |ui| {
        transcript(ui).len() == 4 && !is_busy(ui)
    });
    assert_eq!(
        transcript(&mut ui)[2..],
        ["me: /advisor opus", "answer: Advisor: Opus"]
    );
    // One typed in full is sent at once, whatever it may take.
    ui.type_text("/advisor");
    ui.key("enter");
    ui.wait_until("the advisor's answer", |ui| {
        transcript(ui).len() == 6 && !is_busy(ui)
    });
    assert_eq!(transcript(&mut ui)[4], "me: /advisor");

    // A click on a row puts it in the message, which keeps the keyboard.
    ui.type_text("/co");
    assert_eq!(command_rows(&mut ui).unwrap().0.len(), 4);
    ui.screenshot("over-a-conversation");
    let compact = place(&mut ui, command_row(1, 4));
    ui.click(compact.0, compact.1);
    assert_eq!(message(&mut ui), "/compact ");
    ui.type_text("x");
    assert_eq!(message(&mut ui), "/compact x");
    ui.key(shortcut('a'));
    ui.key("backspace");

    // More than are in view at once: the one chosen is kept in view, and
    // what is typed after brings the first back.
    let many: Vec<Command> = (1..=14)
        .map(|number| Command {
            name: format!("cmd{number:02}"),
            aliases: Vec::new(),
            note: format!("The command number {number}"),
            hint: String::new(),
        })
        .collect();
    ui.assistant(|assistant, _, cx| {
        assistant.hear(
            vec![Event::Commands(many), Event::TurnEnded { failure: None }],
            cx,
        )
    });
    ui.type_text("/");
    assert_eq!(command_rows(&mut ui).unwrap().0.len(), 14);
    ui.key("up");
    assert_eq!(command_rows(&mut ui).unwrap().1, Some(13));
    ui.screenshot("scrolled");
    let last = place(&mut ui, command_row(COMMAND_ROWS - 1, 14));
    ui.click(last.0, last.1);
    assert_eq!(message(&mut ui), "/cmd14 ");
    ui.key(shortcut('a'));
    ui.key("backspace");
    ui.type_text("/");
    ui.key("up");
    ui.type_text("cmd0");
    assert_eq!(
        command_rows(&mut ui).unwrap(),
        (
            (1..=10).map(|number| format!("/cmd{number:02}")).collect(),
            Some(0)
        )
    );
    ui.screenshot("back-at-the-top");
    let first = place(&mut ui, command_row(0, 10));
    ui.click(first.0, first.1);
    assert_eq!(message(&mut ui), "/cmd01 ");
    ui.key(shortcut('a'));
    ui.key("backspace");

    // Ollama takes no commands: no menu there.
    ui.assistant(|assistant, window, cx| {
        assistant.choose_model(
            Model {
                provider: Provider::Ollama,
                id: "qwen:latest".to_string(),
                name: "qwen".to_string(),
                note: String::new(),
                resolved: String::new(),
                more: false,
                efforts: Vec::new(),
            },
            window,
            cx,
        )
    });
    ui.type_text("/");
    assert_eq!(command_rows(&mut ui), None);
}

/// What is said over the message while the model answers, as drawn.
pub(crate) fn working(ui: &mut Ui) -> Option<String> {
    ui.assistant(|assistant, _, cx| assistant.working_label(cx))
}

fn worked(ui: &mut Ui) -> Option<String> {
    ui.assistant(|assistant, _, _| assistant.worked_label())
}

pub(crate) fn ticking(ui: &mut Ui) -> bool {
    ui.assistant(|assistant, _, _| assistant.is_ticking())
}

/// Moves the executor's clock on, as the seconds of a turn go by.
pub(crate) fn wait(ui: &mut Ui, seconds: u64) {
    ui.cx.advance_clock(Duration::from_secs(seconds));
    ui.draw();
}

/// How long a turn has been under way is said beside "Working…", and
/// how long it took beside Copy once it is over; the clock ticks only
/// while a turn is under way.
pub fn timing() {
    let mut ui = Ui::new("assistant-timing");
    let root = ui.project();
    ui.open_folders(&[&root]);
    ui.toggle_assistant();
    assert_eq!(working(&mut ui), None);
    assert!(!ticking(&mut ui));

    // A turn begins: the time counts from it, a second at a time.
    ui.assistant(|assistant, _, cx| assistant.hear(vec![said("m1/0", "Looking…")], cx));
    ui.draw();
    assert_eq!(working(&mut ui).as_deref(), Some("Working… 0s"));
    assert!(ticking(&mut ui));
    wait(&mut ui, 5);
    assert_eq!(working(&mut ui).as_deref(), Some("Working… 5s"));
    ui.screenshot("working-5s");
    wait(&mut ui, 60);
    assert_eq!(working(&mut ui).as_deref(), Some("Working… 1m 05s"));
    ui.screenshot("working-1m");

    // Words coming do not start it again.
    ui.assistant(|assistant, _, cx| {
        assistant.hear(vec![said("m1/0", "Looking… and found it.")], cx)
    });
    assert_eq!(working(&mut ui).as_deref(), Some("Working… 1m 05s"));

    // The turn ends: the clock stops, and how long it took is said
    // beside Copy.
    ui.assistant(|assistant, _, cx| {
        assistant.hear(
            vec![
                said("m1/0", "Looking… and found it. Done."),
                Event::TurnEnded { failure: None },
            ],
            cx,
        )
    });
    ui.draw();
    assert!(!is_busy(&mut ui));
    assert_eq!(working(&mut ui), None);
    assert!(!ticking(&mut ui));
    assert_eq!(worked(&mut ui).as_deref(), Some("Worked for 1m 05s"));
    // Nothing new in what was said: the time is no part of it.
    assert_eq!(
        transcript(&mut ui),
        vec!["answer: Looking… and found it. Done.".to_string()]
    );
    wait(&mut ui, 10);
    assert_eq!(worked(&mut ui).as_deref(), Some("Worked for 1m 05s"));
    ui.screenshot("worked");

    // Stop ends the clock too.
    ui.assistant(|assistant, _, cx| assistant.hear(vec![said("m2/0", "Again…")], cx));
    wait(&mut ui, 3);
    assert_eq!(working(&mut ui).as_deref(), Some("Working… 3s"));
    ui.assistant(|assistant, _, cx| assistant.stop(cx));
    ui.draw();
    assert_eq!(working(&mut ui), None);
    assert!(!ticking(&mut ui));

    // And so does closing a conversation while it works.
    ui.assistant(|assistant, _, cx| assistant.hear(vec![said("m3/0", "Once more…")], cx));
    assert!(ticking(&mut ui));
    ui.assistant(|assistant, _, cx| assistant.close(0, cx));
    ui.draw();
    assert!(!ticking(&mut ui));
    assert_eq!(working(&mut ui), None);
}

fn spent(uses: &[(&str, u64, u64)]) -> Spent {
    Spent {
        uses: uses
            .iter()
            .map(|&(model, input, output)| Use {
                model: model.to_string(),
                input,
                output,
                cache_read: 0,
                cache_written: 0,
                ..Use::default()
            })
            .collect(),
        millis: 0,
    }
}

/// What the session spent is said beside Copy, under each turn that
/// ended: the latest totals replace the earlier ones for the next turn,
/// the turn before keeps its own, and an agent's are passed over.
pub fn spent_tokens() {
    let mut ui = Ui::new("assistant-spent-tokens");
    let root = ui.project();
    ui.open_folders(&[&root]);
    ui.toggle_assistant();
    let labels = |ui: &mut Ui| ui.assistant(|assistant, _, _| assistant.spent_labels());

    // No Spent heard: nothing.
    ui.assistant(|assistant, _, cx| {
        assistant.user_said("zero");
        assistant.hear(
            vec![said("m0/0", "Plain."), Event::TurnEnded { failure: None }],
            cx,
        )
    });
    ui.draw();
    assert!(labels(&mut ui).is_empty());

    ui.assistant(|assistant, _, cx| {
        assistant.user_said("one");
        assistant.hear(
            vec![
                said("m1/0", "First."),
                Event::Spent(spent(&[("haiku", 6_000, 2_100), ("opus", 40_000, 1_200)])),
                Event::TurnEnded { failure: None },
            ],
            cx,
        )
    });
    ui.draw();
    assert_eq!(labels(&mut ui), vec!["haiku 8.1k · opus 41.2k".to_string()]);
    ui.screenshot("spent-first");

    // The second turn's totals replace the first's under the second turn.
    ui.assistant(|assistant, _, cx| {
        assistant.user_said("two");
        assistant.hear(
            vec![
                said("m2/0", "Second."),
                // A Spent wrapped in an agent's events changes nothing.
                Event::Subagent {
                    tool: "toolu_1".to_string(),
                    event: Box::new(Event::Spent(spent(&[("sonnet", 900_000, 0)]))),
                },
                Event::Spent(spent(&[("haiku", 6_000, 2_100), ("opus", 90_000, 3_000)])),
                Event::TurnEnded { failure: None },
            ],
            cx,
        )
    });
    ui.draw();
    assert_eq!(
        labels(&mut ui),
        vec![
            "haiku 8.1k · opus 41.2k".to_string(),
            "haiku 8.1k · opus 93.0k".to_string()
        ]
    );
    // It is no part of what was said.
    assert_eq!(
        transcript(&mut ui),
        vec![
            "me: zero".to_string(),
            "answer: Plain.".to_string(),
            "me: one".to_string(),
            "answer: First.".to_string(),
            "me: two".to_string(),
            "answer: Second.".to_string()
        ]
    );
    ui.screenshot("spent-second");
}

/// The dot before the name of a tab: green while its model works, grey
/// while it is done, not started or waiting for a tool to be answered.
pub fn working_dot() {
    let mut ui = Ui::new("assistant-working-dot");
    let root = ui.project();
    ui.open_folders(&[&root]);
    ui.toggle_assistant();
    let dots = |ui: &mut Ui| ui.assistant(|assistant, _, _| assistant.working_dots());
    // Not started.
    assert_eq!(dots(&mut ui), [false]);

    // The first conversation works while a second, new one does not.
    ui.assistant(|assistant, _, cx| assistant.hear(vec![said("m1/0", "Looking…")], cx));
    ui.assistant(|assistant, window, cx| assistant.new_chat(window, cx));
    ui.draw();
    assert_eq!(dots(&mut ui), [true, false]);
    ui.screenshot("working");
    ui.assistant(|assistant, window, cx| assistant.show(0, window, cx));
    ui.draw();

    // A tool waits for the user: grey until it is answered.
    let edit = || tool("t1", "Edit", "src/a.rs", "- a\n+ b", true);
    ui.assistant(|assistant, _, cx| {
        assistant.hear(
            vec![
                Event::ToolUsed(edit()),
                Event::Asked {
                    request: "r1".to_string(),
                    tool: edit(),
                    leave: Asks::Once,
                },
            ],
            cx,
        )
    });
    ui.draw();
    assert_eq!(dots(&mut ui), [false, false]);
    ui.screenshot("waiting");
    let allow = card_button(&mut ui, 1, 26.);
    ui.click(allow.0, allow.1);
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.take_answers()),
        [("r1".to_string(), true)]
    );
    assert_eq!(dots(&mut ui), [true, false]);

    // The turn ends: grey again.
    ui.assistant(|assistant, _, cx| {
        assistant.hear(
            vec![
                Event::ToolAnswered {
                    id: "t1".to_string(),
                    text: "done".to_string(),
                    failed: false,
                },
                said("m1/1", "Changed it."),
                Event::TurnEnded { failure: None },
            ],
            cx,
        )
    });
    ui.draw();
    assert_eq!(dots(&mut ui), [false, false]);
    ui.screenshot("finished");
}

/// Where item `index` of the menu of a tab opened at `at` is: it opens
/// downwards from the click, inside its line and padding.
fn tab_menu_item(at: (f32, f32), index: usize) -> (f32, f32) {
    (
        at.0 + 40.,
        at.1 + 1. + 4. + MENU_ROW_HEIGHT * (index as f32 + 0.5),
    )
}

/// A right click on a tab of the assistant opens its menu: Close, Close
/// Others and Close All, each closing as the × does.
pub fn tab_menu() {
    let mut ui = Ui::new("assistant-tab-menu");
    let root = ui.project();
    ui.open_folders(&[&root]);
    ui.toggle_assistant();
    // Three conversations, each with something said in it.
    let fill = |ui: &mut Ui, n: usize| {
        if n > 0 {
            ui.assistant(|assistant, window, cx| assistant.new_chat(window, cx));
        }
        let text = format!("Answer {n}");
        ui.assistant(|assistant, _, cx| {
            assistant.hear(
                vec![
                    said(&format!("m{n}/0"), &text),
                    Event::TurnEnded { failure: None },
                ],
                cx,
            )
        });
        ui.draw();
    };
    for n in 0..3 {
        fill(&mut ui, n);
    }
    let count = |ui: &mut Ui| ui.assistant(|assistant, _, _| assistant.count());
    let menu = |ui: &mut Ui| ui.assistant(|assistant, _, _| assistant.tab_menu());
    assert_eq!(count(&mut ui), 3);
    assert_eq!(menu(&mut ui), None);

    // Opened, and put away by a click elsewhere.
    ui.right_click(FIRST_TAB.0, FIRST_TAB.1);
    assert_eq!(menu(&mut ui), Some(0));
    ui.screenshot("open");
    ui.click(MESSAGE.0, MESSAGE.1);
    assert_eq!(menu(&mut ui), None);
    assert_eq!(count(&mut ui), 3);

    // Close Others keeps the first alone.
    ui.right_click(FIRST_TAB.0, FIRST_TAB.1);
    let (x, y) = tab_menu_item(FIRST_TAB, 1);
    ui.click(x, y);
    assert_eq!(menu(&mut ui), None);
    assert_eq!(count(&mut ui), 1);
    assert!(
        transcript(&mut ui)
            .iter()
            .any(|part| part.contains("Answer 0")),
        "{:?}",
        transcript(&mut ui)
    );

    // Close takes the one clicked, whichever is shown.
    fill(&mut ui, 1);
    assert_eq!(count(&mut ui), 2);
    ui.right_click(FIRST_TAB.0, FIRST_TAB.1);
    let (x, y) = tab_menu_item(FIRST_TAB, 0);
    ui.click(x, y);
    assert_eq!(count(&mut ui), 1);
    assert!(
        transcript(&mut ui)
            .iter()
            .any(|part| part.contains("Answer 1"))
    );

    // Close All leaves a new one behind.
    fill(&mut ui, 2);
    assert_eq!(count(&mut ui), 2);
    ui.right_click(FIRST_TAB.0, FIRST_TAB.1);
    let (x, y) = tab_menu_item(FIRST_TAB, 2);
    ui.click(x, y);
    assert_eq!(count(&mut ui), 1);
    assert_eq!(titles(&mut ui), ["New chat"]);
    assert!(transcript(&mut ui).is_empty());
    ui.screenshot("closed-all");
}

/// Closing a tab of a chat that works asks first, in place: Keep open
/// keeps it, Close closes it; an idle chat closes at once.
pub fn closing_asks() {
    let mut ui = Ui::new("assistant-closing-asks");
    let root = ui.project();
    ui.open_folders(&[&root]);
    ui.toggle_assistant();
    let count = |ui: &mut Ui| ui.assistant(|assistant, _, _| assistant.count());
    let asks = |ui: &mut Ui| ui.assistant(|assistant, _, _| assistant.asks_close());
    let button = |ui: &mut Ui, name: &str| {
        ui.assistant(|assistant, _, _| assistant.closing_button(name))
            .unwrap_or_else(|| panic!("no button {name}"))
    };
    let tab_x = |ui: &mut Ui, index: usize| {
        ui.assistant(|assistant, _, _| assistant.tab_close_button(index))
            .expect("the ×")
    };
    // The first chat works (a turn is under way); the second is done.
    ui.assistant(|assistant, _, cx| assistant.hear(vec![said("m0/0", "Looking…")], cx));
    ui.assistant(|assistant, window, cx| assistant.new_chat(window, cx));
    ui.assistant(|assistant, _, cx| {
        assistant.hear(
            vec![said("m1/0", "Done."), Event::TurnEnded { failure: None }],
            cx,
        )
    });
    ui.assistant(|assistant, window, cx| assistant.show(0, window, cx));
    ui.draw();
    assert_eq!(count(&mut ui), 2);

    // The × of the working chat asks; Keep open keeps it.
    let (x, y) = tab_x(&mut ui, 0);
    ui.click(x, y);
    ui.draw();
    assert!(asks(&mut ui));
    assert_eq!(count(&mut ui), 2);
    assert_eq!(
        ui.assistant(|assistant, _, _| assistant.close_question()),
        Some("Close this chat?".to_string())
    );
    ui.screenshot("asking");
    let (x, y) = button(&mut ui, "keep-open");
    ui.click(x, y);
    assert!(!asks(&mut ui));
    assert_eq!(count(&mut ui), 2);

    // Close closes it.
    let (x, y) = tab_x(&mut ui, 0);
    ui.click(x, y);
    ui.draw();
    let (x, y) = button(&mut ui, "close-chat");
    ui.click(x, y);
    assert!(!asks(&mut ui));
    assert_eq!(count(&mut ui), 1);

    // The one left is idle: its × closes it at once, leaving a new one.
    ui.draw();
    let (x, y) = tab_x(&mut ui, 0);
    ui.click(x, y);
    assert!(!asks(&mut ui));
    assert_eq!(titles(&mut ui), ["New chat"]);

    // Close All asks once for all the working ones.
    ui.assistant(|assistant, _, cx| assistant.hear(vec![said("m2/0", "Working…")], cx));
    ui.assistant(|assistant, window, cx| assistant.new_chat(window, cx));
    ui.draw();
    ui.right_click(FIRST_TAB.0, FIRST_TAB.1);
    let (x, y) = tab_menu_item(FIRST_TAB, 2);
    ui.click(x, y);
    assert!(asks(&mut ui));
    assert_eq!(count(&mut ui), 2);
    ui.draw();
    let (x, y) = button(&mut ui, "close-chat");
    ui.click(x, y);
    assert_eq!(count(&mut ui), 1);
}

/// A block of code and a table wider than an answer move sideways by a
/// sideways movement only, and what is selected there is still what is
/// under the mouse.
pub fn wide_blocks() {
    let mut ui = Ui::new("assistant-wide-blocks");
    let root = ui.project();
    ui.open_folders(&[&root]);
    ui.click_row("README.md");
    ui.toggle_assistant();
    let code = "let wide = \"a very long line of code that goes on and on past the edge of the answer, and further still\";";
    let answer = format!(
        "Here:\n\n```rust\n{code}\n```\n\n| Name | Note |\n|---|---|\n| a | AVeryLongCellWordThatCannotBeBrokenAnywhere_and_goes_on_and_on_and_on_past_the_edge |\n"
    );
    ui.assistant(|assistant, _, cx| assistant.hear(vec![said("m1/0", &answer)], cx));
    ui.draw();
    ui.screenshot("before");
    // The code is the second block, the table the third.
    let x = PANEL_LEFT + 100.;
    let mut moved = Vec::new();
    for y in [139., 208.] {
        ui.mouse_move_free(x, y);
        let before = ui.pixels();
        ui.scroll(x, y, -60., 0.);
        let after = ui.pixels();
        moved.push((before, after));
        ui.screenshot(&format!("scrolled-{y}"));
    }
    for (before, after) in moved {
        if let (Some(before), Some(after)) = (before, after) {
            assert_ne!(before, after, "a wide block did not move sideways");
        }
    }
    // Selecting in the scrolled code takes the text under the mouse: a
    // double click on a word that was out of view before.
    ui.double_click(x + 120., 139.);
    let selected = ui.assistant(|assistant, _, _| assistant.selected_said());
    assert!(
        !selected.is_empty() && code.contains(&selected),
        "{selected:?}"
    );
}
