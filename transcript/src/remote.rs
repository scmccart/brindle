//! Remote Control (OpenSpec change `agents-remote-control`, design
//! decisions 2 and 3): whether the agent's session can be followed from its
//! vendor's own clients, and the link that opens it there. It is session
//! state beside the log, as the goal is: the last value wins, and it is in
//! every replay and page. Left out, nothing is known.
//!
//! **Never on without having heard it.** Only what the agent reported makes
//! [`RemoteControl::On`]; the producer takes the state away with whatever
//! ended the connection.
//!
//! **One rule for the link.** [`RemoteLink`] holds only an `https` URL whose
//! host is exactly `claude.ai`, and both sides read it by that rule: a link
//! any peer sent that isn't one is left out, so no text can make a client
//! open another site. Its `Debug` doesn't show it, so no log does.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize};

use crate::event::SlashCommand;

/// The slash command that turns Remote Control on and off, without the `/`.
pub const REMOTE_CONTROL_COMMAND: &str = "remote-control";

/// The longest link kept, in bytes.
pub const MAX_REMOTE_LINK: usize = 2048;

/// What a [`RemoteLink`] starts with.
const SCHEME: &str = "https://";

/// The one host a [`RemoteLink`] may name.
const HOST: &str = "claude.ai";

/// Whether Remote Control is on, as the agent last said.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "remote", rename_all = "snake_case")]
pub enum RemoteControl {
    Off,
    /// On, with the session's link when the agent gave one.
    On {
        #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "link_or_none")]
        link: Option<RemoteLink>,
    },
    /// The agent was asked to turn it on or off, and hasn't answered.
    Changing { on: bool },
}

impl RemoteControl {
    /// Its name in the dump, which never has the link.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::On { .. } => "on",
            Self::Changing { .. } => "changing",
        }
    }

    /// The session's link, while it is on and the agent gave one.
    pub fn link(&self) -> Option<&RemoteLink> {
        match self {
            Self::On { link } => link.as_ref(),
            Self::Off | Self::Changing { .. } => None,
        }
    }
}

/// A link to the session in Claude's own clients: an `https` URL of the host
/// `claude.ai`, with no user, port or other host, in the characters a URL
/// may have, at most [`MAX_REMOTE_LINK`] bytes.
#[derive(Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct RemoteLink(String);

impl RemoteLink {
    /// `url` when it is such a link.
    pub fn parse(url: &str) -> Option<Self> {
        let rest = url.strip_prefix(SCHEME)?;
        let authority = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
        let fits = url.len() <= MAX_REMOTE_LINK && url.bytes().all(in_a_url);
        (authority == HOST && fits).then(|| Self(url.to_owned()))
    }

    /// The first such link in `text`. A URL ends at white space, a quote, a
    /// backquote or an angle bracket, and what punctuation follows it in a
    /// sentence isn't part of it; one of another host is passed over.
    pub fn first_in(text: &str) -> Option<Self> {
        text.match_indices(SCHEME).find_map(|(at, _)| {
            if text[..at].chars().next_back().is_some_and(char::is_alphanumeric) {
                return None;
            }
            let rest = &text[at..];
            let end = rest.find(|c: char| c.is_whitespace() || matches!(c, '"' | '`' | '<' | '>')).unwrap_or(rest.len());
            let url = rest[..end].trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '}', '\'', '*']);
            Self::parse(url)
        })
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Without the link: it opens the session, and goes to no log.
impl fmt::Debug for RemoteLink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RemoteLink(..)")
    }
}

/// Whether `byte` is one a URL may have (RFC 3986's unreserved and reserved
/// characters, and `%`): a backslash, which browsers read as `/`, isn't.
fn in_a_url(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"-._~:/?#[]@!$&'()*+,;=%".contains(&byte)
}

/// A link a peer sent: anything but one [`RemoteLink`] allows reads as none.
fn link_or_none<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<RemoteLink>, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(value.as_str().and_then(RemoteLink::parse))
}

