# Proposal

**Depends on:** `remotes-pace-transfers`, whose reads and acknowledgements this change uses.
**Next:** nothing depends on it.

## Why

An image that an agent sends shows as a thumbnail of at most 264 px, but Brindle reads the whole image to draw it. On a remote that is slow, and it is done again for a thumbnail that was let go to make room and is scrolled back to. Six photos of 3 MiB take about 16 s to show at 10 Mbit/s, once transfers are paced. Small pictures of them would take about a second, most of it the remote's work of making them.

Measured on six 3,840 by 2,160 px pictures (JPEG, PNG, and WebP): 15 MB as they are, and 218 KB as thumbnails with exactly the pixels that Brindle draws today, a seventieth.

## What Changes

- **A remote's server makes the thumbnail,** when Brindle first asks for it, and sends that. The image itself is read only when the user opens it or shows it in its folder.
- **Thumbnails look the same,** pixel for pixel: the small picture is a PNG, made by the same code that Brindle uses.
- **The server decodes an image in a program of its own** that can open no file, reach no network, and start nothing, since the image's bytes may be meant to harm and the server holds every session.
- **The helper for remotes gets image decoders,** which make it 1.0 MiB larger (11.3 to 12.4 MiB).
- **Local agents are unchanged,** and so are images of at most 64 KiB and remotes whose server can't make small pictures.

Out of scope: a middle size for the image view, images attached to prompts (their row shows no picture), and keeping thumbnails on the user's own disk.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `agent-zones`: a remote's thumbnails travel small, look the same, and fall back to the whole image.
- `agent-sessions`: a client can read a sent image small, images are decoded apart from the server, and making small pictures is bounded.
- `terminal-server`: the core says whether it makes small pictures.

## Impact

- **Crates:** a new shared crate, `brindle-pictures` (depends on `image` alone), with the decoding that is in `src/agent/pictures.rs` today. The helper depends on it on Linux only. `ports R1` and `R3`, the README's dependency rule, and `tests/architecture.rs` change with it. No new crate in `Cargo.lock` from outside.
- **Helper:** a hidden role, `brindle-remote thumbnail`, its shutting-in (`server/picture.rs`, a new seam), a worker in the core, and a small cache.
- **Protocol:** client protocol 4, amended in place since no release has it: `WELCOME.small_pictures`, `AGENT_READ_ATTACHMENT.within`, and `ERROR.picture`. No state file, checkpoint, or config key changes.
- **Brindle:** the thumbnails of the sent-files model, and `reads.rs`.
- **Docs:** `process R8`'s list of workers, `ports`' tables, `docs/code-map.md`.
