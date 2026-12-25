// Small pictures of the images an agent sent (OpenSpec change
// `agents-small-thumbnails`, tasks 3.1, 3.2, and 4.3): the program that makes
// one, run as the core runs it, and then a real core that runs it.

use std::io::{Read, Seek, Write};
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::Output;

use brindle_pictures::{Header, Kind, RgbaImage};
use brindle_remote_protocol::client::NoPicture;

use super::copies::{names, the_store};
use super::*;

const EDGE: u32 = 264;
const SWITCH: &str = "BRINDLE_TEST_THUMBNAIL";
/// How the kernel ends a program at a system call it gave up.
const GAVE_UP: Option<i32> = Some(libc::SIGSYS);

/// A PNG of `width` by `height`, partly transparent, its colours differing
/// from place to place.
fn drawing(width: u32, height: u32) -> Vec<u8> {
    let mut image = RgbaImage::new(width, height);
    image.enumerate_pixels_mut().for_each(|(x, y, pixel)| pixel.0 = [(x / 3) as u8, (y / 2) as u8, (x * y / 900) as u8, (x + y) as u8]);
    brindle_pictures::png(&image).unwrap()
}

/// One image of each type, each 600 by 300: a transparent PNG, a photo that
/// lies on its side, an animation, and a WebP of each kind.
fn images() -> Vec<(&'static str, Kind, Vec<u8>)> {
    vec![
        ("drawing.png", Kind::Png, drawing(600, 300)),
        ("turned.jpg", Kind::Jpeg, include_bytes!("../fixtures/pictures/turned.jpg").to_vec()),
        ("moving.gif", Kind::Gif, include_bytes!("../fixtures/pictures/moving.gif").to_vec()),
        ("photo.webp", Kind::Webp, include_bytes!("../fixtures/pictures/photo.webp").to_vec()),
        ("clear.webp", Kind::Webp, include_bytes!("../fixtures/pictures/clear.webp").to_vec()),
    ]
}

/// What Brindle draws of `bytes`, 600 by 300, as the program sends it.
fn drawn(kind: Kind, bytes: &[u8]) -> Vec<u8> {
    brindle_pictures::png(&brindle_pictures::draw(bytes, Header { kind, width: 600, height: 300 }, EDGE).unwrap()).unwrap()
}

/// The start of a PNG that says it is `width` by `height`, 16 bits a channel.
fn claiming(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    bytes.extend_from_slice(&[width.to_be_bytes(), height.to_be_bytes()].concat());
    bytes.extend_from_slice(b"\x10\x06\0\0\0");
    bytes
}

/// The program, misbehaving as `fault` says.
fn program(fault: Option<&str>) -> Command {
    let mut command = Command::new(BIN);
    command.args(["thumbnail", &EDGE.to_string()]).env_clear().stdout(Stdio::piped()).stderr(Stdio::piped());
    if let Some(fault) = fault {
        command.env(SWITCH, fault);
    }
    command
}

/// It runs on `bytes`, from a file: what it said, and how many bytes of the
/// file it read.
fn run(dir: &TempDir, bytes: &[u8], fault: Option<&str>) -> (Output, u64) {
    let mut file = fs::File::open(dir.file("image", bytes)).unwrap();
    // The two share how far it was read.
    let output = program(fault).stdin(file.try_clone().unwrap()).output().unwrap();
    (output, file.stream_position().unwrap())
}

#[test]
fn each_type_is_made_as_brindle_draws_it() {
    let dir = TempDir::new("small-types");
    for (name, kind, bytes) in images() {
        let (output, _) = run(&dir, &bytes, None);
        assert_eq!(output.status.code(), Some(0), "{name}: {output:?}");
        assert!(output.stdout == drawn(kind, &bytes), "{name}: another picture");
    }
}

