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

/// OpenSpec change `agents-usage-codex`, task 4.3: an agent named as
/// codex-acp, its rollout written in `CODEX_HOME` before each prompt's
/// answer, `primary` at 42 over 300 minutes and `secondary` at 81 over
/// 10080, their resets from the wall clock: the core reads the rollout at
/// the turn's end, and the zone names the windows by their length, the
/// weekly one shown; a second turn's record moves the shown window to the
/// five-hour one. The `--- session-info` line holds what was read, the
/// plan and credits with it.
#[test]
fn codex_rate_limits_show_by_their_length() {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let (five, week) = (now + 3 * 3_600 + 20 * 60, now + 2 * 86_400 + 5 * 3_600);
    let Some(core) = RealCore::new("codex-limits") else {
        return;
    };
    let files = Files { work: core.work().to_path_buf() };
    let home = files.work.join("codex-home");
    let script = core.agent_script(&[
        format!("record {}", files.received().display()),
        "expect initialize".into(),
        r#"respond {"protocolVersion":1,"agentInfo":{"name":"@agentclientprotocol/codex-acp","title":"Codex","version":"2.13.0"}}"#.into(),
        "expect session/new".into(),
        r#"respond {"sessionId":"s1"}"#.into(),
        "expect session/prompt".into(),
        wait_file(&files.gate("first")),
        says("one done"),
        stop("end_turn"),
        "expect session/prompt".into(),
        wait_file(&files.gate("second")),
        says("two done"),
        stop("end_turn"),
        wait_file(&files.gate("never")),
    ]);
    let mut request = core.agent_request(&script);
    request.env.insert("CODEX_HOME".into(), home.display().to_string());
    let mut real = Real::with_request(core, files, request, Some("one"), None);
    real.until_running();

    let day = home.join("sessions").join("2026").join("12").join("11");
    std::fs::create_dir_all(&day).unwrap();
    let rollout = day.join("rollout-2026-12-11T09-22-39-s1.jsonl");
    let record = |primary: u64| {
        format!(
            r#"{{"timestamp":"2026-12-11T14:22:{primary:02}.000Z","ordinal":1,"type":"event_msg","payload":{{"type":"token_count","info":null,"rate_limits":{{"limit_id":"codex","limit_name":null,"primary":{{"used_percent":{primary}.0,"window_minutes":300,"resets_at":{five}}},"secondary":{{"used_percent":81.0,"window_minutes":10080,"resets_at":{week}}},"credits":{{"has_credits":false,"unlimited":false,"balance":null}},"plan_type":"plus","rate_limit_reached_type":null}}}}}}"#
        ) + "\n"
    };
    let append = |text: String| {
        use std::io::Write;
        let mut file = std::fs::OpenOptions::new().create(true).append(true).open(&rollout).unwrap();
        file.write_all(text.as_bytes()).unwrap();
    };
    append(record(42));
    real.open("first");
    let dump = real.until(&[ENDED, "--- limit window=secondary"]);
    let first = [
        "--- limits level=high label=\"Week 81% \u{b7} resets 2d\"".to_string(),
        format!("--- limit window=primary minutes=300 percent=42 resets={five} status=allowed"),
        format!("--- limit window=secondary minutes=10080 percent=81 resets={week} status=allowed shown"),
    ];
    assert_eq!(lines(&dump, "--- limit"), first, "{dump}");
    let info = line(&dump, "--- session-info ").unwrap_or_default();
    assert!(
        info.contains("files={\"codex\":{\"rate_limits\":{\"credits\":{\"balance\":null,\"has_credits\":false,\"unlimited\":false}")
            && info.contains("\"plan_type\":\"plus\"")
            && info.contains("\"timestamp\":\"2026-12-11T14:22:42.000Z\""),
        "{dump}"
    );

    append(record(92));
    real.cx.simulate_input("two");
    real.cx.simulate_keystrokes("enter");
    real.until(&["turn=working"]);
    real.open("second");
    let dump = real.until(&["label=\"5h 92%"]);
    let second = [
        "--- limits level=high label=\"5h 92% \u{b7} resets 3h\"".to_string(),
        format!("--- limit window=primary minutes=300 percent=92 resets={five} status=allowed shown"),
        format!("--- limit window=secondary minutes=10080 percent=81 resets={week} status=allowed"),
    ];
    assert_eq!(lines(&dump, "--- limit"), second, "{dump}");
    assert_eq!(real.prompts_sent(), ["one", "two"]);
    real.stop();
}

