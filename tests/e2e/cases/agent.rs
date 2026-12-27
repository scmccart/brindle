//! Agent tabs (OpenSpec change `agents-profiles`): each case plays an agent
//! with the fake ACP agent (`Case::needs_fake_agent`), from a script it
//! writes into its case directory.

use std::path::{Path, PathBuf};

use super::instance::Launcher;
use crate::brindle::{Run, Stdin};
use crate::{Ctx, Outcome, Result, ensure};

/// What a turn's answer says.
pub(super) const HELLO: &str = "Hello!";

/// The fake agent's script for one agent that is ready at once and
/// answers its first prompt with [`HELLO`], recording what it was sent in
/// `received.jsonl`, then idles until its session ends.
fn hello_script(received: &Path) -> String {
    [
        format!("record {}", received.display()),
        "expect initialize".into(),
        r#"respond {"protocolVersion":1,"agentInfo":{"name":"Fake Agent","version":"1.0"}}"#.into(),
        "expect session/new".into(),
        r#"respond {"sessionId":"s1"}"#.into(),
        "expect session/prompt".into(),
        says(HELLO),
        r#"respond {"stopReason":"end_turn"}"#.into(),
    ]
    .join("\n")
        + "\n"
}

/// An agent profile `Fake` running the fake agent on `script`, as TOML to
/// add to the test config. Brindle's tools are off (`brindle_tools`): on,
/// a fake agent that never starts the server gets a hidden notice, which
/// counts in the dump and takes an entry number. `agent-send-files` turns
/// them on.
fn fake_profile(ctx: &Ctx, script: &Path) -> String {
    format!(
        "\n[[profiles]]\nname = \"Fake\"\ntype = \"agent\"\ncommand = '{}'\nargs = ['{}']\nbrindle_tools = false\n",
        ctx.fake_agent.display(),
        script.display()
    )
}

/// [`fake_profile`] with `share_process = false` (OpenSpec change
/// `agents-shared-process`, task 6.3): each zone, and each launch's,
/// runs its own fake agent. A case about one zone whose one-session script
/// a second zone or a following launch would find used up (a launch soon
/// after another joins the agent process the first left warm) runs alone.
pub(super) fn alone(profile: String) -> String {
    profile + "share_process = false\n"
}

/// Writes [`hello_script`] into the case directory: the `Fake` profile's
/// TOML, and where the agent records what it was sent.
pub(super) fn hello_agent(ctx: &Ctx) -> Result<(String, PathBuf)> {
    let (script, received) = (ctx.dir.join("agent.script"), ctx.dir.join("received.jsonl"));
    std::fs::write(&script, hello_script(&received)).map_err(|e| format!("writing the script: {e}"))?;
    Ok((fake_profile(ctx, &script), received))
}

/// The waits for the answer to the first prompt.
pub(super) fn answered() -> String {
    format!("agent {HELLO:?}")
}

/// A `send` step streaming `text` into the agent's message.
pub(super) fn says(text: &str) -> String {
    let text = text.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n").replace('\t', "\\t");
    format!(
        r#"send {{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"s1","update":{{"sessionUpdate":"agent_message_chunk","content":{{"type":"text","text":"{text}"}}}}}}}}"#
    )
}

/// A fake agent's script, built step by step and written into the case
/// directory.
pub(super) struct Script(pub(super) Vec<String>);

impl Script {
    /// An agent that records what it is sent in `received`, names itself
    /// `Fake Agent` and is ready at once.
    pub(super) fn ready(received: &Path) -> Self {
        Script(vec![
            format!("record {}", received.display()),
            "expect initialize".into(),
            r#"respond {"protocolVersion":1,"agentInfo":{"name":"Fake Agent","version":"1.0"}}"#.into(),
            "expect session/new".into(),
            r#"respond {"sessionId":"s1"}"#.into(),
        ])
    }

    pub(super) fn step(mut self, step: impl Into<String>) -> Self {
        self.0.push(step.into());
        self
    }

