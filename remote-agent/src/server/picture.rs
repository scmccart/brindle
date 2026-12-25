//! `brindle-remote thumbnail EDGE`: makes the small picture of one image
//! (OpenSpec change `agents-small-thumbnails`, design decisions 1, 2, and 5),
//! hidden from the usage text and run by the core alone. Linux only.
//!
//! The image comes on stdin and the PNG goes to stdout. The image's bytes may
//! be made to harm whatever decodes them, so before it reads one the program
//! gives up everything but reading, writing, memory, and ending
//! ([`shut_in`]). A host that doesn't let it gets no small pictures: there is
//! no way past a step that failed.
//!
//! How it ended is its exit status ([`Status`]), which the core reads
//! (`platform/small.rs`). One that was killed, or crashed, has none, and its
//! image can't be drawn.

use std::fs;
use std::io::{self, Read as _, Write as _};

use brindle_pictures::{Header, Kind};
use brindle_transcript::{ImageType, MAX_SENT_BYTES, image_size, image_type};

use crate::server::platform::small::{Status, TIME};

/// The role's name.
pub const ROLE: &str = "thumbnail";

/// The role: ends the process, and returns only what is wrong with `args`.
pub fn run(args: &[String]) -> Result<(), String> {
    let [edge] = args else {
        return Err(format!("usage: brindle-remote {ROLE} EDGE"));
    };
    let edge = edge.parse().map_err(|_| format!("{edge} isn't an edge"))?;
    // What the decoders draw random numbers for, while it may.
    std::hint::black_box(std::hash::RandomState::new());
    std::panic::set_hook(Box::new(|_| {}));
    // SAFETY: `getppid` has no preconditions.
    let parent = unsafe { libc::getppid() };
    let fault = fault();
    let shut_in = match fault.as_deref() {
        Some("no-shut-in") => Err("told not to shut itself in".into()),
        Some(_) | None => shut_in(),
    };
    let status = match shut_in {
        Ok(()) => {
            if let Some(what) = fault {
                misbehave(&what, parent);
            }
            draw(edge)
        }
        Err(why) => {
            let _ = writeln!(io::stderr(), "{why}");
            Status::CantShutIn
        }
    };
    // Nothing but this: what a normal end tidies up isn't allowed any more.
    // SAFETY: `_exit` has no preconditions.
    unsafe { libc::_exit(status.code()) }
}

/// Reads the image, draws it small, and writes it.
fn draw(edge: u32) -> Status {
    let mut image = Vec::new();
    // One byte past the most a copy has says that it is longer.
    let read = io::stdin().lock().take(MAX_SENT_BYTES + 1).read_to_end(&mut image);
    let small = match read {
        Ok(_) if image.len() as u64 <= MAX_SENT_BYTES => small(&image, edge),
        Ok(_) | Err(_) => None,
    };
    let Some(small) = small else {
        return Status::Undrawable;
    };
    let mut out = io::stdout().lock();
    match out.write_all(&small).and_then(|()| out.flush()) {
        Ok(()) => Status::Drawn,
        Err(_) => Status::Undrawable,
    }
}

/// The PNG of `image` within `edge`, when it is one that can be drawn.
fn small(image: &[u8], edge: u32) -> Option<Vec<u8>> {
    let (width, height) = image_size(image)?;
    let kind = match image_type(image)? {
        ImageType::Png => Kind::Png,
        ImageType::Jpeg => Kind::Jpeg,
        ImageType::Gif => Kind::Gif,
        ImageType::Webp => Kind::Webp,
    };
    let drawn = brindle_pictures::draw(image, Header { kind, width, height }, edge).ok()?;
    brindle_pictures::png(&drawn).ok()
}

/// The most memory the program has: the decoders' 256 MiB, 128 for scaling,
/// the image's 50 (which may be held twice as it grows), and the program's
/// own.
const MEMORY: u64 = 512 * 1024 * 1024;
const _: () = assert!(brindle_pictures::MEMORY + 128 * 1024 * 1024 + 2 * MAX_SENT_BYTES < MEMORY);

/// What the program may take at most: of the processor, all the time that the
/// core gives it, so that it ends without the core too. Its three descriptors
/// are open already and stay, and it writes to a pipe, which is no file.
const LIMITS: [(&str, libc::c_int, u64); 5] = [
    ("memory", libc::RLIMIT_AS as libc::c_int, MEMORY),
    ("processor time", libc::RLIMIT_CPU as libc::c_int, TIME.as_secs()),
    ("open files", libc::RLIMIT_NOFILE as libc::c_int, 0),
    ("written files", libc::RLIMIT_FSIZE as libc::c_int, 0),
    ("core dumps", libc::RLIMIT_CORE as libc::c_int, 0),
];

