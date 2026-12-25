//! The git row below the breadcrumb's row (OpenSpec change
//! `agents-git-status`, task 5.1): asked for on opening and focus, shown
//! from the zone's answers, one stop before the prompt input.

use std::path::PathBuf;

use brindle_remote_protocol::client::{GitRepo, GitState, Head, Upstream};

use super::*;
use crate::agent::NotSent;
use crate::server::{Host, HostHome};

/// Directories of this machine, in its own path style: git is asked only of
/// a full path (`agents-remote-home-paths` decision 1), and a POSIX one is
/// none on Windows. A repository's top level, one below it, and one outside.
pub(super) const BRINDLE: &str = if cfg!(windows) { r"C:\w\brindle" } else { "/w/brindle" };
const BRINDLE_SRC: &str = if cfg!(windows) { r"C:\w\brindle\src" } else { "/w/brindle/src" };
const ELSEWHERE: &str = if cfg!(windows) { r"C:\w\plain" } else { "/w/plain" };

/// A zone of the Fake profile running in `dir`, its prompt focused.
fn in_dir(dir: &str) -> Fixture {
    let mut app = app();
    set_config(FAKE_PROFILE, &mut app);
    let profile = app.update(|cx| Settings::get(cx).config.profile("Fake").expect("the Fake profile").clone());
    let zone = app.update(|cx| Zone::linked(&profile, None, Some(PathBuf::from(dir)), cx));
    let mut f = Fixture::over(zone, app);
    f.settle();
    f
}

/// Makes the window the focused one, as the user's is (GPUI's test window
/// starts inactive, and a focus change in an inactive window is no focus
/// in for the zone's listeners).
pub(super) fn activate(f: &mut Fixture) {
    f.cx.deactivate_window();
    f.cx.update(|window, _| window.activate_window());
    f.settle();
}

/// The remote `A8`, which no connection reaches.
fn a8() -> Host {
    let target = crate::config::RemoteTarget::Ssh {
        host: "a8.invalid".into(),
        user: None,
        port: None,
        identity_file: None,
        ssh_args: Vec::new(),
    };
    Host::named("A8", target)
}

/// [`in_dir`], on the remote [`a8`].
fn on_a8(dir: &str) -> Fixture {
    let mut app = app();
    set_config(FAKE_PROFILE, &mut app);
    let profile = app.update(|cx| Settings::get(cx).config.profile("Fake").expect("the Fake profile").clone());
    let zone = app.update(|cx| Zone::linked_on(&a8(), &profile, None, Some(PathBuf::from(dir)), cx));
    let mut f = Fixture::over(zone, app);
    f.settle();
    f
}

/// The agent's conversation, in directory `cwd` of its host.
fn conversation_in(cwd: &str) -> Event {
    let Event::Conversation { conversation } = super::conversation(crate::agent::transcript::Continuation::Neither) else {
        unreachable!("a conversation")
    };
    Event::Conversation { conversation: crate::agent::transcript::Conversation { cwd: cwd.into(), ..conversation } }
}

/// `agents-remote-home-paths` decision 1, on a host that hasn't said its
/// home directory (a terminal server from before it did): a zone in
/// `~/src/garden` asks nothing it can't name in full, so never shows `git
/// error`, and asks about its conversation's directory once it is known;
/// what the core pushes for that directory is the zone's.
#[test]
fn a_zone_in_a_tilde_directory_asks_about_its_conversations() {
    let mut f = on_a8("~/src/garden");
    activate(&mut f);
    assert!(asked(&f).is_empty(), "not before the conversation says the full path");
    assert!(shown(&mut f).is_none());

    f.feed(&[conversation_in("/home/u/src/garden"), ready()]);
    assert_eq!(asked(&f), ["/home/u/src/garden"]);
    answer(&mut f, true, "/home/u/src/garden", repo("/home/u/src/garden", "", 1));
    assert_eq!(shown(&mut f).expect("a row").name, "Repository: main, 2 ahead, 1 changed file");
    answer(&mut f, false, "/home/u/src/garden", repo("/home/u/src/garden", "", 2));
    assert_eq!(shown(&mut f).expect("a row").name, "Repository: main, 2 ahead, 2 changed files", "pushed");
    assert!(asked(&f).is_empty(), "one ask");
}

/// The home directory `path` said by a remote's core.
fn home(path: &str) -> Option<HostHome> {
    Some(HostHome::parse(path, brindle_term_core::shell_integration::PathStyle::Posix).expect("a full path"))
}