/// Damaged, over the limits, of dimensions that no image has, and no image at
/// all: each is said to be undrawable, with nothing written.
#[test]
fn what_cant_be_drawn_is_said_so() {
    let dir = TempDir::new("small-undrawable");
    let png = drawing(600, 300);
    let lying = [&claiming(1, 1)[..16], &600u32.to_be_bytes(), &301u32.to_be_bytes(), &png[24..]].concat();
    let cases: [(&str, Vec<u8>); 9] = [
        ("cut short", png[..png.len() / 2].to_vec()),
        ("another size than its data", lying),
        ("a bomb of 400 MB", claiming(7000, 7000)),
        ("the largest there is", claiming(u32::MAX, u32::MAX)),
        ("no pixels", claiming(0, 5)),
        ("nothing", Vec::new()),
        ("text", b"notes".to_vec()),
        ("a type that isn't drawn", b"BM\x46\0\0\0\0\0\0\0\x36\0\0\0".to_vec()),
        ("a lossless WebP with large tables", webp_of_tables()),
    ];
    for (what, bytes) in cases {
        let (output, _) = run(&dir, &bytes, None);
        assert_eq!((output.status.code(), output.stdout.len()), (Some(10), 0), "{what}: {output:?}");
    }
    assert_eq!(run(&dir, &claiming(1, 1), None).0.stderr, b"", "and nothing said");
}

/// A lossless WebP of 700 KiB, more than may be decoded whatever it shows.
fn webp_of_tables() -> Vec<u8> {
    let mut data = vec![0x2f, 0x0f, 0xc0, 0x03, 0];
    data.resize(700 * 1024, 0);
    [&b"RIFF"[..], &(data.len() as u32 + 12).to_le_bytes(), b"WEBPVP8L", &(data.len() as u32).to_le_bytes(), &data].concat()
}

/// The specs' "A decoder that is taken over": what an image that has the
/// program would try, once it is shut in. Each ends it before it did
/// anything, and before a byte was read.
#[test]
fn a_program_that_opens_a_file_is_ended_by_the_kernel() {
    if skip_without_switch(SWITCH) {
        return;
    }
    let dir = TempDir::new("small-shut-in");
    for attempt in ["open-a-file", "open-a-socket", "connect", "fork", "exec", "ptrace", "signal"] {
        let (output, read) = run(&dir, &drawing(600, 300), Some(attempt));
        assert_eq!((output.status.signal(), output.stdout.len(), read), (GAVE_UP, 0, 0), "{attempt}: {output:?}");
    }
}

/// The last line, whatever a check of an image's header misses: memory past
/// 512 MiB isn't there, all of the program's counted, and a decoder that
/// asks for more ends its program and nothing else.
#[test]
fn a_decoder_that_takes_memory_without_end_is_ended_at_its_limit() {
    if skip_without_switch(SWITCH) {
        return;
    }
    let dir = TempDir::new("small-memory");
    let (output, read) = run(&dir, &drawing(600, 300), Some("memory"));
    let said = String::from_utf8_lossy(&output.stderr);
    let had: u32 = said.strip_prefix("had ").and_then(|rest| rest.split(' ').next()?.parse().ok()).unwrap_or_else(|| panic!("{output:?}"));
    // It has what the decoders may take, and no more than the limit.
    assert!((434..512).contains(&had), "{had} MiB");
    assert_eq!((output.status.signal(), output.stdout.len(), read), (GAVE_UP, 0, 0), "{output:?}");
}

/// Each step of shutting itself in, and a kernel that takes the filter and
/// doesn't use it: there is no way past one that failed.
#[test]
fn one_that_cant_shut_itself_in_reads_nothing() {
    if skip_without_switch(SWITCH) {
        return;
    }
    let dir = TempDir::new("small-no-shut-in");
    let steps = [
        "close what it was started with",
        "offer itself first when memory runs out",
        "close itself to other programs",
        "limit its memory",
        "limit its processor time",
        "limit its open files",
        "limit its written files",
        "limit its core dumps",
        "give up gaining privileges",
        "give up its system calls",
        "see that its filter is used",
    ];
    let failures = steps.map(|step| (step, format!("can't {step}: told so\n")));
    let unused = ("unused-filter", "can't see that its filter is used: the kernel took it and answers a call that it doesn't allow\n".to_string());
    for (fault, said) in failures.into_iter().chain([unused]) {
        let (output, read) = run(&dir, &drawing(600, 300), Some(fault));
        assert_eq!((output.status.code(), output.stdout.len(), read), (Some(11), 0, 0), "{fault}: {output:?}");
        assert_eq!(String::from_utf8_lossy(&output.stderr), said);
    }
}

/// What the kernel says of process `pid` in its file `name`.
fn proc(pid: u32, name: &str) -> std::io::Result<String> {
    fs::read(format!("/proc/{pid}/{name}")).map(|text| String::from_utf8_lossy(&text).into_owned())
}

