//! How much of their limits the user has used with a provider, as its own
//! program says: Claude Code by its `/usage`, which it answers itself
//! (no model is asked, no tokens are spent), and Codex by
//! `account/rateLimits/read` of its `app-server`. Ollama has no limits.
//!
//! Only what is shown is read: the name of each window, how much of it is
//! used and when it starts again. No credentials are read, and no API of
//! a provider's is called here; each program asks its own. Knows nothing
//! about the UI.

use std::{
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use serde_json::{Value, json};

use super::{Provider, claude, codex};

/// How long a program is given to say what it has used: it starts, and
/// asks over the network.
const TIME: Duration = Duration::from_secs(20);
/// The keys of the requests to Codex.
const INITIALIZE: &str = "norma-usage-initialize";
const LIMITS: &str = "norma-usage-limits";

/// One window of a limit: `5h`, `Current week (all models)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Limit {
    /// What it is called: as Claude Code says it (`Current session`), or
    /// from how long Codex says its window is (`5h`, `week`, `month`).
    pub label: String,
    /// How much of it is used, 0 to 100.
    pub used_percent: u32,
    /// When it starts again, in words: as Claude Code says it (`Dec 25
    /// at 4am (Europe/Copenhagen)`), or how long from when it was read
    /// for Codex (`in 2h 05m`).
    pub resets: Option<String>,
    /// When it starts again, in seconds since 1970, where the provider
    /// says so as a time (Codex).
    pub resets_at: Option<u64>,
}

impl Limit {
    /// What is said of it on one line: `5h: 12% used · resets in 2h 05m`.
    pub fn line(&self) -> String {
        let mut line = format!("{}: {}% used", self.label, self.used_percent);
        if let Some(resets) = self.resets_now() {
            line.push_str(" · resets ");
            line.push_str(&resets);
        }
        line
    }

    /// When it resets, said as of now: from `resets_at` where the
    /// provider gave a time (so it does not go stale as it is shown),
    /// else as the provider wrote it.
    pub fn resets_now(&self) -> Option<String> {
        match self.resets_at {
            Some(at) => Some(time_until(at, now())),
            None => self.resets.clone(),
        }
    }
}

/// What is known of a provider's limits.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Usage {
    /// Not asked, or not installed.
    #[default]
    Unknown,
    /// Each window, in the order the provider says them.
    Known(Vec<Limit>),
    /// Asked, and there is nothing to show: why (signed out, a key that
    /// has no such limits, no answer in time).
    Unavailable(String),
}

/// What is known of the limits of each provider that has them.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Usages {
    pub claude: Usage,
    pub codex: Usage,
}

impl Usages {
    /// Of `provider`. Ollama and the orchestrator have no limits.
    pub fn of(&self, provider: Provider) -> &Usage {
        match provider {
            Provider::Claude => &self.claude,
            Provider::Codex => &self.codex,
            Provider::Ollama | Provider::Orchestrator => &Usage::Unknown,
        }
    }

    pub fn set(&mut self, provider: Provider, usage: Usage) {
        match provider {
            Provider::Claude => self.claude = usage,
            Provider::Codex => self.codex = usage,
            Provider::Ollama | Provider::Orchestrator => {}
        }
    }
}

/// Whether `provider` has limits that can be asked here.
pub fn has_limits(provider: Provider) -> bool {
    matches!(provider, Provider::Claude | Provider::Codex)
}

// ---- Claude Code ----

/// What Claude Code's `/usage` says, read from its lines that start
/// `Current …: N% used`: the label, the percent, and what follows
/// `resets`. A text with no such line (a key, an error) is unavailable,
/// with its first line as why.
pub fn read_claude_usage(text: &str) -> Usage {
    let limits: Vec<Limit> = text.lines().filter_map(claude_line).collect();
    if !limits.is_empty() {
        return Usage::Known(limits);
    }
    let why = text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("Claude Code said nothing of its limits.");
    Usage::Unavailable(why.to_string())
}

