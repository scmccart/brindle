# Proposal

**Depends on:** nothing unfinished. It builds on `agents-prompt-images` (kept files read in pieces) and `agents-usage-codex` (bounded workers beside an agent), both archived.
**Next:** `agents-mcp-server`, whose `send_files` tool makes the same record.

**Status:** from the user's dogfooding feedback of 2026-12-22: "`SendUserFile` images as thumbnails, click to enlarge to the zone, `<` and `>` to move between them; at least links to sent files; compensate for remotes, where files stay on that machine." The user approved the mockup the same day, asking that Escape close the image view.

## Why

When Claude sends files with its `SendUserFile` tool, an agent zone shows only a tool call line. The pictures reach the user's phone but not the window the user is working in, and with an agent on a remote the paths in that line lead nowhere on the user's own computer.

## What Changes

- **A sent-files entry in the conversation:** files an agent sends to the user show where they were sent, with the caption. Images are thumbnails; other files are links with a name and a size.
- **An image view that fills the zone:** pressing a thumbnail opens the image, with previous and next buttons, the left and right arrow keys, `<` and `>`, and Escape to close.
- **Other files are links:** a press shows the file selected in its folder, in the system's file manager. The image view's **Show in Folder** does the same for an image. Nothing is opened or run.
- **Downloads for remotes:** a file on a remote, or one that has changed since it was sent, is first downloaded into a folder for its session on the user's own machine. Downloads are kept for the attachments' keep days, 1 GiB at most.
- **Copies on the agent's host:** the terminal server copies each file when it is sent, so a later edit or deletion doesn't change the conversation, and serves the bytes over the connection Brindle already has. It works the same for a local agent and a remote one.
- **One record for every source:** `SendUserFile` is the first source. The record names no tool, so `agents-mcp-server` adds a second source without changing what the zone shows.
- **Bounds:** 20 files a send, 50 MiB a file, and 256 MiB a session, the oldest copies going first.

`SendUserFile` itself is untouched: Brindle reads the call the agent reports, and Claude Code's own upload to the phone goes on as before.

## Out of scope

- Showing files when Claude has no `SendUserFile` tool (it needs Remote Control, the desktop app, or a cloud session). That is `agents-mcp-server`.
- Previewing, opening, or saving elsewhere a file that isn't an image. The user asked for a link to its folder "for now".
- Fetching or drawing Markdown images in agent messages, which stay links.
- Saying whether a file reached the phone. Claude Code records an upload id for itself; no capture shows it reaching an ACP client.

## Capabilities

### New Capabilities
- None.

### Modified Capabilities
- `agent-sessions`: the sent-files record, the copies, their bounds, and reading them.
- `agent-zones`: thumbnails, the image view, file links, and downloads; which images a zone draws.

## Impact

- `transcript/`: a new entry kind and a pure reader of image dimensions.
- `remote-protocol/`: one additive field on `AGENT_READ_ATTACHMENT` (client protocol 4, amended in place by the user's decision as its only consumer).
- `remote-agent/`: `acp/v1` (the tool's name and paths), `acp/reduce`, `server/core` (a copy worker and a second store), `server/platform` (path checks).
- `src/agent/`: the zone's model, view, and dump; `ui/`: a thumbnail tile and the image view.
- `src/downloads.rs`, a new seam that writes and sweeps downloads, and `src/links.rs`, which shows a file in its folder. `BRINDLE_FOLDER_OPENER` names a program to use instead of the file manager.
- `Cargo.toml`: `image` named directly in the app, at the version gpui already builds.
- Docs: README, `docs/code-map.md`, `docs/architecture/ports-and-adapters.md` (R4's table), `docs/reference/debug-hooks.md`, and `ui/README.md`.
