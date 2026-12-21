# Orchestrator: plan

A plan, not yet built. The pictures are in
[orchestrator-diagrams.md](orchestrator-diagrams.md).

## What it is for

The user types what is to be done. Norma has a strong model split it
into tasks, runs the tasks side by side, each on the model that fits it
(the simple ones on a local model of Ollama's, the rest on Claude's),
puts what they changed together, and shows it to the user before any of
it reaches the open folder.

Norma is the orchestrator, not Claude Code: the plan, who runs what, and
what happens to the files are Norma's. Claude Code and Ollama are
workers that can be swapped. (Claude Code orchestrates only its own
models; that is why its subagents can't be Ollama's.)

## Where this comes from, and where it differs

The starting point was a conversation with ChatGPT ("Ollama Agent
Orchestration"). Its advice is kept where it fits:

- The IDE owns the orchestration; providers are workers behind one
  interface.
- A planner makes a graph of tasks; a scheduler runs what is ready, side
  by side; a router picks the model; a stronger model puts the results
  together.
- Workers do not write into the shared folder at the same time: they
  hand in patches, or work in a git worktree each.
- MCP is a way in for others, not how the parts talk inside.

It does not fit Norma in these, so the plan differs:

| The conversation said | Norma has | So |
| --- | --- | --- |
| Tokio, reqwest, a `JoinSet` | No async runtime in `norma-model`: threads, and a channel that only says there is news | The run is a thread that owns `Session`s, as a `Session` owns its own |
| The Anthropic Messages API | The user's own Claude Code, the `claude` program (`agent/claude.rs`) | A Claude worker is a Claude Code started in a folder. It edits with its own tools and asks leave through `--permission-prompt-tool stdio` |
| A new `ModelProvider` trait | `agent::Session`, `Options` and `Event` are that interface already | No new trait. A worker is a `Session`; a later provider (the Agent Client Protocol, next step 6 of `CLAUDE.md`) is a worker for free |
| Ollama edits through tools the IDE gives | `agent/files.rs` only looks, by design | Tools that write are the new part, and only ever inside a task's copy |
| git2, an MCP SDK | `git.rs` runs the `git` program; no MCP client or server | Worktrees through `git.rs`. An MCP server is left for later |
| 2 to 4 weeks | Small steps the owner reviews | The steps below, each with its tests |

Not checked: what the conversation said of Ollama's own integration
with Claude Code (its "Option D"). It is not used here.

## The decisions the design hangs on

Decided by the owner (see Decided, near the end).

### 1. The orchestrator is a third provider

`Provider::Orchestrator`, beside `Claude` and `Ollama`. A conversation
with it is a `Session` like any other, so the panel hears a run as the
events it already knows:

- The plan and the summary are `Event::Said`.
- A task is an agent: `AgentStarted` (its `tool` is the task's id),
  `AgentProgress`, `AgentModel`, `AgentEnded`. What its worker says and
  does is wrapped in `Event::Subagent`, with `Event::Told` for the
  task it was given.
- A worker's question is passed on as `Event::Asked` (plain, as Claude
  Code's own subagents' questions come), under a key of the run's own
  (`orchestrator-ask-N`), which is mapped back to the worker and its
  request: task ids can hold anything. What the worker asks no more,
  or asked when it ends, is `Event::Withdrawn`.
- Stop is `Session::stop`; dropping the session ends every worker.

So the Agents list, the count beside Send, a task's own tab
(`open_agent_tab`), the tokens, the times and the dots are reused.
Read in the code: `Agents::hear` lists an agent that is heard to begin
with no tool of the model's behind it, which is what a task is.

What the interface has to gain, since a card can't be made of words
and `Session::answer` takes only yes or no:

- `Event::Planned(Proposal)`: the plan, and the models each task would
  be asked on (`Route`). The plan card is drawn from it.
- `Session::run(choices)`: Run, with the models as the user left them.
  Cancel is `Session::stop`.
- `Event::Changed(Changes)`: the files the run would change, and what
  was done, once the changes are together. The changes card is drawn
  from it.
- `Session::changes()`: what each file is to become, for Apply; and
  `Session::discard()`, which clears the copies away.

The panel does not write files. On Apply it says
`AssistantEvent::Apply`, as it says `Follow` for a link; the workspace
hands the files to the editor, which writes them by its own rules.

New in the window, then: the two cards, those two events, and a
comparison of two given texts.

How it differs from Claude Code's own subagents: those are started by
the model, inside one Claude Code, and Norma only hears of them. A task
is started by Norma, is a Claude Code or an Ollama conversation of its
own, in a folder of its own. A Claude worker may still start subagents
of its own; they are passed over (not listed, what they say not
shown): `Event::Subagent` wraps one level, and a tab of an agent has no
agents of its own.

**How a run is begun.** Choosing Orchestrator in the menu of models
makes every message of that conversation a request to plan and run.
`/orchestrate …` typed in a conversation of Claude Code's or Ollama's
opens a new conversation with the orchestrator and says the rest to
it: one conversation never has two providers. The models the
orchestrator offers in the menu are Claude Code's (`Event::Models`):
the one chosen there is the planner's for that conversation, in place
of the setup's default; with none chosen it is the setup's.

### 2. A task works in a copy, and hands in a patch

Workers side by side in one folder would write over each other, and
over what the user is typing. So:

- As a run begins, the folder is taken as it is: `git stash create`
  makes a commit of the tracked files with their changes and touches
  nothing. New files git does not know and does not ignore are copied
  after.
- Each task gets a worktree of that commit (`git worktree add
  --detach`), kept in the app's own folder (`runs/…` beside the
  settings), never inside the open folder: the tree and the watcher see
  nothing of it.
