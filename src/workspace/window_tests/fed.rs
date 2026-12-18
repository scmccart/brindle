//! A tab's terminal fed program output through the sink a session's
//! connection feeds ([`Window::with_fed_tab`], OpenSpec change
//! `e2e-move-down`, task 5.2), so the scanner's finds and the parser's
//! marks are the production ones. The e2e cases these replace ran a real
//! bash; these tests write the bytes it printed, as they would arrive.

use super::*;

/// One command at a prompt marked with OSC `osc` (133, or VS Code's 633),
/// as Brindle's bash script marks it: `A`, the prompt `$ `, `B`, the
/// command line, `C`, its output, then `D` with its status.
fn command(osc: u32, line: &str, output: &str, status: i32) -> String {
    format!("\x1b]{osc};A\x07$ \x1b]{osc};B\x07{line}\r\n\x1b]{osc};C\x07{output}\x1b]{osc};D;{status}\x07")
}

/// A marked prompt waiting for the next command.
fn prompt(osc: u32) -> String {
    format!("\x1b]{osc};A\x07$ \x1b]{osc};B\x07")
}

/// What `seq FROM TO` prints.
fn seq(from: u32, to: u32) -> String {
    (from..=to).map(|n| format!("{n}\r\n")).collect()
}

/// The active terminal's visible lines, as the dump's screen has them.
fn screen(w: &mut Window) -> Vec<String> {
    w.terminal().read_with(w.cx, |t, _| t.screen_text()).lines().map(str::to_string).collect()
}

/// How far the active terminal's view is scrolled up from the bottom.
fn display_offset(w: &mut Window) -> usize {
    w.terminal().read_with(w.cx, |t, _| t.term().lock().grid().display_offset())
}

// ---- prompt jumps and the last output (e2e `shell-*`) ----

/// `shell-prompt-jump` and `shell-633-marks`: two marked 60-line commands,
/// then Jump to Previous Prompt twice: the first prompt is the view's top
/// line, `1` under it, whether the shell marks its prompts with OSC 133 or
/// with VS Code's OSC 633 alone.
#[test]
fn two_jumps_up_put_the_first_prompt_on_top() {
    for osc in [133, 633] {
        let (mut w, mut sink) = Window::with_fed_tab(SHELL);
        let output = [command(osc, "seq 1 60", &seq(1, 60), 0), command(osc, "seq 61 120", &seq(61, 120), 0), prompt(osc)];
        w.output(&mut sink, output.concat().as_bytes());
        w.action("jump_to_previous_prompt");
        w.action("jump_to_previous_prompt");
        let screen = screen(&mut w);
        assert_eq!(&screen[..2], ["$ seq 1 60", "1"], "OSC {osc}: after two jumps the view starts {:?}", &screen[..3]);
    }
}

/// `shell-no-marks-scroll-line`: with no prompt marks, Jump to Previous
/// Prompt scrolls the view one line: after `seq 1 60` (62 lines with its
/// prompts) the top line is the 62nd from the bottom less the rows, which
/// shows the number before it.
#[test]
fn without_prompt_marks_a_jump_scrolls_one_line() {
    let (mut w, mut sink) = Window::with_fed_tab(SHELL);
    w.output(&mut sink, format!("$ seq 1 60\r\n{}$ ", seq(1, 60)).as_bytes());
    let rows = w.terminal().read_with(w.cx, |t, _| t.size().rows) as i32;
    assert!(rows < 60, "the output doesn't fill the {rows} rows");
    w.action("jump_to_previous_prompt");
    assert_eq!(display_offset(&mut w), 1, "the view's scroll");
    assert_eq!(screen(&mut w).first().map(String::as_str), Some((61 - rows).to_string().as_str()), "the top line");
}

/// `shell-select-output`: after `printf 'one\ntwo\n'` at a marked prompt,
/// Select Last Command Output selects exactly what it printed.
#[test]
fn select_last_output_selects_what_the_command_printed() {
    let (mut w, mut sink) = Window::with_fed_tab(SHELL);
    w.output(&mut sink, format!("{}{}", command(133, "printf 'one\\ntwo\\n'", "one\r\ntwo\r\n", 0), prompt(133)).as_bytes());
    w.action("select_last_output");
    assert_eq!(w.line("selection"), Some(format!("{:?}", "one\ntwo")), "the dump: {}", w.dump());
}

/// `shell-clear-up-down`: `seq 1 5`, a clear in place (`CSI H CSI J CSI 3
/// J`) at a marked prompt, `seq 1 60` and `false`; then previous and next
/// prompt: the view is back at the bottom, showing the `false` prompt and
/// the current one, not stopped at the erased prompt's leftover mark.
#[test]
fn up_then_down_after_a_clear_in_place_ends_at_the_bottom() {
    let (mut w, mut sink) = Window::with_fed_tab(SHELL);
    let output = [
        command(133, "seq 1 5", &seq(1, 5), 0),
        command(133, "printf '\\033[H\\033[J\\033[3J'", "\x1b[H\x1b[J\x1b[3J", 0),
        command(133, "seq 1 60", &seq(1, 60), 0),
        command(133, "false", "", 1),
        prompt(133),
    ];
    w.output(&mut sink, output.concat().as_bytes());
    w.action("jump_to_previous_prompt");
    assert_ne!(display_offset(&mut w), 0, "the jump up didn't scroll");
    w.action("jump_to_next_prompt");
    let screen = screen(&mut w);
    let tail: Vec<&str> = screen.iter().rev().take(2).rev().map(String::as_str).collect();
    assert_eq!(tail, ["$ false", "$"], "after up then down the view should be at the bottom; it starts {:?}", screen.first());
    assert_eq!(display_offset(&mut w), 0, "the view's scroll");
}

