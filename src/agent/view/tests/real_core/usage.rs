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
    let low = "--- usage used=29754 size=400000 percent=7 cost=0.25 currency=\"USD\" spent=unknown:USD:250000000 level=normal label=\"7% context\"";
    let high = "--- usage used=340000 size=400000 percent=85 cost=0.25 currency=\"USD\" spent=unknown:USD:250000000 level=high label=\"85% context\"";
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
    let overage = "overage=rejected using-overage=no overage-reason=\"org_level_disabled\" source=claude";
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

/// `seconds` since the epoch as RFC 3339 in UTC, as ACP's `resetsAt` is.
fn utc(seconds: u64) -> String {
    let (days, rest) = (seconds / 86_400, seconds % 86_400);
    // Days to a civil date (Howard Hinnant's algorithm).
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.000Z", rest / 3_600, rest % 3_600 / 60, rest % 60)
}

/// OpenSpec change `agents-quota-status`, task 5.1: a Claude offering its
/// quota, asked at its greeting, answers with its plan's two windows (the
/// weekly one `warning`), Fable's weekly window and extra usage with an
/// amount; under Sonnet the Context card shows the plan's windows, the
/// weekly one in the warning colour, then `Extra $12.40 / $50.00`, and not
/// Fable's; the dump's limits line says the source. A prompt the agent
/// refuses at the five-hour limit fails the turn in the zone's words.
#[test]
fn the_agents_quota_fills_the_context_card_and_a_refused_turn_says_so() {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let (five, week) = (now + 2 * 3_600 + 600, now + 3 * 86_400 + 3_600);
    let pools = serde_json::json!({"pools": [
        {"poolId": "plan", "label": "Plan usage", "state": "available", "meters": [
            {"meterId": "five_hour", "usedPercent": 10.9, "window": "PT5H", "resetsAt": utc(five), "status": "ok"},
            {"meterId": "seven_day", "usedPercent": 60, "window": "P7D", "resetsAt": utc(week), "status": "warning"}]},
        {"poolId": "seven_day_fable", "label": "Fable weekly", "state": "available", "meters": [
            {"meterId": "seven_day", "usedPercent": 12, "window": "P7D", "resetsAt": utc(week)}]},
        {"poolId": "extra_usage", "label": "Extra usage", "state": "available", "meters": [
            {"meterId": "spend", "used": 12.4, "limit": 50, "unit": "USD"}]},
    ]});
    let options = serde_json::json!([{"id": "model", "name": "Model", "category": "model", "type": "select",
        "currentValue": "claude-sonnet-5-5", "options": [{"value": "claude-sonnet-5-5", "name": "Sonnet"}]}]);
    let refusal = serde_json::json!({"poolId": "plan", "meterId": "five_hour", "resetsAt": utc(five)});
    let Some(mut real) = Real::new("quota", None, None, |files| {
        vec![
            format!("record {}", files.received().display()),
            "expect initialize".into(),
            r#"respond {"protocolVersion":1,"agentInfo":{"name":"@agentclientprotocol/claude-agent-acp","version":"0.118.1"},"agentCapabilities":{"quota":{}}}"#.into(),
            "expect session/new".into(),
            format!("respond {}", serde_json::json!({"sessionId": "s1", "configOptions": options})),
            "expect quota/status".into(),
            format!("respond {pools}"),
            "expect session/prompt".into(),
            wait_file(&files.gate("refuse")),
            format!(r#"respond-error -32003 "Usage limit reached" {refusal}"#),
            wait_file(&files.gate("never")),
        ]
    }) else {
        return;
    };
    let dump = real.until(&[READY, "--- limits ", "source=quota"]);
    let limits = lines(&dump, "--- limit");
    assert!(limits[0].starts_with("--- limits level=high label=\"Week 60% \u{b7} resets 3d\" source=quota observed="), "{dump}");
    assert!(limits[0].ends_with(" pools=[plan:available:2,seven_day_fable:available:1,extra_usage:available:1]"), "{dump}");
    assert_eq!(
        limits[1..],
        [
            format!("--- limit window=5h percent=10 resets={five} status=allowed"),
            format!("--- limit window=Week percent=60 resets={week} status=warning shown"),
        ],
        "{dump}"
    );
    let view = real.view.clone();
    let card = real.cx.update(|_, cx| {
        let agent = view.read(cx).agent.read(cx);
        agent.model().context(wall_now()).map(context_values_of)
    });
    let sections: Vec<(String, String, bool)> = card
        .expect("a Context")
        .limits
        .into_iter()
        .map(|limit| (limit.name.to_string(), limit.label.to_string(), limit.warning))
        .collect();
    assert_eq!(
        sections,
        [
            ("5h".to_string(), "10% \u{b7} resets 2h".to_string(), false),
            ("Week".to_string(), "60% \u{b7} resets 3d".to_string(), true),
            ("Extra".to_string(), "$12.40 / $50.00".to_string(), false),
        ]
    );

    // A second prompt waits behind the first; the refusal holds it, and its
    // drawn row says the limit and the time to its reset (review S1).
    real.cx.simulate_input("one");
    real.cx.simulate_keystrokes("enter");
    real.until(&[super::sessions::WORKING]);
    real.cx.simulate_input("two");
    real.cx.simulate_keystrokes("enter");
    real.until(&["--- queued waiting \"two\""]);
    real.open("refuse");
    let dump = real.until(&["turn=failed", "limit-failure=", "--- queued held reason=failed"]);
    assert!(dump.contains(" limit-failure=\"Usage limit reached (5h) \u{b7} resets 2h\""), "{dump}");
    let queued = real.cx.update(|_, cx| view.read(cx).prompt.read(cx).queued().cloned());
    let Some(Queued::Held { why, .. }) = queued else { panic!("a held row: {queued:?}") };
    assert_eq!(why, brindle_ui::HeldWhy::NotSent("Usage limit reached (5h) \u{b7} resets 2h".into()));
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
        "--- limits level=high label=\"Week 81% \u{b7} resets 2d\" source=codex".to_string(),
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
        "--- limits level=high label=\"5h 92% \u{b7} resets 3h\" source=codex".to_string(),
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

/// OpenSpec change `agents-usage-antigravity`, task 5.1: an agent named as
/// Antigravity run through a fake `agy` (a shell script, so a Linux case),
/// its model `gemini-3-pro`: a turn that ends while the zone is hidden
/// asks nothing; the zone shown, it asks, the core
/// runs `agy usage --json`, and the Context card shows the Gemini group's
/// windows by its label, not the other group's.
#[cfg(unix)]
#[test]
fn antigravitys_group_fills_the_context_card_once_shown_and_a_hidden_zone_asks_nothing() {
    use std::os::unix::fs::PermissionsExt as _;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let (five, week) = (now + 2 * 3_600 + 600, now + 3 * 86_400 + 3_600);
    let Some(core) = RealCore::new("agy") else {
        return;
    };
    let files = Files { work: core.work().to_path_buf() };
    let bucket = |id: &str, window: &str, remaining: f64, reset: u64| {
        serde_json::json!({"id": id, "name": id, "window": window, "remaining_fraction": remaining, "reset_time": utc(reset)})
    };
    let usage = serde_json::json!({"status": "SUCCESS", "command": {"name": "usage", "data": {"groups": [
        {"name": "Gemini Models", "buckets": [bucket("gemini-weekly", "weekly", 0.27, week), bucket("gemini-5h", "5h", 0.79, five)]},
        {"name": "Claude and GPT models", "buckets": [bucket("3p-weekly", "weekly", 0.5, week)]},
    ]}}});
    std::fs::write(files.work.join("usage.json"), usage.to_string()).unwrap();
    let bin = files.work.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let agy = bin.join("agy");
    let calls = files.work.join("calls");
    std::fs::write(
        &agy,
        format!(
            "#!/bin/sh\ncase \"$1\" in\nusage) echo \"$*\" >> '{}'; /bin/cat '{}'; exit 0;;\nesac\nexec '{}' \"$@\"\n",
            calls.display(),
            files.work.join("usage.json").display(),
            core.fake_agent().display(),
        ),
    )
    .unwrap();
    std::fs::set_permissions(&agy, std::fs::Permissions::from_mode(0o755)).unwrap();
    let options = serde_json::json!([{"id": "model", "name": "Model", "category": "model", "type": "select",
        "currentValue": "gemini-3-pro", "options": [{"value": "gemini-3-pro", "name": "Gemini 3 Pro"}]}]);
    let script = core.agent_script(&[
        format!("record {}", files.received().display()),
        "expect initialize".into(),
        r#"respond {"protocolVersion":1,"agentInfo":{"name":"Antigravity ACP Server","version":"1.0"}}"#.into(),
        "expect session/new".into(),
        format!("respond {}", serde_json::json!({"sessionId": "s1", "configOptions": options})),
        "expect session/prompt".into(),
        says("done"),
        stop("end_turn"),
        wait_file(&files.gate("never")),
    ]);
    let mut request = core.agent_request(&script);
    request.command = agy.display().to_string();
    request.env.insert("PATH".into(), format!("{}:/usr/bin:/bin", bin.display()));
    let mut real = Real::with_request(core, files, request, Some("hi"), None);
    real.until_running();
    real.until(&[ENDED]);
    let agent = real.agent.clone();
    assert!(!real.cx.update(|_, cx| agent.read(cx).quota_asked()), "a hidden zone asks nothing");
    assert!(!calls.exists(), "nothing ran");

    // Its workspace says it shows (`Workspace::follow_shown_zones`, whose
    // window test is `an_antigravity_zone_asks_while_its_tab_is_shown`).
    real.cx.update(|_, cx| agent.update(cx, |agent, cx| agent.set_shown(true, crate::agent::view::wall_now(), cx)));
    real.cx.run_until_parked();
    real.until(&["source=quota"]);
    let view = real.view.clone();
    let card = real.cx.update(|_, cx| view.read(cx).agent.read(cx).model().context(wall_now()).map(context_values_of));
    let sections: Vec<(String, String)> =
        card.expect("a Context").limits.into_iter().map(|limit| (limit.name.to_string(), limit.label.to_string())).collect();
    assert_eq!(
        sections,
        [
            ("Gemini Models Week".to_string(), "73% \u{b7} resets 3d".to_string()),
            ("Gemini Models 5h".to_string(), "21% \u{b7} resets 2h".to_string()),
        ]
    );
    assert_eq!(std::fs::read_to_string(&calls).unwrap(), "usage --json\n");
    real.stop();
}
