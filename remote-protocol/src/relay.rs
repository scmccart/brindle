//! The link between Brindle and a `brindle-remote relay` on a remote host.
//!
//! The relay pipes the client protocol ([`crate::client`]) between its stdio
//! and its host's core, so the link carries the frames of client protocols
//! 1–3 as they are. It adds three frame types of its own, on numbers in a
//! high range that no other protocol uses, and handles them itself rather
//! than passing them on:
//!
//! | type | name              | direction        | payload                                                         |
//! |-----:|-------------------|------------------|-----------------------------------------------------------------|
//! | 0xF0 | `RELAY_HOST`      | relay → Brindle  | `version, build, env, shell, home, server_dir, core_pid, login?` |
//! | 0xF1 | `RELAY_HEARTBEAT` | both             | empty                                                           |
//! | 0xF2 | `RELAY_ERROR`     | relay → Brindle  | `message`                                                       |
//!
//! `RELAY_HOST` is the relay's first frame once it reached the core, or
//! `RELAY_ERROR` if it could not (then the relay exits). Either side sends
//! `RELAY_HEARTBEAT` after [`crate::HEARTBEAT_INTERVAL`] without writing, and
//! both end the link after a longer silence. JSON fields follow the client
//! protocol's rule: unknown fields are ignored and missing optional ones take
//! their defaults.

use std::collections::BTreeMap;
use std::io;

use serde::{Deserialize, Serialize};

use crate::Frame;
use crate::wire;

pub const MSG_RELAY_HOST: u8 = 0xF0;
pub const MSG_RELAY_HEARTBEAT: u8 = 0xF1;
pub const MSG_RELAY_ERROR: u8 = 0xF2;

/// Whether `msg_type` is one of the relay's own frames, to handle rather than
/// pass between the link and the core.
pub const fn is_relay_type(msg_type: u8) -> bool {
    matches!(msg_type, MSG_RELAY_HOST..=MSG_RELAY_ERROR)
}

/// What the relay knows about its host, sent once the core is reached.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelayHost {
    /// The relay's release.
    #[serde(default)]
    pub version: String,
    /// The relay's build id.
    #[serde(default)]
    pub build: String,
    /// The relay's own environment (over SSH what sshd gives a command, in
    /// a container the engine's `exec`), with `HOME`, `USER`, `LOGNAME` and
    /// `SHELL` filled in from the passwd entry where it left them unset or
    /// empty. Brindle builds a remote program's environment from it, or
    /// from [`Self::login`].
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// The login shell, from `SHELL`, else the passwd entry.
    #[serde(default)]
    pub shell: String,
    #[serde(default)]
    pub home: String,
    /// The server directory the core runs in.
    #[serde(default)]
    pub server_dir: String,
    /// The core's process id on the host.
    #[serde(default)]
    pub core_pid: u32,
    /// The user's login shell's environment, when the relay was started
    /// with `--login-environment`; absent otherwise, and then the frame
    /// encodes byte for byte as before the field existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub login: Option<LoginEnv>,
}

debug_without_env_values!(RelayHost { version, build, shell, home, server_dir, core_pid, login });

/// What reading the login shell's environment came to.
///
/// `{"captured":{"HOME":"/root",…}}` or `{"failed":"it took longer than 10 s"}`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoginEnv {
    /// The environment the login shell exported, keys sorted.
    Captured(BTreeMap<String, String>),
    /// Why it wasn't read, as text to show beside the program that falls
    /// back (`railway R4`: its one consumer shows it).
    Failed(String),
}

impl std::fmt::Debug for LoginEnv {
    /// The captured environment's names only, as for a start message's.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Captured(env) => f.debug_tuple("Captured").field(&crate::environment::EnvNames(env)).finish(),
            Self::Failed(why) => f.debug_tuple("Failed").field(why).finish(),
        }
    }
}

/// The relay could not reach or start the core.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelayError {
    /// What went wrong, with the core log's path if there is one.
    pub message: String,
}

/// A frame of the relay's own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RelayMessage {
    Host(RelayHost),
    Heartbeat,
    Error(RelayError),
}

impl RelayMessage {
    pub fn encode(&self) -> io::Result<Frame> {
        match self {
            Self::Host(m) => wire::json(MSG_RELAY_HOST, m),
            Self::Heartbeat => Frame::new(MSG_RELAY_HEARTBEAT, Vec::new()),
            Self::Error(m) => wire::json(MSG_RELAY_ERROR, m),
        }
    }