/// The command palette's labels for the filter `last command`, the palette
/// then closed.
fn last_command_labels(w: &mut Window) -> Vec<String> {
    w.action("open_command_palette");
    w.send("last command");
    let (header, rows) = w.block("palette").expect("the palette is open");
    assert!(header.starts_with("list query=\"last command\" "), "palette {header:?}");
    w.keys("escape");
    rows.iter().map(|row| label(row).to_string()).collect()
}

/// The commands on the last command's line and output.
const LAST_COMMAND: [&str; 3] = ["Copy Last Command Line", "Select Last Command Output", "Copy Last Command Output"];

/// `shell-633-palette` and the listing half of
/// `palette-output-hidden-without-integration`: a tab whose program has
/// sent no prompt mark lists none of the last command's commands in the
/// palette, and once the terminal gets a prompt's `A` mark all three are
/// listed.
#[test]
fn the_last_command_actions_are_listed_once_a_prompt_mark_arrives() {
    let (mut w, mut sink) = Window::with_fed_tab(SHELL);
    w.output(&mut sink, b"$ echo plain\r\nplain\r\n$ ");
    let labels = last_command_labels(&mut w);
    assert!(!LAST_COMMAND.iter().any(|title| labels.iter().any(|l| l == title)), "listed with no prompt mark: {labels:?}");
    w.output(&mut sink, b"\x1b]133;A\x07$ ");
    let labels = last_command_labels(&mut w);
    assert!(LAST_COMMAND.iter().all(|title| labels.iter().any(|l| l == title)), "not all listed after a prompt mark: {labels:?}");
}

/// The inert half of `palette-output-hidden-without-integration`: with no
/// prompt mark, Copy Last Command Output leaves the clipboard as a program
/// set it (OSC 52, `unchanged-42`).
#[test]
fn copy_last_output_without_a_prompt_mark_leaves_the_clipboard() {
    let (mut w, mut sink) = Window::with_fed_tab(SHELL);
    let clipboard = |w: &mut Window| w.cx.read_from_clipboard().and_then(|item| item.text());
    w.output(&mut sink, b"\x1b]52;c;dW5jaGFuZ2VkLTQy\x07$ echo done\r\ndone\r\n$ ");
    assert_eq!(clipboard(&mut w).as_deref(), Some("unchanged-42"), "the program's OSC 52");
    w.action("copy_last_output");
    assert_eq!(clipboard(&mut w).as_deref(), Some("unchanged-42"), "after copy_last_output");
}

// ---- program status (e2e `status-*`) ----

/// The dump's `--- status` records, after the name.
fn records(w: &mut Window) -> Vec<String> {
    w.dump().lines().filter_map(|line| line.strip_prefix("--- status ")).map(str::to_string).collect()
}

/// The one line the notification log got: `osc7501<TAB>TITLE — <the tab's
/// title><TAB>BODY`.
fn expect_one_status_notice(w: &mut Window, title: &str, body: &str) {
    let got = w.notices.take();
    let (prefix, suffix) = (format!("osc7501\t{title} — "), format!("\t{body}"));
    assert!(
        got.len() == 1 && got[0].starts_with(&prefix) && got[0].ends_with(&suffix),
        "one notification {prefix:?}…{suffix:?} expected, got {got:?}"
    );
}

/// Notifications for every tab, so the window's focus doesn't matter.
const ALWAYS: &str = "[notifications]\nwhen = \"always\"\n";

/// `status-local`'s moved share: `OSC 7501 ; ?` is answered with the
/// feature's reply; a program's `working` child record and `blocked` root
/// record are the tab's records, the `blocked` one notifying once; and in
/// a second window a `done` record outlives the prompt that follows it
/// (which ends the `working` one) and notifies once.
#[test]
fn a_status_query_is_answered_and_records_notify_once() {
    let (mut w, mut sink) = Window::with_fed_tab(&format!("{SHELL}\n{ALWAYS}"));
    w.output(&mut sink, b"\x1b]7501;?\x1b\\");
    assert_eq!(w.written(), crate::terminal::status::QUERY_REPLY, "the query's reply");
    let working = "\x1b]7501;state=working:id=a:progress=40:app=cargo\x1b\\";
    let blocked = "\x1b]7501;state=blocked:kind=permission:app=claude-code:msg=UnVuIGNhcmdvIHRlc3Q/\x1b\\";
    w.output(&mut sink, format!("{working}{blocked}").as_bytes());
    assert_eq!(records(&mut w), [
        "state=blocked kind=permission app=\"claude-code\" msg=\"Run cargo test?\"",
        "state=working id=\"a\" progress=40 app=\"cargo\"",
    ]);
    expect_one_status_notice(&mut w, "claude-code", "Run cargo test?");

    let (mut w, mut sink) = Window::with_fed_tab(&format!("{SHELL}\n{ALWAYS}"));
    let done = "\x1b]7501;state=done:app=brew:msg=VXBncmFkZWQgMTIgcGFja2FnZXM=\x1b\\";
    w.output(&mut sink, format!("{working}{done}\r\n{}", prompt(133)).as_bytes());
    assert_eq!(records(&mut w), ["state=done app=\"brew\" msg=\"Upgraded 12 packages\""], "after the prompt");
    expect_one_status_notice(&mut w, "brew", "Upgraded 12 packages");
}

