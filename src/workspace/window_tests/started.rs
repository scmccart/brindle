//! Tabs and splits whose terminals start through the window's `Starts`
//! (OpenSpec change `e2e-move-down`, design D4, tasks 6.1 and 6.2): a
//! [`TestStarts`] records what each start asked for (its profile, host,
//! command, and directory, and from them the request a spawn sends) and
//! gives the zone a terminal the test feeds ([`Terminal::fed`], design D5),
//! so a new tab, a split, and a restored tab open as they do in Brindle,
//! with no session behind them.

use super::*;
use crate::zone_view::{NewTerminal, TestStarts};

/// A window whose terminals' starts are recorded, each terminal fed by the
/// test.
struct Started {
    w: Window,
    starts: Rc<TestStarts>,
    /// The fed terminals' sinks, in start order.
    sinks: Vec<Sink>,
}

impl Started {
    /// The window under the config `toml`, opened as a plain launch opens
    /// it: one tab of the default profile, its terminal focused.
    fn new(toml: &str) -> Self {
        let default = Config::parse(toml).expect("the test config").config.default_profile_index();
        Self::launched(toml, Launch::Request(LaunchRequest::profile(default)))
    }

    /// The window under the config `toml`, opening `launch`.
    fn launched(toml: &str, launch: Launch) -> Self {
        let starts = TestStarts::fed();
        let w = Window::launched(toml, launch, starts.starts());
        let mut this = Self { w, starts, sinks: Vec::new() };
        this.keep_sinks();
        this
    }

    /// Keeps the sinks of the terminals started since the last call.
    fn keep_sinks(&mut self) {
        self.sinks.extend(self.starts.take_sinks());
    }

    /// An `--action NAME` step, keeping the sinks of what it started.
    fn action(&mut self, name: &str) {
        self.w.action(name);
        self.keep_sinks();
    }

    /// `--key` steps, keeping the sinks of what they started.
    fn keys(&mut self, keys: &str) {
        self.w.keys(keys);
        self.keep_sinks();
    }

    /// Program output into the terminal of start `n` (from 0).
    fn output(&mut self, n: usize, bytes: &[u8]) {
        self.w.output(&mut self.sinks[n], bytes);
    }

    /// The program of start `n` ends with `code`, as its session reports.
    fn exits(&mut self, n: usize, code: i32) {
        use crate::server::SessionSink as _;
        self.sinks[n].exited(Some(code));
        self.w.settle();
    }

    /// The dump's `--- zones` line (`count=N active=ID`), which a tab of
    /// one zone has none of.
    fn zones(&mut self) -> Option<String> {
        self.w.line("zones")
    }

    /// The dump's `--- zone` lines, `id=ID rect=X,Y,W,H kind=… profile=…`.
    fn zone_list(&mut self) -> Vec<String> {
        zone_list(&mut self.w)
    }

    /// The active terminal's visible text.
    fn screen(&mut self) -> String {
        self.w.terminal().read_with(self.w.cx, |t, _| t.screen_text())
    }

    /// A key typed now, through the keymap and focus, and the terminals
    /// `among` that it reached, by their place in `among`: the one focused.
    fn typed_into(&mut self, among: &[&Entity<Terminal>]) -> Vec<usize> {
        let before: Vec<String> = among.iter().map(|t| written(&mut self.w, t)).collect();
        self.keys("z");
        let after: Vec<String> = among.iter().map(|t| written(&mut self.w, t)).collect();
        (0..among.len()).filter(|&ix| after[ix] != before[ix]).collect()
    }

    /// The app's config.
    fn config(&mut self) -> Config {
        self.w.cx.update(|_, cx| Workspace::settings(cx).clone())
    }
}

/// The dump's `--- zone` lines, `id=ID rect=X,Y,W,H kind=… profile=…`.
fn zone_list(w: &mut Window) -> Vec<String> {
    w.dump().lines().filter_map(|line| line.strip_prefix("--- zone ").map(str::to_string)).collect()
}

/// What `terminal` has had written to its program, as text.
fn written(w: &mut Window, terminal: &Entity<Terminal>) -> String {
    String::from_utf8_lossy(&terminal.read_with(w.cx, |t, _| t.written())).into_owned()
}

// ---- what a start asks for (task 6.1) ----

/// `Shell`, a `/bin/sh` of its own environment, and `Other`, an `sh -i`
/// pinned to `/var`, with another.
const STARTS: &str = "[[profiles]]\nname = \"Shell\"\ncommand = \"/bin/sh\"\nenv = { STARTED = \"shell\" }\n\n\
                      [[profiles]]\nname = \"Other\"\ncommand = \"sh\"\nargs = [\"-i\"]\ncwd = \"/var\"\n\
                      env = { STARTED = \"other\" }\n";

/// Start `asked`'s profile, command, and directory as the window decided
/// them, then the program, its arguments, its directory, and its
/// environment's `STARTED` in the request a spawn sends for it under
/// `config`, with `home` as the home directory.
fn spawned(asked: &NewTerminal, config: &Config, home: &Path) -> String {
    assert_eq!(asked.host, Host::Local, "{asked:?}");
    let request = asked.spawn_request(config, Some(home.to_path_buf()));
    format!(
        "{} {:?} {:?}: {} {:?} in {} with {}",
        asked.profile.name,
        asked.command,
        asked.dir(),
        request.command.as_deref().unwrap_or("none"),
        request.args,
        request.cwd.as_deref().unwrap_or("none"),
        request.env.get("STARTED").map_or("none", String::as_str),
    )
}

/// Task 6.1: a launch's tab asks for its command and directory; a new tab
/// for its profile's own program, in no directory of its own (the active
/// tab's terminal reports none), so its home; a tab of a profile with a
/// directory for that one; and a split for the split zone's profile, in
/// the same way. Each request carries its profile's environment.
#[test]
fn a_new_tabs_and_a_splits_starts_ask_for_their_profile_directory_command_and_environment() {
    let home = PathBuf::from("/home/tested");
    let launch = LaunchRequest {
        profile: 0,
        with: LaunchWith::Command("printf".into(), vec!["hi".into()]),
        cwd: Some(PathBuf::from("/srv/started")),
    };
    let mut s = Started::launched(STARTS, Launch::Request(launch));
    let config = s.config();
    let asked = s.starts.take_terminals();
    let [launched] = asked.as_slice() else { panic!("not one start: {asked:?}") };
    assert_eq!(
        spawned(launched, &config, &home),
        "Shell Some((\"printf\", [\"hi\"])) Some(\"/srv/started\"): printf [\"hi\"] in /srv/started with shell"
    );

    s.action("new_tab");
    s.action("split_zone_right");
    let asked = s.starts.take_terminals();
    let [tab, split] = asked.as_slice() else { panic!("not two starts: {asked:?}") };
    assert_eq!(spawned(tab, &config, &home), "Shell None None: /bin/sh [] in /home/tested with shell");
    assert_eq!(spawned(split, &config, &home), "Shell None None: /bin/sh [] in /home/tested with shell");

    // `Other` from the profile menu, then a split of its zone.
    s.action("open_profile_menu");
    s.keys("down down enter");
    s.action("split_zone_down");
    let asked = s.starts.take_terminals();
    let [tab, split] = asked.as_slice() else { panic!("not two starts: {asked:?}") };
    assert_eq!(spawned(tab, &config, &home), "Other None None: sh [\"-i\"] in /var with other");
    assert_eq!(spawned(split, &config, &home), "Other None None: sh [\"-i\"] in /var with other");
    assert_eq!(s.sinks.len(), 5, "a fed terminal for each start");
}

