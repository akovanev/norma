//! A question asked of a model once, away from any conversation: a
//! session of its own is started, told the prompt, and dropped as soon as
//! its turn ends (which ends its program). What it said is the answer.
//! Nothing it would use is allowed: every question it asks is refused.
//! Blocking, for a thread of its own.

use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

use super::{Event, Options, Provider, Session};

/// How long a one-off of Claude Code's or Codex's is given.
pub const ONCE_TIME: Duration = Duration::from_secs(180);

/// How often a one-off looks whether it was cancelled while nothing comes.
const LOOK: Duration = Duration::from_millis(100);

/// What a one-off of `provider` is started with: Claude Code in the temp
/// folder, with no tools, no MCP server and no record of the session kept;
/// Codex in the temp folder, read only and never asking (it can't be told
/// to use no tools); Ollama with no folder, so with no tools and nothing
/// said of one. The orchestrator's conversation asks Claude Code, on the
/// model that plans for it. `program` and `host` stand in for the real
/// ones, for tests.
pub fn once_options(
    provider: Provider,
    model: Option<String>,
    effort: Option<String>,
    program: Option<(String, Vec<String>)>,
    host: Option<String>,
) -> Options {
    let provider = match provider {
        Provider::Orchestrator => Provider::Claude,
        other => other,
    };
    let mut options = Options::new(provider);
    options.model = model;
    options.program = program;
    options.host = host;
    let temp: PathBuf = std::env::temp_dir();
    match provider {
        Provider::Claude => {
            options.effort = effort;
            options.folder = Some(temp);
            options.tools = Some(String::new());
            options.no_session = true;
        }
        Provider::Codex => {
            options.effort = effort;
            options.folder = Some(temp);
            options.read_only = true;
        }
        Provider::Ollama | Provider::Orchestrator => {}
    }
    options
}

/// Asks the model of `options` `prompt` once and gives back all it said,
/// its blocks in order, with a blank line between; or why not: the turn
/// failed (with its words), the program ended first, it said nothing, it
/// was still at it after `deadline`, or `cancelled` was set. Every
/// question it asks is refused. The session is dropped before this
/// returns, and its program with it.
pub fn ask_once(
    options: Options,
    prompt: &str,
    deadline: Duration,
    cancelled: &AtomicBool,
) -> Result<String, String> {
    let (wake, woken) = mpsc::channel();
    let session = Session::start(options, move || {
        wake.send(()).ok();
    });
    session.send(prompt, &[]);
    let until = Instant::now() + deadline;
    let mut blocks: Vec<(String, String)> = Vec::new();
    let words = |blocks: &[(String, String)]| {
        blocks
            .iter()
            .map(|(_, text)| text.trim())
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n")
    };
    loop {
        for event in session.take_events() {
            match event {
                Event::Said { block, text } => {
                    match blocks.iter_mut().find(|(kept, _)| *kept == block) {
                        Some((_, kept)) => *kept = text,
                        None => blocks.push((block, text)),
                    }
                }
                Event::Asked { request, .. } => session.answer(&request, false),
                Event::TurnEnded { failure: None } => {
                    let said = words(&blocks);
                    return if said.is_empty() {
                        Err("It said nothing.".to_string())
                    } else {
                        Ok(said)
                    };
                }
                Event::TurnEnded { failure: Some(why) } => {
                    let said = words(&blocks);
                    return Err(if said.is_empty() {
                        why
                    } else {
                        format!("{why}\n\n{said}")
                    });
                }
                Event::Ended { why } => {
                    return Err(if why.trim().is_empty() {
                        "It ended before it answered.".to_string()
                    } else {
                        why
                    });
                }
                _ => {}
            }
        }
        if cancelled.load(Ordering::SeqCst) {
            return Err("Cancelled.".to_string());
        }
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err("It took too long.".to_string());
        }
        // Woken by news, or to look at the clock and whether it was
        // cancelled.
        woken.recv_timeout(left.min(LOOK)).ok();
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn stand_in(script: &str) -> Options {
        once_options(
            Provider::Claude,
            None,
            None,
            Some((
                "/bin/sh".to_string(),
                vec!["-c".to_string(), script.to_string()],
            )),
            None,
        )
    }

    static NOT: AtomicBool = AtomicBool::new(false);

    #[test]
    fn a_one_off_of_claude_code_has_no_tools_and_keeps_nothing() {
        let options = once_options(
            Provider::Orchestrator,
            Some("haiku".to_string()),
            Some("low".to_string()),
            None,
            None,
        );
        assert_eq!(options.provider, Provider::Claude);
        assert_eq!(options.tools.as_deref(), Some(""));
        assert!(options.no_session && options.resume.is_none() && options.agents.is_none());
        assert_eq!(options.folder, Some(std::env::temp_dir()));
        assert_eq!(options.effort.as_deref(), Some("low"));
        let ollama = once_options(
            Provider::Ollama,
            Some("qwen".into()),
            Some("x".into()),
            None,
            None,
        );
        assert!(ollama.folder.is_none() && ollama.history.is_empty() && ollama.effort.is_none());
        let codex = once_options(Provider::Codex, None, None, None, None);
        assert!(codex.read_only);
        assert_eq!(codex.folder, Some(std::env::temp_dir()));
    }

    #[test]
    fn the_words_come_back() {
        // Says a word, then its arguments, in two blocks.
        let script = r#"
while IFS= read -r line; do
  case "$line" in
    *'"type":"user"'*)
      echo '{"type":"assistant","message":{"id":"m1","content":[{"type":"text","text":"Whole"}]}}'
      echo '{"type":"assistant","message":{"id":"m2","content":[{"type":"text","text":"'"$*"'"}]}}'
      echo '{"type":"result","subtype":"success","is_error":false}' ;;
  esac
done
"#;
        let said = ask_once(stand_in(script), "Draft it.", Duration::from_secs(20), &NOT).unwrap();
        let (first, args) = said.split_once("\n\n").unwrap();
        assert_eq!(first, "Whole");
        assert!(args.contains("--tools  --strict-mcp-config"), "{args}");
        assert!(args.contains("--no-session-persistence"), "{args}");
    }

    #[test]
    fn words_that_come_in_pieces_come_back_once() {
        // As Claude Code streams an answer, then says it whole.
        let script = r#"
while IFS= read -r line; do
  case "$line" in
    *'"type":"user"'*)
      echo '{"type":"stream_event","event":{"type":"message_start","message":{"id":"m1"}}}'
      echo '{"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}}'
      echo '{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"One, two"}}}'
      echo '{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":" three"}}}'
      echo '{"type":"assistant","message":{"id":"m1","content":[{"type":"text","text":"One, two three"}]}}'
      echo '{"type":"result","subtype":"success","is_error":false}' ;;
  esac