/// `status-background-tab`: with the default `when = "unfocused"`, a
/// `blocked` record without a message from a tab behind a newer active one
/// notifies once, saying what kind of wait it is, and the active tab shows
/// no records. The window is active, so the same record from the active
/// tab notifies nothing: the tab's being behind is what notifies.
#[test]
fn a_blocked_record_from_a_background_tab_notifies_once() {
    let (mut w, mut behind) = Window::with_fed_tab(SHELL);
    let mut front = w.add_fed_tab();
    assert_eq!(w.tabs(), (3, Some(2)), "the newer tab active");
    w.activate();
    w.output(&mut front, b"\x1b]7501;state=blocked:kind=auth:app=wget\x1b\\");
    assert_eq!(w.notices.take(), Vec::<String>::new(), "the active tab's record notified");
    // A full reset drops the front tab's record.
    w.output(&mut front, b"\x1bc");
    w.output(&mut behind, b"\x1b]7501;state=blocked:kind=auth:app=brew\x1b\\");
    assert_eq!(records(&mut w), Vec::<String>::new(), "the active tab's records");
    expect_one_status_notice(&mut w, "brew", "Waiting for a login");
}

/// A container profile, the default, with notifications for every tab:
/// its tab's `Host` is the container's.
const CONTAINER: &str = "[[profiles]]\nname = \"Container\"\ncommand = \"/bin/bash\"\nremote = \"box\"\n\n\
    [remotes.box]\ntype = \"container\"\nengine = \"docker\"\ncontainer = \"box\"\nuser = \"remote\"\n\n\
    [notifications]\nwhen = \"always\"\n";

/// `remote-container-exec`'s moved share: the exercise's OSC 7501
/// `working` record and its OSC 9 and 777 notifications, from a container
/// profile's tab, are the tab's record and notify-log lines as a local
/// tab's are, since nothing in the status or notification handling looks
/// at the host. (The helper's deploy, the PTY through `docker exec`, the
/// split's directory, and the container's core log stay with the case.)
#[test]
fn a_container_tabs_status_record_and_notifications_are_a_local_tabs() {
    let (mut w, mut sink) = Window::with_fed_tab(CONTAINER);
    w.activate();
    // The host the fed tab was inserted on (`Window::add_fed_tab`).
    let remote = w.cx.update(|_, cx| {
        let config = Workspace::settings(cx);
        Host::of(config, &config.profiles[config.default_profile_index()]).is_ok_and(|host| !host.is_local())
    });
    assert!(remote, "the tab's host is this machine");
    let exercise = concat!(
        "REMOTE_CONTAINER_IO:container-exec\r\n",
        "\x1b]7501;state=working:id=remote:progress=73:app=remote-build\x1b\\",
        "\x1b]9;remote osc9\x1b\\",
        "\x1b]777;notify;Remote build;done\x1b\\",
        "REMOTE_CONTAINER_STATUS_READY\r\n",
    );
    w.output(&mut sink, exercise.as_bytes());
    assert_eq!(records(&mut w), ["state=working id=\"remote\" progress=73 app=\"remote-build\""]);
    let got = w.notices.take();
    assert!(
        got.len() == 2 && got[0].starts_with("osc9\t") && got[0].ends_with("\tremote osc9") && got[1].starts_with("osc777\tRemote build"),
        "the notify log: {got:?}"
    );
}

// ---- progress (e2e `progress-report`) ----

/// `progress-report`: `ESC ] 9 ; 4 ; 1 ; 3` and `0 ST` in two writes give
/// the tab a normal bar at 30%, print nothing, and notify nothing, with
/// notifications on for every tab.
#[test]
fn a_progress_report_in_two_writes_sets_the_tabs_bar_and_notifies_nothing() {
    let (mut w, mut sink) = Window::with_fed_tab(&format!("{SHELL}\n{ALWAYS}"));
    w.output(&mut sink, b"\x1b]9;4;1;3");
    assert_eq!(w.line("progress tab=2"), None, "a bar before the report's end");
    w.output(&mut sink, b"0\x1b\\");
    assert_eq!(w.line("progress tab=2").as_deref(), Some("state=normal percent=30"), "the dump: {}", w.dump());
    assert_eq!(screen(&mut w).concat(), "", "the report printed");
    assert_eq!(w.notices.take(), Vec::<String>::new(), "a progress report notified");
}

// ---- notifications (e2e `notify-*`) ----

/// An OSC 2 title for a fed tab, which its notifications name.
const HOST: &[u8] = b"\x1b]2;host\x07";

/// `ESC ] 99 ; <body> ST` for each body, in order.
fn osc99(bodies: &[&str]) -> Vec<u8> {
    bodies.iter().map(|body| format!("\x1b]99;{body}\x1b\\")).collect::<String>().into_bytes()
}

/// A window active on a desktop, its fed tab titled `host`, with
/// notifications for every tab and `extra` added to `[notifications]`.
fn notifying(extra: &str) -> (Window, Sink) {
    let (mut w, mut sink) = Window::with_fed_tab(&format!("{SHELL}\n{ALWAYS}{extra}"));
    w.activate();
    w.output(&mut sink, HOST);
    assert_eq!(w.line("tab 2").as_deref(), Some("\"host\" (active)"), "the tab's title");
    (w, sink)
}

/// `notify-osc-local`: with `when = "always"`, OSC 777 and OSC 9 from the
/// active tab of an active window notify, each naming the tab's title, and
/// ConEmu's `9;4` progress and `9;9` directory notify nothing.
#[test]
fn osc_777_and_9_notify_with_the_tabs_title_and_conemus_reports_dont() {
    let (mut w, mut sink) = notifying("");
    w.output(&mut sink, b"\x1b]777;notify;Build;done; 0 errors\x07\x1b]9;4;1;50\x07\x1b]9;9;/tmp\x07\x1b]9;Ping\x07");
    assert_eq!(w.notices.take(), ["osc777\tBuild \u{2014} host\tdone; 0 errors", "osc9\thost\tPing"]);
}