/// `remotes-default-directory` 4.1 and the `remote-connections` and `tabs`
/// scenarios: a new tab of a profile on a remote starts in the directory
/// the order gives. `A8` has `cwd = "/srv/app"`: from a local zone the
/// profile's `A8 shell` starts there, its `A8 logs` (which sets `cwd`) in
/// `/var/log`, and a remote with no `cwd` (`plain`) in `~`; a directory
/// asked for wins over the remote's, unless it means nothing on a remote.
/// Every request names a directory.
#[test]
fn a_new_tab_on_a_remote_starts_in_the_directory_the_order_gives() {
    const REMOTES: &str = "[[profiles]]\nname = \"Shell\"\ncommand = \"/bin/sh\"\n\n\
                           [[profiles]]\nname = \"A8 shell\"\nremote = \"A8\"\n\n\
                           [[profiles]]\nname = \"A8 logs\"\nremote = \"A8\"\ncwd = \"/var/log\"\n\n\
                           [[profiles]]\nname = \"plain shell\"\nremote = \"plain\"\n\n\
                           [remotes.A8]\ntype = \"ssh\"\nhost = \"a8\"\ncwd = \"/srv/app\"\n\n\
                           [remotes.plain]\ntype = \"ssh\"\nhost = \"plain\"\n";
    let mut s = Started::new(REMOTES);
    let config = s.config();
    s.starts.take_terminals();
    // What the next start asked for, and the directory its request names.
    let open = |s: &mut Started, action: &str| {
        s.action(action);
        let asked = s.starts.take_terminals();
        let [start] = asked.as_slice() else { panic!("not one start: {asked:?}") };
        let request = start.spawn_request(&config, None);
        (start.cwd.clone(), request.cwd)
    };
    let some = |dir: &str| Some(dir.to_string());
    // From a local zone: the active zone's directory means nothing there.
    assert_eq!(open(&mut s, "new_tab_with_profile_2"), (None, some("/srv/app")), "the remote's default");
    // A directory asked for (`-d`, a restore's, a split's zone) is the
    // order's first rung. (Following a shell on `A8` that reports its
    // directory needs a real session: `start_dir`'s table covers it.)
    s.w.ws.update_in(s.w.cx, |ws, window, cx| {
        let launch = LaunchRequest { profile: 1, with: LaunchWith::Profile, cwd: Some(PathBuf::from("/srv/web")) };
        ws.launch(launch, window, cx);
    });
    s.keep_sinks();
    let asked = s.starts.take_terminals();
    let [start] = asked.as_slice() else { panic!("not one start: {asked:?}") };
    assert_eq!(
        (start.dir(), start.spawn_request(&config, None).cwd),
        (Some(Path::new("/srv/web")), some("/srv/web")),
        "the asked directory"
    );
    // One that means nothing there (a Windows path) isn't sent to it.
    s.w.ws.update_in(s.w.cx, |ws, window, cx| {
        let launch = LaunchRequest { profile: 1, with: LaunchWith::Profile, cwd: Some(PathBuf::from("C:\\src")) };
        ws.launch(launch, window, cx);
    });
    let asked = s.starts.take_terminals();
    let [start] = asked.as_slice() else { panic!("not one start: {asked:?}") };
    assert_eq!(start.spawn_request(&config, None).cwd, some("/srv/app"), "the remote's default, not C:\\src");
    // The profile's own directory is a pin: neither is followed.
    assert_eq!(open(&mut s, "new_tab_with_profile_3"), (None, some("/var/log")), "the profile's");
    // A remote with no default: the home directory, never no directory.
    assert_eq!(open(&mut s, "new_tab_with_profile_4"), (None, some("~")), "home");
}

/// Task 7.1 (design D6): the settings a test builds name the test's own
/// config file, not the user's, and Open Config starts the editor on that
/// file, the path it takes from the settings.
#[test]
fn the_settings_name_the_tests_config_file_and_open_config_edits_it() {
    let mut s = Started::new(STARTS);
    let path = s.w.config_path();
    let named = s.w.cx.update(|_, cx| Settings::get(cx).config_path().to_path_buf());
    assert_eq!(named, path, "the settings' config file");
    assert_eq!(s.w.config_text(), STARTS, "the test's config file holds its config");
    s.starts.take_terminals();
    s.action("open_config");
    let asked = s.starts.take_terminals();
    let [editor] = asked.as_slice() else { panic!("not one start: {asked:?}") };
    let (_, args) = editor.command.as_ref().expect("the editor's command");
    let path = path.to_string_lossy();
    assert!(args.iter().any(|arg| arg.contains(&*path)), "the editor doesn't open {path}: {editor:?}");
}

/// `reload-config-editor-local`: with the default profile on an ssh host
/// that can't be resolved, Open Config still opens a second tab on this
/// machine, a local profile's, running the editor on this machine's config
/// file, rather than trying to reach that host. (The plan alone is
/// `workspace.rs`'s
/// `the_config_editor_runs_here_under_the_first_local_profile_when_the_default_is_remote`.)
#[test]
fn open_config_edits_the_file_on_this_machine_when_the_default_profile_is_remote() {
    const AWAY: &str = "default_profile = \"Away\"\n\n[[profiles]]\nname = \"Shell\"\ncommand = \"/bin/sh\"\n\n\
                        [[profiles]]\nname = \"Away\"\nremote = \"away\"\n\n\
                        [remotes.away]\ntype = \"ssh\"\nhost = \"brindle-e2e.invalid\"\n";
    let mut s = Started::new(AWAY);
    let asked = s.starts.take_terminals();
    let [launched] = asked.as_slice() else { panic!("not one start: {asked:?}") };
    assert!(launched.profile.name == "Away" && launched.host != Host::Local, "the launch's tab: {launched:?}");

    s.action("open_config");
    assert_eq!(s.w.tabs(), (2, Some(1)), "the editor's tab");
    let asked = s.starts.take_terminals();
    let [editor] = asked.as_slice() else { panic!("not one start: {asked:?}") };
    assert_eq!((editor.profile.name.as_str(), &editor.host), ("Shell", &Host::Local), "the editor's start: {editor:?}");
    let (_, args) = editor.command.as_ref().expect("the editor's command");
    let path = s.w.config_path();
    let path = path.to_string_lossy();
    assert!(args.iter().any(|arg| arg.contains(&*path)), "the editor doesn't open {path}: {editor:?}");
}

/// `remotes-named` 5.1 and 5.2: a profile naming a remote the config
/// doesn't define, and one still holding an inline `remote = { … }` table,
/// each open a tab that says why and start nothing, local or remote; the
/// config's findings name both, and a config that fixes them has none.
#[test]
fn a_profile_whose_remote_cant_be_used_opens_a_tab_that_says_so_and_starts_nothing() {
    const BROKEN: &str = "default_profile = \"Lab\"\n\n[[profiles]]\nname = \"Shell\"\ncommand = \"/bin/sh\"\n\n\
                          [[profiles]]\nname = \"Lab\"\nremote = \"lab\"\n\n\
                          [[profiles]]\nname = \"Old\"\nremote = { type = \"ssh\", host = \"A8\" }\n";
    let mut s = Started::new(BROKEN);
    assert!(s.starts.take_terminals().is_empty(), "the undefined remote's profile started something");
    assert_eq!(s.w.tabs(), (1, Some(0)));
    let screen = s.screen();
    assert!(screen.contains("remote `lab` isn't defined in the config"), "{screen:?}");

    s.action("new_tab_with_profile_3");
    assert!(s.starts.take_terminals().is_empty(), "the inline table's profile started something");
    assert_eq!(s.w.tabs(), (2, Some(1)));
    let screen = s.screen();
    assert!(screen.contains("inline remote table is no longer read"), "{screen:?}");

    // Neither splits onto this machine either.
    s.action("split_zone_right");
    assert!(s.starts.take_terminals().is_empty(), "a split of the refused tab started something");

    let findings: Vec<String> = s.config().findings().iter().map(|f| f.to_string()).collect();
    assert_eq!(findings.len(), 2, "{findings:?}");
    assert!(findings[0].contains("remote \"lab\" isn't defined") && findings[1].contains("inline remote table"), "{findings:?}");
    let fixed = BROKEN.replace("remote = { type = \"ssh\", host = \"A8\" }", "remote = \"lab\"")
        + "\n[remotes.lab]\ntype = \"ssh\"\nhost = \"lab\"\n";
    assert!(Config::parse(&fixed).expect("the fixed config").config.findings().is_empty());

    // Task 5.2: the window's config line shows both findings, and saving
    // the file without them clears it.
    let line = s.w.line("config").expect("a config line for the findings");
    assert!(line.contains("remote \\\"lab\\\" isn't defined") && line.contains("inline remote table"), "{line}");
    s.w.rewrite_config(&fixed);
    assert_eq!(s.w.line("config"), None, "the fixed file clears the line");
}

