//! Running Brindle: the test config, a timeline of checks and config
//! changes alongside it, and the `--dump-screen-after` output.

use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use crate::capture::{self, Image};
use crate::common::server::{Isolation, isolate};
use crate::common::trim_screen;
use crate::{Ctx, Result, ensure};

/// The test config's theme. Cases assert against these colors, so they
/// don't depend on Brindle's built-in themes.
pub mod theme {
    use crate::capture::Rgb;

    pub const FOREGROUND: Rgb = Rgb(0xc0, 0xc0, 0xc0);
    pub const BACKGROUND: Rgb = Rgb(0x10, 0x14, 0x18);
    pub const ACCENT: Rgb = Rgb(0xff, 0x88, 0x00);
    pub const ANSI: [Rgb; 16] = [
        Rgb(0x00, 0x00, 0x00),
        Rgb(0xe0, 0x40, 0x40),
        Rgb(0x40, 0xc0, 0x40),
        Rgb(0xe0, 0xe0, 0x40),
        Rgb(0x40, 0x80, 0xff),
        Rgb(0xd0, 0x40, 0xd0),
        Rgb(0x40, 0xd0, 0xd0),
        Rgb(0xd0, 0xd0, 0xd0),
        Rgb(0x60, 0x60, 0x60),
        Rgb(0xff, 0x60, 0x60),
        Rgb(0x60, 0xff, 0x60),
        Rgb(0xff, 0xff, 0x60),
        Rgb(0x60, 0xa0, 0xff),
        Rgb(0xff, 0x60, 0xff),
        Rgb(0x60, 0xff, 0xff),
        Rgb(0xff, 0xff, 0xff),
    ];
    pub const RED: Rgb = ANSI[1];
    pub const YELLOW: Rgb = ANSI[3];

    /// The window chrome's `background` token for the `e2e` theme: its
    /// background mixed 35% towards black (`Theme::ui_tokens`), which the
    /// tab strip is drawn in, and the gaps round the cards below it.
    pub const CHROME_BACKGROUND: Rgb = Rgb(0x0a, 0x0d, 0x10);
    /// The `border` token for the `e2e` theme: its background mixed 12%
    /// towards its foreground. A card's border is the same mix of its own
    /// terminal theme's colours (`Theme::card_border`), so an `e2e` tab's
    /// cards are drawn in it too.
    pub const CHROME_BORDER: Rgb = Rgb(0x25, 0x29, 0x2c);
    /// The window set's `muted` token for the `e2e` theme, a code block's
    /// surface and the person's bubble outside an agent zone:
    /// `CHROME_BACKGROUND` mixed 8% towards the foreground
    /// (`Theme::ui_tokens`; `FOREGROUND` is legible on the chrome's
    /// background as it is).
    pub const WINDOW_MUTED: Rgb = Rgb(0x19, 0x1b, 0x1e);
    /// The window set's `card` token for the `e2e` theme, an agent's
    /// bubble and a permission outside an agent zone: `CHROME_BACKGROUND`
    /// mixed 4% towards the foreground.
    pub const WINDOW_CARD: Rgb = Rgb(0x11, 0x14, 0x17);
    /// The window set's `popover` token for the `e2e` theme, a menu's
    /// panel: the same mix as its `card`.
    pub const WINDOW_POPOVER: Rgb = WINDOW_CARD;
    /// The zone set's `muted` token for the `e2e` theme, an agent zone's
    /// code block and the person's bubble in an `e2e` tab: `BACKGROUND`
    /// (the theme's own, `Theme::zone_tokens`) mixed 8% towards the
    /// foreground.
    pub const ZONE_MUTED: Rgb = Rgb(0x1e, 0x22, 0x25);
    /// An agent zone's code block fill in an `e2e` tab: the zone set's
    /// `input` (`CHROME_BORDER`) at 30% over `BACKGROUND`
    /// (`dark:bg-input/30`, the `e2e` theme being dark).
    pub const ZONE_CODE_FILL: Rgb = Rgb(0x16, 0x1a, 0x1e);
    /// The colours a highlighted code block's keywords and strings take in
    /// an `e2e` tab (OpenSpec change `agents-code-highlighting`): the
    /// theme's red, made legible on the code fill (lighter), and its cyan
    /// as it is. `src/theme.rs` checks them
    /// (`the_e2e_theme_gives_the_code_colours_the_e2e_harness_expects`).
    pub const CODE_KEYWORD: Rgb = Rgb(0xe6, 0x66, 0x66);
    pub const CODE_STRING: Rgb = Rgb(0x40, 0xd0, 0xd0);

    /// Find bar highlights in the `e2e` theme.
    pub const SEARCH_MATCH_BG: Rgb = Rgb(0x20, 0x50, 0x90);
    pub const SEARCH_MATCH_FG: Rgb = Rgb(0xf0, 0xf0, 0xf0);
    pub const SEARCH_FOCUSED_BG: Rgb = Rgb(0xff, 0x00, 0xa0);
    pub const SEARCH_FOCUSED_FG: Rgb = Rgb(0x00, 0x00, 0x00);

    /// The built-in `brindle-dark` theme's background, which an unknown theme
    /// name falls back to (`Theme::default`).
    pub const BRINDLE_DARK_BACKGROUND: Rgb = Rgb(0x1b, 0x1a, 0x18);

    /// The second theme, for reload checks.
    pub const ALT_FOREGROUND: Rgb = Rgb(0xa0, 0xa0, 0xa0);
    pub const ALT_BACKGROUND: Rgb = Rgb(0x28, 0x20, 0x20);
    /// The second theme's blue; its other ANSI colors are the first's.
    pub const ALT_BLUE: Rgb = Rgb(0x30, 0x60, 0xc0);
    /// The border of a zone's card in a theme of
    /// `ALT_FOREGROUND` on `ALT_BACKGROUND` (`e2e-alt`, and the cases' own
    /// themes with those colours): the background mixed 12% towards the
    /// foreground (`Theme::card_border`).
    pub const ALT_CARD_BORDER: Rgb = Rgb(0x36, 0x2f, 0x2f);
    /// An inactive zone header's title in such a theme: the foreground
    /// mixed 45% towards the background (#6a6666, 2.8:1 on it), pushed 5%
    /// towards white to reach 3:1 (`Theme::card_muted_foreground`).
    pub const ALT_CARD_MUTED: Rgb = Rgb(0x71, 0x6e, 0x6e);
    /// The zone set's `card` token in such a theme, an agent zone's agent
    /// bubble and permission: `ALT_BACKGROUND` (the theme's own,
    /// `Theme::zone_tokens`) mixed 4% towards `ALT_FOREGROUND`, which is
    /// legible on it as it is.
    pub const ALT_ZONE_CARD: Rgb = Rgb(0x2d, 0x25, 0x25);
    /// The zone set's `popover` token in such a theme, the zone header's
    /// menu: the same mix as its `card`.
    pub const ALT_ZONE_POPOVER: Rgb = ALT_ZONE_CARD;
    /// The zone set's `muted` token in such a theme, an agent zone's code
    /// block: `ALT_BACKGROUND` mixed 8% towards `ALT_FOREGROUND`.
    pub const ALT_ZONE_MUTED: Rgb = Rgb(0x32, 0x2a, 0x2a);
}

/// The test config, with `theme_name` as the global theme. Its one profile,
/// `Shell`, is the default.
pub fn config(theme_name: &str) -> String {
    config_with(theme_name, "Shell", "")
}

/// The test config with another default profile and extra top-level lines.
pub fn config_with(theme_name: &str, default_profile: &str, top: &str) -> String {
    use theme::*;
    let ansi: Vec<String> = ANSI.iter().map(|c| format!("\"{}\"", c.hex())).collect();
    let mut alt_ansi = ansi.clone();
    alt_ansi[4] = format!("\"{}\"", ALT_BLUE.hex());
    format!(
        r#"default_profile = "{default_profile}"
theme = "{theme_name}"
{top}padding = 6

[cursor]
blink = false

{tray}

[[profiles]]
name = "Shell"
{shell}

[themes.e2e]
foreground = "{fg}"
background = "{bg}"
accent = "{accent}"
ansi = [{ansi}]
search_match_background = "{match_bg}"
search_match_foreground = "{match_fg}"
search_focused_match_background = "{focused_bg}"
search_focused_match_foreground = "{focused_fg}"

[themes.e2e-alt]
foreground = "{alt_fg}"
background = "{alt_bg}"
accent = "{accent}"
ansi = [{alt_ansi}]
"#,
        fg = FOREGROUND.hex(),
        bg = BACKGROUND.hex(),
        accent = ACCENT.hex(),
        alt_fg = ALT_FOREGROUND.hex(),
        alt_bg = ALT_BACKGROUND.hex(),
        ansi = ansi.join(", "),
        alt_ansi = alt_ansi.join(", "),
        match_bg = SEARCH_MATCH_BG.hex(),
        match_fg = SEARCH_MATCH_FG.hex(),
        focused_bg = SEARCH_FOCUSED_BG.hex(),
        focused_fg = SEARCH_FOCUSED_FG.hex(),
        shell = SHELL_PROFILE,
        tray = TRAY_OFF,
    )
}

/// The test config's `[server]` table: no background indicator, so only
/// the tray cases start one ([`Run::tray`], [`TRAY_ON`]).
pub const TRAY_OFF: &str = "[server]\ntray = false";
/// What a tray case's config says instead of [`TRAY_OFF`].
pub const TRAY_ON: &str = "[server]\ntray = true";

/// The `Shell` profile's command: bash, or on Windows PowerShell 7 with the
/// prompt [`PROMPT`].
const SHELL_PROFILE: &str = if cfg!(windows) {
    r#"command = "pwsh.exe"
args = ["-NoLogo", "-NoProfile", "-NoExit", "-Command", "function prompt { 'PS> ' }"]"#
} else {
    r#"command = "bash"
args = ["--norc", "--noprofile"]"#
};

/// The `Shell` profile's prompt on Windows, as the screen shows it at a
/// line's end (without its trailing space).
pub const PROMPT: &str = "PS>";

enum Event {
    /// Rewrites the config with another theme (Brindle reloads it).
    Theme(&'static str),
    /// Runs a check or an action, given Brindle's pid; an error fails the run.
    Call(Box<dyn FnOnce(u32) -> Result + Send>),
}

/// One run of Brindle.
pub struct Run<'a> {
    ctx: &'a Ctx,
    label: &'static str,
    profile: &'static str,
    /// The config's global `theme`: `e2e`, the test config's own.
    theme: &'static str,
    /// Appended to the test config (after its tables).
    extra_config: String,
    /// Brindle should quit by itself (its window closed) before the dump.
    expect_exit: bool,
    /// A timeline call kills Brindle, so it prints no dump.
    expect_killed: bool,
    /// Brindle refuses to start, with exit status 1 and no dump
    /// ([`Run::expect_refused`]).
    expect_refused: bool,
    /// A pointer step may press nothing (`--- pointer-step missed`):
    /// without it, a miss fails the run ([`Run::expect_miss`]).
    expect_miss: bool,
    steps: Vec<String>,
    env: Vec<(String, String)>,
    timeline: Vec<(f64, Event)>,
    dump_at: f64,
    /// Dump this many seconds, unscaled, after the last step, in place of
    /// `dump_at` ([`Run::dump_after_last_step`]).
    dump_after_last_step: Option<f64>,
    capture_at: Option<f64>,
    /// Session restore: a plain launch (no `terminal PROFILE` or `--no-restore`), with the state in
    /// `<case dir>/state` as for every run.
    restore: bool,
    default_profile: &'static str,
    args: Vec<String>,
    /// `-e`'s command and arguments, when set.
    command: Vec<String>,
    /// Leave the sessions this run left detached for the next run to
    /// attach, instead of hanging them up when it exits.
    keep_detached: bool,
    /// The terminal padding, in place of the test config's 6.
    padding: Option<u32>,
    /// The config's `[server] tray`, in place of the test config's `false`.
    tray: bool,
    /// The steps' spacing in seconds before stretching, in place of 1.
    interval: Option<f64>,
    /// Run with no state directory, from the case directory
    /// ([`Run::no_state_dir`]).
    no_state_dir: bool,
    /// The run opens `brindle agent PROFILE` rather than `brindle
    /// terminal PROFILE` ([`Run::agent`]).
    agent: bool,
    /// Brindle's standard input ([`Run::stdin`]), else the harness's.
    stdin: Option<Stdin>,
    /// `--dump-when` texts ([`Run::dump_when`]): the dump comes once they
    /// show after the last step, `dump_at` its deadline.
    dump_when: Vec<String>,
}

/// What a run gives Brindle as its standard input ([`Run::stdin`]).
pub enum Stdin {
    /// A file, opened for reading.
    File(std::path::PathBuf),
    /// A pipe the harness writes these bytes into, then closes.
    Pipe(Vec<u8>),
}

/// The case server's sessions as `brindle-remote list` prints them
/// (`id<TAB>pid<TAB>attached|detached<TAB>…`), as `(id, attached)`. Empty
/// while no core runs: `list` never starts one.
/// An element step's position: `@` put after the modifiers of
/// `[MODS-]NAME[+FX,FY]` (`ctrl-link:2.0.0` is `ctrl-@link:2.0.0`). A
/// modifier is a leading word from Brindle's list followed by `-`.
pub fn element_pos(name: &str) -> String {
    let mut mods = String::new();
    let mut rest = name;
    while let Some((word, after)) = rest.split_once('-') {
        if !matches!(word, "ctrl" | "control" | "shift" | "alt" | "super" | "platform") {
            break;
        }
        mods.push_str(word);
        mods.push('-');
        rest = after;
    }
    format!("{mods}@{rest}")
}

pub fn listed_sessions(ctx: &Ctx) -> Result<Vec<(String, bool)>> {
    let out = Command::new(&ctx.helper)
        .arg("list")
        .env("BRINDLE_SERVER_DIR", &ctx.server_dir)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("running {}: {e}", ctx.helper.display()))?;
    parse_listing(out.status.success(), &String::from_utf8_lossy(&out.stdout), &String::from_utf8_lossy(&out.stderr))
}