/// The value of `field` in what the kernel says of `pid`'s state.
fn state(pid: u32, field: &str) -> Option<String> {
    proc(pid, "status").ok()?.lines().find_map(|line| Some(line.strip_prefix(field)?.strip_prefix(':')?.trim().to_string()))
}

/// Waits until the kernel holds `pid` to a filter.
fn shut_in(pid: u32) {
    assert!(eventually(TIMEOUT, || state(pid, "Seccomp").as_deref() == Some("2")), "{:?}", proc(pid, "status"));
}

/// What the program has given up by the time it waits for its image, as the
/// kernel says it.
#[test]
fn the_program_that_waits_for_its_image_is_shut_in() {
    let mut child = program(None).stdin(Stdio::piped()).spawn().unwrap();
    let pid = child.id();
    shut_in(pid);
    assert_eq!(state(pid, "NoNewPrivs").as_deref(), Some("1"));
    assert_eq!(state(pid, "Threads").as_deref(), Some("1"), "so all of it is");
    assert_eq!(proc(pid, "oom_score_adj").unwrap().trim(), "1000");
    let limits = proc(pid, "limits").unwrap();
    for (name, most) in [
        ("Max address space", 512 << 20),
        ("Max cpu time", 11),
        ("Max open files", 0),
        ("Max file size", 0),
        ("Max core file size", 0),
    ] {
        let line = limits.lines().find_map(|line| line.strip_prefix(name)).unwrap_or_else(|| panic!("{name}: {limits}"));
        let [soft, hard] = [0, 1].map(|at| line.split_whitespace().nth(at).and_then(|limit| limit.parse::<u64>().ok()));
        assert_eq!((soft, hard), (Some(most), Some(most)), "{name}");
    }
    // Closed to the user's other programs, this one too; root sees it all.
    // SAFETY: `geteuid` has no preconditions.
    if unsafe { libc::geteuid() } != 0 {
        for name in ["maps", "environ"] {
            assert_eq!(proc(pid, name).unwrap_err().kind(), std::io::ErrorKind::PermissionDenied, "{name}");
        }
    }
    child.kill().unwrap();
    child.wait().unwrap();
}

/// And what a debug build alone lets a test see, of the one that a real core
/// runs: no descriptor but its three, nothing of the core's environment, no
/// folder of the user's, and no memory that can be written and then run.
#[test]
fn the_cores_program_has_its_image_and_nothing_else() {
    if skip_without_switch(SWITCH) {
        return;
    }
    let (dir, mut client, id) = sent_files("small-seen", &[(SWITCH, "seen")], &[("a.png", drawing(600, 300))]);
    let core = client.core_pid();
    client.start_small(id, 1, 0, None, EDGE);
    assert!(eventually(TIMEOUT, || !programs(core).is_empty()));
    let pid = programs(core)[0];
    shut_in(pid);
    let open = fs::read_dir(format!("/proc/{pid}/fd")).unwrap();
    let mut open: Vec<(String, PathBuf)> =
        open.map(|entry| entry.unwrap()).map(|entry| (entry.file_name().into_string().unwrap(), fs::read_link(entry.path()).unwrap())).collect();
    open.sort();
    assert_eq!(open.iter().map(|(number, _)| number.as_str()).collect::<Vec<_>>(), ["0", "1", "2"], "{open:?}");
    assert_eq!(open[0].1, the_store(&dir).join("1"), "its input is the copy");
    assert!(open[1..].iter().all(|(_, at)| at.to_string_lossy().starts_with("pipe:")), "{open:?}");
    assert_eq!(proc(pid, "environ").unwrap(), format!("{SWITCH}=seen\0"));
    assert_eq!(fs::read_link(format!("/proc/{pid}/cwd")).unwrap(), Path::new("/"));
    let maps = proc(pid, "maps").unwrap();
    let kinds: Vec<&str> = maps.lines().filter_map(|line| line.split_whitespace().nth(1)).collect();
    assert!(kinds.iter().any(|kind| kind.contains('x')) && kinds.iter().any(|kind| kind.contains('w')), "{maps}");
    assert!(!kinds.iter().any(|kind| kind.contains('w') && kind.contains('x')), "{maps}");
}