done
"#;
        assert_eq!(
            ask_once(stand_in(script), "x", Duration::from_secs(20), &NOT).as_deref(),
            Ok("One, two three")
        );
    }

    #[test]
    fn a_question_is_refused() {
        let script = r#"
while IFS= read -r line; do
  case "$line" in
    *'"type":"user"'*) echo '{"type":"control_request","request_id":"ask-1","request":{"subtype":"can_use_tool","tool_name":"Bash","input":{"command":"ls"},"tool_use_id":"t1"}}' ;;
    *'"behavior":"deny"'*) echo '{"type":"assistant","message":{"id":"m1","content":[{"type":"text","text":"refused"}]}}'; echo '{"type":"result","subtype":"success","is_error":false}' ;;
    *'"behavior":"allow"'*) echo '{"type":"assistant","message":{"id":"m1","content":[{"type":"text","text":"allowed"}]}}'; echo '{"type":"result","subtype":"success","is_error":false}' ;;
  esac
done
"#;
        assert_eq!(
            ask_once(stand_in(script), "x", Duration::from_secs(20), &NOT).as_deref(),
            Ok("refused")
        );
    }

    #[test]
    fn a_hang_takes_too_long_and_a_cancel_stops_it() {
        let started = Instant::now();
        assert_eq!(
            ask_once(
                stand_in("cat >/dev/null"),
                "x",
                Duration::from_millis(300),
                &NOT
            ),
            Err("It took too long.".to_string())
        );
        assert!(started.elapsed() < Duration::from_secs(10));
        let cancelled = AtomicBool::new(true);
        assert_eq!(
            ask_once(
                stand_in("cat >/dev/null"),
                "x",
                Duration::from_secs(60),
                &cancelled
            ),
            Err("Cancelled.".to_string())
        );
    }

    #[test]
    fn an_early_end_or_a_failed_turn_is_an_error() {
        assert_eq!(
            ask_once(
                stand_in("echo 'not signed in' >&2; exit 3"),
                "x",
                Duration::from_secs(20),
                &NOT
            ),
            Err("not signed in".to_string())
        );
        let failing = r#"
while IFS= read -r line; do
  case "$line" in
    *'"type":"user"'*) echo '{"type":"result","subtype":"error_during_execution","is_error":true,"errors":["overloaded"]}' ;;
  esac
done
"#;
        assert_eq!(
            ask_once(stand_in(failing), "x", Duration::from_secs(20), &NOT),
            Err("overloaded".to_string())
        );
    }
}