/// `notify-background-tab`: with the default `when = "unfocused"`, twenty
/// bells and an OSC 777 from a tab behind a newer active one notify one
/// bell and one OSC 777, both naming the tab. The window is active, so the
/// same from the active tab notifies nothing: the tab's being behind is
/// what notifies.
#[test]
fn a_bell_storm_and_an_osc_777_from_a_background_tab_notify_once_each() {
    let (mut w, mut behind) = Window::with_fed_tab(SHELL);
    w.output(&mut behind, b"\x1b]2;behind\x07");
    let mut front = w.add_fed_tab();
    assert_eq!(w.tabs(), (3, Some(2)), "the newer tab active");
    w.activate();
    let storm = format!("{}\x1b]777;notify;Build;done\x07", "\x07".repeat(20));
    w.output(&mut front, storm.as_bytes());
    assert_eq!(w.notices.take(), Vec::<String>::new(), "the active tab's notified");
    w.output(&mut behind, storm.as_bytes());
    let mut got = w.notices.take();
    got.sort();
    assert_eq!(got, ["bell\tbehind\tBell", "osc777\tBuild \u{2014} behind\tdone"]);
}

/// `notify-osc99-chunks`: a notification in three chunks (its title, then
/// its body in two), one in base64 cut mid-quad, and one with
/// `o=invisible` from the active tab, which isn't shown.
#[test]
fn osc_99_chunks_are_joined_and_an_invisible_one_from_the_active_tab_isnt_shown() {
    let (mut w, mut sink) = notifying("");
    let chunks = [
        "i=b:d=0;Build",
        "i=b:d=0:p=body;3 failed",
        "i=b:p=body;, 9 passed",
        "i=s:d=0:e=1;SGV",
        "i=s:e=1;sbG8=",
        "o=invisible;hidden",
    ];
    w.output(&mut sink, &osc99(&chunks));
    assert_eq!(w.notices.take(), ["osc99\tBuild \u{2014} host\t3 failed, 9 passed\ti=b", "osc99\tHello \u{2014} host\t\ti=s"]);
}

/// `notify-osc99-update`: an update with the same id replaces the open
/// notification, an unnamed one never does, the program's `p=close` closes
/// it, and an unknown id's close does nothing.
#[test]
fn an_osc_99_update_replaces_by_id_and_a_close_closes_a_known_id() {
    let (mut w, mut sink) = notifying("");
    w.output(&mut sink, &osc99(&["i=job;Running", "i=job;Failed", ";Unnamed", "i=job:p=close;", "i=gone:p=close;"]));
    assert_eq!(w.notices.take(), [
        "osc99\tRunning \u{2014} host\t\ti=job",
        "osc99\tFailed \u{2014} host\t\ti=job\treplaces",
        "osc99\tUnnamed \u{2014} host\t",
        "close\tosc99\ti=job",
    ]);
}

/// `notify-osc99-query`: the capability query is answered on the tab's
/// terminal, byte for byte (on Linux with urgency, expiry and buttons, as
/// the D-Bus sink answers before the server has been asked; on Windows
/// without urgency and expiry), and notifies nothing.
#[test]
fn an_osc_99_query_is_answered_with_the_platforms_caps_and_notifies_nothing() {
    let (mut w, mut sink) = notifying("");
    w.output(&mut sink, &osc99(&["i=q:p=?;"]));
    let caps = if cfg!(windows) {
        "a=focus,report:o=always,unfocused,invisible:p=title,body,?,close,alive,buttons:c=1:s=system,silent"
    } else {
        "a=focus,report:o=always,unfocused,invisible:u=0,1,2:p=title,body,?,close,alive,buttons:c=1:w=1:s=system,silent"
    };
    assert_eq!(String::from_utf8_lossy(&w.written()), format!("\x1b]99;i=q:p=?;{caps}\x1b\\"), "the reply");
    assert_eq!(w.notices.take(), Vec::<String>::new(), "a query notified");
}

/// `notify-osc99-alive`: `p=alive` lists the terminal's open notifications,
/// oldest first; the program's close of one raised with `c=1` writes its
/// close report and takes it off the list.
#[test]
fn osc_99_alive_lists_the_open_ones_and_a_close_reports_and_drops_one() {
    let (mut w, mut sink) = notifying("");
    w.output(&mut sink, &osc99(&["i=a:c=1;First", "i=b;Second"]));
    let mut replies = Vec::new();
    for request in ["i=x:p=alive;", "i=a:p=close;", "i=x:p=alive;"] {
        let before = w.written().len();
        w.output(&mut sink, &osc99(&[request]));
        replies.push(String::from_utf8_lossy(&w.written()[before..]).into_owned());
    }
    assert_eq!(replies, ["\x1b]99;i=x:p=alive;a,b\x1b\\", "\x1b]99;i=a:p=close;\x1b\\", "\x1b]99;i=x:p=alive;b\x1b\\"]);
    assert_eq!(w.notices.take(), [
        "osc99\tFirst \u{2014} host\t\ti=a",
        "osc99\tSecond \u{2014} host\t\ti=b",
        "close\tosc99\ti=a",
    ]);
}

