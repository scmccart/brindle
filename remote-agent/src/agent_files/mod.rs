//! What the server reads beside an agent, from the agent's own files
//! (OpenSpec changes `agents-usage-codex`, `agents-usage-copilot` and
//! `agents-usage-ledger`): which agents write files it reads ([`Source`]),
//! each source's decoders (`codex`, `copilot`, `claude`), and the forward
//! read Copilot's and Claude's logs share (`forward`). Pure: the
//! core's shell (`server/core/agent_files.rs`) lists the folders and reads
//! the bytes, and the reducer (`acp/reduce/files.rs`) keeps what was read
//! in the conversation's `files`, under [`Source::key`].
//!
//! A Band 2 helper module beside `acp` (`ports R15`): `acp` and `server`
//! name it, and it names neither; the reducer passes it the agent's name.

pub mod claude;
pub mod codex;
pub mod copilot;
pub mod forward;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// An agent whose own files the server reads: closed, so a new source is
/// handled at every `match` (`types R1`, `railway R3`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Source {
    /// OpenAI's Codex through `codex-acp`: its rollouts' `rate_limits`.
    Codex,
    /// GitHub's Copilot CLI: the sums of its event log's usage records
    /// (`agents-usage-copilot`).
    Copilot,
    /// Anthropic's Claude Code through `claude-agent-acp`: the sums of its
    /// transcript's responses (`agents-usage-ledger`, decision 7).
    Claude,
}

impl Source {
    /// Every source, for the core to resolve each one's home at a spawn,
    /// before `initialize` says which agent it is.
    pub const ALL: [Source; 3] = [Source::Codex, Source::Copilot, Source::Claude];

    /// The source of an agent named `name` in its `initialize` answer
    /// (`agentInfo.name`), or `None` for an agent whose files aren't read.
    /// Codex is the name whose last `/`-separated part is `codex-acp`:
    /// `@agentclientprotocol/codex-acp` and the older unscoped `codex-acp`.
    /// Copilot is exactly `Copilot` (every capture, 1.0.115 to 1.0.124), so
    /// a third-party agent calling itself `copilot` reads nothing. Claude
    /// is the name whose last part is `claude-agent-acp` or
    /// `claude-code-acp` (`@agentclientprotocol/claude-agent-acp`, and
    /// `@zed-industries/claude-code-acp` before it).
    pub fn of(name: &str) -> Option<Source> {
        if name == "Copilot" {
            return Some(Source::Copilot);
        }
        match name.rsplit('/').next().unwrap_or(name) {
            "codex-acp" => Some(Source::Codex),
            "claude-agent-acp" | "claude-code-acp" => Some(Source::Claude),
            _ => None,
        }
    }

    /// The source's key in the conversation's `files` and in the
    /// checkpoint's `files_home`.
    pub fn key(self) -> &'static str {
        match self {
            Source::Codex => "codex",
            Source::Copilot => "copilot",
            Source::Claude => "claude",
        }
    }

    /// The source named `key`, or `None` for one this build doesn't know
    /// (a checkpoint from a newer core).
    pub fn from_key(key: &str) -> Option<Source> {
        Source::ALL.into_iter().find(|source| source.key() == key)
    }

    /// Where the source keeps the files read, for an agent with
    /// environment `env` and home `agent_home`: Codex's sessions folder,
    /// Copilot's home, Claude's home.
    pub fn home(self, env: &BTreeMap<String, String>, agent_home: Option<&Path>) -> Option<PathBuf> {
        match self {
            Source::Codex => codex::codex_sessions_dir(env, agent_home),
            Source::Copilot => copilot::copilot_home(env, agent_home),
            Source::Claude => claude::claude_home(env, agent_home),
        }
    }
}

