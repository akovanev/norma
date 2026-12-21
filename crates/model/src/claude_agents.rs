//! Claude Code's own subagents: what is defined for it in files, and the
//! ones Norma gives it from the orchestrator's setup.
//!
//! A subagent is a Markdown file in `.claude/agents/` of a folder, or in
//! `~/.claude/agents/` for every folder, with a head between two lines of
//! `---` that names it and says what it runs on:
//!
//! ```markdown
//! ---
//! name: reviewer
//! description: Reviews a diff for bugs.
//! model: sonnet
//! tools: Read, Grep, Glob
//! ---
//! You are a careful code reviewer…
//! ```
//!
//! [`list`] reads those of a folder and the user's, for showing; nothing
//! here writes one but [`new_file`], which makes a new one from a
//! template and never replaces a file.
//!
//! [`norma_agents`] is what Norma gives a conversation of Claude Code's
//! when the setup says so (`Setup::claude_agents`): a subagent for each
//! kind of task (simple, look, medium, hard, review), on the model the
//! setup has for it, passed as `--agents`. Claude Code adds them to those
//! of the files (tried with the real 2.1.348: a file's agent stays listed
//! beside them). Each enabled subagent can inherit the chat model or
//! use an explicit Claude model.
//!
//! Reading blocks; whatever a file holds, an answer, not a panic.

use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
};

use serde_json::{Map, Value, json};

use crate::{
    agent::Provider,
    orchestration::{AGENT_KINDS, Offered, Pick, Setup, Work},
};

/// Where a subagent is defined.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// In the open folder's `.claude/agents/`.
    Folder,
    /// In the user's `~/.claude/agents/`, for every folder.
    User,
}

/// A subagent defined in a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Definition {
    /// As it is asked for: the head's `name`, or the file's name.
    pub name: String,
    pub description: String,
    /// The model it runs on, as written (`sonnet`, a full id, `inherit`);
    /// none is the conversation's.
    pub model: Option<String>,
    /// The tools it may use, as written, one after another; none is all.
    pub tools: Option<String>,
    pub path: PathBuf,
    pub scope: Scope,
}

/// The largest file read: a definition is a page of text.
const MOST_BYTES: u64 = 256 * 1024;

/// What the head of a definition says: its name, description, model and
/// tools. `None` for a text with no head (no first line of `---`, or no
/// line of `---` that ends it).
pub fn read(text: &str) -> Option<(Option<String>, Definition)> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text.split_inclusive('\n');
    if lines.next()?.trim_end() != "---" {
        return None;
    }
    let mut head = String::new();
    let mut closed = false;
    for line in lines {
        if line.trim_end() == "---" {
            closed = true;
            break;
        }
        head.push_str(line);
    }
    if !closed {
        return None;
    }
    // A head that can't be read as YAML (a description with `: ` in it,
    // as many are written) is read a line at a time.
    let value: Option<serde_yaml_ng::Value> = serde_yaml_ng::from_str(&head).ok();
    let text_of = |key: &str| -> Option<String> {
        let Some(value) = &value else {
            return line_of(&head, key);
        };
        let found = value.get(key)?;
        let text = match found {
            serde_yaml_ng::Value::String(text) => text.trim().to_string(),
            serde_yaml_ng::Value::Number(number) => number.to_string(),
            serde_yaml_ng::Value::Bool(yes) => yes.to_string(),
            serde_yaml_ng::Value::Sequence(items) => items
                .iter()
                .filter_map(|item| item.as_str().map(str::trim))
                .filter(|item| !item.is_empty())
                .collect::<Vec<_>>()
                .join(", "),
            _ => return None,
        };
        (!text.is_empty()).then_some(text)
    };
    Some((
        text_of("name"),
        Definition {
            name: String::new(),
            description: text_of("description").unwrap_or_default(),
            model: text_of("model"),
            tools: text_of("tools"),
            path: PathBuf::new(),
            scope: Scope::Folder,
        },
    ))
}

/// What the line `key: …` of a head says, the rest of the line as it is,
/// without the quotes around it.
fn line_of(head: &str, key: &str) -> Option<String> {
    head.lines().find_map(|line| {
        let rest = line.strip_prefix(key)?.strip_prefix(':')?.trim();
        let rest = rest
            .strip_prefix('"')
            .and_then(|it| it.strip_suffix('"'))
            .unwrap_or(rest);
        (!rest.is_empty()).then(|| rest.to_string())
    })
}

/// Where a folder's subagents are.
pub fn folder_of(project: &Path) -> PathBuf {
    project.join(".claude").join("agents")
}

