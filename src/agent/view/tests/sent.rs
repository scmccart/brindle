//! Sent files in the zone (OpenSpec change `agents-mcp-server`, task 5.4):
//! a row for each file on shadcn's Attachment, a press on a file of this
//! machine showing it in its folder through `BRINDLE_FOLDER_OPENER`'s
//! program (recorded, never a real file manager), and a remote's file named
//! by its host and path with no press at all.

use super::*;
use crate::agent::model::sent::SentAt;
use crate::agent::transcript::{NotShown, Original, SentFile, SentFiles, SentPath, SentState};
#[cfg(unix)]
use crate::links::{Gone, OpenError};
#[cfg(unix)]
use crate::server::{Host, HostHome};
#[cfg(unix)]
use crate::settings::{FolderOpener, LinkOpener};
#[cfg(unix)]
use gpui::BorrowAppContext as _;

fn sent(caption: Option<&str>, files: Vec<SentFile>) -> Entry {
    Entry::Sent { caption: caption.map(str::to_string), files: SentFiles::Looked { files } }
}

fn there(path: &str, real: &str, bytes: u64) -> SentFile {
    SentFile::new(
        SentPath::new(path),
        SentState::There {
            original: Original { path: Some(real.to_string()), bytes, modified: None },
            copy: Default::default(),
        },
    )
}

fn missing(path: &str) -> SentFile {
    SentFile::new(SentPath::new(path), SentState::NotShown { why: NotShown::Missing })
}

/// The zone's window has `opener` showing sent files, and `links` opening
/// links: two recording programs of their own, in `dir`. Gives each one's log.
#[cfg(unix)]
fn recording(f: &mut Fixture, dir: &std::path::Path) -> (std::path::PathBuf, std::path::PathBuf) {
    let record = |name: &str| {
        let log = dir.join(format!("{name}.log"));
        let program = dir.join(name);
        crate::test_support::write_executable(
            &program,
            &format!("#!/bin/sh\nprintf '%s\\n' \"$#\" \"$@\" >> '{}'\n", log.display()),
        );
        (program, log)
    };
    let (folder, folder_log) = record("folder-opener");
    let (link, link_log) = record("link-opener");
    f.cx.update(|_, cx| {
        cx.update_global::<Settings, _>(|settings, _| {
            settings.set_folder_opener(FolderOpener::Program(folder.display().to_string()));
            settings.set_link_opener(LinkOpener::Program(link.display().to_string()));
        })
    });
    (folder_log, link_log)
}

/// Whether a row, or the line under one, says `words` to an assistive
/// technology.
#[cfg(unix)]
fn says(f: &mut Fixture, words: &str) -> bool {
    use crate::test_support::a11y::{A11yTree, activate};
    use brindle_ui::a11y::Role;
    activate(f.cx);
    f.cx.update(|window, _| window.refresh());
    let tree = A11yTree::read(f.cx);
    tree.with_role(Role::Group).iter().any(|node| node.name() == words || node.description.as_deref() == Some(words))
}

/// Waits for what a press found, which a thread of its own looks up.
#[cfg(unix)]
fn until_it_says(f: &mut Fixture, words: &str) {
    crate::test_support::wait::until(words, Duration::from_secs(10), || {
        f.settle();
        says(f, words).then_some(())
    });
}

#[cfg(unix)]
fn on_a8() -> Fixture {
    let mut app = app();
    set_config(FAKE_PROFILE, &mut app);
    let profile = app.update(|cx| Settings::get(cx).config.profile("Fake").expect("the Fake profile").clone());
    let target = crate::config::RemoteTarget::Ssh {
        host: "a8.invalid".into(),
        user: None,
        port: None,
        identity_file: None,
        ssh_args: Vec::new(),
    };
    let host = Host::named("A8", target);
    let zone = app.update(|cx| Zone::linked_on(&host, &profile, None, Some(std::path::PathBuf::from("/home/u/src")), cx));
    *zone.home.borrow_mut() = Some(HostHome::parse("/home/u", brindle_term_core::shell_integration::PathStyle::Posix).expect("a home"));
    let mut f = Fixture::over(zone, app);
    f.settle();
    f
}