- A Claude worker is started in its worktree. An Ollama worker's tools
  have the worktree as their root.
- A task that depends on others gets a worktree with their patches
  already in it.
- Once a copy is ready (the new files copied, the patches it depends
  on put in), it is noted as it is: `git add -A`, `git write-tree`.
  When the task's turn ends, its patch is what differs from that
  (`git add -A`, `git diff --cached --binary <tree>`): only the task's
  own work, not what it was given. No commit, so no hooks and no
  identity.
- The patches go, in the order the tasks ended, into one more worktree,
  the copy of the whole (`git apply --3way`). What collides is given to
  the integrator, a stronger model working in that copy.
- **Nothing is written into the open folder until the user chooses
  Apply.** Then each changed file goes through the editor's own rules
  (`hold_writes`, `writes_settled`, `drop_changes`, `read_again`). A
  file that is no longer as the snapshot had it (the user went on
  typing) is merged if the two changes are apart (`git merge-file`) and
  otherwise left as it is, and said so. A file that was deleted goes to
  the Trash.

Tried in a throwaway repository: three tasks, one needing another,
one new file git did not know, a change of the user's not committed.
Each patch held only its task's files, all three went into the copy of
the whole, and the folder and its stashes were as before. On a folder
with nothing changed `git stash create` says nothing (the snapshot is
then `HEAD`); in a repository with no commit yet it fails, and so does
a run, saying so.

What this costs: a run needs the folder to be a git repository with a
commit (the run says so and does nothing otherwise), a worktree has no `target` or
`node_modules`, so a worker that builds starts cold, and what is not
tracked and ignored (a `.env`) is not there.

What is ignored is not handed in either, with one exception: the files
a task names in its plan (`Task::files`). A task's patch, and the
changes of the whole, carry those even where git ignores them, staged
with `git add --force` (`git::add_all`). Only files that are there
count: paths from the folder on, with no `..`, and never a folder, or
all in it (`target/` too) would go (`Copy::named`). This is how a
report a task writes into an ignored folder (`investigations/`, see
`playground/orchestration/`) reaches the user's folder through Apply. Nothing
else that is ignored is carried.

### 3. The plan is shown before anything runs

The planner is Claude Code in the open folder with only the tools that
look, on the model the conversation has chosen: `--tools Read,Bash`, an
allow-list (the tools Claude Code has change from version to version:
2.1 has no Glob or Grep, and many that act, which a deny-list would
miss), with `--strict-mcp-config` so that no MCP server's tools are
there either; whatever it asks about a command is asked of the user. A
task that only looks is given the same. It answers with the plan as JSON; `plan.rs` reads it from
the answer loosely and refuses what makes no sense (a task that depends
on itself or on nothing known, more than 12 tasks). Whether
`--json-schema` holds with the streaming output is to be tried; reading
a fenced block of JSON is the fallback, and needed anyway if the
planner is ever Ollama.

A task of the plan: an id, a few words, what to do in full, the tasks
it needs done first, how hard it is (`simple`, `medium`, `hard`, or
`look`: reads only), and the files it expects to touch (for showing,
and to warn where two tasks name the same).

The plan card lists the tasks with the model each would get, which the
user can change, and has Run and Cancel. A run costs tokens and time;
nothing starts unseen.

