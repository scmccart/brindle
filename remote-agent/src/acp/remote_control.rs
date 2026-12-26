//! What claude-agent-acp says of Remote Control, read from its words
//! (OpenSpec change `agents-remote-control`, design decision 3). No agent
//! reports Remote Control as a state, so its words are all there is: a
//! notice when it connected as the session started, and the answer to its
//! `/remote-control [name | off]`.
//!
//! The words are those a capture of 0.119.2 has, and for a refusal and a
//! missing link its `src/remote-control.ts`'s, the same in 0.119.0, 0.119.2,
//! and 0.120.0. Only whole sentences count: `Remote Control is
//! offline` isn't `Remote Control is off.`, and text that isn't one of them
//! is nothing heard, which the reducer shows.
//!
//! A whole pure module (`fcis` R2, R3; `PURE_MODULES`).

use brindle_transcript::{REMOTE_CONTROL_COMMAND, RemoteControl, RemoteLink};

/// The title of the notice that it connected at the start.
const CONNECTED: &str = "Remote Control connected";

/// How the answers begin that say it is on. The second is the whole answer
/// when Claude Code gave no link.
const ACTIVE: [&str; 2] =
    ["Remote Control is active.", "Remote Control is active, but Claude Code did not return a session URL."];

/// How the answer begins that says it is off.
const OFF: &str = "Remote Control is off.";

/// How the answers begin that say nothing was changed, before why.
const REFUSED: [&str; 2] = ["Could not start Remote Control:", "Could not stop Remote Control:"];

/// Remote Control as the agent reported it: never as changing, which only
/// Brindle's own request is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Heard {
    Off,
    On { link: Option<RemoteLink> },
}

impl From<Heard> for RemoteControl {
    fn from(heard: Heard) -> Self {
        match heard {
            Heard::Off => Self::Off,
            Heard::On { link } => Self::On { link },
        }
    }
}

impl Heard {
    pub fn is_on(&self) -> bool {
        match self {
            Self::Off => false,
            Self::On { .. } => true,
        }
    }

    /// What was heard, from the state kept: nothing while it changes.
    pub fn of(state: Option<&RemoteControl>) -> Option<Self> {
        match state? {
            RemoteControl::Off => Some(Self::Off),
            RemoteControl::On { link } => Some(Self::On { link: link.clone() }),
            RemoteControl::Changing { .. } => None,
        }
    }
}

/// What an answer to `/remote-control` says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    /// It is on, or off.
    Is(Heard),
    /// The agent couldn't change it, so it is as it was.
    Unchanged,
    /// It is what wasn't asked for. The agent says so of no change it made,
    /// so this answers another one, and nothing is known.
    Opposite,
}

/// The most of its answer to a change that is kept, in bytes: its own are
/// far shorter.
pub const MAX_SAID: usize = 4 * 1024;

/// A change the agent was asked for and hasn't answered (decision 4).
#[derive(Clone, PartialEq, Eq)]
pub struct Change {
    /// Which way it was asked.
    pub on: bool,
    /// What was last heard, which a change the agent couldn't make leaves.
    pub before: Option<Heard>,
    /// What the agent has said since, cleaned, at most [`MAX_SAID`] bytes.
    pub said: String,
    /// More was said than is kept, so it isn't one of the agent's answers.
    pub cut: bool,
    /// The person stopped it.
    pub stopped: bool,
}

impl Change {
    pub fn new(on: bool, before: Option<Heard>) -> Self {
        Self { on, before, said: String::new(), cut: false, stopped: false }
    }

    /// The agent said `text`, more of its answer.
    ///
    /// What came before is dropped once another answer begins, when it said
    /// the opposite of what was asked: that answered an earlier change,
    /// which a second stop ended (decision 4).
    pub fn hear(&mut self, text: &str) {
        if self.reply() == Some(Reply::Opposite) && of_reply(text).is_some() {
            self.said.clear();
        }
        let mut room = MAX_SAID.saturating_sub(self.said.len()).min(text.len());
        while !text.is_char_boundary(room) {
            room -= 1;
        }
        self.cut |= room < text.len();
        self.said.push_str(&text[..room]);
    }