/// `agents-remote-home-paths` 4.1 and 4.3: once the zone's host says its
/// home directory, git is asked by the directory's full path without the
/// conversation, the breadcrumb's tooltip is that path and its text still
/// starts with `~`, as another zone's on that host does whose directory was
/// reported in full; a zone elsewhere is as it was.
#[test]
fn a_hosts_home_directory_names_a_tilde_directory_in_full() {
    let root = |f: &Fixture| {
        let root = f.view.read_with(f.cx, |view, _| view.crumb_root.clone()).expect("a root crumb");
        (root.0.to_string(), root.1.to_string())
    };
    let pair = |shown: &str, full: &str| (shown.to_string(), full.to_string());
    let mut f = on_a8("~/src/garden");
    assert!(asked(&f).is_empty(), "the home isn't known yet");
    assert_eq!(root(&f), pair("a8.invalid:~/src/garden", "~/src/garden"));

    // A second zone of the app, on the same host, in a directory it reported.
    let profile = f.cx.update(|_, cx| Settings::get(cx).config.profile("Fake").expect("the Fake profile").clone());
    let reported = f.cx.update(|_, cx| Zone::linked_on(&a8(), &profile, None, Some(PathBuf::from("/home/u/src/api")), cx));
    let mut reported = Fixture::over(reported, f.cx.cx.clone());
    reported.settle();
    assert_eq!(root(&reported), pair("a8.invalid:/home/u/src/api", "/home/u/src/api"));

    *f.zone.home.borrow_mut() = home("/home/u");
    f.feed(&[ready()]);
    assert_eq!(asked(&f), ["/home/u/src/garden"], "asked in full, with no conversation yet");
    assert_eq!(root(&f), pair("a8.invalid:~/src/garden", "/home/u/src/garden"));
    reported.settle();
    assert_eq!(root(&reported), pair("a8.invalid:~/src/api", "/home/u/src/api"), "the other zone on it");

    // The conversation says the same directory: nothing more is asked, and
    // what the core pushes for it is the zone's.
    answer(&mut f, true, "/home/u/src/garden", repo("/home/u/src/garden", "", 1));
    f.feed(&[conversation_in("/home/u/src/garden")]);
    assert!(asked(&f).is_empty());
    answer(&mut f, false, "/home/u/src/garden", repo("/home/u/src/garden", "", 3));
    assert!(shown(&mut f).expect("a row").name.ends_with("3 changed files"));

    // Only a likeness isn't under it; the home itself is `~`.
    for (dir, text) in [("/home/user2/src", "a8.invalid:/home/user2/src"), ("/home/u", "a8.invalid:~")] {
        let zone = f.cx.update(|_, cx| Zone::linked_on(&a8(), &profile, None, Some(PathBuf::from(dir)), cx));
        let mut other = Fixture::over(zone, f.cx.cx.clone());
        other.settle();
        assert_eq!(root(&other), pair(text, dir), "known as the zone opens");
    }
}

/// `agents-remote-home-paths` decision 3: a zone opened before its remote's
/// keys were edited and one opened after are on two machines under one
/// name. Each keeps showing its directory from its own machine's home,
/// whichever says it again.
#[test]
fn a_remote_under_edited_keys_leaves_an_open_zones_home_alone() {
    let label = |f: &Fixture| f.view.read_with(f.cx, |view, _| view.crumb_root.clone()).expect("a root crumb").0.to_string();
    let mut old = on_a8("/home/u/src");
    *old.zone.home.borrow_mut() = home("/home/u");
    old.feed(&[ready()]);
    let profile = old.cx.update(|_, cx| Settings::get(cx).config.profile("Fake").expect("the Fake profile").clone());
    let target = crate::config::RemoteTarget::Ssh {
        host: "b9.invalid".into(),
        user: None,
        port: None,
        identity_file: None,
        ssh_args: Vec::new(),
    };
    let edited = Host::named("A8", target);
    let zone = old.cx.update(|_, cx| Zone::linked_on(&edited, &profile, None, Some(PathBuf::from("/srv/u/src")), cx));
    *zone.home.borrow_mut() = home("/srv/u");
    let mut new = Fixture::over(zone, old.cx.cx.clone());
    new.settle();
    new.feed(&[ready()]);
    old.settle();
    assert_eq!((label(&old), label(&new)), ("a8.invalid:~/src".into(), "b9.invalid:~/src".into()));
    old.feed(&[conversation_in("/home/u/src")]);
    new.settle();
    assert_eq!((label(&old), label(&new)), ("a8.invalid:~/src".into(), "b9.invalid:~/src".into()));
}

/// `agents-remote-home-paths` decision 1, on a host whose terminal server
/// runs under another `HOME` than its agents (the profile's `env`, a login
/// shell's): the conversation's directory is what git is asked of, not what
/// the server's home makes of the zone's `~`, and the breadcrumb and the
/// tooltip say where the agent is.
#[test]
fn a_tilde_directory_is_the_conversations_whatever_home_the_host_says() {
    let mut f = on_a8("~/src");
    *f.zone.home.borrow_mut() = home("/home/u");
    f.feed(&[conversation_in("/data/u/src"), ready()]);
    assert_eq!(asked(&f), ["/data/u/src"]);
    answer(&mut f, true, "/data/u/src", repo("/data/u/src", "", 1));
    assert!(shown(&mut f).expect("a row").name.ends_with("1 changed file"));
    let root = f.view.read_with(f.cx, |view, _| view.crumb_root.clone()).expect("a root crumb");
    assert_eq!((root.0.as_ref(), root.1.as_ref()), ("a8.invalid:~/src", "/data/u/src"));
}

/// `agents-remote-home-paths` decisions 1 and 3: a host's home remembered
/// from an earlier connection may have gone stale. A zone opened by it
/// keeps its `~`, and asks git by what its own connection says.
#[test]
fn a_remembered_home_gone_stale_names_no_directory() {
    let mut earlier = on_a8("/srv/app");
    *earlier.zone.home.borrow_mut() = home("/home/u");
    earlier.feed(&[ready()]);
    let profile = earlier.cx.update(|_, cx| Settings::get(cx).config.profile("Fake").expect("the Fake profile").clone());
    let zone = earlier.cx.update(|_, cx| Zone::linked_on(&a8(), &profile, None, Some(PathBuf::from("~/src")), cx));
    *zone.home.borrow_mut() = home("/data/u");
    let mut f = Fixture::over(zone, earlier.cx.cx.clone());
    f.settle();
    f.feed(&[ready()]);
    assert_eq!(asked(&f), ["/data/u/src"], "never the stale home's");
    let root = f.view.read_with(f.cx, |view, _| view.crumb_root.clone()).expect("a root crumb");
    assert_eq!((root.0.as_ref(), root.1.as_ref()), ("a8.invalid:~/src", "/data/u/src"));
}