/// What `brindle-remote list` printed as `(id, attached)`: an error naming
/// its stderr when it failed, since a failed `list` printing nothing looks
/// like a server with no sessions.
fn parse_listing(success: bool, stdout: &str, stderr: &str) -> Result<Vec<(String, bool)>> {
    ensure!(success, "`brindle-remote list` failed: {}", stderr.trim());
    Ok(stdout
        .lines()
        .filter_map(|line| {
            let fields: Vec<&str> = line.split('\t').collect();
            match fields.get(2) {
                Some(&"attached") => Some((fields[0].to_string(), true)),
                Some(&"detached") => Some((fields[0].to_string(), false)),
                _ => None,
            }
        })
        .collect())
}

/// Hangs up the case server's detached sessions and waits for them to go,
/// so the case's next Brindle (which attaches detached sessions at launch)
/// starts with only the tabs it asks for.
pub fn hang_up_detached(ctx: &Ctx) -> Result {
    // Only the terminal server (Linux and Windows) leaves sessions detached.
    if cfg!(not(any(target_os = "linux", windows))) {
        return Ok(());
    }
    let detached = || -> Result<Vec<String>> {
        Ok(listed_sessions(ctx)?.into_iter().filter(|(_, attached)| !attached).map(|(id, _)| id).collect())
    };
    let hung_up = detached()?;
    // A kill that failed matters only for a session that is still there
    // afterwards: one that ended by itself meanwhile makes `kill` fail too.
    let mut refused: Vec<String> = Vec::new();
    for id in &hung_up {
        let out = Command::new(&ctx.helper)
            .args(["kill", id])
            .env("BRINDLE_SERVER_DIR", &ctx.server_dir)
            .stdin(Stdio::null())
            .output()
            .map_err(|e| format!("running {} kill {id}: {e}", ctx.helper.display()))?;
        if !out.status.success() {
            refused.push(format!("kill {id}: {}", String::from_utf8_lossy(&out.stderr).trim()));
        }
    }
    if hung_up.is_empty() {
        return Ok(());
    }
    ctx.scale().poll(10.0, &format!("detached sessions {hung_up:?} ending"), || {
        let left = detached()?;
        if left.iter().any(|id| hung_up.contains(id)) {
            Err(format!("still listed: {left:?}; {}", if refused.is_empty() { "no kill failed".into() } else { refused.join("; ") }))
        } else {
            Ok(Some(()))
        }
    })
}

/// A thread's panic payload as text, for the error that reports it.
fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|text| (*text).to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "a payload that isn't text".into())
}

pub struct Output {
    pub dump: Dump,
    pub image: Option<Image>,
}

impl<'a> Run<'a> {
    /// `label` names the run's files in the case directory.
    pub fn new(ctx: &'a Ctx, label: &'static str) -> Self {
        Run {
            ctx,
            label,
            profile: "Shell",
            theme: "e2e",
            extra_config: String::new(),
            expect_exit: false,
            expect_killed: false,
            expect_refused: false,
            expect_miss: false,
            steps: Vec::new(),
            env: Vec::new(),
            timeline: Vec::new(),
            dump_at: 4.0,
            dump_after_last_step: None,
            capture_at: None,
            restore: false,
            default_profile: "Shell",
            args: Vec::new(),
            command: Vec::new(),
            keep_detached: false,
            padding: None,
            tray: false,
            interval: None,
            no_state_dir: false,
            agent: false,
            stdin: None,
            dump_when: Vec::new(),
        }
    }

    /// Starts with `brindle agent PROFILE` (an agent profile from
    /// [`Run::config`]) instead of `brindle terminal PROFILE`.
    pub fn agent(mut self, profile: &'static str) -> Self {
        self.profile = profile;
        self.agent = true;
        self
    }

    /// `brindle agent`'s first prompt (`-p TEXT`), for a run started with
    /// [`Run::agent`]. Not `prompt`: that name waits for a shell's prompt.
    pub fn first_prompt(mut self, text: &str) -> Self {
        self.args.extend(["-p".to_string(), text.to_string()]);
        self
    }

    /// Works in the case's directory, taken as outside any repository, so an
    /// agent zone gets no git badges on its line. In the suite's own
    /// directory, a repository, the badges come once the terminal server
    /// has read the git state, up to seconds later (it spaces a directory's
    /// reads); they sit on the line's own row and never move the
    /// conversation, but they can change which parts of the line fit, and a
    /// pointer step finds its element once and presses that point.
    pub fn no_git_row(self) -> Self {
        let dir = self.ctx.dir.to_string_lossy().into_owned();
        // Git looks for a repository in the directory itself, but no longer
        // in this one or above it.
        let above = self.ctx.dir.parent().unwrap_or(&self.ctx.dir).to_string_lossy().into_owned();
        self.arg("-d").arg(&dir).env("GIT_CEILING_DIRECTORIES", &above)
    }

    /// Gives Brindle `stdin` as its standard input (for `-p -`), in place
    /// of the harness's own.
    pub fn stdin(mut self, stdin: Stdin) -> Self {
        self.stdin = Some(stdin);
        self
    }

    /// Runs with no state directory: without the `BRINDLE_STATE_DIR` every
    /// other run gets, `HOME` and `XDG_STATE_HOME`, and from the case
    /// directory, where the state went when Brindle fell back on `.`.
    pub fn no_state_dir(mut self) -> Self {
        self.no_state_dir = true;
        self
    }

    /// Spaces the steps `secs` apart (stretched like the other delays)
    /// instead of one second, which also scales a `--wait-for` limit.
    pub fn step_interval(mut self, secs: f64) -> Self {
        self.interval = Some(secs);
        self
    }

    /// Launches without `-p`, with session restore on and its state in
    /// [`state_dir`].
    pub fn restore(mut self) -> Self {
        self.restore = true;
        self
    }

    pub fn default_profile(mut self, name: &'static str) -> Self {
        self.default_profile = name;
        self
    }

    /// Starts with `name` as the config's global theme in place of `e2e`,
    /// which needn't exist (an unknown one is what a check is for).
    pub fn initial_theme(mut self, name: &'static str) -> Self {
        self.theme = name;
        self
    }

    /// An extra command-line argument.
    pub fn arg(mut self, arg: &str) -> Self {
        self.args.push(arg.to_string());
        self
    }

    /// Keeps the sessions this run leaves detached (a quit leaves every
    /// local tab's), for the case to check or the next run to attach;
    /// otherwise they are hung up when Brindle exits.
    pub fn keep_detached(mut self) -> Self {
        self.keep_detached = true;
        self
    }

    /// `-e COMMAND ARGS…`, placed after every other argument, since `-e`
    /// takes the rest of the command line.
    pub fn command(mut self, argv: &[&str]) -> Self {
        self.command = argv.iter().map(|a| a.to_string()).collect();
        self
    }

    /// Types text into the active tab (`\r` is Enter). Steps run 1 s apart.
    pub fn send(mut self, text: &str) -> Self {
        self.steps.extend(["--send".to_string(), text.to_string()]);
        self
    }

    /// Sets an environment variable for Brindle (e.g. `RUST_LOG`; its log
    /// is `<label>.log`).
    pub fn env(mut self, key: &str, value: &str) -> Self {
        self.env.push((key.to_string(), value.to_string()));
        self
    }

    /// Starts with another profile (default `Shell`, the test config's local
    /// bash; others come from [`Run::config`]).
    pub fn profile(mut self, name: &'static str) -> Self {
        self.profile = name;
        self
    }

    /// Moves the mouse over `pos`, a cell of the active terminal (e.g.
    /// `ctrl-3,0`) or a named element (`@tab:1`), through the window's own
    /// input dispatch and hit-testing (Brindle's `--hover`, which uses no OS
    /// input). A hover's modifiers stay held until a later step changes
    /// them.
    pub fn hover(mut self, pos: &str) -> Self {
        self.steps.extend(["--hover".to_string(), pos.to_string()]);
        self
    }

    /// Presses the left button on `pos` (e.g. `0,0`) through the window's
    /// dispatch and holds it (`--press`); a [`Run::hover`] then drags.
    pub fn press(mut self, pos: &str) -> Self {
        self.steps.extend(["--press".to_string(), pos.to_string()]);
        self
    }

    /// Moves to `pos` with the held left button and releases it there,
    /// through the window's dispatch (`--release`).
    pub fn release(mut self, pos: &str) -> Self {
        self.steps.extend(["--release".to_string(), pos.to_string()]);
        self
    }

    /// Presses and releases the left button on `pos`, a cell or `@NAME`
    /// (`--click`).
    pub fn click(mut self, pos: &str) -> Self {
        self.steps.extend(["--click".to_string(), pos.to_string()]);
        self
    }

    /// Presses and releases the right button on `pos` (`--right-click`).
    pub fn right_click(mut self, pos: &str) -> Self {
        self.steps.extend(["--right-click".to_string(), pos.to_string()]);
        self
    }

    /// Clicks the left button on `pos` twice, the second with a click
    /// count of 2 (`--double-click`).
    pub fn double_click(mut self, pos: &str) -> Self {
        self.steps.extend(["--double-click".to_string(), pos.to_string()]);
        self
    }

    /// [`Run::hover`] on the element named `name` (`[MODS-]NAME[+FX,FY]`
    /// becomes `[MODS-]@NAME[+FX,FY]`; `ctrl-link:2.0.0`).
    pub fn hover_element(self, name: &str) -> Self {
        self.hover(&element_pos(name))
    }

    /// [`Run::click`] on the element named `name`.
    pub fn click_element(self, name: &str) -> Self {
        self.click(&element_pos(name))
    }

    /// Clicks the permission request's button named `name` as a person does,
    /// a step after the pointer came to it: a press counts once the button
    /// has been under it for half a second (OpenSpec change
    /// `agents-moved-request-guard`), and the click keeps the step interval
    /// after the hover, where it would run at once after a wait.
    pub fn answer_request(self, name: &str) -> Self {
        self.hover_element(name).click_element(name)
    }

    /// [`Run::double_click`] on the element named `name`.
    pub fn double_click_element(self, name: &str) -> Self {
        self.double_click(&element_pos(name))
    }

    /// [`Run::right_click`] on the element named `name`.
    pub fn right_click_element(self, name: &str) -> Self {
        self.right_click(&element_pos(name))
    }

    /// [`Run::press`] on the element named `name`.
    pub fn press_element(self, name: &str) -> Self {
        self.press(&element_pos(name))
    }

    /// [`Run::release`] on the element named `name`.
    pub fn release_element(self, name: &str) -> Self {
        self.release(&element_pos(name))
    }

    /// The run expects a pointer step to press nothing: its dump's
    /// `--- pointer-step missed` lines don't fail it (the case checks them
    /// through [`Dump::pointer_misses`]).
    pub fn expect_miss(mut self) -> Self {
        self.expect_miss = true;
        self
    }

    /// Adds TOML to the test config, e.g. a `[notifications]` table.
    pub fn config(mut self, text: &str) -> Self {
        self.extra_config.push_str(text);
        self
    }

    /// Turns the background indicator on (`[server] tray = true`), which
    /// the test config turns off, so this run's local zones start one.
    pub fn tray(mut self) -> Self {
        self.tray = true;
        self
    }

    /// Sets the config's terminal `padding` (logical pixels) instead of the
    /// test config's 6.
    pub fn padding(mut self, padding: u32) -> Self {
        self.padding = Some(padding);
        self
    }

    /// Expects Brindle to quit by itself before the dump is due (its only
    /// window closed): the run fails if a dump is printed instead. The
    /// returned dump is empty.
    pub fn expect_exit(mut self) -> Self {
        self.expect_exit = true;
        self
    }

    /// Expects a [`Run::call_at`] to kill Brindle before the dump: the run
    /// fails if Brindle exits successfully instead. The dump is empty.
    pub fn expect_killed(mut self) -> Self {
        self.expect_killed = true;
        self
    }

    /// Expects Brindle to refuse the launch: it exits with status 1 before
    /// it opens a window, so the run's dump is empty, and its reason is in
    /// the run's log. The run fails if Brindle starts instead.
    pub fn expect_refused(mut self) -> Self {
        self.expect_refused = true;
        self
    }

    /// Waits for `text` on the active terminal's screen before the next
    /// step (`--wait-for`, at most 30 step intervals). It takes a step's
    /// interval even when the text is already there, so it also spaces
    /// steps out, except in a ready-paced run ([`Run::dump_when`]), where it
    /// looks at once and the next step runs as soon as it ends: there it
    /// must name a text only the step before it produces.
    pub fn wait_for(mut self, text: &str) -> Self {
        self.steps.extend(["--wait-for".to_string(), text.to_string()]);
        self
    }

    /// Waits for `text` anywhere in the dump as it would print now (focus,
    /// palette, menus, zones, the settings dialog), before the next step
    /// (`--wait-for-dump`); otherwise as [`Run::wait_for`].
    pub fn wait_for_dump(mut self, text: &str) -> Self {
        self.steps.extend(["--wait-for-dump".to_string(), text.to_string()]);
        self
    }

    /// Dumps as soon as, after the last step, the dump holds `text` and
    /// every other `dump_when` text (`--dump-when`), the run's `dump_at`
    /// becoming the latest time. It makes the run ready-paced: a wait, and
    /// the step after a wait, run at once. A text that didn't show by the
    /// deadline fails the run. Not with a timeline event, a capture, an
    /// offset after the last step or an expected exit (`ready_conflicts`).
    pub fn dump_when(mut self, text: &str) -> Self {
        self.dump_when.push(text.to_string());
        self
    }

