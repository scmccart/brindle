# Design: agents-reducer-phase-flags

## Context

See proposal.md for why. The facts below are from `origin/main` at `09a3887` (2026-12-11), before `agents-air-codex` and `agents-usage-codex` land; task 1.1 reads them again after both.

**`chose`.** Written in four places in `remote-agent/src/acp/reduce/lifecycle.rs`: set by `choose_conversation` when a client picks a conversation in `Phase::Choosing`, cleared by `wait_for_choice` and by `continued` once the continue opens. Read in two: `start`'s `Choice::Neither` arm (the agent offers no way to continue: back to choosing, or fail) and `continue_refused` (the agent answered the continue with an error or an unreadable answer). The checkpoint writes it as a top-level `"chose": true`, left out when false (`checkpoint/state.rs`), and reads it with the other flags.

Where a continue is out, its `Start` or phase already travels: `Phase::{Spawning, Initializing, Restarting} { start }`, `Phase::Resuming { greeting, conversation, log }`, `Phase::Loading { greeting, conversation, replay, end }`, and a login's `AfterLogin::Start(start)` inside `Phase::{LoginRequired, LoggingIn}`. `continued`'s `-32000` arm rebuilds a `Start::Continue` from the resuming or loading phase for the login to send again; `chose` stays set across that login today because nothing clears it.

**When `chose` outlives its continue.** After `end` (an exit or a lost holder) the flag stays set. A later `AGENT_RESTART` from `Exited` or `Lost` needs `transcript.conversation()`, which is only set once a conversation opens (`ready`, the session info update, a clear), and a chosen continue that never opened leaves a choosing session's fresh log with none, so that restart is refused `CannotContinue`. The only path from a chosen continue to a later start is the login's: `Resuming` or `Loading` answered `-32000` → `LoginRequired { then: AfterLogin::Start(Start::Continue) }` → `AGENT_RESTART` → `Restarting { start }` → `Spawning` → `Initializing` → `start`, where `chose` is still set, so the restarted agent's refusal returns to choosing. In that path the `Start` itself is carried, so an origin on it carries the same fact.

