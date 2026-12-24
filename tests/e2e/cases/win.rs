//! Windows cases: local tabs in the case's own terminal server, on its
//! holder's pseudoconsoles. They run PowerShell or cmd, and check the
//! screen dump, Brindle's and the holder's logs, the notification log and
//! the console host process.

use std::io::Read as _;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use super::local_server;
use crate::brindle::{Dump, Run, Stdin};
use crate::common::server::{Isolation, isolate};
use crate::switches::TestSwitch;
use crate::{Case, Ctx, Outcome, Result, ensure, winproc};

pub fn all() -> Vec<Case> {
    let display = Case::display;
    vec![
        display("windows-close-mid-output", close_mid_output),
        display("windows-flood-responsive", flood_responsive),
        display("windows-pwsh-integration", pwsh_integration),
        display("windows-pwsh-line", pwsh_line),
        display("windows-dump-when", dump_when),
        // A user variable written to the registry after Brindle launched
        // reaches the next tab (`windows-env-from-registry`).
        display("windows-env-from-registry", env_from_registry),
        display("windows-caption", caption),
        // A start waits while the base environment can't be read, until
        // Check again reads it (`windows-env-from-registry`, decision 4).
        Case::needing("base-env-check-again", &[TestSwitch::BaseEnv], super::base_env::check_again),
        display("clipboard-copy-to-app", super::clipboard::copy_to_app),
        display("clipboard-paste-from-app", super::clipboard::paste_from_app),
        display("clipboard-osc52-to-app", super::clipboard::osc52_to_app),
        display("clipboard-image-pastes-nothing", super::clipboard::image_pastes_nothing),
        display("clipboard-multiline-line-ends", super::clipboard::multiline_line_ends),
        display("local-server-close-window", local_server::close_window),
        display("local-server-reattach-quit", local_server::reattach_quit),
        display("local-server-reattach-crash", local_server::reattach_crash),
        display("local-server-reattach-killed", local_server::reattach_killed),
        display("local-server-reattach-inactive", local_server::reattach_inactive),
        display("local-server-reattach-closed-tab", local_server::reattach_closed_tab),
        display("local-server-reattach-no-restore", local_server::reattach_no_restore),
        display("local-server-reattach-second", local_server::reattach_second),
        display("local-server-layout", local_server::layout),
        display("local-server-palette", local_server::palette),
        display("local-server-attach-flag", local_server::attach_flag),
        display("local-server-upgrade", local_server::upgrade),
        display("local-server-message-box", local_server::message_box),
        display("local-server-elevated", local_server::elevated),
        display("windows-elevated-instances", elevated_instances),
        // The background indicator from its stable copy, and outliving
        // Brindle's process tree (`server-tray-indicator`).
        display("windows-tray-quit-shows-sessions", super::tray::quit_shows_sessions_windows),
        display("windows-tray-process-tree", super::tray::process_tree),
        display("uninstall-stops-server", super::uninstall::stops_server),
        // The window's icon and the shortcut's follow the global theme
        // (`themed-app-icon`).
        display("windows-app-icon", app_icon),
        display("windows-app-icon-install", app_icon_install),
        display("windows-app-icon-elevated", app_icon_elevated),
        // OpenSpec change `agents-commands`: the completion list.
        // OpenSpec change `agents-file-mentions`: an `@` word's files.
        // An agent split of a PowerShell zone by its key (`zones-mixed-tabs`).
        // The agent never starts: no fake agent is run.
        display("windows-agent-prompt-stdin", agent_prompt_stdin).needs_fake_agent(),
        // A drive-letter link and a PowerShell command's output, kept
        // (`agents-prompt-context`).
        display("windows-agent-attach", agent_attach).needs_fake_agent(),
        // A PowerShell command's long output copied and pasted into an
        // agent's prompt is attached with a marker at its place
        // (`agents-prompt-paste-attachment`).
        display("windows-agent-paste-attach", agent_paste_attach).needs_fake_agent(),
        // A prompt typed while an agent run through `cmd /c` is held before
        // `initialize` is queued, then sent once it is ready
        // (`agents-fast-start`).
        display("windows-agent-type-while-starting", agent_type_while_starting).needs_fake_agent(),
        // The pointer steps in an agent zone: a code block's copy press
        // pasted, a link's confirmation, a permission's option
        // (`debug-pointer-hook`, task 6.6).
        display("windows-agent-pointer", super::agent::pointer_windows).needs_fake_agent(),
        // A PNG attached as if dropped, uploaded through the pipe and sent
        // as image content (`agents-prompt-images`).
        // A diff and its permission detail through the holder on Windows.
        // `brindle agent -c` through the holder's pipe session (`agents-session-list`).
        // A login program's exit status through the holder's ConPTY: 0
        // starts the agent again, 1 shows the methods with the status.
        // A named Markdown plan, opened by its action, then removed by the
        // agent (`agents-plans`).
        display("remote-container-exec", super::remote::container_exec),
        display("remote-ssh-container", super::remote::ssh_container),
    ]
}

/// What Windows' hit test (`WM_NCHITTEST`) reports at points of the tab
/// strip, given in logical pixels from the client area's top-left (negative
/// x from its right) and the window's `scale`, then what Windows does with a
/// double-click on the `strip` point and a press on the `max` point. GPUI
/// answers for the last mouse position, so each point is first sent to the
/// window as a `WM_MOUSEMOVE`. These are messages to Brindle's own window,
/// not input, so the cursor and other windows are untouched. Until the hit
/// tests read `hits` (the window may not be laid out yet), it stops before
/// the double-click and press, so a probe that is polled changes nothing.
/// `waits` stretches the wait for each of those to take effect.
fn caption_probe(pid: u32, scale: f32, points: &[(&str, f32, f32)], hits: &str, waits: crate::Scale) -> String {
    use windows::Win32::Foundation::{LPARAM, RECT, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetClientRect, GetWindowRect, HTCAPTION, HTMAXBUTTON, IsZoomed, SendMessageW, WM_MOUSEMOVE, WM_NCHITTEST,
        WM_NCLBUTTONDBLCLK, WM_NCLBUTTONDOWN, WM_NCLBUTTONUP,
    };

    let Some(hwnd) = brindle_window(pid) else { return "no window".into() };
    let pack = |x: i32, y: i32| LPARAM(((y as u16 as isize) << 16) | (x as u16 as isize));
    // A point as the client coordinates WM_MOUSEMOVE takes and the screen
    // coordinates the caption messages take, from the window as it is now.
    let at = |name: &str| {
        let &(_, x, y) = points.iter().find(|p| p.0 == name).expect("a named point");
        let (mut window, mut client) = (RECT::default(), RECT::default());
        // SAFETY: plain queries.
        unsafe {
            GetWindowRect(hwnd, &mut window).ok();
            GetClientRect(hwnd, &mut client).ok();
        }
        // Any frame around the client area is equal at the sides and bottom
        // (and at the top too when maximized).
        let side = ((window.right - window.left) - client.right) / 2;
        let top = (window.bottom - window.top) - client.bottom - side;
        let x = (if x < 0.0 { client.right as f32 + x * scale } else { x * scale }) as i32;
        let y = (y * scale) as i32;
        (pack(x, y), pack(window.left + side + x, window.top + top + y))
    };
    // SAFETY: messages to Brindle's own window, with plain values.
    let send = |msg, wparam: u32, lparam| unsafe { SendMessageW(hwnd, msg, Some(WPARAM(wparam as usize)), Some(lparam)) };
    let mut out: Vec<String> = points
        .iter()
        .map(|&(name, ..)| {
            let (client, screen) = at(name);
            send(WM_MOUSEMOVE, 0, client);
            format!("{name}={}", send(WM_NCHITTEST, 0, screen).0)
        })
        .collect();
    if out.join(" ") != hits {
        return out.join(" ");
    }
    // The caption buttons act through ShowWindowAsync, so wait (2 s,
    // stretched) for the state wanted; the state then is reported either way.
    let zoomed = |want: bool| {
        // SAFETY: a plain query.
        let now = || unsafe { IsZoomed(hwnd) }.as_bool();
        let zoomed = waits.poll(2.0, "the window's zoom", || Ok((now() == want).then_some(want))).unwrap_or_else(|_| now());
        if zoomed { "maximized" } else { "windowed" }
    };
    let (client, screen) = at("strip");
    send(WM_MOUSEMOVE, 0, client);
    send(WM_NCLBUTTONDBLCLK, HTCAPTION, screen);
    out.push(format!("double-click={}", zoomed(true)));
    let (client, screen) = at("max");
    send(WM_MOUSEMOVE, 0, client);
    send(WM_NCLBUTTONDOWN, HTMAXBUTTON, screen);
    send(WM_NCLBUTTONUP, HTMAXBUTTON, screen);
    out.push(format!("maximize={}", zoomed(false)));
    out.join(" ")
}

