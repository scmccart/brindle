# Tasks

Before starting:
- `agents-remote-home-paths` is archived in the base (PR #330, stacked on): a directory is kept as picked or typed, `~` is for showing and comparing, and a listed conversation continues in the full directory its listing agent used.
- Never run `cargo fmt`.

## 1. Pure code

- [x] 1.1 Add `ListStart` and `list_start` (`src/workspace/launch.rs`, decision 1) over the existing `asks`. Verify with a table unit test over `AskCwd` × `cwd` set or not, giving the same answer as a new tab (`zone_start`) for each.
- [x] 1.2 Give `open_plan` the listed directory, the host's home and path style (`src/agent/conversations.rs`, decision 5). Verify with unit tests: a stopped zone in the same directory gives `Here`, in another `Ask`, a choosing zone likewise, a conversation already open `Show` in either, and a zone written with `~` against the listed directory in full (and the other way round) on a host that says its home gives `Here`.
- [x] 1.3 Rename `agent_continue`'s label and add `PaletteFacts.agent_continue` to `palette_lists` (`src/actions.rs`, decision 6). Verify by updating the tests that name "Continue This Conversation", and with one that the command is listed only with the fact true.

## 2. Shell

- [x] 2.1 Let `NewAgent::Choosing` say that its directory was chosen, as `ChoosingDir` (`src/zone_view/starts.rs`), and set `cwd_required` on the request (`Agent::spawn_choosing`, `AgentSpawnRequest::choosing_in`; decision 4). Verify with unit tests in `src/server/agent.rs`: a choosing request with a chosen directory carries it as written and requires it, still choosing, and one without is unchanged.
- [x] 2.2 Set `PaletteFacts.agent_continue` from the active zone's offer in `src/workspace.rs` (`Agent::offer`). Verify with a window test: absent while the fake agent runs, there once it exits.
- [x] 2.3 On `Offer::None`, send `NoOffer::text` to the notice line (`Agent::continue_conversation`). Verify with window tests: `agent_continue` in a running zone and in one that can't continue each show their reason and make no call.

## 3. Palettes

- [x] 3.1 Split `open_conversations` into the decision and `list_conversations(profile, host, dir, from, …)` with no change in behaviour. Verify that the existing conversations window tests pass unchanged (those whose profile asks, now answering the question, as `launch_profile` does with the home row).
- [x] 3.2 Add `DirThen::List { from }` and open the directory palette (the existing `Palette`) for a profile that asks, including after the profile question (decision 2). Verify with `Workspace` window tests: the question opens and no agent starts; a choice lists that directory, as written on a remote; the home row lists home; escape starts nothing and restores focus; `ask_cwd = false` and a `cwd` skip it; a zone's Agent Conversations… never asks.
- [x] 3.3 Record the directory as recent only when a conversation opens, as written (decision 3). Verify with a window test: closing the list leaves the recents as they were, opening from it adds the directory.
- [x] 3.4 Show a refused lister's reason in the conversations palette. Verify with a window test on the fake agents: a start refused for a missing directory names it and the host, with no rows.
- [x] 3.5 Verify with a window test that a conversation of another directory, chosen from a stopped zone, asks where to open and leaves that zone alone; and with one on a remote that a directory chosen as `~/src/web` continues the conversation in the lister's full directory, and that a stopped zone started in `~/src/web` takes a conversation listed for `/home/u/src/web` in place.

## 4. Docs and checks

- [x] 4.1 Replace the command's old name in `README.md`, `docs/code-map.md`, and `docs/manual-checks/README.md`, and describe the directory question in the README's conversations section.
- [x] 4.2 Run `cargo test --workspace`, clippy as CI does, and the existing e2e cases that continue conversations; a case that runs Continue Agent Conversation… sets `ask_cwd = false` unless the question is its subject. No new e2e case.
- [ ] 4.3 Manual, by the user: with the daily `Claude` profile, run Continue Agent Conversation…, choose another project, and open one of its conversations.

## 5. Review fixes

- [x] 5.1 Compare a zone's `~` by where its agent really runs (`ZoneFacts.real`, `Agent::own_dir`) in both `lister_plan` and `open_plan` through one `zone_is_in`, falling back to the host's home only while that is unknown (decision 5). Verify with unit tests, the review's probe among them, which failed before.
- [x] 5.2 Give `Agent::spawn_choosing` and `spawn_in` forms that take the `Connect` and read the request they build. Verify with a test that fails when the chosen directory's requirement is dropped.
- [x] 5.3 Close the chooser a palette leaves when a choosing zone chooses for itself; record a chosen directory only once the conversation is placed; give the directory question of a list the conversations command's key; match `then` once in `directory_confirmed`; fix the README and a comment's words and one test's layout.
