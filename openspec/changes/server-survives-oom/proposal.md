# Proposal

**Depends on:** nothing.
**Next:** `server-scope-per-session` (a proposal alone), for what this can't do about `systemd-oomd`.

## Why

A machine ran out of memory, and the kernel killed one 12 GB program that an agent had started. That program ran in the holder's systemd scope. The user manager's default is to stop a whole unit when the kernel kills one process in it for want of memory (`DefaultOOMPolicy=stop`), so four seconds later systemd stopped the holder too, and its five sessions were lost.

A holder exists so that sessions outlive what goes wrong around them. One killed program must end alone.

While checking what a user then sees, one more fault came up: a session lost while its client was away (a remote's link was down, say) is reported to the returning client as an ordinary exit, and an exit closes the tab without a word.

## What Changes

- **The scopes of the holder and the core start with `OOMPolicy=continue`,** where systemd takes it (253 and later). Elsewhere they start as today.
- **A session lost with its holder while its client is away is reported lost,** not exited, when the client returns. Its tab stays open and says so, with the line a lost session already has.

What stays as it is:

- A tab or agent zone whose holder is lost while its client is connected already stays and says so, and an agent zone offers to continue the conversation. A new test holds this for tabs in a window.
- The programs' chance of being picked by the kernel (`oom_score_adj`) isn't changed (design.md, decision 3).

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `terminal-server`: an out-of-memory kill ends one program, and a loss is told to a client that was away.

## Impact

- **`brindle-remote-protocol`:** `src/scope.rs`.
- **`brindle-remote-agent`:** a hidden Linux role, `scoped`, `server/platform/unix/daemon.rs`, and the core's `sessions.rs`, `agents.rs`, and `policy.rs`.
- **Brindle:** `src/server/client/unix.rs` asks systemd before it starts the core, so an older helper still works.
- No change to the wire's form (`EXIT` has its `lost`), a checkpoint, or the config.
- **Tests:** `remote-agent/tests/core.rs`, among them the opt-in scopes test, and a window test.
- **Docs:** `README.md`, `docs/code-map.md`, `docs/c4/`.
