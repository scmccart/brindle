//! Client-side agent session outcomes, protocol gate, and request values.
//!
//! Pure: the server client produces these outcomes and sends these
//! requests; `crate::agent` imports them and folds them into the chat
//! model.

use std::collections::BTreeMap;

use brindle_remote_protocol::client::{AgentConversation, ListedConversation, NoPicture, RulesForm, SpawnStart, StartingOption};

use crate::config::{Config, ProfileBilling};
pub use crate::config::Suggestions;
use crate::server::Host;

/// The client protocol version that carries agent sessions.
pub const AGENT_PROTOCOL: u32 = 4;

/// What a fetch, or another request that never waits for the next link,
/// fails with while the link is down.
pub const LINK_DOWN: &str = "the connection to the terminal server is down";

/// Why a request wasn't sent (OpenSpec change `agents-client-state-fixes`,
/// decision 1): what the model does with it is `ChatModel::not_sent`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotSent {
    /// The session isn't handed to the zone yet: nothing was sent, and the
    /// zone can send once it runs.
    Starting,
    /// The zone let it go, it never started, or the connection no longer
    /// shows it (exited, lost, broken): nothing was sent, and nothing will
    /// be.
    Gone,
    /// The link is down, for a request that never waits for the next link
    /// (a fetch).
    LinkDown,
    /// The link's core doesn't take the request: a file search on a core
    /// whose `WELCOME` didn't offer it (OpenSpec change
    /// `agents-file-mentions`, decision 8). Nothing was sent.
    NotOffered,
}

/// How a request the zone sent failed (decision 5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplyError {
    /// The core refused it, or it never went out: nothing happened.
    Failed(String),
    /// It was written on a link that went down before its answer: the core
    /// may have taken it.
    Unanswered(String),
    /// The core has no small picture of a copy that it keeps, for this
    /// reason (OpenSpec change `agents-small-thumbnails`).
    NoPicture(NoPicture, String),
}

/// The tests' refusals: the core's.
#[cfg(test)]
impl From<&str> for ReplyError {
    fn from(why: &str) -> Self {
        Self::Failed(why.to_string())
    }
}

impl ReplyError {
    /// What it says.
    pub fn text(&self) -> &str {
        match self {
            Self::Failed(why) | Self::Unanswered(why) | Self::NoPicture(_, why) => why,
        }
    }
}

/// Why an agent session never started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartFailure {
    /// No terminal server could be reached or started: the cause.
    NoServer(String),
    /// The endpoint's terminal server speaks client protocols below 4.
    TooOld { endpoint: String },
    /// The server refused the spawn: the command and the server's error
    /// verbatim (on Windows a batch file's hint included).
    Refused { command: String, cause: String },
}

/// For logs and the client's error chain; the zone words it with
/// `failure_text`.
impl std::fmt::Display for StartFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoServer(cause) => write!(f, "no terminal server: {cause}"),
            Self::TooOld { endpoint } => f.write_str(&too_old_text(endpoint)),
            Self::Refused { command, cause } => write!(f, "the agent {command} didn't start: {cause}"),
        }
    }
}

impl std::error::Error for StartFailure {}

/// Whether a connection that agreed on client `protocol` can start an
/// agent session on `endpoint`: only protocol 4 and up carry
/// `SPAWN_AGENT`, so an older server is refused before anything is sent.
pub fn agent_start(protocol: u32, endpoint: &str) -> Result<(), StartFailure> {
    if protocol >= AGENT_PROTOCOL {
        Ok(())
    } else {
        Err(StartFailure::TooOld { endpoint: endpoint.to_string() })
    }
}

/// The words for a server too old for agent sessions.
pub fn too_old_text(endpoint: &str) -> String {
    format!("the terminal server on {endpoint} is too old for agent sessions; it will update once its terminals have ended")
}

/// Where an agent session keeps attached text, and for how long.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Keeping {
    /// `None` is the server's cache directory.
    pub dir: Option<String>,
    /// `None` is the server's 14 days.
    pub keep_days: Option<u32>,
}

