//! Drives the real UI in a headless window: clicks and types with simulated
//! input and checks what the app did. Each scenario starts from a fresh
//! window and its own folder of files.
//!
//! This is a plain program, not the usual test harness, because the UI
//! framework has to run on the main thread.
//!
//! Set `NORMA_SCREENSHOTS=<dir>` to also save what the window shows at
//! points along the way as PNG files (macOS and Linux only), and
//! `NORMA_UI_ONLY=<words>` to run only the scenarios with those words in
//! their name.

mod agents;
mod assistant;
mod attaching;
mod changes;
mod chat_folder;
mod chat_search;
mod codex;
mod context_menu;
mod editing;
mod exporting;
mod finding;
mod folding;
mod harness;
mod highlighting;
mod issues;
mod menus;
mod navigating;
mod orchestrating;
mod orchestration;
mod preview_scroll;
mod previewing;
mod profile;
mod projects;
mod providers;
mod rail;
mod readme;
mod recent;
mod reopening;
mod resizing;
mod searching;
mod selecting;
mod servers;
mod setup;
mod source_control;
mod splitting;
mod subagents_toggle;
mod svg;
mod switching;
mod tabs;
mod task_chats;
mod tasks_switch;
mod terminals;
mod theming;
mod tree;
mod viewing;
mod workspaces;
mod wrapping;
mod zooming;

