//! The MCP servers of a provider: MCP servers, a row of the list of
//! sessions over Agents, and `/mcp` typed to Claude Code, open a sheet
//! over the assistant, in place of the conversation: the provider chosen
//! by a switch in its head (Claude Code, Codex where it may be asked,
//! Ollama), a line of what that provider's servers are, its servers under
//! where each is set up, with how each is doing, filtered by what is
//! typed over them, and on each row what can be done to it: Connect,
//! Disconnect, Reconnect, Sign in, and Remove for one the user set up
//! themselves. Add server, beside the filter, opens a form in place of
//! the list.
//!
//! Adding and removing go through the provider's own program
//! (`model::agent::server_config`: `claude mcp add`, `codex mcp remove`…),
//! run on a background thread; nothing is written here. **What is typed
//! into the form is kept only while the form is open**: it is dropped
//! with the form (added, cancelled, another provider, the sheet put
//! away), written nowhere, and the values of environment variables and
//! headers are drawn as `•••` once their field is left.
//!
//! Claude Code runs the servers itself, and the sheet has a Claude Code
//! of its own to ask and to have do things: started in the open folder as
//! the sheet opens, with nothing said to it, and ended as it is put away.
//! In the folder, because Claude Code keeps a server turned off for the
//! folder it runs in (in its own `~/.claude.json`, nothing here). What is
//! done is told to the conversations' own Claude Codes too, which would
//! otherwise go on as they were started. Signing in is reaching the
//! server again, which is enough where the user has signed in already,
//! or else the page Claude Code names, opened in the user's browser, and
//! then waiting for the server to be reached. Ollama runs none, and the
//! sheet says so.
//!
//! Codex is asked the same way, of a `codex app-server` of the sheet's
//! own in the folder, with a thread it keeps nowhere and nothing said in
//! it: how its servers are doing in that thread. Its servers are reached
//! again all together (whichever row is clicked) and signed in to at
//! once, in the browser, Codex hearing the page come back itself; they
//! are not turned off or on here. What is done is told to the
//! conversations' own Codexes, which reload their servers.

use std::{
    cell::RefCell,
    collections::HashMap,
    ops::Range,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::{
    AnyElement, Bounds, ClickEvent, Context, Div, FocusHandle, KeyDownEvent, MouseButton, Pixels,
    SharedString, Stateful, Task, UniformListScrollHandle, Window, canvas, div, prelude::*, px,
    uniform_list,
};

use super::{AssistantPanel, ChatId, Offers, SIDE_SWITCH_WIDTH};
use crate::{
    app::actions::{
        CloseFile, Copy, Cut, Find, FindNext, FindPrevious, GoToDefinition, GoToImplementations,
        GoToReferences, Paste, Redo, Replace, SelectAll, SendMessage, StopAgent, Undo,
    },
    model::{
        agent::{
            self, Event, Options, Provider, Session,
            server_config::{self, NewServer, Scope, Transport},
            servers::{Change, Health, Server, SignIn, any_pending, groups},
        },
        text_field::TextField,
    },
    ui::{
        icons::{self, icon},
        settings::{sessions_height, sessions_text},
        theme::theme,
        zoom::{sheet_height, sheet_text},
    },
};

/// How tall a row of the list is, a heading's as a server's.
pub const SERVER_ROW_HEIGHT: f32 = 30.;
/// How wide each button at the right of a server's row is.
pub const SERVER_BUTTON_WIDTH: f32 = 76.;
/// How tall the row of the list of sessions that opens the sheet is, at
/// the default size of the sessions' text. It is over Agents, at the
/// bottom of the list, under the line that parts them from the sessions.
pub const SERVERS_ENTRY_HEIGHT: f32 = 28.;
/// How often a server the user is signing in to is looked at again, and
/// for how long.
pub const SIGN_IN_POLL: Duration = Duration::from_secs(2);
pub const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(180);
/// How tall the line under the head is that says what the provider's
/// servers are: room for two rows of it in a narrow panel.
pub const SERVERS_ABOUT_HEIGHT: f32 = 32.;
/// How tall the line over the list is that says what was just added or
/// removed.
pub const SERVERS_SAID_HEIGHT: f32 = 24.;
/// How wide Add server, at the right of the filter, is.
const ADD_BUTTON_WIDTH: f32 = 88.;
/// How tall a row of the form is, and how wide its labels are.
const FORM_ROW_HEIGHT: f32 = 32.;
const FORM_LABEL_WIDTH: f32 = 96.;
/// What is said of Ollama, which runs no MCP servers: no failure.
const OLLAMA_RUNS_NONE: &str = "Ollama models get no MCP tools: Norma is not an MCP client.";
/// What is said where a provider has no server yet.
const NO_SERVERS: &str = "No MCP servers yet. Add one to give the model tools.";
/// What a provider's servers are, in a line under the head.
const CLAUDE_ABOUT: &str =
    "Per folder or for you; changes reach a conversation when its Claude Code next starts";
const CODEX_ABOUT: &str = "From your Codex config, for every folder";
/// What is said of a list asked with no folder open, of Claude Code.
const NO_FOLDER: &str = "Open a folder to connect or disconnect servers: Claude Code keeps \
     that for each folder.";

/// The sheet, open over the assistant.
pub(super) struct ServersSheet {
    /// The conversation it was opened over: once another is shown, it is
    /// put away.
    pub(super) chat: ChatId,
    /// Whose servers it lists.
    provider: Provider,
    /// Its provider's program can be run here, to add and remove servers.
    configures: bool,
    /// The form a server is added with, open in place of the list.
    form: Option<ServerForm>,
    /// The server being removed: asked about on its row, then removed.
    removing: Option<Removing>,
    /// What was just added or removed, said over the list.
    said: Option<String>,
    /// The program that adds or removes a server, while it runs: dropped
    /// with the sheet, so what it says then is nobody's.
    config_task: Option<Task<()>>,
    /// Where what the tests click was painted last.
    spots: Spots,
    /// The Claude Code or Codex started for the sheet alone, and what
    /// hears it.
    session: Option<Session>,
    _woken: Option<Task<()>>,
    /// It runs in the open folder: what is done to a server is kept for
    /// that folder.
    in_folder: bool,
    listed: Offers<Vec<Server>>,
    filter: TextField,
    scroll: UniformListScrollHandle,
    /// Counts what was asked, so that only the newest answer is waited
    /// for.
    asked: u64,
    /// Asks again a moment later while a server is still being reached;
    /// or says that the list was not answered.
    again: Option<Task<()>>,
    /// When it was last opened or a server changed, by the executor's
    /// clock: a server still being reached
    /// [`agent::claude::SERVERS_TIMEOUT`] later is asked no more.
    opened: Instant,
    /// The keyboard is to go to the filter when the sheet is next drawn.
    focus_pending: bool,
    /// The change asked of a server, until the list after it is heard.
    changing: Option<Changing>,
    /// Says the change was not answered, if it is not.
    change_timer: Option<Task<()>>,
    /// Why the last change could not be done.
    failure: Option<String>,
    /// The server the user is signing in to in their browser.
    waiting: Option<Waiting>,
}

/// A change asked of a server.
struct Changing {
    name: String,
    change: Change,
    stage: Stage,
    /// The key of what Claude Code was asked, which its answer carries:
    /// answers come later, and one to something else is not this one's.
    request: String,
}

/// How far a change has got.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// Claude Code was asked to do it.
    Asked,
    /// Where the user signs in was asked: reaching the server was not
    /// enough.
    Page,
    /// It is done: what the server is now is asked.
    Done,
}

/// A server the user is signing in to in their browser.
struct Waiting {
    name: String,
    /// The page they were sent to.
    url: String,
    since: Instant,
    /// The key of the last look at the server, while it is not answered:
    /// it is not looked at again before.
    look: Option<String>,
    /// The key of the sign-in, where the provider hears the page come
    /// back itself (Codex) and says that it has by it: the server is
    /// then not reached again to find out.
    login: Option<String>,
    /// Looks at the server again every [`SIGN_IN_POLL`].
    _poll: Task<()>,
}

/// Where the buttons were painted, by name, for the tests that click them.
type Spots = Rc<RefCell<HashMap<String, Bounds<Pixels>>>>;

/// A server being removed.
struct Removing {
    name: String,
    scope: String,
    /// The user said yes, and the provider's program is running.
    running: bool,
}

/// How a new server is reached, as the form's switch has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Command,
    Http,
    Sse,
}

impl Kind {
    fn label(self) -> &'static str {
        match self {
            Kind::Command => "Command",
            Kind::Http => "HTTP",
            Kind::Sse => "SSE",
        }
    }

    /// The kinds a provider takes: SSE is Claude Code's alone.
    fn of(provider: Provider) -> &'static [Kind] {
        match provider {
            Provider::Codex => &[Kind::Command, Kind::Http],
            _ => &[Kind::Command, Kind::Http, Kind::Sse],
        }
    }
}

/// A field of the form that is typed in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Input {
    Name,
    Command,
    Arguments,
    Environment,
    Url,
    Headers,
    Bearer,
}

impl Input {
    fn label(self) -> &'static str {
        match self {
            Input::Name => "Name",
            Input::Command => "Command",
            Input::Arguments => "Arguments",
            Input::Environment => "Environment",
            Input::Url => "URL",
            Input::Headers => "Headers",
            Input::Bearer => "Token variable",
        }
    }

    /// What an empty field says. The fields of several entries are one
    /// line, the entries parted by `;`, and say so.
    fn hint(self) -> &'static str {
        match self {
            Input::Name => "my-server",
            Input::Command => "npx",
            Input::Arguments => "-y a-package \"one with spaces\"",
            Input::Environment => "KEY=VALUE; OTHER=VALUE (parted by ;)",
            Input::Url => "https://example.com/mcp",
            Input::Headers => "Name: value; Other: value (parted by ;)",
            Input::Bearer => "Bearer token env var, e.g. MY_TOKEN",
        }
    }

    /// What parts a name from its value in an entry, where the values
    /// are secrets.
    fn secret_after(self) -> Option<char> {
        match self {
            Input::Environment => Some('='),
            Input::Headers => Some(':'),
            _ => None,
        }
    }
}