impl Keeping {
    /// A zone's on `host`: on a remote, the `attachments_dir` of the remote
    /// of that name as the config has it now (none is the remote user's
    /// cache, as for a name no remote has), never `[agent] attachments_dir`,
    /// which names a local directory; here, `[agent] attachments_dir`. The
    /// keep time is `[agent]`'s for both. The zone's host is its endpoint,
    /// which keeps no directory: the remote's own table names it, and
    /// changing it keeps the zone's identity.
    pub fn of(host: &Host, config: &Config) -> Self {
        let agent = &config.agent;
        let dir = match host {
            Host::Local => agent.attachments_dir.clone(),
            Host::Remote { name, .. } => config.remote(name).and_then(|remote| remote.attachments_dir()).map(str::to_owned),
        };
        Self { dir, keep_days: Some(agent.keep_days()) }
    }
}

/// A `Debug` for a request that carries a program's environment, which
/// holds resolved secret values once they are filled in: it prints the
/// environment's names and never its values (OpenSpec change
/// `env-secrets`, decision 6), as the wire messages' do. Every field is
/// named, so a new one fails to compile until it is added here.
macro_rules! debug_without_env_values {
    ($ty:ident { $($field:ident),* $(,)? }) => {
        impl std::fmt::Debug for $ty {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                let Self { env, $($field),* } = self;
                f.debug_struct(stringify!($ty))
                    $(.field(stringify!($field), $field))*
                    .field("env", &brindle_remote_protocol::environment::EnvNames(env))
                    .finish()
            }
        }
    };
}

debug_without_env_values!(AgentSpawnRequest {
    command,
    args,
    cwd,
    profile,
    conversation,
    start,
    keeping,
    options,
    terminals,
    cwd_required,
    suggestions,
    alone,
    billing,
    tools,
    rules,
    rules_paused,
});
debug_without_env_values!(AgentRestartRequest { command, args, terminals, suggestions, alone, billing, tools });

/// An agent session's start, as `SPAWN_AGENT` sends it.
#[derive(Clone, PartialEq, Eq)]
pub struct AgentSpawnRequest {
    /// The profile's command (an agent profile always has one: the config
    /// is refused without it).
    pub command: String,
    pub args: Vec<String>,
    /// Where the agent starts: `None` leaves it to the server (the home
    /// directory there).
    pub cwd: Option<String>,
    /// The agent's complete environment; the server adds nothing.
    pub env: BTreeMap<String, String>,
    /// The profile's name, which the session's listing carries.
    pub profile: String,
    /// A conversation for the agent to continue instead of starting one
    /// (`SPAWN_AGENT`'s `conversation`): a continue in a new session.
    pub conversation: Option<AgentConversation>,
    /// `Some(Choose)`: the agent is initialized and then waits for a
    /// conversation to be chosen (`SPAWN_AGENT`'s `start`, OpenSpec change
    /// `agents-session-list` decision 1). Never with `conversation`.
    pub start: Option<SpawnStart>,
    /// Where the session keeps attached text, and for how long after it
    /// ends (`SPAWN_AGENT`'s `attachments_dir` and
    /// `attachments_keep_days`, OpenSpec change `agents-prompt-context`):
    /// [`Keeping::of`].
    pub keeping: Keeping,
    /// The profile's starting option values (`SPAWN_AGENT`'s `options`,
    /// OpenSpec change `agents-option-defaults`), in its table's order:
    /// set by the server on a new conversation, none on a continue.
    pub options: Vec<StartingOption>,
    /// Whether the agent is offered the terminal methods (the profile's
    /// `terminals`, OpenSpec change `agents-client-terminals`).
    pub terminals: bool,
    /// Whether `cwd` must be an absolute directory on the server's host
    /// (`SPAWN_AGENT`'s `cwd_required`, OpenSpec change
    /// `agents-directory-picker`): a directory a person chose is never
    /// swapped for the home directory.
    pub cwd_required: bool,
    /// Whether the agent is asked for a predicted next prompt
    /// (`SPAWN_AGENT`'s `suggestions`, `[agent] prompt_suggestions`;
    /// OpenSpec change `agents-air-extensions`, decision 8).
    pub suggestions: Suggestions,
    /// Whether the agent runs in an agent process of its own rather than
    /// sharing one (`SPAWN_AGENT`'s `alone`: the profile's `share_process`
    /// turned off; OpenSpec change `agents-shared-process`, decision 15).
    pub alone: bool,
    /// How the profile says its agent is paid for (`SPAWN_AGENT`'s
    /// `billing`, the profile's `billing`; OpenSpec change
    /// `agents-billing-plan`, decision 2).
    pub billing: ProfileBilling,
    /// Whether the agent is given Brindle's MCP server (`SPAWN_AGENT`'s
    /// `tools`, the profile's `brindle_tools`; OpenSpec change
    /// `agents-mcp-server`, decision 15).
    pub tools: bool,
    /// The user's permission rules for the session (`SPAWN_AGENT`'s `rules`,
    /// OpenSpec change `agents-permission-rules`, decision 8); never sent to a
    /// core that doesn't take them. `None` only in a test.
    pub rules: Option<RulesForm>,
    /// The rules start paused, as those of the conversation it goes on with
    /// were (`rules_paused`): only a person ends a pause.
    pub rules_paused: bool,
}

