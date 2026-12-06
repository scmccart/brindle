//! The clipboard across the process boundary: the pane's own shell is
//! "the other application", a separate process (and on Linux a separate X
//! client) that reads or sets the clipboard with `xclip` (`Get-Clipboard` and
//! `Set-Clipboard` on Windows). Each such case is one function for both
//! platforms, whose shell commands come from the helpers below; the Linux
//! ones skip without `xclip` ([`xclip_skip`]). (Right-click paste, the
//! reload that turns it on, and the settings dialog's Clipboard section are
//! `Workspace` tests in `src/workspace/window_tests.rs` and
//! `window_tests/settings.rs`.)

use crate::brindle::{Output, Run};
use crate::{Ctx, Outcome, Result, ensure};

/// What the clipboard holds: a command that prints `pasted-42`.
const CLIP: &str = "echo pasted-$((6*7))";

/// The command that puts [`CLIP`] on the clipboard through OSC 52, for bash
/// or, on Windows, for PowerShell, with the Enter that runs it.
fn set_clipboard() -> String {
    if cfg!(windows) {
        format!(
            "[Console]::Out.Write(\"$([char]27)]52;c;\" + [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes('{CLIP}')) + \"$([char]7)\")\\r"
        )
    } else {
        format!("printf '\\033]52;c;%s\\007' \"$(printf '%s' '{CLIP}' | base64)\"\\r")
    }
}

/// A run in a shell at its prompt that has put [`CLIP`] on the clipboard.
fn run<'a>(ctx: &'a Ctx, label: &'static str) -> Run<'a> {
    Run::new(ctx, label).prompt().send(&set_clipboard())
}

// ---- across the process boundary ---------------------------------------------------

/// What a case that needs `tool` does where it isn't installed: skips, or
/// fails when CI says the tool must be there (`required`), so a runner
/// without it can't pass by skipping.
fn missing_tool(tool: &str, found: bool, required: bool) -> Result<Option<Outcome>> {
    if found {
        return Ok(None);
    }
    let why = format!("{tool} isn't installed");
    if required { Err(format!("{why} (BRINDLE_E2E_CLIPBOARD_REQUIRED=1)")) } else { Ok(Some(Outcome::Skip(why))) }
}

/// The skip, or the failure under `BRINDLE_E2E_CLIPBOARD_REQUIRED=1`, for a
/// case that runs `xclip`. Windows needs none: its cases use PowerShell's
/// own clipboard commands.
fn xclip_skip() -> Result<Option<Outcome>> {
    if cfg!(windows) {
        return Ok(None);
    }
    let found = std::env::var_os("PATH").is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join("xclip").is_file()));
    missing_tool("xclip", found, std::env::var("BRINDLE_E2E_CLIPBOARD_REQUIRED").as_deref() == Ok("1"))
}

/// `xclip` for the case's display, so it never reaches another's.
fn xclip(ctx: &Ctx) -> String {
    format!("xclip -display {}", ctx.display)
}

/// A `xclip` that set a clipboard stays as its owner until another program
/// takes it over, so the next case would find it. This ends the case's
/// (the display's), once the case is done with the clipboard.
fn kill_xclip(ctx: &Ctx) {
    if cfg!(windows) {
        return;
    }
    std::process::Command::new("pkill")
        .args(["-f", &format!("^xclip -display {}", ctx.display)])
        .stdin(std::process::Stdio::null())
        .status()
        .ok();
}

/// The step that prints the lines `(row, head, tail)` at those rows (from 1)
/// of the screen, from column 3. The text is `head` then `tail`, typed apart
/// so the command line doesn't show it, and printed at fixed places so a drag
/// can select it whatever the prompt is. The cursor ends on the line after
/// the last.
fn show(lines: &[(u16, &str, &str)]) -> String {
    if cfg!(windows) {
        let parts: Vec<String> =
            lines.iter().map(|(row, head, tail)| format!("\"$([char]27)[{row};3H\" + '{head}' + '{tail}'")).collect();
        format!("[Console]::Write({} + \"`n\")\\r", parts.join(" + "))
    } else {
        let formats: String = lines.iter().map(|(row, ..)| format!("\\033[{row};3H%s%s")).collect();
        let args: Vec<String> = lines.iter().map(|(_, head, tail)| format!("'{head}' '{tail}'")).collect();
        format!("printf '{formats}\\012' {}\\r", args.join(" "))
    }
}

