//! A prompt's images and large texts (OpenSpec change `agents-prompt-images`):
//! a PNG attached as if dropped (`--attach-file`, the debug hooks can't
//! paste or drop), sent to the agent as image content; the image bounds;
//! an image waiting with its prompt; a restore; and a 1 MiB output kept
//! whole. The agent zones run the fake ACP agent, which sums up each
//! prompt it is sent (`record-prompts`: an image's MIME type, size and the
//! hash of its decoded bytes), so a case checks a large prompt without the
//! agent recording all of it.

use std::path::{Path, PathBuf};

use serde_json::Value;

use super::agent::{READY, Script, from_shell, gate, says, stop, waited};
use super::attach::{EMBEDS, NOTICE_SHOWN, send_output};
use crate::brindle::Run;
use crate::{Ctx, Outcome, Result, ensure};

/// An agent that takes embedded context and images.
const IMAGES: &str = r#"{"promptCapabilities":{"embeddedContext":true,"image":true}}"#;

/// An 8×8 PNG, a red and green gradient on blue: a picture GPUI draws.
const SHOT: [u8; 166] = [
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 8, 0, 0, 0, 8, 8, 2, 0,
    0, 0, 75, 109, 41, 220, 0, 0, 0, 109, 73, 68, 65, 84, 120, 218, 21, 206, 81, 17, 0, 81, 8, 66,
    81, 163, 24, 133, 40, 68, 49, 202, 141, 66, 20, 162, 236, 91, 63, 57, 12, 227, 204, 176, 131,
    6, 15, 55, 48, 100, 232, 48, 179, 236, 162, 197, 203, 45, 44, 89, 186, 15, 196, 10, 9, 139, 19,
    136, 136, 234, 129, 89, 35, 99, 115, 6, 19, 83, 63, 56, 246, 208, 225, 227, 14, 142, 28, 189,
    7, 255, 236, 27, 120, 213, 23, 254, 23, 232, 123, 98, 194, 6, 5, 135, 203, 31, 39, 52, 15, 202,
    22, 21, 151, 235, 95, 78, 105, 249, 0, 222, 168, 96, 1, 180, 155, 180, 109, 0, 0, 0, 0, 73, 69,
    78, 68, 174, 66, 96, 130,
];

const MIB: usize = 1024 * 1024;

/// The fake agent's hash of bytes (`script::hash`): 64-bit FNV-1a, as 16
/// hex digits.
fn hash(bytes: &[u8]) -> String {
    let hash = bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{hash:016x}")
}

/// `len` bytes that are a PNG by their signature, the rest from `seed` (a
/// xorshift), so each file's hash is its own.
fn png(len: usize, seed: u64) -> Vec<u8> {
    let mut state = seed | 1;
    let mut bytes: Vec<u8> = (0..len)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state as u8
        })
        .collect();
    bytes[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
    bytes
}

/// Writes `bytes` as `name` in the case directory.
fn file(ctx: &Ctx, name: &str, bytes: &[u8]) -> Result<PathBuf> {
    let path = ctx.dir.join(name);
    std::fs::write(&path, bytes).map_err(|e| format!("writing {}: {e}", path.display()))?;
    Ok(path)
}

/// An agent that sums up each prompt it is sent in `prompts`, takes
/// `capabilities` and is ready at once.
fn ready(prompts: &Path, capabilities: &str) -> Script {
    Script(vec![
        format!("record-prompts {}", prompts.display()),
        "expect initialize".into(),
        format!(
            r#"respond {{"protocolVersion":1,"agentInfo":{{"name":"Fake Agent","version":"1.0"}},"agentCapabilities":{capabilities}}}"#
        ),
        "expect session/new".into(),
        r#"respond {"sessionId":"s1"}"#.into(),
    ])
}

/// What the agent's turn ends with: `Done.`, its wait.
const DONE: &str = "agent \"Done.\"";

