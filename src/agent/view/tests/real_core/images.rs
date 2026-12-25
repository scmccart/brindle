//! A prompt's images on a real core (OpenSpec change `e2e-move-down`, task
//! 3.6): a PNG dropped on the zone, as `--attach-file` drops it, uploaded
//! through the client, kept by the core, and sent to the agent as image
//! content, at once or after waiting with its prompt, and a discarded
//! one's kept file removed. The agent sums up each prompt it is sent
//! (`record-prompts`: an image's MIME type, size and the hash of its
//! decoded bytes). The zone, its script's gates and its dump are
//! [`Real`]'s.

use std::path::Path;

use super::sessions::WORKING;
use super::*;

/// An agent that takes embedded context and images.
const IMAGES: &str = r#"{"promptCapabilities":{"embeddedContext":true,"image":true}}"#;

/// An 8×8 PNG, a red and green gradient on blue.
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

impl Files {
    /// Where the agent sums up the prompts it is sent.
    fn prompts(&self) -> PathBuf {
        self.work.join("prompts.jsonl")
    }
}

/// An agent that sums up each prompt it is sent, takes images and is
/// ready at once.
fn imaging(files: &Files) -> Vec<String> {
    vec![
        format!("record-prompts {}", files.prompts().display()),
        "expect initialize".into(),
        format!(r#"respond {{"protocolVersion":1,"agentInfo":{{"name":"Fake Agent","version":"1.0"}},"agentCapabilities":{IMAGES}}}"#),
        "expect session/new".into(),
        r#"respond {"sessionId":"s1"}"#.into(),
    ]
}

/// What the agent's turn ends with.
const DONE: &str = "agent \"Done.\"";

/// The prompts the agent summed up in `path`, each its parts.
fn summaries(path: &Path) -> Vec<Vec<Value>> {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    text.lines().map(|line| serde_json::from_str::<Value>(line).unwrap()["parts"].as_array().cloned().unwrap_or_default()).collect()
}

/// The parts of `kind` among `parts`.
fn of<'a>(parts: &'a [Value], kind: &str) -> Vec<&'a Value> {
    parts.iter().filter(|part| part["type"] == kind).collect()
}

/// The hashes of the files kept under the attachments directory `root`
/// (each store's files but its `expires` marker), sorted.
fn kept_hashes(root: &Path) -> Vec<String> {
    let mut hashes = Vec::new();
    for store in std::fs::read_dir(root).into_iter().flatten().flatten() {
        let entries = std::fs::read_dir(store.path()).into_iter().flatten().flatten();
        let files = entries.map(|entry| entry.path()).filter(|path| path.file_name().is_some_and(|name| name != "expires"));
        hashes.extend(files.filter_map(|path| std::fs::read(path).ok()).map(|bytes| hash(&bytes)));
    }
    hashes.sort();
    hashes
}

impl Real {
    /// Writes `bytes` as `name` in the test's directory and drops it on
    /// the zone, as `--attach-file` does (`Agent::drop_paths`), until its
    /// draft shows.
    fn drop_file(&mut self, name: &str, bytes: &[u8]) {
        let path = self.files.work.join(name);
        std::fs::write(&path, bytes).unwrap();
        self.agent.update(self.cx, |agent, cx| agent.drop_paths(vec![path], cx));
        self.until(&[&format!("kind=image type=png name={name:?} bytes={}", bytes.len())]);
    }

}