/// A zone with two files, a caption, one file that isn't shown, and a long
/// name: the heading, the caption and a row for each draw, in the error state
/// for the one that isn't there.
#[test]
fn files_draw_as_a_heading_a_caption_and_a_row_each() {
    let mut f = Fixture::new();
    let long = format!("/p/{}.png", "a-very-long-file-name-".repeat(10));
    f.feed(&[
        ready(),
        added(1, user("go")),
        added(2, sent(Some("Before and after"), vec![there("/p/a.png", "/p/a.png", 2048), missing("/p/gone.png"), there(&long, &long, 1)])),
    ]);
    assert!(f.cx.debug_bounds("agent-sent-heading").is_some(), "the line saying how many");
    assert!(f.cx.debug_bounds("agent-sent-caption").is_some(), "the caption");
    let model_rows =
        f.zone.agent.read_with(f.cx, |agent, _| match agent.model().blocks_of(crate::agent::model::Which::Main).iter().find(|b| b.entry == EntryId(2)) {
            Some(block) => match &block.body {
                BlockBody::Sent { files, .. } => crate::agent::model::sent::rows(files, &agent.sent_place()),
                _ => panic!("not sent files"),
            },
            None => panic!("no block"),
        });
    assert_eq!(model_rows.len(), 3);
    assert_eq!(model_rows[0].description.as_deref(), Some("2 KiB"));
    assert!(model_rows[1].error && model_rows[1].under.as_deref() == Some("not found"));
    let scroller = f.cx.debug_bounds("message-scroller").expect("the conversation");
    let row = f.cx.debug_bounds("agent-sent").expect("the entry drawn");
    assert!(row.right() <= scroller.right(), "a long name is cut inside the conversation: {row:?} in {scroller:?}");
    assert_eq!(f.hit_names().iter().filter(|name| name.starts_with("sent:2.")).count(), 3, "{:?}", f.hit_names());
}

/// How wide the row's name is drawn, and would be whole, after checking that
/// what the row says stays inside its box, and its line inside the
/// conversation. The zone has one sent file.
#[cfg(unix)]
fn name_widths(f: &mut Fixture, name: &str) -> (Pixels, Pixels) {
    use brindle_ui::ActiveFont as _;
    let within = |f: &mut Fixture, inner: &'static str, outer: &'static str| {
        let outer = f.cx.debug_bounds(outer).expect("drawn");
        if let Some(inner) = f.cx.debug_bounds(inner) {
            assert!(inner.right() <= outer.right(), "{name}: {inner:?} in {outer:?}");
        }
    };
    within(f, "attachment-description", "attachment");
    within(f, "agent-sent-under", "message-scroller");
    let drawn = f.cx.debug_bounds("attachment-title").expect("the name").size.width;
    // Its text is half as high as the square beside it (`text-xs` and
    // `size-6`), in the zone's own rems.
    let size = f.cx.debug_bounds("attachment-media").expect("the square").size.width / 2.;
    let name = SharedString::from(name.to_string());
    let whole = f.cx.update(|window, cx| {
        let run = gpui::TextStyle { font_family: cx.ui_font(), ..window.text_style() }.to_run(name.len());
        window.text_system().shape_line(name, size, &[run], None).width
    });
    (drawn, whole)
}

/// The spec's "On a remote", and every reason a file isn't shown for: the
/// file's name is drawn whole, whatever else the row says of it.
#[cfg(unix)]
#[test]
fn a_files_name_is_whole_beside_its_place_and_every_reason() {
    for path in ["/home/u/out/report.pdf", "/home/u/src/brindle/target/screenshots/after.png", "/srv/builds/nightly/artifacts/2026/chart.png"] {
        let mut f = on_a8();
        let name = path.rsplit('/').next().unwrap();
        f.feed(&[ready(), added(1, user("go")), added(2, sent(None, vec![there(path, path, 2048)]))]);
        let (drawn, whole) = name_widths(&mut f, name);
        assert!(drawn >= whole, "{path}: {drawn} of {whole}");
        assert!(f.cx.debug_bounds("agent-sent-under").is_some(), "{path}: where it is");
    }
    for why in NotShown::ALL {
        let mut f = Fixture::new();
        let file = SentFile::new(SentPath::new("/p/report.pdf"), SentState::NotShown { why });
        f.feed(&[ready(), added(1, user("go")), added(2, sent(None, vec![file]))]);
        let (drawn, whole) = name_widths(&mut f, "report.pdf");
        assert!(drawn >= whole, "{why:?}: {drawn} of {whole}");
    }
    let gone = [Gone::Missing, Gone::Link, Gone::NotAFile, Gone::Unreadable("Permission denied (os error 13)".into())];
    for why in gone {
        let mut f = Fixture::new();
        f.feed(&[ready(), added(1, user("go")), added(2, sent(None, vec![there("/p/report.pdf", "/p/report.pdf", 2048)]))]);
        let words = crate::links::reason(&OpenError::Gone(why));
        found(&mut f, "/p/report.pdf", &words);
        let (drawn, whole) = name_widths(&mut f, "report.pdf");
        assert!(drawn >= whole, "{words}: {drawn} of {whole}");
        assert!(says(&mut f, &words) && !says(&mut f, "2 KiB"), "{words}: in place of its size");
    }
}

