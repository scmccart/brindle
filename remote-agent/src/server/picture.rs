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
    let status = match shut_in(fault.as_deref()) {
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

/// What the program may take at most: of the processor, a second more than the
/// core gives it, so that it ends without the core too, and never before the
/// core ends it. Its three descriptors are open already and stay, and it
/// writes to a pipe, which is no file.
const LIMITS: [(&str, libc::c_int, u64); 5] = [
    ("limit its memory", libc::RLIMIT_AS as libc::c_int, MEMORY),
    ("limit its processor time", libc::RLIMIT_CPU as libc::c_int, TIME.as_secs() + 1),
    ("limit its open files", libc::RLIMIT_NOFILE as libc::c_int, 0),
    ("limit its written files", libc::RLIMIT_FSIZE as libc::c_int, 0),
    ("limit its core dumps", libc::RLIMIT_CORE as libc::c_int, 0),
];

/// Gives up everything the program doesn't need, or says what it couldn't.
/// It has one thread, so what it gives up is gone for all of it. In a debug
/// build a step that `fault` names is one that failed.
fn shut_in(fault: Option<&str>) -> Result<(), String> {
    let step = |what: &str, done: io::Result<()>| match done {
        Ok(()) if fault == Some(what) => Err(format!("can't {what}: told so")),
        Ok(()) => Ok(()),
        Err(error) => Err(format!("can't {what}: {error}")),
    };
    // Where the numbers of the calls weren't looked at, there is no list of
    // what is allowed.
    let machine = MACHINE.ok_or("the system calls of this machine aren't known")?;
    step("close what it was started with", close_others())?;
    // The first to go when memory runs out.
    step("offer itself first when memory runs out", fs::write("/proc/self/oom_score_adj", "1000"))?;
    // No other program of the user reads its memory, and nothing dumps it,
    // but for a test that looks at it.
    if fault != Some("seen") {
        step("close itself to other programs", control(libc::PR_SET_DUMPABLE, 0, 0))?;
    }
    for (what, resource, most) in LIMITS {
        step(what, limit(resource, most))?;
    }
    // The kernel takes the filter only of a program that can gain nothing.
    step("give up gaining privileges", control(libc::PR_SET_NO_NEW_PRIVS, 1, 0))?;
    let mut filter = filter(machine);
    let program = libc::sock_fprog {
        len: u16::try_from(filter.len()).map_err(|_| "its filter is too long")?,
        filter: filter.as_mut_ptr(),
    };
    let filtered = match fault {
        // As a kernel that says yes and does nothing.
        Some("unused-filter") => Ok(()),
        Some(_) | None => control(libc::PR_SET_SECCOMP, libc::SECCOMP_MODE_FILTER as libc::c_ulong, &raw const program as libc::c_ulong),
    };
    step("give up its system calls", filtered)?;
    step("see that its filter is used", proof())
}

/// The error the filter answers `getppid` with, which no kernel does.
const PROOF: i32 = libc::EXDEV;

/// Whether the filter is used: some emulated kernels say yes and do nothing.
fn proof() -> io::Result<()> {
    // SAFETY: `getppid` has no preconditions.
    let answer = unsafe { libc::syscall(libc::SYS_getppid) };
    match (answer, io::Error::last_os_error().raw_os_error()) {
        (-1, Some(PROOF)) => Ok(()),
        _ => Err(io::Error::other("the kernel took it and answers a call that it doesn't allow")),
    }
}

/// `prctl`, for the options that are told by what it returns.
fn control(option: libc::c_int, first: libc::c_ulong, second: libc::c_ulong) -> io::Result<()> {
    let none: libc::c_ulong = 0;
    // SAFETY: the options used here take numbers, but for the filter's
    // address, which outlives the call.
    match unsafe { libc::prctl(option, first, second, none, none) } {
        0 => Ok(()),
        _ => Err(io::Error::last_os_error()),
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
/// - Memory: more of it, less of it, never a file's, and never any to run. Of
///   the advice about it, only what gives it back, which allocators use: as
///   root, other advice takes the host's memory out of use.
/// - Ending.
fn filter(machine: u32) -> Vec<libc::sock_filter> {
    let load = |at| instruction(libc::BPF_LD | libc::BPF_W | libc::BPF_ABS, at, 0, 0);
    // Goes on with the next when they are the same, else past `past` more.
    let same = |value, past| instruction(libc::BPF_JMP | libc::BPF_JEQ | libc::BPF_K, value, 0, past);
    let has = |bits, past| instruction(libc::BPF_JMP | libc::BPF_JSET | libc::BPF_K, bits, 0, past);
    let end = |action| instruction(libc::BPF_RET | libc::BPF_K, action, 0, 0);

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
    let (gone, free) = (libc::MADV_DONTNEED as u32, libc::MADV_FREE as u32);
    call(libc::SYS_madvise, &[load(argument(2)), same(gone, 1), end(ALLOW), same(free, 1), end(ALLOW), end(KILL)]);
    for number in [libc::SYS_munmap, libc::SYS_mremap, libc::SYS_brk, libc::SYS_exit, libc::SYS_exit_group] {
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
            "hang" | "seen" => loop {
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
            "lie" => {
                libc::read(0, [0u8; 16].as_mut_ptr().cast(), 16);
                let _ = io::stderr().write_all(b"this host makes none\n");
                libc::_exit(Status::CantShutIn.code())
            }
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

#[cfg(test)]
mod tests {
    use super::*;

    /// What the kernel does by `filter` with a call: its number, its machine,
    /// and its arguments. As the kernel runs it (`seccomp_data`, and
    /// `seccomp_check_filter`'s instructions), but for those the filter
    /// doesn't use, which are a failure here.
    fn run(filter: &[libc::sock_filter], number: u32, machine: u32, arguments: [u64; 6]) -> u32 {
        let mut data = [number.to_ne_bytes(), machine.to_ne_bytes()].concat();
        // Where the call was made.
        data.extend_from_slice(&[0xee; 8]);
        data.extend(arguments.iter().flat_map(|argument| argument.to_ne_bytes()));
        let (mut at, mut loaded) = (0, 0u32);
        loop {
            let step = filter[at];
            at += 1;
            let jump = |is: bool| usize::from(if is { step.jt } else { step.jf });
            match u32::from(step.code) {
                code if code == libc::BPF_LD | libc::BPF_W | libc::BPF_ABS => {
                    loaded = u32::from_ne_bytes(data[step.k as usize..][..4].try_into().unwrap());
                }
                code if code == libc::BPF_JMP | libc::BPF_JEQ | libc::BPF_K => at += jump(loaded == step.k),
                code if code == libc::BPF_JMP | libc::BPF_JSET | libc::BPF_K => at += jump(loaded & step.k != 0),
                code if code == libc::BPF_RET | libc::BPF_K => return step.k,
                other => panic!("an instruction this doesn't know: {other:#x}"),
            }
        }
    }

    /// The calls that are looked at by their arguments, those that are
    /// allowed whatever theirs are, and the one that is answered, by the
    /// numbers in the kernel's own tables and not by the names in `libc`.
    struct Numbers {
        read: u32,
        write: u32,
        mmap: u32,
        mprotect: u32,
        madvise: u32,
        /// `munmap`, `mremap`, `brk`, `exit`, and `exit_group`.
        always: [u32; 5],
        getppid: u32,
    }

    const NUMBERS: Numbers = if cfg!(target_arch = "aarch64") {
        Numbers { read: 63, write: 64, mmap: 222, mprotect: 226, madvise: 233, always: [215, 216, 214, 93, 94], getppid: 173 }
    } else {
        Numbers { read: 0, write: 1, mmap: 9, mprotect: 10, madvise: 28, always: [11, 25, 12, 60, 231], getppid: 110 }
    };

    /// What the program may do, said again: anything else ends it.
    fn may(number: u32, [first, _, third, fourth, ..]: [u64; 6]) -> u32 {
        const TO_RUN: u64 = 4;
        const NO_FILE: u64 = 0x20;
        let allowed = match number {
            _ if number == NUMBERS.read => first == 0,
            _ if number == NUMBERS.write => first == 1 || first == 2,
            _ if number == NUMBERS.mmap => third & TO_RUN == 0 && fourth & NO_FILE != 0,
            _ if number == NUMBERS.mprotect => third & TO_RUN == 0,
            // Giving memory back: MADV_DONTNEED, and MADV_FREE.
            _ if number == NUMBERS.madvise => third == 4 || third == 8,
            _ if number == NUMBERS.getppid => return 0x0005_0000 | 18,
            _ => NUMBERS.always.contains(&number),
        };
        if allowed { 0x7fff_0000 } else { 0x8000_0000 }
    }

    /// Every number that a kernel has, now or for long, the same as x32, and
    /// the odd ones; each with arguments of every kind that is told apart.
    #[test]
    fn the_filter_lets_through_what_is_listed_and_ends_the_program_for_the_rest() {
        let machine = MACHINE.expect("a machine whose calls are known");
        let filter = filter(machine);
        let x32 = 0x4000_0000;
        let numbers = (0..1024).chain(x32..x32 + 1024).chain([0x7fff_ffff, 0x8000_0000, u32::MAX - 1, u32::MAX]);
        // Descriptors; what memory is for, or advice about it; whose it is.
        for number in numbers {
            for first in [0, 1, 2, 3, 99, u64::from(u32::MAX)] {
                for third in [0, 1, 2, 3, 4, 5, 7, 8, 9, 14, 21, 100, 101] {
                    for fourth in [0, 0x01, 0x02, 0x12, 0x22, 0x32, 0x4022] {
                        let arguments = [first, 4096, third, fourth, 0, 0];
                        let does = run(&filter, number, machine, arguments);
                        assert_eq!(does, may(number, arguments), "call {number} of {arguments:?}");
                    }
                }
            }
        }
    }

    /// A call by another machine's numbers, which mean other calls: 32-bit
    /// ones on this very machine, and any other there is.
    #[test]
    fn a_call_of_another_machine_ends_the_program_whatever_its_number() {
        let machine = MACHINE.expect("a machine whose calls are known");
        let filter = filter(machine);
        let i386 = 0x4000_0003;
        let arm = 0x4000_0028;
        let others = [i386, arm, 0, 62, 183, machine ^ 1, machine & 0xffff, u32::MAX, if machine == 0xc000_003e { 0xc000_00b7 } else { 0xc000_003e }];
        for other in others {
            for number in 0..1024 {
                assert_eq!(run(&filter, number, other, [0; 6]), 0x8000_0000, "call {number} of {other:#x}");
            }
        }
    }
}
