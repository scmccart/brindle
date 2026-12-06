//! Program status (OSC 7501): the tab's dot drawn for a record, in a
//! capture. The query's reply, the records, and the notifications are
//! tested over a fed terminal in `src/workspace/window_tests/fed.rs`.

use super::tabs::{FACE_HEIGHT, FACE_LEFT, FACE_TOP, FACE_WIDTH, Strip};
use crate::brindle::{Run, theme};
use crate::capture::Image;
use crate::{Ctx, Outcome, Result, ensure};

/// A plain prompt with Brindle's bash integration, so prompts send OSC 133 A.
fn setup(ctx: &Ctx) -> String {
    format!("PS1='$ '; eval \"$({} --shell-integration bash)\"; clear\\r", ctx.bin.display())
}

/// A program that is still running leaves its `working` child record and
/// its `blocked` root record, and the tab's yellow dot sits before its
/// title, at the face's left. The query's reply, the records' notification,
/// and a `done` record outliving the prompt are
/// `src/workspace/window_tests/fed.rs`'s
/// `a_status_query_is_answered_and_records_notify_once`.
pub fn local(ctx: &Ctx) -> Result<Outcome> {
    let working = r"\033]7501;state=working:id=a:progress=40:app=cargo\033\\";
    let blocked = r"\033]7501;state=blocked:kind=permission:app=claude-code:msg=UnVuIGNhcmdvIHRlc3Q/\033\\";
    let out = Run::new(ctx, "blocked")
        .profile("Shell")
        .send(&setup(ctx))
        .send(&format!("printf '{working}{blocked}'; sleep 30\r"))
        .capture_at(5.5)
        .dump_at(6.0)
        .run()?;
    let want = [
        "state=blocked kind=permission app=\"claude-code\" msg=\"Run cargo test?\"",
        "state=working id=\"a\" progress=40 app=\"cargo\"",
    ];
    ensure!(out.dump.status == want, "status {:?}, expected {want:?}", out.dump.status);
    // The blocked dot (the `e2e` theme's yellow) leads the face, in its
    // 12px left padding's end and before the title, and none follows the
    // title, where it used to be.
    let image: &Image = out.image.as_ref().ok_or("no capture")?;
    let strip = Strip::locate(&out, image)?;
    let scale = out.dump.grid()?.scale;
    let lead = strip.rect(FACE_LEFT + 8.0, FACE_TOP + 8.0, 14.0, FACE_HEIGHT - 16.0);
    image.expect("the blocked dot before the title", lead, theme::YELLOW, (10.0 * scale * scale) as usize)?;
    let after = strip.rect(FACE_LEFT + 26.0, FACE_TOP + 4.0, FACE_WIDTH - 30.0, FACE_HEIGHT - 8.0);
    image.expect_none("a yellow dot after the title", after, theme::YELLOW)?;
    Ok(Outcome::Pass)
}