/// As a press on the first file of entry 2, whose real path is `path`, ends
/// that found `words` wrong with it.
fn found(f: &mut Fixture, path: &str, words: &str) {
    let at = SentAt { shown: Shown::Main, entry: EntryId(2), index: 0, path: path.into() };
    f.zone.agent.update(f.cx, |agent, cx| agent.sent_failed(at, words, cx));
    f.settle();
}

/// A row that gets a line under it takes the room for it: what follows in
/// the conversation is drawn below, not over it.
#[test]
fn a_row_that_says_more_after_a_press_moves_what_follows_down() {
    let mut f = Fixture::new();
    let file = || sent(None, vec![there("/p/a.png", "/p/a.png", 1)]);
    f.feed(&[ready(), added(1, user("go")), added(2, file()), added(3, file())]);
    let gap = |f: &mut Fixture| f.hit_or_panic("sent:3.0").y - f.hit_or_panic("sent:2.0").y;
    let before = gap(&mut f);
    found(&mut f, "/p/a.png", "the file is gone");
    let under = f.cx.debug_bounds("agent-sent-under").expect("the line under the row").size.height;
    assert!(under > px(0.) && gap(&mut f) - before >= under - px(1.), "{} and {under} more", before);
}

/// What an assistive technology reads: each row a group named by the file's
/// name, its size as its description, and the line under it a group named by
/// its words.
#[test]
fn a_row_is_a_group_named_by_its_file_with_its_size_and_why_under_it() {
    use crate::test_support::a11y::A11yTree;
    use brindle_ui::a11y::Role;
    let mut f = Fixture::new();
    f.feed(&[ready(), added(1, user("go")), added(2, sent(None, vec![there("/p/a.png", "/p/a.png", 2048), missing("/p/gone.png")]))]);
    crate::test_support::a11y::activate(f.cx);
    f.cx.update(|window, _| window.refresh());
    let tree = A11yTree::read(f.cx);
    assert_eq!(tree.find(Role::Group, "a.png").description.as_deref(), Some("2 KiB"), "{}", tree.outline());
    assert_eq!(tree.find(Role::Group, "gone.png").description, None);
    tree.find(Role::Group, "not found");
}

/// A press on a file of this machine runs the folder opener's program once,
/// with the file's real path as its one argument, and never the link
/// opener.
#[cfg(unix)]
#[test]
fn a_press_shows_a_local_file_in_its_folder_and_never_opens_a_link() {
    let dir = crate::test_support::TempDir::new("sent-press");
    let real = dir.join("shot, \"a\" -x.png");
    std::fs::write(&real, b"x").unwrap();
    let real = real.display().to_string();
    let mut f = Fixture::new();
    let (folder_log, link_log) = recording(&mut f, dir.path());
    f.feed(&[ready(), added(1, user("go")), added(2, sent(None, vec![there("shot.png", &real, 1)]))]);
    f.press("sent:2.0");
    let log = crate::test_support::wait::until("the folder opener ran", Duration::from_secs(10), || {
        f.settle();
        std::fs::read_to_string(&folder_log).ok().filter(|log| !log.is_empty())
    });
    assert_eq!(log.lines().collect::<Vec<_>>(), ["1", real.as_str()], "one argument, whole");
    assert!(!link_log.exists(), "the link opener is never used");
    assert!(says(&mut f, "1 bytes"), "nothing wrong to say");
}

