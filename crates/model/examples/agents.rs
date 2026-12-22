//! The subagents ORCHESTRATION sets up, as each provider is given them, for
//! the model test's runs 1 and 3 (`scripts/model-test.sh`): what Norma's
//! conversations get with the Subagents switch on, written for a program
//! started from a terminal.
//!
//! ```sh
//! agents claude [--setup FILE]          # the value of `claude --agents`
//! agents codex DIR [--setup FILE]       # role files into DIR, one `-c` argument per line
//! ```
//!
//! The setup is `orchestration.json` beside Norma's settings unless
//! `--setup` names another file. Exits 3, printing nothing, when the
//! provider's subagents are off in the setup (or none is chosen).

use std::{env, fs, path::PathBuf, process::ExitCode};

use norma_model::{
    agent::codex::role_toml,
    claude_agents::{self, agents_json, norma_agents},
    orchestration::{self, Offered},
};
use serde_json::json;

fn usage() -> ! {
    eprintln!("usage: agents claude [--setup FILE] | agents codex DIR [--setup FILE]");
    std::process::exit(64)
}

fn main() -> ExitCode {
    let mut given = env::args().skip(1);
    let which = given.next().unwrap_or_else(|| usage());
    let mut dir = None;
    let mut setup = None;
    while let Some(arg) = given.next() {
        match arg.as_str() {
            "--setup" => setup = Some(PathBuf::from(given.next().unwrap_or_else(|| usage()))),
            _ if which == "codex" && dir.is_none() => dir = Some(PathBuf::from(arg)),
            _ => usage(),
        }
    }
    let setup = setup
        .or_else(orchestration::default_file)
        .map(|file| orchestration::Store::new(file).load())
        .unwrap_or_default();
    match which.as_str() {
        "claude" => {
            // Models are not asked: a pinned one goes as chosen, the rest inherit.
            let json = setup
                .claude_agents()
                .then(|| agents_json(&norma_agents(&setup, Offered::Absent)))
                .flatten();
            match json {
                Some(json) => println!("{json}"),
                None => return ExitCode::from(3),
            }
        }
        "codex" => {
            let dir = dir.unwrap_or_else(|| usage());
            let roles = setup.codex_roles();
            if roles.is_empty() {
                return ExitCode::from(3);
            }
            fs::create_dir_all(&dir).unwrap_or_else(|error| {
                eprintln!("could not make {}: {error}", dir.display());
                std::process::exit(73)
            });
            for role in roles {
                let name = claude_agents::name_of(role.work);
                let file = dir.join(format!("{name}.toml"));
                let text = role_toml(role.work, role.model.as_deref(), role.effort.as_deref());
                fs::write(&file, text).unwrap_or_else(|error| {
                    eprintln!("could not write {}: {error}", file.display());
                    std::process::exit(73)
                });
                let description = claude_agents::description_of(role.work);
                println!("agents.{name}.description={}", json!(description));
                println!(
                    "agents.{name}.config_file={}",
                    json!(file.display().to_string())
                );
            }
        }
        _ => usage(),
    }
    ExitCode::SUCCESS
}
