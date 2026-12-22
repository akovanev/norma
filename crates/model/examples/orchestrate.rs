//! Norma's orchestrator without the window: what is said is planned, the
//! plan is run, and what the run changed is applied to the folder, all
//! through the same `Session` the assistant's panel starts
//! (`Provider::Orchestrator`), with the setup the ORCHESTRATION sheet
//! keeps. What the planner and each worker say is written to the
//! terminal as it comes, and the conversation is kept as Norma keeps one
//! (`chats::Store`), so that the model test's export finds it.
//!
//! ```sh
//! cargo run --release -p norma-model --example orchestrate -- \
//!     [--folder DIR] [--chats DIR] [--setup FILE] [--yes] [--no-apply] \
//!     [--review] [--planner MODEL] PROMPT_FILE
//! ```
//!
//! `PROMPT_FILE` is `-` for what is piped in. A leading `/orchestrate`
//! is dropped. What a worker asks leave for is asked on the terminal
//! (`y`, `n`, or `a` for every later question but those about what may
//! hold secrets); with `--yes` everything is allowed but those, which
//! are refused when there is no terminal to ask on. Exits 0 only when a
//! plan was made and run to its end; 2 when nothing was planned or the
//! run failed. With `--review` (off by default) the work put together is
//! read by a reviewer before it is offered, as with the chat's Review
//! switch on.
//!
//! The setup is ORCHESTRATION's (`orchestration.json` beside Norma's
//! settings) unless `--setup` names another file; the conversation is
//! kept among Norma's own unless `--chats` names another folder. For
//! tests, `NORMA_CLAUDE_PROGRAM` names a program to run as Claude
//! Code (and as Codex), and `NORMA_OLLAMA_HOST` where Ollama is.

use std::{
    collections::HashMap,
    env, fs,
    io::{self, BufRead, IsTerminal, Read, Write},
    path::{Path, PathBuf},
    process::ExitCode,
    sync::mpsc,
    time::{Duration, Instant},
};

use norma_model::{
    agent::{self, AgentEnd, Asks, Event, Options, Provider, Session, Spent, took},
    chats::{self, Chat, Part},
    file_ops,
    orchestration::{
        self,
        integrate::{self, Applied, Changes},
        run::{Known, Proposal, Settings},
        verify,
    },
    session::Key,
};

struct Args {
    folder: PathBuf,
    prompt: String,
    chats: Option<PathBuf>,
    yes: bool,
    apply: bool,
    review: bool,
    planner: Option<String>,
    setup: Option<PathBuf>,
}

fn usage() -> ! {
    eprintln!(
        "usage: orchestrate [--folder DIR] [--chats DIR] [--setup FILE] [--yes] [--no-apply] [--review] [--planner MODEL] PROMPT_FILE|-"
    );
    std::process::exit(64);
}

fn args() -> Args {
    let mut folder = None;
    let mut chats = None;
    let mut yes = false;
    let mut apply = true;
    let mut review = false;
    let mut planner = None;
    let mut setup = None;
    let mut prompt_file = None;
    let mut given = env::args().skip(1);
    while let Some(arg) = given.next() {
        match arg.as_str() {
            "--folder" => folder = Some(PathBuf::from(given.next().unwrap_or_else(|| usage()))),
            "--chats" => chats = Some(PathBuf::from(given.next().unwrap_or_else(|| usage()))),
            "--setup" => setup = Some(PathBuf::from(given.next().unwrap_or_else(|| usage()))),
            "--planner" => planner = Some(given.next().unwrap_or_else(|| usage())),
            "--yes" => yes = true,
            "--no-apply" => apply = false,
            "--review" => review = true,
            "-h" | "--help" => usage(),
            _ if prompt_file.is_none() => prompt_file = Some(arg),
            _ => usage(),
        }
    }
    let prompt = match prompt_file.as_deref() {
        None => usage(),
        Some("-") => {
            let mut text = String::new();
            io::stdin()
                .read_to_string(&mut text)
                .unwrap_or_else(|error| {
                    eprintln!("could not read the prompt: {error}");
                    std::process::exit(66)
                });
            text
        }
        Some(file) => fs::read_to_string(file).unwrap_or_else(|error| {
            eprintln!("could not read {file}: {error}");
            std::process::exit(66)
        }),
    };
    let prompt = prompt.trim();
    let prompt = prompt.strip_prefix("/orchestrate").unwrap_or(prompt).trim();
    if prompt.is_empty() {
        eprintln!("the prompt is empty");
        std::process::exit(65);
    }
    let folder = folder.unwrap_or_else(|| env::current_dir().unwrap_or_else(|_| usage()));
    let folder = fs::canonicalize(&folder).unwrap_or(folder);
    Args {
        folder,
        prompt: prompt.to_string(),
        chats,
        yes,
        apply,
        review,
        planner,
        setup,
    }
}

