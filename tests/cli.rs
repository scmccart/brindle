//! The built `brindle` run as a program, for the runs that end before any
//! window opens (OpenSpec change `e2e-move-down`, design D7, the
//! `cli-process` harness): usage errors, an unknown profile, a removed
//! option, `--list-fault-switches` and the agent launch refusals. Each run
//! gets its own config, state and server directories in a temporary
//! directory and no display (`DISPLAY` and `WAYLAND_DISPLAY` removed from
//! its `Command`, never from this process: `testing R7`, `ports R10`), and
//! the test asserts its exit status, stdout and stderr.
//!
//! What a launch handed to a running Brindle answers is the instance's, in
//! `src/main.rs`'s and `src/instance.rs`'s unit tests and the `instance-*`
//! e2e cases; a run that would go on to open a window isn't one of these.

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

// The app's unit tests' own helpers, shared by `#[path]` as the e2e and
// perf runners share `tests/common`.
#[allow(dead_code)]
#[path = "../src/test_support/dir.rs"]
mod dir;
#[allow(dead_code)]
#[path = "../src/test_support/wait.rs"]
mod wait;

use dir::TempDir;

/// How long a run that ends before any window may take to exit (scaled by
/// `BRINDLE_TEST_SLOW`).
const EXIT_LIMIT: Duration = Duration::from_secs(10);

/// A config whose one profile is the terminal profile `Shell`.
const SHELL: &str = "[[profiles]]\nname = \"Shell\"\n";

/// The agent profile `Fake`, whose agent no run here starts.
const FAKE: &str = "\n[[profiles]]\nname = \"Fake\"\ntype = \"agent\"\ncommand = \"fake-acp\"\n";