    pub fn decode(frame: &Frame) -> io::Result<Self> {
        Ok(match frame.msg_type {
            MSG_RELAY_HOST => Self::Host(wire::from_json("RELAY_HOST", frame)?),
            MSG_RELAY_HEARTBEAT => {
                if !frame.payload.is_empty() {
                    return Err(wire::invalid(format!(
                        "RELAY_HEARTBEAT carries {} bytes, not none",
                        frame.payload.len()
                    )));
                }
                Self::Heartbeat
            }
            MSG_RELAY_ERROR => Self::Error(wire::from_json("RELAY_ERROR", frame)?),
            other => return Err(wire::unknown_type("relay", other)),
        })
    }
}

#[cfg(test)]
pub(crate) mod samples {
    use super::*;

    pub fn messages() -> Vec<RelayMessage> {
        vec![
            RelayMessage::Host(RelayHost {
                version: "0.3.0".into(),
                build: "b1d0".into(),
                env: BTreeMap::from([
                    ("HOME".into(), "/home/u".into()),
                    ("PATH".into(), "/usr/local/bin:/usr/bin".into()),
                ]),
                shell: "/bin/bash".into(),
                home: "/home/u".into(),
                server_dir: "/run/user/1000/brindle".into(),
                core_pid: 4242,
                login: None,
            }),
            RelayMessage::Host(RelayHost {
                version: "0.3.0".into(),
                build: "b1d0".into(),
                env: BTreeMap::from([("HOME".into(), "/home/u".into())]),
                shell: "/bin/bash".into(),
                home: "/home/u".into(),
                server_dir: "/run/user/1000/brindle".into(),
                core_pid: 4242,
                login: Some(LoginEnv::Captured(BTreeMap::from([
                    ("HOME".into(), "/home/u".into()),
                    ("PATH".into(), "/home/u/.local/bin:/usr/bin".into()),
                ]))),
            }),
            RelayMessage::Host(RelayHost {
                version: "0.3.0".into(),
                login: Some(LoginEnv::Failed("it took longer than 10 s".into())),
                ..Default::default()
            }),
            RelayMessage::Heartbeat,
            RelayMessage::Error(RelayError {
                message: "no server directory: $HOME is unset; core log /tmp/brindle/core.log".into(),
            }),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::samples::*;
    use super::*;
    use crate::client;

    #[test]
    fn every_relay_message_roundtrips() {
        let mut types = Vec::new();
        for message in messages() {
            let frame = message.encode().unwrap();
            let mut bytes = Vec::new();
            frame.write_to(&mut bytes).unwrap();
            let frame = Frame::read_from(&mut bytes.as_slice()).unwrap();
            types.push(frame.msg_type);
            assert_eq!(RelayMessage::decode(&frame).unwrap(), message);
        }
        for expected in MSG_RELAY_HOST..=MSG_RELAY_ERROR {
            assert!(types.contains(&expected), "no sample of type {expected:#x}");
        }
    }

    #[test]
    fn relay_numbers_collide_with_no_other_protocol() {
        let relay = [MSG_RELAY_HOST, MSG_RELAY_HEARTBEAT, MSG_RELAY_ERROR];
        // Everything the client protocol uses: 1-14 (`SET_LAYOUT`) and 32-41
        // (`PROCESS`).
        let client_numbers = (client::MSG_DATA..=client::MSG_SET_LAYOUT)
            .chain(client::MSG_WELCOME..=client::MSG_PROCESS);
        for number in client_numbers {
            assert!(!relay.contains(&number), "type {number:#x} is used twice");
            assert!(!is_relay_type(number));
        }
        // Far from the client protocol's ranges, so it has room to grow.
        assert!(relay.iter().all(|&number| number >= 0xF0));
        // The client protocol's decoders refuse them.
        for number in relay {
            let frame = Frame::new(number, b"{}".to_vec()).unwrap();
            assert!(client::ToCore::decode(&frame).is_err());
            assert!(client::ToClient::decode(&frame).is_err());
        }
        assert!(relay.iter().all(|&number| is_relay_type(number)));
        assert!(!is_relay_type(MSG_RELAY_HOST - 1));
        assert!(!is_relay_type(MSG_RELAY_ERROR + 1));
    }

    #[test]
    fn host_uses_the_documented_field_names() {
        let frame = RelayMessage::Host(RelayHost {
            version: "0.3.0".into(),
            build: "b1d0".into(),
            env: BTreeMap::from([("A".into(), "1".into())]),
            shell: "/bin/sh".into(),
            home: "/root".into(),
            server_dir: "/tmp/b".into(),
            core_pid: 7,
            login: None,
        })
        .encode()
        .unwrap();
        assert_eq!(frame.msg_type, 0xF0);
        assert_eq!(
            frame.payload,
            br#"{"version":"0.3.0","build":"b1d0","env":{"A":"1"},"shell":"/bin/sh","home":"/root","server_dir":"/tmp/b","core_pid":7}"#
        );
        let frame = RelayMessage::Error(RelayError { message: "m".into() }).encode().unwrap();
        assert_eq!((frame.msg_type, &frame.payload[..]), (0xF2, &br#"{"message":"m"}"#[..]));
        let frame = RelayMessage::Heartbeat.encode().unwrap();
        assert_eq!((frame.msg_type, frame.payload.len()), (0xF1, 0));
    }

    #[test]
    fn a_login_environment_is_tagged_and_absent_when_not_asked() {
        let host = |login| RelayHost {
            version: "1".into(),
            login,
            ..Default::default()
        };
        let encoded = |login| RelayMessage::Host(host(login)).encode().unwrap().payload;
        let captured = Some(LoginEnv::Captured(BTreeMap::from([
            ("B".into(), "2".into()),
            ("A".into(), "1".into()),
        ])));
        let failed = Some(LoginEnv::Failed("why".into()));
        let none = String::from_utf8(encoded(None)).unwrap();
        assert!(!none.contains("login"), "{none}");
        assert!(
            String::from_utf8(encoded(captured.clone()))
                .unwrap()
                .ends_with(r#","login":{"captured":{"A":"1","B":"2"}}}"#)
        );
        assert!(
            String::from_utf8(encoded(failed.clone()))
                .unwrap()
                .ends_with(r#","login":{"failed":"why"}}"#)
        );
        for login in [None, captured, failed] {
            let frame = RelayMessage::Host(host(login.clone())).encode().unwrap();
            assert_eq!(
                RelayMessage::decode(&frame).unwrap(),
                RelayMessage::Host(host(login))
            );
        }
        // A login of another form is refused, never taken as absent.
        for payload in [
            &br#"{"login":{"later":{}}}"#[..],
            br#"{"login":{"captured":{"A":1}}}"#,
            br#"{"login":"captured"}"#,
        ] {
            let frame = Frame::new(MSG_RELAY_HOST, payload.to_vec()).unwrap();
            assert!(RelayMessage::decode(&frame).is_err());
        }
    }

    #[test]
    fn unknown_fields_are_ignored_and_missing_ones_default() {
        let frame = Frame::new(MSG_RELAY_HOST, br#"{"version":"9","later":[1]}"#.to_vec()).unwrap();
        assert_eq!(
            RelayMessage::decode(&frame).unwrap(),
            RelayMessage::Host(RelayHost {
                version: "9".into(),
                ..Default::default()
            })
        );
    }

    #[test]
    fn malformed_relay_frames_are_invalid_data() {
        for (msg_type, payload) in [
            (MSG_RELAY_HOST, &b""[..]),
            (MSG_RELAY_HOST, br#"{"core_pid":-1}"#),
            (MSG_RELAY_HOST, br#"{"env":{"a":1}}"#),
            (MSG_RELAY_HEARTBEAT, b"x"),
            (MSG_RELAY_ERROR, b"{}"),
            (MSG_RELAY_ERROR, br#"{"message":"#),
            (client::MSG_OK, br#"{"req":1}"#),
            (0, b""),
        ] {
            let frame = Frame::new(msg_type, payload.to_vec()).unwrap();
            let error = RelayMessage::decode(&frame).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidData, "{error}");
        }
    }
}

/// OpenSpec change `env-secrets`, decision 6: the host's environments print
/// their names and never their values.
#[cfg(test)]
mod env_redaction {
    use super::*;

    #[test]
    fn a_relay_host_prints_its_environment_names_and_no_value() {
        let host = RelayHost {
            env: BTreeMap::from([("AWS_SECRET".to_string(), "hunter2".to_string())]),
            login: Some(LoginEnv::Captured(BTreeMap::from([("NPM_TOKEN".to_string(), "npm_x".to_string())]))),
            ..Default::default()
        };
        let printed = format!("{host:?}");
        assert!(!printed.contains("hunter2") && !printed.contains("npm_x"), "{printed}");
        assert!(printed.contains("AWS_SECRET") && printed.contains("NPM_TOKEN"), "{printed}");
    }
}