    /// Why this run can't be ready-paced, if it can't: each of these needs
    /// the fixed clock, or expects no dump.
    fn ready_conflicts(&self) -> Option<String> {
        if self.dump_when.is_empty() {
            return None;
        }
        let conflicts: Vec<&str> = [
            (!self.timeline.is_empty(), "a timeline event (call_at or theme_at)"),
            (self.capture_at.is_some(), "capture_at"),
            (self.dump_after_last_step.is_some(), "dump_after_last_step"),
            (self.expect_exit, "expect_exit"),
            (self.expect_killed, "expect_killed"),
        ]
        .into_iter()
        .filter_map(|(conflicts, what)| conflicts.then_some(what))
        .collect();
        (!conflicts.is_empty()).then(|| {
            format!("run {:?}: dump_when can't be given with {}, which need the fixed schedule", self.label, conflicts.join(", "))
        })
    }

    /// The arguments that drive the run: the steps, their interval, the
    /// dump's time and the `--dump-when` texts.
    fn timing_args(&self, dump_secs: f64) -> Vec<String> {
        let mut args = self.steps.clone();
        args.extend(match self.interval {
            Some(secs) => vec!["--step-interval".to_string(), self.ctx.secs(secs).to_string()],
            None => self.ctx.step_interval(),
        });
        args.extend(["--dump-screen-after".to_string(), dump_secs.to_string()]);
        for text in &self.dump_when {
            args.extend(["--dump-when".to_string(), text.clone()]);
        }
        args
    }

    /// Waits for the `Shell` profile's prompt on Windows, whose PowerShell
    /// takes a while to start; bash needs no wait.
    pub fn prompt(self) -> Self {
        if cfg!(windows) { self.wait_for(PROMPT) } else { self }
    }

    /// Calls `call` with Brindle's pid `secs` after Brindle starts (stretched
    /// like the other timeline events), on the timeline thread. Its error
    /// fails the run; later events wait for it to return.
    pub fn call_at(mut self, secs: f64, call: impl FnOnce(u32) -> Result + Send + 'static) -> Self {
        self.timeline.push((secs, Event::Call(Box::new(call))));
        self
    }

    /// Opens the find bar on the active terminal and searches for `text`.
    pub fn find(mut self, text: &str) -> Self {
        self.steps.extend(["--find".to_string(), text.to_string()]);
        self
    }

    pub fn action(mut self, name: &str) -> Self {
        self.steps.extend(["--action".to_string(), name.to_string()]);
        self
    }

    /// Presses a key (`tab`, `shift-tab`, `enter`) through Brindle's own key
    /// dispatch: its bindings, key listeners and keystroke observers, as a
    /// real key press reaches them. In-process, not OS input.
    pub fn key(mut self, keystroke: &str) -> Self {
        self.steps.extend(["--key".to_string(), keystroke.to_string()]);
        self
    }

    /// Counts focus as moved by `pointer` or `keyboard` from this step on,
    /// as a pointer press on a control or a key press would.
    pub fn modality(mut self, modality: &str) -> Self {
        self.steps.extend(["--modality".to_string(), modality.to_string()]);
        self
    }

    /// The active agent zone takes `path` as if it were dropped on it
    /// (`--attach-file`, OpenSpec change `agents-prompt-images`).
    pub fn attach_file(mut self, path: &std::path::Path) -> Self {
        self.steps.extend(["--attach-file".to_string(), path.display().to_string()]);
        self
    }

    /// Switches the config to another theme `secs` after Brindle starts.
    pub fn theme_at(mut self, secs: f64, theme: &'static str) -> Self {
        self.timeline.push((secs, Event::Theme(theme)));
        self
    }

    pub fn dump_at(mut self, secs: f64) -> Self {
        self.dump_at = secs;
        self.dump_after_last_step = None;
        self
    }

    /// Dumps `secs` after the last step, in place of [`Run::dump_at`]. The
    /// steps' times are scaled as usual, but `secs` is not: it is an offset
    /// measured against one of the app's own limits, which don't stretch
    /// with `BRINDLE_E2E_SLOW` (`testing R5`), so the caller names that
    /// limit beside the call. Brindle counts steps and dump from the same
    /// origin, so the gap on its own clock is exactly `secs`, unless a
    /// `--wait-for` step held the steps back.
    pub fn dump_after_last_step(mut self, secs: f64) -> Self {
        self.dump_after_last_step = Some(secs);
        self
    }

    /// When Brindle dumps, in seconds on its own clock, as passed to
    /// `--dump-screen-after`.
    fn dump_secs(&self) -> f64 {
        let ctx = self.ctx;
        match self.dump_after_last_step {
            Some(offset) => {
                let interval = ctx.secs(self.interval.unwrap_or(1.0));
                last_step_secs(self.steps.len() / 2, interval) + offset
            }
            None => ctx.secs(self.dump_at),
        }
    }

    /// Captures the window `secs` after it first appears, which is when
    /// Brindle's steps and dump start counting (other timeline events count
    /// from the spawn).
    pub fn capture_at(mut self, secs: f64) -> Self {
        self.capture_at = Some(secs);
        self
    }

    pub fn run(mut self) -> Result<Output> {
        let ctx = self.ctx;
        // A fault switch the case didn't declare would fail confusingly on a
        // build without it, instead of skipping (`testing R18`).
        if let Some(why) = self.env.iter().find_map(|(key, _)| crate::switches::undeclared(key, ctx.needs)) {
            return Err(why);
        }
        if let Some(why) = self.ready_conflicts() {
            return Err(why);
        }
        let dump_secs = self.dump_secs();
        let config_path = ctx.dir.join("config.toml");
        let mut text = config_with(self.theme, self.default_profile, "");
        if let Some(padding) = self.padding {
            text = text.replacen("\npadding = 6\n", &format!("\npadding = {padding}\n"), 1);
        }
        if self.tray {
            text = text.replacen(TRAY_OFF, TRAY_ON, 1);
        }
        text += &self.extra_config;
        std::fs::write(&config_path, text).map_err(|e| e.to_string())?;
        let log = std::fs::File::create(ctx.dir.join(format!("{}.log", self.label))).map_err(|e| e.to_string())?;

        let mut command = Command::new(&ctx.bin);
        // Every run has its own config, state and server directories (every
        // launch records the session, and must never touch the real one);
        // the case's own removals and additions come after.
        let state = state_dir(ctx);
        isolate(
            &mut command,
            &Isolation {
                config: &config_path,
                state_dir: &state,
                server_dir: &ctx.server_dir,
                desktop_dir: &desktop_dir(ctx),
                display: &ctx.display,
            },
        );
        if !self.restore {
            // `brindle terminal PROFILE` alone restores too; these runs
            // start clean. `--attach` opens a tab of its own and can't be
            // given with a subcommand, so an attaching run names none.
            if self.args.iter().any(|arg| arg == "--attach") {
                command.arg("--no-restore");
            } else {
                let subcommand = if self.agent { "agent" } else { "terminal" };
                command.args([subcommand, self.profile, "--no-restore"]);
            }
        }
        // A restoring run with a command still needs the subcommand, which
        // `-e` belongs to.
        let subcommand = if self.restore && !self.command.is_empty() { &["terminal"][..] } else { &[][..] };
        if self.no_state_dir {
            command.env_remove("BRINDLE_STATE_DIR").env_remove("HOME").env_remove("XDG_STATE_HOME").current_dir(&ctx.dir);
        }
        match &self.stdin {
            Some(Stdin::File(path)) => {
                let file = std::fs::File::open(path).map_err(|e| format!("opening {}: {e}", path.display()))?;
                command.stdin(file);
            }
            Some(Stdin::Pipe(_)) => {
                command.stdin(Stdio::piped());
            }
            None => {}
        }
        let mut child = command
            .args(&self.args)
            .args(self.timing_args(dump_secs))
            .args(subcommand)
            .args(if self.command.is_empty() { &[][..] } else { &["-e"][..] })
            .args(&self.command)
            .envs(self.env.iter().map(|(k, v)| (k, v)))
            .stdout(Stdio::piped())
            .stderr(log)
            .spawn()
            .map(Reaped)
            .map_err(|e| format!("starting {}: {e}", ctx.bin.display()))?;
        if let (Some(Stdin::Pipe(bytes)), Some(mut pipe)) = (&self.stdin, child.stdin.take()) {
            // Brindle reads it before it opens a window; the pipe closes
            // when `pipe` drops.
            std::io::Write::write_all(&mut pipe, bytes).map_err(|e| format!("writing Brindle's stdin: {e}"))?;
        }
        // Read while it runs: a dump longer than the pipe's buffer (a long
        // conversation's) would otherwise hold Brindle in its write.
        let reader = child.stdout.take().map(|mut out| {
            std::thread::spawn(move || {
                let mut text = String::new();
                out.read_to_string(&mut text).ok();
                text
            })
        });
        let started = Instant::now();
        // Captures count from the window's first appearance, as Brindle's
        // steps and dump do; the rest of the timeline counts from the spawn.
        let window_seen = self.capture_at.map(|_| capture::watch_window(&ctx.display, child.id(), ctx.secs(1.0)));

        // The timeline runs on its own thread, so captures can happen meanwhile.
        self.timeline.sort_by(|a, b| a.0.total_cmp(&b.0));
        let timeline: Vec<(f64, Event)> = std::mem::take(&mut self.timeline);
        let slow = ctx.secs(1.0);
        let config_for_reload = config_path.clone();
        let brindle_pid = child.id();
        let events = std::thread::spawn(move || -> Vec<String> {
            let mut errors = Vec::new();
            for (secs, event) in timeline {
                let due = started + Duration::from_secs_f64(secs * slow);
                std::thread::sleep(due.saturating_duration_since(Instant::now()));
                match event {
                    Event::Theme(theme) => {
                        if let Err(e) = std::fs::write(&config_for_reload, config(theme)) {
                            errors.push(format!("rewriting config: {e}"));
                        }
                    }
                    Event::Call(call) => {
                        if let Err(e) = call(brindle_pid) {
                            errors.push(e);
                        }
                    }
                }
            }
            errors
        });

        let mut image = None;
        if let (Some(at), Some(window_seen)) = (self.capture_at, window_seen) {
            let seen = window_seen.recv().map_err(|_| {
                format!(
                    "no viewable window for pid {} on {} within {:.1} s",
                    child.id(),
                    ctx.display,
                    ctx.secs(capture::WINDOW_WAIT_SECS)
                )
            })?;
            let due = seen + Duration::from_secs_f64(ctx.secs(at));
            std::thread::sleep(due.saturating_duration_since(Instant::now()));
            let captured = capture::grab(&ctx.display, child.id(), ctx.secs(1.0))?;
            let path = ctx.dir.join(format!("{}.ppm", self.label));
            captured.save_ppm(&path).map_err(|e| format!("saving {}: {e}", path.display()))?;
            image = Some(captured);
        }

        // The dump's time, then 30 s (stretched) to print it and quit.
        let deadline = started + Duration::from_secs_f64(dump_secs + ctx.secs(30.0));
        let mut backoff = crate::common::Backoff::default();
        let status = loop {
            if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
                break status;
            }
            if Instant::now() > deadline {
                return Err(format!("Brindle didn't exit; see {}.log", self.label));
            }
            backoff.wait();
        };
        let stdout = match reader {
            Some(reader) => reader.join().map_err(|payload| format!("the stdout reader panicked: {}", panic_message(&*payload)))?,
            None => String::new(),
        };
        ctx.save(&format!("{}.dump", self.label), &stdout);
        let errors = events.join().map_err(|payload| format!("the timeline thread panicked: {}", panic_message(&*payload)))?;
        ensure!(errors.is_empty(), "timeline: {}", errors.join("; "));
        if !self.keep_detached {
            hang_up_detached(ctx)?;
        }
        let dump = Dump::parse(&stdout);
        if let Some(why) = dump_when_failure(&dump, dump_secs, self.label) {
            return Err(why);
        }
        if let Some(why) = pointer_miss_failure(&dump, self.expect_miss, self.label) {
            return Err(why);
        }
        if self.expect_refused {
            ensure!(status.code() == Some(1), "Brindle exited with {status}, not status 1; see {}.log", self.label);
            ensure!(
                dump.tabs.is_empty() && dump.size.is_none(),
                "Brindle printed a dump though it refused to start; see {}.dump",
                self.label
            );
            return Ok(Output { dump, image });
        }
        if self.expect_killed {
            ensure!(!status.success(), "Brindle exited by itself ({status}); see {}.log", self.label);
            return Ok(Output { dump, image });
        }
        if self.expect_exit {
            ensure!(
                dump.tabs.is_empty() && dump.size.is_none(),
                "Brindle was still open at the dump; see {}.dump",
                self.label
            );
            ensure!(status.success(), "Brindle exited with {status}; see {}.log", self.label);
            return Ok(Output { dump, image });
        }
        ensure!(
            dump.size.is_some() || !dump.agent.is_empty() || dump.settings.is_some(),
            "no screen, agent zone or settings tab in the dump; see {}.log",
            self.label
        );
        Ok(Output { dump, image })
    }
}

/// Why a run whose pointer step pressed nothing fails, naming the steps and
/// the dump file; `None` with no miss, or when the run expects one
/// ([`Run::expect_miss`]).
pub fn pointer_miss_failure(dump: &Dump, expected: bool, label: &str) -> Option<String> {
    (!expected && !dump.pointer_misses.is_empty()).then(|| {
        let misses: Vec<String> = dump.pointer_misses.iter().map(|(pos, reason)| format!("{pos} ({reason})")).collect();
        format!("a pointer step pressed nothing: {}; see {label}.dump", misses.join(", "))
    })
}

/// Why a run whose `--dump-when` texts didn't show by the deadline
/// (`deadline_secs`, on Brindle's clock) fails, naming them and the dump
/// file; `None` when every one showed. A `dump_when` is an expectation.
pub fn dump_when_failure(dump: &Dump, deadline_secs: f64, label: &str) -> Option<String> {
    (!dump.dump_when_timeouts.is_empty()).then(|| {
        format!(
            "--dump-when {:?} didn't show by the {deadline_secs:.1} s deadline; see {label}.dump",
            dump.dump_when_timeouts
        )
    })
}

