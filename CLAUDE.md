# Norma

A small code editor in Rust, in the spirit of VS Code, built step by step.

## Goals

- Runs on **macOS and Windows**.
- **Efficient in performance and memory.** Do work lazily and off the UI
  thread; build only what is on screen.
- Grows in small steps. The owner reviews each step before the next.

## Commands

```sh
cargo run                         # empty window
cargo run -- <folder>...          # open folders
cargo run -- x.norma-workspace    # open a workspace file
cargo test                        # unit tests of both crates + the UI test
cargo test --test ui              # the UI test only
NORMA_UI_ONLY=assistant cargo test --test ui   # only scenarios named so
cargo clippy --all-targets        # must be clean
cargo fmt
scripts/bundle.sh [--install]     # macOS: target/release/Norma.app
scripts/model-test.sh [--yes] [step...]   # the model test from a terminal
```

Run `cargo fmt`, `cargo clippy --all-targets`, `cargo test` and
`cargo build --release` before calling a step done.

The Rust version is pinned in `rust-toolchain.toml`; GPUI needs it.

## Layout

Two crates, split by which way dependencies point. Cargo's commands cover
both (`default-members`).

- `crates/model/` (`norma-model`) — logic and data. **Does not depend on
  `gpui`** (`grep -rn gpui crates/model` stays empty), so all of it is
  unit-tested without a window. The app reaches it as `crate::model`.
  - `buffer.rs` — text of a file: lines, edits, undo/redo, caret movement,
    the word or line a double or triple click selects (`word_at`,
    `line_at`), loading, exact contents for saving. Counts its changes
    (`revision`) and remembers the first line changed
    (`take_changed_from`).
  - `syntax.rs` — colouring: a hand-written lexer per language (Python,
    JavaScript, TypeScript, JSON, HTML, Markdown; Rust, C#, Go and shell
    scripts in `syntax/`) that reads one line and hands on what the next
    line starts inside; `Highlighter` keeps those. Shell is by extension
    (`sh`, `bash`, `zsh`, `ksh`) or whole name (`.bashrc`, `.zshrc`,
    `.profile`, `.envrc`…), and `sh`, `bash`, `shell`, `zsh` after a fence;
    a file with no extension goes by its `#!` line (`Language::of_file`,
    which the editor and the comparison call with the first line); a
    heredoc's delimiter is carried as its length and a hash.
  - `find.rs` — every place some text is in a buffer, with or without
    regard to capitals and whole words.
  - `wrap.rs` — which rows each line takes when long lines are wrapped,
    or folded away.
  - `diff.rs` — what differs between two texts by line: hunks (Myers,
    hand-written), the marks for the lines of the newer text, and the rows
    of a unified view. Lines are counted as `Buffer` counts them.
  - `fold.rs` — what can be folded away under a line (by how the lines
    are indented), and which lines are folded.
  - `watch.rs` — hears of changes other programs make in the open folders
    (the `notify` crate), on a thread of its own.
  - `file_tree.rs` — the tree of open folders, as a flat list of visible
    rows. The root folders are in the order of their names, capitals
    aside (`root_order`), however and whenever they were added.
  - `file_list.rs` — every file in the open folders, expanded in the tree
    or not, for Go to File and the name search: skips `.git`,
    `node_modules` and folders with a `CACHEDIR.TAG` (Cargo's `target`),
    follows no links to folders, stops at 50,000. Blocking.
  - `fuzzy.rs` — whether what was typed matches a path loosely (letters
    in order), how well, and which characters did.
  - `symbols.rs` (and `symbols/tests.rs`) — where a name is declared,
    implemented and used, by name alone (no language server), from the
    lexers' tokens: `word_at`, `scan` for one text, `search` through the
    files of the same languages; `declarations` is every non-local
    declaration of a name in files of any of those languages, for a name
    with no file to ask in. Blocking.
  - `text_search.rs` — Find in Files: every place some text is in the
    files of the open folders (those `file_list` lists), with or without
    regard to capitals and whole words (`find::Needle`, which `find.rs`
    uses too), the unsaved texts of open files in place of the disk's.
    Lines are counted as `Buffer` counts them. Each place keeps its range
    in the line and a short piece of the line to show. Stops at 10,000
    places, and between two files when told to (`cancelled`). Blocking.
  - `history.rs` — the places left behind, for Back and Forward: a path
    and a position each, following renames.
  - `file_icon.rs` — which icon a name gets (`FileIcon::of`): whole names
    first, then what follows the last dot; kept in the tree's `Row` when
    it is listed.
  - `file_ops.rs` — create, rename, trash, safe write, and write only if
    the file is unchanged on disk. Blocking.
  - `workspace_file.rs` — `.norma-workspace` files (JSON).
  - `settings.rs` — what the user chose for the whole app (the theme,
    the size of the code font, 8 to 32, 13 when unset or out of range,
    and the sizes of the text of the sidebar and of the sessions,
    `explorer_font_size` and `sessions_font_size`, 8 to 20, 13 when
    unset or out of range, so a file from before them reads 13), kept
    in a JSON file between runs.
  - `git.rs` — what git says of a folder: runs the `git` program
    (`status --porcelain=v2`), and stages, unstages, discards, commits,
    pushes and pulls (`pull`: `pull --ff-only --no-rebase`, so never a
    merge commit or a rebase, whatever git is set to; a branch that
    follows none is refused with a plain error, `RepoStatus::can_pull`
    says whether one does; what git says when it can't fast-forward is
    the error); and the text git keeps of a file, staged or committed
    (`file_text`, through `cat-file --batch`), and of the file on disk
    (`working_text`); and, for a run's copies, a snapshot of a work tree
    as it is (`snapshot`: `stash create`, kept nowhere; the commit
    checked out when nothing changed), the files git does not know of
    (`untracked`), a work tree added on no branch with no hook run
    (`add_worktree`, `core.hooksPath` an empty folder) and taken away
    (`remove_worktree`, `prune_worktrees`), what a work tree is now
    (`note_tree`), a patch since then (`patch_since`, written one way
    whatever the user set for diffs) and a patch put in by three ways
    (`apply_patch`). `patch_since`, `changed_since` and `restore_tree`
    take `also`: files from the top of the work tree on that are staged
    with `git add --force` if they are there, ignored or not (`add_all`);
    nothing else that git ignores is looked at. And a task's branch:
    `branch_name_for` (`task-12-fix-save`: the title's ASCII letters and
    digits in lower case, each run of anything else one `-`, none at
    either end, at most 40; `task-12` for a title with none; always a
    name git takes, `every_tasks_branch_is_a_name_git_takes`) and
    `create_branch` (`switch -c` at the commit checked out: no file of
    the work tree is written, so what is changed, staged or new is
    carried along as it is; a name that is there, or that git does not
    take, is refused as git says it; a name starting with `-` is never
    passed). The branch checked out is `RepoStatus::branch` (none on a
    detached head): there is no function of its own for it. Blocking.
  - `pull_requests.rs` — what a task links to: `is_link` (only `http`
    and `https` with a host, nothing blank or a control character in
    it), `title_of` a pasted address (`PR #123` for GitHub's `…/pull/123`
    and Bitbucket's `…/pull-requests/123`, `MR !7` for GitLab's
    `…/merge_requests/7`, else `host · last piece`), and the pull
    requests of a branch as the user's GitHub CLI lists them (`find`:
    `gh pr list --head <branch> --state all --json
    number,title,url,state`, run in the folder with stdin null, given
    `TIME`, 20 s, killed and said so after; what it says on a failure is
    the error; `read` takes its JSON loosely, never a panic,
    `every_start_of_what_gh_says_is_read`; `Found::link_title`, `PR #12
    title`). The program is a parameter (`server_config::Program`, run
    by `server_config::run_program`, which gives back what it wrote), so
    a test stands in for it; `find_program` looks for `gh` on the path
    and where its installers put it, never starting it. Norma calls no
    address itself and reads nothing of `gh`'s sign-in. Blocking.
  - `session.rs` — what was left open in a workspace, kept between runs:
    its terminals (number, name, folder, which is shown, whether the panel
    is, its height), the editor's panes (each with its tabs in order, the
    one shown, and for a tab of a file its path, written whole, its
    selection, the line at the top of its view and its folds; a preview
    as the path of its file) and which pane was active, and the zoom.
    One JSON file per key, in `sessions/` beside the settings; `Store`
    writes them, newest turn wins. What is as it would be anyway is left
    out, so an older file reads as having no tabs; tabs of files no
    longer there are dropped as it is read (`drop_missing`), with the
    panes they leave empty. **`Key` is what anything is kept for**
    (sessions, conversations, tasks), of four kinds: a project
    (`Key::project(&ProjectId)`, `project_id()`), the place with no
    project (`Key::no_project()`, `is_no_project()`), and, as it was
    before there were projects, a workspace file or else a set of folders
    (`Key::of`, the old key that data is adopted from; the app keeps
    nothing new under one). A file is named
    by a hash of its key (`file_name`), **which never changes for a kind
    that is there** (`the_names_of_the_files_kept_so_far_stay_as_they_were`:
    a folders key hashes its folders sorted as paths, not in a project's
    order; a project hashes `project` and its id, no project `none`), and
    says its key in a word of its own (`workspace`, `folders`, `project`,
    `no_project`: `write`, which takes the place of any key written
    there, and `wrote`, by which a key of one kind never reads a file of
    another). `Store::copy_to(from, to)` copies a session as it was
    written to a key that has none, on disk or saved by this run.
    Blocking.
  - `projects.rs` (and `projects/tests.rs`) — the projects: a name and
    a list of folders each (`Project`: `id`, a `ProjectId`, plain text of
    hex digits and `-`; `name`; `folders`, each once, in the order
    `file_tree::root_order` has, so "the first folder" is the first by
    name; `workspace_file`, if it was made of one; `created` and `opened`
    in milliseconds; `adopted`; `key()`, `old_key()`, `first_folder()`).
    What is kept for a project is kept under its id (`Key::project`), so
    attaching or removing a folder moves nothing. `Projects`: `all()`
    the newest opened first, `get`, `add` (the name trimmed; a blank one,
    or one another has, capitals aside, refused in plain words), `rename`,
    `attach`, `detach`, `set_folders`, `set_workspace_file` (a project
    saved as a workspace), `opened`, `set_adopted`, `remove`
    (the entry only: nothing kept for it is deleted), `of_folders` (the
    same set in any order; none for no folders; of several, one made of
    no workspace file first), `of_workspace_file`, `name_for` (the
    folder's last component, `norma`, `norma 2`…, which `add` takes),
    and what opening finds or makes: `for_folders` (the project of
    exactly those folders, else a new one named by `name_for`; none for
    no folders) and `for_workspace_file` (the file's project, else a new
    one named after the file; its folders made those the file lists),
    both noting it opened.
    Kept in `projects.json` beside the settings (`workspace_file` and
    `adopted` only when set); `Store` writes it, newest turn wins, and
    `exists()` says whether anything was ever kept. Whatever the file,
    an answer, not a panic (`every_start_of_a_projects_file_is_read`):
    an entry with no id, or the id of one before it, is passed over, one
    with no name or another's is given its own. `from_recent` makes the
    first projects of what `recent.rs` lists (one for each set of
    folders and each workspace file, in the list's order, a workspace
    file's with no folders: none is read). **`adopt(from, to, sessions,
    chats, issues)` copies what was kept under an old key to a project's,
    and never moves or writes over anything** (`session::Store::copy_to`,
    `chats::Store::copy_to`, `issues::Store::copy_to`; `Adopted` counts
    what was copied), so it can be done again; `Project::adopted` is for
    whoever calls it to set; `to_adopt` is the copy a project still
    needs (not adopted, and an old key), `now_millis` the time projects
    are noted with. `scratch(app_folder)` makes and gives back
    `<app folder>/scratch`, where Claude Code and Codex run in No
    project; what is put there is never cleared. The workspace opens
    them (`src/ui/projects.rs`). Blocking.
  - `recent.rs` — what was opened lately, newest first, at most 10:
    sets of folders (in the order opened) and workspace files, each
    once (the same folders in another order are the same). Kept in
    `recent.json` beside the settings; `Store` writes it, newest turn
    wins. Blocking.
  - `agent/presence.rs` — whether each provider is set up on this
    machine (`Presence`: Unknown, There, Missing; `Presences`): Claude
    Code and Codex by their programs found where Norma looks
    (`claude::find`, `codex::find`), never started; Ollama by its
    server answering for its models (`ollama`, which hands the models
    on). `look` does all three. Blocking.
  - `agent/account.rs` — whether the user is signed in to a provider on
    this machine (`Signed`: Unknown, In with an `Account`, Out;
    `Accounts`), as its own program says: `claude auth status --json`
    (`read_claude`: `loggedIn` whatever the exit code, and of the rest
    only `authMethod`, `email`, `subscriptionType`) and `codex login
    status` (`read_codex`: signed in if it ended well, signed out if it
    says "Not logged in", and only whether by ChatGPT or a key, never
    the key). Run in the temp folder, given 10 s, no conversation
    started; what is not understood is Unknown. Ollama has no account.
    `look` asks both that are installed. Blocking.
  - `agent/usage.rs` — how much of their limits the user has used with
    a provider (`Limit`: a label, `used_percent`, `resets` in words and,
    for Codex, `resets_at`; `Usage`: Unknown, Known, Unavailable with
    why; `Usages`), as its own program says, run in the temp folder,
    given 20 s, nothing spent: Claude Code's `/usage`, sent as a message
    in its streaming JSON, which it answers itself (`read_claude_usage`:
    the lines `Current …: N% used`, their label as written and what
    follows `resets`; none is Unavailable with the first line), and
    Codex's `account/rateLimits/read` of `app-server` after `initialize`
    (`read_codex_limits`: the buckets of `rateLimitsByLimitId`, named
    when there are several, else `rateLimits`; each `primary` and
    `secondary` window named from its minutes by `window_label`, 300
    `5h`, 10080 `week`, 28 to 31 days `month`, else hours or days;
    `accountId` never read). No credentials read, no provider's API
    called. `look_one`, and `look`, both at once. Blocking.
  - `orchestration.rs` — how the orchestrator hands out work (see
    `docs/orchestration/orchestrator-plan.md`; no conversation runs it yet): for each kind of
    work (`Work`: planner, simple, look, medium, hard, integrator) a
    default and a fallback model (`Slot`: none, which every place
    starts with and `Setup::set` keeps as `Start`, or a `Pick` of any
    of the three providers, with how hard it is to
    think: `effort`, one of the levels the model listed, none as its
    provider has it; written as `"effort"` only when set, so an older
    file reads as before; `Pick::same_model` is the model whatever the
    effort, which `route`, `resolve` and the menus' ticks go by, while
    `==` takes the effort too, so a change of effort alone is kept), and how many tasks of each
    provider run at once (1 to 8; 3 for Claude Code and 1 for Ollama
    and for Codex as it starts; Codex's is kept as `at_once.codex`), and how many minutes a model of Ollama's is given for one
    piece of work (`ollama_minutes`, 5 to 240, 20 as it starts or when
    unset; kept in seconds so a test need not wait a minute), and how
    many tokens it is given at once (`ollama_context`, in thousands,
    one of `CONTEXTS`, 8 to 1024, the last shown as 1M; unset is as
    Ollama has it, which is
    how it starts; `ollama_tokens` is what Ollama is told, `num_ctx`),
    and whether a conversation of Claude Code's is given Norma's
    subagents (`claude_agents`, off as it starts, kept only when on),
    and the model of each (`agent_slot`, `resolve_agent`, kept as
    `agent_models`: by `AGENT_KINDS`, simple, look, medium, hard, review, as
    inherited from the chat by default, not given, or pinned to a Claude
    Code model; apart from the places of a run).
    **Every place of a run starts with no model** (`Setup::resolve`
    is the model chosen or none, whatever is offered;
    `a_setup_never_touched_has_no_models`): nothing is worked out from
    what the providers offer, so a run with nothing set has only the
    conversation's own model to plan with and no model for its tasks.
    Claude Code's and Codex's subagents start as inherited from the
    chat; Claude Code's are none without it.
    Kept in `orchestration.json` beside the settings,
    only what was set (a place set to none is not written; a `null`
    from an older file reads as none); `Store` writes it, newest turn wins. Whatever the
    file, an answer, not a panic. Blocking.
    `orchestration/plan.rs` is a plan the planner makes (`Plan`: a
    summary and at most `MOST_TASKS`, 12, `Task`s, each an id, a title,
    what to do in full, the ids it needs done first, a `Kind` — simple,
    look, medium, hard, each a `Work` — and the files it expects to
    touch); what the planner is asked (`prompt`, whose own example is a
    plan that is read); and `read`, which finds the plan in an answer
    loosely (the last fenced block that holds one, the answer as it is,
    then each `{` or `[` from the start), takes the names models give
    the fields (`depends_on`, `difficulty`, `description`…; a kind no
    word names is medium; a missing id is the task's place), and
    refuses with why (`Refusal`: no plan, no tasks, too many, a task
    that says nothing to do, two of one id, a need not in the plan, a
    task that needs itself, a ring of tasks that need each other, named
    from its task written first). `order` is the tasks one after
    another, each after what it needs; `shared_files` the files named by
    tasks that may run at once. Every start of an answer is read
    (`every_start_of_an_answer_is_read`), never a panic.
    `orchestration/room.rs` is where a run's tasks work: `Room::open`
    takes the folder as it is (in no repository, or one with no commit,
    a run is refused), `copy` makes a task's copy (a work tree of the
    snapshot in `runs/<run>/norma-<run>-<task>` beside the settings, the
    untracked files copied in but those that may hold secrets, the
    patches it needs put in, then its tree noted), `Copy::folder` is the
    copy of the user's folder (as far down as it is in its repository),
    `Copy::patch(named)` the task's own work since (what git does not
    ignore, and the files of `named`, the task's own `files`, even where
    git ignores them), `Copy::named` those files as git is given them:
    only paths written from the user's folder on with no `..`, put under
    the copy's place in its repository, and only a file or a link that
    is there, never a folder (or all of `target/` would go); and `clear`, and
    `clear_away` for what a run that never ended left (each run's folder
    names its repository), take the copies out of git and off the
    disk. Blocking.
    `orchestration/integrate.rs` is a run's work put together and then
    applied: `put_together` puts the patches of the tasks that were done,
    in the order they ended, into one more copy (`whole`), each that does
    not go in taken out again (`git::restore_tree`, which takes away the
    files made since too) and named (`Changes::left_out`; `Together`
    is the whole, its `Changes` and the places of those left out); the
    `Changes` are each file the whole differs
    in from the folder as the run began (`git::changed_since`), with its
    bytes before (`git::blob`) and after (`FileChange`), and the titles
    of the tasks the integrator put in after all (`settled`).
    `put_together` and `changes_of` take `named`, the files the tasks
    name, which are carried even where git ignores them. `apply` takes
    each file as it is now (or as it is typed, for an open file with
    unsaved changes) and gives back what came of it (`Applied`): one as
    it was gets the run's text, one changed meanwhile is merged by three
    ways (`git::merge_file`; changes on lines next to each other
    collide) or left, and said why; a file the run deleted goes to the
    Trash only if it is as it was; one already as the run had it is let
    be. Blocking.
    `orchestration/route.rs` is the one place that says which models a
    piece of work is asked on (`route` → `Route`: `tries`, at most two,
    each once, and `passed`): the task's own choice or the default of
    its kind, then the fallback of its kind; a model whose provider is
    not there or no longer offers it is passed over at once, one whose
    provider's models are not known yet is kept; a choice that can't be
    asked (the conversation's planner of Claude Code's where Claude Code
    is missing) is passed over for the default of its kind.
    `orchestration/schedule.rs` is which tasks may start (`Schedule`, a table of
    `State`s, no threads, no clock): `start_ready` marks running those
    whose needs are done, in the plan's order, while fewer of their
    provider run than `at_once` (at least one); `finished` takes an
    `Outcome` of a running task only (`next_model` is the model such a
    task would go to if it failed now; an end heard twice is passed
    over): a failure moves it to the next model of its route once, a
    refusal or a stop never; one that fails with none left fails, and
    what needs it, however far down, is skipped (`Skipped(need)`); one
    no model can be asked for fails when its turn comes. `stop` gives
    back the tasks running, to be stopped, and starts nothing more; a
    failure after it is not tried again.
    `orchestration/run.rs` (and `run/tests.rs`) is a run:
    `Provider::Orchestrator`'s side of a `Session` (`Backend::Run`),
    started with `Options::run` (`Settings`: the setup, the models of
    each provider as `Known`, owned, and where the copies go). What is
    said to it is planned: a planner worker (the route of `Work::Planner`,
    the conversation's model first) in the open folder, told
    `plan::prompt`; its last words are read as a plan, the fallback
    asked if they are none, and the plan said (`Said`, then
    `Event::Planned(Proposal)`: the plan and each task's `Route`) before
    the turn ends. A plan no model can make ends the turn at once,
    saying to choose one for the conversation or for Planner in
    ORCHESTRATION. `Session::run(chosen)` begins a turn of its own
    (`Started`), takes the folder (`Room::open`; a plan not run for want
    of a repository waits), and hands out tasks (`Schedule`), each to a
    worker in a copy made with the patches of all it needs, told the
    task, which model planned and which it is given to (`By`), and
    what the tasks it needs said, each with the model that did it
    (`Report`), every model with its provider (`named`); a task that only looks
    keeps no patch, any other that changed nothing failed. **A look
    is what it wrote under a line that says only `REPORT`** (the last
    such line, whatever its capitals or the Markdown around it,
    `report_of`): it is told to write one, only what is under it is
    told to the tasks that need it, and one with no such line, or
    nothing under it, has failed ("It did not say what it found…")
    and goes to its next model as after any failure; a model that
    lost its task ends well, asking what it can do. **A worker on a
    model of Ollama's is refused what no longer fits in what the
    model takes at once** (`worker_options`: `Options::whole`, and
    `Options::context` from the setup), which fails its work, so it
    goes to the next model; a conversation is sent as it always was.
    **A worker thinks as hard as its place's `Pick::effort` says**
    (`worker_options`: `Options::effort`, Claude Code's `--effort` and
    Codex's `effort` with each `turn/start`; never Ollama's); the
    conversation's planner, named by its id alone, takes the effort of
    the Planner's default where it is that model (`route`).
    When nothing
    is left to start, what each task came to is said and the work is put
    together (`put_together`). A task's patch carries the files its plan
    names (`Task::files`) even where git ignores them; the patches put
    together, the changes and what is undone carry `named_files`, the
    files named by the tasks whose work was kept, each once. Nothing
    else that git ignores is ever carried. What would not go in is given to the
    integrator (the route of `Work::Integrator`, agent `planN-integrator`)
    in the whole copy: told the plan, each task left out with what it
    was to do, what it said and its patch (cut at 40,000 bytes), to bring
    them in by hand and run the project's checks (`told_integrator`).
    One that fails or changes nothing has what it did undone
    (`restore_tree` to the tree noted before it) and its fallback asked,
    else what collided stays left out; a refusal (a question denied) and
    Stop undo it too, with no fallback.
    **A run reviews only when the chat's Review switch is on at Run**
    (`Session::run(chosen, review)`, kept as `Working::review`, decided
    at Run for that run alone; `offer` looks at it first): the patch put
    together is then read by a reviewer (the route of `Work::Review`,
    agent `planN-review`) told `review::INSTRUCTIONS` and
    `review::TABLE_INSTRUCTIONS`, and exactly one block
    `planN-review-findings` is said before `Event::Changed`, whatever
    way the review ended: the reviewer's own table (`review::TABLE_HEADER`:
    `# | Severity | Location | Finding | Impact`), or a one-row status
    table (`review::status_table`: nothing changed, no Review model, an
    unreadable diff, a failed or denied reviewer, Stop), or, where the
    reviewer's words have no table, a row saying it did not answer in
    that format followed by its words. `review::findings` counts the
    rows of the last table whose severity is not none (`—`, `-`,
    empty), a reply with no table counts one, a status table none;
    that count is `Changes::findings`. **With the switch off no reviewer
    is hired, no `planN-review-findings` block is said, and
    `Changes::findings` is 0**: `Event::Changed` is said at once. The
    Spent table is said either way (`end_turn`), with the reviewer's row
    when it ran.
    Then the changes are said as `Event::Changed` and the turn ends; the copies are kept until another plan, `discard` or the
    session's end. **A worker on a model of Ollama's that takes longer
    than the setup gives it has failed** (`time_out`, "It took more
    than 20 minutes…"): the run's thread wakes when the first is due
    (`deadline`, `recv_timeout`), and its work goes to the next model
    as after any failure; the time counts from when it was hired or
    the user last answered it (`Role::clock`), never while it waits
    for an answer; Claude Code's are given all the time they take. One
    worker is stopped alone (`Session::stop_agent`, by its agent's id:
    a task ends `Stopped`, what needs it is skipped and the rest goes
    on; the planner's or the integrator's is Stop) or has its work
    given to the next model of its route (`Session::give_to_next`: as
    a failure, "The user took it from this model.", nothing with none
    left). Each time a worker is hired the model its work would go to
    next is said (`Event::AgentNext`, kept as `Agent::next`). Each worker's latest `Spent` is kept (`Role::spent`,
    then `Spending` once its end is taken), never passed on as it is.
    Before every turn ends (`end_turn`, and `finish`) what was spent
    since the plan was asked for is said (`spent_words`, a block
    `spent-N`): `**Spent**` over a Markdown table (`spent_table`), a row
    for each model of each worker: its agent's id with the task's title,
    the model, the tokens as `1.2k (in 1.0k, out 200)` with `cache …`
    if any were read or written, and its time on its first row (`—`
    for one that said nothing spent), and for a model of Ollama's, after
    its time, where it went (`where_time_went`: `load 12s · prompt 1.2M
    in 8m 03s (2.5k/s) · write 10k in 3m 10s (52/s)`, a part that is
    zero left out, a time under a second in milliseconds, `950ms`; the export copies the table as it is); the planner first, then the tasks
    in the plan's order with every try, then the integrator. Under it
    `**By model:** … — **all** … in <time>`, the time since the turn
    began. Nothing is said if no worker was hired. A worker's words are kept by block, in order,
    and read together (`Role::words`). Each worker is an agent
    (`planN-planner`,
    `planN-taskM`), its words wrapped in `Event::Subagent`. On a thread
    of its own, told through one channel (`Command`, and `Woke(n)` from
    the workers).
  - `terminal.rs` and `terminal/` — a shell and the screen it draws on
    (the `alacritty_terminal` crate: pty, ConPTY, the grid), with a thread
    of its own per terminal; keys as the bytes a terminal sends; `folder()`
    says where the shell is now (macOS only).
  - `agent.rs` and `agent/` — a conversation with a model, whoever runs
    it: a `Session` on threads of its own that only says there is news,
    and the `Event`s every provider is heard as (said, tool used and
    answered, asked, turn ended, models offered; and what an agent the
    model started was told, said and did, wrapped, `Event::Subagent`,
    by the use of the tool that started it, with `Event::Told` for
    what it was told, so it is never taken for the model's own), and
    how long a turn
    took as it is shown (`took`: `12s`, `1m 05s`, `1h 02m`).
    **What a conversation may reach is its own folder
    (`Options::folder`) and the other folders of its project
    (`Options::also`), those that are there now (`agent::existing`:
    each once, without the folder itself), and never a folder outside
    the project**: `also` is empty as `Options::new` makes it, and
    stays so for a run's workers, `once_options` and the servers'
    sheet; the panel gives each conversation the project's folders
    (`assistant/folder.rs`); each provider is given it its own way
    (below), and `Session::set_also` tells a session of Ollama's, which
    is not started again, what they are now.
    `transcript` is what was said as `with_earlier` writes it (`**User:**`
    / `**Assistant:**` over each turn, the newest up to `EARLIER_MOST`).
    `agent/once.rs` is a question asked of a model once, apart from any
    conversation (`ask_once`, blocking, for a thread of its own): a
    `Session` of its own is told the prompt, every question it asks is
    refused, its blocks are joined with blank lines once the turn ends
    well, and a failed turn, an end before it, nothing said, the deadline
    (`It took too long.`) or a cancel flag (looked at every 100 ms) is an
    error; the session is dropped before it returns. `once_options` is
    what one is started with: Claude Code in the temp folder with
    `tools` empty (`--tools "" --strict-mcp-config`) and `no_session`
    (`--no-session-persistence`, as `usage.rs` asks `/usage`), no
    `resume`, no agents; Codex in the temp folder, `read_only`; Ollama
    with no folder (so no tools and no system message), no history; the
    orchestrator's conversation as Claude Code. `ONCE_TIME` is 3 minutes.
    `Event::Spent(Spent)` is what the session has spent so far, its
    totals, not what one turn cost: sent before each `Event::TurnEnded`
    (Ollama's also after each answer of a turn, so a worker cut off
    mid-turn still has what its finished answers spent),
    so whoever hears it keeps the latest and never adds them up. `Spent`
    is a `Use` for each model (input, output, cache read, cache written,
    `total()`), kept in the order of the models' names, and `millis`.
    `agent/agents.rs` is the agents a model started in one
    conversation, as a tree (`Agents`: heard from the same events, each
    waiting, running, done, failed or stopped, with its model, the
    tokens of its last call and its time), and `agent::tokens` is a
    count of tokens as it is shown (`12.3k`).
    `agent/claude.rs` is
    the user's own Claude Code: the `claude` program, talked to in its
    streaming JSON, a message a line each way; a subagent's lines
    (`parent_tool_use_id`) come whole and are passed on wrapped in
    `Event::Subagent`, its words as blocks `sub-N`; what it spent is
    each `result`'s `modelUsage` added up (or its `usage`, named by the
    session's model, when there is no `modelUsage`), and its
    `duration_ms`: right only if those are of the one turn, which was
    not checked against the real Claude Code. Each folder of
    `Options::also` that is there is passed as `--add-dir <folder>`
    (the flag as `claude --help` of 2.1.353 names it), a flag each,
    before `--agents`, which stays after every other flag
    (`the_projects_other_folders_are_directories_more`).
    `agent/codex.rs` (and
    `agent/codex/tests.rs`) is the user's own Codex: `codex app-server`
    (found on the path, then where installers put it, then inside
    `/Applications/Codex.app` on macOS), talked to in JSON-RPC, a
    message a line each way. All of the talk is `Talk`, data that writes
    nothing itself (`Do`: a line to write, an event to say, the end), so
    it is tried without a program: `initialize`, then `model/list`
    (page after page; what Codex hides is left out) and `thread/start`
    in the folder, or `thread/resume` by the thread's id, which is
    `Event::Started`'s conversation; a thread it no longer has ends the
    session with why (`Event::Ended`), and the panel goes on in a new
    one as it does for Claude Code. Each message is a `turn/start`
    (with the model and effort chosen, and pictures as data URLs), sent
    once the thread is there and the last turn ended; Stop is
    `turn/interrupt`, sent once the turn's id is known. The words come
    in pieces and whole (`item/agentMessage/delta`, `item/completed`,
    a block `codex-<item>`); a command is shown as Bash, a change of
    files as Edit with its diff, kept by item for the leave it asks,
    which does not say it. Neither the approval policy nor the sandbox
    is ever set: they are the user's (with nothing set, `on-request`
    and a sandbox that only reads). `item/commandExecution/
    requestApproval` and `item/fileChange/requestApproval` are
    `Event::Asked`, answered `accept` or `decline` by the id Codex
    gave, never for the session; `serverRequest/resolved` withdraws
    one; every other request of Codex's is refused with an error. What
    is said of another thread (an agent's) is passed over. What it
    spent is `thread/tokenUsage/updated`'s totals, by what is new since
    the last, given to the model the turn ran on, said before each
    turn's end (`inputTokens` taken to hold `cachedInputTokens`, not
    checked). **The project's other folders are only told to Codex**:
    `thread/start` and `thread/resume` take one folder (`cwd`) and no
    others (the schema of codex-cli 0.179.0; more folders to write in
    are part of the sandbox's policy, which Norma never sets, and
    nothing is passed through `config`), so the text of each
    `turn/start` ends with a sentence naming those of `Options::also`
    that are there then, by their paths in full (`codex::folders_hint`,
    put after the message by `claude_agents::with_hint`, so not after a
    command or an empty message; it never says "tool", which the UI
    test's stand-in takes for a command). The model adds it, so the
    panel adds nothing for it. Its MCP servers are asked of a session
    started with
    `Options::servers`: an ephemeral `thread/start` in the folder (no
    models, no turn), then `mcpServerStatus/list` in it (`detail:
    toolsAndAuthOnly`, by pages), read for the name, `pluginId`,
    `runtimeStatus`/`authStatus` and how many tools, never `httpUrl`,
    `httpOrigin`, `serverInfo` or what `toolsError` says; Reconnect is
    `config/mcpServer/reload` (all of them, whichever is named); Sign
    in is `mcpServer/oauth/login` (`SignIn::hears`), done once
    `mcpServer/oauthLogin/completed` says so and the servers are
    reloaded; Connect and Disconnect are refused.
    `offered` asks for the models alone, of one started in
    the temp folder and ended at once. `agent/ollama.rs` is the
    models Ollama keeps on this machine, asked over HTTP by
    `agent/http.rs` (one request a connection, no TLS); what it spent is
    `prompt_eval_count` and `eval_count` of each answer's last chunk
    added up, and `total_duration`, `load_duration`,
    `prompt_eval_duration` and `eval_duration` (`Use::load_ms`,
    `prompt_ms`, `write_ms`, zero for the other providers), said when a
    turn fails or is stopped too. With `Options::whole` it is sent `truncate` and
    `shift` off, and with `Options::context` `options.num_ctx`: Ollama
    then refuses with a 400 what is more than the model takes at once
    ("What it was given no longer fits…", `does_not_fit`), where left
    to itself it leaves out the oldest of what was said, the task
    first, and answers what is left. Only a run's workers say so, and a
    worker is also sent `keep_alive` 30m, so its model stays loaded.
    The system message names the folder the user works in and, after
    what the model can do there, each other folder of the project by
    its path in full (`system`; with none it is as it always was),
    those of `Options::also` that are there at each request
    (`Chat::set_also` replaces them; a session with `writes` keeps
    none).
    `agent/files.rs` is the tools such a model is given to look at the
    open folder with (list a folder, read a file, look for text), which
    change nothing and reach nothing outside it; **in a project of
    several folders they look in all of them** (`prepare_in(folder,
    also, …)`: the conversation's folder first, then those of `also`
    that are there): a path is from the conversation's folder on, or
    in full, and is taken if, once its links are followed, it is
    inside any of them, else refused unasked ("… is outside the
    project's folders."; with no other folder, "… is outside the open
    folder." as before), so a link out of a folder is refused and one
    into another folder of the project is taken as where it leads;
    `list_folder` with no path lists the conversation's folder and a
    search with none looks through it alone; a search of another
    folder names its files in full; what may hold secrets is told from
    the folder a path ends up in on (what that folder is called says
    nothing) and asked about each time in every one; the leave for a
    look (`Asks::Folder`) is kept for the folder it ends up in
    (`Call::root`), so each tool is asked about once more in each
    folder; with `writes` there is only the one folder; a file is read from
    a line on (`from_line`, from 1; the start without), at most
    100,000 bytes for a conversation and 32,000 for a run's worker (a
    single line longer than that is still given whole up to 100,000)
    (`Options::most_read`), and whole lines of it, and what is cut ends by
    saying which lines those were and which to read on from; only so
    many lines with `lines`, and a search shows up to 5 lines around
    each line found with `context` (`name-12- …` beside `name:13: …`,
    fewer found then), so a place is looked at without reading its
    file; and, only with
    `Options::writes` (a task of a run, in a copy of the folder; never
    a conversation), three that change files: `edit_file` (one text
    that is there exactly once put in place of another, the rest byte
    for byte; in a file of `\r\n` a text given with `\n` is taken as
    written there), `write_file` (a file that is there, whole, through
    `file_ops::write_file`) and `create_file` (a new file and its
    folders; never one that is there, `create_new`). Blocking.
    `agent/servers.rs` is the MCP servers a provider runs (`Server`: a
    name, where it is set up, how it is doing, how many tools; never how
    it is reached), whether it can be turned off and on here
    (`toggles`: Claude Code's; Codex's only reached again and signed in
    to), listed under their headings (Codex's under Configured, a
    plugin's under Plugins) and filtered (`groups`),
    and what can be done to each (`Change`: Enable and Disable, which
    the buttons call Connect and Disconnect, Reconnect, SignIn; and
    `SignIn`, the page a provider names to sign in on).
    `agent/server_config.rs` adds and removes servers through the
    provider's own program, never by writing its files: `claude mcp
    add/remove` (scopes local, project, user, `Scope`; run in the folder,
    since local and project belong to it and project writes `.mcp.json`
    there) and `codex mcp add/remove` (its global config, no scopes). A
    `NewServer` (name, `Transport`: stdio, HTTP, SSE for Claude Code
    only, Scope) is `check`ed first, in plain words (a name of letters,
    digits, `-` and `_`, not starting with `-`; the command or address
    given; Codex has no scopes or SSE), then `add`ed or `remove`d with
    stdin null and 20 s given (a program that is not done is killed and
    that is said). `removable` says which servers can be removed: what
    the user set up, not a plugin's, claude.ai's connectors or what is
    managed. **The values of environment variables and headers are
    never kept, logged or drawn back**: they live as long as the call
    and every one is replaced by `•••` (`redact`) in what the program
    says on a failure. Both take the program as `claude::offered`
    does, so a test stands in for it. Blocking.
  - `claude_agents.rs` — Claude Code's own subagents: those defined in
    files (`list`: `.claude/agents/*.md` of a folder, then the user's
    folder of them, each by name, read from the head between two lines
    of `---` by `read`, whose every start is read, never a panic; a file
    with no head, not `.md` or over 256 KB is left out), a new one made
    from a template (`new_file`: `new-agent.md`, `new-agent-2.md`…,
    `create_new`, never over a file); and Norma's (`norma_agents`: one
    for each kind of task of a plan, `norma-simple`, `-look`, `-medium`,
    `-hard`, `-review`, on the model the setup has for its subagent, never the
    places of a run), as Claude Code is given them (`agents_json`, for
    `--agents`, with `effort` only if it is one of
    `CLAUDE_AGENT_EFFORTS`, `low` to `max`: the real 2.1.348 refuses the
    whole of `--agents` for any other). Only read tools are available to `norma-look` and
    `norma-review`. The chat registers the reviewer even without a
    configured role so Review can be switched on mid-conversation.
    It inherits the chat model in that case. Claude Code adds those to the files' (read from the
    real 2.1.348's answer to `initialize`). Blocking.
  - `chats.rs` — the conversations with the assistant, kept for each
    key (`session::Key`: a project, No project, or, from before there
    were projects, a workspace or a set of folders) as `session.rs`
    keeps the terminals:
    `chats/<hash of the key>/<id>.json` beside the settings, a file each,
    naming the key it was kept for. `Chat::folder` (the folder of its
    project the conversation works in, written as text whatever its name
    is made of) and `Chat::task` (the id of the issue it was started
    from, which `Summary::task` says too) are written only when set, so
    an older file reads as before; the app sets the folder (once its
    provider starts, or one is chosen: `assistant/folder.rs`) and the
    task (a chat started from one, until it is unlinked:
    `assistant/task_link.rs`). `Store`
    writes them, newest turn wins; `copy_to(from, to)` writes again for
    `to` each conversation of `from` that `to` has none with the id of
    (every one, not only the 200 listed; one that can't be read, or that
    `to` deleted in this run, is passed over); times are in milliseconds.
    Blocking.
  - `issues.rs` (and `issues/`) — the tasks of the tracker, called
    issues in the code (`Task` is the plan's), kept for each key (a
    project, No project, or from before there were projects a workspace
    or set of folders) as the conversations are: `issues/<hash of the
    key>/<id>.json` beside the settings, a file each, naming the key it
    was kept for (`Issue`: id, a number shown as `#12`, title, a
    `summary` (a short overview, shown by default) and a `description`
    (the full text), both Markdown, `Status`: open, in progress, done,
    closed, labels, the ids it needs done first, times in milliseconds;
    and, written only when set, so an older file reads as before:
    `parent`, the task it is a subtask of, one level only
    (`new_subtask`, `set_parent`, `can_parent`, `subtasks_of`,
    `top_level`, `with_subtasks` for a delete that takes them along,
    `Progress`: how its subtasks stand, `label` `2/5 done`, `words`
    `1 in progress · 2 done · 1 closed · 1 not started`), `epic`, `branch`
    (the branch its work is on, by name, `set_branch`; forgetting it
    deletes nothing) and `links` (`Link`: an address and a title, a pull
    request's `PR #12 Fix save · merged`; `add_link`, which refuses what
    `pull_requests::is_link` refuses and an address it has, and
    `remove_link`); `set_status`, `rename`, `summarize`,
    `describe`, `move_to`, each changing `updated`; `touch` moves
    `updated` alone, for a change of its discussion). `next_number` is
    one more than the highest; `sorted` puts those not over first, then
    the newest. `issues/epics.rs` is the epics (`Epic`: a name,
    archived or not), kept in `epics/` beside the tasks' files, sorted
    by name or date (`EpicSort`, `sort_epics`), and the tasks laid out
    under them (`grouped`: a `Group` per epic, then those in none).
    `issues/context.rs` is what a chat started from a task is told of it
    (`Brief`: number, title, summary, description, `Brief::of`;
    `label`, `#12 title`; `block`: a line of its own, `HEAD`, then
    `Task #12: title`, then Summary and Description where not blank,
    cut between two characters at `MOST_SUMMARY`, 2,000 bytes, and
    `MOST_DESCRIPTION`, 4,000, saying so; never `tool` or `slow`),
    `with_task` (the message, a blank line, the block) and
    `carries_task` (whether a message as kept carried one).
    `issues/draft.rs` is a task drafted by a model from a conversation
    (`Draft`: title, summary, description, at most `MOST_SUBTASKS`, 8,
    subtasks of one line): what the model is asked (`prompt(source,
    existing)`: one task of what is relevant to the work, as one JSON
    object, after `MARKER`, "Reply with one JSON object"; with
    `existing`, only what the text adds to that task; never the words
    `tool` or `slow`, which the UI test's stand-ins react to), and
    `read`, loose as `plan::read` (whose `fences`, `text_of`, `cut` it
    shares): the last fenced block holding an object with a title, the
    answer as it is, then each `{` from the start, where a title alone
    is not enough (a subtask of a cut answer); the names models give the
    fields (`name`, `details`, `body`, `steps`, `checklist`…, subtasks as
    texts or objects with a title), the title its first line cut to 80
    characters; refused with why. `into_issue` and `as_entry_text` (the
    title in bold, summary, description, `Subtasks:` as a list).
    `every_start_of_a_draft_is_read`.
    `issues/thread.rs` is a task's discussion (`Thread` of `Entry`s:
    a note, a finding or a review, its author, `you` or a model's label,
    Markdown, when, the chat it came from; `is_own_note`, the user's
    note, which alone is edited), kept in `threads/<issue id>.json`.
    **A discussion that can't be read whole is never read as empty**
    (`load_thread` is `io::Result`: no file is an empty one; a file that
    is not JSON, has no `entries`, an entry with no id, or was kept for
    another key is `InvalidData`), so nothing writes over it; an entry
    of a kind this build does not know reads as a note keeping its word
    (`kind_word`, `kind_label`) and is written back with it. `Store`
    writes them, newest turn wins; a task deleted stays deleted, and its
    discussion with it (`delete` takes the task's file first, then the
    discussion's, both guarded for good; only the task's failure is
    one), while `delete_thread` (an emptied discussion) and `delete_epic`
    take the caller's `turn`, so a later save of a newer turn is written
    and an older one that arrives late is dropped. `copy_to` keeps for a
    new key the tasks, epics and discussions the old one had and it has
    not (one that can't be read is passed over, not copied as empty);
    `carries` says whether a change of key copies at all (to a
    workspace file, or to folders that hold every folder of the old;
    never when a folder is removed; from a workspace file or folders to
    a project, never from a project or No project to another key, nor
    to No project); the workspace no longer changes the key without
    leaving, so the sidebar's copy on a change of key is never taken
    now. Blocking.
  - `chat_export.rs` and `chat_export/` — a conversation written out:
    as Markdown (`markdown`: a rule and `## You` / `## Assistant` over
    each turn, the answers as they were written, a block of code an
    answer stopped in closed) and as a PDF (`pdf`), the answers read by
    `markdown.rs` and laid out on A4 pages (`layout.rs`) in the system's
    own fonts (`fonts.rs`: Arial and Menlo on macOS, read at each export,
    only the glyphs used put into the file), written by hand (`file.rs`).
    Blocking. Whatever the text, an answer, not a panic.
  - `chat_search.rs` — what was said to the assistant searched: what was
    asked and answered (not tools or notes), a line at a time, capitals
    aside (`find::Needle`), each place with its part and a piece of its
    line (`hits_in`, at most 50 a conversation, 500 in all), and every
    conversation kept for a workspace but those open (`search`,
    blocking: each read whole at each question). Whatever the text, an
    answer, not a panic.
  - `code_link.rs` — what a place in the code named in an answer of the
    assistant is: a path (with `:line`, `:line:column` or `#Lline`) or a
    name (`name()`, `Type::name`), told from the text alone (`of_code`
    for code, `of_address` for a link's address); and, blocking, the
    file or the folder it means in the open folders (`find_file`,
    `find_folder`), where in its text a
    line and column are (`position_in`) and where a name is declared
    (`find_name`, through `symbols::declarations`).
  - `slash.rs` — a command typed to the assistant (`/usage`): whether
    one is being typed at the start of the message (`typed`: the caret
    in the name after the slash), which of a provider's commands it
    could be, best first (`matching`: the name or an alias named so,
    then those it starts, then a part of a name, then letters in
    order), and the message with the one chosen put in (`complete`);
    and Codex's, which are Norma's own (`codex`: `/mcp`, `/new`,
    `/status`, carried out by the panel, since Codex runs none it is
    sent), found whole in a message by `command_in`.
  - `mention.rs` — files given to the assistant: a name typed after an
    `@` that starts a word (`typed`, the caret after the `@`), the files
    of the open folder it could be, best first (`matching`, at most 50),
    the message with `@path ` put in (`complete`); with several folders
    listed (`file_list::list`, whose labels then start with the
    folder's name, `app/src/main.rs`) a file is found by its label and
    written by its path (`written`, `complete_file`): from the
    conversation's folder on when it is in it, else in full, never the
    label; and a file, folder or
    lines attached (`Attachment`: its path, its label from the folder,
    lines from 1 and the name they were taken for), told after what was
    typed (`with_attached`). Names only: nothing is read here.
  - `markdown.rs` — Markdown as an answer is written in it, read into
    blocks, each with its text and where in it the text is styled; for
    a preview, each block of the top with the line it starts at
    (`parse_with_lines`).
  - `mermaid.rs` — a Mermaid diagram (a block of code in the language
    `mermaid`) drawn as SVG in the dark or the light colours, with its
    size, by the `mermaid-rs-renderer` crate (its lenient reading, not
    its strict one, which refuses what Mermaid draws); or what is wrong
    with it. Blocking.
  - `svg.rs` — an SVG file, for its preview: how big it is at its own
    size, read by the `usvg` crate (the one GPUI draws SVG with), and
    the scale that keeps its picture to `MOST_PIXELS` (8 million, as a
    diagram's); or what is wrong with it. Reads no file it names.
    Blocking. Whatever the text, an answer, not a panic.
  - `openapi.rs` (and `openapi/tests.rs`) — an OpenAPI or Swagger
    document, JSON or YAML (the `serde_yaml_ng` crate), read for showing:
    its title and servers, its operations by tag with their parameters,
    body and responses, and its schemas. Keys stay in the order written;
    a `$ref` is followed for a parameter, body or response, and a schema
    is named, never expanded. `Lines` is where its keys are written (the
    line of `paths`/`/pets`/`get`, at most three keys deep), read again
    from the text loosely (JSON by brackets and quotes, YAML by indent,
    passing over block scalars). Whatever the text, an answer, not a
    panic.
  - `follow.rs` — which part of a document made from a text shows a line
    of it, and how far into it (`part_at`), from the line each part
    starts at, in any order: for a preview that follows its text.
  - `text_area.rs` — the text of an input of several lines, the caret,
    the selection, undo: the message typed to the assistant and the
    description of an issue being edited (`with_text`: one given, with
    nothing to undo).
  - `text_field.rs` — the text of an input of one line, its caret and
    what is selected in it (an anchor beside the caret; a word as
    `Buffer::word_at` has it): typing, Backspace and Delete replace the
    selection. The fields that never select (a name, the palette, a
    commit's message) use it as before.
  - `paths.rs` — small helpers.
- `src/ui/` — the window.
  - `workspace.rs` — root view: the workspace file, pickers, the title,
    watching the disk, quitting. `menu_bar.rs` is its in-window menu bar.
  - `projects.rs` — the projects as the workspace opens them
    (`ProjectList`: the `Projects`, where they are kept, the scratch
    folder, what waits for them to be read): `use_projects`,
    `current_project` (`None` is No project), `switch_project`,
    `enter_place` (what every opening goes through),
    `folders_are_the_projects` (the folders open are the
    project's), `tell_place` (the assistant's folder and the key given to
    the assistant and the tasks), `when_projects_known`.
  - `switcher.rs` — the switcher of projects, the head of the list of
    sessions (`render_switcher`, handed to
    `AssistantPanel::render_sessions` in place of its old SESSIONS
    heading, `PANEL_HEADER_HEIGHT` tall): the project's name, or No
    project, and a chevron; a click opens its menu
    (`render_project_menu`, `deferred`, in `menu_open`, so the
    workspace's cover closes it; `project_menu_items`): the projects,
    the newest opened first, No project, the one open ticked (chosen
    again it does nothing), a line, New project… and Open folder…
    (`OpenFolder`). Under the head, only while a project is open, one
    row `layout::PROJECT_CHIPS_HEIGHT` (30) tall that never wraps: a
    chip for each of the project's folders (its name, the path in full
    as a tooltip, × `detach_folder`: `Projects::detach` first, saved,
    then the root taken out of the tree as Remove Folder does; nothing
    on disk touched) and + (`prompt_to_add_folders`, Add Folder…'s
    picker). Everything is read from the workspace's project as it is
    drawn. New project… (the menu, or the start screen's New Project…)
    opens a form over the window on a cover of its own
    (`render_new_project`, `NewProject`), in the key context
    `NewProjectForm` with raw keys (Enter creates, Escape and the cover
    put it away; Paste goes into the name, the rest that edits is
    swallowed): a name, the folders to attach (Add folder…,
    `Picker::ProjectFolders` through the thin wrapper
    `ask_new_project_folders`; the test calls `add_new_project_folders`;
    none is allowed), Cancel and Create (`create_project`:
    `Projects::add` with the folders, saved, then `switch_project`). The
    name is `Projects::name_for` the first folder until one is typed; a
    blank or taken one, or projects not read yet, is refused under it in
    plain words. **Leaving while a chat works asks first, in place**
    (`confirm_leave(Leave, …)`, the one door of `switch_project`, the
    project of folders opened, and a workspace file opened): with
    `AssistantPanel::working_chats` 0 it opens at once; else a row where
    the click was (under the head when there was none), "Switch
    project? Chats are working and will be stopped. Keep working ·
    Switch" ("A chat is working" for one), in the style of
    `assistant/closing.rs` (`render_leaving`, deferred, priority 2);
    what was to be opened waits in it (`Leave`: a project, folders, a
    workspace file) and Switch opens it (`confirm_switch`), Keep working
    drops it (`keep_working`). The start screen's cards
    (`render_project_cards`, `start_cards`) are here too. Where each
    part was painted is noted (`project_spot`: `switcher`,
    `menu-project-N`, `menu-none`, `menu-new`, `menu-open`, `chip-N`,
    `chip-remove-N`, `chip-add`, `card-N`, `start-new`, `leave-keep`,
    `leave-switch`, `form-…`, and `list-chats`, `list-tasks` of the
    switch under it, `tasks_pane.rs`), which `tests/ui/switching.rs`
    clicks; `sessions_head_height` is how much the sessions (or the
    tasks) are under the menu bar's line: the switcher, the chips while
    a project is open, and the switch `Chats | Tasks`.
  - `recent.rs` — what was opened lately, for the workspace: reading and
    keeping the list (`use_recent`, `remember_opened`), opening an entry
    again (`open_recent`), and, with nothing open, the start screen drawn
    where the text would be (`render_recent`): Start (Open Folder…, New
    Project…, Open Workspace…) and Projects, a card for each (its name
    and its folders' names; a click opens it), or "No projects yet.".
    What was opened lately is in File → Open Recent only.
  - `tasks_pane.rs` — the switch `Chats | Tasks` of the left panel
    (`render_list_switch`, `layout::LIST_SWITCH_HEIGHT`, 32, under the
    switcher and the chips, so `sessions_head_height` counts it; its two
    segments noted where painted, `list-chats` and `list-tasks`,
    `project_spot`): which list is under it (`LeftList`,
    `Workspace::left_list`, `show_left_list`; the workspace's, not
    remembered, Chats as a window opens). Chats is the list of sessions
    as it was; Tasks is the tree of tasks (`render_tasks`: the
    sidebar's `render_issues` and its menu of a task, an epic or the
    order, drawn with the sidebar's listeners as the sessions are drawn
    with the panel's), handed to `render_sessions` as its `body`, in
    place of the sessions; what is at the bottom (Agents, Setup) stays
    under either. The Tasks segment counts the tasks not over, not
    subtasks, those of archived epics too (`tasks_count`), in a badge;
    the workspace asks for the tasks (`list_issues`) as it is drawn,
    whichever list is shown and with the panel hidden, since the count
    and what the assistant offers need them. Chats, and hiding the
    sessions, put away a menu of the tasks and the field of a title
    (`Sidebar::close_tasks_menu`); hiding the sidebar at the right
    does not (`close_tree_menu`). `tasks_top` is where the tasks begin,
    for the tests.
  - `sidebar.rs` — the `Sidebar` view, which starts with its header:
    one of its three views, Explorer, Source Control (Git) and Search,
    chosen from the rail (`sides.rs`), which also has Source Control's
    count (changed files). It also keeps the tasks (`issues_view.rs`),
    which the workspace draws in the left panel (`tasks_pane.rs`); it
    draws its context menu only when it is not one of the tasks';
    the tree, its selection (which follows the file
    being shown), reading folders, the New File and New Folder buttons
    above the tree and the icon beside each name; a row is dragged as a
    `DraggedFile` (by path), which the assistant takes. `tree_actions.rs` is its context menu
    and what the items do. `git_view.rs` is the colours git gives the
    names in the tree, the list of staged and changed files with its own
    items of that menu, and the message and buttons that commit, pull
    and push (Pull, "Pull ↓N" when behind, sits between Commit and Push
    and is enabled when the branch follows one and git is idle; **a pull
    is refused with an alert while an open file of the repository has
    unsaved changes, else it holds the editor's writes to the
    repository's open files** (`hold_writes`, `writes_settled`, as a
    discard does) **and reads them again after** (`read_again`, which
    skips a file typed in meanwhile, so its next save finds it changed on
    disk and asks), and Stage All / Unstage All at the right end of the
    headings Changes and Staged Changes (`stage_section`, through
    `set_staged`, so a staged rename goes back whole; no button on an
    empty Changes; greyed while git is busy);
    a click on a row shows what changed in its file (`open_git_row`), a
    double click or the menu shows the file.
  - `search_view.rs` — the sidebar's third view, Search (Find in Files):
    the field, the Aa and W toggles, what was found, the list of it
    grouped by file; a click on a place goes there (`Editor::go_to`), on a
    file hides or shows its places. `Workspace::find_in_files` is here.
  - `issues_view.rs` — the tasks (issues in the code; the word on
    screen is task), kept by the sidebar's entity and drawn by the
    workspace in the left panel under the switch's Tasks
    (`tasks_pane.rs`), at the size of the sessions' text
    (`sessions_text`, `sessions_height`, `issue_row_height`): a row
    (`layout::TASKS_HEADER_HEIGHT`, 30) with, at its right, the order of the epics (a button
    saying it, `A→Z`, `Z→A`, `Oldest`, `Newest`, whose menu is the four
    orders and Show archived, ticked as chosen: `open_sort_menu`,
    `order_epics`), New epic (`new_epic`, `icons::NEW_EPIC`) and +
    (`new_issue`, in the epic of the selected row, `epic_for_new`), a
    field over the list for a new title or name or a renamed one
    (`IssueFor`, key context `IssueInput`), and the list
    (`uniform_list`, `issue_row_height`), a tree of rows (`IssueRow`:
    an epic, "No epic", a task, a subtask; each by id) made again by `lay_out`
    from `issues::grouped` whenever the tasks, the epics, the order,
    Show archived or which epics are shut change: an epic's row (a
    chevron, its name, `(archived)` and muted when it is, and its tasks
    over of all, `2/5`, none for an empty one; a click selects it and
    shuts or opens it, `click_epic`; a right click opens its menu, New
    Task…, Rename…, Archive or Unarchive, Remove…, which asks first,
    `confirm_remove_epic`, a thin wrapper around `remove_epic`, which
    keeps its tasks in no epic), its tasks indented under it, then the
    tasks in none under a muted "No epic"; with no epic shown, the tasks
    alone, as before. Which epics are shut, the order and Show archived
    are the view's, not remembered. A task's row: a status mark at the
    left of each row (a ring for open, a ring with a dot for in progress, a
    disc for done and for closed; a click moves it on, `advance_issue`),
    `#number` and the title cut with an ellipsis, those over muted. A
    click selects a row and opens the issue in the editor, in a tab of
    its own (`select_issue` → `Editor::open_issue`); a right click opens
    the sidebar's context menu
    (`ContextMenu::issue`): the four statuses, Move to each epic listed
    but its own (at most `MOST_MOVES`, 8, the first in the order) and
    Move to no epic when it is in one (`ContextMenu::epics`,
    `label_of`; none of them, and no line, with no epic), Rename…,
    Delete, which asks first (`confirm_delete_issue`, a thin wrapper
    around `delete_issue`). A task's row is dragged (`DraggedTask`)
    onto an epic's row to move it there, onto "No epic" to take it out
    (`move_issue`). A task with subtasks has at its right how many are
    over of how many (`1/2`) and a chevron (`issue_fold_center_x`); a
    click there lists them under it, one level further in, or folds
    them away (`toggle_issue_subtasks`, `Issues::opened`, by id, shut
    as they start, not remembered), without opening the task. A
    subtask's row: mark, `#number`, title; a click opens its tab, its
    mark moves it on; it is not dragged. A task's menu ends with a line
    and New Subtask… (last, so the items above stay where they are
    clicked; the field says "New subtask of #N", `IssueFor::NewSubtask`,
    `make_subtask`, which opens the task and its epic); a subtask's menu
    is its statuses, Rename… and Delete. Last of both, after a line for
    a subtask, is New Chat from Task (`TreeCommand::ChatFromTask`,
    `chat_from_task`, which says `SidebarEvent::ChatFromTask`; the
    workspace hands it to the assistant, `assistant/task_link.rs`); so
    does Chat in a task's tab's head (`IssueRequest::Chat`). A task some
    chat is linked to (open, or kept as far as the assistant listed
    them: `AssistantPanel::tasks_with_chats`, pushed by the workspace,
    `set_tasks_with_chats`, `Issues::with_chats`) has a small chat mark
    (`icons::CHAT`, `theme.text_muted`) after its title, before the
    branch mark (` (chats)` in `issue_tree_rows`), which moves neither
    the mark at the left nor the chevron at the right; what the
    assistant is told of the tasks is `task_briefs` (none while not
    known), pushed again when `issues_revision` (moved by each
    `lay_out`) or whether they are known changed (`Workspace::
    sync_task_links`, from its observers of the sidebar and of the
    assistant; each setter draws again only on a change, so they never
    wake each other for ever). A task moved takes its
    subtasks along (`move_issue`, saved together, `keep_issues`); a
    subtask is never moved alone. Deleting a task deletes its subtasks
    (`issues::with_subtasks`) and their tabs; the question says how many
    (`delete_question`: "Delete task #3 and its 2 subtasks?", "Delete
    subtask #4?"). The count on the switch's Tasks is of tasks not over, not of
    subtasks. Issues and epics are named by id, never by row. The
    issues and epics are kept here alone: the editor is told what they
    are as they change (`sync_issues`, `close_issues`, and the epics'
    names, `set_issue_epics`, which the head of a task's tab says after
    its status), and what an issue's tab
    changes is asked here (`IssueRequest`, heard by the sidebar's
    subscription to the editor: `issue_requested`, `describe_issue`,
    `summarize_issue`, `add_subtask`, and `reveal_issue` for Open and the
    link to a subtask's task). `issues_view/threads.rs` is the tasks'
    discussions, kept here too (`Issues::threads`, a `ThreadSlot` each:
    reading, known or unreadable, by an `ask` number) and pushed to the
    tabs as copies (`Editor::set_issue_thread`): read on a background
    thread when a tab of the task opens (`open_issue` → `want_thread`)
    or something is added from a chat (`add_entry_from_chat`, which waits
    for the reading, `pending`); let go when its last tab closes
    (`IssueRequest::Closed`, from `Editor::drop_preview`) once no write
    of it is going on (`in_flight`); forgotten when the key goes or the
    sidebar is given a place (in memory, carried with the tasks), and
    read again for the tabs still open once the tasks are read
    (`want_shown_threads`). A reading taken late is dropped unless its
    slot still waits for it. Nothing is changed in one not read whole,
    and one that can't be read is never written (a chat's entries for it
    are dropped and said). Each change (`add_note`, `edit_entry`,
    `delete_entry`: `AddEntry`, `EditEntry`, `DeleteEntry` of
    `IssueRequest`) is saved with the rising turn (emptied, its file is
    deleted as of that turn) and is activity on the task: its `updated`
    moves (`Issue::touch`) and it is saved too. `task_choices` is what
    the assistant's menu of what was said offers.
    `issues_view/links.rs` is what a task's tab asks of its branch and
    links: Use current (the name of the branch the repository of the
    first folder has checked out, as git last said, `current_branch`;
    git does nothing), Forget, Create (`create_issue_branch`:
    `git::create_branch` on a background thread, refused while git is
    busy, `Sidebar::set_git_busy` "Creating branch…" while it runs, the
    name kept on the task only once it is made, git asked again after,
    git's words under the tab's head on a failure), `add_issue_link`,
    `remove_issue_link`, and `find_pull_requests` (the user's `gh` on a
    background thread in that repository's folder, or the first folder;
    the pull requests not linked yet added, titled `PR #12 title ·
    merged`; "1 added", "No pull requests for this branch." or what `gh`
    said, `set_issue_links_note`). `tell_issue_git` pushes what the
    rows need (`IssueGit`) after git was asked, as git becomes busy or
    idle (`set_git_busy`, the one place `Git::busy` is set) and as `gh`
    is found; the editor takes it only when it changed. A task whose
    branch is the one checked out has a small branch mark
    (`icons::SOURCE_CONTROL`, `theme.accent`) between its title and its
    subtasks' count (`on_branch_of`; ` (on branch)` in
    `issue_tree_rows`), which moves neither the mark at the left nor the
    chevron at the right.
  - `icons.rs` — the icons: SVG files in `assets/icons/`, kept inside the
    program (`Assets`, GPUI's `AssetSource`), the file each kind is drawn
    from (`icon_path`), and `icon()` which draws one.
  - `terminal.rs` — the `TerminalPanel` view under the text: tabs (double
    click or right click to name one; `session`/`restore` remember them), the +
    and × buttons, the `Screen` element that draws a terminal, keys,
    selection.
  - `assistant.rs` — the `AssistantPanel` view to the left of the text:
    conversations in tabs, the list of what was said (GPUI's `list`, so
    only what is in view is built), the cards of the tools with Allow and
    Deny, the menu of models, the button that sends and stops, and
    over the message while a turn is under way "Working…" with how long
    it has been (`working_text`), and beside Copy under a turn that
    ended how long it took and what the session had spent by then
    (`Chat::spent_for`); before the name of each tab a dot, green
    (`theme().working`) while its model works and grey (`idle`) while
    it is done, not started or waiting for a tool to be answered
    (`Chat::working`).
    `assistant/markdown.rs` draws an answer, `assistant/composer.rs` is
    the field a message is typed in (an element of its own, `Input`,
    generic over whatever holds the text, `Typing`, so the description
    of an issue is drawn by it too; the panel's `EntityInputHandler`,
    whose work is in functions the other holders share:
    `replace_text`, `replace_and_mark`…), `assistant/tab_menu.rs` is the menu
    of a tab, opened by a right click on it (Close, Close Others, Close
    All, each through `close` as the × is; the panel's `Menu` of the
    kind `Tab`, so the workspace's cover closes it; its rows clicked by
    position in `tests/ui/assistant.rs`, `tab_menu_item`; Close Others
    on the tab of an agent keeps its conversation's tab),
    `assistant/closing.rs` asks before a tab of a working chat closes
    (the × and Close, Close Others, Close All through `request_close`;
    `Chat::active`, or `Chat::changes` waiting for Apply or Discard):
    in place under the click, `Keep open · Close this chat? · Close`,
    Keep open at the click so a double click keeps it, once for all the
    tabs to close, no system dialog; Close goes through `close`; the
    buttons and each tab's × are noted where painted (`closing_button`,
    `tab_close_button`; `tests/ui/assistant.rs`, `closing_asks`),
    `assistant/said_menu.rs` is the menu of what was said, opened by a
    right click in the conversation (the panel's `Menu` of the kind
    `Said`): Copy, Add to task as finding… and as review…, each going on
    to a second step in the same menu, the tasks (`TaskChoice`, at most
    12 rows in view, the rest scrolling), on what is selected or else
    the part under the pointer (`part_at`, by the list's bounds),
    `AssistantEvent::AskTasks` and `AddToTask`, and Create task from
    this… (`draft_said`); the second step also serves the draft card's
    Add to task… (`Step::Draft`, `SaidMenu::for_draft`); its rows noted
    where painted (`said_menu_item`, `said_menu_rows`),
    `assistant/draft.rs` is a task drafted from a conversation by its own
    model (`draft_task`, `draft_from_shown`) and its card over the
    message (`render_draft`, `Chat::draft`, `DraftCard`),
    `assistant/history.rs` keeps the
    conversations, lists them as the sessions the workspace draws at
    the left of the window (`render_sessions`: a row is one line, its
    title cut with an ellipsis, no model or time; the one shown has
    `theme.selected` and a 2 px `theme.accent` bar at its left edge;
    `SESSION_ROW_HEIGHT` is 30), opens them again and
    deletes them, `assistant/presence.rs` is which providers are set up
    as the panel knows it (`set_presence`, `offered_of`, `known_of`,
    `first_provider`, `no_provider`) and what is said in place of the
    welcome with none (`render_no_provider`, Check again),
    `assistant/setup.rs` is Setup: its row, the last of the list of
    sessions, with Norma's mark (`icons::NORMA`) and how many providers
    are set up (`setup_status`), and the popup it opens
    (`render_setup`, `SetupSection`, `open_setup`, `close_setup`,
    `setup_content`), whose sections are the three sheets below,
    `assistant/profile.rs` is the profile: Setup's section Profile, a
    sheet which says how each provider is on this machine
    (`profile_rows`, `set_signed`, `look_for_accounts`),
    `assistant/selection.rs` is what is selected of
    what was said: places in a conversation, the mark under the text,
    where the texts were painted, what is copied,
    `assistant/pictures.rs` is what a paste into the message is taken
    as, and a pasted picture made ready to send and to show,
    `assistant/export.rs` is the menu of the button that exports and
    writing the conversation out as Markdown or as a PDF,
    `assistant/commands.rs` is the menu of Claude Code's commands over
    the message while one is typed after a slash (and of Codex's, which
    are Norma's own), `assistant/usage.rs` is the limits as the panel
    knows them (`usage`, `asking_usage`, `set_usage`; asked in
    `use_installed` and `check_profile` only, a background task per
    provider, one at a time, never where the panel may not start what is
    installed) and Codex's commands carried out in `send` before anything
    else (`local_command`: `/status` a note of the model, effort, folder,
    account without whose it is, and the limits, asked if not known and
    written again in place as they come, `status_at`; `/mcp` the servers
    sheet on Codex's, `open_servers_on`, starting no Claude Code; `/new`
    a new conversation, `fresh_chat`), with no turn and nothing sent,
    `assistant/attach.rs` is the menu of the files of all the project's
    folders (No project's scratch folder) over the message while one is
    typed after `@` (any provider; listed once for the folders by
    `file_list::list`, labelled from each folder's name when there are
    several, and matched on background threads, the newest winning;
    put in by `mention::complete_file`, from the conversation's folder
    on when the file is in it, else in full; the same keys and key
    context as the commands', `CommandMenu`), and
    the files, folders and lines attached to the message: chips over
    it (`attach_file`, `drop_file` for a row of the tree dropped on the
    panel, `attachment_of`, named from the shown conversation's folder
    on), sent as a list after what was typed and so said and kept in
    the conversation,
    `assistant/folder.rs` is the folder of the project a conversation
    works in (`Chat::folder`, `folder_of`): until it is chosen or its
    provider starts, the default, the project folder of the file the
    editor shows (`set_shown_file`, which the workspace's observer of
    the editor calls, drawing again only when that folder changes),
    else the project's first by name; in No project the scratch folder.
    `start` keeps the folder it starts in (`Chat::folder`, kept with the
    chat; `started_in` while it runs) and gives the provider
    `Options::folder` and the project's folders as `Options::also`
    (not the orchestrator: neither its planner nor its workers are
    given any). Under the box
    of the message, in a project, a chip with the folder's name
    (`render_folder_chip`, `FOLDER_ROW_HEIGHT` with its gap, which the
    box stands higher by once something was said; never in an agent's
    tab or in No project) opens the panel's `Menu` of the kind `Folder`
    (in `menu_is_open`), the project's folders with the one it works in
    ticked; a file put in after `@` or attached keeps the folder of a
    chat that has none yet (`pin_folder`), as its path is from there on;
    one chosen (`choose_folder`) relabels what is attached and is kept
    with the chat, refused
    under the message while it or an agent of it is at work and while a
    plan or a run's changes wait. For a provider that works in a folder
    it ends the session (`Chat::end_for_folder`), drops `resume` (Claude
    Code and Codex keep a conversation per folder) and notes "Works in
    <folder> now: <provider> starts anew there with the next message,
    and what was said goes with it." (`carries_earlier`); Ollama is told
    (`set_folder`, `set_also`). `set_place` takes the project's folders
    too (`follow_folders`): a chat goes on in its folder while that is
    the project's, the others' sessions are told (`Session::set_also`);
    one whose folder was taken out works in the default one, its
    provider ended and `resume` dropped, with a note; a chat opened again
    with a folder no longer the project's does the same (`kept_folder`),
    and one kept with none but a conversation to go on with began in
    the first folder. The chip and the rows note where they were painted
    (`folder_chip_center`, `folder_row_center`) for
    `tests/ui/chat_folder.rs`,
    `assistant/task_link.rs` is a chat started from a task
    (`chat_from_task`: a new chat as New Chat makes one, the one shown
    if nothing was said in it, linked by `Chat::task`, a `TaskLink`:
    the task's id, its `Brief` as known then, and `told`): a chip beside
    the folder's in the same row under the box (`render_chips`, one row
    tall whether either or both are drawn, so in No project too),
    `#12 title` as the workspace last said (`set_task_briefs`), "Task"
    while the tasks are not known and the chat was opened again, and
    `TASK_REMOVED`, "Task removed", once they are known without it; a
    click shows the task's tab (`AssistantEvent::ShowTask` →
    `Sidebar::reveal_issue`), its × unlinks the chat (`unlink_task`, no
    question, kept so). The first message sent while linked and not
    `told` has the task's block after what was typed, before what is
    attached (`take_task_block`, `issues::with_task`), so it is said,
    kept and carried as any message; later ones carry nothing. A task
    deleted is told nothing of. Kept with the chat (`chats::Chat::task`);
    opened again, it is `told` if a message carried a block
    (`Chat::told_a_task`). The chip and its × note where they were
    painted (`task_chip_center`, `task_unlink_center`) for
    `tests/ui/task_chats.rs`. The list of kept chats is read as the
    left panel is drawn whichever list it shows, for the marks,
    `assistant/search.rs` is the sheet that searches what was said (Chat
    → Find in Chat…, Cmd/Ctrl+F in `AssistantInput`; Search All Chats…,
    Cmd/Ctrl+Shift+J), over the assistant, in the key
    context `ChatSearch` (raw keys; what edits is swallowed): This chat
    or All chats, the open ones searched as they are now, the kept ones
    on a background thread, the newest question winning; a place
    clicked, or chosen with Up, Down and Enter, shows its conversation
    (opened again if need be, `pending_reveal`) scrolled to its part,
    `assistant/agents.rs` is the agents at work, every conversation's
    listed under the sessions, the shown one's in the menu of the
    button that counts them, and an agent's own tab
    (`open_agent_tab`), `assistant/effort.rs` is the button beside the model's that
    says how hard it is to think, and its menu, `assistant/subagents.rs`
    is the Subagents switch after it (Claude Code and Codex), whose tooltip
    (`Hint`, which wraps at 280 px) says whether it is on and what a
    click does, and the Review switch beside it, which is shown for the
    orchestrator too (Claude Code, Codex and the orchestrator, never an
    agent's read-only tab; the Subagents switch not for the
    orchestrator; `review_on`, `set_review`; for the orchestrator its
    tooltip says the run is reviewed before Apply or offered without a
    review, and `review::CHAT_HINT` is never sent to the planner: only
    Claude Code and Codex are sent it), `assistant/servers.rs`
    is the sheet of MCP servers, the Claude Code it asks (Setup's
    section MCP Servers),
    `assistant/orchestration.rs` is the sheet of the orchestrator's
    setup (a default and a fallback model for each kind of work, how
    many run at once, Ollama's time limit, Reset to defaults), its
    Claude Code and Codex sides (per-role model choices), Setup's
    section Orchestration, `assistant/plan.rs` is a conversation with the
    orchestrator: choosing it (`choose_orchestrator`, the first row of
    the menu of models) and `/orchestrate …`, what a run is given
    (`run_settings`, `use_runs`), and the card of a plan that waits
    over the message, with Run and Discard plan, and the card of what a run
    changed, with Discard and Apply. `run_changes.rs` is the workspace's
    side of those changes: a file compared (`compare_run_change`) and
    the changes applied (`apply_run`).
  - `text_box.rs` — `TextBox`, a field of several lines in a view of its
    own (the `TextArea`, what is being composed, its `Layout`, a focus
    handle), drawn by the composer's `Input` filling what it is given and
    scrolling, or, given rows (`with_rows`), as tall as its text between
    the least and the most (a wheel it scrolls with stops there; one
    with nothing left to scroll goes on to the list around it), in the
    key context it is made with (`IssueText`): the
    caret keys of `caret_bindings`, Undo, Redo, Cut, Copy, Paste, Select
    All its own, Find, Replace, Go to… and Close File swallowed. Saving
    or putting it away is for whoever holds it.
  - `palette.rs` — the `Palette` view, the box over the top of the text
    that Go to File (a `:` in front for Go to Line) is typed in and the
    places found are chosen from; it says what was chosen with a
    `PaletteEvent`. `navigate.rs` is what the workspace does for the Go
    menu: opening the palette and running the name search, and going
    where a link in an answer of the assistant leads (`follow_code_link`).
  - `resize.rs` — the strips along the lines between parts of the window
    (`grip`) and hearing the mouse while one is dragged (`follow`).
  - `field.rs` — what the fields of one line with a selection share (the
    find bar's two and Find in Files'): where a field's text was painted
    (`Spot`, left by `measure`), so a place under the mouse is a byte of
    it; what a press, a drag and the keys that move the caret do; Cut
    and Copy; and the text drawn with what is selected marked (`parts`).
  - `sides.rs` — the rail at the window's right edge, which the
    workspace draws (`Workspace::render_rail`): what each of its
    buttons is now (`Workspace::rail`, a `RailEntry` each: its icon,
    whether it is lit, what its badge counts, its tooltip; what is
    drawn and what the tests look at), the views of the sidebar at its
    top (`click_rail_view`) and, at its foot, the buttons that hide and
    show the sessions, the editor and the terminal.
  - `theme.rs` — the dark and the light colours, and which is in use.
  - `zoom.rs` — the zoom outside the text of files: the element that
    draws a preview or a conversation at it (`Zoomed`, `at_zoom`), the
    sizes written for it (`scaled`, `zoomed`), a `list` measured again
    when it changes (`ZoomedList`), and Cmd/Ctrl with the wheel
    (`WheelSteps`, `wheel_zooms`), which the editor shares; `at_factor`
    and `ZoomedList::at` for another factor than the zoom's: the
    assistant's conversation is drawn at `conversation_factor()`, the
    code font's size (zoomed) over 13.
  - `markdown_view.rs` — Markdown drawn as a document for a preview:
    prepared off the UI thread (`prepare`), a block at a time, with what
    stands for each block to tell one that changed; and its Mermaid
    diagrams made into pictures (`Diagrams`), and the picture of an
    SVG previewed (`Diagrams::picture`). The assistant still
    draws its answers its own way (`assistant/markdown.rs`); a
    preview's texts are selected as the assistant's are
    (`assistant/selection.rs`),
    each numbered as it is drawn (`Drawing`) and listed in that order
    by `pieces`, a diagram's not among them.
  - `settings.rs` — the `SettingsPanel` view, the root of the Settings
    window (Norma → Settings… on macOS, File → Settings… elsewhere): the
    list of themes, and under it three groups of − and +: Editor &
    assistant font size, Explorer font size, Sessions font size
    (`SizeOf`; the sessions' is of the tasks too, which are in the left
    panel). Also the sizes of the sidebar's and the sessions' text,
    read as drawn (`explorer_text`, `explorer_height`, `sessions_text`,
    `sessions_height`), set by the workspace (`set_list_font_sizes`).
  - `editor/` — the `Editor` view: `mod.rs` (the open files, the panes
    and their tabs, opening, drawing), `panes.rs` (splitting, going from
    pane to pane, moving tabs between them), `tabs.rs` (the row of tabs
    above the text, dragging them, and the menu of a tab: Close, Close
    Others, Close All, Copy Path, Split Right), `rows.rs` (the rows the text is
    drawn in, wrapped or not, and places on screen), `saving.rs`
    (auto-save, Save, closing, quitting), `commands.rs` (keys, mouse,
    clipboard; a double click selects a word, a triple click a line, and
    a drag on from either takes whole words or lines), `find.rs` (the
    find and replace bar), `chat.rs` (Add to Chat: the menu a right
    click on the text opens, which `tab_menu_is_open` counts so the
    workspace covers the window, Chat → Add to Chat and Cmd/Ctrl+L in
    `Editor`; the selection's lines, or the part under the click or the
    caret as folding has it, with its closing bracket, and the word
    there; `Workspace::add_to_chat` hands them to the assistant),
    `folding.rs` (folding from the gutter, the
    menu and the keyboard), `input.rs`
    (typed text from the system), `display.rs` (how a line is drawn and
    measured, the gutter, and the size of the code font: `font_size`,
    `line_height`, `char_width`, and the zoom: `zoom_by`, `set_zoom`),
    `zoom.rs` (zooming from the keys, the menu and Cmd/Ctrl with the
    wheel over the text, a preview or a conversation, and the percentage
    shown over the text), `changes.rs` (the staged text of each open
    file, the marks beside the lines that differ from it, and the one
    queue git is asked through), `diff_view.rs` (the tab that shows what
    changed in a file), `views.rs` (what a tab that shows no file is: a comparison, a
    preview or an issue, and what closes and draws them), `issue_view.rs`
    (a task in a tab: a head with `#number`, the title, the status, a
    click on which moves it on, then `· <epic>` muted when it is in one
    (the names pushed by the sidebar, `set_issue_epics`), `· 3/5 done`
    of its subtasks, or, of a subtask, a link "Subtask of #3 title" to
    its task's tab (spot `parent`), and "Updated 2 h ago" at its right
    (`chats::ago`); under it, in one `list` that scrolls them together,
    SUMMARY with Edit and the summary drawn as a preview's Markdown,
    then (not in a subtask's tab) SUBTASKS, how they stand in words, and
    Add, which opens a field of one line under it (key context
    `SubtaskTitle`: Enter or Add makes the subtask through the sidebar,
    `IssueRequest::AddSubtask`; Escape or Cancel drop it), and a row for
    each subtask (`render_subtask_row`: mark, a click moving it on,
    `#n`, title, status; a click on the row shows its summary and
    description under it, or "No description.", with Open, which shows
    its own tab, `IssueRequest::Open`; several at once, per tab,
    `Tab::subtasks_open`, not remembered; spots `subtask-N`,
    `subtask-mark-N`, `subtask-open-N`),
    then (tasks and subtasks alike) BRANCH & LINKS (`issue_links.rs`):
    Add link at its right, which opens a field of one line under it
    (key context `SubtaskTitle`: Enter or Add asks the sidebar,
    `IssueRequest::AddLink`, named by `pull_requests::title_of`; one that
    is not `http` or `https` is refused before it is asked, "Only http
    and https links." under the field while it is what is typed,
    `IssueEdit::bad_link`; a blank or one linked already adds nothing
    and the field goes); the branch's row ("No branch." with Create
    branch, greyed with no repository or while git is busy, which asks
    on the row, "Create and switch to task-12-fix-save? Cancel /
    Create", `Tab::branch_asking`, then `IssueRequest::CreateBranch`
    with the name asked, and Use current, greyed with no repository or a
    detached head, `UseBranch`; or the name in the code font,
    "(current)" while the repository has it checked out, and ×,
    `ForgetBranch`); a row for each link (its title in `theme.link`, a
    click opening it in the browser, `http` and `https` only, looked at
    again then, `open_issue_link`, which notes it for the test,
    `opened_link`; a found pull request's state, `open`, `merged`,
    `closed`, muted after it; the address muted and cut; × under the
    mouse, `RemoveLink`, no question); and, with a branch, Find pull
    requests (`FindPullRequests`, "Finding…" while it runs) with what it
    came to under it (`IssueDoc::links_note`, a failure in
    `theme.warning`), or, with no `gh`, "Install the GitHub CLI (gh) to
    find a branch's pull requests." What the rows need of git and `gh`
    is what the sidebar pushed (`set_issue_git`, an `IssueGit`:
    repository, branch, busy, gh), never asked here; git's words when
    the branch could not be made are under the head
    (`set_issue_branch_error`); spots `link-add`, `link-confirm`,
    `link-cancel`, `branch-create`, `branch-use`, `branch-confirm`,
    `branch-cancel`, `branch-forget`, `link-N`, `link-remove-N`,
    `links-find`;
    then DESCRIPTION, a chevron and how many lines it has, folded away
    until its heading is clicked (`Tab::issue_open`, per tab, not
    remembered; Edit shows it too), and the description; then
    DISCUSSION (tasks and subtasks alike), how many entries (`3
    entries`), Add note, and an item for each entry, oldest first
    (`render_entry`: who, "You" for the user's own, a badge of its kind,
    a review's in `theme.accent`, a finding's in `theme.warning`, when,
    and at its right, shown under the mouse, Edit (the user's own notes
    only, `edit_entry`) and Delete, which asks on the head itself,
    "Delete? Cancel / Delete" (`Tab::entry_asking`, no system dialog);
    its text under it as Markdown), or "No notes yet.", "Reading…" (Add
    note greyed) or "The discussion could not be read." (Add note
    greyed); the discussion is the sidebar's (`Discussion`, pushed by
    `set_issue_thread`); while a part is edited its heading has Cancel
    and Save and a `TextBox` of the tab's own under it, 4 to 16 rows
    tall, and the others' Edit, Add and Add note are greyed; a note
    being added has its field under DISCUSSION, one being edited in its
    own item (`IssueEdit::entry`, with Cancel and Save on its head); a
    blank note adds nothing; the buttons and the field noted where they
    were painted, `issue_button`, `issue_spot_bounds`: `discussion-add`,
    `-save`, `-cancel`, `entry-N` (an entry's head), `entry-edit-N`,
    `entry-delete-N`, `entry-cancel-N`, `entry-confirm-N`), `preview.rs` (Markdown,
    a spec or an SVG drawn beside its text, following it as it is typed, scrolled
    and its caret moved),
    `image_view.rs` (a picture file read and drawn), `navigation.rs` (going to a line or a place,
    Back and Forward), `restore.rs` (the panes and tabs as they are
    remembered, `layout` and `layout_mark`, and bringing them back,
    `restore`).
- `src/app/` — actions, menus, key bindings, and the handlers behind them.
  The menus are File, Edit, View, Go and Chat (Add to Chat, Find in Chat…,
  Search All Chats…, and last Create Task from Chat, Cmd/Ctrl+Shift+T,
  `CreateTaskFromChat`), Chat last so the others stay where they are
  clicked; the in-window menu and the menu of the text say each item's
  keys as macOS's own menus do (`menu_bar::shortcut_of`).
  `system_menu.rs` keeps macOS from adding AutoFill and Start Dictation to
  the Edit menu; `icon.rs` shows the app's icon in the Dock (the two uses
  of `objc2`); `shell_path.rs` takes the path of the user's login shell
  when started from a `.app` (Finder gives only `/usr/bin:/bin:…`), first
  thing in `main`, while there is one thread.
- `assets/` — `icons/` (the SVGs of the tree) and `icon/` (the app's icon:
  `draw.swift` draws it, `make.sh` makes `norma-512.png` for the Dock and
  `norma.ico`, which `build.rs` puts into the Windows executable as icon 1,
  the one GPUI's windows load).
- `tests/ui/` — the UI test: `harness.rs` plus one file per area.
- `docs/orchestration/` — `orchestrator-plan.md` and its diagrams.
  `playground/help.md` lists the commands of the playground.
  `playground/orchestration/` is the model test, one strong model with
  subagents against the orchestrator, and optionally Codex, on one
  investigation, by hand in Norma: `test-scenario.md` (what is tested,
  the report's shape, what to check), a file for each prompt,
  `run-claude.md` (run 1), `run-norma.md` (run 2), `run-codex.md` (run 3,
  optional: pasted into a new conversation with Codex's strongest
  model), `compare.md` (step 3: two runs, or three when run 3's
  report and export are there) and `result.md` (step 4: rewrites
  `model-test-experiment-result.md`, the short result of the test).
  Runs 1 and 3 use Norma's own subagents as ORCHESTRATION sets them for their provider (`norma-look` is the one started; `crates/model/examples/agents.rs` prints Claude Code's `--agents` and writes Codex's role files and `-c agents.…` arguments from the setup, and the script refuses the run when Subagents is Off there). `scripts/model-test.sh` runs all of it from a terminal, the words of
  each model shown as they come (`opus`, `norma`, `codex`, `export`,
  `compare`, `result`; none is all): `claude -p` on Opus for run 1 and
  steps 3 and 4 (only reading, subagents and writing under
  `investigations/` allowed), `codex exec --json` in the
  `workspace-write` sandbox for run 3, both through
  `.claude/skills/model-test-run/stream.py`, which shows them and keeps
  each run as a chat of Norma's would be; and for run 2
  `crates/model/examples/orchestrate.rs`, Norma's orchestrator without
  the window: a `Session` of `Provider::Orchestrator` with the setup
  ORCHESTRATION keeps (`--setup` for another), the models each provider
  offers asked as the panel asks them, the plan run as soon as it is
  made, run with no review unless `--review` is given (the chat's Review
  switch; `scripts/model-test.sh` passes it for run 2), what the run
  changed applied (`integrate::apply`; `--no-apply`
  not), what workers ask asked on the terminal (`--yes` allows all but
  secrets, which are refused with no terminal), its copies in a temp
  folder of its own (never Norma's, which the app clears as it
  starts), and the conversation kept by `chats::Store` (`--chats`).
  The script keeps its runs in `investigations/.model-test/chats` and
  exports them from there (`NORMA_CHATS`), with each step's log.
  Their reports go to `investigations/`, which git ignores, with
  each run's conversation and figures, written there from disk by
  `.claude/skills/model-test-export/` (`opus`, `norma`, `codex`, or
  `1`, `2`, `3`; nothing is all. Norma's kept chat, found by its first
  message, "You are run N of a test", run 3 only in a Codex chat; run
  1's tokens from Claude Code's own record of its session, each message
  once; run 2's from the last Spent message; run 3's from Codex's
  rollout, `~/.codex/sessions`, found by the chat's thread id, each
  `token_usage_record` once, never `auth.json`), so nothing is said to
  the run. A file of the same name is replaced.
  `.claude/skills/model-test-run/` (`/model-test-run
  @playground/orchestration/run-claude.md`, a number after it only for a
  file of several blocks) carries out the prompt block of a file in a
  Claude Code conversation, or puts one that starts `/orchestrate` or
  is run 3's on the clipboard for Norma. And
  `.claude/skills/model-test-compare/` (`/model-test-compare @report…`)
  sets the reports of runs made with different models side by side in
  `investigations/<date>-compare-….md`.

## Rules that are easy to break

- **Never block the UI thread on disk.** Read directories and files with
  `cx.background_spawn`, then apply the result on the main thread.
- **Never overwrite or lose user data.** Creating and renaming refuse an
  existing name. Delete goes to the Trash after a confirmation. An unedited
  file must save back byte for byte. Closing a file, opening other folders
  and quitting save first; a file that can't be saved stays open.
- **Changes are saved by themselves** a second after the last one
  (`saving.rs`). Auto-save never replaces a file that something else changed
  or removed on disk since it was read: it stays unsaved, marked `!`, until
  the user chooses Save → Overwrite. Only one background write per file
  runs at a time, and Cmd+Q and the close button wait for it. Anything
  else that writes or moves an open file (discard, rename) first holds its
  writes (`Editor::hold_writes`), waits for the one going on
  (`writes_settled`), and lets them go after (`release_writes`). "Changed
  on disk" is told by size, time and which file it is (`file_ops::Stamp`),
  not by what is in it.
- **Open files are identified by `FileId`, not by tab position or path.**
  Tabs shift when one is closed and paths change on rename, while reads,
  writes and auto-save timers finish later.
- **A file is open once, however many tabs show it.** `OpenFile` holds
  the text and everything about saving; a `Tab` holds what one pane sees
  of it (selection, scroll, rows). Two `OpenFile`s for one path would
  save over each other. Closing a tab closes the file only if it is the
  file's last tab. After any change to the text, the selections of its
  other tabs are brought back inside it (`clamp_selections`).
- **Panes are identified by `PaneId`, not by position**, and commands go
  to `active_pane`, which stays put while the keyboard is in the find
  bar, the tree or a menu. Element ids and hover groups inside a pane
  must include the pane, or two panes share state.
- **Places on screen go through `Rows`** (`place_of`, `position_at`), never
  `LINE_HEIGHT * line`: with word wrap a line takes several rows, and one
  that is folded away takes none. Call `rows.refresh` first when the text
  may have changed since the last frame.
- **Which lines are folded is kept by the `Tab`, in its `Rows`**, as the
  first line of each folded part; what is under it is worked out from the
  text each time (`fold::region_end`). The folds follow the text through
  `Buffer::line_edits_since`, which `Buffer::splice` feeds. **The caret is
  never left in a line that is folded away**: the arrows go past it
  (`move_caret`), folding moves the caret out (`change_folds`), and
  anything else that puts it there unfolds the line (`Rows::reveal`, in
  `reveal_caret` and when drawing).
- The marks that fold are drawn in the gutter's right padding and clicked
  by position (`fold_mark_at`); the gutter is no wider for them, so the
  places the tests click in the text stay where they were.
- **How lines wrap depends on the pane's width, known only after
  layout.** That is why the list of rows is built in `TextArea::prepaint`
  and not in `render`.
- **Changes on disk arrive on the watcher's thread** and are handed to the
  main thread through a channel; everything they lead to starts in
  `Workspace::disk_changed`, which tests call directly. Only `main.rs`
  starts the watcher (`watch_disk`), so the UI test decides what the disk
  is heard to do. A folder whose listing is as shown is left alone
  (`FileTree::shows`), or the tree would be rebuilt at every auto-save. A
  file with unsaved changes is never read again from disk.
- **Root folders are identified by `RootId`, not by position.** Positions
  shift when a folder is added (it goes where its name puts it, not at the
  end) or removed, and late directory reads would land in the wrong place.
  "The first folder" (where a new terminal starts, and a chat when no
  file of another folder is shown) is the first by name, and a workspace file is saved in that order.
- **Global actions are handled in `app/mod.rs` through `in_workspace`, which
  defers.** An action can arrive while the window is mid-update; updating it
  again right then fails silently.
- **The editor's font is set on the parent of its list.** GPUI measures the
  widest row before applying the list's own text style.
- Lists (`uniform_list`) must read through the view, not capture a copy of
  the data.
- **Syntax colour is colour only.** The caret and selection are measured
  with one plain run of the font (`display::shape`), so bold or italic
  pieces would put them in the wrong place. Token ranges are in bytes of
  the line; what is drawn has tabs as spaces, so they go through
  `display_colors`.
- **Everything that changes a buffer's text goes through `Buffer::splice`**,
  which is what tells the colours, the rows and the find bar that they are
  out of date.
- **Wrapping and replacing never change line endings.** Wrapping is only
  how the text is drawn. Replace All goes through `Buffer::replace_each`,
  which leaves everything between the places byte for byte.
- **A text field outside the text must not be drawn inside the element with
  the `Editor` key context**, or keys typed in it also edit the file (the
  find bar is a sibling of the text for this reason).
- The find bar's buttons are clicked by position in `tests/ui/finding.rs`;
  adding one moves the others.
- A popup menu of a nested view still needs the whole window covered to
  swallow clicks; the workspace draws that cover for the sidebar's menu.
- **No colour is written where it is used.** Everything reads
  `theme()` as it is drawn, so a change of theme is `set_dark` and
  `window.refresh()`; a colour kept in a field would stay as it was. A
  new colour needs a dark and a light value.
- **The size of the code font is read as it is drawn, as the colours
  are**: `display::font_size()`, and `line_height()` and `char_width()`
  derived from it (20 and 8 at 13), never a number written where it is
  used. The workspace sets it (`set_font_size`, `refresh_windows`). It
  is the text of files, comparisons, terminals and the assistant's
  conversation (inside `Zoomed`, at `conversation_factor`; not the
  message, tabs or buttons, and not previews); the rest of the window
  keeps its sizes, but for the sidebar and the sessions, which have
  their own. The zoom multiplies what was chosen inside
  `font_size()`, the one place. `Rows` wraps again when the size is not
  the one it wrapped at. At 13 everything is where it was, so the
  places the tests click stay put; a scenario that changes the size
  sets it back, and a new `Workspace` starts at its own (13 in tests).
- **The sheets (Setup's MCP Servers, Orchestration, Profile) and the welcome
  ("How can I help?", its text and the keys under the message) are drawn
  at the conversation's own size**: the code font's, zoomed
  (`zoom::sheet_text(size)`: `font_size()` plus how far `size` is from
  13, so the main text is the conversation's and the smaller and larger
  ones keep their distance, at least 6; the one place that works it out).
  What holds that text goes through `zoom::sheet_height(size)`
  (`size` times `conversation_factor()`, rounded), as `explorer_height`
  does: the rows, buttons and the menus' widths of the sheets. At 13 and
  100% both give the written size, so nothing clicked by position moves
  and the constants the tests import stay the default. Not scaled: the
  two columns of model buttons (`WORK_BUTTON_WIDTH`, or the two would
  run off the panel), the bars of the heads, icons, and the sessions'
  own rows (`sessions_text`). The chat's menu of models is 400 wide, the
  sheet's menu of a place 340.
- **The sizes of the sidebar's and the sessions' text are read as they
  are drawn**, as the code font's is (`settings::explorer_text`,
  `sessions_text`), and every row height there goes through
  `explorer_height` / `sessions_height` (`layout::row_height`,
  `search_row_height`, `session_row_height`, `history_heading_height`,
  `agent_row_height`, `agents_heading_height`; the tasks, which are in
  the left panel, at the sessions' size: `issue_row_height` and the
  texts and field of `issues_view.rs` through `sessions_text` /
  `sessions_height`), rounded to whole
  pixels: at 13 each is the old constant, which the tests still import.
  The bars as tall as the rows of tabs (the sidebar's header,
  the switcher of projects over the sessions and its row of chips) keep
  their height; the context menu and the agents
  menu over the message keep 13. A new `Workspace` sets both back to
  13. The new groups of the Settings window are clicked by position
  (`layout::settings_size_button`).
- **The zoom is remembered for each workspace, and is for the whole
  app** (View → Zoom
  In, Zoom Out, Reset Zoom; Cmd/Ctrl and =, +, -, 0; Cmd/Ctrl and the
  wheel over the text): a percentage in `display` beside the size, 50 to
  300 in steps of 10, never making the text smaller than 6. It is not
  written to the settings but with what is open (`session.rs`), and set
  as a workspace is entered (`enter_session`: 100 when nothing is
  remembered); a new `Workspace` sets it back to 100, which is what
  keeps the scenarios of the UI test apart. Its actions
  go through `in_workspace`, not `in_editor`, so they work from the
  Settings window too. The wheel is taken in the capture phase by the
  canvas over the text (`render_text`), before the list scrolls; a
  wheel's notch is one step whatever lines it says, a trackpad's pixels
  add up to 40 a step. A change of size keeps the line at the top
  (`Rows::redrawn_at`, in `render_rows`). The percentage is shown over
  the text for `ZOOM_NOTE_TIME` after a change (an executor timer, which
  the UI test advances), and while not 100 in the editor's bottom right
  corner, clicked by position in `tests/ui/zooming.rs`
  (`ZOOM_LABEL_MARGIN`): a click there sets it back. Where the main
  modifier is Ctrl, the keys are `NoAction` in `Terminal` (Ctrl+- was
  already), so the shell gets them; on macOS Cmd zooms there too.
- **Previews and what is said to the assistant are drawn at the zoom,
  not at the size chosen in Settings** (`ui::zoom`): inside `Zoomed`
  (`at_zoom`), a rem is 16 times the zoom's factor for laying out,
  placing and painting, so their sizes are written in rems (`scaled(14.)`
  is 14 pixels at 100%) and GPUI's own spacing (`gap_3`, `px_2`) follows
  too; a size in `px` inside stays as it is (borders, underlines). At
  100% a rem is 16 as everywhere, so nothing clicked by position moves.
  What is zoomed: the preview's document (not the note under it), and
  of the assistant the conversation (answers, cards with their buttons,
  pictures said) and the message's text, rows and caret, which are
  shaped by hand (`zoomed`, `composer::line`, kept in `Layout::line` as
  drawn). Not zoomed: the tabs, the buttons and menu under the message,
  the thumbnails over it, the welcome, the list of sessions. A `list`
  inside is a `ZoomedList`, which is measured again (`remeasure`, the
  place scrolled to kept in proportion) when drawn at another zoom than
  it was measured at, however the zoom changed. Cmd/Ctrl and the wheel
  over a preview or a conversation zoom it, through a canvas over it
  that takes the wheel in the capture phase (`wheel_zooms`); the
  conversation says so with `AssistantEvent::Zoom`, which the
  workspace hands to the editor. A diagram or a picture is drawn larger
  from the same pixels (twice its size for a diagram), not made again.
  Settings are written whole, theme and size together (`save_settings`),
  the newest choice winning.
- **The main window opens over all of the screen that is free**
  (`WindowBounds::Maximized` in `main.rs`: zoomed on macOS, maximized on
  Windows, not the full-screen mode of either), with 1100 by 720 to go
  back to. **With no folder open the sidebar says so and has no button**:
  a folder is opened from the start screen drawn where the text would be
  (`render_recent`), the switcher's menu, the File menu or the keys.
- **Only `main.rs` gives the workspace a settings file** (`use_settings`),
  so the UI test never reads or writes the settings of whoever runs it;
  the harness sets the dark theme whatever the system is.
- **Discarding asks first, and what it can it keeps.** A changed file goes
  back as git has it, which can't be undone, so there is a confirmation
  (`confirm_discard`, a thin wrapper around `discard`); a new file goes to
  the Trash, never `git clean`. Before git writes a file that is open,
  `Editor::drop_changes` stops what was typed in it from being saved over
  what git puts there, and `read_again` shows the result.
- **The message of a commit is typed outside any text**, in the key
  context `CommitMessage`: the shortcuts that edit a file do nothing
  there (`menus.rs`), and Paste goes into the field.
- **Git is asked on a background thread, one question at a time**
  (`Sidebar::refresh_git`), when the folders change and when the disk is
  heard to change. Changes inside `.git` count only if
  `git::is_status_file` says so, or asking git would itself be news and
  it would be asked for ever.
- **A terminal's thread only says that there is news** (a channel);
  the screen is read on the main thread when drawn (`snapshot`, which
  also lets the next news through). The size of a terminal is set while
  laying out (`Screen::lay_out`), as with word wrap.
- **The terminal has its own key context, `Terminal`, outside `Editor`.**
  Keys go to the shell from `on_key_down`; actions that mean something
  only to a file (Undo, Find…) are swallowed there, or they would be done
  to the file behind the panel. Where the main modifier is Ctrl, the
  global shortcuts are bound to `NoAction` in that context so that
  Ctrl+C reaches the shell.
- **From the left: the sessions (with the tasks under the switch
  `Chats | Tasks`), the assistant, the editor, the sidebar (Explorer,
  Source Control, Search), and the rail at the window's right edge; the panel of terminals is under the assistant,
  the editor and the sidebar** (`Workspace::render`). The list of
  sessions and the rail are the whole height of the window (under the
  in-window menu bar), and the panel runs under neither. The
  assistant is always shown: nothing in the app hides it, and the rail
  is always shown too, with no folder open as well. The sessions,
  the editor, the panel and the sidebar are each hidden and shown
  (`toggle_sessions`, `toggle_editor`, `toggle_terminal`,
  `toggle_sidebar`; View → Sessions, Editor, Terminal, Sidebar). How
  wide each part is drawn is worked out in one place, `widths`, which
  drawing, `render_grip` and `drag_to` all use: the rail is given its
  `RAIL_WIDTH` (44) first, the sidebar's width is measured from where
  the rail begins, the sessions' from the window's left edge,
  and the assistant's from where the sessions end. The tree's menu,
  opened near the window's edge, is moved left to fit. The UI test
  names the edges (`harness::SIDEBAR_LEFT`, `SIDEBAR_RIGHT`, where the
  rail begins, `EDITOR_LEFT`,
  `EDITOR_RIGHT`, with the sessions and the assistant hidden): the text
  starts at the window's left edge there.
- **The rail is `RAIL_WIDTH` wide, on the sidebar's background, with a
  line at its left** (`sides.rs`). At its top are the views of the
  sidebar, Explorer, Source Control and Search, each a button
  `RAIL_BUTTON_SIZE` (32) square, `RAIL_BUTTON_GAP` (4) apart, with a
  tooltip; Source Control's count is a badge at the
  button's top right corner (`theme.accent`, `theme.on_accent`, 9 px;
  `99+` past 99), none for 0. The view shown, while the sidebar is
  shown, is lit: `theme.selected` behind it and a 2 px `theme.accent`
  bar along its right edge. **A click on the lit button hides the
  sidebar (`toggle_sidebar`); a click on another shows the sidebar on
  that view** (`click_rail_view`), so no button is lit while the
  sidebar is hidden. At its foot are the buttons of the sessions, the
  editor and the terminal, in the order of the parts they hide: their
  icon is filled while the part is shown and outlined while it is
  hidden, and they dispatch `ToggleSessions`, `ToggleEditor` and
  `ToggleTerminal`. The sidebar has no button of its own there:
  `ToggleSidebar` is the View menu's and the keys'. The workspace
  draws the rail from what it is itself (`Workspace::rail`), so
  nothing is told to the editor or the assistant. Tasks is no longer
  on the rail: it is the switch's in the left panel (`tasks_pane.rs`),
  whose segment has the count of tasks not over. The buttons are clicked by position in `tests/ui/`
  (`layout::rail_button_center(RailButton, window, in_window_menu)`,
  from the window's right edge, the views from under the menu bar, the
  three at the foot from the window's bottom edge; `harness::rail`,
  `Ui::click_rail`), and looked at through `Ui::rail_entry`
  (`tests/ui/rail.rs`). **A test that clicks the button of the view
  already shown hides the sidebar.**
- **While the editor is shown the assistant is as wide as it was
  dragged and the editor has the rest; while it is hidden the assistant
  has it all.** Hiding the editor keeps what is open in it, gives the
  keyboard to the message if a text had it, and stops what the menus
  would do to a text (`in_editor` drops it; "the keys go back to the
  text" is `Workspace::focus_text`, the message then). **Anything that
  asks the editor to show something shows the editor**: `Editor::asked`
  counts those (`open_here`, so `open`, `go_to`, Back and Forward; and
  `open_diff`), never what is brought back with a workspace, and the
  workspace's observer of the editor shows it when the count changes;
  the palette opening shows it too, since it is drawn over the text.
- **The sessions are the assistant's kept conversations, drawn by the
  workspace** (`AssistantPanel::render_sessions`, a `Div` whose
  listeners are the panel's): no view of their own, and never the
  keyboard but in the field of a task's title, while Tasks is shown
  (hiding the sessions or choosing Chats drops the field and gives the
  keyboard it had to the text, `put_tasks_away`). Over them is the switch `Chats | Tasks` (`tasks_pane.rs`);
  with Tasks, the sidebar's tasks are drawn in their place (`body`),
  with the sidebar's listeners, and the sessions are not read. The list is read, on a background thread, when it is drawn
  and not known (`Listing::Unknown`: at first, and after something else
  was opened), and kept in order as chats are saved (`save`), not read
  again. **Those open in a tab are listed first; the rest are under
  History**, a heading under them that shows what it lists only once
  clicked (`toggle_history`; shut as the app starts, not remembered).
  Closing a tab moves its session under History; a click on one there
  opens it in a tab again (`open_saved`), so it is back among the open
  ones; the one shown stands out. **Clear all**, at the right of the
  heading while History is shown, forgets every conversation History
  lists and never one that is open: it asks first
  (`confirm_clear_history`, the system's dialog, a thin wrapper), and
  forgets those listed when it asked (`forget`, which `clear_history`
  shares; the files are deleted on one background task). The rows
  (`SESSION_ROW_HEIGHT`) and the heading (`HISTORY_HEADING_HEIGHT`) are
  clicked by position in `tests/ui/assistant.rs` (`session_row`,
  `history_heading`, from under the head the workspace gives them,
  `Workspace::sessions_head_height`: the switcher of projects, its
  row of chips while a project is open, and the switch), where `with_sessions` shows the list for a look
  and hides it again.
- **Sizes that are dragged are clamped when drawn too**, not only while
  dragging: the window may have been made smaller since. A grip must be
  the last child of a `relative` element, and is `occlude`d so that the
  press does not also select text under it.
- The buttons of the terminal panel, the rail's, the git rows,
  the button at the right end of a row of tabs (the preview button,
  alone there, `TAB_BUTTON_WIDTH` wide; `layout::row_button_x`),
  the items of the menu of a tab (as the terminal's, `click_context_item`)
  and the rows and buttons of the Settings window
  (`settings_row_center_y`, `settings_font_button`) are
  clicked by position in `tests/ui/`; moving them moves those.
- **There are two kinds of window.** The main one is found by its root,
  `Workspace` (`in_workspace`); the Settings window holds nothing of its
  own and reads the choice from the workspace. A change of theme redraws
  every window (`cx.refresh_windows()`). The app quits when the main
  window closes, not when the Settings window does (`main.rs`). Its own
  key context, `Settings`, closes it on Escape and on the key that closes
  a file, and binds the shortcuts that change the text to `NoAction`;
  for the same items chosen from the menu bar, `in_editor` drops actions
  while the Settings window is the active one. In the headless test the
  window opened last stays "active" until it is closed, whichever the
  events are sent to.
- **The preview button is beside the row of tabs, not in it**: the row
  scrolls, and `pane_tab_bounds` counts its children. **There is no
  split button**: a pane is split by Split Editor Right (`Cmd/Ctrl+\`,
  the View menu) and by Split Right, the last item of the menu of a
  tab.
- **The menu of a tab (a right click) closes through the paths the ×
  takes** (`run_tab_command`): Close is `close_tab`, Close Others
  `close_tab` on each other tab of that pane (after showing the one
  clicked), Close All `close_all`; so a file closes only with its last
  tab, is saved first, and stays open if it can't be. **Split Right is
  its last item** (under Copy Path, or under Close All for a view,
  which has no Copy Path), so the items above stay where they are
  clicked: it shows the tab clicked (`activate`) and splits as the
  split action does (`split`), a new pane to the right of the tab's
  own, which takes the keyboard. The menu is the
  editor's (`tab_menu`, named by pane and `FileId`, drawn `deferred` in
  that pane's row); the workspace draws the cover that swallows the
  clicks around it (`tab_menu_is_open`, heard through its observer of
  the editor) and closes it. A tab shows the pointing hand.

- **A tab may show a view, not a file: a comparison (`diff_view`), a
  preview (`preview`) or an issue (`issue_view`).** Its `Tab::file` is
  then the id of a `DiffView` in `Editor::diffs` or a `Preview` in
  `Editor::previews`, which no `OpenFile` has, so everything that walks
  `files` skips it. An issue (a task) is a `Preview` whose source is
  the issue (`preview::Source::Issue`, not `File`: `Preview::source()`
  is `None`, so it follows nothing and is not remembered), its items the
  heading of the summary, the summary, the heading of the subtasks and a
  row for each (`Item::Subtask`; neither for a subtask), the heading of
  the branch and links, the branch's row (`Item::Branch`), a row for each
  link (`Item::Link`, by its address) and what is under them
  (`Item::LinksFoot`), the heading of
  the description, the description, the heading of the discussion and
  an item for each entry (`Item::Entry`) or a note, in that order
  (`make_issue`), so the list, the selection, Copy, the zoom and the
  diagrams are the preview's. An entry is one item, as a subtask's row
  is: it stands for its id and text, and reads its head (who, kind,
  when) from the copy as it is drawn. A subtask's row is one item, the same in every tab: it
  stands for the subtask's id, summary and description (prepared off
  the UI thread with the rest), reads its status and title from the
  copy as it is drawn, and draws its summary and description under
  itself in the tabs it is opened in; opening or shutting it measures
  that item again (`toggle_subtask`), and its text is selected there
  only (`Preview::pieces_in`, none of one shut, so Copy never takes
  what it hides). **Every tab's list has all the items**: the blocks of
  a description folded away in a tab draw nothing there
  (`Preview::folded_items`, through `issue_hides`) and give nothing to
  copy (`pieces_in`), a fold or unfold measures those items again
  (`set_issue_open`, which also drops a selection that touches them),
  and when the items are made again each tab is told what changed
  (`changed_between`, over all of them). **How many items the branch and
  links are depends on the links alone**: what the rows say (the
  question, "(current)", Find or the hint, what Find came to) is read
  from the copy and from `Editor::issue_git` as they are drawn, and a
  change of a row's height measures those items again in every tab of
  the task (`remeasure_links`: a branch given or forgotten, `gh` found
  or not, Find under way or done); a change of the links makes the items
  again (`sync_issues` moves `revision`). Anything that walks `pane.tabs` or takes
  a tab's id must handle all three: ask `views.rs` (`is_view`,
  `view_title`, `close_view_tab`, `close_views`, `render_view`), not
  each kind. `shown()` and `file()` are `None` on such a tab. A view is
  never saved or dirty, and nothing typed reaches it but a task's field:
  its body has the key context `Diff`, `Preview` or `Issue`, not
  `Editor`, and the field of a task, inside it, `IssueText`.
- **A task's tab holds a copy, never changes it itself.** The
  sidebar keeps the issues; it pushes them to the editor wherever its
  list changes (`keep_issue`, `delete_issue`, a reading done:
  `Editor::sync_issues`, whose `all` closes the tabs of issues not
  there, given only while the list is known; `close_issues` when the
  key goes), and a click on the tab's status or a summary or
  description saved is an `IssueRequest` the sidebar hears (`Advance`,
  `Summarize`, `Describe`, `AddSubtask`, `Open`, and of the discussion
  `AddEntry`, `EditEntry`, `DeleteEntry`; of the branch and links
  `UseBranch`, `CreateBranch`, `ForgetBranch`, `AddLink`, `RemoveLink`,
  `FindPullRequests`; `Closed` when its last tab goes). What the
  branch's row needs of git and `gh` is pushed too (`set_issue_git`),
  and so is what a Create or a Find came to (`set_issue_branch_error`,
  `set_issue_links_note`). Its discussion comes the same way (`set_issue_thread`, a
  `Discussion`: reading, known or unreadable): nothing is added to one
  not known, a field of an entry that is gone goes, and a refused Save
  of a note stops saying so once it is known. The copy holds its
  subtasks and, of a subtask, its task (`IssueDoc::take_relatives`:
  rebuilt from the list with `all`, else each issue given put in,
  changed or taken out by its `parent`), so a subtask changed anywhere
  shows in its task's tab at once; a change of which subtasks there
  are, or of their texts, makes the items again, a status or title
  only draws them again. The names of the epics come the same way
  (`set_issue_epics`, whenever an epic is made, renamed, removed or
  read), so the head follows a move and a rename. A change of either text makes the preview
  again (`IssueDoc::revision`). Save keeps the field until the sidebar
  answers (`Editor::issue_saved`, matched by the part and the text):
  refused while the issues are not known, it stays, saying "Not saved"
  under the head until what is typed changes or the issues have been
  read (`sync_issues` with `all`). Opening one counts in
  `Editor::asked`, so the editor is shown; one already in a tab is shown
  there. Leaving what is open closes them (`close_all` and
  `leave_issues`); a folder added keeps them, refreshed when the copy is
  read. The field is a `TextBox` of the tab's own (`Tab::issue_edit`,
  with the part it is of, and for a note being edited its entry), so a
  split edits apart; it is drawn under its part's heading, an item of
  the list, while the items of what the part says draw nothing
  (`issue_hides`), or, for an entry, in the entry's own item in place
  of its text; that item is spliced in with the field's focus handle
  (`splice_focusable`), so the list draws it scrolled out of view; it is
  measured again at each frame while open, as it grows
  (`issue_editing_heading`). Only one field is open at a time. A press
  in it makes its pane active in the capture phase and goes no further
  (the pane would take the keyboard). Save, Cmd/Ctrl+S and
  Cmd/Ctrl+Enter keep it (`ConfirmEdit`), Escape (`CancelEdit`) and
  Cancel drop it; Escape and Cmd/Ctrl+Enter are bound in `Issue` too.
  **While a field is open, Save saves it and Close File keeps the tab,
  wherever the keyboard is** (`Editor::save` → `save_issue_in_active`,
  `Editor::close_shown` → `keeps_issue_draft`, which gives the field
  the keyboard back), so Cmd/Ctrl+S and Cmd/Ctrl+W from the head, the
  body or the menu never drop the draft.
- **The conversation's right click is a menu of the panel's, and the
  panel never keeps tasks.** A right click in what was said opens the
  `Menu` of the kind `Said` (`assistant/said_menu.rs`; in
  `menu_is_open`, so the workspace's cover closes it): Copy, and Add to
  task as finding… / as review…, on what is selected (blanks alone are
  none) or else the part under the pointer, told by the list's bounds,
  never by the nearest text: an answer's own Markdown, a message as it
  was typed; a tool or a note can only be copied, and so can anything
  in an agent's tab. The tasks are asked for as it opens
  (`AssistantEvent::AskTasks`; the workspace answers
  `set_task_choices` from `Sidebar::task_choices`, the task of the tab
  shown in the editor first); with none, or the tasks not known, the two items
  are greyed and do nothing. A task chosen is `AssistantEvent::AddToTask`
  (the author is the model as its button names it, `label_of`, or `you`
  for a message of the user's own; the chat is its kept id), which the
  workspace hands to the sidebar (`add_entry_from_chat`) and answers
  with `added_to_task`: a failure is said under the message. No model is
  asked for anything but by its fourth item, Create task from this…
  (below), greyed in an agent's tab, on a tool or a note, and with no
  provider.
- **A task drafted from a chat is asked of the conversation's model
  once, apart from the conversation, and reaches the tasks only by Create
  task or Add to task** (`assistant/draft.rs`). Chat → Create Task from
  Chat (Cmd/Ctrl+Shift+T, global, `NoAction` in `Terminal` where the
  main modifier is Ctrl; greyed and doing nothing with no provider, as
  Add to Chat) drafts from what is selected of the conversation shown,
  else from all that was said (`agent::transcript` of `Chat::said`);
  the menu's Create task from this… from what it acts on. Refused under
  the message, with nothing asked: an agent's tab, nothing said, no key
  yet (the panel's `key`: only while a project takes over what was kept
  before, "The tasks are not known yet…"), a draft already asking in that chat, Ollama
  with no model, and what the panel may not start (as `start`: only
  `main.rs`'s `use_agents` or a stand-in). The model is the
  conversation's (its effort too; the orchestrator's planner, a Claude
  Code model, or Claude Code's own choice), asked through
  `agent::ask_once` with `once_options` on a thread of its own (not the
  background executor's, which it would hold for minutes), the answer handed back
  through a channel and taken only by the card still asking for it (by
  the number of the asking, `DraftCard::asked`). Given `ONCE_TIME` (3
  minutes), a model of Ollama's the setup's TIME LIMIT
  (`ollama_limit`). **Never a turn of the conversation**: its session,
  parts and spending are untouched and nothing is kept. The card (one a
  chat, `Chat::draft`, never kept; drawn over the plan's) says
  "Drafting a task with <model>…" with Cancel; why it failed (the
  provider's words, or `draft::read`'s) with Dismiss and Try again; or
  the draft: title, summary, subtasks, "Description: N lines" (a click
  shows it as an answer's Markdown, prepared once), Discard at the left,
  Add to task… and Create task at the right, and under it "Asks <model>
  once; nothing is added to the chat." Dropping the card (Cancel,
  Discard, Dismiss, its chat closed or left) sets the flag the asking
  looks at, which ends its program. **Create task**
  (`AssistantEvent::CreateTask` → `Sidebar::create_from_draft`) makes
  the task with the next number, in no epic, its subtasks numbered on
  and kept in the same write, a note in its discussion by the model's
  label, "Drafted from the chat “<title>”.", with the chat's kept id,
  and shows its tab. **Add to task…** opens the menu's second step at
  the button (the task shown in the editor first); a task chosen
  (`AddDraftToTask` → `add_draft_to`) gets a finding by the model's
  label, `as_entry_text`, and, unless it is a subtask, the draft's
  subtasks as its own (a subtask has them in the finding only). The
  model is not asked again with `prompt(…, Some(task))` for a tighter
  addition. The card goes when the workspace answers Ok
  (`draft_saved`, by the chat's kept id); a refusal (tasks not known
  yet) keeps the draft and says why on it. Its buttons note where they
  were painted (`draft_button`: `cancel`, `retry`, `dismiss`,
  `discard`, `add`, `create`, `description`), which
  `tests/ui/issues.rs` (`drafted_from_the_chat`) clicks.
- **A picture is a file, not a view.** `Editor::load` sends a name that
  ends in png, jpg, jpeg, gif, webp, bmp, ico, tif or tiff to
  `load_picture`, which makes `Content::Image` on a background thread;
  so it is open once, follows renames, closes when deleted and is read
  again when it changes on disk. What is kept is a copy at most 2048
  pixels a side; `forget_picture` takes it out of the windows' store
  (`cx.drop_image`) when the file is closed or read again, or it stays
  there. One that can't be decoded is read as text (`load_text`). An
  SVG is text, previewed as a picture. A picture's body has the key context `Picture` and no
  input handler.
- **A preview follows the text of its file, not the disk.** It names
  the file by `FileId` and is made again on a background thread when
  the file's generation and revision are not the ones it was made of
  (`refresh_preview`, called as it is drawn), one at a time, the newest
  text winning. It closes with the file (`remove`). It opens in the
  pane to the right and leaves the keyboard in the file. A text that
  can't be read keeps what was shown, with a note under it.
- **A diagram is made into a picture on the preview's background thread**
  (`Diagrams::draw`, in `make`): the SVG from `model::mermaid`, then
  pixels by GPUI's own renderer (`cx.svg_renderer()`, which knows the
  system's fonts), at twice its size, at most 8 million pixels. A
  diagram that is the same, in the same theme, is taken from the last
  text, not made again, so typing elsewhere costs nothing; those no
  longer shown, and all of a preview's when it closes, are taken out of
  the windows' store (`cx.drop_image`). A preview made for the other
  theme is made again when drawn (`made_dark`). The renderer is fed
  every start of a diagram as it is typed, and a release build ends on
  a panic: `every_start_of_a_diagram_is_read` is to be kept passing.
- **An SVG is text, and its preview is a picture.** It opens as text
  and is edited as any; Open Preview (`Kind::Svg`) draws it in the pane
  to the right, made again as it is typed, as the other previews are.
  The picture is made on the preview's background thread (`draw_svg`):
  its size is read first by `model::svg` (GPUI keeps the size of what
  it parses to itself and caps only each side, at 8192), then GPUI's
  renderer (`cx.svg_renderer()`, which knows the system's fonts) draws
  it at twice that size, or fewer pixels for a large one; never
  `svg().path` or `svg().data`, which draw a mask in one colour. It is
  kept by `Diagrams` (`picture`, by the text alone, whatever the
  theme), so a picture no longer shown, or of a preview closed, is
  taken out of the windows' store. A text that can't be drawn gives
  back nothing, so the last picture stays, with why under it. It is
  drawn as large as it is (zoomed) or as wide as the pane, its sides in
  proportion, at most 8192 tall, and has no line, so it does not follow
  the caret. The renderer is fed every start of an SVG:
  `every_start_of_an_svg_is_read` (model) and
  `every_start_of_an_svg_is_drawn` (`cargo test --lib svg`) are to be
  kept passing.
- **A preview is a `list`, one per tab (`Tab::list`)**, so each pane
  scrolls by itself. When it is made again, the lists are told only
  which items changed (`remeasure_items`, or `splice` when the count
  changed), never `reset`, which would scroll back to the top at every
  key; except for the first text, where a splice at the top would push
  the list to its end. So is its selection, one per tab (`Tab::marked`,
  by item, piece and byte; `Tab::spots` where its texts were painted,
  emptied in `render_preview`): when it is made again, one wholly
  before or after the items that changed stays (moved with the items
  after them), any other goes (`kept_selection`).
- **A preview follows its text's tab, not its own scroll**
  (`follow_previews`, called at the top of `Editor::render`). The tab
  of the file looked at (the active pane's, or the first that shows it)
  keeps the caret's line and the top line its previews last followed
  (`Tab::followed`); when the caret's line changes, the previews go to
  it, and when only the top line changes (a scroll), to that. A caret
  followed leaves the top line to be taken as it is in the next frame,
  or the text scrolling to show the caret would be followed instead.
  Each tab of the preview gets a `Follow` and scrolls its list as it is
  drawn (`scroll_to_followed`): the item the line is in (each item
  knows the line it starts at, `Preview::starts`, made with the items
  off the UI thread, never part of their hashes) to the top, then, once
  measured, a frame later (it draws itself again), as far into it as
  the line is into the item's lines. Nothing happens while neither line
  changes, so the preview can be scrolled by hand in between. Opening
  a preview follows the top line at once.
- **The Open Preview button is always there**, after the tabs, the
  only button of the row, in every pane (`RowButton::Preview`); where the shown
  file can't be previewed (`can_preview`), or nothing is shown, it is
  greyed out, with no hover, and a click does nothing. The row of tabs is
  one button narrower for it in every pane.
- **The marks beside the lines are against what is staged, and against the
  buffer, not the file on disk.** They are worked out on a background
  thread when a shown file's `revision` is not the one they are for
  (`mark_changes`, called as the file is drawn). A result is dropped
  unless the file's generation and staged text are still the same:
  revisions start over when a file is read again. "Nothing to compare
  with" is a settled state, or git would be asked at every frame. Added
  and modified lines are both green (the owner's choice); the model still
  tells them apart.
- **The editor asks git through one queue (`ask_git`)**, one process at a
  time: staged texts and comparisons. It is fed when a file is read or
  renamed and when `Sidebar::refresh_git` is done (`git_changed`,
  `refresh_diffs`). The sidebar's own questions are apart.
- The strip for a changed line is in the fold-mark strip's left edge; the
  gutter is no wider for it. The fold mark has a hitbox only for the
  cursor; clicks are still taken by position (`fold_mark_at`).
- "Open File" in the header of a comparison is clicked by position in
  `tests/ui/changes.rs` (`DIFF_OPEN_WIDTH`, `DIFF_OPEN_RIGHT`), and the
  git rows there too.
- **An SVG is drawn as a mask in one colour.** The colour has to be set on
  the svg itself (`icons::icon`), from the theme; it does not take the
  colour of the text around it, and colours inside the file are ignored.
  Icons differ by shape; no `<text>` in an SVG. They are asked for by a
  static path (`svg().path`), not `svg().data`, which copies and hashes
  the bytes each time a row is drawn.
- **The app must be given `Assets`** in both `main.rs` (`with_assets`) and
  the UI test's harness, or nothing is drawn where an icon should be and
  nothing fails. A new `FileIcon` needs `FileIcon::ALL`,
  `icons::icon_path`, the file in `ICONS` and `theme::icon_color`. Icons
  are in the tree only, not in the row of tabs.
- **The buttons above the tree are clicked by position** in
  `tests/ui/tree.rs` (`layout::tree_button_center`), and act on the click,
  not the press, which is what closes a name field that is open. They
  make things where `Sidebar::new_item_target` says, which reads the
  tree's rows, never the disk.
- Remove Folder from Workspace on the empty part of the sidebar takes out
  the folder of the selected row, or the only one (`folder_to_remove`);
  with several and nothing selected the item is not there.
- **The terminals, tabs and zoom of a workspace are remembered in the
  app's own folder, never in the `.norma-workspace` file.** Only
  `main.rs` says where (`use_sessions`), so the UI test never reads or
  writes what is remembered for whoever runs it; without it, terminals
  stay when something else is opened, and so does the zoom (the tabs
  close).
- **What is kept for what is open is kept under its project, or under
  No project's key; never under its folders** (`ui/projects.rs`). The
  workspace holds the projects (`Workspace::projects`) and the one open
  (`project: Option<ProjectId>`, `None` is No project); the sessions,
  the conversations and the tasks are kept for `Key::project(&id)` or
  `Key::no_project()` (`Workspace::key`). **A window starts in No
  project**, which has no folders; `main.rs` enters it given nothing on
  the command line (`switch_project(None)`), and so does `open_paths`
  when what it was given opens nothing, so what was left open there
  comes back. **Nothing is remembered for No project until it, or a
  project, has been entered** (`entered`, in `session_to_save`), or what
  was kept for it would be replaced before it was read; so files opened
  in a window not entered yet are not remembered for No project. Every opening finds or makes a project and
  enters it through `enter_place` (`leave_session`, `close_folders`,
  the project's folders and workspace file, `enter_session`): folders
  opened (`open_folders`, the command line, Open Recent) are the project
  of exactly those folders, in any order, or a new one named after the
  first (`Projects::for_folders`); a workspace file is the project made
  of it, or a new one, its folders made those the file lists
  (`for_workspace_file`); `switch_project(Some(id))` opens a project by
  its id, `switch_project(None)` No project. **Adding or removing a
  folder changes the project's folders, never the key**
  (`folders_are_the_projects`, from `add_folders` and the sidebar's
  `FoldersChanged`): nothing is copied, nothing is left behind. With
  every folder removed the project keeps the ones it had, so that it is
  found by them again. Folders
  added in No project are opened as their project, the files open
  staying open. Save Workspace makes the file the project's
  (`set_workspace_file`), so opening the file opens the same project; a
  project with a file is opened as that workspace; in No project Save
  Workspace is refused ("There is no project to save…"). **Nothing is found,
  made or opened until the kept projects have been read**
  (`when_projects_known` holds what is asked meanwhile), or a project
  would be made twice. Only `main.rs` says where they are kept
  (`use_projects`, `projects.json` beside the settings, called after
  `use_recent`); the first time, with no such file, the first projects
  are made of what was opened lately (`from_recent`). Without it (the
  UI test, mostly) they are kept in memory while the app runs, made as
  folders are opened, the same rule. **A project not yet adopted takes
  over, once, what was kept for its folders or its workspace file
  before there were projects** (`projects::to_adopt`, `adopt`, on
  `enter_session`'s background task, after what was left is saved and
  before anything of the project is read); meanwhile the assistant and
  the tasks are told no key (`told_key`, `adopting`), so nothing is read
  or written under it first, and `Project::adopted` is set only if every
  copy went well (one that failed is tried again the next time, and
  says nothing). In No project Claude Code and Codex work in
  `projects::scratch` beside the projects (made on a background thread
  by `use_projects`; with no projects file there is none, and they say
  to open a folder), and the orchestrator refuses in plain words ("The
  orchestrator works in a project: open a folder first.", `why_not`).
  The switcher is `switcher.rs`.
- **Opening something else (`open_folders`, `open_workspace`,
  `switch_project`, folders added in No project) leaves one session and
  enters another**:
  `leave_session` takes what to remember (before `close_folders` closes
  the tabs) and ends the terminals, `enter_session` saves the old and
  reads the new on one background task, waits for the editor's writes
  to be done (a file of the old one still closing would otherwise take
  a tab brought back for the same path), then sets the zoom and brings
  back the tabs and the terminals. Adding or removing a folder and
  saving the workspace keep what is open and the key. While
  `restoring`, nothing is saved, and only a change (a terminal or tab
  closed, `none_counts`) may save "nothing", or a remembered session is
  erased before it is read.
- **What is remembered is saved on `TerminalEvent::Changed`, not on the
  panel's `notify`**, which fires on every byte a shell writes; and
  when the editor's `layout_mark` (panes, tabs, the one shown, the
  active pane, the zoom) is not what it was when the editor last
  notified, not at every key: a caret or scroll position is taken only
  when something is saved for another reason, or left, or quit. The
  quit hook and `may_close` save synchronously; the panel keeps what it
  had (`at_quit`) because its shells are dropped in its own quit hook.
- **Tabs are brought back by path, through the editor's own opening**
  (`Editor::restore`): each file is open once (one already open is
  used as it is), read on a background thread by `load`; panes with no
  tabs are used again first, so the one with the keyboard keeps its
  focus handle; tabs still open (a file that could not be saved) stay,
  in panes after those brought back. The selection is set at once and
  brought inside the text when it is read (`clamp_selections`); the
  folds wait in `Tab::refold` until then (only lines that can still be
  folded), and the top line in `Tab::top` until the tab is next drawn
  (`render_rows`, by `Rows`, at the height of now). What is remembered
  of a tab not read or drawn yet is what waits in it. Nothing of it is
  a place for Back, and the keyboard goes to the active pane only if
  it was in the text. A preview is made again for the file
  (`preview_of`); a comparison is not remembered.
- **Restoring does not go through `show`**: it keeps numbers, sets
  `active` and `open` once, and takes no keyboard. A panel that was hidden
  keeps its terminals `waiting` until first shown.
- **The name of a terminal is typed in the panel's header, outside
  `Terminal` and `Editor`**, in the sidebar's key context `NameInput`. A
  click in the field must not reach the tab (`stop_propagation`), or the
  terminal takes the keyboard back. The first tab of the panel and the
  items of its menu are clicked by position in `tests/ui/terminals.rs`.
- **The app's icon is set as the app starts** (`app::show_in_dock`, from
  `main.rs` only), since there is no bundle to take it from.
- **Only `main.rs` lets the assistant start what is installed**
  (`use_agents`): the user's own Claude Code and Codex, and their
  Ollama. Without it all count as not there, so the UI test never
  starts any; it runs a shell script as Claude Code
  (`set_claude_program`) and another as Codex (`set_codex_program`),
  and a server of its own as Ollama (`set_ollama_host`), or feeds
  events with no provider at all (`hear`).
- **Which providers are set up is looked for only where `main.rs` lets
  the panel start what is installed** (`use_installed`, on a background
  thread, after `shell_path`): Claude Code and Codex by their programs
  (never started), Ollama by its server answering. A missing Claude Code
  or Codex is looked for again as the menu of models or a sheet opens,
  Ollama as its models are asked; Check again looks at all three. The UI
  test never looks: every provider stays `Unknown`, taken as there, so
  nothing clicked by position moves, and only `set_presence` makes one
  `Missing` (`tests/ui/providers.rs`). Never derive "not there" from
  `installed` or from `Offers::Failed`.
- **The sheets of MCP servers, the orchestration and the profile are
  the sections of one popup, Setup** (`assistant/setup.rs`). Its row is the last of the
  list of sessions, under Agents and a line (`render_setup_entry`,
  drawn by `render_agents`; `SETUP_ENTRY_HEIGHT`, through
  `sessions_height`; Norma's mark, SETUP and how many providers are set
  up, `setup_status`, known without asking anything); a click opens the
  popup on the section shown last (MCP Servers at first; Profile with no
  provider set up) and, while it is open, puts it away. **The popup is
  drawn by the workspace at its root** (`Workspace::render` →
  `AssistantPanel::render_setup`, a `deferred` of priority 1, whose
  listeners are the panel's, as the sessions' are), over a cover of the
  whole window (`theme.cover`) that puts it away when pressed, centered
  and kept 24 from the window's edges, at most 760 by 680
  (`setup_content`, the one place that works out where the sheet goes,
  for drawing and the tests): the list of sections at its left
  (`setup_section_center`, `SETUP_SECTION_HEIGHT`; MCP Servers and
  Orchestration greyed with no provider), the sheet of the one shown at
  its right, drawn as it always was. Which section is shown is which
  sheet is open (`setup_section`: opening one puts the others away, so
  only one at a time, and notes it as shown last, `setup_last`, `/mcp`
  too), so a section's own opening still does what it
  did: MCP Servers starts the sheet's Claude Code, which ends as the
  popup closes or another section is shown; Orchestration asks for the
  models; Profile for the accounts and the limits. A section clicked
  while it is shown does nothing (its Claude Code is not started anew).
  **It is not the conversation's**: another conversation shown leaves
  it open, and gives its keyboard back to the sheet if the message took
  it, as it does from whatever took it (Go to File, the terminal:
  nothing under the cover can be clicked). The conversation
  is drawn under it as ever, so a card that asks Allow or Deny is there
  once it is put away. Escape, the sheet's ×, a press on the cover and
  `leave` put it away and give the keyboard back to the message; Find
  in Chat does too, and a change of folder (`set_place`) puts MCP
  Servers away. The sheets keep
  their key contexts (`ServersFilter`, `ServerForm`,
  `OrchestrationSheet`, `ProfileSheet`). The row, the sections and the
  sheets' rows are clicked by position in `tests/ui/` (`setup::row`,
  `setup::open`, `setup::sheet` in `tests/ui/setup.rs`).
- **The profile is a sheet like the servers', and signed out is not
  missing** (`assistant/profile.rs`), Setup's section Profile. Unlike
  MCP Servers and Orchestration it is there with no provider set up,
  when it says so. Its rows are Claude Code, Codex
  and Ollama, always all three (`profile_rows`): not installed, signed
  out, signed in and how, or not known; Ollama running with how many
  models, or not. Under Claude Code's and Codex's rows are their
  limits (`ProfileRow::limits`, from `usage`, asked as the sheet opens
  and by Check again): each window as its provider names it, the
  percent used, a bar (warning from 75%, error from 90%) and when it
  resets, stacked so a narrow panel cuts only the texts; or why there
  are none (`limits_note`). The rows grow with them, so nothing under
  a row is clicked by position. Its key context `ProfileSheet` swallows what edits the
  message or the file; it is put away as Setup is. **Whether a provider is signed
  in is kept apart from whether it is set up** (`accounts`, not
  `presences`): one signed out is still offered everywhere, a run still
  goes to it, and only the heading of its models in the menu of models
  says "signed out · see Profile", its models greyed but chosen as
  before; no row of the menu is added or taken away. It is asked only
  where `main.rs` lets the panel start what is installed
  (`look_for_accounts`, on a background thread, one asking at a time):
  as the app starts, as the menu of models or a sheet asks for models
  (`ask_models`), as the profile opens and by its Check again. The UI
  test never asks: both stay `Unknown`, taken as signed in, and only
  `set_signed` says otherwise. The email is drawn and written nowhere.
  **The limits are asked the same way but less often**
  (`look_for_usage`, `usage.rs`): as the profile opens, by Check
  again and by `/status`, never as the menu of models
  opens nor as the app starts, since each asking starts a Claude Code
  (its `/usage`, no turn, no MCP servers, no tools, no session kept)
  and a `codex app-server` in the temp folder. The UI test never asks:
  only `set_usage` says them.
- **A provider that is missing is not offered**: not in the menu of
  models, the menus of the orchestration sheet's places, its side
  (`orchestration_sides`), its row under RUNNING AT ONCE (Ollama's
  CONTEXT and TIME LIMIT with it; Codex's only where `codex_listed`), nor a segment of the servers sheet's
  switch of providers (`servers_providers`; with Claude Code missing the sheet
  opens on Ollama's and starts nothing). A conversation in which nothing
  was said goes to the first that is there (Claude Code, Codex, Ollama:
  `first_provider`).
- **With no provider set up at all** the panel says what to install in
  place of the welcome (the message stays where it is), and Send, Enter,
  the menu of models, Effort, Subagents, Setup's MCP Servers and Orchestration,
  `/orchestrate`, `/mcp`, Add to Chat (Chat menu, Cmd/Ctrl+L, the menu of
  the text) do nothing, greyed where drawn. The workspace hears it from
  the panel (`tell_no_assistant`) and makes the menus again only when it
  changes (`MenuState::no_assistant`). History, Find in Chat, Search All
  Chats and Export stay: they only read what was kept.
- **A block that scrolls sideways inside a `list`** (a code block or a
  table of a preview or of an answer) **is a flex row whose child is
  `flex_none`**: laid out as a block, the text is cut to the width and
  GPUI's scroll maximum is 0. Each has an id of its own (`("code", n)`,
  `("table", n)`) and `restrict_scroll_to_axis`, so a vertical wheel
  scrolls the document. In a test the wheel reaches an element only
  after a free mouse move (`mouse_move_free`), not `mouse_move`, which
  holds the button.
- **Codex is a third provider, `Provider::Codex`**, a conversation's
  (`Provider::CHAT`) and, only where the user chose one of its models
  for a place of the setup, a run's worker. `Provider::ALL` stays the
  two; the Norma side's RUNNING AT ONCE lists the rows by name
  (`orchestration_at_once_rows`: Claude Code, "Codex tasks" where
  `codex_listed`, then Ollama), Codex's the only limit Norma puts on Codex:
  its own conversations are not limited. The servers' menu of
  providers is in the order of the names, Claude Code, Codex (only
  where `codex_listed`), Ollama. A Codex worker is started by the
  run with `Options::codex_program` (a stand-in for tests; the run's
  own `program` is Claude Code's), in the task's copy, never given
  `writes` or `tools`; Norma sets neither its approvals nor its
  sandbox, so under the user's own settings everything it asks is
  passed up (`answers_itself` is false for it), and its time is not
  limited. A model of Codex's chosen in a conversation with
  the orchestrator opens a new conversation. It works
  in the open folder (`needs_folder`), is started by the first message,
  and its models are asked, of one started in the temp folder and
  ended at once, when the menu of models opens (`ask_codex`). **Its
  section of the menu is there only where it may be asked**
  (`codex_listed`: installed, or a stand-in), between Claude Code's and
  Ollama's: the providers are in the order of their names
  (`Provider::CHAT`), so with Ollama there its note or models are the
  rows at the bottom (`tests/ui/codex.rs` sets Ollama missing to click
  Codex's from there). A model's levels of effort are offered as Claude
  Code's are, and told with each turn. What a question shows is the
  question's own tool, which replaces what the card showed of the use
  (Codex asks apart from using), so what is allowed is what is
  shown.
- **Claude Code is started by the first message, never by opening a
  folder, the panel or the menu of models**; and, the one exception,
  by showing Setup's MCP Servers (its row opens on it the first time,
  and `/mcp`), which starts one in the folder with nothing said to it
  and ends it as the popup closes or another section is shown (the
  owner's choice: the folder's hooks and its own servers run then). It runs with the folder's
  own settings and hooks, as `claude -p` does, with no question about
  trusting the folder. The models and the commands are asked of one
  started in the temp folder and ended at once (`claude::offered`):
  when the menu of models opens, or a slash is typed at the start of a
  message to Claude Code.
- The chat model menu sorts display names alphabetically within each
  provider, including older models when expanded, and the providers by
  name: Claude Code, Codex, Ollama (`Provider::CHAT`). Provider defaults
  and orchestration choices keep the provider's original order.
- **The menu of commands is read from the message as it is drawn**
  (`suggestions`, through `slash::typed`), never kept open or shut by
  what happened: however the text changed, it follows. Only the row
  chosen and that Escape put it away (until the message changes,
  `refresh_commands`) are kept, in the chat's `Suggesting`. For Codex
  the commands are Norma's own (`slash::codex`), known without asking,
  and carried out by the panel in `send` before anything else, during a
  turn too (`local_command`): nothing is sent, no turn begins. For
  Claude Code the commands are what Claude Code said (`Event::Commands`, from its
  answer to `initialize` and `commands_changed`): a conversation's
  own, started in the folder, stands over what the probe in the temp
  folder said, which knows no folder's commands; leaving forgets them.
  A command is sent as the message is, as it was typed (an alias
  too): Claude Code runs it and answers in words, which are drawn as
  any answer. While the menu shows commands the field's key context
  is `AssistantInput CommandMenu`, whose Up, Down, Tab, Enter and
  Escape (bound after the message's, so they win) choose, put in,
  put in and send if it takes nothing more (`hint` empty) or was
  typed in full (`/advisor`, `/cost`), and put it away; with only a note shown the keys are the message's. The
  menu is `deferred`, absolute over the box of the message, so it
  takes no room; its rows (`uniform_list`, `MENU_ROW_HEIGHT` tall,
  at most `COMMAND_ROWS` in view) are clicked by position in
  `tests/ui/assistant.rs` (`command_row`). Not in `menu_is_open`:
  the workspace's cover would swallow clicks in the message. Ollama
  takes no commands, so it has no menu.
- **A tool runs only if Claude Code's own settings allow it, the user
  clicked Allow or Allow all, or a run answered it for a task's copy**
  (`orchestration::run::answers_itself`, below): `--permission-prompt-tool
  stdio` is always passed, never a flag or permission mode that skips
  permissions. A request nothing here answers is refused with an
  error, or Claude Code waits on it for ever. Allow hands back the
  input as it was asked (`updatedInput`).
- **Allow all is the panel answering, not a flag.** On a card that asks
  (not one of what may hold secrets) a line over the question, "Or
  every tool in this folder, without asking", has the button
  (`allow-all-tools`); a line of its own, so Deny and Allow stay where
  they are clicked. It allows that request and puts every folder of
  the project (No project's scratch folder) in `agent::Leave`'s `all`
  (`allow_all`); from then on every `Asked` in the folder a
  conversation works in, of either provider and every conversation, is
  answered Allow by the panel as it is heard (`heard`, through
  `Leave::covers`, which is never true of `Asks::Secret`): the card is
  made as any other and marked Allowed, then Done when the tool
  answers, so what ran is still shown. Questions already waiting in
  the other conversations are answered then too, but for secrets.
  While it is on, a mark beside Send says "All tools allowed ×"
  (`render_allowing_all`); a click on it turns it off
  (`stop_allowing_all`). It is forgotten with the rest of `Leave` when
  something else is opened (`leave`), follows the project's folders
  (`set_place` stops it for those taken out and gives it to those
  added while it is on), and is written nowhere. What it
  answers is allowed that once (`Session::allow_by_all`): an Ollama
  tool is not given its own leave by it, so turning it off has every
  tool ask again. For Claude Code it covers everything Claude Code
  asks about: Bash, edits, writes, web fetches, MCP tools, and files
  that may hold secrets too (Claude Code's questions are all
  `Asks::Once`; only Ollama's are told to be secrets).
- **A model of Ollama's looks at the open folder only through
  `agent/files.rs`, and each of its tools is asked about first, once
  for the folder**, even though it changes nothing: what is in the
  folder is sent to a model. Allow lets that tool (List, Read or
  Search) be used in that folder by every conversation without asking
  again (`agent::Leave`, the panel's, given to each session in its
  `Options`), until something else is opened (`leave` forgets it) or
  the app is quit; it is written nowhere. A Deny is for the one use.
  **What may hold secrets is asked about each time, whatever was
  answered before** (`Asks::Secret`): told by name alone
  (`files::is_secret`: `.env` and its kin, keys, `.ssh`, names with
  "secret" or "credential" in them), of the path as it was asked for
  and as it is with its links followed. Its card warns against
  allowing, and Deny is the button that stands out; the warning is on a
  line of its own, so the buttons stay where they are clicked. A search
  of a folder passes such files over and says how many, or one leave
  to search would send them all. The path
  is followed through its links before it is asked (`files::prepare`),
  so what is shown, in full, is what is read; one that ends outside the
  folder is refused without asking. Every call the model makes is
  answered in what is said to it next (allowed, refused, stopped or
  failed), or the server refuses the conversation. The turn's thread
  waits for the answer with no connection open, so `stop` wakes it. A
  model that says it uses no tools is asked again without them and not
  offered them again (`without_tools`), and is told it can't look.
- **A change to a file by a model of Ollama's is asked about each
  time** (`Call::asks`: `Asks::Once`, never kept for the folder;
  `Asks::Secret` for what may hold secrets), and the tools that make
  one are offered and run only with `Options::writes`, which nothing
  sets but a run; without it there is no such tool ("There is no tool
  called edit_file"). The model is told it may change files only then
  (`system`). A change is shown in the shape of Claude Code's Write
  and Edit (`file_path`, `content`; `old_string`, `new_string`; Create
  as Write), so its card shows all of the text, an edit as what goes
  and what comes. A new file's path has no `..`; the part of it that
  is there is followed through its links and must stay inside.
- **A run's tasks never work in the user's folder**, but each in a
  copy (`orchestration::room`): a git work tree kept in the app's own
  folder, never inside the open one, so the tree and the watcher see
  nothing of it. Making one changes nothing of the user's: no stash,
  branch or commit is kept, and none of the repository's hooks runs.
  What git keeps of a copy under `.git/worktrees/norma-…` is no news to
  the sidebar (`is_status_file`, `git::RUN_COPY`), or each task's
  `git add` would have git asked again. Of what git ignores, only the
  files a task names in its plan (`Task::files`, through `Copy::named`)
  go from a copy into a patch and the changes (`git add --force`);
  never a folder, never anything else, so `target/` stays behind.
- **A run's workers die with its session, at once** (`Run::drop` drops
  them, held in `Workers` where it reaches them, before telling the
  thread to end): closing a conversation or quitting must not leave a
  Claude Code working in a copy; one started while the session was
  being dropped is dropped as it is started (`hire`, under the
  workers' lock). A worker is known by its own number,
  never by its task (a task tried again keeps its id), and is let go
  as its end is taken; news of one no longer known is passed over. A
  copy is named by the task's place and try (`tN-M`), never its id.
- **A run answers only what touches a task's copy** (`answers_itself`):
  every tool of Ollama's (they reach nothing outside the folder they
  are given), and of Claude Code's only `Read`, `Edit`, `Write` (and
  `MultiEdit`) whose `file_path`, written in full with no `..`, is in
  the copy once its links are followed (`inside`; a link that leads
  nowhere is not taken); never what may hold secrets, which is passed
  up as `Asks::Secret`, nor anything through `.git` (a copy's `.git`
  names the repository Norma's own git runs in it with). Everything else (Bash above all) is
  asked of the user under a key of the run's own (`orchestrator-ask-N`,
  mapped back to the worker and its request), answered or allowed by
  all as asked, and withdrawn if the worker ends first. A refusal ends
  the task, not tried again. The planner's questions are all passed
  up. A task's worker is given a `Leave` of its own, never the user's.
- **What is allowed is what is shown.** While a card asks it shows the
  path in full and all the tool was given (`ToolCard::asked`), in a box
  that scrolls when it is long; only afterwards is it cut. In its head a
  path is said from the open folder on and cut at its start, so the name
  of the file is always there. A tool whose input has a field that is
  not drawn is shown whole, as JSON (`agent::tool`).
- **Tools that come one after another are a run, and a run is drawn
  as one thing** (`Chat::tool_view`, the one place that says what a
  tool's part draws; `render_part`, `pieces_of` and `drawn_tools` all
  ask it). The parts stay as they are, a `Part::Tool` each: only the
  drawing differs. While the run is the last thing of a turn under way
  (an answer with no words yet is nothing), only its latest card is
  drawn, each new tool taking the place of the one before; the card
  opens as before. Once words came after it, or its turn is over, the
  run is a line of names, each with a small mark (a tick for done, a
  cross for failed, denied, stopped or not answered, none while it
  runs), drawn by the first part of the run; a click on the line shows
  the cards under it and puts them away again (`toggle_run`,
  `Chat::open_runs`, by the part the run starts at, kept nowhere). **A
  card that asks is always drawn**, wherever it is in its run. A part
  that draws nothing takes no room, not even the row's padding. The
  run is measured again when something is added after it (`push`,
  `remeasure_run_before`), when the answer after it gets its first
  words, when a turn begins or ends (`Chat::begin`, `Chat::end`), and
  when it is opened or shut. Blanks a model says between two tools do
  not part them (`run_of`), and are not drawn.
- **The agents a model starts are heard, not asked for.** Claude Code
  says of each that it began (`task_started`, with `parent_task_id`
  when another agent started it), how far it has got (`task_progress`:
  the tokens of its last call), and that it is over (`task_updated`,
  `task_notification`); only tasks of the type `local_agent` are
  agents (a command left running is a task too). `Wire` makes
  `Event::AgentStarted`, `AgentProgress`, `AgentModel`, `AgentEnded`
  (and, of the orchestrator's workers only, `AgentNext`)
  and `AgentsLive` of them, and each `Chat` keeps an
  `agent::agents::Agents`, fed every event at the top of `heard`. What
  a subagent is told, says and does is heard wrapped
  (`Event::Subagent`) and kept by the conversation, by tool
  (`Chat::agent_said`), never fed to `Agents`; of the model's own
  events it gives only the model it runs on and what its tools
  answered (for a card that asked here). The time of an agent is counted by the executor's clock
  from when it was heard to begin, as a turn's is.
- **A conversation is active while its turn is under way or an agent
  of it still works** (`Chat::active`: `busy` or a live agent), which
  is what the dot on its tab, the ticker (`keep_ticking`), the line
  over the message and the lists of agents go by; `busy` alone still
  says whether a message can be sent. A background agent outlives its
  turn: the turn's end stops only the agents the model waited for
  (`Agents::turn_ended`), leaves a question asking while one in the
  background may have asked it, and once nothing is left at work the
  agents are forgotten and such a question settled (`tidy_agents`,
  after every batch heard). **A turn the provider begins by itself**
  (a `Started` with no turn under way: a background agent is done and
  Claude Code goes on) begins a turn here, so its end is taken and
  kept. Stop with no turn under way interrupts all the same, which is
  what ends the agents in the background (Claude Code kills them on
  `interrupt`, between turns too); the button that sends is Stop then
  while there is nothing to send. Wherever a `Session` is dropped the
  agents go with it.
- **The agents at work are listed in two places**
  (`agent_lines`: for each active conversation, in the order of the
  tabs, its model, then its agents as a tree): Agents, at the bottom
  of the list of sessions, under a line, and over a line and Setup (`render_agents`; shut as the
  app starts, its heading says how many are at work), lists every
  conversation; the menu of the button that counts them, the first of
  those at the right of the row under the message, lists only the
  conversation shown (`agent_lines(Some(id))`; `active_agents` counts
  them, `all_active_agents` all), and the button is there only while
  any of those is at work (`render_agents_button`; the menu is the
  panel's `Menu`, of the kind `Agents`, so the workspace's cover
  closes it). A click chooses a row; a double click
  (`ClickEvent::click_count`) on a model shows its conversation, on an
  agent its own tab. **A right click on an agent of the
  orchestrator's that is at work opens a menu of what can be done to
  it alone** (`open_agent_menu`, the panel's `Menu` of the kind
  `Agent(id)`, so the workspace's cover closes it; it opens upwards
  from the click, its rows `MENU_ROW_HEIGHT` tall, clicked by position
  in `tests/ui/orchestrating.rs`, `click_agent_item`): View (the
  agent's own tab, as a double click opens it), Stop, and Stop
  and give to the model named, only where `Agent::next` names one
  (`agent_can_stop`: the conversation is the orchestrator's, the
  agent is running and under no other). It is put away once the agent
  is no longer at work (`drop_stale_agent_menu`, as the panel is
  drawn). Claude Code's own agents have no menu. Under the list's last row are
  a line, Setup's row and `AGENTS_BOTTOM_PADDING` (14 at the default, through
  `sessions_height`): `AGENTS_BOTTOM` in all, which the tests click from. An agent that is
  done stays listed, ticked, until its conversation is no longer
  active. The heading and the rows are clicked by position from the
  bottom of the window in `tests/ui/agents.rs` (`AGENT_ROW_HEIGHT`,
  `AGENTS_HEADING_HEIGHT`, `AGENTS_BOTTOM`), and the button from the right end of the
  row, left of Stop.
- **A tab may show an agent's conversation** (`Chat::agent_of`: the
  parent's `ChatId`, the tool's id, whether it is live). It is made by
  replaying the parent's `agent_said` and fed as more is heard
  (`heard_from_agent`). It is read only: no session, and in place of
  the message a note ("An agent of … · read only") in the key context
  `AssistantInput`, which swallows what edits and takes Copy. It is
  never kept (`kept_form`), listed, counted, exported, or given agents
  of its own; nothing it hears starts a turn. It goes after its parent
  and the parent's other agent tabs, with the agent's mark
  (`icons::SUBAGENT`, `working` while live, `idle` after) in place of
  the dot. While its agent is live its tools are drawn as a turn under
  way; once not, a tool still running is marked stopped. It closes
  with its parent (`remove_chat`, which `delete_saved` shares) and on
  `leave`; closing it does nothing to the agent.
- **How hard a model thinks is the conversation's, told to Claude
  Code**: `--effort` as it is started, `apply_flag_settings` with
  `effortLevel` once it runs (`null` for as it has it set), never
  written to the user's settings. Only the levels the model lists
  (`Model::efforts`, from `supportedEffortLevels`) are offered: Claude
  Code takes any other without a word. The button is after the
  model's, so where it is depends on the model's name (the test finds
  it by clicking along the row); it is not there for a model that
  takes none, nor for Ollama. Kept with the conversation
  (`chats::Chat::effort`), and new conversations start with the one
  chosen last.
- **The MCP servers are their provider's (Claude Code's or Codex's),
  asked and changed through it, never run here; what is configured is
  written only by the provider's own program** (`agent/server_config.rs`:
  `claude mcp add/remove`, `codex mcp add/remove`), never by Norma
  writing a file of theirs. Setup's section MCP Servers, and `/mcp` typed to
  Claude Code (taken in `send`, before anything else, during a turn
  too, never sent: `is_servers_command`) or to Codex (`local_command`,
  which opens it on Codex's, `open_servers_on`, so no Claude Code is
  started) show its sheet in Setup's popup (`render_servers`). Nothing
  in the row under the message opens it. Its filter has the keyboard, in the key context
  `ServersFilter` (raw keys, as the palette's; what edits the message
  or the file is swallowed); Escape and × put it away and give the
  keyboard back to the message. At its head, left of the ×, a segmented
  switch has one segment for each provider of `servers_providers`
  (`choose_servers_provider`; no dropdown): Claude Code, Codex (only
  where `codex_listed`) and Ollama; the sheet opens on Claude Code,
  else on Codex where listed, else on Ollama. A line under the head
  (`SERVERS_ABOUT_HEIGHT`, 32 px, so it can wrap to two rows) says what
  the provider's servers are. **Ollama's empty state** is that line
  alone ("Ollama models get no MCP tools: Norma is not an MCP client."):
  no filter, no Add server, nothing started.
  **Add server** (greyed while a change or a removal is under way, and
  where the provider's servers are not listed) opens a form in place of
  the list, in the key context `ServerForm` (raw keys, as the filter's:
  Tab and Shift+Tab go from field to field, Enter adds, Escape puts it
  away; what edits the message or the file is swallowed): Name, a
  switch of how it is reached (Command, HTTP, and SSE for Claude Code
  alone), the fields that kind needs (Command and Arguments; URL;
  Environment and Headers, **one line each with the entries parted by
  `;`**, so a value with a `;` can't be entered; Codex's HTTP takes the
  name of a token variable in place of headers), and for Claude Code a
  Scope (local, project, user; local with a folder open, else user;
  Codex has none, its servers are for every folder). The values of
  Environment and Headers are drawn as `•••` once their field is left,
  and are in no state but the form's `TextField`s: dropping the form
  forgets them. Add runs `server_config::add` on a background thread
  (`add_server`; `check` is asked first and says what is wrong in plain
  words, with nothing run); on success the form goes, "Added <name>."
  is said, and the list is asked anew (`refresh_servers`: the sheet's
  own Claude Code is ended and started again, since a running one does
  not see what changed; Codex's servers are reloaded as Reconnect has
  it); on failure the program's words, with every value replaced by
  `•••`, are under the form, which stays filled. **Remove** is the last
  button of a row that `server_config::removable` allows (Claude Code's
  of scope local, project or user and not a plugin's; Codex's own;
  never claude.ai's connectors, a plugin's or what is managed; a
  local or project one only with the folder open), and asks on the row
  (`ask_remove_server`: "Remove x? Cancel / Remove") before it runs
  `server_config::remove`; nothing else is changed meanwhile, and the
  list is asked anew as after Add. The switch, Add server and the form's
  buttons are clicked where they were painted (`servers_spot`), as the
  plan card's are.
- **The setup of the orchestrator is a sheet like the servers'**
  (`assistant/orchestration.rs`), Setup's section Orchestration. Opening it asks the
  providers for their models (`ask_models`, as the menu of models
  does: a Claude Code in the temp folder, ended at once) and starts
  nothing else. Its key context `OrchestrationSheet` swallows what
  edits the message or the file; Escape puts the menu of models away,
  then the sheet; a press in the sheet puts the menu away. The menu of a
  place (`deferred`, at the click, the sheet's own, not in
  `menu_is_open`) lists None (default and fallback alike), then each
  provider's models (newer first) or why it has none; every row is
  `MENU_ROW_HEIGHT` tall. **A model that lists levels of effort
  (`Model::efforts`) does not close it**: the menu goes on to a second
  step in its place (`Choosing::effort_of`, `sheet_menu_rows`), a
  heading `<model> · effort`, Default effort and each level (for a
  subagent of Claude Code's only those `claude_agents::takes_agent_effort`
  takes, `efforts_for`); a row chosen there sets the place and closes
  it, Escape closes it with nothing changed. A model that lists none
  is set at once, as before. The model is ticked whatever its effort,
  a level only as it is. A button with an effort says it after the
  model's name (`Pick::label`: `Opus 5.5 · high`), and so do the rows
  the tests read (`orchestration_rows`, `norma_agent_rows`). A model not offered now is greyed on its
  button, named as it was when chosen. **A choice is kept as it is
  made, for the whole app; nothing is changed until what was kept has
  been read** (`SetupKept::loaded`), or a setup of one choice would
  replace it. Only `main.rs` says where it is kept
  (`use_orchestration`), so the UI test never reads or writes the
  user's (it uses a file of its own in the temp folder). The rows,
  their two buttons, − and +, and Reset are clicked by position in
  `tests/ui/orchestration.rs` (`WORK_ROW_HEIGHT`,
  `WORK_BUTTON_WIDTH`, `AT_ONCE_ROW_HEIGHT`…). Under RUNNING AT ONCE
  is TIME LIMIT, one row: the minutes a model of Ollama's is given
  for a task, − and + five at a time (`MINUTES_STEP`,
  `MINUTES_WIDTH`). Between the two is CONTEXT, a heading and one
  row as tall as theirs: what a model of Ollama's is given at once,
  − and + a size at a time (`context_below`, `context_above`), "auto"
  (as Ollama has it) under the smallest. In the test's window, 560
  tall, the rows of CONTEXT and TIME LIMIT and
  Reset are out of view until the sheet is scrolled to its end, so
  they are clicked from its bottom (`sheet_bottom()`, `context_step`
  over `minutes_step`); the rows over CONTEXT are clicked from the
  sheet's top, so it moved neither.
- **The sheet has three sides, Norma, Claude Code and Codex**, (the Claude Code
  side's intro ends in a link, How it works, which opens four lines under
  it, `CLAUDE_HOW`; shut, nothing under it moves) a switch in its
  head left of the × (`SheetSide`, `SIDE_SWITCH_WIDTH` each, 80, clicked by
  position in `tests/ui/orchestration.rs`, `side_button`); it opens on
  Norma, which is all that was there before, where it was. The Claude
  Code side is Claude Code's own way of handing out work, not Norma's
  runs: NORMA'S SUBAGENTS, On or Off (`set_claude_agents`, kept with
  the setup, so Reset turns it off), and a row for each of
  `claude_agents::norma_agents` with a button of its model, which opens
  the sheet's menu (`Choosing::which` is `None` for it): Inherit chat
  model, Not given (except for review), then Claude Code's models
  (`choose_agent_model`); these are the subagents' own, apart from the
  Norma side's places, which Claude Code can't run as they are (an
  Ollama model, a fallback tried after a failure); then THIS FOLDER and YOURS, the subagents of
  `.claude/agents/` and of the user's folder, read on a background
  thread each time the side is shown (the newest reading wins), a
  click opening the file in the editor (`AssistantEvent::Follow` with
  its path in full), a × at its right end, shown under the mouse,
  deleting it as the tree's Delete does (`AssistantEvent::DeleteAgent`
  → `Workspace::confirm_delete_agent`: asked first, to the Trash, its
  tab closed, then the list read again; `delete_agent` is the method
  behind the question); New agent, at the right of THIS FOLDER, greyed
  with no folder open, makes one (`claude_agents::new_file`) and opens
  it. Last, MODELS lists what Claude Code offers (not `default` or the
  older ones), each with its note and its levels of effort, as the
  Codex side lists Codex's (`render_offered_models`); it is under the
  rows clicked from the top, so its length moves none of them. **Only `main.rs` says where the user's are** (`use_claude_agents`,
  `~/.claude/agents`), so the UI test never reads them. **Norma's
  subagents are given only to a conversation of Claude Code's, as it is
  started** (`AssistantPanel::start`, `Options::agents`, `--agents`,
  after every other flag), while the setup says On: never to a run's
  workers, the probe that asks the models, or the servers sheet's. A
  change reaches a conversation only when its Claude Code is next
  started. The rows (`CLAUDE_AGENT_ROW_HEIGHT`), their buttons
  (`WORK_BUTTON_WIDTH`, at the right end) and On/Off
  (`AGENTS_TOGGLE_WIDTH`) are clicked from the sheet's top.
- **The Codex side has its own subagent switch and model choices**
  (`codex_agents`, `codex_agent_models`). Each role can inherit the
  chat model or use a specific Codex model. All except the reviewer can
  be omitted. New chats give Codex temporary TOML files for the selected
  roles (`Setup::codex_roles`, a `CodexRole` each: its model and, where
  chosen, `model_reasoning_effort`). Look and Review are read-only. A Codex given roles is also given `agents.max_concurrent_threads_per_session` 6 (`codex::AGENT_THREADS`; as it comes Codex refuses a fourth agent at once), unless the user's own `config.toml` sets that limit by either of its names (`codex::limits_agents`: given twice, Codex drops every role), and the request sent with each message (`codex_hint`) names the roles as agent types of `spawn_agent` and asks it to wait for every agent before its turn ends; no "tool" in that request, which the UI test's stand-in takes for a command. Review stays available with the
  chat model when the group is off. The task concurrency setting on the
  Norma side applies to orchestrated work.
  **The menu of a place on
  the Norma side has Codex's section** (`models_rows`; only where
  `codex_listed`, between Claude Code's and Ollama's, the providers by
  name, as the menu of models has them); a
  choice is a `Pick` kept as `{"provider":"codex",…}`, said `(not
  there)` while Codex does not offer it (`is_offered` takes Codex's
  models as its third; `Settings::codex`, `route`, `Schedule::new`).
  The agents' menu of the Claude Code side stays Claude Code's only
  (`set_agent_slot`). The rows are clicked from the sheet's top
  (`tests/ui/orchestration.rs`, `codex_side`).
- **The sheet has a Claude Code of its own** (`ServersSheet::session`,
  `start_servers`): started in the open folder as the sheet opens,
  with nothing said to it (no turn, no tokens), ended as the sheet is
  put away or another provider chosen, never a conversation's. In the
  folder because Claude Code keeps a server turned off for the folder
  it runs in (its own `~/.claude.json`, `disabledMcpServers`); with no
  folder open it is started in the temp folder and nothing can be
  changed (a note says so). It is asked with the control request
  `mcp_status`, keyed `norma-mcp-N` (`claude::SERVERS`); while any
  server is `pending` it is asked again after `SERVERS_AGAIN`, until
  `SERVERS_TIMEOUT` after the sheet opened or a server was changed (a
  connector may stay pending), and one that does not answer by then is
  said not to have (executor timers, which the UI test advances).
  **What Claude Code says of how a server is reached (`config`, which
  may hold a token) is never read**, and claude.ai's connectors never
  connected to (`neverConnected`) are left out, as its `/mcp` leaves
  them. A plugin's are under Plugins by `source`, not `scope`. For
  Codex the sheet has a `codex app-server` of its own
  (`Options::servers`), started in the open folder as it opens with an
  ephemeral thread and nothing said, ended as it is put away; its
  servers can be changed with no folder open (nothing is kept per
  folder).
- **A conversation with the orchestrator is one with
  `Provider::Orchestrator`** (`assistant/plan.rs`), never a provider
  switched under a conversation that said something: Orchestrator
  (Norma), the first row of the menu of models (`MenuRow::Orchestrator`; the menu
  opens upwards, so the rows the tests click from the bottom stay put),
  makes the conversation shown one, in place, unless it or an agent of
  it is at work (then a new one is opened); **chosen again in a
  conversation with the orchestrator, it turns it off** (the row then
  says so): that conversation is Claude Code's again, on the model that
  planned, in place; not while what a run changed (a file or more)
  waits to be applied or let go, which it says under the message
  (`APPLY_FIRST`), and while something is at work a new one is opened
  and the run's stays as it was. **Switched after something was said, it says so (a
  note) and what was said goes with the next message**
  (`Chat::carries_earlier`, `agent::with_earlier`: the turns written
  over the message, the newest up to `EARLIER_MOST`, 60,000 bytes), to
  Claude Code or Codex once, as they are started with no `resume` in a
  conversation a model answered in, and to the orchestrator's planner
  with every plan, since it starts afresh for each; Ollama is sent what
  was said as always (`Options::history`); `/orchestrate …` typed to Claude Code or Ollama
  opens one and says the rest to it (taken in `send`, first). A model
  of Claude Code's chosen in it is its planner (`set_model`), and its
  label is `Orchestrator (Norma) · <model>` (`ORCHESTRATOR`, which the
  agents' lists show too: Norma's, not Claude Code's subagents). It is
  started as any provider (by
  the first message, `start`), given `run_settings` (the setup, the
  models each provider is known to offer, `Known`, and where runs keep
  their copies) and told them again before each plan and at Run
  (`set_run_settings`), so a run goes by the setup as it is then; the
  models are asked as it starts. **The plan waits on a card over the
  message** (`Chat::plan`, from `Event::Planned`; not a part of the
  conversation, whose own words already say the plan, and never kept):
  each task with its kind and the models it would be asked on, and the
  files two tasks side by side both name; Run (`run_plan`, which hands
  the chat's Review switch to `Session::run`) at the right and Discard
  plan at the left. **Discard plan asks first, in place**
  (`ask_discard_plan`, `PlanCard::confirm_discard`): the first click
  turns the row into `Keep · Discard this plan? · Discard`, Keep where
  Discard plan was (`keep_plan`, so a double click keeps the plan), and
  only the explicit Discard calls `cancel_plan`, which stops the
  session's proposed plan and says so and asks nothing itself. The
  question is forgotten when a task is edited, Run is clicked or a new
  plan comes.
  **Each task row has an Edit button** at its right end (shown under the
  mouse, and while that task is edited; clicked again on the task being
  edited it closes the editor; its place is noted apart from
  the card's buttons, `plan_edit_buttons`, `plan_task_edit_button`):
  under the row an editor (`TaskEdit`: the task, the provider shown,
  whether older models are listed) shows **one provider at a time**
  through a segmented switch, a segment each for Claude Code, Codex
  (only where `codex_listed`) and Ollama (`edit_providers`, those not
  missing; `show_task_edit_provider`), opening on the provider of the
  model chosen, else of the first model the task's route has. Under it
  "As the setup says" and that provider's models, the newer first, the
  older behind a row "Show older models" (`show_older_task_models`; they
  are listed already when one is the choice), up to eight rows tall and
  scrolling, with, under the model chosen, effort chips (Default and
  each level the model lists; a chip sets the effort, `Pick::with_effort`)
  and, where the provider is being asked or failed, its note with Try
  again (`ask_task_models_again`; opening the editor asks again for a
  provider that failed, not only one not known). **A pick applies at
  once** (`choose_task_model(Option<Pick>)`): it is kept in
  `PlanCard::chosen` (by the task's id) and that task's route is worked
  again, so the card shows what will run (`GPT-6-Luna · high`); "As the
  setup says" takes the choice away. **Done** (`close_task_edit`) closes
  the editor and keeps the choice; it is at the left, so nothing
  destructive lands under the mouse when it closes. **While a task is
  edited the Discard plan / Run row is not drawn at all**, for the same
  reason. Opening an editor scrolls the card's list of tasks (up to
  `TASKS_MOST`, 300) to the task. Run hands `chosen` to
  `Session::run`, and it is the first model that task is asked on.
  The review is the chat's Review switch as it is at Run, whether turned
  on or off while the plan waited. A message sent meanwhile is a new plan, and the card goes. Once Run
  is clicked the card is not drawn; a run that could not begin (no
  repository: its turn fails) leaves it waiting again, any other end
  takes it away. The buttons note where they were painted
  in the last frame (`plan_buttons`), and `tests/ui/orchestrating.rs`
  clicks them there (`plan_button`: `run`, `discard`, `keep`,
  `confirm-discard`, `task-done`; `task_edit_rows` starts with the
  switch, `[Claude Code] Codex Ollama`). Only `main.rs` says where runs keep their copies
  (`use_runs`, which clears away what runs that never ended left,
  listing them first); elsewhere they go into the temp folder.
- **What a run changed reaches the folder only by Apply, and never over
  what the user did** (`ui/run_changes.rs`, `integrate::apply`). The
  card of the changes (`Chat::changes`, from `Event::Changed`, drawn
  over the message as the plan's is; never kept) lists each file with
  A, M or D, a click on which shows it compared (`compare_change` →
  `AssistantEvent::Compare` → a comparison of the two texts given,
  `DiffSource::given`, titled `<name> ↔ Run`, which git's refresh
  leaves alone), and the tasks whose work was left out; Discard lets
  the changes and the copies go. Apply (`AssistantEvent::Apply`, one
  at a time, `applying`) is done by the workspace as a discard is:
  `hold_writes` on the files, `writes_settled`, the unsaved text of
  those open taken as they are now, `integrate::apply` on a background
  thread (deleting through the sidebar's `trash`, which the UI test
  makes a plain delete), then `drop_changes` only for the open files
  that were written (what was typed is merged in what was written),
  `read_again` for every file written, `release_writes`, the tree and
  git refreshed, and what came of each file said in the conversation
  (`applied`), the copies let go. A file left (changed meanwhile where
  the run changed it, or made, or deleted meanwhile) is not touched,
  and its unsaved text stays; so does that of a file typed in while
  the changes were applied (its revision moved), which is not read
  again. The buttons are clicked where they were
  painted (`changes_button`). **Apply (once `applied` has said what came
  of it) and Discard turn the orchestrator off in place**
  (`leave_orchestrator`, which `choose_orchestrator` turning it off
  shares, on the chat at the index asked, which Apply's need not be the
  one shown): the session goes, so the conversation is Claude Code's
  again (the first provider there is where it is missing), and the next
  message carries what was said, the Review block too
  (`Chat::carries_earlier`); no SWITCHED note, since the run's own note
  is the last. `Chat::deactivated` then draws a notice "Orchestrator
  deactivated" just over the message (`render_composer`), with a × that
  clears it (`dismiss_deactivated`; its painted place,
  `deactivated_button`, is what the test clicks): typing does not clear
  it, sending a message, a change of provider or model and choosing the
  orchestrator again do. After an Apply whose `Changes::findings` was
  over 0, `Chat::fix_hint` makes the empty message say the grey
  placeholder "Fix review findings" (`hint_of`, `message_hint`) until
  the same things clear it. Neither is kept.
- **What can be done to a server is on its row** (`Server::changes`,
  each button `SERVER_BUTTON_WIDTH` wide, clicked by position in
  `tests/ui/servers.rs`, `click_row_button`): Connect for one turned
  off, Reconnect and Disconnect for one that failed, Sign in and
  Disconnect for one that needs a sign-in, Disconnect for the rest.
  Codex's have no Connect or Disconnect (`Server::toggles` false):
  Reconnect for one that failed (a reload of all of them), Sign in for
  one that needs it, nothing for the rest.
  The requests are `mcp_toggle` (`serverName`, `enabled`) and
  `mcp_reconnect` (`serverName`), keyed `norma-mcpset-N`
  (`claude::CHANGE`), answered as `Event::ServerChanged`, and
  `mcp_authenticate`, keyed `norma-mcpauth-N` (`claude::SIGN_IN`),
  answered as `Event::ServerSignIn`; neither key may start with
  `SERVERS`, or an empty answer would be read as an empty list. One
  change at a time (`change_server`): the row says what is being done
  until the list asked after the answer is heard, and why it could not
  be done is said over the list; one not answered in `SERVERS_TIMEOUT`
  is said so. An answer is taken only by the key of its request
  (`Event::ServerChanged::request`, which `Session::change_server`
  gives back): answers come late and out of order, and one to a look
  given up on is nobody's. A server turned on that Claude Code refuses to reach
  because it waits for a sign-in ("needs-auth") is on all the same: no
  failure. **What is done is told to every conversation's own Claude
  Code too** (or Codex's, as a reload, by the sheet's provider;
  `tell_conversations`), which otherwise goes on with the
  servers as they were when it started; what those answer is passed
  over (`heard`).
- **Signing in is reaching the server again first** (`Change::SignIn`
  is sent as `mcp_reconnect`): Claude Code says "needs-auth" of
  connectors the user has signed in to on claude.ai until they are
  reached again, and then no page is needed. Only if that is refused
  is the page asked for (`Stage::Page`, `heard_sign_in`) and opened in
  the user's browser (`cx.open_url`; only an `http` or `https`
  address, whatever the server said); the row says "Waiting for
  sign-in…" with Cancel (`cancel_sign_in`), nothing else can be
  changed meanwhile, and the server is reached again every
  `SIGN_IN_POLL` (`look_at_sign_in`, not while the last look is
  unanswered) until the list says it is connected, or
  `SIGN_IN_TIMEOUT`. Reaching it again leaves Claude Code's wait for
  the page as it is (tried: the port it listens on stays open). For a server of the user's own the
  page comes back to Claude Code itself (a port on localhost), which
  is why the sheet's Claude Code must stay while they sign in. The
  page's address is kept only while waiting, and written nowhere.
  Codex is not reached first: Sign in asks for the page at once
  (`Stage::Page`), opens it (http or https only), and waits for Codex
  to say the page came back (`Waiting::login`, no polling), then
  reloads.
- **A conversation is identified by `ChatId`, not by its tab's place**,
  and what a provider says comes later, on its own threads: only that
  there is news crosses over (a channel), and the events are taken on
  the main thread (`woken`). Dropping a `Session` ends its program and
  everything it started (its process group); closing a tab, another
  folder (`leave`) and quitting all do. When the folder a chat works in
  is taken out of the project without leaving, a provider that works
  in a folder is ended and the chat stays, in the default folder
  (`set_place`, `follow_folders`).
- **A conversation works in its own folder of the project**
  (`AssistantPanel::folder_of`), never in the panel's `folder`, which is
  the project's first, for the sheets, New agent and Allow
  all: what starts a provider, says a card's path or answers a question
  by folder asks `folder_of` (an agent's tab, its conversation's). Its
  provider is given the project's other folders (`Options::also`), never
  a folder of another project.
- **A Claude Code chat whose conversation is gone goes on in a new one**:
  started with `--resume`, it ends its turn with an error and exits
  ("No conversation found…") before any `Started`. That turn's end is
  passed over, `resume` is dropped, a note says so, and what was said
  last is sent again to one started anew (`resuming`, `resend`).
- **Stop interrupts, it does not kill**: the conversation goes on with
  the next message. A turn's end that comes when no turn is under way is
  dropped (a stop that crossed it). With Ollama, stopping is hanging up:
  the connection is kept from before the answer begins (`http::connect`,
  then `http::ask`), which may be long in coming. Each answer of a turn
  of Ollama's is a block of its own (`ollama-N`, then `ollama-N-2`…),
  or the one after a tool would take the place of the one before it.
- **Every start of an answer is read**, on the UI thread, as it comes,
  and a release build ends on a panic: the tests that read every prefix
  of a text (`every_start_of_a_text_is_read` in the model,
  `code_cut_anywhere…` beside the drawing) are to be kept passing, with
  letters of several bytes in whatever is added. Words that came several
  times in a row are read once (`latest_words`).
- **The message is typed outside `Editor`, in the key context
  `AssistantInput`**, with the same caret keys (`caret_bindings` in
  `menus.rs`) and the editor's actions handled by the panel; Find,
  Replace and Close File are swallowed there, or they would be done to
  the file beside it. Where its rows wrap is known only after layout,
  so `Input` is an element that leaves a `Layout` for the mouse and the
  arrows.
- **The parts of a conversation are a `list`**: tell it when one is
  added (`splice`, in `Chat::push`) or may have changed height
  (`remeasure_items`), or it draws them where they were. A part is only
  as wide as what is in it unless it is `w_full()`. Ids inside a part
  count from nothing, so each part is inside an element with an id of
  its own.
- **An answer is prepared once for each change of its text**
  (`markdown::prepare`), with nothing in it that depends on the colours:
  those are read as it is drawn.
- **Whether code in an answer is a link is told from its text alone**,
  as the answer is prepared (`code_link::of_code`, in `words`): never
  the disk. A link is kept beside the spans (`Words::links`); the texts
  and the pieces are as they were. Where it leads is found only when it
  is clicked, by the workspace, on a background thread
  (`follow_code_link`, which shares `symbol_search` with the name search,
  so only the newest question is answered). The panel says only
  `AssistantEvent::Follow`. A click that ends a selection (a drag, a
  double click, Shift) follows nothing.
- **Until it is dragged, the assistant takes half of what the sessions
  and the sidebar leave**, and the text the other half
  (`Workspace::assistant_width` is `None`; `widths` works it out as it
  is drawn, so it follows the window, the sessions and the sidebar),
  never narrower than `ASSISTANT_MIN_WIDTH` nor wider than the window
  leaves beside the text (`EDITOR_MIN_WIDTH`, 220, which a tab and the
  button at the end of the row of tabs fit in). Once dragged it keeps that width
  (`Some`). The UI test's harness takes it as dragged to 376
  (`harness::ASSISTANT_WIDTH`, all the room in its window with the
  sessions hidden: 900 less the rail's 44, the sidebar's 260 and the
  text's 220) for the scenarios of `Ui::new`;
  `assistant::parts` sees the width it starts at. The
  tests click from `PANEL_WIDTH`, the width as drawn,
  and dragging is measured from it too. The strip that resizes it is
  along its right edge, so a press in a conversation's last 4 pixels
  takes hold of the line instead of selecting.
- The buttons of the assistant (send and stop, the models; + at the
  end of its tabs), the rows of its menu, and the buttons of a card (Allow all on the line over Deny
  and Allow, `allow_all_button`) and the mark of Allow all beside Send
  (`ALLOWING_ALL`) are clicked by position in
  `tests/ui/assistant.rs`; the menu opens upwards from where it was
  clicked, and every row but a note is `MENU_ROW_HEIGHT` tall.
- **While nothing was said in a conversation, the message is in the
  middle of the panel, not at its bottom**: under the welcome
  (`render_welcome`), which takes `WELCOME_SHARE` of the panel's height
  and stands at the bottom of that, so the message starts at the same
  place whatever the welcome says and grows downwards with its rows and
  pictures; the keys are named under it (`render_hint`), and why
  something was refused is under the box there, not over it. Once
  something is said the message is at the bottom, as wide as before. It
  is the same `render_composer` in both, so the keyboard and its
  `Layout` stay. The tests find its buttons through `place` and
  `click_at` in `tests/ui/assistant.rs` (`box_bottom`: a message of two
  rows), which ask whether anything was said and, once it was, whether
  the chip of the chat's folder is under the box (`folder_chip`; it
  stands `FOLDER_ROW_HEIGHT` higher then). The chip is under the box in
  the welcome too, where nothing over it moves.
- **A conversation is exported from a button at the end of the
  assistant's row of tabs**, left of +, which stays where it is clicked
  (`render_export_button`): a
  click opens a menu under it (Export as Markdown…, Export as PDF…), a
  second click puts it away. The button is always there; where nothing
  was said it is greyed out, with
  no hover, and a click does nothing (`can_export`). The menu is the
  panel's (`export_menu`, named by `ChatId`, drawn `deferred`, so it
  takes no room in the row); the workspace's cover closes it through
  `menu_is_open` and `close_menu`, as it does the menu of models. Only
  what was asked and answered is written (`Chat::said`, which
  `said_before` shares): no tools, no notes; the answers of a turn are
  one. The turns are
  taken on the main thread; the file is made and written on a background
  thread (`export_to`, by `file_ops::write_file`), at the path the
  system's panel gave. `ask_export` is the thin wrapper the UI test
  can't answer; it calls `export_shown`. The colours of a PDF are
  written in `chat_export/layout.rs`: it is paper, not the window, and
  has no theme. The button and the items of its menu are clicked by
  position in `tests/ui/exporting.rs` (`EXPORT`); a suggested file name has no dot but the last
  (`chat_export::file_name`), since GPUI's save panel on macOS 15 drops
  the end of `a.md.m`.
- **Every start of a conversation is exported**:
  `every_start_of_a_conversation_is_written` is to be kept passing, as
  the tests that read every start of an answer are. The model's tests
  expect Arial, Arial Unicode and Menlo on macOS.
  `NORMA_PDF_SAMPLE=<dir> cargo test -p norma-model chat_export` writes
  a sample PDF and `.md` to look at.
- **A picture pasted into the message is read once, on a background
  thread** (`pictures::prepare`, started by `attach`): PNG, JPEG, GIF
  and WebP are sent as they were pasted, anything else as a PNG made of
  it (Windows hands over a bitmap, macOS sometimes a TIFF), and what is
  drawn is a copy at most 480 pixels a side, never the picture decoded
  whole (`img(Arc<Image>)` would keep that cached). Nothing is sent
  while one is still being read. A paste is text where the clipboard
  has any (`pictures::pasted`): macOS hands over a picture only when
  there is no text. The bytes become base64 on the provider's own
  thread (`Out::Said` for Claude Code, the turn's thread for Ollama),
  never on the caller's; once sent, the panel keeps the small copy,
  and the bytes only in `last_said`, for saying again. The thumbnails
  are over the field, so once something was said what is clicked by
  position under it stays where it was; their marks are clicked by position in
  `tests/ui/assistant.rs` (`remove_picture`).
- **Kept chats keep what a picture was, not the picture**
  (`chats::Picture`: kind and size). A chat's file is read whole to
  list it and written whole at each turn, and nothing kept is ever
  cleared away. Opened again, such a message says "not kept".
- **Stop is in the message box, not in a menu**: while an answer comes,
  Send is a button that says Stop. Escape in the message does the same
  (`StopAgent`, bound only in `AssistantInput`).
- **How long a turn has been under way is counted by the executor's
  clock** (`cx.background_executor().now()`, which the UI test moves
  with `advance_clock`), never `Instant::now()`: `Chat::begin` notes when
  a turn began (once: words coming, or a provider started anew, do not
  start it again) and `Chat::end` keeps how long it took, by the part
  its turn starts at; every place a turn ends goes through `end`. It is
  said on the line of "Working…", so nothing moves as it grows, and
  once over beside Copy (`worked_for`, not for under a second, so a
  turn heard whole in a test shows nothing), never as a part: it is in
  no transcript, export or kept chat. One timer for the panel
  (`keep_ticking`, `TICK`) draws it again each second while any
  conversation is busy, and is dropped when none is (a turn's end,
  Stop, closing its tab, `leave`, `set_place`).
  After the time beside Copy is what the session had spent when the
  turn ended, each model with its tokens (`opus 93.0k · sonnet 1.2k`,
  `Chat::spent_for`, from `spent_at`, by the part the turn starts at):
  the latest `Event::Spent` heard (`Chat::spent`), replaced by each,
  never added to, so it starts over when Claude Code is started anew (a
  resume, a change of model). A `Spent` wrapped in `Event::Subagent`
  is passed over. It is not kept with the chat. The UI test is
  `assistant::spent_tokens` (`spent_labels`, and `user_said` to part
  the turns).
- **The conversations are kept for what is open (`session::Key`), never
  in the `.norma-workspace` file.** Only `main.rs` says where
  (`use_chats`), so the UI test never reads or writes what is kept for
  whoever runs it; without it nothing is kept. One is kept when
  something is said, when a turn or its provider ends, when its model
  changes, when its tab closes, when something else is opened
  (`leave`, from `leave_session`, before anything else there) and at
  quitting (synchronously). One in which nothing was said is never kept.
  Adding a folder or saving the workspace keeps the key (the
  project's). No project's are kept and listed as a project's are. Kept
  nowhere (no `use_chats`), the list is the open ones. A list read from
  disk has the open ones laid over it
  (`with_open`), as their latest write may not have landed yet.
- **A kept conversation is gone on with by what its provider needs**:
  Claude Code by its session (`--resume`, which it keeps per folder, so
  in the folder it began in); Ollama, which keeps nothing, is sent all
  that was said before (`Options::history`, from `Chat::said_before`).
- **The assistant and the sessions are shown as the app starts**, and
  in a new window, without the keyboard and without starting anything:
  Claude Code and Ollama are still started by the first message, and
  the models asked only when their menu opens. Whether the sessions,
  the editor and the sidebar are shown is not remembered. **The UI
  test's harness hides the assistant and the sessions** (`Ui::new`,
  through `AssistantPanel::hide`, which nothing else calls), since most
  scenarios were written for the text alone; `Ui::toggle_assistant`
  shows it, `Ui::as_started` leaves both shown, and `Ui::as_started_in`
  does so in a window with room for every part.
- **The sessions, the editor, the panel under them and the sidebar are
  each hidden and shown by a button of the rail, which is always
  there** (`sides.rs`, above): the sessions', the editor's and the
  terminal's at its foot, the sidebar by the button of the view it
  shows. They are where they were whatever is hidden, the editor
  too, so neither the editor's rows of tabs nor the assistant's has
  them. The keyboard goes to the message when the editor is hidden
  only if a text had it: a click on the rail gives the keyboard to
  nothing. **The row of tabs is drawn in a pane with nothing open
  too.** These are the only buttons that hide them.
- **What is selected of a conversation is told by part, piece of text
  and byte (`selection::Place`), never by pixels**: parts out of view
  are not built. The texts of an answer are numbered as it is prepared
  (`Prepared::pieces`), in the order they are drawn; `Chat::pieces_of`
  must name the texts of every part as `render_part` draws them. A
  text's layout is asked where it is only if it was painted in the
  frame being shown (`Selectable` leaves a `Spot` as it paints; the
  list is emptied in `render`): GPUI's `TextLayout` panics otherwise.
  The mark is a background merged into the text's styles
  (`with_selection`), which must stay in order, apart and between
  characters; offsets are clamped to the text as it is now, since an
  answer changes under a selection. Either the message or the
  conversation has a selection, never both, and Copy in
  `AssistantInput` takes whichever there is. A press in the
  conversation gives the panel the keyboard.

- **Going to a place goes through `Editor::go_to`** (or `go_to_line`),
  which remembers where the caret was (`History::leave`) and then puts it
  there. A file not read yet keeps where its caret is to go in
  `Tab::pending`, which `load` applies; `Tab::center` brings the caret to
  the middle when next drawn (`render_rows`, which knows the height).
  `Editor::open` and clicking another tab remember the place left too;
  Back and Forward do not (`jump`). A place is a path and a position,
  never a `FileId`: Back opens again a file closed since. A comparison
  has no place.
- **The palette is drawn by the workspace, outside `Editor`**, in the key
  context `PaletteInput` (undo, cut, copy, select all bound to
  `NoAction`; Paste goes into it), `deferred` above the cover that puts it
  away when the rest of the window is clicked (the same cover as the
  menus'). Its lists are `uniform_list`s that read through the view.
  Listing the files and matching them run on background threads, and a
  newer one wins (`listing`, `matching`).
- **The name search reads the disk on a background thread, at each
  question**: no index is kept. The texts of open files with unsaved
  changes are given in place of the disk's. One declaration or
  implementation is gone to at once; otherwise the places are listed.
  Only the newest question is answered (`symbol_search`). Leaving for
  other folders (`leave_session`) forgets the places to go back to, puts
  the palette away and drops a search under way.
- Go to Definition, Implementations and References act on the caret in
  the file, so the terminal and the assistant's message swallow them, as they do Find. Ctrl+G, Ctrl+-, Ctrl+_ (Ctrl+Shift+- as
  macOS reports it), F12, Shift+F12 and Cmd/Ctrl+F12 are `NoAction` in
  `Terminal` on every system, and Ctrl+P, Alt+Left and Alt+Right where
  the main modifier is Ctrl, so the shell gets them.
- The rows of the palette are clicked by position in
  `tests/ui/navigating.rs` (`palette_row`): its header and the gap under
  it decide where they are.
- **Find in Files reads the disk on a background thread, at each
  question**: no index is kept. It starts when typing pauses
  (`SEARCH_DELAY`; the UI test advances the clock past it), or at once on
  Enter, a toggle or a change of folders. Only the newest question is
  answered (`asked`), and a newer one stops the older between two files
  (`cancel`). The unsaved texts are taken once typing has paused.
  Closing the folders forgets what was found; adding or removing one
  asks again.
- **The search field is typed in the sidebar, outside `Editor`**, in the
  key context `SearchInput` (undo bound to `NoAction`; Cut, Copy, Paste
  and Select All are the field's own), and swallows what acts on the file
  (Find, Replace, the Go to actions, Close File). Cmd/Ctrl+Shift+F is
  `NoAction` in `Terminal` where the main modifier is Ctrl.
- **The fields of the find bar and of Find in Files have a selection**
  (`ui::field`, over `TextField`): a click puts the caret, a drag
  selects, a double click takes the word, a triple click everything,
  Shift with a click or with Left, Right, Home and End extends; Cut,
  Copy and Select All are handled by the field (in `FindInput` and
  `SearchInput` only undo and redo are `NoAction`), and typing or Paste
  replaces what is selected. Where a byte is on screen is known only
  once the field is painted: a `canvas` no wider than nothing, the
  first child of the field, shapes the whole text in the field's own
  font and leaves it in a `Spot`; the field still draws the text before
  the caret, the caret and the text after it, so nothing moved. The mark
  is `theme().selection`, drawn only while the field has the keyboard.
  **A change of selection alone asks nothing again**: only a change of
  the text starts a search or counts the matches. A drag is heard all
  over the window (`field::follow_drag`), drawn only while dragging.
- The Search button is the third of the rail, after Source
  Control, whose icon has the count of changes in a badge; the toggles and the
  rows of the results are clicked by position in `tests/ui/searching.rs`
  (`SEARCH_HEADER_PADDING`, `SEARCH_FIELD_HEIGHT`,
  `SEARCH_STATUS_HEIGHT`, `SEARCH_ROW_HEIGHT`).
- **The issues are kept for what is open (`session::Key`), in the app's
  own folder, never in the open folders or the `.norma-workspace`
  file.** Only `main.rs` says where (`use_issues`), so the UI test never
  reads or writes the issues of whoever runs it (`tests/ui/issues.rs`
  gives a folder of its own); without it they are kept in memory for
  what is open, while the app runs. The workspace tells the sidebar the
  key where it tells the assistant (`tell_place` →
  `set_issues_key`) and forgets it as it leaves (`leave_session` →
  `leave_issues`, right after `assistant.leave` and before the early
  return taken without a place for sessions, since the UI test has no
  sessions). Entered afresh, the issues and the epics are read
  together on a background thread when the workspace is next drawn
  (`list_issues`: the count on the switch's Tasks needs them, so the
  workspace asks as it is drawn, whichever list is shown), the newest
  reading winning (`asked`); the key is a project's or No project's,
  so a folder added or removed changes nothing here (the copy the
  sidebar would make on a change of key without leaving, by
  `issues::carries`, is never asked for now). No project has tasks of
  its own. Kept nowhere, the tasks in memory are the project's until
  something else is opened. Nothing is made, changed or deleted until the
  key's are known (+ and New epic greyed), or a number could be given
  twice. Every write and deletion, of a task, an epic or a discussion,
  is on a background thread with one rising turn; the list in memory
  changes at once, and a failure is said under the header. A
  discussion is read only when a tab or a chat needs it, and kept as
  `issues_view/threads.rs` says. Removing an epic
  saves its tasks out of it, then deletes it, in one background task.
  The +, New epic, the order (`issues_add_center`,
  `issues_new_epic_center`, `issues_sort_center`), the rows, their
  marks (`issue_mark_center_x`, `nested_issue_mark_center_x` under a
  heading, `issue_row_center_y`) and the items of the menus
  (`ContextMenu::labels`) are clicked by position in
  `tests/ui/issues.rs`, in the left panel: from its left edge
  (`harness::TASKS_LEFT`), from the line at its right
  (`TASKS_RIGHT`, the sessions' width less 1) and from where the tasks
  begin as last drawn (`Ui::tasks_top`, `Ui::task_row_y`: under the
  menu bar, the switcher, a project's chips and the switch).
  `Ui::show_tasks` shows the sessions, hides the sidebar at the right
  (so the editor is about as wide as it was) and clicks Tasks, so the
  editor starts at the sessions' 280 there; the buttons of a task's tab where they were
  painted (`Editor::issue_button`: `status`, `summary-edit`,
  `summary-save`, `summary-cancel`, `description-toggle`,
  `description-edit`…, `subtasks-add`, `subtask-3`, `subtask-mark-3`,
  `subtask-open-3`, `parent`, `discussion-add`, `entry-0`,
  `entry-edit-0`, `entry-delete-0`, `entry-confirm-0`; the field by
  `issue_spot_bounds("field")`; an entry's Edit and Delete show only
  under the mouse, so the test moves it over `entry-N` first).
  A subtask's mark in the tree is at `subtask_mark_center_x`, a task's
  chevron at `issue_fold_center_x`.
  **Only `main.rs` lets Norma look for and run the user's `gh`**
  (`Workspace::use_gh` → `Sidebar::use_gh`, looked for once on a
  background thread, never started by looking), so the UI test never
  runs it: it gives a stand-in script (`set_gh_program`) or none.
  **Create branch asks first, on the row, and goes through the
  sidebar's git, one thing at a time**: refused while git is busy (a
  commit, a push, a pull), busy itself while it runs, and git is asked
  again after, so Source Control, the tree's mark and the editor's
  marks follow. `switch -c` writes no file of the work tree, so the
  editor's writes are not held for it. Forget never deletes a branch.
  The buttons of the branch and links are clicked where they were
  painted (`link-add`, `branch-create`, `branch-confirm`, `link-0`,
  `link-remove-1`, `links-find`…; a link's × shows only under the
  mouse, so the test moves it over `link-N` first).
  On screen they are tasks: Tasks on the switch, "No tasks yet.", "New
  task", "Delete task #N?"; the code, the key contexts and the `issues/`
  folder keep the word issue.
  The sidebar is never narrower than `SIDEBAR_MIN_WIDTH` (161 with
  its line: once the room of the four buttons of a switch it no longer
  has: the views are on the rail, and the tasks in the left panel).
- **What was opened lately is kept in the app's own folder** (`recent.json`
  beside the settings). Only `main.rs` says where (`use_recent`), so the
  UI test never reads or writes the list of whoever runs it; without it
  the list is only kept while the app runs. Nothing is written until the
  kept list has been read and what was opened meanwhile laid over it, or
  a list of one would replace it.
- **An entry is recorded when something is opened, not when it changes**:
  a project with folders or a workspace file entered (`enter_place`,
  which Open Folder, the command line, the list and folders added in
  No project go through), and Save Workspace. Adding a folder to some that are open
  is not. A list that did not change is not written and the menus are
  not made again.
- **Opening an entry looks at the disk first, on a background thread**,
  before anything is closed: what is gone is taken out of the list and
  what is open stays open; of a set of folders, those still there are
  opened. Missing entries are not marked while listed.
- **The menus are made in one place, `Workspace::update_menus`**, which
  passes the list (`MenuState::recent`). Open Recent is the last item of
  File, so the items above stay where `tests/ui/menus.rs` clicks them;
  its items carry the entry itself (`OpenRecent`, an action with data,
  `no_json`), not its place in the list. The in-window menu draws a
  submenu in place, under its name.
- The editor starts hidden, opens for the first tab (including restored
  tabs) and hides when the last tab in any pane closes. When explicitly
  shown with nothing open, the workspace draws the start screen over the
  editor, under the row of tabs, so the button at its end stays there. It
  is shown only with no folder, no workspace file and no tab, whichever
  project is current (a project left with no folders shows it too). Its
  cards are clicked by position in `tests/ui/recent.rs`
  (`start_card_center_y`; Open Folder… is still the first row under
  Start, which `tests/ui/menus.rs` clicks), and so are the items of Open
  Recent in the in-window menu.

## Checking UI work

The live window cannot be seen or clicked from a Claude session on this
machine (screen capture and accessibility are denied). Instead:

```sh
NORMA_SCREENSHOTS=<dir> cargo test --test ui
```

The README's picture is drawn by the scenario `readme` (`tests/ui/readme.rs`)
and put in place by the skill `/readme-screenshot`; a plain test run writes
nothing.

The UI test drives the real UI in a headless window with simulated mouse and
key events, and saves PNGs to look at. Add a scenario in `tests/ui/` for new
behaviour. System dialogs can't be answered there, so keep each one a thin
wrapper around a method the test can call directly.

Say plainly in reports what was only checked offscreen, and list what the
owner should try by hand (native menu bar, system dialogs, real keyboard,
Trash).

## GPUI

GPUI 0.3's API differs from what you may remember. Before using an API, read
the pinned source: `~/.cargo/registry/src/*/gpui-0.3.0/` (`examples/` and
`src/`), and `gpui_platform_macos-0.3.0` / `gpui_platform_windows-0.3.0` for
platform behaviour.

- macOS draws the menus natively. **Windows has no native menu bar in GPUI**,
  so the workspace draws one in the window. `NORMA_MENU_BAR=1` forces it on
  macOS.
- The `font-kit` feature is required on macOS or no text is drawn.
- An element takes one `.hover(…)`; a second one panics in debug builds.
  Choose the colour first.
- `runtime_shaders` is on by default so the Mac build needs only the Command
  Line Tools, not full Xcode.

## Git

- **`main` changes only through a pull request that the owner
  (@akovanev) approves and merges.** Never commit to `main`, push to it,
  or merge into it, and never merge a pull request, whoever asks: open
  one and leave the merge to the owner. Claude acts with the owner's
  GitHub account, so GitHub's rules may not tell Claude's actions from
  the owner's; this rule has to hold on its own.
- Any other branch is open to work on. Work on the current branch; if it
  is `main`, make a new branch off it first.
- Commit and push only when asked; leave the newest step uncommitted and
  say so.

## Known gaps

- **Windows has never been built or run.** Cross-checking from the Mac stops
  in GPUI's build script for want of `llvm-rc`; the model crate alone
  does check for Windows (`cargo check -p norma-model --target
  x86_64-pc-windows-msvc`), git and terminal included. There the terminal
  runs `powershell` under ConPTY, and Ctrl+K is likely to wait for the
  second key of the pane shortcuts before it reaches the shell.
- Git: the list shows, stages, unstages and discards, and what is staged
  (or everything, when nothing is) is committed and pushed, and a pull
  brings in only what fast-forwards (no merge, no rebase, no choosing
  between them: a diverged branch shows git's own error). There is no
  fetch on its own, so "Pull ↓N" counts what was last fetched, which
  only a pull (or git elsewhere) brings up to date, and no amending. What changed in a file is a read-only
  unified view with no selection, copy or find, read again when git is
  (not at each key); the marks in the gutter are against the raw staged
  text (no filters or LFS), lag typing by one comparison, and a new file
  has none. The
  message of a commit is one line, typed in a field with the limits of
  the sidebar's name field. A commit is made with the user's own git
  settings (identity, signing, hooks); what git says when it fails is
  shown as it is. A pull that git can't do over changed files that are
  in its way fails the same way; one with unsaved changes in an open
  file of the repository is refused before git is asked, naming the
  files, and a file changed in the editor while a pull runs is not
  read again (nothing of it is lost). Pull was tried only against a
  local remote, in the model's tests and the headless window; a remote
  that asks for a name or a password fails as a push does. A pull that
  brings a file the editor has open as a conflict-free change is read
  again, but a file deleted or renamed by it is left to the watcher. A push that needs a name or a password that is kept
  nowhere fails instead of asking; one over ssh with a passphrase and no
  agent may ask in the terminal the app was started from, or fail. Only
  the commit and push to a local repository were tried, in the headless
  window. A file changed in the last second, not yet saved by itself, is
  committed as it is on disk. What is staged can be unstaged but not
  discarded in one go. Discard All leaves a new folder that is a
  repository of its own, and conflicts. Only `.git/index`, `HEAD` and refs inside
  the open folders are watched, so with a linked worktree, or a folder
  that is a subfolder of its repository, what is done to the repository
  elsewhere shows only after a file in the folder changes. A deleted file
  is in the list but not in the tree. Without `git` installed there are
  no colours and the list says there is no repository.
- Terminal: keys are read raw, so no dead keys or input methods; Option
  types the character of the layout when it has one (so Option+B is not
  Meta-B). Programs that ask for the mouse don't get it; the wheel only
  scrolls the history. No scrollbar, no search, no links, no blinking
  caret. A selection is in cells of what is in view and is dropped when
  the view scrolls or a key is typed. The user's own shell (a login
  shell through `/usr/bin/login` on macOS) was never run by the tests,
  nor a full-screen program such as vim; both need trying by hand.
  Each terminal's thread holds a 1 MiB read buffer. Terminals come
  back with the workspace (names, order, folder, the panel's height), not
  their scrollback or what ran in them. The folder is where the shell was
  at the last save or at quitting, on macOS; elsewhere, where it was
  started. Opening another folder or workspace ends the running terminals
  without asking. Session files are never removed, unless what they
  remember is nothing. Cmd/Ctrl+V does not
  paste into the name field (Edit → Paste does). Restoring at start, the
  real login shell and Dock → Quit were not tried by hand.
- Theme: one dark and one light set, after VS Code's; the choice and the
  font size are the only settings, in
  `~/Library/Application Support/Norma/settings.json`
  (`%APPDATA%\Norma` on Windows). Following the system while the app
  runs depends on GPUI's appearance observer, which the headless test
  can't fire; on Windows the frame of the window keeps the system's
  colours whatever is chosen.
- Folding goes by how the lines are indented, not by brackets or what
  the language means: a closing brace stays in view under the folded
  line (an opening brace on a line of its own under a heading is folded
  away with the body), a function whose heading takes several lines folds in two parts,
  and a line that starts at the left edge inside a part (a raw string
  carried on, a `#if`) ends it. The marks in the gutter are always shown,
  not only under the mouse. Which lines are folded is per tab and not
  remembered when the file is closed, only with the workspace; a file read again after something
  else changed it keeps the folds at the same line numbers. With lines
  folded, every line is looked at again after each change, as with Word
  Wrap. After more than 256 changes to the lines between two frames
  (never by typing) the folds are dropped.
- Agents: only Claude Code's (Ollama starts none). Tried against the
  real Claude Code 2.1.348 from a probe (two agents side by side, one
  started by another, one in the background, a question from it after
  the turn, interrupt between turns), and the lines it wrote are what
  the model's tests read; the panel itself was only fed events, in the
  headless window, never run against the real one by hand. The tokens
  are those of the last call (what the model was given and wrote: how
  full its context is), not what a turn cost; the model's own are of
  its last call too, and of a turn begun by `hear` in a test nothing.
  An agent's model is known once it has used a tool or is done. A
  workflow's agents and teammates were never tried. There is no way to
  stop one agent of Claude Code's alone (only the orchestrator's
  workers, by a right click).
  What an agent said is kept only while its conversation is open (not
  with the chat, not exported), and grows for as long as it is; its
  thinking and streamed pieces are not shown, it comes whole. A
  finished agent's tab can be opened only while its row is listed:
  once nothing is at work and the rows are cleared, only a tab already
  open still shows it. The agent's tab was only fed events in the
  headless window, in the dark colours, and from Claude Code's
  recorded lines through a stand-in; never against the real one by
  hand. Whether Agents is
  shown is not remembered, the lists have no keys, and every row is
  built at each draw. Stop while agents alone are at work says
  nothing in the conversation. A turn Claude Code begins by itself for
  a reason other than an agent (a scheduled wake-up) begins a turn
  here too. Effort: Claude Code only; whether the level took is not
  read back, and a level chosen for one model is dropped, not mapped,
  when a model that lacks it is chosen. Ollama's own switch for
  thinking is not offered. The effort button's place was never
  clicked by a real mouse.
- Effort of the setup's places and subagents: a worker's effort was
  only tried against the stand-ins (`a_workers_effort_is_the_one_its_place_was_set_to`:
  Claude Code's `--effort`, Codex's `turn/start`), never against a real
  one. A Codex role's `model_reasoning_effort` in its config file was
  never tried against the real Codex (the key is from the schema the
  installed Codex generates). The levels a subagent of Claude Code's
  may be given are the five the real 2.1.348 took in `--agents`; a
  later Claude Code that takes more is not offered them, and one that
  takes fewer would refuse all of Norma's subagents. A place of Claude
  Code's on the Norma side is offered every level the model lists, as
  a conversation is. An effort chosen for a model is kept when that
  model no longer lists it, and passed on as it is. The plan card
  names the effort a model is chosen with (`Pick::label`, `· high`); the
  `**Spent**` table names the model alone, not its effort. The
  second step was only seen in the headless window, in the dark
  colours.
- Projects in the workspace: the switcher lists, opens and makes
  projects, and attaches and detaches folders; there is no rename or
  removal of a project on screen yet. The menu, the chips, the form and
  the question have no keys (but the form's name field: raw keys, no
  selection, no input methods); the menu has no search and grows with
  the projects. Chips that don't fit the sessions' width are cut (the +
  stays). A folder removed from the tree's own menu when it is the last
  one stays the project's (`folders_are_the_projects` keeps the last
  folders), so its chip stays while the tree is empty; its × takes it
  out. The start screen shows the projects whenever nothing is open,
  in a project left with no folders too, and not what was opened
  lately (Open Recent has it). Leaving asks about chats at work only;
  a run's changes waiting to be applied are let go with the chat, as
  before. Only seen in the headless window, in the dark colours, with
  the test's mouse; the tooltip of a chip, Add folder…'s picker and the
  question asked from Open Recent or a picker (under the head) were
  never seen. Folders opened are matched to a project
  by their set alone, so a project whose folders changed is not found
  by its old set (Open Recent of `[a]` after `b` was added to it makes
  a new project, `a 2`), and two projects may come to have the same
  folders (the one made of no workspace file is opened). Open Folder of
  a project saved as a workspace opens it as that workspace. A project
  made by `from_recent` of a workspace file has no folders until the
  file is opened (`switch_project` to it shows none).
  An adoption that fails says nothing and is tried at the next entry;
  the tasks it could not copy are not said under the header as a
  key-change copy's were. The scratch folder is No project's folder for
  every provider, so Ollama's tools and `@` look there too. A window
  starts in No project whatever `main.rs` is given; the UI test's
  scenarios that remember across runs give a projects file of their
  own (`reopening`, `terminals::remembering`). Only seen in the
  headless window; `main.rs`'s calls were only compiled, never run by
  hand.
- A project's folders (`Options::also`): each conversation works in
  one folder of the project, chosen under the message, and is given the
  others; `@` lists the files of all of them. The chip, its menu, the
  default by the editor's file and `--add-dir` were only tried in the
  headless window, against a stand-in for Claude Code
  (`chat_folder::chosen_and_kept`), never with a real provider; a
  change of folder while Ollama or Codex runs and a folder taken out of
  the project under a running chat were not in a scenario. The sheets
  (Setup's MCP Servers, `/status` aside, which says the chat's folder), New
  agent of the Claude Code side and Allow all go by the project's first
  folder, not the chat's; Allow all covers every folder of the project.
  A chat's folder can't be changed while it works or while a plan or
  a run's changes wait; changing it loses the provider's own
  conversation (what was said is carried in the next message instead).
  The default follows the editor only until the chat's provider starts
  (or a file is put in after `@` or attached). An `@path` already typed
  is not rewritten when the folder is changed, so it is then from the
  folder the chat left.
  **Norma can't keep a provider's own commands inside the
  project**: Claude Code's Bash and Codex's commands run as the user,
  with nothing of Norma's around them, and can read (and, once allowed,
  write) anywhere the user can, another project's folders too; only
  what each provider asks leave for is seen here. Only Ollama's tools
  are held to the project's folders, since they are Norma's own.
  Claude Code: `--add-dir` was read from `claude --help` (2.1.353) and
  the arguments checked against a stand-in; never passed to the real
  one, so whether it takes a flag for each folder as several folders,
  and what its Read and Edit then ask about there, is not known.
  The folders are given as it is started: one added to the project
  later reaches a conversation only when its Claude Code next starts,
  and a resumed one is given them anew. Codex: its protocol takes no
  other folders (the schema of the real 0.179.0), so it is only told
  of them, in every message, which costs a sentence of tokens each
  time and stays in its thread; **its sandbox may still refuse to
  write there** (with the user's usual settings it only reads, and one
  that writes does so in the folder it was started in and where the
  user's own settings say),
  and what it asks leave for there is asked as anywhere. The sentence
  was only read by the tests, never by a real Codex. Ollama: the other
  folders are reached by a path in full only (or through `..`), a
  search with no path does not look in them, and each of the three
  tools is asked about again in each folder; Allow all, the panel's,
  covers every folder of the project. Two folders
  of a project one inside the other are one folder to the tools (the
  conversation's first). Nothing of this was tried with a real model.
  Mentions: a file of another folder is written by its path in full,
  and a name after `@` ends at a space, so one whose path has a space
  in it (`Application Support`) is put in cut there and is not read as
  one path.
- Codex in a run: a worker on a model of Codex's was only tried against
  a stand-in (`a_task_given_to_a_model_of_codexs_is_done_by_the_codex_program`,
  a task that looks) and in the headless window; never a real task, a
  change to a copy, or an approval of one, by hand. It is started in
  the task's copy under the user's own Codex settings (Norma sets
  neither approvals nor sandbox), so with the usual `on-request` and a
  sandbox that only reads each command or change a task wants asks
  leave of the user, and what it asks that way is shown as Codex says
  it (no path for a change); the run never answers it itself. For the
  planner and tasks that look, no tool is taken away (Claude Code is
  given `Read` and `Bash` only): Codex works under its own policy, the
  planner in the user's folder, not a copy. Its time is not limited
  (as Claude Code's isn't), and a Codex task is counted as one at a time
  as set on its side of the sheet. What a Codex worker spent is what
  `thread/tokenUsage/updated` says, with the doubts of Codex's above.
- Codex: built against the schema `codex app-server
  generate-json-schema` wrote for codex-cli 0.179.0-alpha.5.1, and
  tried against the real one only from a probe that asked
  `initialize`, `model/list` (GPT-6-Luna and GPT-5.6-Luna) and an
  ephemeral `thread/start` (no turn, no tokens). A turn, its words, a
  command or a change asking leave, Stop, what it spent, resuming a
  thread and pictures were only tried against a stand-in that answers
  as the schema says; never by hand in the window. Its own subagents
  (`collabAgentToolCall`, `subAgentActivity`) are shown by thread, with
  their prompts and results where reported by the parent. Direct child
  thread events remain separate and are ignored. Its plans,
  reasoning, hooks, reviews and web results are not shown (a web
  search is a card with its query). Leave to change its permissions
  (`item/permissions/requestApproval`), questions for the user
  (`item/tool/requestUserInput`), MCP elicitations and the legacy
  approvals are refused with an error, which may fail what asked. No
  Allow for the session, no amendments of its rules; Allow all answers
  its questions as it does Claude Code's. Its skills and slash
  commands are not looked at (its MCP servers are, in the sheet: see
  MCP servers). What it spent counts the thread's
  totals from when it was opened, so a resumed thread's first turn
  carries all it spent before; whether `inputTokens` holds the cached
  ones is not known. The model and effort chosen take from the next
  turn. Windows untried (it would be `codex.exe` or `codex.cmd` on the
  path, ended by closing what it reads).
- Assistant: three providers (Codex's gaps are above; the rest of this
  is of the other two). Claude Code is an agent in the chat's folder
  of the project (`assistant/folder.rs`); Ollama is a chat that is told the path of
  the folder (a system message, kept up to date when the chat's folder
  changes) and, if the model uses tools, can list, read and search it,
  each of the three asked about once for the folder and then not again
  until something else is opened or the app is quit (there is no way
  to take back the leave of one tool before that, no "allow once" for
  what is not a secret, and a question already waiting in another
  conversation is not answered by allowing the same in this one, only
  by Allow all); it changes nothing
  and runs nothing. What may hold secrets is asked about every time,
  but is told by its name alone: a key pasted into a file called
  anything else is read like any other, and a source file with
  "secret" in its name is asked about each time and passed over by a
  search of its folder. A search is of the text as it is (no regular expression; whether a
  model asks for the lines around, or for a part of a file by its
  lines, in place of reading all of it was never tried with a real
  one, nor what time it saves a run), a
  file is read 100,000 bytes at a time (32,000 for a run's worker, which
  is also sent `keep_alive` 30m; a single line longer than that is still
  given whole up to 100,000) (the model has to ask for the
  next part by its line; a line longer than that is cut and its rest
  can't be read), and one over 2 MB or not
  UTF-8 not at all. A chat opened again from the list is sent what was
  said, not what the tools answered, so the model has forgotten what it
  read. After 99 rounds of tools in one turn the model is asked once
  more with no tools and told to answer from what it found (it is not
  asked whether to go on). In a conversation, how much of what it read still fits in what
  the model is given at once is Ollama's own setting, not looked at
  here: past it Ollama leaves out the start of what was said without
  a word (only a run's workers are refused instead). Ollama is not started by the app: its server has
  to be running. No other provider but Codex yet (see the next steps). Nothing of
  a conversation's provider outlives it: closing its tab, opening
  another folder or quitting ends it, without asking, even while it
  works (what was said is kept, the answer under way is cut where it
  was). Claude Code's own history (`~/.claude`) is not listed, only
  what was said here; a kept conversation whose folder is no longer the
  project's goes on in another folder, with what was said carried and
  not as Claude Code's own conversation. Chats kept
  under a folders key other than the one a project adopted from (a set
  of folders no project was made of) are not listed. Deleting asks first, in a system dialog (only the
  method behind it was tested). Nothing limits how many are kept; the
  list shows the newest 200, each file read whole to list it. A picture
  is sent only by pasting one that was copied as a picture (a
  screenshot, Copy Image): not a file copied in Finder or Explorer
  (its path is pasted), not by dragging, and not when the clipboard has
  text as well. At most 30 MB as sent (a bitmap or TIFF is measured as
  the PNG made of it); an SVG is refused; nothing is
  made smaller before it is sent (Claude Code took a 6.7 MB PNG and one
  9,000 pixels wide; what a model of Ollama's makes of a large one was
  not tried). A sent picture is shown small and can't be opened larger,
  selected or copied. A chat opened again from the list shows what its
  pictures were, not the pictures, and Ollama is not sent them again
  (Claude Code has them in its own record). With Ollama, after a turn
  the server refused, for whatever reason, the pictures said before it
  are no longer sent: a model that can't see refuses a conversation with one in it.
  Whether a model sees is not asked beforehand; what the server answers
  is shown. Pasting was tried with the test's clipboard only, never
  the system's (a real screenshot, a TIFF from Preview, a bitmap on
  Windows). Slash commands are suggested for Claude Code and, Norma's
  own, for Codex (none for Ollama), and before a conversation of Claude Code's has started in
  the folder, only its own and the user's are listed, not the folder's
  (`.claude/commands`, its skills): those come once one has started.
  A command is sent as a message (but `/mcp`, which opens the sheet
  of MCP servers); what it changes is not followed
  here: after `/clear` what was said stays on screen though Claude
  Code forgot it, and after `/model` the button still names a model
  chosen in the menu (with none chosen, it follows from the next turn).
  Commands that only mean something in Claude Code's own terminal
  screens are listed as it lists them and answer as it answers them
  in `-p`. The menu was only seen in the headless window, in the dark
  colours. A file typed after `@` stays in the text as `@path`, which
  the model reads as a path (nothing is read for it); a name with a
  space can't be typed so, the files of the project's folders are
  suggested (labelled by folder when there are several), and the list
  is read once for those folders, not again as files are made. What is attached (a row dropped, Add to
  Chat) is told as a list of paths and lines after the message, written
  into what was said: the model reads them itself, asking as it always
  does, so lines changed since are read as they are now. The part under
  a right click is by indent, as folding has it; a closing bracket at
  the line's indent is taken, any other end is not. Dragging and the
  menu were only done in the headless window; a file dragged from Finder
  is not taken. Search (Chat → Find in Chat, Search All Chats) finds
  words as they are written (no regular expressions, no whole words),
  goes to the part a place is in, not to the words in it, and marks
  nothing there; every kept conversation is read whole at each question
  (the newest 200, as listed); what a tool said is not searched; the
  sheet has the servers' filter's limits (raw keys, no selection). No
  plan mode or questions from the model (those
  tools are turned off). Allow all is all or nothing for the folder:
  for Claude Code it lets Bash, edits and every other tool it asks
  about run unseen until turned off (each still has its card, closed,
  saying what ran); there is no "always allow" of one tool or one
  command, nothing of Claude Code's own rules is written, and the mark
  that turns it off is in the message's row only. A tool Allow all
  let run is marked Done as one Claude Code's own settings allow is,
  not told apart. A `.env` or a key Claude Code reads is not asked
  about under it: only Ollama's tools know secrets. While a turn is
  under way only the latest tool of a run is shown: the ones before it
  can't be looked at until words come after them, and a failed one
  among them shows only then, as a cross on the line of names. That
  line has no paths, and runs onto more rows when the tools are many;
  a drag along it opens it, as a click does. Which runs are opened is
  forgotten with the tab. The grouping was only seen in the headless
  window. Once a tool has been
  answered, what its card shows is cut at 60 lines, with the rest
  counted. What the model thinks is not shown, only "Working…" and how
  long the turn has been under way; how long it took is said beside
  Copy, so a turn that ended with no answer (stopped or failed before
  any words) does not say it, and a chat opened again from the list
  has forgotten it. Each second's tick also redraws the workspace,
  which observes the panel. A wide block of code moves sideways only by a sideways
  movement (two fingers, or Shift and the wheel): it has no scrollbar.
  A table wider than an answer moves sideways the same way (its
  columns as wide as their longest unbroken word needs). What is
  selected in a scrolled block is by the text's painted place, tried
  only with a double click in the headless window
  (`assistant::wide_blocks`). The text of a conversation is selected with the mouse only
  (drag, double and triple click, Shift+click) and copied as plain
  text (Copy of its right-click menu with nothing selected copies the
  whole part, an answer as its Markdown was written), the marks of lists put back but not bold, links or headings;
  no Select All there, no keys that move the selection, and a drag
  past the top or bottom scrolls only while the mouse moves. The head
  of a tool's card, the marks of a list and the name of a block's
  language are not selectable. A line break
  inside a paragraph is kept, not joined as Markdown has it; no nested
  styles across links, no footnotes, no HTML. A link to a file, and code that looks like a path or a name, goes there:
the file from any of the open folders (or by the end of its path), at
its line and column if they are written, or where the name is declared,
as Go to Definition goes (no language server; `Type::name` prefers the
files where `Type` is declared). A path that is a folder is selected and
opened in the tree, the sidebar shown for it (`code_link::find_folder`,
`Sidebar::reveal_folder`); found by the end of its path only if a listed
file is in it. A name is looked for first in the file named before it
in the same text ("`src/a.rs`, in `draw()`": `Target::Name::near`, set
in `words`), after the files of its owner; a file named in another
paragraph does not count. What is not found is said in the palette. Several files that end as written: the shortest path is taken,
without asking. Whether code is a link is guessed from its text: any
`CamelCase`, `snake_case` or `name()` is drawn as one, though it may be
declared nowhere, and a plain word (`render`) is not, though it may be.
The first click of a double click follows the link. The model chosen, the panel's width,
  whether the sessions, the editor or the sidebar are shown, and which
  chats were open are not remembered. Shown as the app starts,
  beside the sessions' 280, the sidebar's 260 and the rail's 44, it
  shares what is left of the screen with the text (the window opens
  over all of it): 572 each of a screen 1728 wide; in a window 1100
  wide its least, 280, and the text 236. Hiding the editor was only tried in
  the headless window; while it is hidden the list of
  what was opened lately is not drawn, and the menu's Save, Undo and
  the like do nothing. The list of sessions has no keys, no search and
  no way to start a chat; whether History is shown is not remembered,
  Clear all can't be undone and has no way to keep some, its dialog
  was never seen (only the method behind it was tested), and in a list
  dragged to its least width the button is cut off; every row of it (at most 200) is built at each
  draw of the workspace, so at each second's tick of a turn and each
  byte a shell writes, and its files are read whole whenever something
  is opened while it is shown. Up and Down in the message go
  by the rows as drawn; Home and End by the line, not the row. Tried with
  the real Claude Code 2.1 (a streamed answer, a tool allowed by a click,
  Stop, a change of model) and the real Ollama (at the model's layer
  only; the tools only as far as the shape of a call and of its answer,
  with qwen3.6, from a probe), in the headless window and from a probe; never by hand in the
  real window, nor an input method in the message, nor on Windows, where
  ending Claude Code relies on closing what it reads from. What a
  session spent, beside Copy, was only tried against stand-ins and
  events fed to the panel in the headless window, never against the
  real Claude Code by hand; whether the numbers of Claude Code's
  `result` are of one turn or of the whole session is not known (if of
  the session, each turn is counted again). It is the session's totals
  when the turn ended, not what the turn cost, and nothing says what it
  costs in money.
- Providers set up: Claude Code and Codex are "there" if their program
  is found, whether or not they are signed in or work; Ollama only while
  its server answers, so one started after Norma is seen when the menu
  of models or the orchestration sheet opens, or by Check again. The
  detection in `main.rs` was only compiled; everything else was tried
  in the headless window with `set_presence`, never by hand (Check
  again is clicked in no scenario). A provider uninstalled while Norma
  runs is not noticed until looked for again (only missing ones are).
  Where a provider is missing and a default chosen by hand is the model
  Norma's fallback would be, the fallback goes on to another provider's
  model.
- Limits (`agent/usage.rs`): not drawn in the profile yet. Claude
  Code's are read from the text of its `/usage` (the real 2.1.353,
  about 2 s), which may change between versions; Codex's from
  `account/rateLimits/read` of the real Codex app's codex-cli (two
  windows, 5h and week, about 2 s), as `the_real_limits_are_asked`
  (ignored) shows; several buckets, a window of no length, an error
  and a Codex that says nothing only against stand-ins. Codex's reset
  is said as a time from when it was read, not a date. The asking from
  `main.rs` was only compiled, and `/status` only seen in the headless
  window, with `set_usage` and `set_signed`. `/status` is a note of the
  panel's, kept with the chat as notes are; a chat of nothing else is
  not empty, so its message goes to the bottom. Codex's commands are
  three: no `/model` (the menu of models opens at a click's place),
  nothing of Codex's own TUI commands, and anything else typed after a
  slash is sent to Codex as before.
- Profile's limits: only seen in the headless window, in the dark
  colours, fed by `set_usage`; asking from the sheet (open, Check again)
  was only compiled. Claude Code's reset is its own text, as read;
  Codex's is counted from `resets_at` as drawn, but the sheet is drawn
  again only when something else changes, so it can lag by minutes.
  The percent is not asked again while the sheet stays open.
- Profile: it only says how each provider is; there is no Sign in or
  Sign out yet. Claude Code's answer was read from the real 2.1.348
  signed in, and Codex's from the real 0.179 signed out ("Not logged
  in", exit 1); what Claude Code says signed out, or with a key, and
  what Codex says signed in, were written for the tests from their
  help, not seen. A key in the environment that a program does not
  count as a sign-in shows as signed out. Asking runs each program once
  (about as long as it takes to start), also as the app starts; one
  that takes over 10 s is not known. A sign-in or sign-out made
  elsewhere is seen when the menu of models or the profile next opens,
  or by Check again, not before. A provider signed out is still handed
  work by a run and still chosen for new conversations, where it fails
  with its own error. `account::look` was run once against the real programs
  (`the_real_programs_are_asked`, ignored: Claude Code in, Codex out,
  about a second); the asking in `main.rs` was only compiled, and the
  sheet and the menu's heading were only seen in the headless window, in the dark colours, with
  `set_signed`; Check again is clicked in no scenario. Norma's mark is
  the constellation in one colour, not the app's coloured icon. In a
  narrow panel a long status is cut.
- Model test: the export of run 3 (Codex) was tried only on real
  threads that were not runs and on a made-up run; how Codex's agents'
  threads are linked to the run's is a guess at the format.
  `scripts/model-test.sh` was only run with `--dry-run`: no real step
  was made from it. The `orchestrate` example was run to its end only
  against a stand-in for Claude Code (a plan of a look and a task that
  writes a file git ignores, applied). `stream.py` was fed lines written
  by hand in the shapes of `claude -p --output-format stream-json` and
  `codex exec --json` (the latter's names of events and items are from
  memory of its format, not read from this Codex), and run 1's export
  from such a chat read a real session's figures; whether a `codex exec`
  thread's rollout holds the prompt as `export.py` looks for it is not
  known. Whether `--allowedTools` rules such as
  `Bash(mkdir -p investigations:*)` and `Write(investigations/**)` let
  the runs do what they need, and no more, was not tried.
- MCP servers: Codex's are listed as they are in the sheet's own
  ephemeral thread; none can be turned off or on (no way that keeps to
  the folder; the global `config.toml` is left alone); Reconnect
  reloads all of them; Cancel and the time limit stop only the sheet's
  wait, not Codex's sign-in, which still reloads if it ends later, and
  closing the sheet ends the Codex that waits for the page; a status
  Codex does not say is shown as Connecting…; `/mcp` typed to Codex
  opens the sheet on Codex's. Tried against the real 0.179 only from a probe
  (the list in an ephemeral thread, a reload); a sign-in, a reload
  from the sheet and telling a conversation only against a stand-in.
  The rest of this is of Claude Code's: Ollama is in the sheet's menu of
  providers and has none (Norma is no MCP client, so a model of
  Ollama's gets no MCP tools). A server can be connected, disconnected,
  reconnected and signed in to, and added and removed (see below), and a
  server's tools or error can't be opened (no chevrons). What is
  disconnected stays so for that folder in every later Claude Code
  there, as Claude Code's own `/mcp` keeps it; with no folder open
  nothing can be changed. Opening the sheet starts a Claude Code in the
  folder (its hooks and servers run; about 4 s until the list, with the
  owner's servers) at every opening, nothing kept between; while a
  conversation is under way that is a second one in the same folder,
  and the conversation's own is only told what was done in the sheet
  (a change made by Claude Code's own `/mcp` elsewhere, or a server
  that failed there, is not seen). A conversation started later starts
  with the servers as Claude Code has them then. Signing in: the
  requests and their answers were read from the real Claude Code
  2.1.348 from a probe (toggle, reconnect and the page asked for, of a
  server of the user's and of connectors of claude.ai's; a connector
  said to need a sign-in was connected by reaching it again), but no
  sign-in was ever finished in a browser: that the server is reached
  after the page comes back, the wait and its end were only tried
  against a stand-in. The page is opened without asking; a sign-in
  given up in the browser is waited for until Cancel or 3 minutes. The
  buttons were clicked only in the headless window, in the dark
  colours. A project server Claude Code has not been told to trust is
  listed as it says. The rows have no keys (no arrows, no Enter) and
  the filter has the palette's limits (raw keys, no selection). The
  list is asked when the sheet opens, after a change and while a
  server connects, not again after. While Setup is open, the window
  under its cover can't be clicked, a card that asks Allow or Deny
  too, until it is put away. In a list of sessions dragged narrow
  Setup's row is cut. Adding and removing: **Add and Remove were only run against
  stand-ins (a shell script as `claude`, as `codex`), never the real
  `claude mcp add/remove` or `codex mcp add/remove` from the sheet**:
  Claude Code's argument order (name, then `-e` or `-H`, then `--` and
  the command, always `-t stdio|http|sse`) is from `claude mcp add
  --help`, Codex's from its description, not a real Codex (none was
  installed where it was written). Codex's adds go to its global
  `config.toml`, so they are for every folder, and a removal there
  touches that file too; a Claude Code server of scope local or project
  is for the folder it was run in (`project` writes `.mcp.json`
  there). **A conversation already started sees a new Claude Code
  server only when its own Claude Code next starts**; it is told of
  nothing added or removed (`tell_conversations` is for toggles). What
  the provider's program says on a failure is shown (values hidden); one
  not ended in 20 s is killed and said so. A value with `;` can't be
  entered in Environment or Headers, and an argument with blanks needs
  quotes. A server set up in more than one scope is removed from the
  scope its row names. Not covered by a scenario: the first-time empty
  state, Scope with no folder open and a failed Remove. Seen only in
  the headless window, in the dark colours.
- Claude Code's subagents (the sheet's Claude Code side): listed from
  their files only, at the top of `.claude/agents/` (no subfolders, no
  plugins' agents, not Claude Code's built-in ones, which a line names),
  read again only when the side is shown, New agent is clicked or one
  is deleted, not as the files change. Nothing is edited on the sheet: a file is opened
  in the editor, and New agent takes no name (`new-agent.md`, to be
  renamed by hand; the file's name and its `name:` then differ until
  both are changed). Norma's subagents have a model each and nothing
  else to set: a description and a prompt written in
  `claude_agents.rs` that can't be changed, no fallback, no effort;
  Planner and Integrator have none (the conversation's own model plans
  and puts together), and none runs on a model of Ollama's (Claude
  Code can't). `--fallback-model` is not passed. That Claude Code took them was
  read from its answer to `initialize` (listed beside a file's agent,
  a full model id kept as given); whether it keeps to `tools` and
  hands them work as their descriptions say was not tried. On applies
  only to conversations started after it (a resumed one included).
  Only seen in the headless window, in the dark colours, against a
  stand-in.
- Orchestration: built to the run (steps 1 to 7 of
  `docs/orchestration/orchestrator-plan.md`); the run is model code with its tests,
  against a script standing in for Claude Code and a server for
  Ollama. A real planner (Haiku, through Claude Code 2.1) was asked
  once from a probe and made a plan that was read; no real task was
  ever run by it. It is started from a conversation and its plan shown
  on a card (step 8), and its changes compared and applied or let go
  (step 9), only in the headless window, in the dark colours, against
  the stand-ins. What collides between tasks is given to the
  integrator (step 10), only against the stand-in: its checks are what
  the model chooses to run, as it is told, not a command set anywhere;
  what it ran is asked of the user as any worker's Bash is, and whether
  they passed is only what it says. One integrator for all that
  collided, tried once and once on its fallback. Its work is taken
  whole, by its word: once it ended well having changed something,
  every task left out is named on the card as put in, whether or not
  it brought each in; one that ended badly brings in none. What its
  checks write that git does not ignore (a log, a cache) is in the
  changes as files added. The card's line of a task put in was seen
  only fed to the card in the headless window (in the colour of those
  left out), never after a real integrator. Apply is all or
  nothing that can be (no file by file); an open file typed in while
  the changes were being applied keeps what was typed and is not read
  again, so its next save finds the file changed on disk and asks
  (`revision_of`). A file the run changed outside the open folder (in the
  rest of its repository) is applied there too. A comparison shows no
  binary file, and is not read again if the file changes. The rows of
  the card are compared by a click (tested by calling `compare_change`). A task's model can't be changed on the card (only in the
  setup, before Run); the card has no keys. A kept conversation with
  the orchestrator keeps what was said, not a plan that waited. The
  files the summary names are drawn as links into the open folder,
  where they are not yet. `/orchestrate` is not in the menu of
  commands. Two tasks side by side that both change one
  file are put together only when a third needs both (three ways, in
  its copy); where they collide, that task fails (the integrator
  comes only at the end, for what is left out). A planner may make a task need nothing that should
  need another (Haiku made the tests of a new function apart from it). Its thread makes
  the copies and reads the patches itself, so Stop and answers wait
  while git does. The planner and the tasks that look are given
  `Read` and `Bash` and no MCP server (`--tools`, `--strict-mcp-config`;
  read back from the real 2.1's `init`), asking about commands as
  Claude Code's settings say; a worker's own subagents are passed over. A worker's tokens
  are of its last call. What the copies left after a quit or a crash
  is cleared away as the app starts (`use_runs`), which was only
  compile-checked from `main.rs`. The tools that
  change files were tried from a probe with the real qwen3.6 and
  qwen4 on one small task each (read, one edit, a new file: both did
  it right in about 20 s), never in the window. There is no tool that
  deletes or renames a file. A look is judged only by whether it wrote
  the line REPORT with something under it, never by what is there: one
  that reports nothing true is done; that a real model writes the line as it is read was
  tried once, with Haiku, from a probe. As Norma starts, a model of
  Ollama's is given what Ollama gives it (32,768 tokens on the owner's
  machine, by `ollama ps`), which one reading of a file of 100,000 bytes nearly fills:
  a look that reads CLAUDE.md and a large file is refused and goes to
  its fallback until CONTEXT is set larger, and what a larger one
  costs in memory is not looked at (Ollama is told the number and may
  refuse or swap). That Ollama refuses what does not fit (`truncate`
  and `shift` off, a 400) was tried once against the real 0.40 with a
  small model, from a probe; the run only against the stand-in, and
  no real look on qwen3.6 since, at any size of context. A context of the setup is for every
  model of Ollama's alike. What a run spent is still only said in the
  conversation: no task can write it, and nothing keeps it apart from
  the chat. The copies are made and cleared away only
  in the model's tests, against repositories made there: never yet of
  a real project, nor with submodules, LFS or a large repository; each
  copy is a whole checkout, and the untracked files are copied whole,
  however large. Copies are made one after another by whoever calls,
  and whether git takes several made at once in one repository was
  not tried. The fallback is tried once, never a third model. The
  time limit is for a model of Ollama's only, one number for the
  planner, a task and the integrator alike, counted by the clock, not
  by whether the model still writes, and from when the worker was
  hired: with more than one Ollama task at once, one that waits its
  turn at the server uses up its time waiting; a model taken off for it is
  hung up on, not unloaded, so its memory stays taken for as long as
  Ollama keeps a model (five minutes unless set otherwise; not
  checked). A task stopped alone can't be started again, and a task
  given on by hand has used up its fallback. The menu of an agent has
  no keys, covers the name of its row, and was only clicked in the
  headless window, against the stand-in; the limit was only tried in
  the model's tests, against a server that never answers, never with
  a real Ollama. A plan is
  read from answers written for the tests, never yet from a real
  planner's; whether Claude Code keeps to the shape it is asked for
  is not known. The menu of a place lists every model Claude Code
  offers, older ones too, with no search; one opened near the bottom
  of the window is moved up to fit. Only seen in the headless window,
  in the dark colours; the real Claude Code's list of models was read
  from a probe, not through the sheet by hand. What a run spent
  (`**Spent**`) was only seen in the model's tests and in the headless
  window, against the stand-ins; its numbers are what each worker's
  Claude Code or Ollama said, with the same doubt about Claude Code's.
  A file git ignores is carried only if a task names it exactly, as a
  path from the open folder on: one written elsewhere, a folder or a
  pattern is left in the copy.
  What a conversation switched to or from the orchestrator carries is
  its words only (no tools, notes or pictures), written into the
  message, not given as the provider's own history; the planner is sent
  it again with every plan, which costs tokens each time. Only tried
  against the stand-in, in the headless window.
  The review's table is only asked of the model: a reviewer that ignores
  it is wrapped (its words under a row that says so, counted as one
  finding), and a table whose severities are read wrongly counts wrongly.
  The plan card's editor sets a model and its effort, and a pick applies
  at once. Not covered by a scenario: scrolling the card's list of
  tasks (plans there have two), Show older models (no stand-in model is
  older) and Try again with its asking again after a failure. The Edit
  button, the switch of providers, the effort chips, the two-step Discard
  plan, the notice, the hint and Apply or Discard turning the
  orchestrator off were only seen in the headless window, in the dark
  colours, against the stand-ins. A run with Review off was only tried
  against stand-ins; with it off the changes carry no findings, so the
  hint "Fix review findings" is never drawn.
- Export: only what was asked and answered, with no date and no name
  of the model. Pictures are not exported (a message of pictures alone
  is "(a picture)"; pictures said with words are left out without a
  word). In a PDF, emoji are the box of a missing glyph, nothing is
  shaped (Arabic, Indic scripts and combining marks are wrong, nothing
  runs right to left), a table of many columns runs off the page, code
  has no colour and its language is not named, and a link to a file or
  a name in the code is coloured but leads nowhere. The fonts of Windows
  and Linux were never tried; with none found the PDF is in the reader's
  own Courier and letters outside Latin are `?`. The system's panel that
  asks where to save, replacing a file there, and the note of a failure
  were never seen; the PDF was looked at as a picture made of it, not in
  Preview. Exporting while an answer comes writes what there is so far.
- Find in Files: no regular expressions, no replace, no include or
  exclude patterns, no `.gitignore` (it skips what Go to File skips).
  Files that are not UTF-8 are passed over, though the editor opens
  them; so are files over 2 MB. Listing the files is not stopped by a
  newer question, only the reading of them. What was found is not
  looked for again when files change on disk or are edited, only when
  something is typed, a toggle or Enter is pressed, or the folders
  change. No keys move through the results (no F4, no arrows).
  Only seen in the headless window: the native Edit menu
  item, the real key chord and the light theme were never seen.
- Drafting a task from a chat: tried only against stand-ins (a shell
  script as Claude Code, in the model's tests and the headless window),
  never against a real Claude Code, Codex or Ollama: whether a real
  model keeps to the one JSON object, and how good what it keeps is,
  is not known. Claude Code is run with `--no-session-persistence`
  beside `--permission-prompt-tool stdio` and `--tools ""`, a mix
  never tried together with the real one (`/usage` proves the first
  with the last two but `--permission-prompt-tool`). Codex can't be
  told to use no tools: it is run read only and never asking, in the
  temp folder, never tried with the real one. Each draft starts the
  program anew and costs a turn's tokens, never counted or shown; what
  was said is sent whole up to 60,000 bytes (the oldest turns left
  out). The draft can't be edited on the card (edit the task after),
  nor is a task's epic, status or labels chosen there. Add to task…
  adds the draft as drafted for a new task (no second asking for what
  it adds). Codex's one-off thread is not ephemeral (only the servers
  sheet's is), so each draft leaves a thread in the user's Codex
  history. Drafting again replaces a draft that waits on the card
  without asking. In an agent's tab the refusal is not drawn (it has no
  message). A link in the card's description was drawn but never
  clicked. The card has no keys and was only seen in the headless
  window, in the dark colours; Cmd+Shift+T was sent by the test, the
  native Chat menu never seen.
- Tasks (issues in the code): a title, a status, a summary, a
  description, an epic, subtasks, a discussion, a branch and links; the
  labels and what a task needs can't be seen or changed. They are in
  the left panel, under the switch `Chats | Tasks`, whose choice is not
  remembered (Chats at each start) and has no keys or menu item; with
  the sessions hidden the tasks are out of sight (no other way to them
  but the tabs already open). The switch, its count and the tasks
  there were only seen in the headless window, in the dark colours.
  Chats started from a task: the block is the task as it is when the
  first message is sent (its subtasks, discussion, branch and links are
  not told), cut at 4,000 bytes of description; a chat is linked to one
  task at most, and only by New Chat from Task or Chat in the tab (no
  way to link a chat that was begun, or to change its task, but by
  unlinking); the link names the task by id, so a task deleted leaves
  "Task removed" until unlinked, and one kept under another key reads
  so too. A chat opened again counts as having told its task if any of
  its messages carried a block, of whatever task. The mark in the tree
  counts kept chats only as far as the list of kept chats (the newest
  200) was read; a chat deleted from History takes its mark with it
  only when listed again. `/orchestrate` typed in a linked chat opens
  one with no link. Only tried against a stand-in in the headless
  window, in the dark colours, with the test's mouse. Branches and
  links: a pull request is only a link, its state (`open`, `merged`,
  `closed`) as it was when found, never looked at again (Find again
  adds only those not linked; one linked already keeps its old state);
  finding is `gh` only, so GitHub only (a GitLab or Bitbucket link is
  pasted by hand), in the repository of the first folder; no pull
  request is made, and nothing is pushed, from Norma; the task keeps
  the branch's name only, so a branch renamed or deleted in git is not
  followed (the row says the old name, never "(current)"), and two
  tasks may name one branch; Create branch makes it at the commit
  checked out and carries what is changed along, as `git switch -c`
  does, and there is no way to switch back to a task's branch later
  (that is git's, or Source Control's, to do); Use current and Create
  are of the first folder's repository only, whatever the task is
  about; a link's title can't be changed (remove it and add it again);
  the links have no keys and are not selected or copied as text; git's
  words under the head when a branch could not be made stay until the
  next Use current, Create or × of that task. The real `gh` was never
  run from Norma: only stand-in scripts; its arguments and the four
  JSON fields were checked against the help of an installed gh 2.102.0,
  not by a real listing, so what a real answer looks like (and what it
  says signed out, or in a folder with no GitHub remote) was not seen.
  No link was opened in a real browser (the test reads `opened_link`).
  Not in the scenario: the buttons greyed while git is busy, a detached
  head, and the link field's Add and Cancel buttons (only Enter and
  Escape). The section was only seen in the headless window, in the
  dark colours, with the test's mouse. Discussions: a flat list, oldest first, with
  no replies or threads inside it; entries can't be reordered or moved
  to another task; only the user's own notes are edited (a finding or a
  review is kept as it came, Delete only); an entry of a kind this build
  does not know shows its word and can't be edited; a finding or review
  is a copy of the text, not a link to the conversation, which may be
  deleted since (its id is kept, and nothing shows or uses it yet); a
  whole answer is the one part right-clicked, so an answer the model
  gave in several blocks (around tools) is added a block at a time; no
  model writes or drafts anything (a task made from a chat is the next
  step). A discussion that can't be read says so and can't be changed
  or added to, in the tab or from a chat, until its file is mended by
  hand; one with an entry from a chat waiting while it is read, that
  turns out unreadable, drops that entry and says so under the sidebar's
  header (the chat says nothing then). Edit and Delete show only under
  the mouse, so they are not reached by keys; Delete asks on the row,
  not in a dialog, and can't be undone. The chat's menu lists every
  task not over (12 in view, the rest scrolling, no search), and a
  task chosen gets the entry with nothing shown but the tab, if open.
  The right click, the menu and the entries' buttons were only seen and
  clicked in the headless window, in the dark colours, with the test's
  mouse; the hover that shows Edit and Delete was never seen with a
  real mouse. Subtasks: a task's status is never worked out
  from its subtasks' (each is its own); which are opened in the tree or
  in a tab is not remembered; they are in the order they were made and
  can't be reordered; a subtask can't be made a task, or moved to
  another task, in the UI (`set_parent` is the model's only); the field
  of a new one's title closes after each one (one at a time); a
  subtask's text opened in its task's tab is selected and copied, but
  only with the test's mouse in the headless window, in the dark
  colours. There is no link to conversations, commits
  or files, no search or filter, no keys in the list or the tree (no
  arrows, Enter, Delete), and nothing undone. Epics: the order, Show
  archived and which epics are shut are not remembered (each run starts
  by name, A→Z, archived hidden, all open); a click on an epic's row
  both selects it and shuts or opens it; Move to lists at most 8 epics
  (the first in the order), so a ninth is reached only by dragging; the
  tasks inside an epic keep the list's order (not the epics'); an
  epic's name can't be changed in a task's tab; a task dragged was only
  dragged by the test's mouse in the headless window; the Remove
  dialog was never seen (only `remove_epic` was tested); an archived
  epic's tasks still count on the switch's Tasks. The field of a title has the name
  field's limits (raw keys, no selection, no input methods); the title
  can't be changed in the tab, only from the list's menu. A task's tab
  is not remembered with the workspace (as a comparison isn't), nor is
  whether its description is shown (a tab opened again starts with it
  folded away; a split copies it). What is typed in a field and not
  saved is dropped, without asking, when the tab closes by × or by
  Close Others or Close All (Cmd/Ctrl+W keeps it), when the task is
  deleted and when something else is opened. The field has the
  assistant message's limits: Home and End go by the line, Up and Down
  by rows as drawn, no Page Up or Down, Tab types nothing, no find, no
  colours for the Markdown, and its text scrolls only by the wheel and
  the caret (no scrollbar; a wheel that has nothing left to scroll in
  it scrolls the tab); it was typed in, clicked and scrolled only with
  the test's keys, mouse and wheel and `replace_text_in_range`, never a
  real keyboard, trackpad or input method. A press elsewhere in the
  tab while a field is open takes the keyboard from it, and it is not
  given back on return: a click in the field, Edit of its part, or
  Cmd/Ctrl+W is needed. Typing while the field is scrolled out of view
  was not tried. A tab being edited dragged onto a pane that already
  shows the task loses what was typed. "Updated …" is worked out as the
  head is drawn, by the wall clock, so it says "just now" until
  something else draws the tab again. A link in the summary or the
  description goes only to a web page or a file named by its whole path
  (there is no file to go from). The "Not saved" note was only tried by
  calling the sidebar directly in the test (a real Save refused needs
  the tasks being read at that moment). Adopted by a project, the
  tasks then go their own way under each key (the old key is never
  opened again by the app, so what stays there is only a copy); one the
  project already had keeps its own, so two may share a number then. Tasks kept under a key no longer opened are never cleared.
  Every row is a file read whole at each listing (no cap). Only seen in
  the headless window, in the dark colours (the tab too); the delete
  dialog was never seen (only `delete_issue` was tested), nor a write
  that fails.
- Recent: at most 10, never pruned of what is gone until it is opened.
  The native Open Recent submenu on macOS was only compile-checked, never
  seen; the in-window one draws the submenu inline and cuts long items
  (no scrolling: ten entries make File about 700 px tall). `~` for the
  home folder was checked by unit test only, not seen. A Clear chosen
  before the kept list has been read at start is undone by it. Adding a
  folder to an open set does not update its entry.
- Pictures and previews: a picture is shown whole and fitted, with no
  zoom or pan; a GIF or WebP shows its first frame only; a picture is
  never edited. Previews are of Markdown, OpenAPI/Swagger specs
  and SVG (no HTML). Mermaid diagrams are drawn by a crate of
  Rust, not by Mermaid itself: what it lays out differently, or reads
  differently, shows so (the kinds it knows, its fonts, its colours, not
  the theme a diagram names in `%%{init}%%`); a diagram that can't be
  read shows why, over its text. A diagram is a picture: its text can't
  be selected, and it is not made larger when the pane is, only smaller.
  The Markdown is read as the
  assistant's answers are (a line break in a paragraph is kept, no
  HTML, no pictures, no footnotes), and
  drawn by a copy of the assistant's drawing (`markdown_view`), not the
  same one. Its text (paragraphs, headings, items of lists, quotes,
  cells, code, and the Markdown of a spec's descriptions) is selected
  with the mouse and copied as plain text, the marks of lists put back;
  diagrams, pictures and SVG previews are not, nor what a spec draws
  outside its descriptions' Markdown (method, path, an operation's
  summary, names, types, servers, and the descriptions of parameters,
  bodies, responses and properties); no Select All, no keys that move
  the selection, the first click of a double click on a link follows
  it, and a drag past the top or bottom scrolls only while the mouse
  moves. Selecting was only tried in the headless window
  (`previewing::selecting`), in the dark colours. Code blocks and tables wider than the pane move sideways,
  by a sideways movement only (two fingers, or Shift and the wheel),
  with no scrollbar; a table's columns are as wide as their longest
  word needs, so a cell of plain words may not wrap before it scrolls.
  A long word in a paragraph still wraps by character. Only seen in the
  headless window (`previewing::wide_blocks`, which compares pixels
  before and after a sideways wheel); never with a real trackpad. A
  link to `#a-heading` is not followed. A preview follows
  its text one way only (scrolling the preview does not scroll the
  text), puts the part of the line at its top (never in the middle),
  and goes by the parts of the top of a document: a line inside a long
  list or quote is placed in proportion to its lines, not by its
  items; a tag's heading in a spec has no line, nor do a spec's
  servers, which go with the head; a spec in YAML written in flow
  style (braces) over several lines, or with keys in a multi-line
  quoted text, may be placed wrongly. Its kind is the one its file had
  when it was opened. Operations can't be folded; an external `$ref` (another
  file) is shown by name. Ctrl+K V in a terminal on Windows opens a
  preview instead of reaching the shell. Only seen in the headless
  window; the button's tooltip and a link clicked with the mouse were
  never tried.