/// Whether an ACP session id from the agent is a single file name, so a
/// path made from it stays in the agent's folder (`types R6`): not empty,
/// `.` or `..`, and holding no `/`, `\`, `:` or NUL.
pub fn one_file_name(id: &str) -> bool {
    !(id.is_empty() || id == "." || id == ".." || id.contains(['/', '\\', ':', '\0']))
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

    /// `agents-usage-copilot`, decision 2: Copilot by its exact name, as
    /// its `initialize` answer gives it.
    #[test]
    fn copilot_is_its_exact_name() {
        const P: &str = include_str!("../../tests/fixtures/acp/copilot-1.0.117-usage-cost.log");
        let answer = P
            .lines()
            .find_map(|line| line.strip_prefix("a>c\t").filter(|json| json.contains("\"agentInfo\"")))
            .expect("the initialize answer");
        let answer: brindle_remote_protocol::serde_json::Value =
            brindle_remote_protocol::serde_json::from_str(answer).expect("JSON");
        let name = answer["result"]["agentInfo"]["name"].as_str().expect("a name");
        assert_eq!(Source::of(name), Some(Source::Copilot));
        for other in ["copilot", "GitHub Copilot", "Copilot ", "@github/Copilot", "Fake Agent"] {
            assert_eq!(Source::of(other), None, "{other}");
        }
        assert_eq!(Source::of("@agentclientprotocol/codex-acp"), Some(Source::Codex));
    }

    /// `agents-usage-ledger`, decision 7: Claude by its adapter's name,
    /// scoped or not, as the fixtures' `initialize` answers give it.
    #[test]
    fn claudes_adapter_is_claude_scoped_or_not_and_nothing_else_is() {
        const U3: &str = include_str!("../../tests/fixtures/acp/claude-agent-acp-0.117.1-usage-cost.log");
        let answer = U3
            .lines()
            .find_map(|line| line.strip_prefix("a>c\t").filter(|json| json.contains("\"agentInfo\"")))
            .expect("the initialize answer");
        let answer: brindle_remote_protocol::serde_json::Value =
            brindle_remote_protocol::serde_json::from_str(answer).expect("JSON");
        let name = answer["result"]["agentInfo"]["name"].as_str().expect("a name");
        assert_eq!(Source::of(name), Some(Source::Claude));
        assert_eq!(Source::of("@zed-industries/claude-code-acp"), Some(Source::Claude));
        assert_eq!(Source::of("claude-agent-acp"), Some(Source::Claude));
        for other in ["claude", "Claude", "claude-agent-acp-beta", "@x/claude-agent", "claude-agent-acp/", "Claude Agent"] {
            assert_eq!(Source::of(other), None, "{other}");
        }
    }

    #[test]
    fn a_session_id_is_one_file_name_or_refused() {
        assert!(one_file_name("8c66e1bb-6d76-4da2-8b46-bbce7ef74e35"));
        assert!(one_file_name("..."));
        for refused in ["", ".", "..", "a/b", r"a\b", "c:x", "a\0b", "../other"] {
            assert!(!one_file_name(refused), "{refused:?}");
        }
    }

    #[test]
    fn each_source_has_a_key_that_names_it_back() {
        for source in Source::ALL {
            assert_eq!(Source::from_key(source.key()), Some(source));
        }
        assert_eq!(Source::Codex.key(), "codex");
        assert_eq!(Source::Copilot.key(), "copilot");
        assert_eq!(Source::Claude.key(), "claude");
        assert_eq!(Source::from_key("gemini"), None);
    }

    #[test]
    fn each_source_has_its_home() {
        let env = BTreeMap::new();
        assert_eq!(Source::Codex.home(&env, None), None);
        assert_eq!(Source::Copilot.home(&env, None), None);
        let home = std::env::temp_dir();
        assert_eq!(Source::Copilot.home(&env, Some(&home)), Some(home.join(".copilot")));
        assert_eq!(Source::Codex.home(&env, Some(&home)), Some(home.join(".codex").join("sessions")));
        assert_eq!(Source::Claude.home(&env, None), None);
        assert_eq!(Source::Claude.home(&env, Some(&home)), Some(home.join(".claude")));
    }
}
