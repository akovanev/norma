//! A run against a stand-in for Claude Code (a script that does what its
//! `--model` says) and one for Ollama (a server whose model makes a
//! file), in repositories made for each test.

use std::{
    fs,
    process::Command as Process,
    sync::mpsc,
    time::{Duration, Instant},
};

use serde_json::{Value, json};

use super::*;
use crate::{
    agent::{
        AgentEnd,
        http::testing::{chunk, chunked_head, serve},
    },
    git::tests::{do_git, repo},
    orchestration::{Slot, Which},
};

/// The folder the stand-ins leave marks in for the test `name`.
fn shared(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("norma-run-{name}-{}", std::process::id()));
    fs::remove_dir_all(&dir).ok();
    fs::create_dir_all(dir.join("runs")).unwrap();
    dir
}

/// `text` as a word of the shell, whatever is in it.
fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

/// The line Claude Code writes of an answer that says `text`.
fn said_line(id: &str, text: &str) -> String {
    json!({"type": "assistant", "message": {"id": id, "content": [{"type": "text", "text": text}]}})
        .to_string()
}

/// A plan of `tasks` (id, kind, the word its worker goes by, needs), as
/// a planner answers it, with words around it.
fn plan_answer(tasks: &[(&str, &str, &str, &[&str])]) -> String {
    let tasks: Vec<Value> = tasks
        .iter()
        .map(|(id, kind, word, needs)| {
            json!({"id": id, "title": format!("Task {id}"), "task": format!("Do {word}."), "kind": kind, "needs": needs})
        })
        .collect();
    let plan = json!({"summary": "The plan.", "tasks": tasks});
    format!("I looked.\n\n```json\n{plan}\n```")
}

/// The stand-in for Claude Code. Each turn it ends says it spent 1,000
/// tokens read and 200 written on its model. As the planner (`--model planner`) it
/// answers `plan`; as `badplanner` something that is no plan. As
/// `worker` it does what the word in its task says; `fixer` makes a
/// file whatever it is told; as the integrator, `rewriter` writes one
/// line of its own in place of the two that collided, and `checker` runs
/// a command that fails and says the checks passed; `dies` ends at once; `slow` waits a minute,
/// having left its number in the shared folder. Each start is logged
/// there with its model, tools and folder, and the effort it was given
/// (`--effort`), if any, apart.
fn claude(shared: &Path, plan: &str) -> String {
    let shared = shared.to_string_lossy();
    let plan = quoted(&said_line("plan-1", plan));
    let no_plan = quoted(&said_line("plan-1", "I can't plan that."));
    let after = quoted(&said_line("plan-2", "Shall I go on?"));
    // A command that ended with an error, as Claude Code says it.
    let check = quoted(
        &json!({"type": "assistant", "message": {"id": "check-1", "content": [{"type": "tool_use", "id": "toolu_check", "name": "Bash", "input": {"command": "make test"}}]}}).to_string(),
    );
    let check_failed = quoted(
        &json!({"type": "user", "message": {"content": [{"type": "tool_result", "tool_use_id": "toolu_check", "content": "1 test failed", "is_error": true}]}}).to_string(),
    );
    let ask = quoted(
        &json!({"type": "control_request", "request_id": "ask-1", "request": {"subtype": "can_use_tool", "tool_name": "Bash", "input": {"command": "make"}, "tool_use_id": "toolu_1"}}).to_string(),
    );
    format!(
        r#"
model=""; tools="-"; effort=""; prev=""
for a in "$0" "$@"; do
  [ "$prev" = "--model" ] && model="$a"
  [ "$prev" = "--tools" ] && tools="$a"
  [ "$prev" = "--effort" ] && effort="$a"
  [ "$a" = "--strict-mcp-config" ] && tools="$tools, no MCP"
  prev="$a"
done
echo "$model|$tools|$PWD" >> '{shared}/started.log'
[ -n "$effort" ] && echo "$model|$effort" >> '{shared}/efforts.log'
echo $$ > '{shared}/pid-'"$model"
say() {{ printf '%s\n' "{{\"type\":\"assistant\",\"message\":{{\"id\":\"$1\",\"content\":[{{\"type\":\"text\",\"text\":\"$2\"}}]}}}}"; }}
done_turn() {{ echo '{{"type":"result","subtype":"success","is_error":false,"modelUsage":{{"'"$model"'":{{"inputTokens":1000,"outputTokens":200}}}}}}'; }}
edit() {{ echo '{{"type":"control_request","request_id":"'"$1"'","request":{{"subtype":"can_use_tool","tool_name":"Edit","input":{{"file_path":"'"$2"'","old_string":"x","new_string":"y"}},"tool_use_id":"toolu_'"$1"'"}}}}'; }}
wait_for() {{ i=0; while [ ! -f "$1" ] && [ $i -lt 200 ]; do sleep 0.05; i=$((i+1)); done; }}
while IFS= read -r line; do
  case "$line" in
    *'"initialize"'*)
      id=${{line#*\"request_id\":\"}}; id=${{id%%\"*}}
      echo '{{"type":"control_response","response":{{"subtype":"success","request_id":"'"$id"'","response":{{"commands":[],"models":[]}}}}}}' ;;
    *'"behavior":"allow"'*)
      case "$line" in
        *edit-in*) echo y > edited.txt ;;
        *) echo ran > allowed.txt ;;
      esac
      say a2 "Ran it."; done_turn ;;
    *'"behavior":"deny"'*) say d2 "It was not allowed."
      echo '{{"type":"result","subtype":"error_during_execution","is_error":true,"errors":["denied"]}}' ;;
    *'"type":"user"'*)
      case "$model" in
        planner) printf '%s\n' {plan}; done_turn ;;
        badplanner) printf '%s\n' {no_plan}; done_turn ;;
        chatty) printf '%s\n' {plan}; printf '%s\n' {after}; done_turn ;;
        dies) exit 3 ;;
        slow) sleep 60 ;;
        fixer) echo fixed > fixed.txt; say f "Fixed it."; done_turn ;;
        integrator)
          case "$line" in
            *'You are the integrator'*'+by '*) printf 'by one\nby two\n' > README.md
              say i "Put them together. The checks passed."; done_turn ;;
            *) say i "Nothing to put together."; done_turn ;;
          esac ;;
        reviewer)
          case "$line" in
            *'+by one'*'+by two'*) say review "Both changes are present."; done_turn ;;
            *) exit 5 ;;
          esac ;;
        tabler) say review "Looked.\n\n| # | Severity | Location | Finding | Impact |\n|---|---|---|---|---|\n| 1 | high | README.md:1 | First. | Bad. |\n| 2 | low | README.md:2 | Second. | Mild. |\n\nCould not run it."; done_turn ;;
        spoiler) echo half > README.md; echo junk > junk.txt; exit 3 ;;
        rewriter) echo "by one and by two" > README.md; say i "Put them together."; done_turn ;;
        checker) printf '%s\n' {check}; printf '%s\n' {check_failed}
          printf 'by one\nby two\n' > README.md; say i "Put them together. The checks passed."; done_turn ;;
        idler) say i "Looked, and left it."; done_turn ;;
        askedit) edit edit-in "$PWD/edited.txt" ;;
        askbash) printf '%s\n' {ask} ;;
        askout) edit edit-out '{shared}/outside.txt' ;;
        worker)
          case "$line" in
            *"Do TASK-A."*) echo a > a.txt; touch '{shared}/a'; wait_for '{shared}/b'
              [ -f '{shared}/b' ] && touch '{shared}/together'; say a "Made a."; done_turn ;;
            *"Do TASK-B."*) echo b > b.txt; touch '{shared}/b'; wait_for '{shared}/a'; say b "Made b."; done_turn ;;
            *"Do TASK-C."*) [ -f a.txt ] && cat a.txt > c.txt; say c "Made c."; done_turn ;;
            *"Do TASK-ONE."*) echo one > one.txt; say o "Made one."; done_turn ;;
            *"Do TASK-RA."*) echo "by one" > README.md; say r "Said one."; done_turn ;;
            *"Do TASK-RB."*) echo "by two" > README.md; say r "Said two."; done_turn ;;
            *"Do TASK-RC."*) echo "by three" > README.md; say r "Said three."; done_turn ;;
            *"Do TASK-CHECK."*) printf '%s\n' {check}; printf '%s\n' {check_failed}
              echo checked > checked.txt; say k "Made it. The tests pass."; done_turn ;;
            *"Do TASK-LOOK."*) say l "I read it.\n\nREPORT\nFOUND the answer is 42"; done_turn ;;
            *"Do TASK-LOST."*) say l "I have read the file. How can I help you?"; done_turn ;;
            *"Do TASK-USES."*) case "$line" in *"FOUND the answer is 42"*) echo 42 > uses.txt ;; esac
              say u "Used it."; done_turn ;;
            *"Do TASK-ASK."*) printf '%s\n' {ask} ;;
            *"Do TASK-EDIT."*) edit edit-in "$PWD/edited.txt" ;;
            *"Do TASK-OUT."*) edit edit-out '{shared}/outside.txt' ;;
            *) say n "Nothing to do."; done_turn ;;
          esac ;;
      esac ;;
  esac
done
"#
    )
}

/// A stand-in for Ollama whose model makes `local.txt` with its tool,
/// then says so; each answer read 100 tokens and wrote 10.
fn ollama() -> String {
    serve(|asked, stream| {
        let said: Value = serde_json::from_str(&asked.body).unwrap();
        let last = said["messages"].as_array().unwrap().last().unwrap().clone();
        chunked_head(stream);
        // A run's worker is to be refused what does not fit, not given
        // it cut: one that does not say so gets no answer here.
        if said["truncate"] != false || said["shift"] != false {
            chunk(stream, "{\"error\":\"it may be cut\"}\n");
            chunk(stream, "");
            return;
        }
        let line = if last["role"] == "user" {
            json!({"message": {"content": "", "tool_calls": [
                {"function": {"name": "create_file", "arguments": {"path": "local.txt", "content": "local\n"}}}
            ]}, "done": false})
        } else {
            json!({"message": {"content": "Made it."}, "done": false})
        };
        chunk(stream, &format!("{line}\n"));
        chunk(
            stream,
            "{\"message\":{\"content\":\"\"},\"done\":true,\"prompt_eval_count\":100,\"eval_count\":10}\n",
        );
        chunk(stream, "");
    })
}

fn pick(provider: Provider, id: &str) -> Pick {
    Pick {
        provider,
        id: id.to_string(),
        name: id.to_string(),
        effort: None,
    }
}

fn model(provider: Provider, id: &str) -> Model {
    Model {
        provider,
        id: id.to_string(),
        name: id.to_string(),
        note: String::new(),
        resolved: String::new(),
        more: false,
        efforts: Vec::new(),
    }
}

/// The setup the tests run by: the planner plans; simple tasks go to
/// Ollama, then the fixer; looking to the worker alone; medium to the
/// worker, then the fixer; hard to one that dies, then the fixer.
fn settings(runs: PathBuf) -> Settings {
    let mut setup = Setup::default();
    let set = |setup: &mut Setup, work, which, slot| setup.set(work, which, slot);
    let claude = |id| Slot::Model(pick(Provider::Claude, id));
    set(&mut setup, Work::Planner, Which::Default, claude("planner"));
    set(&mut setup, Work::Planner, Which::Fallback, Slot::Nothing);
    set(
        &mut setup,
        Work::Simple,
        Which::Default,
        Slot::Model(pick(Provider::Ollama, "qwen")),
    );
    set(&mut setup, Work::Simple, Which::Fallback, claude("fixer"));
    set(&mut setup, Work::Look, Which::Default, claude("worker"));
    set(&mut setup, Work::Look, Which::Fallback, Slot::Nothing);
    set(&mut setup, Work::Medium, Which::Default, claude("worker"));
    set(&mut setup, Work::Medium, Which::Fallback, claude("fixer"));
    set(&mut setup, Work::Hard, Which::Default, claude("dies"));
    set(&mut setup, Work::Hard, Which::Fallback, claude("fixer"));
    let claude = [
        "planner",
        "badplanner",
        "chatty",
        "worker",
        "fixer",
        "dies",
        "slow",
        "integrator",
        "reviewer",
        "tabler",
        "spoiler",
        "rewriter",
        "checker",
        "idler",
        "askedit",
        "askbash",
        "askout",
    ]
    .map(|id| model(Provider::Claude, id))
    .to_vec();
    Settings {
        setup,
        claude: Known::Models(claude),
        ollama: Known::Models(vec![model(Provider::Ollama, "qwen")]),
        codex: Known::Models(vec![model(Provider::Codex, "luna")]),
        runs,
    }
}

