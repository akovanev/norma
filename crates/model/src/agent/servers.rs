//! The MCP servers a provider runs for its model, as it says it has them:
//! each one's name, where it is set up and how it is doing, and how they
//! are listed (by where they are set up, then by name) and filtered.
//!
//! Only what is shown is kept: never how a server is reached, which may
//! hold a token (Claude Code says it, in `config`, and it is not read).
//!
//! A server can be turned off and on again, or reached again
//! ([`Change`]): the provider does it, and keeps the choice itself (Claude
//! Code for the folder it runs in, in its own `~/.claude.json`). Codex's
//! can't be turned off or on here ([`Server::toggles`]): Codex offers no
//! way to do it that keeps to the folder and leaves the rest of the user's
//! settings as they are.

/// One MCP server, as its provider says it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Server {
    /// As the provider names it (`github`, `claude.ai Gmail`).
    pub name: String,
    /// Where it is set up, as the provider says it (Claude Code's `user`,
    /// `project`, `local`, `claudeai`, `dynamic`).
    pub scope: String,
    /// Who set it up, as the provider says it: Claude Code's `plugin`
    /// for a plugin's, whatever its scope.
    pub source: String,
    /// How it is doing, as the provider says it (`connected`,
    /// `needs-auth`, `pending`, `failed`…).
    pub status: String,
    /// How many tools it gives the model.
    pub tools: usize,
    /// It can be turned off and on again here (Claude Code's); otherwise
    /// only reached again and signed in to (Codex's).
    pub toggles: bool,
}

/// How a server is doing, as it is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Health {
    Connected,
    /// It is still being reached.
    Pending,
    /// It waits for the user to sign in.
    NeedsSignIn,
    Failed,
    /// Turned off by the user.
    Disabled,
    /// Anything else said of it.
    Other,
}

/// What the user can have a provider do to one of its servers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// Turn it on again, and reach it.
    Enable,
    /// Turn it off: its tools are no longer given to the model.
    Disable,
    /// Reach it again: for one that failed, or to start it afresh.
    Reconnect,
    /// Sign in to it: reach it again, which is enough where the user has
    /// signed in already, or else have them sign in in their browser
    /// ([`SignIn`]).
    SignIn,
}

/// What the user is to do to sign in to a server, as its provider says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignIn {
    /// The page to sign in on, in the user's browser; none where nothing
    /// is left for them to do.
    pub url: Option<String>,
    /// The provider hears of the signing in itself (the page comes back
    /// to it): otherwise the server is to be reached again to find out.
    pub hears: bool,
}

impl Change {
    /// What the button that asks for it says.
    pub fn label(self) -> &'static str {
        match self {
            Change::Enable => "Connect",
            Change::Disable => "Disconnect",
            Change::Reconnect => "Reconnect",
            Change::SignIn => "Sign in",
        }
    }

    /// What is said of a server while it is being done.
    pub fn doing(self) -> &'static str {
        match self {
            Change::Enable => "Connecting…",
            Change::Disable => "Disconnecting…",
            Change::Reconnect => "Reconnecting…",
            Change::SignIn => "Signing in…",
        }
    }

    /// What could not be done, said before why.
    pub fn failed(self) -> &'static str {
        match self {
            Change::Enable => "Could not connect",
            Change::Disable => "Could not disconnect",
            Change::Reconnect => "Could not reconnect",
            Change::SignIn => "Could not sign in to",
        }
    }
}

impl Server {
    pub fn health(&self) -> Health {
        match self.status.as_str() {
            "connected" => Health::Connected,
            "pending" => Health::Pending,
            "needs-auth" => Health::NeedsSignIn,
            "failed" => Health::Failed,
            "disabled" => Health::Disabled,
            _ => Health::Other,
        }
    }

