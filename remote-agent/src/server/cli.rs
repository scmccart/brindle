//! The management commands, `brindle-remote list | kill | status | stop`,
//! and the dispatch of those and `check`.
//!
//! The management commands are clients of the core in the current server
//! directory, offering the whole client range (so a protocol 4 core lists
//! them its agent sessions). They never start a core: with none running,
//! `list` prints nothing, `status` says no server is running, and `kill`
//! and `stop` say so on stderr; all of them exit 0.

use std::io;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use brindle_remote_protocol::client::{
    self, Hello, Kill, KillTarget, Request, ServerStatus, SessionInfo, ToClient, ToCore,
};
use brindle_remote_protocol::endpoint::Endpoints;
use brindle_remote_protocol::serde_json::{self, Value};
use brindle_remote_protocol::{Frame, RequestId};

use super::platform::conn::Stream;
use super::platform::listen;
use super::{check, dir, fault};

/// How long a command waits for the core's answer. `stop` waits for every
/// session to end, which includes the holders' hang-up grace period.
const REPLY_LIMIT: Duration = Duration::from_secs(60);
const NO_SERVER: &str = "no server is running";

#[cfg(unix)]
pub const USAGE: &str = "\
usage: brindle-remote <command>
  --version                         print the version
  serve [--ready-fd N]              run the terminal server's core
  hold [--ready-fd N]               run a holder (started by the core)
  relay                             connect stdio to the core, starting it if needed (remote tabs)
  mcp                               serve Brindle's file tool over stdio (started by an agent)
  check --holder-protocols LIST     exit 0 if this binary drives every H1 version in LIST
  list [--json]                     the server's sessions: id, pid, state, owner, time detached, policy, age, title, command, directory
  kill ID | kill --all              hang up one session, or all of them
  status [--json]                   the core and its holders
  stop                              hang up every session and stop the server
  --list-fault-switches             print the BRINDLE_TEST_* fault switches this build honours (none in a release build)
The server directory is $BRINDLE_SERVER_DIR, else $XDG_RUNTIME_DIR/brindle,
else ~/.cache/brindle/run.";

#[cfg(windows)]
pub const USAGE: &str = "\
usage: brindle-remote <command>
  --version                         print the version
  serve [--ready-handle N]          run the terminal server's core
  hold [--ready-handle N]           run a holder (started by the core)
  launch <role> [--ready-handle N]  internal: start serve or hold detached
  relay                             Linux only: connect stdio to the core (remote tabs)
  mcp                               serve Brindle's file tool over stdio (started by an agent)
  check --holder-protocols LIST     exit 0 if this binary drives every H1 version in LIST
  list [--json]                     the server's sessions: id, pid, state, owner, time detached, policy, age, title, command, directory
  kill ID | kill --all              hang up one session, or all of them
  status [--json]                   the core and its holders
  stop                              hang up every session and stop the server
  --list-fault-switches             print the BRINDLE_TEST_* fault switches this build honours (none in a release build)
The server directory is %BRINDLE_SERVER_DIR%, else %LOCALAPPDATA%\\brindle\\run
(run-elevated for an elevated process).";

/// Runs a management command or `check`; `None` if `command` is neither.
pub fn run(command: &str, args: &[String]) -> Option<Result<(), String>> {
    Some(match command {
        "check" => check::run(args),
        "list" => json_flag("list", args).and_then(list),
        "kill" => kill(args),
        "status" => json_flag("status", args).and_then(status),
        "stop" => no_args("stop", args).and_then(|()| stop()),
        "--list-fault-switches" => no_args("--list-fault-switches", args).map(|()| list_fault_switches()),
        _ => return None,
    })
}

/// `--list-fault-switches`: the `BRINDLE_TEST_*` switches this build honours,
/// one per line. It never connects to a core.
fn list_fault_switches() {
    for name in fault::honoured() {
        println!("{name}");
    }
}

fn no_args(command: &str, args: &[String]) -> Result<(), String> {
    if args.is_empty() {
        Ok(())
    } else {
        Err(format!("{command} takes no arguments\n{USAGE}"))
    }
}

fn json_flag(command: &str, args: &[String]) -> Result<bool, String> {
    match args {
        [] => Ok(false),
        [flag] if flag == "--json" => Ok(true),
        _ => Err(format!("usage: brindle-remote {command} [--json]")),
    }
}

