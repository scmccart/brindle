# Proposal

**Depends on:** nothing.
**Next:** `agents-small-thumbnails`, which reads less for a thumbnail and uses this change's reads.

## Why

Everything between Brindle and a remote goes over one connection: terminals, agents, and files. Nothing limits how much of a file is on its way, so a key press waits behind all of it. Measured on 2026-12-24 with today's code, over real `ssh` and a simulated link with a 40 ms round trip (design.md, "Measurements"):

| Link | No transfer | One upload | One download | Three zones reading |
| --- | --- | --- | --- | --- |
| 2 Mbit/s | 0.04 s | **9.3 s** (at most 12.8 s) | 2.1 s (4.3 s) | **10.4 s** (12.6 s) |
| 10 Mbit/s | 0.04 s | **1.9 s** (2.6 s) | 0.45 s (0.9 s) | **2.1 s** (2.6 s) |
| 100 Mbit/s | 0.04 s | 0.20 s (0.3 s) | 0.07 s (0.14 s) | 0.23 s (0.3 s) |

The time is the median from a key press to its echo. So one image sent with a prompt makes typing on that remote unusable on a home uplink, and the user expects image-heavy work.

## What Changes

- **Brindle limits the bytes of files on their way over a remote's connection,** in each direction, to what the link carries in about 40 ms beside its own delay. It measures that from its own pieces, so there is no setting. A prototype gave a median echo of 0.07 to 0.09 s in every case above.
- **The server acknowledges each piece of an upload,** when asked, because that a piece was written says nothing of when it arrives: `ssh` alone takes in 2 MiB.
- **A read can ask for less than 1 MiB,** and several reads can be on their way, so that a download is paced in the same way and uses a fast link better than today.
- **All zones' transfers on a connection share the limit:** the open image first, then downloads, then thumbnails.
- **The progress of an upload shows what the server has,** not what was handed to `ssh`, which is up to about 2.3 MiB ahead.
- **Local agents and terminals are unchanged.**

Out of scope: a second connection for files (design.md, decision 9, says what it would add and cost, and what would justify it), and pacing anything but files, such as the replay of a long conversation.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `remote-connections`: file transfers leave room for typing, use a fast link, share one limit, and what a stop, a stall, and a lost link do.
- `agent-sessions`: the server says how much of an upload has arrived, and a read can say how much it wants.
- `agent-zones`: the progress of a send is what the server has.
- `terminal-server`: the core says whether it takes paced transfers.

## Impact

- **Protocol:** client protocol 4, amended in place since no release has it: `WELCOME.paced`, `AGENT_UPLOAD_BEGIN.acks`, `AGENT_READ_ATTACHMENT.length`, and the message `AGENT_UPLOAD_GOT`. No state file, checkpoint, or config key changes.
- **Brindle:** a new pure `src/server/client/pace.rs` and `reads.rs`, `upload.rs`, `connection.rs`, `session.rs`, and what a zone reads (`src/agent/model/{sent,pictures,attach}.rs`).
- **Helper:** `server/core/{kept,attachments,policy,clients}.rs`.
- **Tests:** a simulated link and clock beside the pure modules, transcripts, real-core tests, and one performance case.
- **Docs:** `docs/code-map.md`, `process R9`'s list, `fcis`'s table of pure modules, `docs/reference/perf.md`.
- **Dependencies:** none.
