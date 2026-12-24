use std::path::PathBuf;

use super::*;

// The lines Codex writes below are shaped as the schema of codex-cli
// 0.179 says (`codex app-server generate-json-schema`), cut down to what
// is read, with made-up ids; the models are those the real one listed.

fn options() -> Options {
    let mut options = Options::new(Provider::Codex);
    options.folder = Some(PathBuf::from("/work"));
    options
}

/// The lines written, as JSON.
fn written(done: &[Do]) -> Vec<Value> {
    done.iter()
        .filter_map(|done| match done {
            Do::Write(line) => Some(serde_json::from_str(line).unwrap()),
            _ => None,
        })
        .collect()
}

/// What was said.
fn said(done: Vec<Do>) -> Vec<Event> {
    done.into_iter()
        .filter_map(|done| match done {
            Do::Say(event) => Some(event),
            _ => None,
        })
        .collect()
}

fn words(block: &str, text: &str) -> Event {
    Event::Said {
        block: block.to_string(),
        text: text.to_string(),
    }
}

const MODELS: &str = r#"{"id":"norma-models-1","result":{"data":[{"id":"gpt-6-luna","model":"gpt-6-luna","displayName":"GPT-6-Luna","description":"Fast and affordable model for easier tasks.","hidden":false,"isDefault":true,"defaultReasoningEffort":"medium","supportedReasoningEfforts":[{"reasoningEffort":"low","description":""},{"reasoningEffort":"medium","description":""},{"reasoningEffort":"high","description":""}]},{"id":"secret-1","model":"secret-1","displayName":"Hidden","description":"","hidden":true,"supportedReasoningEfforts":[]},{"id":"gpt-5.6-luna","model":"gpt-5.6-luna","displayName":"GPT-5.6-Luna","description":"Legacy fast model for simpler tasks.","hidden":false,"isDefault":false,"supportedReasoningEfforts":[]}],"nextCursor":null}}"#;
const THREAD_STARTED: &str = r#"{"id":"norma-thread","result":{"thread":{"id":"t-1","turns":[]},"model":"gpt-6-luna","approvalPolicy":"on-request"}}"#;