fn list(json: bool) -> Result<(), String> {
    let Some(mut core) = Connection::open()? else {
        return Ok(());
    };
    let reply = core.request(|req| ToCore::List(Request { req }))?;
    let ToClient::Sessions(sessions) = reply else {
        return Err(unexpected(&reply));
    };
    if json {
        let text = serde_json::to_string_pretty(&sessions.sessions)
            .map_err(|error| format!("can't write the sessions as JSON: {error}"))?;
        println!("{text}");
    } else {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_secs());
        for session in &sessions.sessions {
            println!("{}", list_line(session, now));
        }
    }
    Ok(())
}

/// One `list` line: id, pid, attached or detached; for a detached session,
/// whether it is `owned` (its last client left without detaching it, and
/// may come back for it) or `unowned`, and how long it has been detached
/// (both `-` when attached); policy, age (`-` from a core that doesn't
/// report it), title (`-` when none; `agent: <activity>` for an agent
/// session, which has no terminal title, then ` · <title>` when its
/// conversation has one, already one line with no tab), command,
/// directory.
fn list_line(session: &SessionInfo, now: u64) -> String {
    let (state, owner, detached) = if session.attached {
        ("attached", "-", "-".to_string())
    } else {
        let owner = if session.owned { "owned" } else { "unowned" };
        ("detached", owner, uptime(session.detached_secs))
    };
    let command = if session.command.is_empty() {
        "(login shell)"
    } else {
        &session.command
    };
    let policy = match session.policy {
        client::Policy::Kill => "kill",
        client::Policy::Detach => "detach",
    };
    let age = match session.started {
        0 => "-".to_string(),
        started => uptime(now.saturating_sub(started)),
    };
    let title = match &session.agent {
        Some(agent) => match &agent.title {
            Some(title) => format!("agent: {} · {title}", activity_name(agent.activity)),
            None => format!("agent: {}", activity_name(agent.activity)),
        },
        None if session.title.is_empty() => "-".to_string(),
        None => session.title.clone(),
    };
    format!(
        "{}\t{}\t{state}\t{owner}\t{detached}\t{policy}\t{age}\t{title}\t{command}\t{}",
        session.session,
        session.pid,
        session.cwd.as_deref().unwrap_or("-")
    )
}

/// An agent's activity as `list` shows it: the name `--json` gives it.
fn activity_name(activity: client::AgentActivity) -> &'static str {
    match activity {
        client::AgentActivity::Idle => "idle",
        client::AgentActivity::Working => "working",
        client::AgentActivity::Blocked => "blocked",
        client::AgentActivity::Done => "done",
        client::AgentActivity::Error => "error",
    }
}

#[allow(
    clippy::wildcard_enum_match_arm,
    reason = "railway R3 exception: any reply but `Ok` is a failure `unexpected` reports"
)]
fn kill(args: &[String]) -> Result<(), String> {
    let target = match args {
        [all] if all == "--all" => KillTarget::All,
        [id] => KillTarget::Session(
            id.parse()
                .map_err(|_| format!("kill: {id:?} isn't a session id"))?,
        ),
        _ => return Err("usage: brindle-remote kill ID | kill --all".into()),
    };
    let Some(mut core) = Connection::open()? else {
        eprintln!("{NO_SERVER}");
        return Ok(());
    };
    let reply = core.request(|req| {
        ToCore::Kill(Kill {
            req,
            target: target.clone(),
        })
    })?;
    match reply {
        ToClient::Ok(_) => Ok(()),
        other => Err(unexpected(&other)),
    }
}

#[allow(
    clippy::wildcard_enum_match_arm,
    reason = "railway R3 exception: any reply but `Ok` is a failure `unexpected` reports"
)]
fn stop() -> Result<(), String> {
    let Some(mut core) = Connection::open()? else {
        eprintln!("{NO_SERVER}");
        return Ok(());
    };
    match core.request(|req| ToCore::Stop(Request { req }))? {
        ToClient::Ok(_) => Ok(()),
        other => Err(unexpected(&other)),
    }
}

fn status(json: bool) -> Result<(), String> {
    let Some(mut core) = Connection::open()? else {
        if json {
            println!("{}", serde_json::json!({ "running": false }));
        } else {
            println!("{NO_SERVER}");
        }
        return Ok(());
    };
    let reply = core.request(|req| ToCore::Status(Request { req }))?;
    let ToClient::ServerStatus(status) = reply else {
        return Err(unexpected(&reply));
    };
    if json {
        println!("{}", status_json(&status)?);
    } else {
        print!("{}", status_text(&status));
    }
    Ok(())
}