/// Brindle's visible window, by its pid, for messages to it. The thread is
/// made per-monitor DPI aware first, so rectangles and positions are in the
/// window's physical pixels (a DPI-unaware thread gets them scaled down).
fn brindle_window(pid: u32) -> Option<windows::Win32::Foundation::HWND> {
    use windows::Win32::Foundation::{HWND, LPARAM};
    use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext};
    use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId, IsWindowVisible};
    use windows::core::BOOL;

    struct Found {
        pid: u32,
        hwnd: Option<HWND>,
    }
    unsafe extern "system" fn each(hwnd: HWND, found: LPARAM) -> BOOL {
        // SAFETY: `found` is the `Found` passed to EnumWindows below.
        let found = unsafe { &mut *(found.0 as *mut Found) };
        let mut pid = 0;
        // SAFETY: plain queries about a window that exists.
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == found.pid && IsWindowVisible(hwnd).as_bool() {
                found.hwnd = Some(hwnd);
                return BOOL(0);
            }
        }
        BOOL(1)
    }
    // SAFETY: changes only this thread's DPI awareness.
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let mut found = Found { pid, hwnd: None };
    // SAFETY: `found` outlives the enumeration.
    unsafe { EnumWindows(Some(each), LPARAM(&mut found as *mut Found as isize)) }.ok();
    found.hwnd
}

/// The tab strip acts as a native caption: the empty strip is the caption
/// (drag, double-click, menu, Snap), the three buttons are Windows' own,
/// and tabs stay client area. Windows acts on a double-click on the caption
/// (maximizing) and a press on maximize (restoring), which it does only when
/// Brindle leaves the press unhandled.
fn caption(ctx: &Ctx) -> Result<Outcome> {
    // Logical pixels: the strip is 42 high (6px of padding above the 36px
    // tab list, no border under it); the caption buttons are 32 wide
    // (the `IconSm` button size), 4 apart, 8 from the right edge, and
    // centered in the list's 36px (24 down), so empty space ends 112 from
    // the right. Tabs are 9 below the top, 30 high, 6 in (the strip's
    // padding; the list has none at its left and no pill), at least 80 wide
    // (a `cmd` tab is exactly that), with the list's 3px after the last; the
    // new-tab button is 4 past the list, 32 wide.
    let middle = 6.0 + 18.0;
    let points = [
        ("close", -(8.0 + 16.0), middle),
        ("max", -(8.0 + 32.0 + 4.0 + 16.0), middle),
        ("min", -(8.0 + 2.0 * (32.0 + 4.0) + 16.0), middle),
        ("strip", -(8.0 + 3.0 * 32.0 + 2.0 * 4.0 + 60.0), middle),
        ("tab", 48.0, middle),
        // The new-tab button: client area, a press on it is Brindle's.
        ("new-tab", 6.0 + 80.0 + 3.0 + 4.0 + 16.0, middle),
    ];
    // The scale comes from a first run's dump. Fixed, both runs: this one
    // has no step and dumps within one interval; the next one's checks are
    // its probe's, of the window's zoom, which the dump doesn't show.
    let first = run(ctx, "scale", &["terminal", "cmd"], &[], 2.0, None)?;
    let scale = first.dump.grid.as_ref().map(|g| g.scale).ok_or("no grid in the dump")?;
    // HTCLOSE, HTMAXBUTTON, HTMINBUTTON, HTCAPTION, HTCLIENT, HTCLIENT.
    let hits = "close=20 max=9 min=8 strip=2 tab=1 new-tab=1";
    let expected = format!("{hits} double-click=maximized maximize=windowed");
    let waits = ctx.scale();
    let probe = move |pid| caption_probe(pid, scale, &points, hits, waits);
    // Done once it has clicked: that happens once only.
    let clicked = |seen: &str| seen.contains("double-click=");
    let ran = run(ctx, "caption", &["terminal", "cmd"], &[], 7.0, Some(Probe { run: &probe, done: &clicked }))?;
    ensure!(ran.during == expected, "caption at scale {scale}: {} (want {expected})", ran.during);
    Ok(Outcome::Pass)
}

const CONFIG: &str = r##"default_profile = "cmd"
theme = "e2e"

[cursor]
blink = false

# Window focus varies on a desktop, so notifications don't depend on it.
[notifications]
when = "always"

[[profiles]]
name = "cmd"
command = "cmd.exe"
args = ["/D"]

[[profiles]]
name = "pwsh"
command = "pwsh.exe"
args = ["-NoLogo", "-NoProfile"]

[themes.e2e]
foreground = "#c0c0c0"
background = "#101418"
"##;

/// What one run left behind.
struct Ran {
    dump: Dump,
    log: String,
    /// What the `during` probe returned last.
    during: String,
}

/// Runs Brindle with `args` (and `--dump-screen-after dump_at`), polling
/// `during` with its pid while it runs.
fn run(ctx: &Ctx, label: &str, args: &[&str], env: &[(&str, &str)], dump_at: f64, during: During) -> Result<Ran> {
    run_with(ctx, CONFIG, label, args, env, dump_at, during)
}

/// A probe of a running Brindle, called with its pid every 100 ms from its
/// start until `done` accepts what it returned or Brindle exits (after its
/// dump), within the run's deadline. The harness's clock starts at the spawn
/// and Brindle's at its `main`, which a cold first start of the binary can
/// put seconds apart, so neither a probe at a fixed time nor one that stops
/// at the dump time by the harness's clock can rely on Brindle being up.
struct Probe<'a> {
    run: &'a dyn Fn(u32) -> String,
    done: &'a dyn Fn(&str) -> bool,
}

type During<'a> = Option<Probe<'a>>;

/// [`run`] with another config. The sessions the run leaves detached are
/// hung up, so the case's next run starts with only the tabs it asks for.
fn run_with(
    ctx: &Ctx,
    config_text: &str,
    label: &str,
    args: &[&str],
    env: &[(&str, &str)],
    dump_at: f64,
    during: During,
) -> Result<Ran> {
    let ran = run_keeping(ctx, config_text, label, args, env, dump_at, during)?;
    crate::brindle::hang_up_detached(ctx)?;
    Ok(ran)
}

/// [`run_with`], leaving the sessions the run leaves detached (a quit
/// leaves every profile tab's) for the next run to attach.
fn run_keeping(
    ctx: &Ctx,
    config_text: &str,
    label: &str,
    args: &[&str],
    env: &[(&str, &str)],
    dump_at: f64,
    during: During,
) -> Result<Ran> {
    let config = ctx.dir.join("config.toml");
    // No background indicator, as in the generated config: only the tray
    // cases start one, and a case's own config text rarely says so.
    let config_text = if config_text.contains("[server]") {
        config_text.to_string()
    } else {
        format!("{config_text}\n{}\n", crate::brindle::TRAY_OFF)
    };
    std::fs::write(&config, config_text).map_err(|e| e.to_string())?;
    let log_path = ctx.dir.join(format!("{label}.log"));
    let log = std::fs::File::create(&log_path).map_err(|e| e.to_string())?;
    // `brindle terminal PROFILE` alone restores the previous run's tabs
    // too; such runs start clean.
    let no_restore: &[&str] = if args.contains(&"terminal") { &["--no-restore"] } else { &[] };
    let mut command = Command::new(&ctx.bin);
    let state = crate::brindle::state_dir(ctx);
    isolate(
        &mut command,
        &Isolation {
            config: &config,
            state_dir: &state,
            server_dir: &ctx.server_dir,
            desktop_dir: &crate::brindle::desktop_dir(ctx),
            display: &ctx.display,
        },
    );
    let mut child = command
        .args(args)
        .args(no_restore)
        .args(ctx.step_interval())
        .args(["--dump-screen-after", &ctx.secs(dump_at).to_string()])
        .env("RUST_LOG", "brindle=info,warn")
        .envs(env.iter().copied())
        .stdout(Stdio::piped())
        .stderr(log)
        .spawn()
        .map_err(|e| format!("starting {}: {e}", ctx.bin.display()))?;
    // Each wait: the dump's time, then 30 s to print it and quit (stretched).
    let (waits, limit) = (ctx.scale(), dump_at + 30.0);
    let mut seen = String::new();
    if let Some(probe) = during {
        // Until it says it is done or Brindle exits; what it saw last is
        // reported either way.
        let pid = child.id();
        waits
            .poll(limit, "the probe", || {
                seen = (probe.run)(pid);
                let exited = child.try_wait().map_err(|e| e.to_string())?.is_some();
                Ok(((probe.done)(&seen) || exited).then_some(()))
            })
            .ok();
    }
    if waits.poll(limit, "Brindle exiting", || child.try_wait().map_err(|e| e.to_string())).is_err() {
        child.kill().ok();
        return Err(format!("Brindle didn't exit; see {label}.log"));
    }
    let mut stdout = String::new();
    child.stdout.take().unwrap().read_to_string(&mut stdout).ok();
    ctx.save(&format!("{label}.dump"), &stdout);
    let log = std::fs::read_to_string(&log_path).unwrap_or_default();
    let dump = Dump::parse(&stdout);
    // A `--dump-when` in `args` is an expectation, as `Run::dump_when` is.
    if let Some(why) = crate::brindle::dump_when_failure(&dump, ctx.secs(dump_at), label) {
        return Err(why);
    }
    Ok(Ran { dump, log, during: seen })
}

/// The executable names of the processes the case's holders started: their
/// sessions' console hosts and programs.
fn holder_children(ctx: &Ctx) -> String {
    let holders: Vec<u32> =
        crate::server_processes(&ctx.server_dir).into_iter().filter(|(_, role)| role == "hold").map(|(pid, _)| pid).collect();
    if holders.is_empty() {
        return "no holder".into();
    }
    // A process list that can't be read stands in for the names, so the
    // case's check fails with the cause.
    let all = match winproc::all() {
        Ok(all) => all,
        Err(error) => return format!("can't list processes: {error}"),
    };
    let listed: Vec<String> = all.iter().map(|p| format!("{}\t{}\t{}\n", p.pid, p.parent, p.name)).collect();
    ctx.save("processes.txt", format!("holders: {holders:?}\npid\tparent\tname\n{}", listed.concat()));
    let names: Vec<String> = all.into_iter().filter(|p| holders.contains(&p.parent)).map(|p| p.name).collect();
    names.join(",")
}