/// A talk with its thread started.
fn ready() -> Talk {
    let mut talk = Talk::new(&options());
    talk.begin();
    talk.heard(r#"{"id":"norma-initialize","result":{"userAgent":"codex"}}"#);
    talk.heard(THREAD_STARTED);
    talk
}

#[test]
fn it_greets_then_asks_for_the_models_and_a_thread_in_the_folder() {
    let mut talk = Talk::new(&options());
    let begun = written(&talk.begin());
    assert_eq!(begun[0]["method"], "initialize");
    assert_eq!(begun[0]["id"], "norma-initialize");
    assert_eq!(begun[0]["params"]["clientInfo"]["name"], "norma");

    let greeted = written(&talk.heard(r#"{"id":"norma-initialize","result":{}}"#));
    let methods: Vec<&str> = greeted
        .iter()
        .map(|line| line["method"].as_str().unwrap())
        .collect();
    assert_eq!(methods, ["initialized", "model/list", "thread/start"]);
    // The notification has no id.
    assert!(greeted[0].get("id").is_none());
    // Nothing loosens what asks: neither the approval policy nor the
    // sandbox is set, only the folder.
    assert_eq!(greeted[2]["params"], json!({"cwd": "/work"}));

    let models = said(talk.heard(MODELS));
    let [Event::Models(models)] = models.as_slice() else {
        panic!("{models:?}");
    };
    // What is hidden from Codex's own list is not offered.
    let names: Vec<&str> = models.iter().map(|model| model.name.as_str()).collect();
    assert_eq!(names, ["GPT-6-Luna", "GPT-5.6-Luna"]);
    assert_eq!(models[0].id, "gpt-6-luna");
    assert_eq!(models[0].provider, Provider::Codex);
    assert_eq!(models[0].efforts, ["low", "medium", "high"]);
    assert!(models[1].efforts.is_empty());
}

#[test]
fn the_models_are_asked_page_after_page() {
    let mut talk = Talk::new(&options());
    talk.begin();
    talk.heard(r#"{"id":"norma-initialize","result":{}}"#);
    let next = talk.heard(
        r#"{"id":"norma-models-1","result":{"data":[{"id":"a","model":"a","displayName":"A"}],"nextCursor":"page-2"}}"#,
    );
    let asked = written(&next);
    assert_eq!(asked[0]["method"], "model/list");
    assert_eq!(asked[0]["params"]["cursor"], "page-2");
    let id = asked[0]["id"].as_str().unwrap().to_string();
    let last = said(talk.heard(&format!(
        r#"{{"id":"{id}","result":{{"data":[{{"id":"b","model":"b"}}],"nextCursor":null}}}}"#
    )));
    let [Event::Models(models)] = last.as_slice() else {
        panic!("{last:?}");
    };
    // Named by the id where it has no name of its own.
    let names: Vec<&str> = models.iter().map(|model| model.name.as_str()).collect();
    assert_eq!(names, ["A", "b"]);
}

#[test]
fn a_conversation_is_gone_on_with_by_its_thread() {
    let mut options = options();
    options.resume = Some("t-0".to_string());
    options.model = Some("gpt-6-luna".to_string());
    let mut talk = Talk::new(&options);
    talk.begin();
    let greeted = written(&talk.heard(r#"{"id":"norma-initialize","result":{}}"#));
    assert_eq!(greeted[2]["method"], "thread/resume");
    assert_eq!(
        greeted[2]["params"],
        json!({"threadId": "t-0", "cwd": "/work", "model": "gpt-6-luna"})
    );
    // One Codex no longer has ends the session with why, and the
    // conversation goes on in a new one.
    let gone = talk.heard(
        r#"{"id":"norma-thread","error":{"code":-32600,"message":"no rollout found for thread id t-0"}}"#,
    );
    assert_eq!(
        gone,
        [Do::End("no rollout found for thread id t-0".to_string())]
    );
}

/// Codex takes one folder, so the project's others are named after each
/// message; the thread is started as it always was, with nothing set of
/// the sandbox or the approvals.
#[test]
fn the_projects_other_folders_are_told_with_each_message() {
    let mut options = options();
    options.also = vec![PathBuf::from("/other/api"), PathBuf::from("/other/wéb")];
    let mut talk = Talk::new(&options);
    talk.begin();
    let opened = written(&talk.heard(r#"{"id":"norma-initialize","result":{}}"#));
    let start = opened
        .iter()
        .find(|line| line["method"] == "thread/start")
        .unwrap();
    assert_eq!(start["params"], json!({"cwd": "/work"}));
    talk.heard(THREAD_STARTED);
    let sent = written(&talk.say("hello", &[]));
    let text = sent[0]["params"]["input"][0]["text"].as_str().unwrap();
    assert_eq!(
        text,
        "hello\n\n(From the editor, not the user: the project you work in also has these \
         folders, beside the one you were started in: `/other/api`, `/other/wéb`. Reach them \
         by the paths in full when the work needs it, and nothing outside the project's \
         folders.)"
    );
    let params = sent[0]["params"].as_object().unwrap();
    assert!(!params.contains_key("sandboxPolicy") && !params.contains_key("approvalPolicy"));
    assert!(!params.contains_key("cwd"));

    // The stand-in of the UI test takes the word for a command.
    for also in [&options.also[..1], &options.also[..]] {
        let hint = folders_hint(also);
        assert!(!hint.to_lowercase().contains("tool"), "{hint}");
        assert!(hint.contains("`/other/api`"), "{hint}");
    }
    assert!(folders_hint(&options.also[..1]).contains("also has this folder,"));
    // With none, a message is as it was typed.
    assert_eq!(folders_hint(&[]), "");
    let mut talk = ready();
    let sent = written(&talk.say("hello", &[]));
    assert_eq!(sent[0]["params"]["input"][0]["text"], "hello");
}

#[test]
fn what_is_said_before_the_thread_waits_for_it() {
    let mut talk = Talk::new(&options());
    talk.begin();
    assert!(talk.say("hello", &[]).is_empty());
    talk.heard(r#"{"id":"norma-initialize","result":{}}"#);
    let sent = written(&talk.heard(THREAD_STARTED));
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["method"], "turn/start");
    assert_eq!(sent[0]["params"]["threadId"], "t-1");
    assert_eq!(
        sent[0]["params"]["input"],
        json!([{"type": "text", "text": "hello", "text_elements": []}])
    );
    // What is said during a turn waits for its end.
    assert!(talk.say("and then", &[]).is_empty());
}

#[test]
fn the_model_and_effort_chosen_are_asked_for_with_each_turn() {
    let mut talk = ready();
    talk.set_model("gpt-5.6-luna");
    talk.set_effort(Some("high"));
    let picture = Image {
        media_type: "image/png".to_string(),
        bytes: Arc::from(&b"\x89PNG\r\n\x1a\n\xff"[..]),
    };
    let sent = written(&talk.say("what is it?", std::slice::from_ref(&picture)));
    let params = &sent[0]["params"];
    assert_eq!(params["model"], "gpt-5.6-luna");
    assert_eq!(params["effort"], "high");
    // The picture first, as a data URL, then the words.
    assert_eq!(
        params["input"][0],
        json!({"type": "image", "url": "data:image/png;base64,iVBORw0KGgr/"})
    );
    assert_eq!(params["input"][1]["text"], "what is it?");
    // The turn runs on the model chosen.
    let started = said(talk.heard(
        r#"{"method":"turn/started","params":{"threadId":"t-1","turn":{"id":"u-1","items":[],"status":"inProgress"}}}"#,
    ));
    assert_eq!(
        started,
        [Event::Started {
            model: "gpt-5.6-luna".to_string(),
            conversation: Some("t-1".to_string()),
        }]
    );
}

#[test]
fn a_turn_says_its_words_in_pieces_then_whole_and_what_it_spent() {
    let mut talk = ready();
    talk.say("hi", &[]);
    let heard: Vec<Event> = [
        r#"{"method":"turn/started","params":{"threadId":"t-1","turn":{"id":"u-1","items":[],"status":"inProgress"}}}"#,
        r#"{"method":"item/started","params":{"threadId":"t-1","turnId":"u-1","item":{"type":"reasoning","id":"r-1","summary":[],"content":[]}}}"#,
        r#"{"method":"item/agentMessage/delta","params":{"threadId":"t-1","turnId":"u-1","itemId":"m-1","delta":"**Hel"}}"#,
        r#"{"method":"item/agentMessage/delta","params":{"threadId":"t-1","turnId":"u-1","itemId":"m-1","delta":"lo.** é"}}"#,
        r#"{"method":"item/completed","params":{"threadId":"t-1","turnId":"u-1","item":{"type":"agentMessage","id":"m-1","text":"**Hello.** é"}}}"#,
        r#"{"method":"thread/tokenUsage/updated","params":{"threadId":"t-1","turnId":"u-1","tokenUsage":{"total":{"totalTokens":130,"inputTokens":100,"cachedInputTokens":40,"cacheWriteInputTokens":0,"outputTokens":30,"reasoningOutputTokens":10},"last":{"totalTokens":130,"inputTokens":100,"cachedInputTokens":40,"cacheWriteInputTokens":0,"outputTokens":30,"reasoningOutputTokens":10},"modelContextWindow":200000}}}"#,
        r#"{"method":"turn/completed","params":{"threadId":"t-1","turn":{"id":"u-1","items":[],"status":"completed","error":null,"durationMs":1500}}}"#,
    ]
    .iter()
    .flat_map(|line| said(talk.heard(line)))
    .collect();
    let spent = Spent {
        uses: vec![Use {
            model: "gpt-6-luna".to_string(),
            input: 60,
            output: 30,
            cache_read: 40,
            cache_written: 0,
            ..Use::default()
        }],
        millis: 1500,
    };
    assert_eq!(
        heard,
        [
            Event::Started {
                model: "gpt-6-luna".to_string(),
                conversation: Some("t-1".to_string()),
            },
            words("codex-m-1", "**Hel"),
            words("codex-m-1", "**Hello.** é"),
            // The whole is the same block, not one more.
            words("codex-m-1", "**Hello.** é"),
            Event::Tokens(130),
            Event::Spent(spent),
            Event::TurnEnded { failure: None },
        ]
    );
}

#[test]
fn what_was_spent_is_the_threads_so_far_by_the_model_that_spent_it() {
    let mut talk = ready();
    let usage = |total: u64, input: u64, output: u64| {
        format!(
            r#"{{"method":"thread/tokenUsage/updated","params":{{"threadId":"t-1","turnId":"u","tokenUsage":{{"total":{{"totalTokens":{total},"inputTokens":{input},"cachedInputTokens":0,"cacheWriteInputTokens":0,"outputTokens":{output},"reasoningOutputTokens":0}},"last":{{"totalTokens":0}}}}}}}}"#
        )
    };
    let end = r#"{"method":"turn/completed","params":{"threadId":"t-1","turn":{"id":"u","status":"completed","durationMs":100}}}"#;
    talk.heard(&usage(15, 10, 5));
    talk.heard(end);
    talk.set_model("gpt-5.6-luna");
    // The thread's totals, of which only what is new is the new model's.
    talk.heard(&usage(45, 30, 15));
    let heard = said(talk.heard(end));
    let Event::Spent(spent) = &heard[0] else {
        panic!("{heard:?}");
    };
    let totals: Vec<(&str, u64, u64)> = spent
        .uses
        .iter()
        .map(|used| (used.model.as_str(), used.input, used.output))
        .collect();
    assert_eq!(totals, [("gpt-5.6-luna", 20, 10), ("gpt-6-luna", 10, 5)]);
    assert_eq!(spent.millis, 200);
}

#[test]
fn a_turn_that_spent_nothing_says_only_its_end() {
    let mut talk = ready();
    let heard = said(talk.heard(
        r#"{"method":"turn/completed","params":{"threadId":"t-1","turn":{"id":"u","status":"completed"}}}"#,
    ));
    assert_eq!(heard, [Event::TurnEnded { failure: None }]);
}

#[test]
fn a_command_is_used_asks_leave_and_answers() {
    let mut talk = ready();
    let used = said(talk.heard(
        r#"{"method":"item/started","params":{"threadId":"t-1","turnId":"u-1","item":{"type":"commandExecution","id":"c-1","command":"cargo test","cwd":"/work","status":"inProgress","commandActions":[]}}}"#,
    ));
    let [Event::ToolUsed(tool)] = used.as_slice() else {
        panic!("{used:?}");
    };
    assert_eq!(
        (tool.id.as_str(), tool.name.as_str(), tool.detail.as_str()),
        ("c-1", "Bash", "cargo test")
    );

    let asked = said(talk.heard(
        r#"{"id":7,"method":"item/commandExecution/requestApproval","params":{"kind":"command","threadId":"t-1","turnId":"u-1","itemId":"c-1","startedAtMs":1,"command":"cargo test","cwd":"/work","reason":"Run the tests"}}"#,
    ));
    let [
        Event::Asked {
            request,
            tool,
            leave,
        },
    ] = asked.as_slice()
    else {
        panic!("{asked:?}");
    };
    assert_eq!(request, "codex-7");
    assert_eq!(*leave, Asks::Once);
    // The same card as the command's, and all it asks is shown.
    assert_eq!(
        (tool.id.as_str(), tool.detail.as_str()),
        ("c-1", "cargo test")
    );

    // Answered by the id Codex gave, a number as a number; once.
    let answered = written(&talk.answer("codex-7", true));
    assert_eq!(
        answered,
        [json!({"id": 7, "result": {"decision": "accept"}})]
    );
    assert!(talk.answer("codex-7", false).is_empty());

    let done = said(talk.heard(
        r#"{"method":"item/completed","params":{"threadId":"t-1","turnId":"u-1","item":{"type":"commandExecution","id":"c-1","command":"cargo test","status":"failed","aggregatedOutput":"1 failed","exitCode":101}}}"#,
    ));
    assert_eq!(
        done,
        [Event::ToolAnswered {
            id: "c-1".to_string(),
            text: "1 failed".to_string(),
            failed: true,
        }]
    );
}

#[test]
fn a_refusal_is_declined_by_its_id_as_text() {
    let mut talk = ready();
    talk.heard(
        r#"{"id":"r-9","method":"item/commandExecution/requestApproval","params":{"threadId":"t-1","turnId":"u","itemId":"c-2","command":"rm -rf target"}}"#,
    );
    assert_eq!(
        written(&talk.answer("codex-r-9", false)),
        [json!({"id": "r-9", "result": {"decision": "decline"}})]
    );
}

#[test]
fn a_command_that_asks_for_more_than_running_is_shown_whole() {
    let mut talk = ready();
    let asked = said(talk.heard(
        r#"{"id":8,"method":"item/commandExecution/requestApproval","params":{"threadId":"t-1","turnId":"u","itemId":"c-3","approvalId":"a-1","command":"curl example.com","cwd":"/elsewhere","networkApprovalContext":{"host":"example.com","protocol":"https"}}}"#,
    ));
    let [Event::Asked { tool, .. }] = asked.as_slice() else {
        panic!("{asked:?}");
    };
    // A card of its own for each question of one command.
    assert_eq!(tool.id, "c-3/a-1");
    for shown in ["curl example.com", "/elsewhere", "example.com", "https"] {
        assert!(tool.detail.contains(shown), "{}", tool.detail);
    }
}

#[test]
fn a_change_of_files_asks_with_the_changes_its_item_said() {
    let mut talk = ready();
    let used = said(talk.heard(
        r#"{"method":"item/started","params":{"threadId":"t-1","turnId":"u","item":{"type":"fileChange","id":"f-1","status":"inProgress","changes":[{"path":"/work/a.rs","kind":{"type":"update","move_path":null},"diff":"@@ -1 +1 @@\n-old\n+new\n"}]}}}"#,
    ));
    let [Event::ToolUsed(tool)] = used.as_slice() else {
        panic!("{used:?}");
    };
    assert_eq!(tool.summary, "/work/a.rs");
    assert!(tool.is_path && tool.is_diff);
    assert_eq!(tool.detail, "update /work/a.rs\n@@ -1 +1 @@\n-old\n+new");

    let asked = said(talk.heard(
        r#"{"id":9,"method":"item/fileChange/requestApproval","params":{"threadId":"t-1","turnId":"u","itemId":"f-1","startedAtMs":1,"reason":null}}"#,
    ));
    let [Event::Asked { request, tool, .. }] = asked.as_slice() else {
        panic!("{asked:?}");
    };
    assert_eq!(request, "codex-9");
    assert_eq!(tool.id, "f-1");
    assert!(tool.detail.contains("+new"), "{}", tool.detail);

    let done = said(talk.heard(
        r#"{"method":"item/completed","params":{"threadId":"t-1","turnId":"u","item":{"type":"fileChange","id":"f-1","status":"completed","changes":[]}}}"#,
    ));
    assert_eq!(
        done,
        [Event::ToolAnswered {
            id: "f-1".to_string(),
            text: "Done.".to_string(),
            failed: false,
        }]
    );
}

#[test]
fn a_change_whose_item_was_not_heard_is_shown_whole() {
    let mut talk = ready();
    let asked = said(talk.heard(
        r#"{"id":10,"method":"item/fileChange/requestApproval","params":{"threadId":"t-1","turnId":"u","itemId":"f-9","grantRoot":"/"}}"#,
    ));
    let [Event::Asked { tool, .. }] = asked.as_slice() else {
        panic!("{asked:?}");
    };
    assert!(
        tool.detail.contains("\"grantRoot\": \"/\""),
        "{}",
        tool.detail
    );
}

#[test]
fn a_leave_to_write_under_a_folder_is_said_over_the_changes() {
    let mut talk = ready();
    talk.heard(
        r#"{"method":"item/started","params":{"threadId":"t-1","turnId":"u","item":{"type":"fileChange","id":"f-2","changes":[{"path":"/tmp/x","kind":{"type":"add"},"diff":"+x"}]}}}"#,
    );
    let asked = said(talk.heard(
        r#"{"id":11,"method":"item/fileChange/requestApproval","params":{"threadId":"t-1","turnId":"u","itemId":"f-2","grantRoot":"/tmp"}}"#,
    ));
    let [Event::Asked { tool, .. }] = asked.as_slice() else {
        panic!("{asked:?}");
    };
    assert!(tool.detail.starts_with('{'), "{}", tool.detail);
    assert!(tool.detail.contains("\"grantRoot\": \"/tmp\""));
    assert!(tool.detail.contains("add /tmp/x\n+x"));
}

#[test]
fn requests_nothing_here_answers_are_refused_at_once() {
    let mut talk = ready();
    for (id, method) in [
        ("1", "item/tool/requestUserInput"),
        ("\"two\"", "item/permissions/requestApproval"),
        ("3", "mcpServer/elicitation/request"),
        ("4", "account/chatgptAuthTokens/refresh"),
        ("5", "applyPatchApproval"),
        ("6", "something/new"),
    ] {
        let done = talk.heard(&format!(
            r#"{{"id":{id},"method":"{method}","params":{{"threadId":"t-1"}}}}"#
        ));
        let refused = written(&done);
        assert_eq!(refused.len(), 1, "{method}");
        assert_eq!(refused[0]["id"], serde_json::from_str::<Value>(id).unwrap());
        assert_eq!(refused[0]["error"]["code"], -32601);
        assert!(said(done).is_empty());
    }
}

#[test]
fn a_question_codex_settled_itself_is_withdrawn() {
    let mut talk = ready();
    talk.heard(
        r#"{"id":12,"method":"item/commandExecution/requestApproval","params":{"threadId":"t-1","turnId":"u","itemId":"c-1","command":"ls"}}"#,
    );
    let resolved =
        r#"{"method":"serverRequest/resolved","params":{"threadId":"t-1","requestId":12}}"#;
    assert_eq!(
        said(talk.heard(resolved)),
        [Event::Withdrawn {
            request: "codex-12".to_string()
        }]
    );
    // Once, and it is no longer answered.
    assert!(said(talk.heard(resolved)).is_empty());
    assert!(talk.answer("codex-12", true).is_empty());
}

#[test]
fn what_is_said_of_another_thread_is_not_the_models() {
    let mut talk = ready();
    assert!(
        talk.heard(
            r#"{"method":"item/agentMessage/delta","params":{"threadId":"agent-7","turnId":"u","itemId":"m-1","delta":"not mine"}}"#
        )
        .is_empty()
    );
    assert!(
        talk.heard(
            r#"{"method":"turn/completed","params":{"threadId":"agent-7","turn":{"id":"u","status":"completed"}}}"#
        )
        .is_empty()
    );
}

#[test]
fn stop_waits_for_the_turn_to_be_known() {
    let mut talk = ready();
    talk.say("go", &[]);
    // Asked for, not yet known: stopped once it is.
    assert!(talk.stop().is_empty());
    let stopped = written(&talk.heard(
        r#"{"id":"norma-turn-3","result":{"turn":{"id":"u-1","items":[],"status":"inProgress"}}}"#,
    ));
    assert_eq!(stopped[0]["method"], "turn/interrupt");
    assert_eq!(
        stopped[0]["params"],
        json!({"threadId": "t-1", "turnId": "u-1"})
    );
    // Known: stopped at once.
    let stopped = written(&talk.stop());
    assert_eq!(stopped[0]["method"], "turn/interrupt");
    let ended = said(talk.heard(
        r#"{"method":"turn/completed","params":{"threadId":"t-1","turn":{"id":"u-1","status":"interrupted","error":null}}}"#,
    ));
    assert_eq!(
        ended,
        [Event::TurnEnded {
            failure: Some("Stopped.".to_string())
        }]
    );
    // With no turn under way there is nothing to stop.
    assert!(talk.stop().is_empty());
}

#[test]
fn stop_before_the_thread_drops_what_waited_and_ends_the_turn() {
    let mut talk = Talk::new(&options());
    talk.begin();
    talk.say("hello", &[]);
    assert_eq!(
        said(talk.stop()),
        [Event::TurnEnded {
            failure: Some("Stopped.".to_string())
        }]
    );
    talk.heard(r#"{"id":"norma-initialize","result":{}}"#);
    // Nothing is sent once the thread is there.
    assert!(written(&talk.heard(THREAD_STARTED)).is_empty());
}

#[test]
fn a_turn_that_fails_says_why() {
    let mut talk = ready();
    talk.say("go", &[]);
    talk.heard(
        r#"{"method":"error","params":{"error":{"message":"reconnecting"},"willRetry":true,"threadId":"t-1","turnId":"u"}}"#,
    );
    talk.heard(
        r#"{"method":"error","params":{"error":{"message":"You've hit your usage limit."},"willRetry":false,"threadId":"t-1","turnId":"u"}}"#,
    );
    let ended = said(talk.heard(
        r#"{"method":"turn/completed","params":{"threadId":"t-1","turn":{"id":"u","status":"failed","error":null}}}"#,
    ));
    assert_eq!(
        ended,
        [Event::TurnEnded {
            failure: Some("You've hit your usage limit.".to_string())
        }]
    );
    // The turn's own error comes first.
    talk.say("again", &[]);
    let ended = said(talk.heard(
        r#"{"method":"turn/completed","params":{"threadId":"t-1","turn":{"id":"u2","status":"failed","error":{"message":"model not found","codexErrorInfo":null}}}}"#,
    ));
    assert_eq!(
        ended,
        [Event::TurnEnded {
            failure: Some("model not found".to_string())
        }]
    );
}

#[test]
fn a_turn_codex_refuses_to_start_ends_and_the_next_is_sent() {
    let mut talk = ready();
    let first = written(&talk.say("one", &[]));
    talk.say("two", &[]);
    let id = first[0]["id"].as_str().unwrap().to_string();
    let done = talk.heard(&format!(
        r#"{{"id":"{id}","error":{{"code":-32600,"message":"unknown model"}}}}"#
    ));
    assert_eq!(
        written(&done)[0]["params"]["input"][0]["text"],
        "two",
        "{done:?}"
    );
    assert_eq!(
        said(done),
        [Event::TurnEnded {
            failure: Some("unknown model".to_string())
        }]
    );
}

#[test]
fn a_codex_that_will_not_greet_ends_with_why() {
    let mut talk = Talk::new(&options());
    talk.begin();
    assert_eq!(
        talk.heard(
            r#"{"id":"norma-initialize","error":{"code":-32603,"message":"not signed in"}}"#
        ),
        [Do::End(
            "Codex could not be started: not signed in".to_string()
        )]
    );
}

#[test]
fn the_other_tools_are_shown_and_answered() {
    let mut talk = ready();
    let used = said(talk.heard(
        r#"{"method":"item/started","params":{"threadId":"t-1","turnId":"u","item":{"type":"mcpToolCall","id":"p-1","server":"docs","tool":"search","status":"inProgress","arguments":{"query":"wrap"}}}}"#,
    ));
    let [Event::ToolUsed(tool)] = used.as_slice() else {
        panic!("{used:?}");
    };
    assert_eq!(
        (tool.name.as_str(), tool.summary.as_str()),
        ("docs: search", "wrap")
    );
    let done = said(talk.heard(
        r#"{"method":"item/completed","params":{"threadId":"t-1","turnId":"u","item":{"type":"mcpToolCall","id":"p-1","server":"docs","tool":"search","status":"completed","result":{"content":[{"type":"text","text":"found"}]},"error":null}}}"#,
    ));
    assert_eq!(
        done,
        [Event::ToolAnswered {
            id: "p-1".to_string(),
            text: "found".to_string(),
            failed: false,
        }]
    );
    let search = said(talk.heard(
        r#"{"method":"item/started","params":{"threadId":"t-1","turnId":"u","item":{"type":"webSearch","id":"w-1","query":"rust wrap"}}}"#,
    ));
    assert!(matches!(&search[..], [Event::ToolUsed(tool)] if tool.summary == "rust wrap"));
}

/// Every line of the tests above, and some odd ones.
const LINES: &[&str] = &[
    MODELS,
    THREAD_STARTED,
    r#"{"method":"turn/started","params":{"threadId":"t-1","turn":{"id":"u-1","items":[],"status":"inProgress"}}}"#,
    r#"{"method":"item/agentMessage/delta","params":{"threadId":"t-1","turnId":"u-1","itemId":"m-1","delta":"é**ü"}}"#,
    r#"{"method":"item/completed","params":{"threadId":"t-1","turnId":"u-1","item":{"type":"agentMessage","id":"m-1","text":"日本"}}}"#,
    r#"{"method":"item/started","params":{"threadId":"t-1","turnId":"u","item":{"type":"fileChange","id":"f-1","changes":[{"path":"/w/ä.rs","kind":{"type":"update","move_path":"/w/b.rs"},"diff":"-a\n+b"}]}}}"#,
    r#"{"id":9,"method":"item/fileChange/requestApproval","params":{"threadId":"t-1","turnId":"u","itemId":"f-1"}}"#,
    r#"{"id":"x","method":"item/commandExecution/requestApproval","params":{"threadId":"t-1","itemId":"c","command":"ls ü"}}"#,
    r#"{"method":"thread/tokenUsage/updated","params":{"threadId":"t-1","tokenUsage":{"total":{"inputTokens":-1,"cachedInputTokens":9999},"last":7}}}"#,
    r#"{"method":"serverRequest/resolved","params":{"threadId":"t-1","requestId":"x"}}"#,
    r#"{"method":"turn/completed","params":{"threadId":"t-1","turn":{"id":"u-1","status":"failed","durationMs":"odd"}}}"#,
    r#"{"id":"norma-thread","error":{"message":5}}"#,
    r#"{"id":null,"result":{}}"#,
    r#"[1,2]"#,
    r#""just text""#,
];

#[test]
fn every_start_of_a_line_is_read() {
    for line in LINES {
        for end in (0..=line.len()).filter(|end| line.is_char_boundary(*end)) {
            let mut talk = ready();
            talk.say("hi", &[]);
            talk.heard(&line[..end]);
        }
    }
}

// ---- Against a stand-in for the program ----

/// A stand-in for Codex: a shell script that answers what it reads as
/// `codex app-server` would.
#[cfg(unix)]
fn stand_in(script: &str) -> Options {
    let mut options = options();
    options.folder = Some(std::env::temp_dir());
    options.program = Some((
        "/bin/sh".to_string(),
        vec!["-c".to_string(), script.to_string()],
    ));
    options
}

#[cfg(unix)]
fn wait_for(
    session: &super::super::Session,
    woken: &mpsc::Receiver<()>,
    mut done: impl FnMut(&[Event]) -> bool,
) -> Vec<Event> {
    let mut events = Vec::new();
    let start = std::time::Instant::now();
    while !done(&events) {
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "waited too long; heard {events:?}"
        );
        woken.recv_timeout(Duration::from_millis(50)).ok();
        events.extend(session.take_events());
    }
    events
}

/// Answers a message with a command that asks leave, then says what it was
/// answered, and ends its turn; and a stop, with an interrupted turn.
#[cfg(unix)]
const STAND_IN: &str = r#"
while IFS= read -r line; do
  case "$line" in
    *'"method":"initialize"'*) echo '{"id":"norma-initialize","result":{"userAgent":"stand-in"}}' ;;
    *'"method":"model/list"'*) echo '{"id":"norma-models-1","result":{"data":[{"id":"gpt-6-luna","model":"gpt-6-luna","displayName":"GPT-6-Luna","description":"","hidden":false,"supportedReasoningEfforts":[]}],"nextCursor":null}}' ;;
    *'"method":"thread/start"'*) echo '{"id":"norma-thread","result":{"thread":{"id":"t-1"},"model":"gpt-6-luna"}}' ;;
    *'"method":"turn/start"'*)
      echo '{"method":"turn/started","params":{"threadId":"t-1","turn":{"id":"u-1","status":"inProgress"}}}'
      echo '{"method":"item/started","params":{"threadId":"t-1","turnId":"u-1","item":{"type":"commandExecution","id":"c-1","command":"ls","status":"inProgress"}}}'
      echo '{"id":0,"method":"item/commandExecution/requestApproval","params":{"threadId":"t-1","turnId":"u-1","itemId":"c-1","command":"ls"}}'
      echo '{"id":"odd-1","method":"item/tool/requestUserInput","params":{"threadId":"t-1"}}' ;;
    *'"error":{"code":-32601'*) echo '{"method":"item/completed","params":{"threadId":"t-1","turnId":"u-1","item":{"type":"agentMessage","id":"m-0","text":"refused odd-1"}}}' ;;
    *'"decision":"accept"'*)
      echo '{"method":"item/completed","params":{"threadId":"t-1","turnId":"u-1","item":{"type":"agentMessage","id":"m-1","text":"allowed"}}}'
      echo '{"method":"turn/completed","params":{"threadId":"t-1","turn":{"id":"u-1","status":"completed"}}}' ;;
    *'"method":"turn/interrupt"'*) echo '{"method":"turn/completed","params":{"threadId":"t-1","turn":{"id":"u-2","status":"interrupted"}}}' ;;
  esac
done
echo 'bye' >&2
"#;

#[cfg(unix)]
#[test]
fn a_conversation_with_the_program() {
    use super::super::Session;
    let (wake, woken) = mpsc::channel();
    let session = Session::start(stand_in(STAND_IN), move || {
        wake.send(()).ok();
    });
    session.send("list the files", &[]);
    let heard = wait_for(&session, &woken, |events| {
        events
            .iter()
            .any(|event| matches!(event, Event::Asked { .. }))
            && events
                .iter()
                .any(|event| matches!(event, Event::Said { .. }))
    });
    assert!(
        heard
            .iter()
            .any(|event| matches!(event, Event::Models(models) if models[0].name == "GPT-6-Luna")),
        "{heard:?}"
    );
    assert!(heard.contains(&Event::Started {
        model: "gpt-6-luna".to_string(),
        conversation: Some("t-1".to_string()),
    }));
    let Some(Event::Asked { request, tool, .. }) = heard
        .iter()
        .find(|event| matches!(event, Event::Asked { .. }))
    else {
        panic!("{heard:?}");
    };
    assert_eq!((request.as_str(), tool.summary.as_str()), ("codex-0", "ls"));
    // What nothing here knows was refused by itself.
    assert!(
        heard.contains(&words("codex-m-0", "refused odd-1")),
        "{heard:?}"
    );

    session.answer("codex-0", true);
    session.answer("codex-0", false);
    let heard = wait_for(&session, &woken, |events| {
        events
            .iter()
            .any(|event| matches!(event, Event::TurnEnded { .. }))
    });
    assert_eq!(
        heard,
        [
            words("codex-m-1", "allowed"),
            Event::TurnEnded { failure: None }
        ]
    );

    // A stop with no turn under way asks nothing of the program; one
    // during a turn interrupts it.
    session.send("again", &[]);
    let heard = wait_for(&session, &woken, |events| {
        events
            .iter()
            .any(|event| matches!(event, Event::Asked { .. }))
    });
    assert!(
        heard
            .iter()
            .any(|event| matches!(event, Event::Started { .. }))
    );
    session.stop();
    let heard = wait_for(&session, &woken, |events| {
        events
            .iter()
            .any(|event| matches!(event, Event::TurnEnded { .. }))
    });
    assert!(
        heard.contains(&Event::TurnEnded {
            failure: Some("Stopped.".to_string())
        }),
        "{heard:?}"
    );
}

#[cfg(unix)]
#[test]
fn a_program_that_ends_says_why() {
    use super::super::Session;
    let (wake, woken) = mpsc::channel();
    let session = Session::start(stand_in("echo 'not signed in' >&2; exit 3"), move || {
        wake.send(()).ok();
    });
    let heard = wait_for(&session, &woken, |events| !events.is_empty());
    assert_eq!(
        heard,
        [Event::Ended {
            why: "not signed in".to_string()
        }]
    );

    let mut options = options();
    options.program = Some(("/no/such/codex".to_string(), Vec::new()));
    let (wake, woken) = mpsc::channel();
    let session = Session::start(options, move || {
        wake.send(()).ok();
    });
    let heard = wait_for(&session, &woken, |events| !events.is_empty());
    assert_eq!(
        heard,
        [Event::Ended {
            why: NOT_INSTALLED.to_string()
        }]
    );
}

#[cfg(unix)]
#[test]
fn a_thread_that_is_gone_ends_the_session_with_why() {
    use super::super::Session;
    let script = r#"while IFS= read -r line; do case "$line" in
      *'"method":"initialize"'*) echo '{"id":"norma-initialize","result":{}}' ;;
      *'"method":"thread/resume"'*) echo '{"id":"norma-thread","error":{"code":-32600,"message":"no rollout found"}}' ;;
    esac; done"#;
    let mut options = stand_in(script);
    options.resume = Some("t-0".to_string());
    let (wake, woken) = mpsc::channel();
    let session = Session::start(options, move || {
        wake.send(()).ok();
    });
    session.send("hello", &[]);
    let heard = wait_for(&session, &woken, |events| {
        events
            .iter()
            .any(|event| matches!(event, Event::Ended { .. }))
    });
    let ended: Vec<&Event> = heard
        .iter()
        .filter(|event| matches!(event, Event::Ended { .. }))
        .collect();
    assert_eq!(
        ended,
        [&Event::Ended {
            why: "no rollout found".to_string()
        }]
    );
}