/// `status --json`: `SERVER_STATUS` without its `req`, and `running`.
fn status_json(status: &ServerStatus) -> Result<String, String> {
    let failed = |error: serde_json::Error| format!("can't write the status as JSON: {error}");
    let mut value = serde_json::to_value(status).map_err(failed)?;
    if let Value::Object(object) = &mut value {
        object.remove("req");
        object.insert("running".into(), Value::Bool(true));
    }
    serde_json::to_string_pretty(&value).map_err(failed)
}

fn status_text(status: &ServerStatus) -> String {
    let mut text = format!(
        "core: version {}, build {}, pid {}, up {}, {} client(s)\n\
         protocols: client {}, holder H{}\n",
        status.core_version,
        status.core_build,
        status.pid,
        uptime(status.uptime_secs),
        status.clients,
        status.protocols,
        status.holder_protocols
    );
    for holder in &status.holders {
        text.push_str(&format!(
            "holder: pid {}, build {}, H{}, {} session(s){}\n",
            holder.pid,
            holder.build,
            holder.protocol,
            holder.sessions,
            if holder.draining { ", draining" } else { "" }
        ));
    }
    text
}

fn uptime(secs: u64) -> String {
    match secs {
        0..60 => format!("{secs}s"),
        60..3600 => format!("{}m{:02}s", secs / 60, secs % 60),
        _ => format!("{}h{:02}m", secs / 3600, secs % 3600 / 60),
    }
}

#[allow(
    clippy::wildcard_enum_match_arm,
    reason = "railway R3 exception: an `Error` says its message, any other reply is named by its debug text"
)]
fn unexpected(reply: &ToClient) -> String {
    match reply {
        ToClient::Error(error) => error.message.clone(),
        other => format!("unexpected answer from the core: {other:?}"),
    }
}

/// A protocol 1 connection to the core, past its `WELCOME`.
struct Connection {
    stream: Stream,
    next_req: RequestId,
}

impl Connection {
    /// Connects and says `HELLO`; `None` when no core is listening, which
    /// is so when there is no server directory.
    #[allow(
        clippy::wildcard_enum_match_arm,
        reason = "railway R3 exception: any answer but `Welcome` is a failure `unexpected` reports"
    )]
    fn open() -> Result<Option<Self>, String> {
        let dir = dir::resolve_from_env()
            .map_err(|error| format!("can't find the server directory: {error}"))?;
        // Nothing there is no server; something there that can't be read as
        // a directory (a file) is an error, with the system's words for it.
        let unreadable =
            |error: io::Error| format!("can't read the server directory {}: {error}", dir.display());
        match std::fs::metadata(&dir) {
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(unreadable(error)),
        }
        std::fs::read_dir(&dir).map_err(unreadable)?;
        let socket = match Endpoints::of(&dir) {
            Ok(endpoints) => endpoints.core(),
            // Without the directory (which names the pipe on Windows), no
            // server runs there.
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(format!("can't use {}: {error}", dir.display())),
        };
        let stream = match listen::connect(&socket) {
            Ok(stream) => stream,
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
                ) =>
            {
                return Ok(None);
            }
            Err(error) => return Err(format!("can't connect to {}: {error}", socket.display())),
        };
        stream
            .set_read_timeout(Some(REPLY_LIMIT))
            .map_err(|error| format!("can't set a read limit on the core connection: {error}"))?;
        let mut connection = Self {
            stream,
            next_req: 1,
        };
        connection.send(&ToCore::Hello(Hello {
            min: client::PROTOCOLS.min,
            max: client::PROTOCOLS.max,
            client_version: format!("brindle-remote {}", env!("CARGO_PKG_VERSION")),
            client_token: cli_token(),
            ..Default::default()
        }))?;
        match connection.recv()? {
            ToClient::Welcome(_) => Ok(Some(connection)),
            other => Err(unexpected(&other)),
        }
    }

    fn send(&mut self, message: &ToCore) -> Result<(), String> {
        message
            .encode()
            .and_then(|frame| frame.write_to(&mut self.stream))
            .map_err(|error| format!("can't talk to the core: {error}"))
    }

    fn recv(&mut self) -> Result<ToClient, String> {
        match Frame::read_from_or_eof(&mut self.stream) {
            Ok(Some(frame)) => ToClient::decode(&frame)
                .map_err(|error| format!("can't read the core's answer: {error}")),
            Ok(None) => Err("the core closed the connection".into()),
            Err(error) => Err(format!("no answer from the core: {error}")),
        }
    }

    /// Sends a request and waits for its reply, skipping anything else.
    fn request(&mut self, message: impl FnOnce(RequestId) -> ToCore) -> Result<ToClient, String> {
        let req = self.next_req;
        self.next_req += 1;
        self.send(&message(req))?;
        loop {
            let reply = self.recv()?;
            #[allow(
                clippy::wildcard_enum_match_arm,
                reason = "railway R3 exception: the other replies carry no request id, so they never answer one"
            )]
            let matches = match &reply {
                ToClient::Ok(ok) => ok.req == req,
                ToClient::Error(error) => error.req == Some(req),
                ToClient::Sessions(sessions) => sessions.req == req,
                ToClient::ServerStatus(status) => status.req == req,
                _ => false,
            };
            if matches {
                return Ok(reply);
            }
        }
    }
}