/// `notify-osc99-off`: with `osc99 = false` a notification shows nothing
/// and a query gets no reply: the first thing the program reads is the
/// answer to the device attributes request after it (kitty's way to tell
/// a terminal without OSC 99).
#[test]
fn with_osc_99_off_nothing_notifies_and_the_da1_answer_comes_first() {
    let (mut w, mut sink) = notifying("osc99 = false\n");
    let mut output = osc99(&[";hidden", "i=q:p=?;"]);
    output.extend_from_slice(b"\x1b[c");
    w.output(&mut sink, &output);
    let written = String::from_utf8_lossy(&w.written()).into_owned();
    assert!(written.starts_with("\x1b[?") && !written.contains("\x1b]99"), "the first reply should be DA1's: {written:?}");
    assert_eq!(w.notices.take(), Vec::<String>::new(), "with osc99 off");
}

/// `notify-osc99-buttons`: buttons, split on U+2028, are sent with the
/// notification: at most four, the fifth dropped, an empty label skipped;
/// an update without `p=buttons` has none.
#[test]
fn osc_99_buttons_are_at_most_four_and_an_update_without_them_has_none() {
    let (mut w, mut sink) = notifying("");
    let buttons = format!("i=p:a=report:d=0:p=buttons;{}", ["Allow", "Deny", "", "Three", "Four", "Five"].join("\u{2028}"));
    w.output(&mut sink, &osc99(&[&buttons, "i=p;Run cargo test?", "i=p;Ran"]));
    assert_eq!(w.notices.take(), [
        "osc99\tRun cargo test? \u{2014} host\t\ti=p\tbuttons=Allow|Deny|Three|Four",
        "osc99\tRan \u{2014} host\t\ti=p\treplaces",
    ]);
}

/// `notify-osc99-silent`: `s=silent` (base64 `c2lsZW50`) is sent silent, a
/// named sound isn't, and on Linux `u=2` is sent critical (a toast has no
/// urgency).
#[test]
fn osc_99_silent_is_flagged_and_a_named_sound_isnt() {
    let (mut w, mut sink) = notifying("");
    w.output(&mut sink, &osc99(&["s=c2lsZW50:u=2;Synced", "s=d2FybmluZw==;Warned"]));
    let silent = if cfg!(windows) { "\tsilent" } else { "\tsilent\turgency=critical" };
    assert_eq!(w.notices.take(), [format!("osc99\tSynced \u{2014} host\t{silent}"), "osc99\tWarned \u{2014} host\t".to_string()]);
}

// ---- Rename Tab (e2e `commands-rename-tab`) ----

/// `commands-rename-tab`: Rename Tab with `  server  ` titles the tab
/// `server`, which a later OSC 2 title doesn't override; renaming it to
/// whitespace clears the manual title, and the program's title shows.
#[test]
fn a_renamed_tab_keeps_its_title_until_cleared() {
    let (mut w, mut sink) = Window::with_fed_tab(SHELL);
    let rename = |w: &mut Window, text: &str| {
        w.action("rename_tab");
        w.send(text);
        w.action("picker_confirm");
    };
    rename(&mut w, "  server  ");
    w.output(&mut sink, b"\x1b]2;osc-title\x07");
    assert_eq!(w.line("tab 2").as_deref(), Some("\"server\" (active)"), "renamed, then an OSC title");
    rename(&mut w, "   ");
    assert_eq!(w.line("tab 2").as_deref(), Some("\"osc-title\" (active)"), "cleared");
}

/// What the active terminal has written to its program, as text.
fn replies(w: &mut Window) -> String {
    String::from_utf8_lossy(&w.written()).into_owned()
}

// ---- colour queries (e2e `colors-*`) ----

/// The e2e cases' config: the `Shell` profile and the global theme
/// `theme`, one of two themes with their own colours: `e2e`, and `e2e-alt`,
/// which differs in its foreground, background, and blue.
fn themed(theme: &str) -> String {
    let ansi = r##"["#000000", "#e04040", "#40c040", "#e0e040", "#4080ff", "#d040d0", "#40d0d0", "#d0d0d0",
        "#606060", "#ff6060", "#60ff60", "#ffff60", "#60a0ff", "#ff60ff", "#60ffff", "#ffffff"]"##;
    let alt_ansi = ansi.replace("#4080ff", "#3060c0");
    format!(
        "theme = \"{theme}\"\n{SHELL}\n[themes.e2e]\nforeground = \"#c0c0c0\"\nbackground = \"#101418\"\nansi = {ansi}\n\n\
         [themes.e2e-alt]\nforeground = \"#a0a0a0\"\nbackground = \"#282020\"\nansi = {alt_ansi}\n"
    )
}

/// The background (OSC 11), foreground (OSC 10), and blue (OSC 4, index 4)
/// queries, in that order.
const COLOUR_QUERIES: &[u8] = b"\x1b]11;?\x07\x1b]10;?\x07\x1b]4;4;?\x07";

/// `colors-local`: OSC 11 and OSC 10 queries from a tab's program are
/// answered, once each, with its theme's background and foreground.
#[test]
fn default_colour_queries_are_answered_from_the_tabs_theme() {
    let (mut w, mut sink) = Window::with_fed_tab(&themed("e2e"));
    w.output(&mut sink, b"\x1b]11;?\x07\x1b]10;?\x07");
    assert_eq!(replies(&mut w), "\x1b]11;rgb:1010/1414/1818\x07\x1b]10;rgb:c0c0/c0c0/c0c0\x07");
}