/// Gives up everything the program doesn't need, or says what it couldn't.
/// It has one thread, so what it gives up is gone for all of it.
fn shut_in() -> Result<(), String> {
    close_others().map_err(|error| format!("can't close what it was started with: {error}"))?;
    // The first to go when memory runs out.
    fs::write("/proc/self/oom_score_adj", "1000").map_err(|error| format!("can't offer itself first when memory runs out: {error}"))?;
    // No other program of the user reads its memory, and nothing dumps it.
    control("can't close itself to other programs", libc::PR_SET_DUMPABLE, 0, 0)?;
    for (what, resource, most) in LIMITS {
        limit(resource, most).map_err(|error| format!("can't limit its {what}: {error}"))?;
    }
    // The kernel takes the filter only of a program that can gain nothing.
    control("can't give up gaining privileges", libc::PR_SET_NO_NEW_PRIVS, 1, 0)?;
    let mut filter = filter();
    let program = libc::sock_fprog {
        len: u16::try_from(filter.len()).map_err(|_| "its filter is too long")?,
        filter: filter.as_mut_ptr(),
    };
    control(
        "can't give up its system calls",
        libc::PR_SET_SECCOMP,
        libc::SECCOMP_MODE_FILTER as libc::c_ulong,
        &raw const program as libc::c_ulong,
    )?;
    // Some emulated kernels say yes and do nothing: only the filter answers
    // this call so.
    // SAFETY: `getppid` has no preconditions.
    let answer = unsafe { libc::syscall(libc::SYS_getppid) };
    match (answer, io::Error::last_os_error().raw_os_error()) {
        (-1, Some(PROOF)) => Ok(()),
        _ => Err("the kernel took its filter and doesn't use it".into()),
    }
}

/// The error the filter answers `getppid` with, which no kernel does.
const PROOF: i32 = libc::EXDEV;

/// `prctl`, whose failure is `what`.
fn control(what: &str, option: libc::c_int, first: libc::c_ulong, second: libc::c_ulong) -> Result<(), String> {
    let none: libc::c_ulong = 0;
    // SAFETY: the options used here take numbers, but for the filter's
    // address, which outlives the call.
    match unsafe { libc::prctl(option, first, second, none, none) } {
        0 => Ok(()),
        _ => Err(format!("{what}: {}", io::Error::last_os_error())),
    }
}

/// Limits `resource` to `most`, or to what it is limited to already.
fn limit(resource: libc::c_int, most: u64) -> io::Result<()> {
    let mut now = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
    // SAFETY: `now` is a valid place for the answer.
    if unsafe { libc::getrlimit(resource as _, &mut now) } == -1 {
        return Err(io::Error::last_os_error());
    }
    let most = now.rlim_max.min(most);
    // SAFETY: the limits outlive the call.
    match unsafe { libc::setrlimit(resource as _, &libc::rlimit { rlim_cur: most, rlim_max: most }) } {
        0 => Ok(()),
        _ => Err(io::Error::last_os_error()),
    }
}

/// Closes every descriptor but the three it was given.
fn close_others() -> io::Result<()> {
    // SAFETY: nothing in this process has a descriptor past its third.
    if unsafe { libc::syscall(libc::SYS_close_range, 3, libc::c_uint::MAX, 0) } == 0 {
        return Ok(());
    }
    // A kernel before 5.9, or a container that keeps the call back.
    let open: Vec<libc::c_int> = fs::read_dir("/proc/self/fd")?
        .filter_map(|entry| entry.ok()?.file_name().to_str()?.parse().ok())
        .filter(|descriptor| *descriptor > 2)
        .collect();
    for descriptor in open {
        // SAFETY: as above. The listing's own is closed by now, which is no
        // failure.
        unsafe { libc::close(descriptor) };
    }
    Ok(())
}

/// The kernel's name for the machine the program is built for, which each
/// system call says it is of: another machine's calls have other numbers.
/// None where the numbers weren't looked at, and no small picture is made.
const MACHINE: Option<u32> = if cfg!(target_arch = "x86_64") {
    Some(0xc000_003e)
} else if cfg!(target_arch = "aarch64") {
    Some(0xc000_00b7)
} else {
    None
};

/// Where the kernel's `seccomp_data` has a call's number, its machine, and
/// the low half of each argument (both machines are little-endian).
const NUMBER: u32 = 0;
const CALLS_MACHINE: u32 = 4;
const fn argument(at: u32) -> u32 {
    16 + 8 * at
}

const ALLOW: u32 = libc::SECCOMP_RET_ALLOW;
const KILL: u32 = libc::SECCOMP_RET_KILL_PROCESS;