/// What the case's holders have logged, which includes the ConPTY their
/// sessions got. Saved as `holders.log`.
fn holder_logs(ctx: &Ctx) -> String {
    let mut logs = String::new();
    for entry in std::fs::read_dir(&ctx.server_dir).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with("holder-") && name.ends_with(".log") {
            logs.push_str(&std::fs::read_to_string(entry.path()).unwrap_or_default());
        }
    }
    ctx.save("holders.log", &logs);
    logs
}

/// Whether `exe` is on `PATH`.
fn on_path(exe: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|paths| std::env::split_paths(&paths).any(|dir| dir.join(exe).is_file()))
}

/// How many of a `host_children` list are named `name`.
fn count(list: &str, name: &str) -> usize {
    list.split(',').filter(|n| *n == name).count()
}

fn screen(dump: &Dump) -> String {
    dump.screen.join("\n")
}

/// A PowerShell script in the case directory, run in a pwsh tab.
fn script(ctx: &Ctx, name: &str, body: &str) -> Result<String> {
    let path = ctx.dir.join(name);
    std::fs::write(&path, body).map_err(|e| e.to_string())?;
    // Forward slashes: `--send` turns `\t`, `\e` and so on into controls.
    Ok(format!("& '{}'\r", path.display().to_string().replace('\\', "/")))
}

/// The console hosts among `pid`'s direct children.
fn brindle_hosts(pid: u32) -> String {
    let all = match winproc::all() {
        Ok(all) => all,
        Err(error) => return format!("can't list processes: {error}"),
    };
    let hosts = all.into_iter().filter(|p| p.parent == pid).map(|p| p.name);
    hosts.filter(|name| name == "OpenConsole.exe" || name == "conhost.exe").collect::<Vec<_>>().join(",")
}

/// Brindle's PowerShell script in PowerShell 7 and 5.1, under a prompt the
/// user defined: the prompt still draws, its commands are marked (a jump
/// finds a prompt and the last output is selected exactly), `$LASTEXITCODE`
/// survives the prompt, and the directory the script reports is where a new
/// tab, and a restored one, starts. Windows PowerShell is skipped where it
/// isn't installed.
fn pwsh_integration(ctx: &Ctx) -> Result<Outcome> {
    // The README's line, run by the brindle.exe under test.
    let bin = ctx.bin.display().to_string().replace('\\', "/");
    let load = format!("& '{bin}' --shell-integration pwsh | Out-String | Invoke-Expression");
    for shell in ["pwsh.exe", "powershell.exe"] {
        if shell == "powershell.exe" && !on_path(shell) {
            println!("         {shell} isn't on PATH; its checks are skipped");
            continue;
        }
        let config = format!(
            "default_profile = \"si\"\n\n[[profiles]]\nname = \"si\"\ncommand = \"{shell}\"\n\
             args = [\"-NoLogo\", \"-NoProfile\", \"-NoExit\", \"-Command\", \"function prompt {{ 'MYPROMPT> ' }}; {load}\"]\n"
        );
        let label = shell.trim_end_matches(".exe");
        if shell == "powershell.exe" {
            powershell_warmup(ctx, &bin);
        }
        // Marks: OSC 133 A puts the jump at the first prompt, C and D (or
        // the next A) bound the output that gets selected, and the exit
        // code of the command before is still there for the next line.
        let marked = run_with(
            ctx,
            &config,
            &format!("{label}-marks"),
            &[
                "terminal",
                "si",
                "--wait-for",
                "MYPROMPT>",
                "--send",
                "1..60\r",
                "--wait-for",
                "60\\nMYPROMPT>",
                "--send",
                "cmd /c exit 3\r",
                "--wait-for",
                "exit 3\\nMYPROMPT>",
                "--send",
                "\"code=$LASTEXITCODE\"\r",
                "--wait-for",
                "code=3\\nMYPROMPT>",
                "--action",
                "select_last_output",
                "--action",
                "jump_to_previous_prompt",
                // Scrolled off until the jump.
                "--dump-when",
                "MYPROMPT> 1..60",
            ],
            &[],
            15.0,
            None,
        )?;
        let selection = marked.dump.selection.as_deref();
        ensure!(selection == Some("code=3"), "{shell}: the last output selected is {selection:?}; see {label}-marks.dump");
        let top: Vec<&str> = marked.dump.screen.iter().take(2).map(String::as_str).collect();
        ensure!(top == ["MYPROMPT> 1..60", "1"], "{shell}: after a jump the view starts {top:?}");
        // New tab: inherits the reported directory. The steps wait for the
        // prompts they need, since Windows PowerShell can take longer than a
        // step to start and load the script, and the directory is reported
        // with the prompt after `cd` (`cddone` is split so the typed line
        // doesn't match). Its tabs' sessions stay for the restore. Fixed:
        // the new tab's prompt can't be told from the first tab's, which
        // already shows it (a stale wait).
        let ran = run_keeping(
            ctx,
            &config,
            label,
            &[
                "--wait-for",
                "MYPROMPT>",
                "--send",
                "cd C:\\Windows; 'cd' + 'done'\r",
                "--wait-for",
                "cddone\\nMYPROMPT>",
                "--action",
                "new_tab",
                "--wait-for",
                "MYPROMPT>",
                "--send",
                "\"dir=$PWD\"\r",
            ],
            &[],
            15.0,
            None,
        )?;
        let text = screen(&ran.dump);
        ensure!(ran.dump.tabs.len() == 2, "{shell}: tabs {:?}", ran.dump.tabs);
        ensure!(text.contains("MYPROMPT> "), "{shell}: the user's prompt is gone:\n{text}");
        ensure!(text.contains("dir=C:\\Windows"), "{shell}: the new tab's directory:\n{text}");
        // Restore: the session written on quit reattaches both tabs, the
        // active one in C:\Windows. Its replay already shows `dir=`, so the
        // live shell answers with `redir=` (split so the typed line doesn't
        // match).
        let restored = run_with(
            ctx,
            &config,
            &format!("{label}-restored"),
            &["--wait-for", "MYPROMPT>", "--send", "'re' + \"dir=$PWD\"\r", "--dump-when", "redir=C:\\Windows"],
            &[],
            8.0,
            None,
        )?;
        let text = screen(&restored.dump);
        ensure!(restored.dump.tabs.len() == 2, "{shell}: restored tabs {:?}", restored.dump.tabs);
        ensure!(text.contains("redir=C:\\Windows"), "{shell}: the restored tab's directory:\n{text}");
        std::fs::remove_dir_all(ctx.dir.join("state")).ok();
    }
    Ok(Outcome::Pass)
}

/// Brindle's PowerShell script reports each command line with OSC 633 `E`,
/// in PowerShell 7 and 5.1: Copy Last Command Line copies the line as typed,
/// `;` included, which the shell then reads back with `Get-Clipboard`
/// (printed as `clip=[…]`, split so the typed line doesn't match). Windows
/// PowerShell is skipped where it isn't installed. The command prints only
/// its marker: a table before it would end in a blank line, and the wait for
/// the marker over the next prompt would never match.
/// `--dump-when` on Windows (OpenSpec change `e2e-wait-backoff`): the
/// PowerShell prompt waited for, a command sent at once after it, and the
/// window dumping and quitting as soon as the output shows, well before the
/// deadline. Its checks run on the backoff's timers, so this is the
/// Windows message pump under them (`testing R17`): the window still
/// paints, and its quit still arrives.
fn dump_when(ctx: &Ctx) -> Result<Outcome> {
    let started = Instant::now();
    let args = [
        "terminal",
        "Shell",
        "--wait-for",
        crate::brindle::PROMPT,
        "--send",
        "'dumped-' + (2+2)\r",
        "--dump-when",
        "dumped-4",
    ];
    let ran = run_with(ctx, &crate::brindle::config("e2e"), "run", &args, &[], 30.0, None)?;
    let took = started.elapsed();
    ensure!(ran.dump.screen.iter().any(|l| l.trim() == "dumped-4"), "screen {:?}", ran.dump.screen);
    ensure!(ran.dump.wait_timeouts.is_empty() && ran.dump.wait_pending.is_empty(), "waits left in {:?}", ran.dump);
    ensure!(ran.log.contains(": matched"), "no matched note in run.log:\n{}", ran.log);
    let deadline = Duration::from_secs_f64(ctx.secs(30.0));
    ensure!(took < deadline, "the run took {took:?}, not less than its {deadline:?} deadline");
    Ok(Outcome::Pass)
}

/// The user variable `windows-env-from-registry` writes: named
/// `BRINDLE_E2E_` so nothing else reads it, and removed after the case.
const REGISTRY_VARIABLE: &str = "BRINDLE_E2E_FRESH";

/// Removes [`REGISTRY_VARIABLE`] from the user's variables (`HKCU\Environment`)
/// when it goes, so the case leaves nothing behind whichever way it ends.
struct RegistryVariable;

impl RegistryVariable {
    /// Removes any left by an earlier run, and hands the guard that removes
    /// it again.
    fn clean() -> Self {
        Self::remove();
        Self
    }

