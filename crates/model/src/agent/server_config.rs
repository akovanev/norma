//! Adding and removing MCP servers through the provider's own program:
//! Claude Code's `claude mcp add` / `claude mcp remove`, Codex's
//! `codex mcp add` / `codex mcp remove`. Norma never writes either's
//! configuration files itself. Ollama has no MCP servers, so nothing is
//! offered for it.
//!
//! **What a server is reached by is never kept.** The values of the
//! environment variables and of the headers of a [`NewServer`] (which may
//! be tokens) live only as long as the call that hands them to the
//! program: nothing here logs, prints or stores them, and in what the
//! program says if it fails every one of them is replaced by `•••`
//! ([`redact`]) before it is given back. This is the promise
//! `servers.rs` makes of what is listed, kept for what is entered.
//!
//! Claude Code's `local` and `project` scopes belong to the folder it is
//! run in (`project` writes `.mcp.json` there), so it is run in that
//! folder; Codex writes its global `config.toml` (no scopes, every folder).
//! Knows nothing about the UI. Blocking.

use std::{
    io::Read,
    path::Path,
    process::{Command, Stdio},
    sync::mpsc,
    time::{Duration, Instant},
};

use super::{Provider, servers::Server};

/// How long a program is given to add or remove a server.
const TIME: Duration = Duration::from_secs(20);

/// How long, once the program has ended, what it wrote is waited for (a
/// program it started may hold its pipes open).
const DRAIN: Duration = Duration::from_secs(2);

/// What replaces a secret in what is said.
pub const HIDDEN: &str = "•••";

/// A program to run, as the rest of the model holds it (see
/// `claude::offered`): its path and the arguments that come first, which
/// are none for the user's own `claude` or `codex` and something for a
/// stand-in (`/bin/sh`, `-c`, a script).
pub type Program = (String, Vec<String>);

/// How a new server is reached.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Transport {
    /// A program that is started, with the environment it is given.
    Stdio {
        command: String,
        args: Vec<String>,
        env: Vec<(String, String)>,
    },
    /// An address, with headers (Claude Code) or the name of the
    /// environment variable that holds a bearer token (Codex).
    Http {
        url: String,
        headers: Vec<(String, String)>,
        bearer_env: Option<String>,
    },
    /// Server-sent events: Claude Code only.
    Sse {
        url: String,
        headers: Vec<(String, String)>,
    },
}

/// Where Claude Code keeps a new server (Codex has no scopes).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// This folder, for the user alone.
    Local,
    /// This folder, in `.mcp.json`, for whoever shares it.
    Project,
    /// Every folder of the user.
    User,
}

impl Scope {
    /// As Claude Code's `--scope` and `Server::scope` say it.
    pub fn as_str(self) -> &'static str {
        match self {
            Scope::Local => "local",
            Scope::Project => "project",
            Scope::User => "user",
        }
    }
}

/// A server to add.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewServer {
    pub name: String,
    pub transport: Transport,
    pub scope: Scope,
}