/// [`in_dir`], the window active and the opening's asks answered with
/// `state`, nothing left waiting.
pub(super) fn settled_in(dir: &str, state: GitState) -> Fixture {
    let mut f = in_dir(dir);
    activate(&mut f);
    while !asked(&f).is_empty() {
        answer(&mut f, true, dir, state.clone());
    }
    f
}

/// The directories the zone asked about since the last look.
fn asked(f: &Fixture) -> Vec<String> {
    f.zone.take_git_asks()
}

/// `main` two ahead of its upstream, with `changed` unstaged files, at
/// top level `top` (`prefix` below it).
pub(super) fn repo(top: &str, prefix: &str, changed: u32) -> GitState {
    GitState::Repo(Box::new(GitRepo {
        head: Head::Branch { name: "main".into() },
        oid: Some("e8d58a52e671d21db4e9a04cab2ca6fbbbd7814f".into()),
        upstream: Some(Upstream { name: "origin/main".into(), ahead: 2, behind: 0, gone: false }),
        worktree: None,
        top: Some(top.into()),
        prefix: Some(prefix.into()),
        staged: 0,
        unstaged: changed,
        conflicted: 0,
        untracked: Some(0),
        changed,
        lines: None,
        partial: false,
    }))
}

/// The zone's answer to its last ask (`Some`) or a pushed `GIT` (`None`).
fn answer(f: &mut Fixture, asked: bool, dir: &str, state: GitState) {
    let request = asked.then(|| f.zone.last_request());
    f.zone.sink.git(request, dir, state);
    f.settle();
}

fn shown(f: &mut Fixture) -> Option<model::GitView> {
    f.view.read_with(f.cx, |view, _| view.git_view.clone())
}

/// A zone whose git row shows, so its stops are the prompt input and that
/// row.
pub(super) fn zone_with_a_git_row() -> Fixture {
    settled_in(BRINDLE, repo(BRINDLE, "", 1))
}

pub(super) fn git_focus(f: &mut Fixture) -> FocusHandle {
    f.view.read_with(f.cx, |view, _| view.git_focus.clone())
}

/// Opening the zone asks once; focusing it again asks again; the answer
/// for a subdirectory shows the row after the directory, in the
/// breadcrumb's first item and on its line (`agents-git-in-breadcrumb`),
/// the repository's name its first badge.
#[test]
fn the_row_follows_the_directory_with_the_repositorys_name_in_a_subdirectory() {
    let mut f = in_dir(BRINDLE_SRC);
    assert_eq!(asked(&f), [BRINDLE_SRC], "asked on opening");
    answer(&mut f, true, BRINDLE_SRC, repo(BRINDLE, "src/", 5));
    let view = shown(&mut f).expect("a row");
    let labels: Vec<&str> = view.badges.iter().map(|badge| badge.label.as_str()).collect();
    assert_eq!(labels.first(), Some(&"brindle"), "{labels:?}");
    assert!(labels.contains(&"main"), "{labels:?}");
    assert_eq!(view.name, "Repository brindle: main, 2 ahead, 5 changed files");
    let (trail, git, prompt) =
        (bounds_of(&mut f, "agent-trail"), bounds_of(&mut f, "agent-git"), bounds_of(&mut f, "agent-prompt-drop"));
    let (crumbs, first, next) = (bounds_of(&mut f, "breadcrumb"), bounds_of(&mut f, "breadcrumb-item-0"), bounds_of(&mut f, "breadcrumb-item-1"));
    let separator = bounds_of(&mut f, "breadcrumb-separator-0");
    assert!(trail.top() <= git.top() && git.bottom() <= trail.bottom(), "{git:?} on the line {trail:?}");
    assert!(crumbs.left() <= git.left() && git.right() <= crumbs.right(), "inside the breadcrumb: {crumbs:?} {git:?}");
    assert!(first.left() < git.left() && git.right() <= first.right(), "inside its first item, after the directory: {first:?} {git:?}");
    assert!(git.right() <= separator.left() && separator.right() <= next.left(), "before the first separator: {git:?} {separator:?} {next:?}");
    assert!(trail.bottom() <= prompt.top(), "{trail:?} above {prompt:?}");
    assert!(f.hit_names().iter().any(|name| name == "git"), "the row is @git");
}

/// At the repository's top level the row has no name; the trigger's name
/// says so.
#[test]
fn the_row_leaves_the_name_out_at_the_top_level() {
    let mut f = in_dir(BRINDLE);
    answer(&mut f, true, BRINDLE, repo(BRINDLE, "", 5));
    let view = shown(&mut f).expect("a row");
    assert_eq!(view.badges.first().map(|badge| badge.label.as_str()), Some("main"));
    assert_eq!(view.name, "Repository: main, 2 ahead, 5 changed files");
}