    /// `reg delete`, whose failure for a variable that isn't there is fine.
    fn remove() {
        let _ = Command::new("reg")
            .args(["delete", r"HKCU\Environment", "/v", REGISTRY_VARIABLE, "/f"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

impl Drop for RegistryVariable {
    fn drop(&mut self) {
        Self::remove();
    }
}

/// A user variable set after Brindle launched reaches the next tab, and
/// the launch's other variables don't (OpenSpec change
/// `windows-env-from-registry`): the first tab writes
/// [`REGISTRY_VARIABLE`] into `HKCU\Environment` with `reg add`, then a new
/// tab, of the same Brindle, sees it with no restart; it also has the
/// `BRINDLE_E2E_KEPT` Brindle was launched with (a `BRINDLE_*` variable is
/// kept) and not `E2E_LEAK` (any other launch variable is dropped). The
/// variable is removed from the registry afterwards.
///
/// This writes the real user's registry, which `testing R4` otherwise
/// forbids (an exception in `docs/architecture/README.md`), so it runs only
/// on CI's throwaway Windows runner (`GITHUB_ACTIONS` is `true`) and is
/// skipped everywhere else, a person's machine included.
fn env_from_registry(ctx: &Ctx) -> Result<Outcome> {
    if !std::env::var_os("GITHUB_ACTIONS").is_some_and(|v| v == "true") {
        return Ok(Outcome::Skip(
            "writes the user's registry (HKCU\\Environment), so it runs only on CI's throwaway runner".into(),
        ));
    }
    // `BRINDLE_*` is what the keep rule carries over from the launch's own
    // environment: a copy of the variable already here (an earlier killed
    // run left it in `HKCU` before this shell started) would reach the new
    // tab with the registry read broken, and the case would pass.
    ensure!(
        std::env::var_os(REGISTRY_VARIABLE).is_none(),
        "{REGISTRY_VARIABLE} is in this process's environment, so a new tab would have it without the registry read: \
         remove it from HKCU\\Environment and start a new shell"
    );
    let _cleanup = RegistryVariable::clean();
    let add = format!("reg add HKCU\\Environment /v {REGISTRY_VARIABLE} /t REG_SZ /d from-the-registry /f\r");
    let see = format!("echo fresh-%{REGISTRY_VARIABLE}%\r");
    // Each answer is told from its typed line: `%ERRORLEVEL%` and the
    // variables are unexpanded there, and `set` names no variable's absence.
    let args = [
        "terminal",
        "cmd",
        "--wait-for",
        ">",
        "--send",
        &add,
        "--send",
        "echo regexit-%ERRORLEVEL%\r",
        "--wait-for",
        "regexit-0",
        "--action",
        "new_tab",
        "--wait-for",
        ">",
        "--send",
        &see,
        "--wait-for",
        "fresh-from-the-registry",
        "--send",
        "echo kept-%BRINDLE_E2E_KEPT%\r",
        "--wait-for",
        "kept-own",
        "--send",
        "set E2E_LEAK\r",
        "--dump-when",
        "Environment variable E2E_LEAK not defined",
    ];
    let env = [("BRINDLE_E2E_KEPT", "own"), ("E2E_LEAK", "from-the-launch")];
    let ran = run_with(ctx, CONFIG, "run", &args, &env, 30.0, None)?;
    let screen = screen(&ran.dump);
    ensure!(
        ran.dump.wait_timeouts.is_empty() && ran.dump.wait_pending.is_empty(),
        "waits left in {:?}\nthe screen:\n{screen}",
        ran.dump
    );
    for want in ["fresh-from-the-registry", "kept-own", "Environment variable E2E_LEAK not defined"] {
        ensure!(screen.contains(want), "the new tab's screen lacks {want:?}:\n{screen}");
    }
    Ok(Outcome::Pass)
}

fn pwsh_line(ctx: &Ctx) -> Result<Outcome> {
    let bin = ctx.bin.display().to_string().replace('\\', "/");
    let load = format!("& '{bin}' --shell-integration pwsh | Out-String | Invoke-Expression");
    let typed = "$null = Get-ChildItem C:/; 'gci' + 'done'";
    let send = format!("{typed}\r");
    let clip = format!("clip=[{typed}]");
    for shell in ["pwsh.exe", "powershell.exe"] {
        if shell == "powershell.exe" && !on_path(shell) {
            println!("         {shell} isn't on PATH; its checks are skipped");
            continue;
        }
        let config = format!(
            "default_profile = \"si\"\n\n[[profiles]]\nname = \"si\"\ncommand = \"{shell}\"\n\
             args = [\"-NoLogo\", \"-NoProfile\", \"-NoExit\", \"-Command\", \"function prompt {{ 'MYPROMPT> ' }}; {load}\"]\n"
        );
        let label = format!("{}-line", shell.trim_end_matches(".exe"));
        if shell == "powershell.exe" {
            powershell_warmup(ctx, &bin);
        }
        let ran = run_with(
            ctx,
            &config,
            &label,
            &[
                "terminal",
                "si",
                "--wait-for",
                "MYPROMPT>",
                "--send",
                send.as_str(),
                "--wait-for",
                "gcidone\\nMYPROMPT>",
                "--action",
                "copy_last_command",
                "--send",
                "'cl' + 'ip=[' + (Get-Clipboard -Raw) + ']'\r",
                "--dump-when",
                clip.as_str(),
            ],
            &[],
            15.0,
            None,
        )?;
        let text = screen(&ran.dump);
        ensure!(ran.dump.wait_timeouts.is_empty(), "{shell}: waits {:?}; see {label}.dump", ran.dump.wait_timeouts);
        ensure!(text.contains(&clip), "{shell}: the clipboard isn't the typed line:\n{text}");
    }
    Ok(Outcome::Pass)
}

/// Starts Windows PowerShell 5.1 once, headless, doing what the case's tabs
/// do before their first prompt, and writes how long it took to
/// `powershell-warmup.txt`. On CI the case's tab is the job's first 5.1
/// start, and twice it printed nothing for the whole dump time: the warm-up
/// takes that cold start out of the GUI run, and its time shows whether the
/// runner was cold. A failed or slow warm-up is recorded, not a failure.
fn powershell_warmup(ctx: &Ctx, bin: &str) {
    // Seconds, stretched.
    const LIMIT: f64 = 120.0;
    let command = format!(
        "Get-Command PSConsoleHostReadLine -ErrorAction Ignore | Out-Null; \
         & '{bin}' --shell-integration pwsh | Out-String | Out-Null"
    );
    let started = Instant::now();
    let outcome = match Command::new("powershell.exe")
        .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command", &command])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Err(e) => format!("not started: {e}"),
        Ok(mut child) => match ctx.scale().poll(LIMIT, "the warm-up", || child.try_wait().map_err(|e| e.to_string())) {
            Ok(status) => format!("exited with {status}"),
            Err(why) => {
                child.kill().ok();
                format!("killed: {why}")
            }
        },
    };
    ctx.save("powershell-warmup.txt", format!("{:.1} s, {outcome}\n", started.elapsed().as_secs_f64()));
}

fn close_mid_output(ctx: &Ctx) -> Result<Outcome> {
    // Fixed: the window answering at the dump's time, after the close, is
    // the check.
    let ran = run(
        ctx,
        "close",
        &[
            "terminal",
            "cmd",
            "--send",
            "for /L %i in (1,0,2) do @echo flood %i\r",
            "--action",
            "new_tab",
            "--action",
            "activate_tab_1",
            "--action",
            "close_tab",
        ],
        &[],
        6.0,
        None,
    )?;
    // Closing the flooding tab didn't block: a blocked window gives no dump,
    // and the run's own limit fails the case. (A slow but unfrozen window
    // isn't caught; the bug this guards was a freeze.)
    ensure!(ran.dump.tabs.len() == 1, "tabs: {:?}", ran.dump.tabs);
    Ok(Outcome::Pass)
}

/// A tab that prints without pause must not starve the window: every GPUI
/// main-thread wake is a posted message, and Windows hands out `WM_PAINT`
/// and `WM_QUIT` only when none is waiting. A starved window gives no dump,
/// and the run's own limit fails the case. (A slow but unfrozen window
/// isn't caught; the bug this guards was a freeze.)
fn flood_responsive(ctx: &Ctx) -> Result<Outcome> {
    // Fixed: the window answering at the dump's time, under the flood, is
    // the check.
    let ran = run(ctx, "flood", &["terminal", "cmd", "--send", "for /L %i in (1,0,2) do @echo flood %i\r"], &[], 6.0, None)?;
    ensure!(ran.dump.screen.iter().any(|line| line.starts_with("flood ")), "screen {:?}", ran.dump.screen);
    Ok(Outcome::Pass)
}

/// An elevated and an unelevated Brindle, both with no `BRINDLE_STATE_DIR`,
/// run at once, each as an instance with its own `session.toml`: the
/// elevated one in `state-elevated` under `%LOCALAPPDATA%\brindle` (here a
/// private `LOCALAPPDATA` in the case directory), made for Administrators
/// and SYSTEM only, and the unelevated one in `brindle` itself. A
/// `state-elevated` already there without that protection, with a
/// `session.toml` planted in it, is set aside, not protected again with the
/// file in it. Neither runs on its own for want of the other's session
/// lock. The unelevated one
/// starts once the elevated one's tab is up, and the elevated one's shell
/// waits for it to be done before Brindle quits, so they overlap. Needs an
/// elevated runner whose desktop shell runs unelevated (UAC on); skipped
/// otherwise, since elevating would ask through UAC.
fn elevated_instances(ctx: &Ctx) -> Result<Outcome> {
    if !winproc::elevated().map_err(|e| format!("reading this process's token: {e}"))? {
        return Ok(Outcome::Skip(
            "not elevated: an elevated Brindle beside an unelevated one needs an elevated runner \
             (elevating here would ask through UAC)"
                .into(),
        ));
    }
    let appdata = ctx.dir.join("appdata");
    std::fs::create_dir_all(&appdata).map_err(|e| e.to_string())?;
    let appdata_text = appdata.to_str().ok_or("the case directory isn't UTF-8")?.to_string();
    let (medium, high) = (appdata.join("brindle"), appdata.join("brindle").join("state-elevated"));
    // A `state-elevated` someone else made, with a session in it: the
    // elevated Brindle sets it aside and makes the directory fresh, rather
    // than protecting it again with the planted file in it.
    const PLANTED: &str = "version = 1\n# planted\n";
    std::fs::create_dir_all(&high).map_err(|e| e.to_string())?;
    std::fs::write(high.join("session.toml"), PLANTED).map_err(|e| e.to_string())?;
    let done = ctx.dir.join("unelevated-done");
    let slashed = |path: &std::path::Path| path.display().to_string().replace('\\', "/");
    // The elevated tab's shell prints `both-ran` once the unelevated run is
    // done, and Brindle quits after that, so the two overlap however slowly
    // either runs. `--wait-for` gives up after 30 step intervals; the
    // unelevated run is given less (`UNELEVATED_LIMIT`).
    let gate = format!("while (-not (Test-Path '{}')) {{ Start-Sleep -Milliseconds 100 }}; 'both-' + 'ran'\r", slashed(&done));
    let elevated = crate::brindle::Run::new(ctx, "elevated")
        .env("BRINDLE_STATE_DIR", "")
        .env("LOCALAPPDATA", &appdata_text)
        .prompt()
        .send(&gate)
        .wait_for("both-ran")
        .action("quit")
        .expect_exit()
        // A limit only: the run quits as soon as its shell has printed.
        .dump_at(90.0);
    let (beside, ran) = std::thread::scope(|scope| {
        let running = scope.spawn(move || elevated.run());
        let beside = unelevated_beside(ctx, &appdata, &done, &|| running.is_finished());
        // Whatever happened beside it, the elevated Brindle may quit now.
        if !done.exists() {
            std::fs::write(&done, "released by the case").ok();
        }
        (beside, running.join().unwrap_or_else(|_| Err("the elevated run panicked".into())))
    });
    let outcome = beside?;
    ran?;
    if let Outcome::Skip(why) = outcome {
        return Ok(Outcome::Skip(why));
    }

    let log = |label: &str| std::fs::read_to_string(ctx.dir.join(format!("{label}.log"))).unwrap_or_default();
    for (label, dir) in [("elevated", &high), ("unelevated", &medium)] {
        let text = log(label);
        ensure!(!text.contains("another Brindle owns the session"), "the {label} Brindle wasn't an instance; see {label}.log");
        ensure!(!text.contains("no state directory"), "the {label} Brindle had no state directory; see {label}.log");
        ensure!(dir.join("session.toml").is_file(), "the {label} Brindle wrote no {}", dir.join("session.toml").display());
    }
    // Only Administrators and SYSTEM can change the elevated directory.
    match brindle_remote_protocol::win::hold_protected_dir(&high) {
        Ok(Some(_)) => {}
        Ok(None) => return Err(format!("{} is missing", high.display())),
        Err(why) => return Err(format!("{} isn't protected: {why}", high.display())),
    }
    let kept = std::fs::read_to_string(high.join("session.toml")).unwrap_or_default();
    ensure!(!kept.contains("# planted"), "the planted session.toml is still in {}", high.display());
    let set_aside = std::fs::read_dir(&medium)
        .map_err(|e| e.to_string())?
        .flatten()
        .filter(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            brindle_remote_protocol::server_dir::is_untrusted_name(&name) && name.starts_with("state-elevated.")
        })
        .any(|entry| std::fs::read_to_string(entry.path().join("session.toml")).is_ok_and(|text| text == PLANTED));
    ensure!(set_aside, "the planted state-elevated wasn't set aside beside {}", high.display());
    let dump = Dump::parse(&std::fs::read_to_string(ctx.dir.join("unelevated.dump")).unwrap_or_default());
    ensure!(screen(&dump).contains("unelevated-tab"), "the unelevated tab: see unelevated.dump");
    ensure!(dump.config.is_none(), "the unelevated window's config line: {:?}", dump.config);
    ensure!(dump.badges.is_empty(), "the unelevated window shows a badge: {:?}", dump.badges);
    Ok(Outcome::Pass)
}

/// How long the unelevated run may take, under the elevated run's
/// `--wait-for` limit of 30 step intervals.
const UNELEVATED_LIMIT: f64 = 25.0;

/// Runs the unelevated Brindle of [`elevated_instances`] once the elevated
/// one's tab is attached in the case's server, and waits for its script to
/// write `done`, which must come while the elevated one still runs
/// (`elevated_ended` says whether its run has ended). Its terminal server
/// is a directory of its own in the case directory, which it stops itself:
/// an unelevated client may not use the elevated one's.
fn unelevated_beside(
    ctx: &Ctx,
    appdata: &std::path::Path,
    done: &std::path::Path,
    elevated_ended: &dyn Fn() -> bool,
) -> Result<Outcome> {
    let up = ctx.scale().poll(30.0, "the elevated Brindle's tab attached", || {
        if elevated_ended() {
            return Ok(Some(false));
        }
        Ok(crate::brindle::listed_sessions(ctx)?.iter().any(|&(_, attached)| attached).then_some(true))
    })?;
    ensure!(up, "the elevated run ended before its tab was attached; see elevated.log");
    let server = ctx.dir.join("unelevated-server");
    let (dump, log) = (ctx.dir.join("unelevated.dump"), ctx.dir.join("unelevated.log"));
    let script = ctx.dir.join("unelevated.cmd");
    let quote = |path: &std::path::Path| format!("\"{}\"", path.display());
    let body = [
        "@echo off".to_string(),
        "set \"BRINDLE_STATE_DIR=\"".to_string(),
        format!("set \"LOCALAPPDATA={}\"", appdata.display()),
        format!("set \"BRINDLE_SERVER_DIR={}\"", server.display()),
        format!("set \"BRINDLE_CONFIG={}\"", ctx.dir.join("config.toml").display()),
        // The case's helper: this environment is the user's own, not the
        // test's.
        format!("set \"BRINDLE_SERVER_HELPER={}\"", ctx.helper.display()),
        "set \"RUST_LOG=brindle=info,warn\"".to_string(),
        format!(
            "{} -p Shell --no-restore --wait-for \"{}\" --send \"'unelev' + 'ated-tab'\\r\" {} --dump-screen-after {} > {} 2> {}",
            quote(&ctx.bin),
            crate::brindle::PROMPT,
            ctx.step_interval().join(" "),
            ctx.secs(7.0),
            quote(&dump),
            quote(&log)
        ),
        // Only an unelevated client may stop the unelevated server.
        format!("{} stop > nul 2>&1", quote(&ctx.helper)),
        format!("echo done > {}", quote(done)),
    ];
    std::fs::write(&script, body.join("\r\n") + "\r\n").map_err(|e| e.to_string())?;
    let line = format!("cmd.exe /d /c \"{}\"", script.display());
    let cmd = match winproc::start_unelevated(&line) {
        Ok(pid) => pid,
        Err(why) => return Ok(Outcome::Skip(format!("can't run an unelevated Brindle beside: {why}"))),
    };
    let finished = ctx.scale().poll(UNELEVATED_LIMIT, "the unelevated run", || {
        if done.exists() {
            return Ok(Some(Some(elevated_ended())));
        }
        // The script writes `done` last, so a cmd gone without it stopped
        // early: most likely it couldn't write to the case directory.
        Ok((!winproc::alive(cmd) && !done.exists()).then_some(None))
    });
    let result = match finished {
        Ok(Some(false)) => Ok(Outcome::Pass),
        Ok(Some(true)) => Err("the elevated Brindle had quit before the unelevated one was done; see elevated.log".into()),
        Ok(None) => Err(format!(
            "the unelevated script ended without finishing; can the unelevated user write {}? See unelevated.log",
            ctx.dir.display()
        )),
        Err(why) => {
            // Brindle and the helper commands are cmd's children.
            let children: Vec<u32> = winproc::all()
                .map(|all| all.into_iter().filter(|p| p.parent == cmd).map(|p| p.pid).collect())
                .unwrap_or_default();
            children.into_iter().chain([cmd]).for_each(winproc::kill);
            Err(format!("{why}; see unelevated.log"))
        }
    };
    // The unelevated server's roles run from its own copies; what `stop`
    // left is ended and reported.
    let copies = server.join("bin");
    let left = || -> std::io::Result<Vec<u32>> {
        let name = ctx.helper.file_name().unwrap_or_default().to_string_lossy().into_owned();
        Ok(winproc::all()?
            .into_iter()
            .filter(|p| p.name.eq_ignore_ascii_case(&name))
            .filter(|p| winproc::image(p.pid).is_some_and(|image| crate::under(&image, &copies)))
            .map(|p| p.pid)
            .collect())
    };
    ctx.scale()
        .poll(5.0, "the unelevated server's roles ending", || {
            Ok(left().map_err(|e| format!("listing processes: {e}"))?.is_empty().then_some(()))
        })
        .ok();
    let leftover = left();
    leftover.iter().flatten().for_each(|&pid| winproc::kill(pid));
    let outcome = result?;
    let leftover = leftover.map_err(|e| format!("can't tell whether roles are left running: {e}"))?;
    ensure!(leftover.is_empty(), "left running after `brindle-remote stop`: {leftover:?}");
    Ok(outcome)
}

/// `brindle agent Fake -p -` reads its first prompt from the standard input
/// a parent gives it, though `brindle.exe` is a GUI program: a file handed
/// to the child directly, and cmd's `< file`; each sends the file's text,
/// its line ending dropped. With no standard input handle at all, as a GUI
/// program started from a console with nothing redirected has, it is a
/// usage error (status 2) at once. PowerShell's pipeline is a manual check:
/// PowerShell doesn't wait for a GUI program.
// Holds the join for: windows-agent-markdown (docs/reference/e2e-audit-ledger.md).
fn agent_prompt_stdin(ctx: &Ctx) -> Result<Outcome> {
    let (profile, received) = super::agent::hello_agent(ctx)?;
    // Each half starts its own fake agent: its script serves one session, and
    // with the same start environment the second half would join the first's
    // warm agent process.
    let profile = super::agent::alone(profile);
    let file = ctx.dir.join("prompt.txt");
    std::fs::write(&file, "from a file\r\n").map_err(|e| format!("writing {}: {e}", file.display()))?;
    let wanted = ["user \"from a file\"", "agent \"Hello!\""];

    let out = Run::new(ctx, "file")
        .config(&profile)
        .agent("Fake")
        .first_prompt("-")
        .stdin(Stdin::File(file.clone()))
        .dump_when(&super::agent::answered())
        .dump_at(5.0)
        .run()?;
    super::agent::waited(&out)?;
    ensure!(out.dump.agent_entries() == wanted, "a file: entries {:?}", out.dump.agent);

    let config = ctx.dir.join("config.toml");
    std::fs::write(&config, crate::brindle::config("e2e") + &profile).map_err(|e| format!("writing the config: {e}"))?;
    std::fs::remove_file(&received).ok();
    let dump = agent_through_cmd(ctx, "cmd", &config, &file, 5.0)?;
    ensure!(dump.wait_timeouts.is_empty() && dump.wait_pending.is_empty(), "cmd: waits {:?} {:?}", dump.wait_timeouts, dump.wait_pending);
    ensure!(dump.agent_entries() == wanted, "cmd's `<`: entries {:?}", dump.agent);

    let said = refused_without_stdin(ctx, "absent", &config)?;
    ensure!(said == "brindle: -p - needs a file or pipe on standard input", "no standard input: {said:?}");
    Ok(Outcome::Pass)
}

/// `agent-paste-attach` (`attach.rs`) with PowerShell: `1..300` and a line
/// after it, copied from the shell tab as the output of its last command
/// (the line ends are the console's, so the attachment's size isn't
/// checked), pasted after `look at ` into the agent's prompt, and sent.
fn agent_paste_attach(ctx: &Ctx) -> Result<Outcome> {
    let bin = ctx.bin.display().to_string().replace('\\', "/");
    let load = format!("& '{bin}' --shell-integration pwsh | Out-String | Invoke-Expression\r");
    super::attach::paste_attach_in(
        ctx,
        super::attach::PasteIn {
            load: &load,
            tab_ready: Some(crate::brindle::PROMPT),
            command: "1..300; 'done-' + (2+3)\r",
            shown: "done-5",
            bytes: None,
        },
    )
}

/// A prompt's attachments on Windows (OpenSpec change
/// `agents-prompt-context`, task 7.7): a PowerShell command's output, sent
/// from a tab with Brindle's integration loaded, and Attach File… with a
/// drive-letter path reach the agent as an embedded text, whose URI names
/// its kept file under the case's cache directory, and a `file:///C:/…`
/// link.
fn agent_attach(ctx: &Ctx) -> Result<Outcome> {
    use super::attach::{answering, attach_file, parts_of, profile, prompt_parts, ready};
    let received = ctx.dir.join("attach.jsonl");
    let config = profile(ctx, "Fake", "attach", answering(ready(&received, "Fake Agent"), 1))?;
    let bin = ctx.bin.display().to_string().replace('\\', "/");
    let load = format!("& '{bin}' --shell-integration pwsh | Out-String | Invoke-Expression\r");
    let run = Run::new(ctx, "run")
        .config(&config)
        .agent("Fake")
        .wait_for(super::agent::READY)
        .action("new_tab")
        .wait_for(crate::brindle::PROMPT)
        .send(&load)
        .send("'w-' + (1+1)\r")
        .wait_for("w-2")
        .action("send_last_output_to_agent")
        .wait_for("draft index=0 kind=text");
    let out = attach_file(run, "C:/Temp/notes.md")
        .wait_for("draft index=1 kind=link path=\"C:/Temp/notes.md\" name=\"notes.md\"")
        .send("look")
        .key("enter")
        .dump_when(&super::agent::answered())
        .dump_at(20.0)
        .run()?;
    super::agent::waited(&out)?;
    let prompts = prompt_parts(&received)?;
    let [parts] = prompts.as_slice() else { return Err(format!("prompts {prompts:?}")) };
    let links = parts_of(parts, "resource_link");
    ensure!(links.len() == 1 && links[0]["uri"] == "file:///C:/Temp/notes.md", "links {links:?}");
    let embedded = parts_of(parts, "resource");
    let [text] = embedded.as_slice() else { return Err(format!("parts {parts:?}")) };
    ensure!(text["resource"]["text"] == "w-2", "embedded {text}");
    let uri = text["resource"]["uri"].as_str().unwrap_or_default();
    let kept = uri.strip_prefix("file:///").ok_or_else(|| format!("not a drive's file URI: {uri}"))?;
    ensure!(std::fs::read_to_string(kept).ok().as_deref() == Some("w-2"), "kept {kept}");
    let cache = crate::common::server::cache_dir(&ctx.server_dir).display().to_string().replace('\\', "/");
    ensure!(kept.to_lowercase().starts_with(&cache.to_lowercase()), "kept {kept}, not under {cache}");
    Ok(Outcome::Pass)
}

/// `agents-fast-start`: the fake agent runs through `cmd /c`. Held before
/// `initialize` by a gate that never opens, a prompt typed and sent shows
/// as `queued waiting` with the agent not yet answering; with the gate
/// open the prompt goes after `session/new`, once, and is answered.
fn agent_type_while_starting(ctx: &Ctx) -> Result<Outcome> {
    use super::agent_start::{cmd_profile, held_at_initialize, methods, open};
    let held = ctx.dir.join("held.jsonl");
    let script = held_at_initialize(&held, &super::agent::gate(ctx, "never")).write(ctx, "held")?;
    let out = Run::new(ctx, "held")
        .config(&cmd_profile(ctx, &script))
        .agent("Fake")
        .send("early")
        .key("enter")
        .dump_when("queued waiting \"early\"")
        .dump_at(15.0)
        .run()?;
    super::agent::waited(&out)?;
    ensure!(
        matches!(out.dump.agent_field("state"), Some("connecting" | "starting")),
        "the agent hasn't answered: {:?}",
        out.dump.agent
    );
    ensure!(out.dump.agent_entries().is_empty(), "nothing in the conversation yet: {:?}", out.dump.agent);

    let received = ctx.dir.join("open.jsonl");
    let opened = super::agent::gate(ctx, "open");
    open(&opened)?;
    let script = held_at_initialize(&received, &opened).write(ctx, "open")?;
    let out = Run::new(ctx, "open")
        .config(&cmd_profile(ctx, &script))
        .agent("Fake")
        .send("early")
        .key("enter")
        .dump_when(&super::agent::answered())
        .dump_at(15.0)
        .run()?;
    super::agent::waited(&out)?;
    ensure!(out.dump.agent_entries() == ["user \"early\"", "agent \"Hello!\""], "entries: {:?}", out.dump.agent);
    ensure!(
        methods(&received)? == ["initialize", "session/new", "session/prompt"],
        "methods: {:?}",
        methods(&received)?
    );
    Ok(Outcome::Pass)
}

/// Runs `cmd /d /v:off /c "BRINDLE agent Fake --no-restore -p - … < FILE >
/// DUMP 2> LOG"` with the case's isolation and `config`, so cmd's `<` gives
/// Brindle its standard input, and returns Brindle's dump once it has
/// exited. Brindle is cmd's child; it is waited for as such, whether or not
/// cmd waits for a GUI program, and ended with cmd if the run overruns.
fn agent_through_cmd(ctx: &Ctx, label: &str, config: &std::path::Path, file: &std::path::Path, dump_at: f64) -> Result<Dump> {
    use std::os::windows::process::CommandExt as _;
    let (dump, log) = (ctx.dir.join(format!("{label}.dump")), ctx.dir.join(format!("{label}.log")));
    let quote = |path: &std::path::Path| format!("\"{}\"", path.display());
    // `Hello!` is in the answer's entry line; no quotes or spaces, so cmd
    // passes it as it is (`!` is plain with delayed expansion off).
    let inner = format!(
        "{} agent Fake --no-restore -p - {} --dump-when Hello! --dump-screen-after {} < {} > {} 2> {}",
        quote(&ctx.bin),
        ctx.step_interval().join(" "),
        ctx.secs(dump_at),
        quote(file),
        quote(&dump),
        quote(&log)
    );
    let mut command = Command::new("cmd.exe");
    isolate(
        &mut command,
        &Isolation {
            config,
            state_dir: &crate::brindle::state_dir(ctx),
            server_dir: &ctx.server_dir,
            desktop_dir: &crate::brindle::desktop_dir(ctx),
            display: &ctx.display,
        },
    );
    let mut cmd = command
        .raw_arg(format!("/d /v:off /c \"{inner}\""))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("starting cmd: {e}"))?;
    let (pid, name) = (cmd.id(), ctx.bin.file_name().unwrap_or_default().to_string_lossy().into_owned());
    let brindles = || -> Result<Vec<u32>> {
        Ok(winproc::all()
            .map_err(|e| format!("listing processes: {e}"))?
            .into_iter()
            .filter(|p| p.parent == pid && p.name.eq_ignore_ascii_case(&name))
            .map(|p| p.pid)
            .collect())
    };
    // The dump's time, then 30 s to print it and quit (stretched).
    let finished = ctx.scale().poll(dump_at + 30.0, "Brindle started through cmd exiting", || {
        if cmd.try_wait().map_err(|e| e.to_string())?.is_none() {
            return Ok(None);
        }
        Ok(brindles()?.into_iter().all(|brindle| !winproc::alive(brindle)).then_some(()))
    });
    if let Err(why) = finished {
        brindles().unwrap_or_default().into_iter().for_each(winproc::kill);
        cmd.kill().ok();
        cmd.wait().ok();
        return Err(format!("{why}; see {label}.log"));
    }
    let text = std::fs::read_to_string(&dump).map_err(|e| format!("reading {}: {e}; see {label}.log", dump.display()))?;
    crate::brindle::hang_up_detached(ctx)?;
    let dump = Dump::parse(&text);
    if let Some(why) = crate::brindle::dump_when_failure(&dump, ctx.secs(dump_at), label) {
        return Err(why);
    }
    Ok(dump)
}

/// Runs `brindle agent Fake -p -` with `config` and no standard input or
/// output handle ([`winproc::start_without_stdin`]), and returns the
/// `brindle: ` line it printed, once it has exited with status 2.
fn refused_without_stdin(ctx: &Ctx, label: &str, config: &std::path::Path) -> Result<String> {
    let path = ctx.dir.join(format!("{label}.log"));
    let log = std::fs::File::create(&path).map_err(|e| format!("creating {}: {e}", path.display()))?;
    let mut command = Command::new(&ctx.bin);
    isolate(
        &mut command,
        &Isolation {
            config,
            state_dir: &crate::brindle::state_dir(ctx),
            server_dir: &ctx.server_dir,
            desktop_dir: &crate::brindle::desktop_dir(ctx),
            display: &ctx.display,
        },
    );
    command.args(["agent", "Fake", "-p", "-"]);
    let started = winproc::start_without_stdin(&command, &log)?;
    drop(log);
    let code = ctx.scale().poll(10.0, "brindle agent Fake -p - with no standard input exiting", || Ok(started.exit_code()));
    let code = match code {
        Ok(code) => code,
        Err(why) => {
            started.kill();
            return Err(format!("{why}; see {label}.log"));
        }
    };
    let text = std::fs::read_to_string(&path).map_err(|e| format!("reading {}: {e}", path.display()))?;
    ensure!(code == 2, "brindle agent Fake -p - with no standard input exited with {code}; see {label}.log");
    let said = text.lines().find(|line| line.starts_with("brindle: "));
    Ok(said.ok_or_else(|| format!("no `brindle: ` line; see {label}.log"))?.to_string())
}

// ---- the app icon (OpenSpec change `themed-app-icon`) ----

/// What `WM_GETICON` gives for Brindle's window's big icon: `set` when
/// Brindle gave the window one of its own, `none` while it shows the class
/// icon (the executable's), `no window` before it opens.
fn window_icon_probe(pid: u32) -> String {
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{ICON_BIG, SendMessageW, WM_GETICON};
    let Some(hwnd) = brindle_window(pid) else { return "no window".into() };
    // SAFETY: a query message to Brindle's own window, with plain values.
    let icon = unsafe { SendMessageW(hwnd, WM_GETICON, Some(WPARAM(ICON_BIG as usize)), Some(LPARAM(0))) };
    if icon.0 != 0 { "set".into() } else { "none".into() }
}

/// The icon location a shortcut names, read through the shell's own
/// `IShellLinkW`.
fn shortcut_icon_location(path: &std::path::Path) -> Result<String> {
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, IPersistFile, STGM_READ,
    };
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    use windows::core::{HSTRING, Interface as _};
    let failed = |e: windows::core::Error| format!("reading {}: {e}", path.display());
    // SAFETY: COM calls on objects made here, on this thread; the buffer
    // outlives the call that fills it.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().ok();
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(failed)?;
        let file: IPersistFile = link.cast().map_err(failed)?;
        file.Load(&HSTRING::from(path.as_os_str()), STGM_READ).map_err(failed)?;
        let mut buffer = [0u16; 1024];
        let mut index = 0;
        link.GetIconLocation(&mut buffer, &mut index).map_err(failed)?;
        let end = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
        Ok(String::from_utf16_lossy(&buffer[..end]))
    }
}