/// `remotes-named` 5.4: a restored zone with a session record on a remote
/// that no longer exists (renamed) opens a tab that says so and attaches
/// and starts nothing; under a config where that remote's host changed
/// instead, it restores on the new host.
#[test]
fn a_restored_remote_zone_whose_remote_was_renamed_is_refused_and_one_whose_host_changed_attaches() {
    let text = "version = 1\n\n[[windows]]\nactive = 0\n\n[[windows.tabs]]\nkind = \"local\"\nprofile = \"Lab\"\n\
                remote = \"lab\"\ncwd = '/srv'\n[windows.tabs.session]\nid = 3\nkey = \"k3\"\n";
    let config = |remote: &str, host: &str| {
        format!(
            "default_profile = \"Shell\"\n\n[[profiles]]\nname = \"Shell\"\ncommand = \"/bin/sh\"\n\n\
             [[profiles]]\nname = \"Lab\"\nremote = \"{remote}\"\n\n\
             [remotes.{remote}]\ntype = \"ssh\"\nhost = \"{host}\"\n"
        )
    };
    let window = || session::State::parse(text).expect("the state").windows.remove(0);

    let mut renamed = Started::launched(&config("lab2", "lab"), Launch::Restore(window()));
    assert!(renamed.starts.take_terminals().is_empty(), "a refused zone started something");
    let screen = renamed.screen();
    assert!(screen.contains("remote `lab` isn't defined in the config"), "{screen:?}");
    // It isn't recorded at the next quit: no tab of the snapshot.
    let ws = renamed.w.ws.clone();
    let snapshot = renamed.w.cx.update(|window, cx| ws.read(cx).snapshot(window, cx));
    assert!(snapshot.tabs.is_empty(), "the refused zone is recorded: {:?}", snapshot.tabs);

    let moved = Started::launched(&config("lab", "lab-new"), Launch::Restore(window()));
    // The attach goes to the server, not through `Starts`: the zone is the
    // recorded remote's, on its current host, which the launch sweeps.
    assert!(moved.starts.take_terminals().is_empty());
    let ws = moved.w.ws.clone();
    let hosts = moved.w.cx.update(|_, cx| ws.read(cx).restored_hosts.clone());
    let [host] = hosts.as_slice() else { panic!("not one restored host: {hosts:?}") };
    assert_eq!(host.remote_name().map(|n| n.as_str()), Some("lab"), "{host:?}");
    assert_eq!(host.target().map(|t| t.text()), Some("ssh:lab-new".to_string()), "{host:?}");
}

/// `remotes-named` (review M2): a zone that only shows why its profile was
/// refused has no endpoint, so a split of it resolves its own profile
/// afresh. Here a split tab restores with its first zone refused (it
/// recorded a session on `lab`, now renamed `lab2`, which `Lab` names): a
/// split of that zone starts `Lab` on `lab2`, not on this machine.
#[test]
fn a_split_of_a_restored_refused_zone_runs_its_profile_on_its_remote_not_here() {
    let text = "version = 1\n\n[[windows]]\nactive = 0\n\n[[windows.tabs]]\nkind = \"local\"\nprofile = \"Lab\"\n\n\
                [windows.tabs.zones]\nsplit = \"vertical\"\n\n\
                [windows.tabs.zones.first]\nprofile = \"Lab\"\nremote = \"lab\"\nactive = true\n\
                [windows.tabs.zones.first.session]\nid = 3\nkey = \"k3\"\n\n\
                [windows.tabs.zones.second]\nprofile = \"Shell\"\n";
    let config = "default_profile = \"Shell\"\n\n[[profiles]]\nname = \"Shell\"\ncommand = \"/bin/sh\"\n\n\
                  [[profiles]]\nname = \"Lab\"\nremote = \"lab2\"\n\n\
                  [remotes.lab2]\ntype = \"ssh\"\nhost = \"lab2-host\"\n";
    let window = session::State::parse(text).expect("the state").windows.remove(0);
    let mut s = Started::launched(config, Launch::Restore(window));
    let restored = s.starts.take_terminals();
    assert_eq!(restored.iter().map(|a| a.profile.name.as_str()).collect::<Vec<_>>(), ["Shell"], "only the second zone starts");
    let screen = s.screen();
    assert!(screen.contains("remote `lab` isn't defined in the config"), "the active zone is the refused one: {screen:?}");

    s.action("split_zone_right");
    let asked = s.starts.take_terminals();
    let [split] = asked.as_slice() else { panic!("not one start: {asked:?}") };
    assert_eq!(split.profile.name, "Lab");
    assert_eq!(split.host.remote_name().map(|n| n.as_str()), Some("lab2"), "never this machine: {split:?}");
    assert_eq!(split.host.target().map(|t| t.text()), Some("ssh:lab2-host".to_string()));
}

/// `remotes-named` (review M2): a tab refused for an inline remote table
/// opens as a message, and once the file is fixed and reloaded a split of
/// it starts the profile on its remote, not on this machine.
#[test]
fn a_split_of_a_refused_tab_after_the_config_is_fixed_runs_on_its_remote() {
    const BROKEN: &str = "default_profile = \"Lab\"\n\n[[profiles]]\nname = \"Shell\"\ncommand = \"/bin/sh\"\n\n\
                          [[profiles]]\nname = \"Lab\"\nremote = { type = \"ssh\", host = \"lab-host\" }\n";
    let mut s = Started::new(BROKEN);
    assert!(s.starts.take_terminals().is_empty(), "the refused profile started something");
    s.w.rewrite_config(
        "default_profile = \"Lab\"\n\n[[profiles]]\nname = \"Shell\"\ncommand = \"/bin/sh\"\n\n\
         [[profiles]]\nname = \"Lab\"\nremote = \"lab\"\n\n[remotes.lab]\ntype = \"ssh\"\nhost = \"lab-host\"\n",
    );
    s.action("split_zone_right");
    let asked = s.starts.take_terminals();
    let [split] = asked.as_slice() else { panic!("not one start: {asked:?}") };
    assert_eq!(split.host.target().map(|t| t.text()), Some("ssh:lab-host".to_string()), "{split:?}");
}

