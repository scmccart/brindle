# Design

## Context

See proposal.md for why. Facts this design rests on, from main at c52104d6 and the captures on `origin/capture/option-defaults` (off 3542577f):

- **The captures** (`<agent>-<version>-continue-options.log`, written by `scripts/capture-continue-options.py` through `scripts/acpclient.py`): each starts a conversation with `session/new`, sets the model and the mode with `session/set_config_option`, sends one prompt, ends the agent, starts it again and continues the conversation.

  | Agent | Set in the first run | The continue's answer | After the answer |
  | --- | --- | --- | --- |
  | claude-agent-acp 0.113.0, `session/resume` | `model` `sonnet` → `default` (Opus; the answer also moves `effort` `default` → `medium` and adds `fast`), `mode` `auto` → `default` | `model` `sonnet`, `effort` `default`, no `fast`, `mode` `default`: the mode kept, the model not | no update |
  | codex-acp 2.12.1, `session/resume` | `model` `gpt-6-luna` → `gpt-5.6-terra`, `mode` `agent` → `read-only` | `model` `gpt-6-luna`, `mode` `agent`: neither kept | no option update; a message saying the session was recorded with `gpt-5.6-terra` |
  | copilot 1.0.117, `session/load` | `mode` agent → plan (URL values), `allow_all` `off` → `auto` | `mode` plan, `allow_all` `auto`: both kept | before the answer, during the replay: a `config_option_update` with `mode` `currentValue` `""`, then one with plan, then a `current_mode_update` plan |

  Copilot also sends the transient `mode` `""` before its `session/new` answer.
