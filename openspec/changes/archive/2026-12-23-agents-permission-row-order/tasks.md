# Tasks

## 1. The terminal server

- [x] 1.1 Keep a `toolCall` that doesn't decode as it was sent, with `AskedRun::Garbled`, a fixture, and a fuzz case. Verify: decoder and reducer tests, and no existing fixture changed.
- [x] 1.2 Count content and locations that can't be read in the call's `more`. Verify: reducer tests, the same update sent twice included.
- [x] 1.3 Read a request's directory from its whole raw input, and use it for an older command too. Verify: a reducer test with inputs the log cuts.

## 2. The zone

- [x] 2.1 Order the parts as design decision 1 says, and drop the title's standing in beside anything else. Verify: unit tests, the property test, which fails for each loosened rule, and a window test that the command and the buttons are in view under a long text, a long directory, and a long command.
- [x] 2.2 Title a subagent's request as decision 2 says. Verify: the property test reads the title drawn; tests with hostile names.
- [x] 2.3 Say what is missing in the row, the accessible text, the dump, and the notification. Verify: unit tests.
- [x] 2.4 Show a raw input as sent when reading it would change it. Verify: a unit test.
- [x] 2.5 Give the accessible text every field. Verify: a unit test, and the tree test.

## 3. Docs and end to end

- [x] 3.1 Update `docs/code-map.md`, `docs/reference/debug-hooks.md`, and the manual checks. Verify: the architecture tests.
- [x] 3.2 Run the permission and subagent e2e cases, headless. Verify: they pass.
- [x] 3.3 Run `cargo test --workspace` and clippy, for Linux and Windows. Verify: all pass.