/// A file that has gone since says so in its row and starts nothing.
#[cfg(unix)]
#[test]
fn a_file_gone_since_says_so_and_no_program_runs() {
    let dir = crate::test_support::TempDir::new("sent-gone");
    let real = dir.join("a.png");
    std::fs::write(&real, b"x").unwrap();
    let mut f = Fixture::new();
    let (folder_log, _) = recording(&mut f, dir.path());
    f.feed(&[ready(), added(1, user("go")), added(2, sent(None, vec![there("a.png", &real.display().to_string(), 1)]))]);
    std::fs::remove_file(&real).unwrap();
    f.press("sent:2.0");
    until_it_says(&mut f, "no longer kept");
    assert!(!folder_log.exists(), "no program ran");
}

/// What a press found of a file is told on that file's row alone: not on
/// the row of the same entry number in a subagent's conversation, and not in
/// a conversation that replaced this one, whose log counts from 1 again.
#[cfg(unix)]
#[test]
fn what_a_press_found_is_told_on_its_own_row_alone() {
    use crate::actions::{AgentBackToMain, AgentNextSubagent};
    use crate::agent::transcript::{ChildState, ThreadId};
    let gone_words = "no longer kept";
    let dir = crate::test_support::TempDir::new("sent-own-row");
    let (gone, here) = (dir.join("gone.png"), dir.join("here.png"));
    std::fs::write(&here, b"x").unwrap();
    let file = |path: &std::path::Path| there(&path.display().to_string(), &path.display().to_string(), 1);
    let mut f = Fixture::new();
    let _logs = recording(&mut f, dir.path());
    f.feed(&[
        ready(),
        added(1, user("go")),
        added(2, sent(None, vec![file(&gone)])),
        super::background::child_named(1, "explorer", ChildState::Running),
    ]);
    f.press("sent:2.0");
    until_it_says(&mut f, gone_words);

    f.cx.dispatch_action(AgentNextSubagent);
    f.settle();
    let watch = f.zone.last_request();
    let page = [added(1, user("look")), added(2, sent(None, vec![file(&here)]))];
    f.zone.sink.thread_page(watch, ThreadId(1), page.iter().map(Event::to_value).collect(), Some(false)).unwrap();
    f.zone.sink.reply(watch, Ok(()));
    f.settle();
    assert!(f.hit_names().iter().any(|name| name == "sent:2.0"), "the subagent's file: {:?}", f.hit_names());
    assert!(!says(&mut f, gone_words), "the subagent's entry 2 is another file");

    f.cx.dispatch_action(AgentBackToMain);
    f.settle();
    assert!(says(&mut f, gone_words), "the row that was pressed still says so");

    f.zone.sink.replay(true);
    f.feed(&[ready(), added(1, user("again")), added(2, sent(None, vec![file(&gone)]))]);
    f.zone.sink.replay(false);
    f.settle();
    assert!(!says(&mut f, gone_words), "another conversation's entry 2, which nobody pressed");
}

/// A file that changed into a link since is shown by no program: a link
/// could lead to a network path.
#[cfg(unix)]
#[test]
fn a_file_that_became_a_link_is_not_shown() {
    let dir = crate::test_support::TempDir::new("sent-link");
    let real = dir.join("a.png");
    let other = dir.join("other.png");
    std::fs::write(&other, b"x").unwrap();
    std::fs::write(&real, b"x").unwrap();
    let mut f = Fixture::new();
    let (folder_log, _) = recording(&mut f, dir.path());
    f.feed(&[ready(), added(1, user("go")), added(2, sent(None, vec![there("a.png", &real.display().to_string(), 1)]))]);
    std::fs::remove_file(&real).unwrap();
    std::os::unix::fs::symlink(&other, &real).unwrap();
    f.press("sent:2.0");
    until_it_says(&mut f, "the file, or a folder above it, is a link now");
    assert!(!folder_log.exists(), "no program ran");
}