/// Codex's own switch for its predicted prompt (codex-acp's AIR doc,
/// "Predicted follow-up prompt"), as a written `[agent] prompt_suggestions`
/// sets it; nothing when the key is absent, so Codex keeps its default.
pub fn codex_suggestions(written: Option<Suggestions>) -> Option<(&'static str, &'static str)> {
    let value = match written? {
        Suggestions::On => "true",
        Suggestions::Off => "false",
    };
    Some(("CODEX_ACP_PROMPT_SUGGESTIONS", value))
}

/// The permission rules that the config has for the agent sessions of one
/// server that no window has (OpenSpec change `agents-permission-rules`,
/// decision 8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerForms {
    /// Each agent profile's, by its name.
    pub profiles: Vec<(String, RulesForm)>,
    /// That of any other name: a profile that isn't there any more allows
    /// nothing.
    pub other: RulesForm,
}

impl ServerForms {
    /// A session's profile is looked up as the config looks one up: the case
    /// doesn't count.
    pub fn of(&self, profile: &str) -> &RulesForm {
        let is_it = |(name, _): &&(String, RulesForm)| name.eq_ignore_ascii_case(profile);
        self.profiles.iter().find(is_it).map_or(&self.other, |(_, form)| form)
    }
}

/// The same for every server there may be, from the config alone: those that
/// it has, and any other that Brindle is still connected to, or connects to
/// from a saved tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigForms {
    /// This machine's.
    pub local: ServerForms,
    /// Each remote's, by its name, which is what it is known by.
    pub remotes: BTreeMap<String, ServerForms>,
    /// That of a server that the config doesn't have, for any profile: nothing
    /// is allowed.
    pub elsewhere: RulesForm,
}

impl ConfigForms {
    /// Those of this machine's server, or of the remote called `remote`.
    pub fn of(&self, remote: Option<&str>) -> ServerForms {
        let Some(name) = remote else { return self.local.clone() };
        self.remotes.get(name).cloned().unwrap_or_else(|| ServerForms {
            profiles: Vec::new(),
            other: RulesForm { host: name.to_owned(), ..self.elsewhere.clone() },
        })
    }
}

impl AgentSpawnRequest {
    /// This start asking for predicted prompts as `[agent]
    /// prompt_suggestions` says, `written` being the key's value as written
    /// (`None`, absent, is on). A written value is also mirrored into
    /// Codex's own switch, which Claude's request option doesn't reach,
    /// unless the profile's environment already sets it (user, 2026-12-08).
    pub fn suggesting(mut self, written: Option<Suggestions>) -> Self {
        if let Some((name, value)) = codex_suggestions(written) {
            self.env.entry(name.into()).or_insert_with(|| value.into());
        }
        Self { suggestions: written.unwrap_or_default(), ..self }
    }

    /// This start in the directory `dir` a person chose: required to be
    /// there, so the server refuses rather than start the agent at home.
    pub fn required(self, dir: String) -> Self {
        Self { cwd: Some(dir), cwd_required: true, ..self }
    }

    /// This start with the permission rules `rules`, `paused` or not.
    pub fn ruled_by(self, rules: RulesForm, paused: bool) -> Self {
        Self { rules: Some(rules), rules_paused: paused, ..self }
    }

    /// This start keeping attached text as `keeping` says.
    pub fn keeping(self, keeping: Keeping) -> Self {
        Self { keeping, ..self }
    }

