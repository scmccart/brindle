# Tasks

Before starting:
- Protocol 4 and the agent checkpoint are amended in place, by the user's standing decision as their only consumer (design decision 5).
- Never run `cargo fmt`. Never run a real agent: fixtures and the fake ACP agent only.

## 1. Shared contracts

- [x] 1.1 Add `RemoteControl`, `RemoteLink`, `offers_remote_control`, and `Event::RemoteControl` to `brindle-transcript` (decision 2). Verify with unit tests: each form round-trips, applying the event replaces the state and adds no entry, only an `https` URL of exactly `claude.ai` is a link (a user, a port, a lookalike host, trailing punctuation), and `Debug` shows none.
- [x] 1.2 Add `AGENT_REMOTE` and `WELCOME.remote` to `remote-protocol/src/client.rs`, with the module's docs (decision 5). Verify with transcripts of the message, the welcome with and without `remote`, and the event's forms, and with the decoder fuzz test covering the new message.

## 2. Pure code (`brindle-remote-agent`)

- [x] 2.1 Ask the brindle-windows session for a capture of claude-agent-acp with `session.notices` declared: start-up with Remote Control on, `/remote-control off`, `/remote-control`, a rewind while on, and a command sent during a turn. Add the logs as fixtures with the session ids masked. Verify that the words match decision 3, and update the design first if they don't.
- [x] 2.2 Add `acp/remote_control.rs` with `of_notice`, `of_reply`, and the link's rule (decision 3), and add it to `PURE_MODULES` and `fcis`'s table. Verify with unit tests over the captures' texts, the uncaptured replies from the adapter's source, words that only begin alike, another host's URL, and an `http` URL.
- [x] 2.3 Declare `notices` in `acp/v1/encode.rs`, read `notice` in `acp/v1/decode.rs` into `forms::Update::Notice`, and add its entry in the reducer (decision 1). Verify with unit tests: each severity, an unknown one, no description, over-long text, a missing title, a subagent's, and the updated `initialize` encoding.
- [x] 2.4 Keep the state in the reducer: from the notice, from a typed command's reply, and cleared on an exit, a clear, a rewind, a continue, and a login (decision 3). Verify with a unit test of each, with the notice before and after the answer for a clear, a rewind, and a load, and with the captures replayed.
- [x] 2.5 Add the change as an awaited request that is no turn (decision 4): the refusals, the collected text and its bound, the recognized and unrecognized answers, an error, an exit, a stop, and a prompt waiting behind it. Verify with a unit test of each, and with the captures replayed.
- [x] 2.6 Put the state and the change that is out in the checkpoint (decision 6). Verify with checkpoint tests: a round trip in each state, a restart during a change, one that doesn't add up refused, and an older checkpoint read as unknown.

## 3. The core (shell)

- [x] 3.1 Take `AGENT_REMOTE` from the attached client, answer it, and set `WELCOME.remote`. Verify with real-process tests in `remote-agent/tests/`, the fake agent sending the captures' lines: on, off, refused while working, not offered, refused by policy, and SIGKILL of the core during a change.

## 4. Brindle's client and model

- [x] 4.1 Send `AGENT_REMOTE` through the agent sink, only to a core that says `remote`. Verify with a unit test against an older core's welcome.
- [x] 4.2 Add `src/agent/model/remote.rs` (decision 7) and the dump's `remote=`. Verify with unit tests of every row of the design's table, of a working agent, and that the dump never holds the link.

## 5. The view

- [x] 5.1 Draw the `Remote` button after the options, as the option buttons are (Dropdown Menu, https://ui.shadcn.com/docs/components/dropdown-menu), with the approved dot and the Spinner (https://ui.shadcn.com/docs/components/spinner). Verify with view tests of each state, a narrow zone, and that tab passes over it.
- [x] 5.2 Add the menu's actions and the three palette commands. Verify with view tests: copying the link, turning off, a refusal on the notice line, and the palette in each state and in a terminal zone.
- [x] 5.3 Add the button's states to the component gallery. Verify with the gallery's test.

## 6. Docs and manual checks

- [x] 6.1 Update README (the button and the palette commands), `docs/code-map.md`, and `docs/reference/debug-hooks.md` (`remote=`). Verify by reading them against the code.
- [x] 6.2 Add a manual check to `docs/manual-checks/README.md`: with a real Claude profile, the button shows connected, its link opens the session on a phone, and Turn Off disconnects it.

## 7. Integration

- [x] 7.1 Run `cargo test --workspace` and `cargo clippy --locked --workspace --all-targets -- -D warnings`. Verify both pass.

## Workflow follow-up

- Archive the change in the implementation PR, syncing its deltas.
- Copilot's Remote Control, once a success reply is captured, is a proposal-only follow-up if the user takes question 1's recommendation.