/// `remotes-named` task 5.3: a tab opened before `[remotes.lab]`'s host
/// changed keeps it: a split of its zone starts on the old host, while a
/// new tab of the profile starts on the new one (same name, two keys).
#[test]
fn a_split_of_a_tab_opened_before_the_remotes_host_changed_runs_on_the_old_host() {
    let config = |host: &str| {
        format!(
            "default_profile = \"Lab\"\n\n[[profiles]]\nname = \"Shell\"\ncommand = \"/bin/sh\"\n\n\
             [[profiles]]\nname = \"Lab\"\nremote = \"lab\"\n\n[remotes.lab]\ntype = \"ssh\"\nhost = \"{host}\"\n"
        )
    };
    let mut s = Started::new(&config("old-host"));
    let opened = s.starts.take_terminals();
    let target = |asked: &[NewTerminal]| asked.iter().map(|a| a.host.target().map(|t| t.text())).collect::<Vec<_>>();
    assert_eq!(target(&opened), [Some("ssh:old-host".to_string())]);

    s.w.rewrite_config(&config("new-host"));
    s.action("split_zone_right");
    assert_eq!(target(&s.starts.take_terminals()), [Some("ssh:old-host".to_string())], "the split stays on the tab's host");
    s.action("new_tab_with_profile_2");
    let new_tab = s.starts.take_terminals();
    assert_eq!(target(&new_tab), [Some("ssh:new-host".to_string())], "a new tab uses the new keys");
    assert_eq!(new_tab[0].host, opened[0].host, "one remote, one name");
}

// ---- splitting, focusing, and closing zones (e2e `zones-*`, `zone-menu-*`) ----

/// `zones-split-and-focus`: split right, split down, and focus left give
/// the three-zone tree with zone 1 active, and typed text reaches zone 1's
/// terminal alone; focus right from the tall left zone picks the top right
/// one, zone 2. (That a split's shell starts in the directory the split
/// zone's shell is in is
/// [`a_split_starts_its_shell_where_the_split_zones_shell_is`].)
#[test]
fn split_right_and_down_then_focus_left_and_right_move_input_between_the_zones() {
    let mut s = Started::new(SHELL);
    let left = s.w.terminal();
    s.action("split_zone_right");
    let top_right = s.w.terminal();
    s.action("split_zone_down");
    let bottom_right = s.w.terminal();
    s.action("focus_zone_left");
    assert_eq!(s.zones().as_deref(), Some("count=3 active=1"));
    assert_eq!(
        s.zone_list(),
        [
            "id=1 rect=0,0,0.5,1 kind=terminal profile=\"Shell\" active",
            "id=2 rect=0.5,0,0.5,0.5 kind=terminal profile=\"Shell\"",
            "id=3 rect=0.5,0.5,0.5,0.5 kind=terminal profile=\"Shell\"",
        ]
    );
    s.w.send("echo zone1-focused\r");
    let sent: Vec<String> = [&left, &top_right, &bottom_right].iter().map(|t| written(&mut s.w, t)).collect();
    assert_eq!(sent, ["echo zone1-focused\r", "", ""], "what each zone's terminal was sent");
    assert_eq!(s.typed_into(&[&left, &top_right, &bottom_right]), [0], "a key went elsewhere than zone 1");

    s.action("focus_zone_right");
    assert_eq!(s.zones().as_deref(), Some("count=3 active=2"));
    assert_eq!(s.typed_into(&[&left, &top_right, &bottom_right]), [1], "a key went elsewhere than zone 2");
}

/// `zones-split-and-focus`'s directory, with the tab's and the split's
/// shells real sessions on a real core (`RealCore`, design D3): after `cd`
/// in the tab's shell, a split asks to start in that directory, which the
/// window reads from the shell's process, and the split's shell prints it
/// for `pwd`. Linux reads a local session's directory from its process
/// (`process::LocalDirectory::Process`), as the case ran.
#[cfg(target_os = "linux")]
#[test]
fn a_split_starts_its_shell_where_the_split_zones_shell_is() {
    use crate::server::client::real_core::{HEARD_LIMIT, OFFER, RealCore};
    use crate::start_dir::Requested;
    use crate::test_support::wait::eventually;

    let Some(mut core) = RealCore::new("split-cwd") else { return };
    let connection = core.connect(&format!("split-cwd-{}", std::process::id()), OFFER);
    let on = connection.clone();
    let starts = TestStarts::terminals(move |asked, config, cx| {
        let on = on.clone();
        let (profile, host, command, cwd) = (&asked.profile, &asked.host, asked.command.clone(), asked.cwd.clone());
        cx.new(|cx| Terminal::spawn_with(profile, host, command, cwd, config, move || Ok(on), cx))
    });
    let sub = core.work().join("work sub");
    std::fs::create_dir_all(&sub).expect("the directory");
    let toml = "[[profiles]]\nname = \"Shell\"\ncommand = \"/bin/sh\"\n";
    let mut w = Window::launched(toml, Launch::Request(LaunchRequest::profile(0)), starts.starts());
    let until = |w: &mut Window, what: &str, mut done: Box<dyn FnMut(&mut Window) -> bool>| {
        let held = eventually(HEARD_LIMIT, || {
            w.settle();
            done(w)
        });
        assert!(held, "{what} never held; the dump:\n{}\n{}", w.dump(), core.logs());
    };

    w.send(&format!("cd '{}'\r", sub.display()));
    let shell = w.terminal();
    let went = sub.clone();
    until(&mut w, "the shell went to the directory", Box::new(move |w| {
        shell.read_with(w.cx, |t, _| t.working_directory()).is_some_and(|dir| dir == went)
    }));
    w.action("split_zone_right");
    let asked = starts.take_terminals();
    assert_eq!(asked.iter().map(|a| a.dir()).collect::<Vec<_>>(), [None, Some(sub.as_path())], "{asked:?}");
    w.send("printf 'pwd-is:%s:\\n' \"$(pwd)\"\r");
    let want = format!("pwd-is:{}:", sub.display());
    until(&mut w, "the split's shell printed its directory", Box::new(move |w| {
        let screen = w.terminal().read_with(w.cx, |t, _| t.screen_text());
        screen.lines().collect::<String>().contains(&want)
    }));

    // A new tab of a profile with no `cwd` follows the active zone's shell:
    // it reaches the start as the active zone's directory (`start_dir`'s
    // order, `remotes-default-directory` decision 5), not as one asked for.
    w.action("new_tab");
    let asked = starts.take_terminals();
    assert_eq!(asked.iter().map(|a| a.cwd.clone()).collect::<Vec<_>>(), [Some(Requested::active(&sub))], "{asked:?}");

    let Window { ws, cx, .. } = w;
    cx.update(|window, _| window.remove_window());
    drop(ws);
    cx.run_until_parked();
    drop((starts, connection));
    core.stop();
}