/// `windows-passthrough`'s Brindle half, on every platform: what its pwsh
/// script prints through ConPTY (an OSC 9 note between two lines, the
/// click and SGR mouse modes, and a background query) is a notice, the two
/// modes, and the e2e theme's background written back. That ConPTY passes
/// those sequences out and the reply in to `[Console]::ReadKey` is
/// `remote-agent/tests/holder.rs`'s
/// `conpty_passes_a_note_mouse_modes_and_a_colour_query_and_its_reply`
/// (Windows).
#[test]
fn a_note_mouse_modes_and_a_background_query_are_a_notice_modes_and_a_reply() {
    let (mut w, mut sink) = Window::with_fed_tab(&format!("{}\n{ALWAYS}", themed("e2e")));
    w.activate();
    w.output(&mut sink, b"building\r\n\x1b]9;e2e-note\x07done\r\n\x1b[?1000h\x1b[?1006h\x1b]11;?\x07");
    let screen = screen(&mut w);
    assert!(screen.iter().any(|l| l == "building") && screen.iter().any(|l| l == "done"), "{screen:?}");
    let notes = w.notices.take();
    assert!(notes.len() == 1 && notes[0].starts_with("osc9\t") && notes[0].ends_with("\te2e-note"), "{notes:?}");
    let mode = w.line("screen").unwrap_or_default();
    assert!(mode.contains("MOUSE_REPORT_CLICK") && mode.contains("SGR_MOUSE"), "{mode}");
    assert_eq!(replies(&mut w), "\x1b]11;rgb:1010/1414/1818\x07");
}

/// `colors-palette`: OSC 4 queries for 4, 196, and 1 get one reply each:
/// the theme's blue, the xterm cube's `ff0000`, and the theme's red. (That
/// the core answers no colour query, so the program reads only this reply,
/// is `remote-agent/tests/core.rs`'s
/// `a_colour_query_gets_only_the_clients_reply`: OSC 4 and OSC 11 are the
/// same event to the core's emulator, which drops it.)
#[test]
fn palette_queries_are_answered_from_the_theme_and_the_cube() {
    let (mut w, mut sink) = Window::with_fed_tab(&themed("e2e"));
    w.output(&mut sink, b"\x1b]4;4;?\x07\x1b]4;196;?\x07\x1b]4;1;?\x07");
    assert_eq!(replies(&mut w), "\x1b]4;4;rgb:4040/8080/ffff\x07\x1b]4;196;rgb:ffff/0000/0000\x07\x1b]4;1;rgb:e0e0/4040/4040\x07");
}

/// `colors-reload` and `colors-palette-reload`: once a reloaded config
/// makes `e2e-alt` the theme, the open tab's queries are answered with its
/// background, foreground, and blue. The reload is the `Workspace`'s share
/// of one (`main.rs`'s `apply_config` sets the settings, then calls
/// [`Workspace::apply_config`]); `reload-theme-attached` holds the file
/// rewrite reaching it, and the drawn effect.
#[test]
fn colour_queries_after_a_reload_are_answered_from_the_new_theme() {
    let (mut w, mut sink) = Window::with_fed_tab(&themed("e2e"));
    w.output(&mut sink, COLOUR_QUERIES);
    let before = replies(&mut w);
    assert_eq!(before, "\x1b]11;rgb:1010/1414/1818\x07\x1b]10;rgb:c0c0/c0c0/c0c0\x07\x1b]4;4;rgb:4040/8080/ffff\x07", "before");
    let alt = Config::parse(&themed("e2e-alt")).expect("the reloaded config").config;
    w.ws.update_in(w.cx, |ws, _, cx| {
        let path = Settings::get(cx).config_path().to_path_buf();
        cx.set_global(Settings::new(alt, crate::config::ConfigReport { error: None, findings: Vec::new() }, Vec::new(), path));
        ws.apply_config(&[], cx);
    });
    w.settle();
    w.output(&mut sink, COLOUR_QUERIES);
    assert_eq!(
        &replies(&mut w)[before.len()..],
        "\x1b]11;rgb:2828/2020/2020\x07\x1b]10;rgb:a0a0/a0a0/a0a0\x07\x1b]4;4;rgb:3030/6060/c0c0\x07",
        "after the reload"
    );
}

// ---- pointer shapes (e2e `pointer-*`) ----

/// `ESC ] 22 ; <body> ST`.
fn osc22(body: &str) -> String {
    format!("\x1b]22;{body}\x1b\\")
}

/// `pointer-query`: the support query `?pointer,crosshair,no-such-name,wait`
/// is answered `1,1,0,0` (GPUI has no `wait` pointer), byte for byte, to
/// the tab's program.
#[test]
fn the_pointer_support_query_is_answered_byte_for_byte() {
    let (mut w, mut sink) = Window::with_fed_tab(SHELL);
    w.output(&mut sink, osc22("?pointer,crosshair,no-such-name,wait").as_bytes());
    assert_eq!(replies(&mut w), "\x1b]22;1,1,0,0\x1b\\");
}

/// `pointer-current`: after a push of `grab`, `?__current__` reads `grab`
/// and the dump shows it on the primary screen; after a push and a pop, a
/// mixed query on the empty stack reads `0,1,text,default` and the dump has
/// no pointer line.
#[test]
fn current_reads_the_pushed_shape_and_an_empty_stack_reads_the_default() {
    let (mut w, mut sink) = Window::with_fed_tab(SHELL);
    w.output(&mut sink, [osc22(">grab"), osc22("?__current__")].concat().as_bytes());
    assert_eq!(replies(&mut w), "\x1b]22;grab\x1b\\", "after a push of grab");
    assert_eq!(w.line("pointer").as_deref(), Some("shape=grab screen=primary"), "after a push of grab");

    let (mut w, mut sink) = Window::with_fed_tab(SHELL);
    w.output(&mut sink, [osc22(">grab"), osc22("<"), osc22("?__current__,pointer,__default__,__grabbed__")].concat().as_bytes());
    assert_eq!(replies(&mut w), "\x1b]22;0,1,text,default\x1b\\", "a mixed query on an empty stack");
    assert_eq!(w.line("pointer"), None, "an empty stack");
}

