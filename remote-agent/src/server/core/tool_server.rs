//! What the core tells an agent of Brindle's MCP server (OpenSpec change
//! `agents-mcp-server`, design decisions 3, 4 and 8): its name on this
//! host, its program, where this core listens, and a token for each start.
//!
//! - **The name** ends in 8 hexadecimal digits made once for a host and kept
//!   in [`NAME_FILE`], in the state directory beside the usage ledger, whose
//!   folder only the user can enter. A project's own configuration can't
//!   name a server the same without knowing them. A file that is damaged, or
//!   a link in its place, is made anew. When it can't be kept, this core has
//!   a name for its own life, and its log says why.
//! - **The program** is the core's own image, by its path when the core
//!   started. A start names no server when nothing is there any more.
//! - **The token** is 16 random bytes, given to the reducer before a step
//!   that may write a start (`fcis R2`), which uses it up when it does.
//!
//! Looking for the program is a disk access on the core's loop, so it is
//! done for those steps alone (`AgentSession::may_start`): a home directory
//! on a file server that is gone holds nobody up while no agent starts.

use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use brindle_remote_protocol::tools::ToolToken;

use super::log;
use crate::acp::reduce::{ToolServer, ToolSupply};
use crate::server::platform::lock::Lock;
use crate::server::platform::{files, store, sys};

/// The file with the digits that end the server's name, one line.
const NAME_FILE: &str = "mcp-server-name";
/// What two cores that start at once take before they make it.
const LOCK_FILE: &str = "mcp-server-name.lock";
const TEMPORARY_FILE: &str = "mcp-server-name.tmp";

/// How long a core waits for another to have made the name.
const LOCK_WAIT: Duration = Duration::from_secs(1);

/// How long the program counts as being there, or gone, once it was looked
/// for: many sessions may start at once, and a clear that waits for its
/// turn's end asks again with every line while the program is gone.
const THERE_FOR: Duration = Duration::from_secs(1);

/// The server this core offers its agents.
pub(super) struct Offer {
    server: Result<ToolServer, String>,
    /// When its program was last looked for, and whether it was there.
    there: Option<(Instant, bool)>,
    /// How often it was looked for, on the disk.
    #[cfg(test)]
    looks: usize,
}

impl Offer {
    /// The server of a core that listens at `endpoint`, its name kept in
    /// `folder`, or made for this core alone without one.
    pub(super) fn open(endpoint: &Path, folder: Option<(&Path, Checked)>) -> Self {
        let text = |path: &Path, what: &str| path.to_str().map(str::to_owned).ok_or_else(|| format!("{what} isn't UTF-8"));
        let server = (|| {
            let command = std::env::current_exe().map_err(|error| format!("can't tell the core's own program: {error}"))?;
            Ok(ToolServer {
                name: format!("brindle-{}", digits(folder)?),
                command: text(&command, "the path of the core's program")?,
                endpoint: text(endpoint, "where the core listens")?,
            })
        })();
        if let Err(why) = &server {
            log!("agents aren't given Brindle's MCP server: {why}");
        }
        Self::of(server)
    }

    fn of(server: Result<ToolServer, String>) -> Self {
        Self {
            server,
            there: None,
            #[cfg(test)]
            looks: 0,
        }
    }

    /// No server.
    pub(super) fn none() -> Self {
        Self::of(Err("none is offered".into()))
    }

    /// The server with a fresh token, for one start; none when there is
    /// nothing to give, which the start's conversation says.
    pub(super) fn supply(&mut self, now: Instant) -> Option<ToolSupply> {
        let server = self.server.as_ref().ok()?;
        let looked = self.there.filter(|(at, _)| now.saturating_duration_since(*at) < THERE_FOR);
        let there = match looked {
            Some((_, there)) => there,
            None => {
                #[cfg(test)]
                {
                    self.looks += 1;
                }
                let there = Path::new(&server.command).is_file();
                if !there && self.there.is_none_or(|(_, before)| before) {
                    log!("Brindle's MCP server isn't given to agents: {} is gone", server.command);
                }
                self.there = Some((now, there));
                there
            }
        };
        if !there {
            return None;
        }
        let token = ToolToken::new(sys::random_bytes()?);
        Some(ToolSupply { server: server.clone(), token })
    }
}

/// Whether a folder is known to be the user's alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Checked {
    /// The server directory, checked when the core started.
    Yes,
    /// The state directory, made or checked before anything is written.
    No,
}