    /// What the agent's answer says, when it is one of its own.
    pub fn reply(&self) -> Option<Reply> {
        if self.cut {
            return None;
        }
        match of_reply(&self.said)? {
            Reply::Is(heard) if heard.is_on() != self.on => Some(Reply::Opposite),
            reply @ (Reply::Is(_) | Reply::Unchanged | Reply::Opposite) => Some(reply),
        }
    }
}

/// Without what the agent said: it may hold the session's link, which goes
/// to no log.
impl std::fmt::Debug for Change {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Change")
            .field("on", &self.on)
            .field("before", &self.before)
            .field("said", &self.said.len())
            .field("cut", &self.cut)
            .field("stopped", &self.stopped)
            .finish()
    }
}

/// What a notice of `title` and `description` says of Remote Control, if
/// it says that it connected.
pub fn of_notice(title: &str, description: Option<&str>) -> Option<Heard> {
    (title.trim() == CONNECTED).then(|| Heard::On { link: description.and_then(RemoteLink::first_in) })
}

/// What the answer `text` says, when it is one of the agent's own.
pub fn of_reply(text: &str) -> Option<Reply> {
    let text = text.trim_start();
    let begins = |sentence: &&str| text.starts_with(sentence);
    if ACTIVE.iter().any(&begins) {
        Some(Reply::Is(Heard::On { link: RemoteLink::first_in(text) }))
    } else if text.starts_with(OFF) {
        Some(Reply::Is(Heard::Off))
    } else if REFUSED.iter().any(begins) {
        Some(Reply::Unchanged)
    } else {
        None
    }
}

/// The prompt that turns it on, or off.
pub fn command(on: bool) -> String {
    if on { format!("/{REMOTE_CONTROL_COMMAND}") } else { format!("/{REMOTE_CONTROL_COMMAND} off") }
}

