# Orchestrator: diagrams

The pictures for [the plan](orchestrator-plan.md). Each is of the design
as the owner decided it.

## 1. The components

Who knows whom. The window knows the orchestrator only as one more
provider behind `Session`; the orchestrator knows the two real providers
the same way.

```mermaid
flowchart TD
    User([User])
    Panel["Assistant panel: message, plan card, agents, changes card"]
    Editor["Editor: open files, comparisons"]
    Run["orchestration/run.rs: a run, behind Session"]
    Brain["plan.rs, schedule.rs, route.rs"]
    Rooms["room.rs, integrate.rs"]
    Sessions["agent.rs: one Session a task"]
    Claude["claude.rs: Claude Code"]
    Ollama["ollama.rs: Ollama"]
    Files["files.rs: look, and now write"]
    Git["git.rs: snapshot, worktree, patch"]
    Copies[("Copies, in the app's own folder")]
    Folder[("The open folder")]

    User --> Panel
    Workspace["Workspace"]
    Panel -->|Session| Run
    Panel -->|says Apply| Workspace
    Workspace --> Editor
    Run --> Brain
    Run --> Sessions
    Run --> Rooms
    Sessions --> Claude
    Sessions --> Ollama
    Ollama --> Files
    Rooms --> Git
    Claude -->|works in| Copies
    Files -->|works in| Copies
    Git -->|makes, reads| Copies
    Git -.->|reads only| Folder
    Editor -->|writes| Folder
```

## 2. One run, from the message to the files

```mermaid
sequenceDiagram
    actor User
    participant Panel as Assistant panel
    participant Run as Run
    participant Planner as Planner (Claude Code)
    participant Git as git
    participant W1 as Worker 1 (Ollama)
    participant W2 as Worker 2 (Claude Code)
    participant Integrator as Integrator (Claude Code)
    participant Workspace as Workspace
    participant Editor as Editor

    User->>Panel: /orchestrate add login, validation, tests
    Panel->>Run: Session::send
    Run->>Planner: the request, tools that only look
    Planner-->>Run: the plan as JSON
    Run-->>Panel: Event::Planned (tasks, models)
    User->>Panel: Run
    Panel->>Run: Session::run, with the models chosen
    Run->>Git: snapshot of the folder as it is
    par Task 1
        Run->>Git: copy for task 1
        Run->>W1: task 1, in its copy
        W1-->>Run: said, tools used
        W1-->>Run: turn ended
        Run->>Git: patch of copy 1
    and Task 2
        Run->>Git: copy for task 2
        Run->>W2: task 2, in its copy
        W2-->>Run: asked: Bash
        Run-->>Panel: card: Allow or Deny
        User->>Panel: Allow
        Panel->>Run: answer
        W2-->>Run: turn ended
        Run->>Git: patch of copy 2
    end
    Run->>Git: both patches into the copy of the whole
    Run->>Integrator: settle what collided, run the checks
    Integrator-->>Run: turn ended
    Run-->>Panel: Event::Changed (files, what was done)
    User->>Panel: Apply
    Panel->>Workspace: AssistantEvent::Apply
    Workspace->>Editor: the changed files
    Editor->>Editor: hold writes, write, read again
    Editor-->>User: the files as changed
```

## 3. What becomes of a task

```mermaid
flowchart TD
    Waiting(["Waiting"])
    Ready(["Ready"])
    Skipped(["Skipped"])
    Running(["Running, or asking for leave"])
    Done(["Done"])
    Failed(["Failed"])

    Waiting -->|needs done| Ready
    Waiting -->|a need failed| Skipped
    Ready -->|place free| Running
    Running -->|patch taken| Done
    Running -->|turn failed| Failed
```

- **Needs done**: every task it depends on is Done.
- **Place free**: fewer tasks of its provider are running than may at
  once.
- **Asking**: a running task whose tool waits for Allow or Deny; it
  keeps its place meanwhile.
- **Fallback**: a task whose default model failed goes back to Ready
  once, for its fallback (not drawn: the renderer tangles arrows that
  go back). Failed again, or with no fallback, it stays Failed, and
  what depends on it is Skipped.