/// `pointer-dump`: each screen keeps its own stack, in one write as a
/// program's output comes: `pointer` pushed on the primary screen and
/// `crosshair` on the alternate show `crosshair` there; leaving it brings
/// back `pointer`; and `ESC c` empties both, leaving no pointer line on
/// either screen.
#[test]
fn each_screen_keeps_its_pointer_and_a_reset_empties_both() {
    let (mut w, mut sink) = Window::with_fed_tab(SHELL);
    w.output(&mut sink, [osc22(">pointer"), "\x1b[?1049h".into(), osc22(">crosshair"), "in-alt".into()].concat().as_bytes());
    assert_eq!(w.line("pointer").as_deref(), Some("shape=crosshair screen=alternate"), "on the alternate screen");
    w.output(&mut sink, b"\x1b[?1049lback-home\r\n");
    assert_eq!(w.line("pointer").as_deref(), Some("shape=pointer screen=primary"), "back on the primary screen");
    w.output(&mut sink, [osc22(">crosshair"), "\x1bc".into()].concat().as_bytes());
    assert_eq!(w.line("pointer"), None, "after a reset");
    w.output(&mut sink, b"\x1b[?1049h");
    assert_eq!(w.line("pointer"), None, "on the alternate screen after a reset");
}

/// `pointer-drag`: over a program's crosshair, the frame drawn for a left
/// press on a cell chooses the text beam, and the one drawn for the release
/// after a drag (which moves nothing) chooses the crosshair again, with a
/// selection made. The dump's `--- grid-pointer` is the last drawn frame's
/// choice, and the test window draws whenever it is dirty, as a real one
/// gets a frame.
#[test]
fn a_selection_drag_over_a_programs_crosshair_shows_the_text_beam_while_held() {
    let (mut w, mut sink) = Window::with_fed_tab(SHELL);
    w.output(&mut sink, format!("{}pointer-set\r\n", osc22(">crosshair")).as_bytes());
    assert_eq!(w.line("grid-pointer").as_deref(), Some("crosshair"), "before the press");
    let grid = w.grid().expect("the terminal was painted");
    let (from, to) = (grid.cell_center(0, 0), grid.cell_center(4, 0));
    w.cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    w.settle();
    assert_eq!(w.line("pointer").as_deref(), Some("shape=crosshair screen=primary"), "while held: the program's pointer");
    assert_eq!(w.line("grid-pointer").as_deref(), Some("text"), "while held");
    w.cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
    w.cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    w.settle();
    assert!(w.line("selection").is_some(), "the drag selected nothing: {}", w.dump());
    assert_eq!(w.line("grid-pointer").as_deref(), Some("crosshair"), "after the release");
}

// ---- stepping through matches (e2e `search-step`) ----

/// The find line's `field`.
fn find_field(w: &mut Window, field: &str) -> String {
    let find = w.line("find").expect("no find line");
    let prefix = format!("{field}=");
    find.split(' ').find_map(|f| f.strip_prefix(&prefix)).map(str::to_string).unwrap_or_default()
}

/// The current match's number and the screen line it is on.
fn current_match(w: &mut Window) -> (String, String) {
    let focused = find_field(w, "focused");
    let row: usize = focused.split(',').next().and_then(|r| r.parse().ok()).unwrap_or_else(|| panic!("focused={focused}"));
    (find_field(w, "index"), screen(w).get(row).cloned().unwrap_or_default())
}

/// `search-step`: with `line-1` … `line-300` printed, the search `line-4`
/// matches `line-4` and `line-40` … `line-49`, the newest current. Next
/// and previous, dispatched with focus in the find bar's input, bubble to
/// the terminal: next moves up to number 2 on `line-48`, previous back
/// down, and previous again wraps to the oldest, number 11 on `line-4`.
#[test]
fn next_and_previous_from_the_find_bar_step_through_the_matches_and_wrap() {
    let (mut w, mut sink) = Window::with_fed_tab(SHELL);
    w.output(&mut sink, (1..=300).map(|n| format!("line-{n}\r\n")).collect::<String>().as_bytes());
    w.action("find");
    w.send("line-4");
    // The bar counts once its edit has been still for `COUNT_AFTER_EDIT`.
    w.cx.executor().advance_clock(std::time::Duration::from_millis(100));
    w.settle();
    assert_eq!(find_field(&mut w, "count"), "11", "the find line: {:?}", w.line("find"));
    assert_eq!(current_match(&mut w), ("1".into(), "line-49".into()), "the newest match");
    // The focused text input, with no overlay open: the find bar's.
    assert_eq!(w.input().as_deref(), Some("text=\"line-4\" cursor=6 selection=6..6"), "focus isn't in the find bar");
    w.action("find_next");
    assert_eq!(current_match(&mut w), ("2".into(), "line-48".into()), "after find_next");
    w.action("find_previous");
    assert_eq!(current_match(&mut w), ("1".into(), "line-49".into()), "after find_next, find_previous");
    w.action("find_previous");
    assert_eq!(current_match(&mut w), ("11".into(), "line-4".into()), "after wrapping");
}

// ---- the mouse and the clipboard (e2e `clipboard-right-click-mouse-mode`,
// `clipboard-select-label`) ----