/// What a run printed and how it ended.
struct Ran {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

impl Ran {
    /// The `brindle: …` line of a usage error (log lines, such as a broken
    /// config's, may come before it), once the run exited with status 2.
    fn refusal(&self, args: &[&str]) -> &str {
        assert_eq!(self.code, Some(2), "brindle {args:?} exited with {:?}; stderr:\n{}", self.code, self.stderr);
        let line = self.stderr.lines().find(|line| line.starts_with("brindle: "));
        line.unwrap_or_else(|| panic!("brindle {args:?} printed no `brindle: ` line; stderr:\n{}", self.stderr))
    }
}

/// Runs the built `brindle` with `args` under the config `config`, the
/// standard input `stdin`, and directories of its own in `temp`, with no
/// display, and waits for it to exit.
fn run_in(temp: &TempDir, config: &str, args: &[&str], stdin: Stdio) -> Ran {
    run_in_with(temp, config, args, stdin, &[])
}

/// [`run_in`] with the variables `vars` set for the run alone.
fn run_in_with(temp: &TempDir, config: &str, args: &[&str], stdin: Stdio, vars: &[(&str, &Path)]) -> Ran {
    let config_path = temp.join("config.toml");
    std::fs::write(&config_path, config).unwrap();
    let (stdout, stderr) = (temp.join("stdout"), temp.join("stderr"));
    let mut command = Command::new(env!("CARGO_BIN_EXE_brindle"));
    command
        .args(args)
        .env("BRINDLE_CONFIG", &config_path)
        .env("BRINDLE_STATE_DIR", temp.join("state"))
        .env("BRINDLE_SERVER_DIR", temp.join("server"))
        .env("BRINDLE_CACHE_DIR", temp.join("cache"))
        // The launchers' directories (`--install-desktop`): never the user's.
        .env("BRINDLE_TEST_DESKTOP_DIR", temp.join("desktop"))
        .env("BRINDLE_NO_SCOPE", "1")
        // A window would need a display: none is given.
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .envs(vars.iter().copied())
        .stdin(stdin)
        .stdout(std::fs::File::create(&stdout).unwrap())
        .stderr(std::fs::File::create(&stderr).unwrap());
    let mut child = command.spawn().unwrap_or_else(|error| panic!("starting brindle: {error}"));
    let mut status = None;
    if !wait::eventually(EXIT_LIMIT, || {
        status = child.try_wait().unwrap();
        status.is_some()
    }) {
        child.kill().ok();
        child.wait().ok();
        panic!("brindle {args:?} didn't exit within {EXIT_LIMIT:?}");
    }
    let read = |path: &Path| std::fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    Ran { code: status.and_then(|status| status.code()), stdout: read(&stdout), stderr: read(&stderr) }
}

/// [`run_in`] a temporary directory of its own, with no standard input.
fn run(config: &str, args: &[&str]) -> Ran {
    run_in(&TempDir::new("cli"), config, args, Stdio::null())
}

/// `cli-usage-errors`: a removed flat option (`-p work`, `-e htop`), `agent`
/// with no agent profile, a bare word, `--attach` with a subcommand, an
/// unknown profile, a bad `--right-click`, a bad element step or hold
/// (`debug-pointer-hook`), a misspelled `--action`, a
/// `--dump-screen-after` that isn't a number, and `--dump-when` alone or
/// with `--latency-bench` each exit 2 naming the fault, before any window.
#[test]
fn usage_errors_exit_2_naming_the_fault() {
    let cases: [(&[&str], &str); 17] = [
        (&["-p", "work"], "brindle terminal work"),
        (&["-e", "htop"], "brindle terminal -e htop"),
        (&["agent"], "the config has no agent profile"),
        (&["work"], "brindle terminal work"),
        (&["terminal", "Work", "--attach", "7"], "--attach"),
        (&["terminal", "wrk"], "no profile is named \"wrk\" (the profiles are: Shell)"),
        (&["--right-click", "3", "--dump-screen-after", "30"], "--right-click: expected COL,ROW or @NAME in \"3\""),
        // `debug-pointer-hook`: an element step's name, fractions,
        // modifiers and holds.
        (&["--click", "@copy-mesage:1", "--dump-screen-after", "30"], "copy-mesage"),
        (&["--click", "@tab:0+2,0", "--dump-screen-after", "30"], "--click: \"2\""),
        (&["--hover", "@tab:0+0.5", "--dump-screen-after", "30"], "--hover: "),
        (&["--double-click", "hyper-@tab:0", "--dump-screen-after", "30"], "--double-click: unknown modifier \"hyper\""),
        (&["--release", "@tab:0", "--dump-screen-after", "30"], "--release @tab:0: no --press is held"),
        (&["--press", "0,0", "--press", "@tab:1", "--dump-screen-after", "30"], "--press @tab:1: another --press"),
        (&["--action", "split_zone_rihgt", "--dump-screen-after", "30"], "\"split_zone_rihgt\""),
        (&["--dump-screen-after", "soon"], "--dump-screen-after needs"),
        // `e2e-wait-backoff`: a condition with no deadline, and one that
        // would race the benchmark's own quit.
        (&["--dump-when", "ready"], "--dump-when needs --dump-screen-after"),
        (&["--latency-bench", "10", "--dump-when", "ready", "--dump-screen-after", "5"], "--dump-when can't be given with --latency-bench"),
    ];
    for (args, names) in cases {
        let ran = run(SHELL, args);
        let said = ran.refusal(args);
        assert!(said.contains(names), "brindle {args:?} said {said:?}, not {names:?}");
    }
}

/// `server-tray-indicator`: the tray's internal modes take exactly
/// `--app PATH`, else exit 2; and a tray started with no server running
/// exits at once without starting one.
#[test]
fn the_tray_modes_refuse_bad_arguments_and_start_no_server() {
    for args in [&["--tray"][..], &["--tray", "--app"], &["--tray-launch", "--app", "a", "b"]] {
        let ran = run(SHELL, args);
        let said = ran.refusal(args);
        assert!(said.contains("--app PATH"), "brindle {args:?} said {said:?}");
    }
    let temp = TempDir::new("cli-tray");
    let ran = run_in(&temp, SHELL, &["--tray", "--app", "/nonexistent/brindle"], Stdio::null());
    assert_eq!(ran.code, Some(0), "stderr:\n{}", ran.stderr);
    assert!(!temp.join("server").exists(), "the tray made a server directory");
}

/// `instance-removed-option`: `brindle -d /tmp` exits 2 before anything is
/// handed to a running Brindle (the arguments are parsed first), its first
/// stderr line saying what to type instead.
#[test]
fn a_removed_option_says_what_to_type_instead() {
    let args = ["-d", "/tmp"];
    let ran = run(SHELL, &args);
    ran.refusal(&args);
    let first = ran.stderr.lines().next().unwrap_or_default();
    assert!(first.starts_with("brindle: ") && first.contains("brindle terminal -d /tmp"), "the first line: {first:?}");
}

/// `cli-list-fault-switches`, Brindle's half: `brindle
/// --list-fault-switches` exits 0 and prints only `BRINDLE_TEST_` names,
/// some in a debug build and none in a release build. (The helper's half is
/// `remote-agent/tests/manage.rs`'s
/// `the_helper_lists_its_fault_switches`.)
#[test]
fn the_fault_switch_list_is_only_test_switches() {
    let ran = run(SHELL, &["--list-fault-switches"]);
    assert_eq!(ran.code, Some(0), "stderr:\n{}", ran.stderr);
    for line in ran.stdout.lines() {
        assert!(line.starts_with("BRINDLE_TEST_"), "{line:?} isn't a BRINDLE_TEST_ name");
    }
    assert_eq!(ran.stdout.lines().count() > 0, cfg!(debug_assertions), "the list: {:?}", ran.stdout);
}

/// `launch-unknown-profile`: `brindle terminal wrk` under a config whose
/// one profile is `Shell` names `wrk` and lists `Shell`; under a config
/// that doesn't parse, `brindle terminal Work` says the config has an
/// error and lists the default config's profiles.
#[test]
fn an_unknown_profile_is_refused_listing_the_profiles() {
    let args = ["terminal", "wrk"];
    let ran = run(SHELL, &args);
    let said = ran.refusal(&args);
    assert!(said.contains("no profile is named \"wrk\" (the profiles are: Shell)"), "the refusal says {said:?}");

    let args = ["terminal", "Work"];
    let ran = run("[[profiles]\nname = \"Work\"\n", &args);
    let said = ran.refusal(&args);
    assert!(
        said.contains("no profile is named \"Work\" (the config has an error") && said.ends_with("whose profiles are: Shell)"),
        "the refusal says {said:?}"
    );
}

/// `agent-launch-kinds`, run alone: an unknown profile, an agent launch
/// naming a terminal profile, a terminal launch naming an agent profile,
/// and an agent launch under a config with no agent profile each exit 2
/// with their words. (Handed to a running Brindle, the same refusals are
/// `src/main.rs`'s `a_forwarded_agent_launchs_refusals_are_usage_answers`,
/// and the launcher exiting 2 with no tab is `instance-unknown-profile`'s.)
#[test]
fn an_agent_launch_of_the_wrong_kind_is_refused() {
    let config = format!("{SHELL}{FAKE}");
    let refusals: [(&[&str], &str); 3] = [
        (&["agent", "wrk"], "no profile is named \"wrk\" (the profiles are: Shell, Fake)"),
        (&["agent", "Shell"], "\"Shell\" is a terminal profile: open it with brindle terminal Shell"),
        (&["terminal", "Fake"], "\"Fake\" is an agent profile: open it with brindle agent Fake"),
    ];
    for (args, says) in refusals {
        let ran = run(&config, args);
        let said = ran.refusal(args);
        assert!(said.contains(says), "brindle {args:?} said {said:?}, not {says:?}");
    }
    let ran = run(SHELL, &["agent"]);
    let said = ran.refusal(&["agent"]);
    assert!(said.contains("the config has no agent profile"), "brindle agent said {said:?}");
}

/// `agent-prompt-stdin`'s refusals: `brindle agent Fake -p -` with a
/// standard input over 256 KiB, empty, or not UTF-8 (a real file, so the
/// read takes from a real descriptor) exits 2 with its words before any
/// window. (The file and the pipe that are sent stay the e2e case's.)
#[test]
fn a_prompt_from_standard_input_is_refused_when_long_empty_or_not_utf8() {
    let config = format!("{SHELL}{FAKE}");
    let args = ["agent", "Fake", "-p", "-"];
    let refusals: [(&str, Vec<u8>, &str); 3] = [
        ("long", vec![b'a'; 256 * 1024 + 1], "the prompt is over the 256 KiB limit"),
        ("empty", Vec::new(), "the prompt is blank"),
        ("not-utf8", b"\xff\xfe hi".to_vec(), "the prompt isn't UTF-8"),
    ];
    for (label, bytes, says) in refusals {
        let temp = TempDir::new("cli");
        let path = temp.join(format!("{label}.txt"));
        std::fs::write(&path, bytes).unwrap();
        let stdin = std::fs::File::open(&path).unwrap();
        let ran = run_in(&temp, &config, &args, stdin.into());
        let said = ran.refusal(&args);
        assert!(said.contains(says), "{label}: brindle agent -p - said {said:?}, not {says:?}");
    }
}

/// `agent-conversations-cli`: `-c` and `-r` together are a usage error.
#[test]
fn continue_and_resume_together_are_refused() {
    let args = ["agent", "Fake", "-c", "-r"];
    let ran = run(&format!("{SHELL}{FAKE}"), &args);
    let said = ran.refusal(&args);
    assert!(said.contains("-c and -r can't be given together"), "{said}");
}

/// `agents-option-flags`: a `-o` value the launch can't use is a usage
/// error before any window, and so is one too many with the profile's.
#[test]
fn starting_values_that_cant_be_used_are_refused() {
    let cases: [(&[&str], &str); 4] = [
        (&["agent", "Fake", "-o", "plan"], "-o takes KEY=VALUE, as -o mode=plan"),
        (&["agent", "Fake", "-c", "-o", "model=opus"], "a continued conversation keeps its own (-c)"),
        (&["terminal", "-o", "mode=plan"], "-o belongs to brindle agent"),
        (&["agent", "Fake", "-o", "mode=plan", "-o", "MODE=ask"], "-o MODE was given twice"),
    ];
    for (args, says) in cases {
        let ran = run(&format!("{SHELL}{FAKE}"), args);
        let said = ran.refusal(args);
        assert!(said.contains(says), "{args:?} said {said:?}, not {says:?}");
    }
    let thirty: Vec<String> = (0..31).map(|n| format!("k{n} = \"v\"")).collect();
    let config = format!("{SHELL}{FAKE}options = {{ {} }}\n", thirty.join(", "));
    let args = ["agent", "Fake", "-o", "a=1", "-o", "b=2"];
    let ran = run(&config, &args);
    let said = ran.refusal(&args);
    assert!(said.contains("a conversation takes at most 32 starting values; Fake's options and the -o values name 33"), "{said}");
}

/// `app-icon-install` (OpenSpec change `themed-app-icon`), on Linux:
/// `--install-desktop` writes the icon in the config theme's colours into
/// the stand-in data directory (`BRINDLE_TEST_DESKTOP_DIR`), its background
/// as the tile's top and its accent, which has 3:1 on it, as the coat's
/// middle colour; into a `--prefix` it writes the shipped icon; and
/// `--uninstall-desktop` removes the entry and the icon.
#[cfg(unix)]
#[test]
fn install_writes_the_config_themes_icon_and_a_prefix_the_shipped_one() {
    const THEMED: &str = "theme = \"t\"\n\n[themes.t]\nforeground = \"#c0c0c0\"\nbackground = \"#101418\"\naccent = \"#ff8800\"\n";
    let icon = |data: &Path| data.join("icons/hicolor/scalable/apps/brindle.svg");
    let temp = TempDir::new("cli");
    let data = temp.join("desktop");
    let installed = |ran: Ran, args: &[&str]| {
        assert_eq!(ran.code, Some(0), "brindle {args:?} exited with {:?}; stderr:\n{}", ran.code, ran.stderr);
    };
    installed(run_in(&temp, THEMED, &["--install-desktop"], Stdio::null()), &["--install-desktop"]);
    assert!(data.join("applications/brindle.desktop").is_file(), "no entry in {}", data.display());
    let svg = std::fs::read_to_string(icon(&data)).unwrap();
    for colour in ["#101418", "#ff8800"] {
        assert!(svg.contains(&format!("stop-color=\"{colour}\"")), "{colour} isn't in the installed icon:\n{svg}");
    }

    let prefix = temp.join("prefix");
    let args = ["--install-desktop", "--prefix", prefix.to_str().unwrap()];
    installed(run_in(&temp, THEMED, &args, Stdio::null()), &args);
    let shipped = include_str!("../assets/brindle.svg");
    assert_eq!(std::fs::read_to_string(icon(&prefix.join("share"))).unwrap(), shipped, "a --prefix install isn't the shipped icon");

    installed(run_in(&temp, THEMED, &["--uninstall-desktop"], Stdio::null()), &["--uninstall-desktop"]);
    assert!(!data.join("applications/brindle.desktop").exists(), "the entry is still in {}", data.display());
    assert!(!icon(&data).exists(), "the icon is still in {}", data.display());
}

/// `env-secrets` 5.4 and `secrets-unlock-on-request` 4.2: `brindle secret`
/// through the `BRINDLE_TEST_SECRET_STORE` stand-in (a debug build's, which
/// alone reads it), each with no window and no prompt. A locked store
/// lists its names and no value; with no running Brindle to hand them to,
/// `set` and `rm` exit 1 saying secrets are locked, which shows no prompt
/// was raised, since the stand-in's prompt would accept; so does `list`
/// over a store that isn't listed while locked (Linux). An open store
/// takes a piped value, and `rm` of a name it lacks succeeds. A value as an
/// argument, an invalid name and an empty standard input exit 2; a store
/// that isn't there exits 1 naming why.
#[cfg(debug_assertions)]
#[test]
fn the_secret_subcommand_acts_on_the_store_with_no_window() {
    let temp = TempDir::new("cli-secret");
    let fixture = temp.join("store.json");
    std::fs::write(&fixture, r#"{"locked": true, "prompts": ["accept"], "secrets": {"openai": "sk-123", "github": "ghp-1"}}"#).unwrap();
    let store = [("BRINDLE_TEST_SECRET_STORE", fixture.as_path())];
    let run = |args: &[&str], stdin: Stdio| run_in_with(&temp, SHELL, args, stdin, &store);

    let listed = run(&["secret", "list"], Stdio::null());
    assert_eq!(listed.code, Some(0), "stderr:\n{}", listed.stderr);
    assert_eq!(listed.stdout, "github\nopenai\n");
    assert!(!listed.stdout.contains("sk-123") && !listed.stderr.contains("sk-123"));

    let value = temp.join("value");
    std::fs::write(&value, "sk-new\n").unwrap();
    let piped = || Stdio::from(std::fs::File::open(&value).unwrap());
    for (args, stdin) in [(&["secret", "set", "anthropic"][..], piped()), (&["secret", "rm", "openai"][..], Stdio::null())] {
        let locked = run(args, stdin);
        assert_eq!(locked.code, Some(1), "brindle {args:?} while locked; stderr:\n{}", locked.stderr);
        assert!(locked.stderr.contains("secrets are locked; unlock them in Brindle"), "stderr:\n{}", locked.stderr);
        assert!(!locked.stderr.contains("sk-new"), "stderr:\n{}", locked.stderr);
    }

    // `secrets-unlock-on-request` review S5: a store that, as Linux's, isn't
    // listed while locked is never searched. With no running Brindle to
    // hand the list to, it exits 1 saying secrets are locked, and prints
    // no name; the stand-in's prompt would accept, so no prompt was raised.
    std::fs::write(&fixture, r#"{"locked": true, "lists_while_locked": false, "secrets": {"openai": "sk-123"}}"#).unwrap();
    let unlisted = run(&["secret", "list"], Stdio::null());
    assert_eq!(unlisted.code, Some(1), "list while locked; stderr:\n{}", unlisted.stderr);
    assert!(unlisted.stderr.contains("secrets are locked; unlock them in Brindle"), "stderr:\n{}", unlisted.stderr);
    assert_eq!(unlisted.stdout, "", "no name printed");
    assert!(!temp.join("state/secrets-held").exists(), "a stand-in never writes the real store's flag");

    std::fs::write(&fixture, r#"{"locked": false, "secrets": {"openai": "sk-123"}}"#).unwrap();
    let set = run(&["secret", "set", "anthropic"], piped());
    assert_eq!((set.code, set.stdout.as_str()), (Some(0), ""), "stderr:\n{}", set.stderr);
    // The set saved the flag, in the state directory, under the stand-in's
    // own name: one word, no name and no value.
    let flag = std::fs::read_to_string(temp.join("state/secrets-held.stand-in")).unwrap();
    assert_eq!(flag, "secrets\n");
    let removed = run(&["secret", "rm", "nothing-here"], Stdio::null());
    assert_eq!(removed.code, Some(0), "stderr:\n{}", removed.stderr);

    let args = ["secret", "set", "openai", "sk-123"];
    assert!(run(&args, Stdio::null()).refusal(&args).contains("only from standard input"));
    let args = ["secret", "set", "my key"];
    assert!(run(&args, Stdio::null()).refusal(&args).contains("may only hold letters, digits"));
    let args = ["secret", "set", "openai"];
    assert!(run(&args, Stdio::null()).refusal(&args).contains("standard input is empty"));

    std::fs::write(&fixture, r#"{"unavailable": "no-secret-service"}"#).unwrap();
    let missing = run(&["secret", "list"], Stdio::null());
    assert_eq!(missing.code, Some(1), "stderr:\n{}", missing.stderr);
    assert!(missing.stderr.contains("isn't available"), "stderr:\n{}", missing.stderr);
}