/// Brindle as `Run::run` spawned it. Dropping it kills Brindle if it is
/// still running and waits for it, so a run that fails early (no window to
/// capture, no exit by the deadline) never leaves it running into the next
/// case, where it would later die on a closed stdout.
struct Reaped(Child);

impl std::ops::Deref for Reaped {
    type Target = Child;
    fn deref(&self) -> &Child {
        &self.0
    }
}

impl std::ops::DerefMut for Reaped {
    fn deref_mut(&mut self) -> &mut Child {
        &mut self.0
    }
}

impl Drop for Reaped {
    fn drop(&mut self) {
        if let Ok(None) = self.0.try_wait() {
            self.0.kill().ok();
        }
        self.0.wait().ok();
    }
}

/// The session-restore state directory of every run in the case.
pub fn state_dir(ctx: &Ctx) -> std::path::PathBuf {
    ctx.dir.join("state")
}

/// The case's stand-in for the user's data directory and Start Menu
/// folder (`BRINDLE_TEST_DESKTOP_DIR`, `themed-app-icon`): `desktop` in its
/// directory, which nothing creates unless the case installs there.
pub fn desktop_dir(ctx: &Ctx) -> std::path::PathBuf {
    ctx.dir.join("desktop")
}

/// Where the active terminal's cells are, in logical window pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grid {
    pub x: f32,
    pub y: f32,
    pub cell_width: f32,
    pub line_height: f32,
    pub scale: f32,
}

/// The first words of an agent zone's dump lines ([`Dump::agent`]).
const AGENT_LINES: [&str; 48] = [
    "agent ",
    // The zone's git row (OpenSpec change `agents-git-status`).
    "git ",
    // The conversation's selection (OpenSpec change
    // `agents-chat-selection`).
    "agent-selection ",
    // The session's background work (OpenSpec change
    // `agents-air-background-work`): the shown conversation, the
    // subagents, the tasks, the goal, and the line, its menus, the
    // subagents' requests and the trim marker (`agents-breadcrumb-menus`).
    "shown ",
    "child ",
    "task ",
    "goal ",
    "line ",
    // Not `menu `: `--- menu items=` is an open popup menu's, below.
    "menu conversation",
    "menu tasks",
    "menu-item ",
    "ask ",
    "trimmed ",
    "startup ",
    "pending-option ",
    "attached ",
    "draft ",
    "login ",
    "note ",
    "commands ",
    "option ",
    "usage ",
    "limits ",
    "limit ",
    "session-info ",
    "plan ",
    "plan-item ",
    "completion",
    "steps ",
    "entry ",
    "block ",
    "link ",
    "citation ",
    "item ",
    "hunk ",
    "location ",
    "raw ",
    // A sent-files entry's files (OpenSpec change `agents-mcp-server`).
    "sent ",
    // The image view over the zone (OpenSpec change `agents-sent-files`).
    "image-view ",
    // A question's card and its summary (OpenSpec change
    // `agents-form-elicitation`).
    "card ",
    "field ",
    "preview ",
    "summary ",
    "working ",
    "queued ",
    "notices-hidden ",
    "conversation ",
    "prompt ",
];

/// Parsed `--dump-screen-after` output.
#[derive(Debug, Default)]
pub struct Dump {
    /// Tab titles, and which tab is active.
    pub tabs: Vec<(String, bool)>,
    pub size: Option<(u16, u16)>,
    /// The active terminal's `TermMode(...)` flags, as printed.
    pub mode: String,
    pub grid: Option<Grid>,
    /// The window's scale (`--- scale`), printed while the settings tab is
    /// the active one and no grid line is.
    pub scale: Option<f32>,
    /// The families in effect, preview included (`--- fonts`).
    pub fonts: Option<Fonts>,
    /// The window's config line, unescaped (`--- config`), when it shows one.
    pub config: Option<String>,
    /// The link under the mouse while hover feedback shows (`--- link`).
    pub link: Option<String>,
    pub screen: Vec<String>,
    /// The settings dialog's line, when it is open.
    pub settings: Option<String>,
    /// The palette's lines (its header first), when it is open.
    pub palette: Vec<String>,
    /// An open menu's lines, when one is open: its header without the
    /// prefix (`items=A|[B]|-|C highlighted=N|none`), then one line per item
    /// (`label  description  [keys]`).
    pub menu: Vec<String>,
    /// The focused text input, in a palette, the settings dialog or the
    /// find bar.
    pub input: Option<Input>,
    /// The active terminal's selected text, when there is a selection.
    pub selection: Option<String>,
    /// The active terminal's program status records (`--- status …`), one
    /// line each without the prefix.
    pub status: Vec<String>,
    /// The progress bars shown (`--- progress tab=N …` for each tab with
    /// one, then `--- progress zone=ID …` for the active tab's zones), one
    /// line each without the prefix.
    pub progress: Vec<String>,
    /// The active terminal's open contexts (`--- context …`), outermost
    /// first, one line each without the prefix.
    pub contexts: Vec<String>,
    /// The context badges shown (`--- badge tab=N …` for each tab with one,
    /// then `--- badge zone=ID …` for the active tab's zones), one line
    /// each without the prefix.
    pub badges: Vec<String>,
    /// The spinners shown in place of a working dot (`--- spinner tab=N`
    /// for each tab face with one, then `--- spinner zone=ID` for the
    /// active tab's zone headers), one line each without the prefix.
    pub spinners: Vec<String>,
    /// The app icon (`--- icon kind=… window=… launcher=…`), without the
    /// prefix; read its fields with [`Dump::icon_field`].
    pub icon: Option<String>,
    /// Whether the motion clock runs (`--- motion running|stopped`).
    pub motion: Option<String>,
    /// The label a mouse copy or paste shows at the pointer, while one isn't
    /// gone (`--- feedback kind=copied|pasted|nothing-to-paste`): the kind.
    pub feedback: Option<String>,
    /// The program's pointer shape on the active terminal's screen
    /// (`--- pointer shape=NAME screen=primary|alternate`), without the
    /// prefix; none while the pointer is Brindle's own.
    pub pointer: Option<String>,
    /// The pointer the active terminal's last painted frame chose for its
    /// grid (`--- grid-pointer NAME`, a CSS name such as `text`), without
    /// the prefix.
    pub grid_pointer: Option<String>,
    /// The active tab's zone header (`--- zones …`), when it has 2+ zones.
    pub zones: Option<String>,
    /// The active tab's zone lines (`--- zone …`), one line each without the prefix.
    pub zone_list: Vec<String>,
    /// The active terminal's find bar line, when it is open.
    pub find: Option<String>,
    /// Where keyboard focus is (`--- focus`): `terminal`, `palette`,
    /// `settings`, `tabs` (the tab strip), `menu`, `none` or `other`.
    pub focus: Option<String>,
    /// The focused settings-dialog control (`--- focus settings stop=…`):
    /// `section NAME` (a section's button), `Toggle Sidebar`, `list`,
    /// `close`, a field's or a button's label; an
    /// agent zone's stop (`--- focus agent stop=prompt|queued:remove|…`);
    /// the close confirmation's button (`--- focus confirm stop=cancel|close`).
    pub focus_stop: Option<String>,
    /// The close confirmation's line while it is open (`--- confirm close
    /// target=zone:ID|tab:N busy=…`, or `--- confirm clear target=zone:ID
    /// busy=…` for `/clear`), without the `--- confirm `.
    pub confirm: Option<String>,
    /// The window's secrets warning (`--- secrets warning="TEXT" unlock=BOOL`),
    /// without the prefix, while one shows (OpenSpec change `env-secrets`).
    pub secrets: Option<String>,
    /// The active zone's waiting overlay (`--- waiting-secrets vars=A,B
    /// reason=locked|unlocking|unavailable`), without the prefix, while its
    /// program waits for its secrets (OpenSpec change
    /// `secrets-editors-and-global-switch`).
    pub waiting_secrets: Option<String>,
    /// The active zone's overlay (`--- waiting-env reason="…"`), without the
    /// prefix, while its program waits for the base environment to be read
    /// (OpenSpec change `windows-env-from-registry`).
    pub waiting_env: Option<String>,
    /// How many unlock prompts the test stand-in store showed (`---
    /// secret-store prompts=N`), when the store is the stand-in (OpenSpec
    /// change `secrets-unlock-on-request`).
    pub secret_store_prompts: Option<usize>,
    /// The window's focus-visible modality (`modality=`): `keyboard` or
    /// `pointer`.
    pub modality: Option<String>,
    /// The `--wait-for` and `--wait-for-dump` texts that gave up (`--- wait-for timeout "TEXT"`,
    /// `--- wait-for-dump timeout "TEXT"`).
    pub wait_timeouts: Vec<String>,
    /// The `--wait-for` and `--wait-for-dump` texts still waiting at the dump
    /// (`--- wait-for pending "TEXT"`, `--- wait-for-dump pending "TEXT"`).
    pub wait_pending: Vec<String>,
    /// The steps not started when the dump was taken (`--- steps unstarted
    /// N`; none when every step started).
    pub steps_unstarted: usize,
    /// The named elements of the last frame, in a run with an element step
    /// (`--- hit NAME rect=X,Y,W,H[ hidden]`): name, rectangle, hidden.
    pub hits: Vec<(String, Rect, bool)>,
    /// The pointer steps that pressed nothing (`--- pointer-step missed
    /// "POS" reason=WORD`): the step's position and the reason.
    pub pointer_misses: Vec<(String, String)>,
    /// The `--dump-when` texts that didn't show by the deadline
    /// (`--- dump-when timeout "TEXT"`).
    pub dump_when_timeouts: Vec<String>,
    /// An active agent zone's block (`--- agent …`, `--- note …`, `--- entry …`,
    /// a question's `--- card …` and `--- summary …`, `--- queued …`,
    /// `--- conversation …`, `--- prompt …`), in place of a screen: one line
    /// each without the `--- `.
    pub agent: Vec<String>,
    /// The completion list's rows after `--- completion …`, in order, in
    /// the palette rows' form (OpenSpec change `agents-commands`).
    pub completion_rows: Vec<String>,
}

/// `--- fonts terminal="DejaVu Sans Mono" ui="Inter"`
#[derive(Debug, PartialEq)]
pub struct Fonts {
    pub terminal: String,
    pub ui: String,
}

fn parse_fonts(rest: &str) -> Option<Fonts> {
    let (terminal, ui) = rest.strip_prefix("terminal=")?.rsplit_once(" ui=")?;
    Some(Fonts { terminal: unquote(terminal)?, ui: unquote(ui)? })
}

/// `--- input text="split" cursor=4 selection=4..4`
#[derive(Debug, PartialEq)]
pub struct Input {
    pub text: String,
    pub cursor: usize,
    pub selection: (usize, usize),
}

fn parse_input(rest: &str) -> Option<Input> {
    let (text, fields) = rest.strip_prefix("text=")?.rsplit_once(" cursor=")?;
    let (cursor, selection) = fields.split_once(" selection=")?;
    let (start, end) = selection.split_once("..")?;
    // The text is Rust-debug quoted (an agent's prompt can hold line breaks).
    let text = unquote(text)?;
    Some(Input { text, cursor: cursor.parse().ok()?, selection: (start.parse().ok()?, end.parse().ok()?) })
}

/// A named element's painted rectangle, in logical window pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i64,
    pub y: i64,
    pub w: i64,
    pub h: i64,
}

/// `tab:0 rect=0,0,120,34[ hidden]`
fn parse_hit(rest: &str) -> Option<(String, Rect, bool)> {
    let (name, rect) = rest.rsplit_once(" rect=")?;
    let (rect, hidden) = match rect.strip_suffix(" hidden") {
        Some(rect) => (rect, true),
        None => (rect, false),
    };
    let numbers: Vec<i64> = rect.split(',').map(str::parse).collect::<std::result::Result<_, _>>().ok()?;
    let [x, y, w, h] = numbers[..] else { return None };
    Some((name.to_string(), Rect { x, y, w, h }, hidden))
}

/// `"@confirm:cancel" reason=absent`
fn parse_miss(rest: &str) -> Option<(String, String)> {
    let (pos, reason) = rest.rsplit_once(" reason=")?;
    Some((unquote(pos)?, reason.to_string()))
}

impl Dump {
    /// The rectangle of the element named `name` in the last frame, when
    /// it was painted and shows.
    pub fn hit(&self, name: &str) -> Option<Rect> {
        self.hits.iter().find(|(hit, _, hidden)| hit == name && !hidden).map(|(_, rect, _)| *rect)
    }

    /// The pointer steps that pressed nothing, as `(POS, reason)`.
    pub fn pointer_misses(&self) -> &[(String, String)] {
        &self.pointer_misses
    }