- **Stop**, from any of them, makes a task Stopped.

## 4. What becomes of a run

```mermaid
flowchart TD
    Planning(["Planning"])
    Proposed(["Proposed"])
    Working(["Working"])
    Integrating(["Integrating"])
    Reviewing(["Reviewing"])
    Applied(["Applied"])
    Dropped(["Dropped"])

    Planning -->|plan read| Proposed
    Proposed -->|Run| Working
    Working -->|tasks over| Integrating
    Integrating --> Reviewing
    Reviewing -->|Apply| Applied
    Reviewing -->|Discard| Dropped
```

Stop while planning, working or integrating, Cancel on the plan card,
and a plan that can't be read all end the run with nothing changed.

## 5. Where a change goes

Nothing is written into the open folder until Apply. A file the user
changed meanwhile is never written over.

```mermaid
flowchart TD
    Folder[("The open folder")]
    Snapshot["Snapshot (git stash create): the folder as the run began"]
    CopyA["Copy of task A (a git worktree)"]
    CopyB["Copy of task B (a git worktree)"]
    Clash{"Do the patches collide?"}
    Fixer["Integrator, a stronger model"]
    Whole["Copy of the whole"]
    Card["Changes card"]
    Gone["Copies removed"]
    Same{"File still as in the snapshot?"}
    Merge{"Do the two changes merge?"}
    Write["Written by the editor's rules"]
    Left["Left as it is, and said so"]

    Folder --> Snapshot
    Snapshot --> CopyA
    Snapshot --> CopyB
    CopyA -->|patch A, its own work only| Clash
    CopyB -->|patch B| Clash
    Clash -->|no| Whole
    Clash -->|yes| Fixer
    Fixer --> Whole
    Whole --> Card
    Card -->|Discard| Gone
    Card -->|Apply| Same
    Same -->|yes| Write
    Same -->|no| Merge
    Merge -->|yes| Write
    Merge -->|no| Left
```

What is written goes into the open folder; the snapshot and the copies
never do.

## 6. Which model a piece of work gets

The defaults and the fallbacks are the user's, from the Orchestration
sheet.

```mermaid
flowchart TD
    Work["A task, the planner or the integrator"]
    Chosen{"A model chosen on the plan card?"}
    Own["The one chosen"]
    Default["The default of its kind"]
    There{"Can it be asked?"}
    Ask["It is asked"]
    Well{"Did the work come of it?"}
    Done(["Done"])
    Has{"Is there a fallback, not tried yet?"}
    Fallback["The fallback is asked"]
    Failed(["Failed: what needs it is skipped"])

    Work --> Chosen
    Chosen -->|yes| Own
    Chosen -->|no| Default
    Own --> There
    Default --> There
    There -->|yes| Ask
    There -->|no| Has
    Ask --> Well
    Well -->|yes| Done
    Well -->|no| Has
    Has -->|yes| Fallback
    Has -->|no| Failed
    Fallback --> Well
```

"Can it be asked": its provider is there (Ollama running, Claude Code
installed) and still offers the model.

## 7. The setup

```mermaid
flowchart TD
    Row["ORCHESTRATION, a row of the list of sessions"]
    Sheet["The sheet, over the assistant"]
    Kinds["A row a kind of work: Planner, simple, look, medium, hard, Integrator"]
    Menus["Default and Fallback: a menu of the models each"]
    Limits["How many at once: Claude Code, Ollama"]
    Models["The models offered: Claude Code's, Ollama's"]
    Setup["orchestration.rs: the setup"]
    File[("orchestration.json, beside the settings")]
    Route["route.rs"]
    Schedule["schedule.rs"]
    Card["The plan card: each task's default and fallback"]

    Row -->|click| Sheet
    Sheet --> Kinds
    Sheet --> Limits
    Kinds --> Menus
    Models --> Menus
    Menus -->|a choice| Setup
    Limits --> Setup
    Setup --> File
    Setup -->|as it is at Run| Route
    Setup -->|as it is at Run| Schedule
    Route --> Card
```
