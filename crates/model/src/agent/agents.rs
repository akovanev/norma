//! The agents a model started to do parts of its work, in one
//! conversation: which there are, under which other, how far each has
//! got and how it ended.
//!
//! They are told from what the conversation's provider says
//! ([`Agents::hear`]): the use of the tool that starts one, then that it
//! began, how far it has got, and that it is over. An agent is under the
//! model itself or under another agent, so they are a tree, listed with
//! how deep each is ([`Agents::rows`]). Time is counted by the clock of
//! whoever hears, never looked up here.

use std::time::{Duration, Instant};

use super::{AgentEnd, Event};

/// The tools that start an agent, as Claude Code names them.
const STARTERS: [&str; 2] = ["Agent", "Task"];

/// How far an agent has got.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// The model asked for it, and it has not begun.
    Waiting,
    Running,
    Done,
    Failed,
    /// Stopped by the user, or with whoever started it.
    Stopped,
}

impl State {
    /// Whether it is still to do something.
    pub fn is_live(self) -> bool {
        matches!(self, State::Waiting | State::Running)
    }
}

/// One agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Agent {
    /// What its provider names it by; until it begins, the use of the
    /// tool that asked for it.
    pub id: String,
    /// The use of the tool that started it.
    pub tool: String,
    /// The agent that started it; `None` for the model itself.
    pub parent: Option<String>,
    /// A few words on what it was asked.
    pub name: String,
    /// What kind of agent it is.
    pub kind: String,
    /// The model it runs on, once that is said.
    pub model: Option<String>,
    /// The model its work is given to if it fails, where that is said.
    pub next: Option<String>,
    /// The tokens of its last call: what it read and wrote.
    pub tokens: u64,
    /// What it was last said to be doing.
    pub doing: String,
    pub state: State,
    /// It works on while whoever started it goes on.
    pub background: bool,
    began: Option<Instant>,
    took: Option<Duration>,
}

impl Agent {
    /// How long it has been at work, or was; nothing before it began.
    pub fn time(&self, now: Instant) -> Option<Duration> {
        self.took
            .or_else(|| self.began.map(|began| now.saturating_duration_since(began)))
    }

    fn end(&mut self, state: State, now: Instant) {
        self.state = state;
        self.took = self.time(now);
    }
}

/// The agents of one conversation, in the order they were heard of.
#[derive(Debug, Default)]
pub struct Agents {
    list: Vec<Agent>,
}

impl Agents {
    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// How many are still to do something.
    pub fn live(&self) -> usize {
        self.list
            .iter()
            .filter(|agent| agent.state.is_live())
            .count()
    }

    /// Forgets them all.
    pub fn clear(&mut self) {
        self.list.clear();
    }

    /// The agent named `id`.
    pub fn get(&self, id: &str) -> Option<&Agent> {
        self.list.iter().find(|agent| agent.id == id)
    }

    /// The agent started by the use of the tool `tool`.
    pub fn of_tool(&self, tool: &str) -> Option<&Agent> {
        self.list.iter().find(|agent| agent.tool == tool)
    }

    fn get_mut(&mut self, id: &str) -> Option<&mut Agent> {
        self.list.iter_mut().find(|agent| agent.id == id)
    }