/// Not a repository, or a core that doesn't read git state: no row, and
/// no stop; the breadcrumb's row stays directly above the input.
#[test]
fn no_row_outside_a_repository_or_without_the_cores_offer() {
    let mut f = in_dir(ELSEWHERE);
    answer(&mut f, true, ELSEWHERE, GitState::NotARepo);
    assert!(shown(&mut f).is_none());
    assert!(f.cx.debug_bounds("agent-git").is_none());
    let git = git_focus(&mut f);
    assert!(!f.view.read_with(f.cx, |view, cx| view.stops(cx)).contains(&git), "no stop");

    // The core's WELCOME has no `git`: the opening's ask isn't offered,
    // and focus asks nothing more.
    let mut app = app();
    set_config(FAKE_PROFILE, &mut app);
    let profile = app.update(|cx| Settings::get(cx).config.profile("Fake").expect("the Fake profile").clone());
    let zone = app.update(|cx| Zone::linked(&profile, None, Some(PathBuf::from(ELSEWHERE)), cx));
    zone.refuse.set(Some(NotSent::NotOffered));
    let mut f = Fixture::over(zone, app);
    f.settle();
    activate(&mut f);
    assert_eq!(asked(&f), [ELSEWHERE], "one ask, not offered");
    let (prompt, elsewhere) = (f.prompt_handle(), git_focus(&mut f));
    f.focus(&elsewhere);
    f.focus(&prompt);
    assert!(asked(&f).is_empty(), "no ask once unsupported");
    assert!(shown(&mut f).is_none(), "unsupported shows nothing");
    let dump = f.zone.agent.read_with(f.cx, |agent, cx| agent.model().wait_text(&agent.offer(cx), &links::plan_here, wall_now()));
    assert!(dump.contains("--- git state=unsupported\n"), "{dump}");
    let (trail, prompt) = (bounds_of(&mut f, "agent-trail"), bounds_of(&mut f, "agent-prompt-drop"));
    assert!(trail.bottom() <= prompt.top());
}

/// No git, and git's refusal: muted badges, the hover card's text saying
/// why.
#[test]
fn no_git_and_a_refusal_show_muted() {
    let mut f = in_dir(ELSEWHERE);
    answer(&mut f, true, ELSEWHERE, GitState::NoGit);
    let view = shown(&mut f).expect("a row");
    assert_eq!(view.tone, model::RowTone::Muted, "{view:?}");
    assert!(view.card("this machine", wall_now()).iter().any(|line| line.contains("git")), "{:?}", view.card("this machine", wall_now()));

    answer(&mut f, false, ELSEWHERE, GitState::Refused { message: "detected dubious ownership".into() });
    let view = shown(&mut f).expect("a row");
    assert_eq!(view.tone, model::RowTone::Muted);
    assert!(view.card("this machine", wall_now()).iter().any(|line| line.contains("dubious ownership")));
}

/// Tab from the breadcrumb row's last control reaches the git row's stop,
/// then the prompt input; focusing the row opens its card and asks.
#[test]
fn tab_reaches_the_git_row_before_the_prompt() {
    let mut f = settled_in(BRINDLE, repo(BRINDLE, "", 1));
    let (git, prompt) = (git_focus(&mut f), f.prompt_handle());
    let stops = f.view.read_with(f.cx, |view, cx| view.stops(cx));
    let at = stops.iter().position(|stop| *stop == git).expect("a stop");
    assert_eq!(stops.last(), Some(&git), "the last before going round to the prompt: {stops:?}");
    f.focus(&stops[at - 1]);
    asked(&f);
    assert_eq!(f.tabs(2), [git.clone(), prompt.clone()]);
    assert!(!asked(&f).is_empty(), "focus asks");
    f.focus(&git);
    assert!(f.cx.debug_bounds("agent-git-card").is_some(), "the card opens on focus");
}

/// Narrowed until the row doesn't fit, it stays one line: badges drop from
/// its end, the branch's kept; widened again, they come back.
#[test]
fn a_narrowed_row_stays_one_line_and_keeps_the_branch() {
    let mut f = settled_in(BRINDLE_SRC, repo(BRINDLE, "src/", 5));
    let kept = |f: &mut Fixture| {
        f.settle();
        f.settle();
        f.view.read_with(f.cx, |view, _| view.line_kept.borrow().clone()).expect("measured").fit.git
    };
    f.cx.simulate_resize(gpui::size(px(640.), px(480.)));
    let wide = kept(&mut f);
    assert!(wide.iter().all(|kept| *kept), "every badge with room: {wide:?}");
    let one_line = bounds_of(&mut f, "agent-git").size.height;

    f.cx.simulate_resize(gpui::size(px(90.), px(480.)));
    let narrow = kept(&mut f);
    let view = shown(&mut f).expect("a row");
    let branch = view.badges.iter().position(|badge| badge.label == "main").expect("a branch badge");
    assert!(narrow[branch], "the branch stays: {narrow:?}");
    assert!(narrow.iter().any(|kept| !kept), "some dropped: {narrow:?}");
    assert_eq!(bounds_of(&mut f, "agent-git").size.height, one_line, "one line");

    f.cx.simulate_resize(gpui::size(px(640.), px(480.)));
    assert_eq!(kept(&mut f), wide);
}

/// Task 5.2: the row is one focusable button after the breadcrumb, named
/// for the repository below its top level and without the name at it, the
/// hover card's text its description.
#[test]
fn the_row_reads_as_one_named_button_after_the_breadcrumb() {
    use crate::test_support::a11y::{self as tree, A11yTree};
    use brindle_ui::a11y::Role;
    let f = settled_in(BRINDLE_SRC, repo(BRINDLE, "src/", 5));
    tree::activate(f.cx);
    let tree = A11yTree::read(f.cx);
    let name = "Repository brindle: main, 2 ahead, 5 changed files";
    let button = tree.find(Role::Button, name);
    let description = button.description.clone().unwrap_or_default();
    assert!(description.contains(BRINDLE), "the top level's path: {description:?}");
    let order: Vec<&str> = tree.all().into_iter().map(|node| node.name()).collect();
    let crumb = order.iter().position(|label| *label == "breadcrumb").unwrap_or_else(|| panic!("{}", tree.outline()));
    let git = order.iter().position(|label| *label == name).expect("the button");
    assert!(crumb < git, "after the breadcrumb: {}", tree.outline());

    let f = settled_in(BRINDLE, repo(BRINDLE, "", 5));
    tree::activate(f.cx);
    let tree = A11yTree::read(f.cx);
    tree.find(Role::Button, "Repository: main, 2 ahead, 5 changed files");
}

