//! Desktop notifications, read from the `BRINDLE_NOTIFY_LOG` file instead
//! of the desktop: one `source<TAB>title<TAB>body` line each. What a tab's
//! program notifies (OSC 9, 777 and 99, bells, OSC 99's replies) is tested
//! on fed terminals in `src/workspace/window_tests/fed.rs`; the case here
//! is the log's flush in the quit path.

use crate::brindle::Run;
use crate::{Ctx, Outcome, Result, ensure};

fn notifications(ctx: &Ctx) -> Vec<String> {
    let text = std::fs::read_to_string(ctx.dir.join("notify.log")).unwrap_or_default();
    text.lines().map(str::to_string).collect()
}

/// Notifications sent right before Brindle quits are in the log once it has
/// exited: the only tab's `-e` program sends two and exits, so its tab and
/// the window close, and Brindle quits with no dump. The log's writer
/// thread is flushed in the quit path, so this checks no timing.
pub fn log_at_exit(ctx: &Ctx) -> Result<Outcome> {
    let log = ctx.dir.join("notify.log");
    Run::new(ctx, "run")
        .config("\n[notifications]\nwhen = \"always\"\n")
        .env("BRINDLE_NOTIFY_LOG", log.to_str().unwrap())
        .expect_exit()
        .dump_at(20.0)
        .command(&["sh", "-c", r"printf '\033]9;one\a\033]777;notify;t;two\a'"])
        .run()?;
    let got = notifications(ctx);
    ensure!(
        got.len() == 2
            && got[0].starts_with("osc9\t")
            && got[0].ends_with("\tone")
            && got[1].starts_with("osc777\tt")
            && got[1].ends_with("\ttwo"),
        "notifications {got:?}, expected the OSC 9 for `one`, then the OSC 777 for `two`"
    );
    Ok(Outcome::Pass)
}