/// One line of `/usage`: `Current week (all models): 53% used · day 4 of
/// 7 · resets Dec 25 at 4am (Europe/Copenhagen)`.
fn claude_line(line: &str) -> Option<Limit> {
    let line = line.trim();
    if !line.starts_with("Current ") {
        return None;
    }
    // At the first `: `, not the colon of a time (`7:20pm`).
    let (label, rest) = line.split_once(": ")?;
    let mut parts = rest.split(" · ").map(str::trim);
    let used = parts.next()?.strip_suffix("used")?.trim_end();
    let used = used.strip_suffix('%')?.trim();
    let used_percent = percent(used.parse::<f64>().ok()?);
    let resets = parts
        .find_map(|part| part.strip_prefix("resets"))
        .map(str::trim)
        .filter(|resets| !resets.is_empty())
        .map(str::to_string);
    Some(Limit {
        label: label.trim().to_string(),
        used_percent,
        resets,
        resets_at: None,
    })
}

fn percent(value: f64) -> u32 {
    if value.is_finite() {
        value.round().clamp(0., 100.) as u32
    } else {
        0
    }
}

/// The message that asks for `/usage`, as Claude Code's streaming JSON
/// takes one.
fn usage_message() -> String {
    json!({
        "type": "user",
        "message": {"role": "user", "content": [{"type": "text", "text": "/usage"}]},
    })
    .to_string()
}

/// The text of a `result` line, if `line` is one.
fn result_text(line: &str) -> Option<Result<String, String>> {
    let said: Value = serde_json::from_str(line).ok()?;
    if said.get("type").and_then(Value::as_str) != Some("result") {
        return None;
    }
    let text = said
        .get("result")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    if said.get("is_error").and_then(Value::as_bool) == Some(true) {
        let why = text.lines().map(str::trim).find(|line| !line.is_empty());
        return Some(Err(why
            .unwrap_or("Claude Code could not say its limits.")
            .to_string()));
    }
    Some(Ok(text))
}

/// Asks the Claude Code at `program` for its `/usage`, away from any
/// folder of the user's. Blocking.
pub fn look_claude(program: &Path) -> Usage {
    let mut command = Command::new(program);
    command.args([
        "--print",
        "--verbose",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        // None of the user's MCP servers, no tools, and no session kept:
        // `/usage` is answered by Claude Code itself (tried with 2.1.353).
        "--strict-mcp-config",
        "--no-session-persistence",
        "--tools",
        "",
    ]);
    let Some(mut running) = Running::start(command) else {
        return Usage::Unavailable("Claude Code could not be started.".to_string());
    };
    if !running.write(&usage_message()) {
        return Usage::Unavailable("Claude Code could not be asked.".to_string());
    }
    let deadline = Instant::now() + TIME;
    while let Some(line) = running.next_line(deadline) {
        match result_text(&line) {
            Some(Ok(text)) => return read_claude_usage(&text),
            Some(Err(why)) => return Usage::Unavailable(why),
            None => {}
        }
    }
    Usage::Unavailable("Claude Code did not say its limits in time.".to_string())
}

// ---- Codex ----

/// What a window that lasts `minutes` is called: `5h`, `week`, `month`,
/// else in hours or days.
pub fn window_label(minutes: u64) -> String {
    const HOUR: u64 = 60;
    const DAY: u64 = 24 * HOUR;
    match minutes {
        0 => "limit".to_string(),
        10080 => "week".to_string(),
        // 28 to 31 days.
        40320..=44640 => "month".to_string(),
        _ if minutes.is_multiple_of(DAY) => format!("{}d", minutes / DAY),
        _ if minutes.is_multiple_of(HOUR) => format!("{}h", minutes / HOUR),
        _ if minutes > DAY => format!("{}d", (minutes + DAY / 2) / DAY),
        _ if minutes > HOUR => format!("{}h", (minutes + HOUR / 2) / HOUR),
        _ => format!("{minutes}m"),
    }
}

/// How long from `now` to `at` (seconds since 1970), in words: `in 2h
/// 05m`, `in 3d 4h`, `now`.
fn time_until(at: u64, now: u64) -> String {
    let seconds = at.saturating_sub(now);
    let minutes = seconds.div_ceil(60);
    match minutes {
        0 => "now".to_string(),
        1..=59 => format!("in {minutes}m"),
        60..=1439 => format!("in {}h {:02}m", minutes / 60, minutes % 60),
        _ => format!("in {}d {}h", minutes / 1440, minutes % 1440 / 60),
    }
}