/// A subagent shown: the same row below the breadcrumb's subagent trail,
/// the dock's last row, no prompt input; its stop after the subagent's
/// conversation's.
#[test]
fn a_shown_subagent_keeps_the_same_row_as_the_docks_last() {
    use crate::agent::transcript::{Child, ChildState, ThreadId, ToolKind, ToolStatus};
    let mut f = settled_in(BRINDLE, repo(BRINDLE, "", 1));
    let before = shown(&mut f).expect("a row");
    f.feed(&[
        ready(),
        added(1, user("go")),
        added(2, Entry::tool("call_a".into(), "Agent: explore".into(), ToolKind::Other, ToolStatus::Completed)),
        Event::Child {
            child: Child {
                thread: ThreadId(1),
                parent: None,
                name: "explorer".into(),
                task: "Look around".into(),
                call: Some(EntryId(2)),
                state: ChildState::Running,
            },
        },
    ]);
    f.cx.dispatch_action(crate::actions::AgentNextSubagent);
    f.settle();
    assert!(f.cx.debug_bounds("agent-prompt-drop").is_none(), "no prompt input");
    assert_eq!(shown(&mut f), Some(before), "the same row");
    let (trail, git) = (bounds_of(&mut f, "agent-trail"), bounds_of(&mut f, "agent-git"));
    assert!(trail.top() <= git.top() && git.bottom() <= trail.bottom(), "{git:?} on the line {trail:?}");
    // The line's stops come after the conversation's: the git badges, then
    // the conversation button (a menu with the subagent held).
    let (git, button) = (git_focus(&mut f), f.view.read_with(f.cx, |view, _| view.conversation_button.clone()));
    let stops = f.view.read_with(f.cx, |view, cx| view.stops(cx));
    let at = stops.iter().position(|stop| *stop == git).expect("the git stop");
    assert_eq!(stops.get(at + 1), Some(&button), "the conversation button next: {stops:?}");
    assert_eq!(stops.last(), Some(&button), "the line's last stop");
}

/// The agent-zones scenario "The git row appears while following the end"
/// (review M3): a conversation followed to its end, then the first answer
/// grows the dock by the git row, and the last item stays whole above it.
#[test]
fn the_git_row_appearing_keeps_the_conversations_end_in_view() {
    let mut f = in_dir(BRINDLE);
    let mut events = vec![ready()];
    events.extend((1..=12).map(|n| added(n, crate::agent::test_support::agent(&format!("Reply {n}")))));
    f.feed(&events);
    f.cx.simulate_resize(gpui::size(px(640.), px(480.)));
    f.settle();
    assert!(f.cx.debug_bounds("agent-git").is_none(), "no row before the answer");
    let last = bounds_of(&mut f, "agent-part 12-0");
    let before = bounds_of(&mut f, "agent-trail");
    assert!(last.bottom() <= before.top(), "at the end before: {last:?}");

    answer(&mut f, true, BRINDLE, repo(BRINDLE, "", 5));
    f.settle();
    let (trail, git) = (bounds_of(&mut f, "agent-trail"), bounds_of(&mut f, "agent-git"));
    let last = bounds_of(&mut f, "agent-part 12-0");
    assert!(trail.top() <= git.top() && git.bottom() <= trail.bottom(), "the row came on the line: {git:?} in {trail:?}");
    // The line is one row whether or not git has badges: nothing above it
    // moves, and the conversation never jumps when they arrive.
    assert_eq!(trail, before, "the line didn't move or change size");
    assert!(last.bottom() <= trail.top(), "the end still in view: {last:?} above the dock at {trail:?}");
}

/// Review L3: the row goes while it has focus, and focus moves to the
/// prompt; when it comes back, focusing it asks again, its handle keeping
/// its listener.
#[test]
fn a_row_that_goes_and_comes_back_still_asks_on_focus() {
    let mut f = settled_in(BRINDLE, repo(BRINDLE, "", 1));
    let (git, prompt) = (git_focus(&mut f), f.prompt_handle());
    f.focus(&git);
    while !asked(&f).is_empty() {
        answer(&mut f, true, BRINDLE, repo(BRINDLE, "", 1));
    }
    answer(&mut f, false, BRINDLE, GitState::NotARepo);
    assert!(shown(&mut f).is_none(), "the row went");
    assert_eq!(f.focused(), Some(prompt), "focus moved to the prompt");
    while !asked(&f).is_empty() {
        answer(&mut f, true, BRINDLE, GitState::NotARepo);
    }

    answer(&mut f, false, BRINDLE, repo(BRINDLE, "", 2));
    assert!(shown(&mut f).is_some(), "the row came back");
    assert!(asked(&f).is_empty());
    let git = git_focus(&mut f);
    f.focus(&git);
    assert_eq!(asked(&f), [BRINDLE], "focusing the row asks");
}

/// Each ask carries `[agent] git_command`: the default without one, the
/// config's words with it.
#[test]
fn an_ask_carries_the_configured_git_command() {
    let f = in_dir(BRINDLE);
    assert_eq!(f.zone.take_git_calls(), [(BRINDLE.to_string(), vec!["git".to_string()])], "the default");

    let mut app = app();
    set_config(&format!("[agent]\ngit_command = [\"git\", \"-c\", \"core.fsmonitor=false\"]\n{FAKE_PROFILE}"), &mut app);
    let profile = app.update(|cx| Settings::get(cx).config.profile("Fake").expect("the Fake profile").clone());
    let zone = app.update(|cx| Zone::linked(&profile, None, Some(PathBuf::from(ELSEWHERE)), cx));
    let mut f = Fixture::over(zone, app);
    f.settle();
    let command = vec!["git".to_string(), "-c".into(), "core.fsmonitor=false".into()];
    assert_eq!(f.zone.take_git_calls(), [(ELSEWHERE.to_string(), command)], "the config's command");
}