/// Where the user's own subagents are, on this system.
pub fn user_folder() -> Option<PathBuf> {
    Some(std::env::home_dir()?.join(".claude").join("agents"))
}

/// The subagents defined in `folder` (a project's) and `user` (the
/// user's own folder of them), each by name: the folder's first. A file
/// with no head is left out. Blocking.
pub fn list(folder: Option<&Path>, user: Option<&Path>) -> Vec<Definition> {
    let mut found = Vec::new();
    if let Some(folder) = folder {
        found.extend(list_in(&folder_of(folder), Scope::Folder));
    }
    if let Some(user) = user {
        found.extend(list_in(user, Scope::User));
    }
    found
}

fn list_in(folder: &Path, scope: Scope) -> Vec<Definition> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut found: Vec<Definition> = entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            if path.extension().and_then(|it| it.to_str()) != Some("md") {
                return None;
            }
            let meta = fs::metadata(&path).ok()?;
            if !meta.is_file() || meta.len() > MOST_BYTES {
                return None;
            }
            let text = fs::read_to_string(&path).ok()?;
            let (name, mut definition) = read(&text)?;
            let stem = path.file_stem()?.to_string_lossy().into_owned();
            definition.name = name.unwrap_or(stem);
            definition.path = path;
            definition.scope = scope;
            Some(definition)
        })
        .collect();
    found.sort_by_key(|definition| definition.name.to_lowercase());
    found
}

/// What a new definition says until it is changed.
const TEMPLATE: &str = "---
name: NAME
description: What it does, and when Claude Code should hand it work.
model: sonnet
tools: Read, Grep, Glob
---
You are a subagent of this project. Say here how to do the work, and what
to answer with.
";

/// Makes a new definition in `project`'s `.claude/agents/`, named
/// `new-agent`, or `new-agent-2`… whichever is not there, from a
/// template, and says where. Never replaces a file. Blocking.
pub fn new_file(project: &Path) -> io::Result<PathBuf> {
    let folder = folder_of(project);
    fs::create_dir_all(&folder)?;
    for number in 1..1000 {
        let name = if number == 1 {
            "new-agent".to_string()
        } else {
            format!("new-agent-{number}")
        };
        let path = folder.join(format!("{name}.md"));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                file.write_all(TEMPLATE.replace("NAME", &name).as_bytes())?;
                return Ok(path);
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "There are too many new agents already.",
    ))
}

// ---- Norma's ----

/// One of Norma's subagents: for which kind of work, and the model of
/// Claude Code's it runs on; none when it is not given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NormaAgent {
    pub work: Work,
    pub model: Option<Pick>,
}

impl NormaAgent {
    /// What Claude Code knows it by.
    pub fn name(&self) -> &'static str {
        name_of(self.work)
    }
}

pub fn name_of(work: Work) -> &'static str {
    match work {
        Work::Simple => "norma-simple",
        Work::Look => "norma-look",
        Work::Medium => "norma-medium",
        Work::Hard => "norma-hard",
        Work::Planner => "norma-planner",
        Work::Integrator => "norma-integrator",
        Work::Review => crate::review::NAME,
    }
}

/// When Claude Code is to hand a subagent work, as it is told.
pub(crate) fn description_of(work: Work) -> &'static str {
    match work {
        Work::Simple => {
            "Small, plain changes: a rename, a typo, a short function, a test of something \
             that exists. Tell it the files and exactly what to change."
        }
        Work::Look => {
            "Reads the code to find something out and changes nothing: where something is, \
             how it works, what uses it. Tell it what to find out."
        }
        Work::Medium => {
            "Changes that need some thought: a feature across a few files, a bug to track \
             down and fix. Tell it the goal and what to keep as it is."
        }
        Work::Hard => {
            "Design and the tricky parts: a change across many files, a subtle bug, code \
             where a mistake costs much. Tell it the goal and the constraints."
        }
        Work::Review => crate::review::DESCRIPTION,
        Work::Planner | Work::Integrator => "",
    }
}

/// What a subagent is told it is.
pub(crate) fn prompt_of(work: Work) -> &'static str {
    match work {
        Work::Simple => {
            "You make small, plain changes to the code exactly as asked, and change nothing \
             else. Answer in a few lines with what you changed."
        }
        Work::Look => {
            "You find out what you are asked by reading the code. You change nothing. Answer \
             with what you found, naming the files and lines."
        }
        Work::Medium => {
            "You make the change you are asked for, following the code around it. Run the \
             project's checks if you know them. Answer with what you changed and why."
        }
        Work::Hard => {
            "You do the hard part of a change: think it through before editing, keep to the \
             constraints you are given, and run the project's checks. Answer with what you \
             changed, why, and what is still open."
        }
        Work::Review => crate::review::INSTRUCTIONS,
        Work::Planner | Work::Integrator => "",
    }
}