    /// How it is doing, in words.
    pub fn status_label(&self) -> String {
        match self.health() {
            Health::Connected => "Connected".to_string(),
            Health::Pending => "Connecting…".to_string(),
            Health::NeedsSignIn => "Needs sign-in".to_string(),
            Health::Failed => "Failed".to_string(),
            Health::Disabled => "Disconnected".to_string(),
            Health::Other => capitalized(&self.status.replace('-', " ")),
        }
    }

    /// What can be done to it, in the order the buttons are drawn: one
    /// that failed can be reached again, one that waits for it signed in
    /// to, and every one that [`toggles`](Self::toggles) turned off, or on
    /// again once off.
    pub fn changes(&self) -> Vec<Change> {
        let mut changes = match self.health() {
            Health::Disabled => vec![Change::Enable],
            Health::Failed => vec![Change::Reconnect, Change::Disable],
            Health::NeedsSignIn => vec![Change::SignIn, Change::Disable],
            _ => vec![Change::Disable],
        };
        if !self.toggles {
            changes.retain(|change| !matches!(change, Change::Enable | Change::Disable));
        }
        changes
    }

    /// The heading it is listed under.
    pub fn group(&self) -> String {
        if self.source == "plugin" {
            return "Plugins".to_string();
        }
        match self.scope.as_str() {
            "user" => "User".to_string(),
            "project" => "Project".to_string(),
            "local" => "Local".to_string(),
            "claudeai" => "claude.ai".to_string(),
            "codex" => "Configured".to_string(),
            other => capitalized(other),
        }
    }

    /// Its name as it is listed: under claude.ai, without saying so
    /// again.
    pub fn shown_name(&self) -> &str {
        if self.scope == "claudeai" {
            self.name
                .strip_prefix("claude.ai ")
                .filter(|name| !name.is_empty())
                .unwrap_or(&self.name)
        } else {
            &self.name
        }
    }
}

/// Where a heading is listed: the user's own first, as Claude Code's
/// `/mcp` has them, and those not known last.
fn rank(heading: &str) -> usize {
    match heading {
        "User" | "Configured" => 0,
        "Project" => 1,
        "Local" => 2,
        "claude.ai" => 3,
        "Plugins" => 4,
        _ => 5,
    }
}

fn capitalized(text: &str) -> String {
    let mut letters = text.chars();
    match letters.next() {
        Some(first) => first.to_uppercase().chain(letters).collect(),
        None => String::new(),
    }
}

/// A heading and the servers under it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group<'a> {
    pub heading: String,
    pub servers: Vec<&'a Server>,
}

/// The servers whose names have `filter` in them, whatever the capitals,
/// under their headings: the headings in their order, the servers in
/// that of their names, capitals aside. A heading with none left is not
/// there.
pub fn groups<'a>(servers: &'a [Server], filter: &str) -> Vec<Group<'a>> {
    let filter = filter.trim().to_lowercase();
    let mut kept: Vec<(String, &Server)> = servers
        .iter()
        .filter(|server| server.shown_name().to_lowercase().contains(&filter))
        .map(|server| (server.group(), server))
        .collect();
    kept.sort_by_cached_key(|(heading, server)| {
        (
            rank(heading),
            heading.clone(),
            server.shown_name().to_lowercase(),
        )
    });
    let mut groups: Vec<Group> = Vec::new();
    for (heading, server) in kept {
        match groups.last_mut() {
            Some(group) if group.heading == heading => group.servers.push(server),
            _ => groups.push(Group {
                heading,
                servers: vec![server],
            }),
        }
    }
    groups
}

