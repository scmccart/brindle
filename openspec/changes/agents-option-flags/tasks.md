# Tasks

Docs only until applied. Never run `cargo fmt` (the repository isn't rustfmt-formatted).

## 1. Start

- [ ] 1.1 Rebase on main and re-read what this change touches, since `agents-air-codex` and `agents-usage-codex` (unmerged) change the reducer: `parse_args_from`, `AgentLaunch`, `launch_profile` and `LaunchRefusal` (`src/main.rs`), `Request`, `AgentRequest`, `AGENT_CHOOSE_KIND`, `refusal_text` and `Request::asked` (`src/instance.rs`), `LaunchWith`/`LaunchPlan` (`src/workspace/launch.rs`), `starting_options` and `agent_spawn_request` (`src/agent/spawn.rs`), `OptionSetting` and the profile's `options` checks (`src/config.rs`), and `Unmatched` (`remote-agent/src/acp/reduce/starting.rs`). Note in design.md's Context anything that moved. Verify with `git log --oneline origin/main -1` matching the base and `openspec validate agents-option-flags --strict`.

## 2. Pure code and the shared contract

- [ ] 2.1 Move the profile's per-entry check (empty key, over `MAX_STARTING_TEXT`, a control character) into `config::check_option_entry`, used by the profile's `options` parsing, with its existing tests passing unchanged. Verify with `cargo test -p brindle config`.
- [ ] 2.2 Add `LaunchOption` and `parse_launch_option` (decisions 1–3, 9): `KEY=VALUE` split at the first `=`, `true`/`false` as a flag, each usage error of decision 3's table, with unit tests for every row. Verify with `cargo test -p brindle parse_launch_option`.
- [ ] 2.3 Add `-o/--option` to `parse_args_from` and `AgentLaunch::options`: repeatable, a duplicate key and a 33rd value refused, `-o` under `terminal`, before a subcommand and with `-c`/`-r` refused (decision 4), in any order with PROFILE, `-d` and `-p`; extend the argument tests beside `-c`/`-r`'s. Verify with `cargo test -p brindle parse_args`.
- [ ] 2.4 Make `spawn::starting_options` merge layers by key, ASCII case ignored (decision 5), the launch's layer last, with unit tests: a launch key replaces the profile's, `Model` replaces `model`, different keys are both sent profile first, no launch values gives today's list. Verify with `cargo test -p brindle agent::spawn`.
- [ ] 2.5 Refuse a merged list over 32 in `launch_profile` with a `LaunchRefusal` (decision 5's text), with a unit test beside the unknown-profile ones. Verify with `cargo test -p brindle launch_profile`.
- [ ] 2.6 Add `AgentRequest::options`, `AGENT_OPTIONS_KIND`, its reading in `Request::asked` (values checked again, `usage:` for a bad one) and `refusal_text`'s older-Brindle text (decision 6), with transcript tests: the encoded line with options, a request without them unchanged byte for byte, the decode to `Forward::Agent`, and an older instance's refusal text. Verify with `cargo test -p brindle instance`.
- [ ] 2.7 Reword `Unmatched`'s notices (decision 8) and update the tests and fixtures that match them. Verify with `cargo test -p brindle-remote-agent acp::reduce::starting` and `cargo test -p brindle-remote-agent --test agents`.

## 3. Shell

- [ ] 3.1 Carry the launch's values through `LaunchWith::Agent` and `LaunchPlan::Agent` into the zone's first `SPAWN_AGENT` only (decision 7), for a launch that becomes the instance and one handed to it; the pending chips show the merged values. Add a `Workspace` test in a GPUI test window: a launch with `-o mode=plan` sends `mode` `plan` in its spawn and shows it pending, and a later New conversation in that zone sends none. Verify with `cargo test -p brindle workspace::window_tests`.

## 4. End to end and docs

- [ ] 4.1 Add the e2e case `agent-option-flags` (`tests/e2e/cases/agent_options.rs` and the case list): `brindle agent Fake -o mode=plan -o speed=fast -p hi` with the fake ACP agent: the mode's set reaches the agent before the prompt, the dump shows `plan` and the miss notice, and the prompt is answered. Verify with `systemd-run --user --scope --quiet scripts/with-xvfb env BRINDLE_E2E=1 cargo test --test e2e -- agent-option-flags`.
- [ ] 4.2 Document `-o/--option` in README.md's command-line section and `brindle --help`'s text, and update `docs/code-map.md`'s `instance.rs` entry (the new kind) and `workspace.rs` entry (a launch's values). Verify by reading `brindle --help` output and `cargo test -p brindle help`.
- [ ] 4.3 Run the full checks. Verify with `cargo test --workspace` and `cargo clippy --locked --workspace --all-targets -- -D warnings`.

## Workflow follow-up

- Archive the change in the implementation PR, syncing its delta specs.