    /// This start choosing: initialized, it waits for `AGENT_CHOOSE`
    /// instead of starting a conversation. A new one chosen gets the
    /// starting values.
    pub fn choosing(self) -> Self {
        Self { start: Some(SpawnStart::Choose), conversation: None, ..self }
    }

    /// This start choosing, in the directory `dir` a person chose when they
    /// did (OpenSpec change `agents-resume-asks-directory`, decision 4):
    /// then it is required, as [`Self::required`] has it, so the server
    /// refuses a directory that went away and never lists the home
    /// directory's conversations in its place. `None` is [`Self::choosing`]
    /// alone.
    pub fn choosing_in(self, dir: Option<String>) -> Self {
        match dir {
            Some(dir) => self.choosing().required(dir),
            None => self.choosing(),
        }
    }

    /// This start continuing the listed conversation `id` of directory
    /// `cwd` (a choice from a list a running zone's agent gave), in that
    /// directory, as `spawn::continuing` does a zone's own, with no
    /// starting values, bringing the values `kept` it last had in this
    /// Brindle (OpenSpec change `agents-option-restore-fresh`).
    pub fn continuing_listed(self, id: &str, cwd: &str, kept: Vec<brindle_remote_protocol::client::KeptOption>) -> Self {
        Self {
            cwd: Some(cwd.to_string()),
            conversation: Some(AgentConversation { id: id.to_string(), cwd: cwd.to_string(), kept }),
            start: None,
            options: Vec::new(),
            ..self
        }
    }

    /// What `AGENT_RESTART` sends for this start (an `Offer::Restart`): the
    /// command, its arguments and its environment. The session keeps its
    /// directory, the conversation's.
    pub fn restart(self) -> AgentRestartRequest {
        AgentRestartRequest {
            command: self.command,
            args: self.args,
            env: self.env,
            terminals: self.terminals,
            suggestions: self.suggestions,
            alone: self.alone,
            billing: self.billing,
            tools: self.tools,
        }
    }
}

/// An ended agent's restart, as `AGENT_RESTART` sends it: built from the
/// profile as a new zone's start is (`agent_spawn_request`, then
/// [`AgentSpawnRequest::restart`]), so the environment rules are one.
#[derive(Clone, PartialEq, Eq)]
pub struct AgentRestartRequest {
    pub command: String,
    pub args: Vec<String>,
    pub env: BTreeMap<String, String>,
    pub terminals: bool,
    /// `[agent] prompt_suggestions` (OpenSpec change
    /// `agents-air-extensions`, decision 8).
    pub suggestions: Suggestions,
    /// `AGENT_RESTART`'s `alone`: the profile's `share_process` turned off
    /// (OpenSpec change `agents-shared-process`, decision 15).
    pub alone: bool,
    /// `AGENT_RESTART`'s `billing`: the profile's `billing` (OpenSpec
    /// change `agents-billing-plan`, decision 2).
    pub billing: ProfileBilling,
    /// `AGENT_RESTART`'s `tools`: the profile's `brindle_tools` (OpenSpec
    /// change `agents-mcp-server`, decision 15).
    pub tools: bool,
}

/// One page of listed conversations delivered past [`crate::server::SessionSink`],
/// stripped of wire routing fields (`req`, `session`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConversationPage {
    pub conversations: Vec<ListedConversation>,
    pub next: Option<String>,
    /// The agent serves its index (OpenSpec change
    /// `agents-air-session-management`, decision 8).
    pub index: bool,
}

/// The new conversation an `AGENT_FORKED` names, delivered past
/// [`crate::server::SessionSink`] (OpenSpec change
/// `agents-air-session-management`, decision 5), stripped of wire routing
/// fields (`req`, `session`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForkedConversation {
    pub id: String,
    pub cwd: String,
}

/// What a zone reads a kept copy for, the most urgent first: of all the
/// zones on a remote, a read of an earlier one goes before a later one's
/// (OpenSpec change `remotes-pace-transfers`, decision 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ReadPurpose {
    /// The person looks at it: the open image, or an opened attachment.
    Shown,
    /// A file that is downloaded to be shown in its folder.
    Download,
    Thumbnail,
}

