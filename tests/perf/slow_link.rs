//! `remote-latency-upload` and `remote-latency-upload-idle` (OpenSpec change
//! `remotes-pace-transfers`, design.md decision 10): a remote shell's key
//! echo over a slow link, while a prompt with 40 MiB of attachments goes to
//! an agent on the same remote, and without them.
//!
//! The remote is this machine. A stand-in `ssh` on the case's `PATH` runs
//! what Brindle gives it here, the relay behind [`run`]: this same binary
//! (`--slow-link`), a pipe that carries [`RATE`] bits a second with half of
//! [`TRIP`] each way. Real `ssh` takes in 2 MiB that the far end hasn't
//! read, and this pipe 256 KiB, so an unpaced upload does more harm over a
//! real one. Numbers only (`testing R14`).

use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use crate::agent::{prompt_recorded, script, wait_gave_up};
use crate::cases::spawn_env;
use crate::common::fake_agent;
use crate::{Ctx, Measured, Result, ensure};

/// The link's bits a second, each way.
const RATE: u64 = 10_000_000;
/// There and back.
const TRIP: Duration = Duration::from_millis(40);
/// The bytes a way holds that haven't gone out, as a socket's buffer does.
const HELD: usize = 256 * 1024;

/// The keys timed: fewer than go by while the attachments are sent, also
/// when each waits most of a second.
const SAMPLES: usize = 30;
/// A prompt's attachments, the first an image, and each one's length: as
/// much as a prompt takes.
const ATTACHMENTS: usize = 8;
const ATTACHED_BYTES: usize = 5 * 1024 * 1024;

/// The option that makes this binary the slow link, followed by the command
/// for `sh`.
pub const OPTION: &str = "--slow-link";

/// When `bytes` have gone out at `rate` bits a second, behind what goes out
/// until `free`.
fn gone(free: Instant, now: Instant, bytes: usize, rate: u64) -> Instant {
    free.max(now) + Duration::from_nanos(bytes as u64 * 8 * 1_000_000_000 / rate)
}

/// Copies `from` to `to` as one way of the link does, on threads of its
/// own, until `from` ends; the handle ends once all of it arrived.
fn way(mut from: impl Read + Send + 'static, mut to: impl Write + Send + 'static) -> std::thread::JoinHandle<()> {
    let held = Arc::new((Mutex::new(0_usize), Condvar::new()));
    let (queue, queued) = mpsc::channel::<Vec<u8>>();
    let (wire, arriving) = mpsc::channel::<(Instant, Vec<u8>)>();
    let room = held.clone();
    std::thread::spawn(move || {
        let mut chunk = vec![0; 4096];
        while let Ok(n @ 1..) = from.read(&mut chunk) {
            let mut held = room.1.wait_while(room.0.lock().expect("held"), |held| *held + n > HELD).expect("held");
            *held += n;
            drop(held);
            if queue.send(chunk[..n].to_vec()).is_err() {
                return;
            }
        }
    });
    std::thread::spawn(move || {
        let mut free = Instant::now();
        for chunk in queued {
            free = gone(free, Instant::now(), chunk.len(), RATE);
            std::thread::sleep(free.saturating_duration_since(Instant::now()));
            *held.0.lock().expect("held") -= chunk.len();
            held.1.notify_one();
            if wire.send((free + TRIP / 2, chunk)).is_err() {
                return;
            }
        }
    });
    std::thread::spawn(move || {
        for (due, chunk) in arriving {
            std::thread::sleep(due.saturating_duration_since(Instant::now()));
            if to.write_all(&chunk).and_then(|()| to.flush()).is_err() {
                return;
            }
        }
    })
}

