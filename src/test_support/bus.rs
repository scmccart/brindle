//! A private D-Bus bus for real-process tests: a `dbus-daemon` of the
//! test's own, so the user's own services are never reached. Its config
//! has no service directory, so nothing on it is started by activation,
//! unless the test asks for one ([`PrivateBus::start_activating`]) holding
//! only the test's own services.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use super::TempDir;
use super::capability::{Capability, skip};

const CONFIG: &str = r#"<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <listen>unix:dir=DIR</listen>
  <auth>EXTERNAL</auth>
  @SERVICES@
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
</busconfig>
"#;

/// A service the bus starts on the first call to its name: the name, and
/// the program the bus runs for it.
pub struct Activatable {
    pub name: &'static str,
    pub exec: PathBuf,
}

/// The bus and its directory, both gone when it is dropped.
pub struct PrivateBus {
    pub address: String,
    daemon: Child,
    pub dir: TempDir,
}

impl PrivateBus {
    /// A new bus, or `None` (with a note) when `dbus-daemon` can't run.
    pub fn start(name: &str) -> Option<Self> {
        Self::begin(TempDir::new(name), "")
    }

    /// A new bus that starts the services `services` gives, from the bus's
    /// directory, on the first call to their names; and no other.
    pub fn start_activating(name: &str, services: impl FnOnce(&Path) -> Vec<Activatable>) -> Option<Self> {
        let dir = TempDir::new(name);
        let service_dir = dir.join("services");
        std::fs::create_dir_all(&service_dir).expect("the bus's service directory");
        for service in services(&dir) {
            let file = format!("[D-BUS Service]\nName={}\nExec={}\n", service.name, service.exec.display());
            std::fs::write(service_dir.join(format!("{}.service", service.name)), file).expect("the service's file");
        }
        let element = format!("<servicedir>{}</servicedir>", service_dir.display());
        Self::begin(dir, &element)
    }

    fn begin(dir: TempDir, service_dir: &str) -> Option<Self> {
        let config = dir.join("bus.conf");
        let text = CONFIG.replace("DIR", &dir.to_string_lossy()).replace("@SERVICES@", service_dir);
        std::fs::write(&config, text).expect("the bus's config");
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