/// One piece of a kept attachment delivered past [`crate::server::SessionSink`],
/// stripped of wire routing fields (`req`, `session`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttachmentChunk {
    pub id: u64,
    pub offset: u64,
    pub total: u64,
    pub data: Vec<u8>,
}

/// File search matches delivered past [`crate::server::SessionSink`], stripped
/// of wire routing fields (`req`, `session`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FoundFiles {
    pub query: String,
    pub paths: Vec<String>,
    pub partial: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use brindle_remote_protocol::client::StartingValue;

    #[test]
    fn agent_sessions_need_client_protocol_4() {
        assert_eq!(agent_start(4, "this machine"), Ok(()));
        assert_eq!(agent_start(5, "this machine"), Ok(()));
        for old in [1, 2, 3] {
            assert_eq!(agent_start(old, "A8"), Err(StartFailure::TooOld { endpoint: "A8".into() }), "protocol {old}");
        }
        assert_eq!(
            too_old_text("A8"),
            "the terminal server on A8 is too old for agent sessions; it will update once its terminals have ended"
        );
    }

    #[test]
    fn reply_error_text_and_from_str() {
        let failed = ReplyError::from("refused");
        assert_eq!(failed, ReplyError::Failed("refused".into()));
        assert_eq!(failed.text(), "refused");
        assert_eq!(ReplyError::Unanswered("dropped".into()).text(), "dropped");
    }

    /// `agents-prompt-context` 1.6c: where attached text is kept, by host.
    #[test]
    fn a_local_agent_keeps_text_where_agent_says_and_a_remote_one_where_its_remote_says() {
        let config = Config::parse(
            "[agent]\nattachments_dir = \"~/local-att\"\nattachments_keep_days = 3\n\
             [remotes.a]\ntype = \"ssh\"\nhost = \"A8\"\nattachments_dir = \"/srv/att\"\n\
             [remotes.b]\ntype = \"ssh\"\nhost = \"A8\"\n\
             [remotes.c]\ntype = \"container\"\ncontainer = \"d\"\nattachments_dir = \"~/c\"\n\
             [[profiles]]\nname = \"a\"\nremote = \"a\"\n\
             [[profiles]]\nname = \"b\"\nremote = \"b\"\n\
             [[profiles]]\nname = \"c\"\nremote = \"c\"\n",
        )
        .unwrap()
        .config;
        // A zone's host is its profile's endpoint, without the directory.
        let remote = |i: usize| Host::of(&config, &config.profiles[i]).unwrap();
        let of = |host: &Host| Keeping::of(host, &config);
        let keeping = |dir: Option<&str>| Keeping { dir: dir.map(str::to_owned), keep_days: Some(3) };
        assert_eq!(of(&Host::Local), keeping(Some("~/local-att")));
        assert_eq!(of(&remote(0)), keeping(Some("/srv/att")));
        // Never the local directory for a remote; two names for one host
        // keep their own.
        assert_eq!(of(&remote(1)), keeping(None));
        assert_eq!(of(&remote(2)), keeping(Some("~/c")));
        // A remote the config no longer has names nothing.
        let gone = Host::named("gone", remote(0).target().unwrap().clone());
        assert_eq!(of(&gone), keeping(None));
        let defaults = Config::default();
        assert_eq!(Keeping::of(&Host::Local, &defaults), Keeping { dir: None, keep_days: Some(14) });
    }

    /// S7: a request's Debug names the environment's variables and never
    /// their values, which hold resolved secrets once filled in.
    #[test]
    fn a_requests_debug_holds_no_environment_value() {
        let spawn = AgentSpawnRequest {
            command: "fake-acp".into(),
            args: Vec::new(),
            cwd: None,
            env: BTreeMap::from([("OPENAI_API_KEY".into(), "sk-secret-value".into())]),
            profile: "Fake".into(),
            conversation: None,
            start: None,
            keeping: Keeping::default(),
            options: Vec::new(),
            terminals: false,
            cwd_required: false,
            suggestions: Suggestions::On,
            alone: false,
            billing: ProfileBilling::Auto,
            tools: true,
            rules: None,
            rules_paused: false,
        };
        let printed = format!("{spawn:?} {:?}", spawn.clone().restart());
        assert!(printed.contains("OPENAI_API_KEY"), "{printed}");
        assert!(!printed.contains("sk-secret-value"), "{printed}");
        assert!(printed.contains("AgentSpawnRequest") && printed.contains("AgentRestartRequest"), "{printed}");
    }

    #[test]
    fn spawn_request_builders_shape_options_start_keeping_and_restart() {
        let base = AgentSpawnRequest {
            command: "fake-acp".into(),
            args: vec!["--acp".into()],
            cwd: Some("/srv".into()),
            env: BTreeMap::from([("MODEL".into(), "small".into())]),
            profile: "Fake".into(),
            conversation: None,
            start: None,
            keeping: Keeping::default(),
            options: vec![StartingOption { option: "mode".into(), value: StartingValue::Text { text: "plan".into() } }],
            terminals: true,
            cwd_required: false,
            suggestions: Suggestions::On,
            alone: false,
            billing: ProfileBilling::Subscription,
            tools: true,
            rules: None,
            rules_paused: false,
        };
        let keeping = Keeping { dir: Some("/att".into()), keep_days: Some(7) };
        assert_eq!(base.clone().keeping(keeping.clone()).keeping, keeping);
        assert_eq!(base.clone().suggesting(Some(Suggestions::Off)).suggestions, Suggestions::Off);
        assert_eq!(base.clone().suggesting(Some(Suggestions::Off)).restart().suggestions, Suggestions::Off, "a restart keeps it");
        assert_eq!(base.clone().suggesting(None).suggestions, Suggestions::On);
        // Codex's own switch mirrors a written value only, and never
        // overrides the profile's environment.
        let codex = |start: AgentSpawnRequest| start.env.get("CODEX_ACP_PROMPT_SUGGESTIONS").cloned();
        assert_eq!(codex(base.clone().suggesting(None)), None);
        assert_eq!(codex(base.clone().suggesting(Some(Suggestions::Off))).as_deref(), Some("false"));
        assert_eq!(codex(base.clone().suggesting(Some(Suggestions::On))).as_deref(), Some("true"));
        let mut own = base.clone();
        own.env.insert("CODEX_ACP_PROMPT_SUGGESTIONS".into(), "true".into());
        assert_eq!(codex(own.suggesting(Some(Suggestions::Off))).as_deref(), Some("true"), "the profile's own wins");

        let chosen = base.clone().required("/srv/app".into());
        assert_eq!((chosen.cwd.as_deref(), chosen.cwd_required), (Some("/srv/app"), true));
        assert!(!base.cwd_required);

        let choosing = base.clone().choosing();
        assert_eq!(choosing.start, Some(SpawnStart::Choose));
        assert_eq!(choosing.options.len(), 1);

        // A chooser for a directory a person chose, as typed: still
        // choosing, and required there. One for no chosen directory is the
        // plain chooser.
        let chosen = base.clone().choosing_in(Some("~/src/web".into()));
        assert_eq!((chosen.start, chosen.cwd.as_deref(), chosen.cwd_required), (Some(SpawnStart::Choose), Some("~/src/web"), true));
        assert_eq!(chosen.options.len(), 1, "the profile's starting values stay");
        let asked = base.clone().choosing_in(None);
        assert_eq!(asked, choosing, "no chosen directory changes nothing");
        assert_eq!((asked.cwd.as_deref(), asked.cwd_required), (Some("/srv"), false));

        let listed = choosing.continuing_listed("s7", "/home/u/api", Vec::new());
        assert_eq!(listed.start, None);
        assert_eq!(listed.cwd.as_deref(), Some("/home/u/api"));
        assert_eq!(listed.conversation, Some(AgentConversation { id: "s7".into(), cwd: "/home/u/api".into(), kept: Vec::new() }));
        assert!(listed.options.is_empty());

        let alone = AgentSpawnRequest { alone: true, ..base.clone() };
        assert!(alone.clone().continuing_listed("s7", "/home/u/api", Vec::new()).alone, "a continue keeps it");
        assert!(alone.restart().alone, "a restart keeps it");

        let restart = base.clone().restart();
        assert_eq!(
            restart,
            AgentRestartRequest {
                command: base.command,
                args: base.args,
                env: base.env,
                terminals: true,
                suggestions: Suggestions::On,
                alone: false,
                billing: ProfileBilling::Subscription,
                tools: true,
            }
        );
    }
}
