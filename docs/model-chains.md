# Model chains

A **model chain** is a model on your machine, run by Ollama, with
another to fall back on. Claude Code can hand a chain a task: the
chain's first model does it, and the fallback takes over if the first
fails. Claude decides when, guided by each chain's description, and
checks what comes back.

The point is to have Claude keep the hard part (planning, editing,
running things) and hand the simple, wordy parts to a model that costs
nothing to run and keeps the text on your machine.

## Making a chain

1. Click **MODEL CHAINS** at the bottom of the list of sessions, under
   MCP SERVERS. A sheet opens over the assistant.
2. Click **Add** and fill in the form:
   - **Name**: how Claude names the chain when it hands it a task.
   - **Description**: what the chain is for, for example "short summaries
     and first drafts". This is what Claude reads to decide when to use
     it, so write it for Claude.
   - **Model**: the model that gets the task.
   - **Fallback**: the model that takes it if the first fails, or None.
3. **Save**, or Enter. Escape puts the form away.

The models are the ones Ollama has. A model Ollama no longer has (or
with Ollama not running) is greyed out. **Edit** shows a chain in the
same form; **Delete** asks for a second click. The chains are for the
whole app, kept in `chains.json` beside the settings.

## How a task is handed over

While there is at least one chain, each new conversation with Claude
Code is given Norma's own MCP server, beside your own servers. It
offers one tool, `delegate`, which takes a chain's name and the task.

```mermaid
flowchart TD
    A[You ask Claude Code] --> B{Claude: is a part of it for a chain?}
    B -- no --> C[Claude does it itself]
    B -- yes --> D[A card asks you: Allow or Deny]
    D -- Deny --> C
    D -- Allow --> E[The chain's first model is asked]
    E --> F{Did it answer?}
    F -- no --> G{Is there a fallback?}
    G -- yes --> H[The fallback is asked]
    H --> F
    G -- no --> I[Claude is told no model answered]
    I --> C
    F -- yes --> J[Claude gets the answer, and who gave it]
    J --> K[Claude checks it and goes on]
```

```mermaid
sequenceDiagram
    participant U as You
    participant C as Claude Code
    participant N as Norma
    participant O as Ollama

    U->>C: a request
    C-->>U: card: may it hand a chain a task?
    U->>C: Allow
    C->>N: delegate: chain, task
    N->>O: the task, to the first model
    alt it answers
        O-->>N: answer
    else it fails
        O-->>N: error
        N->>O: the task, to the fallback
        O-->>N: answer
    end
    N-->>C: answer, and which model gave it
    C-->>U: the result
```

- **What counts as failing:** Ollama is not running, the model can't be
  loaded, the request is refused, or the model says nothing.
- **What the model sees:** only the task as Claude wrote it. It can't
  read your files or run anything, so Claude has to put in the task
  everything it needs.
- **Visible:** the call is a card in the conversation like any other
  tool, with the task and what came back, including which model
  answered.
- **Stop** stops a task under way, and so does closing the conversation.

## Where the router went

The router sketched earlier (rules, then a small model sorting tasks into
simple and hard) is Claude itself here: it decides what to hand over,
going by the descriptions you write.

```mermaid
flowchart LR
    A[Task] --> B{Claude: simple?}
    B -- no --> C[Claude]
    B -- yes --> L[A chain]
    L --> K{Answered?}
    K -- no --> C
    K -- yes --> R[Claude checks it]
    R --> D[Answer]
    C --> D
```

## Limits

- Only Ollama's models can be in a chain: Claude Code is the one handing
  tasks over.
- A conversation started before the first chain was made is not given
  the server. A chain made, renamed or deleted later is offered as it is
  when Claude asks for the list, which it may do only once.
- Claude Code is told to wait up to 10 minutes for a task.
- The model gets no files or tools: nothing it does changes anything.