/// The form a server is added with. Its texts are all there is of what
/// was typed: dropping it forgets them.
struct ServerForm {
    name: TextField,
    command: TextField,
    arguments: TextField,
    environment: TextField,
    url: TextField,
    headers: TextField,
    bearer: TextField,
    kind: Kind,
    scope: Scope,
    /// The field the keys go to.
    at: Input,
    /// What is wrong with it, or why the provider would not add it.
    error: Option<String>,
    /// The provider's program is running.
    adding: bool,
}

impl ServerForm {
    fn new(scope: Scope) -> Self {
        Self {
            name: TextField::default(),
            command: TextField::default(),
            arguments: TextField::default(),
            environment: TextField::default(),
            url: TextField::default(),
            headers: TextField::default(),
            bearer: TextField::default(),
            kind: Kind::Command,
            scope,
            at: Input::Name,
            error: None,
            adding: false,
        }
    }

    fn field(&self, input: Input) -> &TextField {
        match input {
            Input::Name => &self.name,
            Input::Command => &self.command,
            Input::Arguments => &self.arguments,
            Input::Environment => &self.environment,
            Input::Url => &self.url,
            Input::Headers => &self.headers,
            Input::Bearer => &self.bearer,
        }
    }

    fn field_mut(&mut self, input: Input) -> &mut TextField {
        match input {
            Input::Name => &mut self.name,
            Input::Command => &mut self.command,
            Input::Arguments => &mut self.arguments,
            Input::Environment => &mut self.environment,
            Input::Url => &mut self.url,
            Input::Headers => &mut self.headers,
            Input::Bearer => &mut self.bearer,
        }
    }

    /// The fields shown now, in the order Tab goes through them.
    fn inputs(&self, provider: Provider) -> Vec<Input> {
        match (self.kind, provider) {
            (Kind::Command, _) => vec![
                Input::Name,
                Input::Command,
                Input::Arguments,
                Input::Environment,
            ],
            (_, Provider::Codex) => vec![Input::Name, Input::Url, Input::Bearer],
            _ => vec![Input::Name, Input::Url, Input::Headers],
        }
    }

    /// Moves the keys to the next field, or the one before, round and
    /// round.
    fn step(&mut self, provider: Provider, forward: bool) {
        let inputs = self.inputs(provider);
        let now = inputs.iter().position(|it| *it == self.at).unwrap_or(0);
        let next = if forward {
            (now + 1) % inputs.len()
        } else {
            (now + inputs.len() - 1) % inputs.len()
        };
        self.at = inputs[next];
    }

    fn set_kind(&mut self, kind: Kind, provider: Provider) {
        self.kind = kind;
        if !self.inputs(provider).contains(&self.at) {
            self.at = Input::Name;
        }
    }

    /// A field's text as it is drawn while the keys are elsewhere: the
    /// values of environment variables and headers hidden.
    fn drawn(&self, input: Input) -> String {
        let text = self.field(input).text();
        match input.secret_after() {
            Some(separator) => masked(text, separator),
            None => text.to_string(),
        }
    }

    /// The server it describes, or what is wrong with how it is written.
    /// Nothing it says holds a value typed.
    fn server(&self, provider: Provider) -> Result<NewServer, String> {
        let codex = provider == Provider::Codex;
        let text = |input: Input| self.field(input).text().trim().to_string();
        let headers = || {
            if codex {
                Ok(Vec::new())
            } else {
                pairs(
                    self.headers.text(),
                    ':',
                    "Each header is written Name: value.",
                )
            }
        };
        let transport = match self.kind {
            Kind::Command => Transport::Stdio {
                command: text(Input::Command),
                args: split_arguments(self.arguments.text()),
                env: pairs(
                    self.environment.text(),
                    '=',
                    "Each environment variable is written KEY=VALUE.",
                )?,
            },
            Kind::Http => Transport::Http {
                url: text(Input::Url),
                headers: headers()?,
                bearer_env: Some(text(Input::Bearer)).filter(|name| codex && !name.is_empty()),
            },
            Kind::Sse => Transport::Sse {
                url: text(Input::Url),
                headers: headers()?,
            },
        };
        Ok(NewServer {
            name: text(Input::Name),
            transport,
            // Codex has no scopes.
            scope: if codex { Scope::User } else { self.scope },
        })
    }
}

/// What Arguments holds: parted by blanks, double quotes keeping those
/// inside them.
fn split_arguments(text: &str) -> Vec<String> {
    let mut arguments = Vec::new();
    let mut argument = String::new();
    let (mut any, mut quoted) = (false, false);
    for character in text.chars() {
        match character {
            '"' => {
                quoted = !quoted;
                any = true;
            }
            blank if blank.is_whitespace() && !quoted => {
                if std::mem::take(&mut any) {
                    arguments.push(std::mem::take(&mut argument));
                }
            }
            other => {
                argument.push(other);
                any = true;
            }
        }
    }
    if any {
        arguments.push(argument);
    }
    arguments
}

/// The entries of a field of several, parted by `;`, each a name and a
/// value around its first `separator`; or `wrong`, which names no entry
/// (one may be a secret pasted alone).
fn pairs(text: &str, separator: char, wrong: &str) -> Result<Vec<(String, String)>, String> {
    text.split(';')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .map(|entry| {
            entry
                .split_once(separator)
                .map(|(name, value)| (name.trim().to_string(), value.trim().to_string()))
                .ok_or_else(|| wrong.to_string())
        })
        .collect()
}

/// A field of several entries with every value hidden: `KEY=•••; B=•••`.
/// An entry with no `separator` yet may be a value, and is hidden whole.
fn masked(text: &str, separator: char) -> String {
    text.split(';')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .map(|entry| match entry.split_once(separator) {
            Some((name, value)) if value.trim().is_empty() => {
                format!("{}{separator}", name.trim())
            }
            Some((name, _)) => {
                let gap = if separator == ':' { " " } else { "" };
                format!("{}{separator}{gap}{}", name.trim(), server_config::HIDDEN)
            }
            None => server_config::HIDDEN.to_string(),
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// The program of `provider` that adds and removes its servers: the
/// stand-in, or the user's own as it is found (which looks at the disk).
fn program_of(
    provider: Provider,
    stand_in: Option<(String, Vec<String>)>,
) -> Result<server_config::Program, String> {
    if let Some(program) = stand_in {
        return Ok(program);
    }
    let (found, not_installed) = match provider {
        Provider::Codex => (agent::codex::find(), agent::codex::NOT_INSTALLED),
        _ => (agent::claude::find(), agent::claude::NOT_INSTALLED),
    };
    found
        .map(|path| (path.to_string_lossy().into_owned(), Vec::new()))
        .ok_or_else(|| not_installed.to_string())
}

/// A row of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Row {
    Heading(String, usize),
    Server(Server),
}

impl ServersSheet {
    /// The rows, as filtered now.
    fn rows(&self) -> Vec<Row> {
        let Offers::Known(servers) = &self.listed else {
            return Vec::new();
        };
        let mut rows = Vec::new();
        for group in groups(servers, self.filter.text()) {
            rows.push(Row::Heading(group.heading, group.servers.len()));
            rows.extend(group.servers.into_iter().cloned().map(Row::Server));
        }
        rows
    }

    /// How the server is said to be doing: what is being done to it,
    /// while it is.
    fn status_of(&self, server: &Server) -> String {
        if self
            .removing
            .as_ref()
            .is_some_and(|removing| removing.running && removing.name == server.name)
        {
            return "Removing…".to_string();
        }
        if let Some(changing) = &self.changing
            && changing.name == server.name
        {
            return changing.change.doing().to_string();
        }
        if self.is_waited_for(server) {
            return "Waiting for sign-in…".to_string();
        }
        server.status_label()
    }

    fn is_waited_for(&self, server: &Server) -> bool {
        self.waiting
            .as_ref()
            .is_some_and(|waiting| waiting.name == server.name)
    }

    /// Whether its servers can be changed: its own Claude Code runs in
    /// the open folder (or its own Codex anywhere: what is done there is
    /// not kept for a folder) and has said what they are.
    fn can_change(&self) -> bool {
        self.session.is_some()
            && (self.in_folder || self.provider == Provider::Codex)
            && matches!(self.listed, Offers::Known(_))
    }

    /// Whether the server can be removed here: one the user set up
    /// themselves, where its provider's program can be run; and, of
    /// Claude Code's, one kept for the folder only with that folder open.
    fn can_remove(&self, server: &Server) -> bool {
        self.configures
            && server_config::removable(self.provider, server)
            && (self.provider == Provider::Codex || self.in_folder || server.scope == "user")
    }

    /// Whether the user is asked on this server's row whether to remove
    /// it.
    fn is_asked_about(&self, server: &Server) -> bool {
        self.removing
            .as_ref()
            .is_some_and(|removing| !removing.running && removing.name == server.name)
    }

    /// Asks no longer whether to remove a server whose row is not there
    /// to answer on (filtered away, or no longer listed): the question
    /// would otherwise keep everything else from being done.
    fn drop_lost_question(&mut self) {
        let lost = self.removing.as_ref().is_some_and(|removing| {
            !removing.running
                && !self
                    .rows()
                    .iter()
                    .any(|row| matches!(row, Row::Server(server) if server.name == removing.name))
        });
        if lost {
            self.removing = None;
        }
    }

    /// Whether something is being done, so that nothing else can be.
    fn busy(&self) -> bool {
        self.changing.is_some()
            || self.waiting.is_some()
            || self.removing.is_some()
            || self.form.as_ref().is_some_and(|form| form.adding)
    }

    /// The buttons of a server's row, as they are labelled.
    fn buttons_of(&self, server: &Server) -> Vec<&'static str> {
        if self.is_waited_for(server) {
            return vec!["Cancel"];
        }
        if self.is_asked_about(server) {
            return vec!["Cancel", "Remove"];
        }
        let mut buttons: Vec<&'static str> = if self.can_change() {
            server.changes().into_iter().map(Change::label).collect()
        } else {
            Vec::new()
        };
        if self.can_remove(server) {
            buttons.push("Remove");
        }
        buttons
    }

    /// What the provider's servers are, in a line; none for Ollama, which
    /// has none.
    fn about(&self) -> Option<&'static str> {
        match self.provider {
            Provider::Claude => Some(CLAUDE_ABOUT),
            Provider::Codex => Some(CODEX_ABOUT),
            _ => None,
        }
    }

    /// What is said instead of, or over, the list.
    fn note(&self) -> Option<String> {
        if let Some(failure) = &self.failure {
            return Some(failure.clone());
        }
        match &self.listed {
            Offers::Unknown | Offers::Asking => Some(format!("Asking {}…", self.provider.name())),
            Offers::Failed(why) => Some(why.clone()),
            Offers::Known(servers) if servers.is_empty() => Some(NO_SERVERS.to_string()),
            Offers::Known(_) if self.rows().is_empty() => Some("No server matches.".to_string()),
            Offers::Known(_) if !self.can_change() && self.session.is_some() => {
                Some(NO_FOLDER.to_string())
            }
            Offers::Known(_) => None,
        }
    }
}