// ---- Writing to the terminal ----

/// Whether the terminal takes colours.
fn coloured() -> bool {
    io::stdout().is_terminal() && env::var_os("NO_COLOR").is_none()
}

fn paint(code: &str, text: &str) -> String {
    if coloured() {
        format!("\x1b[{code}m{text}\x1b[0m")
    } else {
        text.to_string()
    }
}

fn note(text: &str) {
    println!("{}", paint("1;36", &format!("» {text}")));
}

/// One text that is said whole each time, written as it grows: whole
/// lines only, each after `prefix`.
#[derive(Default)]
struct Stream {
    written: String,
    pending: String,
}

impl Stream {
    fn grow(&mut self, text: &str, prefix: &str) {
        let new = match text.strip_prefix(self.written.as_str()) {
            Some(new) => new.to_string(),
            // Said again otherwise: written again from a new line.
            None => {
                self.flush(prefix);
                text.to_string()
            }
        };
        self.written = text.to_string();
        self.pending.push_str(&new);
        while let Some(end) = self.pending.find('\n') {
            let line: String = self.pending.drain(..=end).collect();
            println!("{prefix}{}", line.trim_end_matches('\n'));
        }
    }

    fn flush(&mut self, prefix: &str) {
        if !self.pending.is_empty() {
            println!("{prefix}{}", std::mem::take(&mut self.pending));
        }
    }
}

/// The first line of `text`, cut at `most` characters.
fn short(text: &str, most: usize) -> String {
    let line = text.lines().next().unwrap_or("").trim();
    if line.chars().count() > most {
        format!("{}…", line.chars().take(most).collect::<String>())
    } else {
        line.to_string()
    }
}

// ---- What a run is given ----

/// The models each provider offers now, asked as the panel asks them.
fn known(program: Option<&(String, Vec<String>)>, host: Option<&str>) -> (Known, Known, Known) {
    let looked = agent::presence::look(host);
    let claude = if program.is_none() && agent::claude::find().is_none() {
        Known::Missing
    } else {
        match agent::claude::offered(program) {
            Ok(offered) => Known::Models(offered.models),
            Err(error) => {
                note(&format!("Claude Code did not say its models: {error}"));
                Known::Absent
            }
        }
    };
    let ollama = match looked.ollama {
        Ok(models) => Known::Models(models),
        Err(_) => Known::Missing,
    };
    let codex = if program.is_none() && agent::codex::find().is_none() {
        Known::Missing
    } else {
        match agent::codex::offered(program) {
            Ok(models) => Known::Models(models),
            Err(error) => {
                note(&format!("Codex did not say its models: {error}"));
                Known::Absent
            }
        }
    };
    (claude, ollama, codex)
}

fn known_line(name: &str, known: &Known) -> String {
    match known {
        Known::Models(models) => format!("{name}: {} models", models.len()),
        Known::Missing => format!("{name}: not set up"),
        Known::Absent => format!("{name}: can't be asked"),
        Known::Unknown => format!("{name}: not known"),
    }
}

