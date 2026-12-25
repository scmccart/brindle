# Tasks

Tests come first in each group, named as sentences (`testing R15`). No test sleeps or asserts wall-clock time (`testing R8`, `R9`). Verify commands run from the repository root. The numbers this change rests on are in design.md, "Measurements".

## 1. The messages

- [ ] 1.1 In `remote-protocol/src/client.rs`, add `Welcome.paced`, `AgentUploadBegin.acks`, `AgentReadAttachment.length`, and `AGENT_UPLOAD_GOT` (52, binary), with the module's table and its notes on uploads and reads. A length of 0 is an error when decoded. Add the new message to `fuzz.rs`. Verify: `cargo test -p brindle-remote-protocol`, and `git diff --stat main -- remote-protocol/tests/fixtures/` shows only added files.
- [ ] 1.2 Add the transcript `client-agent-paced`: a `WELCOME` with `paced`, an upload with acknowledgements, one that passes its length and is still acknowledged, and reads with a length, two of them on their way at once. Verify: `cargo test -p brindle-remote-protocol --test transcripts`.

## 2. The decisions (pure)

- [ ] 2.1 Add `src/server/client/pace.rs`: `Pacer` (`room`, `sent`, `arrived`, each with `now` where it needs the time) and `Lane::{Unpaced, Paced}`, by design decisions 2, 3, and 6. Tests: the window grows while nothing waits and only when it was the limit; it shrinks when pieces wait; it stays between its floor and its ceiling; one piece may always go when none is on its way; the link's delay is measured again after 10 s; an arrival nobody waits for changes nothing. Add it to `PURE_MODULES` and `fcis`'s table. Verify: `cargo test -p brindle server::client::pace` and `cargo test -p brindle --test architecture`.
- [ ] 2.2 Let `Uploads` go by a lane: unpaced as today, or as many pieces as the pacer has room for, the next when one is acknowledged. A stop sends the end at once, and pieces on their way stay counted. Its existing tests pass for the unpaced lane, unchanged but for one line: after a lost link, an upload begins once the next is up. Verify: `cargo test -p brindle server::client::upload`.
- [ ] 2.3 Add `src/server/client/reads.rs`: `Reads`, by design decision 4 (purposes in order, zones of one purpose in turns, pieces in order under the zone's request, held while the zone is behind, drop, a kept attachment's read going on over a new link). Add it to `PURE_MODULES` and `fcis`'s table. Tests: one for each of those, and "a dropped read's answers still count until they arrive". Verify: `cargo test -p brindle server::client::reads`.
- [ ] 2.4 Add the simulated link and clock to `pace.rs`'s tests, driving the real `Uploads`, `Reads`, and `Pacer`, with the bounds of design decision 10, and the unpaced run that must show over a second. Verify: `cargo test -p brindle a_key_waits_a_tenth_of_a_second_behind_files_on_every_simulated_link`, twice, with the same numbers.

## 3. The core

- [ ] 3.1 Offer `paced` on protocol 4 (`policy.rs`, `clients.rs`), acknowledge each piece of an upload that asked (`kept.rs`), a failed one's too, and read at most `length` bytes. Tests in `policy.rs`, and in `remote-agent/tests/agents/` against the real core: "each piece is acknowledged in order with what arrived", "an upload that didn't ask gets no acknowledgement", "a read gets as many bytes as it asked for", "reads on their way at once are answered in order". Verify: `cargo test -p brindle-remote-agent`.
- [ ] 3.2 Update `docs/code-map.md`'s entries on kept attachments and the protocols. Verify: they name `AGENT_UPLOAD_GOT`, `acks`, `length`, and `paced`.

## 4. The connection

- [ ] 4.1 Give each link its lanes when it comes up (paced for a relay whose `WELCOME` says so), stamp arrivals on the reader thread before a frame is handled, and drive `Uploads` and `Reads` from acknowledgements and answers in place of `upload_written` on a paced lane. The upload's progress is what was acknowledged. Tests with the fake relay in `connection.rs`: "nothing past the window goes out while nothing is acknowledged", "a local link asks for no acknowledgement", "a new link starts from a small window", "a stop's end goes out at once". Verify: `cargo test -p brindle server::client`.
- [ ] 4.2 Let `Session` and `Requests` read a copy with a purpose, say how much of a read was taken, and drop a read. Tests: `session.rs`'s transcript tests for a local link whose core offers `paced`, and `connection.rs`'s for a relay that offers it and for one that doesn't. Verify: `cargo test -p brindle server::client::session` and `cargo test -p brindle server::client::connection`.
- [ ] 4.3 Update `process R9`'s list (the two windows and a read's hold) and `docs/code-map.md`'s entry on Brindle's client. Verify: `cargo test -p brindle --test architecture`.

## 5. The zones

- [ ] 5.1 Have the sent-files model and the attachment sheet ask for a copy once, with its purpose, take its pieces as they come and say how much was taken (a download's once it is written), and drop a read that isn't wanted. The model's and the entity's tests change where they counted a request for each piece. Verify: `cargo test -p brindle agent::`.
- [ ] 5.2 Test in `src/agent/view/tests/real_core/`: an image sent and one read back over a paced link are byte for byte the same. Verify: `cargo test -p brindle real_core`.

## 6. The performance case

- [ ] 6.1 Add `tests/perf/`'s `remote-latency-upload`, with a stand-in `ssh` that runs the relay behind a pipe of 10 Mbit/s and 40 ms, as design decision 10 says, with a `--self-test` of the pipe's arithmetic, and a run without the upload to compare with. Describe it in `docs/reference/perf.md`. Verify: `BRINDLE_PERF=1 scripts/with-xvfb cargo test --test perf -- remote-latency-upload` reports both runs, and against `main` the upload's median is over ten times larger there.
- [ ] 6.2 Record its numbers beside design.md's table. If the paced median is more than 0.1 s above the run without an upload, stop and look at why before the change is finished.

## 7. The whole

- [ ] 7.1 Run `cargo test --workspace --locked`, `cargo clippy --locked --workspace --all-targets -- -D warnings`, and `openspec validate remotes-pace-transfers --strict`. Verify: all pass.

## Workflow follow-up

- Archive in the implementation PR, syncing the delta specs.
- Ask the user to type on a real remote of theirs while they send an image, and to say whether it lags.