    pub fn parse(text: &str) -> Dump {
        let mut dump = Dump::default();
        let mut screen = Vec::new();
        let mut in_screen = false;
        // Lines after `--- completion …` up to the next `--- ` line are its rows.
        let mut in_completion = false;
        for line in text.lines() {
            if in_completion && !line.starts_with("--- ") {
                dump.completion_rows.push(line.to_string());
                continue;
            }
            in_completion = line.starts_with("--- completion");
            if let Some(rest) = line.strip_prefix("--- tab ") {
                let title = rest.split_once(' ').map(|(_, t)| t).unwrap_or("");
                let active = title.ends_with(" (active)");
                let title = title.trim_end_matches(" (active)").trim_matches('"').to_string();
                dump.tabs.push((title, active));
            } else if let Some(rest) = line.strip_prefix("--- screen ") {
                let size = rest.split(' ').next().unwrap_or("");
                dump.mode = rest.split_once(" mode ").map(|(_, m)| m.to_string()).unwrap_or_default();
                dump.size = size.split_once('x').and_then(|(c, r)| Some((c.parse().ok()?, r.parse().ok()?)));
                in_screen = true;
            } else if let Some(rest) = line.strip_prefix("--- grid ") {
                dump.grid = parse_grid(rest);
            } else if let Some(rest) = line.strip_prefix("--- scale ") {
                dump.scale = rest.trim().parse().ok();
            } else if let Some(rest) = line.strip_prefix("--- fonts ") {
                dump.fonts = parse_fonts(rest);
            } else if let Some(rest) = line.strip_prefix("--- config ") {
                dump.config = unquote(rest);
            } else if let Some(rest) = line.strip_prefix("--- link ").filter(|rest| !rest.starts_with("entry=")) {
                // A terminal's hovered link; an agent zone's links name
                // their entry and are agent lines.
                dump.link = Some(rest.to_string());
            } else if let Some(rest) = line.strip_prefix("--- selection ") {
                dump.selection = unquote(rest);
            } else if let Some(rest) = line.strip_prefix("--- dump-when timeout ") {
                dump.dump_when_timeouts.extend(unquote(rest));
                in_screen = false;
            } else if let Some(rest) =
                line.strip_prefix("--- wait-for timeout ").or_else(|| line.strip_prefix("--- wait-for-dump timeout "))
            {
                dump.wait_timeouts.extend(unquote(rest));
                in_screen = false;
            } else if let Some(rest) =
                line.strip_prefix("--- wait-for pending ").or_else(|| line.strip_prefix("--- wait-for-dump pending "))
            {
                dump.wait_pending.extend(unquote(rest));
                in_screen = false;
            } else if let Some(rest) = line.strip_prefix("--- steps unstarted ") {
                dump.steps_unstarted = rest.parse().unwrap_or(usize::MAX);
                in_screen = false;
            } else if let Some(rest) = line.strip_prefix("--- hit ") {
                dump.hits.extend(parse_hit(rest));
                in_screen = false;
            } else if let Some(rest) = line.strip_prefix("--- pointer-step missed ") {
                dump.pointer_misses.extend(parse_miss(rest));
                in_screen = false;
            } else if let Some(rest) = line.strip_prefix("--- status ") {
                dump.status.push(rest.to_string());
            } else if let Some(rest) = line.strip_prefix("--- progress ") {
                dump.progress.push(rest.to_string());
            } else if let Some(rest) = line.strip_prefix("--- context ") {
                dump.contexts.push(rest.to_string());
            } else if let Some(rest) = line.strip_prefix("--- badge ") {
                dump.badges.push(rest.to_string());
            } else if let Some(rest) = line.strip_prefix("--- spinner ") {
                dump.spinners.push(rest.to_string());
            } else if let Some(rest) = line.strip_prefix("--- icon ") {
                dump.icon = Some(rest.to_string());
                in_screen = false;
            } else if let Some(rest) = line.strip_prefix("--- motion ") {
                dump.motion = Some(rest.to_string());
                in_screen = false;
            } else if let Some(rest) = line.strip_prefix("--- feedback ") {
                dump.feedback = rest.strip_prefix("kind=").map(str::to_string);
            } else if let Some(rest) = line.strip_prefix("--- pointer ") {
                dump.pointer = Some(rest.to_string());
            } else if let Some(rest) = line.strip_prefix("--- grid-pointer ") {
                dump.grid_pointer = Some(rest.to_string());
            } else if let Some(rest) =
                line.strip_prefix("--- ").filter(|rest| AGENT_LINES.iter().any(|word| rest.starts_with(word)))
            {
                dump.agent.push(rest.to_string());
                in_screen = false;
            } else if let Some(rest) = line.strip_prefix("--- zones ") {
                dump.zones = Some(rest.to_string());
            } else if let Some(rest) = line.strip_prefix("--- zone ") {
                dump.zone_list.push(rest.to_string());
            } else if let Some(rest) = line.strip_prefix("--- settings ") {
                dump.settings = Some(rest.to_string());
                in_screen = false;
            } else if let Some(rest) = line.strip_prefix("--- palette ") {
                dump.palette.push(rest.to_string());
                in_screen = false;
            } else if let Some(rest) = line.strip_prefix("--- menu ") {
                dump.menu.push(rest.to_string());
                in_screen = false;
            } else if let Some(rest) = line.strip_prefix("--- input ") {
                dump.input = parse_input(rest);
                in_screen = false;
            } else if let Some(rest) = line.strip_prefix("--- find ") {
                dump.find = Some(rest.to_string());
                in_screen = false;
            } else if let Some(rest) = line.strip_prefix("--- confirm ") {
                dump.confirm = Some(rest.to_string());
                in_screen = false;
            } else if let Some(rest) = line.strip_prefix("--- secrets ") {
                dump.secrets = Some(rest.to_string());
            } else if let Some(rest) = line.strip_prefix("--- waiting-secrets ") {
                dump.waiting_secrets = Some(rest.to_string());
            } else if let Some(rest) = line.strip_prefix("--- waiting-env ") {
                dump.waiting_env = Some(rest.to_string());
            } else if let Some(rest) = line.strip_prefix("--- secret-store prompts=") {
                dump.secret_store_prompts = rest.parse().ok();
            } else if let Some(rest) = line.strip_prefix("--- focus ") {
                let (rest, modality) = rest.rsplit_once(" modality=").map_or((rest, None), |(r, m)| (r, Some(m)));
                // The settings dialog quotes its stop (a label); an agent
                // zone's and the close confirmation's are bare words.
                let (place, stop) =
                    rest.split_once(" stop=").map_or((rest, None), |(p, s)| (p, unquote(s).or_else(|| Some(s.to_string()))));
                dump.focus = Some(place.to_string());
                dump.focus_stop = stop;
                dump.modality = modality.map(str::to_string);
                in_screen = false;
            } else if !dump.palette.is_empty() && dump.input.is_none() && !in_screen {
                dump.palette.push(line.to_string());
            } else if !dump.menu.is_empty() && dump.input.is_none() && dump.focus.is_none() && !in_screen {
                dump.menu.push(line.to_string());
            } else if in_screen {
                screen.push(line);
            }
        }
        dump.screen = trim_screen(screen.into_iter());
        dump
    }

    /// A `key=value` field of the `--- icon` line (`kind`, `tile`, `coat`,
    /// `window`, `launcher`).
    pub fn icon_field(&self, key: &str) -> Option<&str> {
        self.icon.as_deref()?.split(' ').find_map(|f| f.strip_prefix(key)?.strip_prefix('='))
    }

    /// A `key=value` field of the agent zone's `--- agent` line (values
    /// without spaces: `state`, `turn`, `session`, …).
    pub fn agent_field(&self, key: &str) -> Option<&str> {
        let line = self.agent.iter().find_map(|line| line.strip_prefix("agent "))?;
        line.split(' ').find_map(|f| f.strip_prefix(key)?.strip_prefix('='))
    }

    /// The agent zone's login row (`--- login choice …` or `--- login
    /// running …`), each line without `login `.
    pub fn agent_logins(&self) -> Vec<&str> {
        self.agent.iter().filter_map(|line| line.strip_prefix("login ")).collect()
    }

    /// The agent zone's start steps (`--- startup step=S state=T "LABEL"`),
    /// each without `startup `, in order (OpenSpec change
    /// `agents-fast-start`).
    pub fn agent_startup(&self) -> Vec<&str> {
        self.agent.iter().filter_map(|line| line.strip_prefix("startup ")).collect()
    }

    /// The agent zone's pending starting options (`--- pending-option
    /// key="K" value="V"`), each without `pending-option `.
    pub fn agent_pending_options(&self) -> Vec<&str> {
        self.agent.iter().filter_map(|line| line.strip_prefix("pending-option ")).collect()
    }

    /// The agent zone's entries (`--- entry N KIND …`), each as `KIND …`
    /// without its id: `user "hi"`, `agent "Hello!"`.
    pub fn agent_entries(&self) -> Vec<&str> {
        self.agent
            .iter()
            .filter_map(|line| line.strip_prefix("entry ")?.split_once(' ').map(|(_, rest)| rest))
            .collect()
    }

    /// The conversation's selection (`--- agent-selection from=… to=…[
    /// dragging] "TEXT"`) as `from=… to=…[ dragging]` and its text, while
    /// there is one.
    pub fn agent_selection(&self) -> Option<(&str, String)> {
        self.agent.iter().find_map(|line| {
            let rest = line.strip_prefix("agent-selection ")?;
            let quote = rest.find(" \"")?;
            Some((&rest[..quote], unquote(&rest[quote + 1..])?))
        })
    }

    /// The working row's text (`--- working "TEXT"`), while it shows.
    pub fn agent_working(&self) -> Option<String> {
        self.agent.iter().find_map(|line| unquote(line.strip_prefix("working ")?))
    }

    /// Entry `entry`'s parts (`--- block entry=N part=P kind=K "TEXT"`),
    /// each as `part=P kind=K "TEXT"`.
    pub fn agent_blocks(&self, entry: u64) -> Vec<&str> {
        self.entry_lines("block ", entry)
    }

    /// The links in entry `entry`'s parts (`--- link entry=N part=P
    /// target="…" text="…" action=A`), each as `part=P target=… text=…
    /// action=A`.
    pub fn agent_links(&self, entry: u64) -> Vec<&str> {
        self.entry_lines("link ", entry)
    }

    /// The citations in entry `entry`'s parts (`--- citation entry=N
    /// part=P target="…" text="…" title="…" action=A`), each from `part=P`.
    pub fn agent_citations(&self, entry: u64) -> Vec<&str> {
        self.entry_lines("citation ", entry)
    }

    /// Tool call entry `entry`'s content items (`--- item entry=N index=I
    /// kind=K …`), each as `index=I kind=K …`.
    pub fn agent_items(&self, entry: u64) -> Vec<&str> {
        self.entry_lines("item ", entry)
    }

    /// Its diffs' hunks (`--- hunk entry=N index=I old=O new=W "LINES"`),
    /// each as `index=I old=O new=W "LINES"`.
    pub fn agent_hunks(&self, entry: u64) -> Vec<&str> {
        self.entry_lines("hunk ", entry)
    }

    /// Its raw values (`--- raw entry=N which=W "TEXT"`), each as `which=W
    /// "TEXT"`.
    pub fn agent_raws(&self, entry: u64) -> Vec<&str> {
        self.entry_lines("raw ", entry)
    }

    /// Sent-files entry `entry`'s files (`--- sent entry=N index=I name="…"
    /// path="…" bytes=B|why=W`), each as `index=I name="…" path="…"
    /// bytes=B|why=W`.
    pub fn agent_sent(&self, entry: u64) -> Vec<&str> {
        self.entry_lines("sent ", entry)
    }

    /// User entry `entry`'s attachments (`--- attached entry=N index=I
    /// kind=K …`, OpenSpec change `agents-prompt-context`), each as
    /// `index=I kind=K …`.
    pub fn agent_attached(&self, entry: u64) -> Vec<&str> {
        self.entry_lines("attached ", entry)
    }

    /// The prompt input's draft (`--- draft index=I kind=K …`), each
    /// without `draft `.
    pub fn agent_draft(&self) -> Vec<&str> {
        self.agent.iter().filter_map(|line| line.strip_prefix("draft ")).collect()
    }

    /// Entry `entry`'s line (`--- entry N KIND …`), without `entry N `.
    pub fn agent_entry(&self, entry: u64) -> Option<&str> {
        let prefix = format!("entry {entry} ");
        self.agent.iter().find_map(|line| line.strip_prefix(prefix.as_str()))
    }

    fn entry_lines(&self, word: &str, entry: u64) -> Vec<&str> {
        let prefix = format!("entry={entry} ");
        self.agent.iter().filter_map(|line| line.strip_prefix(word)?.strip_prefix(prefix.as_str())).collect()
    }

    /// A `key=value` field of the find line (values without spaces).
    pub fn find_field(&self, key: &str) -> Option<&str> {
        let line = self.find.as_deref()?;
        line.split(' ').find_map(|f| f.strip_prefix(key)?.strip_prefix('='))
    }

    /// The open palette list's highlighted row (`highlighted=N|none` on its
    /// header line): its index among the rows the dump lists, from 0, or
    /// `None` when nothing is highlighted.
    pub fn palette_highlighted(&self) -> Result<Option<usize>> {
        // The conversations palette's own line may come first.
        let header = self.palette.iter().find(|line| line.starts_with("list ")).ok_or("no palette list in the dump")?;
        // The query is quoted and may hold spaces, so the field is the last one.
        let field = header.rsplit_once(" highlighted=").ok_or_else(|| format!("no highlighted= on {header:?}"))?.1;
        match field {
            "none" => Ok(None),
            at => at.parse().map(Some).map_err(|_| format!("highlighted={at:?} on {header:?}")),
        }
    }

    pub fn grid(&self) -> Result<Grid> {
        self.grid.ok_or_else(|| "no grid line in the dump".to_string())
    }

    /// The window's scale: the grid line's, or the scale line's while the
    /// settings tab, which has no grid, is the active one.
    pub fn scale(&self) -> Result<f32> {
        self.grid.map(|grid| grid.scale).or(self.scale).ok_or_else(|| "no grid or scale line in the dump".to_string())
    }

    pub fn fonts(&self) -> Result<&Fonts> {
        self.fonts.as_ref().ok_or_else(|| "no fonts line in the dump".to_string())
    }
}

/// Undoes the Rust `{:?}` quoting of a string (the escapes it produces
/// for ordinary text).
fn unquote(text: &str) -> Option<String> {
    let inner = text.strip_prefix('"')?.strip_suffix('"')?;
    let mut out = String::new();
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next()? {
            'n' => out.push('\n'),
            't' => out.push('\t'),
            'r' => out.push('\r'),
            '0' => out.push('\0'),
            'u' => {
                let hex: String = chars.by_ref().skip(1).take_while(|&c| c != '}').collect();
                out.push(char::from_u32(u32::from_str_radix(&hex, 16).ok()?)?);
            }
            other => out.push(other),
        }
    }
    Some(out)
}