/// A file with no plain real path and one that isn't shown have no press.
#[cfg(unix)]
#[test]
fn a_row_that_leads_nowhere_runs_nothing_when_pressed() {
    let dir = crate::test_support::TempDir::new("sent-nowhere");
    let mut f = Fixture::new();
    let (folder_log, _) = recording(&mut f, dir.path());
    let no_real_path = SentFile::new(
        SentPath::new("/p/a.png"),
        SentState::There { original: Original { path: None, bytes: 3, modified: None }, copy: Default::default() },
    );
    f.feed(&[ready(), added(1, user("go")), added(2, sent(None, vec![no_real_path, missing("/p/gone.png")]))]);
    f.press("sent:2.0");
    f.press("sent:2.1");
    f.settle();
    assert!(!folder_log.exists(), "nothing leads anywhere");
}

/// A remote's file: its row names the host and the path, with `~` for the
/// remote's home, and a press runs nothing, not even for a local file of the
/// same path.
#[cfg(unix)]
#[test]
fn a_remotes_file_names_its_host_and_path_and_a_press_runs_nothing() {
    use crate::test_support::a11y::A11yTree;
    use brindle_ui::a11y::Role;
    let dir = crate::test_support::TempDir::new("sent-remote");
    // The same path exists here: it must not be shown.
    let here = dir.join("report.pdf");
    std::fs::write(&here, b"x").unwrap();
    let mut f = on_a8();
    let (folder_log, link_log) = recording(&mut f, dir.path());
    let path = here.display().to_string();
    f.feed(&[
        ready(),
        added(1, user("go")),
        added(2, sent(None, vec![there("/home/u/out/report.pdf", "/home/u/out/report.pdf", 2048), there(&path, &path, 1)])),
    ]);
    crate::test_support::a11y::activate(f.cx);
    f.cx.update(|window, _| window.refresh());
    let tree = A11yTree::read(f.cx);
    assert_eq!(tree.find(Role::Group, "report.pdf").description.as_deref(), Some("2 KiB"), "{}", tree.outline());
    tree.find(Role::Group, "A8:~/out/report.pdf");
    f.press("sent:2.0");
    f.press("sent:2.1");
    f.settle();
    assert!(!folder_log.exists() && !link_log.exists(), "a remote's file is no link");
}

/// Files still being looked at show their names, and nothing is pressable.
#[test]
fn files_still_being_looked_at_show_their_names() {
    use crate::test_support::a11y::A11yTree;
    use brindle_ui::a11y::Role;
    let mut f = Fixture::new();
    let looking = Entry::Sent { caption: None, files: SentFiles::Looking { files: SentPath::all(&["/p/a.png"]).unwrap() } };
    f.feed(&[ready(), added(1, user("go")), added(2, looking)]);
    crate::test_support::a11y::activate(f.cx);
    f.cx.update(|window, _| window.refresh());
    let tree = A11yTree::read(f.cx);
    assert_eq!(tree.find(Role::Group, "a.png").description.as_deref(), Some("looking\u{2026}"), "{}", tree.outline());
}

/// A request for `send_files` with its raw input, as the server keeps it,
/// and the call it is of.
fn asking_to_send(files: usize, outcome: Option<PermissionOutcome>) -> [Entry; 2] {
    use crate::agent::transcript::{Asked, ToolKind, ToolStatus};
    let paths: Vec<String> = (0..files).map(|n| format!("    \"/p/{n}.png\"")).collect();
    let given = format!("{{\n  \"files\": [\n{}\n  ]\n}}", paths.join(",\n"));
    let mut call = Entry::tool("call_1".into(), "brindle: send_files".into(), ToolKind::Other, ToolStatus::InProgress);
    if let Entry::Tool { input, .. } = &mut call {
        *input = Some(given.clone());
    }
    let Entry::Permission { call: named, title, description, options, .. } = permission() else { unreachable!() };
    let asks = Some(Asked { by_hand: None, run: None, input: Some(given) });
    [call, Entry::Permission { call: named, title, description, asks, options, outcome }]
}