/// `profiles-ask-directory` 4.2: a directory chosen in the palette that
/// isn't one is refused by the terminal server rather than swapped for
/// home: the tab says it can't start, naming the directory and the
/// endpoint, and has no session.
#[cfg(target_os = "linux")]
#[test]
fn a_chosen_directory_that_is_gone_is_refused_on_the_tab() {
    use crate::server::client::real_core::{HEARD_LIMIT, OFFER, RealCore};
    use crate::test_support::wait::eventually;

    let Some(mut core) = RealCore::new("chosen-gone") else { return };
    let connection = core.connect(&format!("chosen-gone-{}", std::process::id()), OFFER);
    let on = connection.clone();
    let starts = TestStarts::terminals(move |asked, config, cx| {
        let on = on.clone();
        let (profile, host, command, cwd) = (&asked.profile, &asked.host, asked.command.clone(), asked.cwd.clone());
        cx.new(|cx| Terminal::spawn_with(profile, host, command, cwd, config, move || Ok(on), cx))
    });
    let gone = core.work().join("gone");
    let toml = format!(
        "[[profiles]]\nname = \"Shell\"\ncommand = \"/bin/sh\"\n\n\
         [[profiles]]\nname = \"Project\"\ncommand = \"/bin/sh\"\ncwd = '{}'\nask_cwd = true\n",
        gone.display()
    );
    let mut w = Window::launched(&toml, Launch::Request(LaunchRequest::profile(0)), starts.starts());
    starts.take_terminals();
    // The first tab's shell running, so its holder is up before the core
    // is stopped at the end: `brindle-remote stop` while a holder is still
    // starting leaves that holder running (a production race, the
    // proposal-only OpenSpec change `server-stop-while-holder-starts`).
    // This waits on a condition, not a time (`testing R7`); drop the wait
    // once that change lands.
    let shell = w.terminal();
    let running = eventually(HEARD_LIMIT, || {
        w.settle();
        shell.read_with(w.cx, |t, _| t.server_session()).is_some()
    });
    assert!(running, "the first tab's shell never ran; the dump:\n{}\n{}", w.dump(), core.logs());
    w.ws.update_in(w.cx, |ws, window, cx| ws.launch(LaunchRequest::profile(1), window, cx));
    w.settle();
    // The profile's directory is the highlighted row, and isn't checked.
    w.action("picker_confirm");
    let asked = starts.take_terminals();
    assert_eq!(asked.len(), 1, "{asked:?}");
    let terminal = w.terminal();
    let want = format!("{} isn't a directory on this machine", gone.display());
    let held = eventually(HEARD_LIMIT, || {
        w.settle();
        terminal.read_with(w.cx, |t, _| t.screen_text().lines().collect::<String>().contains(&want))
    });
    assert!(held, "no refusal; the dump:\n{}\n{}", w.dump(), core.logs());
    let screen = terminal.read_with(w.cx, |t, _| t.screen_text());
    assert!(screen.contains("Brindle could not start \"/bin/sh\""), "{screen}");
    assert_eq!(terminal.read_with(w.cx, |t, _| t.server_session()), None, "no session");
    assert!(!gone.exists(), "nothing made the directory");

    let Window { ws, cx, .. } = w;
    cx.update(|window, _| window.remove_window());
    drop(ws);
    cx.run_until_parked();
    drop((starts, connection));
    core.stop();
}

/// `windows-env-from-registry` 2.3 (decisions 2 and 4): a tab's shell, a
/// real session on a real core, gets the base environment read from the
/// window's source; while that source can't read the user's current
/// variables (a failing seam stood in) the tab, a second tab, and a split
/// wait behind the overlay with Check again and start no session; Check
/// again with the read still failing keeps them waiting with the new
/// reason; once it works they all start, the shell with the base.
#[cfg(target_os = "linux")]
#[test]
fn a_tab_whose_base_environment_couldnt_be_read_waits_until_check_again_works() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

    use crate::server::client::real_core::{HEARD_LIMIT, OFFER, RealCore};
    use crate::session_env::{BaseEnvError, LocalBase};
    use crate::terminal::start_base::BaseSource;
    use crate::terminal::start_wait::Waiting;
    use crate::test_support::wait::eventually;

    let Some(mut core) = RealCore::new("base-env") else { return };
    let connection = core.connect(&format!("base-env-{}", std::process::id()), OFFER);
    let on = connection.clone();
    let starts = TestStarts::terminals(move |asked, config, cx| {
        let on = on.clone();
        let (profile, host, command, cwd) = (&asked.profile, &asked.host, asked.command.clone(), asked.cwd.clone());
        cx.new(|cx| Terminal::spawn_with(profile, host, command, cwd, config, move || Ok(on), cx))
    });
    let toml = "[[profiles]]\nname = \"Shell\"\ncommand = \"/bin/sh\"\n";
    // The source fails, with a read's number in the reason, until it is let
    // work; then it gives this machine's variables plus one only this
    // stand-in knows.
    let mut w = Window::launched(toml, Launch::Request(LaunchRequest::profile(0)), starts.starts());
    let works = Arc::new(AtomicBool::new(false));
    let reads = Arc::new(AtomicU32::new(0));
    w.cx.update(|_, cx| {
        let (works, reads) = (works.clone(), reads.clone());
        cx.set_global(BaseSource::standing_in(move || {
            let read = reads.fetch_add(1, Ordering::SeqCst) + 1;
            if works.load(Ordering::SeqCst) {
                let mut vars: Vec<_> = std::env::vars_os().collect();
                vars.push(("FROM_THE_BASE".into(), "seen-by-the-tab".into()));
                Ok(LocalBase { vars })
            } else {
                Err(BaseEnvError::Block(std::io::Error::other(format!("no profile (read {read})"))))
            }
        }));
    });
    starts.take_terminals();
    w.action("new_tab");
    starts.take_terminals();
    w.action("split_terminal_right");
    starts.take_terminals();
    w.settle();
    let split = w.terminal();
    w.action("focus_zone_left");
    let terminal = w.terminal();
    assert_ne!(terminal, split, "the split is another zone");
    let waits = |w: &mut Window, terminal: &Entity<Terminal>| {
        w.cx.update(|_, cx| match terminal.read(cx).waiting(cx) {
            Some(Waiting::Base(base)) => Some(base.reason),
            Some(Waiting::Secrets(_)) | None => None,
        })
    };
    for zone in [&terminal, &split] {
        let reason = waits(&mut w, zone).expect("the zone waits for the base");
        assert!(reason.contains("no profile (read"), "{reason}");
        assert_eq!(zone.read_with(w.cx, |t, _| t.server_session()), None, "no program is started");
    }
    // Check again with the read still failing: still waiting, the reason is
    // a later read's.
    let before = reads.load(Ordering::SeqCst);
    w.press("unlock-waiting");
    assert!(reads.load(Ordering::SeqCst) > before, "Check again read the base again");
    for zone in [&terminal, &split] {
        assert!(waits(&mut w, zone).is_some(), "still waiting");
        assert_eq!(zone.read_with(w.cx, |t, _| t.server_session()), None, "still no program");
    }
    // Once the read works, one Check again starts both.
    works.store(true, Ordering::SeqCst);
    w.press("unlock-waiting");
    for zone in [&terminal, &split] {
        assert_eq!(waits(&mut w, zone), None, "no longer waiting");
    }
    let running = eventually(HEARD_LIMIT, || {
        w.settle();
        [&terminal, &split].iter().all(|zone| zone.read_with(w.cx, |t, _| t.server_session()).is_some())
    });
    assert!(running, "the programs never started; the dump:\n{}\n{}", w.dump(), core.logs());
    w.send("printf 'base:%s:\\n' \"$FROM_THE_BASE\"\r");
    let held = eventually(HEARD_LIMIT, || {
        w.settle();
        terminal.read_with(w.cx, |t, _| t.screen_text().lines().collect::<String>().contains("base:seen-by-the-tab:"))
    });
    assert!(held, "the shell never saw the base; the dump:\n{}\n{}", w.dump(), core.logs());

    let Window { ws, cx, .. } = w;
    cx.update(|window, _| window.remove_window());
    drop(ws);
    cx.run_until_parked();
    drop((starts, connection));
    core.stop();
}

