//! The agents at work, in every conversation: the model of each one in
//! which something is under way, and under it the agents it started,
//! each under the one that started it (`model::agent::agents`).
//!
//! They are listed in two places, the same rows: those of every
//! conversation under the sessions at the left of the window
//! (`render_agents`, which the list of sessions ends with), and those of
//! the conversation shown in a menu over the message, opened from a
//! button that counts them (`render_agents_button`). A click chooses a
//! row. A double click on a model shows its conversation; on an agent it
//! shows what the agent was told, said and did in a tab of its own, read
//! only (`open_agent_tab`), made of what its conversation heard of it
//! (`Chat::agent_said`) and following it from then on.
//!
//! A right click on an agent of the orchestrator's that is at work opens
//! a menu of what can be done to it alone (`open_agent_menu`): Stop, and
//! giving its work to the next model of its route where there is one.
//! Claude Code's own agents can't be stopped one by one, and have none.
//!
//! Nothing of them is kept: a conversation whose model and agents are
//! all done is no longer listed.

use std::time::Instant;

use gpui::{
    Anchor, AnyElement, App, ClickEvent, Context, Div, FontWeight, MouseButton, MouseDownEvent,
    Pixels, Point, SharedString, Stateful, Window, anchored, deferred, div, prelude::*, px,
};

use super::{
    AgentOf, AssistantPanel, Chat, ChatId, MENU_ROW_HEIGHT, Menu, MenuKind, Offers, Part,
    profile::{PROFILE_ENTRY_HEIGHT, PROFILE_LINE_HEIGHT},
    title_of,
};
use crate::{
    model::agent::{
        self, Provider,
        agents::{Agent, State},
    },
    ui::{
        icons::{self, icon},
        settings::{sessions_height, sessions_scale, sessions_text},
        theme::theme,
    },
};

/// How tall a row of a list of agents is, and the heading of Agents
/// under the sessions, at the default size of the sessions' text. Under
/// the sessions they grow with it ([`agent_row_height`],
/// [`agents_heading_height`]); in the menu over the message they do not.
pub const AGENT_ROW_HEIGHT: f32 = 40.;
pub const AGENTS_HEADING_HEIGHT: f32 = 28.;
/// The room left under the last row of Agents, at the default size of
/// the sessions' text, so it is not pressed against the window's edge.
pub const AGENTS_BOTTOM_PADDING: f32 = 14.;
/// How tall a line between two rows at the bottom of the list of
/// sessions is, with the room over and under it: the one between MCP
/// SERVERS and ORCHESTRATION.
pub const ENTRY_LINE_HEIGHT: f32 = 9.;
/// How far over the bottom of the window the last row of the agents
/// ends, at the default size: under it are a line, the row of the
/// profile and the padding. What is over them is clicked from here.
pub const AGENTS_BOTTOM: f32 = PROFILE_LINE_HEIGHT + PROFILE_ENTRY_HEIGHT + AGENTS_BOTTOM_PADDING;

/// How tall a row of Agents under the sessions is drawn, at the size of
/// the sessions' text chosen: [`AGENT_ROW_HEIGHT`] at the default.
pub fn agent_row_height() -> f32 {
    sessions_height(AGENT_ROW_HEIGHT)
}

/// How tall the heading of Agents is drawn, at the size of the sessions'
/// text chosen: [`AGENTS_HEADING_HEIGHT`] at the default.
pub fn agents_heading_height() -> f32 {
    sessions_height(AGENTS_HEADING_HEIGHT)
}
/// How far a row is moved right for each agent it is under.
const INDENT: f32 = 14.;
/// How many rows of agents are in view under the sessions; more scroll.
const ROWS_IN_VIEW: f32 = 6.;

/// A row of a list of agents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct AgentLine {
    chat: ChatId,
    /// The agent in that conversation; `None` for its model itself.
    agent: Option<String>,
    /// How many agents it is under: none for a model.
    depth: usize,
    name: String,
    state: State,
    /// The model it runs on, the tokens of its last call and how long it
    /// has been at work, as far as each is known.
    detail: String,
}

impl AgentLine {
    /// The row as a line of text. For tests.
    fn shown(&self) -> String {
        let mark = match self.state {
            State::Running => "●",
            State::Waiting => "○",
            State::Done => "✓",
            State::Failed | State::Stopped => "×",
        };
        format!(
            "{}{mark} {} | {}",
            "  ".repeat(self.depth),
            self.name,
            self.detail
        )
    }
}