**`lists` and `methods`.** Set together by `speaking` from each `initialize` answer, beside `prompts`, `directories` and `closes`. Read by `list` (`Phase::Ready` or `Choosing`), by `cleared_into` (`Event::Cleared`'s `listed`, in `Creating`), by `needs_login` (the `AgentState::LoginRequired` row's methods, from `Creating`, `Resuming`, `Loading`, `Choosing` after a list, `LoggingIn` after a failed login, and `Ready` after a prompt's `-32000`) and by `login` (the method chosen in `LoginRequired`). `Phase::Ready { session }` carries no greeting: `greeting_now` rebuilds one from the log's agent state and conversation. Nothing reads either field in `Spawning`, `Initializing`, `Restarting`, `Refused`, `Broken`, `Exited` or `Lost`; after a respawn they hold the previous agent's values until the new `initialize` answer replaces them, and no reader runs in between.

**The checkpoint format.** `checkpoint/format.rs` has `FORMAT = 2`. The only release is `v0.3.0` (2026-11-04; `.release-please-manifest.json` is `0.3.0`, and `CHANGELOG.md` has no later entry), and its tree has no `remote-agent/src/acp/` at all: no agent checkpoint format has shipped. The remediation plan's decision D2 (`docs/architecture/audits/2026-11-26-agents-remediation.md`) and its choice C4 already treat format 2 as unreleased and amended in place, a change that alters what a checkpoint holds refusing the earlier form. The decoder ignores unknown top-level keys.

**Layers.** Every part is pure code in `brindle-remote-agent`: `acp/reduce/` and `acp/checkpoint/` are on `fcis`'s whole-pure-modules list. No shell, seam, crate edge, wire message or UI changes.

## Goals / Non-Goals

**Goals:**
- A continue's origin is part of the continue, so no phase without a continue out can claim one was chosen (`types R1`), and no path has to remember to reset it.
- The same behaviour in every path, a login's restart and a core restart included.
- The checkpoint records the origin where the continue is, in format 2 amended in place.

**Non-Goals:**
- Moving `lists` and `methods` (decision 1).
- Grouping the per-agent capabilities (`lists`, `methods`, `prompts`, `directories`, `closes`) into one value replaced whole by `speaking`. It would be a tidy follow-up in the spirit of `a.md` observation 2, but none of them can disagree with the phase, and it would change five checkpoint keys for no rule. Not proposed.
- Any change to `Log`, `choose`'s table or the notices a continue gives.

## Decisions

### 1. `lists` and `methods` stay on `AgentSession` (open question 1, and half of question 4)

They are what the running agent's `initialize` said, read in `Ready` as much as in the greeting-carrying phases, and replaced by every `initialize` answer. In the phases without a greeting (`Spawning`, `Exited` and the rest) nothing reads them, so "do those phases stop needing them" is already true; but `Ready` needs them and has no greeting.

Alternatives:
- **Into `Greeting`, with `Ready` given a greeting.** `Ready { session, greeting }` would duplicate the name, version and continuation the log already holds (the reason `greeting_now` exists), add a greeting to every ready checkpoint, and fix no state that can disagree with the phase.
- **Into a "last known capabilities" value.** That is the field as it is, renamed. Rejected as no gain; grouping all five capabilities is the non-goal above.

Their doc comments in `reduce/mod.rs` say they belong to the agent process, are replaced by each `initialize` answer and are read in `Ready`, which has no greeting, citing this decision.

### 2. `chose` becomes `Origin` on `Start::Continue`; no behaviour changes (open question 2)

```rust
/// Who asked for a continue: it decides what the agent's refusal of it
/// does (`agents-session-list` decision 11).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// A client chose it in `Phase::Choosing`: a refusal returns there,
    /// with the agent's message.
    Chosen,
    /// The spawn, a restart or a login's restart named it: a refusal
    /// fails the agent.
    Named,
}
```

- `Start::Continue { conversation, log, origin }`.
- `Phase::Resuming { greeting, conversation, log, origin }` and `Phase::Loading { greeting, conversation, replay, end, origin }`, copied from the start by `start`.
- `AfterLogin::Start(Start)` needs nothing new; `continued`'s `-32000` arm copies the phase's origin into the `Start::Continue` it rebuilds.
- Made `Chosen` only by `choose_conversation`; `AgentSession::continuing`, `restart` and `restart_for_login`'s `AfterLogin::Ready` arm make `Named`.
- `start`'s arm becomes `Choice::Neither if origin == Origin::Chosen`, and `continue_refused` takes the origin from `continued` and matches on it (two arms, no `_`). `wait_for_choice` and `continued` lose their resets. `AgentSession::chose` and its initialiser go.

Behaviour is the same in every path. The login path in Context carries the `Start`, so its origin. A chosen continue ended by an exit or a lost holder can't be restarted (no conversation in the log), so the flag's survival there was never observed. That answers question 2: the behaviour the flag gave (a restart for a login keeps the choice, so its refusal returns to choosing) is wanted, since the login interrupted the client's choice and did not replace it, and the type keeps exactly that. No spec changes, so the change sets `skip_specs`.

**What the types rule out:** `chose` set in a phase with no continue out (`Ready`, `Choosing`, `Exited`, …), a reset forgotten on a new path, and a choice that leaks from one continue into the next.

**What they still allow:** `Origin::Chosen` with `Log::Kept` (and so a muted load), which no path makes: a choice is always into the choosing session's fresh log. Folding the origin into the log (`Log::Fresh(Origin)`, `Replay::Shown(Origin)`) would rule it out, but `Log` and `Replay` drive `choose`'s table, the notices and the muted count, and a third meaning on them mixes "what the log holds" with "who asked". Rejected; the one constructor that makes `Chosen` makes `Log::Fresh`, a unit test says so, and the checkpoint reader refuses the combination (decision 3).

Alternatives:
- **`OnRefusal { Choose, Fail }`** names the consequence instead of the cause. Rejected: the review and `agents-session-list` speak of the origin, and a later consumer (a notice wording, a different retry) would want the cause.
- **Keep the flag, documented.** Rejected: unlike `lists` and `methods`, it qualifies the phase, which is `types R1`'s case.

### 3. The checkpoint: format 2 amended in place (open question 3)

No agent checkpoint format has shipped (Context), so `process R5`'s freeze doesn't apply yet and no new format or reader is needed (`process R4`, `R15` meet only shipped versions; remediation D2, C4).

- `with_start` writes `"chosen": true` inside a continue's `start` object when the origin is `Chosen`, and nothing when `Named`. `restore_start` reads it: absent is `Named`, `true` is `Chosen`, anything else `Unreadable::Field { name: "chosen" }`. It is used by the spawning, initializing and restarting phases and by both login phases' `AfterLogin::Start`, so all five get it at once.
- The resuming and loading phase values write and read `"chosen": true` the same way, beside `conversation`.
- A `chosen` that contradicts its log is refused as `Unreadable::Field { name: "chosen" }`: `"chosen": true` with `"log": "kept"`, or on a loading phase with `"replay": "muted"`.
- The top-level `"chose"` key is no longer written. A state that holds it, written by a development build before this change, is refused as `Unreadable::Field { name: "chose" }`: by D2 the earlier form is refused rather than misread, and reading it as `Named` would turn a pending choice's refusal into a failed agent. Only states written while a chosen continue was out carry the key, so only those sessions are adopted as not restored.
- Every other encoding is unchanged byte for byte: `chosen` is left out for every `Named` continue, which is every continue but a choice.

The module's format notes in `checkpoint/mod.rs` (the paragraph naming `lists` and `chose`, and the segment table's "always, whole" row) drop `chose` and name `chosen` on the start and the two phases.

