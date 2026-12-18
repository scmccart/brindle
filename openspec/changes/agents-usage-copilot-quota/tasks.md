# Tasks

Before starting:
- `agents-quota-status` and `agents-usage-antigravity` must be built: this change reuses their model, wire, floor, failures and the zone's ask.
- Never run `cargo fmt`: the repository isn't rustfmt-formatted. Never run a real `copilot` in tests: fixtures and a fake server program only.

## 1. Shared contracts

- [ ] 1.1 Use `QuotaSource::CopilotCli`, which `agents-quota-status` declares (add no value to the enum). Verify with a round-trip unit test of a snapshot with that source.
- [ ] 1.2 Derive fixtures from the JOB C capture (79e6c920, `quota/copilot-headless-getquota.json`): the port line, the `connect` answer, the `account.getQuota` answer with its three snapshots and a `-32001` error, framed as the CLI sends them, into `remote-agent/src/usage/copilot_quota/fixtures/`, with the login and token dropped. Verify by reading them against the capture and checking no login, token or path is in them.
- [ ] 1.3 Add the seam item `start_reader` and `ReaderChild::{lines, kill_tree}` to `remote-agent/src/server/platform/{unix,windows}/` (decision 4). Verify with tests on both platforms (CI's Linux and Windows jobs): a child that starts a grandchild has both stopped by `kill_tree`; lines from both pipes up to the cap; a deadline ends `lines`; a missing program is `NotFound`; `platform_cfgs_stay_in_their_seams` passes.

## 2. Pure code (`brindle-remote-agent`)

- [ ] 2.1 Add `remote-agent/src/usage/copilot_quota.rs` (`reader_of`, `parse_port`, `encode`, `Frames`, the two requests, `quota_snapshot`, `CopilotRead`, `scrub`) to `PURE_MODULES` and fcis's table (decisions 1, 3 and 5). Verify with unit tests over the fixtures: `chat` as 3.5% used, 7 of 200 requests, reset 2027-01-01; `completions` unlimited; `premium_interactions` unavailable and billed by tokens; `-32001` as `Refused`; frames split at every byte and joined; a missing length, a header past 8 KiB and a 2 MiB body as errors; `remainingPercentage` 120 and −5 clamped; `resetDate` absent and as a time; an unknown snapshot key kept as a pool; `scrub` removing every occurrence of a token; `parse_port` refusing 0 and 70000; `reader_of` for `copilot`, `copilot.cmd`, `COPILOT.EXE`, `/usr/local/bin/copilot` and `agy`; and a fuzz test of `Frames` and `quota_snapshot`.

## 3. The core (shell)

- [ ] 3.1 Add the Copilot reader worker to `server/core/usage.rs` on `ChildPlaces` as a usage reader (`agents-git-status` decision 2; decision 2 here: token, start, port, loopback connect, `connect`, `account.getQuota`, stop on every path, `COPILOT_TIME` 15 s), routed through the reader floor and failures of `agents-usage-antigravity`; edit `docs/architecture/process-architecture.md`'s R8 in the same commit. Verify with real-process tests in `remote-agent/tests/core.rs` using a fake `copilot` program (a small test binary or script on a temporary `PATH` that announces a port, checks `COPILOT_CONNECTION_TOKEN`, frames the fixture answers, and records whether it was stopped): a read's pools in the answer and on the profile's conversations; a wrong token refused; a fake that exits before a port gives `NoServer` with its `Error:` line, the token scrubbed; a fake that never announces is stopped after 15 s with its child; a second read inside a minute starts nothing; the fake is not running after any read.

## 4. Brindle's client and model

- [ ] 4.1 Scope `CopilotCli` pools as `Plan` and name their windows by the pool's label in `src/agent/model/quota.rs`, and show requests, `unlimited` and `unavailable · billed by tokens` in `src/settings_dialog/usage_model.rs`; name Copilot profiles in the section's readers (decision 7). Verify with unit tests: `Chat 3% · resets 14d` in the zone, nothing for unlimited or unavailable pools, the section's three lines, and the readers chosen per host.

## 5. The views

- [ ] 5.1 Show Copilot's pools through `ContextUsage` (approved gap G10) and the zone's ask when shown, and the section's pools with Item and Progress (https://ui.shadcn.com/docs/components/item, https://ui.shadcn.com/docs/components/progress). Verify with a view test in `src/agent/view/tests/` (the fake ACP agent named `Copilot`, the core with the fake `copilot`): the card shows `Chat 3% · resets …` beside the AI credits row; and a view test of the Usage section on a real core.

## 6. Manual checks and docs

- [ ] 6.1 Add manual checks to `docs/manual-checks/README.md`: a real Copilot profile's entitlements in the zone and the Usage section matching GitHub's own settings page, locally and over SSH, on Linux and Windows (the `.cmd` shim stopped with its Node child), and a logged-out CLI showing the failure. Verify by reading the steps against the built views.
- [ ] 6.2 Update `docs/code-map.md` (the Copilot reader, `start_reader`, the token's handling). Verify by reading it against the code.

## 7. Integration

- [ ] 7.1 Run `cargo test --workspace` and `cargo clippy --locked --workspace --all-targets -- -D warnings`. Verify both pass.

## Workflow follow-up

- Archive the change in the implementation PR once the review is done, syncing its four deltas.