/// A `GIT` the core pushed after the agent's tool call changes the row,
/// with no ask from the zone; while the zone stays focused and idle, it
/// asks nothing more.
#[test]
fn a_pushed_state_changes_the_row_and_an_idle_zone_asks_nothing() {
    let mut f = settled_in(BRINDLE, repo(BRINDLE, "", 1));
    f.feed(&[ready(), added(1, user("go")), working()]);
    answer(&mut f, false, BRINDLE, repo(BRINDLE, "", 4));
    let view = shown(&mut f).expect("a row");
    assert!(view.name.ends_with("4 changed files"), "{}", view.name);
    f.feed(&[ended(StopReason::EndTurn)]);
    assert!(asked(&f).is_empty(), "no ask from the zone");
}

/// `agents-breadcrumb-menus` 5.2 (design decisions 1 and 3): the dock's
/// line stays one row at 320, 560, and 1200 px with a long path, a long
/// branch, a long and a right-to-left subagent name, and tasks; its two
/// buttons are drawn at every width, and the line's top and height stay as
/// they were when the git badges come (what is on it may move sideways).
#[test]
fn the_line_stays_one_row_at_any_width() {
    use super::background::{child_named, task};
    use crate::agent::transcript::{ChildState, TaskState};
    let long = if cfg!(windows) { r"C:\w\a-rather-long-directory-name\another-quite-long-one\brindle\src" } else { "/w/a-rather-long-directory-name/another-quite-long-one/brindle/src" };
    let mut f = in_dir(long);
    activate(&mut f);
    f.feed(&[ready(), added(1, user("go"))]);
    f.feed(&[child_named(1, "a-subagent-with-a-remarkably-long-name-indeed", ChildState::Running), child_named(2, "בדיקה של שם ארוך מאוד", ChildState::Running)]);
    f.feed(&[Event::Task { task: task("t1", None, TaskState::Running) }, Event::Task { task: task("t2", None, TaskState::Running) }]);
    f.record_hits();
    let row = |f: &mut Fixture, width: f32| {
        f.cx.simulate_resize(gpui::size(px(width), px(480.)));
        f.settle();
        f.settle();
        let line = bounds_of(f, "agent-trail");
        assert!(line.size.height <= px(33.), "{width}px: the line is {:?} tall, not one row", line.size.height);
        for name in ["breadcrumb-conversation", "breadcrumb-tasks"] {
            assert!(f.hit(name).is_ok(), "{width}px: {name} isn't drawn: {:?}", f.hit_names());
        }
        line
    };
    let before: Vec<_> = [320., 560., 1200.].into_iter().map(|width| row(&mut f, width)).collect();
    // A long branch, then the git badges arriving: still one row, and the
    // line's top and height are what they were without them.
    let mut state = repo(long, "", 7);
    if let GitState::Repo(repo) = &mut state {
        repo.head = Head::Branch { name: "feature/a-branch-with-a-name-that-is-far-too-long-to-keep".into() };
    }
    answer(&mut f, true, long, state);
    for (width, without) in [320., 560., 1200.].into_iter().zip(before) {
        let with = row(&mut f, width);
        assert_eq!((with.origin.y, with.size.height), (without.origin.y, without.size.height), "{width}px: the line moved when git's badges came");
    }
}

/// A zone at a repository's top level, on `main` with a worktree, two
/// commits ahead, lines and 3 changed files (the user's mockup of
/// 2026-12-25), holding a subagent and a task: its line has the directory,
/// every badge, the conversation menu and the tasks menu.
fn line_with_everything() -> Fixture {
    use super::background::{child_named, task};
    use crate::agent::transcript::{ChildState, TaskState};
    use brindle_remote_protocol::client::{GitLines, Worktree};
    let mut state = repo(BRINDLE, "", 3);
    if let GitState::Repo(repo) = &mut state {
        repo.worktree = Some(Worktree { name: "paste".into(), path: BRINDLE.into(), main: "/w/main".into() });
        repo.lines = Some(GitLines { added: 19, removed: 4 });
    }
    let mut f = settled_in(BRINDLE, state);
    f.feed(&[ready(), added(1, user("go"))]);
    f.feed(&[child_named(1, "explorer", ChildState::Running)]);
    f.feed(&[Event::Task { task: task("t1", None, TaskState::Running) }]);
    f
}

/// The window `width` wide, and what the line keeps of its parts there.
fn fit_at(f: &mut Fixture, width: f32) -> model::LineFit {
    f.cx.simulate_resize(gpui::size(px(width), px(480.)));
    f.settle();
    f.settle();
    f.view.read_with(f.cx, |view, _| view.line_kept.borrow().clone()).expect("measured").fit
}

/// The first width, going down from 1000 px in steps of 20, at which the
/// line keeps its directory as `dir`.
fn narrowed_until(f: &mut Fixture, dir: model::DirFit) -> f32 {
    let mut width = 1000.;
    while fit_at(f, width).dir != dir {
        width -= 20.;
        assert!(width > 40., "no width gives {dir:?}");
    }
    width
}