/// Whether any of them is still being reached, so that it is worth
/// asking again.
pub fn any_pending(servers: &[Server]) -> bool {
    servers
        .iter()
        .any(|server| server.health() == Health::Pending)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server(name: &str, scope: &str, status: &str) -> Server {
        Server {
            name: name.to_string(),
            scope: scope.to_string(),
            source: if scope == "dynamic" { "plugin" } else { scope }.to_string(),
            status: status.to_string(),
            tools: 0,
            toggles: true,
        }
    }

    #[test]
    fn servers_are_listed_by_where_they_are_set_up_then_by_name() {
        let servers = [
            server("claude.ai Mail", "claudeai", "needs-auth"),
            server("zebra", "user", "connected"),
            server("plugin:x:x", "dynamic", "needs-auth"),
            server("Apple", "user", "failed"),
            server("odd", "elsewhere", "connected"),
            server("tracker", "project", "pending"),
        ];
        let listed: Vec<(String, Vec<&str>)> = groups(&servers, "")
            .into_iter()
            .map(|group| {
                (
                    group.heading,
                    group.servers.iter().map(|it| it.shown_name()).collect(),
                )
            })
            .collect();
        assert_eq!(
            listed,
            [
                ("User".to_string(), vec!["Apple", "zebra"]),
                ("Project".to_string(), vec!["tracker"]),
                ("claude.ai".to_string(), vec!["Mail"]),
                ("Plugins".to_string(), vec!["plugin:x:x"]),
                ("Elsewhere".to_string(), vec!["odd"]),
            ]
        );
    }

    #[test]
    fn a_filter_keeps_the_names_with_it_in_them_whatever_the_capitals() {
        let servers = [
            server("GitHub", "user", "connected"),
            server("claude.ai Gmail", "claudeai", "needs-auth"),
            server("jira", "user", "connected"),
        ];
        let names = |filter: &str| -> Vec<String> {
            groups(&servers, filter)
                .iter()
                .flat_map(|group| group.servers.iter().map(|it| it.shown_name().to_string()))
                .collect()
        };
        assert_eq!(names(" g "), ["GitHub", "Gmail"]);
        assert_eq!(names("JIR"), ["jira"]);
        // What every claude.ai name starts with is not part of the name.
        assert!(names("claude").is_empty());
        assert!(groups(&servers, "nothing").is_empty());
    }

    #[test]
    fn each_status_is_said_in_words() {
        let said = |status: &str| server("a", "user", status).status_label();
        assert_eq!(said("connected"), "Connected");
        assert_eq!(said("needs-auth"), "Needs sign-in");
        assert_eq!(said("pending"), "Connecting…");
        assert_eq!(said("failed"), "Failed");
        assert_eq!(said("disabled"), "Disconnected");
        assert_eq!(said(""), "");
        assert_eq!(server("a", "user", "disabled").health(), Health::Disabled);
        assert!(any_pending(&[server("a", "user", "pending")]));
        assert!(!any_pending(&[server("a", "user", "connected")]));
    }

    #[test]
    fn what_can_be_done_follows_how_it_is_doing() {
        let changes = |status: &str| server("a", "user", status).changes();
        assert_eq!(changes("connected"), [Change::Disable]);
        assert_eq!(changes("needs-auth"), [Change::SignIn, Change::Disable]);
        assert_eq!(changes("pending"), [Change::Disable]);
        assert_eq!(changes("failed"), [Change::Reconnect, Change::Disable]);
        assert_eq!(changes("disabled"), [Change::Enable]);
        // One that can't be turned off and on is only reached again or
        // signed in to.
        let fixed = |status: &str| {
            let mut server = server("a", "codex", status);
            server.toggles = false;
            server.changes()
        };
        assert!(fixed("connected").is_empty());
        assert_eq!(fixed("needs-auth"), [Change::SignIn]);
        assert_eq!(fixed("failed"), [Change::Reconnect]);
        assert!(fixed("disabled").is_empty());
        assert_eq!(server("a", "codex", "connected").group(), "Configured");
    }

    #[test]
    fn a_name_that_is_only_the_prefix_stays_whole() {
        assert_eq!(
            server("claude.ai ", "claudeai", "connected").shown_name(),
            "claude.ai "
        );
        assert_eq!(
            server("claude.ai X", "user", "connected").shown_name(),
            "claude.ai X"
        );
    }
}