/// The windows of one of Codex's snapshots of its limits
/// (`RateLimitSnapshot`: `primary`, `secondary`), named after `bucket`
/// when there is one.
fn snapshot_limits(snapshot: &Value, bucket: Option<&str>, now: u64) -> Vec<Limit> {
    ["primary", "secondary"]
        .into_iter()
        .filter_map(|which| {
            let window = snapshot.get(which).filter(|window| window.is_object())?;
            let used = window.get("usedPercent").and_then(Value::as_f64)?;
            let minutes = window
                .get("windowDurationMins")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let resets_at = window.get("resetsAt").and_then(Value::as_u64);
            let label = window_label(minutes);
            Some(Limit {
                label: match bucket {
                    Some(bucket) => format!("{bucket} · {label}"),
                    None => label,
                },
                used_percent: percent(used),
                resets: resets_at.map(|at| time_until(at, now)),
                resets_at,
            })
        })
        .collect()
}

/// What Codex answers `account/rateLimits/read` with
/// (`GetAccountRateLimitsResponse`), read as it was `now` (seconds since
/// 1970): the buckets of `rateLimitsByLimitId` where there are any (each
/// named by its `limitName` or id when there are several), else the one
/// of `rateLimits`. One with no window is unavailable.
pub fn read_codex_limits(result: &Value, now: u64) -> Usage {
    let mut limits = Vec::new();
    let buckets = result
        .get("rateLimitsByLimitId")
        .and_then(Value::as_object)
        .filter(|buckets| !buckets.is_empty());
    match buckets {
        Some(buckets) => {
            let named = buckets.len() > 1;
            // The one `rateLimits` mirrors first, then the rest by id.
            let first = result
                .get("rateLimits")
                .and_then(|limits| limits.get("limitId"))
                .and_then(Value::as_str);
            let mut ids: Vec<&String> = buckets.keys().collect();
            ids.sort_by_key(|id| (Some(id.as_str()) != first, id.to_string()));
            for id in ids {
                let snapshot = &buckets[id];
                let name = snapshot
                    .get("limitName")
                    .and_then(Value::as_str)
                    .filter(|name| !name.trim().is_empty())
                    .unwrap_or(id);
                limits.extend(snapshot_limits(snapshot, named.then_some(name), now));
            }
        }
        None => {
            if let Some(snapshot) = result.get("rateLimits") {
                limits.extend(snapshot_limits(snapshot, None, now));
            }
        }
    }
    if limits.is_empty() {
        Usage::Unavailable("Codex said no limits.".to_string())
    } else {
        Usage::Known(limits)
    }
}

/// What one line of Codex's answers says to the asking: `None` to go on.
fn codex_heard(line: &str, now: u64) -> Option<Heard> {
    let said: Value = serde_json::from_str(line).ok()?;
    let id = said.get("id").and_then(Value::as_str)?;
    if let Some(error) = said.get("error") {
        let why = error
            .get("message")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|why| !why.is_empty())
            .unwrap_or("Codex refused it.");
        return Some(Heard::Done(Usage::Unavailable(why.to_string())));
    }
    match id {
        INITIALIZE => Some(Heard::Greeted),
        LIMITS => Some(Heard::Done(read_codex_limits(
            said.get("result").unwrap_or(&Value::Null),
            now,
        ))),
        _ => None,
    }
}

enum Heard {
    Greeted,
    Done(Usage),
}

