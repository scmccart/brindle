//! Stand-ins for terminal servers. [`FakeCore`] is this machine's, keeping a
//! usage ledger a test writes: for what no core built from this tree
//! answers, such as an older one's ledger. [`FakeRemote`] is a remote's,
//! for a window whose palettes ask it about directories. Everything else
//! they are asked goes unanswered.

use std::sync::Arc;

use brindle_remote_protocol::Frame;
use brindle_remote_protocol::client::{self, Dirs, FindDirs, ToClient, ToCore, Usage, UsageLedger, Welcome};

use super::connection::fake::{self, Far, Plan};
use super::sys::Listener;
use super::{CONNECTIONS, Connection, Endpoint, Host, Key, LocalServer};
use crate::server::ServerHelper;
use crate::test_support::TempDir;

/// A remote's terminal server behind the process's own connection to it,
/// which no program or network makes: the connection waits for its link
/// until [`FakeRemote::answers`].
pub struct FakeRemote {
    plan: Plan,
    _connection: Arc<Connection>,
}

impl FakeRemote {
    /// The connection to `host`, a remote whose name no other test uses
    /// (the process keeps one connection per remote).
    pub fn at(host: &Host) -> Self {
        let Host::Remote { name, target } = host else { panic!("{host:?} isn't a remote") };
        let (dial, plan) = fake::dialer(&host.name());
        let made = CONNECTIONS.get(&Key::remote(name, target), || Connection::relay(dial, "fake-remote", fake::quick()));
        Self { plan, _connection: made.expect("a connection") }
    }

    /// The server is reached now: it says its home directory is `home`, and
    /// answers each directory lookup with what `find` gives for it. What it
    /// gives back is the link's far end, which lives as long as the test
    /// holds it.
    pub fn answers(&self, home: Option<&str>, find: impl Fn(&FindDirs) -> Dirs + Send + 'static) -> Far {
        let welcome = Welcome { protocol: 4, find_dirs: true, home: home.map(str::to_string), ..fake::welcome() };
        let (link, far) = fake::link_welcoming(fake::relay_host(&[]), welcome, move |message, out| {
            if let ToCore::FindDirs(asked) = message {
                out.send(ToClient::Dirs(Dirs { req: asked.req, ..find(asked) }));
            }
        });
        self.plan.link(link);
        far
    }
}

/// The stand-in's server directory, and a file in the helper's place:
/// Brindle looks for one before it connects, and keeps the core that runs
/// when it can't read the helper's build.
pub struct FakeCore {
    temp: TempDir,
}

impl FakeCore {
    /// Listens in a fresh directory, and answers each `USAGE` of its one
    /// client with what `ledger` gives for it, until that client is gone.
    pub fn keeping(tag: &str, ledger: impl Fn(&Usage) -> UsageLedger + Send + 'static) -> Self {
        let temp = TempDir::new(tag);
        let dir = temp.join("server");
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(temp.join(if cfg!(windows) { "brindle-remote.exe" } else { "brindle-remote" }), "").unwrap();
        let listener = Listener::bind(&dir);
        std::thread::spawn(move || {
            let mut stream = listener.accept();
            let frame = Frame::read_from(&mut stream).unwrap();
            let ToCore::Hello(hello) = ToCore::decode(&frame).unwrap() else { panic!("not HELLO") };
            let welcome = Welcome {
                protocol: client::answer_hello(&hello, client::PROTOCOLS).unwrap(),
                core_version: "0.0.0".into(),
                core_build: "older".into(),
                pid: std::process::id(),
                holder_protocols: Vec::new(),
                find_files: false,
                find_dirs: false,
                clear: false,
                usage: true,
                manage: false,
                background: false,
                quota: false,
                git: false,
                home: None,
                send_now: false,
                paced: false,
                small_pictures: false,
                remote: false,
                rules: false,
            };
            ToClient::Welcome(welcome).encode().unwrap().write_to(&mut stream).unwrap();
            while let Ok(Some(frame)) = Frame::read_from_or_eof(&mut stream) {
                let ToCore::Usage(asked) = ToCore::decode(&frame).unwrap() else { continue };
                let answer = UsageLedger { req: asked.req, ..ledger(&asked) };
                if ToClient::UsageLedger(answer).encode().unwrap().write_to(&mut stream).is_err() {
                    return;
                }
            }
        });
        Self { temp }
    }

    /// This server as `main` would hand it to a window.
    pub fn local_server(&self) -> LocalServer {
        let endpoint = Endpoint::at(self.temp.join("brindle-remote"), self.temp.join("server"));
        LocalServer::serving(&endpoint, ServerHelper::beside(&self.temp, None))
    }
}