/// `zones-close`: Close Zone on the second of two zones leaves one tab of
/// one zone, no zones line, zone 1's output on its screen; a split zone
/// whose program exits closes alone, the same way; and Close Tab on a split
/// tab closes the tab, leaving the other.
#[test]
fn a_closed_or_ended_zone_leaves_its_sibling_and_a_closed_split_tab_leaves_the_other_tab() {
    let mut s = Started::new(SHELL);
    s.output(0, b"kept-zone1\r\n");
    s.action("split_zone_right");
    s.action("close_zone");
    assert_eq!((s.w.tabs(), s.zones()), ((1, Some(0)), None), "after Close Zone");
    assert!(s.screen().contains("kept-zone1"), "zone 1's screen: {:?}", s.screen());

    let mut s = Started::new(SHELL);
    s.output(0, b"survivor\r\n");
    s.action("split_zone_down");
    assert_eq!(s.zones().as_deref(), Some("count=2 active=2"));
    s.exits(1, 0);
    assert_eq!((s.w.tabs(), s.zones()), ((1, Some(0)), None), "after zone 2's program exited");
    assert!(s.screen().contains("survivor"), "zone 1's screen: {:?}", s.screen());

    let mut s = Started::new(SHELL);
    s.action("new_tab");
    s.output(1, b"second-tab\r\n");
    s.action("prev_tab");
    s.action("split_zone_right");
    s.action("close_tab");
    assert_eq!(s.w.tabs(), (1, Some(0)), "after Close Tab on the split tab");
    assert!(s.screen().contains("second-tab"), "the tab left: {:?}", s.screen());
}

/// `@zone-close:2` (`debug-pointer-hook`, task 4.1): a press on zone 2's
/// close button, where the frame recorded it, closes that idle zone and
/// leaves zone 1 alone, with no zones line; the zones' other names were
/// recorded beside it, outside any zone's scope.
#[test]
fn a_press_on_a_zones_close_button_closes_the_idle_zone() {
    let mut s = Started::new(SHELL);
    s.output(0, b"kept-zone1\r\n");
    s.action("split_zone_right");
    assert_eq!(s.zones().as_deref(), Some("count=2 active=2"));
    s.w.record_hits();
    let names = s.w.hit_names();
    for name in ["zone:1", "zone:2", "zone-header:2", "zone-split-right:2", "zone-split-down:2", "zone-close:1"] {
        assert!(names.iter().any(|n| n == name), "no --- hit {name}: {names:?}");
    }
    s.w.press("zone-close:2");
    assert_eq!((s.w.tabs(), s.zones()), ((1, Some(0)), None), "after @zone-close:2");
    assert!(s.screen().contains("kept-zone1"), "zone 1's screen: {:?}", s.screen());
}

/// `@profile-menu`, then `@menu-item:1` (task 4.1): the press on `⌄` opens
/// the profile menu, and a press on its second item opens a tab of that
/// profile, `Other`, active.
#[test]
fn a_press_on_the_profile_menu_then_an_item_opens_its_profiles_tab() {
    let mut s = Started::new(STARTS);
    s.starts.take_terminals();
    s.w.press("profile-menu");
    let (header, _) = s.w.block("menu").expect("the press on ⌄ opened the profile menu");
    assert!(header.starts_with("items=Shell|Other|-|Settings "), "menu {header:?}");
    s.w.press("menu-item:1");
    s.keep_sinks();
    assert_eq!(s.w.block("menu"), None, "the menu is open after its item's press");
    assert_eq!(s.w.tabs(), (2, Some(1)), "after @menu-item:1");
    let started: Vec<String> = s.starts.take_terminals().iter().map(|start| start.profile.name.to_string()).collect();
    assert_eq!(started, ["Other"], "the starts");
}

/// `--press @profile-menu`, `--hover @menu-item:1`, `--release
/// @menu-item:1` (`debug-pointer-hook`, task 5.4): the press opens the
/// profile menu, and the drag onto `Other` and its release there choose
/// it, one gesture: the menu closes and `Other`'s tab opens, active.
#[test]
fn a_press_on_the_profile_menu_dragged_onto_an_item_and_released_opens_its_profiles_tab() {
    let mut s = Started::new(STARTS);
    s.starts.take_terminals();
    s.w.hold("profile-menu");
    assert!(s.w.block("menu").is_some(), "the press on ⌄ opened no menu");
    s.w.drag_to("menu-item:1");
    assert!(s.w.block("menu").is_some(), "the drag closed the menu");
    s.w.release("menu-item:1");
    s.keep_sinks();
    assert_eq!(s.w.block("menu"), None, "the menu is open after the release");
    assert_eq!(s.w.tabs(), (2, Some(1)), "after the release on @menu-item:1");
    let started: Vec<String> = s.starts.take_terminals().iter().map(|start| start.profile.name.to_string()).collect();
    assert_eq!(started, ["Other"], "the starts");
}

/// A zone menu's items in a config with no agent profile (the spec's "No
/// agent profile": the agent splits are disabled).
const ZONE_MENU: &str = "items=Split Terminal Right|Split Terminal Down|[Split Agent Right]|[Split Agent Down]\
                         |Split Right With Profile…|Split Down With Profile…|-|Close Zone highlighted=none";

/// `zone-menu-items`: the active zone's menu of a split tab lists the
/// splits and Close Zone with their default keys, focus in it; escape
/// closes it, both zones kept and focus back on the zone's terminal; a key
/// the config binds to `open_zone_menu` opens it; a tab of one zone has
/// the menu too.
#[test]
fn a_zones_menu_lists_its_splits_and_close_with_their_keys() {
    let mut s = Started::new(SHELL);
    s.action("split_zone_right");
    let right = s.w.terminal();
    s.action("open_zone_menu");
    let (header, rows) = s.w.block("menu").expect("the zone's menu is open");
    assert_eq!(header, ZONE_MENU);
    assert_eq!(
        rows,
        [
            "Split Terminal Right  [ctrl-shift-e]",
            "Split Terminal Down  [ctrl-shift-o]",
            // GPUI prints the modifiers in its own order.
            "Split Agent Right  [ctrl-alt-shift-e]",
            "Split Agent Down  [ctrl-alt-shift-o]",
            "Split Right With Profile…",
            "Split Down With Profile…",
            "Close Zone  [ctrl-shift-x]",
        ]
    );
    assert_eq!((s.zones().as_deref(), s.w.focus().as_str()), (Some("count=2 active=2"), "menu"));
    s.keys("down escape");
    assert_eq!(s.w.block("menu"), None, "the menu is open after escape");
    assert_eq!((s.zones().as_deref(), s.w.focus().as_str()), (Some("count=2 active=2"), "terminal"));
    assert_eq!(s.w.terminal(), right, "the active zone changed");

    let mut s = Started::new(&bound(SHELL, "ctrl-shift-m", "open_zone_menu"));
    s.action("split_zone_right");
    s.keys("ctrl-shift-m");
    let (header, _) = s.w.block("menu").expect("the bound key opened the menu");
    assert_eq!((header.as_str(), s.w.focus().as_str()), (ZONE_MENU, "menu"));

    let mut s = Started::new(SHELL);
    s.action("open_zone_menu");
    let (header, _) = s.w.block("menu").expect("a one-zone tab's menu is open");
    assert_eq!(header, ZONE_MENU);
}