#[cfg(unix)]
#[test]
fn dropping_the_session_ends_the_program_and_what_it_started() {
    use super::super::Session;
    let folder = std::env::temp_dir().join(format!("norma-codex-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let script = "sh -c 'echo $$ > child.pid; exec sleep 600' & echo $$ > own.pid; while IFS= read -r line; do :; done; exec sleep 600";
    let mut options = stand_in(script);
    options.folder = Some(folder.clone());
    let session = Session::start(options, || {});
    let read = |name: &str| -> Option<i32> {
        std::fs::read_to_string(folder.join(name))
            .ok()?
            .trim()
            .parse()
            .ok()
    };
    let start = std::time::Instant::now();
    let (own, child) = loop {
        if let (Some(own), Some(child)) = (read("own.pid"), read("child.pid")) {
            break (own, child);
        }
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "the program never started"
        );
        thread::sleep(Duration::from_millis(20));
    };
    // SAFETY: asking whether a process is there touches no memory.
    let alive = |pid: i32| unsafe { libc::kill(pid, 0) } == 0;
    assert!(alive(own) && alive(child));
    drop(session);
    let start = std::time::Instant::now();
    while alive(own) || alive(child) {
        assert!(start.elapsed() < Duration::from_secs(20), "still running");
        thread::sleep(Duration::from_millis(20));
    }
    std::fs::remove_dir_all(&folder).ok();
}

#[cfg(unix)]
#[test]
fn the_models_alone_are_asked_of_a_program_that_is_then_ended() {
    // It is never asked for a thread.
    let script = r#"while IFS= read -r line; do case "$line" in
      *'"method":"initialize"'*) echo '{"id":"norma-initialize","result":{}}' ;;
      *'"method":"model/list"'*) echo '{"id":"norma-models-1","result":{"data":[{"id":"gpt-6-luna","model":"gpt-6-luna","displayName":"GPT-6-Luna"}],"nextCursor":null}}' ;;
      *'"method":"thread/'*) echo 'asked for a thread' >&2; exit 1 ;;
    esac; done"#;
    let program = (
        "/bin/sh".to_string(),
        vec!["-c".to_string(), script.to_string()],
    );
    let models = offered(Some(&program)).unwrap();
    assert_eq!(models.len(), 1);
    assert_eq!(models[0].name, "GPT-6-Luna");
    let missing = ("/no/such/codex".to_string(), Vec::new());
    assert!(offered(Some(&missing)).is_err());
}