/// Which way a prompt of `text` alone asks, when it is the command as the
/// adapter reads one: its name, then nothing or white space and an
/// argument, of which `off` in any case turns it off.
pub fn asked_by(text: &str) -> Option<bool> {
    let rest = text.trim().strip_prefix('/')?.strip_prefix(REMOTE_CONTROL_COMMAND)?;
    rest.chars().next().is_none_or(char::is_whitespace).then(|| !rest.trim().eq_ignore_ascii_case("off"))
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::serde_json::{self, Value};

    use super::*;

    /// The captures (task 2.1), and what they don't have, written from the
    /// adapter's public source (`tests/fixtures/acp/README.md`).
    const CAPTURES: [&str; 2] = [
        include_str!("../../tests/fixtures/acp/claude-agent-acp-0.119.2-remote-control.log"),
        include_str!("../../tests/fixtures/acp/claude-agent-acp-0.119.2-remote-control-rewind.log"),
    ];
    const UNCAPTURED: &str = include_str!("../../tests/fixtures/acp/claude-agent-acp-0.120.0-remote-control-uncaptured.json");

    /// The updates of `kind` the captures' agent sent.
    fn captured(kind: &str) -> Vec<Value> {
        let lines = CAPTURES.iter().flat_map(|log| log.lines());
        lines
            .filter_map(|line| line.strip_prefix("a>c\t"))
            .map(|line| serde_json::from_str::<Value>(line).expect("a JSON line")["params"]["update"].clone())
            .filter(|update| update["sessionUpdate"] == kind)
            .collect()
    }

    fn uncaptured(name: &str) -> Value {
        let all: Value = serde_json::from_str(UNCAPTURED).expect("JSON");
        all.get(name).cloned().unwrap_or_else(|| panic!("no {name}"))
    }

    fn text(update: &Value) -> &str {
        update["content"]["text"].as_str().expect("a text")
    }

    fn notice(update: &Value) -> Option<Heard> {
        assert_eq!(update["sessionUpdate"], "notice");
        of_notice(update["title"].as_str().expect("a title"), update["description"].as_str())
    }

    fn on(link: &str) -> Heard {
        Heard::On { link: Some(RemoteLink::parse(link).expect("a link")) }
    }

    const LINK: &str = "https://claude.ai/code/session_MASKED";

    /// Task 2.2 over the captures: each notice says it connected, with its
    /// link, and each message is one of the two answers but the turn's own.
    #[test]
    fn the_captured_words_are_read() {
        let notices = captured("notice");
        assert_eq!(notices.len(), 3, "a start, a load, and a rewind");
        assert!(notices.iter().all(|update| notice(update) == Some(on(LINK))));
        let (mut active, mut off) = (0, 0);
        for update in captured("agent_message_chunk") {
            assert_eq!(update.get("messageId").is_none(), text(&update) != "ok", "an answer has no message id");
            match of_reply(text(&update)) {
                Some(Reply::Is(Heard::Off)) => off += 1,
                Some(Reply::Is(heard)) => {
                    assert_eq!(heard, on(LINK));
                    active += 1;
                }
                other => assert_eq!((other, text(&update)), (None, "ok")),
            }
        }
        assert_eq!((active, off), (6, 6));
        for commands in captured("available_commands_update") {
            let command = &commands["availableCommands"][0];
            let command = brindle_transcript::SlashCommand {
                name: command["name"].as_str().expect("a name").into(),
                description: String::new(),
                hint: command["input"]["hint"].as_str().map(str::to_owned),
                skill: None,
                sets: None,
                prefix: false,
            };
            assert!(brindle_transcript::offers_remote_control(&[command]));
        }
    }

    /// And over what no capture has.
    #[test]
    fn the_uncaptured_words_are_read() {
        assert_eq!(notice(&uncaptured("connected_without_a_link")), Some(Heard::On { link: None }));
        assert_eq!(notice(&uncaptured("could_not_start")), None);
        assert_eq!(of_reply(text(&uncaptured("active_without_a_link"))), Some(Reply::Is(Heard::On { link: None })));
        assert_eq!(of_reply(text(&uncaptured("start_refused"))), Some(Reply::Unchanged));
        assert_eq!(of_reply(text(&uncaptured("stop_refused"))), Some(Reply::Unchanged));
    }

    /// Words that aren't the agent's own say nothing, on above all.
    #[test]
    fn other_words_say_nothing() {
        for text in [
            "",
            " ",
            "Remote Control",
            "Remote Control is",
            "Remote Control is active",
            "Remote Control is active in another session, so it wasn't started here.",
            "Remote Control is activating.",
            "Remote Control is active, but",
            "Remote Control is off",
            "Remote Control is offline.",
            "Remote Control is official.",
            "remote control is active.",
            "I think Remote Control is active.",
            "> Remote Control is active.",
            "**Remote Control is active.**",
            "Could not start Remote Control",
            "Unknown command: /remote-control",
        ] {
            assert_eq!(of_reply(text), None, "{text:?}");
        }
        assert_eq!(of_reply("\n Remote Control is off. Run it again."), Some(Reply::Is(Heard::Off)));
        for title in ["", "Remote Control", "Remote Control connected to nothing", "remote control connected"] {
            assert_eq!(of_notice(title, Some(LINK)), None, "{title:?}");
        }
    }

    /// Another host's link, or one that isn't `https`, is left out, and it
    /// is on all the same.
    #[test]
    fn a_link_of_another_host_is_left_out() {
        for link in [
            "https://example.com/session_1",
            "http://claude.ai/code/session_1",
            "https://claude.ai.example.com/code/session_1",
            "https://claude.ai@example.com/code/session_1",
            "https://claude.ai:8443/code/session_1",
        ] {
            assert_eq!(of_notice(CONNECTED, Some(link)), Some(Heard::On { link: None }), "{link}");
            assert_eq!(
                of_reply(&format!("Remote Control is active. Continue it at:\n\n{link}\n\nRun it.")),
                Some(Reply::Is(Heard::On { link: None })),
                "{link}"
            );
        }
        assert_eq!(of_notice(CONNECTED, None), Some(Heard::On { link: None }));
    }

    /// The answer is kept in the pieces it comes in, up to its bound at a
    /// character's edge; one cut is none of the agent's, however it begins.
    #[test]
    fn an_answer_is_collected_within_its_bound() {
        let mut change = Change::new(true, Some(Heard::Off));
        for piece in ["Remote Control", "", " is active.", " https://claude.ai/code/session_MASKED"] {
            change.hear(piece);
        }
        assert_eq!(change.reply(), Some(Reply::Is(on(LINK))));
        assert!(!format!("{change:?}").contains("claude.ai"), "{change:?}");
        change.hear(&"é".repeat(MAX_SAID));
        assert!(change.cut && change.said.len() <= MAX_SAID && change.said.len() > MAX_SAID - 2);
        assert_eq!(change.reply(), None);
        let mut full = Change::new(false, None);
        full.hear(&"a".repeat(MAX_SAID));
        assert!(!full.cut);
        full.hear("b");
        assert!(full.cut && !full.said.ends_with('b'));
    }

    /// An answer that says the opposite of what was asked is another
    /// change's: nothing by itself, and forgotten once more is said.
    #[test]
    fn the_opposite_of_what_was_asked_is_no_answer() {
        const IS_OFF: &str = "Remote Control is off. Run /remote-control to reconnect.";
        let is_on = format!("Remote Control is active. {LINK}");
        let mut off = Change::new(false, Some(Heard::Off));
        off.hear(&is_on);
        assert_eq!(off.reply(), Some(Reply::Opposite));
        off.hear(IS_OFF);
        assert_eq!((off.reply(), off.said.as_str()), (Some(Reply::Is(Heard::Off)), IS_OFF));
        let mut turned_on = Change::new(true, None);
        turned_on.hear(IS_OFF);
        assert_eq!(turned_on.reply(), Some(Reply::Opposite));
        turned_on.hear(&is_on);
        assert_eq!(turned_on.reply(), Some(Reply::Is(on(LINK))));
    }

    #[test]
    fn the_command_is_known_as_the_adapter_reads_it() {
        assert_eq!((command(true).as_str(), command(false).as_str()), ("/remote-control", "/remote-control off"));
        for text in ["/remote-control", " /remote-control ", "/remote-control\nmy laptop", "/remote-control office"] {
            assert_eq!(asked_by(text), Some(true), "{text:?}");
        }
        for text in ["/remote-control off", "/remote-control  OFF\n"] {
            assert_eq!(asked_by(text), Some(false), "{text:?}");
        }
        for text in ["", "/", "remote-control", "/remote-controls", "/remote-control-off", "/remote", "a /remote-control"] {
            assert_eq!(asked_by(text), None, "{text:?}");
        }
    }

    /// Bytes from an agent never make it fail: every prefix of its words,
    /// and text around them, reads.
    #[test]
    fn no_text_makes_it_panic() {
        let uncaptured = ["active_without_a_link", "start_refused", "stop_refused"].map(uncaptured);
        for update in captured("agent_message_chunk").iter().chain(&uncaptured) {
            let text = text(update);
            for (at, _) in text.char_indices() {
                let _ = of_reply(&text[..at]);
                let _ = of_reply(&text[at..]);
                let _ = of_notice(CONNECTED, Some(&text[at..]));
                let _ = asked_by(&text[at..]);
            }
        }
        for text in ["\u{0}", "https://", "Remote Control is active.https://", "\u{1f600}https://\u{1f600}", "/remote-control\u{a0}off"] {
            let _ = (of_reply(text), of_notice(CONNECTED, Some(text)), asked_by(text));
        }
    }
}
