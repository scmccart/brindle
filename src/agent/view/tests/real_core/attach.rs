//! A prompt's attachments on a real core (OpenSpec change `e2e-move-down`,
//! task 3.6): an `@` word's files found by the core in the session's
//! directory and sent as a link, a kept text going with a waiting prompt,
//! sent again after a hold, or discarded with it, and the config's
//! attachments directory and keep time reaching the core. A terminal's
//! last output is attached as Send Last Command Output to Agent attaches
//! it, a text draft named by its command. The zone, its script's gates and
//! its dump are [`Real`]'s.

use std::path::Path;

use super::continues::messages;
use super::sessions::{WORKING, record};
use super::*;
use crate::agent::model::Draft;
use crate::agent::spawn::{AgentSpawnRequest, Keeping};

/// An agent that takes embedded context, as every captured agent does.
const EMBEDS: &str = r#"{"promptCapabilities":{"embeddedContext":true}}"#;

/// An agent that records what it is sent, takes embedded context and is
/// ready at once.
pub(super) fn embedding(files: &Files) -> Vec<String> {
    vec![
        format!("record {}", files.received().display()),
        "expect initialize".into(),
        format!(r#"respond {{"protocolVersion":1,"agentInfo":{{"name":"Fake Agent","version":"1.0"}},"agentCapabilities":{EMBEDS}}}"#),
        "expect session/new".into(),
        r#"respond {"sessionId":"s1"}"#.into(),
    ]
}

/// Steps answering a prompt with `Hello!`.
fn answer() -> [String; 3] {
    ["expect session/prompt".into(), says("Hello!"), stop("end_turn")]
}

/// The parts of each `session/prompt` `path`'s agent was sent, in order.
pub(super) fn prompt_parts(path: &Path) -> Vec<Vec<Value>> {
    let prompts = record(path).into_iter().filter(|message| message["method"] == "session/prompt");
    prompts.map(|message| message["params"]["prompt"].as_array().cloned().unwrap_or_default()).collect()
}

/// The parts of `kind` among `parts`.
fn parts_of<'a>(parts: &'a [Value], kind: &str) -> Vec<&'a Value> {
    parts.iter().filter(|part| part["type"] == kind).collect()
}

/// The texts of the embedded resources among `parts`.
pub(super) fn embedded(parts: &[Value]) -> Vec<&str> {
    parts_of(parts, "resource").iter().filter_map(|part| part["resource"]["text"].as_str()).collect()
}

/// Every kept file under the attachments directory `root` (each store's
/// files but its `expires` marker), sorted.
fn kept_files(root: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for store in std::fs::read_dir(root).into_iter().flatten().flatten() {
        let entries = std::fs::read_dir(store.path()).into_iter().flatten().flatten();
        files.extend(entries.map(|entry| entry.path()).filter(|path| path.file_name().is_some_and(|name| name != "expires")));
    }
    files.sort();
    files
}

/// The texts kept under `root`, sorted.
fn kept_texts(root: &Path) -> Vec<String> {
    let mut texts: Vec<String> = kept_files(root).iter().filter_map(|path| std::fs::read_to_string(path).ok()).collect();
    texts.sort();
    texts
}

/// The path a `file://` URI names (a Windows one as `/C:/…`, its drive
/// after the slash).
fn uri_path(uri: &str) -> PathBuf {
    let path = uri.strip_prefix("file://").unwrap_or_else(|| panic!("not a file URI: {uri}"));
    let path = if path.as_bytes().get(2) == Some(&b':') { &path[1..] } else { path };
    PathBuf::from(path)
}

/// The `Keeping` the zone's start sends for `[agent]` table `agent`, as
/// `Agent::spawn` takes it from the config (`Keeping::of`).
fn keeping(agent: &str) -> Keeping {
    let loaded = crate::config::Config::parse(&format!("[agent]\n{agent}\n\n{FAKE_PROFILE}")).unwrap();
    Keeping::of(&Host::Local, &loaded.config)
}