/// `script`'s agent answering each of `turns` prompts with `Done.`.
fn answering(script: Script, turns: usize) -> Script {
    (0..turns).fold(script, |script, _| {
        script
            .step("expect session/prompt")
            .step(says("Done."))
            .step(stop("end_turn"))
    })
}

/// The prompts the agent summed up in `prompts`, each its parts.
fn summaries(prompts: &Path) -> Result<Vec<Vec<Value>>> {
    let text = std::fs::read_to_string(prompts).unwrap_or_default();
    text.lines()
        .map(|line| {
            let value: Value = serde_json::from_str(line).map_err(|e| format!("{line}: {e}"))?;
            Ok(value["parts"].as_array().cloned().unwrap_or_default())
        })
        .collect()
}

/// The parts of `kind` among `parts`.
fn of<'a>(parts: &'a [Value], kind: &str) -> Vec<&'a Value> {
    parts.iter().filter(|part| part["type"] == kind).collect()
}

/// The agent profile `Fake` running `script`.
fn profile(ctx: &Ctx, label: &str, script: Script) -> Result<String> {
    super::attach::profile(ctx, "Fake", label, script)
}

/// Every kept file under the case's attachments directory (each store's
/// files but its `expires` marker), sorted.
fn kept_files(ctx: &Ctx) -> Vec<PathBuf> {
    let root = crate::common::server::cache_dir(&ctx.server_dir).join("attachments");
    let mut files = Vec::new();
    let Ok(stores) = std::fs::read_dir(&root) else {
        return files;
    };
    for store in stores.flatten() {
        let Ok(entries) = std::fs::read_dir(store.path()) else {
            continue;
        };
        files.extend(
            entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.file_name().is_some_and(|n| n != "expires")),
        );
    }
    files.sort();
    files
}

/// The kept files' hashes, sorted.
fn kept_hashes(ctx: &Ctx) -> Vec<String> {
    let mut hashes: Vec<String> = kept_files(ctx)
        .iter()
        .filter_map(|p| std::fs::read(p).ok())
        .map(|b| hash(&b))
        .collect();
    hashes.sort();
    hashes
}