/// Whether an agent with these commands offers Remote Control: it has a
/// `remote-control` that takes `off`, as claude-agent-acp's own does
/// (`[session name | off]`). A person's own command may have the name, and
/// then claude-agent-acp leaves its own out: nothing says that one connects
/// anything, so it isn't offered as such.
pub fn offers_remote_control(commands: &[SlashCommand]) -> bool {
    commands.iter().any(|command| {
        command.name == REMOTE_CONTROL_COMMAND
            && command
                .hint
                .as_deref()
                .is_some_and(|hint| hint.split(|c: char| !c.is_alphanumeric()).any(|word| word == "off"))
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::event::Event;

    fn link(url: &str) -> RemoteLink {
        RemoteLink::parse(url).expect("a link")
    }

    /// Only an `https` URL of exactly `claude.ai` is a link: no user, port,
    /// lookalike or trailing dot, and no character a browser reads another
    /// way.
    #[test]
    fn only_https_claude_ai_is_a_link() {
        for url in [
            "https://claude.ai/code/session_1",
            "https://claude.ai",
            "https://claude.ai/",
            "https://claude.ai?session=1",
            "https://claude.ai#a",
            "https://claude.ai/code/a@b:c?next=https://example.com",
        ] {
            assert_eq!(RemoteLink::parse(url).as_ref().map(RemoteLink::as_str), Some(url));
        }
        for url in [
            "",
            "claude.ai/code/session_1",
            "http://claude.ai/code/session_1",
            "HTTPS://claude.ai/code/session_1",
            "https://CLAUDE.AI/code",
            "https:/claude.ai/code",
            "https:///claude.ai/code",
            "https://example.com/session_1",
            "https://example.com/https://claude.ai/code",
            "https://claude.ai@example.com/code",
            "https://claude.ai:pass@example.com/code",
            "https://user@claude.ai/code",
            "https://claude.ai:443/code",
            "https://claude.ai:/code",
            "https://claude.ai./code",
            "https://claude.ai.example.com/code",
            "https://claude.aix/code",
            "https://xclaude.ai/code",
            "https://www.claude.ai/code",
            "https://claude%2eai/code",
            "https://claude.ai%2f.example.com/",
            "https://claude.ai\\@example.com/code",
            "https://claude.ai\\.example.com",
            "https://claude.ai/code\\..",
            "https://cl\u{430}ude.ai/code",
            "https://claude.ai\u{3002}example.com/",
            "https://claude.ai/code\u{202e}",
            "https://claude.ai/code session",
            "https://claude.ai/code\nsession",
            "https://claude.ai\t/code",
            "https://claude.ai/\"code",
            "javascript:https://claude.ai/",
        ] {
            assert_eq!(RemoteLink::parse(url), None, "{url:?}");
        }
        let longest = format!("https://claude.ai/{}", "a".repeat(MAX_REMOTE_LINK - 18));
        assert_eq!(longest.len(), MAX_REMOTE_LINK);
        assert!(RemoteLink::parse(&longest).is_some());
        assert_eq!(RemoteLink::parse(&format!("{longest}a")), None);
    }

    /// The first link of a text, past the URLs of other hosts, without the
    /// punctuation around it.
    #[test]
    fn the_first_link_of_a_text_is_found() {
        let first = |text: &str| RemoteLink::first_in(text).map(|link| link.0);
        let one = Some("https://claude.ai/code/session_1".to_owned());
        for text in [
            "Open https://claude.ai/code/session_1",
            "Open https://claude.ai/code/session_1.",
            "Open (https://claude.ai/code/session_1), or not",
            "Open <https://claude.ai/code/session_1>",
            "Open `https://claude.ai/code/session_1`.",
            "Open \"https://claude.ai/code/session_1\"!",
            "**https://claude.ai/code/session_1**",
            "a:\n\nhttps://claude.ai/code/session_1\n\nb",
            "See https://example.com/session_1 and https://claude.ai/code/session_1 and https://claude.ai/code/2",
            "http://claude.ai/x https://claude.ai/code/session_1",
        ] {
            assert_eq!(first(text), one, "{text:?}");
        }
        assert_eq!(first("It is at https://claude.ai."), Some("https://claude.ai".into()));
        for text in [
            "",
            "https://",
            "claude.ai/code/session_1",
            "xhttps://claude.ai/code/session_1",
            "https://example.com/session_1",
            "https://claude.ai@example.com",
            "https://claude.ai\u{3002}example.com",
            "https://claude.ai\\.example.com",
        ] {
            assert_eq!(first(text), None, "{text:?}");
        }
    }

    /// Neither the link's nor an event's `Debug` shows it.
    #[test]
    fn debug_shows_no_link() {
        let state = RemoteControl::On { link: Some(link("https://claude.ai/code/session_1")) };
        let event = Event::RemoteControl { state: Some(state.clone()) };
        for shown in [format!("{state:?}"), format!("{event:?}"), format!("{event:#?}")] {
            assert!(!shown.contains("claude.ai") && !shown.contains("session_1"), "{shown}");
        }
        assert_eq!((state.name(), state.link().map(RemoteLink::as_str)), ("on", Some("https://claude.ai/code/session_1")));
        assert_eq!((RemoteControl::Off.name(), RemoteControl::Off.link()), ("off", None));
        let changing = RemoteControl::Changing { on: true };
        assert_eq!((changing.name(), changing.link()), ("changing", None));
    }

    /// A link a peer sent that isn't one reads as on without a link, never
    /// as another site's and never as a failure.
    #[test]
    fn a_peers_other_link_is_left_out() {
        let read = |state| Event::from_value(&json!({"event": "remote_control", "state": state}));
        let on = |link| Ok(Event::RemoteControl { state: Some(RemoteControl::On { link }) });
        assert_eq!(read(json!({"remote": "on", "link": "https://claude.ai/a"})), on(Some(link("https://claude.ai/a"))));
        for other in [json!("https://example.com/a"), json!(""), json!(7), json!(null), json!({"a": 1}), json!([])] {
            assert_eq!(read(json!({"remote": "on", "link": other.clone()})), on(None), "{other}");
        }
        assert!(read(json!({"remote": "sideways"})).is_err());
        assert!(read(json!({"remote": "changing"})).is_err());
        assert!(read(json!("on")).is_err());
    }

    /// Offered by the agent's own command alone, not by a person's of the
    /// same name.
    #[test]
    fn it_is_offered_by_a_remote_control_that_takes_off() {
        let command = |name: &str, hint: Option<&str>| SlashCommand {
            name: name.into(),
            description: "d".into(),
            hint: hint.map(str::to_owned),
            skill: None,
            sets: None,
            prefix: false,
        };
        let offers = |name, hint| offers_remote_control(&[command("compact", None), command(name, hint)]);
        assert!(offers("remote-control", Some("[session name | off]")));
        assert!(offers("remote-control", Some("off")));
        assert!(!offers("remote-control", None));
        assert!(!offers("remote-control", Some("[device]")));
        assert!(!offers("remote-control", Some("[office]")));
        assert!(!offers("remote", Some("[on | off]")));
        assert!(!offers_remote_control(&[]));
    }
}
