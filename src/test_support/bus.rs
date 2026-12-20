//! A private D-Bus bus for real-process tests: a `dbus-daemon` of the
//! test's own, from a config with no service directories, so nothing on it
//! is started by activation and the user's own services are never reached.

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};

use super::TempDir;
use super::capability::{Capability, skip};

const CONFIG: &str = r#"<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <listen>unix:dir=DIR</listen>
  <auth>EXTERNAL</auth>
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
</busconfig>
"#;

/// The bus and its directory, both gone when it is dropped.
pub struct PrivateBus {
    pub address: String,
    daemon: Child,
    pub dir: TempDir,
}

impl PrivateBus {
    /// A new bus, or `None` (with a note) when `dbus-daemon` can't run.
    pub fn start(name: &str) -> Option<Self> {
        let dir = TempDir::new(name);
        let config = dir.join("bus.conf");
        std::fs::write(&config, CONFIG.replace("DIR", &dir.to_string_lossy())).expect("the bus's config");
        let spawned = Command::new("dbus-daemon")
            .arg(format!("--config-file={}", config.display()))
            .args(["--nofork", "--print-address=1"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn();
        let Ok(mut daemon) = spawned else {
            skip(Capability::SecretService, "needs dbus-daemon");
            return None;
        };
        let mut line = String::new();
        BufReader::new(daemon.stdout.take().expect("its stdout")).read_line(&mut line).expect("its address");
        Some(Self { address: line.trim().to_string(), daemon, dir })
    }
}

impl Drop for PrivateBus {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
    }
}