/// `clipboard-right-click-mouse-mode`: with `right_click = "paste"` and
/// the program reporting the mouse (DECSET 1000 and 1006 in its output), a
/// right press and release are reported and paste nothing; shift-right
/// pastes the clipboard with no report, with nothing selected and over a
/// selection alike, clearing it, and the label says "pasted".
#[test]
fn a_right_click_is_reported_while_the_program_reports_and_shift_pastes() {
    let (mut w, mut sink) = Window::with_fed_tab(&right_click_pastes(""));
    copy(&mut w, CLIP);
    w.output(&mut sink, b"\x1b[?1000h\x1b[?1006hmouse-on\r\n");
    let mode = w.line("screen").expect("a screen line");
    assert!(mode.contains("MOUSE_REPORT_CLICK") && mode.contains("SGR_MOUSE"), "the modes: {mode}");
    w.click(5, 1, MouseButton::Right, Modifiers::none());
    assert_eq!(replies(&mut w), "\x1b[<2;6;2M\x1b[<2;6;2m", "the right press and release");
    assert_eq!(w.feedback(), None, "a label after a reported press");
    let before = w.written().len();
    w.click(5, 2, MouseButton::Right, Modifiers::shift());
    assert_eq!(&replies(&mut w)[before..], CLIP, "what the shifted right-click wrote");
    w.action("select_all");
    assert!(w.line("selection").is_some(), "select_all selected nothing: {}", w.dump());
    let before = w.written().len();
    w.click(5, 3, MouseButton::Right, Modifiers::shift());
    assert_eq!(&replies(&mut w)[before..], CLIP, "what the shifted right-click over a selection wrote");
    assert_eq!(w.line("selection"), None, "the shifted press over the selection left it");
    assert_eq!(w.feedback(), Some(FeedbackKind::Pasted));
}

/// `clipboard-select-label`: a left drag over printed text selects it;
/// with `copy_on_select` on it copies the text and the label says
/// "copied", and with it off the clipboard keeps what it had and no label
/// shows.
#[test]
fn a_drag_selection_copies_with_a_label_only_with_copy_on_select() {
    for (top, copied) in [("copy_on_select = true\n", true), ("", false)] {
        let (mut w, mut sink) = Window::with_fed_tab(&format!("{top}{SHELL}"));
        copy(&mut w, "before");
        w.output(&mut sink, b"copy-me\r\n");
        let grid = w.grid().expect("the terminal was painted");
        // From the first cell's left half, as a drag over a word starts.
        let start = grid.cell_center(0, 0) - gpui::point(grid.cell_width / 4.0, gpui::px(0.0));
        w.cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
        w.cx.simulate_mouse_move(grid.cell_center(6, 0), MouseButton::Left, Modifiers::none());
        w.cx.simulate_mouse_up(grid.cell_center(6, 0), MouseButton::Left, Modifiers::none());
        w.settle();
        assert_eq!(w.line("selection").as_deref(), Some("\"copy-me\""), "copy_on_select {copied}: the selection");
        let clipboard = w.cx.read_from_clipboard().and_then(|item| item.text());
        assert_eq!(clipboard.as_deref(), Some(if copied { "copy-me" } else { "before" }), "copy_on_select {copied}: the clipboard");
        assert_eq!(w.feedback(), copied.then_some(FeedbackKind::Copied), "copy_on_select {copied}: the label");
    }
}

// ---- the tab menu (e2e `tab-menu-choose`) ----

/// A window of fed tabs titled `titles` by their programs' OSC 2, the last
/// active, and no other tab.
fn titled_tabs(titles: &[&str]) -> Window {
    let (mut w, mut sink) = Window::with_fed_tab(SHELL);
    w.output(&mut sink, format!("\x1b]2;{}\x07", titles[0]).as_bytes());
    // The window's first tab, a message tab, goes.
    w.action("activate_tab_1");
    w.action("close_tab");
    for title in &titles[1..] {
        let mut sink = w.add_fed_tab();
        w.output(&mut sink, format!("\x1b]2;{title}\x07").as_bytes());
    }
    w
}

/// The tabs' titles, each with whether it is active.
fn tab_titles(w: &mut Window) -> Vec<String> {
    w.dump().lines().filter_map(|line| Some(line.strip_prefix("--- tab ")?.split_once(' ')?.1.to_string())).collect()
}

/// `tab-menu-choose`: in the tab menu, Move Tab Left (down, down, enter) on
/// the second of three tabs makes it the first, still active, with focus
/// in its terminal; Rename Tab (down, enter) opens the rename prompt
/// holding the title the program set, with focus in it; and Close Tab
/// (end, enter) on the last of three closes it, the one before it active.
#[test]
fn the_tab_menus_items_move_rename_and_close_the_tab() {
    let mut w = titled_tabs(&["first", "second", "third"]);
    assert_eq!(tab_titles(&mut w), ["\"first\"", "\"second\"", "\"third\" (active)"], "the tabs");
    w.action("activate_tab_2");
    w.action("open_tab_menu");
    w.keys("down down enter");
    assert_eq!(w.block("menu"), None, "the menu is open after Move Tab Left");
    assert_eq!(tab_titles(&mut w), ["\"second\" (active)", "\"first\"", "\"third\""], "after Move Tab Left");
    assert_eq!(w.focus(), "terminal", "after Move Tab Left");

    let mut w = titled_tabs(&["first"]);
    w.action("open_tab_menu");
    w.keys("down enter");
    assert_eq!(w.block("menu"), None, "the menu is open after Rename Tab");
    let (header, _) = w.block("palette").expect("no prompt after Rename Tab");
    assert!(header.starts_with("prompt \"Rename tab\" text=\"first\""), "the prompt: {header:?}");
    assert_eq!(w.focus(), "palette", "after Rename Tab");

    let mut w = titled_tabs(&["first", "second", "third"]);
    w.action("open_tab_menu");
    w.keys("end enter");
    assert_eq!(w.block("menu"), None, "the menu is open after Close Tab");
    assert_eq!(tab_titles(&mut w), ["\"first\"", "\"second\" (active)"], "after Close Tab");
}
