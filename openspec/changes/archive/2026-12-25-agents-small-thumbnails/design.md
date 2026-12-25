# Design

## Context

See proposal.md for why. What the code does today:

- **The zone** asks for the copy of each image in or near view, one at a time (`Thumbnails::next`), whole. `src/agent/pictures.rs` decodes it on a background thread, scales it so that no edge is over 264 px (`THUMBNAIL_EDGE`, the tile's 132 px twice), turns it the right way up, and drops the bytes. One picture is decoded at a time in the app, within 256 MiB worked out from the header and length before a decoder runs.
- **A zone keeps at most 32 MiB of thumbnails.** One that was let go is read again, whole, when it is scrolled back to.
- **The server** copies a sent file into the session's store and reads its type and dimensions from its header. It decodes nothing (`process R8`: "nothing is decoded"). `SentCopy::Kept.picture` says which files are images Brindle may draw.
- **A remote's server is always Linux.** The helper for it is one static file of 11.3 MiB, copied to each host once for each build.
- **The core runs as the same user as the agent,** and so does every other session on that host. Among other things it holds the answers to permission requests.

### Measurements

Taken on 2026-12-24 with a throwaway copy of the helper that has the `image` crate at the version in `Cargo.lock` with its GIF, JPEG, PNG, and WebP decoders, as Brindle has it, built as the release builds it (musl, thin LTO, stripped).

- **Size:** 11,871,176 bytes without, 12,952,552 with: 1.03 MiB more, 9 %. No crate that `Cargo.lock` doesn't have already.
- **Six pictures of 3,840 by 2,160 px,** on a development machine:

| Picture | Whole | As PNG | As lossless WebP | As JPEG (85) | Time | Most memory |
| --- | --- | --- | --- | --- | --- | --- |
| PNG | 5,515 KB | 19 KB | 17 KB | 4 KB | 61 ms | 41 MB |
| PNG | 1,833 KB | 43 KB | 53 KB | 14 KB | 48 ms | 29 MB |
| JPEG | 1,435 KB | 28 KB | 28 KB | 6 KB | 163 ms | 79 MB |
| JPEG | 856 KB | 54 KB | 54 KB | 9 KB | 72 ms | 29 MB |
| WebP | 1,708 KB | 14 KB | 13 KB | 3 KB | 193 ms | 41 MB |
| JPEG | 3,703 KB | 59 KB | 55 KB | 14 KB | 240 ms | 83 MB |

- **What the decoding program needs of the system** once it runs: reading, writing, getting and freeing memory, and ending. Nothing else was seen.

**As built, on 2026-12-25:** the static helper is 12,932,040 bytes, where `main`'s at the start of the branch is 11,891,656: 1.0 MiB more. The same six pictures' thumbnails over a simulated 10 Mbit/s link with a 40 ms round trip, through real `ssh`, read by Brindle's own `Reads` and `Pacer` one after another, one run each:

| | Bytes read | First one shows | All six show | Key press to echo, median / longest |
| --- | --- | --- | --- | --- |
| `main`'s helper, whole images | 15,051,160 | 5.1 s | 14.5 s | 73 / 150 ms |
| the branch's, small pictures | 219,098 | 0.16 s | 1.5 s | 41 / 54 ms |

The six thumbnails' pixels were the same in both.

## Goals / Non-Goals

**Goals:**

- A remote's thumbnails cost the link tens of kilobytes, not megabytes.
- The same pixels as today.
- An image that takes over its decoder gets nothing: no session, no file, no network.

**Non-Goals:**

- Protecting the host from its own agent. The agent already runs there as the user. What is protected is the server, and through it the other sessions and the permission answers.
- Making local thumbnails differently. A local read is fast.

## Layers

| Part | Kind | Where |
| --- | --- | --- |
| Decoding within limits, scaling, turning; what a decoder will hold | pure | new crate `brindle-pictures` (`pictures/`), moved from `src/agent/pictures.rs` |
| Which picture is made next, what is kept, who waits | pure, takes `now` | new `remote-agent/src/server/core/small.rs` |
| Starting the program, taking its answer | shell, a worker thread | `remote-agent/src/server/core/small_reads.rs` |
| Running the program with the copy as its input (`small_picture`, `MAKES_PICTURES`) | platform items, both sets | `server/platform/{unix,windows}/picture.rs`, on Linux over `bounded.rs`' run |
| What the program came to: its statuses, its bounds, and whether its answer is a PNG of the size | pure | `server/platform/small.rs` |
| The `thumbnail` role: shutting itself in, then the pure code | seam (Linux) | new `remote-agent/src/server/picture.rs`, a row of `ports`' table beside the relay's |
| Whether a thumbnail is asked for small, and whether the answer is one | pure | `src/agent/model/pictures.rs` |
| Pixels for GPUI, and one decode at a time | shell | `src/agent/pictures.rs` (what is left) |

The core names no platform type: it calls `platform::small_picture`, which on Windows says `Unavailable`, and `platform::MAKES_PICTURES`, which `policy.rs` offers from.

## Decisions

### 1. Who makes the small picture

**The helper, in a program of its own for each image:** the core starts its own binary as `brindle-remote thumbnail 264`, with the copy as its input and the PNG as its output.

| Option | Thumbnail's bytes on the link | Helper grows by | Who runs a decoder on bytes that may mean harm | |
| --- | --- | --- | --- | --- |
| A program for each image | 14–59 KB | 1.0 MiB | a program that can do nothing else | **chosen** |
| The core itself | 14–59 KB | 1.0 MiB | the process with every session and every permission answer | rejected: a decoder's fault becomes everything |
| Brindle's MCP server, `brindle-remote mcp`, as it sends the file | 14–59 KB | 1.0 MiB | the agent's own child | rejected: the agent controls it, so the small picture needn't be the image's, and images sent before or loaded again have none |
| Brindle, keeping thumbnails on the user's disk | the whole image, once | nothing | Brindle, as today | rejected: the first look is the slow one |
| The preview inside a camera's JPEG | a few KB | nothing | nobody | rejected: only photos have one, and it is smaller than the tile |
| A program of the host, such as ImageMagick | 14–59 KB | nothing | that program | rejected: most hosts don't have it, and its pixels differ |

The Rust decoders are memory-safe code for the most part, so a takeover is unlikely. A crash, a hang, or a gigabyte of memory is not, and those alone are reason enough to keep them out of the core.

### 2. How the program is shut in

Before it reads a byte, the program does the following. Each step that fails ends it with a status of its own (`CantShutIn`).

1. Closes every descriptor but its three.
2. Makes itself the first to go when memory runs out (`oom_score_adj` 1000), so that a small host loses a thumbnail and not an agent.
3. Closes itself to other programs of the user (`PR_SET_DUMPABLE` 0): none reads its memory, and no crash handler of the host gets a dump, which a limit of 0 alone doesn't stop.
4. Limits itself: 512 MiB of memory (the decoders' 256, scaling's 128, the image's 50, and the program), 11 s of processor time, a second more than the core gives it, no open files beyond its three, no file written, no core dump.
5. Gives up gaining privileges, and lets the kernel end it at any system call but these (`seccomp`, a list of what is allowed, written with `libc`, which the helper has): `read` of its input alone, `write` to its two outputs alone, `mmap` and `mprotect` of memory that is no file's and holds no code, `madvise` that gives memory back (as root, other advice takes the host's memory out of use), `munmap`, `mremap`, `brk`, `exit`, and `exit_group`. A call through another machine's numbers (32-bit, x32) ends it too.
6. Asks for its parent's id, which the filter alone answers with an error that no kernel gives. Some emulated kernels take a filter and don't use it.

**Proved on 2026-12-25** before anything was built on it, on Linux 7.0, for the static x86-64 build that remotes get and for a debug build, on the machine and in containers with Docker's own profile. A tracer put every one of the first 700 system call numbers, and the same as x32, in the place of the shut-in program's first read. 1,390 of 1,400 ended it with `SIGSYS`. The other ten are seven of the ten that it keeps (writing, `mmap`, and `madvise` with arguments of 0 aren't what it may do with them), its own question, and two (`uretprobe` and `uprobe`) that the kernel lets past every filter and that do nothing outside the kernel's own trampolines. Opening a file, a socket, connecting, forking, executing, `ptrace`, and signalling each ended it, memory past the limit wasn't given, and a loop was ended at 10.0 s. A kernel without filters, one that refuses `no_new_privs`, and one that says yes and does nothing each made it end having read nothing. On aarch64, for which no helper is released, the code was only read: the numbers come from `libc` by name, and the machine's own name in the filter is set for the two. On any other machine shutting itself in fails, so thumbnails there come from the whole image.

**Kept so by tests:** one runs the filter's own instructions for every call number, on this machine and as others, with every kind of argument, against a list written again from the kernel's numbers. One reads what the kernel says of the waiting program (its filter, its limits, its privileges, its descriptors, its memory), and one has each step fail. A mutation of any step or of any line of the filter fails one of them.

It is given an empty environment and no path: its input is the copy, opened by the core as a read opens it (no link followed, a regular file only). It answers with a PNG, or a status: can't be drawn, or can't shut itself in.

**What the core believes of it:**

- A crash, a call it gave up, or its 10 s over: the image can't be drawn.
- A kill that isn't the core's own: nothing about the image. The kernel picks this program first when memory runs out, so the whole image is read, as when the program can't be started.
- That it can't shut itself in, which stops small pictures for the core's life: only while nothing of the image was read. The core sees that itself, since the two share the place up to which the file was read and a program that is shut in can't put it back. Until then the program is Brindle's own code, whatever the image holds. From one that did read, it is one more way to say that this image can't be drawn. Its reason goes into the log in at most 200 characters, plain ones alone; no other word of the program's goes there.

### 3. When: when Brindle asks

- **Not when the file is sent.** That would decode for images nobody looks at, for local agents too, and wouldn't help images sent before.
- **Old stores need nothing:** the picture is made from the copy, whenever it was made. A copy that has gone answers "no longer kept", as a read does.
- **One at a time on a host,** in a place of its own beside the two for programs that read git state and usage (`ChildPlaces`), so that a terminal, a git status, or a file search never waits for it. The sessions take turns, and a session's newest request goes first: a zone wants one picture at a time, so the older ones were scrolled past. At most 20 requests wait for each session, and one past that has the oldest refused, for the same reason. Every request is answered while its client is there, since the client counts it as on its way until then.
- **One that nobody waits for any more is ended:** its client let go of the session or left, or the session is over. The program ends with the core too, however the core ends.
- **A host that can't shut the program in is asked once:** `Pictures` then refuses every request for that core's life, and the log says why.

This is a new kind of worker for `process R8`, with these bounds: one at once, 10 s and then `AFTER_KILL`, at most four bytes for each pixel of the edge squared, plus 64 KiB, of output.

### 4. What is kept, and where

**In the core's memory, 8 MiB in all,** the one read the longest ago going first, by session, copy, and edge. That is about 200 pictures. They go with their copy and their session. After a core restart or an upgrade they are made again (`process R2`: nothing to checkpoint). A Brindle crash changes nothing.

**Rejected: a file beside the copy.** It would have to count against the session's 256 MiB, go with its copy, be known again after a restart, and be checked each time, since the agent runs as the same user and can replace it. All of that saves a tenth of a second or two after a restart.

### 5. The small picture is a PNG

- **The same pixels.** The crate decodes, scales, and turns as `pictures::draw` does. PNG keeps every pixel and its transparency, and Brindle draws it at its own size. A test holds the two paths equal.
- **Rejected: JPEG,** a quarter of the size, but it changes the look and has no transparency. The look must not change, and 20 to 60 KB is already little. **Rejected: lossless WebP,** no smaller.
- **An animation** gives its first frame, as today. **Dimensions over the limits,** a lossless WebP over about 340 KiB, and damaged bytes "can't be drawn", as today, and show the icon. An image over 50 megapixels, or of another type, isn't an image to the server in the first place.

### 6. When Brindle asks for a small one

`Thumbnail` reads become `Small { edge }` or `Whole`, by a pure rule: small when the zone's server offers it, the endpoint is a remote, and the copy is over 64 KiB. Below that the image is about as small as its thumbnail.

What comes back is still a remote's word. Brindle takes it only as a PNG of at most 512 KiB, with the dimensions that `scaled` gives for the entry's picture, or those turned on their side, and decodes it within the limits it has today. Anything else is the icon. The core has less to compare it with, since the scaling is in the crate it can't name on Windows: it takes a PNG of at most the edge each way.

A picture that can't be drawn is the icon at once: the same code with the same limits has already said so, and reading megabytes to hear it again helps nobody. When the server couldn't try, Brindle reads the whole image, as today.

The outcomes are one closed enum in the core, `Small { Picture, Undrawable, Unavailable, Gone }`, and reach the zone as the pieces of a read, `ReplyError::NoPicture`, or the words for a copy that has gone.

### 7. With paced transfers

The first answer for a small picture comes after it was made, which can take a second on a slow host. The pacer would take that for a queue. So `Reads` marks the first read of a small picture as untimed: its bytes count as on their way, and its trip isn't measured. That one goes alone until it is answered, since only then is there anything more to ask for, and it is as long as any piece is then (4 to 64 KiB, a quarter of the window). The rest follows as any read.

The core isn't told when a zone doesn't want a picture any more, so the pieces of those that were scrolled past stay on their way until they are answered. An image that is opened, or a download, doesn't count what is still being made, or it would wait for pictures nobody wants. At most a second window of bytes is then on its way.

**Rejected: always 64 KiB first.** It saves a trip or two on a slow link, and at 2 Mbit/s puts a quarter of a second in front of a key press, which `remotes-pace-transfers` promised not to.

### 8. The messages

Client protocol 4, amended in place:

| Message | Change |
| --- | --- |
| `WELCOME` | `small_pictures`, left out when false, set only on protocol 4 and only where the core can make them |
| `AGENT_READ_ATTACHMENT` | `within`, the edge in px (16 to 512), left out for the copy itself; only with the store of sent files |
| `ATTACHMENT` | unchanged: offsets and the total are the PNG's |
| `ERROR` | `picture`: `undrawable` or `unavailable`, left out otherwise |

Existing encodings stay byte for byte (`process R5`). A new transcript, `client-agent-small-pictures`, pins a small picture in two pieces, each refusal, and one that is no longer kept. An edge outside its bounds is an error when decoded. Without `small_pictures`, on either side, everything is as today.

### 9. A seventh crate

The limits (what a JPEG's and a WebP's decoder will hold), the decoding, and the scaling must be the same on both sides, or a picture would show at one edge of a limit and not at another. Neither binary may use the other's code (`ports R1`), and the shared crates may not use each other. So they move to `brindle-pictures`, which depends on `image` alone, takes a type, dimensions, an edge, and bytes, and gives pixels. Its own `Kind` stands for `brindle-transcript`'s `ImageType`, which each side maps. The helper takes the crate for Linux only, so the Windows helper doesn't grow.

**The count and the decoder must read a file the same way,** or the limit can be passed. A security review of the moved code found places where they didn't: a WebP frame's parts under other names, in a file that says it doesn't move, or longer than their frame, and JPEG headers with zeros, restart markers, or an application segment of 6 bytes. So a WebP whose layout isn't an ordinary encoder's is refused, and a JPEG's decoder is given a header rebuilt from the few segments it needs, each of a kind that it reads exactly. **Rejected: counting every JPEG as the worst there can be.** Nothing could fool it, but it is 11 bytes a pixel, so a baseline photo over about 24 megapixels, which many cameras and phones take, would no longer show. The program's own limit of 512 MiB holds whatever the count misses.

**Time is bounded too,** since Brindle itself decodes the open image and has no 10 s after which a program is ended. Files that are cheap to send and slow to decode were made and timed for each type (release build, 264 px):

| File | Size | Time |
| --- | --- | --- |
| JPEG, 1,000 scans of 65,500 by 8 px, not progressive | 11 KB | 0.12 s, and 11.5 s at 1.1 MB |
| JPEG, 10,000 scans of all colours, a comment after each | 190 KB | 3.3 s |
| JPEG, 40 MB of code tables | 40 MB | 1.3 s |
| PNG, 1 by 49,000,000 px, interlaced | 95 KB | 1.3 s |
| PNG, 4,000,000 empty pieces of data | 48 MB | 0.8 s |
| GIF, 13,000,000 comments before its frame | 39 MB | 0.3 s |
| WebP, lossy noise of 49 megapixels | 46 MB | 2.5 s |

Only the JPEG's scans have no end but the file's: each is a pass over the picture for as few as 11 bytes. The others are bounded by the 50 megapixels or the 50 MiB, and an animated WebP or GIF by its first frame. So a JPEG of more than **100 scans** is refused. Encoders write about 10 for a progressive photo, somewhat more by a script of one's own (`jpegtran -scans`), and one, or one for each colour, for any other: of 77 JPEGs on a development machine 34 have 10, one has 14, and 42 have 1. The decoder itself refuses more than 100 of a progressive one. The slowest file that was made within the limit, 47 MB, takes 2.6 s. The scans are counted up to the picture's end, and what follows that (a phone's film, a second picture) is not given to the decoder, so that it neither counts nor hides any.

**A PNG's extra data** is not given to its decoder: it unpacked a colour profile as it came, up to two rows of the picture, which are 800 MB for one of 50,000,000 by 1 px. It gets the chunks that a decoder must know, the transparency, and which way up the picture is. What the picture itself takes is worked out from its header before there is a decoder.

3,356 ordinary files gave the same pixels before and after these two.

**Rejected: a copy of the code in the helper.** The two would drift, and the difference is a security limit.

### 10. Order

After `remotes-pace-transfers`: that one fixes typing, this one the wait for pictures. It isn't made unneeded by the first (16 s for six photos at 10 Mbit/s), and it doesn't make the first unneeded, since sending images and opening them stay as large as they are.

### 11. Tests

- **The crate:** today's tests of `src/agent/pictures.rs`, moved, and "a small picture drawn again is the image drawn small", pixel by pixel, for each type, with transparency, turned, animated, and 16 bits a channel.
- **The core's rules** (`small.rs`): one at a time, at most 20 waiting for each session, the cache's bound, what goes with a copy and a session.
- **The real program,** in `remote-agent/tests/mcp/small_picture.rs`, beside the sent files' own, Linux only: each type; damaged bytes; one over the limits; a crash, a hang, and an attempt to open a file, a socket, or another program, each by a switch that exists only in debug builds (`BRINDLE_TEST_THUMBNAIL`, `process R20`), with a terminal session that goes on; not being able to shut itself in.
- **The zone:** which read is asked for, by endpoint, size, and what the server offers; each answer there is to one; a picture of the wrong size.
- **End to end:** the e2e case for a remote's sent files gains an image over 64 KiB, and the dump's line for it says `small`.

There is no performance case: the saving is a number of bytes, which the tests assert.

## Failures shown

An image that can't be drawn is the icon with its name, as today. A server that can't make small pictures shows nothing: thumbnails come from the whole image, and `core.log` says why once.

## Design system

Nothing that a person sees changes. The tile (`Thumbnail`), its placeholder, and its icon stay as `agents-sent-files` built them.

## Risks / Trade-offs

- **The helper grows by 9 %,** about a second more on the first connection to a host with each new build, at 10 Mbit/s. → Accepted for what every image after it saves.
- **Kernels and containers without `seccomp`.** → The program refuses to run, and thumbnails are as today.
- **A small host gets a burst of memory use** for a moment. → The decoder works out what an image takes before it starts, only one runs, and it is the first to go.
- **The remote's processor does the work.** On a slow host a large photo may take a second. → Reading it whole would take longer on any link slower than about 30 Mbit/s.
- **The `image` crate must be kept up to date in the helper too.** → It is one version in one lockfile.

## Migration Plan

Nothing to migrate. Either side without the change works as today.

## Decisions for the user

**Decided on 2026-12-24:** the user took every recommendation below, the second on the condition that the program that opens an image can open no file, reach no network, and start nothing. Decision 2 above has the proof of that.

1. **May the program Brindle puts on remotes grow by 1 MiB (9 %), to get image decoders?** Recommended: yes. Without them the remote can't make small pictures.
2. **Is it right that the remote decodes images at all?** Recommended: yes, but only in a separate program that can't open files, use the network, or start anything, so that a harmful image can't reach the user's sessions.
3. **Make a small picture when it is first looked at, or for every image when it is sent?** Recommended: when it is looked at. It costs nothing for images nobody scrolls to, and it works for images sent earlier.
4. **Keep thumbnails exactly as they look now, or allow a slight loss for a quarter of the size?** Recommended: exactly as now. They are 20 to 60 KB each.
5. **Keep small pictures only in the remote server's memory (8 MiB)?** Recommended: yes. After a server restart they are made again, a fraction of a second each. Nothing new is written to the remote's disk.
6. **Leave local agents' thumbnails as they are?** Recommended: yes. They are fast already.
7. **Move the image code to a small library that both programs share?** Recommended: yes. It adds a seventh part to the project, and keeps the safety limits the same on both sides.