impl AssistantPanel {
    // ---- What tests ask ----

    /// The rows of the sheet of MCP servers, if it is open: `User (7)`
    /// for a heading, `github · Connected · 48 tools` for a server.
    pub fn servers_rows(&self) -> Option<Vec<String>> {
        let sheet = self.shown_servers()?;
        Some(
            sheet
                .rows()
                .into_iter()
                .map(|row| match row {
                    Row::Heading(heading, count) => format!("{heading} ({count})"),
                    Row::Server(server) => format!(
                        "{} · {}{}",
                        server.shown_name(),
                        sheet.status_of(&server),
                        tools(&server).map_or(String::new(), |tools| format!(" · {tools}")),
                    ),
                })
                .collect(),
        )
    }

    /// What the sheet says over its list, if it is open: why there is no
    /// list, or what could not be done.
    pub fn servers_note(&self) -> Option<String> {
        self.shown_servers()?.note()
    }

    /// The buttons of the server `name`'s row, if the sheet is open and
    /// lists it.
    pub fn server_buttons(&self, name: &str) -> Option<Vec<&'static str>> {
        let sheet = self.shown_servers()?;
        let Offers::Known(servers) = &sheet.listed else {
            return None;
        };
        let server = servers.iter().find(|server| server.name == name)?;
        Some(sheet.buttons_of(server))
    }

    /// What the sheet says was just added or removed.
    pub fn servers_said(&self) -> Option<String> {
        self.shown_servers()?.said.clone()
    }

    /// The line under the sheet's head that says what the provider's
    /// servers are.
    pub fn servers_about(&self) -> Option<&'static str> {
        self.shown_servers()?.about()
    }

    /// Whether the sheet offers to add a server.
    pub fn servers_can_add(&self) -> bool {
        self.shown_servers()
            .is_some_and(|sheet| sheet.configures && sheet.form.is_none())
    }

    /// The form a server is added with, if it is open, as it is drawn: a
    /// line for each row (`Name: fresh`, `Type: Command`), the field with
    /// the keyboard marked `>` and shown as typed, the values of the
    /// others' secrets hidden.
    pub fn server_form(&self) -> Option<Vec<String>> {
        let sheet = self.shown_servers()?;
        let form = sheet.form.as_ref()?;
        let line = |input: Input| {
            if form.at == input {
                format!("> {}: {}", input.label(), form.field(input).text())
            } else {
                format!("{}: {}", input.label(), form.drawn(input))
            }
        };
        let mut lines = vec![line(Input::Name), format!("Type: {}", form.kind.label())];
        lines.extend(form.inputs(sheet.provider).into_iter().skip(1).map(line));
        if sheet.provider == Provider::Claude {
            lines.push(format!("Scope: {}", form.scope.as_str()));
        }
        Some(lines)
    }

    /// What the form says is wrong, under it.
    pub fn server_form_error(&self) -> Option<String> {
        self.shown_servers()?.form.as_ref()?.error.clone()
    }

    /// Whether the provider's program is adding the form's server.
    pub fn server_is_being_added(&self) -> bool {
        self.shown_servers()
            .and_then(|sheet| sheet.form.as_ref())
            .is_some_and(|form| form.adding)
    }

    /// The middle of what was painted last under `name` in the sheet:
    /// `provider-Codex` of the switch, `add-server`, the form's
    /// `type-HTTP`, `scope-user`, `form-add` and `form-cancel`.
    pub fn servers_spot(&self, name: &str) -> Option<(f32, f32)> {
        let bounds = *self.shown_servers()?.spots.borrow().get(name)?;
        let center = bounds.center();
        Some((f32::from(center.x), f32::from(center.y)))
    }

    /// Whose servers the sheet lists, if it is open.
    pub fn servers_provider(&self) -> Option<Provider> {
        Some(self.shown_servers()?.provider)
    }

    /// Whether the sheet has a Claude Code of its own running.
    pub fn servers_are_asked_of_their_own(&self) -> bool {
        self.servers
            .as_ref()
            .is_some_and(|sheet| sheet.session.is_some())
    }

    /// The server the user is signing in to in their browser, and the
    /// page they were sent to.
    pub fn servers_sign_in(&self) -> Option<(String, String)> {
        let waiting = self.shown_servers()?.waiting.as_ref()?;
        Some((waiting.name.clone(), waiting.url.clone()))
    }

    /// What is typed in the sheet's filter.
    pub fn servers_filter(&self) -> Option<String> {
        Some(self.shown_servers()?.filter.text().to_string())
    }

    /// Whether the filter has the keyboard.
    pub fn servers_focused(&self, window: &Window) -> bool {
        self.servers_focus.is_focused(window)
    }

    // ---- Opening, asking, closing ----

    pub(super) fn shown_servers(&self) -> Option<&ServersSheet> {
        let shown = self.shown()?.id;
        self.servers.as_ref().filter(|sheet| sheet.chat == shown)
    }

    /// The providers the sheet's menu of them offers: those set up, in
    /// the order of their names: Claude Code, Codex (where it may be
    /// asked), Ollama.
    pub fn servers_providers(&self) -> Vec<Provider> {
        [Provider::Claude, Provider::Codex, Provider::Ollama]
            .into_iter()
            .filter(|provider| match provider {
                Provider::Codex => self.codex_listed(),
                _ => !self.is_missing(*provider),
            })
            .collect()
    }

    /// Opens the sheet over the assistant, with the keyboard in its
    /// filter, and starts a Claude Code of its own to ask.
    pub fn open_servers(&mut self, cx: &mut Context<Self>) {
        self.open_servers_on(None, cx);
    }

    /// Opens the sheet on `provider`'s servers where it is listed
    /// (`/mcp` typed to Codex), else as [`Self::open_servers`] does.
    pub(super) fn open_servers_on(&mut self, provider: Option<Provider>, cx: &mut Context<Self>) {
        if self.no_provider() {
            return;
        }
        let Some(chat) = self.shown().map(|chat| chat.id) else {
            return;
        };
        let asked = provider.filter(|provider| self.servers_providers().contains(provider));
        // Claude Code's, unless it is not set up: then Codex's, where it
        // may be asked, else Ollama's, which runs none, and nothing is
        // started.
        let provider = if let Some(asked) = asked {
            asked
        } else if !self.is_missing(Provider::Claude) {
            Provider::Claude
        } else if self.codex_listed() {
            Provider::Codex
        } else {
            Provider::Ollama
        };
        // What was missing may have been set up since.
        self.look_again(cx);
        self.menu = None;
        self.orchestration = None;
        self.profile = None;
        self.search = None;
        self.servers = Some(ServersSheet {
            chat,
            provider,
            configures: false,
            form: None,
            removing: None,
            said: None,
            config_task: None,
            spots: Spots::default(),
            session: None,
            _woken: None,
            in_folder: false,
            listed: Offers::Unknown,
            filter: TextField::default(),
            scroll: UniformListScrollHandle::new(),
            asked: 0,
            again: None,
            opened: cx.background_executor().now(),
            focus_pending: true,
            changing: None,
            change_timer: None,
            failure: None,
            waiting: None,
        });
        self.start_servers(cx);
        cx.notify();
    }

    /// Lists the servers of `provider` in the sheet.
    pub fn choose_servers_provider(&mut self, provider: Provider, cx: &mut Context<Self>) {
        if !self.servers_providers().contains(&provider) {
            return;
        }
        let Some(sheet) = &mut self.servers else {
            return;
        };
        // Not while a server is being added or removed: what the program
        // says is this provider's.
        let running = sheet.form.as_ref().is_some_and(|form| form.adding)
            || sheet.removing.as_ref().is_some_and(|it| it.running);
        if sheet.provider != provider && !running {
            sheet.provider = provider;
            // What was typed for one provider is not kept for another.
            sheet.form = None;
            sheet.removing = None;
            sheet.said = None;
            sheet.config_task = None;
            self.start_servers(cx);
        }
        cx.notify();
    }

    /// Puts the sheet away once the conversation it was opened over is
    /// no longer shown (another tab, a new chat, a session opened).
    pub(super) fn drop_stale_servers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.shown().map(|chat| chat.id);
        if self
            .servers
            .as_ref()
            .is_some_and(|sheet| Some(sheet.chat) != shown)
        {
            self.servers = None;
            if self.servers_focus.is_focused(window) {
                window.focus(&self.focus, cx);
            }
        }
    }

    /// Puts the sheet away, which ends its Claude Code, and gives the
    /// keyboard back to the message.
    pub fn close_servers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.servers.take().is_some() {
            window.focus(&self.focus, cx);
            cx.notify();
        }
    }

    /// Starts what the sheet asks: for Claude Code or Codex one of its
    /// own, in the open folder (or, with none open, away from any), with
    /// nothing said to it. Whatever it had before is ended.
    fn start_servers(&mut self, cx: &mut Context<Self>) {
        let Some(provider) = self.servers.as_ref().map(|sheet| sheet.provider) else {
            return;
        };
        let (program, not_installed) = match provider {
            Provider::Codex => (self.codex_program.clone(), agent::codex::NOT_INSTALLED),
            _ => (self.claude_program.clone(), agent::claude::NOT_INSTALLED),
        };
        let can_start = program.is_some() || self.installed;
        let folder = self.folder.clone();
        let now = cx.background_executor().now();
        let Some(sheet) = &mut self.servers else {
            return;
        };
        sheet.session = None;
        sheet._woken = None;
        sheet.again = None;
        sheet.changing = None;
        sheet.change_timer = None;
        sheet.waiting = None;
        sheet.failure = None;
        sheet.asked += 1;
        sheet.opened = now;
        sheet.configures = can_start && sheet.provider != Provider::Ollama;
        if sheet.provider == Provider::Ollama {
            sheet.listed = Offers::Failed(OLLAMA_RUNS_NONE.to_string());
            return;
        }
        if !can_start {
            sheet.listed = Offers::Failed(not_installed.to_string());
            return;
        }
        sheet.listed = Offers::Asking;
        sheet.in_folder = folder.is_some();
        let mut options = Options::new(provider);
        options.program = program;
        options.servers = true;
        options.folder = Some(folder.unwrap_or_else(std::env::temp_dir));
        let (woke, woken) = async_channel::bounded(1);
        sheet.session = Some(Session::start(options, move || {
            woke.try_send(()).ok();
        }));
        sheet._woken = Some(cx.spawn(async move |this, cx| {
            while woken.recv().await.is_ok() {
                if this.update(cx, |this, cx| this.servers_woken(cx)).is_err() {
                    break;
                }
            }
        }));
        self.ask_servers(cx);
    }

    /// The sheet's own Claude Code said something.
    fn servers_woken(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self
            .servers
            .as_ref()
            .and_then(|sheet| sheet.session.as_ref())
        else {
            return;
        };
        for event in session.take_events() {
            match event {
                Event::Servers(said) => self.heard_servers(said, cx),
                Event::ServerChanged { request, done } => {
                    self.heard_server_changed(&request, done, cx);
                }
                Event::ServerSignIn(said) => self.heard_sign_in(said, cx),
                Event::Ended { why } => {
                    if let Some(sheet) = &mut self.servers {
                        sheet.session = None;
                        sheet.again = None;
                        sheet.changing = None;
                        sheet.change_timer = None;
                        sheet.waiting = None;
                        sheet.listed = Offers::Failed(if why.is_empty() {
                            format!("{} ended.", sheet.provider.name())
                        } else {
                            why
                        });
                        sheet.drop_lost_question();
                    }
                }
                // Nothing is said to it, so it says nothing else that
                // matters here.
                _ => {}
            }
        }
        cx.notify();
    }

    /// Asks the sheet's Claude Code for its servers.
    fn ask_servers(&mut self, cx: &mut Context<Self>) {
        let Some(sheet) = &mut self.servers else {
            return;
        };
        let Some(session) = &sheet.session else {
            return;
        };
        sheet.asked += 1;
        let asked = sheet.asked;
        // One that never answers (one too old to, or stuck) is not waited
        // for for ever.
        sheet.again = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(agent::claude::SERVERS_TIMEOUT)
                .await;
            this.update(cx, |this, cx| {
                if let Some(sheet) = this
                    .servers
                    .as_mut()
                    .filter(|sheet| sheet.asked == asked && sheet.listed == Offers::Asking)
                {
                    sheet.listed = Offers::Failed(format!(
                        "{} did not say which MCP servers it has.",
                        sheet.provider.name()
                    ));
                    cx.notify();
                }
            })
            .ok();
        }));
        session.ask_servers();
    }

    /// Takes what the sheet's Claude Code said of its servers; and, while
    /// any is still being reached, asks again a moment later.
    fn heard_servers(&mut self, said: Result<Vec<Server>, String>, cx: &mut Context<Self>) {
        let Some(sheet) = self.servers.as_mut() else {
            return;
        };
        let provider = sheet.provider;
        // Asked again while one is still being reached, but not for ever:
        // a connector may stay so.
        let waited = cx.background_executor().now() - sheet.opened;
        let pending = said.as_ref().is_ok_and(|servers| any_pending(servers))
            && waited < agent::claude::SERVERS_TIMEOUT;
        sheet.again = None;
        // The list after a change says what it did.
        if sheet
            .changing
            .as_ref()
            .is_some_and(|changing| changing.stage == Stage::Done)
        {
            sheet.changing = None;
        }
        // The server the user was signing in to is reached: they have.
        let signed_in = sheet.waiting.as_ref().and_then(|waiting| {
            let servers = said.as_ref().ok()?;
            servers
                .iter()
                .any(|server| server.name == waiting.name && server.health() == Health::Connected)
                .then(|| waiting.name.clone())
        });
        if signed_in.is_some() {
            sheet.waiting = None;
        }
        sheet.listed = match said {
            Ok(servers) => Offers::Known(servers),
            Err(why) => Offers::Failed(why),
        };
        sheet.drop_lost_question();
        if pending {
            let asked = sheet.asked;
            sheet.again = Some(cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(agent::claude::SERVERS_AGAIN)
                    .await;
                this.update(cx, |this, cx| {
                    if this
                        .servers
                        .as_ref()
                        .is_some_and(|sheet| sheet.asked == asked)
                    {
                        this.ask_servers(cx);
                    }
                })
                .ok();
            }));
        }
        if let Some(name) = signed_in {
            self.tell_conversations(provider, &name, Change::Reconnect);
        }
    }

    // ---- Changing a server ----

    /// Has the Claude Code (or Codex) of each conversation with
    /// `provider` do `change` to its server `name` too: it runs the
    /// servers as they were when it started. A Codex is only ever told to
    /// reach them again (a sign-in is the sheet's own). What it answers is
    /// passed over.
    fn tell_conversations(&self, provider: Provider, name: &str, change: Change) {
        let change = match (provider, change) {
            (Provider::Codex, _) => Change::Reconnect,
            (_, change) => change,
        };
        for chat in &self.chats {
            if chat.provider == provider
                && let Some(session) = &chat.session
            {
                session.change_server(name, change);
            }
        }
    }

    /// Has the sheet's Claude Code do `change` to its server `name`: one
    /// change at a time, and only in the open folder.
    pub fn change_server(&mut self, name: &str, change: Change, cx: &mut Context<Self>) {
        let Some(sheet) = self
            .servers
            .as_mut()
            .filter(|sheet| sheet.can_change() && !sheet.busy())
        else {
            return;
        };
        let Some(session) = &sheet.session else {
            return;
        };
        sheet.said = None;
        // Signing in starts by reaching the server again; Codex asks for
        // the page at once.
        let request = session.change_server(name, change);
        let stage = if change == Change::SignIn && sheet.provider == Provider::Codex {
            Stage::Page
        } else {
            Stage::Asked
        };
        sheet.failure = None;
        sheet.changing = Some(Changing {
            name: name.to_string(),
            change,
            stage,
            request,
        });
        self.time_change(cx);
        cx.notify();
    }

    /// Says that the change under way was not answered, if it is not in
    /// [`agent::claude::SERVERS_TIMEOUT`].
    fn time_change(&mut self, cx: &mut Context<Self>) {
        let Some(sheet) = &mut self.servers else {
            return;
        };
        sheet.change_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(agent::claude::SERVERS_TIMEOUT)
                .await;
            this.update(cx, |this, cx| {
                if let Some(sheet) = this.servers.as_mut()
                    && let Some(changing) = sheet.changing.take()
                {
                    sheet.failure = Some(format!(
                        "{} {}: {} did not answer.",
                        changing.change.failed(),
                        changing.name,
                        sheet.provider.name()
                    ));
                    cx.notify();
                }
            })
            .ok();
        }));
    }

    /// Takes what the sheet's Claude Code said of the change asked of a
    /// server. Done: what the servers are now is asked, for a while again
    /// as if just opened, so one turned on is followed until it is
    /// reached. Not done: why is said; but a server that could not be
    /// reached to sign in to has its page asked for, and one turned on
    /// that waits for a sign-in is on all the same.
    fn heard_server_changed(
        &mut self,
        request: &str,
        done: Result<(), String>,
        cx: &mut Context<Self>,
    ) {
        let now = cx.background_executor().now();
        let Some(sheet) = self.servers.as_mut() else {
            return;
        };
        let provider = sheet.provider;
        // A provider that hears the page come back says by the sign-in's
        // key that the user has signed in, or why not.
        if let Some(waiting) = &sheet.waiting
            && waiting.login.as_deref() == Some(request)
        {
            let name = waiting.name.clone();
            sheet.waiting = None;
            match done {
                Ok(()) => {
                    sheet.changing = Some(Changing {
                        name: name.clone(),
                        change: Change::SignIn,
                        stage: Stage::Done,
                        request: request.to_string(),
                    });
                    sheet.opened = now;
                    self.ask_servers(cx);
                    self.tell_conversations(provider, &name, Change::Reconnect);
                }
                Err(why) => {
                    sheet.failure = Some(format!("{} {name}: {why}", Change::SignIn.failed()));
                }
            }
            return;
        }
        // While the user signs in, the server is reached again and again
        // to find out whether they have: once it is, the list says so.
        if let Some(waiting) = &mut sheet.waiting
            && waiting.look.as_deref() == Some(request)
        {
            waiting.look = None;
            if done.is_ok() {
                self.ask_servers(cx);
            }
            return;
        }
        // An answer to anything else (a look given up on) is nobody's.
        let Some(changing) = sheet
            .changing
            .as_mut()
            .filter(|it| it.stage == Stage::Asked && it.request == request)
        else {
            return;
        };
        sheet.change_timer = None;
        let (name, change) = (changing.name.clone(), changing.change);
        let waits_for_sign_in =
            |why: &str| why.contains("needs-auth") || why.contains("needs auth");
        match done {
            Ok(()) => {
                changing.stage = Stage::Done;
                sheet.opened = now;
                self.ask_servers(cx);
                self.tell_conversations(
                    provider,
                    &name,
                    match change {
                        Change::SignIn => Change::Reconnect,
                        other => other,
                    },
                );
            }
            Err(_) if change == Change::SignIn => {
                changing.stage = Stage::Page;
                if let Some(session) = &sheet.session {
                    session.sign_in_to_server(&name);
                }
                self.time_change(cx);
            }
            Err(why) if change == Change::Enable && waits_for_sign_in(&why) => {
                changing.stage = Stage::Done;
                sheet.opened = now;
                self.ask_servers(cx);
                self.tell_conversations(provider, &name, change);
            }
            Err(why) => {
                sheet.failure = Some(format!("{} {name}: {why}", change.failed()));
                sheet.changing = None;
            }
        }
    }

    /// Takes where the user signs in to the server being signed in to:
    /// the page is opened in their browser, and the server looked at
    /// again every [`SIGN_IN_POLL`] until it is reached.
    fn heard_sign_in(&mut self, said: Result<SignIn, String>, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        let Some(sheet) = self.servers.as_mut() else {
            return;
        };
        let Some(changing) = sheet.changing.as_mut().filter(|it| it.stage == Stage::Page) else {
            return;
        };
        sheet.change_timer = None;
        let name = changing.name.clone();
        match said {
            // Only a page of the web is opened, whatever the server said.
            Ok(SignIn { url: Some(url), .. })
                if !(url.starts_with("https://") || url.starts_with("http://")) =>
            {
                sheet.failure = Some(format!(
                    "{} {name}: the page to sign in on is no web address.",
                    Change::SignIn.failed()
                ));
                sheet.changing = None;
            }
            Ok(SignIn {
                url: Some(url),
                hears,
            }) => {
                let login = hears.then(|| changing.request.clone());
                sheet.changing = None;
                cx.open_url(&url);
                let poll = cx.spawn(async move |this, cx| {
                    loop {
                        cx.background_executor().timer(SIGN_IN_POLL).await;
                        let going = this.update(cx, |this, cx| this.look_at_sign_in(cx));
                        if !matches!(going, Ok(true)) {
                            break;
                        }
                    }
                });
                sheet.waiting = Some(Waiting {
                    name,
                    url,
                    since: now,
                    look: None,
                    login,
                    _poll: poll,
                });
            }
            // Nothing is left for the user to do.
            Ok(SignIn { url: None, .. }) => {
                changing.stage = Stage::Done;
                sheet.opened = now;
                self.ask_servers(cx);
            }
            Err(why) => {
                sheet.failure = Some(format!("{} {name}: {why}", Change::SignIn.failed()));
                sheet.changing = None;
            }
        }
    }

    /// Has the server the user is signing in to reached again, which
    /// works once they have; says whether to go on looking.
    fn look_at_sign_in(&mut self, cx: &mut Context<Self>) -> bool {
        let now = cx.background_executor().now();
        let Some(sheet) = &mut self.servers else {
            return false;
        };
        let Some(waiting) = &mut sheet.waiting else {
            return false;
        };
        if now - waiting.since > SIGN_IN_TIMEOUT {
            sheet.failure = Some(format!(
                "{} {}: the sign-in was not finished in the browser.",
                Change::SignIn.failed(),
                waiting.name
            ));
            // Dropping what looks ends this very task: the last thing
            // done in it.
            let waiting = sheet.waiting.take();
            cx.notify();
            drop(waiting);
            return false;
        }
        // Not while the last look is still unanswered, nor where the
        // provider hears of the sign-in itself.
        if waiting.look.is_none()
            && waiting.login.is_none()
            && let Some(session) = &sheet.session
        {
            waiting.look = Some(session.change_server(&waiting.name, Change::Reconnect));
        }
        true
    }

    /// Waits no longer for the user to sign in.
    pub fn cancel_sign_in(&mut self, cx: &mut Context<Self>) {
        if let Some(sheet) = &mut self.servers
            && sheet.waiting.take().is_some()
        {
            cx.notify();
        }
    }

    // ---- Adding and removing a server ----

    /// Opens the form a server is added with, in place of the list, the
    /// keyboard in its first field.
    pub fn open_server_form(&mut self, cx: &mut Context<Self>) {
        let folder = self.folder.is_some();
        let Some(sheet) = self
            .servers
            .as_mut()
            .filter(|sheet| sheet.configures && sheet.form.is_none() && !sheet.busy())
        else {
            return;
        };
        // Claude Code keeps a server for the folder unless told otherwise;
        // with none open there is only the user's own.
        sheet.form = Some(ServerForm::new(if folder {
            Scope::Local
        } else {
            Scope::User
        }));
        sheet.failure = None;
        sheet.said = None;
        cx.notify();
    }

    /// Puts the form away, and with it everything typed in it; not while
    /// its server is being added.
    pub fn close_server_form(&mut self, cx: &mut Context<Self>) {
        if let Some(sheet) = &mut self.servers
            && sheet.form.as_ref().is_some_and(|form| !form.adding)
        {
            sheet.form = None;
            cx.notify();
        }
    }

    /// Changes something of the form, unless its server is being added.
    fn edit_server_form(
        &mut self,
        cx: &mut Context<Self>,
        edit: impl FnOnce(&mut ServerForm, Provider),
    ) {
        if let Some(sheet) = &mut self.servers
            && let Some(form) = sheet.form.as_mut().filter(|form| !form.adding)
        {
            form.error = None;
            edit(form, sheet.provider);
            cx.notify();
        }
    }

    /// Asks the provider's own program to add the form's server, on a
    /// background thread; what is wrong with the form is said under it
    /// and nothing is run.
    pub fn add_server(&mut self, cx: &mut Context<Self>) {
        let folder = self.folder.clone().unwrap_or_else(std::env::temp_dir);
        let Some(sheet) = self.servers.as_mut().filter(|sheet| sheet.configures) else {
            return;
        };
        let provider = sheet.provider;
        let stand_in = match provider {
            Provider::Codex => self.codex_program.clone(),
            _ => self.claude_program.clone(),
        };
        let Some(form) = sheet.form.as_mut().filter(|form| !form.adding) else {
            return;
        };
        let server = form
            .server(provider)
            .and_then(|server| server.check(provider).map(|()| server));
        let server = match server {
            Ok(server) => server,
            Err(why) => {
                form.error = Some(why);
                cx.notify();
                return;
            }
        };
        form.adding = true;
        form.error = None;
        let name = server.name.clone();
        sheet.config_task = Some(cx.spawn(async move |this, cx| {
            // The server, and the values in it, go no further than this.
            let done = cx
                .background_spawn(async move {
                    let program = program_of(provider, stand_in)?;
                    server_config::add(provider, &program, &folder, &server)
                })
                .await;
            this.update(cx, |this, cx| this.server_added(name, done, cx))
                .ok();
        }));
        cx.notify();
    }

    /// The provider's program has added the form's server, or said why
    /// not (with no value of the form in it): added, the form and all
    /// that was typed go, and the servers are asked again; not, the form
    /// stays as it was filled.
    fn server_added(&mut self, name: String, done: Result<(), String>, cx: &mut Context<Self>) {
        let Some(sheet) = &mut self.servers else {
            return;
        };
        let Some(form) = sheet.form.as_mut().filter(|form| form.adding) else {
            return;
        };
        match done {
            Ok(()) => {
                sheet.form = None;
                self.refresh_servers(&name, cx);
                if let Some(sheet) = &mut self.servers {
                    sheet.said = Some(format!("Added {name}."));
                }
            }
            Err(why) => {
                form.adding = false;
                form.error = Some(why);
            }
        }
        cx.notify();
    }

    /// Has the servers listed anew after one was added or removed. A
    /// running Claude Code does not see what changed since it started, so
    /// the sheet's own is ended and started again; Codex's reloads its
    /// servers, as Reconnect has it, and is asked for them again.
    fn refresh_servers(&mut self, name: &str, cx: &mut Context<Self>) {
        let reloads = self.servers.as_ref().is_some_and(|sheet| {
            sheet.provider == Provider::Codex && sheet.can_change() && !sheet.busy()
        });
        if reloads {
            self.change_server(name, Change::Reconnect, cx);
        } else {
            self.start_servers(cx);
        }
    }

    /// Asks on the row of the server `name` whether to remove it.
    pub fn ask_remove_server(&mut self, name: &str, cx: &mut Context<Self>) {
        let Some(sheet) = self.servers.as_mut().filter(|sheet| !sheet.busy()) else {
            return;
        };
        let Offers::Known(servers) = &sheet.listed else {
            return;
        };
        let Some(server) = servers
            .iter()
            .find(|server| server.name == name && sheet.can_remove(server))
        else {
            return;
        };
        sheet.removing = Some(Removing {
            name: server.name.clone(),
            scope: server.scope.clone(),
            running: false,
        });
        sheet.failure = None;
        sheet.said = None;
        cx.notify();
    }

    /// Leaves the server asked about as it is.
    pub fn cancel_remove_server(&mut self, cx: &mut Context<Self>) {
        if let Some(sheet) = &mut self.servers
            && sheet.removing.as_ref().is_some_and(|it| !it.running)
        {
            sheet.removing = None;
            cx.notify();
        }
    }

    /// Asks the provider's own program to remove the server asked about,
    /// on a background thread.
    pub fn remove_server(&mut self, cx: &mut Context<Self>) {
        let folder = self.folder.clone().unwrap_or_else(std::env::temp_dir);
        let Some(sheet) = &mut self.servers else {
            return;
        };
        let provider = sheet.provider;
        let stand_in = match provider {
            Provider::Codex => self.codex_program.clone(),
            _ => self.claude_program.clone(),
        };
        let Some(removing) = sheet.removing.as_mut().filter(|it| !it.running) else {
            return;
        };
        removing.running = true;
        let (name, scope) = (removing.name.clone(), removing.scope.clone());
        sheet.config_task = Some(cx.spawn(async move |this, cx| {
            let removed = name.clone();
            let done = cx
                .background_spawn(async move {
                    let program = program_of(provider, stand_in)?;
                    server_config::remove(provider, &program, &folder, &removed, &scope)
                })
                .await;
            this.update(cx, |this, cx| this.server_removed(name, done, cx))
                .ok();
        }));
        cx.notify();
    }

    /// The provider's program has removed the server, or said why not.
    fn server_removed(&mut self, name: String, done: Result<(), String>, cx: &mut Context<Self>) {
        let Some(sheet) = &mut self.servers else {
            return;
        };
        if sheet
            .removing
            .take_if(|it| it.running && it.name == name)
            .is_none()
        {
            return;
        }
        match done {
            Ok(()) => {
                self.refresh_servers(&name, cx);
                if let Some(sheet) = &mut self.servers {
                    sheet.said = Some(format!("Removed {name}."));
                }
            }
            Err(why) => sheet.failure = Some(format!("Could not remove {name}: {why}")),
        }
        cx.notify();
    }

    /// Whether what is typed is the command that opens the sheet, to
    /// Claude Code: taken here, never sent.
    pub(super) fn is_servers_command(&self, index: usize, text: &str) -> bool {
        let chat = &self.chats[index];
        chat.provider == Provider::Claude && chat.attached.is_empty() && text == "/mcp"
    }

    // ---- The filter ----

    fn servers_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(sheet) = &mut self.servers else {
            return;
        };
        let keystroke = &event.keystroke;
        let modifiers = keystroke.modifiers;
        let is_shortcut = modifiers.platform || (modifiers.control && !modifiers.alt);
        let provider = sheet.provider;
        // The form has the keys while it is open: Tab goes from field to
        // field, Enter adds, Escape puts it away; none while it is added.
        if let Some(form) = &mut sheet.form {
            if !form.adding {
                // What was wrong is said until something is changed.
                form.error = None;
                match keystroke.key.as_str() {
                    "escape" => sheet.form = None,
                    "tab" => form.step(provider, !modifiers.shift),
                    "enter" => self.add_server(cx),
                    "up" | "down" => {}
                    key => {
                        let field = form.field_mut(form.at);
                        match key {
                            "left" => field.move_left(),
                            "right" => field.move_right(),
                            "home" => field.move_to_start(),
                            "end" => field.move_to_end(),
                            "backspace" => field.backspace(),
                            "delete" => field.delete(),
                            _ => match &keystroke.key_char {
                                Some(typed) if !is_shortcut => field.insert(typed),
                                _ => return,
                            },
                        }
                    }
                }
            }
            cx.stop_propagation();
            cx.notify();
            return;
        }
        let field = &mut sheet.filter;
        match keystroke.key.as_str() {
            "escape" => {
                self.close_servers(window, cx);
                cx.stop_propagation();
                return;
            }
            "left" => field.move_left(),
            "right" => field.move_right(),
            "home" => field.move_to_start(),
            "end" => field.move_to_end(),
            "backspace" => field.backspace(),
            "delete" => field.delete(),
            "enter" | "tab" | "up" | "down" => {}
            _ => match &keystroke.key_char {
                Some(typed) if !is_shortcut => field.insert(typed),
                _ => return,
            },
        }
        sheet.drop_lost_question();
        cx.stop_propagation();
        cx.notify();
    }

    /// Types `text` into the filter, or into the form's field while it
    /// is open, up to its first line break.
    pub fn type_servers_filter(&mut self, text: &str, cx: &mut Context<Self>) {
        if let Some(sheet) = &mut self.servers {
            let line = text.lines().next().unwrap_or_default();
            match &mut sheet.form {
                Some(form) if form.adding => {}
                Some(form) => {
                    form.error = None;
                    form.field_mut(form.at).insert(line);
                }
                None => sheet.filter.insert(line),
            }
            sheet.drop_lost_question();
            cx.notify();
        }
    }

    fn paste_servers_filter(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.type_servers_filter(&text, cx);
        }
    }

    // ---- Drawing ----

    /// The row of the list of sessions that opens the sheet, and puts it
    /// away again: over Agents, at the bottom of the list.
    pub(super) fn render_servers_entry(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = theme();
        let open = self.shown_servers().is_some();
        // With no provider set up there are no servers to look at.
        let none = self.no_provider();
        div()
            .id("servers-entry")
            .h(px(sessions_height(SERVERS_ENTRY_HEIGHT)))
            .mx_2()
            .px_2()
            .flex()
            .flex_none()
            .items_center()
            .rounded_md()
            .text_size(sessions_text(11.))
            .font_weight(gpui::FontWeight::BOLD)
            .text_color(theme.text_muted)
            .when(open, |row| row.bg(theme.selected))
            .when(none, |row| row.opacity(0.5))
            .when(!none, |row| {
                row.cursor_pointer()
                    .hover(|style| style.bg(theme.hover))
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        if this.shown_servers().is_some() {
                            this.close_servers(window, cx);
                        } else {
                            this.open_servers(cx);
                        }
                    }))
            })
            .child("MCP SERVERS")
    }

    /// The sheet, in place of the conversation and the message.
    pub(super) fn render_servers(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let theme = theme();
        let focus: FocusHandle = self.servers_focus.clone();
        let providers = self.servers_providers();
        let Some(sheet) = self.servers.as_mut() else {
            return div();
        };
        if std::mem::take(&mut sheet.focus_pending) {
            window.focus(&focus, cx);
        }
        sheet.spots.borrow_mut().clear();
        let Some(sheet) = self.servers.as_ref() else {
            return div();
        };
        let focused = focus.is_focused(window);
        let count = sheet.rows().len();
        let note = sheet.note();
        let failed = sheet.failure.is_some();
        let busy = sheet.busy();
        let ollama = sheet.provider == Provider::Ollama;
        // One segment for each provider that is set up, as the sides of
        // the orchestration's sheet are.
        let switch = div()
            .flex()
            .flex_none()
            .rounded_md()
            .border_1()
            .border_color(theme.border)
            .children(providers.into_iter().map(|provider| {
                let shown = provider == sheet.provider;
                let name = provider.name();
                div()
                    .id(SharedString::from(format!("servers-provider-{name}")))
                    .relative()
                    .w(px(sheet_height(SIDE_SWITCH_WIDTH) - 1.))
                    .h(px(sheet_height(22.)))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_md()
                    .text_size(sheet_text(12.))
                    .text_color(if shown { theme.text } else { theme.text_muted })
                    .when(shown, |button| button.bg(theme.selected))
                    .when(!shown, |button| {
                        button
                            .cursor_pointer()
                            .hover(|style| style.bg(theme.hover))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.choose_servers_provider(provider, cx);
                            }))
                    })
                    .child(name)
                    .child(spot(&sheet.spots, format!("provider-{name}")))
            }));
        let header = div()
            .h(px(40.))
            .px_3()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(sheet_text(15.))
                    .font_weight(gpui::FontWeight::BOLD)
                    .child("MCP servers"),
            )
            .child(switch)
            .child(
                div()
                    .id("servers-close")
                    .size(px(24.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|style| style.bg(theme.hover))
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.close_servers(window, cx);
                    }))
                    .child(icon(icons::CROSS, theme.text_muted).size(px(14.))),
            );
        // What this provider's servers are: as tall whatever it says, so
        // what is under it stays where it is clicked.
        let about = sheet.about().map(|about| {
            div()
                .h(px(sheet_height(SERVERS_ABOUT_HEIGHT)))
                .px_3()
                .flex_none()
                .overflow_hidden()
                .text_size(sheet_text(11.))
                .line_height(px(sheet_height(15.)))
                .text_color(theme.text_muted)
                .child(about)
        });
        let root = div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .pb_2()
            .text_size(sheet_text(13.))
            .text_color(theme.text)
            .track_focus(&focus)
            .key_context(if sheet.form.is_some() {
                "ServerForm"
            } else {
                "ServersFilter"
            })
            .on_key_down(cx.listener(|this, event, window, cx| {
                this.servers_key_down(event, window, cx);
            }))
            .on_action(cx.listener(|this, _: &Paste, _, cx| this.paste_servers_filter(cx)))
            // What would act on the message or the file beside it does
            // nothing here.
            .on_action(|_: &Undo, _, _| {})
            .on_action(|_: &Redo, _, _| {})
            .on_action(|_: &Cut, _, _| {})
            .on_action(|_: &Copy, _, _| {})
            .on_action(|_: &SelectAll, _, _| {})
            .on_action(|_: &SendMessage, _, _| {})
            .on_action(|_: &StopAgent, _, _| {})
            .on_action(|_: &Find, _, _| {})
            .on_action(|_: &Replace, _, _| {})
            .on_action(|_: &FindNext, _, _| {})
            .on_action(|_: &FindPrevious, _, _| {})
            .on_action(|_: &GoToDefinition, _, _| {})
            .on_action(|_: &GoToImplementations, _, _| {})
            .on_action(|_: &GoToReferences, _, _| {})
            .on_action(|_: &CloseFile, _, _| {})
            // A press anywhere in it keeps the keyboard in the sheet.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    window.focus(&this.servers_focus, cx);
                }),
            )
            .child(header)
            .children(about);
        // The form is in place of the filter and the list.
        if let Some(form) = &sheet.form {
            return root.child(self.render_server_form(sheet, form, focused, cx));
        }
        // Ollama has none, which is no failure: that is all there is to
        // say, and nothing to filter or add.
        if ollama {
            return root.child(
                div()
                    .flex_1()
                    .px_3()
                    .pt_6()
                    .flex()
                    .flex_col()
                    .items_center()
                    .text_size(sheet_text(13.))
                    .text_color(theme.text_muted)
                    .child(OLLAMA_RUNS_NONE),
            );
        }
        let add = |name: &'static str, cx: &mut Context<Self>| {
            let live = sheet.configures && !busy;
            div()
                .id(name)
                .relative()
                .w(px(sheet_height(ADD_BUTTON_WIDTH)))
                .h(px(sheet_height(30.)))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded_md()
                .border_1()
                .border_color(theme.border)
                .text_size(sheet_text(12.))
                .text_color(if live { theme.text } else { theme.text_muted })
                .when(live, |button| {
                    button
                        .cursor_pointer()
                        .hover(|style| style.bg(theme.hover))
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.open_server_form(cx);
                        }))
                })
                .child("Add server")
                .child(spot(&sheet.spots, name))
        };
        let (before, after) = sheet.filter.around_caret();
        let empty = sheet.filter.text().is_empty();
        let field = div()
            .id("servers-filter")
            .flex_1()
            .min_w_0()
            .h(px(sheet_height(30.)))
            .px_2()
            .flex()
            .items_center()
            .overflow_hidden()
            .bg(theme.background)
            .border_1()
            .border_color(if focused { theme.accent } else { theme.border })
            .rounded_md()
            .cursor_text()
            .child(
                div()
                    .flex_none()
                    .whitespace_nowrap()
                    .child(SharedString::from(before.to_string())),
            )
            .child(
                div()
                    .flex_none()
                    .w(px(1.))
                    .h(px(14.))
                    .when(focused, |caret| caret.bg(theme.text)),
            )
            .child(
                div()
                    .flex_none()
                    .whitespace_nowrap()
                    .child(SharedString::from(after.to_string())),
            )
            .when(empty, |field| {
                field.child(
                    div()
                        .flex_none()
                        .text_color(theme.text_muted)
                        .child("Filter servers…"),
                )
            });
        let filter = div()
            .mx_3()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .child(field)
            .when(sheet.configures, |row| row.child(add("add-server", cx)));
        // What was just added or removed: a line as tall whatever it
        // says, so the rows under it are where they are clicked.
        let said = sheet.said.clone().map(|said| {
            div()
                .h(px(sheet_height(SERVERS_SAID_HEIGHT)))
                .px_3()
                .flex()
                .flex_none()
                .items_end()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_size(sheet_text(12.))
                .text_color(theme.working)
                .child(SharedString::from(said))
        });
        // With no server yet, the way to add one is under saying so.
        let first = !failed
            && sheet.configures
            && matches!(&sheet.listed, Offers::Known(servers) if servers.is_empty());
        let noted = note.map(|note| {
            div()
                .px_3()
                .pt_2()
                .flex_none()
                .text_size(sheet_text(12.))
                .text_color(if failed {
                    theme.error
                } else {
                    theme.text_muted
                })
                .child(SharedString::from(note))
        });
        let first = first.then(|| div().px_3().pt_2().flex().child(add("add-first", cx)));
        let list = uniform_list(
            "server-rows",
            count,
            cx.processor(|this, range: Range<usize>, _, cx| this.render_server_rows(range, cx)),
        )
        .track_scroll(&sheet.scroll)
        .flex_1()
        .min_h_0()
        .mt_2();
        root.child(filter)
            .children(said)
            .children(noted)
            .children(first)
            .child(list)
    }

    /// The form a server is added with: a row for each thing asked, the
    /// label at its left; Cancel and Add under them, and under those what
    /// is wrong.
    fn render_server_form(
        &self,
        sheet: &ServersSheet,
        form: &ServerForm,
        focused: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = theme();
        let provider = sheet.provider;
        let adding = form.adding;
        let row = |label: &'static str| {
            div()
                .h(px(sheet_height(FORM_ROW_HEIGHT)))
                .flex()
                .flex_none()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .w(px(sheet_height(FORM_LABEL_WIDTH)))
                        .flex_none()
                        .truncate()
                        .text_size(sheet_text(12.))
                        .text_color(theme.text_muted)
                        .child(label),
                )
        };
        // A switch of a few choices, the one chosen marked.
        let segments = || {
            div()
                .flex()
                .flex_none()
                .rounded_md()
                .border_1()
                .border_color(theme.border)
        };
        let segment = |name: String, label: &'static str, chosen: bool| {
            div()
                .id(SharedString::from(name.clone()))
                .relative()
                .w(px(sheet_height(SERVER_BUTTON_WIDTH)))
                .h(px(sheet_height(22.)))
                .flex()
                .items_center()
                .justify_center()
                .rounded_md()
                .text_size(sheet_text(12.))
                .text_color(if chosen { theme.text } else { theme.text_muted })
                .when(chosen, |button| button.bg(theme.selected))
                .when(!chosen && !adding, |button| {
                    button.cursor_pointer().hover(|style| style.bg(theme.hover))
                })
                .child(label)
                .child(spot(&sheet.spots, name))
        };
        let kinds = segments().children(Kind::of(provider).iter().map(|&kind| {
            segment(
                format!("type-{}", kind.label()),
                kind.label(),
                kind == form.kind,
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.edit_server_form(cx, |form, provider| form.set_kind(kind, provider));
            }))
        }));
        // With no folder open there is nowhere but the user's own to keep
        // a server.
        let scopes: &[(Scope, &'static str)] = if self.folder.is_some() {
            &[
                (Scope::Local, "Local"),
                (Scope::Project, "Project"),
                (Scope::User, "User"),
            ]
        } else {
            &[(Scope::User, "User")]
        };
        let scope = (provider == Provider::Claude).then(|| {
            row("Scope").child(segments().children(scopes.iter().map(|&(scope, label)| {
                segment(
                    format!("scope-{}", scope.as_str()),
                    label,
                    scope == form.scope,
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.edit_server_form(cx, |form, _| form.scope = scope);
                }))
            })))
        });
        let inputs = form.inputs(provider);
        let mut fields = inputs.into_iter().map(|input| {
            let at = focused && form.at == input && !adding;
            let text = form.field(input);
            let field = div()
                .id(SharedString::from(format!(
                    "server-field-{}",
                    input.label()
                )))
                .flex_1()
                .min_w_0()
                .h(px(sheet_height(26.)))
                .px_2()
                .flex()
                .items_center()
                .overflow_hidden()
                .bg(theme.background)
                .border_1()
                .border_color(if at { theme.accent } else { theme.border })
                .rounded_md()
                .cursor_text()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        this.edit_server_form(cx, |form, _| form.at = input);
                    }),
                );
            let hint = || {
                div()
                    .flex_none()
                    .whitespace_nowrap()
                    .text_color(theme.text_muted)
                    .child(input.hint())
            };
            let field = if at {
                // As it is typed, while the keys are in it.
                let (before, after) = text.around_caret();
                field
                    .child(
                        div()
                            .flex_none()
                            .whitespace_nowrap()
                            .child(SharedString::from(before.to_string())),
                    )
                    .child(div().flex_none().w(px(1.)).h(px(14.)).bg(theme.text))
                    .child(
                        div()
                            .flex_none()
                            .whitespace_nowrap()
                            .child(SharedString::from(after.to_string())),
                    )
                    .when(text.text().is_empty(), |field| field.child(hint()))
            } else if text.text().is_empty() {
                field.child(hint())
            } else {
                // Left, with what may be a secret hidden.
                field.child(
                    div()
                        .flex_none()
                        .whitespace_nowrap()
                        .child(SharedString::from(form.drawn(input))),
                )
            };
            row(input.label()).child(field)
        });
        let button = |name: &'static str, label: &'static str, live: bool| {
            div()
                .id(name)
                .relative()
                .w(px(sheet_height(SERVER_BUTTON_WIDTH)))
                .h(px(sheet_height(24.)))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded_md()
                .border_1()
                .border_color(theme.border)
                .text_size(sheet_text(12.))
                .text_color(if live { theme.text } else { theme.text_muted })
                .when(live, |button| {
                    button.cursor_pointer().hover(|style| style.bg(theme.hover))
                })
                .child(label)
                .child(spot(&sheet.spots, name))
        };
        let buttons = div()
            .h(px(sheet_height(FORM_ROW_HEIGHT + 4.)))
            .flex()
            .flex_none()
            .items_center()
            .justify_end()
            .gap_2()
            .child(
                button("form-cancel", "Cancel", !adding).on_click(cx.listener(
                    |this, _: &ClickEvent, _, cx| {
                        this.close_server_form(cx);
                    },
                )),
            )
            .child(
                button("form-add", if adding { "Adding…" } else { "Add" }, !adding).on_click(
                    cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.add_server(cx);
                    }),
                ),
            );
        let error = form.error.clone().map(|error| {
            div()
                .pt_1()
                .flex_none()
                .text_size(sheet_text(12.))
                .text_color(theme.error)
                .child(SharedString::from(error))
        });
        let name = fields.next();
        div()
            .id("server-form")
            .flex_1()
            .min_h_0()
            .px_3()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            // Greyed while the provider's program runs.
            .when(adding, |form| form.opacity(0.5))
            .child(
                div()
                    .pb_1()
                    .flex_none()
                    .font_weight(gpui::FontWeight::BOLD)
                    .child(SharedString::from(format!(
                        "Add a server to {}",
                        provider.name()
                    ))),
            )
            .children(name)
            .child(row("Type").child(kinds))
            .children(fields)
            .children(scope)
            .child(buttons)
            .children(error)
    }

    /// The rows `range` of the list, read through the view.
    fn render_server_rows(&self, range: Range<usize>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = theme();
        let Some(sheet) = self.servers.as_ref() else {
            return Vec::new();
        };
        let rows = sheet.rows();
        let can_change = sheet.can_change();
        let busy = sheet.busy();
        let range = range.start.min(rows.len())..range.end.min(rows.len());
        let button = |label: &'static str, live: bool| {
            div()
                .w(px(sheet_height(SERVER_BUTTON_WIDTH)))
                .h(px(sheet_height(22.)))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded_md()
                .border_1()
                .border_color(theme.border)
                .text_size(sheet_text(12.))
                .text_color(if live { theme.text } else { theme.text_muted })
                .child(label)
        };
        rows[range]
            .iter()
            .map(|row| match row {
                Row::Heading(heading, count) => div()
                    .h(px(sheet_height(SERVER_ROW_HEIGHT)))
                    .px_3()
                    .pt_2()
                    .flex()
                    .items_center()
                    .font_weight(gpui::FontWeight::BOLD)
                    .child(SharedString::from(format!("{heading} ({count})")))
                    .into_any_element(),
                Row::Server(server) => {
                    let waited_for = sheet.is_waited_for(server);
                    let asked_about = sheet.is_asked_about(server);
                    let changing = sheet
                        .changing
                        .as_ref()
                        .is_some_and(|changing| changing.name == server.name)
                        || sheet
                            .removing
                            .as_ref()
                            .is_some_and(|it| it.running && it.name == server.name);
                    // The mark and the words are in the colour of how it
                    // is doing.
                    let (mark, colour) = match server.health() {
                        _ if changing || waited_for => ("○", theme.text_muted),
                        Health::Connected => ("●", theme.working),
                        Health::NeedsSignIn => ("⚠", theme.warning),
                        Health::Failed => ("✕", theme.error),
                        Health::Pending | Health::Disabled | Health::Other => {
                            ("○", theme.text_muted)
                        }
                    };
                    // Cut before the name is, in a narrow panel.
                    let status = div()
                        .flex()
                        .flex_shrink(1.)
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .items_center()
                        .gap_1p5()
                        .text_size(sheet_text(12.))
                        .text_color(colour)
                        .child(div().text_size(sheet_text(10.)).child(mark))
                        .child(SharedString::from(sheet.status_of(server)));
                    let mut buttons: Vec<Stateful<Div>> = Vec::new();
                    if waited_for {
                        buttons.push(
                            button("Cancel", true)
                                .id(SharedString::from(format!("server-cancel-{}", server.name)))
                                .cursor_pointer()
                                .hover(|style| style.bg(theme.hover))
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.cancel_sign_in(cx);
                                })),
                        );
                    } else if asked_about {
                        // Asked on the row itself: its buttons are the
                        // answer.
                        buttons.push(
                            button("Cancel", true)
                                .id(SharedString::from(format!("server-keep-{}", server.name)))
                                .cursor_pointer()
                                .hover(|style| style.bg(theme.hover))
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.cancel_remove_server(cx);
                                })),
                        );
                        buttons.push(
                            button("Remove", true)
                                .id(SharedString::from(format!(
                                    "server-removed-{}",
                                    server.name
                                )))
                                .text_color(theme.error)
                                .cursor_pointer()
                                .hover(|style| style.bg(theme.hover))
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.remove_server(cx);
                                })),
                        );
                    } else {
                        if can_change {
                            buttons.extend(server.changes().into_iter().map(|change| {
                                let name = server.name.clone();
                                let drawn = button(change.label(), !busy).id(SharedString::from(
                                    format!("server-{}-{}", change.label(), server.name),
                                ));
                                if busy {
                                    return drawn;
                                }
                                drawn
                                    .cursor_pointer()
                                    .hover(|style| style.bg(theme.hover))
                                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                        this.change_server(&name, change, cx);
                                    }))
                            }));
                        }
                        // Last, after what was there before it.
                        if sheet.can_remove(server) {
                            let name = server.name.clone();
                            let drawn = button("Remove", !busy)
                                .id(SharedString::from(format!("server-remove-{}", server.name)));
                            buttons.push(if busy {
                                drawn
                            } else {
                                drawn
                                    .cursor_pointer()
                                    .hover(|style| style.bg(theme.hover))
                                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                        this.ask_remove_server(&name, cx);
                                    }))
                            });
                        }
                    }
                    let name = div()
                        .flex_1()
                        .min_w(px(sheet_height(56.)))
                        .truncate()
                        .child(SharedString::from(server.shown_name().to_string()));
                    let row = div()
                        .w_full()
                        .h(px(sheet_height(SERVER_ROW_HEIGHT)))
                        .px_3()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(name);
                    let row = if asked_about {
                        row.child(
                            div()
                                .flex_shrink(1.)
                                .min_w_0()
                                .truncate()
                                .text_size(sheet_text(12.))
                                .text_color(theme.warning)
                                .child(SharedString::from(format!(
                                    "Remove {}?",
                                    server.shown_name()
                                ))),
                        )
                    } else {
                        row.child(status).children(tools(server).map(|tools| {
                            div()
                                .flex_none()
                                .text_size(sheet_text(11.))
                                .text_color(theme.text_muted)
                                .child(SharedString::from(tools))
                        }))
                    };
                    row.children(buttons).into_any_element()
                }
            })
            .collect()
    }
}