impl Real {
    /// As [`Real::new`], the spawn request as `request` changes it.
    fn spawning(
        tag: &str,
        first: Option<&str>,
        steps: impl FnOnce(&Files) -> Vec<String>,
        request: impl FnOnce(&Files, AgentSpawnRequest) -> AgentSpawnRequest,
    ) -> Option<Self> {
        let core = RealCore::new(tag)?;
        let files = Files { work: core.work().to_path_buf() };
        let script = core.agent_script(&steps(&files));
        let request = request(&files, core.agent_request(&script));
        let mut real = Self::with_request(core, files, request, first, None);
        real.until_running();
        Some(real)
    }

    /// Attaches the text `text` as a command's output named `command`.
    pub(super) fn attach_output(&mut self, command: &str, text: &str) {
        let output = Draft::text(command, text);
        self.agent.update(self.cx, |agent, cx| assert!(agent.attach_draft(output, command, cx)));
        settle(self.cx);
    }

    /// The default attachments directory, in the roles' cache.
    fn attachments(&self) -> PathBuf {
        self.core.cache().join("attachments")
    }

    /// Waits until `done` holds of the files under `root`, `what` saying
    /// what that is.
    fn until_kept(&mut self, what: &str, root: &Path, done: impl Fn(&[String]) -> bool) {
        let root = root.to_path_buf();
        self.until_that(what, |_| done(&kept_texts(&root)));
    }
}

