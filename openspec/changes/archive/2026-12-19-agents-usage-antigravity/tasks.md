# Tasks

Before starting:
- `agents-quota-status` must be built: this change feeds its model, `QUOTA_READ` and displays.
- If `agents-git-status` hasn't landed, add its `run_bounded` seam item here as its task 1.2 describes, and tell that change it exists.
- The wire change amends client protocol 4 in place (design decision 7); re-check with the user that this still holds.
- Never run `cargo fmt`: the repository isn't rustfmt-formatted. Never run a real `agy` in tests: fixtures and a fake program only.

## 1. Shared contracts

- [x] 1.1 Use `QuotaSource::AgyCli`, which `agents-quota-status` declares (add no value to the enum). Verify with a round-trip unit test of a snapshot with that source.
- [x] 1.2 Add `QUOTA_READ.session?`, `QUOTA_READ.readers?` and `UsageLimits.failed?` (with `value` optional) to `remote-protocol/src/client.rs` with the protocol notes (decision 7). Verify with the transcripts `client-quota-read-session`, `client-quota-read-readers` and `client-quota-failed`, the existing quota and usage transcripts unchanged byte for byte, and the decoders in `fuzz.rs`.
- [x] 1.3 Derive fixtures from the JOB C capture (79e6c920, `quota/agy-*`): the JSON stdout, the text stdout, exit 1's stderr, exit 2's stderr, into `remote-agent/src/usage/agy/fixtures/`. Verify by reading them against the capture and checking no user name or path is in them.

## 2. Pure code (`brindle-remote-agent`)

- [x] 2.1 Add `remote-agent/src/usage/agy.rs` (`reader_of`, the commands, `parse_json`, `parse_text`, `AgyRead`, `outcome`) and add it to `PURE_MODULES` and fcis's table (decisions 1 and 3). Verify with unit tests over the fixtures: four buckets in two groups as used shares (0.7 left → 30%), a full bucket with no reset, exit 2 then text, exit 1 with its `Error:` line, no such line, `NotFound`, `TimedOut`, empty stdout, a truncated JSON, remaining fractions 1.2 and −0.1 clamped, an unknown window kept as text, a bad text row counted; `reader_of` for `agy`, `AGY.EXE`, `agy.cmd`, `/opt/bin/agy`, `codex-acp` and `npx`; and a fuzz test of both parsers.
- [x] 2.2 Add `remote-agent/src/usage/readers.rs` with `ReaderFloor` (decision 4). Verify with unit tests: a second request within 60 s answered from the last outcome; a request during a read joined to it; a failure floored like a read.

## 3. The core (shell)

- [x] 3.1 Run the reader on `ChildPlaces` as a usage reader (`agents-git-status` decision 2) through `run_bounded` (`AGY_TIME` 10 s, 256 KiB, 16 KiB of stderr; the retry on exit 2), keep reads in the ledger and on the profile's conversations, keep failures in memory, and answer `QUOTA_READ` with `session` and `readers` (decisions 2, 4 and 5); edit `docs/architecture/process-architecture.md`'s R8 in the same commit. Verify with real-process tests in `remote-agent/tests/core.rs` using a fake `agy` script on a temporary `PATH` (printing the fixture JSON; exiting 2 then printing the text; exiting 1 with the error line; sleeping past 10 s): the answer's snapshot and the conversations' `details.quota`; the text fallback; the failure's reason; the slow one stopped and reaped; a second read inside a minute runs nothing; a program not called `agy` never runs.

## 4. Brindle's client and model

- [x] 4.1 Add `PoolScope::Group`, group matching and `QuotaAsk` to `src/agent/model/quota.rs` (decisions 4 and 6). Verify with unit tests: `gemini-3-pro` matches `Gemini Models`, `claude-sonnet-5-5` and `gpt-5` match `Claude and GPT models`; another group shown only when marked; a window with no reset left out of the zone; `QuotaAsk` asks when shown and at a shown turn's end, never hidden, at most once in 60 s.
- [x] 4.2 Name Antigravity profiles in the Usage section's `QUOTA_READ` (`reader_of` over the host's agent profiles) and show a profile's failure (`UsageModel`). Verify with unit tests of the readers chosen per host and of a failure entry with and without a kept read.

## 5. The views

- [x] 5.1 Send the zone's ask from `src/agent/view.rs` on show and on a shown turn's end, and draw the group windows through `ContextUsage` (approved gap G10). Verify with a view test in `src/agent/view/tests/` (a GPUI test window, the fake ACP agent named as Antigravity, the core with a fake `agy`): the card shows the current model's group; a hidden zone asks nothing.
- [x] 5.2 Show a failed read as an Alert (https://ui.shadcn.com/docs/components/alert) inside the profile's ItemGroup in the Usage section. Verify with a view test on a real core with a fake `agy` that exits 1.

## 6. Manual checks and docs

- [x] 6.1 Add manual checks to `docs/manual-checks/README.md`: a real Antigravity profile's windows in the zone and the Usage section matching `agy usage`, locally and over SSH, and offline showing the failure. Verify by reading the steps against the built views.
- [x] 6.2 Update `docs/code-map.md` (the reader, its floor, the zone's ask). Verify by reading it against the code.

## 7. Integration

- [x] 7.1 Run `cargo test --workspace` and `cargo clippy --locked --workspace --all-targets -- -D warnings`. Verify both pass.

## 8. Review fixes (2026-12-19)

- [x] 8.1 Decide where a read goes in the pure `readers::keep` and what a `QUOTA_READ` reads in `readers::plans`, and cap the reads waiting for a place at `MAX_WAITING_READS` (decisions 4 and 5). Verify with unit tests: the asking session's name, a session restarted with another profile, the ledger's name and `agy`; the readers named once, the session's merged with its profile's; past the bound a new read starts none while a running one is joined.
- [x] 8.2 Ask for a zone's limits while its tab is the selected one of an active window (`Workspace::follow_shown_zones`, `Agent::set_shown`), naming the zone's profile's reader (decisions 4 and 8). Verify with a window test: two Antigravity tabs, one split, in an inactive window ask nothing; activated, both zones of the selected tab ask with their profile; the other tab selected, it asks; a hidden zone's turn end asks nothing; a split into the shown tab asks.
- [x] 8.3 Ask only the named session's agent process (`quota_reads::to_ask`). Verify with a unit test.
- [x] 8.4 Start `run_bounded`'s program inside its job and with only its pipes inherited on Windows, and kill every run's tree at the core's exit (`Trees`, decisions 2 and 8); move `RunOutcome` to `remote-agent/src/program.rs`; take `collect`'s verdict into a pure function; give the seam's tests a cleanup guard. Verify with a real-core test that a stopped core leaves neither `agy` nor its child, unit tests of `verdict`, `Trees` and `collect`, and Windows clippy for `brindle-remote-agent`.
- [ ] 8.7 Run `run_bounded`'s Windows tests (`cargo test -p brindle-remote-agent --bin brindle-remote -- bounded`) in the Windows session: a `.cmd` shim with arguments, a refused argument, the deadline, and ending the job ending the shim's grandchildren. Verify they pass.
- [x] 8.5 Name `AFTER_KILL`, the waiting bound, the job-before-run and the core-exit kill in `process R8`, with its end clause for workers that start a program, and drop `failed=` from decision 6. Verify by reading R8 against the code.
- [x] 8.6 Show a successful read in the Usage section with no zone open. Verify with a window test on a real core with a fake `agy` printing the fixture.

## Workflow follow-up

- Archive the change in the implementation PR once the review is done, syncing its four deltas.