fn say_plan(proposal: &Proposal) {
    note("The plan");
    if !proposal.plan.summary.trim().is_empty() {
        println!("  {}", proposal.plan.summary.trim());
    }
    for (task, route) in proposal.plan.tasks.iter().zip(&proposal.routes) {
        let models: Vec<String> = route
            .tries
            .iter()
            .map(|pick| format!("{} ({})", pick.name, pick.provider.name()))
            .collect();
        let needs = if task.needs.is_empty() {
            String::new()
        } else {
            format!(", needs {}", task.needs.join(", "))
        };
        println!(
            "  {} [{}] {}{needs} → {}",
            task.id,
            task.kind.key(),
            task.title,
            if models.is_empty() {
                "no model can be asked".to_string()
            } else {
                models.join(", then ")
            }
        );
        if !task.files.is_empty() {
            println!("      files: {}", task.files.join(", "));
        }
    }
}

// ---- Questions ----

/// The terminal, to ask on whatever stdin is.
fn tty() -> Option<io::BufReader<fs::File>> {
    fs::File::open("/dev/tty").ok().map(io::BufReader::new)
}

enum Answer {
    Yes,
    No,
    All,
}

fn ask(question: &str, secret: bool) -> Answer {
    let Some(mut terminal) = tty() else {
        return Answer::No;
    };
    loop {
        print!(
            "{} ",
            paint(
                "1;33",
                &format!(
                    "{question} [y]es / [n]o{}?",
                    if secret { "" } else { " / [a]ll from now on" }
                )
            )
        );
        io::stdout().flush().ok();
        let mut line = String::new();
        if terminal.read_line(&mut line).unwrap_or(0) == 0 {
            return Answer::No;
        }
        match line.trim().to_lowercase().as_str() {
            "y" | "yes" => return Answer::Yes,
            "n" | "no" => return Answer::No,
            "a" | "all" if !secret => return Answer::All,
            _ => {}
        }
    }
}

// ---- The conversation as Norma keeps it ----

struct Kept {
    chat: Chat,
    /// The place of each block of the run's own words among the parts.
    blocks: HashMap<String, usize>,
    store: Option<(chats::Store, Key)>,
    turn: u64,
}

impl Kept {
    fn new(prompt: &str, folder: &Path, store: Option<PathBuf>) -> Self {
        let now = chats::now();
        let store = store.or_else(chats::default_folder).and_then(|dir| {
            Some((
                chats::Store::new(dir),
                Key::of(None, &[folder.to_path_buf()])?,
            ))
        });
        Self {
            chat: Chat {
                id: chats::new_id(),
                title: short(prompt, 60),
                provider: Provider::Orchestrator,
                model: None,
                effort: None,
                subagents: false,
                review: false,
                resume: None,
                created: now,
                updated: now,
                parts: vec![Part::Mine {
                    text: prompt.to_string(),
                    images: Vec::new(),
                }],
            },
            blocks: HashMap::new(),
            store,
            turn: 0,
        }
    }

    fn said(&mut self, block: &str, text: &str) {
        match self.blocks.get(block) {
            Some(&at) => self.chat.parts[at] = Part::Answer { text: text.into() },
            None => {
                self.blocks.insert(block.to_string(), self.chat.parts.len());
                self.chat.parts.push(Part::Answer { text: text.into() });
            }
        }
    }

    fn note(&mut self, text: &str, error: bool) {
        self.chat.parts.push(Part::Note {
            text: text.into(),
            error,
        });
    }

    fn save(&mut self) {
        self.chat.updated = chats::now();
        self.turn += 1;
        if let Some((store, key)) = &self.store
            && let Err(error) = store.save(self.turn, key, &self.chat)
        {
            eprintln!("the conversation could not be kept: {error}");
        }
    }
}

// ---- The run ----

#[derive(PartialEq, Eq)]
enum Stage {
    Planning,
    Running,
    Over,
}

