# Tasks

Never run `cargo fmt`. No `_ =>` arm on a Brindle enum. Agents never run a real agent.

## 1. Shared contracts

- [x] 1.1 Add `Asked` and `Entry::Permission.asks`, and `draws_blank`, to `brindle-transcript`, optional and left out when unset, kept by a replay and a page, with new fixtures and a fuzz case. Verify: `cargo test -p brindle-transcript`, with no existing fixture changed, and `draws_blank` checked over every code point.

## 2. The terminal server

- [x] 2.1 Decode the command and its directory in `acp/v1/decode.rs` into `forms::InputCommand`. Verify: a test over each agent's captured requests, and one over shapes that don't read.
- [x] 2.2 Keep what was asked on the permission entry in `reduce/permission.rs`: the raw input, and the command, the request's, else its call's; add it to `acp/limits.rs`'s sums. Verify: reducer tests from the captures, one over every order of inputs, and a checkpoint round trip.

## 3. The zone

- [x] 3.1 Add the pure `asked.rs`. Verify: unit tests, and the property test of design decision 2, which fails when the rule is loosened.
- [x] 3.2 Draw its parts in the row (Code Block, the detail's muted marks), and use it in the notification and the dump. Verify: model tests, and a real-core test that sends Codex's captured lines.
- [x] 3.3 Give `Confirmation` (AI Elements' Confirmation) text for its alert node. Verify: a tree test.
- [x] 3.4 Draw a subagent's request in the main conversation (`agents-breadcrumb-menus`) from the same function, in its row, notification, accessible text, and dump. Verify: a test that both kinds of row say the same, and the property test over each.

## 4. Docs and end to end

- [x] 4.1 Update `docs/code-map.md`, `docs/reference/debug-hooks.md`, and `ui/README.md`. Verify: the architecture tests.
- [x] 4.2 Run the agent e2e cases that show a permission request, headless. Verify: they pass.
- [x] 4.3 Run `cargo test --workspace` and the clippy command from AGENTS.md, and clippy for Windows. Verify: all pass.