/// OpenSpec change `agents-usage-copilot`, task 4.3: an agent named
/// `Copilot`, its home (`HOME`, `USERPROFILE`) in the test's folder, and
/// its `events.jsonl` written there with two usage records before the
/// first prompt's answer: the core sums them at the turn's end, and the
/// zone's button reads the credits, with no usage, as the `--- usage`
/// line says; the `--- session-info` line holds the sums as read. A second
/// turn's record moves the credits.
#[test]
fn copilot_credits_show_in_the_cost_row() {
    let Some(core) = RealCore::new("copilot-credits") else {
        return;
    };
    let files = Files { work: core.work().to_path_buf() };
    let home = files.work.join("home");
    let script = core.agent_script(&[
        format!("record {}", files.received().display()),
        "expect initialize".into(),
        r#"respond {"protocolVersion":1,"agentInfo":{"name":"Copilot","title":"Copilot","version":"1.0.124"}}"#.into(),
        "expect session/new".into(),
        r#"respond {"sessionId":"s1"}"#.into(),
        "expect session/prompt".into(),
        wait_file(&files.gate("first")),
        says("one done"),
        stop("end_turn"),
        "expect session/prompt".into(),
        wait_file(&files.gate("second")),
        says("two done"),
        stop("end_turn"),
        wait_file(&files.gate("never")),
    ]);
    let mut request = core.agent_request(&script);
    request.env.insert("HOME".into(), home.display().to_string());
    request.env.insert("USERPROFILE".into(), home.display().to_string());
    let mut real = Real::with_request(core, files, request, Some("one"), None);
    real.until_running();

    let dir = home.join(".copilot").join("session-state").join("s1");
    std::fs::create_dir_all(&dir).unwrap();
    let log = dir.join("events.jsonl");
    let record = |nano: u64, cost: &str| {
        format!(
            r#"{{"type":"session.usage_record","data":{{"usage":{{"model":"mai-code-2-flash","aiCreditsStatus":"complete","copilotUsage":{{"totalNanoAiu":{nano}}},"cost":{cost}}}}},"id":"x","timestamp":"2026-12-11T14:40:04.786Z"}}"#
        ) + "\n"
    };
    let append = |text: String| {
        use std::io::Write;
        let mut file = std::fs::OpenOptions::new().create(true).append(true).open(&log).unwrap();
        file.write_all(text.as_bytes()).unwrap();
    };
    append(record(500_000_000, "1.0") + &record(750_000_000, "0.33"));
    real.open("first");
    let dump = real.until(&[ENDED, "credits="]);
    assert_eq!(
        line(&dump, "--- usage "),
        Some("--- usage credits=1250000000 level=normal label=\"1.25 AI credits\""),
        "{dump}"
    );
    let info = line(&dump, "--- session-info ").unwrap_or_default();
    assert!(
        info.contains("files={\"copilot\":{\"cost\":1.33,\"credits_nano\":1250000000,\"model\":\"mai-code-2-flash\",\"records\":2,\"status\":\"complete\",\"timestamp\":\"2026-12-11T14:40:04.786Z\"}}"),
        "{dump}"
    );

    append(record(250_000_000, "1.0"));
    real.cx.simulate_input("two");
    real.cx.simulate_keystrokes("enter");
    real.until(&["turn=working"]);
    real.open("second");
    let dump = real.until(&["credits=1500000000"]);
    assert_eq!(
        line(&dump, "--- usage "),
        Some("--- usage credits=1500000000 level=normal label=\"1.50 AI credits\""),
        "{dump}"
    );
    assert_eq!(real.prompts_sent(), ["one", "two"]);
    real.stop();
}