    /// Takes what a provider said. Says whether anything of the agents
    /// changed by it.
    pub fn hear(&mut self, event: &Event, now: Instant) -> bool {
        match event {
            Event::ToolUsed(tool) if STARTERS.contains(&tool.name.as_str()) => {
                if self.list.iter().any(|agent| agent.tool == tool.id) {
                    return false;
                }
                self.list.push(Agent {
                    id: tool.id.clone(),
                    tool: tool.id.clone(),
                    parent: None,
                    name: tool.summary.clone(),
                    kind: String::new(),
                    model: None,
                    next: None,
                    tokens: 0,
                    doing: String::new(),
                    state: State::Waiting,
                    background: false,
                    began: None,
                    took: None,
                });
                true
            }
            // Its tool answered: one that never began was refused, and
            // one in the foreground is over even if nothing said so.
            Event::ToolAnswered { id, failed, .. } => {
                let Some(agent) = self
                    .list
                    .iter_mut()
                    .find(|agent| agent.tool == *id && agent.state.is_live())
                else {
                    return false;
                };
                match agent.state {
                    State::Waiting if *failed => agent.end(State::Failed, now),
                    State::Waiting => agent.end(State::Stopped, now),
                    _ if agent.background => return false,
                    _ if *failed => agent.end(State::Failed, now),
                    _ => agent.end(State::Done, now),
                }
                true
            }
            Event::AgentStarted {
                id,
                parent,
                tool,
                name,
                kind,
                background,
            } => {
                // The one asked for by that use of the tool, or one
                // started again, or one nothing was heard of before.
                let known = self.list.iter().position(|agent| agent.id == *id);
                let asked = || {
                    self.list.iter().position(|agent| {
                        !tool.is_empty() && agent.tool == *tool && agent.state == State::Waiting
                    })
                };
                let at = match known.or_else(asked) {
                    Some(at) => at,
                    None => {
                        self.list.push(Agent {
                            id: id.clone(),
                            tool: tool.clone(),
                            parent: None,
                            name: String::new(),
                            kind: String::new(),
                            model: None,
                            next: None,
                            tokens: 0,
                            doing: String::new(),
                            state: State::Waiting,
                            background: false,
                            began: None,
                            took: None,
                        });
                        self.list.len() - 1
                    }
                };
                let agent = &mut self.list[at];
                agent.id = id.clone();
                // One started again keeps what it was started with.
                if agent.parent.is_none() {
                    agent.parent = parent.clone();
                }
                if !name.is_empty() {
                    agent.name = name.clone();
                }
                if !kind.is_empty() {
                    agent.kind = kind.clone();
                }
                agent.background = *background;
                agent.state = State::Running;
                agent.began = Some(now);
                agent.took = None;
                true
            }
            Event::AgentProgress { id, tokens, doing } => {
                let Some(agent) = self.get_mut(id).filter(|agent| agent.state.is_live()) else {
                    return false;
                };
                if *tokens > 0 {
                    agent.tokens = *tokens;
                }
                agent.doing = doing.clone();
                true
            }
            Event::AgentModel { id, model } => {
                let Some(agent) = self.get_mut(id) else {
                    return false;
                };
                agent.model = Some(model.clone());
                true
            }
            Event::AgentNext { id, next } => {
                let Some(agent) = self.get_mut(id) else {
                    return false;
                };
                agent.next.clone_from(next);
                true
            }
            Event::AgentEnded { id, how, tokens } => {
                let Some(agent) = self.get_mut(id) else {
                    return false;
                };
                if let Some(tokens) = tokens.filter(|tokens| *tokens > 0) {
                    agent.tokens = tokens;
                }
                // Said twice, as a change and as a notice: the first
                // stands.
                if agent.state.is_live() {
                    agent.end(
                        match how {
                            AgentEnd::Done => State::Done,
                            AgentEnd::Failed => State::Failed,
                            AgentEnd::Stopped => State::Stopped,
                        },
                        now,
                    );
                }
                true
            }
            Event::AgentsLive(live) => {
                let mut changed = false;
                for agent in &mut self.list {
                    let listed = live.contains(&agent.id);
                    if listed && !agent.background {
                        // Moved to the background since it began.
                        agent.background = true;
                        changed = true;
                    }
                    if listed && !agent.state.is_live() {
                        // Taken to be over too soon.
                        agent.state = State::Running;
                        agent.took = None;
                        changed = true;
                    } else if !listed && agent.background && agent.state == State::Running {
                        // Gone with nothing said of its end.
                        agent.end(State::Stopped, now);
                        changed = true;
                    }
                }
                changed
            }
            Event::TurnEnded { .. } => self.turn_ended(now),
            Event::Ended { .. } => self.end_all(now),
            _ => false,
        }
    }