/// The parts of what is said under a name, those there are.
fn detail(parts: [Option<String>; 4]) -> String {
    parts
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

fn counted(tokens: u64) -> Option<String> {
    (tokens > 0).then(|| format!("{} tokens", agent::tokens(tokens)))
}

/// What an agent is listed by: a few words on what it was asked, or else
/// what kind of agent it is.
fn agent_name(one: &Agent) -> String {
    [&one.name, &one.kind]
        .into_iter()
        .find(|name| !name.is_empty())
        .map_or("Agent".to_string(), Clone::clone)
}

impl AssistantPanel {
    /// The name a model is listed by, for what its provider calls it.
    fn model_name(&self, provider: Provider, resolved: &str) -> String {
        let offers = match provider {
            Provider::Codex => &self.codex,
            _ => &self.claude,
        };
        let known = match offers {
            Offers::Known(models) => models
                .iter()
                .find(|model| model.resolved == resolved && model.id != "default"),
            _ => None,
        };
        known.map_or(resolved.to_string(), |model| model.name.clone())
    }

    /// The agents at work, in the order of the tabs: the model of each
    /// conversation in which something is under way, then the agents it
    /// started, as a tree. Those of the conversation `only` alone, if it
    /// is given.
    pub(super) fn agent_lines(&self, only: Option<ChatId>, now: Instant) -> Vec<AgentLine> {
        let mut lines = Vec::new();
        let listed = |chat: &&Chat| chat.active() && only.is_none_or(|only| only == chat.id);
        for chat in self.chats.iter().filter(listed) {
            lines.push(AgentLine {
                chat: chat.id,
                agent: None,
                depth: 0,
                name: chat.name().to_string(),
                // Grey while it waits: for the user, or for agents left
                // at work once its turn is over.
                state: if chat.busy && chat.working() {
                    State::Running
                } else {
                    State::Waiting
                },
                detail: detail([
                    Some(match &chat.effort {
                        Some(effort) => {
                            format!("{} ({})", self.label_of(chat), super::effort::name(effort))
                        }
                        None => self.label_of(chat),
                    }),
                    counted(chat.tokens),
                    chat.working_for(now),
                    None,
                ]),
            });
            for (depth, one) in chat.agents.rows() {
                lines.push(AgentLine {
                    chat: chat.id,
                    agent: Some(one.id.clone()),
                    depth: depth + 1,
                    name: agent_name(one),
                    state: one.state,
                    detail: detail([
                        one.model
                            .as_deref()
                            .map(|model| self.model_name(chat.provider, model)),
                        counted(one.tokens),
                        one.time(now).map(|time| agent::took(time.as_secs())),
                        // What it is at, while it is.
                        (one.state == State::Running).then(|| one.doing.clone()),
                    ]),
                });
            }
        }
        lines
    }

    /// The rows of the lists of agents, top to bottom, as text: a mark
    /// for how far each has got (● at work, ○ waiting, ✓ done, × not),
    /// its name, and what is said under it. For tests.
    pub fn agent_rows(&self, cx: &App) -> Vec<String> {
        self.agent_lines(None, cx.background_executor().now())
            .iter()
            .map(AgentLine::shown)
            .collect()
    }

    /// The rows of the menu over the message, as text: those of the
    /// conversation shown. For tests.
    pub fn shown_agent_rows(&self, cx: &App) -> Vec<String> {
        let shown = self.shown().map(|chat| chat.id);
        self.agent_lines(shown, cx.background_executor().now())
            .iter()
            .map(AgentLine::shown)
            .collect()
    }

    /// How many agents of the conversation shown are still to do
    /// something, its model among them: what the button over the message
    /// counts.
    pub fn active_agents(&self, cx: &App) -> usize {
        let Some(shown) = self.shown() else {
            return 0;
        };
        Self::count_active(&self.agent_lines(Some(shown.id), cx.background_executor().now()))
    }

    /// The same of every conversation: what Agents under the sessions
    /// counts.
    pub fn all_active_agents(&self, cx: &App) -> usize {
        Self::count_active(&self.agent_lines(None, cx.background_executor().now()))
    }

    fn count_active(lines: &[AgentLine]) -> usize {
        lines.iter().filter(|line| line.state.is_live()).count()
    }

    /// Which row of the list under the sessions is chosen, if one is.
    pub fn chosen_agent(&self, cx: &App) -> Option<usize> {
        let chosen = self.agent_chosen.as_ref()?;
        self.agent_lines(None, cx.background_executor().now())
            .iter()
            .position(|line| (line.chat, &line.agent) == (chosen.0, &chosen.1))
    }

    /// Whether Agents, under the sessions, shows what it lists.
    pub fn agents_are_open(&self) -> bool {
        self.agents_open
    }

    /// Shows what Agents lists, or only its heading again.
    pub fn toggle_agents(&mut self, cx: &mut Context<Self>) {
        self.agents_open = !self.agents_open;
        cx.notify();
    }

    /// Whether the menu of agents is open over the message.
    pub fn agents_menu_is_open(&self) -> bool {
        self.menu
            .as_ref()
            .is_some_and(|menu| menu.kind == MenuKind::Agents)
    }

    /// Opens the menu of agents at `position`, or puts it away.
    pub fn toggle_agents_menu(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        if self.agents_menu_is_open() {
            self.menu = None;
        } else if let Some(chat) = self.shown() {
            self.menu = Some(Menu {
                chat: chat.id,
                position,
                kind: MenuKind::Agents,
                more: false,
            });
        }
        cx.notify();
    }

    // ---- One agent of the orchestrator's ----

    /// Whether the agent `agent` of the conversation `chat` can be stopped
    /// alone, and with it the model its work would go to next: a worker
    /// of the orchestrator's that is at work.
    fn agent_can_stop(&self, chat: ChatId, agent: &str) -> Option<Option<String>> {
        let chat = &self.chats[self.index_of(chat)?];
        if chat.provider != Provider::Orchestrator || chat.session.is_none() {
            return None;
        }
        let one = chat.agents.get(agent)?;
        (one.state == State::Running && one.parent.is_none()).then(|| one.next.clone())
    }

    /// What the menu of an agent offers, if it is open: `View`, `Stop`,
    /// and `Stop and give to <model>` where its work has a model to go
    /// to.
    pub fn agent_menu(&self) -> Option<Vec<String>> {
        let menu = self.menu.as_ref()?;
        let MenuKind::Agent(agent) = &menu.kind else {
            return None;
        };
        let next = self.agent_can_stop(menu.chat, agent)?;
        Some(
            ["View".to_string(), "Stop".to_string()]
                .into_iter()
                .chain(next.map(|next| format!("Stop and give to {next}")))
                .collect(),
        )
    }

    /// Opens the menu of the agent `agent` of the conversation `chat` at
    /// `position`, if anything can be done to it; the row is chosen.
    fn open_agent_menu(
        &mut self,
        chat: ChatId,
        agent: &str,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        if self.agent_can_stop(chat, agent).is_none() {
            return;
        }
        self.agent_chosen = Some((chat, Some(agent.to_string())));
        self.menu = Some(Menu {
            chat,
            position,
            kind: MenuKind::Agent(agent.to_string()),
            more: false,
        });
        cx.notify();
    }

    /// Puts the menu of an agent away once nothing can be done to it: it
    /// ended while the menu was open.
    pub(super) fn drop_stale_agent_menu(&mut self) {
        let stale = self.menu.as_ref().is_some_and(|menu| {
            matches!(&menu.kind, MenuKind::Agent(agent)
                if self.agent_can_stop(menu.chat, agent).is_none())
        });
        if stale {
            self.menu = None;
        }
    }

    /// Stops the agent `agent` of the conversation `chat` alone: a task
    /// stopped is not tried again, and the rest of its run goes on.
    fn stop_agent(&mut self, chat: ChatId, agent: &str, cx: &mut Context<Self>) {
        self.menu = None;
        if self.agent_can_stop(chat, agent).is_some()
            && let Some(session) = self
                .index_of(chat)
                .and_then(|at| self.chats[at].session.as_ref())
        {
            session.stop_agent(agent);
        }
        cx.notify();
    }

    /// Takes the work of the agent `agent` of the conversation `chat`
    /// from its model and gives it to the next of its route.
    fn give_agent_to_next(&mut self, chat: ChatId, agent: &str, cx: &mut Context<Self>) {
        self.menu = None;
        if matches!(self.agent_can_stop(chat, agent), Some(Some(_)))
            && let Some(session) = self
                .index_of(chat)
                .and_then(|at| self.chats[at].session.as_ref())
        {
            session.give_to_next(agent);
        }
        cx.notify();
    }

    /// The menu of an agent, opening upwards from where it was asked for,
    /// as the others of the panel do.
    pub(super) fn render_agent_menu(
        &self,
        menu: &Menu,
        agent: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = theme();
        let chat = menu.chat;
        let next = self.agent_can_stop(chat, agent).flatten();
        let row = |id: &'static str, label: String| {
            div()
                .id(id)
                .h(px(MENU_ROW_HEIGHT))
                .px_3()
                .flex()
                .items_center()
                .cursor_pointer()
                .hover(|style| style.bg(theme.accent).text_color(theme.on_accent))
                .child(div().min_w_0().truncate().child(SharedString::from(label)))
        };
        let viewed = agent.to_string();
        let view = row("agent-view", "View".to_string()).on_click(cx.listener(
            move |this, _: &ClickEvent, window, cx| {
                this.menu = None;
                this.open_agent_tab(chat, &viewed, window, cx);
            },
        ));
        let stopped = agent.to_string();
        let stop = row("agent-stop", "Stop".to_string()).on_click(cx.listener(
            move |this, _: &ClickEvent, _, cx| {
                this.stop_agent(chat, &stopped, cx);
            },
        ));
        let give = next.map(|next| {
            let given = agent.to_string();
            row("agent-give", format!("Stop and give to {next}")).on_click(cx.listener(
                move |this, _: &ClickEvent, _, cx| {
                    this.give_agent_to_next(chat, &given, cx);
                },
            ))
        });
        let list = div()
            .id("agent-menu")
            .w(px(260.))
            .py_1()
            .flex()
            .flex_col()
            .bg(theme.sidebar)
            .text_color(theme.text)
            .text_size(px(13.))
            .border_1()
            .border_color(theme.border)
            .rounded_md()
            .shadow_md()
            .occlude()
            .child(view)
            .child(stop)
            .children(give);
        deferred(
            anchored()
                .anchor(Anchor::BottomLeft)
                .position(menu.position)
                .snap_to_window_with_margin(px(4.))
                .child(list),
        )
        .with_priority(1)
        .into_any_element()
    }

    /// Shows the conversation of the agent `agent` (its model, for
    /// `None`) of the conversation `chat`, with the keyboard in its
    /// message, at the card of the tool that started the agent.
    fn open_agent(
        &mut self,
        chat: ChatId,
        agent: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self.index_of(chat) else {
            return;
        };
        self.agent_chosen = Some((chat, agent.map(str::to_string)));
        self.open = true;
        self.show(index, window, cx);
        let chat: &Chat = &self.chats[index];
        let card = agent
            .and_then(|agent| chat.agents.top_tool(agent))
            .and_then(|tool| {
                chat.parts
                    .iter()
                    .rposition(|part| matches!(part, Part::Tool(card) if card.tool.id == tool))
            });
        if let Some(card) = card {
            chat.list.scroll_to_reveal_item(card);
        }
    }

    /// A row of a list of agents was clicked: it is chosen, and by a
    /// double click its conversation is shown: that of the model, or the
    /// agent's own in a tab of its own.
    fn click_agent(
        &mut self,
        line: &AgentLine,
        clicks: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.agent_chosen = Some((line.chat, line.agent.clone()));
        if clicks >= 2 {
            match line.agent.as_deref() {
                Some(agent) => self.open_agent_tab(line.chat, agent, window, cx),
                None => self.open_agent(line.chat, None, window, cx),
            }
        }
        cx.notify();
    }

    /// Shows what the agent `agent` of the conversation `chat` was told,
    /// said and did, in a tab of its own: the one it has, or a new one
    /// after that conversation and the tabs of its other agents, made of
    /// what was heard of the agent so far. Where the agent's tool is not
    /// known, its conversation instead, at that tool's card.
    fn open_agent_tab(
        &mut self,
        chat: ChatId,
        agent: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(parent) = self.index_of(chat) else {
            return;
        };
        let Some(one) = self.chats[parent]
            .agents
            .get(agent)
            .filter(|one| !one.tool.is_empty())
        else {
            self.open_agent(chat, Some(agent), window, cx);
            return;
        };
        let (tool, name, live) = (one.tool.clone(), agent_name(one), one.state.is_live());
        self.open = true;
        let of = |tab: &Chat| {
            tab.agent_of
                .as_ref()
                .is_some_and(|of| of.parent == chat && of.tool == tool)
        };
        if let Some(at) = self.chats.iter().position(of) {
            self.show(at, window, cx);
            return;
        }
        let mut tab = self.new_conversation();
        tab.title = Some(title_of(&name).into());
        tab.provider = self.chats[parent].provider;
        tab.model = None;
        tab.effort = None;
        tab.agent_of = Some(AgentOf {
            parent: chat,
            tool: tool.clone(),
            live,
        });
        let folder = self.folder.clone();
        for event in self.chats[parent]
            .agent_said
            .get(&tool)
            .into_iter()
            .flatten()
        {
            tab.hear_from_agent(event.clone(), folder.as_deref());
        }
        let mut at = parent + 1;
        while self
            .chats
            .get(at)
            .is_some_and(|next| next.agent_of.as_ref().is_some_and(|of| of.parent == chat))
        {
            at += 1;
        }
        self.chats.insert(at, tab);
        self.show(at, window, cx);
    }

    /// A row of a list of agents: a mark for how far it has got, its
    /// name, and under it its model, tokens and time. `list` tells the
    /// rows of one list from those of the other; `scale` is how much
    /// larger than at the default its text is drawn (the sessions' under
    /// them, none in the menu).
    fn render_agent_line(
        &self,
        list: &'static str,
        index: usize,
        line: &AgentLine,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = theme();
        let sized = |size: f32| px(size * scale);
        let chosen = self
            .agent_chosen
            .as_ref()
            .is_some_and(|chosen| (chosen.0, &chosen.1) == (line.chat, &line.agent));
        let dot = |color| {
            div()
                .w(px(6.))
                .h(px(6.))
                .rounded_full()
                .bg(color)
                .into_any_element()
        };
        let mark = match line.state {
            State::Running => dot(theme.working),
            State::Waiting => dot(theme.idle),
            State::Done => icon(icons::CHECK, theme.working)
                .size(px(12.))
                .into_any_element(),
            State::Failed => icon(icons::CROSS, theme.error)
                .size(px(12.))
                .into_any_element(),
            State::Stopped => icon(icons::CROSS, theme.text_muted)
                .size(px(12.))
                .into_any_element(),
        };
        let clicked = line.clone();
        let (of, agent) = (line.chat, line.agent.clone());
        div()
            .id((list, index))
            .h(px((AGENT_ROW_HEIGHT * scale).round()))
            .mx_2()
            .pr_2()
            .pl(px(8. + INDENT * line.depth as f32))
            .flex()
            .items_center()
            .gap_2()
            .rounded_md()
            .cursor_pointer()
            .when(chosen, |row| row.bg(theme.selected))
            .hover(|style| style.bg(theme.hover))
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                this.click_agent(&clicked, event.click_count(), window, cx);
            }))
            // A right click on an agent of the orchestrator's at work:
            // what can be done to it alone.
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    if let Some(agent) = &agent {
                        this.open_agent_menu(of, agent, event.position, cx);
                    }
                }),
            )
            .child(
                div()
                    .w(px(12.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(mark),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .truncate()
                            .text_size(sized(13.))
                            .text_color(if line.state.is_live() {
                                theme.text
                            } else {
                                theme.text_muted
                            })
                            .child(SharedString::from(line.name.clone())),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(sized(11.))
                            .text_color(theme.text_muted)
                            .child(SharedString::from(line.detail.clone())),
                    ),
            )
    }

    /// Agents, at the bottom of the list of sessions, under a line and
    /// the rows of the MCP servers and the orchestration (a line between
    /// them, [`ENTRY_LINE_HEIGHT`] tall): a heading with
    /// how many are at work, which shows them once clicked. Under them,
    /// a line and the row of the profile, the last thing of the list.
    pub(super) fn render_agents(&self, cx: &mut Context<Self>) -> Div {
        let theme = theme();
        let lines = self.agent_lines(None, cx.background_executor().now());
        let active = Self::count_active(&lines);
        let heading = div()
            .id("agents-heading")
            .h(px(agents_heading_height()))
            .mx_2()
            .px_2()
            .flex()
            .items_center()
            .gap_1()
            .rounded_md()
            .cursor_pointer()
            .text_size(sessions_text(11.))
            .font_weight(FontWeight::BOLD)
            .text_color(theme.text_muted)
            .hover(|style| style.bg(theme.hover))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_agents(cx)))
            .child(icon(
                if self.agents_open {
                    icons::CHEVRON_DOWN
                } else {
                    icons::CHEVRON_RIGHT
                },
                theme.text_muted,
            ))
            .child("AGENTS")
            .children((active > 0).then(|| {
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .font_weight(FontWeight::NORMAL)
                    .child(active.to_string())
                    .child(div().w(px(6.)).h(px(6.)).rounded_full().bg(theme.working))
            }));
        let rows = self.agents_open.then(|| {
            let rows: Vec<_> = lines
                .iter()
                .enumerate()
                .map(|(index, line)| {
                    self.render_agent_line("agent-row", index, line, sessions_scale(), cx)
                })
                .collect();
            div()
                .id("agents-list")
                .max_h(px(agent_row_height() * ROWS_IN_VIEW))
                .overflow_y_scroll()
                .children(lines.is_empty().then(|| {
                    div()
                        .px_4()
                        .py_1()
                        .text_size(sessions_text(12.))
                        .text_color(theme.text_muted)
                        .child("No agents at work.")
                }))
                .children(rows)
        });
        div()
            .flex_none()
            .pt_1()
            .pb(px(sessions_height(AGENTS_BOTTOM_PADDING)))
            .border_t_1()
            .border_color(theme.border)
            .child(self.render_servers_entry(cx))
            .child(div().h(px(1.)).mx_2().my_1().bg(theme.border))
            .child(self.render_orchestration_entry(cx))
            .child(div().h(px(1.)).mx_2().my_1().bg(theme.border))
            .child(heading)
            .children(rows)
            .child(div().h(px(1.)).mx_2().my_1().bg(theme.border))
            .child(self.render_profile_entry(cx))
    }

    /// The button beside the model's that counts the agents at work in
    /// the conversation shown, its model among them, while there are
    /// any: a click lists them over the message.
    pub(super) fn render_agents_button(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let active = self.active_agents(cx);
        if active == 0 && !self.agents_menu_is_open() {
            return None;
        }
        let theme = theme();
        Some(
            div()
                .id("assistant-agents")
                .h(px(24.))
                .px_2()
                .flex()
                .flex_none()
                .items_center()
                .gap_1p5()
                .rounded_md()
                .cursor_pointer()
                .text_size(px(12.))
                .text_color(theme.text_muted)
                .hover(|style| style.bg(theme.hover).text_color(theme.text))
                .on_click(cx.listener(|this, event: &ClickEvent, _, cx| {
                    this.toggle_agents_menu(event.position(), cx);
                }))
                .child(div().w(px(6.)).h(px(6.)).rounded_full().bg(if active > 0 {
                    theme.working
                } else {
                    theme.idle
                }))
                .child(SharedString::from(match active {
                    1 => "1 agent".to_string(),
                    count => format!("{count} agents"),
                })),
        )
    }

    /// The menu of agents, opening upwards from where it was asked for:
    /// the rows Agents lists under the sessions for the conversation it
    /// was opened in.
    pub(super) fn render_agents_menu(
        &self,
        menu: &Menu,
        most: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = theme();
        let lines = self.agent_lines(Some(menu.chat), cx.background_executor().now());
        let rows: Vec<_> = lines
            .iter()
            .enumerate()
            .map(|(index, line)| self.render_agent_line("agent-menu-row", index, line, 1., cx))
            .collect();
        let list = div()
            .id("agents-menu")
            .w(px(340.))
            .max_h(px(most))
            .overflow_y_scroll()
            .py_1()
            .flex()
            .flex_col()
            .bg(theme.sidebar)
            .text_color(theme.text)
            .border_1()
            .border_color(theme.border)
            .rounded_md()
            .shadow_md()
            .occlude()
            .children(lines.is_empty().then(|| {
                div()
                    .px_3()
                    .py_1()
                    .text_size(px(12.))
                    .text_color(theme.text_muted)
                    .child("No agents at work.")
            }))
            .children(rows);
        deferred(
            anchored()
                .anchor(Anchor::BottomLeft)
                .position(menu.position)
                .snap_to_window_with_margin(px(4.))
                .child(list),
        )
        .with_priority(1)
        .into_any_element()
    }
}