/// `origin=6,51 cell=8.4x18 scale=1`
fn parse_grid(text: &str) -> Option<Grid> {
    let field = |name: &str| text.split(' ').find_map(|f| f.strip_prefix(name));
    let (x, y) = field("origin=")?.split_once(',')?;
    let (w, h) = field("cell=")?.split_once('x')?;
    Some(Grid {
        x: x.parse().ok()?,
        y: y.parse().ok()?,
        cell_width: w.parse().ok()?,
        line_height: h.parse().ok()?,
        scale: field("scale=")?.parse().ok()?,
    })
}

/// When Brindle runs the last of `steps` steps spaced `interval` seconds
/// apart (already scaled), on its own clock: it waits half an interval,
/// then one interval before each step (`main.rs`'s step task).
fn last_step_secs(steps: usize, interval: f64) -> f64 {
    interval / 2.0 + steps as f64 * interval
}

pub fn self_test_dump_after_last_step() -> Result {
    ensure!(last_step_secs(0, 1.0) == 0.5, "no steps: {}", last_step_secs(0, 1.0));
    ensure!(last_step_secs(3, 1.0) == 3.5, "3 steps, 1 s apart: {}", last_step_secs(3, 1.0));
    // At `BRINDLE_E2E_SLOW=3` the interval is 3 s; the offset after it isn't
    // scaled.
    let dump = last_step_secs(4, 3.0) + 0.7;
    ensure!((dump - 14.2).abs() < 1e-9, "4 steps, 3 s apart, then 0.7 s: {dump}");

    // A run's own steps, at factor 3.
    let ctx = Ctx {
        name: "self-test",
        needs: &[],
        dir: std::env::temp_dir(),
        bin: std::path::PathBuf::new(),
        helper: std::path::PathBuf::new(),
        display: String::new(),
        server_dir: std::env::temp_dir(),
        fake_agent: std::path::PathBuf::new(),
        scale: crate::Scale::new(3.0),
    };
    let run = Run::new(&ctx, "self-test").action("new_tab").key("enter").dump_after_last_step(0.7);
    let dump = run.dump_secs();
    ensure!((dump - 8.2).abs() < 1e-9, "2 steps, 3 s apart, then 0.7 s: {dump}");
    let run = run.dump_at(4.0);
    ensure!(run.dump_secs() == 12.0, "dump_at(4) at factor 3: {}", run.dump_secs());
    // A fault switch the case didn't declare refuses the run before it launches.
    let refused = Run::new(&ctx, "self-test").env("BRINDLE_TEST_SINK_PANIC", "x").run();
    ensure!(
        refused.as_ref().err().is_some_and(|why| why.contains("BRINDLE_TEST_SINK_PANIC") && why.contains("needs")),
        "an undeclared switch gave {:?}",
        refused.map(|_| ())
    );
    Ok(())
}

/// `dump_when`'s checks before a run, its arguments and its failure.
pub fn self_test_ready() -> Result {
    let ctx = Ctx {
        name: "self-test",
        needs: &[],
        dir: std::env::temp_dir(),
        bin: std::path::PathBuf::new(),
        helper: std::path::PathBuf::new(),
        display: String::new(),
        server_dir: std::env::temp_dir(),
        fake_agent: std::path::PathBuf::new(),
        scale: crate::Scale::new(2.0),
    };
    let ready = || Run::new(&ctx, "self-test").send("echo hi\r").wait_for_dump("--- focus palette").dump_when("hi").dump_at(5.0);
    ensure!(ready().ready_conflicts().is_none(), "a plain ready run refused: {:?}", ready().ready_conflicts());
    ensure!(Run::new(&ctx, "x").call_at(1.0, |_| Ok(())).ready_conflicts().is_none(), "a fixed run refused");
    let conflicts: [(&str, Run); 6] = [
        ("call_at", ready().call_at(1.0, |_| Ok(()))),
        ("theme_at", ready().theme_at(1.0, "e2e")),
        ("capture_at", ready().capture_at(1.0)),
        ("dump_after_last_step", ready().dump_after_last_step(0.5)),
        ("expect_exit", ready().expect_exit()),
        ("expect_killed", ready().expect_killed()),
    ];
    for (what, run) in conflicts {
        let why = run.ready_conflicts().ok_or_else(|| format!("{what} with dump_when allowed"))?;
        let named = match what {
            "call_at" | "theme_at" => "a timeline event",
            other => other,
        };
        ensure!(why.contains(named) && why.contains("dump_when"), "{what}: {why}");
        // Refused before anything is spawned (the self-test's binary is
        // empty, so a spawn would fail with another message).
        let refused = run.run().err().unwrap_or_default();
        ensure!(refused == why, "{what}: run gave {refused:?}");
    }

    let run = ready().dump_when("bye");
    let args = run.timing_args(run.dump_secs());
    let expected = [
        "--send",
        "echo hi\r",
        "--wait-for-dump",
        "--- focus palette",
        "--step-interval",
        "2",
        "--dump-screen-after",
        "10",
        "--dump-when",
        "hi",
        "--dump-when",
        "bye",
    ];
    ensure!(args == expected, "a ready run's arguments: {args:?}");

    let dump = Dump::parse(
        "--- screen 10x2 mode TermMode(SHOW_CURSOR)\nhi\n--- focus terminal modality=keyboard\n\
         --- wait-for-dump timeout \"--- focus palette\"\n--- wait-for-dump pending \"two\\nlines\"\n\
         --- wait-for timeout \"x\"\n--- dump-when timeout \"bye\"\n--- dump-when timeout \"q \\\"z\\\"\"\n",
    );
    ensure!(dump.screen == ["hi"], "the screen ends at the wait lines: {:?}", dump.screen);
    ensure!(dump.wait_timeouts == ["--- focus palette", "x"], "wait timeouts {:?}", dump.wait_timeouts);
    ensure!(dump.wait_pending == ["two\nlines"], "pending {:?}", dump.wait_pending);
    ensure!(dump.dump_when_timeouts == ["bye", "q \"z\""], "dump-when timeouts {:?}", dump.dump_when_timeouts);
    let why = dump_when_failure(&dump, 10.0, "late").unwrap_or_default();
    ensure!(why == "--dump-when [\"bye\", \"q \\\"z\\\"\"] didn't show by the 10.0 s deadline; see late.dump", "{why}");
    ensure!(dump_when_failure(&Dump::parse("--- screen 1x1 mode M\n"), 10.0, "x").is_none(), "a matched dump failed");
    Ok(())
}

pub fn self_test_list() -> Result {
    let listing = "1\t10\tattached\t-\t-\tkill\t1s\t-\tbash\t/\n2\t11\tdetached\towned\t3s\tdetach\t5s\t-\tsh\t/\n";
    ensure!(
        parse_listing(true, listing, "") == Ok(vec![("1".into(), true), ("2".into(), false)]),
        "listing {:?}",
        parse_listing(true, listing, "")
    );
    ensure!(parse_listing(true, "", "") == Ok(Vec::new()), "no core is no sessions");
    let failed = parse_listing(false, "", "can't read the server directory: Not a directory\n");
    ensure!(
        failed.as_ref().is_err_and(|why| why.contains("failed") && why.contains("can't read the server directory")),
        "a failed list is an error with its stderr: {failed:?}"
    );
    ensure!(panic_message(&*Box::new("boom") as &(dyn std::any::Any + Send)) == "boom", "a str payload");
    ensure!(panic_message(&*Box::new(String::from("bang")) as &(dyn std::any::Any + Send)) == "bang", "a String payload");
    ensure!(panic_message(&*Box::new(7_u8) as &(dyn std::any::Any + Send)).contains("isn't text"), "another payload");
    Ok(())
}

/// The pointer helpers' arguments, and the `--- hit` and miss lines'
/// parsers (`debug-pointer-hook`, task 6.1).
pub fn self_test_pointer() -> Result {
    for (name, pos) in [
        ("tab:0", "@tab:0"),
        ("ctrl-link:2.0.0", "ctrl-@link:2.0.0"),
        ("ctrl-shift-2/stop", "ctrl-shift-@2/stop"),
        ("new-tab", "@new-tab"),
        ("shift-new-tab", "shift-@new-tab"),
        ("backdrop+0.02,0.02", "@backdrop+0.02,0.02"),
        ("settings-row:my-shell", "@settings-row:my-shell"),
    ] {
        ensure!(element_pos(name) == pos, "element_pos({name:?}) = {:?}, not {pos:?}", element_pos(name));
    }
    let dump = Dump::parse(
        "--- tab 1 \"bash\" (active)\n--- screen 2x1 mode TermMode(SHOW_CURSOR)\nhi\n\
         --- hit 2/stop rect=10,21,30,40\n--- hit entry:3 rect=0,-5,10,0 hidden\n--- hit tab:0 rect=0,0,100,20\n\
         --- motion stopped\n--- focus terminal modality=pointer\n--- wait-for timeout \"x\"\n\
         --- pointer-step missed \"@confirm:cancel\" reason=absent\n\
         --- pointer-step missed \"ctrl-@settings-row:a \\\"b\\\"\" reason=ambiguous\n--- steps unstarted 1\n",
    );
    ensure!(dump.screen == ["hi"], "the hit lines end the screen: {:?}", dump.screen);
    ensure!(dump.hit("2/stop") == Some(Rect { x: 10, y: 21, w: 30, h: 40 }), "hits {:?}", dump.hits);
    ensure!(dump.hit("tab:0") == Some(Rect { x: 0, y: 0, w: 100, h: 20 }), "hits {:?}", dump.hits);
    ensure!(dump.hit("entry:3").is_none() && dump.hits.len() == 3, "a hidden hit isn't one: {:?}", dump.hits);
    ensure!(dump.hits[1] == ("entry:3".to_string(), Rect { x: 0, y: -5, w: 10, h: 0 }, true), "hits {:?}", dump.hits);
    ensure!(
        dump.pointer_misses()
            == [
                ("@confirm:cancel".to_string(), "absent".to_string()),
                ("ctrl-@settings-row:a \"b\"".to_string(), "ambiguous".to_string())
            ],
        "misses {:?}",
        dump.pointer_misses()
    );
    ensure!(dump.wait_timeouts == ["x"] && dump.steps_unstarted == 1, "the lines around them still parse");
    ensure!(pointer_miss_failure(&dump, true, "run").is_none(), "an expected miss passes");
    let why = pointer_miss_failure(&dump, false, "run").unwrap_or_default();
    ensure!(why.contains("@confirm:cancel (absent)") && why.contains("run.dump"), "{why}");
    let clean = Dump::parse("--- screen 2x1 mode TermMode(SHOW_CURSOR)\nhi\n--- focus terminal modality=keyboard\n");
    ensure!(clean.hits.is_empty() && pointer_miss_failure(&clean, false, "run").is_none(), "no hits, no misses");
    // In a menu, a hit line isn't one of its rows.
    let menu = Dump::parse("--- menu items=A|B highlighted=0\nA\nB\n--- hit menu-item:0 rect=1,2,3,4\n--- focus menu modality=pointer\n");
    ensure!(menu.menu.len() == 3 && menu.hit("menu-item:0").is_some(), "menu {:?} hits {:?}", menu.menu, menu.hits);
    Ok(())
}