    /// Whether the agent at `at`, or one it is under, works in the
    /// background.
    fn in_background(&self, at: usize) -> bool {
        let mut agent = &self.list[at];
        // No deeper than there are agents: a parent named in a circle
        // ends the walk.
        for _ in 0..self.list.len() {
            if agent.background {
                return true;
            }
            match agent.parent.as_deref().and_then(|parent| self.get(parent)) {
                Some(parent) => agent = parent,
                None => break,
            }
        }
        agent.background
    }

    /// The model's turn is over: the agents it waited for are over with
    /// it, whatever was said of them. Those in the background work on.
    pub fn turn_ended(&mut self, now: Instant) -> bool {
        let over: Vec<usize> = (0..self.list.len())
            .filter(|at| self.list[*at].state.is_live() && !self.in_background(*at))
            .collect();
        for at in &over {
            self.list[*at].end(State::Stopped, now);
        }
        !over.is_empty()
    }

    /// The provider is gone, and every agent with it.
    pub fn end_all(&mut self, now: Instant) -> bool {
        let mut changed = false;
        for agent in &mut self.list {
            if agent.state.is_live() {
                agent.end(State::Stopped, now);
                changed = true;
            }
        }
        changed
    }

    /// The agents as a tree: each after the one that started it, with
    /// how deep it is (0 for one the model itself started). One whose
    /// parent is not known is listed as the model's own.
    pub fn rows(&self) -> Vec<(usize, &Agent)> {
        let mut rows = Vec::with_capacity(self.list.len());
        let is_top = |agent: &Agent| {
            agent
                .parent
                .as_deref()
                .is_none_or(|parent| parent == agent.id || self.get(parent).is_none())
        };
        for agent in self.list.iter().filter(|agent| is_top(agent)) {
            self.rows_under(agent, 0, &mut rows);
        }
        // One left out by parents named in a circle is still listed.
        for agent in &self.list {
            if !rows.iter().any(|(_, listed)| listed.id == agent.id) {
                rows.push((0, agent));
            }
        }
        rows
    }

    fn rows_under<'a>(
        &'a self,
        agent: &'a Agent,
        depth: usize,
        rows: &mut Vec<(usize, &'a Agent)>,
    ) {
        if depth > self.list.len() || rows.iter().any(|(_, listed)| listed.id == agent.id) {
            return;
        }
        rows.push((depth, agent));
        for child in &self.list {
            if child.id != agent.id && child.parent.as_deref() == Some(agent.id.as_str()) {
                self.rows_under(child, depth + 1, rows);
            }
        }
    }