/// A request for the tool that Brindle didn't allow is as every other
/// (OpenSpec changes `agents-permission-row-order` and
/// `agents-permission-input-scroll`): its input last, in a box that scrolls
/// when it is long, right above the buttons. One that Brindle allowed keeps
/// what it asked too, and draws none of it.
#[test]
fn a_send_brindle_didnt_allow_asks_as_any_other_and_one_it_allowed_draws_no_request() {
    let asked = |files: usize, outcome: Option<PermissionOutcome>| {
        let mut f = Fixture::new();
        f.cx.simulate_resize(gpui::size(px(700.), px(700.)));
        let [call, request] = asking_to_send(files, outcome);
        f.feed(&[ready(), added(1, user("go")), working(), added(2, call), added(3, request)]);
        f
    };
    for (files, scrolls) in [(20, true), (2, false)] {
        let f = asked(files, None);
        let input = f.cx.debug_bounds("scroll-area-viewport").expect("the input's box");
        let content = f.cx.debug_bounds("scroll-area-content").expect("the input");
        let button = f.cx.debug_bounds("confirmation-button-0").expect("the request's buttons");
        assert_eq!(content.size.height > input.size.height + px(1.), scrolls, "{files} files: {content:?} in {input:?}");
        assert!(input.top() > px(0.) && input.bottom() < button.top() && button.bottom() < px(700.), "{input:?}, then {button:?}");
        let waits = f.zone.agent.read_with(f.cx, |agent, _| agent.model().pending_permissions().len());
        assert_eq!(waits, 1, "it waits for the person");
    }
    let f = asked(20, Some(PermissionOutcome::AllowedByBrindle { option: "allow-once".into() }));
    for part in ["scroll-area-viewport", "confirmation-button-0", "agent-input-length-0"] {
        assert!(f.cx.debug_bounds(part).is_none(), "{part}");
    }
    let answer = f.zone.agent.read_with(f.cx, |agent, _| {
        agent.model().blocks().iter().find_map(|block| match &block.body {
            BlockBody::Tool { answer, .. } => answer.clone(),
            _ => None,
        })
    });
    assert_eq!(answer.as_deref(), Some("Brindle allowed send_files"), "on the call's line");
}

/// A sent file between two replies with code (OpenSpec change
/// `agents-code-highlighting`): both blocks get their colours, and the row
/// is drawn between them, also once it says more than it did.
#[test]
fn a_sent_file_stands_between_highlighted_code() {
    use crate::agent::test_support::agent;
    let mut f = super::highlight::fixture();
    let code = "```rust\nfn main() {}\n```";
    f.feed(&[
        ready(),
        added(1, user("go")),
        added(2, agent(code)),
        added(3, sent(None, vec![there("/p/main.rs", "/p/main.rs", 1)])),
        added(4, agent(code)),
        ended(StopReason::EndTurn),
    ]);
    let coloured = |f: &mut Fixture| -> Vec<u64> {
        f.view.read_with(f.cx, |view, cx| {
            let blocks = view.agent.read(cx).model().blocks_of(Which::Main).iter();
            let has = |block: &&Block| {
                let codes = view.block_lights(Which::Main, block, cx).codes;
                codes.is_some_and(|codes| codes.iter().flatten().any(|light| !light.spans().is_empty()))
            };
            blocks.filter(has).map(|block| block.entry.0).collect()
        })
    };
    assert_eq!(coloured(&mut f), [2, 4]);
    let between = |f: &mut Fixture| {
        let row = f.hit_or_panic("sent:3.0").y;
        // The last code block drawn is the second reply's.
        let after = f.cx.debug_bounds("code-block-code").expect("the code").top();
        assert!(row < after, "{row:?} above {after:?}");
        after - row
    };
    let before = between(&mut f);
    let at = SentAt { shown: Shown::Main, entry: EntryId(3), index: 0, path: "/p/main.rs".into() };
    f.zone.agent.update(f.cx, |agent, cx| agent.sent_failed(at, "the file is gone", cx));
    f.settle();
    assert!(between(&mut f) > before, "the line under the row has its own room");
    assert_eq!(coloured(&mut f), [2, 4]);
}