/// Points the shortcut at `path` at the icon `location`, as an install
/// from before the themed icon left it.
fn set_shortcut_icon_location(path: &std::path::Path, location: &str) -> Result<()> {
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, IPersistFile, STGM_READWRITE,
    };
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    use windows::core::{HSTRING, Interface as _};
    let failed = |e: windows::core::Error| format!("rewriting {}: {e}", path.display());
    // SAFETY: COM calls on objects made here, on this thread.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().ok();
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(failed)?;
        let file: IPersistFile = link.cast().map_err(failed)?;
        file.Load(&HSTRING::from(path.as_os_str()), STGM_READWRITE).map_err(failed)?;
        link.SetIconLocation(&HSTRING::from(location), 0).map_err(failed)?;
        file.Save(&HSTRING::from(path.as_os_str()), true).map_err(failed)?;
    }
    Ok(())
}

/// How many images an `.ico` file holds, from its header.
fn ico_images(path: &std::path::Path) -> Result<u16> {
    let bytes = std::fs::read(path).map_err(|e| format!("reading {}: {e}", path.display()))?;
    ensure!(bytes.len() >= 6 && bytes[..4] == [0, 0, 1, 0], "{} isn't an icon file", path.display());
    Ok(u16::from_le_bytes([bytes[4], bytes[5]]))
}

