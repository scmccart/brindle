//! What the server reads beside an agent, from the agent's own files
//! (OpenSpec change `agents-usage-codex`): which agents write files it
//! reads ([`Source`]), and each source's decoders (`codex`). Pure: the
//! core's shell (`server/core/agent_files.rs`) lists the folders and reads
//! the bytes, and the reducer (`acp/reduce/files.rs`) keeps what was read
//! in the conversation's `files`, under [`Source::key`].
//!
//! A Band 2 helper module beside `acp` (`ports R15`): `acp` and `server`
//! name it, and it names neither; the reducer passes it the agent's name.

pub mod codex;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use brindle_remote_protocol::serde_json::{Map, Value};

/// An agent whose own files the server reads: closed, so a new source is
/// handled at every `match` (`types R1`, `railway R3`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Source {
    /// OpenAI's Codex through `codex-acp`: its rollouts' `rate_limits`.
    Codex,
}

impl Source {
    /// Every source, for the core to resolve each one's home at a spawn,
    /// before `initialize` says which agent it is.
    pub const ALL: [Source; 1] = [Source::Codex];

    /// The source of an agent named `name` in its `initialize` answer
    /// (`agentInfo.name`), or `None` for an agent whose files aren't read.
    /// Codex is the name whose last `/`-separated part is `codex-acp`:
    /// `@agentclientprotocol/codex-acp` and the older unscoped `codex-acp`.
    pub fn of(name: &str) -> Option<Source> {
        let last = name.rsplit('/').next().unwrap_or(name);
        (last == "codex-acp").then_some(Source::Codex)
    }

    /// The source's key in the conversation's `files` and in the
    /// checkpoint's `files_home`.
    pub fn key(self) -> &'static str {
        match self {
            Source::Codex => "codex",
        }
    }

    /// The source named `key`, or `None` for one this build doesn't know
    /// (a checkpoint from a newer core).
    pub fn from_key(key: &str) -> Option<Source> {
        Source::ALL.into_iter().find(|source| source.key() == key)
    }

    /// Where the source keeps the files read, for an agent with
    /// environment `env` and home `agent_home`: Codex's sessions folder.
    pub fn home(self, env: &BTreeMap<String, String>, agent_home: Option<&Path>) -> Option<PathBuf> {
        match self {
            Source::Codex => codex::codex_sessions_dir(env, agent_home),
        }
    }

    /// What a found record keeps in the conversation's `files`, under
    /// [`Source::key`]: Codex's `{"rate_limits": …, "timestamp": …}`.
    pub fn entry(self, rate_limits: Map<String, Value>, timestamp: Option<String>) -> Map<String, Value> {
        match self {
            Source::Codex => {
                let mut entry = Map::new();
                entry.insert("rate_limits".into(), Value::Object(rate_limits));
                if let Some(timestamp) = timestamp {
                    entry.insert("timestamp".into(), Value::String(timestamp));
                }
                entry
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_acp_is_codex_scoped_or_not_and_nothing_else_is() {
        assert_eq!(Source::of("@agentclientprotocol/codex-acp"), Some(Source::Codex));
        assert_eq!(Source::of("codex-acp"), Some(Source::Codex));
        assert_eq!(Source::of("@zed-industries/codex-acp"), Some(Source::Codex));
        for other in ["Fake Agent", "codex-acp-beta", "@x/codex-acp-beta", "codex", "", "/", "codex-acp/"] {
            assert_eq!(Source::of(other), None, "{other}");
        }
    }

    #[test]
    fn each_source_has_a_key_that_names_it_back() {
        for source in Source::ALL {
            assert_eq!(Source::from_key(source.key()), Some(source));
        }
        assert_eq!(Source::Codex.key(), "codex");
        assert_eq!(Source::from_key("copilot"), None);
    }

    #[test]
    fn codexs_entry_holds_the_limits_and_their_time() {
        let mut limits = Map::new();
        limits.insert("plan_type".into(), Value::from("free"));
        let entry = Source::Codex.entry(limits.clone(), Some("t".into()));
        assert_eq!(entry["rate_limits"]["plan_type"], "free");
        assert_eq!(entry["timestamp"], "t");
        assert!(Source::Codex.entry(limits, None).get("timestamp").is_none());
        assert_eq!(Source::Codex.home(&BTreeMap::new(), None), None);
    }
}