- **Where the options live** (`agents-commands`, `agents-option-defaults`): the reducer holds the bounded `SessionOption` list in the transcript and each option's `OptionKey` in `AgentSession::keys`; `clear_lists` empties both when the agent stops (an `Event::Options` with none), so a stopped session holds no options. `AgentSession::modes` keeps each mode option's value as last seen, across a stop, for the `Mode:` notice; it is extended, never replaced, by each list `replace_options` compares modes for (`Compare::Held` or `Kept`), across conversations too, and not by the ones it doesn't (`Compare::None`: a load's replay, updates before a start's answer).
- **The start sequence** (`acp/reduce/lifecycle.rs`): `created` (`session/new`) and `continued` (`session/resume`, `session/load`) both end in `ready(session, greeting, notice, offered, Opened)`, which emits the conversation, offers the answer's options with `Compare::Kept`, adds the start's notice, then for `Opened::New` sets the starting values through `Phase::Applying` (`apply_starting`, `starting.rs`) and for `Opened::Continued` empties them and becomes ready. `Phase::Applying { session, greeting, option, value }` always has one set out (`Purpose::Starting`); its answer is read as a client's set's (`option_set`), then the next value is tried; `OutputLost` while applying adds the "answer was lost" notice and goes on.
- **Which continues keep their log:** `AGENT_RESTART` (Continue conversation on a stopped zone, and a login's restart that takes up the same ACP session) continues with `Log::Kept`, the session's own transcript; `SPAWN_AGENT` naming a conversation (`-c`, `-r`, a conversation chosen in the palette, a continue in a new session after the server lost the session) and `AGENT_CHOOSE` continue with `Log::Fresh`, a new session's empty transcript.
- **The checkpoint** (`acp/checkpoint/state.rs`, format 2, unreleased, amended in place): small bounded state fields are written whole in every record and left out when empty (`modes`, `starting`, `option_keys`); the phase is an object (`applying` with `session`, the greeting, `option`, `value`); `Purpose::Starting` is checkpointed as `starting`.

## Goals / Non-Goals

**Goals:** a conversation continued in its own session runs on the option values it had, whatever the agent restores; the server sets back what the agent forgot before the agent is ready, so a held or queued prompt runs with them and no client needs to be attached; what can't be set back is said in the conversation; nothing is set when the agent kept everything.

**Non-Goals:** a continue into a new session (a fresh log, decision 6: the proposal-only change `agents-option-restore-fresh`); remembering values across conversations (`agents-option-memory`); setting back a value the agent changes later in the conversation, on its own; a timeout of the restore. No new client message, wire field, transcript event or dump line.

## Layer map

| Part | Kind | Crate and module |
| --- | --- | --- |
| `KeptValue`, `kept_values` (what is kept), `next_restoring` (the order), `resolve_kept`, `Unkept` and the notices' texts | pure | `brindle-remote-agent`, new `acp/reduce/restore.rs` |
| The restore step (`apply_restoring`, `restored`), `Applied` on `Phase::Applying` | pure | `acp/reduce/{restore, lifecycle, starting}.rs` |
| Keeping the values as the options change; no mode notice while restoring | pure | `acp/reduce/options.rs` |
| `kept`, `restoring` and the applying phase's kind in the checkpoint | pure | `acp/checkpoint/state.rs` |

The ACP version is never named outside `acp/v1/` (`ports R14`): a value is set back through the existing `Request::SetOption` with the held `OptionKey` (`rpc.starting`), and each answer is read through `Dialect::set_option_result`. No crate reference, shell code, client code or closed dependency list changes (`ports R1`, `R3`).

## Decisions

Decisions 1 to 4 were made by the orchestrator, from the captures, and are **flagged** for review. Decisions 5 to 13 are each **decided by the implementer, flagged**.

### 1. A continue sets back the conversation's values (orchestrator, flagged)

- When the agent answers `session/resume` or `session/load` of the session's own conversation, the server compares each kept value (decision 5) with the answer's options, and sets back each that differs, one at a time, before the agent is ready: the same `Phase::Applying` as the starting values, with the model first (decision 7).
- Until the last is answered or skipped, the agent stays `Starting` to clients, and prompts and `AGENT_SET_OPTION` are refused `NotReady`, as while starting values are set (decision 10).
- *Why the server:* the same reasons as `agents-option-defaults` decision 5. A continue with no client attached (a detached restart) gets them, a held prompt that a client sends again after `Ready` runs with them, and a second client never sees a half-restored session as ready.

### 2. The profile's starting values don't apply to a continue (orchestrator, flagged)

As before (`agents-option-defaults` decision 6): a continue's `ready` empties `starting` unapplied. A continued conversation gets the values it had, never the profile's, so a value the user changed in it isn't overwritten by the profile's.

### 3. A kept value the agent no longer offers is a notice (orchestrator, flagged)

- A kept option the agent's answer no longer has: `the conversation's NAME was SHOWN, but the agent no longer offers that option`. A kept choice the option no longer lists: `the conversation's NAME was SHOWN, but the agent no longer offers that choice`. Each is one warning notice; nothing is sent for it, and the next value is tried.
- A set the agent refuses is `option_set`'s existing notice `the agent didn't change NAME to SHOWN: WHY`, and an answer lost with the agent's output the existing `…: its answer was lost while the terminal server restarted`.
- None of them fails the agent or keeps it from becoming ready.

### 4. Copilot's transient empty value triggers nothing (orchestrator, flagged)

Two rules keep it out (decision 5): values the agent reports before its answer to a start or continue are never kept, and a select's current value that is none of its choices never replaces a kept value. So the transient `""` during Copilot's load changes nothing kept, the load's answer (plan) equals the kept plan, and nothing is set or said. An empty value sent while the conversation is open keeps the earlier value too, so a later continue doesn't try to set `""` back and say it can't.

### 5. What a conversation keeps: each option's value as last in effect while it was open (decided by the implementer, flagged)

- **`AgentSession::kept: Vec<KeptValue>`**, each `{ id, name, value: OptionValue, shown }`: the option's id, its name, its current value and that value's name (a select's choice name, else `on`/`off`), in the agent's order.
- It is taken whole from the held options each time they change while the conversation is open: the start's answer (`session/new`, or a continue with nothing kept for it), a set's answer and a value set while starting values are set, and every update while ready. That is, whenever `replace_options` compares modes (`Compare::Held` or `Compare::Kept`), not when it doesn't (`Compare::None`: the load's replay, updates before a start's answer, and a restore under way, decision 9).
- **Only valid values:** a select whose current value is none of its choices keeps the value kept earlier for the same id, if any (decision 4).
- **Kept across a stop:** `clear_lists` empties the options, not `kept`. A new conversation's answer (`Opened::New`) empties it first, so `kept` is always the transcript's conversation's. (No client starts a second conversation in a session today: Brindle's New conversation replaces a stopped zone's session. The emptying keeps the rule true should a later path do so.)
- *Why a new field rather than `modes`:* `modes` keeps mode values only, as strings, extended across conversations for the `Mode:` notice's existing rules (a later conversation's first list compared with the last mode the session had); `kept` needs every option's value with its names, replaced per conversation, with the invalid-value rule. `kept` follows the same rule for when it changes, so the two never disagree about what was in effect. *Why not the transcript:* a stopped session holds no options, and the log keeps only the current list.
- *Bounds:* at most `MAX_OPTIONS` (32), each from a held, bounded option (id and value at most 1 KiB, `MAX_OPTION_ID`; names at most 256 bytes), so it is never larger than the options list it came from, which fits one event (`TEXT_CHUNK`).

### 6. Only a continue of the session's own conversation sets back (decided by the implementer, flagged)

- Values are set back when `ready` is reached by `session/resume` or `session/load` (`Opened::Continued`) and the transcript's conversation, before the answer, is the one continued (same id) with values kept: `AGENT_RESTART`'s continues (Continue conversation, and a login's restart taking up the same ACP session), and a continue made again after a login it demanded.
- A continue into a new session (`Log::Fresh`: `-c`, `-r`, a conversation chosen in the palette or a choosing session, a continue in a new session after the server lost the session) has nothing kept, so nothing is set back and `ready` goes on as today. Brindle's client could carry the zone's last values into such a spawn, or the state file could keep them across a reboot; that is the proposal-only change `agents-option-restore-fresh`.

### 7. Matching and order: by id and exact value, the model first (decided by the implementer, flagged)

- A kept value names its option by id and its value exactly (`resolve_kept`): the same agent continues its own conversation, so no category, name or case matching (`agents-option-defaults` decisions 1 and 2) is needed, and none can pick a different option. A kept toggle matches a toggle, a kept choice a select listing it; anything else is decision 3's notice.
- **The order** (`next_restoring`): the first kept value whose option, as held now, is of category model, since setting the model resets other options (Claude's answer moves `effort`), then the rest in the conversation's order. Each is compared with the options as the previous answer left them, and one already current sends nothing: Claude's `effort`, moved back to `medium` by the model's set, is then current.
- *Alternative:* the whole difference computed once at the answer: a model set that resets an option afterwards would leave it wrong, or a value already restored by the model's answer would be set again.

### 8. Each value set back is an info notice (decided by the implementer, flagged)

- Once a set's answer makes the option's current value the kept one: `the agent didn't keep the conversation's NAME; it was set back to SHOWN` (info). So the user sees why Brindle changed the agent's value, and Codex's own message saying the session was recorded with another model reads as history.
- *Alternative:* no notice, the footer showing the value: the change would be silent, which is what this change fixes for the agent's side.

### 9. Mode notices while restoring (decided by the implementer, flagged)

- While a continue's values are set back, the answer's options and each set's answer change the held options with no mode notice and without touching `kept` (`Compare::None`; `comparing` gives it for `Applied::Restoring`).
- Once the last is done (`restored`), each mode option whose current value differs from its kept one, because it couldn't be set back, adds the `Mode: NAME` notice; then `kept` is taken from the held options (decision 5) and the agent is ready.
- So Codex's forgotten mode, set back, adds no `Mode:` notice, as if the agent had kept it; a mode it refuses still adds one, as a continue in another mode always did. With nothing kept (a fresh log), the answer is offered with `Compare::Kept` as today.

### 10. A change by the user while the restore runs: refused, not ready (decided by the implementer, flagged)

- `AGENT_SET_OPTION` and `AGENT_PROMPT` while `Phase::Applying` are refused `NotReady`, as for starting values; the zone shows the agent starting, so the footer and the prompt input wait as they do while any agent starts, and a `-p` first prompt or a held prompt goes once it is ready (the existing paths).
- *Alternative:* take the user's change and drop the kept value for that option: the user can't see the restored values until it is ready, and the protocol already says "not ready" in exactly this phase.

### 11. `Phase::Applying` says whose values it sets (decided by the implementer, flagged)

```rust
// lifecycle.rs
pub enum Applied { Starting, Restoring }
Phase::Applying { session: String, greeting: Greeting, option: String, value: OptionValue, applied: Applied }
// mod.rs (AgentSession)
pub(super) kept: Vec<KeptValue>,      // decision 5
pub(super) restoring: Vec<KeptValue>, // the kept values not yet set back
```

- The phase still awaits one set (`Purpose::Starting`); `applied` says which list the next value comes from and how its answer is read: a starting value's as before, a kept one's with decision 8's notice, and whether modes are compared (decision 9). Only one list is ever non-empty: `ready` empties `starting` for a continue and `restoring` for a new conversation.
- `restoring` is emptied with the lists when the agent stops (`clear_lists`) and refilled from `kept` at the next continue's answer, so an agent that exits mid-restore is restored again by the next continue; `kept` isn't changed by a restore until it finishes.
- `Purpose::Starting` keeps its name and checkpoint name (`starting`): it is the applying phase's set, whichever values it sets.

### 12. Restarts, crashes and upgrades (decided by the implementer, flagged; `process R2`, `R5`)

- **The checkpoint (format 2, amended):** `kept` and `restoring` are state fields written whole in every record and left out when empty, each an array of `{ "id", "name", "value", "shown" }` (`value` the protocol's `OptionValue` encoding); the phase `applying` adds `"restoring": true` for `Applied::Restoring`, left out for starting values, so a state written by `agents-option-defaults` reads as before. A read refuses more than `MAX_OPTIONS` entries in either.
- **A core restart** while a value is set back adopts the phase, `restoring` and the set out, so the agent's answer is read as if nothing happened; when the holder's tail was cut, `OutputLost` adds the lost answer's notice and the next value is set. A core restart while the agent runs adopts `kept`, so a continue after its later exit sets the values back. (A session whose agent has stopped has no holder, so it lives in the core alone and doesn't outlast a core restart: there is nothing to keep then.)
- **An upgrade** reads format 2: a state from before this change has no `kept`, so its first continue sets nothing back, as before.
- **A Brindle crash or quit** changes nothing: the values are the session's.

### 13. The wire and the client (decided by the implementer, flagged; `process R4`–`R6`)

- No client message, wire field or transcript event: the restore is the server's, and clients see it as the options changing while the agent starts, and as notices. So no transcript fixture is added or changed, and protocol 4 is untouched.
- Brindle's zone needs no change: it shows the server's options in the footer and the agent starting. The dump already shows each option's current value (`--- option`) and the notices (`--- entry N notice`), so no dump line is added and CLAUDE.md's dump docs are unchanged.

## Tests

- **Unit** (`restore.rs`): `kept_values` (each kind, an invalid select keeping the earlier value, a toggle), `resolve_kept` (found, current, option gone, choice gone, kind changed) and `next_restoring` (model first, then order); the reducer: a resume that forgets the model and mode sets both back, model first, before ready, with the notices and no `Mode:` notice; a load that keeps them sends nothing; a gone option and a gone choice are notices; a refusal is a notice and a mode that stays different adds `Mode:`; prompts and sets refused while restoring; values from a load's replay and an invalid value while ready aren't kept; a fresh log sets nothing; starting values don't apply to a continue; output lost while restoring; a stop mid-restore restored again by the next continue. The checkpoint's round trip of `kept`, `restoring` and the phase, and an adoption answered after it.
- **Replays of the captures** (`restore.rs`): each log played through the reducer, the first agent's sets sent as client sets, its exit, `AGENT_RESTART`, the second agent: Claude's resume sets the model back to `default` alone; Codex's sets the model to `gpt-5.6-terra`, then the mode to `read-only`; Copilot's load sets nothing and says nothing, its transient empty mode included. The set-back captures (see Capture requests) are answered as the agent would: each set the core sends gets the capture's exchange for the same set. Claude's resume sets `haiku` back alone; Codex's sets the model, then the mode, both through `session/set_config_option`; Antigravity's sets the model back and its answer brings Plan; Copilot's sets while ready are kept as they take, its pre-answer empty mode never.
- **Real roles** (`remote-agent/tests/agents.rs`, the fake ACP agent): a resume that forgets the model and mode gets both set back before the agent is ready; a load that keeps the mode and forgets the model gets only the model set, its replay's empty mode triggering nothing; a load that keeps both gets no set; the existing resume in another mode now gets its mode set back with no `Mode:` notice.
- **E2E:** `agent-option-set-back` (`tests/e2e/cases/agent_options.rs`): the user sets the model in the options palette and steps the mode, the agent exits, Continue conversation, the continued agent answers with its defaults: the sets reach it model first, the footer's dump lines show Sonnet and Plan, and the notices say both were set back. `agent-option-continue` changes: the continued agent starts in another mode, which is set back, with no `Mode:` notice.

## Risks / Trade-offs

- [An agent that rejects or ignores a set on a resumed session] → its refusal is a notice, and the agent becomes ready with its own value; a mode that stays different still adds `Mode:`.
- [An agent whose model can't be set back because its list changed] → decision 3's notice names the value.
- [The user meant to start the continued conversation on the agent's default model] → they change it once it is ready; the kept value is what they had.
- [A slow agent delays a continue by one round trip per forgotten value] → only values that differ are sent: Claude's continue costs one set, Codex's two, Copilot's none.
- [Codex's message that the model differs stays in the conversation] → decision 8's notice follows the answer and says it was set back.

## Migration Plan

Nothing to migrate: the checkpoint's new fields are optional, and a state without `kept` reads as a session with nothing kept. Rollback is reverting the change; an unreleased format-2 state with the new fields is then unreadable by the older development core, as any unreleased amendment is.

## Capture requests

Asked while this change was built, and answered by `origin/capture/option-restore` (348cb3c, off main 6d418187): `<agent>-<version>-option-restore.log` for claude-agent-acp 0.113.0, codex-acp 2.12.1, antigravity 1.5.17 and copilot 1.0.117, written by `scripts/capture-option-restore.py`, taken into `remote-agent/tests/fixtures/acp/` with a replay test each (`restore.rs`).

1. **Setting back on a resumed session** (decisions 1 and 7). Answered:
   - **Claude:** the resume forgot the model (back to `sonnet`); `session/set_config_option` `model` `haiku` was answered with `haiku`, no update followed, and it took effect: the next turn's `_meta.quota.model_usage[].model` was `claude-haiku-5-5`.
   - **Codex:** the resume forgot both (`gpt-6-luna`, `agent`). The model set back through `session/set_config_option` took effect (`model_usage` names `gpt-5.6-terra`), with a `config_option_update`; the mode set through `session/set_config_option` `mode` `read-only` was answered `read-only`, with an update. `session/set_mode` `read-only`, which the capture also sent, was answered `{}` with no update. The core sends neither twice nor `set_mode` here: Codex offers its mode as a config option of category mode, so the mode option's held key is `OptionKey::Config` (`agents-commands`: an agent's modes add no second mode option when it offers one) and the set goes through `session/set_config_option`, as `agents-option-defaults`' starting values do. Either way the restore goes on from the set's answer, never an update: an `{}` answer to `set_mode` makes the value sent current (`option_set`), so nothing waits on an update that never comes. Whether `read-only` is in force no field reports.
2. **Antigravity's continue** (decision 1). Answered: the resume forgot both (`plan` → `default`, `gemini-3.8-flash` → `gemini-4-hydrogen`); setting each back through `session/set_config_option` was answered with it, with a `current_mode_update` for the mode and a `config_option_update`. Antigravity reports no model per turn, so whether the model took effect is unknown. The restore covers it as any agent: the replay sets the model back first; since the capture set the mode first, its answer to the model's set already holds Plan, and the mode then needs no set.
3. **Copilot's transient value** (decision 4). Answered in part: in this capture the empty `mode` `currentValue` comes only before the `session/new` answer (with `allow_all` `off`); each set while ready was followed by a `current_mode_update` and a `config_option_update` with the new value, never an empty one. Should one come while ready, decision 5 already covers it: a select's value that is none of its choices keeps the earlier kept value, raises no notice, and the zone shows it only until the next update (`values_reported_in_passing_arent_kept`); the replay (`copilots_sets_while_ready_are_kept_as_they_take_and_its_start_empty_mode_isnt`) checks what each exchange leaves kept.