// ---- The MCP servers ----

/// A talk that only looks after the servers, greeted.
fn for_servers() -> (Talk, Vec<Value>) {
    let mut options = options();
    options.servers = true;
    let mut talk = Talk::new(&options);
    talk.begin();
    let greeted = written(&talk.heard(r#"{"id":"norma-initialize","result":{}}"#));
    (talk, greeted)
}

const SERVERS_PAGE_1: &str = r#"{"id":"norma-mcp-1","result":{"data":[
  {"name":"tracker","authStatus":"bearerToken","runtimeStatus":"connected","pluginId":null,"httpUrl":"https://tracker.example.com/mcp?token=hidden-token","httpOrigin":"https://tracker.example.com","serverInfo":{"name":"Tracker","version":"1"},"tools":{"find":{"name":"find","inputSchema":{}},"file":{"name":"file","inputSchema":{}}},"resources":[],"resourceTemplates":[]},
  {"name":"mail","authStatus":"notLoggedIn","runtimeStatus":"failed","toolsError":"401 at https://mail.example.com?key=hidden","tools":{},"resources":[],"resourceTemplates":[]},
  {"name":"apps","authStatus":"unsupported","runtimeStatus":"disabled","pluginId":"apps@openai-bundled","tools":{},"resources":[],"resourceTemplates":[]}
],"nextCursor":"page-2"}}"#;
const SERVERS_PAGE_2: &str = r#"{"id":"norma-mcp-2","result":{"data":[
  {"name":"slow","authStatus":"unsupported","runtimeStatus":"starting","tools":{},"resources":[],"resourceTemplates":[]},
  {"name":"broken","authStatus":"unsupported","runtimeStatus":null,"toolsError":"it fell over","tools":{},"resources":[],"resourceTemplates":[]},
  {"name":"","authStatus":"unsupported","tools":{}}
],"nextCursor":null}}"#;