fn main() {
    let scenarios: Vec<(&str, fn())> = vec![
        (
            "menus: open folder from the list, shortcut and menu",
            menus::open_folder,
        ),
        ("menus: each File item shows its picker", menus::file_menu),
        (
            "tree: folders expand and collapse",
            tree::expand_and_collapse,
        ),
        (
            "tree: changes made on disk by something else",
            tree::changes_on_disk,
        ),
        (
            "tree: an open menu swallows clicks",
            tree::menu_swallows_clicks,
        ),
        ("tree: an icon for each kind of file", tree::icons),
        (
            "tree: the New File and New Folder buttons",
            tree::new_buttons,
        ),
        (
            "rail: the sidebar's views and the parts hidden and shown, at the right edge",
            rail::buttons,
        ),
        (
            "viewing: text, binary and long files",
            viewing::kinds_of_file,
        ),
        ("viewing: scrolling", viewing::scrolling),
        ("selecting: with the mouse", selecting::with_the_mouse),
        (
            "selecting: words and lines with double and triple clicks",
            selecting::words_and_lines,
        ),
        (
            "selecting: copy from the menu, select all",
            selecting::from_the_menu,
        ),
        ("editing: typing and moving the caret", editing::typing),
        (
            "editing: undo, redo and the clipboard",
            editing::undo_and_clipboard,
        ),
        (
            "editing: deleting a word back and on",
            editing::deleting_words,
        ),
        (
            "editing: Shift+Tab takes a level of indent",
            editing::outdenting,
        ),
        ("editing: saving", editing::saving),
        (
            "editing: unsaved changes are kept and guarded",
            editing::unsaved_changes,
        ),
        (
            "editing: composed text and read-only files",
            editing::composing_and_read_only,
        ),
        (
            "highlighting: each language, and after edits",
            highlighting::languages,
        ),
        ("finding: the find bar", finding::in_a_file),
        ("finding: replacing", finding::replacing),
        (
            "finding: selecting in the fields of the bar",
            finding::selecting_in_the_fields,
        ),
        ("tabs: opening and closing files", tabs::opening_and_closing),
        ("tabs: changes are saved by themselves", tabs::auto_saving),
        (
            "tabs: the tree follows, and tabs are dragged",
            tabs::following_and_dragging,
        ),
        (
            "tabs: the buttons at the end of the row, the menu of a tab",
            tabs::the_menu_of_a_tab,
        ),
        ("wrapping: long lines on several rows", wrapping::word_wrap),
        ("wrapping: deep in a long file", wrapping::deep_in_a_file),
        (
            "wrapping: home and end by rows",
            wrapping::home_and_end_by_rows,
        ),
        (
            "zooming: keys, menu and wheel, and the percentage",
            zooming::zooming,
        ),
        ("zooming: a preview beside its text", zooming::previews),
        (
            "zooming: the assistant's conversation and message",
            zooming::assistant,
        ),
        (
            "zooming: the assistant is shown as the app starts",
            zooming::assistant_at_start,
        ),
        ("folding: parts of the text under a line", folding::folding),
        (
            "navigating: go to file and line, back and forward",
            navigating::files_and_lines,
        ),
        (
            "navigating: definitions, implementations, references",
            navigating::names,
        ),
        ("splitting: panes side by side", splitting::side_by_side),
        ("splitting: tabs on several rows", splitting::wrapped_tabs),
        (
            "workspaces: several folders, save and open",
            workspaces::save_and_open,
        ),
        (
            "recent: listed, opened again, forgotten",
            recent::opened_again,
        ),
        ("recent: kept between runs", recent::kept_between_runs),
        (
            "context menu: copy path, rename, new, delete",
            context_menu::file_operations,
        ),
        (
            "context menu: workspace folders",
            context_menu::workspace_folders,
        ),
        (
            "resizing: the sidebar and the panes are dragged",
            resizing::dragging_the_lines,
        ),
        (
            "searching: find in files, in every open folder",
            searching::in_all_folders,
        ),
        (
            "searching: selecting in the field",
            searching::selecting_in_the_field,
        ),
        (
            "issues: made, moved on, renamed, deleted and kept for what is open",
            issues::keeping_issues,
        ),
        (
            "issues: a task in a tab, its summary and its description folded away",
            issues::issue_tabs,
        ),
        (
            "issues: epics made, ordered, shut, archived and removed, tasks moved between them",
            issues::epics,
        ),
        (
            "issues: subtasks in the tab of their task and in the tree, moved and deleted with it",
            issues::subtasks,
        ),
        (
            "issues: a task's discussion, notes added, edited and deleted, kept, and from chats",
            issues::discussions,
        ),
        (
            "issues: from the assistant, findings and reviews added to a task's discussion",
            issues::from_the_assistant,
        ),
        #[cfg(unix)]
        (
            "issues: a task drafted from the chat by its model, made or added to a task",
            issues::drafted_from_the_chat,
        ),
        #[cfg(unix)]
        (
            "issues: a task's branch and links, made with git, found with gh, kept",
            issues::branches_and_links,
        ),
        (
            "issues: the switch Chats | Tasks of the left panel, its count, a task opened",
            tasks_switch::switch,
        ),
        #[cfg(unix)]
        (
            "issues: chats started from a task, its chip, its block, its mark",
            task_chats::started_from_a_task,
        ),
        (
            "source control: colours in the tree, the list of changes",
            source_control::changes,
        ),
        (
            "source control: the menu, discarding, committing and pushing",
            source_control::committing,
        ),
        (
            "source control: Stage All and Unstage All",
            source_control::staging_all,
        ),
        (
            "source control: pull, with an open file",
            source_control::pulling,
        ),
        (
            "changes: marks beside the lines that differ from git's",
            changes::gutter_marks,
        ),
        (
            "changes: what changed in a file, from the list",
            changes::comparing,
        ),
        (
            "changes: a file left to settle by a merge",
            changes::conflicts,
        ),
        (
            "terminals: drawing, resizing, tabs and buttons",
            terminals::drawing,
        ),
        #[cfg(unix)]
        ("terminals: a real shell", terminals::a_shell),
        (
            "terminals: names typed on the tabs, and their menu",
            terminals::renaming,
        ),
        #[cfg(unix)]
        (
            "terminals: there again when a workspace is opened again",
            terminals::remembering,
        ),
        (
            "theming: dark, light and the system's",
            theming::dark_and_light,
        ),
        (
            "theming: the size of the text of files, chosen in Settings",
            theming::font_size,
        ),
        (
            "font: the sizes of the sidebar and the sessions, chosen in Settings",
            theming::list_font_sizes,
        ),
        (
            "font: the conversation drawn at the size of the text of files",
            theming::conversation_font_size,
        ),
        (
            "assistant: a conversation drawn as Markdown, with tools",
            assistant::drawing,
        ),
        (
            "assistant: wide code and tables move sideways",
            assistant::wide_blocks,
        ),
        (
            "assistant: a message of several lines, typed and selected",
            assistant::typing,
        ),
        (
            "assistant: its width, the terminals beside it, another folder",
            assistant::layout,
        ),
        #[cfg(unix)]
        (
            "assistant: a conversation with a stand-in for Claude Code",
            assistant::talking,
        ),
        #[cfg(unix)]
        (
            "assistant: the menu of models, Claude Code's and Ollama's",
            assistant::models,
        ),
        #[cfg(unix)]
        (
            "assistant: Codex's models in the menu, and a conversation with a stand-in",
            codex::talking_to_codex,
        ),
        #[cfg(unix)]
        (
            "assistant: Codex's commands, carried out by Norma with no turn",
            codex::codex_commands,
        ),
        #[cfg(unix)]
        (
            "providers: one not set up is not offered, and every place starts with none",
            providers::one_not_set_up_is_not_offered,
        ),
        #[cfg(unix)]
        (
            "providers: with none set up the panel says what to install",
            providers::none_set_up,
        ),
        (
            "setup: one row opens a popup of sections that outlives a change of chat",
            setup::popup,
        ),
        (
            "profile: Setup's section that says how each provider is",
            profile::profile_sheet,
        ),
        (
            "profile: the sheets and the welcome follow the size of the code font",
            profile::sheets_follow_the_font_size,
        ),
        #[cfg(unix)]
        (
            "assistant: the commands of Claude Code, suggested after a slash",
            assistant::commands,
        ),
        #[cfg(unix)]
        (
            "assistant: the folder a chat works in, chosen under the message and kept",
            chat_folder::chosen_and_kept,
        ),
        #[cfg(unix)]
        (
            "assistant: a chat's folder as folders are added and taken out, and opened again",
            chat_folder::follows_the_project,
        ),
        #[cfg(unix)]
        (
            "assistant: files typed after @ and attached to the message",
            attaching::attaching,
        ),
        (
            "assistant: lines of a file added to the chat from the editor",
            attaching::adding_lines,
        ),
        (
            "assistant: searching what was said, in one chat and in all",
            chat_search::searching_chats,
        ),
        (
            "assistant: a model of Ollama's reads a file, once allowed",
            assistant::reading,
        ),
        #[cfg(unix)]
        (
            "assistant: Allow all, for Claude Code and Ollama, until left",
            assistant::allowing_all,
        ),
        #[cfg(unix)]
        (
            "assistant: a picture pasted into a message and sent with it",
            assistant::pictures,
        ),
        (
            "assistant: what was said, selected and copied",
            assistant::selecting,
        ),
        (
            "assistant: the list of sessions at the left of the window",
            assistant::sessions,
        ),
        (
            "assistant: providers that are not there",
            assistant::no_providers,
        ),
        #[cfg(unix)]
        (
            "assistant: chats kept with the workspace",
            assistant::history_kept,
        ),
        (
            "assistant: hiding and showing the sessions, the editor, the panel and the sidebar",
            assistant::hiding_sides,
        ),
        (
            "assistant: the parts of a window with room for them",
            assistant::parts,
        ),
        (
            "assistant: how long a turn has been under way, and took",
            assistant::timing,
        ),
        (
            "assistant: what a session spent, beside Copy under each turn",
            assistant::spent_tokens,
        ),
        (
            "assistant: the dot on a tab, green while its model works",
            assistant::working_dot,
        ),
        (
            "assistant: the menu of a tab, Close, Close Others, Close All",
            assistant::tab_menu,
        ),
        (
            "assistant: closing a working chat asks first, Keep open or Close",
            assistant::closing_asks,
        ),
        ("previewing: a picture in its tab", previewing::pictures),
        ("previewing: Markdown beside its text", previewing::markdown),
        ("previewing: the Open Preview button", previewing::button),
        (
            "previewing: dragged back onto its file",
            previewing::preview_dragged_back,
        ),
        (
            "previewing: wide blocks move sideways",
            previewing::wide_blocks,
        ),
        (
            "previewing: text selected with the mouse and copied",
            previewing::selecting,
        ),
        (
            "previewing: Mermaid diagrams in Markdown",
            previewing::diagrams,
        ),
        (
            "previewing: OpenAPI specs beside their text",
            previewing::specs,
        ),
        (
            "preview scrolling: Markdown follows its text",
            preview_scroll::markdown,
        ),
        (
            "preview scrolling: a spec follows its text",
            preview_scroll::spec_follows,
        ),
        (
            "readme: the picture at the top of the README",
            readme::picture,
        ),
        #[cfg(unix)]
        (
            "agents: the tree under the sessions, the menu over the message",
            agents::tree,
        ),
        (
            "agents: those left at work once a turn is over",
            agents::background,
        ),
        (
            "agents: an agent's own conversation in a tab of its own",
            agents::tabs,
        ),
        #[cfg(unix)]
        (
            "agents: what Claude Code writes of them, read from a program",
            agents::recorded,
        ),
        #[cfg(unix)]
        (
            "agents: how hard a model thinks, chosen beside it",
            agents::effort,
        ),
        #[cfg(unix)]
        (
            "assistant: Claude Code asked to prefer subagents, by a switch",
            subagents_toggle::request,
        ),
        #[cfg(unix)]
        (
            "assistant: the MCP servers, connected, disconnected and signed in to",
            servers::listed,
        ),
        #[cfg(unix)]
        (
            "assistant: Codex's MCP servers, listed, reloaded and signed in to",
            servers::codex,
        ),
        #[cfg(unix)]
        (
            "assistant: an MCP server added by the sheet's form and removed, of servers",
            servers::configured,
        ),
        #[cfg(unix)]
        (
            "assistant: the orchestration's models, chosen and kept",
            orchestration::set_up,
        ),
        #[cfg(unix)]
        (
            "assistant: Claude Code's subagents, listed, made, and Norma's given",
            orchestration::claude_side,
        ),
        #[cfg(unix)]
        (
            "assistant: Codex's models for the places, and its own side",
            orchestration::codex_side,
        ),
        #[cfg(unix)]
        (
            "assistant: a model's effort for a place and a subagent",
            orchestration::efforts,
        ),
        #[cfg(unix)]
        (
            "assistant: the orchestrator's plan, cancelled, then run",
            orchestrating::planned_and_run,
        ),
        #[cfg(unix)]
        (
            "assistant: one task of the orchestrator's given on and stopped, and the orchestrator turned off",
            orchestrating::one_task_given_on_and_stopped,
        ),
        #[cfg(unix)]
        (
            "assistant: the orchestrator turned on and off in place after something was said",
            orchestrating::switched_in_place,
        ),
        #[cfg(unix)]
        (
            "assistant: what the orchestrator's run changed, applied and discarded",
            orchestrating::changes_applied_and_discarded,
        ),
        #[cfg(unix)]
        (
            "assistant: a task's model chosen on the orchestrator's plan card (orchestrating)",
            orchestrating::a_tasks_model_edited,
        ),
        #[cfg(unix)]
        (
            "assistant: every provider's models on the plan card, and a plan discarded only when asked twice (orchestrating)",
            orchestrating::every_providers_models_and_a_safe_discard,
        ),
        #[cfg(unix)]
        (
            "assistant: the Review switch in a conversation with the orchestrator (orchestrating)",
            orchestrating::review_switch,
        ),
        (
            "assistant: links to files, lines and names in the code",
            assistant::links,
        ),
        (
            "assistant: a conversation exported as Markdown and as a PDF",
            exporting::conversation,
        ),
        #[cfg(unix)]
        (
            "reopening: the tabs and the zoom of a workspace come back",
            reopening::tabs_come_back,
        ),
        (
            "svg: an SVG file previewed as a picture",
            svg::preview_of_an_svg,
        ),
        (
            "projects: folders opened as projects, kept apart from No project",
            projects::opened_as_projects,
        ),
        (
            "projects: what was left open in No project comes back",
            projects::no_project_remembered,
        ),
        (
            "switching: the switcher of projects, New project, chips, start cards",
            switching::switching,
        ),
    ];
    let only = std::env::var("NORMA_UI_ONLY").ok();
    for (name, scenario) in scenarios {
        if only.as_deref().is_some_and(|only| !name.contains(only)) {
            continue;
        }
        scenario();
        println!("ok   {name}");
    }
    println!("ui test passed");
}