/// A token no session is owned by, so the core gives this connection none.
fn cli_token() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("brindle-remote-cli-{}-{nanos}", std::process::id())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_lines() {
        let mut session = SessionInfo {
            session: 3,
            pid: 4242,
            attached: true,
            command: "htop -d 5".into(),
            cwd: Some("/home/u".into()),
            policy: client::Policy::Kill,
            cols: 80,
            rows: 24,
            title: "htop".into(),
            started: 1000,
            ..Default::default()
        };
        assert_eq!(
            list_line(&session, 1065),
            "3\t4242\tattached\t-\t-\tkill\t1m05s\thtop\thtop -d 5\t/home/u"
        );
        session.attached = false;
        session.owned = true;
        session.detached_secs = 30;
        assert_eq!(
            list_line(&session, 1065),
            "3\t4242\tdetached\towned\t30s\tkill\t1m05s\thtop\thtop -d 5\t/home/u"
        );
        session.owned = false;
        session.detached_secs = 0;
        session.policy = client::Policy::Detach;
        session.command.clear();
        session.cwd = None;
        session.title.clear();
        session.started = 0;
        assert_eq!(
            list_line(&session, 1065),
            "3\t4242\tdetached\tunowned\t0s\tdetach\t-\t-\t(login shell)\t-"
        );
    }

    /// An agent session shows its activity in the title's place, by the
    /// names `--json` gives it, whatever its title field holds.
    #[test]
    fn an_agent_sessions_line_shows_its_activity_as_its_title() {
        use client::{AgentActivity, AgentInfo};

        let mut session = SessionInfo {
            session: 7,
            pid: 99,
            attached: true,
            command: "agent --acp".into(),
            cwd: Some("/home/u/src".into()),
            started: 1000,
            agent: Some(AgentInfo {
                activity: AgentActivity::Blocked,
                name: Some("fake".into()),
                title: None,
                updated_at: None,
            }),
            ..Default::default()
        };
        assert_eq!(
            list_line(&session, 1005),
            "7\t99\tattached\t-\t-\tkill\t5s\tagent: blocked\tagent --acp\t/home/u/src"
        );
        for activity in [
            AgentActivity::Idle,
            AgentActivity::Working,
            AgentActivity::Blocked,
            AgentActivity::Done,
            AgentActivity::Error,
        ] {
            session.agent = Some(AgentInfo {
                activity,
                name: None,
                title: None,
                updated_at: None,
            });
            session.title = "ignored".into();
            let line = list_line(&session, 1005);
            let title = line.split('\t').nth(7).unwrap();
            let json = serde_json::to_value(activity).unwrap();
            assert_eq!(title, format!("agent: {}", json.as_str().unwrap()), "{activity:?}");
        }
        // A titled conversation follows its activity (`agents-session-info`
        // decision 7).
        session.agent = Some(AgentInfo {
            activity: AgentActivity::Done,
            name: Some("fake".into()),
            title: Some("Hello.txt file creation".into()),
            updated_at: Some("2026-11-28T19:05:19.463Z".into()),
        });
        assert_eq!(
            list_line(&session, 1005),
            "7\t99\tattached\t-\t-\tkill\t5s\tagent: done · Hello.txt file creation\tagent --acp\t/home/u/src"
        );
    }

    #[test]
    fn uptimes() {
        assert_eq!(uptime(5), "5s");
        assert_eq!(uptime(65), "1m05s");
        assert_eq!(uptime(7322), "2h02m");
    }

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|arg| arg.to_string()).collect()
    }

    /// A core with two holders, the second of another build and draining.
    fn server_status() -> ServerStatus {
        use brindle_remote_protocol::client::HolderStatus;
        use brindle_remote_protocol::version::VersionRange;

        ServerStatus {
            req: 7,
            core_version: "0.3.0".into(),
            core_build: "4f2a91".into(),
            protocols: VersionRange::new(1, 3),
            holder_protocols: VersionRange::new(1, 2),
            pid: 4242,
            uptime_secs: 65,
            clients: 2,
            holders: vec![
                HolderStatus {
                    pid: 10,
                    build: "4f2a91".into(),
                    protocol: 2,
                    sessions: 3,
                    draining: false,
                },
                HolderStatus {
                    pid: 11,
                    build: "0be1d7".into(),
                    protocol: 1,
                    sessions: 1,
                    draining: true,
                },
            ],
        }
    }

    /// `status`: the core's line, its protocols, and a line per holder,
    /// a draining one marked so.
    #[test]
    fn status_text_names_the_core_and_each_holder() {
        assert_eq!(
            status_text(&server_status()),
            "core: version 0.3.0, build 4f2a91, pid 4242, up 1m05s, 2 client(s)\n\
             protocols: client 1–3, holder H1–2\n\
             holder: pid 10, build 4f2a91, H2, 3 session(s)\n\
             holder: pid 11, build 0be1d7, H1, 1 session(s), draining\n"
        );
        let alone = ServerStatus {
            holders: Vec::new(),
            ..server_status()
        };
        assert_eq!(
            status_text(&alone),
            "core: version 0.3.0, build 4f2a91, pid 4242, up 1m05s, 2 client(s)\n\
             protocols: client 1–3, holder H1–2\n"
        );
    }

    /// `status --json`: `SERVER_STATUS` as it is, without its `req` and
    /// with `running`, which a missing server's `{"running":false}` has
    /// too.
    #[test]
    fn status_json_drops_the_request_and_adds_running() {
        let text = status_json(&server_status()).unwrap();
        let value: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value.get("req"), None);
        assert_eq!(value["running"], Value::Bool(true));
        assert_eq!(value["pid"], 4242);
        assert_eq!(value["holders"][1]["draining"], true);

        let mut expected = serde_json::to_value(server_status()).unwrap();
        let object = expected.as_object_mut().unwrap();
        object.remove("req");
        object.insert("running".into(), Value::Bool(true));
        assert_eq!(value, expected);
    }

    /// `list` and `status` take `--json` and nothing else.
    #[test]
    fn json_flag_takes_json_alone() {
        assert_eq!(json_flag("list", &args(&[])), Ok(false));
        assert_eq!(json_flag("list", &args(&["--json"])), Ok(true));
        let usage = Err("usage: brindle-remote status [--json]".to_string());
        for refused in [
            &["--yaml"][..],
            &["--json", "--json"],
            &["--json", "extra"],
            &["extra", "--json"],
            &["json"],
        ] {
            assert_eq!(json_flag("status", &args(refused)), usage, "{refused:?}");
        }
    }

    /// `stop` takes no arguments; any is refused with the usage.
    #[test]
    fn no_args_refuses_any_argument() {
        assert_eq!(no_args("stop", &[]), Ok(()));
        let refused = Err(format!("stop takes no arguments\n{USAGE}"));
        assert_eq!(no_args("stop", &args(&["now"])), refused);
        assert_eq!(no_args("stop", &args(&["--json"])), refused);
        assert_eq!(no_args("stop", &args(&[""])), refused);
    }

    /// An unexpected answer: an `ERROR` says its message, any other is
    /// named by its debug text.
    #[test]
    fn unexpected_answers_say_the_errors_message_or_name_the_answer() {
        let error = ToClient::Error(client::ErrorMessage {
            req: Some(1),
            session: None,
            message: "no session 9".into(),
            picture: None,
        });
        assert_eq!(unexpected(&error), "no session 9");
        assert_eq!(
            unexpected(&ToClient::Ok(Request { req: 3 })),
            "unexpected answer from the core: Ok(Request { req: 3 })"
        );
    }
}
