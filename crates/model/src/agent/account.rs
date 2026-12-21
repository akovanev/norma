//! Whether the user is signed in to a provider on this machine, as its
//! own program says: Claude Code by `claude auth status`, Codex by
//! `codex login status`. Neither starts a conversation, runs a folder's
//! hooks or spends anything. Ollama has no account to look at here.
//!
//! Only what is shown is read: that there is a sign-in, how (an account
//! or a key), and for Claude Code whose and on which plan. Nothing of it
//! is written anywhere. Knows nothing about the UI.

use std::{
    io::Read,
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use serde_json::Value;

use super::{Provider, claude, codex};

/// How long a program is given to say whether it is signed in.
const TIME: Duration = Duration::from_secs(10);

/// Whether the user is signed in to a provider, as far as is known.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Signed {
    /// Not asked, or what the program said was not understood. Taken as
    /// signed in: nothing is marked for it.
    #[default]
    Unknown,
    In(Account),
    Out,
}

impl Signed {
    /// Whether the user is known not to be signed in.
    pub fn out(&self) -> bool {
        *self == Signed::Out
    }
}

/// What a provider says of the sign-in it has.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Account {
    /// How: an account of the provider's, or a key.
    pub how: Option<String>,
    /// Whose it is, as the provider names them.
    pub who: Option<String>,
    /// The plan it is on.
    pub plan: Option<String>,
}

impl Account {
    /// What is said of it on one line: `name · Claude account · team`.
    pub fn label(&self) -> String {
        [&self.who, &self.how, &self.plan]
            .into_iter()
            .flatten()
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join(" · ")
    }
}

/// How the user is signed in to each provider that has an account.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Accounts {
    pub claude: Signed,
    pub codex: Signed,
}

impl Accounts {
    /// How `provider` is. Ollama and the orchestrator have no account.
    pub fn of(&self, provider: Provider) -> &Signed {
        match provider {
            Provider::Claude => &self.claude,
            Provider::Codex => &self.codex,
            Provider::Ollama | Provider::Orchestrator => &Signed::Unknown,
        }
    }

    pub fn set(&mut self, provider: Provider, signed: Signed) {
        match provider {
            Provider::Claude => self.claude = signed,
            Provider::Codex => self.codex = signed,
            Provider::Ollama | Provider::Orchestrator => {}
        }
    }
}

/// What Claude Code's `auth status` (JSON) says. Anything else than an
/// object that says `loggedIn` is not understood.
pub fn read_claude(output: &str) -> Signed {
    let Ok(Value::Object(said)) = serde_json::from_str::<Value>(output.trim()) else {
        return Signed::Unknown;
    };
    let text = |key: &str| {
        said.get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_string)
    };
    match said.get("loggedIn").and_then(Value::as_bool) {
        Some(true) => Signed::In(Account {
            how: text("authMethod").map(|method| match method.as_str() {
                "claude.ai" => "Claude account".to_string(),
                _ if method.to_lowercase().contains("key") => "API key".to_string(),
                _ => method,
            }),
            who: text("email"),
            plan: text("subscriptionType"),
        }),
        Some(false) => Signed::Out,
        None => Signed::Unknown,
    }
}

/// What Codex's `login status` says: signed in if it ended well, signed
/// out if it says so; anything else is not understood. Of how, only
/// whether it is an account or a key (a key is never read).
pub fn read_codex(succeeded: bool, output: &str) -> Signed {
    let said = output.to_lowercase();
    if succeeded {
        let how = if said.contains("chatgpt") {
            Some("ChatGPT account")
        } else if said.contains("api key") {
            Some("API key")
        } else {
            None
        };
        return Signed::In(Account {
            how: how.map(str::to_string),
            ..Account::default()
        });
    }
    if said.contains("not logged in") {
        Signed::Out
    } else {
        Signed::Unknown
    }
}

/// Runs `program` with `arguments` away from any folder, and gives back
/// whether it ended well and what it wrote. `None` if it could not be
/// run or took too long (it is ended then).
fn ask(program: &Path, arguments: &[&str]) -> Option<(bool, String)> {
    let mut child = Command::new(program)
        .args(arguments)
        .current_dir(std::env::temp_dir())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .ok()?;
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() < TIME => {
                std::thread::sleep(Duration::from_millis(40));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    };
    let mut said = String::new();
    if let Some(mut out) = child.stdout.take() {
        let _ = out.read_to_string(&mut said);
    }
    if let Some(mut err) = child.stderr.take() {
        said.push('\n');
        let _ = err.read_to_string(&mut said);
    }
    Some((status.success(), said))
}

/// Asks the Claude Code at `program` whether it is signed in. Blocking.
pub fn claude(program: &Path) -> Signed {
    ask(program, &["auth", "status", "--json"]).map_or(Signed::Unknown, |(_, said)| {
        // What it says is the answer, however it ended; of what it wrote
        // beside the JSON, nothing is made.
        let from = said.find('{').unwrap_or(0);
        let to = said.rfind('}').map_or(said.len(), |at| at + 1);
        said.get(from..to).map_or(Signed::Unknown, read_claude)
    })
}

