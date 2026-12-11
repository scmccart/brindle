# Proposal

**Depends on:** `agents-module-structure` (the reducer split into `acp/reduce/`, with `lifecycle.rs` holding the phase) and `agents-checkpoint-deltas` (the checkpoint's delta shape), both implemented and archived. It applies after `agents-air-codex` and `agents-usage-codex`, which also edit `acp/reduce/{mod,lifecycle,turn}.rs` and land first.
**Next:** nothing depends on it.

It takes up structural debt that the 2026-11-26 agent code review named (`docs/architecture/audits/2026-11-26-agents/a.md`, structural observation 5) and that no remediation change took: `agents-module-structure` decision 19 left it out because it is not a move, and the remediation plan lists it under "Not planned".

## Why

Three fields of the reducer's `AgentSession` sit beside its `Phase`:

- `chose: bool`: whether the continue that is out was chosen while the agent was `Phase::Choosing`. `continue_refused` and `start` read it to decide whether a refused continue returns to choosing, and `wait_for_choice` and `continued` must each remember to reset it.
- `lists: bool`: whether the agent said it can list conversations. It comes from the agent's `initialize` answer.
- `methods: Vec<LoginMethod>`: the login methods the agent offers, from the same answer.

A flag beside the state it qualifies can disagree with it (`types R1`). The review proposed making the type carry the fact: an origin on the continue itself, and the two capabilities in the `Greeting` they arrived with.

Reading the code again answers that proposal in two halves (design decisions 1 and 2):

- `chose` is a fact about one continue. It is only meaningful while that continue is out (`Phase::Spawning`, `Initializing` and `Restarting` with a `Start::Continue`, `Resuming`, `Loading`, and a login's `AfterLogin::Start`), and nothing stops it being true in any other phase. It belongs on the continue.
- `lists` and `methods` are facts about the agent process, like `prompts`, `directories` and `closes` beside them. They are read in `Phase::Ready`, which carries no greeting (`greeting_now` rebuilds one from the log), and every `initialize` answer replaces them. Moving them into the `Greeting` would mean giving `Ready` a greeting too, for no state that can disagree with the phase. They stay where they are.

## What Changes

- `chose` becomes an `Origin` on `Start::Continue` (`Chosen`, made only by a choice in `Phase::Choosing`, or `Named`, made by a spawn, a restart or a login's restart), carried by `Phase::Resuming` and `Phase::Loading`, and through `AfterLogin::Start` as part of its `Start`. The guards in `start` and `continue_refused` match on it, and `wait_for_choice` and `continued` no longer reset anything.
- `AgentSession::chose` is removed. `lists` and `methods` stay, their doc comments saying why they are the agent's and not the phase's.
- The checkpoint's format 2, unreleased, is amended in place: the top-level `chose` key goes, and a continue's start and the resuming and loading phases record `"chosen": true` for a chosen continue, left out otherwise. A state holding the old `chose` key is refused, as the remediation plan's decision D2 says.
- No behaviour changes. A chosen continue's refusal returns to choosing in exactly the cases it does today, including after a restart for a login and after a core restart.

The proposal's four questions are answered in design decisions 1–4.

## What the full changes already say

- `agents-module-structure`, design decision 19: why the move isn't a move, with the two checkpoint differences. It documents the fields' meaning beside them instead.
- `agents-checkpoint-deltas`, design decision 4: `methods` is written to a segment only when it changed, and stays a top-level record field. This change keeps that.
- `agents-session-list` (archived): introduced `chose`, `lists` and `Phase::Choosing`; its decision 11 is the refused choice's return to choosing.
- `agents-login` (archived), decision 8: what a restart for a login resets.

## Capabilities

### New Capabilities
- None.

### Modified Capabilities
- None. No behaviour changes (design decision 2), so the change declares no spec, as `agents-module-structure` does (`skip_specs`).

## Impact

- `remote-agent/src/acp/reduce/lifecycle.rs` (`Start`, `Phase::Resuming`, `Phase::Loading`, the start sequence, `continue_refused`, `wait_for_choice`, `continued`), `mod.rs` (`AgentSession`, `continuing`), `login.rs` and `list.rs` (tests that read `chose`), and the tests that build these phases.
- `remote-agent/src/acp/checkpoint/state.rs` and `mod.rs`: the writer and reader of the start and the two phases, the removed top-level key, the module's format notes, and the round-trip and refusal tests.
- `docs/code-map.md`'s reducer entry, and the remediation plan's "Not planned" entry.
- No client change, no wire change: the transcript events and the client protocol are untouched.
