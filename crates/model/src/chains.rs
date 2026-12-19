//! Chains of models, which the user makes: a name, a few words on what
//! it is for, and models of Ollama's in order, the first to be handed a
//! task and the ones after it to take it when the one before can't.
//! Claude Code hands them tasks through Norma's own MCP server
//! (`agent::delegate`), and the description is what tells it when to.
//! Knows nothing about the UI.
//!
//! Kept in the app's own folder beside the settings, as JSON:
//!
//! ```json
//! {
//!   "chains": [
//!     {
//!       "id": "64a1f0c2b3d4e-0",
//!       "name": "Local first",
//!       "description": "short summaries of what it is given",
//!       "models": [
//!         { "provider": "ollama", "id": "qwen3.6:latest", "name": "qwen3.6" },
//!         { "provider": "ollama", "id": "llama3.2:3b", "name": "llama3.2:3b" }
//!       ]
//!     }
//!   ]
//! }
//! ```
//!
//! A file that is missing, or that can't be understood, is an empty list;
//! a chain in it that can't be understood is passed over, and the rest
//! are kept.

use std::{
    fs, io,
    path::PathBuf,
    sync::{Mutex, PoisonError},
};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    agent::{Model, Provider},
    chats, file_ops, settings,
};

/// One model of a chain: whose it is and what its provider is asked for
/// it by, which is what names it, and what it was called when it was
/// chosen, to show while its provider is not there to say.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    pub provider: Provider,
    pub id: String,
    pub name: String,
}

impl Link {
    pub fn of(model: &Model) -> Self {
        Self {
            provider: model.provider,
            id: model.id.clone(),
            name: model.name.clone(),
        }
    }

    /// Whether it is `model`.
    pub fn is(&self, model: &Model) -> bool {
        self.provider == model.provider && self.id == model.id
    }
}

/// A chain: the first of its models is handed a task, and each one after
/// it takes it when the one before could not.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Chain {
    /// Names it for as long as it is kept ([`new_id`]): its name may be
    /// changed.
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// In the order they are tried. Never empty in a chain that is kept.
    pub models: Vec<Link>,
}

impl Chain {
    /// Its models as they are shown, in order: `qwen3.6 → llama3.2:3b`.
    pub fn shown_models(&self) -> String {
        self.models
            .iter()
            .map(|link| link.name.as_str())
            .collect::<Vec<_>>()
            .join(" → ")
    }
}

/// A name for a new chain, unlike any other.
pub fn new_id() -> String {
    chats::new_id()
}

/// The longest name and description that are kept, in characters.
pub const LONGEST_NAME: usize = 40;
pub const LONGEST_DESCRIPTION: usize = 200;

/// The chains the user made, in the order they were.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Chains {
    chains: Vec<Chain>,
}

impl Chains {
    pub fn all(&self) -> &[Chain] {
        &self.chains
    }

    pub fn is_empty(&self) -> bool {
        self.chains.is_empty()
    }

    pub fn get(&self, id: &str) -> Option<&Chain> {
        self.chains.iter().find(|chain| chain.id == id)
    }

    /// The chain called `name`, capitals and the blanks around it aside:
    /// as Claude Code names it when it hands it a task.
    pub fn named(&self, name: &str) -> Option<&Chain> {
        let name = name.trim();
        self.chains
            .iter()
            .find(|chain| chain.name.eq_ignore_ascii_case(name))
    }

    /// Why `chain` can't be kept as it is, if it can't: it has no name,
    /// its name is another's (capitals aside), it has no model, or the
    /// same model twice.
    pub fn why_not(&self, chain: &Chain) -> Option<&'static str> {
        let name = chain.name.trim();
        if name.is_empty() {
            return Some("Give it a name.");
        }
        let taken = self
            .chains
            .iter()
            .any(|other| other.id != chain.id && other.name.trim().eq_ignore_ascii_case(name));
        if taken {
            return Some("Another chain has that name.");
        }
        if chain.models.is_empty() {
            return Some("Choose its model.");
        }
        if chain
            .models
            .iter()
            .any(|link| link.provider != Provider::Ollama)
        {
            return Some("Only a model of Ollama's can be handed a task.");
        }
        let twice = chain.models.iter().enumerate().any(|(at, link)| {
            chain.models[..at]
                .iter()
                .any(|before| before.provider == link.provider && before.id == link.id)
        });
        if twice {
            return Some("The fallback is the same model.");
        }
        None
    }

    /// Keeps `chain`, in place of the one with its id if there is one,
    /// after the others if not; its name and description without the
    /// blanks around them, cut to what is kept. Whether it was kept: one
    /// that can't be ([`Chains::why_not`]) is not.
    pub fn put(&mut self, mut chain: Chain) -> bool {
        if self.why_not(&chain).is_some() {
            return false;
        }
        chain.name = chain.name.trim().chars().take(LONGEST_NAME).collect();
        chain.description = chain
            .description
            .trim()
            .chars()
            .take(LONGEST_DESCRIPTION)
            .collect();
        match self.chains.iter_mut().find(|other| other.id == chain.id) {
            Some(kept) => *kept = chain,
            None => self.chains.push(chain),
        }
        true
    }

    /// Takes the chain `id` out. Whether it was there.
    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.chains.len();
        self.chains.retain(|chain| chain.id != id);
        self.chains.len() != before
    }

    fn to_json(&self) -> Value {
        serde_json::json!({ "chains": self.chains })
    }

    fn from_json(value: &Value) -> Chains {
        let mut chains = Chains::default();
        let kept = value.get("chains").and_then(Value::as_array);
        for chain in kept.into_iter().flatten() {
            // One that can't be read, or kept (no id, a name taken, no
            // model), is passed over.
            if let Ok(chain) = serde_json::from_value::<Chain>(chain.clone())
                && !chain.id.is_empty()
                && chains.get(&chain.id).is_none()
            {
                chains.put(chain);
            }
        }
        chains
    }
}