/// `zone-menu-choose`: with the left zone focused, Split Terminal Down
/// from its menu splits that zone, zone 3 below zone 1, active, with focus
/// on its terminal; Close Zone from the left zone's menu closes that zone,
/// leaving zone 2's terminal and no zones line.
#[test]
fn a_zones_menu_splits_and_closes_the_zone_it_is_for() {
    let mut s = Started::new(SHELL);
    let left = s.w.terminal();
    s.action("split_zone_right");
    let right = s.w.terminal();
    s.action("focus_zone_left");
    s.action("open_zone_menu");
    s.keys("down down enter");
    assert_eq!(s.w.block("menu"), None, "the menu is open after Split Terminal Down");
    assert_eq!(s.zones().as_deref(), Some("count=3 active=3"));
    assert_eq!(
        s.zone_list(),
        [
            "id=1 rect=0,0,0.5,0.5 kind=terminal profile=\"Shell\"",
            "id=3 rect=0,0.5,0.5,0.5 kind=terminal profile=\"Shell\" active",
            "id=2 rect=0.5,0,0.5,1 kind=terminal profile=\"Shell\"",
        ]
    );
    let below = s.w.terminal();
    assert_eq!(s.w.focus(), "terminal");
    assert_eq!(s.typed_into(&[&left, &right, &below]), [2], "a key went elsewhere than zone 3");

    let mut s = Started::new(SHELL);
    s.output(0, b"zone-one\r\n");
    s.action("split_zone_right");
    s.output(1, b"zone-two\r\n");
    s.action("focus_zone_left");
    s.action("open_zone_menu");
    s.keys("end enter");
    assert_eq!(s.w.block("menu"), None, "the menu is open after Close Zone");
    assert_eq!((s.w.tabs(), s.zones()), ((1, Some(0)), None), "after Close Zone");
    let screen = s.screen();
    assert!(screen.contains("zone-two") && !screen.contains("zone-one"), "the zone left isn't zone 2: {screen:?}");
    assert_eq!(s.w.focus(), "terminal");
}

// ---- new tabs and splits from the palette, the strip, and the profile
// menu (e2e `palette-zone-action`, `tabs-actions-keep-focus`,
// `profile-menu-pick`) ----

/// `palette-zone-action`: Split Terminal Right run from the command
/// palette closes it and splits the tab as its shortcut does: two zones
/// side by side, the new right one active, a terminal started for it, and
/// focus on that terminal.
#[test]
fn split_terminal_right_from_the_palette_splits_the_tab_and_focuses_the_new_zone() {
    let mut s = Started::new(SHELL);
    let left = s.w.terminal();
    s.starts.take_terminals();
    s.action("open_command_palette");
    s.w.send("split terminal right");
    s.action("picker_confirm");
    assert_eq!(s.w.block("palette"), None, "the palette is still open");
    assert_eq!(s.zones().as_deref(), Some("count=2 active=2"));
    assert_eq!(
        s.zone_list(),
        ["id=1 rect=0,0,0.5,1 kind=terminal profile=\"Shell\"", "id=2 rect=0.5,0,0.5,1 kind=terminal profile=\"Shell\" active"]
    );
    assert_eq!(s.starts.take_terminals().len(), 1, "one terminal started for the split");
    let right = s.w.terminal();
    assert_eq!(s.w.focus(), "terminal");
    assert_eq!(s.typed_into(&[&left, &right]), [1], "a key went elsewhere than the new zone");
}

/// `tabs-actions-keep-focus`: New Tab and Close Tab leave focus in the
/// active tab's terminal, and New Tab with the strip focused takes focus
/// into the new tab's terminal.
#[test]
fn new_and_close_tab_leave_focus_in_the_active_tabs_terminal() {
    let mut s = Started::new(SHELL);
    let first = s.w.terminal();
    s.action("new_tab");
    let second = s.w.terminal();
    assert_eq!((s.w.tabs(), s.w.focus().as_str()), ((2, Some(1)), "terminal"), "after new_tab");
    assert_eq!(s.typed_into(&[&first, &second]), [1], "after new_tab, a key went elsewhere than the new tab");

    let mut s = Started::new(SHELL);
    let first = s.w.terminal();
    s.action("new_tab");
    let second = s.w.terminal();
    s.action("close_tab");
    assert_eq!((s.w.tabs(), s.w.focus().as_str()), ((1, Some(0)), "terminal"), "after new_tab and close_tab");
    assert_eq!(s.typed_into(&[&first, &second]), [0], "after close_tab, a key went elsewhere than the first tab");

    let mut s = Started::new(SHELL);
    let first = s.w.terminal();
    s.action("focus_tab_strip");
    assert_eq!(s.w.focus(), "tabs");
    s.action("new_tab");
    let second = s.w.terminal();
    assert_eq!((s.w.tabs(), s.w.focus().as_str()), ((2, Some(1)), "terminal"), "after new_tab from the strip");
    assert_eq!(s.typed_into(&[&first, &second]), [1], "after new_tab from the strip, a key went elsewhere");
}

/// `profile-menu-pick`: down, down, and enter in the profile menu open
/// `Other` as its shortcut would: a new, active tab whose start asks for
/// `Other`, whose program `sh` its request runs, the menu closed and focus
/// on the new tab's terminal.
#[test]
fn a_profile_chosen_in_the_profile_menu_opens_its_tab_with_focus() {
    let mut s = Started::new(TWO_PROFILES);
    let first = s.w.terminal();
    let config = s.config();
    s.starts.take_terminals();
    s.action("open_profile_menu");
    s.keys("down down enter");
    assert_eq!(s.w.block("menu"), None, "the menu is open after enter");
    assert_eq!((s.w.tabs(), s.w.focus().as_str()), ((2, Some(1)), "terminal"));
    let asked = s.starts.take_terminals();
    let [other] = asked.as_slice() else { panic!("not one start: {asked:?}") };
    let request = other.spawn_request(&config, None);
    assert_eq!((other.profile.name.as_str(), request.command.as_deref()), ("Other", Some("sh")), "{asked:?}");
    let picked = s.w.terminal();
    assert_eq!(s.typed_into(&[&first, &picked]), [1], "a key went elsewhere than the new tab");
}

// ---- a split's colour replies, and a reported directory (e2e
// `colors-split-zone`, `shell-633-cwd`) ----

/// `Shell` in the theme `e2e`, and `Other` in `e2e-alt`, which differs in
/// its foreground and background.
const THEMED: &str = "[[profiles]]\nname = \"Shell\"\ntheme = \"e2e\"\n\n[[profiles]]\nname = \"Other\"\ntheme = \"e2e-alt\"\n\n\
                      [themes.e2e]\nforeground = \"#c0c0c0\"\nbackground = \"#101418\"\n\n\
                      [themes.e2e-alt]\nforeground = \"#a0a0a0\"\nbackground = \"#282020\"\n";

/// `colors-split-zone`: after Split Terminal Right the split is active,
/// and OSC 11 and OSC 10 queries from its program are answered, in its
/// terminal alone, with its profile's theme's background and foreground.
#[test]
fn a_splits_terminal_answers_colour_queries_from_its_profiles_theme() {
    let mut s = Started::new(THEMED);
    let left = s.w.terminal();
    s.action("split_zone_right");
    assert_eq!(s.zones().as_deref(), Some("count=2 active=2"));
    let right = s.w.terminal();
    s.output(1, b"\x1b]11;?\x07\x1b]10;?\x07");
    assert_eq!(written(&mut s.w, &right), "\x1b]11;rgb:1010/1414/1818\x07\x1b]10;rgb:c0c0/c0c0/c0c0\x07");
    assert_eq!(written(&mut s.w, &left), "", "the split zone's terminal answered");
}