### 4. Which model, and which if that one can't

Every kind of work has a **default** model and a **fallback**, set by
the user in the Orchestration sheet (decision 6):

Every place starts with **none**: Norma picks no model by itself. A
run with nothing set plans only with the conversation's own model and
has no model for its tasks until the user chooses them. A setup that
works well, for example:

| Kind of work | Default | Fallback |
| --- | --- | --- |
| Planner | Claude Code, opus | Claude Code, sonnet |
| `simple` task | Ollama, a local model | Claude Code, haiku |
| `look` task (reads only) | Claude Code, haiku | Claude Code, sonnet |
| `medium` task | Claude Code, sonnet | Claude Code, opus |
| `hard` task | Claude Code, opus | none |
| Integrator | Claude Code, opus | Claude Code, sonnet |

Any model of Claude Code, Codex or Ollama can be put in any place,
Fable too; a default or a fallback may be None. `route.rs` is the one place that says which
model a piece of work gets:

- the model the user chose for that task on the plan card, if any;
- otherwise the default of its kind;
- **the fallback instead**, at once, when the default can't be asked:
  its provider is not there (Ollama not running, Claude Code not
  installed) or no longer offers it;
- **the fallback afterwards**, once, when the default was asked and
  the work failed: the turn ended with a failure, the worker died, a
  task that was to change files changed none, or a task that only
  looks did not say what it found. A task the user
  stopped or refused leave to is not tried again.