/// What the core had open isn't the program's: a pipe it was started with
/// ends while the program waits for its image.
#[test]
fn what_it_was_started_with_is_closed() {
    let (mut reads, writes) = std::io::pipe().unwrap();
    let writes = OwnedFd::from(writes);
    let mut command = program(None);
    command.stdin(Stdio::piped());
    let descriptor = writes.as_raw_fd();
    // SAFETY: `dup2` alone, which is async-signal-safe: the copy stays open
    // over the exec.
    unsafe {
        command.pre_exec(move || match libc::dup2(descriptor, 99) {
            -1 => Err(std::io::Error::last_os_error()),
            _ => Ok(()),
        });
    }
    let mut child = command.spawn().unwrap();
    drop(writes);
    shut_in(child.id());
    // One that is still open has nothing to read, which isn't its end.
    // SAFETY: the descriptor is this test's own, and open.
    assert_eq!(unsafe { libc::fcntl(reads.as_raw_fd(), libc::F_SETFL, libc::O_NONBLOCK) }, 0);
    assert!(matches!(reads.read(&mut [0]), Ok(0)), "the pipe is still open in it");
    assert!(child.try_wait().unwrap().is_none(), "it runs on");
    let png = drawing(600, 300);
    child.stdin.take().unwrap().write_all(&png).unwrap();
    assert!(child.wait_with_output().unwrap().stdout == drawn(Kind::Png, &png));
}

/// A core, and a client of a session whose agent sent `files`.
fn sent_files(tag: &str, env: &[(&str, &str)], files: &[(&str, Vec<u8>)]) -> (TempDir, TestClient, SessionId) {
    let (mut dir, mut client) = agent_core(tag, env);
    let (id, server) = zone(&mut dir, &mut client);
    let paths: Vec<String> = files.iter().map(|(name, bytes)| dir.file(name, bytes)).collect();
    server.start().sent(&paths.iter().map(String::as_str).collect::<Vec<_>>());
    client.transcript_until(id, "has the files", sent_entries(1));
    (dir, client, id)
}

/// The small picture of copy `number`, read in pieces of `length`.
fn small(client: &mut TestClient, id: SessionId, number: u64, length: Option<u64>) -> Result<Vec<u8>, client::ErrorMessage> {
    let mut whole = Vec::new();
    loop {
        let offset = whole.len() as u64;
        let req = client.start_small(id, number, offset, length, EDGE);
        let (piece, total) = client.piece_reply(id, number, offset, req)?;
        assert!(!piece.is_empty() && length.is_none_or(|length| piece.len() as u64 <= length));
        whole.extend(piece);
        if whole.len() as u64 >= total {
            return Ok(whole);
        }
    }
}

/// Why there is no small picture of copy `number`.
#[track_caller]
fn refused(client: &mut TestClient, id: SessionId, number: u64) -> Option<NoPicture> {
    small(client, id, number, None).unwrap_err().picture
}

/// The programs that core `core` runs to make small pictures.
fn programs(core: u32) -> Vec<u32> {
    let listed = fs::read_dir("/proc").unwrap().flatten();
    let pids = listed.filter_map(|entry| entry.file_name().to_str()?.parse::<u32>().ok());
    pids.filter(|pid| {
        let of_core = fs::read_to_string(format!("/proc/{pid}/stat"))
            .is_ok_and(|stat| stat.rsplit(')').next().and_then(|rest| rest.split_whitespace().nth(1)) == Some(&core.to_string()));
        of_core && fs::read(format!("/proc/{pid}/cmdline")).is_ok_and(|line| line.split(|byte| *byte == 0).any(|word| word == b"thumbnail"))
    })
    .collect()
}