    /// An agent as [`Script::ready`] whose `initialize` offers
    /// `capabilities` (its `agentCapabilities`, [`RESUME`] or another), so
    /// its conversation `s1` can be continued unless it offers [`NEITHER`].
    fn offering(received: &Path, capabilities: &str) -> Self {
        Script::initialized(received, capabilities).step("expect session/new").step(r#"respond {"sessionId":"s1"}"#)
    }

    /// An agent that records what it is sent in `received` and answers
    /// `initialize` offering `capabilities`; the case adds the rest (a
    /// continue's `session/resume` or `session/load`).
    pub(super) fn initialized(received: &Path, capabilities: &str) -> Self {
        Script(vec![
            format!("record {}", received.display()),
            "expect initialize".into(),
            format!(
                r#"respond {{"protocolVersion":1,"agentInfo":{{"name":"Fake Agent","version":"1.0"}},"agentCapabilities":{capabilities}}}"#
            ),
        ])
    }

    /// Writes the script as `NAME.script` in the case directory.
    pub(super) fn write(self, ctx: &Ctx, name: &str) -> Result<PathBuf> {
        let path = ctx.dir.join(format!("{name}.script"));
        std::fs::write(&path, self.0.join("\n") + "\n").map_err(|e| format!("writing {}: {e}", path.display()))?;
        Ok(path)
    }

    /// Writes the script as `NAME.script` in the case directory and
    /// returns the `Fake` profile running it.
    pub(super) fn profile(self, ctx: &Ctx, name: &str) -> Result<String> {
        Ok(fake_profile(ctx, &self.write(ctx, name)?))
    }

    /// [`Script::profile`] running [`alone`].
    pub(super) fn alone_profile(self, ctx: &Ctx, name: &str) -> Result<String> {
        self.profile(ctx, name).map(alone)
    }
}

/// A file in the case directory a fake agent's `wait-file` waits for,
/// which the case creates; it is never created when it holds a turn for
/// the whole run.
pub(super) fn gate(ctx: &Ctx, name: &str) -> PathBuf {
    ctx.dir.join(name)
}

/// What `--wait-for` waits for until the agent is ready.
pub(super) const READY: &str = "state=ready";

/// `brindle agent Fake -p -` reads its first prompt from standard input,
/// a file or a pipe, one trailing line break dropped, and sends it once
/// the agent is ready. (Over 256 KiB, empty and not UTF-8 are usage errors
/// before any window: `tests/cli.rs`'s
/// `a_prompt_from_standard_input_is_refused_when_long_empty_or_not_utf8`.)
pub fn prompt_stdin(ctx: &Ctx) -> Result<Outcome> {
    // Each run's agent is its own: the second launch's would join the
    // first's, left warm, whose script is used up.
    let profile = alone(hello_agent(ctx)?.0);
    let file = ctx.dir.join("prompt.txt");
    std::fs::write(&file, "from a file\n").map_err(|e| format!("writing {}: {e}", file.display()))?;
    for (label, stdin, text) in [
        ("file", Stdin::File(file.clone()), "from a file"),
        ("pipe", Stdin::Pipe(b"from a pipe\r\n".to_vec()), "from a pipe"),
    ] {
        let out = Run::new(ctx, label)
            .config(&profile)
            .agent("Fake")
            .first_prompt("-")
            .stdin(stdin)
            .dump_when(&answered())
            .dump_at(5.0)
            .run()?;
        ensure!(out.dump.wait_timeouts.is_empty(), "{label}: waits that gave up: {:?}", out.dump.wait_timeouts);
        let user = format!("user {text:?}");
        ensure!(out.dump.agent_entries() == [user.as_str(), "agent \"Hello!\""], "{label}: entries {:?}", out.dump.agent);
    }
    Ok(Outcome::Pass)
}

/// The seen rule on the tab's dot: after a turn that ended normally the
/// agent tab's face shows the green dot (seen from a Shell tab opened in
/// front of it, so the strip can be found from its grid); typing a key into
/// the prompt input first leaves no dot.
pub fn seen(ctx: &Ctx) -> Result<Outcome> {
    use super::tabs::{FACE_HEIGHT, FACE_LEFT, FACE_TOP, Strip};
    use crate::brindle::theme;
    // Each run's agent is its own, as in `prompt_stdin`.
    let profile = alone(hello_agent(ctx)?.0);
    let green = theme::ANSI[2];
    for (label, typed) in [("done", false), ("seen", true)] {
        let mut run = Run::new(ctx, label).config(&profile).agent("Fake").first_prompt("hi").wait_for(&answered());
        if typed {
            run = run.send("x");
        }
        let out = run.action("new_tab").capture_at(7.0).dump_at(7.5).run()?;
        ensure!(out.dump.wait_timeouts.is_empty(), "{label}: waits that gave up: {:?}", out.dump.wait_timeouts);
        ensure!(out.dump.tabs.len() == 2 && out.dump.tabs[1].1, "{label}: the Shell tab in front: {:?}", out.dump.tabs);
        let image = out.image.as_ref().ok_or("no capture")?;
        let strip = Strip::locate(&out, image)?;
        let scale = out.dump.grid()?.scale;
        let lead = strip.rect(FACE_LEFT + 8.0, FACE_TOP + 8.0, 14.0, FACE_HEIGHT - 16.0);
        if typed {
            image.expect_none("seen: no dot on the agent tab", lead, green)?;
        } else {
            image.expect("done: the green dot on the agent tab", lead, green, (10.0 * scale * scale) as usize)?;
        }
    }
    Ok(Outcome::Pass)
}

/// `brindle agent Fake -p hi` opens an agent tab that sends `hi` once the
/// agent is ready; the answer follows it. A relaunch restores the tab on
/// the same session, showing the turn, and sends nothing again.
// Holds the join for: agent-copy (docs/reference/e2e-audit-ledger.md).
pub fn first_prompt(ctx: &Ctx) -> Result<Outcome> {
    let (profile, _) = hello_agent(ctx)?;
    let out = Run::new(ctx, "first")
        .config(&profile)
        .agent("Fake")
        .first_prompt("hi")
        .keep_detached()
        .dump_when(&answered())
        .dump_at(4.0)
        .run()?;
    ensure!(out.dump.wait_timeouts.is_empty(), "waits that gave up: {:?}", out.dump.wait_timeouts);
    ensure!(out.dump.agent_entries() == ["user \"hi\"", "agent \"Hello!\""], "entries: {:?}", out.dump.agent);
    ensure!(out.dump.agent_field("state") == Some("ready"), "agent: {:?}", out.dump.agent);
    ensure!(out.dump.tabs == [("Fake".to_string(), true)], "tabs: {:?}", out.dump.tabs);

    let out = Run::new(ctx, "relaunch").config(&profile).restore().dump_when(&answered()).dump_when("session=open").dump_at(4.0).run()?;
    ensure!(out.dump.wait_timeouts.is_empty(), "waits that gave up: {:?}", out.dump.wait_timeouts);
    ensure!(
        out.dump.agent_entries() == ["user \"hi\"", "agent \"Hello!\""],
        "the restored conversation, with the first prompt sent once: {:?}",
        out.dump.agent
    );
    ensure!(out.dump.agent_field("session") == Some("open"), "agent: {:?}", out.dump.agent);
    Ok(Outcome::Pass)
}

/// `brindle agent Fake -p hi`, run from another directory beside a running
/// Brindle, is handed to it: its window gains an active agent tab whose
/// agent starts in the launching command's directory and is sent `hi`.
// Holds the join for: agent-launch-kinds's handed runs (docs/reference/e2e-audit-ledger.md).
pub fn handoff(ctx: &Ctx) -> Result<Outcome> {
    let (profile, received) = hello_agent(ctx)?;
    let elsewhere = ctx.dir.join("elsewhere");
    std::fs::create_dir_all(&elsewhere).map_err(|e| e.to_string())?;
    let (launcher, cwd) = (Launcher::of(ctx), elsewhere.clone());
    let out = Run::new(ctx, "run")
        .config(&profile)
        .call_at(2.0, move |_| launcher.launch(&cwd, &["agent", "Fake", "-p", "hi"]))
        .wait_for(&answered())
        .dump_at(6.0)
        .run()?;
    ensure!(out.dump.wait_timeouts.is_empty(), "waits that gave up: {:?}", out.dump.wait_timeouts);
    ensure!(out.dump.tabs.len() == 2 && out.dump.tabs[1].1, "tabs: {:?}", out.dump.tabs);
    ensure!(out.dump.agent_entries() == ["user \"hi\"", "agent \"Hello!\""], "entries: {:?}", out.dump.agent);
    let sent = std::fs::read_to_string(&received).map_err(|e| format!("reading {}: {e}", received.display()))?;
    let new = sent.lines().find(|line| line.contains("\"session/new\"")).ok_or_else(|| format!("no session/new: {sent:?}"))?;
    let dir = format!("\"cwd\":\"{}\"", elsewhere.display());
    ensure!(new.contains(&dir), "the agent didn't start in {}: {new}", elsewhere.display());
    Ok(Outcome::Pass)
}

/// A `send` step of a `session/update` whose `update` is `update` (JSON).
fn update(update: &str) -> String {
    format!(r#"send {{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"s1","update":{update}}}}}"#)
}

/// A `send` step of a permission request with the JSON-RPC id `id` about
/// tool call `call_1`, offering `allow-once` and `reject-once`.
pub(super) fn ask(id: &str) -> String {
    ask_about(id, "Write a file")
}

/// [`ask`] with the tool call titled `title`.
fn ask_about(id: &str, title: &str) -> String {
    format!(
        r#"send {{"jsonrpc":"2.0","id":"{id}","method":"session/request_permission","params":{{"sessionId":"s1","toolCall":{{"toolCallId":"call_1","title":"{title}"}},"options":[{{"optionId":"allow-once","name":"Allow","kind":"allow_once"}},{{"optionId":"reject-once","name":"Reject","kind":"reject_once"}}]}}}}"#
    )
}

/// A `respond` step ending the prompt's turn with `stop`.
pub(super) fn stop(stop: &str) -> String {
    format!(r#"respond {{"stopReason":"{stop}"}}"#)
}

/// The prompts' texts the agent was sent, in order, from its record.
pub(super) fn prompts_sent(received: &Path) -> Result<Vec<String>> {
    let text = std::fs::read_to_string(received).map_err(|e| format!("reading {}: {e}", received.display()))?;
    let mut prompts = Vec::new();
    for line in text.lines() {
        let value: serde_json::Value = serde_json::from_str(line).map_err(|e| format!("{line}: {e}"))?;
        if value["method"] == "session/prompt" {
            let blocks = value["params"]["prompt"].as_array().cloned().unwrap_or_default();
            prompts.push(blocks.iter().filter_map(|b| b["text"].as_str()).collect::<String>());
        }
    }
    Ok(prompts)
}

/// The dump's agent lines start with `prefix`, one of them.
pub(super) fn agent_has(out: &crate::brindle::Output, prefix: &str) -> Result {
    ensure!(out.dump.agent.iter().any(|line| line.starts_with(prefix)), "no `--- {prefix}…` in {:?}", out.dump.agent);
    Ok(())
}

/// No `--wait-for` gave up or was still waiting at the dump, and every
/// step had started: a dump taken before the case's last steps checks a
/// state they never reached.
pub(super) fn waited(out: &crate::brindle::Output) -> Result {
    ensure!(out.dump.steps_unstarted == 0, "the dump came before {} of the steps", out.dump.steps_unstarted);
    ensure!(
        out.dump.wait_timeouts.is_empty() && out.dump.wait_pending.is_empty(),
        "waits that gave up: {:?}, still waiting: {:?}; agent {:?}",
        out.dump.wait_timeouts,
        out.dump.wait_pending,
        out.dump.agent
    );
    Ok(())
}

/// The zone set's `card` token for the `e2e` theme, an agent zone's agent
/// bubble and an answered permission: `BACKGROUND` (the theme's own,
/// `Theme::zone_tokens`) mixed 4% towards the foreground.
const ZONE_CARD: crate::capture::Rgb = crate::capture::Rgb(0x17, 0x1b, 0x1f);

/// The zone set's `destructive_tint` for the `e2e` theme, a pending
/// permission's background: [`ZONE_CARD`] mixed the most, 12%, towards the
/// red (`RED`, 4.1:1 on the card, so `destructive` as it is), since the
/// foreground keeps 8.6:1 and the red 3.7:1 on it (`theme::destructive_tint`).
const ZONE_DESTRUCTIVE_TINT: crate::capture::Rgb = crate::capture::Rgb(0x2f, 0x1f, 0x23);

/// A pending permission is drawn as a risk (OpenSpec change
/// `agents-zone-attention`, decision 4), in pixels: its row has the zone
/// set's destructive tint behind its title and the allow button's
/// destructive fill (the `e2e` theme's red); once allowed (tab, tab,
/// enter: reject comes first) the row is a trace line with neither the
/// tint nor the card's colour behind it (OpenSpec change
/// `agents-ui-ai-elements`).
// Holds the join for: agent-permission-keys (docs/reference/e2e-audit-ledger.md).
pub fn permission_style(ctx: &Ctx) -> Result<Outcome> {
    use crate::brindle::theme;
    let profile = Script::ready(&ctx.dir.join("received.jsonl"))
        .step("expect session/prompt")
        .step(ask("p1"))
        .step(r#"expect-response "p1""#)
        .step(format!("wait-file {}", gate(ctx, "never").display()))
        .profile(ctx, "style")?;
    let started =
        |label| Run::new(ctx, label).config(&profile).agent("Fake").first_prompt("hi").wait_for("outcome=pending");

    let out = started("pending").capture_at(5.0).dump_at(5.5).run()?;
    waited(&out)?;
    let image = out.image.as_ref().ok_or("no capture")?;
    let scale = window_scale(image, theme::CHROME_BORDER)?;
    let zone = zone_inner(image, scale, [0.0, 0.0, 1.0, 1.0]);
    let area = scale * scale;
    // The title row is the zone's width less its paddings by some 30
    // logical pixels; the allow button about 60 by 28.
    let tint = image.count_near(zone, ZONE_DESTRUCTIVE_TINT, TOKEN_NEAR);
    ensure!(
        tint as f32 >= 2_000.0 * area,
        "the tint: {tint} pixels of {} in {zone:?}; found {}",
        ZONE_DESTRUCTIVE_TINT.hex(),
        image.summary(zone)
    );
    let fill = image.count_near(zone, theme::RED, TOKEN_NEAR);
    ensure!(
        fill as f32 >= 500.0 * area,
        "the allow button's fill: {fill} pixels of {} in {zone:?}; found {}",
        theme::RED.hex(),
        image.summary(zone)
    );

    let out = started("answered")
        .key("tab")
        .key("tab")
        .key("enter")
        .wait_for("outcome=selected:allow-once")
        .capture_at(7.0)
        .dump_at(7.5)
        .run()?;
    waited(&out)?;
    let image = out.image.as_ref().ok_or("no capture")?;
    let scale = window_scale(image, theme::CHROME_BORDER)?;
    let zone = zone_inner(image, scale, [0.0, 0.0, 1.0, 1.0]);
    // Antialiased red edges pass through the tint's colour; a row of it
    // doesn't.
    let tint = image.count_near(zone, ZONE_DESTRUCTIVE_TINT, TOKEN_NEAR);
    ensure!(
        (tint as f32) < 100.0 * scale * scale,
        "answered, {tint} pixels of the tint {} remain in {zone:?}; found {}",
        ZONE_DESTRUCTIVE_TINT.hex(),
        image.summary(zone)
    );
    // An answered request is a trace line on no surface
    // (`agents-ui-ai-elements`): no row of the card's colour either, in
    // the conversation above the prompt input.
    let conversation = zone_inner(image, scale, CONVERSATION);
    let card = image.count_near(conversation, ZONE_CARD, TOKEN_NEAR);
    ensure!(
        (card as f32) < 1_000.0 * scale * scale,
        "answered, {card} pixels of the card {} in {conversation:?}; found {}",
        ZONE_CARD.hex(),
        image.summary(conversation)
    );
    Ok(Outcome::Pass)
}

/// The conversation of a single agent zone in the default window, as
/// [`zone_inner`]'s fractions: the zone's top four fifths, above the prompt
/// input's frame (some 100 logical pixels high, on the input's own fill,
/// which the `e2e` theme's dark set draws near the card's colour). The
/// conversation is drawn from its bottom, just above the input.
const CONVERSATION: [f32; 4] = [0.0, 0.0, 1.0, 0.8];

/// The zone's parts in the `e2e` theme (OpenSpec change
/// `agents-ui-ai-elements`, task 5.3): the person's bubble on the zone
/// set's `muted`; the agent's reply on no surface (no card in the
/// conversation); a running tool line with no border round it; a failed
/// one in the destructive colour.
// Holds the join for: agent-tool-raw (docs/reference/e2e-audit-ledger.md).
pub fn ai_elements(ctx: &Ctx) -> Result<Outcome> {
    use crate::brindle::theme;
    let profile = Script::ready(&ctx.dir.join("received.jsonl"))
        .step("expect session/prompt")
        .step(says("Here is the plan for the change you asked about."))
        .step(tool_call("c1", "Read main.rs", "in_progress", "[]", ""))
        .step(tool_call("c2", "Run tests", "failed", "[]", ""))
        .step(format!("wait-file {}", gate(ctx, "never").display()))
        .profile(ctx, "elements")?;
    // No git badges: on the dock's one line they reach up into the
    // conversation's region, which is measured as a fraction of the zone.
    let out = Run::new(ctx, "run")
        .config(&profile)
        .agent("Fake")
        .no_git_row()
        .first_prompt("hi")
        .wait_for("status=failed")
        .capture_at(5.0)
        .dump_at(5.5)
        .run()?;
    waited(&out)?;
    tool_line(&out, 3, "tool call=\"c1\"")?;
    tool_line(&out, 3, "status=in_progress")?;
    tool_line(&out, 4, "status=failed")?;
    let image = out.image.as_ref().ok_or("no capture")?;
    let scale = window_scale(image, theme::CHROME_BORDER)?;
    let area = scale * scale;
    let conversation = zone_inner(image, scale, CONVERSATION);
    // `hi`'s bubble: some 30 by 30 logical pixels of `muted`, less its
    // text.
    let muted = image.count_near(conversation, theme::ZONE_MUTED, TOKEN_NEAR);
    ensure!(
        muted as f32 >= 500.0 * area,
        "the person's bubble: {muted} pixels of {} in {conversation:?}; found {}",
        theme::ZONE_MUTED.hex(),
        image.summary(conversation)
    );
    // The reply's line is the zone's width: a card behind it would be
    // thousands of pixels.
    let card = image.count_near(conversation, ZONE_CARD, TOKEN_NEAR);
    ensure!(
        (card as f32) < 1_000.0 * area,
        "a surface behind the reply: {card} pixels of the card {} in {conversation:?}; found {}",
        ZONE_CARD.hex(),
        image.summary(conversation)
    );
    // A bordered row would draw its outline, the zone's width twice; text's
    // antialiasing passes through the border's grey on a few pixels.
    let border = image.count_near(conversation, theme::CHROME_BORDER, TOKEN_NEAR);
    ensure!(
        (border as f32) < 300.0 * area,
        "a border round a tool line: {border} pixels of {} in {conversation:?}; found {}",
        theme::CHROME_BORDER.hex(),
        image.summary(conversation)
    );
    // The failed line's icon and title in the destructive colour (the
    // `e2e` theme's red, `destructive` as it is on the zone's background).
    // Its strokes are a pixel wide, so most of their pixels are blended
    // with the background: a dozen keep the red itself, and nothing else
    // in the conversation is red at all.
    let red = image.count_near(conversation, theme::RED, TOKEN_NEAR);
    ensure!(
        red as f32 >= 8.0 * area,
        "the failed line: {red} pixels of {} in {conversation:?}; found {}",
        theme::RED.hex(),
        image.summary(conversation)
    );
    Ok(Outcome::Pass)
}

/// A fenced Rust block in the `e2e` theme (OpenSpec change
/// `agents-code-highlighting`, task 5.3): once the dump says its highlight is
/// `done`, the capture holds the theme's keyword and string colours in the
/// code, and the identifiers and punctuation stay in the foreground.
pub fn code_highlight(ctx: &Ctx) -> Result<Outcome> {
    use crate::brindle::theme;
    let code = "```rust\nfn main() {\n    let greeting = \"hello\";\n    println!(\"{greeting}\");\n}\n```";
    let profile = Script::ready(&ctx.dir.join("received.jsonl"))
        .step("expect session/prompt")
        .step(says(code))
        .step(format!("wait-file {}", gate(ctx, "never").display()))
        .profile(ctx, "highlight")?;
    let out = Run::new(ctx, "run")
        .config(&profile)
        .agent("Fake")
        .first_prompt("hi")
        .wait_for("language=rust state=done")
        .capture_at(5.0)
        .dump_at(5.5)
        .run()?;
    waited(&out)?;
    let image = out.image.as_ref().ok_or("no capture")?;
    let scale = window_scale(image, theme::CHROME_BORDER)?;
    let area = scale * scale;
    let conversation = zone_inner(image, scale, CONVERSATION);
    // Text is drawn with subpixel antialiasing, whose colour fringes leave
    // few pixels of a stroke at its exact colour: a wider tolerance, still
    // far from the code fill and from the other colours.
    const TEXT_NEAR: u8 = 24;
    for (what, colour, least) in [
        ("keywords", theme::CODE_KEYWORD, 8.0),
        ("strings", theme::CODE_STRING, 8.0),
        ("identifiers and punctuation", theme::FOREGROUND, 8.0),
    ] {
        let found = image.count_near(conversation, colour, TEXT_NEAR);
        ensure!(
            found as f32 >= least * area,
            "the code's {what}: {found} pixels of {} in {conversation:?}; found {}",
            colour.hex(),
            image.summary(conversation)
        );
    }
    Ok(Outcome::Pass)
}

/// The steps of a long conversation's turn (OpenSpec change
/// `agents-log-paging` task 6.1): after the prompt, the conversation
/// titled `title` when there is one, then `entries` chunks alternating a
/// thought of `size` bytes and a short agent message, each a new entry, and
/// the turn's end. The thoughts carry the bytes, so a page holds many
/// entries but draws few lines (a closed thought is one row), and
/// shift-pageup reaches each page's top in a few presses.
fn long_turn(entries: usize, size: usize, title: Option<&str>) -> Vec<String> {
    let mut steps = vec!["expect session/prompt".to_string()];
    steps.extend(title.map(|title| titles(Some(title))));
    for n in 0..entries {
        steps.push(if n % 2 == 0 {
            let head = format!("thought {n} ");
            let text = head.clone() + &"lorem ipsum ".repeat(size.saturating_sub(head.len()) / 12);
            update(&format!(r#"{{"sessionUpdate":"agent_thought_chunk","content":{{"type":"text","text":"{text}"}}}}"#))
        } else {
            says(&format!("message {n}"))
        });
    }
    steps.push(stop("end_turn"));
    steps
}

/// The `Fake` profile whose agent answers the first prompt with
/// [`long_turn`], written as `NAME.script`.
fn long_conversation(ctx: &Ctx, name: &str, entries: usize, size: usize, title: Option<&str>) -> Result<String> {
    long_turn(entries, size, title)
        .into_iter()
        .fold(Script::ready(&ctx.dir.join(format!("{name}.jsonl"))), Script::step)
        .profile(ctx, name)
}

/// The long conversation of the `agent-earlier-*` cases: about 1 MiB in
/// 400 entries after the prompt, so an attach's 256 KiB page leaves most of
/// it to fetch.
const LONG_ENTRIES: u64 = 400;
const LONG_SIZE: usize = 5 * 1024;
const LONG_TITLE: &str = "A long conversation";

/// The shift-pageup presses that take the `agent-earlier-*` conversation
/// from its end to its start, fetching each page as its row shows: a page
/// draws about 100 one-row entries.
const PAGE_UPS: usize = 60;

/// [`long_turn`]'s steps: the chunks alternate, each kind's text where it
/// should be, the title first, and the turn ends.
pub fn self_test_long_turn() -> Result {
    let steps = long_turn(6, 200, Some("T"));
    ensure!(steps.len() == 1 + 1 + 6 + 1, "{} steps", steps.len());
    ensure!(steps[0] == "expect session/prompt" && steps[1].contains("session_info_update"), "{:?}", &steps[..2]);
    let chunks = &steps[2..8];
    for (n, step) in chunks.iter().enumerate() {
        let kind = if n % 2 == 0 { "agent_thought_chunk" } else { "agent_message_chunk" };
        ensure!(step.starts_with("send ") && step.contains(kind), "chunk {n}: {step}");
        let value: serde_json::Value = serde_json::from_str(&step[5..]).map_err(|e| format!("chunk {n}: {e}"))?;
        let text = value["params"]["update"]["content"]["text"].as_str().unwrap_or_default();
        ensure!(text.starts_with(&format!("{} {n}", if n % 2 == 0 { "thought" } else { "message" })), "chunk {n}: {text}");
        ensure!(n % 2 == 1 || (190..=200).contains(&text.len()), "thought {n} is {} bytes", text.len());
    }
    ensure!(steps[8] == stop("end_turn"), "{}", steps[8]);
    ensure!(long_turn(3, 10, None).len() == 1 + 3 + 1, "untitled");
    Ok(())
}

/// `n` shift-pageup presses.
fn page_ups(mut run: Run<'_>, n: usize) -> Run<'_> {
    for _ in 0..n {
        run = run.key("shift-pageup");
    }
    run
}

/// The ids of the dump's `--- entry` lines, in order.
fn entry_ids(out: &crate::brindle::Output) -> Vec<u64> {
    out.dump.agent.iter().filter_map(|line| line.strip_prefix("entry ")?.split(' ').next()?.parse().ok()).collect()
}

/// The `--- conversation` line's `earlier=` value.
fn earlier(out: &crate::brindle::Output) -> Option<&str> {
    let line = out.dump.agent.iter().find_map(|line| line.strip_prefix("conversation "))?;
    line.split(' ').find_map(|f| f.strip_prefix("earlier="))
}

/// The ids from `first` to the conversation's last entry, each once and
/// in order: the zone holds one stretch of it.
fn held_through_the_end(out: &crate::brindle::Output, first: u64) -> Result {
    let ids = entry_ids(out);
    let want: Vec<u64> = (first..=LONG_ENTRIES + 1).collect();
    ensure!(ids == want, "entry ids {:?}…{:?} ({} of them), not {first}..={}", ids.first(), ids.last(), ids.len(), LONG_ENTRIES + 1);
    Ok(())
}

/// Runs the long conversation's turn live and leaves it detached, its
/// tab recorded for the next run to restore.
fn long_turn_detached(ctx: &Ctx, profile: &str) -> Result {
    let out = Run::new(ctx, "live")
        .config(profile)
        .agent("Fake")
        .first_prompt("go")
        .keep_detached()
        .dump_when(ENDED)
        .dump_at(8.0)
        .run()?;
    waited(&out)?;
    ensure!(earlier(&out) == Some("none"), "a live zone holds the whole conversation: {:?}", out.dump.agent.last());
    held_through_the_end(&out, 1)
}

/// Scrolling an attached long conversation to its start (task 6.3):
/// shift-pageup reaches the Earlier row, each page goes in front, and the
/// zone ends up holding every entry with its parts, away from the end,
/// the motion clock stopped once nothing loads and nothing notified.
// Holds the join for: agent-tool-page and agent-earlier-reattach (docs/reference/e2e-audit-ledger.md).
pub fn earlier_scroll(ctx: &Ctx) -> Result<Outcome> {
    let profile = long_conversation(ctx, "long", LONG_ENTRIES as usize, LONG_SIZE, Some(LONG_TITLE))?;
    long_turn_detached(ctx, &profile)?;
    let log = ctx.dir.join("scroll.notify");
    let run = Run::new(ctx, "scroll")
        .config(&profile)
        .config("\n[notifications]\nwhen = \"always\"\n")
        .env("BRINDLE_NOTIFY_LOG", log.to_str().ok_or("the log's path isn't UTF-8")?)
        .restore()
        .step_interval(0.2)
        .wait_for(ENDED);
    let out = page_ups(run, PAGE_UPS).wait_for("earlier=none").dump_at(30.0).run()?;
    waited(&out)?;
    held_through_the_end(&out, 1)?;
    for entry in 2..=LONG_ENTRIES + 1 {
        ensure!(!out.dump.agent_blocks(entry).is_empty(), "entry {entry} has no parts");
    }
    agent_has(&out, "conversation entries=401 at=away earlier=none")?;
    ensure!(out.dump.motion.as_deref() == Some("stopped"), "motion {:?}", out.dump.motion);
    ensure!(notices(&log).is_empty(), "fetched pages notified: {:?}", notices(&log));
    Ok(Outcome::Pass)
}

/// What `--wait-for` waits for until a turn has ended normally.
pub(super) const ENDED: &str = "turn=ended:end_turn";

/// An agent profile `Fake` whose agent answers the first prompt with
/// `text`, in one chunk, and ends the turn; its script is `NAME.script`
/// and its record `NAME.jsonl`. Each launch's agent is its own
/// ([`alone`]): the cases that run it launch several times.
pub(super) fn answering(ctx: &Ctx, name: &str, text: &str) -> Result<String> {
    Script::ready(&ctx.dir.join(format!("{name}.jsonl")))
        .step("expect session/prompt")
        .step(says(text))
        .step(stop("end_turn"))
        .alone_profile(ctx, name)
}

/// A part as [`Dump::agent_blocks`](crate::brindle::Dump::agent_blocks)
/// gives it: `part=P kind=K "TEXT"`.
pub(super) fn part(part: usize, kind: &str, text: &str) -> String {
    format!("part={part} kind={kind} {text:?}")
}

/// Text the agent sends on the person's side mid-turn is relayed (OpenSpec
/// change `agents-ui-reference-gaps`, G18): after a tool call, the agent's
/// `user_message_chunk` dumps as `relayed after=N` nested under the call's
/// line, with its sheet closed, and no user entry of its own.
pub fn relayed(ctx: &Ctx) -> Result<Outcome> {
    let profile = Script::ready(&ctx.dir.join("relayed.jsonl"))
        .step("expect session/prompt")
        .step(update(r#"{"sessionUpdate":"tool_call","toolCallId":"c1","title":"Run ls","kind":"execute","status":"completed"}"#))
        .step(update(r#"{"sessionUpdate":"user_message_chunk","content":{"type":"text","text":"Keep going"}}"#))
        .step(says("Done."))
        .step(stop("end_turn"))
        .profile(ctx, "relayed")?;
    let out = Run::new(ctx, "run")
        .config(&profile)
        .agent("Fake")
        .first_prompt("go")
        .wait_for(ENDED)
        .dump_when("relayed after=")
        .dump_at(6.0)
        .run()?;
    waited(&out)?;
    let lines = &out.dump.agent;
    let line = lines.iter().find(|line| line.contains(" relayed ")).ok_or_else(|| format!("no relayed entry in {lines:?}"))?;
    ensure!(line.ends_with("relayed after=2 open=no \"Keep going\""), "the relayed entry: {line:?}");
    let users = lines.iter().filter(|line| line.contains(" user ")).count();
    ensure!(users == 1, "the relayed text became a user entry: {lines:?}");
    Ok(Outcome::Pass)
}

/// Two tool calls and the reply after them are a step group closed by the
/// reply (OpenSpec change `agents-tool-steps`, task 5.1): the dump's
/// `--- steps` line comes before the first call's entry, closed and
/// summed, and both calls are still listed.
pub fn steps(ctx: &Ctx) -> Result<Outcome> {
    let profile = Script::ready(&ctx.dir.join("steps.jsonl"))
        .step("expect session/prompt")
        .step(update(r#"{"sessionUpdate":"tool_call","toolCallId":"c1","title":"Read main.rs","kind":"read","status":"completed"}"#))
        .step(update(r#"{"sessionUpdate":"tool_call","toolCallId":"c2","title":"Run ls","kind":"execute","status":"failed"}"#))
        .step(says("Done."))
        .step(stop("end_turn"))
        .profile(ctx, "steps")?;
    let out = Run::new(ctx, "run")
        .config(&profile)
        .agent("Fake")
        .first_prompt("go")
        .wait_for(ENDED)
        .dump_when("steps key=")
        .dump_at(6.0)
        .run()?;
    waited(&out)?;
    let lines = &out.dump.agent;
    let at = lines.iter().position(|line| line.contains("steps key=")).ok_or_else(|| format!("no steps line in {lines:?}"))?;
    ensure!(
        lines[at].ends_with("steps key=2 open=false title=\"Took 2 steps, 1 failed\""),
        "the group's line: {:?}",
        lines[at]
    );
    ensure!(lines.get(at + 1).is_some_and(|line| line.contains("entry 2 tool")), "the first call follows it: {lines:?}");
    ensure!(lines.iter().any(|line| line.contains("entry 3 tool")), "the second call is listed: {lines:?}");
    Ok(Outcome::Pass)
}

/// A `resource_link` in an agent's message is a citation (OpenSpec change
/// `agents-ui-reference-gaps`, decision 3): it dumps as a `--- citation`
/// line labelled by its host, acting as a link, and the message's text
/// holds no `[link]` stand-in.
pub fn citation(ctx: &Ctx) -> Result<Outcome> {
    let profile = Script::ready(&ctx.dir.join("citation.jsonl"))
        .step("expect session/prompt")
        .step(says("See the docs."))
        .step(update(
            r#"{"sessionUpdate":"agent_message_chunk","content":{"type":"resource_link","uri":"https://docs.rs/gpui","name":"gpui","title":"gpui docs"}}"#,
        ))
        .step(stop("end_turn"))
        .profile(ctx, "citation")?;
    let out = Run::new(ctx, "run")
        .config(&profile)
        .agent("Fake")
        .first_prompt("cite")
        .wait_for(ENDED)
        .dump_when("citation entry=")
        .dump_at(6.0)
        .run()?;
    waited(&out)?;
    let lines = &out.dump.agent;
    let cited = ["part=0 target=\"https://docs.rs/gpui\" text=\"docs.rs\" title=\"gpui docs\" action=open"];
    ensure!(out.dump.agent_citations(2) == cited, "entry 2's citations {:?}", out.dump.agent_citations(2));
    ensure!(!lines.iter().any(|line| line.contains("[link]")), "a `[link]` stand-in in {lines:?}");
    Ok(Outcome::Pass)
}

/// An agent zone's rem in the test config, in logical pixels: the default
/// font size, which the zone draws its components in.
const ZONE_REM: f32 = 14.0;

/// `agent-markdown-layout`'s paragraph: longer than the zone is wide.
const LONG_PARAGRAPH: &str = "This paragraph is much longer than the zone is wide, so it wraps over several lines \
    inside the bubble rather than widening it past the short line above, and the bubble's right edge stays \
    straight from that short line down to the code block under it, as one bubble across the conversation's \
    width should, however long each of its parts happens to be.";

/// A message's parts fill the row and a code block's label is one line
/// (OpenSpec changes `agents-markdown-layout-fixes` and
/// `agents-ui-ai-elements`, whose agent messages are on no surface): the
/// agent answers `Hi.`, a paragraph longer than the zone and a `rust`
/// block; in the capture, the code block's right border is at one column
/// on every row its left border spans, each one `px_3` inside the card's
/// content edges, with nothing of the border's colour right of it, and its
/// code starts less than a two-line label's header (`pt-3`, two label
/// lines, `pt-2`) below its top border.
pub fn markdown_layout(ctx: &Ctx) -> Result<Outcome> {
    use crate::brindle::theme;
    let answer = format!("Hi.\n\n{LONG_PARAGRAPH}\n\n```rust\nlet x = 1;\n```\n");
    let profile = answering(ctx, "layout", &answer)?;
    let out = Run::new(ctx, "run")
        .config(&profile)
        .agent("Fake")
        .first_prompt("hi")
        .wait_for(ENDED)
        .capture_at(6.0)
        .dump_at(6.5)
        .run()?;
    waited(&out)?;
    let parts = [part(0, "paragraph", "Hi."), part(1, "paragraph", LONG_PARAGRAPH), part(2, "code:rust", "let x = 1;\n")];
    ensure!(out.dump.agent_blocks(2) == parts, "the message's parts {:#?}", out.dump.agent_blocks(2));
    let image = out.image.as_ref().ok_or("no capture")?;
    // The zone's rem is its font size, the default 14px; the label is
    // 0.75rem at gpui's default line height (the golden ratio).
    // The zone is drawn in the `e2e` theme's zone set: its border (and
    // `input`) is the window's, and the block is filled with `input` at
    // 30% over the theme's own background.
    let layout = measure_layout(image, theme::CHROME_BORDER, theme::ZONE_CODE_FILL, ZONE_REM)?;
    let label_line = 0.75 * ZONE_REM * 1.618 * layout.scale;
    let two_line_header = (0.75 + 0.5) * ZONE_REM * layout.scale + 2.0 * label_line;
    ensure!(
        (layout.header as f32) < two_line_header,
        "the code block's code starts {} px under its top border, as a two-line label's would ({two_line_header:.1} px): {layout:?}",
        layout.header
    );
    Ok(Outcome::Pass)
}

/// What [`markdown_layout`] reads from a capture of one agent zone, in
/// device pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Layout {
    /// Device pixels per logical one, from the gap right of the card.
    scale: f32,
    /// The card's content edges: the ends of its left and right borders.
    content: (u32, u32),
    /// The code block's rows: its left border's run down the column `px_3`
    /// inside the card, between its rounded corners.
    rows: (u32, u32),
    /// The column of the code block's right border on every one of `rows`.
    right: u32,
    /// A code block's header: from the end of its top border to the first
    /// row of its code's ink.
    header: u32,
}

/// The conversation scrollbar's gutter in rems (Scroll Area's `w-2.5`,
/// OpenSpec change `agents-ui-reference-gaps` decision 9).
const SCROLLBAR_GUTTER: f32 = 0.625;

/// Measures an agent zone's capture for [`markdown_layout`], in the
/// border colour `border` and the block's fill colour `fill`, with the
/// zone's rem `rem` logical pixels (its font size).
///
/// The card's borders are the first and last runs of `border` along the
/// middle row, and the scale is the gap right of the card over
/// `ZONE_GAP`. The code block's left border is the topmost run of `border`
/// down the column `px_3` (0.75rem) inside the card (give or take a pixel)
/// with a `fill` run down the column inside it by 6px (past its rounded
/// corner, short of the label's `pl_4`): the prompt input below is bordered
/// too. Its right border must be one run over the same rows, `px_3` and the
/// scrollbar's gutter ([`SCROLLBAR_GUTTER`]) inside the card's right edge
/// (give or take a pixel), with no `border` right of
/// it on those rows. Its header runs from the last `border` run above the
/// longest `fill` run down that inner column to the last run of rows with
/// ink (pixels other than `fill`) over the rem from its text's `pl_4`, the
/// code's line, after the label's.
pub(super) fn measure_layout(
    image: &crate::capture::Image,
    border: crate::capture::Rgb,
    fill: crate::capture::Rgb,
    rem: f32,
) -> Result<Layout> {
    const NEAR: u8 = 2;
    // Text's antialiased edges are ink too; the fill's own pixels are
    // within `NEAR` of it.
    const INK_NEAR: u8 = 8;
    let px_3 = 0.75 * rem;
    let longest = |runs: Vec<(u32, u32)>| runs.into_iter().max_by_key(|&(a, b)| b - a);
    let mid = image.height / 2;
    let card = image.runs_in_row(mid, (0, image.width), border, NEAR);
    let (Some(&(_, left)), Some(&(right_border, after))) = (card.first(), card.last()) else {
        return Err(format!("no card border along row {mid}: {card:?}"));
    };
    ensure!(left < right_border, "one border run along row {mid}: {card:?}");
    let scale = (image.width - after) as f32 / super::ZONE_GAP;
    ensure!(scale > 0.0, "no gap right of the card (it ends at {after} of {})", image.width);
    let dev = |v: f32| (v * scale).round() as u32;
    let near = |x: u32| x.saturating_sub(1)..=x + 1;

    let at = left + dev(px_3);
    // The block's border, then 6px.
    let column = at + dev(1.0 + 6.0);
    let has_surface = |rows: (u32, u32)| !image.runs_in_column(column, rows, fill, NEAR).is_empty();
    let rows = near(at)
        .filter_map(|x| {
            image
                .runs_in_column(x, (0, image.height), border, NEAR)
                .into_iter()
                .filter(|&(a, b)| b - a > dev(20.0) && has_surface((a, b)))
                .min_by_key(|&(a, _)| a)
        })
        .min_by_key(|&(a, b)| (a, u32::MAX - (b - a)))
        .ok_or_else(|| format!("no code block border down the columns round {at}"))?;

    // The conversation's scrollbar keeps its gutter (`w-2.5`) at the end
    // of the items whether or not its thumb shows.
    let expected = right_border - dev(px_3) - dev(SCROLLBAR_GUTTER * rem) - dev(1.0);
    let right = near(expected)
        .find(|&x| match image.runs_in_column(x, rows, border, NEAR)[..] {
            [(a, b)] => a <= rows.0 + 1 && b + 1 >= rows.1,
            _ => false,
        })
        .ok_or_else(|| {
            let found: Vec<_> = near(expected).map(|x| (x, image.runs_in_column(x, rows, border, NEAR))).collect();
            format!("the code block's right border isn't one run over its rows {rows:?} round column {expected}: {found:?}")
        })?;
    for y in rows.0..rows.1 {
        let past = image.runs_in_row(y, (right + 2, right_border), border, NEAR);
        ensure!(past.is_empty(), "row {y} has the border's colour right of the code block (column {right}): {past:?}");
    }

    let surface = longest(image.runs_in_column(column, (0, rows.1), fill, NEAR))
        .ok_or_else(|| format!("no code block fill down column {column} over {rows:?}"))?;
    let top = image
        .runs_in_column(column, (0, surface.0), border, NEAR)
        .last()
        .copied()
        .ok_or_else(|| format!("no code block border above its fill {surface:?} down column {column}"))?;
    // The rows with ink (anything but the fill) over the first rem of the
    // text column: the label's, then the code's last.
    let text = at + dev(1.0 + rem);
    let ink = |y: u32| (text..text + dev(rem)).any(|x| !image.pixel(x, y).near(fill, INK_NEAR));
    let mut runs: Vec<(u32, u32)> = Vec::new();
    for y in top.1..surface.1 {
        match runs.last_mut() {
            Some(run) if ink(y) && run.1 == y => run.1 = y + 1,
            _ if ink(y) => runs.push((y, y + 1)),
            _ => {}
        }
    }
    let [_label, .., code] = runs[..] else {
        return Err(format!("not a label and a code line down columns {text}.. over {top:?}..{surface:?}: {runs:?}"));
    };
    Ok(Layout { scale, content: (left, right_border), rows, right, header: code.0 - top.1 })
}

/// [`measure_layout`] on painted captures: a code block filling the row
/// above a bordered prompt input, and a jagged one.
pub fn self_test_layout() -> Result {
    use crate::capture::{Image, Rgb};
    const BG: Rgb = Rgb(0x10, 0x14, 0x18);
    const GAP: Rgb = Rgb(0x0a, 0x0d, 0x10);
    const LINE: Rgb = Rgb(0x25, 0x29, 0x2c);
    const FILL: Rgb = Rgb(0x16, 0x1a, 0x1e);
    const INK: Rgb = Rgb(0xc0, 0xc0, 0xc0);
    // A 200 × 120 window: the card's borders at columns 6 and 193 (a 6px
    // gap each side); a code block's side borders at 19 and 170 (the
    // scrollbar's 10px gutter right of it) over rows 52..100, its top
    // border at row 50 over columns 22..168 (its rounded corners left
    // out), its fill inside them from row 51, its label's ink
    // over rows 56..62 and its code's over rows 75..82, both from column
    // 36; and a prompt input's side borders, no fill inside, over rows
    // 104..118.
    let paint = |jagged: bool| {
        move |x: u32, y: u32| {
            let right = if jagged && y < 70 { 100 } else { 170 };
            let card = x == 6 || x == 193;
            let block = (52..100).contains(&y) && (x == 19 || x == right);
            let prompt = (104..118).contains(&y) && (x == 19 || x == 180);
            let code_top = y == 50 && (22..168).contains(&x);
            let ink = ((56..62).contains(&y) && (36..46).contains(&x)) || ((75..82).contains(&y) && (36..52).contains(&x));
            if !(6..=193).contains(&x) {
                GAP
            } else if card || block || prompt || code_top {
                LINE
            } else if ink {
                INK
            } else if (51..100).contains(&y) && (20..170).contains(&x) {
                FILL
            } else {
                BG
            }
        }
    };
    // At a 16px rem, px_3 is 12px: the borders at 7 + 12 and 193 - 12 - 10 - 1;
    // the header from row 51 to the code's ink at 75.
    let got = measure_layout(&Image::painted(200, 120, paint(false)), LINE, FILL, 16.0)?;
    let want = Layout { scale: 1.0, content: (7, 193), rows: (52, 100), right: 170, header: 24 };
    ensure!(got == want, "one code block: {got:?}, want {want:?}");
    let jagged = measure_layout(&Image::painted(200, 120, paint(true)), LINE, FILL, 16.0);
    ensure!(jagged.is_err(), "a jagged code block measured {jagged:?}");
    Ok(())
}

/// `agent-zone-theme`'s profile theme: `e2e-alt`'s foreground and
/// background with an accent of its own (`ZONE_ACCENT`; `e2e-alt` shares
/// `e2e`'s, which would hide a primary drawn in the window's), set on the
/// `Fake` profile `profile` ends with.
fn zone_theme_config(profile: &str) -> String {
    use super::zones::ZONE_ACCENT;
    use crate::brindle::theme::{ALT_BACKGROUND, ALT_FOREGROUND};
    format!(
        "{profile}theme = \"e2e-agent\"\n\n[themes.e2e-agent]\nforeground = \"{}\"\nbackground = \"{}\"\naccent = \"{}\"\n",
        ALT_FOREGROUND.hex(),
        ALT_BACKGROUND.hex(),
        ZONE_ACCENT.hex()
    )
}

/// How close a pixel must be to a token's colour to count as it here:
/// the two sets' surfaces are closer than [`Image::count`]'s 24 apart.
///
/// [`Image::count`]: crate::capture::Image::count
const TOKEN_NEAR: u8 = 3;

/// The spec's "A profile theme unlike the window's" (`agents-ui`) and
/// "Tooltips and overlays in a theme scope" (`ui-components`), in pixels
/// (OpenSpec change `agents-zone-theme-scope`): an agent zone whose profile
/// theme isn't the window's draws its components in that theme's zone
/// set. Its agent bubble and permission (`card`), code block and the
/// person's bubble (`muted`) and allow button (the profile's accent) show
/// inside the zone, and the window set's `card` and `muted` and the global
/// accent don't, while the strip keeps the window's background. Then, split
/// and with the zone header's menu open, no pixel of the window set's
/// `popover` is in either zone, and the zone set's is in the active one.
pub fn zone_theme(ctx: &Ctx) -> Result<Outcome> {
    use super::zones::ZONE_ACCENT;
    use crate::brindle::theme;
    let profile = Script::ready(&ctx.dir.join("theme.jsonl"))
        .step("expect session/prompt")
        .step(says("Here:\n\n```rust\nlet x = 1;\n```\n"))
        .step(ask("p1"))
        .profile(ctx, "theme")?;
    let config = zone_theme_config(&profile);
    let pending = "outcome=pending";
    let started = |label| Run::new(ctx, label).config(&config).agent("Fake").first_prompt("hi").wait_for(pending);

    let out = started("zone").capture_at(5.0).dump_at(5.5).run()?;
    waited(&out)?;
    let image = out.image.as_ref().ok_or("no capture")?;
    let scale = window_scale(image, theme::ALT_CARD_BORDER)?;
    let zone = zone_inner(image, scale, [0.0, 0.0, 1.0, 1.0]);
    let present = [
        ("the zone set's card", theme::ALT_ZONE_CARD),
        ("the zone set's muted", theme::ALT_ZONE_MUTED),
        ("the profile's accent", ZONE_ACCENT),
    ];
    for (what, color) in present {
        let n = image.count_near(zone, color, TOKEN_NEAR);
        ensure!(n >= 100, "{what}: {n} pixels of {} in the zone {zone:?}; found {}", color.hex(), image.summary(zone));
    }
    for (what, color) in [("the window set's card", theme::WINDOW_CARD), ("the window set's muted", theme::WINDOW_MUTED)] {
        let n = image.count_near(zone, color, TOKEN_NEAR);
        ensure!(n <= 2, "{what}: {n} pixels of {} in the zone {zone:?}; found {}", color.hex(), image.summary(zone));
    }
    image.expect_none("the window's accent in the zone", zone, theme::ACCENT)?;
    // The empty caption left of the window controls, as `tab-faces` reads it.
    let caption = {
        let right = image.width as f32 / scale - (8.0 + 3.0 * 32.0 + 2.0 * 4.0) - 30.0;
        logical_rect(scale, [right - 40.0, 12.0, 40.0, 14.0])
    };
    let got = image.dominant(caption);
    ensure!(
        got.is_some_and(|c| c.near(theme::CHROME_BACKGROUND, 2)),
        "the strip: dominant {:?} in {caption:?}, want the window's {}; found {}",
        got.map(crate::capture::Rgb::hex),
        theme::CHROME_BACKGROUND.hex(),
        image.summary(caption)
    );

    let out = started("menu")
        .action("split_agent_right")
        .wait_for("conversation entries=0")
        .modality("pointer")
        .action("open_zone_menu")
        .capture_at(8.5)
        .dump_at(9.0)
        .run()?;
    waited(&out)?;
    ensure!(out.dump.zones.as_deref() == Some("count=2 active=2"), "zones {:?}", out.dump.zones);
    ensure!(!out.dump.menu.is_empty(), "no menu open: focus {:?}", out.dump.focus);
    let image = out.image.as_ref().ok_or("no capture")?;
    let scale = window_scale(image, theme::ALT_CARD_BORDER)?;
    for line in &out.dump.zone_list {
        let rect = parse_zone_rect(line).ok_or_else(|| format!("no rect in the zone line {line:?}"))?;
        let zone = zone_inner(image, scale, rect);
        let n = image.count_near(zone, theme::WINDOW_POPOVER, TOKEN_NEAR);
        ensure!(n <= 2, "the window set's popover: {n} pixels in zone {line:?} ({zone:?}); found {}", image.summary(zone));
        if line.ends_with(" active") {
            // The menu's panel is some 240 × 120 logical pixels (about
            // 20,000 of its colour at scale 1); the empty zone round it
            // shows next to none.
            let n = image.count_near(zone, theme::ALT_ZONE_POPOVER, TOKEN_NEAR);
            ensure!(n >= (10_000.0 * scale * scale) as usize,"the menu: {n} pixels of the zone set's popover in {line:?}; found {}", image.summary(zone));
        }
    }
    Ok(Outcome::Pass)
}

/// The window's scale, device pixels per logical one, from the gap right
/// of the rightmost card: the last run of `border` (the card's border)
/// along the middle row ends `ZONE_GAP` from the window's right edge.
pub(super) fn window_scale(image: &crate::capture::Image, border: crate::capture::Rgb) -> Result<f32> {
    let mid = image.height / 2;
    let runs = image.runs_in_row(mid, (0, image.width), border, 2);
    let &(_, after) = runs.last().ok_or_else(|| format!("no card border along row {mid}"))?;
    let scale = (image.width - after) as f32 / super::ZONE_GAP;
    ensure!(scale > 0.0, "no gap right of the card (it ends at {after} of {})", image.width);
    Ok(scale)
}

/// `[x, y, width, height]` logical pixels, in device pixels at `scale`.
fn logical_rect(scale: f32, [x, y, w, h]: [f32; 4]) -> crate::capture::PxRect {
    let px = |v: f32| (v * scale).round().max(0.0) as u32;
    crate::capture::PxRect { x0: px(x), y0: px(y), x1: px(x + w), y1: px(y + h) }
}

/// A zone's inside, in device pixels: its dump `rect` (`[x, y, width,
/// height]` in `[0, 1]` of the tab's area, the window below the strip)
/// less the gap, the card's border and 12px more, clear of the card's
/// 10px rounded corners and their edge blending.
pub(super) fn zone_inner(image: &crate::capture::Image, scale: f32, [x, y, w, h]: [f32; 4]) -> crate::capture::PxRect {
    use super::tabs::STRIP_HEIGHT;
    const INSET: f32 = super::CARD_INSET + 12.0;
    let (width, height) = (image.width as f32 / scale, image.height as f32 / scale - STRIP_HEIGHT);
    let (left, top) = (x * width, STRIP_HEIGHT + y * height);
    logical_rect(scale, [left + INSET, top + INSET, w * width - 2.0 * INSET, h * height - 2.0 * INSET])
}

/// A dump zone line's `rect=X,Y,W,H`, as `[x, y, width, height]`.
pub(super) fn parse_zone_rect(line: &str) -> Option<[f32; 4]> {
    let rect = line.split(' ').find_map(|word| word.strip_prefix("rect="))?;
    let values: Vec<f32> = rect.split(',').map(str::parse).collect::<std::result::Result<_, _>>().ok()?;
    values.try_into().ok()
}

/// [`window_scale`], [`zone_inner`] and [`parse_zone_rect`] on painted
/// captures and dump lines.
pub fn self_test_zone_theme() -> Result {
    use crate::capture::{Image, PxRect, Rgb};
    const GAP: Rgb = Rgb(0x0a, 0x0d, 0x10);
    const LINE: Rgb = Rgb(0x36, 0x2f, 0x2f);
    // A 400 × 300 window at scale 2: a card's borders at columns 12 and
    // 387, the gap 12 device pixels right of it.
    let painted = Image::painted(400, 300, |x, _| if x == 12 || x == 387 { LINE } else { GAP });
    let scale = window_scale(&painted, LINE)?;
    ensure!(scale == 2.0, "scale {scale}");
    // 200 × 150 logical; the tab's area is 200 × 108 below the strip.
    let got = zone_inner(&painted, scale, [0.5, 0.0, 0.5, 1.0]);
    let want = PxRect { x0: 238, y0: 122, x1: 362, y1: 262 };
    ensure!(got == want, "the right zone's inside {got:?}, want {want:?}");
    ensure!(window_scale(&Image::painted(40, 20, |_, _| GAP), LINE).is_err(), "a scale with no card");
    ensure!(parse_zone_rect("id=2 rect=0.5,0,0.5,1 active") == Some([0.5, 0.0, 0.5, 1.0]), "a zone line");
    ensure!(parse_zone_rect("id=1 rect=0,0,1").is_none(), "three values");
    ensure!(parse_zone_rect("id=1").is_none(), "no rect");
    Ok(())
}

/// Quitting with an agent waiting on a permission and a prompt waiting
/// asks nothing; the next launch restores the tab with both, and the
/// first prompt isn't sent again.
// Holds the join for: agent-permission-keys, agent-tool-restore, agent-tool-page, and agent-queue (docs/reference/e2e-audit-ledger.md).
pub fn quit_restore(ctx: &Ctx) -> Result<Outcome> {
    let received = ctx.dir.join("received.jsonl");
    let profile = Script::ready(&received)
        .step("expect session/prompt")
        .step(ask("p1"))
        .step(format!("wait-file {}", gate(ctx, "never").display()))
        .profile(ctx, "quit")?;
    let pending = "outcome=pending";
    Run::new(ctx, "quit")
        .config(&profile)
        .agent("Fake")
        .first_prompt("one")
        .keep_detached()
        .wait_for(pending)
        .send("two")
        .key("enter")
        .wait_for("queued waiting \"two\"")
        .action("quit")
        .expect_exit()
        .dump_at(12.0)
        .run()?;
    let out = Run::new(ctx, "restored")
        .config(&profile)
        .restore()
        .wait_for(pending)
        .dump_when("queued waiting \"two\"")
        .dump_at(5.0)
        .run()?;
    waited(&out)?;
    // The request's call, which the agent never sent, is the tool entry
    // before it (`agents-tool-content`).
    let entries = out.dump.agent_entries();
    ensure!(
        entries.len() == 3
            && entries[0] == "user \"one\""
            && entries[1].starts_with("tool call=\"call_1\"")
            && entries[2].ends_with("outcome=pending detail=1 details=none by_hand=unread \"Write a file\""),
        "entries: {entries:?}"
    );
    ensure!(prompts_sent(&received)? == ["one"], "sent: {:?}", prompts_sent(&received)?);
    Ok(Outcome::Pass)
}

/// An agent session left detached and recorded nowhere (a later run's
/// quit replaced the state file) is swept into an agent tab at the next
/// launch, its conversation shown and nothing sent again.
pub fn sweep(ctx: &Ctx) -> Result<Outcome> {
    let (profile, received) = hello_agent(ctx)?;
    let out = Run::new(ctx, "agent")
        .config(&profile)
        .agent("Fake")
        .first_prompt("hi")
        .keep_detached()
        .dump_when(&answered())
        .dump_at(4.0)
        .run()?;
    waited(&out)?;
    let other = Run::new(ctx, "no-restore").config(&profile).keep_detached().dump_at(3.0).run()?;
    ensure!(other.dump.tabs.len() == 1, "the no-restore run's tabs: {:?}", other.dump.tabs);
    let out = Run::new(ctx, "back")
        .config(&profile)
        .restore()
        .action("next_tab")
        .wait_for(&answered())
        .dump_at(5.0)
        .run()?;
    waited(&out)?;
    ensure!(out.dump.tabs.len() == 2 && out.dump.tabs[1] == ("Fake".to_string(), true), "tabs: {:?}", out.dump.tabs);
    ensure!(out.dump.agent_entries() == ["user \"hi\"", "agent \"Hello!\""], "entries: {:?}", out.dump.agent);
    ensure!(prompts_sent(&received)? == ["hi"], "sent: {:?}", prompts_sent(&received)?);
    Ok(Outcome::Pass)
}

/// The sessions palette lists a detached agent session as an agent with
/// its activity (`agent · blocked`) and its command; enter attaches it as
/// an agent tab showing the pending permission; `picker_kill` ends it.
// Holds the join for: agent-permission-keys (docs/reference/e2e-audit-ledger.md).
pub fn sessions_palette(ctx: &Ctx) -> Result<Outcome> {
    let received = ctx.dir.join("received.jsonl");
    let profile = Script::ready(&received)
        .step("expect session/prompt")
        .step(ask("p1"))
        .step(format!("wait-file {}", gate(ctx, "never").display()))
        .profile(ctx, "blocked")?;
    let pending = "outcome=pending";
    let out = Run::new(ctx, "agent")
        .config(&profile)
        .agent("Fake")
        .first_prompt("hi")
        .keep_detached()
        .dump_when(pending)
        .dump_at(4.0)
        .run()?;
    waited(&out)?;
    // The filter reads the rows' labels: only an agent's reads `agent · …`
    // (the shells' read their titles).
    let query = "agent";
    let out = Run::new(ctx, "list").config(&profile).keep_detached().action("attach_session").dump_at(4.0).run()?;
    ensure!(
        out.dump.palette.iter().skip(1).any(|row| row.starts_with("agent · blocked") && row.contains("brindle-fake-acp-agent")),
        "no agent row: {:?}",
        out.dump.palette
    );
    let out = Run::new(ctx, "attach")
        .config(&profile)
        .keep_detached()
        .action("attach_session")
        .send(query)
        .key("enter")
        .dump_when(pending)
        .dump_when("status=blocked")
        .dump_at(7.0)
        .run()?;
    waited(&out)?;
    ensure!(out.dump.tabs.len() == 2 && out.dump.tabs[1] == ("Fake".to_string(), true), "tabs: {:?}", out.dump.tabs);
    ensure!(out.dump.agent_field("status") == Some("blocked"), "agent: {:?}", out.dump.agent);
    let out = Run::new(ctx, "kill")
        .config(&profile)
        .keep_detached()
        .action("attach_session")
        .send(query)
        .action("picker_kill")
        .dump_at(6.0)
        .run()?;
    ensure!(out.dump.palette.len() == 1, "the agent's row is still listed: {:?}", out.dump.palette);
    ctx.scale().eventually(10.0, "the agent session ended", || agent_listed(ctx).is_ok_and(|listed| !listed))?;
    crate::brindle::hang_up_detached(ctx)?;
    Ok(Outcome::Pass)
}

/// Whether `brindle-remote list` lists a session running the fake agent.
fn agent_listed(ctx: &Ctx) -> Result<bool> {
    let out = std::process::Command::new(&ctx.helper)
        .arg("list")
        .env("BRINDLE_SERVER_DIR", &ctx.server_dir)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("running {}: {e}", ctx.helper.display()))?;
    ensure!(out.status.success(), "`brindle-remote list` failed: {}", String::from_utf8_lossy(&out.stderr));
    Ok(String::from_utf8_lossy(&out.stdout).contains("brindle-fake-acp-agent"))
}

/// The command an agent asks to run in `agent-notify`.
const ASKED: &str = "cargo test";

/// A permission notice's body in the log, its two lines joined by a space
/// (`agents-zone-attention` decision 6): the call's kind and title, then
/// the options, reject first.
const ASKED_BODY: &str = "Command: cargo test Reject · Allow";

/// A permission notice's title: the profile's name and what it asks.
const ASKED_TITLE: &str = "Fake needs permission";

/// `script` starting a tool call `call_1` that runs [`ASKED`], then asking
/// permission for it with the JSON-RPC id `id`.
fn asks_to_run(script: Script, id: &str) -> Script {
    script
        .step(update(&format!(
            r#"{{"sessionUpdate":"tool_call","toolCallId":"call_1","title":"{ASKED}","kind":"execute","status":"pending"}}"#
        )))
        .step(ask_about(id, ASKED))
}

/// The notification log's lines for an agent's notice (`source<TAB>title
/// <TAB>body`): the profile's name, what it asks, and the conversation's
/// title once the agent names it; the tab's automatic title isn't
/// repeated (`agents-zone-attention` decision 6).
fn agent_notice(title: &str, body: &str) -> String {
    format!("agent\t{title}\t{body}")
}

/// The lines of a run's notification log; none when it wasn't written.
fn notices(log: &Path) -> Vec<String> {
    std::fs::read_to_string(log).unwrap_or_default().lines().map(str::to_string).collect()
}

/// An agent's notifications (`BRINDLE_NOTIFY_LOG`, source `agent`) across
/// a relaunch: live, a permission request notifies titled `Fake needs
/// permission`, its body the command and the options; a replay after a
/// quit and relaunch notifies nothing, though it shows the pending
/// permission again. (Its single-launch runs, the background tab and the
/// `when` and `agent` settings, are the `Workspace` test
/// `an_agents_permission_and_done_notify_as_the_settings_say`.)
pub fn notify(ctx: &Ctx) -> Result<Outcome> {
    let received = ctx.dir.join("received.jsonl");
    let pending = asks_to_run(Script::ready(&received).step("expect session/prompt"), "p1")
        .step(format!("wait-file {}", gate(ctx, "never").display()))
        .profile(ctx, "replay")?;
    let notifications = "\n[notifications]\nwhen = \"always\"\n";
    let (live, replay) = (ctx.dir.join("live.notify"), ctx.dir.join("replay.notify"));
    Run::new(ctx, "live")
        .config(&pending)
        .config(notifications)
        .env("BRINDLE_NOTIFY_LOG", live.to_str().unwrap())
        .agent("Fake")
        .first_prompt("hi")
        .keep_detached()
        .wait_for("outcome=pending")
        .action("quit")
        .expect_exit()
        .dump_at(12.0)
        .run()?;
    ensure!(notices(&live) == [agent_notice(ASKED_TITLE, ASKED_BODY)], "live: notices {:?}", notices(&live));
    let out = Run::new(ctx, "replayed")
        .config(&pending)
        .config(notifications)
        .env("BRINDLE_NOTIFY_LOG", replay.to_str().unwrap())
        .restore()
        .wait_for("outcome=pending")
        .dump_at(5.0)
        .run()?;
    waited(&out)?;
    ensure!(out.dump.agent_field("status") == Some("blocked"), "replayed: agent {:?}", out.dump.agent);
    ensure!(notices(&replay).is_empty(), "the replay notified: {:?}", notices(&replay));
    Ok(Outcome::Pass)
}

/// A `send` step of a `session_info_update` for `s1` titling the
/// conversation `title`, or clearing its title for `None`.
fn titles(title: Option<&str>) -> String {
    let title = serde_json::to_string(&title).unwrap_or_default();
    format!(
        r#"send {{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"s1","update":{{"sessionUpdate":"session_info_update","title":{title}}}}}}}"#
    )
}

// Continuing a conversation (OpenSpec change `agents-session-recovery`):
// the zone's profile runs `agent.script`, and the case's Shell tab copies
// the continue's script over it (`cp`) before it lets the first agent end,
// so the restart plays the second script; the agents record into
// `first.jsonl` and `second.jsonl`.

/// `agentCapabilities` offering `session/resume`.
pub(super) const RESUME: &str = r#"{"sessionCapabilities":{"resume":{}}}"#;
/// `agentCapabilities` offering neither.
pub(super) const NEITHER: &str = "{}";

/// What `--wait-for` waits for until the first agent has exited.
pub(super) const EXITED: &str = "state=exited:1";

/// The notice the core adds when it starts the agent again.
pub(super) const RESTARTED: &str = "the agent was started again to continue the conversation";

/// Where the first and the second agent record what they are sent.
pub(super) fn records(ctx: &Ctx) -> (PathBuf, PathBuf) {
    let (first, second) = (ctx.dir.join("first.jsonl"), ctx.dir.join("second.jsonl"));
    // A run's records start empty, as its gates start closed.
    for path in [&first, &second] {
        std::fs::remove_file(path).ok();
    }
    (first, second)
}

/// An agent offering `capabilities` that answers its first prompt with
/// [`HELLO`], waits for `gate`, then exits with status 1.
pub(super) fn turn_then_exit(received: &Path, capabilities: &str, gate: &Path) -> Script {
    Script::offering(received, capabilities)
        .step("expect session/prompt")
        .step(says(HELLO))
        .step(stop("end_turn"))
        .step(format!("wait-file {}", gate.display()))
        .step("exit 1")
}

/// The conversation's user and agent messages, in order.
pub(super) fn messages(out: &crate::brindle::Output) -> Vec<&str> {
    out.dump.agent_entries().into_iter().filter(|e| e.starts_with("user ") || e.starts_with("agent ")).collect()
}

/// Whether the conversation has a notice containing `text`.
pub(super) fn has_notice(out: &crate::brindle::Output, text: &str) -> bool {
    out.dump.agent_entries().iter().any(|e| e.starts_with("notice ") && e.contains(text))
}

/// Quitting with an exited agent that could be continued leaves no session
/// on the server, and the next launch doesn't bring the zone back.
// Holds the join for: agent-continue-none (docs/reference/e2e-audit-ledger.md).
pub fn continue_not_restored(ctx: &Ctx) -> Result<Outcome> {
    let (first, _) = records(ctx);
    let profile = Script::offering(&first, RESUME)
        .step("expect session/prompt")
        .step(says(HELLO))
        .step(stop("end_turn"))
        .step("exit 1")
        .profile(ctx, "agent")?;
    Run::new(ctx, "quit")
        .config(&profile)
        .agent("Fake")
        .first_prompt("hi")
        .keep_detached()
        .wait_for(EXITED)
        .wait_for("continue=restart")
        .action("quit")
        .expect_exit()
        .dump_at(8.0)
        .run()?;
    ctx.scale().eventually(10.0, "no session listed after the quit", || {
        crate::brindle::listed_sessions(ctx).is_ok_and(|listed| listed.is_empty())
    })?;
    let out = Run::new(ctx, "relaunch").config(&profile).restore().dump_at(4.0).run()?;
    ensure!(out.dump.agent.is_empty(), "an agent zone came back: {:?}", out.dump.agent);
    ensure!(!out.dump.tabs.iter().any(|(title, _)| title == "Fake"), "tabs: {:?}", out.dump.tabs);
    Ok(Outcome::Pass)
}

// OpenSpec change `agents-login`, tasks 7.3 and 7.4: logging in from the
// zone. Methods are the agent's `initialize` `authMethods`; the core sends
// `authenticate` for an agent method and Brindle runs a terminal one.

/// One terminal method: the profile's command with `login`, setting
/// `LOGIN_MODE` and asking for `PATH`, which Brindle leaves out.
pub(super) const TERMINAL_LOGIN: &str = r#"[{"id":"cli-login","name":"Log in from the terminal","type":"terminal","args":["login"],"env":{"LOGIN_MODE":"device","PATH":"/nowhere"}}]"#;

/// What `--wait-for` waits for while the agent needs a login.
pub(super) const NEEDS_LOGIN: &str = "state=login-required";

impl Script {
    /// An agent that records what it is sent in `received` and answers
    /// `initialize` offering `capabilities` and the login `methods` (a
    /// JSON array such as [`TERMINAL_LOGIN`]).
    pub(super) fn offering_logins(received: &Path, capabilities: &str, methods: &str) -> Self {
        Script(vec![
            format!("record {}", received.display()),
            "expect initialize".into(),
            format!(
                r#"respond {{"protocolVersion":1,"agentInfo":{{"name":"Fake Agent","version":"1.0"}},"agentCapabilities":{capabilities},"authMethods":{methods}}}"#
            ),
        ])
    }

    /// As [`Script::offering_logins`], whose `session/new` needs a login.
    pub(super) fn login_at_start(received: &Path, methods: &str) -> Self {
        Script::offering_logins(received, NEITHER, methods)
            .step("expect session/new")
            .step(r#"respond-error -32000 "run fake login""#)
    }

    /// The agent writes its environment to `env` first (`record-env`),
    /// whatever its arguments: the step leads the steps played when no
    /// `args` section matches.
    pub(super) fn recording_env(mut self, env: &Path) -> Self {
        self.0.insert(0, format!("record-env {}", env.display()));
        self
    }

    /// The login's `session/new`, then a turn answering [`HELLO`].
    pub(super) fn then_hello(self) -> Self {
        self.step("expect session/new")
            .step(r#"respond {"sessionId":"s1"}"#)
            .step("expect session/prompt")
            .step(says(HELLO))
            .step(stop("end_turn"))
    }
}

/// The fake agent's script for a terminal login: the agent part as
/// `agent` (the steps with no arguments), then the login program's
/// section (`args login`): it records its environment in `env`, then
/// plays `login`.
pub(super) fn with_terminal_login(agent: Script, env: &Path, login: &[String]) -> Script {
    let mut script = agent.step("args login").step(format!("record-env {}", env.display()));
    for step in login {
        script = script.step(step.clone());
    }
    script
}

/// The terminal method's choice line, as `--wait-for` sees it.
pub(super) const TERMINAL_CHOICE: &str = "--- login choice method=\"cli-login\" kind=terminal \"Log in from the terminal\" \
                               args=\"login\" env=\"LOGIN_MODE=device\" dropped=\"PATH\"";

// --- Tool content (OpenSpec change `agents-tool-content`, section 8) -----

/// An added diff line's background in the `e2e` zone set: its `muted`, as
/// shadcn's Code Block draws an added line (OpenSpec change
/// `agents-ui-ai-elements`, task 3.5).
const ZONE_DIFF_ADDED: crate::capture::Rgb = crate::brindle::theme::ZONE_MUTED;
/// A removed line's: the zone set's `destructive_tint` (shadcn's
/// `bg-destructive/10`).
const ZONE_DIFF_REMOVED: crate::capture::Rgb = ZONE_DESTRUCTIVE_TINT;

/// A diff item editing `/w/notes.txt` from apple to banana, as ACP's JSON.
const NOTES_DIFF: &str = r#"{"type":"diff","path":"/w/notes.txt","oldText":"first\nan apple a day\nlast\n","newText":"first\nan banana a day\nlast\n"}"#;

/// [`NOTES_DIFF`]'s `--- item` line, without `item entry=N `.
const NOTES_ITEM: &str = "index=0 kind=diff op=modify path=\"/w/notes.txt\" added=1 removed=1 omitted=0";

/// A tool line holding [`NOTES_DIFF`]'s count and summary.
const NOTES_COUNTS: &str = "items=1 summary=\"+1 \u{2212}1\"";

/// A `tool_call` for `call`, titled `title`, with `status` and `content`
/// (a JSON array) and any `more` fields (`,"rawInput":…`).
fn tool_call(call: &str, title: &str, status: &str, content: &str, more: &str) -> String {
    update(&format!(
        r#"{{"sessionUpdate":"tool_call","toolCallId":"{call}","title":"{title}","kind":"edit","status":"{status}","content":{content}{more}}}"#
    ))
}

/// The line of tool entry `entry` holds `want`.
fn tool_line(out: &crate::brindle::Output, entry: u64, want: &str) -> Result {
    let line = out.dump.agent_entry(entry);
    ensure!(line.is_some_and(|l| l.contains(want)), "entry {entry}: no `{want}` in {line:?}; agent {:?}", out.dump.agent);
    Ok(())
}

/// A diff in a running call's sheet (Previous Tool Call opens it, OpenSpec
/// change `agents-ui-reference-gaps` decision 5): its item and hunk lines,
/// the line's summary, its added and removed lines in the zone set's diff
/// colours. The sheet outliving the call's completion moved to
/// `src/agent/view/tests/real_core.rs`'s
/// `a_calls_sheet_opens_from_the_keyboard_and_outlives_completion`.
// Holds the join for: agent-tool-restore and agent-tool-page (docs/reference/e2e-audit-ledger.md).
pub fn tool_diff(ctx: &Ctx) -> Result<Outcome> {
    let profile = Script::ready(&ctx.dir.join("received.jsonl"))
        .step("expect session/prompt")
        .step(tool_call("c1", "Edit notes.txt", "in_progress", &format!("[{NOTES_DIFF}]"), ""))
        .step(format!("wait-file {}", gate(ctx, "never").display()))
        .profile(ctx, "diff")?;
    let out = Run::new(ctx, "open")
        .config(&profile)
        .agent("Fake")
        .first_prompt("hi")
        .wait_for("open=no items=1")
        .action("agent_previous_tool_call")
        .wait_for("open=yes items=1")
        .capture_at(5.0)
        .dump_at(5.5)
        .run()?;
    waited(&out)?;
    // The row's line carries its summary, lines added and removed.
    tool_line(
        &out,
        2,
        "tool call=\"c1\" kind=edit status=in_progress open=yes items=1 summary=\"+1 \u{2212}1\" \"Edit notes.txt\"",
    )?;
    let items = out.dump.agent_items(2);
    ensure!(items == [NOTES_ITEM], "items {items:?}");
    let hunks = out.dump.agent_hunks(2);
    ensure!(
        hunks.len() == 1 && hunks[0].contains("\\n-an apple a day\\n+an banana a day\\n"),
        "hunks {hunks:?}"
    );
    let image = out.image.as_ref().ok_or("no capture")?;
    let scale = window_scale(image, crate::brindle::theme::CHROME_BORDER)?;
    let zone = zone_inner(image, scale, [0.0, 0.0, 1.0, 1.0]);
    // A line is the zone's width less its paddings, some 20 pixels high.
    for (what, colour) in [("added", ZONE_DIFF_ADDED), ("removed", ZONE_DIFF_REMOVED)] {
        let count = image.count_near(zone, colour, TOKEN_NEAR);
        ensure!(
            count as f32 >= 2_000.0 * scale * scale,
            "the {what} line: {count} pixels of {} in {zone:?}; found {}",
            colour.hex(),
            image.summary(zone)
        );
    }
    Ok(Outcome::Pass)
}

/// A dark profile theme in a light window (ui-theme-tokens' "A profile
/// theme unlike the window's"): an agent profile with the `e2e` theme in a
/// `brindle-light` window draws a diff's added and removed lines in the
/// `e2e` zone set's `muted` and `destructive_tint`, as an `e2e` window's
/// agent zone does.
pub fn tool_theme(ctx: &Ctx) -> Result<Outcome> {
    let profile = Script::ready(&ctx.dir.join("received.jsonl"))
        .step("expect session/prompt")
        .step(tool_call("c1", "Edit notes.txt", "in_progress", &format!("[{NOTES_DIFF}]"), ""))
        .step(format!("wait-file {}", gate(ctx, "never").display()))
        .profile(ctx, "theme")?;
    let out = Run::new(ctx, "run")
        .initial_theme("brindle-light")
        .config(&format!("{profile}theme = \"e2e\"\n"))
        .agent("Fake")
        .first_prompt("hi")
        .wait_for("open=no items=1")
        .action("agent_previous_tool_call")
        .wait_for("open=yes items=1")
        .capture_at(5.0)
        .dump_at(5.5)
        .run()?;
    waited(&out)?;
    tool_line(&out, 2, &format!("status=in_progress open=yes {NOTES_COUNTS}"))?;
    let image = out.image.as_ref().ok_or("no capture")?;
    // The zone's card border is its profile theme's (`e2e`).
    let scale = window_scale(image, crate::brindle::theme::CHROME_BORDER)?;
    let zone = zone_inner(image, scale, [0.0, 0.0, 1.0, 1.0]);
    for (what, colour) in [("added", ZONE_DIFF_ADDED), ("removed", ZONE_DIFF_REMOVED)] {
        let count = image.count_near(zone, colour, TOKEN_NEAR);
        ensure!(
            count as f32 >= 2_000.0 * scale * scale,
            "the {what} line: {count} pixels of {} in {zone:?}; found {}",
            colour.hex(),
            image.summary(zone)
        );
    }
    Ok(Outcome::Pass)
}

// A session being set up (OpenSpec change `agents-client-state-fixes`,
// D-1), its start held with the fault switch: the cases moved to the
// real-core tests `a_first_prompt_waits_for_a_held_session_and_goes_once`
// and `an_attached_zone_held_in_its_set_up_takes_no_prompt_until_it_runs`
// (`src/agent/view/tests/real_core/sessions.rs`), which hold it with a
// delay passed to the session's thread (OpenSpec change `e2e-move-down`).

/// `agents-transcript-verbosity` 4.3: an agent that offers a slash command
/// that can't be typed leaves Brindle's own "N are kept" notice, a `detail`
/// one (`agents-bounds-no-silent-loss` decision 8), out of the conversation
/// at the default `transcript`, and the dump counts it as hidden. (Commands
/// past the count are a `normal` warning since that change.)
pub fn notices_hidden(ctx: &Ctx) -> Result<Outcome> {
    let received = ctx.dir.join("received.jsonl");
    let commands: Vec<serde_json::Value> = ["c0", "c1", "two words"]
        .into_iter()
        .map(|name| serde_json::json!({"name": name, "description": "d"}))
        .collect();
    let offered = update(&serde_json::json!({"sessionUpdate": "available_commands_update", "availableCommands": commands}).to_string());
    let profile = Script::initialized(&received, "{}")
        .step("expect session/new")
        .step(r#"respond {"sessionId":"s1"}"#)
        .step(offered)
        .step("expect session/prompt")
        .step(says(HELLO))
        .step(stop("end_turn"))
        .profile(ctx, "notices")?;
    let out = Run::new(ctx, "hidden")
        .config(&profile)
        .agent("Fake")
        .first_prompt("hi")
        .wait_for(&answered())
        .dump_when(&answered())
        .dump_at(10.0)
        .run()?;
    waited(&out)?;
    agent_has(&out, "notices-hidden count=1")?;
    ensure!(
        !out.dump.agent.iter().any(|line| line.contains("are kept")),
        "the bookkeeping notice isn't in the conversation: {:?}",
        out.dump.agent
    );
    Ok(Outcome::Pass)
}

/// `agent-pointer-copy`'s answer: two code blocks, parts 1 and 3 of entry 2.
const TWO_BLOCKS: &str = "Two blocks:\n\n```sh\necho one\n```\n\nand\n\n```sh\necho two\n```\n";

/// The copy buttons by a press, through the system clipboard (OpenSpec
/// change `debug-pointer-hook`, task 6.3): after an answer with two code
/// blocks, `@copy-code:2.1.0` then `text_input_paste` puts the first
/// block's code in the prompt, exactly; `@copy-message:2`, the button in
/// the message's footer, then a paste puts the message's Markdown source
/// there. Brindle writes the clipboard and reads it back itself, so no
/// other program (`xclip`) is needed. (That each press writes the test
/// clipboard is `agent::view`'s tests'.)
pub fn pointer_copy(ctx: &Ctx) -> Result<Outcome> {
    let profile = answering(ctx, "copy", TWO_BLOCKS)?;
    let answered = |label| Run::new(ctx, label).config(&profile).agent("Fake").no_git_row().first_prompt("hi").wait_for(ENDED);
    // The first block's code as its part holds it, line end included.
    let code = "echo one\n";
    // A `--dump-when` text reads `\n` as a line break, so it names the
    // pasted text's first line; the whole is checked after.
    for (label, button, want, first) in
        [("code", "copy-code:2.1.0", code, "echo one"), ("message", "copy-message:2", TWO_BLOCKS, "Two blocks:")]
    {
        let out = answered(label)
            .click_element(button)
            .action("text_input_paste")
            .dump_when(&format!("--- input text=\"{first}"))
            .dump_at(6.0)
            .run()?;
        waited(&out)?;
        let blocks = out.dump.agent_blocks(2);
        ensure!(
            blocks.get(1) == Some(&part(1, "code:sh", code).as_str()) && blocks.get(3) == Some(&part(3, "code:sh", "echo two\n").as_str()),
            "{label}: entry 2's parts, the blocks 1 and 3: {blocks:?}"
        );
        let input = out.dump.input.as_ref().map(|input| input.text.as_str());
        ensure!(input == Some(want), "{label}: the prompt after {button} and a paste: {input:?}");
        ensure!(out.dump.focus_stop.as_deref() == Some("prompt"), "{label}: focus {:?} {:?}", out.dump.focus, out.dump.focus_stop);
    }
    Ok(Outcome::Pass)
}

/// `agent-select-copy`'s answer's first paragraph, part 0 of entry 2, its
/// first word long enough for a press near its start to land in it.
const SELECTABLE: &str = "Selecting copies only what you chose.";

/// The answer's second paragraph, part 1 of entry 2.
const SELECTABLE_TOO: &str = "Across parts too.";

/// Selecting in a conversation and copying it (OpenSpec change
/// `agents-chat-selection`, tasks 3.6 and 4.4), through the system
/// clipboard Brindle owns: after a reply of two paragraphs,
/// `--press @text:2.0.0` at the first's left edge and `--release` at its
/// right select it all (`--- agent-selection from=2.0.0:0 to=2.0.0:LEN`, no
/// longer dragging), and Copy then a paste puts it in the prompt; a
/// `--double-click` near its start selects its first word, which Copy and
/// a paste put there; and a press on the first and a release on the second
/// select across the message's two parts, copied with a blank line between
/// them. Focus stays on the prompt throughout. (Partial drags, shift
/// presses, the copy keys, edge scrolling and the one-selection rule are
/// `agent::view`'s tests'.)
pub fn select_copy(ctx: &Ctx) -> Result<Outcome> {
    let profile = answering(ctx, "select", &format!("{SELECTABLE}\n\n{SELECTABLE_TOO}"))?;
    let answered = |label| Run::new(ctx, label).config(&profile).agent("Fake").no_git_row().first_prompt("hi").wait_for(ENDED);
    let whole = format!("from=2.0.0:0 to=2.0.0:{}", SELECTABLE.len());
    let across = format!("from=2.0.0:0 to=2.1.0:{}", SELECTABLE_TOO.len());
    let both = format!("{SELECTABLE}\n\n{SELECTABLE_TOO}");
    // A run's label, its selecting steps, the selection's ends, and its text.
    type Selects<'a> = (&'static str, fn(Run) -> Run, &'a str, &'a str);
    let runs: [Selects; 3] = [
        ("drag", |run| run.press_element("text:2.0.0+0,0.5").release_element("text:2.0.0+1,0.5"), &whole, SELECTABLE),
        ("word", |run| run.double_click_element("text:2.0.0+0.02,0.5"), "from=2.0.0:0 to=2.0.0:9", "Selecting"),
        ("parts", |run| run.press_element("text:2.0.0+0,0.5").release_element("text:2.1.0+1,0.5"), &across, &both),
    ];
    for (label, select, ends, want) in runs {
        let out = select(answered(label))
            .action("copy")
            .action("text_input_paste")
            // The input line's end: `--dump-when` turns a `\n` in its text
            // into a line break, which the dump's escaped line never holds,
            // so a text of several lines is waited for by its last.
            .dump_when(&format!("{}\" cursor=", want.rsplit('\n').next().unwrap_or(want)))
            .dump_at(6.0)
            .run()?;
        waited(&out)?;
        let selection = out.dump.agent_selection();
        ensure!(selection == Some((ends, want.to_string())), "{label}: the selection {selection:?}; agent {:?}", out.dump.agent);
        let input = out.dump.input.as_ref().map(|input| input.text.as_str());
        ensure!(input == Some(want), "{label}: the prompt after Copy and a paste: {input:?}");
        ensure!(out.dump.focus_stop.as_deref() == Some("prompt"), "{label}: focus {:?} {:?}", out.dump.focus, out.dump.focus_stop);
    }
    Ok(Outcome::Pass)
}

/// The link targets an opener program recorded, one line each, once it has
/// recorded `count` (each open runs it on Brindle's opener thread, which may
/// finish after Brindle's dump).
fn opened(ctx: &Ctx, record: &Path, count: usize) -> Result<Vec<String>> {
    let read = || std::fs::read_to_string(record).unwrap_or_default().lines().map(str::to_string).collect::<Vec<_>>();
    let what = format!("{count} links recorded in {}", record.display());
    ctx.scale().poll(5.0, &what, || Ok((read().len() >= count).then_some(()))).map_err(|why| format!("{why}: {:?}", read()))?;
    Ok(read())
}

/// Links in a message by a press (task 6.4), with `BRINDLE_LINK_OPENER`
/// naming a script that records what it is given: a plain press on an
/// `https` link opens nothing and a ctrl-press opens it; a ctrl-press on
/// `<mailto:dev@example.com>` asks first, `--- confirm link` with focus on
/// its Cancel by the pointer; `@confirm:cancel`, a press on the backdrop
/// and enter (on the focused Cancel) each close it with nothing opened,
/// focus back on the prompt; `@confirm:open` opens it. The opener's record
/// then holds the two links once each, in order.
pub fn pointer_links(ctx: &Ctx) -> Result<Outcome> {
    let record = ctx.dir.join("opened.txt");
    let opener = super::links::script(ctx, "opener", &format!("printf '%s\\n' \"$1\" >> '{}'\n", record.display()))?;
    let profile = answering(ctx, "links", "See [the page](https://example.com/page) or write to <mailto:dev@example.com>.")?;
    let back = "--- focus agent stop=prompt";
    fn ask(run: Run<'_>) -> Run<'_> {
        run.click_element("ctrl-link:2.0.1")
            .wait_for_dump("--- confirm link \"mailto:dev@example.com\"")
            .wait_for_dump("--- focus confirm stop=cancel modality=pointer")
    }
    let mut run = Run::new(ctx, "run")
        .config(&profile)
        .env("BRINDLE_LINK_OPENER", &opener.display().to_string())
        .agent("Fake")
        .no_git_row()
        .first_prompt("hi")
        .wait_for(ENDED)
        .click_element("link:2.0.0")
        .click_element("ctrl-link:2.0.0");
    run = ask(run).click_element("confirm:cancel").wait_for_dump(back);
    run = ask(run).click_element("backdrop+0.02,0.02").wait_for_dump(back);
    run = ask(run).key("enter").wait_for_dump(back);
    let out = ask(run).click_element("confirm:open").dump_when(back).dump_at(20.0).run()?;
    waited(&out)?;
    ensure!(
        out.dump.agent_links(2).len() == 2,
        "entry 2's links (link:2.0.0 the page, link:2.0.1 the address): {:?}",
        out.dump.agent_links(2)
    );
    ensure!(out.dump.confirm.is_none(), "the confirmation is still open: {:?}", out.dump.confirm);
    let opened = opened(ctx, &record, 2)?;
    ensure!(
        opened == ["https://example.com/page", "mailto:dev@example.com"],
        "the plain press, the cancels, the backdrop or enter opened something, or a link went twice: {opened:?}"
    );
    Ok(Outcome::Pass)
}

/// `windows-agent-pointer` (task 6.6), registered by `win.rs`: the pointer
/// steps in an agent zone on Windows, its clipboard and its window. The
/// answer's code block's copy press, then a paste, puts the code in the
/// prompt; a ctrl-press on its `mailto:` link asks, `--- confirm link` with
/// focus on Cancel by the pointer, and `@confirm:cancel` closes it with
/// focus back on the prompt; the pasted code sent as the next prompt has
/// the agent ask, and `@permission:5:allow-once` answers it. The opener is
/// a program that doesn't exist, so a link opened by mistake fails on the
/// config line rather than reaching the desktop's mail program.
#[cfg_attr(not(windows), allow(dead_code))]
pub(super) fn pointer_windows(ctx: &Ctx) -> Result<Outcome> {
    let received = ctx.dir.join("pointer.jsonl");
    let profile = Script::ready(&received)
        .step("expect session/prompt")
        .step(says("Run:\n\n```sh\necho one\n```\n\nMail <mailto:dev@example.com>.\n"))
        .step(stop("end_turn"))
        .step("expect session/prompt")
        .step(ask("p1"))
        .step(r#"expect-response "p1""#)
        .step(says("Done."))
        .step(stop("end_turn"))
        .profile(ctx, "pointer")?;
    let opener = ctx.dir.join("no-opener.exe");
    let out = Run::new(ctx, "run")
        .config(&profile)
        .env("BRINDLE_LINK_OPENER", &opener.display().to_string())
        .agent("Fake")
        .first_prompt("hi")
        .no_git_row()
        .wait_for(ENDED)
        .click_element("copy-code:2.1.0")
        .action("text_input_paste")
        .wait_for_dump("--- input text=\"echo one")
        .click_element("ctrl-link:2.2.0")
        .wait_for_dump("--- confirm link \"mailto:dev@example.com\"")
        .wait_for_dump("--- focus confirm stop=cancel modality=pointer")
        .click_element("confirm:cancel")
        .wait_for_dump("--- focus agent stop=prompt")
        .key("enter")
        .wait_for("outcome=pending")
        .answer_request("permission:5:allow-once")
        .dump_when("outcome=selected:allow-once")
        .dump_at(30.0)
        .run()?;
    waited(&out)?;
    ensure!(out.dump.confirm.is_none(), "the confirmation is still open: {:?}", out.dump.confirm);
    ensure!(out.dump.config.is_none(), "a link went to the opener: {:?}", out.dump.config);
    let sent = prompts_sent(&received)?;
    // The code as its block holds it, its line end as the clipboard gave it back.
    let [first, pasted] = sent.as_slice() else { return Err(format!("prompts sent: {sent:?}")) };
    ensure!(first == "hi" && pasted.trim_end_matches(['\r', '\n']) == "echo one", "prompts sent: {sent:?}");
    Ok(Outcome::Pass)
}

/// `agent-pointer-turn`'s agent, in both zones (a split of an agent zone
/// runs the zone's own profile): it asks to write a file, then works until
/// it is cancelled, answers the cancel and stays running. Both agents
/// record into `turn.jsonl`, which the case doesn't read. The profile
/// runs [`alone`], so each zone has an agent process and a script of its
/// own.
fn asks_then_works(ctx: &Ctx) -> Result<String> {
    Script::ready(&ctx.dir.join("turn.jsonl"))
        .step("expect session/prompt")
        .step(ask("p1"))
        .step(r#"expect-response "p1""#)
        .step(says("working"))
        .step("expect session/cancel")
        .step(stop("cancelled"))
        .step(format!("wait-file {}", gate(ctx, "never").display()))
        .alone_profile(ctx, "turn")
}

/// A turn's controls by a press with two agent zones (task 6.5): the first
/// zone's request answered by `@permission:3:allow-once`, then the split's
/// by `@2/permission:3:allow-once` (`outcome=selected:allow-once`), so both
/// work; `@1/stop` cancels the first zone's turn while the second's works
/// on, and `@stop`, the only stop painted then, cancels the second's. No
/// refusal shows beside a prompt after its cancel.
pub fn pointer_turn(ctx: &Ctx) -> Result<Outcome> {
    let profile = asks_then_works(ctx)?;
    let out = Run::new(ctx, "run")
        .config(&profile)
        .agent("Fake")
        .first_prompt("one")
        .wait_for("outcome=pending")
        .answer_request("permission:3:allow-once")
        .wait_for("working")
        .action("split_agent_right")
        .wait_for("conversation entries=0")
        .send("two")
        .key("enter")
        .wait_for("outcome=pending")
        .answer_request("2/permission:3:allow-once")
        .wait_for("agent \"working\"")
        .wait_for_dump("--- spinner zone=2\n--- spinner zone=1")
        .click_element("1/stop")
        .wait_for("turn=ended:cancelled")
        .wait_for_dump("--- spinner zone=2")
        .click_element("stop")
        .wait_for_dump("--- zones count=2 active=2")
        .wait_for("turn=ended:cancelled")
        .action("focus_zone_left")
        .dump_at(24.0)
        .run()?;
    // The waits are the checks of the states on the way, which don't stay
    // (both spinning, then the second alone), so the run keeps the fixed
    // schedule. The press on the second zone's stop made it active, and
    // its turn ended cancelled; the dump is the first zone's again.
    waited(&out)?;
    ensure!(out.dump.zones.as_deref() == Some("count=2 active=1"), "zones: {:?}", out.dump.zones);
    ensure!(out.dump.agent_field("turn") == Some("ended:cancelled"), "the first zone's turn: {:?}", out.dump.agent);
    ensure!(out.dump.spinners.is_empty(), "still working: {:?}", out.dump.spinners);
    // The core once answered every cancel with an `ERROR`, which the zone
    // showed beside its prompt.
    ensure!(
        !out.dump.agent.iter().any(|line| line.contains("refusal=")),
        "a refusal beside the prompt after the cancel: {:?}",
        out.dump.agent
    );
    let record = ctx.dir.join("turn.jsonl");
    let sent = std::fs::read_to_string(&record).map_err(|e| format!("reading {}: {e}", record.display()))?;
    let cancels = sent.lines().filter(|line| line.contains("\"session/cancel\"")).count();
    ensure!(cancels == 2, "the agents were sent {cancels} cancels, want one each:\n{sent}");
    Ok(Outcome::Pass)
}

/// A `send` step of the agent's form `id` (OpenSpec change
/// `agents-form-elicitation`, in the shape claude-agent-acp's captures
/// have): a single-select `question_0` whose two options carry previews,
/// with `question_0_custom` its `Other` answer; a required text field
/// `name`; and a boolean `confirm`.
fn asks_form(id: &str) -> String {
    let params = serde_json::json!({"mode": "form", "sessionId": "s1", "message": "Which logging library?", "requestedSchema": {
        "type": "object",
        "properties": {
            "question_0": {"type": "string", "title": "Logging", "oneOf": [
                {"const": "log", "title": "log", "description": "A facade.",
                 "_meta": {"_claude/askUserQuestionOption": {"preview": "use log::info;"}}},
                {"const": "tracing", "title": "tracing", "description": "Spans.",
                 "_meta": {"_claude/askUserQuestionOption": {"preview": "use tracing::info;"}}},
            ]},
            "question_0_custom": {"type": "string", "title": "Other", "description": "Your own answer, or a note.",
                "_meta": {"_askUserQuestionCustomAnswer": {"questionId": "question_0", "isCustomAnswer": true}}},
            "name": {"type": "string", "title": "Name"},
            "confirm": {"type": "boolean", "title": "Confirm"},
        },
        "required": ["name"],
    }});
    format!("send {}", serde_json::json!({"jsonrpc": "2.0", "id": id, "method": "elicitation/create", "params": params}))
}

/// The response the agent recorded to its own request `id`.
fn response_to(received: &Path, id: &str) -> Result<serde_json::Value> {
    let text = std::fs::read_to_string(received).map_err(|e| format!("reading {}: {e}", received.display()))?;
    let responses: Vec<serde_json::Value> = text
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter(|value| value["id"] == id && value.get("method").is_none())
        .collect();
    match responses.as_slice() {
        [response] => Ok(response.clone()),
        _ => Err(format!("responses to {id}: {responses:?}")),
    }
}

/// `agent-question-answered` (task 6.1): the agent's form shows as a card;
/// the case picks `tracing` by a press on its row (its preview shows),
/// types a note beside it, and moves on with Next; types the required
/// name with `--key` and moves on; checks the box and moves on to Review
/// (OpenSpec change `agents-question-steps`); and presses Submit there.
/// The script's `expect-response` gates the rest
/// of the turn on the answer, which reaches the agent as `accept` with
/// every value, and the dump's summary replaces the card.
pub fn question_answered(ctx: &Ctx) -> Result<Outcome> {
    let received = ctx.dir.join("question.jsonl");
    std::fs::remove_file(&received).ok();
    let profile = Script::ready(&received)
        .step("expect session/prompt")
        .step(asks_form("q1"))
        .step(r#"expect-response "q1""#)
        .step(says("Thanks"))
        .step(stop("end_turn"))
        .profile(ctx, "question")?;
    let out = Run::new(ctx, "run")
        .config(&profile)
        .agent("Fake")
        .no_git_row()
        .first_prompt("hi")
        .wait_for_dump("--- card entry=2 submit=disabled step=\"question_0\" 1/3")
        .click_element("question:2:option:question_0=tracing")
        .wait_for_dump("--- preview entry=2 key=\"question_0\" \"use tracing::info;\"")
        .click_element("question:2:note:question_0")
        .key("o")
        .key("k")
        .wait_for_dump("value=\"tracing\" note=\"ok\"")
        .click_element("question:2:next")
        .wait_for_dump("step=\"name\" 2/3")
        .click_element("question:2:field:name")
        .key("a")
        .key("d")
        .key("a")
        .wait_for_dump("key=\"name\" kind=text required value=\"ada\"")
        .click_element("question:2:next")
        .wait_for_dump("step=\"confirm\" 3/3")
        .click_element("question:2:field:confirm")
        .wait_for_dump("key=\"confirm\" kind=boolean value=yes")
        .click_element("question:2:next")
        .wait_for_dump("step=review")
        .click_element("question:2:submit")
        .dump_when("--- summary entry=2 \"Name\" \"ada\"")
        .dump_when(ENDED)
        .dump_at(40.0)
        .run()?;
    waited(&out)?;
    let summary: Vec<&str> = out.dump.agent.iter().filter_map(|line| line.strip_prefix("summary entry=2 ")).collect();
    ensure!(
        summary == [r#""Logging" "tracing (note: ok)""#, r#""Name" "ada""#, r#""Confirm" "Yes""#],
        "the summary: {summary:?} in {:?}",
        out.dump.agent
    );
    ensure!(!out.dump.agent.iter().any(|line| line.starts_with("card ")), "the card is still drawn: {:?}", out.dump.agent);
    let response = response_to(&received, "q1")?;
    let content = serde_json::json!({"question_0": "tracing", "question_0_custom": "ok", "name": "ada", "confirm": true});
    ensure!(
        response["result"] == serde_json::json!({"action": "accept", "content": content}),
        "the agent was answered {response}"
    );
    Ok(Outcome::Pass)
}

/// `agent-question-withdrawn` (task 6.2): the agent's form outlives its
/// turn; the case's next prompt goes at once (no turn runs), and the
/// agent, reading it, withdraws the form with `$/cancel_request`. The card
/// becomes the row reading `No longer needed`, and the form is answered
/// nothing more.
pub fn question_withdrawn(ctx: &Ctx) -> Result<Outcome> {
    let received = ctx.dir.join("withdrawn.jsonl");
    std::fs::remove_file(&received).ok();
    let profile = Script::ready(&received)
        .step("expect session/prompt")
        .step(asks_form("q1"))
        .step(stop("end_turn"))
        .step("expect session/prompt")
        .step(r#"send {"jsonrpc":"2.0","method":"$/cancel_request","params":{"requestId":"q1"}}"#)
        .step(says("Never mind."))
        .step(stop("end_turn"))
        .profile(ctx, "withdrawn")?;
    let out = Run::new(ctx, "run")
        .config(&profile)
        .agent("Fake")
        .first_prompt("hi")
        .wait_for_dump("--- card entry=2 submit=disabled")
        .wait_for(ENDED)
        .send("go on")
        .key("enter")
        .dump_when("--- summary entry=2 no-longer-needed")
        .dump_when("agent \"Never mind.\"")
        .dump_at(30.0)
        .run()?;
    waited(&out)?;
    let entry = out.dump.agent_entry(2).unwrap_or_default();
    ensure!(entry.contains("question outcome=withdrawn"), "the question: {entry:?} in {:?}", out.dump.agent);
    ensure!(!out.dump.agent.iter().any(|line| line.starts_with("card ")), "the card is still drawn: {:?}", out.dump.agent);
    ensure!(prompts_sent(&received)? == ["hi", "go on"], "prompts sent: {:?}", prompts_sent(&received));
    let text = std::fs::read_to_string(&received).map_err(|e| format!("reading {}: {e}", received.display()))?;
    ensure!(!text.lines().any(|line| line.contains("\"id\":\"q1\"")), "the withdrawn form was answered:\n{text}");
    Ok(Outcome::Pass)
}

/// `agent-quota-status` (OpenSpec change `agents-quota-status`, task 6.1):
/// the fake agent offers its quota, has no answer at its greeting, and
/// answers the ask after the first turn (nothing pushed during it) with a
/// five-hour window at 42% resetting in about 2 hours; the zone's limits
/// come from the quota, the window named by its length and shown.
pub fn quota_status(ctx: &Ctx) -> Result<Outcome> {
    let received = ctx.dir.join("quota.jsonl");
    std::fs::remove_file(&received).ok();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|e| e.to_string())?.as_secs();
    let reset = now + 2 * 3_600 + 600;
    let window = format!(r#"{{"meterId":"five_hour","usedPercent":42,"window":"PT5H","resetsAt":"{}","status":"ok"}}"#, utc(reset));
    let profile = Script::offering(&received, r#"{"quota":{}}"#)
        .step("expect quota/status")
        .step(r#"respond-error -32601 "Method not found""#)
        .step("expect session/prompt")
        .step(says(HELLO))
        .step(stop("end_turn"))
        .step("expect quota/status")
        .step(format!(r#"respond {{"pools":[{{"poolId":"plan","label":"Plan usage","state":"available","meters":[{window}]}}]}}"#))
        .alone_profile(ctx, "quota")?;
    let out = Run::new(ctx, "run")
        .config(&profile)
        .agent("Fake")
        .first_prompt("hi")
        .wait_for(ENDED)
        .dump_when("source=quota")
        .dump_at(15.0)
        .run()?;
    waited(&out)?;
    let line = |start: &str| out.dump.agent.iter().find(|line| line.starts_with(start)).cloned();
    let limits = line("limits ").unwrap_or_default();
    ensure!(
        limits.starts_with("limits level=normal label=\"5h 42% \u{b7} resets 2h\" source=quota observed=")
            && limits.ends_with(" pools=[plan:available:1]"),
        "the limits line: {limits:?} in {:?}",
        out.dump.agent
    );
    let window = line("limit window=").unwrap_or_default();
    ensure!(window == format!("limit window=5h percent=42 resets={reset} status=allowed shown"), "the window: {window:?}");
    let asked = std::fs::read_to_string(&received).map_err(|e| format!("reading {}: {e}", received.display()))?;
    ensure!(asked.lines().filter(|line| line.contains("\"quota/status\"")).count() == 2, "asked twice:\n{asked}");
    Ok(Outcome::Pass)
}

/// `git` with `args` in `dir`, hermetic (no global or system config, no
/// repository found above the case directory): `Ok(false)` when there is
/// no git to run.
fn git_in(ctx: &Ctx, dir: &Path, args: &[&str]) -> Result<bool> {
    let empty = ctx.dir.join("gitconfig");
    if !empty.exists() {
        std::fs::write(&empty, "").map_err(|e| format!("writing {}: {e}", empty.display()))?;
    }
    let out = std::process::Command::new("git")
        .args(["-c", "user.name=Brindle E2E", "-c", "user.email=e2e@example.invalid", "-c", "init.defaultBranch=main"])
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", &empty)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CEILING_DIRECTORIES", &ctx.dir)
        .output();
    match out {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(format!("running git {args:?}: {e}")),
        Ok(out) if out.status.success() => Ok(true),
        Ok(out) => Err(format!("git {args:?} in {}: {}", dir.display(), String::from_utf8_lossy(&out.stderr))),
    }
}

/// A zone at the top level of a repository (OpenSpec change
/// `agents-git-status`, task 6.1): `main` one commit ahead of a local
/// upstream with one changed file shows `--- git … state=repo
/// branch="main" ahead=1 …` with no `repo=`; after the agent's tool call
/// writes a file and ends `completed`, the counts change, pushed by the
/// core with no focus change in the zone.
pub fn git_status(ctx: &Ctx) -> Result<Outcome> {
    let (repo, upstream) = (ctx.dir.join("repo"), ctx.dir.join("upstream.git"));
    for dir in [&repo, &upstream] {
        std::fs::create_dir_all(dir).map_err(|e| format!("creating {}: {e}", dir.display()))?;
    }
    if !git_in(ctx, &upstream, &["init", "--bare", "-q"])? {
        return Ok(Outcome::Skip("no git on PATH".into()));
    }
    std::fs::write(repo.join("a.txt"), "one\n").map_err(|e| e.to_string())?;
    let upstream_url = upstream.to_string_lossy().into_owned();
    for args in [
        &["init", "-q"][..],
        &["add", "a.txt"],
        &["commit", "-q", "-m", "one"],
        &["remote", "add", "origin", &upstream_url],
        &["push", "-q", "-u", "origin", "main"],
    ] {
        git_in(ctx, &repo, args)?;
    }
    std::fs::write(repo.join("a.txt"), "two\n").map_err(|e| e.to_string())?;
    git_in(ctx, &repo, &["commit", "-q", "-am", "two"])?;
    std::fs::write(repo.join("a.txt"), "three\n").map_err(|e| e.to_string())?;

    // The agent's tool call creates notes.txt (its prompts' record) in
    // the repository, then ends `completed`.
    let notes = repo.join("notes.txt");
    let profile = Script::ready(&ctx.dir.join("received.jsonl"))
        .step("expect session/prompt")
        .step(tool_call("c1", "Write notes.txt", "in_progress", "[]", ""))
        .step(format!("record-prompts {}", notes.display()))
        .step(update(r#"{"sessionUpdate":"tool_call_update","toolCallId":"c1","status":"completed"}"#))
        .step(says(HELLO))
        .step(stop("end_turn"))
        .alone_profile(ctx, "git")?;
    let before = "state=repo branch=\"main\" ahead=1 behind=0 staged=0 unstaged=1 untracked=0 conflicted=0";
    let after = "state=repo branch=\"main\" ahead=1 behind=0 staged=0 unstaged=1 untracked=1 conflicted=0";
    let repo_arg = repo.to_string_lossy().into_owned();
    // The core's reads are hermetic as the case's own are (review L5): it
    // inherits these from Brindle, and keeps them, since neither is one of
    // git's repository-local variables it clears.
    let empty_config = ctx.dir.join("gitconfig").to_string_lossy().into_owned();
    let out = Run::new(ctx, "run")
        .config(&profile)
        .env("GIT_CONFIG_GLOBAL", &empty_config)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .agent("Fake")
        .arg("-d")
        .arg(&repo_arg)
        .wait_for(READY)
        .wait_for_dump(before)
        .send("go")
        .key("enter")
        .wait_for(ENDED)
        .dump_when(after)
        .dump_at(20.0)
        .run()?;
    waited(&out)?;
    let line = out.dump.agent.iter().find(|line| line.starts_with("git ")).cloned().unwrap_or_default();
    ensure!(line.starts_with("git zone=") && line.contains(after), "the git line: {line:?} in {:?}", out.dump.agent);
    ensure!(!line.contains("repo=\""), "no name at the top level: {line:?}");
    ensure!(notes.exists(), "the agent wrote {}", notes.display());
    Ok(Outcome::Pass)
}

/// `seconds` since the epoch as RFC 3339 in UTC, as ACP's `resetsAt` is
/// (Howard Hinnant's `civil_from_days`).
fn utc(seconds: u64) -> String {
    let (days, rest) = (seconds / 86_400, seconds % 86_400);
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z", rest / 3_600, rest % 3_600 / 60, rest % 60)
}