- The sizes dragged out (sessions, assistant, sidebar, panes) are not
  remembered.
- Icons in the tree: one colour each, told from the name alone; none in
  tabs or the git list. The New File and New Folder buttons have no
  tooltip and are always shown. Only seen in the headless window; `main.rs`
  giving the app its `Assets` is only compile-checked.
- The mouse cursor over the fold marks was never seen (the headless test
  can't read it). Neither was the app's icon in the Dock. The icon in the
  Windows executable is untried, and its small sizes are PNG inside the
  `.ico`, which an old resource compiler may refuse. `scripts/bundle.sh`
  makes `Norma.app` (Info.plist, `.icns` from `assets/icon/norma.png`, an
  ad-hoc signature: it opens on the Mac it was made on, not given to
  others, which needs a Developer ID and notarization). Started from it,
  Norma waits for the login shell to say its path before the window
  opens (about 1.7 s with a heavy `.zshrc`, at most 3 s, then the path
  stays Finder's). That the path is taken was checked by running the
  shell's command alone, not inside the app; no file type opens in it.
- Dock → Quit and logout save through GPUI's quit hook (macOS
  `applicationWillTerminate`; read in the source, not tried by hand), but
  can't ask or wait: a file that can't be saved there (changed on disk,
  write error, or a background save of it in flight at that instant) can
  lose its last changes. Cmd+Q and the close button ask and wait.
- Changes made by other programs are noticed in the open folders: the
  tree lists what is there and an open file with no changes of its own is
  read again (tested with the real watcher on macOS, in the headless
  window). An open file outside the open folders is only looked at when
  its tab is clicked or the window comes back to the front (tested by
  calling the method; the activation itself is not simulated). A file
  that vanished from disk keeps showing what it held; one renamed by
  another program keeps its old name in its tab. A folder that was
  missing when it was opened is not watched once it appears. If the
  system refuses to watch, nothing says so. Every save of the editor's
  own makes one more reading of that folder.
- Sheets' text size: a model's name in the two columns of the setup is
  cut at the button's width (132) whatever the size; a note under a row's
  name is cut to one line, so at large sizes it shows less. The welcome
  keeps its share of the panel's height, so at very large sizes its top
  line is cut. Seen only in the headless window (`profile::sheets_follow_the_font_size`).
- Font size: whole sizes from 8 to 32, one for files, comparisons,
  terminals and the assistant's conversation together (no size of the
  terminal's own) and no font family; 8 to 20 for the sidebar and for
  the sessions, each on its own. The icons, indents and the bars over
  the sidebar and the sessions keep their sizes, so at 20 the labels
  nearly fill those bars. The preview's text, the assistant's message,
  tabs and buttons and the rest of the window keep their own sizes
  (previews and the assistant's message zoom, from their own). Characters are
  reckoned 8/13 of the size wide, rounded up (what Menlo and Consolas
  fit in), not measured: a font with wider characters would wrap late.
  A change made in Settings keeps the line at the top, as a zoom does.
  Only seen in the headless window.
- Zoom: remembered for each project and for No project, and one for
  files, comparisons and terminals together; one changed before No
  project was entered (a window given nothing that opens) is not
  remembered, and is replaced by the project's as folders are opened. Previews and the assistant's
  conversation and message zoom from their own sizes, not from the size
  chosen; the assistant's tabs, buttons, menu, welcome and the list of
  sessions do not, nor the rest of the window, nor a picture in its tab. A
  diagram or a picture said to the assistant is drawn larger from the
  pixels it was made with, so past 200% a diagram blurs. The wheel zooms over the text of a file, a
  preview and a conversation (not a comparison, a terminal or the
  message). A pinch on a trackpad does nothing. The
  keys were sent by the headless test, not typed on a real keyboard
  (Cmd+Shift+= arrives as Cmd++ on macOS, read in GPUI's source); the
  wheel and trackpad were simulated; the native View menu was not seen.
- Auto-save is always on; there is no setting for it or for its delay.
- A file with unsaved changes that was changed on disk can only be
  overwritten or discarded; there is no way to compare or merge.
- Ctrl+Tab goes round the tabs in order, not by most recently used as in
  VS Code. A dragged tab can't be dropped between two tabs, only onto one,
  and the row does not scroll while dragging. The menu of a tab has no
  keys and no items in the File menu. Close Others asks about each
  file that can't be saved (several such
  files at once was never tried: one prompt each is started together);
  Close All, as when other folders are opened, leaves such a file
  open, marked, without asking. Closing a file closes its previews, so
  Close Others on a preview whose file is in the same pane closes the
  preview too. The pointing hand over a tab was never seen.
- The row of tabs builds every tab, not only the ones in view (GPUI's
  `uniform_list` is vertical only), and has no scrollbar.
- Panes split to the right only. A tab can be dragged to another pane's row of tabs but not onto
  its text to make a new pane. Word Wrap and Wrap Tabs are for the whole
  window, start off, and are not remembered. The panes come back with
  their workspace (tabs, the one shown, the active pane, each tab's
  selection, top line and folds), but not how wide each was, nor what
  was typed and not yet saved (it is saved before leaving), nor a
  comparison. A file deleted meanwhile is passed over without a word;
  one that is there but can't be read comes back as a tab saying so. A
  file outside the folders comes back too. A file renamed by another
  program while closed is gone. Where the caret was is what it was at
  the last change of tabs, at leaving or at quitting: a crash keeps the
  last change of tabs. Restoring at start from `main.rs` and
  the real quit were not tried by hand.
- Two panes showing one file: a change made in one leaves the other's
  caret at the same line and offset, not on the same text, when it was
  after the change.
- With Word Wrap on, every line is looked at again after each change, on
  the UI thread (only lines too long for a row are measured). Wrapped rows
  are not indented like the start of their line. Text of a width the
  fonts give no exact answer for (some scripts) may wrap a little early or late.
- The sidebar's name field (New, Rename), the find bar's fields and the
  field of Find in Files read raw key presses: no dead keys or input
  methods, no undo. The name field has no selection and no paste. In
  the find bar's fields and in Find in Files there is a selection, but
  a text longer than the field does not move sideways (what is past
  its end is out of view, selected or not), a drag on from a double
  click does not go on by words, Alt/Cmd/Ctrl with an arrow moves one
  character, and the selection is not shown while the field is without
  the keyboard. Only seen in the headless window, in the dark colours;
  never with a real mouse or trackpad, nor Cut, Copy and Select All
  from the native Edit menu. The editor uses the system input handler
  and does not have these limits.
- Find has no regular-expression search, and matches never span lines. It
  searches the whole file on the UI thread each time the words or the text
  change, and stops counting at 10,000 (Replace All replaces them all).
  Replace does not keep the capitals of what it replaces.
- Syntax colouring is shallow: lexers, not parsers. No JSX; f-string
  braces, fenced code in Markdown and CSS in `<style>` get little or one
  colour; a `/` after `}` is taken as division. In Rust, a turbofish call
  is a name and an attribute over several lines is not coloured; in C#,
  an interpolated string is one colour and ends at a quote inside its
  braces; in Go, a capitalised name is a type unless a type or a colon
  follows it (so an exported value is a type), a type of another package
  is told from a field only by what is around it, and a conversion is a
  function. In shell scripts, keywords and builtins are coloured only
  where a command starts as the line tells (not after a `\` carried
  over, and the word after any `)` counts as one), what is inside `$(…)`
  and backticks gets no colour of its own (none at all inside double
  quotes), a `${…}` does not run over lines, `<<` followed by a name in
  arithmetic is taken for a heredoc, and only the first heredoc of a line
  is read. Only the ten languages listed under Layout.
- The first time a line far down a large file is drawn, every line above it
  is lexed on the UI thread (once; edits only redo from the changed line
  to what is on screen). Lines over 20,000 bytes are not coloured.
- The `trash` crate describes itself as unmaintained; it is used only in
  `file_ops::trash`.
- Go to Definition, Implementations and References go by the name, not
  by what the code means: there is no language server (none was
  installed to write one against). Two things with one name are not
  told apart; a name is declared where a declaring word comes before it
  on the same line (so a declaration over several lines, a field of a
  struct, a variant of an enum, a name brought in by `import`/`use` or a
  pattern such as `if let Some(x)` is not one), and only in Python,
  JavaScript, TypeScript, Rust, C# and Go (JavaScript and TypeScript are
  looked through together). Of locals, the nearest declaration above the
  caret in the same file is taken, whatever scope it is in. Go's
  interfaces have no implementations; implementations of a function are
  its declarations with a body. F12 is one item, Go to Definition: there
  is no separate declaration or type definition. Every file of the
  language is read at each question, on a background thread (files over
  2 MB are passed over), and at most 10,000 places are found. Places are
  of the text when it was searched; Back and Forward keep line numbers,
  not text, so they drift when lines are added above. Caret moves inside
  a file (clicks, arrows) are not places to go back to, only jumps and
  opening or switching files. Go to File lists the open files first, not
  by how recently they were used, honours no `.gitignore`, and lists
  the folders again each time it is opened. Its field has the name
  field's limits (raw keys, no selection, no input methods). The keys of the Go
  menu were only sent by the headless test, not typed on a real
  keyboard, and Ctrl+Shift+- on macOS is bound as `ctrl-_` from reading
  GPUI's source; the native Go menu was not seen.
- Idle memory is about 98 MB in release and has not been profiled.
- Not built yet: drag auto-scroll, file cut/copy/paste.
- A word, for a double click, is a run of letters, digits and `_` (any
  script), as for Alt+arrows: `camelCase` is one word and `a.b` three.
  A triple click on a folded line takes what is folded under it too.
  Shift with a double click extends by characters, not words. Double and
  triple clicks were only sent by the headless test, never made with a
  real mouse.

## Likely next steps

1. Build and run on Windows (never done; it needs a Windows machine or
   `llvm-rc` for cross-checking). The watcher, the key bindings and the
   in-window menu are the parts most likely to differ there.
2. Remember the rest of the layout: the sizes dragged out (sidebar,
   panes, assistant), Word Wrap and Wrap Tabs, beside the workspace as
   the tabs are (`session.rs`).
3. More languages for the colouring; the search, the first lexing and the
   wrapping of a large file off the UI thread.
4. Git: fetch (and a pull that merges or rebases, by choice), a message of several lines, selection and find in
   the view of what changed. Split downwards.
5. Go: a language server behind `symbols::search` (the question and the
   list of places it answers with stay as they are), for the languages
   whose server is installed, with the name search for the rest;
   a preview of the places, Go to Symbol, places kept as text moves.
6. Assistant: try Codex by hand (a turn, a command and a change asked
   about, Stop, a resumed thread) and show its subagents; then other
   agents through the Agent Client Protocol (Gemini, Copilot and
   OpenCode speak it over stdio, some through an adapter; Codex does
   not, it speaks its own `app-server`), as one more provider beside
   the three in `model::agent`, written against a real one that is
   installed. Then Claude Code's kept
   conversations, keeping the pictures of a chat (as files beside it),
   pictures from files and by dragging, and remembering the model chosen.
7. Tasks, the tracker's next round: link a conversation to a task, so
   its summary is sent as context; search and filter the tasks;
   remember the tasks' tabs with the workspace; see and change labels
   and what a task needs; refresh a pull request's state.
