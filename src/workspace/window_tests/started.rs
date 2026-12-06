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

    /// The app's config.
    fn config(&mut self) -> Config {
        self.w.cx.update(|_, cx| Workspace::settings(cx).clone())
    }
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
        asked.cwd,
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