/// `agents-git-in-breadcrumb`, "Directory and badges": at a wide size the
/// line reads the directory, the badges inside its item, a separator, the
/// conversation, a separator and the tasks, in that order, and nothing
/// after: the right end of the line is empty.
#[test]
fn the_line_reads_the_directory_the_badges_then_the_conversation_and_the_tasks() {
    let mut f = line_with_everything();
    let fit = fit_at(&mut f, 1200.);
    assert!(fit.git.iter().all(|kept| *kept) && fit.dir == model::DirFit::Full, "everything kept: {fit:?}");
    let view = shown(&mut f).expect("a row");
    assert_eq!(view.badges.iter().map(|badge| badge.label.as_str()).collect::<Vec<_>>(), ["main", "wt paste", "↑2", "+19 −4", "● 3"]);
    let names = ["breadcrumb-item-0", "agent-git", "breadcrumb-separator-0", "breadcrumb-item-1", "breadcrumb-separator-1", "breadcrumb-item-2"];
    let b: Vec<_> = names.iter().map(|name| bounds_of(&mut f, name)).collect();
    let (item, git, first, conversation, second, tasks) = (b[0], b[1], b[2], b[3], b[4], b[5]);
    assert!(item.left() < git.left() && git.right() <= item.right(), "the badges in the directory's item, after its text: {item:?} {git:?}");
    assert!(git.left() - item.left() > px(30.), "after the directory's text: {item:?} {git:?}");
    assert!(item.right() <= first.left() && first.right() <= conversation.left(), "{item:?} {first:?} {conversation:?}");
    assert!(conversation.right() <= second.left() && second.right() <= tasks.left(), "{conversation:?} {second:?} {tasks:?}");
    let (line, crumbs) = (bounds_of(&mut f, "agent-trail"), bounds_of(&mut f, "breadcrumb"));
    assert_eq!(crumbs.right(), tasks.right(), "the trail ends with the tasks");
    assert!(line.right() - tasks.right() > px(300.), "the right end is empty: {line:?} {tasks:?}");
    // The first separator comes after the badges, the first of the line.
    assert!(cx_bounds(&mut f, "breadcrumb-separator-2").is_none(), "two separators");
    // One row, as it was.
    assert!(line.size.height <= px(33.), "{line:?}");
}

fn cx_bounds(f: &mut Fixture, name: &'static str) -> Option<gpui::Bounds<Pixels>> {
    f.cx.debug_bounds(name)
}

/// "A narrow zone" and "The directory is gone": the badges give up what the
/// design says first and stay in the first item after the directory, then
/// stay first in the line when the directory goes, before the separator.
#[test]
fn the_badges_stay_in_the_first_segment_as_the_line_narrows() {
    let mut f = line_with_everything();
    let short = narrowed_until(&mut f, model::DirFit::Short);
    let fit = fit_at(&mut f, short);
    assert!(fit.git[0], "the branch stays: {fit:?}");
    let (item, git, first) = (bounds_of(&mut f, "breadcrumb-item-0"), bounds_of(&mut f, "agent-git"), bounds_of(&mut f, "breadcrumb-separator-0"));
    assert!(item.left() < git.left() && git.right() <= first.left(), "after the short directory: {item:?} {git:?} {first:?}");

    let gone = narrowed_until(&mut f, model::DirFit::Gone);
    assert!(gone < short);
    let fit = fit_at(&mut f, gone);
    assert!(fit.git[0], "the branch stays: {fit:?}");
    let (crumbs, item, git, first) =
        (bounds_of(&mut f, "breadcrumb"), bounds_of(&mut f, "breadcrumb-item-0"), bounds_of(&mut f, "agent-git"), bounds_of(&mut f, "breadcrumb-separator-0"));
    assert_eq!(item.left(), crumbs.left(), "the line starts with the first item");
    assert_eq!(git.left(), item.left(), "the badges start it, with no gap before them: {item:?} {git:?}");
    assert!(git.right() <= first.left(), "before the separator: {git:?} {first:?}");
    let next = bounds_of(&mut f, "breadcrumb-item-1");
    assert!(first.right() <= next.left(), "the conversation after it");
    assert!(bounds_of(&mut f, "agent-trail").size.height <= px(33.), "one row");
    assert!(f.hit("breadcrumb-conversation").is_ok() && f.hit("breadcrumb-tasks").is_ok(), "both buttons stay");
}

/// "Neither": a zone that isn't in a repository, its directory taken by
/// the width, starts with the conversation and has no separator before it;
/// while the directory shows it is first, and no badges follow it.
#[test]
fn a_zone_without_a_repository_starts_with_its_directory_then_its_conversation() {
    use super::background::{child_named, task};
    use crate::agent::transcript::{ChildState, TaskState};
    let mut f = settled_in(ELSEWHERE, GitState::NotARepo);
    f.feed(&[ready(), added(1, user("go")), child_named(1, "explorer", ChildState::Running)]);
    f.feed(&[Event::Task { task: task("t1", None, TaskState::Running) }]);
    let fit = fit_at(&mut f, 1200.);
    assert_eq!(fit.dir, model::DirFit::Full);
    assert!(cx_bounds(&mut f, "agent-git").is_none(), "no badges");
    let (item, first, next) = (bounds_of(&mut f, "breadcrumb-item-0"), bounds_of(&mut f, "breadcrumb-separator-0"), bounds_of(&mut f, "breadcrumb-item-1"));
    assert!(item.right() <= first.left() && first.right() <= next.left(), "directory, separator, conversation: {item:?} {first:?} {next:?}");

    narrowed_until(&mut f, model::DirFit::Gone);
    let (crumbs, item, first) = (bounds_of(&mut f, "breadcrumb"), bounds_of(&mut f, "breadcrumb-item-0"), bounds_of(&mut f, "breadcrumb-separator-0"));
    assert_eq!(item.left(), crumbs.left(), "the line starts with the conversation");
    assert!(item.right() <= first.left(), "no separator before it: {item:?} {first:?}");
    let tasks = bounds_of(&mut f, "breadcrumb-item-1");
    assert!(first.right() <= tasks.left(), "the one separator is before the tasks");
    assert!(cx_bounds(&mut f, "breadcrumb-separator-1").is_none(), "one separator");
}