/// Where the chains are kept on this system, if it says where such
/// things go: `chains.json` beside the settings file.
pub fn default_file() -> Option<PathBuf> {
    Some(settings::default_file()?.parent()?.join("chains.json"))
}

/// The file the chains are kept in, and how new what was written there
/// last is.
///
/// Reading and writing block, so they are for a background thread; any
/// number may run at once, in any order.
#[derive(Debug)]
pub struct Store {
    file: PathBuf,
    /// The turn of the newest list written, so that an older one that
    /// arrives late does not replace it.
    written: Mutex<u64>,
}

impl Store {
    pub fn new(file: PathBuf) -> Self {
        Self {
            file,
            written: Mutex::new(0),
        }
    }

    /// The chains that are kept; none if there are none to be had.
    pub fn load(&self) -> Chains {
        let json = {
            // Not while the file is being written.
            let _written = self.written.lock().unwrap_or_else(PoisonError::into_inner);
            fs::read_to_string(&self.file)
        };
        json.ok()
            .and_then(|json| serde_json::from_str::<Value>(&json).ok())
            .map(|value| Chains::from_json(&value))
            .unwrap_or_default()
    }

    /// Keeps `chains`. `turn` says how new they are: a list with a lower
    /// turn than the last one written is dropped.
    pub fn save(&self, turn: u64, chains: &Chains) -> io::Result<()> {
        // Held while writing, so that two writes are one after the other.
        let mut written = self.written.lock().unwrap_or_else(PoisonError::into_inner);
        if *written > turn {
            return Ok(());
        }
        if let Some(folder) = self.file.parent() {
            fs::create_dir_all(folder)?;
        }
        let mut json = serde_json::to_string_pretty(&chains.to_json())?;
        json.push('\n');
        file_ops::write_file(&self.file, json.as_bytes())?;
        *written = turn;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(id: &str) -> Link {
        Link {
            provider: Provider::Ollama,
            id: id.to_string(),
            name: id.strip_suffix(":latest").unwrap_or(id).to_string(),
        }
    }

    fn chain(id: &str, name: &str, models: &[Link]) -> Chain {
        Chain {
            id: id.to_string(),
            name: name.to_string(),
            description: String::new(),
            models: models.to_vec(),
        }
    }

    fn local_first(id: &str, name: &str) -> Chain {
        chain(id, name, &[link("qwen:latest"), link("llama3.2:3b")])
    }

    fn temp_file(name: &str) -> PathBuf {
        let folder =
            std::env::temp_dir().join(format!("norma-chains-{name}-{}", std::process::id()));
        fs::remove_dir_all(&folder).ok();
        folder.join("nested/chains.json")
    }

    #[test]
    fn a_chain_is_kept_by_its_id_and_in_the_order_made() {
        let mut chains = Chains::default();
        assert!(chains.put(local_first("a", "  Local first ")));
        assert!(chains.put(chain("b", "Fast", &[link("gemma:2b")])));
        let names: Vec<_> = chains
            .all()
            .iter()
            .map(|chain| chain.name.as_str())
            .collect();
        assert_eq!(names, ["Local first", "Fast"]);
        assert_eq!(chains.all()[0].shown_models(), "qwen → llama3.2:3b");

        // Kept again under its id, it is changed where it is.
        let mut changed = local_first("a", "Local, then llama");
        changed.description = "  for small things ".to_string();
        assert!(chains.put(changed));
        assert_eq!(chains.all().len(), 2);
        assert_eq!(chains.all()[0].name, "Local, then llama");
        assert_eq!(chains.all()[0].description, "for small things");

        // Found by its name as Claude Code says it, capitals aside.
        assert_eq!(chains.named(" local, THEN llama ").unwrap().id, "a");
        assert!(chains.named("Local").is_none());

        assert!(chains.remove("a"));
        assert!(!chains.remove("a"));
        assert_eq!(chains.all().len(), 1);
        assert!(chains.get("b").is_some());
    }

    #[test]
    fn a_chain_needs_a_name_of_its_own_and_models_of_ollama() {
        let mut chains = Chains::default();
        assert!(chains.put(local_first("a", "Local first")));
        let said = |chains: &Chains, chain: Chain| chains.why_not(&chain);
        assert_eq!(
            said(&chains, local_first("b", "  ")),
            Some("Give it a name.")
        );
        assert_eq!(
            said(&chains, local_first("b", "LOCAL FIRST")),
            Some("Another chain has that name.")
        );
        // Its own name is not another's.
        assert_eq!(said(&chains, local_first("a", "local first")), None);
        assert_eq!(
            said(&chains, chain("b", "Empty", &[])),
            Some("Choose its model.")
        );
        let twice = [link("qwen:latest"), link("qwen:latest")];
        assert_eq!(
            said(&chains, chain("b", "Twice", &twice)),
            Some("The fallback is the same model.")
        );
        // Claude Code is the one handing the task, not one handed it.
        let claude = Link {
            provider: Provider::Claude,
            id: "haiku".to_string(),
            name: "Haiku 5.5".to_string(),
        };
        assert_eq!(
            said(
                &chains,
                chain("b", "Claude", &[link("qwen:latest"), claude])
            ),
            Some("Only a model of Ollama's can be handed a task.")
        );
        // What can't be kept is not.
        assert!(!chains.put(chain("b", "Empty", &[])));
        assert_eq!(chains.all().len(), 1);
    }

    #[test]
    fn a_name_and_a_description_are_cut_between_characters() {
        let mut chains = Chains::default();
        let mut long = local_first("a", &"é".repeat(LONGEST_NAME + 5));
        long.description = "ж".repeat(LONGEST_DESCRIPTION + 5);
        assert!(chains.put(long));
        assert_eq!(chains.all()[0].name.chars().count(), LONGEST_NAME);
        assert_eq!(
            chains.all()[0].description.chars().count(),
            LONGEST_DESCRIPTION
        );
    }

    #[test]
    fn a_link_is_the_model_of_its_provider_and_id() {
        let qwen = Model {
            provider: Provider::Ollama,
            id: "qwen:latest".to_string(),
            name: "qwen".to_string(),
            note: "4B".to_string(),
            resolved: String::new(),
            more: false,
            efforts: Vec::new(),
        };
        let kept = Link::of(&qwen);
        assert_eq!(kept, link("qwen:latest"));
        assert!(kept.is(&qwen));
        // The same id of another provider is another model.
        let other = Model {
            provider: Provider::Claude,
            ..qwen.clone()
        };
        assert!(!kept.is(&other));
    }

    #[test]
    fn chains_are_written_and_read_back() {
        let file = temp_file("round");
        let store = Store::new(file.clone());
        assert!(store.load().is_empty());
        let mut chains = Chains::default();
        let mut first = local_first("a", "Local first");
        first.description = "short summaries".to_string();
        chains.put(first);
        chains.put(chain("b", "Fast", &[link("gemma:2b")]));
        store.save(1, &chains).unwrap();
        assert_eq!(store.load(), chains);
        let written = fs::read_to_string(&file).unwrap();
        assert!(written.contains("\"provider\": \"ollama\""), "{written}");

        // An older list that arrives late does not replace a newer one.
        store.save(3, &Chains::default()).unwrap();
        store.save(2, &chains).unwrap();
        assert!(store.load().is_empty());
        fs::remove_dir_all(file.parent().unwrap().parent().unwrap()).ok();
    }

    #[test]
    fn what_can_not_be_understood_is_passed_over() {
        let file = temp_file("broken");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        let store = Store::new(file.clone());
        fs::write(&file, "not json").unwrap();
        assert!(store.load().is_empty());
        fs::write(&file, "[1, 2]").unwrap();
        assert!(store.load().is_empty());
        fs::write(
            &file,
            r#"{"chains": [
                {"id": "a", "name": "Good", "models": [{"provider": "ollama", "id": "qwen", "name": "qwen"}]},
                {"id": "b", "name": "No models", "models": []},
                {"id": "", "name": "No id", "models": [{"provider": "ollama", "id": "qwen", "name": "qwen"}]},
                {"id": "c", "name": "good", "models": [{"provider": "ollama", "id": "qwen", "name": "qwen"}]},
                {"id": "a", "name": "Same id", "models": [{"provider": "ollama", "id": "qwen", "name": "qwen"}]},
                {"id": "d", "name": "Whose", "models": [{"provider": "nobody", "id": "x", "name": "X"}]},
                {"id": "f", "name": "Claude's", "models": [{"provider": "claude", "id": "opus", "name": "Opus"}]},
                "nothing",
                {"id": "e", "name": "Other", "description": "kept", "models": [{"provider": "ollama", "id": "qwen:latest", "name": "qwen"}]}
            ]}"#,
        )
        .unwrap();
        let chains = store.load();
        let names: Vec<_> = chains
            .all()
            .iter()
            .map(|chain| chain.name.as_str())
            .collect();
        assert_eq!(names, ["Good", "Other"]);
        assert_eq!(chains.all()[1].description, "kept");
        fs::remove_dir_all(file.parent().unwrap().parent().unwrap()).ok();
    }
}