### 4. It is worth it for `chose` only (open question 4)

Decision 1 records that `lists` and `methods` are the honest shape: state of the agent process, independent of the phase. `chose` is not: it qualifies one continue. The change is small (one enum, two phase fields, one checkpoint key moved) and removes the reset each new start path must otherwise know about.

### 5. Order and the changes landing first

`agents-air-codex` and `agents-usage-codex` edit `reduce/{mod,lifecycle,turn}.rs` and land first. This design names functions and variants, not lines; task 1.1 rebases, reads `lifecycle.rs` and the checkpoint's phase code again, and records under "Re-read on main" below any new reader or writer of `chose`, any new `Start::Continue` constructor (each gets `Named` unless it comes from a choice) and any new phase that carries a continue.

### Re-read on main

Read again on `origin/main` at `6c1c6e4e` (2026-12-13), with `agents-air-codex` and `agents-usage-codex` archived (2026-12-11) and `agents-usage-ledger` landed after them.

- **Readers and writers of `chose`**: the same as Context. In `reduce/lifecycle.rs`, `start`'s `Choice::Neither` guard and `continue_refused` read it; `choose_conversation` sets it; `wait_for_choice` and `continued` clear it. In `reduce/mod.rs`, the field and its `false` in `AgentSession::starting`. In `checkpoint/state.rs`, the top-level write in the encoder, the `flag("chose")` read and the record's initialiser. Tests: `list.rs`'s `a_chosen_conversation_continues_by_what_the_agent_offers_into_the_fresh_log` and `state.rs`'s `a_choosing_session_round_trips_without_its_list`. Docs: `checkpoint/mod.rs`'s flags paragraph and its segment table's "always, whole" row.
- **`Start::Continue` constructors** and their origin: `AgentSession::continuing` (`Named`), `restart` (`Named`), `restart_for_login`'s `AfterLogin::Ready` arm (`Named`), `choose_conversation` (`Chosen`), `continued`'s `-32000` arm (the phase's), and the checkpoint's `restore_start` (as recorded). Tests build it in `login.rs` and `state.rs`'s `continuing` helper, and match it in `lifecycle.rs`. None is new.
- **Phases that carry a continue**: none added. `Spawning`, `Initializing` and `Restarting` with a start, `Resuming`, `Loading`, and both login phases' `AfterLogin::Start`, as in Context.
- **One thing new, a name**: `agents-usage-ledger` added `crate::usage::Origin { New, Continued }`, which `start` sets from the `Start` and `checkpoint/state.rs` reads and writes. Two types named `Origin` in `lifecycle.rs` and `state.rs` would read as one, so decision 2's enum is named `ContinueOrigin` (`Chosen`, `Named`); everything else in decision 2 stands as written.

## Rules

- `types R1`: the reason for decision 2; decision 1 records why `lists` and `methods` are not its case.
- `fcis R1`–`R3`: every change is in pure modules; no clock or environment is read.
- `railway R3`: `Origin` is matched in full, no `_` arm; `railway R5`: the checkpoint reader returns `Unreadable` on a bad `chosen`, never panics.
- `process R2`, `R5`, `R6`, `R15`: decision 3; the encodings are pinned by the checkpoint's round-trip and state tests.
- `testing R15`: new tests are named as sentences.

No exception is needed.

## What restarts and upgrades do

- **A core restart** keeps a chosen continue's origin wherever the continue is out (a start, a resuming or loading phase, a login's start), so a refusal after the restart returns to choosing as before.
- **A Brindle crash** touches nothing here: the state is the core's.
- **An upgrade** from a development build whose checkpoint holds the top-level `chose` key adopts that session as not restored, its agent left running (D2). Every other session's checkpoint reads as before.

## Risks / Trade-offs

- [A path added by the changes landing first builds a `Start::Continue` this design doesn't name] → task 1.1 lists the constructors after the rebase; the field is required, so the compiler names each one.
- [`Origin::Chosen` with a kept log stays representable] → one constructor makes `Chosen`, a test pins its log, and the reader refuses the pair (decision 2).
- [A development session mid-choice is not restored after the upgrade] → accepted by D2; it is rare (a choice out at the moment of the reinstall), and the agent is left running.