/// `windows-agent-image-attach` (deleted, as the Windows job runs this): a PNG dropped on the zone is a draft image; sent, it is
/// uploaded through the client, the user entry shows its image reference,
/// closed, the draft empties, and the agent receives image content with
/// the file's MIME type and hash, beside the text; the core keeps the file;
/// once the turn has ended no working row shows and the view has let the
/// motion clock go.
#[test]
fn a_dropped_png_goes_to_the_agent_as_image_content() {
    let Some(mut real) = Real::new("image", None, None, |files| {
        let mut steps = imaging(files);
        steps.extend(["expect session/prompt".into(), says("Done."), stop("end_turn")]);
        steps
    }) else {
        return;
    };
    real.until(&[READY]);
    real.drop_file("shot.png", &SHOT);
    real.cx.simulate_input("what is it?");
    real.cx.simulate_keystrokes("enter");
    let dump = real.until(&[DONE, ENDED]);
    assert_eq!(entry(&dump, 1), "user attachments=1 \"what is it?\"", "{dump}");
    let attached: Vec<&str> = dump.lines().filter_map(|line| line.strip_prefix("--- attached entry=1 ")).collect();
    assert!(
        attached.len() == 1
            && attached[0].starts_with("index=0 kind=image id=")
            && attached[0].ends_with(r#"type=png name="shot.png" bytes=166 state=closed"#),
        "{dump}"
    );
    assert!(!dump.contains("--- draft "), "the draft stayed: {dump}");
    assert!(!dump.contains("--- working "), "a working row: {dump}");
    real.cx.run_until_parked();
    assert!(!real.cx.update(|_, cx| Motion::running(cx)), "the motion clock still runs");
    let sent = summaries(&real.files.prompts());
    let [parts] = sent.as_slice() else { panic!("prompts {sent:?}") };
    let images = of(parts, "image");
    let [image] = images.as_slice() else { panic!("parts {parts:?}") };
    assert!(image["mimeType"] == "image/png" && image["bytes"] == SHOT.len() && image["hash"] == hash(&SHOT).as_str(), "{image}");
    assert_eq!(of(parts, "text").len(), 1, "{parts:?}");
    assert_eq!(kept_hashes(&real_cache(&real.core)), [hash(&SHOT)]);
    real.stop();
}

/// `agent-image-queue`: an image dropped and sent during a turn is
/// uploaded, then waits with its prompt (`attachments=1`) and reaches the
/// agent as image content with its hash when the turn ends; one waiting
/// prompt's image, kept by the core, is removed when the prompt is
/// discarded.
#[test]
fn a_waiting_prompts_image_goes_at_the_turns_end_or_goes_away_with_it() {
    let Some(mut real) = Real::new("image-queue", Some("one"), None, |files| {
        let mut steps = imaging(files);
        steps.extend(["expect session/prompt".into(), wait_file(&files.gate("queue")), stop("end_turn")]);
        steps.extend(["expect session/prompt".into(), says("Done."), stop("end_turn")]);
        steps.extend(["expect session/prompt".into(), wait_file(&files.gate("never"))]);
        steps
    }) else {
        return;
    };
    real.until(&[WORKING]);
    real.drop_file("shot.png", &SHOT);
    real.cx.simulate_input("two");
    real.cx.simulate_keystrokes("enter");
    real.until(&["--- queued waiting attachments=1 \"two\""]);
    real.open("queue");
    real.until(&[DONE, ENDED]);
    let sent = summaries(&real.files.prompts());
    assert!(sent.len() == 2 && of(&sent[0], "image").is_empty(), "{sent:?}");
    let images = of(&sent[1], "image");
    assert!(images.len() == 1 && images[0]["hash"] == hash(&SHOT).as_str(), "the second prompt: {:?}", sent[1]);

    real.cx.simulate_input("three");
    real.cx.simulate_keystrokes("enter");
    real.until(&[WORKING]);
    let lone = png(4096, 5);
    real.drop_file("lone.png", &lone);
    real.cx.simulate_input("four");
    real.cx.simulate_keystrokes("enter");
    real.until(&["--- queued waiting attachments=1 \"four\""]);
    let (lone, cache) = (hash(&lone), real_cache(&real.core));
    real.until_that("the waiting image kept", |_| kept_hashes_have(&cache, &lone));
    real.cx.dispatch_action(AgentUnqueue);
    real.until_that("the waiting prompt discarded", |dump| !dump.contains("--- queued"));
    real.until_that("the discarded image removed", |_| !kept_hashes_have(&cache, &lone));
    assert_eq!(summaries(&real.files.prompts()).len(), 3, "the discarded prompt went");
    real.stop();
}

/// `remotes-pace-transfers` 5.2: over a relay, whose link is paced, an image
/// of 3 MiB goes to the agent and is read back byte for byte the same, in
/// pieces that the core acknowledged and answered.
#[cfg(target_os = "linux")]
#[test]
fn an_image_goes_and_comes_back_whole_over_a_paced_link() {
    let Some(core) = RealCore::new("image-relay") else { return };
    let files = Files { work: core.work().to_path_buf() };
    let mut steps = imaging(&files);
    steps.extend(["expect session/prompt".into(), says("Done."), stop("end_turn")]);
    let request = core.agent_request(&core.agent_script(&steps));
    let connection = Some(core.connect_by_relay("zone-by-relay"));
    let zone = Setup { first: None, agent: None, profile: FAKE_PROFILE.into(), respawns: false, fault: None, hold: None, connection };
    let mut real = Real::start(core, files, request, zone);
    real.until_running();
    real.until(&[READY]);
    let shot = png(3 << 20, 9);
    real.drop_file("shot.png", &shot);
    real.cx.simulate_input("what is it?");
    real.cx.simulate_keystrokes("enter");
    real.until(&[DONE, ENDED]);
    let sent = summaries(&real.files.prompts());
    assert_eq!(of(&sent[0], "image")[0]["hash"], hash(&shot).as_str());

    let entry = EntryId(1);
    real.agent.update(real.cx, |agent, cx| agent.press_row(entry, 0, cx));
    real.until(&["state=shown"]);
    real.agent.read_with(real.cx, |agent, _| {
        let crate::agent::model::AttachedState::Image(bytes) = agent.model().row_state(entry, 0) else { panic!("no image") };
        assert!(bytes.0[..] == shot[..], "it came back another");
    });
    real.stop();
}

/// The roles' attachments directory in `core`'s cache.
fn real_cache(core: &RealCore) -> PathBuf {
    core.cache().join("attachments")
}

/// Whether a file of hash `wanted` is kept under `root`.
fn kept_hashes_have(root: &Path, wanted: &str) -> bool {
    kept_hashes(root).iter().any(|kept| kept == wanted)
}