/// The digits kept in `folder`, or made for this core alone.
fn digits(folder: Option<(&Path, Checked)>) -> Result<String, String> {
    let kept = match folder {
        Some((folder, checked)) => kept(folder, checked).map_err(|error| format!("{}: {error}", folder.display())),
        None => Err("this host has no state directory".into()),
    };
    kept.or_else(|why| {
        log!("the name of Brindle's MCP server isn't kept, and changes with each core: {why}");
        fresh().map_err(|error| error.to_string())
    })
}

fn fresh() -> io::Result<String> {
    let random = sys::random_bytes::<4>().ok_or_else(|| io::Error::other("the system gives no random numbers"))?;
    Ok(random.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// The digits in [`NAME_FILE`], made now unless they are there. Two cores
/// at once get the same: one makes them while it holds the lock, and the
/// other reads them.
fn kept(folder: &Path, checked: Checked) -> io::Result<String> {
    if checked == Checked::No {
        store::make_private(folder)?;
    }
    let path = folder.join(NAME_FILE);
    if let Some(digits) = read(&path) {
        return Ok(digits);
    }
    let lock = folder.join(LOCK_FILE);
    let until = Instant::now() + LOCK_WAIT;
    let _held = loop {
        if let Some(held) = Lock::create(&lock)? {
            break held;
        }
        if Instant::now() >= until {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "another core holds the name's lock"));
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    if let Some(digits) = read(&path) {
        return Ok(digits);
    }
    let digits = fresh()?;
    let temporary: PathBuf = folder.join(TEMPORARY_FILE);
    store::remove(&temporary)?;
    store::write_new(&temporary, format!("{digits}\n").as_bytes())?;
    // Over whatever is there: a link itself, never what it leads to.
    fs::rename(&temporary, &path)?;
    Ok(digits)
}

/// The digits in the file `path`; none when it isn't there, isn't a plain
/// file, or holds anything else.
fn read(path: &Path) -> Option<String> {
    let mut text = Vec::new();
    files::open_regular(path).ok()?.take(16).read_to_end(&mut text).ok()?;
    parse(&text)
}

/// The digits of a name file: 8 lower-case hexadecimal ones and a line end.
fn parse(text: &[u8]) -> Option<String> {
    let digits = text.strip_suffix(b"\n")?;
    let hexadecimal = digits.iter().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));
    (digits.len() == 8 && hexadecimal).then(|| digits.iter().map(|byte| char::from(*byte)).collect())
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::SessionId;
    use brindle_remote_protocol::holder::{HeldSession, SessionMeta, SpawnMode};
    use brindle_remote_protocol::serde_json::{Value, json};

    use super::*;
    use crate::acp::checkpoint;
    use crate::acp::reduce::{self, AgentSession, Command, Input};
    use crate::server::core::Core;
    use crate::server::core::agents::Agent;
    use crate::server::core::sessions::Session;
    use crate::server::core::tests::core_as;
    use crate::server::dir::tests::TempDir;
    use crate::server::event_loop::Loop;
    use crate::server::platform::listen::Identity;
    use crate::server::platform;

    fn is_digits(text: &str) -> bool {
        parse(format!("{text}\n").as_bytes()).as_deref() == Some(text)
    }

    #[test]
    fn a_name_file_is_eight_digits_and_a_line_end() {
        assert_eq!(parse(b"3f9c2a1b\n").as_deref(), Some("3f9c2a1b"));
        for damaged in [&b""[..], b"\n", b"3f9c2a1b", b"3f9c2a1\n", b"3f9c2a1b0\n", b"3F9C2A1B\n", b"3f9c2a1b\n\n", b"3f9c 2a1\n", b"\xff\xff\xff\xff\xff\xff\xff\xff\n"] {
            assert_eq!(parse(damaged), None, "{damaged:?}");
        }
    }

    /// Task 4.5: made once, the same for every core after, and another on
    /// another host.
    #[test]
    fn the_name_is_made_once_for_a_host() {
        let temp = TempDir::new("mcp-name");
        let state = temp.0.join("state").join("brindle");
        let digits = kept(&state, Checked::No).unwrap();
        assert!(is_digits(&digits), "{digits}");
        assert_eq!(kept(&state, Checked::No).unwrap(), digits);
        assert_eq!(fs::read_to_string(state.join(NAME_FILE)).unwrap(), format!("{digits}\n"));
        assert!(!state.join(TEMPORARY_FILE).exists());
        assert_ne!(kept(&temp.0.join("other"), Checked::No).unwrap(), digits);
    }

    #[test]
    fn a_damaged_name_is_made_anew_and_then_kept() {
        let temp = TempDir::new("mcp-name-damaged");
        let path = temp.0.join(NAME_FILE);
        for damaged in ["", "not digits", "3f9c2a1b3f9c2a1b3f9c2a1b\n"] {
            fs::write(&path, damaged).unwrap();
            // A write a core didn't finish, too.
            fs::write(temp.0.join(TEMPORARY_FILE), "3f").unwrap();
            let digits = kept(&temp.0, Checked::Yes).unwrap();
            assert!(is_digits(&digits), "{digits}");
            assert_eq!(kept(&temp.0, Checked::Yes).unwrap(), digits);
        }
    }

    /// Something in its place that isn't a file: the core has a name all the
    /// same, for its own life.
    #[test]
    fn a_name_that_cant_be_kept_is_this_cores_alone() {
        let temp = TempDir::new("mcp-name-folder");
        fs::create_dir_all(temp.0.join(NAME_FILE).join("in it")).unwrap();
        assert!(kept(&temp.0, Checked::Yes).is_err());
        for folder in [Some((temp.0.as_path(), Checked::Yes)), None] {
            let name = digits(folder).unwrap();
            assert!(is_digits(&name), "{name}");
        }
    }

    /// Two cores that start at once get one name.
    #[test]
    fn cores_that_start_at_once_get_the_same_name() {
        let temp = TempDir::new("mcp-name-race");
        for round in 0..20 {
            let folder = temp.0.join(round.to_string());
            fs::create_dir(&folder).unwrap();
            let names: Vec<String> = std::thread::scope(|scope| {
                let cores: Vec<_> = (0..4).map(|_| scope.spawn(|| kept(&folder, Checked::Yes).unwrap())).collect();
                cores.into_iter().map(|core| core.join().unwrap()).collect()
            });
            assert!(names.iter().all(|name| *name == names[0]), "{names:?}");
        }
    }

    /// A name's lock that another process keeps holds the core up for a
    /// second at most.
    #[test]
    fn a_held_lock_is_waited_for_a_moment_only() {
        let temp = TempDir::new("mcp-name-held");
        let _held = Lock::create(&temp.0.join(LOCK_FILE)).unwrap().unwrap();
        assert_eq!(kept(&temp.0, Checked::Yes).unwrap_err().kind(), io::ErrorKind::TimedOut);
    }

    #[cfg(unix)]
    #[test]
    fn the_name_is_the_users_alone_and_a_link_is_replaced_not_followed() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let temp = TempDir::new("mcp-name-link");
        let state = temp.0.join("state");
        kept(&state, Checked::No).unwrap();
        let mode = |path: &Path| fs::symlink_metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!((mode(&state), mode(&state.join(NAME_FILE))), (0o700, 0o600));
        // A link to a name somebody else knows.
        let known = temp.0.join("known");
        fs::write(&known, "00000000\n").unwrap();
        fs::remove_file(state.join(NAME_FILE)).unwrap();
        symlink(&known, state.join(NAME_FILE)).unwrap();
        symlink(&known, state.join(TEMPORARY_FILE)).unwrap();
        let digits = kept(&state, Checked::No).unwrap();
        assert_ne!(digits, "00000000");
        assert_eq!(fs::read_to_string(&known).unwrap(), "00000000\n", "what it leads to is as it was");
        assert!(fs::symlink_metadata(state.join(NAME_FILE)).unwrap().is_file());
        // A pipe isn't waited for.
        fs::remove_file(state.join(NAME_FILE)).unwrap();
        let made = std::process::Command::new("mkfifo").arg(state.join(NAME_FILE)).status().unwrap();
        assert!(made.success() && is_digits(&kept(&state, Checked::No).unwrap()));
        // A folder that others can enter isn't used.
        fs::set_permissions(&state, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(kept(&state, Checked::No).unwrap_err().kind(), io::ErrorKind::PermissionDenied);
    }

    /// The Windows half: the folder's own access list is the file's.
    #[cfg(windows)]
    #[test]
    fn a_junction_or_a_link_in_its_place_isnt_followed() {
        let temp = TempDir::new("mcp-name-link");
        let elsewhere = temp.0.join("elsewhere");
        fs::create_dir(&elsewhere).unwrap();
        fs::write(elsewhere.join("known"), "00000000\n").unwrap();
        let link = temp.0.join(NAME_FILE);
        // Making a link to a file needs a privilege that not every user has.
        if std::os::windows::fs::symlink_file(elsewhere.join("known"), &link).is_ok() {
            assert_ne!(kept(&temp.0, Checked::Yes).unwrap(), "00000000");
            assert_eq!(fs::read_to_string(elsewhere.join("known")).unwrap(), "00000000\n");
        }
    }

    /// `process R8`: the core's loop looks for the program only for a start.
    /// A session that is as busy as it gets has none looked for, and a clear
    /// that waits for its turn's end has one, whatever the agent says until
    /// then.
    #[test]
    fn a_busy_session_never_has_its_program_looked_for() {
        const SESSION: SessionId = 3;
        let temp = TempDir::new("mcp-looks");
        let mut acp = AgentSession::new("/w".into(), "test".into(), platform::DIRECTORY_STYLE);
        acp.set_tools(true);
        reduce::greeted(&mut acp, json!({"protocolVersion": 1}), Instant::now());
        reduce::step(&mut acp, Input::Stdout(answer(2, json!({"sessionId": "s1"})).as_bytes()), Instant::now());
        let held = HeldSession {
            session: SESSION,
            pid: 42,
            cols: 0,
            rows: 0,
            exit: None,
            meta: SessionMeta { cwd: Some("/w".into()), ..SessionMeta::default() }.to_value(),
            truncated: false,
            mode: SpawnMode::Pipes,
        };
        let (mut session, _) = Session::adopted(7, held, Instant::now()).unwrap();
        let agent = session.agent().unwrap();
        *agent = Agent::adopting();
        agent.checkpoint_read(&checkpoint::encode(&acp).unwrap().bytes);
        let mut core = core_as(&temp, Identity::own());
        core.offer = Offer::open(Path::new("/run/core.sock"), Some((&temp.0, Checked::Yes)));
        core.sessions.insert(SESSION, session);
        core.agent_adopted(SESSION, false, b"");

        let busy = |core: &mut Core<Loop>| {
            for n in 0..200 {
                let update = json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": format!("{n} ")}});
                let line = json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s1", "update": update}});
                core.agent_step(SESSION, Input::Stdout(format!("{line}\n").as_bytes()));
            }
            core.agent_step(SESSION, Input::Tick);
        };
        core.agent_step(SESSION, Input::Command(Command::prompt("go")));
        busy(&mut core);
        core.agent_step(SESSION, Input::Stdout(answer(3, json!({"stopReason": "end_turn"})).as_bytes()));
        core.agent_step(SESSION, Input::Command(Command::prompt("go on")));
        assert_eq!(core.offer.looks, 0);

        let start = |core: &Core<Loop>| {
            let acp = core.sessions[&SESSION].agent_ref().and_then(|agent| agent.acp()).unwrap();
            acp.tools().now().is_some()
        };
        assert_eq!(core.agent_step(SESSION, Input::Command(Command::Clear)), Some(Ok(())));
        busy(&mut core);
        core.agent_step(SESSION, Input::Stdout(answer(4, json!({"stopReason": "cancelled"})).as_bytes()));
        assert!(!start(&core), "its session/new is out");
        core.agent_step(SESSION, Input::Stdout(answer(5, json!({"sessionId": "s2"})).as_bytes()));
        assert!(start(&core), "it named the server");
        busy(&mut core);
        assert_eq!(core.offer.looks, 1);
    }

    /// The agent's answer `result` to request `id`, as a line.
    fn answer(id: u64, result: Value) -> String {
        format!("{}\n", json!({"jsonrpc": "2.0", "id": id, "result": result}))
    }

    /// A start names no server once the program is gone, and does again
    /// when it is back; each token is another.
    #[test]
    fn a_program_that_is_gone_isnt_offered() {
        let temp = TempDir::new("mcp-offer");
        let mut offer = Offer::open(Path::new("/run/core.sock"), Some((&temp.0, Checked::Yes)));
        let now = Instant::now();
        let first = offer.supply(now).unwrap();
        assert!(first.server.name.starts_with("brindle-") && first.server.name.len() == 16, "{}", first.server.name);
        assert_eq!(first.server.endpoint, "/run/core.sock");
        assert_eq!(Path::new(&first.server.command), std::env::current_exe().unwrap());
        assert_ne!(first.token, offer.supply(now).unwrap().token);
        let program = temp.0.join("helper");
        fs::write(&program, "x").unwrap();
        offer.server.as_mut().unwrap().command = program.to_str().unwrap().to_owned();
        let later = now + THERE_FOR;
        assert!(offer.supply(later).is_some());
        fs::remove_file(&program).unwrap();
        assert!(offer.supply(later + THERE_FOR).is_none());
        fs::write(&program, "x").unwrap();
        assert!(offer.supply(later + 2 * THERE_FOR).is_some());
        assert!(Offer::none().supply(now).is_none());
    }
}