/// `agent-file-mention` and `windows-agent-file-mention` (deleted, as the
/// Windows job runs this): `read @ma` lists the files
/// the core finds in the session's directory, best first; down and enter
/// take the second as a link and write its path out; the prompt sends
/// `read @docs/main.md now` and a `resource_link` to the file; `@` alone
/// lists every file, the
/// shortest first, hidden entries and `.git` left out.
#[test]
fn an_at_word_lists_the_sessions_files_and_a_choice_goes_as_a_link() {
    let Some(mut real) = Real::spawning(
        "mention",
        None,
        |files| {
            let mut steps = embedding(files);
            steps.extend(answer());
            steps
        },
        |files, request| {
            let proj = files.work.join("proj");
            for file in ["README.md", "src/main.rs", "docs/main.md", ".git/main.rs", ".env"] {
                let path = proj.join(file);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(&path, "x\n").unwrap();
            }
            AgentSpawnRequest { cwd: Some(proj.display().to_string()), ..request }
        },
    ) else {
        return;
    };
    real.until(&[READY]);
    real.cx.simulate_input("read @ma");
    let found = |dump: &str| dump.lines().skip_while(|line| !line.starts_with("--- completion")).skip(1).map(str::to_string).collect::<Vec<_>>();
    let dump = real.until_that("the files for `@ma`", |dump| {
        dump.contains(r#"--- completion files query="ma" highlighted=0"#) && found(dump).len() == 2
    });
    assert_eq!(found(&dump), ["src/main.rs", "docs/main.md"], "best first: {dump}");
    real.cx.simulate_keystrokes("down enter");
    real.until(&[r#"--- draft index=0 kind=link path="docs/main.md" name="main.md""#]);
    assert_eq!(real.draft(), "read @docs/main.md ", "the word written out");
    real.cx.simulate_input("now");
    real.cx.simulate_keystrokes("enter");
    let dump = real.until(&["agent \"Hello!\"", ENDED]);
    assert_eq!(entry(&dump, 1), "user attachments=1 \"read @docs/main.md now\"", "{dump}");
    let attached = lines_of(&dump, "--- attached entry=1 ");
    assert_eq!(attached, [r#"index=0 kind=link path="docs/main.md" name="main.md""#], "{dump}");
    let prompts = prompt_parts(&real.files.received());
    let [parts] = prompts.as_slice() else { panic!("prompts {prompts:?}") };
    let texts = parts_of(parts, "text");
    assert!(texts.len() == 1 && texts[0]["text"] == "read @docs/main.md now", "the path in the text: {parts:?}");
    let links = parts_of(parts, "resource_link");
    let [link] = links.as_slice() else { panic!("parts {parts:?}") };
    let uri = link["uri"].as_str().unwrap_or_default();
    assert!(uri.starts_with("file://") && uri.ends_with("/proj/docs/main.md") && link["name"] == "main.md", "{link}");

    real.cx.simulate_input("@");
    let every = ["README.md", "src/main.rs", "docs/main.md"];
    real.until_that("every file for `@`", |dump| {
        dump.contains(r#"--- completion files query="""#) && found(dump) == every
    });
    real.stop();
}

/// The `--- …` lines starting with `start`, after it.
fn lines_of<'a>(dump: &'a str, start: &str) -> Vec<&'a str> {
    dump.lines().filter_map(|line| line.strip_prefix(start)).collect()
}

/// `agent-attach-queue`: a prompt with an output attached, sent during a
/// turn, waits with `attachments=1` and reaches the agent at the turn's end
/// with the text embedded; one held by `max_tokens` and sent again by Send
/// Again keeps it; one discarded from the queue leaves no kept text.
#[test]
fn an_attached_output_waits_with_its_prompt_and_goes_kept_or_is_discarded() {
    let Some(mut real) = Real::new("attach-queue", Some("one"), None, |files| {
        let mut steps = embedding(files);
        steps.extend(["expect session/prompt".into(), wait_file(&files.gate("queue")), stop("end_turn")]);
        steps.extend(answer());
        steps.extend(["expect session/prompt".into(), wait_file(&files.gate("held")), stop("max_tokens")]);
        steps.extend(answer());
        steps.extend(["expect session/prompt".into(), wait_file(&files.gate("never"))]);
        steps
    }) else {
        return;
    };
    let received = real.files.received();
    real.until(&[WORKING]);
    real.attach_output("echo q-$((1+1))", "q-2");
    real.cx.simulate_input("two");
    real.cx.simulate_keystrokes("enter");
    real.until(&["--- queued waiting attachments=1 \"two\""]);
    real.open("queue");
    real.until_that("the waiting prompt answered", |dump| messages(dump).len() == 3 && dump.contains(ENDED));
    let prompts = prompt_parts(&received);
    assert_eq!(prompts.len(), 2, "{prompts:?}");
    assert_eq!(embedded(&prompts[1]), ["q-2"], "the second prompt: {:?}", prompts[1]);

    real.cx.simulate_input("three");
    real.cx.simulate_keystrokes("enter");
    real.until(&[WORKING]);
    real.attach_output("echo h-$((1+1))", "h-2");
    real.cx.simulate_input("four");
    real.cx.simulate_keystrokes("enter");
    real.until(&["--- queued waiting attachments=1 \"four\""]);
    real.open("held");
    real.until(&["--- queued held reason=stopped:max_tokens resend=yes attachments=1 \"four\""]);
    real.cx.dispatch_action(AgentResend);
    real.until_that("the held prompt answered", |dump| messages(dump).len() == 6 && dump.contains(ENDED));
    let prompts = prompt_parts(&received);
    assert_eq!(prompts.len(), 4, "{prompts:?}");
    assert_eq!(embedded(&prompts[3]), ["h-2"], "sent again: {:?}", prompts[3]);

    real.cx.simulate_input("five");
    real.cx.simulate_keystrokes("enter");
    real.until(&[WORKING]);
    real.attach_output("echo d-$((1+1))", "d-2");
    real.cx.simulate_input("six");
    real.cx.simulate_keystrokes("enter");
    real.until(&["--- queued waiting attachments=1 \"six\""]);
    let root = real.attachments();
    real.until_kept("the waiting prompt's text kept", &root, |texts| texts.iter().any(|text| text == "d-2"));
    real.cx.dispatch_action(AgentUnqueue);
    real.until_that("the waiting prompt discarded", |dump| !dump.contains("--- queued"));
    real.until_kept("the discarded text removed", &root, |texts| !texts.iter().any(|text| text == "d-2"));
    assert_eq!(prompt_parts(&received).len(), 5, "the discarded prompt went");
    real.stop();
}

/// `agent-attach-bounds`' kept run: a command's 2,000 lines of 60 bytes, a
/// text past what is embedded (64 KiB) and under the attachment limit,
/// goes whole as a `resource_link` to its kept file, which holds every
/// line, and the conversation's attached line gives the file's size. (Its
/// refusals are `workspace::window_tests::agents`'
/// `a_ninth_attachment_and_an_output_over_5_mib_are_refused_on_the_notice_line`.)
#[test]
fn a_long_output_goes_as_a_link_to_its_kept_file() {
    let Some(mut real) = Real::spawning(
        "attach-long",
        None,
        |files| {
            let mut steps = embedding(files);
            steps.extend(answer());
            steps
        },
        |_, request| request,
    ) else {
        return;
    };
    let line = format!("{:059}", 0);
    let text = vec![line.as_str(); 2000].join("\n");
    real.until(&[READY]);
    real.attach_output("yes $(printf '%059d' 0) | head -n 2000", &text);
    real.cx.simulate_input("look");
    real.cx.simulate_keystrokes("enter");
    let dump = real.until(&["agent \"Hello!\"", ENDED]);
    let prompts = prompt_parts(&real.files.received());
    let [parts] = prompts.as_slice() else { panic!("not one prompt: {prompts:?}") };
    let kinds: Vec<&Value> = parts.iter().map(|part| &part["type"]).collect();
    assert!(parts_of(parts, "resource").is_empty(), "embedded, the parts {kinds:?}");
    let links = parts_of(parts, "resource_link");
    let [link] = links.as_slice() else { panic!("not one link: the parts {kinds:?}") };
    let kept = std::fs::read_to_string(uri_path(link["uri"].as_str().unwrap_or_default())).expect("the kept file");
    assert_eq!(kept.lines().filter(|l| *l == line).count(), 2000, "{} bytes kept", kept.len());
    let attached = lines_of(&dump, "--- attached entry=1 ");
    let [attached] = attached.as_slice() else { panic!("attached: {dump}") };
    assert!(attached.contains(&format!(" bytes={} ", kept.len())), "{attached} for {} bytes", kept.len());
    real.stop();
}

/// `agent-attach-settings`' `attachments_dir` run: the directory the
/// config's `[agent] attachments_dir` names, reaching the core in the
/// spawn, is where the output is kept and the directory of the URI the
/// agent is given.
#[test]
fn the_configs_attachments_directory_is_where_a_text_is_kept() {
    let Some(mut real) = Real::spawning(
        "attach-dir",
        None,
        |files| {
            let mut steps = embedding(files);
            steps.extend(answer());
            steps
        },
        |files, request| {
            let dir = files.work.join("kept");
            AgentSpawnRequest { keeping: keeping(&format!("attachments_dir = '{}'", dir.display())), ..request }
        },
    ) else {
        return;
    };
    let dir = real.files.work.join("kept");
    real.until(&[READY]);
    real.attach_output("echo k-$((1+1))", "k-2");
    real.cx.simulate_input("look");
    real.cx.simulate_keystrokes("enter");
    real.until(&["agent \"Hello!\"", ENDED]);
    assert_eq!(kept_texts(&dir), ["k-2"], "kept {:?} in {}", kept_files(&dir), dir.display());
    assert!(kept_files(&real.attachments()).is_empty(), "kept in the cache too");
    let prompts = prompt_parts(&real.files.received());
    let uri = prompts.first().and_then(|parts| parts_of(parts, "resource").first().map(|part| part["resource"]["uri"].clone()));
    let uri = uri.and_then(|uri| uri.as_str().map(str::to_string)).unwrap_or_default();
    assert!(uri_path(&uri).starts_with(&dir), "the agent was given {uri}");
    real.stop();
}

/// `agent-attach-settings`' `attachments_keep_days = 0` run: the zone
/// closed (as its tab's close closes it), the session's store goes at
/// once, leaving the attachments directory empty.
#[test]
fn a_keep_time_of_zero_leaves_no_store_once_the_zone_is_closed() {
    let Some(mut real) = Real::spawning(
        "attach-zero",
        None,
        |files| {
            let mut steps = embedding(files);
            steps.extend(answer());
            steps
        },
        |_, request| AgentSpawnRequest { keeping: keeping("attachments_keep_days = 0"), ..request },
    ) else {
        return;
    };
    real.until(&[READY]);
    real.attach_output("echo z-$((1+1))", "z-2");
    real.cx.simulate_input("look");
    real.cx.simulate_keystrokes("enter");
    real.until(&["agent \"Hello!\"", ENDED]);
    let root = real.attachments();
    assert_eq!(kept_texts(&root), ["z-2"], "kept {:?}", kept_files(&root));
    let agent = real.agent.clone();
    real.cx.update(|_, cx| agent.update(cx, |agent, _| agent.close()));
    let empty = |root: &Path| std::fs::read_dir(root).map_or(true, |mut entries| entries.next().is_none());
    real.until_that("the store removed", |_| empty(&root));
    real.stop();
}

/// A 300-line text, each line a number and its line break.
fn three_hundred_lines() -> String {
    (1..=300).map(|n| format!("{n}\n")).collect()
}

/// Types `look at `, pastes 300 lines and types ` and fix it`, as
/// `agents-prompt-paste-attachment` task 5.4 has it, then sends.
fn type_a_paste_into_a_sentence(real: &mut Real) -> String {
    real.until(&[READY]);
    real.cx.simulate_input("look at ");
    real.cx.write_to_clipboard(ClipboardItem::new_string(three_hundred_lines()));
    real.cx.dispatch_action(brindle_ui::TextInputPaste);
    settle(real.cx);
    real.cx.simulate_input(" and fix it");
    real.until(&["--- draft index=0 kind=text name=\"pasted text\""]);
    real.cx.simulate_keystrokes("enter");
    real.until(&["agent \"Hello!\"", ENDED])
}

/// `agent-paste-attach` on a real core, the agent taking embedded context:
/// the three blocks reach it in order (the text before the marker, the
/// paste as an embedded text, the text after), the kept file holds the
/// whole paste, and the user message has the attachment placed at the
/// marker's byte, listed as no row.
#[test]
fn a_paste_in_a_sentence_reaches_the_agent_between_the_two_texts() {
    let Some(mut real) = Real::new("paste-embedded", None, None, |files| {
        let mut steps = embedding(files);
        steps.extend(answer());
        steps
    }) else {
        return;
    };
    let dump = type_a_paste_into_a_sentence(&mut real);
    let prompts = prompt_parts(&real.files.received());
    let [parts] = prompts.as_slice() else { panic!("not one prompt: {prompts:?}") };
    let kinds: Vec<&str> = parts.iter().map(|part| part["type"].as_str().unwrap_or_default()).collect();
    assert_eq!(kinds, ["text", "resource", "text"], "the blocks in order: {parts:?}");
    assert_eq!((&parts[0]["text"], &parts[2]["text"]), (&Value::from("look at "), &Value::from(" and fix it")), "{parts:?}");
    assert_eq!(embedded(parts), [three_hundred_lines().as_str()], "the paste, whole");
    assert_eq!(kept_texts(&real.attachments()), [three_hundred_lines()], "the kept file");
    assert_eq!(entry(&dump, 1), "user attachments=1 \"look at  and fix it\"", "{dump}");
    let attached = lines_of(&dump, "--- attached entry=1 ");
    let [attached] = attached.as_slice() else { panic!("attached: {dump}") };
    assert!(attached.contains("kind=text") && attached.contains("name=\"pasted text\"") && attached.contains(" at=8 "), "{attached}");
    real.stop();
}

/// The same with an agent that takes no embedded context: the paste goes as
/// a `resource_link` to its kept file, still between the two texts.
#[test]
fn a_paste_in_a_sentence_is_a_link_between_the_texts_for_an_agent_without_embedded_context() {
    let Some(mut real) = Real::new("paste-link", None, None, |files| {
        let mut steps = ready_script(files);
        steps.extend(answer());
        steps
    }) else {
        return;
    };
    type_a_paste_into_a_sentence(&mut real);
    let prompts = prompt_parts(&real.files.received());
    let [parts] = prompts.as_slice() else { panic!("not one prompt: {prompts:?}") };
    let kinds: Vec<&str> = parts.iter().map(|part| part["type"].as_str().unwrap_or_default()).collect();
    assert_eq!(kinds, ["text", "resource_link", "text"], "the blocks in order: {parts:?}");
    let kept = std::fs::read_to_string(uri_path(parts[1]["uri"].as_str().unwrap_or_default())).expect("the kept file");
    assert_eq!(kept, three_hundred_lines(), "the link's file holds the paste");
    real.stop();
}
