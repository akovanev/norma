//! Whether each provider is set up on this machine: Claude Code and Codex
//! by their programs being where Norma looks for them (`claude::find`,
//! `codex::find`), never by starting them (Claude Code runs the folder's
//! hooks); Ollama by its server answering for its models. Knows nothing
//! about the UI.

use super::{Model, Provider, claude, codex, ollama};

/// Whether a provider is set up, as far as is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Presence {
    /// Not looked for yet. Taken as there: nothing is hidden for it.
    #[default]
    Unknown,
    There,
    /// Looked for and not found.
    Missing,
}

/// How each provider that may be asked is, as far as is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Presences {
    pub claude: Presence,
    pub ollama: Presence,
    pub codex: Presence,
}

impl Presences {
    /// How `provider` is. The orchestrator is Norma's own, and is there
    /// while any provider is.
    pub fn of(&self, provider: Provider) -> Presence {
        match provider {
            Provider::Claude => self.claude,
            Provider::Ollama => self.ollama,
            Provider::Codex => self.codex,
            Provider::Orchestrator => {
                if self.none() {
                    Presence::Missing
                } else {
                    Presence::Unknown
                }
            }
        }
    }

    pub fn set(&mut self, provider: Provider, presence: Presence) {
        match provider {
            Provider::Claude => self.claude = presence,
            Provider::Ollama => self.ollama = presence,
            Provider::Codex => self.codex = presence,
            Provider::Orchestrator => {}
        }
    }

    /// Whether `provider` is known not to be set up.
    pub fn missing(&self, provider: Provider) -> bool {
        self.of(provider) == Presence::Missing
    }

    /// Whether every provider is known not to be set up.
    pub fn none(&self) -> bool {
        [self.claude, self.ollama, self.codex]
            .iter()
            .all(|presence| *presence == Presence::Missing)
    }
}

/// Whether the program of `provider` is installed where Norma looks for
/// it. Starts nothing; looks at the disk, so blocking. Ollama has no
/// program of Norma's to look for: see [`ollama`].
pub fn installed(provider: Provider) -> Presence {
    let found = match provider {
        Provider::Claude => claude::find().is_some(),
        Provider::Codex => codex::find().is_some(),
        Provider::Ollama | Provider::Orchestrator => return Presence::Unknown,
    };
    if found {
        Presence::There
    } else {
        Presence::Missing
    }
}

/// Whether Ollama answers at `host` (or where the user's settings say),
/// and the models it has when it does. Blocking: at most the time to
/// connect (3 s) when nothing listens.
pub fn ollama(host: Option<&str>) -> (Presence, Result<Vec<Model>, String>) {
    let models = ollama::models(host);
    let presence = if models.is_ok() {
        Presence::There
    } else {
        Presence::Missing
    };
    (presence, models)
}

/// What is looked at as the app starts, on a background thread.
#[derive(Debug, Clone)]
pub struct Looked {
    pub presences: Presences,
    /// Ollama's models, as they were asked to tell whether it is there.
    pub ollama: Result<Vec<Model>, String>,
}

/// Looks for every provider. Blocking.
pub fn look(ollama_host: Option<&str>) -> Looked {
    let (ollama_there, ollama) = ollama(ollama_host);
    Looked {
        presences: Presences {
            claude: installed(Provider::Claude),
            ollama: ollama_there,
            codex: installed(Provider::Codex),
        },
        ollama,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn none_only_when_each_is_known_missing() {
        let mut presences = Presences::default();
        assert!(!presences.none());
        assert_eq!(presences.of(Provider::Orchestrator), Presence::Unknown);
        for provider in [Provider::Claude, Provider::Ollama] {
            presences.set(provider, Presence::Missing);
        }
        assert!(!presences.none(), "Codex not looked for yet");
        presences.set(Provider::Codex, Presence::Missing);
        assert!(presences.none());
        assert!(presences.missing(Provider::Orchestrator));
        presences.set(Provider::Ollama, Presence::There);
        assert!(!presences.none());
        assert!(!presences.missing(Provider::Ollama));
    }

    #[test]
    fn ollama_where_nothing_listens_is_missing() {
        // A port nothing listens on: refused at once.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        drop(listener);
        let (presence, models) = ollama(Some(&address));
        assert_eq!(presence, Presence::Missing);
        assert!(models.is_err());
    }
}
