//! Usage and rate limits on a real core (OpenSpec change `e2e-move-down`,
//! task 3.5): the agent's `usage_update` and `session_info_update` through
//! the client into the zone's dump lines, live and after a second client
//! attached the session again, and Claude's rate limits read against the
//! wall clock.

use super::sessions::{line, lines};
use super::*;

/// `agent-usage`: an agent reporting 29,754 of 400,000 at $0.25 reads `7%
/// context` at `level=normal`; behind a gate, a session-info update and a
/// fuller usage with no cost turn it `85%` at `level=high`, keeping the
/// cost, and the `--- session-info` line merges both updates' details.
/// Attached again from a second client, after the zone let it go as a
/// quit does, the session shows the same lines, its agent not started
/// again.
#[test]
fn usage_and_session_info_show_live_and_after_another_client_attaches() {
    let Some(mut real) = Real::new("usage", None, None, |files| {
        let mut steps = ready_script(files);
        steps.extend([
            update(
                r#"{"sessionUpdate":"usage_update","used":29754,"size":400000,"cost":{"amount":0.25,"currency":"USD"},"_meta":{"_claude/model":"m","_claude/rateLimit":{"status":"allowed"}}}"#,
            ),
            wait_file(&files.gate("fuller")),
            update(
                r#"{"sessionUpdate":"session_info_update","updatedAt":"2026-11-28T19:05:19.463Z","_meta":{"codex":{"threadStatus":{"type":"idle"}}}}"#,
            ),
            update(r#"{"sessionUpdate":"usage_update","used":340000,"size":400000,"_meta":{"_claude/model":"n"}}"#),
            wait_file(&files.gate("never")),
        ]);
        steps
    }) else {
        return;
    };
    let low = "--- usage used=29754 size=400000 percent=7 cost=0.25 currency=\"USD\" level=normal label=\"7% context\"";
    let high = "--- usage used=340000 size=400000 percent=85 cost=0.25 currency=\"USD\" level=high label=\"85% context\"";
    let info = "--- session-info updated=\"2026-11-28T19:05:19.463Z\" info={\"_meta\":{\"codex\":{\"threadStatus\":{\"type\":\"idle\"}}}} \
                usage={\"_meta\":{\"_claude/model\":\"n\",\"_claude/rateLimit\":{\"status\":\"allowed\"}}}";
    real.until(&[READY, low]);
    real.open("fuller");
    let dump = real.until(&["level=high"]);
    assert_eq!(line(&dump, "--- usage "), Some(high), "{dump}");
    assert_eq!(line(&dump, "--- session-info "), Some(info), "{dump}");

    real.attach_again(&format!("other-{}", std::process::id()));
    let dump = real.until(&["level=high"]);
    assert_eq!(line(&dump, "--- usage "), Some(high), "attached again: {dump}");
    assert_eq!(line(&dump, "--- session-info "), Some(info), "attached again: {dump}");
    assert_eq!(real.sent("initialize"), 1, "the agent was started again");
    real.stop();
}

/// `agent-limits`: Claude's `_claude/rateLimit` with two windows, their
/// resets from the wall clock, reads `Week 81% · resets 2d` at
/// `level=high`, with the overage as sent and a `--- limit` line per
/// window, the weekly one shown; behind a gate a second update moves the
/// shown window to `5h 92% · resets 3h`. The lines read usage, limits,
/// session-info, in that order.
#[test]
fn rate_limits_show_their_windows_and_the_nearer_one_once_it_fills() {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let (five, week) = (now + 3 * 3_600 + 20 * 60, now + 2 * 86_400 + 5 * 3_600);
    let rate_limit = |five_used: f64| {
        update(&format!(
            r#"{{"sessionUpdate":"usage_update","used":29754,"size":400000,"_meta":{{"_claude/rateLimit":{{"status":"allowed_warning","resetsAt":{week},"rateLimitType":"seven_day","utilization":0.81,"overageStatus":"rejected","overageDisabledReason":"org_level_disabled","isUsingOverage":false,"unifiedWindows":{{"five_hour":{{"utilization":{five_used},"resetsAt":{five},"status":"allowed"}},"seven_day":{{"utilization":0.81,"resetsAt":{week},"status":"allowed_warning","surpassedThreshold":0.75}}}}}}}}}}"#
        ))
    };
    let Some(mut real) = Real::new("limits", None, None, |files| {
        let mut steps = ready_script(files);
        steps.extend([rate_limit(0.17), wait_file(&files.gate("nearer")), rate_limit(0.92), wait_file(&files.gate("never"))]);
        steps
    }) else {
        return;
    };
    let overage = "overage=rejected using-overage=no overage-reason=\"org_level_disabled\"";
    let first = [
        format!("--- limits level=high label=\"Week 81% \u{b7} resets 2d\" {overage}"),
        format!("--- limit window=five_hour percent=17 resets={five} status=allowed"),
        format!("--- limit window=seven_day percent=81 resets={week} status=warning shown"),
    ];
    let dump = real.until(&[READY, "--- limit "]);
    assert_eq!(lines(&dump, "--- limit"), first, "{dump}");
    real.open("nearer");
    let dump = real.until(&["label=\"5h 92%"]);
    let second = [
        format!("--- limits level=high label=\"5h 92% \u{b7} resets 3h\" {overage}"),
        format!("--- limit window=five_hour percent=92 resets={five} status=allowed shown"),
        format!("--- limit window=seven_day percent=81 resets={week} status=warning"),
    ];
    assert_eq!(lines(&dump, "--- limit"), second, "{dump}");
    assert!(line(&dump, "--- usage ").is_some_and(|usage| usage.ends_with("label=\"7% context\"")), "{dump}");
    let at = |start: &str| dump.lines().position(|line| line.starts_with(start));
    assert!(at("--- usage ") < at("--- limits ") && at("--- limits ") < at("--- session-info "), "the order: {dump}");
    real.stop();
}