fn main() -> ExitCode {
    let args = args();
    let program = env::var("NORMA_CLAUDE_PROGRAM")
        .ok()
        .map(|program| (program, Vec::new()));
    let host = env::var("NORMA_OLLAMA_HOST").ok();

    let setup = args
        .setup
        .clone()
        .or_else(orchestration::default_file)
        .map(|file| orchestration::Store::new(file).load())
        .unwrap_or_default();
    note("Asking the providers for their models…");
    let (claude, ollama, codex) = known(program.as_ref(), host.as_deref());
    println!(
        "  {} · {} · {}",
        known_line("Claude Code", &claude),
        known_line("Ollama", &ollama),
        known_line("Codex", &codex)
    );
    // A folder of this program's own, never Norma's: the app clears
    // away what it finds in its own as it starts.
    let runs = env::temp_dir().join(format!("norma-orchestrate-{}", std::process::id()));
    let settings = Settings {
        setup,
        claude,
        ollama,
        codex,
        runs: runs.clone(),
    };

    let mut options = Options::new(Provider::Orchestrator);
    options.folder = Some(args.folder.clone());
    options.model = args.planner.clone();
    options.program = program.clone();
    options.codex_program = program;
    options.host = host;
    options.run = Some(settings);
    let (woke, wakes) = mpsc::channel();
    let session = Session::start(options, move || {
        woke.send(()).ok();
    });

    let mut kept = Kept::new(&args.prompt, &args.folder, args.chats.clone());
    kept.save();
    note(&format!("Planning in {}", args.folder.display()));
    session.send(&args.prompt, &[]);

    let began = Instant::now();
    let mut stage = Stage::Planning;
    let mut proposal: Option<Proposal> = None;
    let mut changed: Option<Changes> = None;
    let mut spent: Option<Spent> = None;
    let mut failure: Option<String> = None;
    let mut allow_all = args.yes;
    let mut own: HashMap<String, Stream> = HashMap::new();
    let mut theirs: HashMap<(String, String), Stream> = HashMap::new();
    // An agent's tool id → what to write before its lines.
    let mut agents: HashMap<String, String> = HashMap::new();

    while stage != Stage::Over {
        wakes.recv_timeout(Duration::from_millis(500)).ok();
        for event in session.take_events() {
            match event {
                Event::Said { block, text } => {
                    own.entry(block.clone()).or_default().grow(&text, "");
                    kept.said(&block, &text);
                }
                Event::Subagent { tool, event } => {
                    let label = agents.get(&tool).cloned().unwrap_or_else(|| tool.clone());
                    let prefix = paint("2", &format!("  [{label}] "));
                    match *event {
                        Event::Said { block, text } => {
                            theirs
                                .entry((tool, block))
                                .or_default()
                                .grow(&text, &prefix);
                        }
                        Event::Told { text } => {
                            println!(
                                "{prefix}{}",
                                paint("2", &format!("told: {}", short(&text, 100)))
                            );
                        }
                        Event::ToolUsed(used) => {
                            println!("{prefix}→ {} {}", used.name, short(&used.summary, 100));
                        }
                        Event::ToolAnswered {
                            failed: true, text, ..
                        } => {
                            println!("{prefix}✗ {}", short(&text, 100));
                        }
                        _ => {}
                    }
                }
                Event::AgentStarted { id, tool, name, .. } => {
                    note(&format!("{id} began: {}", short(&name, 80)));
                    agents.insert(tool, id);
                }
                Event::AgentModel { id, model } => println!("  {id} is on {model}"),
                Event::AgentNext {
                    id,
                    next: Some(next),
                } => {
                    println!("  {id}: if it fails, {next} takes it")
                }
                Event::AgentEnded { id, how, tokens } => {
                    for ((tool, _), stream) in theirs.iter_mut() {
                        if agents.get(tool) == Some(&id) {
                            stream.flush(&paint("2", &format!("  [{id}] ")));
                        }
                    }
                    let how = match how {
                        AgentEnd::Done => paint("32", "done"),
                        AgentEnd::Failed => paint("31", "failed"),
                        AgentEnd::Stopped => paint("33", "stopped"),
                    };
                    let tokens = tokens.map(|t| format!(", last call {}", agent::tokens(t)));
                    note(&format!("{id} {how}{}", tokens.unwrap_or_default()));
                }
                Event::ToolUsed(used) => println!("→ {} {}", used.name, short(&used.summary, 100)),
                Event::Asked {
                    request,
                    tool,
                    leave,
                } => {
                    let secret = leave == Asks::Secret;
                    println!(
                        "{}",
                        paint("1;33", &format!("? {} asks: {}", tool.name, tool.summary))
                    );
                    if !tool.detail.trim().is_empty() {
                        for line in tool.detail.lines().take(20) {
                            println!("    {line}");
                        }
                    }
                    let allow = if allow_all && !secret {
                        println!("  allowed (all)");
                        true
                    } else {
                        match ask("Allow", secret) {
                            Answer::Yes => true,
                            Answer::No => false,
                            Answer::All => {
                                allow_all = true;
                                true
                            }
                        }
                    };
                    session.answer(&request, allow);
                }
                Event::Withdrawn { request } => println!("  (question {request} withdrawn)"),
                Event::Planned(made) => {
                    say_plan(&made);
                    proposal = Some(made);
                }
                Event::Changed(changes) => changed = Some(changes),
                Event::Spent(now) => spent = Some(now),
                Event::TurnEnded { failure: why } => {
                    for stream in own.values_mut() {
                        stream.flush("");
                    }
                    if let Some(why) = &why {
                        println!("{}", paint("31", &format!("The turn failed: {why}")));
                        kept.note(why, true);
                    }
                    kept.save();
                    match stage {
                        Stage::Planning => match (&proposal, why) {
                            (Some(_), None) => {
                                note("Running the plan");
                                session.run(HashMap::new(), args.review);
                                stage = Stage::Running;
                            }
                            (_, why) => {
                                failure = Some(why.unwrap_or_else(|| "No plan was made.".into()));
                                stage = Stage::Over;
                            }
                        },
                        Stage::Running => {
                            failure = why;
                            stage = Stage::Over;
                        }
                        Stage::Over => {}
                    }
                }
                Event::Ended { why } => {
                    println!("{}", paint("31", &format!("The session ended: {why}")));
                    kept.note(&why, true);
                    failure.get_or_insert(why);
                    stage = Stage::Over;
                }
                _ => {}
            }
        }
    }

    if let Some(changes) = &changed {
        note(&format!(
            "What the run changed ({} files)",
            changes.files.len()
        ));
        for change in &changes.files {
            println!("  {} {}", change.letter(), change.path.display());
        }
        for task in &changes.delivered {
            if task.collided || !task.verdict.is_verified() {
                println!("  {}: {}", task.title, task.verdict.said());
            }
        }
        for (title, why) in &changes.left_out {
            println!("  left out: {title}: {why}");
        }
        if let Some(ran) = &changes.commands {
            println!("  {}", verify::commands_note(Some(ran)).1);
        }
        if args.apply && !changes.files.is_empty() {
            let applied = integrate::apply(changes, &HashMap::new(), file_ops::trash);
            let mut lines = Vec::new();
            for (path, how) in applied {
                let shown = path
                    .strip_prefix(&args.folder)
                    .unwrap_or(&path)
                    .display()
                    .to_string();
                let how = match how {
                    Applied::Written { merged: false } => "written".to_string(),
                    Applied::Written { merged: true } => "written, merged".to_string(),
                    Applied::Trashed => "put in the Trash".to_string(),
                    Applied::AsItIs => "already so".to_string(),
                    Applied::Left(why) => format!("left: {why}"),
                };
                println!("  applied: {shown}: {how}");
                lines.push(format!("- `{shown}`: {how}"));
            }
            kept.note(&format!("Applied:\n{}", lines.join("\n")), false);
            kept.save();
        }
    } else if failure.is_none() {
        note("The run changed nothing");
    }
    session.discard();
    drop(session);
    fs::remove_dir_all(&runs).ok();

    if let Some(spent) = &spent {
        let total: u64 = spent.uses.iter().map(|one| one.total()).sum();
        note(&format!(
            "Spent {} tokens in all ({})",
            agent::tokens(total),
            spent
                .uses
                .iter()
                .map(|one| format!("{} {}", one.model, agent::tokens(one.total())))
                .collect::<Vec<_>>()
                .join(" · ")
        ));
    }
    note(&format!("Over in {}", took(began.elapsed().as_secs())));
    if kept.store.is_some() {
        println!("  kept as conversation {}", kept.chat.id);
    }
    match failure {
        Some(why) => {
            eprintln!("orchestrate: {why}");
            ExitCode::from(2)
        }
        None if proposal.is_none() => ExitCode::from(2),
        None => ExitCode::SUCCESS,
    }
}
