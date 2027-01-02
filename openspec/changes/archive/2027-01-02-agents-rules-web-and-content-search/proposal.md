# Rules can allow a search of the web and of what files hold

**Depends on:** `agents-permission-rules` and `agents-rules-joined-commands` (both landed).

## Why

Claude asks before each search of the web, and before its `Grep` looks outside the project. No rule can allow either: Brindle doesn't know the two tools, since no capture had them, so a person is asked every time. Both are captured now (claude-agent-acp 0.120.1, 2027-01-02), and the user asked for them on that day.

## What Changes

- **A rule can allow Claude's `WebSearch`.** It is a `fetch` with a `.rawInput.query` and no URL, which is how Claude sends it.
- **A rule can allow Claude's `Grep`.** It is a `search`, as `Glob` is. A rule goes by `.rawInput.path` and `.rawInput.pattern`.
- **Only fields that a capture shows are allowed.** Any other leaves the request to a person, as for every act. `WebFetch`'s `offset` is captured too, and joins its list.
- **A search that would reach Brindle's own files is a person's,** also when it says no path and the session's directory holds them.
- **A rule `.kind == "fetch"` allows more than before:** searches of the web too. No release has rules yet.

## Out of scope

- Suggestions in the editor for a search. It offers none today.
- `inside` for a search. `Glob`'s pattern may name another folder than its path, so the path doesn't bound it.
- Searches of Codex, Copilot, and Antigravity, which no capture shows. The fields are Claude's, and count for any agent that sends the same ones, as a fetch's did before.

## Impact

`brindle-rules` (`request.rs`, `lint.rs`), the server's list of tools (`acp/v1/known.rs`), and the documents. No message, config key, or state file changes.
