//! Program status (OSC 7501): the records in the dump, the notifications
//! (read from `BRINDLE_NOTIFY_LOG`, as in `notify.rs`), and the feature
//! query's reply.

use super::Gate;
use super::tabs::{FACE_HEIGHT, FACE_LEFT, FACE_TOP, FACE_WIDTH, Strip};
use crate::brindle::{Run, theme};
use crate::capture::Image;
use crate::{Ctx, Outcome, Result, ensure};

fn notifications(ctx: &Ctx) -> Vec<String> {
    let text = std::fs::read_to_string(ctx.dir.join("notify.log")).unwrap_or_default();
    text.lines().map(str::to_string).collect()
}

/// `osc7501<TAB><title> — <tab title><TAB><body>`; the tab title follows
/// the foreground process, so it isn't pinned down.
fn expect_notification(got: &[String], title: &str, body: &str) -> Result {
    let prefix = format!("osc7501\t{title} — ");
    let suffix = format!("\t{body}");
    ensure!(
        got.iter()
            .any(|l| l.starts_with(&prefix) && l.ends_with(&suffix)),
        "no notification {prefix:?}…{suffix:?} in {got:?}"
    );
    Ok(())
}

/// A plain prompt with Brindle's bash integration, so prompts send OSC 133 A.
fn setup(ctx: &Ctx) -> String {
    format!(
        "PS1='$ '; eval \"$({} --shell-integration bash)\"; clear\\r",
        ctx.bin.display()
    )
}

/// Two runs in a local tab (`when = "always"`, so window focus doesn't
/// matter). First: the shell echoes the reply to `OSC 7501 ; ?`, and a
/// program that is still running leaves its `working` child record and its
/// `blocked` root record in the dump, the latter notifying, and the tab's
/// yellow dot sits before its title, at the face's left. Second: a
/// `done` record outlives the program and the prompt that follows it.
pub fn local(ctx: &Ctx) -> Result<Outcome> {
    let log = ctx.dir.join("notify.log");
    // `--send` turns `\n` into a newline, so the reply is printed with echo.
    // The read gives up after 3 s, stretched like the case's other waits.
    let query = format!(
        r#"printf '\033]7501;?\033\\'; read -rs -t {} -d '\\' r; echo "reply:$r" | tr -d '\033'\r"#,
        ctx.secs(3.0)
    );
    let working = r"\033]7501;state=working:id=a:progress=40:app=cargo\033\\";
    let blocked =
        r"\033]7501;state=blocked:kind=permission:app=claude-code:msg=UnVuIGNhcmdvIHRlc3Q/\033\\";
    let out = Run::new(ctx, "blocked")
        .profile("Shell")
        .config("\n[notifications]\nwhen = \"always\"\n")
        .env("BRINDLE_NOTIFY_LOG", log.to_str().unwrap())
        .send(&setup(ctx))
        .send(&query)
        .send(&format!("printf '{working}{blocked}'; sleep 30\r"))
        .capture_at(5.5)
        .dump_at(6.0)
        .run()?;
    ensure!(
        out.dump.screen.iter().any(|l| l == "reply:]7501;?"),
        "the query's reply should be echoed as `reply:]7501;?`; screen {:?}",
        out.dump.screen
    );
    let want = [
        "state=blocked kind=permission app=\"claude-code\" msg=\"Run cargo test?\"",
        "state=working id=\"a\" progress=40 app=\"cargo\"",
    ];
    ensure!(
        out.dump.status == want,
        "status {:?}, expected {want:?}",
        out.dump.status
    );
    // The blocked dot (the `e2e` theme's yellow) leads the face, in its
    // 12px left padding's end and before the title, and none follows the
    // title, where it used to be.
    let image: &Image = out.image.as_ref().ok_or("no capture")?;
    let strip = Strip::locate(&out, image)?;
    let scale = out.dump.grid()?.scale;
    let lead = strip.rect(FACE_LEFT + 8.0, FACE_TOP + 8.0, 14.0, FACE_HEIGHT - 16.0);
    image.expect(
        "the blocked dot before the title",
        lead,
        theme::YELLOW,
        (10.0 * scale * scale) as usize,
    )?;
    let after = strip.rect(
        FACE_LEFT + 26.0,
        FACE_TOP + 4.0,
        FACE_WIDTH - 30.0,
        FACE_HEIGHT - 8.0,
    );
    image.expect_none("a yellow dot after the title", after, theme::YELLOW)?;
    let got = notifications(ctx);
    ensure!(got.len() == 1, "one notification expected, got {got:?}");
    expect_notification(&got, "claude-code", "Run cargo test?")?;

    std::fs::remove_file(&log).ok();
    let done = r"\033]7501;state=done:app=brew:msg=VXBncmFkZWQgMTIgcGFja2FnZXM=\033\\";
    let out = Run::new(ctx, "done")
        .profile("Shell")
        .config("\n[notifications]\nwhen = \"always\"\n")
        .env("BRINDLE_NOTIFY_LOG", log.to_str().unwrap())
        .send(&setup(ctx))
        .send(&format!("printf '{working}{done}'\r"))
        .dump_at(5.0)
        .run()?;
    ensure!(
        out.dump.screen.last().map(String::as_str) == Some("$"),
        "the prompt should have returned after printf; screen {:?}",
        out.dump.screen
    );
    let want = ["state=done app=\"brew\" msg=\"Upgraded 12 packages\""];
    ensure!(
        out.dump.status == want,
        "status after the prompt {:?}, expected {want:?}",
        out.dump.status
    );
    let got = notifications(ctx);
    ensure!(got.len() == 1, "one notification expected, got {got:?}");
    expect_notification(&got, "brew", "Upgraded 12 packages")?;
    Ok(Outcome::Pass)
}

/// A `blocked` report without a message from a tab that isn't active (the
/// default `when = "unfocused"`): one notification, naming the app and
/// saying what kind of wait it is. The report waits until a second tab has
/// opened in front of it: the new tab's own command opens its [`Gate`].
pub fn background_tab(ctx: &Ctx) -> Result<Outcome> {
    let log = ctx.dir.join("notify.log");
    let gate = Gate::new(ctx, "go");
    let report = format!(
        r"{}; printf '\033]7501;state=blocked:kind=auth:app=brew\033\\'; sleep 30\r",
        gate.wait()
    );
    let out = Run::new(ctx, "run")
        .env("BRINDLE_NOTIFY_LOG", log.to_str().unwrap())
        .send(&report)
        .action("new_tab")
        .send(&gate.open())
        .dump_at(7.0)
        .run()?;
    ensure!(
        out.dump.tabs.len() == 2 && out.dump.tabs[1].1,
        "expected the second tab active: {:?}",
        out.dump.tabs
    );
    ensure!(
        out.dump.status.is_empty(),
        "the active tab has no records: {:?}",
        out.dump.status
    );
    let got = notifications(ctx);
    ensure!(got.len() == 1, "one notification expected, got {got:?}");
    expect_notification(&got, "brew", "Waiting for a login")?;
    Ok(Outcome::Pass)
}
