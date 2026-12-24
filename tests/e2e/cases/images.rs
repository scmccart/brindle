//! A prompt's images and large texts (OpenSpec change `agents-prompt-images`):
//! a PNG attached as if dropped (`--attach-file`, the debug hooks can't
//! paste or drop), sent to the agent as image content, on Windows; a
//! restore. A 1 MiB output kept whole is three lower-tier tests now
//! (`src/terminal/mod.rs`'s read, `src/server/client/session.rs`'s two
//! pieces, and `remote-agent/tests/agents/prompt_context.rs`'s 3 MiB text kept and
//! linked: e2e-move-down task 8.4). An image waiting with its
//! prompt, and the Linux image send's client share, are
//! `src/agent/view/tests/real_core/images.rs`'s, and the image bounds
//! `src/workspace/window_tests/agents.rs`'s. The agent zones run the
//! fake ACP agent, which sums up each prompt it is sent (`record-prompts`:
//! an image's MIME type, size and the hash of its decoded bytes), so a case
//! checks a large prompt without the agent recording all of it.

use std::path::{Path, PathBuf};

use serde_json::Value;

use super::agent::{READY, Script, gate, waited};
use crate::brindle::Run;
use crate::{Ctx, Outcome, Result, ensure};

/// An agent that takes embedded context and images.
const IMAGES: &str = r#"{"promptCapabilities":{"embeddedContext":true,"image":true}}"#;

/// An 8×8 PNG, a red and green gradient on blue: a picture GPUI draws.
const SHOT: [u8; 166] = [
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 8, 0, 0, 0, 8, 8, 2, 0, 0, 0, 75, 109, 41,
    220, 0, 0, 0, 109, 73, 68, 65, 84, 120, 218, 21, 206, 81, 17, 0, 81, 8, 66, 81, 163, 24, 133, 40, 68, 49, 202, 141,
    66, 20, 162, 236, 91, 63, 57, 12, 227, 204, 176, 131, 6, 15, 55, 48, 100, 232, 48, 179, 236, 162, 197, 203, 45, 44,
    89, 186, 15, 196, 10, 9, 139, 19, 136, 136, 234, 129, 89, 35, 99, 115, 6, 19, 83, 63, 56, 246, 208, 225, 227, 14,
    142, 28, 189, 7, 255, 236, 27, 120, 213, 23, 254, 23, 232, 123, 98, 194, 6, 5, 135, 203, 31, 39, 52, 15, 202, 22,
    21, 151, 235, 95, 78, 105, 249, 0, 222, 168, 96, 1, 180, 155, 180, 109, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96,
    130,
];

/// The fake agent's hash of bytes (`script::hash`): 64-bit FNV-1a, as 16
/// hex digits.
fn hash(bytes: &[u8]) -> String {
    let hash = bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3));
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

/// The agent profile `Fake` running `script`.
fn profile(ctx: &Ctx, label: &str, script: Script) -> Result<String> {
    super::attach::profile(ctx, "Fake", label, script)
}

/// Every kept file under the case's attachments directory (each store's
/// files but its `expires` marker), sorted.
fn kept_files(ctx: &Ctx) -> Vec<PathBuf> {
    let root = crate::common::server::cache_dir(&ctx.server_dir).join("attachments");
    let mut files = Vec::new();
    let Ok(stores) = std::fs::read_dir(&root) else { return files };
    for store in stores.flatten() {
        let Ok(entries) = std::fs::read_dir(store.path()) else { continue };
        files.extend(entries.flatten().map(|e| e.path()).filter(|p| p.file_name().is_some_and(|n| n != "expires")));
    }
    files.sort();
    files
}

/// The kept files' hashes, sorted.
fn kept_hashes(ctx: &Ctx) -> Vec<String> {
    let mut hashes: Vec<String> = kept_files(ctx).iter().filter_map(|p| std::fs::read(p).ok()).map(|b| hash(&b)).collect();
    hashes.sort();
    hashes
}

/// The spec's "After a relaunch", as far as the hooks reach (a row is
/// opened by a pointer press, which they can't make): quit with a sent
/// image in the conversation and a waiting prompt's; the relaunched zone
/// shows both references, and both files are still kept.
pub fn restore(ctx: &Ctx) -> Result<Outcome> {
    let prompts = ctx.dir.join("restore.jsonl");
    let script = ready(&prompts, IMAGES).step("expect session/prompt").step(format!("wait-file {}", gate(ctx, "never").display()));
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
        // Streaming only once `one` is answered: enter before is
        // remembered, and the first image is still the draft's.
        .wait_for("--- prompt status=streaming")
        .attach_file(&second)
        .wait_for("draft index=0 kind=image")
        .send("two")
        .key("enter")
        .dump_when(waiting)
        .dump_at(14.0)
        .run()?;
    waited(&out)?;
    let out = Run::new(ctx, "restored").config(&config).restore().dump_when(waiting).dump_at(6.0).run()?;
    waited(&out)?;
    ensure!(out.dump.agent_entry(1) == Some("user attachments=1 \"one\""), "restored: entries {:?}", out.dump.agent);
    let attached = out.dump.agent_attached(1);
    ensure!(
        attached.len() == 1 && attached[0].ends_with(r#"type=png name="one.png" bytes=2048 state=closed"#),
        "restored: attached {attached:?}"
    );
    let mut expected = vec![hash(&one), hash(&two)];
    expected.sort();
    ensure!(kept_hashes(ctx) == expected, "restored: kept {:?}", kept_files(ctx));
    ensure!(summaries(&prompts)?.len() == 1, "restored: prompts {:?}", summaries(&prompts)?);
    Ok(Outcome::Pass)
}

/// The harness's own helpers for these cases (`--self-test`): the hash
/// matches the fake agent's (FNV-1a's published values), and the
/// generated images are PNGs by their bytes, each its own.
pub fn self_test() -> Result {
    ensure!(hash(b"") == "cbf29ce484222325" && hash(b"a") == "af63dc4c8601ec8c", "{} {}", hash(b""), hash(b"a"));
    let (one, two) = (png(64, 1), png(64, 2));
    ensure!(one.starts_with(b"\x89PNG\r\n\x1a\n") && one.len() == 64, "{one:?}");
    ensure!(one != two && png(64, 1) == one, "seeded");
    ensure!(SHOT.starts_with(b"\x89PNG\r\n\x1a\n") && SHOT.ends_with(b"IEND\xaeB`\x82"), "the 8×8 PNG");
    Ok(())
}