    /// The use of the tool, by the model itself, that the agent `id`
    /// comes from: its own, or that of the agent it is under at the top.
    pub fn top_tool(&self, id: &str) -> Option<&str> {
        let mut agent = self.get(id)?;
        for _ in 0..self.list.len() {
            match agent.parent.as_deref().and_then(|parent| self.get(parent)) {
                Some(parent) if parent.id != agent.id => agent = parent,
                _ => break,
            }
        }
        Some(agent.tool.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::super::Tool;
    use super::*;

    fn used(id: &str, name: &str, summary: &str) -> Event {
        Event::ToolUsed(Tool {
            id: id.to_string(),
            name: name.to_string(),
            summary: summary.to_string(),
            is_path: false,
            detail: String::new(),
            is_diff: false,
        })
    }

    fn started(id: &str, parent: Option<&str>, tool: &str, name: &str, background: bool) -> Event {
        Event::AgentStarted {
            id: id.to_string(),
            parent: parent.map(str::to_string),
            tool: tool.to_string(),
            name: name.to_string(),
            kind: "general-purpose".to_string(),
            background,
        }
    }

    fn ended(id: &str, how: AgentEnd, tokens: Option<u64>) -> Event {
        Event::AgentEnded {
            id: id.to_string(),
            how,
            tokens,
        }
    }

    fn shown(agents: &Agents) -> Vec<String> {
        agents
            .rows()
            .iter()
            .map(|(depth, agent)| {
                format!("{}{} {:?}", "  ".repeat(*depth), agent.name, agent.state)
            })
            .collect()
    }

    #[test]
    fn an_agent_waits_runs_and_is_done() {
        let start = Instant::now();
        let at = |seconds: u64| start + Duration::from_secs(seconds);
        let mut agents = Agents::default();
        // A tool that starts no agent is none.
        assert!(!agents.hear(&used("t0", "Bash", "ls"), at(0)));
        assert!(agents.hear(&used("t1", "Agent", "Look for it"), at(0)));
        assert_eq!(shown(&agents), ["Look for it Waiting"]);
        assert_eq!(agents.live(), 1);
        assert_eq!(agents.rows()[0].1.time(at(5)), None);

        // The one asked for by that use of the tool, not one more.
        assert!(agents.hear(&started("a1", None, "t1", "Look for it", false), at(1)));
        assert_eq!(shown(&agents), ["Look for it Running"]);
        assert_eq!(agents.get("a1").unwrap().kind, "general-purpose");
        assert_eq!(
            agents.get("a1").unwrap().time(at(4)),
            Some(Duration::from_secs(3))
        );

        agents.hear(
            &Event::AgentProgress {
                id: "a1".to_string(),
                tokens: 29_590,
                doing: "Running ls".to_string(),
            },
            at(2),
        );
        agents.hear(
            &Event::AgentModel {
                id: "a1".to_string(),
                model: "claude-haiku-5-5".to_string(),
            },
            at(2),
        );
        let agent = agents.get("a1").unwrap();
        assert_eq!(
            (agent.tokens, agent.doing.as_str(), agent.model.as_deref()),
            (29_590, "Running ls", Some("claude-haiku-5-5"))
        );

        // Its end is said twice; the first stands, the tokens are the
        // last said.
        agents.hear(&ended("a1", AgentEnd::Done, None), at(5));
        agents.hear(&ended("a1", AgentEnd::Stopped, Some(52_393)), at(9));
        let agent = agents.get("a1").unwrap();
        assert_eq!((agent.state, agent.tokens), (State::Done, 52_393));
        // The time it took stays what it was.
        assert_eq!(agent.time(at(60)), Some(Duration::from_secs(4)));
        assert_eq!(agents.live(), 0);
        // News of one that is over, or of one never heard of, is none.
        assert!(!agents.hear(
            &Event::AgentProgress {
                id: "a1".to_string(),
                tokens: 1,
                doing: String::new(),
            },
            at(10)
        ));
        assert!(!agents.hear(&ended("nobody", AgentEnd::Done, None), at(10)));
    }

    #[test]
    fn agents_are_a_tree() {
        let now = Instant::now();
        let mut agents = Agents::default();
        for event in [
            used("t1", "Agent", "Outer"),
            used("t2", "Task", "Other"),
            started("a2", None, "t2", "Other", false),
            started("a1", None, "t1", "Outer", false),
            // Started by an agent: nothing was heard of the tool's use.
            started("a3", Some("a1"), "t9", "Inner", false),
            started("a4", Some("a3"), "t10", "Innermost", false),
            // Under one nothing is known of: the model's own.
            started("a5", Some("gone"), "t11", "Lost", false),
        ] {
            agents.hear(&event, now);
        }
        assert_eq!(
            shown(&agents),
            [
                "Outer Running",
                "  Inner Running",
                "    Innermost Running",
                "Other Running",
                "Lost Running",
            ]
        );
        // Each comes from a use of a tool by the model itself.
        assert_eq!(agents.top_tool("a4"), Some("t1"));
        assert_eq!(agents.top_tool("a2"), Some("t2"));
        assert_eq!(agents.top_tool("nobody"), None);
    }

    #[test]
    fn parents_in_a_circle_are_listed_once_each() {
        let now = Instant::now();
        let mut agents = Agents::default();
        agents.hear(&started("a1", Some("a2"), "", "One", false), now);
        agents.hear(&started("a2", Some("a1"), "", "Two", false), now);
        agents.hear(&started("a3", Some("a3"), "", "Own", false), now);
        assert_eq!(agents.rows().len(), 3);
        assert!(agents.top_tool("a1").is_some());
        agents.turn_ended(now);
        assert_eq!(agents.live(), 0);
    }

    #[test]
    fn the_end_of_a_turn_ends_all_but_the_background() {
        let now = Instant::now();
        let mut agents = Agents::default();
        for event in [
            used("t1", "Agent", "Front"),
            started("a1", None, "t1", "Front", false),
            used("t2", "Agent", "Back"),
            started("a2", None, "t2", "Back", true),
            // One a background agent waits for works on with it.
            started("a3", Some("a2"), "t3", "Under back", false),
            used("t4", "Agent", "Never began"),
        ] {
            agents.hear(&event, now);
        }
        // The tool of a background agent answers as it starts.
        assert!(!agents.hear(
            &Event::ToolAnswered {
                id: "t2".to_string(),
                text: "launched".to_string(),
                failed: false,
            },
            now
        ));
        assert!(agents.hear(&Event::TurnEnded { failure: None }, now));
        assert_eq!(
            shown(&agents),
            [
                "Front Stopped",
                "Back Running",
                "  Under back Running",
                "Never began Stopped",
            ]
        );
        assert_eq!(agents.live(), 2);
        // The provider gone, so are they all.
        assert!(agents.hear(&Event::Ended { why: String::new() }, now));
        assert_eq!(agents.live(), 0);
        agents.clear();
        assert!(agents.is_empty());
    }

    #[test]
    fn the_answer_of_its_tool_ends_an_agent_nothing_else_ended() {
        let now = Instant::now();
        let mut agents = Agents::default();
        agents.hear(&used("t1", "Agent", "Refused"), now);
        agents.hear(&used("t2", "Agent", "Quiet"), now);
        agents.hear(&started("a2", None, "t2", "Quiet", false), now);
        let answered = |id: &str, failed: bool| Event::ToolAnswered {
            id: id.to_string(),
            text: String::new(),
            failed,
        };
        agents.hear(&answered("t1", true), now);
        agents.hear(&answered("t2", false), now);
        assert_eq!(shown(&agents), ["Refused Failed", "Quiet Done"]);
    }

    #[test]
    fn the_background_is_what_is_listed_of_it() {
        let now = Instant::now();
        let mut agents = Agents::default();
        agents.hear(&started("a1", None, "t1", "Moved", false), now);
        agents.hear(&started("a2", None, "t2", "Vanished", true), now);
        // The list may come before the agent is said to have begun.
        agents.hear(&Event::AgentsLive(vec!["a3".to_string()]), now);
        agents.hear(&started("a3", None, "t3", "Late", true), now);
        assert_eq!(agents.get("a2").unwrap().state, State::Stopped);
        assert_eq!(agents.get("a3").unwrap().state, State::Running);

        // One moved to the background: its tool answers, and it works on.
        agents.hear(
            &Event::ToolAnswered {
                id: "t1".to_string(),
                text: String::new(),
                failed: false,
            },
            now,
        );
        assert_eq!(agents.get("a1").unwrap().state, State::Done);
        let live = Event::AgentsLive(vec!["a1".to_string(), "a3".to_string()]);
        assert!(agents.hear(&live, now));
        let moved = agents.get("a1").unwrap();
        assert!(moved.background && moved.state == State::Running);
        // The same list again is no news.
        assert!(!agents.hear(&live, now));
        agents.turn_ended(now);
        assert_eq!(agents.live(), 2);
    }

    #[test]
    fn an_agent_started_again_runs_again() {
        let start = Instant::now();
        let mut agents = Agents::default();
        agents.hear(&started("a1", Some("a0"), "t1", "Again", true), start);
        agents.hear(&ended("a1", AgentEnd::Done, Some(10)), start);
        let later = start + Duration::from_secs(30);
        // With no words of its own this time, and no parent said.
        agents.hear(&started("a1", None, "", "", true), later);
        let agent = agents.get("a1").unwrap();
        assert_eq!(
            (agent.state, agent.name.as_str(), agent.parent.as_deref()),
            (State::Running, "Again", Some("a0"))
        );
        assert_eq!(
            agent.time(later + Duration::from_secs(2)),
            Some(Duration::from_secs(2))
        );
        assert_eq!(agents.rows().len(), 1);
    }
}