/// `shell-633-cwd`: a tab on a remote endpoint whose shell reports its
/// directory with VS Code's `633;P;Cwd=/tmp/a\x3bb` makes a new tab there
/// ask to start in `/tmp/a;b`. The window reads a remote tab's directory
/// from what its program reported, so the tab's terminal is a real
/// session's (`Terminal::spawn_with`, on a `RealCore` on this machine, the
/// tab's host still the endpoint); the new tab's is fed.
#[cfg(target_os = "linux")]
#[test]
fn a_directory_a_remote_shell_reports_is_where_a_new_tab_there_starts() {
    use std::cell::Cell;

    use crate::server::client::real_core::{HEARD_LIMIT, OFFER, RealCore};
    use crate::test_support::wait::eventually;

    let Some(mut core) = RealCore::new("osc633-cwd") else { return };
    let connection = core.connect(&format!("osc633-cwd-{}", std::process::id()), OFFER);
    let on = connection.clone();
    let made = Cell::new(0);
    let starts = TestStarts::terminals(move |asked, config, cx| {
        made.set(made.get() + 1);
        if made.get() > 1 {
            return Terminal::fed(config.profile_theme(&asked.profile), config, cx).0;
        }
        let on = on.clone();
        let (profile, host, command, cwd) = (&asked.profile, &asked.host, asked.command.clone(), asked.cwd.clone());
        cx.new(|cx| Terminal::spawn_with(profile, host, command, cwd, config, move || Ok(on), cx))
    });
    let report = r"printf '\033]633;P;Cwd=%s\007' '/tmp/a\x3bb'; printf 'cwd-%s\n' set; exec cat";
    let launch = LaunchRequest {
        profile: 0,
        with: LaunchWith::Command("/bin/sh".into(), vec!["-c".into(), report.into()]),
        cwd: None,
    };
    let toml = "[[profiles]]\nname = \"Box\"\nremote = \"box\"\n\n[remotes.box]\ntype = \"ssh\"\nhost = \"box\"\n";
    let mut w = Window::launched(toml, Launch::Request(launch), starts.starts());
    let shell = w.terminal();
    let held = eventually(HEARD_LIMIT, || {
        w.settle();
        shell.read_with(w.cx, |t, _| t.screen_text()).contains("cwd-set")
    });
    assert!(held, "the shell never reported; the dump:\n{}\n{}", w.dump(), core.logs());
    w.action("new_tab");
    let asked = starts.take_terminals();
    let [first, new] = asked.as_slice() else { panic!("not two starts: {asked:?}") };
    assert!(!first.host.is_local() && new.host == first.host, "{asked:?}");
    assert_eq!(new.dir(), Some(Path::new("/tmp/a;b")), "{asked:?}");
    assert_eq!(w.tabs(), (2, Some(1)));

    let Window { ws, cx, .. } = w;
    cx.update(|window, _| window.remove_window());
    drop(ws);
    cx.run_until_parked();
    drop((starts, connection));
    core.stop();
}

// ---- a split tab recorded and restored (e2e `windows-zones`) ----

/// `windows-zones`' record and restore: split right, split down and focus
/// left make the three-zone tree with zone 1 active; the window's snapshot,
/// as the state file writes it, records the split and the active leaf; and
/// a window restored from that text opens the same three zones, with their
/// rects and zone 1 active, a terminal started for each. (The split and
/// focus are [`split_right_and_down_then_focus_left_and_right_move_input_between_the_zones`],
/// a split closed again
/// [`a_closed_or_ended_zone_leaves_its_sibling_and_a_closed_split_tab_leaves_the_other_tab`],
/// and the palette's zone rows `a_terminal_tabs_palette_lists_its_commands_with_their_keys`.)
#[test]
fn a_split_tab_recorded_and_restored_keeps_its_three_zones_and_its_active_one() {
    let mut s = Started::new(SHELL);
    s.action("split_zone_right");
    s.action("split_zone_down");
    s.action("focus_zone_left");
    let three = [
        "id=1 rect=0,0,0.5,1 kind=terminal profile=\"Shell\" active",
        "id=2 rect=0.5,0,0.5,0.5 kind=terminal profile=\"Shell\"",
        "id=3 rect=0.5,0.5,0.5,0.5 kind=terminal profile=\"Shell\"",
    ];
    assert_eq!((s.zones().as_deref(), s.zone_list()), (Some("count=3 active=1"), three.map(String::from).to_vec()));
    let ws = s.w.ws.clone();
    let recorded = s.w.cx.update(|window, cx| ws.read(cx).snapshot(window, cx));
    let text = session::State::new(vec![recorded]).to_text().expect("the state's text");
    assert!(text.contains("split = \"horizontal\"") && text.contains("active = true"), "the state file:\n{text}");

    let window = session::State::parse(&text).expect("the state").windows.remove(0);
    let mut back = Started::launched(SHELL, Launch::Restore(window));
    assert_eq!(back.zones().as_deref(), Some("count=3 active=1"), "restored from:\n{text}");
    assert_eq!(back.zone_list(), three, "restored from:\n{text}");
    let asked = back.starts.take_terminals();
    assert_eq!(asked.iter().map(|a| a.profile.name.as_str()).collect::<Vec<_>>(), ["Shell"; 3], "{asked:?}");
}

// ---- session restore's fallbacks (e2e `restore-fallbacks`) ----

/// `restore-fallbacks`' window: a recorded tab of a profile the config no
/// longer has, in a directory that is gone, restores as the default
/// profile in the home directory, its tab saying why; the next tab, of
/// `Shell` in a directory that is there, restores in it. (Bad state files
/// are `main.rs`'s `bad_state_files_restore_nothing_and_say_why`.)
#[test]
fn a_restored_tab_of_a_gone_profile_and_directory_starts_as_the_default_in_home() {
    let there = std::env::temp_dir();
    let gone = there.join(format!("brindle-gone-{}", std::process::id()));
    assert!(!gone.exists(), "{} is there", gone.display());
    let tab = |profile: &str, cwd: &Path| {
        // A literal string, for a Windows path's backslashes.
        format!("[[windows.tabs]]\nkind = \"local\"\nprofile = \"{profile}\"\ncwd = '{}'\n", cwd.display())
    };
    let text = format!("version = 1\n\n[[windows]]\nactive = 0\n\n{}\n{}", tab("Removed", &gone), tab("Shell", &there));
    let window = session::State::parse(&text).expect("the state").windows.remove(0);
    let mut s = Started::launched(SHELL, Launch::Restore(window));
    let asked = s.starts.take_terminals();
    let started: Vec<(&str, Option<&Path>)> = asked.iter().map(|a| (a.profile.name.as_str(), a.dir())).collect();
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"));
    assert_eq!(started, [("Shell", Some(home.as_path())), ("Shell", Some(there.as_path()))]);
    assert_eq!(s.w.tabs(), (2, Some(0)));
    let screen = s.screen();
    assert!(
        screen.contains("this tab's profile \"Removed\" is gone from the config; using Shell"),
        "the restored tab doesn't say its profile is gone: {screen:?}"
    );
}

// ---- the settings tab is not recorded (OpenSpec change `settings-in-a-tab`) ----

/// The recorded window leaves the settings tab out: its tabs are the
/// terminals', and the active one is a terminal's even while the settings are
/// the active tab, and a restore of it opens no settings.
#[test]
fn the_snapshot_leaves_the_settings_tab_out() {
    let mut s = Started::new(SHELL);
    s.action("new_tab");
    let ws = s.w.ws.clone();
    let before = s.w.cx.update(|window, cx| ws.read(cx).snapshot(window, cx));
    assert_eq!(before.tabs.len(), 2, "the terminals are recorded");
    assert_eq!(before.active, 1, "the second tab is active");

    s.action("open_settings");
    assert_eq!(s.w.tabs(), (3, Some(2)), "the settings sit after them, active");
    let with = s.w.cx.update(|window, cx| ws.read(cx).snapshot(window, cx));
    assert_eq!(with.tabs, before.tabs, "the settings tab was recorded");
    assert!(with.active < with.tabs.len(), "the active tab is a recorded one: {}", with.active);
    assert_eq!(with.active, before.active, "the next launch shows the tab the settings opened from");

    let text = session::State::new(vec![with]).to_text().expect("the state's text");
    let window = session::State::parse(&text).expect("the state").windows.remove(0);
    let mut back = Started::launched(SHELL, Launch::Restore(window));
    assert_eq!(back.w.tabs().0, 2, "restored from:\n{text}");
    assert_eq!(back.w.line("settings"), None);
}