/// The settings of the tests, with `default` and `fallback` as the
/// integrator.
fn integrated_by(runs: PathBuf, default: &str, fallback: Option<&str>) -> Settings {
    let mut settings = settings(runs);
    settings.setup.set(
        Work::Integrator,
        Which::Default,
        Slot::Model(pick(Provider::Claude, default)),
    );
    settings.setup.set(
        Work::Integrator,
        Which::Fallback,
        fallback.map_or(Slot::Nothing, |id| Slot::Model(pick(Provider::Claude, id))),
    );
    settings
}

/// The changes a run said, when it said them.
fn changes(events: &[Event]) -> crate::orchestration::integrate::Changes {
    events
        .iter()
        .find_map(|event| match event {
            Event::Changed(changes) => Some(changes.clone()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no changes in {events:#?}"))
}

/// A run in `folder`, its planner the model `planner`.
fn start(
    folder: &Path,
    shared: &Path,
    plan: &str,
    planner: &str,
    host: Option<String>,
) -> (Session, mpsc::Receiver<()>) {
    start_with(
        folder,
        shared,
        plan,
        planner,
        host,
        settings(shared.join("runs")),
    )
}

/// A run in `folder` by `settings`.
fn start_with(
    folder: &Path,
    shared: &Path,
    plan: &str,
    planner: &str,
    host: Option<String>,
    settings: Settings,
) -> (Session, mpsc::Receiver<()>) {
    let mut options = Options::new(Provider::Orchestrator);
    options.folder = Some(folder.to_path_buf());
    options.model = Some(planner.to_string());
    options.program = Some((
        "/bin/sh".to_string(),
        vec!["-c".to_string(), claude(shared, plan)],
    ));
    options.host = host;
    options.run = Some(settings);
    let (wake, woken) = mpsc::channel();
    let session = Session::start(options, move || {
        wake.send(()).ok();
    });
    (session, woken)
}

/// A stand-in for `codex app-server` that answers each turn with `text`.
fn codex(text: &str) -> (String, Vec<String>) {
    let said = json!({"method": "item/completed", "params": {"threadId": "t-1", "turnId": "u-1",
        "item": {"type": "agentMessage", "id": "m-1", "text": text}}})
    .to_string();
    let script = format!(
        r#"while IFS= read -r line; do case "$line" in
  *'"method":"initialize"'*) echo '{{"id":"norma-initialize","result":{{}}}}' ;;
  *'"method":"thread/start"'*) echo '{{"id":"norma-thread","result":{{"thread":{{"id":"t-1"}},"model":"luna"}}}}' ;;
  *'"method":"turn/start"'*)
    echo '{{"method":"turn/started","params":{{"threadId":"t-1","turn":{{"id":"u-1","status":"inProgress"}}}}}}'
    printf '%s\n' {}
    echo '{{"method":"turn/completed","params":{{"threadId":"t-1","turn":{{"id":"u-1","status":"completed"}}}}}}' ;;
esac; done"#,
        quoted(&said)
    );
    ("/bin/sh".to_string(), vec!["-c".to_string(), script])
}

/// What is heard until `done` says so.
fn wait_for(
    session: &Session,
    woken: &mpsc::Receiver<()>,
    mut done: impl FnMut(&[Event]) -> bool,
) -> Vec<Event> {
    let mut events = Vec::new();
    let start = Instant::now();
    while !done(&events) {
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "waited too long; heard {events:#?}"
        );
        woken.recv_timeout(Duration::from_millis(50)).ok();
        events.extend(session.take_events());
    }
    events
}

fn turn_ended(events: &[Event]) -> bool {
    events
        .iter()
        .any(|event| matches!(event, Event::TurnEnded { .. }))
}

fn failure(events: &[Event]) -> Option<String> {
    events.iter().find_map(|event| match event {
        Event::TurnEnded { failure } => Some(failure.clone()),
        _ => None,
    })?
}

/// What was said last under a block that ends so.
fn said(events: &[Event], ending: &str) -> String {
    events
        .iter()
        .rev()
        .find_map(|event| match event {
            Event::Said { block, text } if block.ends_with(ending) => Some(text.clone()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("nothing said under …{ending} in {events:#?}"))
}

fn ended(events: &[Event]) -> Vec<(String, AgentEnd)> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::AgentEnded { id, how, .. } => Some((id.clone(), *how)),
            _ => None,
        })
        .collect()
}