/// A muted state (`no git`) and a stale repository take the same place as a
/// repository's badges: after the directory, in its item, before the
/// separator.
#[test]
fn a_muted_or_stale_state_sits_where_the_badges_do() {
    let mut f = line_with_everything();
    // A slow read keeps the repository the line had, marked stale.
    for (state, tone) in [(GitState::TimedOut, model::RowTone::Stale), (GitState::NoGit, model::RowTone::Muted)] {
        answer(&mut f, false, BRINDLE, state);
        assert_eq!(shown(&mut f).expect("a row").tone, tone);
        fit_at(&mut f, 1200.);
        let (item, git, first) =
            (bounds_of(&mut f, "breadcrumb-item-0"), bounds_of(&mut f, "agent-git"), bounds_of(&mut f, "breadcrumb-separator-0"));
        assert!(item.left() < git.left() && git.right() <= first.left(), "after the directory, before the separator: {item:?} {git:?} {first:?}");
    }
}

/// A zone with no directory of its own starts with its conversation, and
/// with a repository that its conversation's directory gives, with the
/// badges alone before the separator.
#[test]
fn a_zone_without_a_directory_starts_with_the_conversation_or_the_badges() {
    let mut app = app();
    set_config(FAKE_PROFILE, &mut app);
    let profile = app.update(|cx| Settings::get(cx).config.profile("Fake").expect("the Fake profile").clone());
    let zone = app.update(|cx| Zone::linked(&profile, None, None, cx));
    let mut f = Fixture::over(zone, app);
    f.settle();
    activate(&mut f);
    f.cx.simulate_resize(gpui::size(px(800.), px(480.)));
    f.settle();
    let (crumbs, item) = (bounds_of(&mut f, "breadcrumb"), bounds_of(&mut f, "breadcrumb-item-0"));
    assert_eq!(item.left(), crumbs.left(), "the conversation is first");
    assert!(cx_bounds(&mut f, "breadcrumb-separator-0").is_none(), "nothing to separate it from");
    assert!(cx_bounds(&mut f, "agent-git").is_none());

    f.feed(&[conversation_in(BRINDLE), ready()]);
    answer(&mut f, true, BRINDLE, repo(BRINDLE, "", 2));
    let (crumbs, item, git, first) =
        (bounds_of(&mut f, "breadcrumb"), bounds_of(&mut f, "breadcrumb-item-0"), bounds_of(&mut f, "agent-git"), bounds_of(&mut f, "breadcrumb-separator-0"));
    assert!(f.view.read_with(f.cx, |view, _| view.crumb_root.is_none()), "the zone has no directory of its own");
    assert_eq!((item.left(), git.left()), (crumbs.left(), crumbs.left()), "the badges are first: {item:?} {git:?}");
    assert!(git.right() <= first.left(), "before the separator");
}

/// "From the prompt": the line's stops are the git badges, the
/// conversation button, then the tasks button, just before the prompt
/// input, going round either way, and the tree a screen reader reads has
/// the same order.
#[test]
fn the_line_tabs_and_reads_git_then_the_conversation_then_the_tasks() {
    use crate::test_support::a11y::{self as tree, A11yTree};
    let mut f = line_with_everything();
    fit_at(&mut f, 1200.);
    let (git, conversation, tasks) = f.view.read_with(f.cx, |view, _| {
        (view.git_focus.clone(), view.conversation_button.clone(), view.tasks_button.clone())
    });
    let stops = f.view.read_with(f.cx, |view, cx| view.stops(cx));
    let at = stops.iter().position(|stop| *stop == git).expect("the git stop");
    assert_eq!(stops[at..], [git.clone(), conversation.clone(), tasks.clone()], "the line's stops end the zone's: {stops:?}");
    let prompt = f.prompt_handle();
    f.focus(&prompt);
    f.cx.simulate_keystrokes("shift-tab shift-tab shift-tab");
    assert_eq!(f.focused(), Some(git.clone()), "back from the prompt: the tasks, the conversation, the badges");
    assert_eq!(f.tabs(3), [conversation, tasks, prompt], "forward again to the prompt");

    tree::activate(f.cx);
    let tree = A11yTree::read(f.cx);
    let names: Vec<&str> = tree.all().into_iter().map(|node| node.name()).collect();
    let place = |name: &str| names.iter().position(|label| *label == name).unwrap_or_else(|| panic!("{name}: {}", tree.outline()));
    let (crumbs, badges) = (place("breadcrumb"), place("Repository: main, 2 ahead, 3 changed files"));
    let (conversation, tasks) = (place("Main conversation"), place("1 task"));
    assert!(crumbs < badges && badges < conversation && conversation < tasks, "read in the line's order: {}", tree.outline());
}

/// The badges' hover card opens above them from their left end, inside the
/// window, where it would have run off its left edge ending at theirs.
#[test]
fn the_badges_card_opens_from_their_left_end_inside_the_zone() {
    let mut f = line_with_everything();
    fit_at(&mut f, 1200.);
    let git = git_focus(&mut f);
    f.focus(&git);
    let (trigger, card) = (bounds_of(&mut f, "ui-hover-card-trigger"), bounds_of(&mut f, "ui-hover-card"));
    assert_eq!(card.left(), trigger.left(), "from the badges' left end: {card:?} {trigger:?}");
    assert!(card.left() >= px(0.) && card.bottom() <= trigger.top(), "inside the window, above them: {card:?}");
}