/// Runs `brindle ARGS` (a desktop command, which opens no window) with the
/// case's isolation and waits for it to exit successfully: as this process
/// is, or unelevated from an elevated one (`winproc::start_unelevated`,
/// through a cmd script setting the same variables `isolate` does), since
/// an elevated install leaves the shortcut's icon the executable's.
/// `Ok(false)` when it can't be started unelevated here.
fn desktop_command_unelevated(ctx: &Ctx, label: &str, args: &[&str]) -> Result<bool> {
    let config = ctx.dir.join("config.toml");
    let (out, log, done) =
        (ctx.dir.join(format!("{label}.out")), ctx.dir.join(format!("{label}.log")), ctx.dir.join(format!("{label}.done")));
    if !winproc::elevated().map_err(|e| format!("reading this process's token: {e}"))? {
        let mut command = Command::new(&ctx.bin);
        isolate(
            &mut command,
            &Isolation {
                config: &config,
                state_dir: &crate::brindle::state_dir(ctx),
                server_dir: &ctx.server_dir,
                desktop_dir: &crate::brindle::desktop_dir(ctx),
                display: &ctx.display,
            },
        );
        let file = |path: &std::path::Path| std::fs::File::create(path).map_err(|e| format!("creating {}: {e}", path.display()));
        let mut child =
            command.args(args).stdin(Stdio::null()).stdout(file(&out)?).stderr(file(&log)?).spawn().map_err(|e| e.to_string())?;
        let status = match ctx.scale().poll(10.0, &format!("brindle {} exiting", args.join(" ")), || {
            child.try_wait().map_err(|e| e.to_string())
        }) {
            Ok(status) => status,
            Err(why) => {
                child.kill().ok();
                return Err(format!("{why}; see {label}.log"));
            }
        };
        ensure!(status.success(), "brindle {} exited with {status}; see {label}.log", args.join(" "));
        return Ok(true);
    }
    let quote = |path: &std::path::Path| format!("\"{}\"", path.display());
    let body = [
        "@echo off".to_string(),
        format!("set \"BRINDLE_CONFIG={}\"", config.display()),
        format!("set \"BRINDLE_STATE_DIR={}\"", crate::brindle::state_dir(ctx).display()),
        format!("set \"BRINDLE_SERVER_DIR={}\"", ctx.server_dir.display()),
        format!("set \"BRINDLE_CACHE_DIR={}\"", crate::common::server::cache_dir(&ctx.server_dir).display()),
        format!("set \"BRINDLE_TEST_DESKTOP_DIR={}\"", crate::brindle::desktop_dir(ctx).display()),
        "set \"BRINDLE_NO_SCOPE=1\"".to_string(),
        format!("{} {} > {} 2> {}", quote(&ctx.bin), args.join(" "), quote(&out), quote(&log)),
        format!("echo %ERRORLEVEL% > {}", quote(&done)),
    ];
    let script = ctx.dir.join(format!("{label}.cmd"));
    std::fs::write(&script, body.join("\r\n") + "\r\n").map_err(|e| e.to_string())?;
    let cmd = match winproc::start_unelevated(&format!("cmd.exe /d /c \"{}\"", script.display())) {
        Ok(pid) => pid,
        Err(why) => {
            ctx.save(&format!("{label}.skipped"), &why);
            return Ok(false);
        }
    };
    let code = ctx.scale().poll(10.0, &format!("unelevated brindle {}", args.join(" ")), || {
        if let Ok(code) = std::fs::read_to_string(&done) {
            return Ok(Some(code.trim().to_string()));
        }
        ensure!(winproc::alive(cmd) || done.exists(), "the unelevated script ended without finishing; see {label}.log");
        Ok(None)
    });
    let code = match code {
        Ok(code) => code,
        Err(why) => {
            winproc::kill(cmd);
            return Err(why);
        }
    };
    ensure!(code == "0", "unelevated brindle {} exited with {code}; see {label}.log", args.join(" "));
    Ok(true)
}

