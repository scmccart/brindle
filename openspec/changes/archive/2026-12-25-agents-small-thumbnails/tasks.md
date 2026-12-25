# Tasks

Tests come first in each group, named as sentences (`testing R15`). No test sleeps (`testing R9`). Verify commands run from the repository root. `remotes-pace-transfers` is on `main` before this starts.

## 1. The shared crate

- [x] 1.1 Add the crate `brindle-pictures` in `pictures/`, with `image` alone as its dependency, and move the decoding, its limits, its scaling, and their tests out of `src/agent/pictures.rs` unchanged. What needs GPUI stays there. In the same commit change `ports R1`, `R3`, the README's dependency rule and diagram, `AGENTS.md`'s summary, `.agents/rules/`, and `tests/architecture.rs` (the seven crates, its closed list, and that only this crate names `image`). Verify: `cargo test -p brindle-pictures`, `cargo test -p brindle agent::pictures`, `cargo test -p brindle --test architecture`, and `git diff main -- Cargo.lock` shows only the new workspace member.
- [x] 1.2 Add writing a small picture as PNG, and the test "a small picture drawn again is the image drawn small" for each type, with transparency, turned, animated, and 16 bits a channel. Verify: `cargo test -p brindle-pictures`.

## 2. The messages

- [x] 2.1 In `remote-protocol/src/client.rs`, add `Welcome.small_pictures`, `AgentReadAttachment.within` (16 to 512, only with the sent store, checked when decoded), and `ErrorMessage.picture`, with the module's notes. Add the transcript `client-agent-small-pictures`. Verify: `cargo test -p brindle-remote-protocol`, and no existing fixture changed.

## 3. The program that decodes

- [x] 3.1 Add the hidden role `brindle-remote thumbnail EDGE` in `remote-agent/src/server/picture.rs`, declared for Linux only, a row in `ports`' table and `SEAMS`: it shuts itself in as design decision 2 says, then reads, draws, and writes. Its statuses are a closed enum that the core reads. The crate joins the helper's Linux dependencies and its list in `ports R3`. Tests run the real binary: each type, damaged bytes, one over the limits, an input that isn't an image. Verify: `cargo test -p brindle-remote-agent --test mcp small_picture`.
- [x] 3.2 Add the debug-only switch `BRINDLE_TEST_THUMBNAIL` (`crash`, `hang`, `memory`, `lie`, the name of a step of shutting itself in, which then fails, `unused-filter`, `seen`, which leaves it open to a test's eyes, and what an image that took the program over might try: `open-a-file`, `open-a-socket`, `connect`, `fork`, `exec`, `ptrace`, `signal`), listed by `--list-fault-switches` and in `process R20`. Tests: "a program that opens a file is ended by the kernel", "one that can't shut itself in reads nothing". Verify: the same command.
- [x] 3.3 Build the static helper and record its size beside design.md's. Verify: `cargo build --release --locked -p brindle-remote-agent --target x86_64-unknown-linux-musl`, at most 1.2 MiB larger than `main`'s.

## 4. The core

- [x] 4.1 Add the pure `server/core/small.rs`: which picture is made next, at most 20 waiting for each session, every read of one picture answered in order once it is made, the cache of 8 MiB, and what goes with a copy and a session. Add it to `PURE_MODULES` and `fcis`'s table. Verify: `cargo test -p brindle-remote-agent server::core::small`.
- [x] 4.2 Add `platform::small_picture` and `MAKES_PICTURES` to both platforms, on Linux over `run_bounded`'s run with the copy as the program's input, and the pure `platform/small.rs` that judges what it came to. Windows makes none, so its `run_bounded` stays as it is. Verify: `cargo test -p brindle-remote-agent platform`, and `cargo check` of the helper for Windows.
- [x] 4.3 Add `server/core/small_reads.rs`: the worker, its place of its own in `ChildPlaces`, the 10 s limit, the kill at the core's exit, and the answers. Offer `small_pictures` from `platform::MAKES_PICTURES`. Real-core tests: a small picture of each type, "the server carries on when an image crashes its decoder", "a terminal echoes while a picture hangs", a copy that has gone, a text file, one made again after a core restart, one that nobody waits for any more is ended, and none outlives the core. That one goes with its copy is `small.rs`' test. Verify: `cargo test -p brindle-remote-agent --test mcp small_picture`.
- [x] 4.4 Add this worker to `process R8` with its bounds, and update `docs/code-map.md`'s entry on sent files. Verify: `cargo test -p brindle --test architecture`.

## 5. The zone

- [x] 5.1 In `src/agent/model/pictures.rs`, choose between `Small` and `Whole` by the endpoint, the copy's size, and what the server offers, take each answer there is to one, and check a small picture's type, length, and dimensions before it is decoded. Tests: one for each row of design decision 6, "a picture of another size is the icon", "one that can't be drawn isn't read whole", "one the server couldn't make is read whole". Verify: `cargo test -p brindle agent::model::pictures`.
- [x] 5.2 Send `within`, and mark the first read of a small picture as untimed in `reads.rs` and `pace.rs`. Test: "a second spent making a picture doesn't shrink the window". Verify: `cargo test -p brindle server::client`.
- [x] 5.3 Say in the dump's line of a sent picture whether its thumbnail came small, and describe it in `docs/reference/debug-hooks.md`. Update `docs/code-map.md`'s entry on pictures. Verify: `cargo test -p brindle agent::`.

## 6. End to end

- [x] 6.1 Add an image over 64 KiB to the e2e case for a remote's sent files (`tests/e2e/cases/remote.rs`): its thumbnail shows, the dump says it came small, and pressing it opens the whole image. Verify: the case passes in CI, or from a checkout outside hidden directories.
- [x] 6.2 Run `cargo test --workspace --locked`, `cargo clippy --locked --workspace --all-targets -- -D warnings`, and `openspec validate agents-small-thumbnails --strict`. Verify: all pass.

## 7. After the review

- [x] 7.1 Refuse a JPEG of more than 100 scans, and give its decoder nothing after the picture's end; give a PNG's decoder no extra data, and work out what it takes from its header first. Tests: "a JPEG of more scans than any encoder writes is refused", "what follows a JPEG's end is left out", "a PNG's extra data is never unpacked". Verify: `cargo test -p brindle-pictures`.
- [x] 7.2 Hold the lockdown by tests: the filter for every call number and machine, each step failing, and what the kernel says of the waiting program. Allow `madvise` only for giving memory back, and fail on a machine whose calls aren't known. Verify: `cargo test -p brindle-remote-agent small_picture`, `cargo test -p brindle-remote-agent server::picture`, and each of the review's mutations fails one.
- [x] 7.3 Read the whole image when something else killed the program, and believe that a host makes no small pictures only while the image was untouched. Verify: `cargo test -p brindle-remote-agent --test mcp small_picture`.
- [x] 7.4 Let an opened image go before pictures that are still made, and don't keep one whose copy went meanwhile. Verify: `cargo test -p brindle server::client`, `cargo test -p brindle-remote-agent server::core::small`.

## Workflow follow-up

- Archive in the implementation PR, syncing the delta specs.
- Ask the user to compare a photo's, a drawing's, and a transparent image's thumbnails from a remote with a local agent's.
