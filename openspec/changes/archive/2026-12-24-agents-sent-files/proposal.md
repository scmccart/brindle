# Proposal

**Depends on:** `agents-mcp-server`, which must land and be archived first: it makes the sent-files entries this change draws, and its live check decides whether they are ever made. It also builds on `agents-prompt-images` (kept files read in pieces), archived.
**Next:** nothing depends on it.

**Status:** from the user's dogfooding feedback of 2026-12-22: "`SendUserFile` images as thumbnails, click to enlarge to the zone, `<` and `>` to move between them; at least links to sent files; compensate for remotes, where files stay on that machine." The user approved the mockup the same day, asking that Escape close the image view. Rewritten that day after the user's decision to have one source of sent files for every agent, Brindle's MCP server, and not to read `SendUserFile`.

## Why

With `agents-mcp-server` an agent can hand the user a file, and the conversation lists it by name. A picture still has to be opened somewhere else to be seen. A remote agent's file is on another machine, where the user can't open it from the window they are working in. And a file that the agent writes again, or deletes, is no longer what was sent.

## What Changes

- **Thumbnails:** a sent image shows as a picture in the conversation, under the caption. Other files stay rows with a name and a size.
- **An image view that fills the zone:** pressing a thumbnail opens the image, with previous and next buttons, the left and right arrow keys, `<` and `>`, and Escape to close. **Show in Folder** does for an image what a press does for another file.
- **Copies on the agent's host:** the terminal server copies each file when it is sent, so a later edit or deletion doesn't change the conversation, and serves the bytes over the connection Brindle already has. It works the same for a local agent and a remote one. The copies go when the session ends.
- **Downloads:** a remote's file, or one that has changed since it was sent, is first downloaded into a folder for its session on the user's own machine, and then shown there. Downloads are kept for the attachments' keep days, 1 GiB at most.
- **Bounds:** 50 MiB a file and 256 MiB a session, the oldest copies going first.
- **The tool's words change with it:** `send_files` now says that images appear as pictures, and its answer says when one doesn't.

## Out of scope

- Any other source of sent files. Every agent has one, Brindle's `send_files`.
- Previewing, opening, or saving elsewhere a file that isn't an image. The user asked for a link to its folder "for now".
- Fetching or drawing Markdown images in agent messages, which stay links.
- Images an agent only reads or writes with its tools.

## Capabilities

### New Capabilities
- None.

### Modified Capabilities
- `agent-sessions`: the copies, their bounds, reading them, and what the tool says of pictures.
- `agent-zones`: thumbnails, the image view, remote files as links, and downloads; which images a zone draws.
- `command-line`: pictures, downloads, and the image view in the dump.

## Impact

- `transcript/`: what a sent file's entry says of its copy, and a pure reader of image dimensions.
- `remote-protocol/`: one additive field on `AGENT_READ_ATTACHMENT` (client protocol 4, amended in place by the user's decision as its only consumer).
- `remote-agent/`: `server/core` (the worker that looks at files copies them too, into a second store) and the tool's texts.
- `src/agent/`: the zone's model, view, and dump; `ui/`: a thumbnail tile and the image view.
- `src/downloads.rs`, a new seam that writes and sweeps downloads. `BRINDLE_SESSIONS_DIR` names another place for them.
- `Cargo.toml`: `image` named directly in the app, at the version gpui already builds.
- Docs: README, `docs/code-map.md`, `docs/architecture/ports-and-adapters.md` (R4's table), `docs/architecture/process-architecture.md` (R8's bounds), `docs/reference/debug-hooks.md`, and `ui/README.md`.