/// Drags over the rows `first` to `last` (from 0), from the first column to
/// well past the text: whichever half of the first cell the pointer is
/// taken to hit, the text's own cells are all selected, and the blank ones
/// after it are not part of the copy.
fn select_rows(run: Run<'_>, first: u16, last: u16) -> Run<'_> {
    run.press(&format!("0,{first}")).hover(&format!("20,{last}")).release(&format!("20,{last}"))
}

/// The step that prints the clipboard as `clip=[...]`.
fn read_clipboard(ctx: &Ctx) -> String {
    if cfg!(windows) {
        "'cl' + 'ip=[' + (Get-Clipboard -Raw) + ']'\\r".to_string()
    } else {
        format!("echo \"cl\"\"ip=[$({} -o -selection clipboard)]\"\\r", xclip(ctx))
    }
}

/// The step that prints the bytes of the clipboard's text without its
/// spaces, as `bytes=[...]`: hexadecimal on Linux (`od`), decimal on Windows.
fn read_clipboard_bytes(ctx: &Ctx) -> String {
    if cfg!(windows) {
        "'by' + 'tes=[' + (([int[]][char[]]((Get-Clipboard -Raw) -replace ' ', '')) -join ' ') + ']'\\r".to_string()
    } else {
        format!("echo \"by\"\"tes=[$({} -o -selection clipboard | tr -d ' ' | od -An -tx1)]\"\\r", xclip(ctx))
    }
}

/// `bytes` as [`read_clipboard_bytes`] prints them, one space apart.
fn byte_listing(bytes: &[u8]) -> String {
    let each: Vec<String> = bytes.iter().map(|b| if cfg!(windows) { b.to_string() } else { format!("{b:02x}") }).collect();
    each.join(" ")
}

/// What is between `key` and the next `]` on the screen (its rows joined, so
/// a line that wrapped is whole, with no space added at the join), with the spaces round it and between
/// words collapsed.
fn bracketed(screen: &[String], key: &str) -> Option<String> {
    let text = screen.concat();
    let start = text.find(key)? + key.len();
    let end = start + text[start..].find(']')?;
    Some(text[start..end].split_whitespace().collect::<Vec<_>>().join(" "))
}

/// The step that makes the pane's shell set the clipboard to a command that
/// prints `from-42` without showing it, and print `set-ok`.
fn set_clipboard_command(ctx: &Ctx) -> String {
    if cfg!(windows) {
        "Set-Clipboard -Value \"'from-' + (6*7)\"; 'set-' + 'ok'\\r".to_string()
    } else {
        format!("printf 'echo from-$((6*7))' | {} -selection clipboard; echo set-''ok\\r", xclip(ctx))
    }
}

/// When the dump is taken for a run of `steps` steps: a time that every wait
/// is over by, which only caps the run (it quits at the dump). PowerShell's
/// start adds seconds on Windows.
fn dump_limit(steps: usize) -> f64 {
    steps as f64 + 4.0 + if cfg!(windows) { 10.0 } else { 0.0 }
}

/// Fails with the waits that gave up, if any.
fn waited(out: &Output) -> Result {
    ensure!(
        out.dump.wait_timeouts.is_empty() && out.dump.wait_pending.is_empty(),
        "a wait gave up or didn't finish: {:?} {:?}; screen {:?}",
        out.dump.wait_timeouts,
        out.dump.wait_pending,
        out.dump.screen
    );
    Ok(())
}

/// A selection copied with the Copy action is on the clipboard for another
/// program to read.
pub fn copy_to_app(ctx: &Ctx) -> Result<Outcome> {
    if let Some(skip) = xclip_skip()? {
        return Ok(skip);
    }
    let run = Run::new(ctx, "run").prompt().send(&show(&[(10, "copy-", "me")])).wait_for("copy-me");
    let out = select_rows(run, 9, 9)
        .action("copy")
        .send(&read_clipboard(ctx))
        .wait_for("clip=[")
        .dump_at(dump_limit(9))
        .run()?;
    waited(&out)?;
    let clip = bracketed(&out.dump.screen, "clip=[");
    ensure!(clip.as_deref() == Some("copy-me"), "the other program read {clip:?}; screen {:?}", out.dump.screen);
    Ok(Outcome::Pass)
}

/// Text another program put on the clipboard pastes into the tab.
pub fn paste_from_app(ctx: &Ctx) -> Result<Outcome> {
    if let Some(skip) = xclip_skip()? {
        return Ok(skip);
    }
    let out = Run::new(ctx, "run")
        .prompt()
        .send(&set_clipboard_command(ctx))
        .wait_for("set-ok")
        .action("paste")
        .send("\\r")
        .wait_for("from-42")
        .dump_at(dump_limit(6))
        .run()?;
    waited(&out)?;
    kill_xclip(ctx);
    Ok(Outcome::Pass)
}

/// A program's OSC 52 write reaches the clipboard another program reads.
pub fn osc52_to_app(ctx: &Ctx) -> Result<Outcome> {
    if let Some(skip) = xclip_skip()? {
        return Ok(skip);
    }
    let out = run(ctx, "run").send(&read_clipboard(ctx)).wait_for("clip=[").dump_at(dump_limit(4)).run()?;
    waited(&out)?;
    let clip = bracketed(&out.dump.screen, "clip=[");
    ensure!(clip.as_deref() == Some(CLIP), "the other program read {clip:?}, want {CLIP:?}; screen {:?}", out.dump.screen);
    Ok(Outcome::Pass)
}

/// A drag selection is the primary selection another program reads
/// (`xclip -o -selection primary`), and text another program made the
/// primary selection pastes with the primary paste (`--action paste_primary`;
/// the debug hooks have no middle button). Linux only: Windows has no
/// primary selection of the system's.
pub fn primary_both_ways(ctx: &Ctx) -> Result<Outcome> {
    if let Some(skip) = xclip_skip()? {
        return Ok(skip);
    }
    let run = Run::new(ctx, "to-app").send(&show(&[(10, "copy-", "me")])).wait_for("copy-me");
    let out = select_rows(run, 9, 9)
        .send(&format!("echo \"pr\"\"im=[$({} -o -selection primary)]\"\\r", xclip(ctx)))
        .wait_for("prim=[")
        .dump_at(dump_limit(6))
        .run()?;
    waited(&out)?;
    let primary = bracketed(&out.dump.screen, "prim=[");
    ensure!(primary.as_deref() == Some("copy-me"), "the other program read {primary:?}; screen {:?}", out.dump.screen);

    let out = Run::new(ctx, "from-app")
        .send(&format!("printf 'echo prim-$((6*7))' | {} -selection primary; echo set-''ok\\r", xclip(ctx)))
        .wait_for("set-ok")
        .action("paste_primary")
        .send("\\r")
        .wait_for("prim-42")
        .dump_at(dump_limit(6))
        .run()?;
    waited(&out)?;
    kill_xclip(ctx);
    Ok(Outcome::Pass)
}

/// A 1x1 PNG, base64.
const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";

/// An image on the clipboard pastes nothing: what is typed after the paste
/// is the whole of the command line.
pub fn image_pastes_nothing(ctx: &Ctx) -> Result<Outcome> {
    if let Some(skip) = xclip_skip()? {
        return Ok(skip);
    }
    let (set, line, prompt) = if cfg!(windows) {
        (
            "Add-Type -AssemblyName System.Windows.Forms, System.Drawing; \
             [Windows.Forms.Clipboard]::SetImage((New-Object Drawing.Bitmap 4, 4)); 'set-' + 'ok'\\r"
                .to_string(),
            "'after-' + (1+1)",
            "PS>",
        )
    } else {
        (
            format!("printf %s '{PNG}' | base64 -d | {} -selection clipboard -t image/png; echo set-''ok\\r", xclip(ctx)),
            "echo after-$((1+1))",
            "$",
        )
    };
    let run = Run::new(ctx, "run").prompt();
    let out = (if cfg!(windows) { run } else { run.send("PS1='$ '\\r") })
        .send(&set)
        .wait_for("set-ok")
        .action("paste")
        .send(&format!("{line}\\r"))
        .wait_for("after-2")
        .dump_at(dump_limit(7))
        .run()?;
    waited(&out)?;
    let typed = out.dump.screen.iter().find(|row| row.contains(line));
    let want = format!("{prompt} {line}");
    ensure!(typed == Some(&want), "the command line is {typed:?}, want {want:?}; screen {:?}", out.dump.screen);
    kill_xclip(ctx);
    Ok(Outcome::Pass)
}

/// Two lines copied are on the clipboard with the platform's line end, `\n`
/// on Linux and `\r\n` on Windows (the other program reads them as bytes);
/// and `a\r\nb` that another program set arrives in the program as `a\rb`,
/// a paste's Enter.
pub fn multiline_line_ends(ctx: &Ctx) -> Result<Outcome> {
    if let Some(skip) = xclip_skip()? {
        return Ok(skip);
    }
    let run = Run::new(ctx, "copied").prompt().send(&show(&[(10, "on", "e"), (11, "tw", "o")])).wait_for("two");
    let out = select_rows(run, 9, 10)
        .action("copy")
        .send(&read_clipboard_bytes(ctx))
        .wait_for("bytes=[")
        .dump_at(dump_limit(9))
        .run()?;
    waited(&out)?;
    let want = byte_listing(if cfg!(windows) { b"one\r\ntwo" } else { b"one\ntwo" });
    let got = bracketed(&out.dump.screen, "bytes=[");
    ensure!(got.as_deref() == Some(&want[..]), "the other program read the bytes {got:?}, want {want:?}; screen {:?}", out.dump.screen);

    let (set, read) = if cfg!(windows) {
        (
            "Set-Clipboard -Value ('a' + [char]13 + [char]10 + 'b'); 'set-' + 'ok'\\r".to_string(),
            "'rea' + 'dy'; $k = 1..3 | % { [int][Console]::ReadKey($true).KeyChar }; 'ke' + 'ys=[' + ($k -join ' ') + ']'\\r"
                .to_string(),
        )
    } else {
        (
            format!("printf 'a\\015\\012b' | {} -selection clipboard; echo set-''ok\\r", xclip(ctx)),
            "stty raw -echo; echo rea''dy; got=$(dd bs=1 count=3 2>/dev/null | od -An -tx1); stty sane; echo \"ke\"\"ys=[$got]\"\\r"
                .to_string(),
        )
    };
    let out = Run::new(ctx, "pasted")
        .prompt()
        .send(&set)
        .wait_for("set-ok")
        .send(&read)
        .wait_for("ready")
        .action("paste")
        .wait_for("keys=[")
        .dump_at(dump_limit(8))
        .run()?;
    waited(&out)?;
    let want = byte_listing(b"a\rb");
    let got = bracketed(&out.dump.screen, "keys=[");
    ensure!(got.as_deref() == Some(&want[..]), "the program read {got:?}, want {want:?}; screen {:?}", out.dump.screen);
    kill_xclip(ctx);
    Ok(Outcome::Pass)
}

/// The harness's own checks of this file's helpers (`--self-test`).
pub fn self_test() -> Result {
    ensure!(matches!(missing_tool("xclip", true, true), Ok(None)), "a tool that is there runs the case");
    ensure!(
        missing_tool("xclip", false, false).is_ok_and(|o| matches!(o, Some(Outcome::Skip(why)) if why == "xclip isn't installed")),
        "a missing tool skips with its name"
    );
    let required = missing_tool("xclip", false, true);
    ensure!(
        required.as_ref().err().is_some_and(|why| why.contains("xclip isn't installed") && why.contains("BRINDLE_E2E_CLIPBOARD_REQUIRED")),
        "a missing tool fails when required: {:?}",
        required.map(|_| ())
    );
    let screen: Vec<String> = ["$ echo x", "clip=[  one   two", "three]", "$ "].iter().map(|s| s.to_string()).collect();
    ensure!(bracketed(&screen, "clip=[").as_deref() == Some("one twothree"), "bracketed: {:?}", bracketed(&screen, "clip=["));
    ensure!(bracketed(&screen, "nope=[").is_none(), "a key that isn't there");
    ensure!(bracketed(&["clip=[open".to_string()], "clip=[").is_none(), "no closing bracket");
    let shown = show(&[(10, "on", "e"), (11, "tw", "o")]);
    ensure!(shown.matches("[10;3H").count() == 1 && shown.matches("[11;3H").count() == 1, "show: {shown}");
    ensure!(!shown.contains("one") && !shown.contains("two"), "the typed line shows the text: {shown}");
    ensure!(byte_listing(b"a\rb") == if cfg!(windows) { "97 13 98" } else { "61 0d 62" }, "byte listing {}", byte_listing(b"a\rb"));
    Ok(())
}
