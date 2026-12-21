//! The MCP servers of a provider: MCP servers, a row of the list of
//! sessions over Agents, and `/mcp` typed to Claude Code, open a sheet
//! over the assistant, in place of the conversation: the provider chosen
//! at its head (Claude Code, Ollama, or Codex where it may be asked), its
//! servers under where each is set up, with how each is doing, filtered
//! by what is typed over them, and on each row what can be done to it:
//! Connect, Disconnect, Reconnect, Sign in.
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
    ops::Range,
    time::{Duration, Instant},
};

use gpui::{
    AnyElement, ClickEvent, Context, Div, FocusHandle, KeyDownEvent, MouseButton, Pixels, Point,
    SharedString, Stateful, Task, UniformListScrollHandle, Window, anchored, deferred, div,
    prelude::*, px, uniform_list,
};

use super::{AssistantPanel, ChatId, MENU_ROW_HEIGHT, Offers};
use crate::{
    app::actions::{
        CloseFile, Copy, Cut, Find, FindNext, FindPrevious, GoToDefinition, GoToImplementations,
        GoToReferences, Paste, Redo, Replace, SelectAll, SendMessage, StopAgent, Undo,
    },
    model::{
        agent::{
            self, Event, Options, Provider, Session,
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
/// What is said of Ollama, which runs no MCP servers.
const OLLAMA_RUNS_NONE: &str =
    "Ollama runs no MCP servers, and Norma does not run any for its models yet.";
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
    /// The menu of providers is open, where it was asked for.
    choosing: Option<Point<Pixels>>,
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

    /// The buttons of a server's row, as they are labelled.
    fn buttons_of(&self, server: &Server) -> Vec<&'static str> {
        if !self.can_change() {
            Vec::new()
        } else if self.is_waited_for(server) {
            vec!["Cancel"]
        } else {
            server.changes().into_iter().map(Change::label).collect()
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
            Offers::Known(servers) if servers.is_empty() => Some("No MCP servers.".to_string()),
            Offers::Known(_) if self.rows().is_empty() => Some("No server matches.".to_string()),
            Offers::Known(_) if !self.can_change() => Some(NO_FOLDER.to_string()),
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
            choosing: None,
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
        sheet.choosing = None;
        if sheet.provider != provider {
            sheet.provider = provider;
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
        let Some(sheet) = self.servers.as_mut().filter(|sheet| {
            sheet.can_change() && sheet.changing.is_none() && sheet.waiting.is_none()
        }) else {
            return;
        };
        let Some(session) = &sheet.session else {
            return;
        };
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
        let field = &mut sheet.filter;
        match keystroke.key.as_str() {
            // The menu of providers first, then the sheet.
            "escape" if sheet.choosing.is_some() => sheet.choosing = None,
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
        cx.stop_propagation();
        cx.notify();
    }

    /// Types `text` into the filter, up to its first line break.
    pub fn type_servers_filter(&mut self, text: &str, cx: &mut Context<Self>) {
        if let Some(sheet) = &mut self.servers {
            sheet.filter.insert(text.lines().next().unwrap_or_default());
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
        let Some(sheet) = self.servers.as_mut() else {
            return div();
        };
        if std::mem::take(&mut sheet.focus_pending) {
            window.focus(&focus, cx);
        }
        let sheet = &*sheet;
        let focused = focus.is_focused(window);
        let count = sheet.rows().len();
        let note = sheet.note();
        let failed = sheet.failure.is_some();
        let provider = div()
            .id("servers-provider")
            .h(px(sheet_height(24.)))
            .px_2()
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .rounded_md()
            .border_1()
            .border_color(theme.border)
            .cursor_pointer()
            .text_size(sheet_text(12.))
            .hover(|style| style.bg(theme.hover))
            .on_click(cx.listener(|this, event: &ClickEvent, _, cx| {
                if let Some(sheet) = &mut this.servers {
                    sheet.choosing = match sheet.choosing {
                        Some(_) => None,
                        None => Some(event.position()),
                    };
                    cx.notify();
                }
            }))
            .child(sheet.provider.name())
            .child(icon(icons::CHEVRON_DOWN, theme.text_muted).size(px(12.)));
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
            .child(provider)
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
        let (before, after) = sheet.filter.around_caret();
        let empty = sheet.filter.text().is_empty();
        let field = div()
            .id("servers-filter")
            .mx_3()
            .h(px(sheet_height(30.)))
            .px_2()
            .flex()
            .flex_none()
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
        let said = note.map(|note| {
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
        let list = uniform_list(
            "server-rows",
            count,
            cx.processor(|this, range: Range<usize>, _, cx| this.render_server_rows(range, cx)),
        )
        .track_scroll(&sheet.scroll)
        .flex_1()
        .min_h_0()
        .mt_2();
        let menu = sheet
            .choosing
            .map(|position| self.render_providers(position, cx));
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .pb_2()
            .text_size(sheet_text(13.))
            .text_color(theme.text)
            .track_focus(&focus)
            .key_context("ServersFilter")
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
            // A press anywhere in it keeps the keyboard in the filter,
            // and puts the menu of providers away (a press in the menu
            // does not come this far).
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    window.focus(&this.servers_focus, cx);
                    if let Some(sheet) = &mut this.servers
                        && sheet.choosing.take().is_some()
                    {
                        cx.notify();
                    }
                }),
            )
            .child(header)
            .child(field)
            .children(said)
            .child(list)
            .children(menu)
    }

    /// The menu of providers, under where it was asked for.
    fn render_providers(&self, position: Point<Pixels>, cx: &mut Context<Self>) -> AnyElement {
        let theme = theme();
        let current = self.servers.as_ref().map(|sheet| sheet.provider);
        let rows = self
            .servers_providers()
            .into_iter()
            .enumerate()
            .map(|(index, provider)| {
                div()
                    .id(("servers-provider-row", index))
                    .h(px(sheet_height(MENU_ROW_HEIGHT)))
                    .px_3()
                    .flex()
                    .items_center()
                    .gap_2()
                    .cursor_pointer()
                    .hover(|style| style.bg(theme.accent).text_color(theme.on_accent))
                    // The sheet behind is not told of the press, which would
                    // put the menu away before the click.
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.choose_servers_provider(provider, cx);
                    }))
                    .child(
                        div()
                            .w(px(10.))
                            .flex_none()
                            .child(if current == Some(provider) { "✓" } else { "" }),
                    )
                    .child(provider.name())
            });
        let list = div()
            .w(px(sheet_height(200.)))
            .py_1()
            .flex()
            .flex_col()
            .bg(theme.sidebar)
            .text_color(theme.text)
            .text_size(sheet_text(13.))
            .border_1()
            .border_color(theme.border)
            .rounded_md()
            .shadow_md()
            .occlude()
            .children(rows);
        deferred(
            anchored()
                .position(position)
                .snap_to_window_with_margin(px(4.))
                .child(list),
        )
        .with_priority(1)
        .into_any_element()
    }

    /// The rows `range` of the list, read through the view.
    fn render_server_rows(&self, range: Range<usize>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = theme();
        let Some(sheet) = self.servers.as_ref() else {
            return Vec::new();
        };
        let rows = sheet.rows();
        let can_change = sheet.can_change();
        let busy = sheet.changing.is_some() || sheet.waiting.is_some();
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
                    let changing = sheet
                        .changing
                        .as_ref()
                        .is_some_and(|changing| changing.name == server.name);
                    let (mark, colour) = match server.health() {
                        _ if changing || waited_for => ("○", theme.idle),
                        Health::Connected => ("●", theme.working),
                        Health::NeedsSignIn => ("⚠", theme.warning),
                        Health::Failed => ("✕", theme.error),
                        Health::Pending | Health::Disabled | Health::Other => ("○", theme.idle),
                    };
                    let status = div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap_1p5()
                        .text_color(match server.health() {
                            _ if changing || waited_for => theme.text_muted,
                            Health::NeedsSignIn => theme.warning,
                            Health::Failed => theme.error,
                            _ => theme.text_muted,
                        })
                        .child(
                            div()
                                .text_size(sheet_text(10.))
                                .text_color(colour)
                                .child(mark),
                        )
                        .child(SharedString::from(sheet.status_of(server)));
                    let buttons: Vec<Stateful<Div>> = if !can_change {
                        Vec::new()
                    } else if waited_for {
                        vec![
                            button("Cancel", true)
                                .id(SharedString::from(format!("server-cancel-{}", server.name)))
                                .cursor_pointer()
                                .hover(|style| style.bg(theme.hover))
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.cancel_sign_in(cx);
                                })),
                        ]
                    } else {
                        server
                            .changes()
                            .into_iter()
                            .map(|change| {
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
                            })
                            .collect()
                    };
                    div()
                        .w_full()
                        .h(px(sheet_height(SERVER_ROW_HEIGHT)))
                        .px_3()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .child(SharedString::from(server.shown_name().to_string())),
                        )
                        .children(tools(server).map(|tools| {
                            div()
                                .flex_none()
                                .text_size(sheet_text(11.))
                                .text_color(theme.text_muted)
                                .child(SharedString::from(tools))
                        }))
                        .child(status)
                        .children(buttons)
                        .into_any_element()
                }
            })
            .collect()
    }
}

/// How many tools a server gives, as it is shown; nothing for none.
fn tools(server: &Server) -> Option<String> {
    match server.tools {
        0 => None,
        1 => Some("1 tool".to_string()),
        many => Some(format!("{many} tools")),
    }
}
