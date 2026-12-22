# Tasks

Before starting:
- `agents-remote-home-paths` lands first.
- Never run `cargo fmt`.

## 1. Pure code

- [ ] 1.1 Add `ListStart` and `list_start` (`src/workspace/launch.rs`, decision 1) over the existing `asks`. Verify with a table unit test over `AskCwd` × `cwd` set or not, giving the same answer as a new tab for each.
- [ ] 1.2 Give `open_plan` the listed directory and path style (`src/agent/conversations.rs`, decision 5). Verify with unit tests: a stopped zone in the same directory gives `Here`, in another `Ask`, a choosing zone likewise, and a conversation already open `Show` in either.
- [ ] 1.3 Rename `agent_continue`'s label and add `PaletteFacts.agent_continue` to `palette_lists` (`src/actions.rs`, decision 6). Verify by updating the tests that name "Continue This Conversation", and with one that the command is listed only with the fact true.

## 2. Shell

- [ ] 2.1 Let `NewAgent::Choosing` say that its directory was chosen, setting `cwd_required` on the request (decision 4). Verify with unit tests in `src/server/agent.rs`: a choosing request with a chosen directory carries it, one without is unchanged.
- [ ] 2.2 Set `PaletteFacts.agent_continue` from the active zone's offer in `src/workspace.rs`. Verify with a window test: absent while the fake agent runs, there once it exits.
- [ ] 2.3 On `Offer::None`, send `NoOffer::text` to the notice line. Verify with window tests: `agent_continue` in a running zone and in one that can't continue each show their reason and make no call.

## 3. Palettes

- [ ] 3.1 Split `open_conversations` into the decision and `list_conversations(profile, host, dir, from, …)` with no change in behaviour. Verify that the existing conversations window tests pass unchanged.
- [ ] 3.2 Add `DirThen::List { from }` and open the directory palette (the existing `Palette`) for a profile that asks, including after the profile question (decision 2). Verify with `Workspace` window tests: the question opens and no agent starts; a choice lists that directory; the home row lists home; escape starts nothing and restores focus; `ask_cwd = false` and a `cwd` skip it; a zone's Agent Conversations… never asks.
- [ ] 3.3 Record the directory as recent only when a conversation opens (decision 3). Verify with a window test: closing the list leaves the recents as they were, opening from it adds the directory.
- [ ] 3.4 Show a refused lister's reason in the conversations palette. Verify with a window test on the fake agents: a start refused for a missing directory names it and the host, with no rows.
- [ ] 3.5 Verify with a window test that a conversation of another directory, chosen from a stopped zone, asks where to open and leaves that zone alone.

## 4. Docs and checks

- [ ] 4.1 Replace the command's old name in `README.md`, `docs/code-map.md`, and `docs/manual-checks/README.md`, and describe the directory question in the README's conversations section.
- [ ] 4.2 Run `cargo test --workspace`, clippy as CI does, and the existing e2e cases that continue conversations; a case that runs Continue Agent Conversation… sets `ask_cwd = false` unless the question is its subject. No new e2e case.
- [ ] 4.3 Manual, by the user: with the daily `Claude` profile, run Continue Agent Conversation…, choose another project, and open one of its conversations.