/// Runs `command` in `sh` at the far end of the link, whose near end is this
/// process's stdin and stdout: the exit code is the command's.
pub fn run(command: &str) -> i32 {
    let started = Command::new("sh").args(["-c", command]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn();
    let mut child = match started {
        Ok(child) => child,
        Err(error) => {
            eprintln!("the slow link can't run sh: {error}");
            return 1;
        }
    };
    let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else { return 1 };
    way(std::io::stdin(), stdin);
    way(stdout, std::io::stdout()).join().ok();
    child.wait().ok().and_then(|status| status.code()).unwrap_or(1)
}

/// The stand-in `ssh`: the last argument is what the remote's shell runs,
/// in a home directory of the case's own. The relay goes through the slow
/// link `link`, and the helper's upload before it doesn't.
fn stand_in(link: &Path, home: &Path) -> String {
    format!(
        "#!/bin/sh\nfor last do :; done\nexport HOME='{home}' SHELL=/bin/sh\ncd \"$HOME\"\n\
         case \"$last\" in\n*' relay '*) exec '{link}' {OPTION} \"$last\" ;;\nesac\nexec sh -c \"$last\"\n",
        home = home.display(),
        link = link.display(),
    )
}

/// The config: the suite's settings, and a shell and the fake agent `agent`
/// playing `script`, both on the remote `far`. The split asks for no
/// directory.
fn config(agent: &Path, script: &Path) -> String {
    format!(
        "{}\n[remotes.far]\ntype = \"ssh\"\nhost = \"far\"\n\
         \n[[profiles]]\nname = \"Far\"\ncommand = \"bash\"\nargs = [\"--norc\", \"--noprofile\"]\nremote = \"far\"\n\
         \n[[profiles]]\nname = \"Fake\"\ntype = \"agent\"\ncommand = '{}'\nargs = ['{}']\nremote = \"far\"\nask_cwd = false\n",
        crate::cases::CONFIG,
        agent.display(),
        script.display()
    )
}

/// Brindle's arguments: a remote shell, the agent split beside it, a prompt
/// with the files `attached`, then focus back in the shell and the bench.
fn arguments(attached: &[String], log: &str) -> Vec<String> {
    let mut args: Vec<String> =
        ["terminal", "Far", "--no-restore", "--step-interval", "0.5", "--action", "split_agent_right", "--wait-for", "--- prompt status=ready"]
            .map(String::from)
            .to_vec();
    args.extend(attached.iter().flat_map(|path| ["--attach-file".to_string(), path.clone()]));
    args.extend(["--send", "look", "--key", "enter", "--action", "focus_zone_left", "--latency-log", log].map(String::from));
    args.extend(["--latency-bench".to_string(), SAMPLES.to_string()]);
    args
}

/// Attachment `n`: an image by its first bytes, or text.
fn attachment(n: usize) -> Vec<u8> {
    let mut bytes: Vec<u8> = (0..ATTACHED_BYTES).map(|at| b'a' + (at % 23) as u8).collect();
    if n == 0 {
        bytes[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
    }
    bytes
}

fn latency(ctx: &Ctx, attachments: usize) -> Result<Measured> {
    let agent = fake_agent::find(&ctx.default_bin);
    if let Err(why) = fake_agent::check(&agent, &ctx.default_bin) {
        return Ok(Measured::Skip(why));
    }
    let failed = |what: &str, error: std::io::Error| format!("{what}: {error}");
    let (bin, home) = (ctx.dir.join("bin"), ctx.dir.join("home"));
    for dir in [&bin, &home] {
        std::fs::create_dir_all(dir).map_err(|e| failed("creating a directory", e))?;
    }
    let ssh = bin.join("ssh");
    let link = std::env::current_exe().map_err(|e| failed("finding this binary", e))?;
    std::fs::write(&ssh, stand_in(&link, &home)).map_err(|e| failed("writing the stand-in ssh", e))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&ssh, std::fs::Permissions::from_mode(0o755)).map_err(|e| failed("the stand-in ssh", e))?;
    }
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default());

    let mut attached = Vec::new();
    for n in 0..attachments {
        let file = ctx.dir.join(if n == 0 { "shot.png".into() } else { format!("log-{n}.txt") });
        std::fs::write(&file, attachment(n)).map_err(|e| failed("writing an attachment", e))?;
        attached.push(file.display().to_string());
    }
    let (record, gate, script_path) = (ctx.dir.join("agent.jsonl"), ctx.dir.join("agent.gate"), ctx.dir.join("agent.script"));
    std::fs::write(&gate, b"").map_err(|e| failed("opening the gate", e))?;
    std::fs::write(&script_path, script(&record, &gate, &["Seen."])).map_err(|e| failed("writing the script", e))?;

    let log = ctx.dir.join("latency.jsonl");
    let args = arguments(&attached, log.to_str().ok_or("a non-UTF-8 path")?);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let child = spawn_env(ctx, "brindle", &config(&agent.path, &script_path), &args, &[("PATH", &path)])?;
    let limit = Duration::from_secs(120) + Duration::from_millis(1050) * (SAMPLES as u32 + 10);
    let stdout = crate::cases::wait(child, "brindle", limit)?;
    // Read as Brindle exits, the bench's end: the prompt goes to the agent
    // once all its attachments are there.
    let sent = std::fs::read_to_string(&record).is_ok_and(|text| prompt_recorded(&text));
    for file in &attached {
        std::fs::remove_file(file).ok();
    }
    ctx.save("brindle.out", &stdout);
    let said = std::fs::read_to_string(ctx.dir.join("brindle.log")).unwrap_or_default();
    ensure!(!wait_gave_up(&said), "the agent on the stand-in remote was never ready; see brindle.log");
    let mut result = crate::report::parse_latency(&stdout).map_err(|e| format!("{e}; see brindle.log"))?;
    ensure!(result.samples == SAMPLES as u64, "{} samples, expected {SAMPLES}", result.samples);
    if attachments > 0 {
        if sent {
            println!("         the attachments were sent before the bench ended: part of it ran beside none");
        }
        result.stream_outlasted = Some(!sent);
    }
    Ok(Measured::Latency(result))
}

pub fn latency_upload(ctx: &Ctx) -> Result<Measured> {
    latency(ctx, ATTACHMENTS)
}

pub fn latency_idle(ctx: &Ctx) -> Result<Measured> {
    latency(ctx, 0)
}

/// The link's arithmetic, and that it carries what it is given and gives the
/// far command's exit code (`--self-test`).
pub fn self_test() -> Result {
    let now = Instant::now();
    let ms = Duration::from_millis;
    ensure!(gone(now, now, 1250, 10_000_000) == now + ms(1), "1,250 bytes take 1 ms at 10 Mbit/s");
    ensure!(gone(now + ms(5), now, 1250, 10_000_000) == now + ms(6), "they wait for those before them");
    ensure!(gone(now, now + ms(5), 1250, 10_000_000) == now + ms(6), "an idle link starts at once");
    let each = (0..100).fold(now, |free, _| gone(free, now, 4096, RATE));
    ensure!(each == gone(now, now, 409_600, RATE), "in pieces or whole, they take as long");

    let script = stand_in(Path::new("/t/perf"), Path::new("/case/home"));
    ensure!(script.contains("exec '/t/perf' --slow-link \"$last\""), "{script}");
    let args = arguments(&["/case/shot.png".into()], "/case/l.jsonl");
    let at = |word: &str| args.iter().position(|arg| arg == word).ok_or(format!("no {word}: {args:?}"));
    ensure!(at("--wait-for")? < at("--attach-file")? && at("--attach-file")? < at("enter")? && at("enter")? < at("focus_zone_left")?, "{args:?}");
    ensure!(attachment(0).starts_with(b"\x89PNG") && attachment(1).is_ascii() && attachment(1).len() == ATTACHED_BYTES, "the attachments");
    Ok(())
}
