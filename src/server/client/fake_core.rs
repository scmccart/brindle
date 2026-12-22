//! A stand-in for this machine's terminal server that keeps a usage ledger
//! a test writes: for what no core built from this tree answers, such as an
//! older one's ledger. Everything else it is asked goes unanswered.

use brindle_remote_protocol::Frame;
use brindle_remote_protocol::client::{self, ToClient, ToCore, Usage, UsageLedger, Welcome};

use super::sys::Listener;
use super::{Endpoint, LocalServer};
use crate::server::ServerHelper;
use crate::test_support::TempDir;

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