/// Notes where its parent (a `relative` one) is painted, under `name`,
/// for the tests that click it.
fn spot(spots: &Spots, name: impl Into<String>) -> impl IntoElement {
    let spots = spots.clone();
    let name = name.into();
    canvas(
        move |bounds, _, _| {
            spots.borrow_mut().insert(name, bounds);
        },
        |_, _, _, _| {},
    )
    .absolute()
    .size_full()
}

/// How many tools a server gives, as it is shown; nothing for none.
fn tools(server: &Server) -> Option<String> {
    match server.tools {
        0 => None,
        1 => Some("1 tool".to_string()),
        many => Some(format!("{many} tools")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_are_parted_by_blanks_and_kept_whole_in_quotes() {
        assert_eq!(
            split_arguments("  -y pkg \"a b\"  --x=\"c d\" \"\" é"),
            ["-y", "pkg", "a b", "--x=c d", "", "é"]
        );
        assert!(split_arguments("   ").is_empty());
    }

    #[test]
    fn entries_are_names_and_values() {
        assert_eq!(
            pairs(" A=1; B = x=y ;; ", '=', "wrong"),
            Ok(vec![
                ("A".to_string(), "1".to_string()),
                ("B".to_string(), "x=y".to_string())
            ])
        );
        assert_eq!(
            pairs("Authorization: Bearer é", ':', "wrong"),
            Ok(vec![("Authorization".to_string(), "Bearer é".to_string())])
        );
        // What is wrong names nothing typed.
        assert_eq!(pairs("hunter2", '=', "wrong"), Err("wrong".to_string()));
    }

    #[test]
    fn values_are_hidden_once_a_field_is_left() {
        assert_eq!(masked("A=hunter2; B=", '='), "A=•••; B=");
        assert_eq!(masked("Authorization: Bearer x", ':'), "Authorization: •••");
        assert_eq!(masked("hunter2", '='), "•••");
        assert_eq!(masked("", '='), "");
    }

    #[test]
    fn a_form_is_the_server_its_provider_takes() {
        let mut form = ServerForm::new(Scope::Local);
        form.name.insert(" fresh ");
        form.command.insert("npx");
        form.arguments.insert("-y pkg");
        form.environment.insert("TOKEN=abc");
        let server = form.server(Provider::Claude).unwrap();
        assert_eq!(server.name, "fresh");
        assert_eq!(server.scope, Scope::Local);
        assert_eq!(server.check(Provider::Claude), Ok(()));
        // Codex has no scopes, and takes a variable's name for a token.
        form.set_kind(Kind::Http, Provider::Codex);
        form.url.insert("https://example.com/mcp");
        form.bearer.insert("MY_TOKEN");
        let server = form.server(Provider::Codex).unwrap();
        assert_eq!(server.scope, Scope::User);
        assert_eq!(
            server.transport,
            Transport::Http {
                url: "https://example.com/mcp".to_string(),
                headers: Vec::new(),
                bearer_env: Some("MY_TOKEN".to_string()),
            }
        );
        assert_eq!(server.check(Provider::Codex), Ok(()));
        assert_eq!(
            form.inputs(Provider::Codex),
            [Input::Name, Input::Url, Input::Bearer]
        );
    }
}