/// The specs' "A photo", "Not an image", "No longer kept", and "Across a core
/// restart": each type through the core, in pieces; and nothing on its disk.
#[test]
fn a_client_reads_each_type_small_and_again_after_a_core_restart() {
    let mut files: Vec<(&str, Vec<u8>)> = images().into_iter().map(|(name, _, bytes)| (name, bytes)).collect();
    files.push(("notes.txt", b"notes".to_vec()));
    let (mut dir, mut client, id) = sent_files("small-core", &[], &files);
    assert!(client.welcome().small_pictures, "offered on protocol 4");
    for (at, (name, kind, bytes)) in images().into_iter().enumerate() {
        let number = at as u64 + 1;
        let whole = drawn(kind, &bytes);
        assert!(small(&mut client, id, number, Some(1000)).unwrap() == whole, "{name}");
        assert!(small(&mut client, id, number, None).unwrap() == whole, "{name}, once more");
        assert!(client.read_sent(id, number).unwrap() == bytes, "{name} itself");
    }
    assert_eq!(refused(&mut client, id, 6), Some(NoPicture::Undrawable), "text");
    for never in [0, 7, u64::MAX] {
        let refusal = small(&mut client, id, never, None).unwrap_err();
        assert_eq!((refusal.picture, refusal.message), (None, format!("session {id}: sent file {never} is no longer kept")));
    }
    let store = the_store(&dir);
    assert_eq!(names(&store), ["1", "2", "3", "4", "5", "6"], "nothing beside the copies");

    let mut client = {
        let mut next = restarted(&mut dir, &mut client);
        next.reconnect_replay();
        next
    };
    assert!(small(&mut client, id, 1, None).unwrap() == drawn(Kind::Png, &images()[0].2), "from the next core");
    // The one that was read is in memory; another's copy is looked for.
    for copy in ["2", "3"] {
        fs::remove_file(store.join(copy)).unwrap();
    }
    std::os::unix::fs::symlink(store.join("1"), store.join("3")).unwrap();
    for number in [2, 3] {
        assert_eq!(small(&mut client, id, number, None).unwrap_err().message, format!("session {id}: sent file {number} is no longer kept"));
    }
}

/// The specs' "Many at once": each is answered, and one program at most runs.
#[test]
fn many_asked_for_at_once_are_made_one_after_another() {
    let files: Vec<(String, Vec<u8>)> = (0..20).map(|n| (format!("{n}.png"), drawing(600, 300 + n))).collect();
    let files: Vec<(&str, Vec<u8>)> = files.iter().map(|(name, bytes)| (name.as_str(), bytes.clone())).collect();
    let (_dir, mut client, id) = sent_files("small-many", &[], &files);
    let core = client.core_pid();
    let asked: Vec<_> = (1..=20).map(|number| (number, client.start_small(id, number, 0, None, EDGE))).collect();
    let mut most = 0;
    for (number, req) in asked {
        most = most.max(programs(core).len());
        let (png, total) = client.piece_reply(id, number, 0, req).unwrap();
        assert_eq!(png.len() as u64, total, "{number}");
    }
    assert!(most <= 1, "{most} at once");
}

/// The specs' "A decoder that crashes", and one that runs out of memory, with
/// a terminal beside it.
#[test]
fn the_server_carries_on_when_an_image_crashes_its_decoder() {
    if skip_without_switch(SWITCH) {
        return;
    }
    for fault in ["crash", "memory"] {
        let (_dir, mut client, id) = sent_files(&format!("small-{fault}"), &[(SWITCH, fault)], &[("a.png", drawing(600, 300))]);
        let (terminal, _) = client.spawn(client_shell("cat"));
        for _ in 0..3 {
            assert_eq!(refused(&mut client, id, 1), Some(NoPicture::Undrawable), "{fault}");
        }
        client.input(terminal, b"still here\r");
        client.output_until(terminal, b"still here");
        assert!(client.read_sent(id, 1).is_ok(), "the copy is kept");
    }
}

/// A small host that runs out of memory kills the program first, and that
/// says nothing about its image: Brindle then reads the whole of it, and the
/// next picture is tried.
#[test]
fn a_picture_whose_program_the_system_kills_can_still_be_read_whole() {
    if skip_without_switch(SWITCH) {
        return;
    }
    let (dir, mut client, id) = sent_files("small-killed", &[(SWITCH, "hang")], &[("a.png", drawing(600, 300))]);
    let core = client.core_pid();
    for _ in 0..2 {
        let req = client.start_small(id, 1, 0, None, EDGE);
        assert!(eventually(TIMEOUT, || !programs(core).is_empty()));
        kill(programs(core)[0]);
        assert_eq!(client.piece_reply(id, 1, 0, req).unwrap_err().picture, Some(NoPicture::Unavailable));
    }
    assert!(client.read_sent(id, 1).unwrap() == drawing(600, 300));
    assert!(core_messages(&dir).iter().any(|line| line.contains("something killed")), "{}", dir.server_logs());
}