/// The config theme's name in the case's config replaced by `theme`.
fn with_theme(theme: &str) -> String {
    CONFIG.replace("theme = \"e2e\"", &format!("theme = \"{theme}\""))
}

/// The window follows the global theme: with the case's `e2e` theme
/// Brindle gives its window an icon of its own (`window=themed`, and
/// `WM_GETICON` answers one), with brindle-dark none (`window=exe`, the
/// class icon). It needs no unelevated process, so it runs on an elevated
/// runner too.
fn app_icon(ctx: &Ctx) -> Result<Outcome> {
    let set = |seen: &str| seen == "set";
    let ran = run(ctx, "themed", &["terminal", "cmd"], &[], 6.0, Some(Probe { run: &window_icon_probe, done: &set }))?;
    ensure!(ran.during == "set", "the themed window's WM_GETICON: {}", ran.during);
    ensure!(ran.dump.icon_field("kind") == Some("themed"), "icon line {:?}", ran.dump.icon);
    ensure!(ran.dump.icon_field("window") == Some("themed"), "icon line {:?}", ran.dump.icon);
    // The probe runs until Brindle exits, by which time its window is gone,
    // so it reports what it saw over the run: `set` if the window ever had
    // an icon of its own, else `none` once a window showed.
    let seen = std::cell::Cell::new("no window");
    let over_the_run = |pid: u32| {
        match (window_icon_probe(pid).as_str(), seen.get()) {
            ("set", _) => seen.set("set"),
            ("none", "no window") => seen.set("none"),
            _ => {}
        }
        seen.get().to_string()
    };
    let ran = run_with(ctx, &with_theme("brindle-dark"), "shipped", &["terminal", "cmd"], &[], 4.0, Some(Probe { run: &over_the_run, done: &set }))?;
    ensure!(ran.during == "none", "the default theme's window has an icon of its own: {}", ran.during);
    ensure!(
        ran.dump.icon.as_deref().is_some_and(|line| line.starts_with("kind=shipped window=exe ")),
        "icon line {:?}",
        ran.dump.icon
    );
    Ok(Outcome::Pass)
}