fn request(id: &str, method: &str, params: Value) -> String {
    json!({"id": id, "method": method, "params": params}).to_string()
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// Asks the Codex at `program` for its limits, away from any folder of
/// the user's: `initialize`, then `account/rateLimits/read`. No thread
/// is started. Blocking.
pub fn look_codex(program: &Path) -> Usage {
    let mut command = Command::new(program);
    command.arg("app-server");
    let Some(mut running) = Running::start(command) else {
        return Usage::Unavailable("Codex could not be started.".to_string());
    };
    let greeting = request(
        INITIALIZE,
        "initialize",
        json!({
            "clientInfo": {
                "name": "norma",
                "title": "Norma",
                "version": env!("CARGO_PKG_VERSION"),
            },
            "capabilities": null,
        }),
    );
    if !running.write(&greeting) {
        return Usage::Unavailable("Codex could not be asked.".to_string());
    }
    let deadline = Instant::now() + TIME;
    while let Some(line) = running.next_line(deadline) {
        match codex_heard(&line, now()) {
            Some(Heard::Greeted) => {
                let asked = running.write(&json!({"method": "initialized"}).to_string())
                    && running.write(&request(
                        LIMITS,
                        "account/rateLimits/read",
                        json!({"excludeResetCreditDetails": true}),
                    ));
                if !asked {
                    return Usage::Unavailable("Codex could not be asked.".to_string());
                }
            }
            Some(Heard::Done(usage)) => return usage,
            None => {}
        }
    }
    Usage::Unavailable("Codex did not say its limits in time.".to_string())
}

// ---- Both ----

/// Asks `provider`'s program, if it is installed, for its limits. One
/// that is not installed, or has none, is not known. Blocking.
pub fn look_one(provider: Provider) -> Usage {
    match provider {
        Provider::Claude => claude::find().map_or(Usage::Unknown, |program| look_claude(&program)),
        Provider::Codex => codex::find().map_or(Usage::Unknown, |program| look_codex(&program)),
        Provider::Ollama | Provider::Orchestrator => Usage::Unknown,
    }
}

/// Asks each program that is installed for its limits, both at once.
/// Blocking.
pub fn look() -> Usages {
    let claude = thread::spawn(|| look_one(Provider::Claude));
    let codex = look_one(Provider::Codex);
    Usages {
        claude: claude.join().unwrap_or_default(),
        codex,
    }
}

// ---- A program asked ----

/// A program started in the temp folder in a process group of its own,
/// its lines read on a thread; ended with all it started when dropped.
struct Running {
    child: Child,
    lines: mpsc::Receiver<String>,
}

impl Running {
    fn start(mut command: Command) -> Option<Self> {
        command
            .current_dir(std::env::temp_dir())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = command.spawn().ok()?;
        let output = child.stdout.take()?;
        let (send, lines) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                if send.send(line).is_err() {
                    return;
                }
            }
        });
        Some(Self { child, lines })
    }

    /// Writes `line` and a line break; whether it was written.
    fn write(&mut self, line: &str) -> bool {
        let Some(input) = self.child.stdin.as_mut() else {
            return false;
        };
        input
            .write_all(line.as_bytes())
            .and_then(|()| input.write_all(b"\n"))
            .and_then(|()| input.flush())
            .is_ok()
    }

    /// The next line it writes, if one comes before `deadline` and it has
    /// not ended.
    fn next_line(&mut self, deadline: Instant) -> Option<String> {
        let left = deadline.checked_duration_since(Instant::now())?;
        self.lines.recv_timeout(left).ok()
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        claude::end(self.child.id());
        self.child.kill().ok();
        self.child.wait().ok();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const USAGE: &str = "You are currently using your subscription to power your Claude Code usage

Current session: 5% used · 46m of 5h · resets Dec 21 at 7:20pm (Europe/Copenhagen)
Current week (all models): 53% used · day 4 of 7 · resets Dec 25 at 4am (Europe/Copenhagen)
Current week (Fable): 37% used · resets Dec 25 at 4am (Europe/Copenhagen)

What's contributing to your usage?
Current tasks: many
";

    fn limit(label: &str, used: u32, resets: Option<&str>) -> Limit {
        Limit {
            label: label.to_string(),
            used_percent: used,
            resets: resets.map(str::to_string),
            resets_at: None,
        }
    }

    #[test]
    fn claude_says_each_window_it_has() {
        assert_eq!(
            read_claude_usage(USAGE),
            Usage::Known(vec![
                limit(
                    "Current session",
                    5,
                    Some("Dec 21 at 7:20pm (Europe/Copenhagen)")
                ),
                limit(
                    "Current week (all models)",
                    53,
                    Some("Dec 25 at 4am (Europe/Copenhagen)")
                ),
                limit(
                    "Current week (Fable)",
                    37,
                    Some("Dec 25 at 4am (Europe/Copenhagen)")
                ),
            ])
        );
        let Usage::Known(limits) = read_claude_usage(USAGE) else {
            panic!("not read");
        };
        assert_eq!(
            limits[1].line(),
            "Current week (all models): 53% used · resets Dec 25 at 4am (Europe/Copenhagen)"
        );
    }

    #[test]
    fn claude_without_resets_or_with_a_fraction() {
        assert_eq!(
            read_claude_usage("Current session: 12.6% used"),
            Usage::Known(vec![limit("Current session", 13, None)])
        );
        assert_eq!(
            read_claude_usage("  Current month: 250% used · resets  "),
            Usage::Known(vec![limit("Current month", 100, None)])
        );
    }

    #[test]
    fn claude_with_no_limits_says_why() {
        assert_eq!(
            read_claude_usage("\n  You are using an API key.\nNo limits apply."),
            Usage::Unavailable("You are using an API key.".to_string())
        );
        assert!(matches!(read_claude_usage(""), Usage::Unavailable(_)));
        assert!(matches!(
            read_claude_usage("Current session: lots used"),
            Usage::Unavailable(_)
        ));
    }

    #[test]
    fn a_result_line_is_taken_and_others_passed_over() {
        assert_eq!(
            result_text(r#"{"type":"result","result":"Current session: 1% used"}"#),
            Some(Ok("Current session: 1% used".to_string()))
        );
        assert_eq!(
            result_text(r#"{"type":"result","is_error":true,"result":"\nNot logged in\n"}"#),
            Some(Err("Not logged in".to_string()))
        );
        assert_eq!(result_text(r#"{"type":"system"}"#), None);
        assert_eq!(result_text("not json"), None);
    }

    #[test]
    fn a_window_is_named_by_how_long_it_lasts() {
        assert_eq!(window_label(300), "5h");
        assert_eq!(window_label(10080), "week");
        assert_eq!(window_label(43200), "month");
        assert_eq!(window_label(44640), "month");
        assert_eq!(window_label(60), "1h");
        assert_eq!(window_label(2880), "2d");
        assert_eq!(window_label(90), "2h");
        assert_eq!(window_label(45), "45m");
        assert_eq!(window_label(0), "limit");
    }

    #[test]
    fn how_long_until_it_starts_again() {
        assert_eq!(time_until(100, 200), "now");
        assert_eq!(time_until(130, 100), "in 1m");
        assert_eq!(time_until(100 + 7500, 100), "in 2h 05m");
        assert_eq!(time_until(100 + 3 * 86400 + 4 * 3600, 100), "in 3d 4h");
    }

    #[test]
    fn codex_says_its_windows() {
        let now = 1_000_000;
        let said = json!({
            "rateLimits": {
                "limitId": "codex",
                "primary": {"usedPercent": 12, "windowDurationMins": 300, "resetsAt": now + 7500},
                "secondary": {"usedPercent": 40, "windowDurationMins": 10080, "resetsAt": null},
                "planType": "plus",
            },
            "accountId": "never read",
        });
        assert_eq!(
            read_codex_limits(&said, now),
            Usage::Known(vec![
                Limit {
                    label: "5h".to_string(),
                    used_percent: 12,
                    resets: Some("in 2h 05m".to_string()),
                    resets_at: Some(now + 7500),
                },
                limit("week", 40, None),
            ])
        );
    }

    #[test]
    fn codex_buckets_are_named_when_there_are_several() {
        let said = json!({
            "rateLimits": {"limitId": "codex", "primary": {"usedPercent": 1}},
            "rateLimitsByLimitId": {
                "a-model": {"limitName": "GPT-6", "primary": {"usedPercent": 150, "windowDurationMins": 300}},
                "codex": {"limitId": "codex", "primary": {"usedPercent": 2, "windowDurationMins": 43200}},
            },
        });
        assert_eq!(
            read_codex_limits(&said, 0),
            Usage::Known(vec![
                limit("codex · month", 2, None),
                limit("GPT-6 · 5h", 100, None),
            ])
        );
        // One bucket: its windows alone, not twice.
        let said = json!({
            "rateLimits": {"primary": {"usedPercent": 1, "windowDurationMins": 300}},
            "rateLimitsByLimitId": {
                "codex": {"primary": {"usedPercent": 1, "windowDurationMins": 300}},
            },
        });
        assert_eq!(
            read_codex_limits(&said, 0),
            Usage::Known(vec![limit("5h", 1, None)])
        );
    }

    #[test]
    fn codex_with_no_windows_or_an_error() {
        assert!(matches!(
            read_codex_limits(&json!({"rateLimits": {}}), 0),
            Usage::Unavailable(_)
        ));
        assert!(matches!(
            read_codex_limits(&Value::Null, 0),
            Usage::Unavailable(_)
        ));
        let Some(Heard::Done(usage)) = codex_heard(
            r#"{"id":"norma-usage-limits","error":{"code":-32600,"message":"Not signed in"}}"#,
            0,
        ) else {
            panic!("not heard");
        };
        assert_eq!(usage, Usage::Unavailable("Not signed in".to_string()));
        assert!(matches!(
            codex_heard(r#"{"id":"norma-usage-initialize","result":{}}"#, 0),
            Some(Heard::Greeted)
        ));
        assert!(codex_heard(r#"{"method":"account/updated","params":{}}"#, 0).is_none());
    }

    #[test]
    fn every_start_of_an_answer_is_read() {
        for end in (0..=USAGE.len()).filter(|end| USAGE.is_char_boundary(*end)) {
            let _ = read_claude_usage(&USAGE[..end]);
            let _ = result_text(&USAGE[..end]);
        }
        let said = r#"{"id":"norma-usage-limits","result":{"rateLimits":{"limitId":"codex","primary":{"usedPercent":12,"windowDurationMins":300,"resetsAt":1000}},"rateLimitsByLimitId":{"codex":{"limitName":"Codex é","primary":{"usedPercent":12}}}}}"#;
        for end in (0..=said.len()).filter(|end| said.is_char_boundary(*end)) {
            let _ = codex_heard(&said[..end], 0);
        }
    }

    #[test]
    fn only_claude_and_codex_have_limits() {
        let mut usages = Usages::default();
        usages.set(Provider::Codex, Usage::Unavailable("out".to_string()));
        usages.set(Provider::Ollama, Usage::Unavailable("out".to_string()));
        assert_eq!(*usages.of(Provider::Claude), Usage::Unknown);
        assert!(matches!(usages.of(Provider::Codex), Usage::Unavailable(_)));
        assert_eq!(*usages.of(Provider::Ollama), Usage::Unknown);
        assert!(has_limits(Provider::Codex) && !has_limits(Provider::Ollama));
    }

    #[cfg(unix)]
    fn program(folder: &Path, name: &str, script: &str) -> std::path::PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let program = folder.join(name);
        std::fs::write(&program, script).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        program
    }

    #[cfg(unix)]
    #[test]
    fn stand_ins_are_asked() {
        let folder = tempfile::tempdir().unwrap();
        let claude = program(
            folder.path(),
            "claude",
            r#"#!/bin/sh
read line
case "$line" in *'"/usage"'*) ;; *) exit 1 ;; esac
echo '{"type":"system","subtype":"init"}'
echo '{"type":"result","subtype":"success","is_error":false,"num_turns":0,"result":"Current session: 5% used · resets 7pm"}'
sleep 30
"#,
        );
        assert_eq!(
            look_claude(&claude),
            Usage::Known(vec![limit("Current session", 5, Some("7pm"))])
        );

        let codex = program(
            folder.path(),
            "codex",
            r#"#!/bin/sh
[ "$1" = app-server ] || exit 1
read line
echo '{"id":"norma-usage-initialize","result":{"userAgent":"x"}}'
read line
read line
case "$line" in *'account/rateLimits/read'*) ;; *) exit 1 ;; esac
echo '{"method":"account/rateLimits/updated","params":{}}'
echo '{"id":"norma-usage-limits","result":{"rateLimits":{"primary":{"usedPercent":7,"windowDurationMins":300}}}}'
sleep 30
"#,
        );
        assert_eq!(look_codex(&codex), Usage::Known(vec![limit("5h", 7, None)]));

        let silent = program(folder.path(), "silent", "#!/bin/sh\nexit 0\n");
        assert!(matches!(look_codex(&silent), Usage::Unavailable(_)));
        assert!(matches!(
            look_claude(&folder.path().join("none")),
            Usage::Unavailable(_)
        ));
    }
}

#[cfg(test)]
mod by_hand {
    use super::*;

    /// Asks the programs installed on this machine. Not run by itself:
    /// `cargo test -p norma-model the_real_limits -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn the_real_limits_are_asked() {
        let started = Instant::now();
        let usages = look();
        println!("claude: {:?}", usages.claude);
        println!("codex: {:?}", usages.codex);
        println!("in {:?}", started.elapsed());
    }
}