pub fn self_test_dump() -> Result {
    let dump = Dump::parse(
        "--- tab 1 \"bash\" (active)\n--- tab 2 \"vi\"\n--- screen 56x32 mode TermMode(SHOW_CURSOR)\n\
         --- grid origin=6,51.5 cell=8.4x18 scale=2\n--- fonts terminal=\"DejaVu Sans Mono\" ui=\".SystemUIFont\"\n\
         hello   \n\nworld\n\n\n",
    );
    let fonts = Fonts { terminal: "DejaVu Sans Mono".into(), ui: ".SystemUIFont".into() };
    ensure!(dump.fonts == Some(fonts), "fonts {:?}", dump.fonts);
    ensure!(dump.tabs == [("bash".into(), true), ("vi".into(), false)], "tabs {:?}", dump.tabs);
    ensure!(dump.size == Some((56, 32)), "size {:?}", dump.size);
    ensure!(dump.mode == "TermMode(SHOW_CURSOR)", "mode {:?}", dump.mode);
    let grid = Grid { x: 6.0, y: 51.5, cell_width: 8.4, line_height: 18.0, scale: 2.0 };
    ensure!(dump.grid == Some(grid), "grid {:?}", dump.grid);
    ensure!(dump.screen == ["hello", "", "world"], "screen {:?}", dump.screen);
    ensure!(dump.settings.is_none(), "settings {:?}", dump.settings);
    ensure!(dump.link.is_none(), "link {:?}", dump.link);
    let dump = Dump::parse(
        "--- screen 20x2 mode TermMode(SHOW_CURSOR)\n--- grid origin=0,0 cell=8x16 scale=1\n\
         --- link https://example.com/a\nsee https://example.com/a\n",
    );
    ensure!(dump.link.as_deref() == Some("https://example.com/a"), "link {:?}", dump.link);
    ensure!(dump.screen == ["see https://example.com/a"], "screen with a link {:?}", dump.screen);
    ensure!(dump.fonts.is_none(), "fonts {:?}", dump.fonts);
    // With no terminal, the fonts line follows the tabs.
    let dump = Dump::parse("--- tab 1 \"x\" (active)\n--- fonts terminal=\"Cascadia Mono\" ui=\"Segoe UI\"\n");
    ensure!(dump.fonts().map(|f| f.ui.as_str()) == Ok("Segoe UI"), "fonts without a terminal {:?}", dump.fonts);
    ensure!(dump.screen.is_empty(), "screen without a terminal {:?}", dump.screen);
    ensure!(dump.secret_store_prompts.is_none(), "secret-store {:?}", dump.secret_store_prompts);
    // The secrets lines follow the fonts line, and are not screen text.
    let dump = Dump::parse(
        "--- screen 2x1 mode TermMode(SHOW_CURSOR)\n--- fonts terminal=\"A\" ui=\"B\"\n\
         --- secrets warning=\"Secrets are locked\" unlock=true\n--- secret-store prompts=0\nhi\n",
    );
    ensure!(dump.secret_store_prompts == Some(0), "secret-store {:?}", dump.secret_store_prompts);
    ensure!(dump.secrets.as_deref() == Some("warning=\"Secrets are locked\" unlock=true"), "secrets {:?}", dump.secrets);
    ensure!(dump.screen == ["hi"], "screen after the secrets lines {:?}", dump.screen);
    ensure!(dump.selection.is_none(), "selection {:?}", dump.selection);
    ensure!(dump.config.is_none(), "config {:?}", dump.config);
    // The config line follows the fonts line, and is not screen text.
    let dump = Dump::parse(
        "--- screen 2x1 mode TermMode(SHOW_CURSOR)\n--- fonts terminal=\"A\" ui=\"B\"\n\
         --- config \"Config: unknown theme \\\"x\\\", using brindle-dark\"\nhi\n",
    );
    ensure!(
        dump.config.as_deref() == Some("Config: unknown theme \"x\", using brindle-dark"),
        "config {:?}",
        dump.config
    );
    ensure!(dump.screen == ["hi"], "screen after config {:?}", dump.screen);
    let dump = Dump::parse(
        "--- screen 2x1 mode TermMode(SHOW_CURSOR)\n--- selection \"one\\ntwo \\\"q\\\" \\u{1b}\"\nhi\n",
    );
    ensure!(dump.selection.as_deref() == Some("one\ntwo \"q\" \x1b"), "selection {:?}", dump.selection);
    ensure!(dump.screen == ["hi"], "screen after selection {:?}", dump.screen);
    let dump = Dump::parse(
        "--- screen 2x1 mode TermMode(SHOW_CURSOR)\n--- status state=done app=\"brew\"\n\
         --- status state=blocked id=\"b\" kind=auth\nhi\n",
    );
    ensure!(dump.status == ["state=done app=\"brew\"", "state=blocked id=\"b\" kind=auth"], "status {:?}", dump.status);
    ensure!(dump.screen == ["hi"], "screen after status {:?}", dump.screen);
    let dump = Dump::parse(
        "--- screen 2x1 mode TermMode(SHOW_CURSOR)\n--- progress tab=1 state=paused percent=70\n\
         --- progress zone=2 state=paused percent=70\n--- progress zone=1 state=normal percent=30\nhi\n",
    );
    ensure!(
        dump.progress
            == ["tab=1 state=paused percent=70", "zone=2 state=paused percent=70", "zone=1 state=normal percent=30"],
        "progress {:?}",
        dump.progress
    );
    ensure!(dump.screen == ["hi"], "screen after progress {:?}", dump.screen);
    let dump = Dump::parse(
        "--- screen 2x1 mode TermMode(SHOW_CURSOR)\n--- context id=\"s\" type=session\n\
         --- context id=\"e\" type=elevate label=\"root\"\n--- badge tab=1 kind=privileged label=\"root\" draw=icon\n\
         --- badge zone=1 kind=privileged label=\"root\" draw=icon\nhi\n",
    );
    ensure!(
        dump.contexts == ["id=\"s\" type=session", "id=\"e\" type=elevate label=\"root\""],
        "contexts {:?}",
        dump.contexts
    );
    ensure!(
        dump.badges == ["tab=1 kind=privileged label=\"root\" draw=icon", "zone=1 kind=privileged label=\"root\" draw=icon"],
        "badges {:?}",
        dump.badges
    );
    ensure!(dump.screen == ["hi"], "screen after contexts {:?}", dump.screen);
    // Spinners after the badges, before the screen's text; the motion line
    // after it, before the focus line, ends the screen.
    let dump = Dump::parse(
        "--- screen 2x1 mode TermMode(SHOW_CURSOR)\n--- spinner tab=2\n--- spinner zone=3\nhi\n\
         --- motion running\n--- focus terminal modality=keyboard\n",
    );
    ensure!(dump.spinners == ["tab=2", "zone=3"], "spinners {:?}", dump.spinners);
    ensure!(dump.motion.as_deref() == Some("running"), "motion {:?}", dump.motion);
    ensure!(dump.screen == ["hi"], "screen beside the spinners and motion {:?}", dump.screen);
    // The icon line (`themed-app-icon`), before the motion line, ends the
    // screen too.
    let dump = Dump::parse(
        "--- screen 2x1 mode TermMode(SHOW_CURSOR)\nhi\n\
         --- icon kind=themed tile=#1a1b26,#111219 coat=#b5cbfa,#7aa2f7,#5069a0 window=none launcher=skipped:not-installed\n\
         --- motion stopped\n",
    );
    ensure!(dump.screen == ["hi"], "screen before the icon line {:?}", dump.screen);
    ensure!(dump.icon_field("kind") == Some("themed"), "icon kind {:?}", dump.icon);
    ensure!(dump.icon_field("coat") == Some("#b5cbfa,#7aa2f7,#5069a0"), "icon coat {:?}", dump.icon);
    ensure!(dump.icon_field("launcher") == Some("skipped:not-installed"), "icon launcher {:?}", dump.icon);
    ensure!(dump.icon_field("window") == Some("none"), "icon window {:?}", dump.icon);
    ensure!(dump.pointer.is_none(), "no pointer line: {:?}", dump.pointer);
    ensure!(dump.feedback.is_none(), "no feedback line: {:?}", dump.feedback);
    for kind in ["copied", "pasted", "nothing-to-paste"] {
        let dump = Dump::parse(&format!(
            "--- screen 2x1 mode TermMode(SHOW_CURSOR)\n--- badge tab=1 kind=privileged label=\"root\" draw=icon\n\
             --- feedback kind={kind}\nhi\n"
        ));
        ensure!(dump.feedback.as_deref() == Some(kind), "feedback {:?}", dump.feedback);
        ensure!(dump.badges.len() == 1, "badges beside the feedback {:?}", dump.badges);
        ensure!(dump.screen == ["hi"], "screen after the feedback {:?}", dump.screen);
    }
    let dump = Dump::parse(
        "--- screen 2x1 mode TermMode(SHOW_CURSOR | ALT_SCREEN)\n--- pointer shape=crosshair screen=alternate\n\
         --- grid-pointer text\nhi\n",
    );
    ensure!(dump.pointer.as_deref() == Some("shape=crosshair screen=alternate"), "pointer {:?}", dump.pointer);
    ensure!(dump.grid_pointer.as_deref() == Some("text"), "grid pointer {:?}", dump.grid_pointer);
    ensure!(dump.screen == ["hi"], "screen after the pointer {:?}", dump.screen);
    // An agent zone's block, in place of a screen, before the palette and
    // focus lines.
    let dump = Dump::parse(
        "--- tab 1 \"Fake Agent\" (active)\n--- fonts terminal=\"A\" ui=\"B\"\n\
         --- agent zone=1 state=ready name=\"Fake Agent\" turn=ended:end_turn activity=done status=done link=up session=open \
         continue=none:not-ended\n\
         --- note \"gone\"\n--- entry 1 user \"hi there\"\n--- entry 2 agent \"Hello!\"\n\
         --- block entry=2 part=0 kind=paragraph \"Hello!\"\n\
         --- link entry=2 part=0 target=\"https://example.com\" text=\"Hello\" action=open\n\
         --- citation entry=2 part=0 target=\"https://docs.rs/gpui\" text=\"docs.rs\" action=open\n--- working \"Working…\"\n\
         --- queued waiting \"next\"\n\
         --- conversation entries=2 at=end\n--- prompt status=ready\n--- focus other modality=keyboard\n",
    );
    ensure!(dump.agent.len() == 11, "agent lines {:?}", dump.agent);
    ensure!(
        dump.agent_citations(2) == ["part=0 target=\"https://docs.rs/gpui\" text=\"docs.rs\" action=open"],
        "citations {:?}",
        dump.agent_citations(2)
    );
    // The lists' lines are agent lines; the completion's rows follow it.
    let lists = Dump::parse(
        "--- agent zone=1 state=ready\n--- commands count=2\n\
         --- option id=\"mode\" category=mode kind=select current=\"auto\" name=\"Mode\" choices=2\n\
         --- usage used=29754 size=400000 percent=7 level=normal label=\"7% context\"\n\
         --- limits level=high label=\"Week 81% · resets 2d\"\n\
         --- limit window=seven_day percent=81 resets=1796356800 status=warning shown\n\
         --- session-info updated=\"2026-11-28T19:05:19.463Z\" info={\"_meta\":{\"codex\":{}}}\n\
         --- prompt status=ready\n--- completion query=\"co\" highlighted=0\n/compact  <how>  Free up context\n\
         /context    Show usage\n/exit    Close this zone and end its agent  (Brindle)\n--- focus agent stop=prompt modality=keyboard\n",
    );
    ensure!(lists.agent.len() == 9, "agent lines {:?}", lists.agent);
    ensure!(lists.agent[3].starts_with("usage used=29754 "), "the usage line {:?}", lists.agent);
    ensure!(lists.agent[4].starts_with("limits level=high "), "the limits line {:?}", lists.agent);
    ensure!(lists.agent[5].starts_with("limit window=seven_day "), "the limit line {:?}", lists.agent);
    ensure!(lists.agent[6].starts_with("session-info updated="), "the session-info line {:?}", lists.agent);
    ensure!(lists.agent[8] == "completion query=\"co\" highlighted=0", "the completion line {:?}", lists.agent);
    ensure!(
        lists.completion_rows
            == ["/compact  <how>  Free up context", "/context    Show usage", "/exit    Close this zone and end its agent  (Brindle)"],
        "rows {:?}",
        lists.completion_rows
    );
    ensure!(lists.focus.as_deref() == Some("agent"), "focus after the rows {:?}", lists.focus);
    // The conversation's selection (OpenSpec change `agents-chat-selection`).
    let selection = Dump::parse(
        "--- agent zone=1 state=ready\n--- entry 2 agent \"a \\\"b\\\" c\"\n\
         --- agent-selection from=2.0.0:2 to=2.0.0:5 dragging \"\\\"b\\\"\"\n--- prompt status=ready\n",
    );
    ensure!(
        selection.agent_selection() == Some(("from=2.0.0:2 to=2.0.0:5 dragging", "\"b\"".to_string())),
        "the selection {:?}",
        selection.agent
    );
    ensure!(lists.agent_selection().is_none(), "no selection {:?}", lists.agent);
    // Brindle's `/clear` and `/rename` rows (OpenSpec change
    // `agents-clear-rename`), `/rename` with its hint.
    let zone_rows = Dump::parse(
        "--- agent zone=1 state=ready\n--- prompt status=ready\n--- completion query=\"\" highlighted=0\n\
         /clear    Start a new conversation with this agent  (Brindle)\n\
         /exit    Close this zone and end its agent  (Brindle)\n\
         /rename  <title>  Rename this conversation  (Brindle)\n--- focus agent stop=prompt modality=keyboard\n",
    );
    ensure!(
        zone_rows.completion_rows
            == [
                "/clear    Start a new conversation with this agent  (Brindle)",
                "/exit    Close this zone and end its agent  (Brindle)",
                "/rename  <title>  Rename this conversation  (Brindle)"
            ],
        "rows {:?}",
        zone_rows.completion_rows
    );
    // The plans' lines are agent lines (OpenSpec change `agents-plans`).
    let plans = Dump::parse(
        "--- agent zone=1 state=ready\n--- plan id=\"\" kind=items done=1 total=2 open=no current=\"Fix it\"\n\
         --- plan-item plan=\"\" index=0 status=completed priority=medium \"Read the test\"\n\
         --- plan id=\"design\" kind=markdown open=no title=\"Migration\" \"# Migration\"\n\
         --- prompt status=ready\n",
    );
    ensure!(plans.agent.len() == 5, "agent lines {:?}", plans.agent);
    ensure!(plans.agent[2].starts_with("plan-item plan=\"\" index=0 "), "the item line {:?}", plans.agent);
    ensure!(dump.agent_working().as_deref() == Some("Working…"), "working {:?}", dump.agent);
    ensure!(dump.agent_blocks(2) == ["part=0 kind=paragraph \"Hello!\""], "blocks {:?}", dump.agent_blocks(2));
    ensure!(dump.agent_blocks(1).is_empty() && dump.agent_links(1).is_empty(), "entry 1's {:?}", dump.agent);
    ensure!(
        dump.agent_links(2) == ["part=0 target=\"https://example.com\" text=\"Hello\" action=open"],
        "links {:?}",
        dump.agent_links(2)
    );
    ensure!(dump.link.is_none(), "an agent's link isn't the terminal's hovered one: {:?}", dump.link);
    // A tool call's content lines (agents-tool-content decision 12).
    let tool = Dump::parse(
        "--- agent zone=1 state=ready turn=working activity=working status=working link=up session=open \
         continue=none:not-ended\n\
         --- entry 3 tool call=\"c1\" kind=edit status=completed open=no items=1 \"Edit a\"\n\
         --- item entry=3 index=0 kind=diff op=modify path=\"/p/a\" added=1 removed=0 omitted=0\n\
         --- hunk entry=3 index=0 old=1 new=1 \"+x\"\n--- location entry=3 path=\"/p/a\"\n\
         --- raw entry=4 which=input \"{}\"\n--- prompt status=ready\n",
    );
    ensure!(tool.agent.len() == 7, "agent lines {:?}", tool.agent);
    ensure!(tool.agent_entry(3).is_some_and(|l| l.contains("open=no items=1")), "{:?}", tool.agent);
    ensure!(tool.agent_items(3) == ["index=0 kind=diff op=modify path=\"/p/a\" added=1 removed=0 omitted=0"], "{:?}", tool.agent);
    ensure!(tool.agent_hunks(3) == ["index=0 old=1 new=1 \"+x\""], "{:?}", tool.agent);
    ensure!(tool.agent_raws(4) == ["which=input \"{}\""] && tool.agent_raws(3).is_empty(), "{:?}", tool.agent);
    ensure!(dump.agent_field("state") == Some("ready") && dump.agent_field("session") == Some("open"), "{:?}", dump.agent);
    ensure!(dump.agent_field("zone") == Some("1") && dump.agent_field("missing").is_none(), "{:?}", dump.agent);
    // The login row, after the agent line.
    let login = Dump::parse(
        "--- tab 1 \"Fake Agent\" (active)\n\
         --- agent zone=1 state=login-required turn=idle activity=error status=error link=up session=open\n\
         --- login choice method=\"google\" kind=agent \"Log in with Google\"\n\
         --- login choice method=\"cli\" kind=terminal \"CLI\" args=\"login\" env=\"\" dropped=\"PATH\"\n\
         --- conversation entries=0 at=end\n--- prompt status=disabled\n--- focus other modality=keyboard\n",
    );
    // The start's steps and pending options, after the agent line.
    let starting = Dump::parse(
        "--- agent zone=1 state=starting turn=idle activity=idle status=idle link=up session=open continue=none:not-ended\n\
         --- startup step=connecting state=done \"Connected to the terminal server\"\n\
         --- startup step=launching state=running \"Starting Fake\"\n\
         --- pending-option key=\"mode\" value=\"plan\"\n\
         --- queued waiting \"early\"\n--- conversation entries=0 at=end\n--- prompt status=starting\n",
    );
    ensure!(
        starting.agent_startup()
            == [
                "step=connecting state=done \"Connected to the terminal server\"",
                "step=launching state=running \"Starting Fake\""
            ],
        "startup {:?}",
        starting.agent
    );
    ensure!(starting.agent_pending_options() == ["key=\"mode\" value=\"plan\""], "pending {:?}", starting.agent);
    // A clear's steps begin with the new conversation (OpenSpec change
    // `agents-clear-rename`).
    let clearing = Dump::parse(
        "--- agent zone=1 state=starting turn=idle activity=idle status=idle link=up session=open continue=none:not-ended\n\
         --- startup step=opening state=done \"Opened a new conversation\"\n\
         --- startup step=applying state=running \"Setting the conversation's options again\"\n\
         --- conversation entries=0 at=end\n--- prompt status=starting\n",
    );
    ensure!(
        clearing.agent_startup()
            == [
                "step=opening state=done \"Opened a new conversation\"",
                "step=applying state=running \"Setting the conversation's options again\""
            ],
        "startup {:?}",
        clearing.agent
    );
    ensure!(starting.agent.len() == 7, "agent lines with the start {:?}", starting.agent);
    ensure!(
        login.agent_logins()
            == [
                "choice method=\"google\" kind=agent \"Log in with Google\"",
                "choice method=\"cli\" kind=terminal \"CLI\" args=\"login\" env=\"\" dropped=\"PATH\""
            ],
        "logins {:?}",
        login.agent
    );
    ensure!(login.agent.len() == 5, "agent lines with a login row {:?}", login.agent);
    ensure!(dump.agent_logins().is_empty(), "no login row {:?}", dump.agent);
    ensure!(dump.agent_field("continue") == Some("none:not-ended"), "{:?}", dump.agent);
    ensure!(dump.agent_entries() == ["user \"hi there\"", "agent \"Hello!\""], "entries {:?}", dump.agent_entries());
    ensure!(dump.size.is_none() && dump.screen.is_empty(), "no screen {:?}", dump.screen);
    ensure!(dump.focus.as_deref() == Some("other"), "focus after the agent block {:?}", dump.focus);
    ensure!(Dump::parse("--- palette prompt \"Name\" text=\"\"\n").agent.is_empty(), "a palette prompt isn't an agent line");
    let dump = Dump::parse(
        "--- screen 2x1 mode TermMode(SHOW_CURSOR)\n--- zones count=2 active=2\n\
         --- zone id=1 rect=0,0,0.5,1 kind=terminal profile=\"Shell\"\n\
         --- zone id=2 rect=0.5,0,0.5,1 kind=agent profile=\"Fake\" active\nhi\n",
    );
    ensure!(dump.zones.as_deref() == Some("count=2 active=2"), "zones {:?}", dump.zones);
    ensure!(
        dump.zone_list
            == ["id=1 rect=0,0,0.5,1 kind=terminal profile=\"Shell\"", "id=2 rect=0.5,0,0.5,1 kind=agent profile=\"Fake\" active"],
        "zone_list {:?}",
        dump.zone_list
    );
    ensure!(dump.screen == ["hi"], "screen after zones {:?}", dump.screen);
    let dump = Dump::parse("--- screen 2x1 mode TermMode(SHOW_CURSOR)\nhi\n--- settings section=Theme mode=list\n");
    ensure!(dump.screen == ["hi"], "screen before settings {:?}", dump.screen);
    ensure!(dump.settings.as_deref() == Some("section=Theme mode=list"), "settings {:?}", dump.settings);
    let dump = Dump::parse("--- tab 1 \"Settings\" (active)\n--- scale 1.25\n--- settings section=Theme mode=list\n");
    ensure!(dump.scale().ok() == Some(1.25) && dump.size.is_none(), "scale {:?} size {:?}", dump.scale, dump.size);
    let dump = Dump::parse(
        "--- screen 2x1 mode TermMode(SHOW_CURSOR)\nhi\n--- palette list query=\"splt\"\nSplit Terminal Right  [ctrl-shift-e]\n\
         --- input text=\"split\" cursor=4 selection=1..4\n",
    );
    ensure!(dump.screen == ["hi"], "screen before the palette {:?}", dump.screen);
    ensure!(dump.palette == ["list query=\"splt\"", "Split Terminal Right  [ctrl-shift-e]"], "palette {:?}", dump.palette);
    let input = Input { text: "split".into(), cursor: 4, selection: (1, 4) };
    ensure!(dump.input == Some(input), "input {:?}", dump.input);
    ensure!(dump.palette_highlighted().is_err(), "a header with no highlighted= has none to read");
    let dump = Dump::parse(
        "--- palette list query=\"a highlighted=9\" highlighted=2\nbuild  /tmp · 5m ago\nlogs\nvim\n\
         --- input text=\"\" cursor=0 selection=0..0\n",
    );
    ensure!(dump.palette_highlighted() == Ok(Some(2)), "highlighted {:?}", dump.palette_highlighted());
    ensure!(dump.palette.len() == 4, "the rows after the header {:?}", dump.palette);
    let dump = Dump::parse("--- palette list query=\"\" highlighted=none\nA8  listing sessions…\n");
    ensure!(dump.palette_highlighted() == Ok(None), "highlighted {:?}", dump.palette_highlighted());
    // The conversations palette's line comes before its list (`agents-session-list`).
    let dump = Dump::parse(
        "--- palette conversations profile=\"Fake\" dir=\"~/src\" state=listed more=no\n\
         --- palette list query=\"\" highlighted=1\nFirst\nUntitled c2\n",
    );
    ensure!(dump.palette_highlighted() == Ok(Some(1)), "highlighted {:?}", dump.palette_highlighted());
    ensure!(dump.palette.len() == 4 && dump.palette[3] == "Untitled c2", "palette {:?}", dump.palette);
    ensure!(Dump::parse("--- palette prompt \"Name\" text=\"\"\n").palette_highlighted().is_err(), "a prompt has no list");
    ensure!(Dump::parse("nothing").palette_highlighted().is_err(), "no palette, no highlight");
    let line = "--- settings section=Profiles mode=editor name=\"Shell\" field=\"Theme\" theme=\"e2e-alt\" default=true invalid=[] can_save=true error=None\n";
    let dump = Dump::parse(line);
    let settings = dump.settings.as_deref().unwrap_or("");
    ensure!(settings.starts_with("section=Profiles mode=editor") && settings.contains("theme=\"e2e-alt\""), "settings {settings:?}");
    ensure!(Dump::parse("nothing").size.is_none(), "size from nothing");
    let dump = Dump::parse(
        "--- screen 2x1 mode TermMode(SHOW_CURSOR)\nhi\n\
         --- find query=\"x\" case=false regex=false count=11 index=1 focused=10,0 invalid=false\n",
    );
    ensure!(dump.screen == ["hi"], "screen before find {:?}", dump.screen);
    ensure!(dump.find_field("count") == Some("11"), "count {:?}", dump.find_field("count"));
    ensure!(dump.find_field("focused") == Some("10,0"), "focused {:?}", dump.find_field("focused"));
    ensure!(dump.find_field("nope").is_none(), "missing field");
    let dump = Dump::parse("--- screen 2x1 mode TermMode(SHOW_CURSOR)\nhi\n--- focus terminal modality=keyboard\n");
    ensure!(dump.screen == ["hi"], "screen before focus {:?}", dump.screen);
    ensure!(dump.focus.as_deref() == Some("terminal"), "focus {:?}", dump.focus);
    ensure!(dump.focus_stop.is_none(), "stop {:?}", dump.focus_stop);
    ensure!(dump.modality.as_deref() == Some("keyboard"), "modality {:?}", dump.modality);
    let dump = Dump::parse(
        "--- palette list query=\"\"\nrow\n--- input text=\"\" cursor=0 selection=0..0\n--- focus palette modality=pointer\n",
    );
    ensure!(dump.palette == ["list query=\"\"", "row"], "palette before focus {:?}", dump.palette);
    ensure!(dump.focus.as_deref() == Some("palette"), "focus after the palette {:?}", dump.focus);
    ensure!(dump.focus_stop.is_none(), "stop {:?}", dump.focus_stop);
    ensure!(dump.modality.as_deref() == Some("pointer"), "modality {:?}", dump.modality);
    let dump = Dump::parse("--- focus settings stop=\"Font size\" modality=keyboard\n");
    ensure!(dump.focus.as_deref() == Some("settings"), "focus {:?}", dump.focus);
    ensure!(dump.focus_stop.as_deref() == Some("Font size"), "stop {:?}", dump.focus_stop);
    ensure!(dump.confirm.is_none(), "no confirmation {:?}", dump.confirm);
    // The close confirmation's line and its bare-word stop.
    let dump = Dump::parse(
        "--- tab 1 \"Fake Agent\" (active)\n--- prompt status=streaming\n\
         --- confirm close target=zone:1 busy=1:working\n--- focus confirm stop=cancel modality=keyboard\n",
    );
    ensure!(dump.confirm.as_deref() == Some("close target=zone:1 busy=1:working"), "confirm {:?}", dump.confirm);
    ensure!(dump.focus.as_deref() == Some("confirm") && dump.focus_stop.as_deref() == Some("cancel"), "{:?}", dump.focus_stop);
    // `/clear`'s confirmation is the same dialog (OpenSpec change
    // `agents-clear-rename`).
    let dump = Dump::parse("--- confirm clear target=zone:1 busy=1:blocked\n--- focus confirm stop=close modality=keyboard\n");
    ensure!(dump.confirm.as_deref() == Some("clear target=zone:1 busy=1:blocked"), "confirm {:?}", dump.confirm);
    ensure!(dump.focus_stop.as_deref() == Some("close"), "{:?}", dump.focus_stop);
    let dump = Dump::parse("--- focus agent stop=permission:5:allow-once modality=keyboard\n");
    ensure!(dump.focus.as_deref() == Some("agent"), "focus {:?}", dump.focus);
    ensure!(dump.focus_stop.as_deref() == Some("permission:5:allow-once"), "stop {:?}", dump.focus_stop);
    let dump = Dump::parse(
        "--- screen 2x1 mode TermMode(SHOW_CURSOR)\nhi\n--- menu items=Shell|[Off]|Other highlighted=0\n\
         Shell  bash  [ctrl-alt-1]\nOff\nOther  sh · /tmp  [ctrl-alt-3]\n--- focus menu modality=keyboard\n",
    );
    ensure!(dump.screen == ["hi"], "screen before the menu {:?}", dump.screen);
    ensure!(
        dump.menu
            == [
                "items=Shell|[Off]|Other highlighted=0",
                "Shell  bash  [ctrl-alt-1]",
                "Off",
                "Other  sh · /tmp  [ctrl-alt-3]"
            ],
        "menu {:?}",
        dump.menu
    );
    ensure!(dump.palette.is_empty(), "palette {:?}", dump.palette);
    ensure!(dump.focus.as_deref() == Some("menu"), "focus after the menu {:?}", dump.focus);
    let dump = Dump::parse("--- screen 2x1 mode TermMode(SHOW_CURSOR)\nhi\n--- focus terminal modality=keyboard\n");
    ensure!(dump.wait_timeouts.is_empty() && dump.wait_pending.is_empty(), "waits from a dump without any");
    let dump = Dump::parse(
        "--- screen 2x1 mode TermMode(SHOW_CURSOR)\nhi\n--- focus terminal modality=keyboard\n\
         --- wait-for timeout \"NEVER\"\n--- wait-for pending \"a\\nb \\\"q\\\"\"\n--- wait-for timeout \"two\"\n",
    );
    ensure!(dump.wait_timeouts == ["NEVER", "two"], "timeouts {:?}", dump.wait_timeouts);
    ensure!(dump.wait_pending == ["a\nb \"q\""], "pending {:?}", dump.wait_pending);
    ensure!(dump.screen == ["hi"], "screen before the wait lines {:?}", dump.screen);
    let dump = Dump::parse("--- screen 2x1 mode TermMode(SHOW_CURSOR)\nhi\n--- wait-for pending \"x\"\nlate\n");
    ensure!(dump.screen == ["hi"], "a wait line ends the screen {:?}", dump.screen);
    ensure!(dump.steps_unstarted == 0, "no steps line, none unstarted: {}", dump.steps_unstarted);
    let dump = Dump::parse("--- screen 2x1 mode TermMode(SHOW_CURSOR)\nhi\n--- steps unstarted 2\nlate\n");
    ensure!(dump.steps_unstarted == 2 && dump.screen == ["hi"], "steps {} screen {:?}", dump.steps_unstarted, dump.screen);
    Ok(())
}