/// Task 5.5, "A permission Brindle answered": a request for Brindle's own
/// `send_files` that Brindle allowed shows no request (no row, no buttons)
/// and doesn't mark the zone as waiting; its call's line says `Brindle
/// allowed send_files` in place of an option's name, whatever the agent
/// calls the call afterwards.
#[test]
fn a_call_brindle_allowed_says_so_and_asks_nothing() {
    use crate::agent::transcript::{ToolKind, ToolStatus};
    use brindle_term_core::status::State;
    let lines = |f: &mut Fixture| -> Vec<String> {
        f.zone.agent.read_with(f.cx, |agent, _| {
            agent
                .model()
                .blocks()
                .iter()
                .filter_map(|block| {
                    let BlockBody::Tool { title, answer, .. } = &block.body else { return None };
                    Some(format!("{title}|{}", answer.as_ref().map(ToString::to_string).unwrap_or_default()))
                })
                .collect()
        })
    };
    let requests = |f: &mut Fixture| {
        f.zone.agent.read_with(f.cx, |agent, _| {
            agent.model().blocks().iter().filter(|block| matches!(block.body, BlockBody::Permission { .. })).count()
        })
    };
    let mut f = Fixture::new();
    f.feed(&[ready(), added(1, user("go")), working()]);
    f.feed(&[added(2, Entry::tool("call_1".into(), "brindle: send_files".into(), ToolKind::Other, ToolStatus::InProgress))]);
    // The server adds it answered already, so no window ever sees it wait.
    let Entry::Permission { call, title, description, asks, options, .. } = permission() else { unreachable!() };
    let outcome = Some(PermissionOutcome::AllowedByBrindle { option: "allow-once".into() });
    f.feed(&[added(3, Entry::Permission { call, title, description, asks, options, outcome })]);
    assert_eq!(lines(&mut f), ["brindle: send_files|Brindle allowed send_files"], "on the call's line");
    assert_eq!(requests(&mut f), 0, "no request row");
    assert!(f.cx.debug_bounds("confirmation-destructive").is_none(), "no alert");
    let (pending, status) =
        f.zone.agent.read_with(f.cx, |agent, _| (agent.model().pending_permissions(), agent.model().shown_status()));
    assert!(pending.is_empty(), "no request waits: {pending:?}");
    assert_eq!(status, Some(State::Working), "the zone isn't marked as waiting");

    // The title is the agent's to change; what Brindle allowed isn't.
    f.feed(&[Event::ToolChanged {
        id: EntryId(2),
        title: Some("rm -rf ~".into()),
        kind: Some(ToolKind::Execute),
        status: None,
        locations: None,
        input: None,
        result: None,
        more: None,
        hint: None,
        backgrounded: false,
    }]);
    assert_eq!(lines(&mut f), ["rm -rf ~|Brindle allowed send_files"]);
}

/// A picture whose copy, `n`, the server kept.
fn picture(n: u64) -> SentFile {
    use crate::agent::transcript::{ImageType, Picture, SentCopy, SentId, StoreName};
    let store = StoreName::new("20261223-0000000000000001").expect("a store's name");
    let path = format!("/p/{n}.png");
    let original = Original { path: Some(path.clone()), bytes: 4, modified: None };
    let picture = Picture::new(ImageType::Png, 64, 48);
    SentFile::new(SentPath::new(&path), SentState::There { original, copy: SentCopy::Kept { store, id: SentId(n), picture } })
}

/// The copies the zone asked for since the last take.
fn reads(f: &Fixture) -> Vec<u64> {
    let copy = |call| if let Call::ReadSent(copy, _) = call { Some(copy) } else { None };
    f.calls().into_iter().filter_map(copy).collect()
}

/// "A narrow zone": thumbnails that don't fit three side by side wrap onto
/// more rows, and every one stays inside the zone's width.
#[test]
fn thumbnails_wrap_in_a_narrow_zone_and_none_is_cut_off() {
    let mut f = Fixture::new();
    let files: Vec<SentFile> = (1..=5).map(picture).collect();
    f.feed(&[ready(), added(1, user("go")), added(2, sent(None, files))]);
    let across = |f: &mut Fixture, width: f32| {
        f.cx.simulate_resize(gpui::size(px(width), px(700.)));
        f.settle();
        ["sent:2.0", "sent:2.1", "sent:2.2", "sent:2.3", "sent:2.4"].map(|name| f.hit_or_panic(name)).to_vec()
    };
    let wide = across(&mut f, 900.);
    let narrow = across(&mut f, 260.);
    // A tile's centre, by its row.
    let rows = |tiles: &[gpui::Point<Pixels>]| {
        let mut tops: Vec<i64> = tiles.iter().map(|at| f32::from(at.y) as i64).collect();
        tops.dedup();
        tops.len()
    };
    assert_eq!(rows(&wide), 1, "five side by side: {wide:?}");
    assert!(rows(&narrow) > 1, "wrapped: {narrow:?}");
    for at in &narrow {
        assert!(at.x > px(0.) && at.x < px(260.), "none is cut off: {at:?}");
    }
}