/// Asks the Codex at `program` whether it is signed in. Blocking.
pub fn codex(program: &Path) -> Signed {
    ask(program, &["login", "status"]).map_or(Signed::Unknown, |(succeeded, said)| {
        read_codex(succeeded, &said)
    })
}

/// Asks each program that is installed whether it is signed in. One that
/// is not installed is not known. Blocking.
pub fn look() -> Accounts {
    Accounts {
        claude: claude::find().map_or(Signed::Unknown, |program| claude(&program)),
        codex: codex::find().map_or(Signed::Unknown, |program| codex(&program)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_says_who_is_signed_in() {
        let said = r#"{
            "loggedIn": true,
            "authMethod": "claude.ai",
            "apiProvider": "firstParty",
            "email": "zoë@example.com",
            "orgName": "Example",
            "subscriptionType": "team"
        }"#;
        let Signed::In(account) = read_claude(said) else {
            panic!("not signed in");
        };
        assert_eq!(account.how.as_deref(), Some("Claude account"));
        assert_eq!(account.who.as_deref(), Some("zoë@example.com"));
        assert_eq!(account.plan.as_deref(), Some("team"));
        assert_eq!(account.label(), "zoë@example.com · Claude account · team");
    }

    #[test]
    fn claude_with_a_key_has_no_name() {
        let Signed::In(account) = read_claude(r#"{"loggedIn":true,"authMethod":"api_key"}"#) else {
            panic!("not signed in");
        };
        assert_eq!(account.label(), "API key");
    }

    #[test]
    fn claude_signed_out_and_not_understood() {
        assert_eq!(read_claude(r#"{"loggedIn": false}"#), Signed::Out);
        assert!(read_claude(r#"{"loggedIn": false}"#).out());
        for said in ["", "Not logged in", "[]", "{}", r#"{"loggedIn":"yes"}"#] {
            assert_eq!(read_claude(said), Signed::Unknown, "{said:?}");
        }
    }

    #[test]
    fn codex_goes_by_how_it_ended() {
        assert_eq!(read_codex(false, "Not logged in\n"), Signed::Out);
        assert_eq!(read_codex(false, "error: no such command"), Signed::Unknown);
        assert_eq!(read_codex(false, ""), Signed::Unknown);
        let Signed::In(account) = read_codex(true, "Logged in using ChatGPT\n") else {
            panic!("not signed in");
        };
        assert_eq!(account.label(), "ChatGPT account");
        let Signed::In(account) = read_codex(true, "Logged in using an API key - sk-…\n") else {
            panic!("not signed in");
        };
        assert_eq!(account.label(), "API key", "the key itself is never read");
        assert_eq!(
            read_codex(true, "ok"),
            Signed::In(Account::default()),
            "signed in, however it says so"
        );
    }

    #[test]
    fn every_start_of_an_answer_is_read() {
        let said = r#"{"loggedIn": true, "authMethod": "claude.ai", "email": "zoë@example.com"}"#;
        for end in (0..=said.len()).filter(|end| said.is_char_boundary(*end)) {
            let _ = read_claude(&said[..end]);
            let _ = read_codex(end % 2 == 0, &said[..end]);
        }
    }

    #[test]
    fn only_claude_and_codex_have_an_account() {
        let mut accounts = Accounts::default();
        accounts.set(Provider::Claude, Signed::Out);
        accounts.set(Provider::Ollama, Signed::Out);
        assert!(accounts.of(Provider::Claude).out());
        assert!(!accounts.of(Provider::Codex).out());
        assert_eq!(*accounts.of(Provider::Ollama), Signed::Unknown);
    }

    #[cfg(unix)]
    #[test]
    fn a_program_is_asked_and_one_that_is_not_there_is_not_known() {
        use std::os::unix::fs::PermissionsExt;

        let folder = tempfile::tempdir().unwrap();
        let program = folder.path().join("codex");
        std::fs::write(&program, "#!/bin/sh\necho 'Not logged in' >&2\nexit 1\n").unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(codex(&program), Signed::Out);

        let program = folder.path().join("claude");
        std::fs::write(
            &program,
            "#!/bin/sh\necho '{\"loggedIn\": false, \"authMethod\": \"none\"}'\nexit 1\n",
        )
        .unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(claude(&program), Signed::Out);

        assert_eq!(codex(&folder.path().join("none")), Signed::Unknown);
    }
}

#[cfg(test)]
mod by_hand {
    use super::*;

    /// Asks the programs installed on this machine. Not run by itself:
    /// `cargo test -p norma-model the_real_programs -- --ignored --nocapture`.
    /// Whose the sign-in is is not printed.
    #[test]
    #[ignore]
    fn the_real_programs_are_asked() {
        let started = Instant::now();
        let accounts = look();
        for (name, signed) in [("claude", &accounts.claude), ("codex", &accounts.codex)] {
            match signed {
                Signed::In(account) => println!(
                    "{name}: in, how {:?}, plan {:?}, named {}",
                    account.how,
                    account.plan,
                    account.who.is_some()
                ),
                other => println!("{name}: {other:?}"),
            }
        }
        println!("in {:?}", started.elapsed());
    }
}