fn plain_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('-')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn env_key(key: &str) -> bool {
    let mut chars = key.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

impl NewServer {
    /// Whether the provider can be asked to add it, and if not, what is
    /// wrong, in plain words.
    pub fn check(&self, provider: Provider) -> Result<(), String> {
        let codex = match provider {
            Provider::Claude => false,
            Provider::Codex => true,
            _ => return Err("This provider has no MCP servers.".to_string()),
        };
        if self.name.is_empty() {
            return Err("Give the server a name.".to_string());
        }
        if !plain_name(&self.name) {
            return Err(
                "A name is made of letters, digits, - and _, and does not start with -."
                    .to_string(),
            );
        }
        if codex && self.scope != Scope::User {
            return Err("Codex has no scopes: its servers are for every folder.".to_string());
        }
        let (url, headers) = match &self.transport {
            Transport::Stdio { command, env, .. } => {
                if command.trim().is_empty() {
                    return Err("Give the command that starts the server.".to_string());
                }
                if let Some((key, _)) = env.iter().find(|(key, _)| !env_key(key)) {
                    return Err(bad_key(key));
                }
                return Ok(());
            }
            Transport::Http {
                url,
                headers,
                bearer_env,
            } => {
                if codex {
                    if !headers.is_empty() {
                        return Err("Codex takes no headers: use a bearer token's \
                                    environment variable."
                            .to_string());
                    }
                } else if bearer_env.is_some() {
                    return Err("Claude Code takes headers, not a bearer token's \
                                environment variable."
                        .to_string());
                }
                if let Some(key) = bearer_env
                    && !env_key(key)
                {
                    return Err(bad_key(key));
                }
                (url, headers)
            }
            Transport::Sse { url, headers } => {
                if codex {
                    return Err("Codex takes no SSE servers.".to_string());
                }
                (url, headers)
            }
        };
        if !(url.starts_with("http://") || url.starts_with("https://")) {
            return Err("An address starts with http:// or https://.".to_string());
        }
        if url.chars().any(char::is_whitespace) {
            return Err("An address has no spaces in it.".to_string());
        }
        for (name, _) in headers {
            if name.trim().is_empty() {
                return Err("A header needs a name.".to_string());
            }
            if name.contains(':') {
                return Err("A header's name has no : in it.".to_string());
            }
        }
        Ok(())
    }
}

fn bad_key(key: &str) -> String {
    format!(
        "\"{key}\" is not a name for an environment variable: letters, digits and _, \
         not starting with a digit."
    )
}

/// What `claude mcp add` is given. Name first, then options, so the
/// options that take several values (`--env`, `--header`) can not take
/// the name; a command, and what it is given, follows `--`.
pub fn claude_add_args(server: &NewServer) -> Vec<String> {
    let mut args: Vec<String> = ["mcp", "add", "-s", server.scope.as_str(), "-t"]
        .map(String::from)
        .into();
    let kind = match &server.transport {
        Transport::Stdio { .. } => "stdio",
        Transport::Http { .. } => "http",
        Transport::Sse { .. } => "sse",
    };
    args.push(kind.to_string());
    args.push(server.name.clone());
    match &server.transport {
        Transport::Stdio {
            command,
            args: given,
            env,
        } => {
            for (key, value) in env {
                args.extend(["-e".to_string(), format!("{key}={value}")]);
            }
            args.push("--".to_string());
            args.push(command.clone());
            args.extend(given.iter().cloned());
        }
        Transport::Http { url, headers, .. } | Transport::Sse { url, headers } => {
            args.push(url.clone());
            for (name, value) in headers {
                args.extend(["-H".to_string(), format!("{name}: {value}")]);
            }
        }
    }
    args
}

/// What `codex mcp add` is given.
pub fn codex_add_args(server: &NewServer) -> Vec<String> {
    let mut args = vec!["mcp".to_string(), "add".to_string(), server.name.clone()];
    match &server.transport {
        Transport::Stdio {
            command,
            args: given,
            env,
        } => {
            for (key, value) in env {
                args.extend(["--env".to_string(), format!("{key}={value}")]);
            }
            args.push("--".to_string());
            args.push(command.clone());
            args.extend(given.iter().cloned());
        }
        Transport::Http {
            url, bearer_env, ..
        } => {
            args.extend(["--url".to_string(), url.clone()]);
            if let Some(var) = bearer_env {
                args.extend(["--bearer-token-env-var".to_string(), var.clone()]);
            }
        }
        // Refused by `check`; nothing sensible to say to Codex.
        Transport::Sse { url, .. } => args.extend(["--url".to_string(), url.clone()]),
    }
    args
}

/// What `claude mcp remove` is given; `scope` as `Server::scope` says it.
pub fn claude_remove_args(name: &str, scope: &str) -> Vec<String> {
    ["mcp", "remove", "-s", scope, name]
        .map(String::from)
        .into()
}

/// What `codex mcp remove` is given.
pub fn codex_remove_args(name: &str) -> Vec<String> {
    ["mcp", "remove", name].map(String::from).into()
}

/// Whether the provider can be asked to remove this server: only what the
/// user set up themselves, not a plugin's, claude.ai's connectors, those
/// added on the fly, or what an organisation manages.
pub fn removable(provider: Provider, server: &Server) -> bool {
    let plugin = server.source == "plugin";
    match provider {
        Provider::Claude => {
            !plugin && matches!(server.scope.as_str(), "local" | "project" | "user")
        }
        Provider::Codex => !plugin && server.scope == "codex",
        _ => false,
    }
}

/// Every secret value of a request, longest first so that one that holds
/// another is hidden whole.
fn secrets(server: &NewServer) -> Vec<String> {
    let pairs = match &server.transport {
        Transport::Stdio { env, .. } => env.as_slice(),
        Transport::Http { headers, .. } | Transport::Sse { headers, .. } => headers.as_slice(),
    };
    let mut values: Vec<String> = pairs
        .iter()
        .map(|(_, value)| value.clone())
        .filter(|value| !value.is_empty())
        .collect();
    values.sort_by_key(|value| std::cmp::Reverse(value.len()));
    values.dedup();
    values
}

/// `text` with each of `secrets` replaced by [`HIDDEN`], wherever it is.
pub fn redact(text: &str, secrets: &[String]) -> String {
    let mut sorted: Vec<&String> = secrets.iter().filter(|s| !s.is_empty()).collect();
    sorted.sort_by_key(|s| std::cmp::Reverse(s.len()));
    sorted.into_iter().fold(text.to_string(), |text, secret| {
        text.replace(secret.as_str(), HIDDEN)
    })
}

/// Runs `program` with `arguments` in `folder`, given `TIME`; whether it
/// ended well, or why not. Every one of `secrets` is hidden in what is
/// given back (and in the arguments, were they to be echoed).
fn run(
    program: &Program,
    arguments: &[String],
    folder: &Path,
    secrets: &[String],
) -> Result<(), String> {
    run_program(program, arguments, folder, secrets, TIME).map(|_| ())
}

/// Runs `program` with `arguments` in `folder`, with nothing to read
/// (stdin null), and gives back what it wrote to its output if it ended
/// well, or why not: what it wrote to its errors (else to its output), or
/// that it took longer than `time` and was killed. Every one of `secrets`
/// is hidden in what is given back. Blocking, for at most about `time`.
pub(crate) fn run_program(
    program: &Program,
    arguments: &[String],
    folder: &Path,
    secrets: &[String],
    time: Duration,
) -> Result<String, String> {
    let (path, first) = program;
    let mut child = Command::new(path)
        .args(first)
        .args(arguments)
        .current_dir(folder)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| redact(&format!("Could not start {path}: {error}"), secrets))?;
    let readers: Vec<mpsc::Receiver<String>> = [
        child
            .stdout
            .take()
            .map(|p| Box::new(p) as Box<dyn Read + Send>),
        child
            .stderr
            .take()
            .map(|p| Box::new(p) as Box<dyn Read + Send>),
    ]
    .into_iter()
    .map(|pipe| {
        let (send, receive) = mpsc::channel();
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            if let Some(mut pipe) = pipe {
                let _ = pipe.read_to_end(&mut bytes);
            }
            let _ = send.send(String::from_utf8_lossy(&bytes).into_owned());
        });
        receive
    })
    .collect();
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() < time => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!(
                    "It took more than {} seconds, so it was stopped.",
                    time.as_secs_f32().round()
                ));
            }
            Err(error) => return Err(redact(&error.to_string(), secrets)),
        }
    };
    if status.success() {
        let out = readers
            .first()
            .map(|receive| receive.recv_timeout(DRAIN).unwrap_or_default())
            .unwrap_or_default();
        return Ok(redact(&out, secrets));
    }
    let mut said = readers
        .iter()
        .map(|receive| receive.recv_timeout(DRAIN).unwrap_or_default());
    let out = said.next().unwrap_or_default();
    let err = said.next().unwrap_or_default();
    let said = if err.trim().is_empty() { out } else { err };
    let said = redact(said.trim(), secrets);
    Err(if said.is_empty() {
        format!("It ended with {status}.")
    } else {
        said
    })
}