/// The specs' "One that takes too long", and "Many at once"' terminal: the
/// core waits for nothing, and gives the picture up after its ten seconds.
#[test]
fn a_terminal_echoes_while_a_picture_hangs_which_is_then_given_up() {
    if skip_without_switch(SWITCH) {
        return;
    }
    let (_dir, mut client, id) = sent_files("small-hang", &[(SWITCH, "hang")], &[("a.png", drawing(600, 300))]);
    let (terminal, _) = client.spawn(client_shell("cat"));
    let core = client.core_pid();
    let req = client.start_small(id, 1, 0, None, EDGE);
    assert!(eventually(TIMEOUT, || !programs(core).is_empty()));
    client.input(terminal, b"typed meanwhile\r");
    client.output_until(terminal, b"typed meanwhile");
    assert_eq!(programs(core).len(), 1, "it still hangs");
    assert_eq!(client.piece_reply(id, 1, 0, req).unwrap_err().picture, Some(NoPicture::Undrawable));
    assert!(programs(core).is_empty());
}

/// One that nobody waits for is ended: its client let go of the session, or
/// left. So is the one that runs as the core stops.
#[test]
fn a_picture_that_isnt_wanted_any_more_is_ended_and_none_outlives_the_core() {
    if skip_without_switch(SWITCH) {
        return;
    }
    let (mut dir, mut client, id) = sent_files("small-unwanted", &[(SWITCH, "hang")], &[("a.png", drawing(600, 300))]);
    let running = |client: &mut TestClient| {
        let core = client.core_pid();
        let began = Instant::now();
        let req = client.start_small(id, 1, 0, None, EDGE);
        assert!(eventually(TIMEOUT, || !programs(core).is_empty()));
        (req, (programs(core)[0], began))
    };
    // Left alone it would run for its ten seconds.
    let ended = |(program, began): (u32, Instant)| gone(program) && began.elapsed() < Duration::from_secs(10);
    let (req, program) = running(&mut client);
    client.detach(id);
    let refusal = client.piece_reply(id, 1, 0, req).unwrap_err();
    assert_eq!((refusal.picture, refusal.message), (None, format!("session {id}: sent file 1 is no longer kept")), "still answered");
    assert!(ended(program), "let go of");

    client.attach_agent(id).unwrap();
    let (_, program) = running(&mut client);
    drop(client);
    assert!(ended(program), "its client left");

    let mut client = TestClient::hello(&dir.path, "b");
    client.attach_agent(id).unwrap();
    let (_, program) = running(&mut client);
    client.step_down();
    assert!(ended(program), "the core stepped down");
    assert!(gone(client.core_pid()));

    start_core(&dir.path, &[(SWITCH, "hang")]).unwrap();
    let mut client = TestClient::hello(&dir.path, "c");
    dir.track(client.core_pid());
    client.attach_agent(id).unwrap();
    let (_, program) = running(&mut client);
    kill(client.core_pid());
    assert!(ended(program), "the core was killed");
}

/// The specs' "Where it can't be shut in": the client is told, for each, and
/// the log once.
#[test]
fn a_host_that_cant_shut_the_program_in_makes_none_and_says_so_once() {
    if skip_without_switch(SWITCH) {
        return;
    }
    let files = [("a.png", drawing(600, 300)), ("b.png", drawing(600, 301))];
    let (dir, mut client, id) = sent_files("small-cant", &[(SWITCH, "unused-filter")], &files);
    for number in [1, 2, 1] {
        assert_eq!(refused(&mut client, id, number), Some(NoPicture::Unavailable));
    }
    let said = core_messages(&dir).into_iter().filter(|line| line.contains("makes no small pictures")).count();
    assert_eq!(said, 1, "{}", dir.server_logs());
}

/// An image that has the program may say anything: that this host makes no
/// small pictures isn't believed of one that read any of it. It loses its own
/// picture, the next one is tried, and none of its words are in the log.
#[test]
fn a_program_that_is_taken_over_cant_stop_the_other_pictures() {
    if skip_without_switch(SWITCH) {
        return;
    }
    let files = [("a.png", drawing(600, 300)), ("b.png", drawing(600, 301))];
    let (dir, mut client, id) = sent_files("small-lie", &[(SWITCH, "lie")], &files);
    for number in [1, 2, 1] {
        assert_eq!(refused(&mut client, id, number), Some(NoPicture::Undrawable));
    }
    let logged = core_messages(&dir);
    assert!(!logged.iter().any(|line| line.contains("makes n")), "{logged:?}");
}

/// A client from before them isn't told of them, and reads the copies.
#[test]
fn an_older_client_is_offered_none() {
    let (dir, _client, _) = sent_files("small-older", &[], &[("a.png", drawing(600, 300))]);
    let older = TestClient::hello_with(&dir.path, "older", |hello| hello.max = 3);
    assert!(!older.welcome().small_pictures);
}
