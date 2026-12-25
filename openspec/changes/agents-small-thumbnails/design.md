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
| Running a bounded program with a file as its input | platform item, both sets | `server/platform/{unix,windows}/bounded.rs` |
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

1. Makes itself the first to go when memory runs out (`oom_score_adj` 1000), so that a small host loses a thumbnail and not an agent.
2. Limits itself: 512 MiB of memory (the decoders' 256, scaling's 128, the image's 50, and the program), 10 s of processor time, no open files beyond its three, no file written, no core dump.
3. Gives up gaining privileges, and lets the kernel end it at any system call but reading, writing, memory, and exiting (`seccomp`, a list of what is allowed, written with `libc`, which the helper has).

It is given an empty environment and no path: its input is the copy, opened by the core as a read opens it (no link followed, a regular file only). It answers with a PNG, or a status: can't be drawn, or can't shut itself in. Being killed or crashing counts as can't be drawn.

### 3. When: when Brindle asks

- **Not when the file is sent.** That would decode for images nobody looks at, for local agents too, and wouldn't help images sent before.
- **Old stores need nothing:** the picture is made from the copy, whenever it was made. A copy that has gone answers "no longer kept", as a read does.
- **One at a time on a host,** in a place of its own beside the two for programs that read git state and usage (`ChildPlaces`), so that a terminal, a git status, or a file search never waits for it. At most 20 requests wait for each session, and one past that is refused. A zone asks for one at a time, so it never meets that. This is a new kind of worker for `process R8`, with these bounds: one at once, 10 s and then `AFTER_KILL`, at most four bytes for each pixel of the edge squared, plus 64 KiB, of output.

### 4. What is kept, and where

**In the core's memory, 8 MiB in all,** the one read the longest ago going first, by session, copy, and edge. That is about 200 pictures. They go with their copy and their session. After a core restart or an upgrade they are made again (`process R2`: nothing to checkpoint). A Brindle crash changes nothing.

**Rejected: a file beside the copy.** It would have to count against the session's 256 MiB, go with its copy, be known again after a restart, and be checked each time, since the agent runs as the same user and can replace it. All of that saves a tenth of a second or two after a restart.

### 5. The small picture is a PNG

- **The same pixels.** The crate decodes, scales, and turns as `pictures::draw` does. PNG keeps every pixel and its transparency, and Brindle draws it at its own size. A test holds the two paths equal.
- **Rejected: JPEG,** a quarter of the size, but it changes the look and has no transparency. The look must not change, and 20 to 60 KB is already little. **Rejected: lossless WebP,** no smaller.
- **An animation** gives its first frame, as today. **Dimensions over the limits,** a lossless WebP over about 340 KiB, and damaged bytes "can't be drawn", as today, and show the icon. An image over 50 megapixels, or of another type, isn't an image to the server in the first place.

### 6. When Brindle asks for a small one

`Thumbnail` reads become `Small { edge }` or `Whole`, by a pure rule: small when the zone's server offers it, the endpoint is a remote, and the copy is over 64 KiB. Below that the image is about as small as its thumbnail.

What comes back is still a remote's word. Brindle takes it only as a PNG of at most 512 KiB, with the dimensions that `scaled` gives for the entry's picture, or those turned on their side, and decodes it within the limits it has today. Anything else is the icon.

A picture that can't be drawn is the icon at once: the same code with the same limits has already said so, and reading megabytes to hear it again helps nobody. When the server couldn't try, Brindle reads the whole image, as today.

The outcomes are one closed enum, `SmallAnswer { Picture, Undrawable, Unavailable, Gone }`.

### 7. With paced transfers

The first answer for a small picture comes after it was made, which can take a second on a slow host. The pacer would take that for a queue. So `Reads` marks the first read of a small picture as untimed: its bytes count as on their way, and its trip isn't measured. One read of 64 KiB goes first, which nearly always is all of it. The rest of a larger one follows as any read.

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

The limits (`jpeg_held`, `webp_held`), the decoding, and the scaling must be the same on both sides, or a picture would show at one edge of a limit and not at another. Neither binary may use the other's code (`ports R1`), and the shared crates may not use each other. So they move to `brindle-pictures`, which depends on `image` alone, takes a type, dimensions, an edge, and bytes, and gives pixels. Its own `Kind` stands for `brindle-transcript`'s `ImageType`, which each side maps. The helper takes the crate for Linux only, so the Windows helper doesn't grow.

**Rejected: a copy of the code in the helper.** The two would drift, and the difference is a security limit.

### 10. Order

After `remotes-pace-transfers`: that one fixes typing, this one the wait for pictures. It isn't made unneeded by the first (16 s for six photos at 10 Mbit/s), and it doesn't make the first unneeded, since sending images and opening them stay as large as they are.

### 11. Tests

- **The crate:** today's tests of `src/agent/pictures.rs`, moved, and "a small picture drawn again is the image drawn small", pixel by pixel, for each type, with transparency, turned, animated, and 16 bits a channel.
- **The core's rules** (`small.rs`): one at a time, at most 20 waiting for each session, the cache's bound, what goes with a copy and a session.
- **The real program,** in `remote-agent/tests/agents/`, Linux only: each type; damaged bytes; one over the limits; a crash, a hang, and an attempt to open a file, each by a switch that exists only in debug builds (`BRINDLE_TEST_THUMBNAIL`, `process R20`), with a terminal session that goes on; not being able to shut itself in.
- **The zone:** which read is asked for, by endpoint, size, and what the server offers; each `SmallAnswer`; an answer of the wrong size.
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

Each has a default that is built unless the user says otherwise.

1. **May the program Brindle puts on remotes grow by 1 MiB (9 %), to get image decoders?** Recommended: yes. Without them the remote can't make small pictures.
2. **Is it right that the remote decodes images at all?** Recommended: yes, but only in a separate program that can't open files, use the network, or start anything, so that a harmful image can't reach the user's sessions.
3. **Make a small picture when it is first looked at, or for every image when it is sent?** Recommended: when it is looked at. It costs nothing for images nobody scrolls to, and it works for images sent earlier.
4. **Keep thumbnails exactly as they look now, or allow a slight loss for a quarter of the size?** Recommended: exactly as now. They are 20 to 60 KB each.
5. **Keep small pictures only in the remote server's memory (8 MiB)?** Recommended: yes. After a server restart they are made again, a fraction of a second each. Nothing new is written to the remote's disk.
6. **Leave local agents' thumbnails as they are?** Recommended: yes. They are fast already.
7. **Move the image code to a small library that both programs share?** Recommended: yes. It adds a seventh part to the project, and keeps the safety limits the same on both sides.