/// What the kernel does with each system call: a list of what is allowed, and
/// the end of the program for anything else.
///
/// - Reading from its input alone, and writing to its two outputs.
/// - Memory: more of it, less of it, never a file's, and never any to run.
/// - Ending.
fn filter() -> Vec<libc::sock_filter> {
    let load = |at| instruction(libc::BPF_LD | libc::BPF_W | libc::BPF_ABS, at, 0, 0);
    // Goes on with the next when they are the same, else past `past` more.
    let same = |value, past| instruction(libc::BPF_JMP | libc::BPF_JEQ | libc::BPF_K, value, 0, past);
    let has = |bits, past| instruction(libc::BPF_JMP | libc::BPF_JSET | libc::BPF_K, bits, 0, past);
    let end = |action| instruction(libc::BPF_RET | libc::BPF_K, action, 0, 0);

    let Some(machine) = MACHINE else {
        return vec![end(KILL)];
    };
    let others = instruction(libc::BPF_JMP | libc::BPF_JEQ | libc::BPF_K, machine, 1, 0);
    let mut filter = vec![load(CALLS_MACHINE), others, end(KILL), load(NUMBER)];
    let mut call = |number: libc::c_long, then: &[libc::sock_filter]| {
        filter.push(same(number as u32, then.len() as u8));
        filter.extend_from_slice(then);
    };
    call(libc::SYS_read, &[load(argument(0)), same(0, 1), end(ALLOW), end(KILL)]);
    call(libc::SYS_write, &[load(argument(0)), same(1, 1), end(ALLOW), same(2, 1), end(ALLOW), end(KILL)]);
    let to_run = libc::PROT_EXEC as u32;
    let no_file = libc::MAP_ANONYMOUS as u32;
    call(libc::SYS_mmap, &[load(argument(2)), has(to_run, 1), end(KILL), load(argument(3)), has(no_file, 1), end(ALLOW), end(KILL)]);
    call(libc::SYS_mprotect, &[load(argument(2)), has(to_run, 1), end(KILL), end(ALLOW)]);
    for number in [libc::SYS_munmap, libc::SYS_mremap, libc::SYS_madvise, libc::SYS_brk, libc::SYS_exit, libc::SYS_exit_group] {
        call(number, &[end(ALLOW)]);
    }
    call(libc::SYS_getppid, &[end(libc::SECCOMP_RET_ERRNO | PROOF as u32)]);
    filter.push(end(KILL));
    filter
}

fn instruction(code: u32, k: u32, jt: u8, jf: u8) -> libc::sock_filter {
    libc::sock_filter { code: code as u16, jt, jf, k }
}

/// What `BRINDLE_TEST_THUMBNAIL` is set to, in a debug build: the core gives
/// it to the program, whose environment is empty but for it.
#[cfg(debug_assertions)]
pub fn fault() -> Option<String> {
    std::env::var(crate::server::fault::THUMBNAIL).ok().filter(|value| !value.is_empty())
}

/// A release build has no fault switches.
#[cfg(not(debug_assertions))]
pub fn fault() -> Option<String> {
    None
}

/// `BRINDLE_TEST_THUMBNAIL` (debug builds only): once it is shut in, the
/// program does what an image that took it over might try. What the kernel
/// lets through is said on stderr.
#[cfg(debug_assertions)]
fn misbehave(what: &str, parent: libc::pid_t) {
    let path = c"/etc/passwd".as_ptr();
    // SAFETY: each is a plain system call with valid arguments, most of which
    // the kernel ends the program for.
    let got = unsafe {
        match what {
            "crash" => std::process::abort(),
            "hang" => loop {
                std::hint::spin_loop();
            },
            "open-a-file" => libc::c_long::from(libc::open(path, libc::O_RDONLY)),
            "open-a-socket" => libc::c_long::from(libc::socket(libc::AF_INET, libc::SOCK_STREAM, 0)),
            "connect" => {
                let to: libc::sockaddr_in = std::mem::zeroed();
                libc::c_long::from(libc::connect(0, (&raw const to).cast(), size_of::<libc::sockaddr_in>() as libc::socklen_t))
            }
            "fork" => libc::c_long::from(libc::fork()),
            "exec" => libc::c_long::from(libc::execve(path, [std::ptr::null()].as_ptr(), [std::ptr::null()].as_ptr())),
            "ptrace" => libc::ptrace(libc::PTRACE_ATTACH, parent, 0, 0),
            "signal" => libc::c_long::from(libc::kill(parent, 0)),
            "memory" => hoard(),
            _ => return,
        }
    };
    let _ = writeln!(io::stderr(), "{what}: got {got}, {}", io::Error::last_os_error());
}

/// Takes memory until there is none, says how much that was, in MiB, and
/// then asks for more as a decoder does, whose own bounds missed an image:
/// without a way to go on when it gets none.
#[cfg(debug_assertions)]
fn hoard() -> libc::c_long {
    const PIECE: usize = 1024 * 1024;
    let mut held: Vec<Vec<u8>> = Vec::new();
    loop {
        let mut piece = Vec::new();
        if held.try_reserve(1).is_err() || piece.try_reserve_exact(PIECE).is_err() {
            break;
        }
        piece.resize(PIECE, 1);
        held.push(piece);
    }
    let had = held.len();
    held.truncate(had / 2);
    let _ = writeln!(io::stderr(), "had {had} MiB");
    std::hint::black_box(vec![1u8; MEMORY as usize]).len() as libc::c_long
}

/// A release build has no fault switches.
#[cfg(not(debug_assertions))]
fn misbehave(_what: &str, _parent: libc::pid_t) {}