/// Norma's subagents as the setup has them now: for each of
/// [`AGENT_KINDS`] the model set for it (`Setup::resolve_agent`), apart
/// from the places of a run.
pub fn norma_agents(setup: &Setup, claude: Offered) -> Vec<NormaAgent> {
    AGENT_KINDS
        .iter()
        .map(|work| NormaAgent {
            work: *work,
            model: setup
                .resolve_agent(*work, claude)
                .filter(|pick| pick.provider == Provider::Claude),
        })
        .collect()
}

/// The levels of effort Claude Code takes for a subagent given with
/// `--agents` (read from the real 2.1.348): any other makes it refuse the
/// whole of `--agents` ("Invalid --agents configuration"), so it is left
/// out.
pub const CLAUDE_AGENT_EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

/// Whether Claude Code takes `effort` for a subagent.
pub fn takes_agent_effort(effort: &str) -> bool {
    CLAUDE_AGENT_EFFORTS.contains(&effort)
}

/// Norma's subagents as Claude Code is given them (`--agents`): those
/// with a model, or none at all; an effort only where Claude Code takes
/// it ([`CLAUDE_AGENT_EFFORTS`]).
pub fn agents_json(agents: &[NormaAgent]) -> Option<String> {
    let mut all = Map::new();
    for agent in agents {
        let Some(pick) = &agent.model else {
            continue;
        };
        // Claude Code's `default` is no model a subagent is given: as
        // the conversation's is `inherit`.
        let model = if pick.id == "default" {
            "inherit"
        } else {
            pick.id.as_str()
        };
        let mut definition = json!({
            "description": description_of(agent.work),
            "prompt": prompt_of(agent.work),
            "model": model,
        });
        if let Some(effort) = pick.effort.as_deref().filter(|it| takes_agent_effort(it)) {
            definition["effort"] = json!(effort);
        }
        if matches!(agent.work, Work::Look | Work::Review) {
            definition["tools"] = json!(["Read", "Grep", "Glob"]);
        }
        all.insert(agent.name().to_string(), definition);
    }
    (!all.is_empty()).then(|| Value::Object(all).to_string())
}

/// What is added to a message to Claude Code while the conversation
/// prefers subagents: a request, not a guarantee. With `norma_on`
/// (Norma's subagents are given) it names them.
pub fn prefer_hint(norma_on: bool) -> String {
    let mut hint = String::from(
        "(Where the work splits into independent parts, hand them to subagents with the \
         Agent tool, several in one message so they run in parallel; do small things yourself.",
    );
    if norma_on {
        hint.push_str(
            " Prefer norma-look for reading, norma-simple for small changes, \
             norma-medium and norma-hard for the rest.",
        );
    }
    hint.push(')');
    hint
}