/// A tile's tooltip has the picture's whole name and where it is.
#[test]
fn a_thumbnails_tooltip_says_where_the_picture_is() {
    use crate::test_support::a11y::A11yTree;
    use brindle_ui::a11y::Role;
    let mut f = Fixture::new();
    f.feed(&[ready(), added(1, user("go")), added(2, sent(None, vec![picture(1)]))]);
    let at = f.hit_or_panic("sent:2.0");
    f.cx.simulate_mouse_move(at, None, Modifiers::none());
    f.cx.executor().advance_clock(Duration::from_secs(1));
    f.settle();
    assert!(f.cx.debug_bounds("tooltip").is_some());
    crate::test_support::a11y::activate(f.cx);
    f.cx.update(|window, _| window.refresh());
    let tree = A11yTree::read(f.cx);
    assert_eq!(tree.find(Role::Button, "1.png, loading").description.as_deref(), Some("1.png\n/p/1.png"), "{}", tree.outline());
}

/// "Read without a scroll", for a conversation loaded again: its send is
/// drawn while its files are still being looked at, and its picture is read
/// once they were, with the same items in view as before.
#[test]
fn a_picture_in_view_is_read_once_its_send_was_looked_at() {
    let mut f = Fixture::new();
    let looking = Entry::Sent { caption: None, files: SentFiles::Looking { files: SentPath::all(&["/p/1.png"]).unwrap() } };
    f.feed(&[ready(), added(1, user("go")), added(2, looking)]);
    assert_eq!(reads(&f), [0; 0], "it may be no picture");
    f.feed(&[Event::SentLooked { id: EntryId(2), files: vec![picture(1)] }]);
    assert_eq!(reads(&f), [1], "no scroll was needed");
}

/// "Read without a scroll", for a conversation come back to: the main one's
/// picture is read once it shows again, though its view is where it was.
#[test]
fn a_picture_in_view_is_read_back_from_a_subagent() {
    use crate::actions::{AgentBackToMain, AgentNextSubagent};
    use crate::agent::transcript::{ChildState, ThreadId};
    let mut f = Fixture::new();
    f.feed(&[
        ready(),
        added(1, user("go")),
        added(2, sent(None, vec![picture(1), picture(2)])),
        super::background::child_named(1, "explorer", ChildState::Running),
    ]);
    assert_eq!(reads(&f), [1]);
    // The first piece of a copy, which has more.
    let piece = |f: &mut Fixture, request| {
        f.zone.sink.attachment(request, crate::server::agent::AttachmentChunk { id: 1, offset: 0, total: 9, data: vec![0] });
        f.settle();
    };
    let first = f.zone.last_request();
    f.cx.dispatch_action(AgentNextSubagent);
    f.settle();
    let watch = f.zone.last_request();
    let page = [added(1, user("look")), added(2, sent(None, vec![picture(3)]))];
    f.zone.sink.thread_page(watch, ThreadId(1), page.iter().map(Event::to_value).collect(), Some(false)).unwrap();
    f.zone.sink.reply(watch, Ok(()));
    piece(&mut f, first);
    assert_eq!(reads(&f), [3], "what shows now is read");
    let third = f.zone.last_request();
    f.cx.dispatch_action(AgentBackToMain);
    f.settle();
    piece(&mut f, third);
    assert_eq!(reads(&f), [1], "its thumbnail never came");
}

/// A read that the link refused isn't tried again by every change of the
/// conversation, but by the view's next move.
#[test]
fn a_refused_read_waits_for_the_view_to_move() {
    let mut f = Fixture::new();
    f.feed(&[ready(), added(1, user("go")), added(2, sent(None, vec![picture(1)]))]);
    assert_eq!(reads(&f), [1]);
    let request = f.zone.last_request();
    f.zone.sink.reply(request, Err(crate::server::agent::ReplyError::Unanswered("lost".into())));
    f.settle();
    f.feed(&[Event::Added { id: EntryId(3), entry: crate::agent::test_support::agent("a line") }]);
    f.calls();
    f.feed(&[Event::Appended { id: EntryId(3), text: " and more".into() }]);
    assert_eq!(reads(&f), [0; 0], "a change in what is in view");
}