/// Plans `request`: the proposal made, and all that was heard.
fn planned(session: &Session, woken: &mpsc::Receiver<()>) -> (Proposal, Vec<Event>) {
    session.send("Build it.", &[]);
    let events = wait_for(session, woken, turn_ended);
    assert_eq!(failure(&events), None, "{events:#?}");
    let proposal = events
        .iter()
        .find_map(|event| match event {
            Event::Planned(proposal) => Some(proposal.clone()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no plan in {events:#?}"));
    (proposal, events)
}

fn lines(path: &Path) -> Vec<String> {
    fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .map(str::to_string)
        .collect()
}

/// What git says of `args` in `folder`.
fn git_said(folder: &Path, args: &[&str]) -> String {
    let output = Process::new("git")
        .arg("-C")
        .arg(folder)
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// Waits for what the run left to be cleared away once it is let go.
fn cleared(runs: &Path, repo: &Path) {
    let start = Instant::now();
    loop {
        let left = fs::read_dir(runs).map_or(0, |entries| entries.count());
        let trees = git_said(repo, &["worktree", "list"]).lines().count();
        if left == 0 && trees == 1 {
            return;
        }
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "{left} runs and {trees} trees left"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Whether the process numbered as `file` says is still there.
fn alive(file: &Path) -> bool {
    let pid = fs::read_to_string(file).unwrap().trim().to_string();
    Process::new("kill")
        .args(["-0", &pid])
        .status()
        .unwrap()
        .success()
}

#[test]
fn a_plan_is_made_then_run_side_by_side_in_copies() {
    let Some(repo) = repo("run-side", &[("README.md", "hi\n")]) else {
        return;
    };
    let shared = shared("side");
    let plan = plan_answer(&[
        ("a", "medium", "TASK-A", &[]),
        ("b", "medium", "TASK-B", &[]),
        ("c", "medium", "TASK-C", &["a"]),
        ("look", "look", "TASK-LOOK", &[]),
        ("uses", "medium", "TASK-USES", &["look"]),
    ]);
    let (session, woken) = start(&repo, &shared, &plan, "planner", None);
    let (proposal, events) = planned(&session, &woken);
    assert_eq!(proposal.plan.tasks.len(), 5);
    assert_eq!(
        proposal.routes[0]
            .tries
            .iter()
            .map(|pick| pick.id.as_str())
            .collect::<Vec<_>>(),
        ["worker", "fixer"]
    );
    // The plan is said, and the planner was an agent told the request.
    assert!(said(&events, "plan1").contains("1. **Task a** (medium): worker, then fixer"));
    assert!(events.iter().any(|event| matches!(
        event,
        Event::Subagent { tool, event } if tool == "plan1-planner"
            && matches!(&**event, Event::Told { text } if text.starts_with("Build it."))
    )));
    // It planned in the folder, with only the tools that look.
    assert_eq!(
        lines(&shared.join("started.log")),
        [format!("planner|Read,Bash, no MCP|{}", repo.display())]
    );

    session.run(HashMap::new(), true);
    let events = wait_for(&session, &woken, turn_ended);
    assert_eq!(failure(&events), None, "{events:#?}");
    // A turn of its own, begun by the run.
    assert!(matches!(events[0], Event::Started { .. }));
    let summary = said(&events, "plan1-done");
    assert!(summary.starts_with("**5 of 5 tasks done.**"), "{summary}");
    // A and B ran side by side: each waited for the other to begin.
    assert!(shared.join("together").exists());
    // C was given A's work; the task that used what was looked at was
    // told it; the look changed nothing and made no patch.
    assert!(
        summary.contains("- ● Task c (worker): `c.txt`"),
        "{summary}"
    );
    assert!(
        summary.contains("- ● Task uses (worker): `uses.txt`"),
        "{summary}"
    );
    assert!(summary.contains("- ● Task look (worker)\n"), "{summary}");
    // That a worker ended well is said apart from what Norma checked: a
    // patch that went in as written is verified, a report never is (it
    // used no tool and names no file, which is said), and no command was
    // run on the result.
    let verified = said(&events, "plan1-verified");
    assert!(
        verified.contains(
            "| Task c | ended well | ✓ verified: Its patch went into the result as it was \
             written. It ran no command. |"
        ),
        "{verified}"
    );
    assert!(
        verified.contains(
            "| Task look | ended well | ? not verified: What a report says is not checked. Its \
             worker used no tool, so it may not have looked. It names no file to look for. |"
        ),
        "{verified}"
    );
    assert!(
        verified.contains("No command was run on the result put together"),
        "{verified}"
    );
    let block = |ending: &str| {
        events
            .iter()
            .position(|event| matches!(event, Event::Said { block, .. } if block.ends_with(ending)))
    };
    let changed = events
        .iter()
        .position(|event| matches!(event, Event::Changed(_)));
    assert!(block("plan1-done") < block("plan1-verified"));
    assert!(block("plan1-verified") < changed);
    let made = changes(&events);
    assert_eq!(made.delivered.len(), 4);
    assert!(
        made.delivered
            .iter()
            .all(|task| task.verdict.is_verified() && !task.collided)
    );
    assert_eq!(made.commands, None);
    // The tasks worked in copies, not in the folder, which is as it was;
    // the look with only the tools that look, the rest with all theirs.
    for line in lines(&shared.join("started.log")).iter().skip(1) {
        assert!(
            line.contains(&*shared.join("runs").to_string_lossy()),
            "{line}"
        );
        let looks = line.contains("-t4-1");
        assert_eq!(line.contains("|Read,Bash, no MCP|"), looks, "{line}");
    }
    assert!(!repo.join("a.txt").exists());
    assert_eq!(git_said(&repo, &["status", "--porcelain"]), "");
    // Each task was an agent of its own, done.
    let mut ends = ended(&events);
    ends.sort_by(|one, other| one.0.cmp(&other.0));
    assert_eq!(
        ends,
        [
            "plan1-task1",
            "plan1-task2",
            "plan1-task3",
            "plan1-task4",
            "plan1-task5"
        ]
        .map(|id| (id.to_string(), AgentEnd::Done))
    );

    // The work put together, to be applied: each file the run made, as
    // it was (not there) and as it is now.
    let changes = events
        .iter()
        .find_map(|event| match event {
            Event::Changed(changes) => Some(changes.clone()),
            _ => None,
        })
        .expect("the changes");
    assert_eq!(changes.top, repo);
    assert!(changes.left_out.is_empty());
    assert_eq!(
        changes
            .files
            .iter()
            .map(|change| format!("{} {}", change.letter(), change.path.display()))
            .collect::<Vec<_>>(),
        ["A a.txt", "A b.txt", "A c.txt", "A uses.txt"]
    );
    assert_eq!(changes.files[2].after.as_deref(), Some(&b"a\n"[..]));

    // Let go, the copies are cleared away.
    drop(session);
    cleared(&shared.join("runs"), &repo);
}

#[test]
fn what_touches_only_a_copy_is_answered_by_the_run_and_the_rest_asked() {
    let Some(repo) = repo("run-asks", &[("README.md", "hi\n")]) else {
        return;
    };
    let shared = shared("asks");
    let plan = plan_answer(&[
        ("ask", "medium", "TASK-ASK", &[]),
        ("edit", "medium", "TASK-EDIT", &[]),
        ("out", "medium", "TASK-OUT", &[]),
        ("local", "simple", "TASK-LOCAL", &[]),
    ]);
    let (session, woken) = start(&repo, &shared, &plan, "planner", Some(ollama()));
    planned(&session, &woken);
    session.run(HashMap::new(), true);
    // Bash, and an edit of a file outside the copy, are asked of the user;
    // the edit inside the copy and Ollama's new file are not.
    let mut asked = Vec::new();
    let events = wait_for(&session, &woken, |events| {
        asked = events
            .iter()
            .filter_map(|event| match event {
                Event::Asked { request, tool, .. } => Some((request.clone(), tool.name.clone())),
                _ => None,
            })
            .collect();
        asked.len() == 2
    });
    asked.sort_by(|one, other| one.1.cmp(&other.1));
    assert_eq!(asked[0].1, "Bash");
    assert_eq!(asked[1].1, "Edit");
    assert!(
        asked
            .iter()
            .all(|(key, _)| key.starts_with("orchestrator-ask-"))
    );
    // Ollama's tool is shown in its task's conversation.
    let local = events.iter().find_map(|event| match event {
        Event::Subagent { tool, event } if tool == "plan1-task4" => match &**event {
            Event::ToolUsed(used) => Some(used.name.clone()),
            _ => None,
        },
        _ => None,
    });
    let events = if local.is_none() {
        wait_for(&session, &woken, |events| {
            events.iter().any(|event| {
                matches!(event, Event::Subagent { tool, event } if tool == "plan1-task4"
                    && matches!(&**event, Event::ToolUsed(_)))
            })
        })
    } else {
        events
    };
    drop(events);
    // An answer to something else is nobody's; Bash allowed by Allow
    // all, the edit outside refused, after which its worker fails.
    session.answer("ask-1", true);
    session.allow_by_all(&asked[0].0);
    session.answer(&asked[1].0, false);
    let events = wait_for(&session, &woken, turn_ended);
    let summary = said(&events, "plan1-done");
    assert!(summary.starts_with("**3 of 4 tasks done.**"), "{summary}");
    assert!(
        summary.contains("- ● Task ask (worker): `allowed.txt`"),
        "{summary}"
    );
    assert!(
        summary.contains("- ● Task edit (worker): `edited.txt`"),
        "{summary}"
    );
    assert!(
        summary.contains("- ● Task local (qwen): `local.txt`"),
        "{summary}"
    );
    // Refused, it is not given to its fallback.
    assert!(
        summary.contains("- ✗ Task out (worker): Something it asked for was not allowed."),
        "{summary}"
    );
    assert!(!shared.join("outside.txt").exists());
    drop(session);
    cleared(&shared.join("runs"), &repo);
}

#[test]
fn a_task_that_fails_goes_to_its_fallback_and_what_needs_one_that_fails_is_skipped() {
    let Some(repo) = repo("run-fallback", &[("README.md", "hi\n")]) else {
        return;
    };
    let shared = shared("fallback");
    let plan = plan_answer(&[
        ("nothing", "medium", "TASK-NOTHING", &[]),
        ("hard", "hard", "TASK-HARD", &[]),
        ("gone", "medium", "TASK-GONE", &[]),
        ("lk", "look", "TASK-LOOK", &[]),
        ("after", "medium", "TASK-AFTER", &["lk"]),
    ]);
    let (session, woken) = start(&repo, &shared, &plan, "planner", None);
    planned(&session, &woken);
    // A model chosen that is not offered is passed over at once; the
    // look is chosen to die, and has no fallback.
    session.run(
        HashMap::from([
            ("gone".to_string(), pick(Provider::Claude, "gone")),
            ("lk".to_string(), pick(Provider::Claude, "dies")),
        ]),
        true,
    );
    let events = wait_for(&session, &woken, turn_ended);
    let summary = said(&events, "plan1-done");
    assert!(summary.starts_with("**3 of 5 tasks done.**"), "{summary}");
    // Changed nothing, then done by the fallback, which is told why.
    assert!(
        summary.contains("- ● Task nothing (fixer): `fixed.txt`"),
        "{summary}"
    );
    assert!(events.iter().any(|event| matches!(
        event,
        Event::Subagent { tool, event } if tool == "plan1-task1"
            && matches!(&**event, Event::Told { text }
                if text.starts_with("(It failed on the model before: It changed nothing.)"))
    )));
    // Its worker died, then the fallback did it.
    assert!(
        summary.contains("- ● Task hard (fixer): `fixed.txt`"),
        "{summary}"
    );
    assert!(
        summary.contains("- ● Task gone (fixer): `fixed.txt`"),
        "{summary}"
    );
    assert!(summary.contains("- ✗ Task lk (dies): "), "{summary}");
    assert!(
        summary.contains("- – Task after: not started, as “lk” did not get done."),
        "{summary}"
    );
    // Nobody was asked to start the model that is not there.
    assert!(
        !lines(&shared.join("started.log"))
            .iter()
            .any(|line| line.starts_with("gone|"))
    );
    drop(session);
    cleared(&shared.join("runs"), &repo);
}

#[test]
fn a_look_that_says_no_report_has_failed_and_the_next_model_is_asked() {
    let Some(repo) = repo("run-lost", &[("README.md", "hi\n")]) else {
        return;
    };
    let shared = shared("lost");
    let plan = plan_answer(&[
        ("lk", "look", "TASK-LOOK", &[]),
        ("uses", "medium", "TASK-USES", &["lk"]),
        ("lost", "look", "TASK-LOST", &[]),
        ("after", "medium", "TASK-AFTER", &["lost"]),
    ]);
    // A look goes to a model that ends well having said nothing it
    // found, then to the worker.
    let mut settings = settings(shared.join("runs"));
    let claude = |id| Slot::Model(pick(Provider::Claude, id));
    let setup = &mut settings.setup;
    setup.set(Work::Look, Which::Default, claude("idler"));
    setup.set(Work::Look, Which::Fallback, claude("worker"));
    let (session, woken) = start_with(&repo, &shared, &plan, "planner", None, settings);
    planned(&session, &woken);
    session.run(HashMap::new(), true);
    let events = wait_for(&session, &woken, turn_ended);
    let summary = said(&events, "plan1-done");
    assert!(summary.starts_with("**2 of 4 tasks done.**"), "{summary}");
    // Words with no report are no look: the next model was asked, and
    // told why.
    let why = "It did not say what it found: there was no line REPORT in its answer, or \
               nothing under it.";
    assert!(told_it_failed(&events, "plan1-task1", why), "{events:#?}");
    assert!(summary.contains("- ● Task lk (worker)\n"), "{summary}");
    // The task that needs it is told what is under the line, not what
    // was said while looking, and which models planned, looked and are
    // to do it.
    let told = events
        .iter()
        .find_map(|event| match event {
            Event::Subagent { tool, event } if tool == "plan1-task2" => match &**event {
                Event::Told { text } => Some(text.clone()),
                _ => None,
            },
            _ => None,
        })
        .expect("what the second task was told");
    assert!(
        told.contains(
            "\n(Of the models at work: the plan was made by the model planner (Claude \
             Code); this task is given to the model worker (Claude Code).)\n"
        ),
        "{told}"
    );
    assert!(
        told.contains(
            "\n### Task lk (done by the model worker (Claude Code))\nFOUND the answer is \
             42\n"
        ),
        "{told}"
    );
    assert!(!told.contains("I read it."), "{told}");
    assert!(
        summary.contains("- ● Task uses (worker): `uses.txt`"),
        "{summary}"
    );
    // One that no model reports on has failed, and what needs it is not
    // started.
    assert!(told_it_failed(&events, "plan1-task3", why), "{events:#?}");
    assert!(
        summary.contains(&format!("- ✗ Task lost (worker): {why}")),
        "{summary}"
    );
    assert!(
        summary.contains("- – Task after: not started, as “lost” did not get done."),
        "{summary}"
    );
    drop(session);
    cleared(&shared.join("runs"), &repo);
}

#[test]
fn what_is_under_the_last_line_that_says_report_is_the_report() {
    for (words, report) in [
        ("REPORT\nIt is 42.", Some("It is 42.")),
        (
            "Let me read on.\n\nREPORT\n\nIt is 42.\n",
            Some("It is 42."),
        ),
        ("## Report\r\n- one\r\n- two", Some("- one\r\n- two")),
        ("**REPORT:**\nйé", Some("йé")),
        // The last such line: a model may say what it is about to do.
        (
            "I will write REPORT.\nREPORT\nfirst\nreport\nsecond",
            Some("second"),
        ),
        // Nothing under it, no such line, or the word in a sentence.
        ("I looked.\nREPORT\n  \n", None),
        ("REPORT", None),
        ("How can I help you?", None),
        ("Here is my report: nothing.", None),
        ("REPORT: it is 42", None),
        ("", None),
    ] {
        assert_eq!(report_of(words).as_deref(), report, "{words:?}");
    }
    // Every start of an answer is read.
    let answer = "Читаю…\n\n### REPORT\n\n- `a.rs:1` — é\n";
    for end in 0..=answer.len() {
        if answer.is_char_boundary(end) {
            report_of(&answer[..end]);
        }
    }
}

#[test]
fn stop_and_letting_go_end_the_workers() {
    let Some(repo) = repo("run-stop", &[("README.md", "hi\n")]) else {
        return;
    };
    let shared = shared("stop");
    let plan = plan_answer(&[
        ("slow", "medium", "TASK-SLOW", &[]),
        ("next", "medium", "TASK-NEXT", &["slow"]),
    ]);
    let slow = HashMap::from([("slow".to_string(), pick(Provider::Claude, "slow"))]);
    let pid = shared.join("pid-slow");
    let (session, woken) = start(&repo, &shared, &plan, "planner", None);
    planned(&session, &woken);
    session.run(slow.clone(), true);
    let since = Instant::now();
    while !pid.exists() {
        assert!(since.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(alive(&pid));
    session.stop();
    let events = wait_for(&session, &woken, turn_ended);
    assert_eq!(failure(&events), None);
    assert!(ended(&events).contains(&("plan1-task1".to_string(), AgentEnd::Stopped)));
    let summary = said(&events, "plan1-done");
    assert!(summary.contains("- ■ Task slow: stopped."), "{summary}");
    assert!(summary.contains("- ■ Task next: stopped."), "{summary}");
    let since = Instant::now();
    while alive(&pid) {
        assert!(
            since.elapsed() < Duration::from_secs(5),
            "the worker is still there"
        );
        std::thread::sleep(Duration::from_millis(20));
    }

    // Dropping the session ends a worker at once, whatever its run's
    // thread is doing.
    fs::remove_file(&pid).unwrap();
    session.send("Again.", &[]);
    wait_for(&session, &woken, turn_ended);
    session.run(slow, true);
    let since = Instant::now();
    while !pid.exists() {
        assert!(since.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(20));
    }
    drop(session);
    let since = Instant::now();
    while alive(&pid) {
        assert!(
            since.elapsed() < Duration::from_secs(2),
            "the worker outlived its session"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    cleared(&shared.join("runs"), &repo);

    // Stopped while planning, the planner goes too.
    let (planning, woken) = start(&repo, &shared, &plan, "slow", None);
    fs::remove_file(&pid).ok();
    planning.send("Plan slowly.", &[]);
    let begun = Instant::now();
    while !pid.exists() {
        assert!(begun.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(20));
    }
    planning.stop();
    let events = wait_for(&planning, &woken, turn_ended);
    assert_eq!(failure(&events), None);
    assert!(ended(&events).contains(&("plan1-planner".to_string(), AgentEnd::Stopped)));
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, Event::Planned(_)))
    );
}

/// Whether the agent `id` was said to be at work with `next` as the
/// model its work goes to if it fails.
fn next_said(events: &[Event], id: &str, next: Option<&str>) -> bool {
    events.iter().any(|event| {
        matches!(event, Event::AgentNext { id: said, next: model }
            if said == id && model.as_deref() == next)
    })
}

/// Whether the agent `id` was told, on its next model, that it failed
/// before with `why`.
fn told_it_failed(events: &[Event], id: &str, why: &str) -> bool {
    let start = format!("(It failed on the model before: {why})");
    events.iter().any(|event| {
        matches!(event, Event::Subagent { tool, event } if tool == id
            && matches!(&**event, Event::Told { text } if text.starts_with(&start)))
    })
}

#[test]
fn one_task_is_stopped_alone_or_given_to_its_next_model() {
    let Some(repo) = repo("run-one", &[("README.md", "hi\n")]) else {
        return;
    };
    let shared = shared("one");
    let plan = plan_answer(&[
        ("slow", "medium", "TASK-SLOW", &[]),
        ("one", "medium", "TASK-ONE", &[]),
        ("next", "medium", "TASK-NEXT", &["slow"]),
    ]);
    let slow = HashMap::from([("slow".to_string(), pick(Provider::Claude, "slow"))]);
    let pid = shared.join("pid-slow");
    let (session, woken) = start(&repo, &shared, &plan, "planner", None);
    planned(&session, &woken);

    // Stopped alone: the rest goes on, and what needs it is skipped.
    session.run(slow.clone(), true);
    let mut events = wait_for(&session, &woken, |events| {
        next_said(events, "plan1-task1", Some("fixer")) && pid.exists()
    });
    // An agent nobody knows is nobody's to stop.
    session.stop_agent("plan1-task9");
    session.give_to_next("plan9-task1");
    session.stop_agent("plan1-task1");
    events.extend(wait_for(&session, &woken, turn_ended));
    assert_eq!(failure(&events), None);
    assert!(ended(&events).contains(&("plan1-task1".to_string(), AgentEnd::Stopped)));
    assert!(ended(&events).contains(&("plan1-task2".to_string(), AgentEnd::Done)));
    let summary = said(&events, "plan1-done");
    assert!(summary.starts_with("**1 of 3 tasks done.**"), "{summary}");
    assert!(summary.contains("- ■ Task slow: stopped."), "{summary}");
    assert!(
        summary.contains("- ● Task one (worker): `one.txt`"),
        "{summary}"
    );
    assert!(
        summary.contains("- – Task next: not started, as “slow” did not get done."),
        "{summary}"
    );
    assert_eq!(changes(&events).files.len(), 1);
    let since = Instant::now();
    while alive(&pid) {
        assert!(
            since.elapsed() < Duration::from_secs(5),
            "the worker is still there"
        );
        std::thread::sleep(Duration::from_millis(20));
    }

    // Given to its next model: the fixer does it, told why, and what
    // needs it goes ahead.
    fs::remove_file(&pid).unwrap();
    session.send("Again.", &[]);
    wait_for(&session, &woken, turn_ended);
    session.run(slow, true);
    let mut events = wait_for(&session, &woken, |events| {
        next_said(events, "plan2-task1", Some("fixer")) && pid.exists()
    });
    session.give_to_next("plan2-task1");
    events.extend(wait_for(&session, &woken, turn_ended));
    assert_eq!(failure(&events), None);
    assert!(told_it_failed(
        &events,
        "plan2-task1",
        "The user took it from this model."
    ));
    // On its last model there is none to give it to.
    assert!(next_said(&events, "plan2-task1", None));
    let summary = said(&events, "plan2-done");
    assert!(
        summary.contains("- ● Task slow (fixer): `fixed.txt`"),
        "{summary}"
    );
    // (It finds the fixer's file made already, and makes nothing.)
    assert!(summary.contains("- ✗ Task next (fixer): "), "{summary}");
    let since = Instant::now();
    while alive(&pid) {
        assert!(
            since.elapsed() < Duration::from_secs(5),
            "the worker is still there"
        );
        std::thread::sleep(Duration::from_millis(20));
    }

    // With no model left, giving it on does nothing; it can be stopped.
    fs::remove_file(&pid).unwrap();
    drop(session);
    let look = plan_answer(&[("lk", "look", "TASK-LOOK", &[])]);
    let (session, woken) = start(&repo, &shared, &look, "planner", None);
    planned(&session, &woken);
    session.run(
        HashMap::from([("lk".to_string(), pick(Provider::Claude, "slow"))]),
        true,
    );
    let mut events = wait_for(&session, &woken, |events| {
        next_said(events, "plan1-task1", None) && pid.exists()
    });
    session.give_to_next("plan1-task1");
    std::thread::sleep(Duration::from_millis(300));
    events.extend(session.take_events());
    assert!(ended(&events).is_empty() && alive(&pid), "{events:#?}");
    session.stop_agent("plan1-task1");
    events.extend(wait_for(&session, &woken, turn_ended));
    assert!(ended(&events).contains(&("plan1-task1".to_string(), AgentEnd::Stopped)));
    drop(session);
    cleared(&shared.join("runs"), &repo);
}

#[test]
fn a_model_of_ollamas_that_takes_too_long_has_failed() {
    let Some(repo) = repo("run-late", &[("README.md", "hi\n")]) else {
        return;
    };
    let shared = shared("late");
    // An Ollama whose model never answers; it leaves a mark once it is
    // hung up on.
    let hung_up = shared.join("hung-up");
    let mark = hung_up.clone();
    let host = serve(move |_, stream| {
        use std::io::Read;
        chunked_head(stream);
        stream
            .set_read_timeout(Some(Duration::from_secs(20)))
            .unwrap();
        if matches!(stream.read(&mut [0; 16]), Ok(0)) {
            fs::write(&mark, "").unwrap();
        }
    });
    let plan = plan_answer(&[
        ("s", "simple", "TASK-S", &[]),
        ("one", "medium", "TASK-ONE", &[]),
    ]);
    let mut settings = settings(shared.join("runs"));
    settings.setup.set_ollama_seconds(1);
    let (session, woken) = start_with(&repo, &shared, &plan, "planner", Some(host), settings);
    planned(&session, &woken);
    let began = Instant::now();
    session.run(HashMap::new(), true);
    let events = wait_for(&session, &woken, turn_ended);
    assert!(began.elapsed() >= Duration::from_secs(1));
    assert!(next_said(&events, "plan1-task1", Some("fixer")));
    assert!(
        told_it_failed(
            &events,
            "plan1-task1",
            "It took more than 1s, the most a model of Ollama's is given."
        ),
        "{events:#?}"
    );
    let summary = said(&events, "plan1-done");
    assert!(summary.starts_with("**2 of 2 tasks done.**"), "{summary}");
    assert!(
        summary.contains("- ● Task s (fixer): `fixed.txt`"),
        "{summary}"
    );
    // Claude Code's are given all the time they take.
    assert!(summary.contains("- ● Task one (worker)"), "{summary}");
    // The model taken off was hung up on, not left to go on.
    let since = Instant::now();
    while !hung_up.exists() {
        assert!(
            since.elapsed() < Duration::from_secs(5),
            "the model is still asked"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(
        out_of_time(Duration::from_secs(20 * 60)),
        "It took more than 20 minutes, the most a model of Ollama's is given."
    );
    drop(session);
    cleared(&shared.join("runs"), &repo);
}

#[test]
fn a_planner_that_makes_no_plan_is_followed_by_its_fallback_or_said_to() {
    let Some(repo) = repo("run-planner", &[("README.md", "hi\n")]) else {
        return;
    };
    let shared = shared("planner");
    let plan = plan_answer(&[("a", "medium", "TASK-A", &[])]);
    // Chosen for the conversation, the bad planner is asked first; the
    // fallback of planning after it.
    let mut with_fallback = settings(shared.join("runs"));
    with_fallback.setup.set(
        Work::Planner,
        Which::Fallback,
        Slot::Model(pick(Provider::Claude, "planner")),
    );
    let (session, woken) = start_with(&repo, &shared, &plan, "badplanner", None, with_fallback);
    let (proposal, events) = planned(&session, &woken);
    assert_eq!(proposal.plan.tasks[0].id, "a");
    assert!(events.iter().any(|event| matches!(
        event,
        Event::Subagent { event, .. } if matches!(&**event, Event::Told { text }
            if text.starts_with("(It failed: The planner's answer has no plan in it."))
    )));
    // Words after the plan leave it the plan.
    let (chatty, woken_chatty) = start(&repo, &shared, &plan, "chatty", None);
    let (proposal, _) = planned(&chatty, &woken_chatty);
    assert_eq!(proposal.plan.tasks[0].id, "a");
    // With no fallback, the turn fails and says why.
    let (lonely, woken) = start(&repo, &shared, &plan, "badplanner", None);
    lonely.send("Build it.", &[]);
    let events = wait_for(&lonely, &woken, turn_ended);
    assert_eq!(
        failure(&events).as_deref(),
        Some("No plan was made: The planner's answer has no plan in it.")
    );
    assert!(ended(&events).contains(&("plan1-planner".to_string(), AgentEnd::Failed)));
}

#[test]
fn a_run_needs_a_repository_and_its_plan_waits_till_it_has_one() {
    let shared = shared("no-repo");
    let folder = shared.join("plain");
    fs::create_dir_all(&folder).unwrap();
    let plan = plan_answer(&[("a", "medium", "TASK-ONE", &[])]);
    let (session, woken) = start(&folder, &shared, &plan, "planner", None);
    planned(&session, &woken);
    session.run(HashMap::new(), true);
    let events = wait_for(&session, &woken, turn_ended);
    let why = failure(&events).unwrap_or_default();
    // Unless the temp folder is itself in a repository.
    if why.is_empty() {
        return;
    }
    assert_eq!(
        why,
        "A run needs the folder to be in a git repository; it is in none."
    );
    // The plan waits: made a repository, it runs.
    do_git(&folder, &["init", "--quiet"]);
    fs::write(folder.join("README.md"), "hi\n").unwrap();
    crate::git::tests::commit_all(&folder, "first");
    session.run(HashMap::new(), true);
    let events = wait_for(&session, &woken, turn_ended);
    assert_eq!(failure(&events), None, "{events:#?}");
    assert!(said(&events, "plan1-done").contains("- ● Task a (worker): `one.txt`"));
    drop(session);
    cleared(&shared.join("runs"), &folder);
}

#[test]
fn the_run_answers_only_what_touches_its_copy() {
    let shared = shared("answers");
    let copy = shared.join("copy");
    fs::create_dir_all(copy.join("src")).unwrap();
    fs::write(copy.join("src/a.rs"), "a").unwrap();
    let copy = copy.canonicalize().unwrap();
    let tool = |name: &str, input: Value| crate::agent::tool("t", name, &input);
    let path = |inside: &str| copy.join(inside).to_string_lossy().into_owned();
    let claude = |tool: &Tool| answers_itself(Provider::Claude, tool, Asks::Once, &copy);
    // Claude Code's file tools, inside: a file there, a new one, one in a
    // new folder.
    assert!(claude(&tool(
        "Edit",
        json!({"file_path": path("src/a.rs"), "old_string": "a", "new_string": "b"})
    )));
    assert!(claude(&tool(
        "Write",
        json!({"file_path": path("src/new.rs"), "content": "x"})
    )));
    assert!(claude(&tool(
        "Write",
        json!({"file_path": path("new/deep/b.rs"), "content": "x"})
    )));
    assert!(claude(&tool(
        "Read",
        json!({"file_path": path("src/a.rs")})
    )));
    // Not outside, nor up through `..`, nor a path not written in full.
    assert!(!claude(&tool(
        "Edit",
        json!({"file_path": shared.join("x.rs").to_string_lossy(), "old_string": "a", "new_string": "b"})
    )));
    assert!(!claude(&tool(
        "Write",
        json!({"file_path": format!("{}/../x.rs", copy.display()), "content": "x"})
    )));
    assert!(!claude(&tool(
        "Write",
        json!({"file_path": "src/a.rs", "content": "x"})
    )));
    // Nor what may hold secrets, nor anything but a file tool.
    assert!(!claude(&tool(
        "Write",
        json!({"file_path": path(".env"), "content": "KEY=1"})
    )));
    assert!(!claude(&tool("Bash", json!({"command": "ls"}))));
    assert!(!claude(&tool(
        "WebFetch",
        json!({"url": "https://example.com"})
    )));
    // What decides is the path, whatever else the edit takes.
    assert!(claude(&tool(
        "Edit",
        json!({"file_path": path("src/a.rs"), "old_string": "a", "new_string": "b", "replace_all": true})
    )));
    // Nor through a link that leads out, or that leads nowhere.
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&shared, copy.join("up")).unwrap();
        std::os::unix::fs::symlink(shared.join("nothing"), copy.join("dangling")).unwrap();
        assert!(!claude(&tool(
            "Write",
            json!({"file_path": path("up/x.rs"), "content": "x"})
        )));
        assert!(!claude(&tool(
            "Write",
            json!({"file_path": path("dangling"), "content": "x"})
        )));
    }
    // Nothing through `.git`, which names the repository git works in.
    let git = tool(
        "Write",
        json!({"file_path": path(".git"), "content": "gitdir: /elsewhere"}),
    );
    assert!(!claude(&git));
    assert!(!answers_itself(Provider::Ollama, &git, Asks::Once, &copy));
    assert!(!claude(&tool(
        "Edit",
        json!({"file_path": path("sub/.git/config"), "old_string": "a", "new_string": "b"})
    )));
    // Nor NotebookEdit, whose path is not a file_path.
    assert!(!claude(&tool(
        "NotebookEdit",
        json!({"notebook_path": path("a.ipynb"), "new_source": "x"})
    )));
    // Ollama's tools reach nothing else: all but secrets.
    let read = tool("Read", json!({"path": path("src/a.rs")}));
    assert!(answers_itself(Provider::Ollama, &read, Asks::Folder, &copy));
    assert!(answers_itself(Provider::Ollama, &read, Asks::Once, &copy));
    assert!(!answers_itself(
        Provider::Ollama,
        &read,
        Asks::Secret,
        &copy
    ));
}

/// Two tasks that change the one line of README.md, each its own way.
fn colliding() -> String {
    plan_answer(&[
        ("ra", "medium", "TASK-RA", &[]),
        ("rb", "medium", "TASK-RB", &[]),
    ])
}

#[test]
fn what_collides_is_put_together_by_the_integrator() {
    let Some(repo) = repo("run-integrator", &[("README.md", "hi\n")]) else {
        return;
    };
    let shared = shared("integrator");
    let settings = integrated_by(shared.join("runs"), "integrator", None);
    let (session, woken) = start_with(&repo, &shared, &colliding(), "planner", None, settings);
    planned(&session, &woken);
    session.run(HashMap::new(), true);
    let events = wait_for(&session, &woken, turn_ended);
    assert_eq!(failure(&events), None, "{events:#?}");
    // It was told what collided: the task, and its patch.
    let told = events
        .iter()
        .find_map(|event| match event {
            Event::Subagent { tool, event } if tool == "plan1-integrator" => match &**event {
                Event::Told { text } => Some(text.clone()),
                _ => None,
            },
            _ => None,
        })
        .expect("the integrator was told");
    assert!(told.contains("could not be put in with the rest"), "{told}");
    assert!(told.contains("```diff"), "{told}");
    assert!(told.contains("+by "), "{told}");
    assert!(ended(&events).contains(&("plan1-integrator".to_string(), AgentEnd::Done)));
    // Norma looked for each task's own lines in the result: both are
    // there, the one that collided too, so both are verified. The
    // integrator's own words come after, as its words; it ran nothing.
    let note = said(&events, "plan1-integrated");
    assert!(
        note.starts_with(
            "**The integrator (integrator) ended. What Norma found of the work in the \
             result:**\n\n- ✓ “Task r"
        ),
        "{note}"
    );
    assert!(
        note.contains("verified. The 2 lines it added or took out are so in the result."),
        "{note}"
    );
    assert!(
        note.contains("The integrator ran no command on the result"),
        "{note}"
    );
    assert!(
        note.ends_with("The integrator said:\n\nPut them together. The checks passed."),
        "{note}"
    );
    let verified = said(&events, "plan1-verified");
    assert_eq!(verified.matches("| ended well | ✓ verified: ").count(), 2);
    // The changes have both, and nothing is left out.
    let changes = changes(&events);
    assert!(changes.left_out.is_empty());
    assert_eq!(changes.delivered.len(), 2);
    assert_eq!(
        changes
            .delivered
            .iter()
            .filter(|task| task.collided)
            .count(),
        1
    );
    assert!(
        changes
            .delivered
            .iter()
            .all(|task| task.verdict.is_verified())
    );
    assert_eq!(changes.commands, Some(Vec::new()));
    assert_eq!(changes.files.len(), 1);
    assert_eq!(
        changes.files[0].after.as_deref(),
        Some(&b"by one\nby two\n"[..])
    );
    drop(session);
    cleared(&shared.join("runs"), &repo);
}

#[test]
fn review_checks_the_integrated_patch_before_offering_apply() {
    let Some(repo) = repo("run-review", &[("README.md", "hi\n")]) else {
        return;
    };
    let shared = shared("review");
    let mut setup = integrated_by(shared.join("runs"), "integrator", None);
    setup.setup.set(
        Work::Review,
        Which::Default,
        Slot::Model(pick(Provider::Claude, "dies")),
    );
    setup.setup.set(
        Work::Review,
        Which::Fallback,
        Slot::Model(pick(Provider::Claude, "reviewer")),
    );

    let (session, woken) = start_with(&repo, &shared, &colliding(), "planner", None, setup);
    planned(&session, &woken);
    session.run(HashMap::new(), true);
    let events = wait_for(&session, &woken, turn_ended);

    let findings = events.iter().position(|event| matches!(
        event, Event::Said { block, text }
            if block == "plan1-review-findings" && text.contains("Both changes are present.")
    )).expect("findings from the fallback reviewer");
    let block = said(&events, "plan1-review-findings");
    assert!(
        block.starts_with("**Review**\n\n| # | Severity |"),
        "{block}"
    );
    let note =
        "| — | — | — | The reviewer did not answer in the table format; its report follows. | — |";
    assert!(
        block.contains(&format!("{note}\n\nBoth changes are present.")),
        "{block}"
    );
    assert_eq!(changes(&events).findings, 1);
    let offer = events
        .iter()
        .position(|event| matches!(event, Event::Changed(_)))
        .unwrap();
    assert!(findings < offer, "{events:#?}");
    assert_eq!(
        changes(&events).files[0].after.as_deref(),
        Some(&b"by one\nby two\n"[..])
    );
    assert_eq!(
        std::fs::read_to_string(repo.join("README.md")).unwrap(),
        "hi\n"
    );
}

#[test]
fn a_review_in_a_table_is_counted() {
    let Some(repo) = repo("run-review-table", &[("README.md", "hi\n")]) else {
        return;
    };
    let shared = shared("review-table");
    let mut setup = integrated_by(shared.join("runs"), "integrator", None);
    setup.setup.set(
        Work::Review,
        Which::Default,
        Slot::Model(pick(Provider::Claude, "tabler")),
    );
    let (session, woken) = start_with(&repo, &shared, &colliding(), "planner", None, setup);
    planned(&session, &woken);
    session.run(HashMap::new(), true);
    let events = wait_for(&session, &woken, turn_ended);
    let block = said(&events, "plan1-review-findings");
    assert!(block.starts_with("**Review**\n\n"), "{block}");
    assert!(block.contains(crate::review::TABLE_HEADER), "{block}");
    assert!(
        !block.contains("did not answer in the table format"),
        "{block}"
    );
    assert!(block.contains("Could not run it."), "{block}");
    assert_eq!(changes(&events).findings, 2);
    drop(session);
    cleared(&shared.join("runs"), &repo);
}

/// A run whose Review place has a model, run with `review` as given:
/// everything it said.
fn run_with_a_reviewer(name: &str, review: bool) -> Vec<Event> {
    let Some(repo) = repo(&format!("run-{name}"), &[("README.md", "hi\n")]) else {
        return Vec::new();
    };
    let shared = shared(name);
    let mut setup = integrated_by(shared.join("runs"), "integrator", None);
    setup.setup.set(
        Work::Review,
        Which::Default,
        Slot::Model(pick(Provider::Claude, "tabler")),
    );
    let (session, woken) = start_with(&repo, &shared, &colliding(), "planner", None, setup);
    planned(&session, &woken);
    session.run(HashMap::new(), review);
    let events = wait_for(&session, &woken, turn_ended);
    drop(session);
    cleared(&shared.join("runs"), &repo);
    events
}

fn hired_reviewer(events: &[Event]) -> bool {
    events
        .iter()
        .any(|event| matches!(event, Event::AgentStarted { id, .. } if id == "plan1-review"))
}

#[test]
fn a_run_without_review_hires_no_reviewer_and_says_no_findings() {
    let events = run_with_a_reviewer("no-review", false);
    if events.is_empty() {
        return;
    }
    assert_eq!(failure(&events), None, "{events:#?}");
    assert!(!hired_reviewer(&events), "{events:#?}");
    assert!(
        !events.iter().any(
            |event| matches!(event, Event::Said { block, .. } if block.ends_with("-review-findings"))
        ),
        "{events:#?}"
    );
    assert_eq!(changes(&events).findings, 0);
    // The spent table is still said, last before the turn ends, with no
    // row of a reviewer.
    let spent = spent_said(&events);
    assert!(spent.starts_with("**Spent**"), "{spent}");
    assert!(!spent.contains("plan1-review"), "{spent}");
    let changed = events
        .iter()
        .position(|event| matches!(event, Event::Changed(_)))
        .expect("the changes");
    assert!(
        matches!(&events[changed + 1], Event::Said { block, .. } if block.starts_with("spent-"))
    );
}

#[test]
fn a_run_with_review_has_the_reviewer_in_what_was_spent() {
    let events = run_with_a_reviewer("with-review", true);
    if events.is_empty() {
        return;
    }
    assert_eq!(failure(&events), None, "{events:#?}");
    assert!(hired_reviewer(&events), "{events:#?}");
    let block = said(&events, "plan1-review-findings");
    assert!(block.starts_with("**Review**\n\n"), "{block}");
    assert_eq!(changes(&events).findings, 2);
    let spent = spent_said(&events);
    assert!(spent.starts_with("**Spent**"), "{spent}");
    let rows = untimed(&spent);
    assert!(
        rows.last()
            .is_some_and(|row| row.starts_with("| plan1-review")),
        "{rows:#?}"
    );
}

#[test]
fn a_run_with_review_says_when_no_model_is_set() {
    let Some(repo) = repo("run-review-none", &[("README.md", "hi\n")]) else {
        return;
    };
    let shared = shared("review-none");
    let setup = integrated_by(shared.join("runs"), "integrator", None);
    let (session, woken) = start_with(&repo, &shared, &colliding(), "planner", None, setup);
    planned(&session, &woken);
    session.run(HashMap::new(), true);
    let events = wait_for(&session, &woken, turn_ended);
    let block = said(&events, "plan1-review-findings");
    assert!(block.contains("No model is set for Review"), "{block}");
    assert_eq!(
        events
            .iter()
            .filter(|event| matches!(event, Event::Said { block, .. } if block == "plan1-review-findings"))
            .count(),
        1
    );
    assert_eq!(changes(&events).findings, 0);
    drop(session);
    cleared(&shared.join("runs"), &repo);
}

#[test]
fn an_integrator_that_fails_is_undone_then_followed_or_what_collided_left_out() {
    let Some(repo) = repo("run-integrator-fails", &[("README.md", "hi\n")]) else {
        return;
    };
    let shared = shared("integrator-fails");
    // It spoils the copy and dies: what it did is undone before its
    // fallback begins.
    let settings = integrated_by(shared.join("runs"), "spoiler", Some("integrator"));
    let (session, woken) = start_with(&repo, &shared, &colliding(), "planner", None, settings);
    planned(&session, &woken);
    session.run(HashMap::new(), true);
    let events = wait_for(&session, &woken, turn_ended);
    let changes_made = changes(&events);
    assert!(changes_made.left_out.is_empty());
    assert_eq!(
        changes_made
            .files
            .iter()
            .map(|change| change.path.to_string_lossy().into_owned())
            .collect::<Vec<_>>(),
        ["README.md"]
    );
    assert_eq!(
        changes_made.files[0].after.as_deref(),
        Some(&b"by one\nby two\n"[..])
    );
    drop(session);
    cleared(&shared.join("runs"), &repo);

    // With nobody after it, what collided is left out, and the rest is
    // offered as it was put together.
    let settings = integrated_by(shared.join("runs"), "spoiler", None);
    let (session, woken) = start_with(&repo, &shared, &colliding(), "planner", None, settings);
    planned(&session, &woken);
    session.run(HashMap::new(), true);
    let events = wait_for(&session, &woken, turn_ended);
    assert!(ended(&events).contains(&("plan1-integrator".to_string(), AgentEnd::Failed)));
    assert!(
        said(&events, "plan1-integrated")
            .starts_with("The integrator could not put together what collided: ")
    );
    let left = changes(&events);
    assert_eq!(left.left_out.len(), 1);
    assert!(left.delivered.iter().all(|task| !task.collided));
    assert_eq!(left.commands, None);
    // The task left out is not verified; the one that went in is.
    let verified = said(&events, "plan1-verified");
    assert_eq!(verified.matches("| ended well | ✓ verified: ").count(), 1);
    assert!(
        verified.contains("| ended well | ✗ failed: It collided with the rest and is left out"),
        "{verified}"
    );
    assert_eq!(left.files.len(), 1, "the spoiler's junk is gone");
    let after = left.files[0].after.as_deref().unwrap();
    assert!(after == b"by one\n" || after == b"by two\n", "{after:?}");
    drop(session);
    cleared(&shared.join("runs"), &repo);
}

#[test]
fn stop_ends_the_integrator_and_offers_what_was_put_together() {
    let Some(repo) = repo("run-integrator-stop", &[("README.md", "hi\n")]) else {
        return;
    };
    let shared = shared("integrator-stop");
    let settings = integrated_by(shared.join("runs"), "slow", None);
    let (session, woken) = start_with(&repo, &shared, &colliding(), "planner", None, settings);
    planned(&session, &woken);
    session.run(HashMap::new(), true);
    let pid = shared.join("pid-slow");
    let since = Instant::now();
    while !pid.exists() {
        assert!(since.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(20));
    }
    session.stop();
    let events = wait_for(&session, &woken, turn_ended);
    assert!(ended(&events).contains(&("plan1-integrator".to_string(), AgentEnd::Stopped)));
    assert_eq!(changes(&events).left_out.len(), 1);
    let since = Instant::now();
    while alive(&pid) {
        assert!(
            since.elapsed() < Duration::from_secs(5),
            "the integrator is still there"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    drop(session);
    cleared(&shared.join("runs"), &repo);
}

/// What was asked of the user in `events`: the key and the tool.
fn asked_of_user(events: &[Event]) -> Vec<(String, String)> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::Asked { request, tool, .. } => Some((request.clone(), tool.name.clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn the_integrator_is_answered_only_in_the_whole_copy_and_a_refusal_has_no_fallback() {
    let Some(repo) = repo("run-integrator-asks", &[("README.md", "hi\n")]) else {
        return;
    };
    let shared = shared("integrator-asks");

    // An edit inside the copy of the whole is answered by the run. It
    // ended well having made a file of its own, and brought in nothing
    // of what collided: that is not work put together. It is undone,
    // and the task stays left out.
    let settings = integrated_by(shared.join("runs"), "askedit", None);
    let (session, woken) = start_with(&repo, &shared, &colliding(), "planner", None, settings);
    planned(&session, &woken);
    session.run(HashMap::new(), true);
    let events = wait_for(&session, &woken, turn_ended);
    assert!(asked_of_user(&events).is_empty(), "{events:#?}");
    assert!(ended(&events).contains(&("plan1-integrator".to_string(), AgentEnd::Failed)));
    let note = said(&events, "plan1-integrated");
    assert!(
        note.contains("It brought in none of the work that collided."),
        "{note}"
    );
    let made = changes(&events);
    assert_eq!(made.left_out.len(), 1);
    assert!(made.delivered.iter().all(|task| !task.collided));
    assert!(
        !made
            .files
            .iter()
            .any(|change| change.path == Path::new("edited.txt")),
        "what it did was kept"
    );
    drop(session);
    cleared(&shared.join("runs"), &repo);

    // Bash, and an edit outside the copy, are asked of the user; refused,
    // the integrator is not followed by its fallback.
    for (model, tool) in [("askbash", "Bash"), ("askout", "Edit")] {
        std::fs::remove_file(shared.join("started.log")).ok();
        let settings = integrated_by(shared.join("runs"), model, Some("integrator"));
        let (session, woken) = start_with(&repo, &shared, &colliding(), "planner", None, settings);
        planned(&session, &woken);
        session.run(HashMap::new(), true);
        let events = wait_for(&session, &woken, |events| !asked_of_user(events).is_empty());
        let asked = asked_of_user(&events);
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].1, tool);
        assert!(asked[0].0.starts_with("orchestrator-ask-"));
        session.answer(&asked[0].0, false);
        let events = wait_for(&session, &woken, turn_ended);
        assert!(ended(&events).contains(&("plan1-integrator".to_string(), AgentEnd::Failed)));
        assert_eq!(changes(&events).left_out.len(), 1);
        assert!(
            !lines(&shared.join("started.log"))
                .iter()
                .any(|line| line.starts_with("integrator|")),
            "the fallback was asked after a refusal"
        );
        assert!(!shared.join("outside.txt").exists());
        drop(session);
        cleared(&shared.join("runs"), &repo);
    }
}

#[test]
fn an_integrator_that_changes_nothing_or_none_at_all_leaves_what_collided_out() {
    let Some(repo) = repo("run-integrator-idle", &[("README.md", "hi\n")]) else {
        return;
    };
    let shared = shared("integrator-idle");
    let settings = integrated_by(shared.join("runs"), "idler", None);
    let (session, woken) = start_with(&repo, &shared, &colliding(), "planner", None, settings);
    planned(&session, &woken);
    session.run(HashMap::new(), true);
    let events = wait_for(&session, &woken, turn_ended);
    assert!(ended(&events).contains(&("plan1-integrator".to_string(), AgentEnd::Failed)));
    let note = said(&events, "plan1-integrated");
    assert!(note.contains("It changed nothing."), "{note}");
    assert_eq!(changes(&events).left_out.len(), 1);
    drop(session);
    cleared(&shared.join("runs"), &repo);

    // A model that is not offered: no integrator is started at all.
    let settings = integrated_by(shared.join("runs"), "gone", None);
    let (session, woken) = start_with(&repo, &shared, &colliding(), "planner", None, settings);
    planned(&session, &woken);
    session.run(HashMap::new(), true);
    let events = wait_for(&session, &woken, turn_ended);
    assert!(
        !ended(&events)
            .iter()
            .any(|(id, _)| id == "plan1-integrator")
    );
    assert_eq!(
        said(&events, "plan1-integrated"),
        "No integrator can be asked to put together what collided: it is left out."
    );
    let left = changes(&events);
    assert_eq!(left.left_out.len(), 1);
    assert_eq!(left.files.len(), 1);
    drop(session);
    cleared(&shared.join("runs"), &repo);
}

#[test]
fn an_integrator_that_ends_well_with_none_of_what_collided_is_followed() {
    let Some(repo) = repo("run-integrator-omits", &[("README.md", "hi\n")]) else {
        return;
    };
    let shared = shared("integrator-omits");
    // The fixer makes a file of its own and says it is done: the tree
    // changed, and nothing of the task that collided is in it. Its work
    // is undone and the fallback asked, which brings both in.
    let settings = integrated_by(shared.join("runs"), "fixer", Some("integrator"));
    let (session, woken) = start_with(&repo, &shared, &colliding(), "planner", None, settings);
    planned(&session, &woken);
    session.run(HashMap::new(), false);
    let events = wait_for(&session, &woken, turn_ended);
    assert!(events.iter().any(|event| matches!(
        event,
        Event::Subagent { tool, event } if tool == "plan1-integrator"
            && matches!(&**event, Event::Told { text }
                if text == "(It failed: It brought in none of the work that collided. Given to integrator.)")
    )));
    let made = changes(&events);
    assert!(made.left_out.is_empty());
    assert_eq!(
        made.files
            .iter()
            .map(|change| change.path.to_string_lossy().into_owned())
            .collect::<Vec<_>>(),
        ["README.md"],
        "the fixer's file is gone"
    );
    assert!(made.delivered.iter().all(|task| task.verdict.is_verified()));
    drop(session);
    cleared(&shared.join("runs"), &repo);
}

#[test]
fn of_what_collided_only_what_the_integrator_brought_in_is_verified() {
    let Some(repo) = repo("run-integrator-partly", &[("README.md", "hi\n")]) else {
        return;
    };
    let shared = shared("integrator-partly");
    // Three tasks write the one line, each its own way; whichever ends
    // first goes in and the other two collide. The integrator writes
    // "by one" and "by two", ends well and says all is put together:
    // "by three" is nowhere, whether it had gone in or collided.
    let plan = plan_answer(&[
        ("ra", "medium", "TASK-RA", &[]),
        ("rb", "medium", "TASK-RB", &[]),
        ("rc", "medium", "TASK-RC", &[]),
    ]);
    let settings = integrated_by(shared.join("runs"), "integrator", None);
    let (session, woken) = start_with(&repo, &shared, &plan, "planner", None, settings);
    planned(&session, &woken);
    session.run(HashMap::new(), false);
    let events = wait_for(&session, &woken, turn_ended);
    assert!(ended(&events).contains(&("plan1-integrator".to_string(), AgentEnd::Done)));
    let made = changes(&events);
    assert_eq!(
        made.files[0].after.as_deref(),
        Some(&b"by one\nby two\n"[..])
    );
    assert!(made.left_out.is_empty());
    assert_eq!(made.delivered.len(), 3);
    assert_eq!(
        made.delivered.iter().filter(|task| task.collided).count(),
        2
    );
    for task in &made.delivered {
        assert_eq!(
            task.verdict.is_verified(),
            task.title != "Task rc",
            "{task:?}"
        );
    }
    let omitted = made
        .delivered
        .iter()
        .find(|task| task.title == "Task rc")
        .unwrap();
    assert!(
        matches!(&omitted.verdict, Verdict::Inconclusive(why)
            if why.starts_with("1 of the 2 lines it added or took out are not so in the result")),
        "{omitted:?}"
    );
    // All three workers ended well; one is not verified, and it is said
    // before the integrator's own words and in the table.
    let summary = said(&events, "plan1-done");
    assert!(summary.starts_with("**3 of 3 tasks done.**"), "{summary}");
    assert!(!summary.contains("✓"), "{summary}");
    let verified = said(&events, "plan1-verified");
    assert!(
        verified.contains("| Task rc | ended well | ? not verified: "),
        "{verified}"
    );
    assert_eq!(verified.matches("| ended well | ✓ verified: ").count(), 2);
    drop(session);
    cleared(&shared.join("runs"), &repo);
}

#[test]
fn a_task_whose_command_failed_is_not_verified_though_its_patch_went_in() {
    let Some(repo) = repo("run-task-check", &[("README.md", "hi\n")]) else {
        return;
    };
    let shared = shared("task-check");
    let plan = plan_answer(&[("k", "medium", "TASK-CHECK", &[])]);
    let (session, woken) = start(&repo, &shared, &plan, "planner", None);
    planned(&session, &woken);
    session.run(HashMap::new(), false);
    let events = wait_for(&session, &woken, turn_ended);
    assert!(ended(&events).contains(&("plan1-task1".to_string(), AgentEnd::Done)));
    // What is said and what the card is given agree.
    let made = changes(&events);
    assert_eq!(made.delivered.len(), 1);
    let why = "A command it ran ended with an error and was not run again: `make test`. Its \
               patch went into the result as it was written.";
    assert_eq!(
        made.delivered[0].verdict,
        Verdict::Inconclusive(why.to_string())
    );
    assert!(
        said(&events, "plan1-verified")
            .contains(&format!("| Task k | ended well | ? not verified: {why} |")),
    );
    drop(session);
    cleared(&shared.join("runs"), &repo);
}

#[test]
fn work_the_integrator_rewrote_is_kept_and_said_not_to_be_verified() {
    let Some(repo) = repo("run-integrator-rewrites", &[("README.md", "hi\n")]) else {
        return;
    };
    let shared = shared("integrator-rewrites");
    // One line in place of the two: the line each task took out is
    // gone, the line each wrote is not there as written. Neither is
    // verified, the one that had gone in by itself neither.
    let settings = integrated_by(shared.join("runs"), "rewriter", None);
    let (session, woken) = start_with(&repo, &shared, &colliding(), "planner", None, settings);
    planned(&session, &woken);
    session.run(HashMap::new(), false);
    let events = wait_for(&session, &woken, turn_ended);
    assert!(ended(&events).contains(&("plan1-integrator".to_string(), AgentEnd::Done)));
    let made = changes(&events);
    assert!(made.left_out.is_empty());
    assert_eq!(made.delivered.len(), 2);
    for task in &made.delivered {
        assert!(
            matches!(&task.verdict, Verdict::Inconclusive(why)
                if why.starts_with("1 of the 2 lines it added or took out are not so in the result (`README.md`)")),
            "{task:?}"
        );
    }
    let note = said(&events, "plan1-integrated");
    assert_eq!(note.matches("- ? “Task r").count(), 2, "{note}");
    let verified = said(&events, "plan1-verified");
    assert_eq!(
        verified.matches("| ended well | ? not verified: ").count(),
        2,
        "{verified}"
    );
    assert!(!verified.contains("✓"), "{verified}");
    drop(session);
    cleared(&shared.join("runs"), &repo);
}

#[test]
fn a_command_the_integrator_ran_that_failed_is_said_whatever_it_says() {
    let Some(repo) = repo("run-integrator-checks", &[("README.md", "hi\n")]) else {
        return;
    };
    let shared = shared("integrator-checks");
    let settings = integrated_by(shared.join("runs"), "checker", None);
    let (session, woken) = start_with(&repo, &shared, &colliding(), "planner", None, settings);
    planned(&session, &woken);
    session.run(HashMap::new(), false);
    let events = wait_for(&session, &woken, turn_ended);
    let made = changes(&events);
    // Both tasks' lines are there, and it says the checks passed.
    assert!(made.delivered.iter().all(|task| task.verdict.is_verified()));
    assert_eq!(
        made.commands,
        Some(vec![Ran {
            line: "make test".to_string(),
            failed: Some(true),
        }])
    );
    let failed = "The integrator ran 1 command on the result; ended with an error and not run \
                  again: `make test`.";
    let note = said(&events, "plan1-integrated");
    assert!(note.contains(failed), "{note}");
    assert!(
        note.find(failed) < note.find("The checks passed."),
        "{note}"
    );
    assert!(said(&events, "plan1-verified").contains(failed));
    drop(session);
    cleared(&shared.join("runs"), &repo);
}

#[test]
fn what_is_in_doubt_of_a_task_keeps_it_from_being_verified() {
    let task = plan::Task {
        id: "a".to_string(),
        title: "Task a".to_string(),
        todo: "Do it.".to_string(),
        needs: Vec::new(),
        kind: Kind::Medium,
        files: vec!["src/a.rs".to_string(), "src/b.rs".to_string()],
    };
    let patch = Patch {
        bytes: Vec::new(),
        files: vec![PathBuf::from("src/a.rs")],
    };
    let ran = [Ran {
        line: "cargo test".to_string(),
        failed: Some(true),
    }];
    let doubts = doubts_of(&task, None, &patch, &ran);
    assert_eq!(
        doubts,
        [
            "It left alone 1 of the 2 files the plan named for it: `src/b.rs`.",
            "A command it ran ended with an error and was not run again: `cargo test`."
        ]
    );
    let went_in = Some(Verdict::Verified(WENT_IN.to_string()));
    // Its patch is in the result, and it is still not verified.
    let run = TaskRun {
        doubts,
        delivery: went_in.clone(),
        ..TaskRun::default()
    };
    let verdict = verdict_of(&task, &run);
    assert!(
        matches!(&verdict, Verdict::Inconclusive(why)
            if why.contains("`src/b.rs`") && why.contains("`cargo test`") && why.ends_with(WENT_IN)),
        "{verdict:?}"
    );
    // With nothing in doubt it is; left out, or in no result, it failed.
    let run = TaskRun {
        delivery: went_in,
        ..TaskRun::default()
    };
    assert!(verdict_of(&task, &run).is_verified());
    assert!(matches!(
        verdict_of(&task, &TaskRun::default()),
        Verdict::Failed(_)
    ));
    // A look is never verified, whatever became of it.
    let look = plan::Task {
        kind: Kind::Look,
        ..task
    };
    assert!(matches!(
        verdict_of(&look, &TaskRun::default()),
        Verdict::Inconclusive(_)
    ));
}

#[test]
fn a_long_patch_is_cut_for_the_integrator_between_letters() {
    // Letters of two, three and four bytes, and bytes that are no letter,
    // on either side of the cut, at every place near it.
    for shift in 0..8 {
        let mut bytes = b"x".repeat(shift);
        for _ in 0..LONGEST_PATCH {
            bytes.extend_from_slice("é€😀".as_bytes());
            bytes.push(0xff);
        }
        let cut = cut_patch(&bytes);
        assert!(cut.ends_with("\n… (cut)"));
        assert_eq!(
            cut.chars().count(),
            LONGEST_PATCH + "\n… (cut)".chars().count()
        );
    }
    assert_eq!(cut_patch("short é".as_bytes()), "short é");
    assert_eq!(cut_patch(&[]), "");
}

/// What was said of what was spent last in `events`, and that it was the
/// last thing said before the turn ended.
fn spent_said(events: &[Event]) -> String {
    let end = events
        .iter()
        .rposition(|event| matches!(event, Event::TurnEnded { .. }))
        .expect("the turn ended");
    match &events[end - 1] {
        Event::Said { block, text } if block.starts_with("spent-") => text.clone(),
        other => panic!("not what was spent before the turn's end: {other:#?}"),
    }
}

/// The rows of the agents in what was said of what was spent, each
/// without its time, which depends on how fast the machine is.
fn untimed(spent: &str) -> Vec<String> {
    spent
        .lines()
        .filter(|line| line.starts_with("| plan"))
        .map(|line| {
            let line = line.trim_end_matches(" |");
            let cut = line.rfind(" | ").unwrap_or(line.len());
            format!("{} |", &line[..cut])
        })
        .collect()
}

#[test]
fn each_turn_ends_saying_what_every_worker_spent() {
    let Some(repo) = repo("run-spent", &[("README.md", "hi\n")]) else {
        return;
    };
    let shared = shared("spent");
    let plan = plan_answer(&[
        ("one", "medium", "TASK-ONE", &[]),
        ("local", "simple", "TASK-LOCAL", &[]),
        ("hard", "hard", "TASK-HARD", &[]),
    ]);
    let (session, woken) = start(&repo, &shared, &plan, "planner", Some(ollama()));
    let (_, events) = planned(&session, &woken);
    // Planning: the planner alone.
    let spent = spent_said(&events);
    assert!(
        spent.starts_with("**Spent**\n\n| Agent | Model | Tokens | Time |\n|---|---|---|---|\n"),
        "{spent}"
    );
    assert_eq!(
        untimed(&spent),
        ["| plan1-planner | planner | 1.2k (in 1.0k, out 200) |"],
        "{spent}"
    );
    assert!(
        spent.contains("\n\n**By model:** planner 1.2k — **all** 1.2k in "),
        "{spent}"
    );

    session.run(HashMap::new(), true);
    let events = wait_for(&session, &woken, turn_ended);
    assert_eq!(failure(&events), None, "{events:#?}");
    let spent = spent_said(&events);
    // The planner still, then each task's tries in the plan's order: the
    // one that died said nothing of what it spent.
    assert_eq!(
        untimed(&spent),
        [
            "| plan1-planner | planner | 1.2k (in 1.0k, out 200) |",
            "| plan1-task1 · Task one | worker | 1.2k (in 1.0k, out 200) |",
            "| plan1-task2 · Task local | qwen | 220 (in 200, out 20) |",
            "| plan1-task3 · Task hard | dies | — |",
            "| plan1-task3 · Task hard | fixer | 1.2k (in 1.0k, out 200) |",
        ],
        "{spent}"
    );
    assert!(
        spent.contains(
            "\n\n**By model:** planner 1.2k · worker 1.2k · qwen 220 · fixer 1.2k — **all** 3.8k in "
        ),
        "{spent}"
    );
    // Said after the changes, and once.
    let changed = events
        .iter()
        .position(|event| matches!(event, Event::Changed(_)))
        .expect("the changes");
    let saying = events
        .iter()
        .filter(|event| matches!(event, Event::Said { block, .. } if block.starts_with("spent-")))
        .count();
    assert_eq!(saying, 1);
    assert!(
        matches!(&events[changed + 1], Event::Said { block, .. } if block.starts_with("spent-"))
    );
    // Nothing a worker spent reaches the conversation as it is.
    assert!(!events.iter().any(|event| matches!(event, Event::Spent(_))));
    drop(session);
    cleared(&shared.join("runs"), &repo);
}

#[test]
fn what_was_spent_is_said_in_a_table_of_its_own() {
    let spending = [
        Spending {
            job: Job::Integrator,
            label: "plan2-integrator".to_string(),
            pick: "sonnet".to_string(),
            provider: Provider::Claude,
            spent: None,
            took: Duration::from_secs(65),
        },
        Spending {
            job: Job::Task(0),
            label: "plan2-task1 · A | B\nC".to_string(),
            pick: "chosen".to_string(),
            provider: Provider::Claude,
            spent: Some(Spent {
                uses: vec![
                    Use {
                        model: String::new(),
                        input: 10_100,
                        output: 2_200,
                        cache_read: 500,
                        cache_written: 0,
                        ..Use::default()
                    },
                    Use {
                        model: "haiku".to_string(),
                        input: 5,
                        output: 6,
                        ..Use::default()
                    },
                ],
                millis: 0,
            }),
            took: Duration::from_secs(41),
        },
    ];
    let table = spent_table(&spending, Duration::from_secs(185));
    assert_eq!(
        table,
        "**Spent**\n\n| Agent | Model | Tokens | Time |\n|---|---|---|---|\n\
         | plan2-task1 · A \\| B C | chosen | 12.8k (in 10.1k, out 2.2k, cache 500) | 41s |\n\
         | plan2-task1 · A \\| B C | haiku | 11 (in 5, out 6) |  |\n\
         | plan2-integrator | sonnet | — | 1m 05s |\n\
         \n**By model:** chosen 12.8k · haiku 11 — **all** 12.8k in 3m 05s"
    );
    assert!(spent_table(&spending[..1], Duration::ZERO).contains("**By model:** nothing counted"));
}

#[test]
fn an_ollama_workers_row_says_where_its_time_went() {
    let ollama = |load_ms, prompt_ms, write_ms| Spending {
        job: Job::Task(0),
        label: "plan1-task1".to_string(),
        pick: "qwen".to_string(),
        provider: Provider::Ollama,
        spent: Some(Spent {
            uses: vec![Use {
                model: "qwen".to_string(),
                input: 1_200_000,
                output: 10_000,
                load_ms,
                prompt_ms,
                write_ms,
                ..Use::default()
            }],
            millis: 0,
        }),
        took: Duration::from_secs(900),
    };
    let rows = |spending: &Spending| {
        spent_table(std::slice::from_ref(spending), Duration::ZERO)
            .lines()
            .nth(4)
            .unwrap()
            .to_string()
    };
    assert_eq!(
        rows(&ollama(12_000, 483_000, 190_000)),
        "| plan1-task1 | qwen | 1.2M (in 1.2M, out 10.0k) | 15m 00s · load 12s · \
         prompt 1.2M in 8m 03s (2.5k/s) · write 10.0k in 3m 10s (52/s) |"
    );
    // A phase under a second is written in milliseconds.
    assert_eq!(
        rows(&ollama(0, 950, 190_000)),
        "| plan1-task1 | qwen | 1.2M (in 1.2M, out 10.0k) | 15m 00s · \
         prompt 1.2M in 950ms (1.3M/s) · write 10.0k in 3m 10s (52/s) |"
    );
    // A part that is zero is left out, all zero leaves the row as it was.
    assert_eq!(
        rows(&ollama(0, 0, 190_000)),
        "| plan1-task1 | qwen | 1.2M (in 1.2M, out 10.0k) | 15m 00s · write 10.0k in 3m 10s (52/s) |"
    );
    assert_eq!(
        rows(&ollama(0, 0, 0)),
        "| plan1-task1 | qwen | 1.2M (in 1.2M, out 10.0k) | 15m 00s |"
    );
    // The same figures on a row of Claude Code's are not looked at.
    let mut claude = ollama(12_000, 483_000, 190_000);
    claude.provider = Provider::Claude;
    assert_eq!(
        rows(&claude),
        "| plan1-task1 | qwen | 1.2M (in 1.2M, out 10.0k) | 15m 00s |"
    );
}

#[test]
fn a_model_of_ollamas_that_timed_out_keeps_what_its_finished_rounds_spent() {
    let Some(repo) = repo("run-late-spent", &[("README.md", "hi\n")]) else {
        return;
    };
    let shared = shared("late-spent");
    // An Ollama that answers the first round (a tool, with its durations)
    // and then never answers.
    let host = serve(|asked, stream| {
        use std::io::Read;
        let said: Value = serde_json::from_str(&asked.body).unwrap();
        let last = said["messages"].as_array().unwrap().last().unwrap().clone();
        chunked_head(stream);
        if last["role"] == "user" {
            let done = json!({
                "message": {"content": "", "tool_calls": [
                    {"function": {"name": "read_file", "arguments": {"path": "README.md"}}}
                ]},
                "done": true,
                "prompt_eval_count": 100,
                "eval_count": 10,
                "total_duration": 1_500_000_000u64,
                "load_duration": 400_000_000u64,
                "prompt_eval_duration": 700_000_000u64,
                "eval_duration": 300_000_000u64,
            });
            chunk(stream, &format!("{done}\n"));
            chunk(stream, "");
        } else {
            stream
                .set_read_timeout(Some(Duration::from_secs(20)))
                .unwrap();
            let _ = stream.read(&mut [0; 16]);
        }
    });
    let plan = plan_answer(&[("s", "simple", "TASK-S", &[])]);
    let mut settings = settings(shared.join("runs"));
    settings.setup.set_ollama_seconds(1);
    let (session, woken) = start_with(&repo, &shared, &plan, "planner", Some(host), settings);
    planned(&session, &woken);
    session.run(HashMap::new(), true);
    let events = wait_for(&session, &woken, turn_ended);
    assert!(
        told_it_failed(
            &events,
            "plan1-task1",
            "It took more than 1s, the most a model of Ollama's is given."
        ),
        "{events:#?}"
    );
    // The row of the model that was cut off has what its first round spent.
    let spent = spent_said(&events);
    let row = spent
        .lines()
        .find(|line| line.starts_with("| plan1-task1") && line.contains("| qwen |"))
        .unwrap_or_else(|| panic!("no row of qwen's: {spent}"));
    assert!(row.contains("| 110 (in 100, out 10) |"), "{row}");
    assert!(
        row.contains("load 400ms · prompt 100 in 700ms (142/s) · write 10 in 300ms (33/s)"),
        "{row}"
    );
    drop(session);
    cleared(&shared.join("runs"), &repo);
}

#[test]
fn a_task_given_to_a_model_of_codexs_is_done_by_the_codex_program() {
    let Some(repo) = repo("run-codex", &[("README.md", "hi\n")]) else {
        return;
    };
    let shared = shared("codex");
    let plan = plan_answer(&[("lk", "look", "TASK-LOOK", &[])]);
    // A look goes to a model of Codex's, which is not the program of the
    // run's own (Claude Code, which planned).
    let mut settings = settings(shared.join("runs"));
    let luna = Slot::Model(pick(Provider::Codex, "luna"));
    settings.setup.set(Work::Look, Which::Default, luna);
    settings
        .setup
        .set(Work::Look, Which::Fallback, Slot::Nothing);
    let mut options = Options::new(Provider::Orchestrator);
    options.folder = Some(repo.clone());
    options.model = Some("planner".to_string());
    options.program = Some((
        "/bin/sh".to_string(),
        vec!["-c".to_string(), claude(&shared, &plan)],
    ));
    options.codex_program = Some(codex("I read it.\n\nREPORT\nFOUND by codex"));
    options.run = Some(settings);
    let (wake, woken) = mpsc::channel();
    let session = Session::start(options, move || {
        wake.send(()).ok();
    });
    planned(&session, &woken);
    session.run(HashMap::new(), true);
    let events = wait_for(&session, &woken, turn_ended);
    let summary = said(&events, "plan1-done");
    assert!(summary.contains("- ● Task lk (luna)"), "{summary}");
    // Only the planner was Claude Code.
    let log = fs::read_to_string(shared.join("started.log")).unwrap();
    assert_eq!(log.lines().count(), 1, "{log}");
    drop(session);
    cleared(&shared.join("runs"), &repo);
}

#[test]
fn a_workers_effort_is_the_one_its_place_was_set_to() {
    let Some(repo) = repo("run-effort", &[("README.md", "hi\n")]) else {
        return;
    };
    let shared = shared("effort");
    let plan = plan_answer(&[
        ("lk", "look", "TASK-LOOK", &[]),
        ("one", "simple", "TASK-ONE", &[]),
    ]);
    let mut settings = settings(shared.join("runs"));
    let with = |provider, id, effort: Option<&str>| {
        Slot::Model(pick(provider, id).with_effort(effort.map(str::to_string)))
    };
    // The planner thinks as its place says, though the conversation
    // names its model by id alone.
    settings.setup.set(
        Work::Planner,
        Which::Default,
        with(Provider::Claude, "planner", Some("max")),
    );
    // A look on a model of Codex's, told with each turn.
    settings.setup.set(
        Work::Look,
        Which::Default,
        with(Provider::Codex, "luna", Some("high")),
    );
    // Ollama takes none: the effort of its place is not passed on.
    settings.setup.set(
        Work::Simple,
        Which::Default,
        with(Provider::Ollama, "qwen", Some("high")),
    );
    // The fallback, as it is set: none.
    settings.setup.set(
        Work::Simple,
        Which::Fallback,
        with(Provider::Claude, "fixer", None),
    );
    let server = ollama();
    let turns = shared.join("codex-turns.log");
    let (program, mut first) = codex("I read it.\n\nREPORT\nFOUND by codex");
    let inner = first.pop().unwrap();
    first.push(format!(
        "tee -a {} | /bin/sh -c {}",
        quoted(&turns.to_string_lossy()),
        quoted(&inner)
    ));
    let mut options = Options::new(Provider::Orchestrator);
    options.folder = Some(repo.clone());
    options.model = Some("planner".to_string());
    options.program = Some((
        "/bin/sh".to_string(),
        vec!["-c".to_string(), claude(&shared, &plan)],
    ));
    options.codex_program = Some((program, first));
    options.host = Some(server);
    options.run = Some(settings);
    let (wake, woken) = mpsc::channel();
    let session = Session::start(options, move || {
        wake.send(()).ok();
    });
    planned(&session, &woken);
    session.run(HashMap::new(), true);
    let events = wait_for(&session, &woken, turn_ended);
    let summary = said(&events, "plan1-done");
    assert!(summary.contains("- ● Task lk (luna)"), "{summary}");
    assert!(summary.contains("- ● Task one (qwen)"), "{summary}");
    // Only the planner was given an effort on its command line.
    assert_eq!(lines(&shared.join("efforts.log")), ["planner|max"]);
    let turns = fs::read_to_string(&turns).unwrap();
    let started: Vec<&str> = turns
        .lines()
        .filter(|line| line.contains("\"method\":\"turn/start\""))
        .collect();
    assert_eq!(started.len(), 1, "{turns}");
    assert!(started[0].contains("\"effort\":\"high\""), "{turns}");
    drop(session);
    cleared(&shared.join("runs"), &repo);
}

#[test]
fn without_claude_code_codex_plans_as_the_setup_says() {
    let Some(repo) = repo("run-wait", &[("README.md", "hi\n")]) else {
        return;
    };
    let shared = shared("wait");
    let plan = plan_answer(&[("lk", "look", "TASK-LOOK", &[])]);
    // Only Codex is set up, and what it offers is not known yet: the
    // model the setup names plans all the same.
    let mut settings = settings(shared.join("runs"));
    settings.setup = Setup::default();
    settings.setup.set(
        Work::Planner,
        Which::Default,
        Slot::Model(Pick::of(&model(Provider::Codex, "luna"))),
    );
    settings.claude = Known::Missing;
    settings.ollama = Known::Missing;
    settings.codex = Known::Unknown;
    let mut options = Options::new(Provider::Orchestrator);
    options.folder = Some(repo.clone());
    options.codex_program = Some(codex(&plan));
    options.run = Some(settings.clone());
    let (wake, woken) = mpsc::channel();
    let session = Session::start(options, move || {
        wake.send(()).ok();
    });
    session.send("Build it.", &[]);
    let events = wait_for(&session, &woken, turn_ended);
    assert_eq!(failure(&events), None, "{events:#?}");
    let proposal = events
        .iter()
        .find_map(|event| match event {
            Event::Planned(proposal) => Some(proposal.clone()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no plan in {events:#?}"));
    assert_eq!(proposal.plan.tasks.len(), 1);
    assert!(
        events.iter().any(
            |event| matches!(event, Event::AgentModel { id, model } if id == "plan1-planner" && model.contains("luna"))
        ),
        "{events:#?}"
    );
    // With no model set anywhere, it says so at once, whatever is not
    // known yet.
    settings.setup = Setup::default();
    session.set_run_settings(settings);
    session.send("Build it again.", &[]);
    let events = wait_for(&session, &woken, turn_ended);
    assert!(
        failure(&events)
            .as_deref()
            .is_some_and(|why| why.starts_with("No model can be asked to plan")),
        "{events:#?}"
    );
    drop(session);
    cleared(&shared.join("runs"), &repo);
}