/// `text` with `hint` after it, a blank line between. A command (a
/// message that starts with `/`) and an empty message are left as they
/// are, as is one with no hint.
pub fn with_hint(text: &str, hint: &str) -> String {
    if hint.is_empty() || text.trim().is_empty() || text.trim_start().starts_with('/') {
        return text.to_string();
    }
    format!("{text}\n\n{hint}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        agent::Model,
        orchestration::{Slot, Which},
    };

    fn temp(name: &str) -> PathBuf {
        let folder =
            std::env::temp_dir().join(format!("norma-claude-agents-{name}-{}", std::process::id()));
        fs::remove_dir_all(&folder).ok();
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn the_head_is_read() {
        let (name, definition) = read(
            "---\nname: reviewer\ndescription: Reviews code.\nmodel: sonnet\ntools: Read, Grep\n---\nBody\n",
        )
        .unwrap();
        assert_eq!(name.as_deref(), Some("reviewer"));
        assert_eq!(definition.description, "Reviews code.");
        assert_eq!(definition.model.as_deref(), Some("sonnet"));
        assert_eq!(definition.tools.as_deref(), Some("Read, Grep"));
        // Tools as a list, a mark of order first, `\r\n`, no name.
        let (name, definition) =
            read("\u{feff}---\r\ntools:\r\n  - Read\r\n  - Bash\r\n---\r\n").unwrap();
        assert_eq!(name, None);
        assert_eq!(definition.tools.as_deref(), Some("Read, Bash"));
        assert_eq!(definition.model, None);
        // No head, a head never closed, a head that is not YAML.
        assert_eq!(read("Just text\n"), None);
        assert_eq!(read("---\nname: x\n"), None);
        let (name, definition) = read("---\n: : [\n---\n").unwrap();
        assert_eq!(name, None);
        assert_eq!(definition.description, "");
        // A description with `: ` in it, as many are written, is not
        // YAML: the head is read a line at a time.
        let (name, definition) = read(
            "---\nname: planner\ndescription: Use when: the work is large. Examples: one\nmodel: opus\n---\n",
        )
        .unwrap();
        assert_eq!(name.as_deref(), Some("planner"));
        assert_eq!(
            definition.description,
            "Use when: the work is large. Examples: one"
        );
        assert_eq!(definition.model.as_deref(), Some("opus"));
        assert_eq!(definition.tools, None);
    }

    #[test]
    fn every_start_of_a_definition_is_read() {
        let text = "---\nname: rëviewer ✓\ndescription: \"Lôoks — at 代码\"\nmodel: [a, b]\ntools:\n  - Read\n---\nBody ✓\n";
        for end in 0..=text.len() {
            if let Some(start) = text.get(..end) {
                let _ = read(start);
            }
        }
    }

    #[test]
    fn the_folders_and_the_users_are_listed_by_name() {
        let root = temp("list");
        let project = root.join("project");
        let user = root.join("user");
        fs::create_dir_all(folder_of(&project)).unwrap();
        fs::create_dir_all(&user).unwrap();
        fs::write(
            folder_of(&project).join("b.md"),
            "---\ndescription: B\n---\n",
        )
        .unwrap();
        fs::write(
            folder_of(&project).join("a.md"),
            "---\nname: Zed\nmodel: haiku\n---\n",
        )
        .unwrap();
        fs::write(folder_of(&project).join("notes.txt"), "---\n---\n").unwrap();
        fs::write(folder_of(&project).join("plain.md"), "No head\n").unwrap();
        fs::write(user.join("mine.md"), "---\ntools: Read\n---\n").unwrap();
        let found = list(Some(&project), Some(&user));
        let names: Vec<_> = found
            .iter()
            .map(|it| (it.name.as_str(), it.scope))
            .collect();
        assert_eq!(
            names,
            [
                ("b", Scope::Folder),
                ("Zed", Scope::Folder),
                ("mine", Scope::User)
            ]
        );
        assert_eq!(found[1].model.as_deref(), Some("haiku"));
        assert_eq!(found[1].path, folder_of(&project).join("a.md"));
        // A folder with none, or none at all.
        assert!(list(Some(&root.join("nothing")), None).is_empty());
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_new_definition_never_replaces_one() {
        let root = temp("new");
        let first = new_file(&root).unwrap();
        assert_eq!(first, folder_of(&root).join("new-agent.md"));
        fs::write(&first, "mine").unwrap();
        let second = new_file(&root).unwrap();
        assert_eq!(second, folder_of(&root).join("new-agent-2.md"));
        assert_eq!(fs::read_to_string(&first).unwrap(), "mine");
        let found = list(Some(&root), None);
        assert_eq!(found.len(), 1, "the one changed has no head now");
        assert_eq!(found[0].name, "new-agent-2");
        assert_eq!(found[0].model.as_deref(), Some("sonnet"));
        fs::remove_dir_all(&root).ok();
    }

    fn model(provider: Provider, id: &str, name: &str) -> Model {
        Model {
            provider,
            id: id.to_string(),
            name: name.to_string(),
            note: String::new(),
            resolved: String::new(),
            more: false,
            efforts: Vec::new(),
        }
    }

    #[test]
    fn norma_gives_a_subagent_for_each_kind_of_task_on_a_model_of_claude_codes() {
        let claude = vec![
            model(Provider::Claude, "opus", "Opus 5.5"),
            model(Provider::Claude, "sonnet", "Sonnet 5.5"),
            model(Provider::Claude, "haiku", "Haiku 5.5"),
        ];
        let ollama = model(Provider::Ollama, "qwen3.6:latest", "qwen3.6");
        let mut setup = Setup::default();
        // The places of a run are not looked at: Ollama there is nothing
        // to them.
        setup.set(Work::Simple, Which::Default, Slot::Model(Pick::of(&ollama)));
        let agents = norma_agents(&setup, Offered::Known(&claude));
        let shown: Vec<_> = agents
            .iter()
            .map(|agent| {
                (
                    agent.name(),
                    agent.model.as_ref().map(|pick| pick.id.as_str()),
                )
            })
            .collect();
        assert_eq!(
            shown,
            [
                ("norma-simple", Some("inherit")),
                ("norma-look", Some("inherit")),
                ("norma-medium", Some("inherit")),
                ("norma-hard", Some("inherit")),
                ("norma-review", Some("inherit")),
            ]
        );
        let json: Value = serde_json::from_str(&agents_json(&agents).unwrap()).unwrap();
        assert_eq!(json["norma-simple"]["model"], "inherit");
        assert_eq!(json["norma-look"]["tools"], json!(["Read", "Grep", "Glob"]));
        assert!(json["norma-hard"].get("tools").is_none());
        let review = &json[crate::review::NAME];
        assert_eq!(review["tools"], json!(["Read", "Grep", "Glob"]));
        assert_eq!(review["prompt"], crate::review::INSTRUCTIONS);
        assert_eq!(review["description"], crate::review::DESCRIPTION);
        assert_eq!(review["model"], "inherit");
        assert!(
            !json["norma-medium"]["description"]
                .as_str()
                .unwrap()
                .is_empty()
        );

        // One chosen, one not given, which is left out; none at all is no
        // `--agents`.
        setup.set_agent_slot(Work::Look, Slot::Model(Pick::of(&claude[0])));
        setup.set_agent_slot(Work::Simple, Slot::Nothing);
        let agents = norma_agents(&setup, Offered::Known(&claude));
        assert_eq!(agents[0].model, None);
        let json: Value = serde_json::from_str(&agents_json(&agents).unwrap()).unwrap();
        assert!(json.get("norma-simple").is_none());
        assert_eq!(json["norma-look"]["model"], "opus");
        let none: Vec<_> = agents
            .iter()
            .map(|agent| NormaAgent {
                work: agent.work,
                model: None,
            })
            .collect();
        assert_eq!(agents_json(&none), None);

        // Claude Code's Default is the conversation's model.
        setup.set_agent_slot(
            Work::Hard,
            Slot::Model(Pick::of(&model(Provider::Claude, "default", "Default"))),
        );
        let json: Value = serde_json::from_str(
            &agents_json(&norma_agents(&setup, Offered::Known(&claude))).unwrap(),
        )
        .unwrap();
        assert_eq!(json["norma-hard"]["model"], "inherit");
    }

    #[test]
    fn only_an_effort_claude_code_takes_is_given() {
        let claude = vec![
            model(Provider::Claude, "opus", "Opus 5.5"),
            model(Provider::Claude, "default", "Default"),
        ];
        let mut setup = Setup::default();
        let with = |at: usize, effort: &str| {
            Slot::Model(Pick::of(&claude[at]).with_effort(Some(effort.to_string())))
        };
        setup.set_agent_slot(Work::Simple, with(0, "high"));
        setup.set_agent_slot(Work::Look, with(0, "max"));
        // One it does not take would cost every subagent: left out.
        setup.set_agent_slot(Work::Medium, with(0, "ultra"));
        // As the conversation's model, an effort of its own.
        setup.set_agent_slot(Work::Hard, with(1, "low"));
        let json: Value = serde_json::from_str(
            &agents_json(&norma_agents(&setup, Offered::Known(&claude))).unwrap(),
        )
        .unwrap();
        assert_eq!(json["norma-simple"]["effort"], "high");
        assert_eq!(json["norma-look"]["effort"], "max");
        assert!(json["norma-medium"].get("effort").is_none());
        assert_eq!(json["norma-medium"]["model"], "opus");
        assert_eq!(json["norma-hard"]["model"], "inherit");
        assert_eq!(json["norma-hard"]["effort"], "low");
        // None set: none written.
        assert!(json[crate::review::NAME].get("effort").is_none());
        for effort in CLAUDE_AGENT_EFFORTS {
            assert!(takes_agent_effort(effort));
        }
        assert!(!takes_agent_effort("ultra"));
        assert!(!takes_agent_effort("High"));
    }

    #[test]
    fn the_hint_names_norma_s_subagents_only_when_they_are_given() {
        assert!(!prefer_hint(false).contains("norma-"));
        assert!(prefer_hint(true).contains("norma-look"));
        assert!(prefer_hint(true).starts_with('(') && prefer_hint(true).ends_with(')'));
    }

    #[test]
    fn the_hint_goes_after_a_message_but_not_a_command() {
        let hint = prefer_hint(false);
        assert_eq!(with_hint("fix it", &hint), format!("fix it\n\n{hint}"));
        assert_eq!(with_hint("/usage", &hint), "/usage");
        assert_eq!(with_hint("  /model x", &hint), "  /model x");
        assert_eq!(with_hint("", &hint), "");
        assert_eq!(with_hint("fix it", ""), "fix it");
        // A path in the middle is no command.
        assert!(with_hint("see /tmp", &hint).ends_with(&hint));
    }
}
