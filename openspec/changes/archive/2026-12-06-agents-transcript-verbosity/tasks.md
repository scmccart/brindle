# Tasks

## 1. Shared contracts (design decisions 1, 5)

- [x] 1.1 In `transcript/src/event.rs`, add `NoticeWeight { Normal, Detail }` (snake_case) and the `weight` field on `Entry::Notice`, defaulted and skipped when `Normal`. Add a fixture of a `detail` notice in `transcript/tests/`. Verify: existing fixtures decode unchanged, a notice without `weight` decodes as `Normal`, and the new fixture round-trips.
- [x] 1.2 Update every `Entry::Notice` constructor and match in the workspace (`fold.rs`, `page.rs`, `fuzz.rs`, `remote-agent`, `src/agent`) for the new field. Verify: `cargo test --workspace` compiles and passes.

## 2. The terminal server (decision 1)

- [x] 2.1 Change the reducer's `notice` (`remote-agent/src/acp/reduce/mod.rs`) to take a `NoticeWeight`. Pass `Detail` at the commands and options bounds (`options.rs`), the permission options of unknown kind and those left out (`permission.rs`), and the unreadable tool content items (`tools.rs`), and `Normal` at every other site. Verify: reducer tests assert the weight of the commands-bound notice and of a dropped-line notice, and a checkpoint round-trip keeps a `detail` weight.
- [x] 2.2 Update `docs/code-map.md`'s ACP client entry: notices carry a weight, and which ones are `detail`.

## 3. Brindle's pure model (decisions 2, 4)

- [x] 3.1 Add `Transcript { Quiet, Normal, Verbose }` and `[agent] transcript` to `src/config.rs`, read as `tool_details` is. Verify: unit tests for the default, each value, and an unknown value reported as a config error naming the key.
- [x] 3.2 Add the pure `notice_shown(level, weight, transcript, details)` and the per-zone `Details` state in `src/agent/model/`. Make the block list skip hidden notices, and add `toggle_detail_notices` returning splices through the block list's splice path (not through `toggle_tool_details`, which `agents-ui-reference-gaps` retires). Verify: unit tests over the whole truth table, and a model test that a toggle and a setting change splice the right blocks in and out.
- [x] 3.3 Dump: only drawn notices, ` weight=detail` on a drawn detail notice, and `--- notices-hidden count=N`. Verify: dump unit tests for both scenarios in `command-line`'s requirement. Update CLAUDE.md's dump paragraph.

## 4. Brindle's shell and UI (decision 3)

- [x] 4.1 Add `toggle_detail_notices` to `src/actions.rs` (palette title "Toggle Detail Notices", in the agent zone context, with no key) and the entity's handler. Apply a config reload's `transcript` to open zones. The notice line keeps its existing drawing (`agent-zones`' "Notices in the conversation"). Verify: a view test in a GPUI test window, where a zone at `normal` doesn't draw the detail notice, draws it after the action, and a second zone is unaffected.
- [x] 4.2 README.md's `[agent]` keys: `transcript` and its values. `docs/code-map.md`'s `agent/` entry: the filter and the toggle.
- [x] 4.3 E2E: in an existing agent case whose fake agent offers more commands than the bound (or a new step in one), check the dump has `--- notices-hidden count=1` and no `are kept` line. Verify: `BRINDLE_E2E=1 cargo test --test e2e` for that case under `scripts/with-xvfb`.

## 5. Integration

- [x] 5.1 Run the `architecture-review` skill on the diff (`fcis R1`, `types R1`–`R2`, `process R4`–`R6`) and fix what it finds. Run `cargo test --workspace` and clippy with `-D warnings`, and check that they pass.

## 6. Manual checks

- [ ] 6.1 Against a real Claude profile, at the default: no "commands … are kept" line. With `transcript = "verbose"` saved while the zone is open, the line appears in place.