/// The spec's "An image, for a local agent" and the image's way to the
/// agent: a PNG attached as if dropped is a draft image, not a link, with
/// its type and size; sent, the user message shows its image reference,
/// closed, the draft is empty, and the agent receives image content with
/// the file's MIME type and hash. The send runs no motion clock: once the
/// turn has ended the window idles.
pub fn attach(ctx: &Ctx) -> Result<Outcome> {
    let prompts = ctx.dir.join("prompts.jsonl");
    let shot = file(ctx, "shot.png", &SHOT)?;
    let config = profile(ctx, "attach", answering(ready(&prompts, IMAGES), 1))?;
    let out = Run::new(ctx, "attach")
        .config(&config)
        .agent("Fake")
        .wait_for(READY)
        .attach_file(&shot)
        .wait_for(r#"draft index=0 kind=image type=png name="shot.png" bytes=166"#)
        .send("what is it?")
        .key("enter")
        .wait_for(DONE)
        .dump_at(12.0)
        .run()?;
    waited(&out)?;
    ensure!(
        out.dump.agent_entry(1) == Some("user attachments=1 \"what is it?\""),
        "entries {:?}",
        out.dump.agent
    );
    let attached = out.dump.agent_attached(1);
    ensure!(
        attached.len() == 1
            && attached[0].starts_with("index=0 kind=image id=")
            && attached[0].ends_with(r#"type=png name="shot.png" bytes=166 state=closed"#),
        "attached {attached:?}"
    );
    ensure!(
        out.dump.agent_draft().is_empty(),
        "the draft stayed {:?}",
        out.dump.agent
    );
    ensure!(
        out.dump
            .agent
            .iter()
            .all(|line| !line.starts_with("working")),
        "a working row: {:?}",
        out.dump.agent
    );
    ensure!(
        out.dump.motion.as_deref() == Some("stopped"),
        "motion {:?}",
        out.dump.motion
    );
    let sent = summaries(&prompts)?;
    let [parts] = sent.as_slice() else {
        return Err(format!("prompts {sent:?}"));
    };
    let images = of(parts, "image");
    let [image] = images.as_slice() else {
        return Err(format!("parts {parts:?}"));
    };
    ensure!(
        image["mimeType"] == "image/png"
            && image["bytes"] == SHOT.len()
            && image["hash"] == hash(&SHOT).as_str(),
        "image {image}, expected {}",
        hash(&SHOT)
    );
    ensure!(of(parts, "text").len() == 1, "parts {parts:?}");
    ensure!(
        kept_hashes(ctx) == [hash(&SHOT)],
        "kept {:?}",
        kept_files(ctx)
    );
    Ok(Outcome::Pass)
}

/// The spec's image bounds for an agent on this machine: an image over 5
/// MiB, and a third image bringing the prompt's to more than 8 MiB, are
/// each refused on the notice line with the attachments before them kept;
/// a file that is no image by its bytes, a TIFF here, is a link, as for
/// any file a local agent can read (the clipboard's TIFF, refused by
/// Paste Image, is `paste_plan`'s unit tests'; a remote agent's is
/// `remote-agent-image`'s).
pub fn bounds(ctx: &Ctx) -> Result<Outcome> {
    let big = file(ctx, "big.png", &png(5 * MIB + 1, 1))?;
    let config = profile(ctx, "big", ready(&ctx.dir.join("big.jsonl"), IMAGES))?;
    let out = Run::new(ctx, "big")
        .config(&config)
        .agent("Fake")
        .wait_for(READY)
        .attach_file(&big)
        .dump_after_last_step(NOTICE_SHOWN)
        .run()?;
    waited(&out)?;
    ensure!(
        out.dump.agent_draft().is_empty(),
        "big: draft {:?}",
        out.dump.agent
    );
    ensure!(
        out.dump.config.as_deref()
            == Some("big.png is 5 MiB, and an attachment takes at most 5 MiB"),
        "big: config line {:?}",
        out.dump.config
    );

    let (a, b, c) = (
        file(ctx, "a.png", &png(3 * MIB, 2))?,
        file(ctx, "b.png", &png(3 * MIB, 3))?,
        file(ctx, "c.png", &png(3 * MIB, 4))?,
    );
    let tiff = file(ctx, "scan.tiff", b"II*\0\x08\0\0\0 a TIFF's header")?;
    let config = profile(ctx, "third", ready(&ctx.dir.join("third.jsonl"), IMAGES))?;
    let out = Run::new(ctx, "third")
        .config(&config)
        .agent("Fake")
        .wait_for(READY)
        .attach_file(&a)
        .wait_for(r#"draft index=0 kind=image type=png name="a.png""#)
        .attach_file(&b)
        .wait_for(r#"draft index=1 kind=image type=png name="b.png""#)
        .attach_file(&c)
        .attach_file(&tiff)
        .wait_for(r#"draft index=2 kind=link"#)
        .dump_after_last_step(NOTICE_SHOWN)
        .run()?;
    waited(&out)?;
    let draft = out.dump.agent_draft();
    ensure!(
        draft.len() == 3
            && draft[2]
                == format!(
                    r#"index=2 kind=link path="{}" name="scan.tiff""#,
                    tiff.display()
                ),
        "third: draft {draft:?}"
    );
    ensure!(
        out.dump.config.as_deref()
            == Some(
                "c.png would bring the prompt's images to 9 MiB, and a prompt takes at most 8 MiB of images"
            ),
        "third: config line {:?}",
        out.dump.config
    );
    Ok(Outcome::Pass)
}

/// The spec's queue with an image: one attached and sent during a turn is
/// uploaded, then waits with its prompt, counted, and reaches the agent as
/// image content when the turn ends; a discarded one leaves no kept file.
pub fn queue(ctx: &Ctx) -> Result<Outcome> {
    let prompts = ctx.dir.join("queue.jsonl");
    let shot = file(ctx, "shot.png", &SHOT)?;
    let g1 = gate(ctx, "queue-1");
    let script = ready(&prompts, IMAGES)
        .step("expect session/prompt")
        .step(format!("wait-file {}", g1.display()))
        .step(stop("end_turn"));
    let config = profile(ctx, "queue", answering(script, 1))?;
    let run = Run::new(ctx, "queue")
        .config(&config)
        .agent("Fake")
        .first_prompt("one")
        .wait_for("turn=working")
        .attach_file(&shot)
        .wait_for("draft index=0 kind=image")
        .send("two")
        .key("enter")
        .wait_for("queued waiting attachments=1 \"two\"");
    let out = from_shell(run, &format!("touch '{}'", g1.display()), true)
        .wait_for(DONE)
        .dump_at(16.0)
        .run()?;
    waited(&out)?;
    let sent = summaries(&prompts)?;
    ensure!(
        sent.len() == 2 && of(&sent[0], "image").is_empty(),
        "queue: prompts {sent:?}"
    );
    let images = of(&sent[1], "image");
    ensure!(
        images.len() == 1 && images[0]["hash"] == hash(&SHOT).as_str(),
        "queue: second prompt {:?}",
        sent[1]
    );

    let prompts = ctx.dir.join("discard.jsonl");
    let script = ready(&prompts, IMAGES)
        .step("expect session/prompt")
        .step(format!("wait-file {}", gate(ctx, "never").display()));
    let config = profile(ctx, "discard", script)?;
    let lone = file(ctx, "lone.png", &png(4096, 5))?;
    let out = Run::new(ctx, "discard")
        .config(&config)
        .agent("Fake")
        .first_prompt("one")
        .wait_for("turn=working")
        .attach_file(&lone)
        .wait_for("draft index=0 kind=image")
        .send("two")
        .key("enter")
        .wait_for("queued waiting attachments=1 \"two\"")
        .action("agent_unqueue")
        .dump_at(10.0)
        .run()?;
    waited(&out)?;
    ensure!(
        !out.dump.agent.iter().any(|l| l.starts_with("queued")),
        "discard: queued {:?}",
        out.dump.agent
    );
    let lone_hash = hash(&png(4096, 5));
    ctx.scale()
        .eventually(5.0, "the discarded image removed", || {
            !kept_hashes(ctx).contains(&lone_hash)
        })?;
    Ok(Outcome::Pass)
}

/// The spec's "After a relaunch", as far as the hooks reach (a row is
/// opened by a pointer press, which they can't make): quit with a sent
/// image in the conversation and a waiting prompt's; the relaunched zone
/// shows both references, and both files are still kept.
pub fn restore(ctx: &Ctx) -> Result<Outcome> {
    let prompts = ctx.dir.join("restore.jsonl");
    let script = ready(&prompts, IMAGES)
        .step("expect session/prompt")
        .step(format!("wait-file {}", gate(ctx, "never").display()));
    let config = profile(ctx, "restore", script)?;
    let (one, two) = (png(2048, 6), png(3072, 7));
    let (first, second) = (file(ctx, "one.png", &one)?, file(ctx, "two.png", &two)?);
    let waiting = "queued waiting attachments=1 \"two\"";
    let out = Run::new(ctx, "live")
        .config(&config)
        .agent("Fake")
        .keep_detached()
        .wait_for(READY)
        .attach_file(&first)
        .wait_for("draft index=0 kind=image")
        .send("one")
        .key("enter")
        .wait_for("turn=working")
        .attach_file(&second)
        .wait_for("draft index=0 kind=image")
        .send("two")
        .key("enter")
        .wait_for(waiting)
        .dump_at(14.0)
        .run()?;
    waited(&out)?;
    let out = Run::new(ctx, "restored")
        .config(&config)
        .restore()
        .wait_for(waiting)
        .dump_at(6.0)
        .run()?;
    waited(&out)?;
    ensure!(
        out.dump.agent_entry(1) == Some("user attachments=1 \"one\""),
        "restored: entries {:?}",
        out.dump.agent
    );
    let attached = out.dump.agent_attached(1);
    ensure!(
        attached.len() == 1
            && attached[0].ends_with(r#"type=png name="one.png" bytes=2048 state=closed"#),
        "restored: attached {attached:?}"
    );
    let mut expected = vec![hash(&one), hash(&two)];
    expected.sort();
    ensure!(
        kept_hashes(ctx) == expected,
        "restored: kept {:?}",
        kept_files(ctx)
    );
    ensure!(
        summaries(&prompts)?.len() == 1,
        "restored: prompts {:?}",
        summaries(&prompts)?
    );
    Ok(Outcome::Pass)
}

/// A command printing `lines` lines of 59 zeros, each 60 bytes with its
/// newline, then `gen-done`, which its own line doesn't show.
fn zeros(lines: usize) -> String {
    format!("yes $(printf '%059d' 0) | head -n {lines}; printf '%s-%s\\012' gen done")
}

/// The spec's "Output that used to be too long": a 1 MiB command output,
/// four times what one used to take, is attached whole and reaches the
/// agent as a link to its kept file, of that size.
pub fn text_large(ctx: &Ctx) -> Result<Outcome> {
    let prompts = ctx.dir.join("large.jsonl");
    let config = profile(ctx, "large", answering(ready(&prompts, EMBEDS), 1))?;
    // 17,477 lines of 60 bytes are a little over 1 MiB, past the default
    // 10,000 lines of scrollback.
    let run = Run::new(ctx, "large")
        .top("scrollback_lines = 20000")
        .config(&config)
        .agent("Fake")
        .wait_for(READY);
    let lines = 17_477;
    let out = send_output(ctx, run, true, 2, &zeros(lines), "gen-done")
        .wait_for("draft index=0 kind=text")
        .send("look")
        .key("enter")
        .wait_for(DONE)
        .dump_at(24.0)
        .run()?;
    waited(&out)?;
    let sent = summaries(&prompts)?;
    let [parts] = sent.as_slice() else {
        return Err(format!("prompts {sent:?}"));
    };
    ensure!(of(parts, "resource").is_empty(), "embedded {parts:?}");
    let links = of(parts, "resource_link");
    let [link] = links.as_slice() else {
        return Err(format!("parts {parts:?}"));
    };
    let path = link["uri"]
        .as_str()
        .and_then(|uri| uri.strip_prefix("file://"))
        .ok_or_else(|| format!("link {link}"))?;
    let size = std::fs::metadata(path)
        .map_err(|e| format!("{path}: {e}"))?
        .len();
    // The zeros, then `gen-done` (8 bytes), its newline left out or not by
    // the grid's text.
    let whole = (lines * 60 + 8) as u64;
    ensure!(
        (whole..=whole + 1).contains(&size) && size > MIB as u64,
        "kept {size} bytes at {path}, expected {whole}"
    );
    let attached = out.dump.agent_attached(1);
    ensure!(
        attached.len() == 1 && attached[0].contains(&format!(" bytes={size} ")),
        "attached {attached:?} for {size} bytes"
    );
    Ok(Outcome::Pass)
}

/// The harness's own helpers for these cases (`--self-test`): the hash
/// matches the fake agent's (FNV-1a's published values), and the
/// generated images are PNGs by their bytes, each its own.
pub fn self_test() -> Result {
    ensure!(
        hash(b"") == "cbf29ce484222325" && hash(b"a") == "af63dc4c8601ec8c",
        "{} {}",
        hash(b""),
        hash(b"a")
    );
    let (one, two) = (png(64, 1), png(64, 2));
    ensure!(
        one.starts_with(b"\x89PNG\r\n\x1a\n") && one.len() == 64,
        "{one:?}"
    );
    ensure!(one != two && png(64, 1) == one, "seeded");
    ensure!(
        SHOT.starts_with(b"\x89PNG\r\n\x1a\n") && SHOT.ends_with(b"IEND\xaeB`\x82"),
        "the 8×8 PNG"
    );
    Ok(())
}
