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