A task that only looks hands in words, not a patch, so its words are
what is judged: it is told to write a line that says only `REPORT`
over what it found, only what is under that line is told to the tasks
that need it, and an answer without one is a failure
(`run::report_of`). This is for the model that lost its task: on the
first real run three looks on qwen3.6 read CLAUDE.md and answered "How
can I help you?", ended well, and were taken as done
(`investigations/2026-12-19-comparison.md`). Most likely they lost it
because Ollama, given more than the model takes at once, leaves out the
oldest of what was said, the task first, and says nothing (seen from a
probe with a small model; that run's own server log was not kept). So a run's workers
on Ollama are sent `truncate` and `shift` off (`Options::whole`):
Ollama then refuses, the work fails, and the fallback is asked. How
much a model is given at once (`num_ctx`) is set in the sheet, CONTEXT;
as Norma starts it is Ollama's own choice, which goes by the machine's
memory.

A task is told which model planned, which it is given to, and which
did each task it needs, each with its provider: a task that writes a report can say so, and
nothing else tells it.

Work whose fallback fails too, or has none, is Failed, and the tasks
that need it are Skipped. A planner or integrator that fails so ends
the run, with what went wrong.

Models are named by the ids the providers offer (`Event::Models`,
`ollama::models`), never by names written in the code; the table above
is found by looking among what is offered ("opus" in the id), and a
place nothing is found for starts empty and is said so in the sheet.

At most so many run at once for each provider, set in the same sheet:
1 for Ollama as Norma starts (a local model answers one at a time
unless its server is set otherwise), 3 for Claude Code.

### 5. Leave

- The planner only looks, in the open folder; its tools ask as Claude
  Code's do today.
- In a task's copy, a worker's reads and writes of files inside the
  copy are allowed by Run on the plan card: the copy is not the user's
  folder, and all of it is shown before Apply. It is the run answering
  Allow as each is asked, as Allow all answers, never a flag or a
  permission mode given to Claude Code. **This widens a rule of
  `CLAUDE.md`** ("a tool runs only if Claude Code's own settings allow
  it or the user clicked Allow or Allow all"): Run becomes a third way,
  for files inside a copy only. The rule is to be rewritten with step 6.
- Anything else still asks, on a card in the conversation, naming the
  task: Bash above all, which reaches wherever it likes, and every
  other tool. Allow all in the folder answers those too, as now.
- What may hold secrets is never copied by Norma and is asked about
  each time (`Asks::Secret`), as now.
- Ollama's tools that write refuse a path that leaves the copy, links
  followed (`files::prepare`).

### 6. The setup is a sheet, opened by ORCHESTRATION

As Model Chains were set up on the `multi-llms` branch (a row of the
list of sessions that opens a sheet over the assistant, a model and its
fallback chosen from menus, kept in a file beside the settings):

- **ORCHESTRATION** is a row at the bottom of the list of sessions,
  under MCP SERVERS and a line, and over Agents (`render_agents` draws it, as it
  draws MCP SERVERS; as tall, through `sessions_height`). A click
  opens the sheet over the assistant, in place of what was said and of
  the message; a second click, Escape or × puts it away. Opening it
  starts nothing but asking the providers which models they have.
- The sheet has a row for each kind of work of the table above: its
  name, a few words on what it is, and two buttons, **Default** and
  **Fallback**. Each opens a menu of the models, Claude Code's then
  Ollama's under their headings, with None first in a fallback's. A
  model that is not offered now (Ollama not running) is greyed out and
  still shown by the name it had when chosen.
- Under the rows: how many at once, for Claude Code and for Ollama (−
  and +, 1 to 8), and **Reset to defaults**.
- A choice is kept as it is made; there is no Save. It is for the whole
  app, kept in `orchestration.json` beside the settings, written whole,
  the newest choice winning. Only `main.rs` says where
  (`use_orchestration`), so the UI test never reads or writes the
  user's; nothing is written until what was kept has been read.
- A run takes the setup as it is when Run is clicked; changing it
  later does not change a run under way. The plan card shows, for each
  task, the default it would get, and the fallback after it in grey.
- The sheet is the servers' sheet's sibling: its own key context,
  which swallows what edits the message or the file; put away when
  another conversation is shown, by `leave` and a change of folder; its
  menus are its own, `deferred`. Its rows and buttons are clicked by
  position in `tests/ui/orchestration.rs`.

The `multi-llms` branch is not merged, so nothing of it is here to
build on: the sheet is written after it and after `assistant/servers.rs`.
What differs from a chain: the places are fixed (the kinds of work),
not made and named by the user, and a place takes a model of either
provider, since here it is Norma that hands the work out, not Claude
Code.

## The parts

In `crates/model` (no `gpui`; all of it unit-tested without a window):

| File | What it is |
| --- | --- |
| `orchestration/plan.rs` | A plan and its tasks; read from a model's answer; what is wrong with one. Whatever the text, an answer, not a panic |
| `orchestration/schedule.rs` | Which tasks may start now, given what is done, failed, stopped, and how many run for each provider. No threads, no clock: a table of states |
| `orchestration/route.rs` | Which provider and model a piece of work gets, and which after it: the task's own choice, the default, the fallback |
| `orchestration.rs` | The setup: a default and a fallback for each kind of work, how many at once; what it starts as, given the models offered; kept in `orchestration.json` (`Store`, newest turn wins). A file that can't be understood is the setup Norma starts with |
| `orchestration/room.rs` | The snapshot, a copy for a task, its patch, clearing away. Blocking |
| `orchestration/integrate.rs` | Patches into the copy of the whole; what collided; what a file is to become in the open folder (as it is, merged, or left). Blocking |
| `orchestration/run.rs` | A run: the thread that owns the planner, the workers and the integrator, and says what happens as `Event`s |
| `agent.rs` | `Provider::Orchestrator`; `Event::Planned` and `Event::Changed`; `Session::run`, `changes` and `discard`; `Options` says whether the tools may write |
| `agent/files.rs` | Write, Edit (one text for another, once) and Create, beside List, Read and Search |
| `git.rs` | `snapshot`, `add_worktree`, `remove_worktree`, `patch_of`, `apply_patch`, `merge_file` |

In `src/ui`:

| File | What changes |
| --- | --- |
| `assistant.rs` | The provider in the menu of models; `/orchestrate` taken in `send`, as `/mcp` is |
| `assistant/orchestrate.rs` (new) | The plan card (tasks, a model each, Run, Cancel) and the changes card (the files, Review, Apply, Discard) |
| `assistant/orchestration.rs` (new) | The sheet of the setup, and the row ORCHESTRATION that opens it |
| `assistant/agents.rs` | Draws the row ORCHESTRATION between MCP SERVERS and Agents; a task is listed as an agent is |
| `editor/diff_view.rs` | A comparison of two given texts (the snapshot's and the run's), not only of what git has staged |
| `editor/saving.rs` | Writing a run's files by the rules for what writes an open file |
| `workspace.rs` | `AssistantEvent::Apply` handed to the editor |
| `main.rs` | `use_runs`: where the copies are kept, without it (the UI test) a temp folder; `use_orchestration`: where the setup is kept |

## Steps

Small, each reviewed before the next, each ending with `cargo fmt`,
`clippy`, `test` and a release build. The setup comes first: it is
seen and tried by itself, and everything after reads it.

1. **The setup, kept.** *(Built.)* `orchestration.rs`: the kinds of work, a
   default and a fallback each, how many at once, what it starts as
   from the models offered, reading and writing. Tests only.
2. **The sheet.** *(Built.)* The row ORCHESTRATION and the sheet: the rows, the
   two menus, None, a model that is not there, how many at once, Reset.
   A scenario in `tests/ui/orchestration.rs`, screenshots to look at.
   Nothing uses the setup yet.
3. **The plan.** *(Built.)* `plan.rs`: the types, reading, refusing. Tests: plans
   that are well, every start of one, cycles, letters of several bytes.
4. **The schedule and the models.** *(Built.)* `schedule.rs`: tasks that need
   others, the most at once, a failure skipping what needs it, Stop.
   `route.rs`: the default, the fallback at once, the fallback
   afterwards. Tests only.
5. **Tools that write.** *(Built.)* `files.rs`: Write, Edit, Create, only when
   `Options` says so, which nothing but a run does. Tests: nothing
   outside the root, links, secrets, an Edit whose text is not there or
   there twice. Then one task of a real qwen from a probe, to see what
   it makes of them.
6. **Copies.** *(Built.)* `git.rs` and `room.rs`, against repositories made in the
   tests: changes not committed, new files, a folder that is no
   repository, one with no commit, clearing away after a crash.
7. **The run.** *(Built.)* `run.rs` and `Provider::Orchestrator`, with the shell
   script that stands in for Claude Code and the test's own Ollama
   server: a plan, two tasks side by side, a question passed up and
   answered, a default that is not there, a task that fails and is
   done by its fallback, Stop, a worker that dies. Also what a
   run spent: each worker's provider says what its session has spent
   (`Event::Spent`), the run keeps each worker's latest totals, and
   before its turn ends it says a `**Spent**` table: each worker and
   try, its model, tokens and time, then the totals by model and the
   whole run's time (`spent_table`).
8. **The plan card.** *(Built.)* Also `room::clear_away` as the app
   starts. `/orchestrate`, the card with each task's default and
   fallback, Run and Cancel; tasks in the Agents list and their tabs.
   A scenario in `tests/ui/`. Choosing a task's model on the card is
   left for later: it is the setup's, before Run.
9. **The changes.** *(Built.)* `integrate.rs`, the changes card, the comparison of
   a file, Apply and Discard through the editor's rules. Scenarios: a
   file open with changes, one changed on disk meanwhile, one deleted.
10. **The integrator.** *(Built.)* Patches that collide given to a stronger model
    in the copy of the whole; the checks it is told to run.
11. **By hand, against the real ones.** Real Claude Code and a real
    Ollama, in the real window; what was only seen offscreen listed in
    `CLAUDE.md`'s Known gaps, with the rules that are easy to break.

Later, each a step of its own: Apply file by file, folders that are no
repository (copies made by copying), the workspace's other folders, a
run kept and gone on with after a quit, tasks for an agent of the Agent
Client Protocol, an MCP server over the same tools for agents outside
Norma.

## Decided

By the owner, 19 December 2026.

1. **How workers change files**: a worktree each and a patch handed
   in, written into the folder on Apply.
2. **Where a run is typed**: the orchestrator as a provider in the menu
   of models, and `/orchestrate` in any conversation.
3. **Leave inside a copy**: reads and writes of files inside the copy
   are allowed by Run; everything else asks.
4. **Without git**: a run is refused, and says why.
5. **The workspace's other folders**: the first folder only, as Claude
   Code today.
6. **Apply**: all the files or none at first.
7. **The models**: a default and a fallback for each kind of work, set
   in a sheet opened by ORCHESTRATION in the list of sessions, after
   the Model Chains of `multi-llms`.

## What is not known yet

- Whether a local model (qwen) edits well enough with Write and Edit to
  be worth a task; step 4 ends by trying.
- Whether Claude Code keeps its plan to the schema while streaming.
- How Claude Code behaves in a worktree outside the folder it knows:
  its settings that are not tracked (`.claude/settings.local.json`) are
  not there, so what the user allowed in the folder is not allowed in
  the copy.
- How many Claude Codes at once the user's plan bears.
- What `git worktree add` in the user's repository sets off: it writes
  under `.git/worktrees`, which the watcher must not take for news
  (`git::is_status_file`).
- A folder that is a subfolder of its repository: a worktree is of the
  whole repository, so a worker has to be started in the same subfolder
  of its copy.
- Whether the lists of agents take tasks as they are: read in
  `Agents::hear`, not run.
- Submodules, LFS and very large repositories were not thought through.