fn listed(name: &str, source: &str, status: &str, tools: usize) -> Server {
    Server {
        name: name.to_string(),
        scope: "codex".to_string(),
        source: source.to_string(),
        status: status.to_string(),
        tools,
        toggles: false,
    }
}

#[test]
fn for_the_servers_it_starts_a_thread_kept_nowhere_and_asks_for_no_models() {
    let (mut talk, greeted) = for_servers();
    let methods: Vec<&str> = greeted
        .iter()
        .map(|line| line["method"].as_str().unwrap())
        .collect();
    assert_eq!(methods, ["initialized", "thread/start"]);
    assert_eq!(greeted[1]["params"]["ephemeral"], true);
    assert_eq!(greeted[1]["params"]["cwd"], "/work");
    // Asked before the thread is there, the servers are asked for in it
    // once it is.
    assert!(talk.ask_servers().is_empty());
    let asked = written(&talk.heard(THREAD_STARTED));
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0]["method"], "mcpServerStatus/list");
    assert_eq!(asked[0]["id"], "norma-mcp-1");
    assert_eq!(asked[0]["params"]["threadId"], "t-1");
    assert_eq!(asked[0]["params"]["detail"], "toolsAndAuthOnly");
    // A conversation's thread is kept as ever.
    let mut talk = Talk::new(&options());
    talk.begin();
    let greeted = written(&talk.heard(r#"{"id":"norma-initialize","result":{}}"#));
    assert_eq!(greeted[1]["method"], "model/list");
    assert!(greeted[2]["params"].get("ephemeral").is_none());
}

#[test]
fn the_servers_are_listed_page_after_page_with_nothing_of_how_they_are_reached() {
    let (mut talk, _) = for_servers();
    talk.heard(THREAD_STARTED);
    talk.ask_servers();
    let next = talk.heard(SERVERS_PAGE_1);
    let next = written(&next);
    assert_eq!(next[0]["method"], "mcpServerStatus/list");
    assert_eq!(next[0]["params"]["cursor"], "page-2");
    let heard = said(talk.heard(SERVERS_PAGE_2));
    assert_eq!(
        heard,
        [Event::Servers(Ok(vec![
            listed("tracker", "", "connected", 2),
            listed("mail", "", "needs-auth", 0),
            listed("apps", "plugin", "disabled", 0),
            listed("slow", "", "pending", 0),
            listed("broken", "", "failed", 0),
        ]))]
    );
    let shown = format!("{heard:?}");
    assert!(!shown.contains("hidden"), "{shown}");
    assert!(!shown.contains("example.com"), "{shown}");
    // An answer to a request given up on is nobody's.
    assert!(talk.heard(SERVERS_PAGE_1).is_empty());
    // A refusal is said as why.
    talk.ask_servers();
    let refused =
        said(talk.heard(r#"{"id":"norma-mcp-3","error":{"code":-32603,"message":"no thread"}}"#));
    assert_eq!(refused, [Event::Servers(Err("no thread".to_string()))]);
}

#[test]
fn reaching_a_server_again_reloads_them_all_and_none_is_turned_off_here() {
    let (mut talk, _) = for_servers();
    talk.heard(THREAD_STARTED);
    let reload = written(&talk.change_server("norma-mcpset-1", "mail", Change::Reconnect));
    assert_eq!(reload[0]["method"], "config/mcpServer/reload");
    assert_eq!(reload[0]["id"], "norma-mcpset-1");
    assert!(reload[0]["params"].is_null());
    assert_eq!(
        said(talk.heard(r#"{"id":"norma-mcpset-1","result":{}}"#)),
        [Event::ServerChanged {
            request: "norma-mcpset-1".to_string(),
            done: Ok(())
        }]
    );
    assert_eq!(
        said(talk.heard(r#"{"id":"norma-mcpset-2","error":{"code":1,"message":"bad config"}}"#)),
        [Event::ServerChanged {
            request: "norma-mcpset-2".to_string(),
            done: Err("bad config".to_string())
        }]
    );
    for change in [Change::Enable, Change::Disable] {
        let done = talk.change_server("norma-mcpset-3", "mail", change);
        assert!(written(&done).is_empty());
        assert!(matches!(
            &said(done)[..],
            [Event::ServerChanged { request, done: Err(_) }] if request == "norma-mcpset-3"
        ));
    }
    // Before Codex has answered its greeting, nothing is sent.
    let mut talk = Talk::new(&options());
    talk.begin();
    let done = talk.change_server("norma-mcpset-1", "mail", Change::Reconnect);
    assert!(written(&done).is_empty());
}

#[test]
fn signing_in_gives_the_page_then_hears_it_come_back_and_reaches_them_again() {
    let (mut talk, _) = for_servers();
    talk.heard(THREAD_STARTED);
    let asked = written(&talk.change_server("norma-mcpauth-1", "mail", Change::SignIn));
    assert_eq!(asked[0]["method"], "mcpServer/oauth/login");
    assert_eq!(asked[0]["params"]["name"], "mail");
    assert_eq!(
        said(talk.heard(
            r#"{"id":"norma-mcpauth-1","result":{"authorizationUrl":"https://auth.example.com/start","loginId":"l-1"}}"#
        )),
        [Event::ServerSignIn(Ok(SignIn {
            url: Some("https://auth.example.com/start".to_string()),
            hears: true
        }))]
    );
    // Another attempt's end, or another server's, is not this one's.
    assert!(
        talk.heard(r#"{"method":"mcpServer/oauthLogin/completed","params":{"name":"mail","loginId":"l-0","success":true}}"#)
            .is_empty()
    );
    assert!(
        talk.heard(r#"{"method":"mcpServer/oauthLogin/completed","params":{"name":"other","success":true}}"#)
            .is_empty()
    );
    // Signed in: the servers are reached again, and then it is done.
    let reload = written(&talk.heard(
        r#"{"method":"mcpServer/oauthLogin/completed","params":{"name":"mail","loginId":"l-1","success":true}}"#,
    ));
    assert_eq!(reload[0]["method"], "config/mcpServer/reload");
    assert_eq!(reload[0]["id"], "norma-mcpauth-1-reload");
    assert_eq!(
        said(talk.heard(r#"{"id":"norma-mcpauth-1-reload","result":{}}"#)),
        [Event::ServerChanged {
            request: "norma-mcpauth-1".to_string(),
            done: Ok(())
        }]
    );

    // Given up in the browser: why is said by the key of the sign-in.
    talk.change_server("norma-mcpauth-2", "mail", Change::SignIn);
    talk.heard(r#"{"id":"norma-mcpauth-2","result":{"authorizationUrl":"https://auth.example.com/again"}}"#);
    assert_eq!(
        said(talk.heard(
            r#"{"method":"mcpServer/oauthLogin/completed","params":{"name":"mail","success":false,"error":"denied"}}"#
        )),
        [Event::ServerChanged {
            request: "norma-mcpauth-2".to_string(),
            done: Err("denied".to_string())
        }]
    );
    // One that can't be signed in to says why.
    talk.change_server("norma-mcpauth-3", "local", Change::SignIn);
    assert_eq!(
        said(talk.heard(
            r#"{"id":"norma-mcpauth-3","error":{"code":1,"message":"OAuth not supported"}}"#
        )),
        [Event::ServerSignIn(Err("OAuth not supported".to_string()))]
    );
}

#[test]
fn every_start_of_an_answer_about_servers_is_read() {
    for line in [SERVERS_PAGE_1, SERVERS_PAGE_2] {
        let line = line.replace('\n', "");
        for end in (0..=line.len()).filter(|end| line.is_char_boundary(*end)) {
            let (mut talk, _) = for_servers();
            talk.heard(THREAD_STARTED);
            talk.ask_servers();
            talk.heard(&line[..end]);
        }
    }
}

#[test]
fn codex_chat_roles_follow_the_saved_setup() {
    use crate::orchestration::{Pick, Setup, Slot};
    let mut setup = Setup::default();
    let mut chat = options();
    chat.reviewer = true;
    let fallback = roles(&chat).unwrap();
    assert_eq!(fallback.len(), 1);
    assert_eq!(fallback[0].work, Work::Review);
    setup.set_codex_agent_slot(Work::Simple, Slot::Nothing);
    setup.set_codex_agent_slot(
        Work::Review,
        Slot::Model(Pick {
            id: "chosen".into(),
            name: "Chosen".into(),
            effort: Some("high".into()),
            provider: Provider::Codex,
        }),
    );
    assert!(setup.codex_roles().is_empty());
    setup.set_codex_agents(true);
    let saved = Setup::from_json(&setup.to_json());
    assert_eq!(setup, saved);
    chat.codex_roles = saved.codex_roles();
    let configured = roles(&chat).unwrap();
    assert_eq!(configured.len(), 4);
    for role in configured {
        assert_ne!(role.work, Work::Simple);
        let text = std::fs::read_to_string(role.file.path()).unwrap();
        assert_eq!(
            text.contains("sandbox_mode = \"read-only\""),
            matches!(role.work, Work::Look | Work::Review)
        );
        assert_eq!(
            text.contains("model = \"chosen\""),
            role.work == Work::Review
        );
        // Its effort as Codex's own key, only where one was chosen.
        assert_eq!(
            text.contains("model_reasoning_effort = \"high\""),
            role.work == Work::Review
        );
        assert_eq!(
            text.contains("model_reasoning_effort"),
            role.work == Work::Review
        );
    }
}

#[test]
fn parallel_agents_keep_separate_rows_and_transcripts() {
    use crate::agent::agents::{Agents, State};
    let mut talk = ready();
    let mut agents = Agents::default();
    let mut tab = Vec::new();
    let mut receive = |item: Value, agents: &mut Agents| {
        let line = json!({"method":"item/completed","params":{"threadId":"t-1","item":item}});
        for event in said(talk.heard(&line.to_string())) {
            agents.hear(&event, std::time::Instant::now());
            match event {
                Event::Subagent { tool, event } => match *event {
                    Event::Told { text } | Event::Said { text, .. } => tab.push((tool, text)),
                    _ => panic!("unexpected agent event"),
                },
                Event::AgentStarted { .. }
                | Event::AgentModel { .. }
                | Event::AgentEnded { .. } => (),
                _ => panic!("child event leaked into the parent"),
            }
        }
    };
    for id in ["one", "two"] {
        receive(
            json!({"type":"subAgentActivity","id":format!("activity-{id}"),"kind":"started","agentThreadId":id,"agentPath":format!("/root/{id}"),"model":"resolved"}),
            &mut agents,
        );
        receive(
            json!({"type":"collabAgentToolCall","id":format!("spawn-{id}"),"tool":"spawnAgent","status":"completed","receiverThreadIds":[id],"prompt":format!("ask {id}"),"model":"requested","agentsStates":{(id):{"status":"running"}}}),
            &mut agents,
        );
    }
    assert_eq!(agents.live(), 2);
    assert_eq!(
        agents.get("one").unwrap().model.as_deref(),
        Some("resolved")
    );
    receive(
        json!({"type":"subAgentActivity","id":"finished","kind":"completed","agentThreadId":"two","agentPath":"/root/two"}),
        &mut agents,
    );
    assert_eq!(agents.live(), 1);
    let wait = json!({"type":"collabAgentToolCall","id":"wait","tool":"wait","receiverThreadIds":["two","one"],"agentsStates":{"two":{"status":"completed","message":"done"},"one":{"status":"errored","message":"failed"}}});
    receive(wait.clone(), &mut agents);
    receive(wait, &mut agents);
    assert_eq!(agents.live(), 0);
    assert_eq!(agents.get("two").unwrap().state, State::Done);
    assert_eq!(agents.get("one").unwrap().state, State::Failed);
    assert_eq!(
        tab,
        [
            ("one".into(), "ask one".into()),
            ("two".into(), "ask two".into()),
            ("two".into(), "done".into()),
            ("one".into(), "failed".into())
        ]
    );
}

#[test]
fn a_config_that_limits_agents_itself_is_told() {
    assert!(!limits_agents(""));
    assert!(!limits_agents(
        "model = \"gpt\"\n[agents.norma-look]\ndescription = \"x\"\n"
    ));
    assert!(!limits_agents("# max_threads = 2\n"));
    assert!(limits_agents("[agents]\nmax_threads = 2\n"));
    assert!(limits_agents(
        "agents.max_concurrent_threads_per_session = 8\n"
    ));
}

/// A Codex one-off: its message waits for the thread, its words come
/// back, and it is started read only, never asking.
#[cfg(unix)]
#[test]
fn a_one_off_of_codex() {
    let script = r#"
case "$*" in *'sandbox_mode="read-only"'*'approval_policy="never"'*) said='read only' ;; *) said='asks' ;; esac
while IFS= read -r line; do
  case "$line" in
    *'"method":"initialize"'*) echo '{"id":"norma-initialize","result":{"userAgent":"stand-in"}}' ;;
    *'"method":"model/list"'*) echo '{"id":"norma-models-1","result":{"data":[],"nextCursor":null}}' ;;
    *'"method":"thread/start"'*) echo '{"id":"norma-thread","result":{"thread":{"id":"t-1"},"model":"gpt-6-luna"}}' ;;
    *'"method":"turn/start"'*)
      echo '{"method":"turn/started","params":{"threadId":"t-1","turn":{"id":"u-1","status":"inProgress"}}}'
      echo '{"method":"item/completed","params":{"threadId":"t-1","turnId":"u-1","item":{"type":"agentMessage","id":"m-1","text":"'"$said"'"}}}'
      echo '{"method":"turn/completed","params":{"threadId":"t-1","turn":{"id":"u-1","status":"completed"}}}' ;;
  esac
done
"#;
    let options = crate::agent::once_options(
        Provider::Codex,
        None,
        None,
        Some((
            "/bin/sh".to_string(),
            vec!["-c".to_string(), script.to_string()],
        )),
        None,
    );
    let said = crate::agent::ask_once(
        options,
        "Draft it.",
        Duration::from_secs(20),
        &std::sync::atomic::AtomicBool::new(false),
    );
    assert_eq!(said.as_deref(), Ok("read only"));
}
