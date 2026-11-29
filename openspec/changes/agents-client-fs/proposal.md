# Proposal

**Depends on:** `agents-client-terminals` (the first client capability the terminal server offers an agent beside logins and session options), implemented and archived.
**Next:** nothing depends on it.

**Status: proposal stage.** This change has no design, specs or tasks yet. It is taken further only if a real agent turns out to need the client's file methods, or ACP v2 settles what replaces them.

## Why

ACP v1 has a client offer `fs.readTextFile` and `fs.writeTextFile`, so an agent can read and write files through the client (`fs/read_text_file`, `fs/write_text_file`). In ACP's model this exposes the editor's view of a file, unsaved buffers included, and lets the editor track the agent's edits. Brindle has no buffers. The terminal server answers both methods `-32601`, since it offers neither, and the agents we captured read and write files themselves. `agents-client-terminals` decided to leave `fs` out (design decision 7). This change records that question so it is answered on evidence rather than forgotten.

## What Changes

Nothing yet. If it goes ahead:
- The terminal server might offer `fs` and read and write files on the agent's host as the agent's user, as it runs commands.
- Brindle might show what an agent wrote through the client, for example as a diff in the tool row, or track the files an agent touched.

Open questions, to answer before a design:
1. **Need:** whether any agent behaves better, or only works, when the client offers `fs`. Some adapters fall back to their own file tools when it isn't offered.
2. **Worth:** with no buffers, a client read is the file on disk, which the agent can read itself. Whether anything is gained beyond tracking.
3. **Sandbox:** like `terminal/*`, a client write bypasses any sandbox the agent applies to its own writes. Whether that needs its own profile key, beside `terminals`.
4. **ACP v2:** v2 drops the `fs` methods. Whether this is worth building for v1 alone (`agents-acp-v2`).

## What the full changes already say

- `agents-sessions`: the core answers `fs/*` `-32601`, since it offers neither capability.
- `agents-client-terminals`: decision 7 leaves `fs` out, and decision 3 sets out where the agent's terminal commands run and that they bypass the agent's sandbox, which a client write would share.
- `agents-acp-v2`: ACP v2's client capabilities.

## Capabilities

### New Capabilities
- None expected.

### Modified Capabilities
- `agent-sessions` (added by `agents-sessions`): the file methods, if offered.
- `profiles`: perhaps a key to turn them off.

## Impact

- `remote-agent/src/acp/`: the methods' decoding and answers in the v1 dialect, and the reducer's handling.
- `remote-agent/src/server/core/`: the file IO, off the event loop.