/// An unelevated `--install-desktop` points the shortcut (in the case's
/// stand-in for the Start Menu) at `<state>\icons\brindle.ico`, which
/// holds eight images; a running instance with brindle-dark points a
/// shortcut from before this change back at it and writes the shipped
/// icon there (`launcher=updated`; elevated, `skipped:elevated` and
/// nothing touched); and `--uninstall-desktop` removes both. Skipped where
/// nothing can be started unelevated (an elevated runner with UAC off).
fn app_icon_install(ctx: &Ctx) -> Result<Outcome> {
    std::fs::write(ctx.dir.join("config.toml"), CONFIG).map_err(|e| e.to_string())?;
    if !desktop_command_unelevated(ctx, "install", &["--install-desktop"])? {
        return Ok(Outcome::Skip("can't run --install-desktop unelevated here; see install.skipped".into()));
    }
    let shortcut = crate::brindle::desktop_dir(ctx).join("Brindle.lnk");
    let icons = crate::brindle::state_dir(ctx).join("icons");
    let location = shortcut_icon_location(&shortcut)?;
    let ico = icons.join("brindle.ico");
    ensure!(
        location.eq_ignore_ascii_case(&ico.display().to_string()),
        "the shortcut's icon is {location:?}, not {}",
        ico.display()
    );
    ensure!(ico_images(&ico)? == 8, "{} doesn't hold eight images", ico.display());
    ensure!(icons.join("brindle-256.png").is_file(), "no toast icon in {}", icons.display());

    // A running instance refreshes the installed shortcut: one from before
    // this change (its icon the executable's) is pointed at the `.ico`,
    // which now holds the config theme's icon, brindle-dark's being the
    // shipped one. An elevated instance leaves both alone.
    let exe = ctx.bin.display().to_string();
    set_shortcut_icon_location(&shortcut, &exe)?;
    let elevated = winproc::elevated().map_err(|e| format!("reading this process's token: {e}"))?;
    let want = if elevated { "skipped:elevated" } else { "updated" };
    let args = ["terminal", "cmd", "--dump-when", &format!("launcher={want}")];
    let ran = run_with(ctx, &with_theme("brindle-dark"), "refresh", &args, &[], 6.0, None)?;
    ensure!(ran.dump.icon_field("launcher") == Some(want), "icon line {:?}", ran.dump.icon);
    let location = shortcut_icon_location(&shortcut)?;
    if elevated {
        ensure!(location == exe, "an elevated instance retargeted the shortcut to {location:?}");
    } else {
        ensure!(
            location.eq_ignore_ascii_case(&ico.display().to_string()),
            "the refreshed shortcut's icon is {location:?}, not {}",
            ico.display()
        );
        let shipped: &[u8] = include_bytes!("../../../assets/windows/brindle.ico");
        let on_disk = std::fs::read(&ico).map_err(|e| format!("reading {}: {e}", ico.display()))?;
        ensure!(on_disk == shipped, "{} doesn't hold the shipped icon after the refresh", ico.display());
    }

    if !desktop_command_unelevated(ctx, "uninstall", &["--uninstall-desktop"])? {
        return Ok(Outcome::Skip("can't run --uninstall-desktop unelevated here; see uninstall.skipped".into()));
    }
    ensure!(!shortcut.exists(), "{} is still there", shortcut.display());
    ensure!(!ico.exists() && !icons.join("brindle-256.png").exists(), "the generated icons are still in {}", icons.display());
    Ok(Outcome::Pass)
}

/// An elevated Brindle leaves the launchers alone: its `--install-desktop`
/// points the shortcut at the executable and writes no icon, and a running
/// one with that shortcut installed skips the refresh
/// (`launcher=skipped:elevated`). Needs an elevated runner; skipped
/// otherwise, since elevating would ask through UAC.
fn app_icon_elevated(ctx: &Ctx) -> Result<Outcome> {
    if !winproc::elevated().map_err(|e| format!("reading this process's token: {e}"))? {
        return Ok(Outcome::Skip("not elevated: needs an elevated runner (elevating here would ask through UAC)".into()));
    }
    std::fs::write(ctx.dir.join("config.toml"), CONFIG).map_err(|e| e.to_string())?;
    ensure!(install_as_this_process(ctx)?, "--install-desktop failed; see install.log");
    let shortcut = crate::brindle::desktop_dir(ctx).join("Brindle.lnk");
    let location = shortcut_icon_location(&shortcut)?;
    ensure!(location.to_ascii_lowercase().ends_with(".exe"), "the elevated install's shortcut icon is {location:?}");
    let icons = crate::brindle::state_dir(ctx).join("icons");
    ensure!(!icons.exists(), "an elevated install wrote {}", icons.display());
    let args = ["terminal", "cmd", "--dump-when", "launcher=skipped:elevated"];
    let ran = run(ctx, "elevated", &args, &[], 6.0, None)?;
    ensure!(ran.dump.icon_field("launcher") == Some("skipped:elevated"), "icon line {:?}", ran.dump.icon);
    Ok(Outcome::Pass)
}

/// `brindle --install-desktop` as this (elevated) process runs, with the
/// case's isolation.
fn install_as_this_process(ctx: &Ctx) -> Result<bool> {
    let mut command = Command::new(&ctx.bin);
    isolate(
        &mut command,
        &Isolation {
            config: &ctx.dir.join("config.toml"),
            state_dir: &crate::brindle::state_dir(ctx),
            server_dir: &ctx.server_dir,
            desktop_dir: &crate::brindle::desktop_dir(ctx),
            display: &ctx.display,
        },
    );
    let log = std::fs::File::create(ctx.dir.join("install.log")).map_err(|e| e.to_string())?;
    let mut child = command.arg("--install-desktop").stdin(Stdio::null()).stdout(Stdio::null()).stderr(log).spawn().map_err(|e| e.to_string())?;
    let status = match ctx.scale().poll(10.0, "brindle --install-desktop exiting", || child.try_wait().map_err(|e| e.to_string())) {
        Ok(status) => status,
        Err(why) => {
            child.kill().ok();
            return Err(why);
        }
    };
    Ok(status.success())
}