/// Adds `server` through the program: `claude mcp add` in `folder` (the
/// one Claude Code works in, which `local` and `project` belong to), or
/// `codex mcp add` (`folder` can be the temp folder). Blocking. The
/// error, if any, holds none of the values of the request.
pub fn add(
    provider: Provider,
    program: &Program,
    folder: &Path,
    server: &NewServer,
) -> Result<(), String> {
    server.check(provider)?;
    let arguments = match provider {
        Provider::Codex => codex_add_args(server),
        _ => claude_add_args(server),
    };
    run(program, &arguments, folder, &secrets(server))
}

/// Removes the server called `name`, of `scope` as `Server::scope` says
/// it (not used for Codex), through the program. Blocking.
pub fn remove(
    provider: Provider,
    program: &Program,
    folder: &Path,
    name: &str,
    scope: &str,
) -> Result<(), String> {
    let arguments = match provider {
        Provider::Claude => claude_remove_args(name, scope),
        Provider::Codex => codex_remove_args(name),
        _ => return Err("This provider has no MCP servers.".to_string()),
    };
    // Any name a provider lists, but not one it would take for an option.
    if name.is_empty() || name.starts_with('-') {
        return Err("That is not the name of a server.".to_string());
    }
    run(program, &arguments, folder, &[])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    fn pair(a: &str, b: &str) -> (String, String) {
        (a.to_string(), b.to_string())
    }

    fn stdio() -> NewServer {
        NewServer {
            name: "my-server".into(),
            transport: Transport::Stdio {
                command: "node".into(),
                args: s(&["./server.js", "--flag"]),
                env: vec![pair("K", "V"), pair("TOKEN", "s3cret")],
            },
            scope: Scope::Local,
        }
    }

    fn http() -> NewServer {
        NewServer {
            name: "sentry".into(),
            transport: Transport::Http {
                url: "https://mcp.sentry.dev/mcp".into(),
                headers: vec![pair("Authorization", "Bearer abc")],
                bearer_env: None,
            },
            scope: Scope::User,
        }
    }

    #[test]
    fn claude_argv_for_each_transport() {
        assert_eq!(
            claude_add_args(&stdio()),
            s(&[
                "mcp",
                "add",
                "-s",
                "local",
                "-t",
                "stdio",
                "my-server",
                "-e",
                "K=V",
                "-e",
                "TOKEN=s3cret",
                "--",
                "node",
                "./server.js",
                "--flag"
            ])
        );
        assert_eq!(
            claude_add_args(&http()),
            s(&[
                "mcp",
                "add",
                "-s",
                "user",
                "-t",
                "http",
                "sentry",
                "https://mcp.sentry.dev/mcp",
                "-H",
                "Authorization: Bearer abc"
            ])
        );
        let sse = NewServer {
            name: "ev".into(),
            transport: Transport::Sse {
                url: "http://localhost:1/sse".into(),
                headers: vec![],
            },
            scope: Scope::Project,
        };
        assert_eq!(
            claude_add_args(&sse),
            s(&[
                "mcp",
                "add",
                "-s",
                "project",
                "-t",
                "sse",
                "ev",
                "http://localhost:1/sse"
            ])
        );
        assert_eq!(
            claude_remove_args("x", "project"),
            s(&["mcp", "remove", "-s", "project", "x"])
        );
    }

    #[test]
    fn codex_argv_for_each_transport() {
        let mut server = stdio();
        server.scope = Scope::User;
        assert_eq!(
            codex_add_args(&server),
            s(&[
                "mcp",
                "add",
                "my-server",
                "--env",
                "K=V",
                "--env",
                "TOKEN=s3cret",
                "--",
                "node",
                "./server.js",
                "--flag"
            ])
        );
        let mut server = http();
        server.transport = Transport::Http {
            url: "https://x.dev/mcp".into(),
            headers: vec![],
            bearer_env: Some("X_TOKEN".into()),
        };
        assert_eq!(
            codex_add_args(&server),
            s(&[
                "mcp",
                "add",
                "sentry",
                "--url",
                "https://x.dev/mcp",
                "--bearer-token-env-var",
                "X_TOKEN"
            ])
        );
        assert_eq!(codex_remove_args("x"), s(&["mcp", "remove", "x"]));
    }

    #[test]
    fn a_stdio_command_with_dashes_follows_the_double_dash() {
        let mut server = stdio();
        server.transport = Transport::Stdio {
            command: "-weird".into(),
            args: s(&["-y", "--", "x"]),
            env: vec![],
        };
        let args = claude_add_args(&server);
        let at = args.iter().position(|a| a == "--").unwrap();
        assert_eq!(args[at + 1..], s(&["-weird", "-y", "--", "x"])[..]);
    }

    fn refused(server: &NewServer, provider: Provider) -> String {
        server.check(provider).unwrap_err()
    }

    #[test]
    fn what_is_wrong_is_said() {
        assert_eq!(stdio().check(Provider::Claude), Ok(()));
        assert_eq!(http().check(Provider::Claude), Ok(()));

        for name in ["", "a b", "a.b", "-s", "ü"] {
            let mut server = stdio();
            server.name = name.into();
            assert!(server.check(Provider::Claude).is_err(), "{name:?}");
        }
        let mut server = stdio();
        server.transport = Transport::Stdio {
            command: "  ".into(),
            args: vec![],
            env: vec![],
        };
        assert!(refused(&server, Provider::Claude).contains("command"));

        let mut server = stdio();
        server.transport = Transport::Stdio {
            command: "x".into(),
            args: vec![],
            env: vec![pair("1BAD", "v")],
        };
        assert!(refused(&server, Provider::Claude).contains("1BAD"));

        let mut server = http();
        server.transport = Transport::Http {
            url: "ftp://x".into(),
            headers: vec![],
            bearer_env: None,
        };
        assert!(refused(&server, Provider::Claude).contains("http"));

        let mut server = http();
        server.transport = Transport::Http {
            url: "https://x".into(),
            headers: vec![pair("A:B", "v")],
            bearer_env: None,
        };
        assert!(refused(&server, Provider::Claude).contains(':'));
    }

    #[test]
    fn each_provider_refuses_what_it_does_not_take() {
        // Codex: no Sse, no headers, no scope but User.
        let mut server = stdio();
        assert!(refused(&server, Provider::Codex).contains("scopes"));
        server.scope = Scope::User;
        assert_eq!(server.check(Provider::Codex), Ok(()));

        let sse = NewServer {
            name: "ev".into(),
            transport: Transport::Sse {
                url: "https://x".into(),
                headers: vec![],
            },
            scope: Scope::User,
        };
        assert!(refused(&sse, Provider::Codex).contains("SSE"));
        assert_eq!(sse.check(Provider::Claude), Ok(()));

        assert!(refused(&http(), Provider::Codex).contains("headers"));

        // Claude Code: no bearer variable.
        let mut server = http();
        server.transport = Transport::Http {
            url: "https://x".into(),
            headers: vec![],
            bearer_env: Some("T".into()),
        };
        assert!(refused(&server, Provider::Claude).contains("bearer"));
        server.scope = Scope::User;
        assert_eq!(server.check(Provider::Codex), Ok(()));
        server.transport = Transport::Http {
            url: "https://x".into(),
            headers: vec![],
            bearer_env: Some("not ok".into()),
        };
        assert!(server.check(Provider::Codex).is_err());

        // Nothing for Ollama.
        assert!(stdio().check(Provider::Ollama).is_err());
    }

    fn server(scope: &str, source: &str) -> Server {
        Server {
            name: "n".into(),
            scope: scope.into(),
            source: source.into(),
            status: "connected".into(),
            tools: 0,
            toggles: true,
        }
    }

    #[test]
    fn only_what_the_user_set_up_can_be_removed() {
        for scope in ["local", "project", "user"] {
            assert!(removable(Provider::Claude, &server(scope, "")));
            assert!(!removable(Provider::Claude, &server(scope, "plugin")));
            assert!(!removable(Provider::Codex, &server(scope, "")));
        }
        for scope in ["claudeai", "dynamic", "enterprise", "managed", ""] {
            assert!(!removable(Provider::Claude, &server(scope, "")));
        }
        assert!(removable(Provider::Codex, &server("codex", "")));
        assert!(!removable(Provider::Codex, &server("codex", "plugin")));
        assert!(!removable(Provider::Claude, &server("codex", "")));
        assert!(!removable(Provider::Ollama, &server("user", "")));
        assert!(!removable(Provider::Ollama, &server("codex", "")));
    }

    #[test]
    fn secrets_are_hidden_wherever_they_are() {
        let server = stdio();
        let said = "bad TOKEN=s3cret and s3cret again, K=V";
        assert_eq!(
            redact(said, &secrets(&server)),
            "bad TOKEN=••• and ••• again, K=•••"
        );
        // A secret that holds another is hidden whole.
        let both = s(&["abc", "abcdef"]);
        assert_eq!(redact("x abcdef y abc", &both), "x ••• y •••");
        // Nothing to hide, nothing changed; an empty value hides nothing.
        assert_eq!(redact("same", &s(&[""])), "same");
        assert_eq!(
            redact("Authorization: Bearer abc", &secrets(&http())),
            "Authorization: •••"
        );
    }

    #[cfg(unix)]
    mod running {
        use super::*;

        fn sh(script: &str) -> Program {
            (
                "/bin/sh".to_string(),
                vec!["-c".to_string(), script.to_string(), "stand-in".to_string()],
            )
        }

        #[test]
        fn add_and_remove_run_the_program_in_the_folder_with_the_argv() {
            let folder = tempfile::tempdir().unwrap();
            let log = folder.path().join("argv.txt");
            let program = sh(&format!(
                "pwd >> '{0}'; for a in \"$@\"; do printf '%s\\n' \"$a\" >> '{0}'; done",
                log.display()
            ));
            add(Provider::Claude, &program, folder.path(), &stdio()).unwrap();
            let said = std::fs::read_to_string(&log).unwrap();
            let mut lines = said.lines();
            let cwd = lines.next().unwrap();
            assert_eq!(
                std::fs::canonicalize(cwd).unwrap(),
                std::fs::canonicalize(folder.path()).unwrap()
            );
            assert_eq!(
                lines.map(str::to_string).collect::<Vec<_>>(),
                claude_add_args(&stdio())
            );

            std::fs::remove_file(&log).unwrap();
            remove(Provider::Codex, &program, folder.path(), "my-server", "").unwrap();
            let said = std::fs::read_to_string(&log).unwrap();
            assert_eq!(
                said.lines().skip(1).collect::<Vec<_>>(),
                ["mcp", "remove", "my-server"]
            );
        }

        #[test]
        fn what_it_refuses_is_checked_before_the_program_is_run() {
            let folder = tempfile::tempdir().unwrap();
            let log = folder.path().join("ran");
            let program = sh(&format!("touch '{}'", log.display()));
            let mut bad = stdio();
            bad.name = "a b".into();
            assert!(add(Provider::Claude, &program, folder.path(), &bad).is_err());
            assert!(!log.exists());
        }

        #[test]
        fn a_failure_is_said_without_the_secrets() {
            let folder = tempfile::tempdir().unwrap();
            let program = sh("echo 'bad TOKEN=s3cret here' >&2; echo out s3cret; exit 1");
            let error = add(Provider::Claude, &program, folder.path(), &stdio()).unwrap_err();
            assert_eq!(error, "bad TOKEN=••• here");
            assert!(!error.contains("s3cret"));

            // With nothing on stderr, stdout is said.
            let program = sh("echo 'out s3cret'; exit 2");
            let error = add(Provider::Claude, &program, folder.path(), &stdio()).unwrap_err();
            assert_eq!(error, "out •••");

            // A header's value too.
            let program = sh("echo 'rejected: Bearer abc' >&2; exit 1");
            let error = add(Provider::Claude, &program, folder.path(), &http()).unwrap_err();
            assert_eq!(error, "rejected: •••");
            assert!(!error.contains("abc"));
        }

        #[test]
        fn a_program_that_is_not_there_is_an_error() {
            let folder = tempfile::tempdir().unwrap();
            let program = ("/no/such/program".to_string(), vec![]);
            let error = add(Provider::Claude, &program, folder.path(), &stdio()).unwrap_err();
            assert!(error.contains("Could not start"));
            assert!(!error.contains("s3cret"));
        }

        #[test]
        #[ignore = "waits the whole time limit"]
        fn one_that_takes_too_long_is_stopped() {
            let folder = tempfile::tempdir().unwrap();
            let program = sh("exec sleep 60");
            let started = Instant::now();
            let error = add(Provider::Claude, &program, folder.path(), &stdio()).unwrap_err();
            assert!(error.contains("took more than"));
            assert!(started.elapsed() < Duration::from_secs(30));
        }
    }
}
