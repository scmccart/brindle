# Design

## Context

See proposal.md for why and for the user's five decisions of 2026-12-13, which bind this design. What exists today:

- **The reader beside the agent** (`agents-usage-codex`, `agents-usage-copilot`): `remote-agent/src/agent_files/` (pure, Band 2: `Source { Codex, Copilot }`, `Source::of`, `Source::key`, `Source::home`, Codex's `newest_limits` tail decoder, Copilot's `Scanner`, `Sums` and `Cursor` with `Start` and `Ending`); the reducer's `ask_read` and `files_read` (`acp/reduce/files.rs`: `Output::read: Option<ReadRequest { source, session }>` when the session becomes ready and at each turn's end, `Input::Files` replacing `details.files[source.key()]` whole, bounded by `MAX_FILES_ENTRY`, 4 KiB, checkpointed as `Moment::Read`); the core's workers (`server/core/agent_files.rs`: one read per session in flight and one pending, on `finder`'s places, `READ_TIME` 1 s, `copilot::MAX_READ` 64 MiB in `CHUNK`s of 1 MiB, the cursor memory only, `Outcome` logged per session); the homes resolved at `SPAWN_AGENT` and each restart (`files_homes`, the checkpoint's `files_home` map).
- **The cost** (`agents-session-info`): `usage_update`'s `cost` typed into `SessionDetails.cost` (`acp/reduce/info.rs`, `usage`), shown by `cost_label` and `spend_label` (`src/agent/model/usage.rs`) in the Context card. **The limits:** `claude_limits(&usage)` reads `_meta["_claude/rateLimit"]`, `codex_limits(&files)` reads `files["codex"]["rate_limits"]`, both in `src/agent/model/limits.rs`.
- **The prompt answer** (`acp/v1/decode.rs`, `prompt_result` → `forms::Answered { stop, failure }`): reads `stopReason` and AIR's failure record. It ignores the answer's `usage` and `_meta.quota`.
- **What the captures hold** (`remote-agent/tests/fixtures/acp/`, read at design):
  - Every agent's `session/prompt` answer carries `usage` (`inputTokens`, `outputTokens`, `cachedReadTokens`, `cachedWriteTokens`, `thoughtTokens`, `totalTokens`): Claude (`claude-agent-acp` 0.112–0.117), Codex (`codex-acp` 2.12–2.13), Antigravity (1.5.16–1.5.27) and Copilot (1.0.115–1.0.124).
  - Claude's, Codex's and Antigravity's are the turn's own: they rise and fall between turns (`codex-acp-2.13.0-air-edit-write.log` 95113 then 41046; `claude-agent-acp-0.115.1-air-edit-write.log` 140708 then 94664). Copilot's only grow, turn on turn, and a turn that added nothing repeats the last value (`copilot-1.0.117-usage-cost.log` 16661, 33466, 50415; `copilot-1.0.122-air-compact.log` 34127 twice): a running total. Capture U2 shows it starts again after a `session/load` in a new agent (18139, then 18290).
  - Claude's and Codex's adapters add `_meta.quota.token_count` and `_meta.quota.model_usage`, the turn's tokens per model (Claude's key `cachedWriteTokens`, Codex's `cacheWriteInputTokens`); Claude's lists a background model beside the main one (`claude-agent-acp-0.113.0-usage-cost.log`: `claude-haiku-5-5` 1195 tokens beside `claude-sonnet-5-5`).
  - Claude's `usage_update` `cost` grows within an agent process in 11 of the 12 sessions that send more than one; the twelfth (`claude-agent-acp-0.113.0-option-restore.log`) sends 0.00903 USD, then, after a `session/resume` in a new agent process, 0.00489 USD: the new process's total starts again. ACP's schema calls `cost` the session's cumulative cost.
  - Codex's rollout `token_count.info.total_token_usage` is the conversation's running total and goes on across a `session/resume` in a new process (`rollout/codex-0.172.0-token-count.jsonl`: 14274, 28566, then 42886 after the resume); its `input_tokens` includes `cached_input_tokens` (14269 of which 11008), where codex-acp's ACP `inputTokens` leaves them out (`codex-2.12.1-attach-link-at-home.log`: 3411 + 11008 cached + 7 output = 14426).
  - No agent sends an absolute total for a limit window, only shares (Claude's `utilization`, Codex's `used_percent`) with reset times and statuses.
- **The settings dialog** (`src/settings_dialog.rs`): `enum Section { Profiles, Theme, Fonts, Clipboard }`, a vertical tab list; the sections predate `design R5` (README "Exceptions in force"). **The hosts:** `src/server/hosts.rs`'s `Hosts` global lists each remote endpoint the process has a connection to and each eager one with its `LinkState`; `client::existing(host)` returns a remote connection without connecting; `Connection::find_dirs_within` is the model for a sessionless request gated by a `WELCOME` flag.
- **Numbers claimed by designed, unmerged changes:** client messages 70–77 and core message 48 (`agents-air-session-management`, `agents-air-background-work`, `agents-form-elicitation`), gaps up to G29. This change takes client message 78, core message 49 and gap G30.

## Goals / Non-Goals

**Goals:**
- One ledger per host, owned by that host's core, that never counts a figure twice through restarts, continues, upgrades and re-reads.
- The agent's figures as the authority (decision 5): its totals replace, its per-turn figures add, its per-response records only fill gaps, and its limit figures are kept as sent.
- Small additions to the existing reader and reducer: one new source, one new reducer output, no second read mechanism.

**Non-Goals:**
- Price tables or estimated costs (decision 2).
- Conversations Brindle didn't start (decision 3; `agents-usage-outside-sessions`).
- Reading `~/.claude/stats-cache.json`, `session-store.db`, `state_5.sqlite` or Antigravity's protobuf blobs.
- Notifications on usage, budgets, or alerts.
- Per-project or per-directory totals (the ledger keeps no paths).
- Showing usage in the sessions palette or the zone (the zone keeps showing the agent's own figures).

## Decisions

### 1. Where each part goes

| Part | Kind | Crate and module |
| --- | --- | --- |
| The ledger: its records, the fold of a report into it (`Ledger::apply`), the query for a day range, pruning, the file's encoding and decoding, the ledger's path from the directories it is given | pure | `brindle-remote-agent`, new `src/usage/` (`mod.rs`, `fold.rs`, `file.rs`, `query.rs`) |
| The prompt answer's `usage` and `_meta.quota.model_usage` | pure (ACP v1's forms) | `src/acp/v1/decode.rs` (`prompt_result`), `src/acp/forms.rs` (`Answered.usage`) |
| What the reducer reports to the ledger (`Output::usage`), from prompt answers, `usage_update`'s cost and `_claude/rateLimit`, and reads beside the agent | pure (the reducer) | `src/acp/reduce/usage.rs` (new), `reduce/mod.rs`, `reduce/turn.rs`, `reduce/info.rs`, `reduce/files.rs` |
| The session's run id kept across a core restart, with the agent's name and title and whether the conversation was continued | pure (the checkpoint) | `src/acp/checkpoint/state.rs`: `usage` |
| Claude's source: `Source::Claude`, its home, its transcript's path, its scanner and sums | pure | `src/agent_files/claude.rs` (new), `agent_files/mod.rs` |
| The forward read shared by Copilot and Claude (`Cursor`, `Start`, `Ending`, generic over the scanner) | pure | `src/agent_files/forward.rs` (moved out of `copilot.rs`) |
| The state directory | seam | `server/platform/{unix,windows}/dir.rs`: `state_directory()` |
| Holding the ledger, applying reports with the wall clock's day, saving it, answering `USAGE` | shell | `src/server/core/usage.rs` (new), called from `core/agents.rs` and the client dispatch |
| Saving the file on a worker | shell | `src/server/core/usage.rs`, on `finder`'s places |
| `USAGE`, `USAGE_LEDGER`, `WELCOME`'s `usage` | shared contract | `brindle-remote-protocol`, `src/client.rs` |
| The connection's request | shell | `brindle`, `src/server/client/connection.rs`: `usage_within` |
| The section's model: period, hosts and their answers, grouping, sums, labels | pure | `brindle`, `src/settings_dialog/usage_model.rs` (new) |
| The section's view and its asks | shell | `src/settings_dialog/usage.rs` (new), `src/settings_dialog.rs` (`Section::Usage`) |
| `Table` (G30) | component | `brindle-ui`, `ui/src/components/table.rs` (new) |

`usage` is a new helper module in Band 2 beside `acp` and `agent_files` (`ports R15`): the reducer (`acp`) and the core (`server`) name it, and it names neither, taking the source, the agent's name and the profile as plain values. It joins `HELPER_BANDS` in `tests/architecture.rs`, `ports R15`'s band list, `PURE_MODULES` and `fcis`'s first table, in the same change, as do `agent_files/claude.rs`, `agent_files/forward.rs` and `src/settings_dialog/usage_model.rs`. No new crate dependency (`ports R3`): `serde_json` is on both lists. The settings dialog (Band 3) names `agent::model::limits` (Band 4) and `server` (Band 6), both lower.

Alternatives considered: putting the ledger under `acp/`, which `ports R14` keeps to ACP's forms; putting the fold in `server/core/`, which would put decisions in the shell (`fcis R1`); keeping the ledger in Brindle, which the user ruled out (decision 1).

### 2. Where the ledger lives: a state file per server directory, outside it

The core holds the ledger in memory and persists it to one file, `usage-ledger-<h>.json`, where `<h>` is the FNV-1a hash of the server directory's path (as the Windows pipe names hash it, `remote-protocol/src/server_dir.rs`), so two server directories on one machine (an elevated and an unelevated server on Windows) never share a file. The folder:
- with `BRINDLE_SERVER_DIR` set, the server directory itself, so each test's ledger is its own (`testing R4`); `server/dir.rs`'s `named_by_env()` reads the variable beside the directory's own resolution, and the core passes the answer to `ledger_path` as `explicit`;
- else the state directory from the new seam item `platform::state_directory()`: `$XDG_STATE_HOME/brindle`, else `~/.local/state/brindle` (Unix); `%LOCALAPPDATA%\brindle\state` (Windows). The seam reads the variables (`ports R7`, `fcis R3`); the pure `usage::ledger_path(server_dir, explicit, state_dir) -> Option<PathBuf>` chooses. No folder (no home) is a host with no ledger: `USAGE` is answered with `ERROR` naming why, and the section shows it.

Why not the server directory or the holders, "beside the checkpoint" in decision 1's words: on Linux the server directory is under `$XDG_RUNTIME_DIR` (tmpfs) and the checkpoints are bytes in the holders' memory; both are gone at a reboot, so a 90-day period would end at every reboot. The state file outlives clients, cores, upgrades and reboots. The user confirmed this reading of decision 1 on 2026-12-13.

The holder is untouched (`process R1`): the ledger is the core's interpretation, and a host-wide file isn't a session's state.

The file holds conversation titles, session ids and profile names, so it is saved privately (`platform::store`): the state folder is made 0700 (a private DACL on Windows), and an existing one that another user owns or that group or others can reach is refused, the save failing with `unsaved` saying why; the temporary file is made new (`create_new`, 0600, no link followed) after a stale one is removed, so a link planted at its name is never followed. The server directory, already the core's private folder, isn't checked again.

### 3. The record: rows by UTC day, profile, agent and model (`types R1`, `R3`, `R5`, `R7`)

```rust
pub struct Day(u32);                 // days since 1970-01-01, UTC
pub enum DayKey { Day(Day), Before } // Before: rows merged past the bound (decision 9)
pub struct RowKey { day: DayKey, profile: Option<String>, agent: String, model: Option<String> }
pub struct Figures {
    input: Option<u64>, output: Option<u64>, cache_read: Option<u64>, cache_write: Option<u64>,
    thinking: Option<u64>, requests: Option<u64>, turns: Option<u64>,
    credits_nano: Option<u64>, premium_milli: Option<u64>,
    cost: BTreeMap<Currency, Nano>,  // one amount per currency, never summed across them
}
```

- **Host:** implicit, one ledger per host.
- **Profile:** `SPAWN_AGENT.profile` as the client named it when the conversation started (`None` for a session started without one). Profiles have no stable id, only a name (`src/config.rs`, `Profile::name`), and can be renamed or deleted; the ledger keeps the name it was given, and the section marks a name no current profile has (spec "Usage section keeps a renamed profile's rows"). A later continue under another profile name keeps the conversation's first name, so the conversation stays in one row group.
- **Agent:** `agentInfo.name` from `initialize` (`@agentclientprotocol/claude-agent-acp`, `Copilot`, `Antigravity ACP Server`), with `agentInfo.title` kept beside it for display; an agent that sends no name is `""`, shown as "Unknown agent". It is stable across profile renames.
- **Model:** what the figure names (Claude's and Codex's `model_usage`, Copilot's record's `model`), else the session's current `model` option value (the option whose category is `model`), else `None` ("Unknown model").
- **Day:** the UTC day of the wall clock when the core applies the report (`Day::of(epoch_seconds)`, pure; the shell reads `SystemTime`, `fcis R2`). The server knows no client time zone; the client chooses the window in UTC days (decision 10). A turn that ends after UTC midnight is counted on the new day.
- **Units:** costs as whole nano-units (`Nano`, from the reported decimal, rounded half up, at the boundary); Copilot's `cost` (premium requests, `agents-usage-copilot` P1) as thousandths (`premium_milli`); AI credits in Copilot's own nano-AIU. Each crossing is one named conversion with its test (`types R5`).
- **Text:** each text the ledger keeps (a profile, an agent's name or title, a model, a session id) is cut at a character to `MAX_TEXT`, 256 bytes, its control characters replaced, so a reply's rows stay bounded and print.
- **Absent is not zero** (`types R7`): a figure no agent reported for a row is `None` and shows as "—"; a reported 0 is 0.

Ruled out by the types: a cost without its currency; a sum across currencies; a figure that is both missing and zero; a row with no agent.

### 4. A conversation, its runs, and what each figure is (decision 5)

The ledger keys a conversation by `(agent, ACP session id)`, whichever server session, agent process or client ran it (decision 1). Each agent process that runs it is a **run**, named by a `RunId(u64)` the core takes from the ledger's own counter at `SPAWN_AGENT`, at each `AGENT_RESTART` and when a clear starts a new agent, kept on the `AgentSession` and in the checkpoint's base (the `usage` object's `run`), so a core restart keeps the run. The shell sets it at each start of an agent process, so a restart the reducer asks for (a clear's, a login's) gets one too. Minting a run starts no save: the counter is saved with the first report that changes the ledger, and a run no saved report names may be minted again after a crash without harm (an adopted session's run is noted, moving the counter past it).

Each figure the reducer reports has one of four kinds, a closed enum:

```rust
pub enum Kind {
    RunTotal(RunId),     // a running total for this agent process
    ConversationTotal,   // a running total for the whole conversation
    Turn,                // this turn's own figure
    Records,             // the sum of the agent's own per-response records, whole file
}
```

| Figure | Agent | Kind | Evidence |
| --- | --- | --- | --- |
| `usage_update.cost` | any | `RunTotal` | ACP calls it cumulative; Claude's starts again in a new process (option-restore fixture). Capture U3 confirms it on 0.117.1: 0.2337 then 0.4553 within a process, 0.0101 after a resume and after a load, and no `usage_update` replayed by a load. |
| prompt answer `usage` (and `model_usage`) | Claude, Codex, Antigravity, any other | `Turn` | ACP's meaning; the fixtures rise and fall between turns |
| prompt answer `usage` | Copilot | `RunTotal` | it only grows within a process, and starts again after a `session/load` in a new one (capture U2) |
| rollout `total_token_usage` | Codex | `ConversationTotal` | goes on across a resume (rollout fixture) |
| `events.jsonl` usage records: credits, premium requests, request count, tokens | Copilot | `Records` | `agents-usage-copilot`'s sums |
| transcript responses: request count, tokens by model | Claude | `Records` | decision 7 |
| turns | any | `Turn` | Brindle's count of prompt answers |

Which kind a figure has is decided per agent in one pure function (`usage::kind_of(source, figure)`), with ACP's meaning for every agent not named: a new agent counts correctly if it follows ACP, and an agent that doesn't is named there with its capture. `source` is the agent's `agent_files::Source` (none for an agent whose files aren't read), and the answer is the kind without its run (`Meaning`); the run appears only in `Kind::RunTotal(RunId)`, and a running total with no run known (a session adopted from a state written before the ledger) isn't counted, since it can't be told from another process's.

### 5. How a report joins the count: the owner of each figure (decision 5, b and d)

Per conversation and per figure (each token kind, requests, turns, credits, premium requests, and cost per currency), the ledger keeps an **owner**, the kind that counts for it, ranked `Total` (`RunTotal` or `ConversationTotal`) above `Turn` above `Records`, and for each figure the values last taken and the contributions it made to rows (day, model, amount; at most 64, the two oldest merged past that into the older's row, the newer's amount moved there, so every contribution names the row that holds it). `Ledger::apply(report, day)` is pure:

- **A lower kind than the owner** changes nothing: per-response records never override a figure the agent reports a turn or total for (spec "Per-response figures fill only what no total covers").
- **A higher kind than the owner** takes the figure over: every contribution the old owner made is taken back from its rows, and the report is applied as below. So Codex's turn figures, counted at the turn's end, give way to the rollout's total read moments later, and nothing is counted twice. Of the two totals, equal in rank, the newer report's kind takes over.
- **The same kind:**
  - `Turn` adds its amount to today's row.
  - `ConversationTotal` and `Records` replace: the change from the value last taken (per conversation) is added to today's row; a fall is taken back from the conversation's newest contributions first, so the conversation's count always equals the agent's latest figure (spec "A total falls").
  - `RunTotal(run)` replaces within its run: the change from the run's last value. A new run starts from nothing, so a new process's cost adds to the earlier processes' (spec "A new agent process").
- **A continue the ledger doesn't know** (the conversation's first report comes from a session that continued it by `session/load` or `session/resume`, so its entry is marked `Adopted`): the first `ConversationTotal` or `Records` value of each figure is taken as already spent, adding nothing, and only later gains count (spec "A continue the ledger doesn't know counts only what is new"). That covers conversations from before the ledger and ones whose entry was retired (decision 9). `RunTotal` and `Turn` figures are the new process's own and count in full. When a takeover comes first (the continue's Codex turns, then its rollout's total), what it took back was this continue's own: it is kept per model (`taken`, saved in the file) and the first total counts it as new.
- **What a report covers** (`Scope`): `Whole`, the conversation's or the run's figure, counted on the report's model's row, for every report but Claude's transcript sums, which are `ThisModel`: each model's sums replace that model's last value alone (decision 7).

Nothing is reconciled silently (decision 5, d): the ledger never adjusts an agent's total to match its own sums, never invents a figure to make two sources agree, and keeps no "difference" figure. Where two figures disagree (Claude's zone shows the current process's cost while the ledger holds every process's, or Copilot's `/usage` covers a conversation across a continue while the ledger counts per run), each place shows its own: the zone the agent's figure as today, the section Brindle's count under that name (decision 13).

Codex's rollout counts input with cached input inside it, the ledger without: `input = input_tokens − cached_input_tokens` (saturating) and `cache_read = cached_input_tokens`, one named conversion (`types R5`), not a correction: the agent's two figures, mapped onto the ledger's fields. Copilot's answers and records count `inputTokens` with the cache read inside it too (their `totalTokens` is input and output alone: `copilot-1.0.125-usage-continue.log` 18119 + 20 = 18139, 1536 of it from the cache), so they take the same conversion; `usage::input_holds_cache` names which figures do, and `usage::token_figures` is the conversion. Thinking is kept as reported (`thoughtTokens`, `reasoningOutputTokens`, `reasoning_output_tokens`) and never added to output, whichever way the agent counts it.

### 6. What the reducer reports (`fcis R1`, `R9`)

`Output` gains `usage: Vec<UsageReport>`, each `{ conversation: ConversationRef { agent, title, session }, profile, origin: Origin { New, Continued }, model: Option<String>, scope: Scope, kind: Kind, figures: Figures }` or a limits report (decision 8). The reducer holds no profile and reads no clock: it reports no profile and a `reported_at` of 0, and the core's shell sets the session's profile and the wall clock's time as it applies each report. The session keeps the agent's `initialize` name and title and the origin (set as each start opens or continues a conversation, a clear's being new) beside the run, all in the checkpoint's `usage` object, so reports after a core restart name the same conversation. The reducer emits:
- at each prompt answer, the answer's `usage` (per model when `_meta.quota.model_usage` lists them, else under the current model option) and one turn, on the main model's row (the listed model with the most tokens, else the option's);
- at each `usage_update` whose typed cost changed, the cost, and Claude's `_claude/rateLimit` when it changed; nothing during a `session/load`'s replay, whose figures are an earlier process's;
- at each `Input::Files` that changed the conversation (`files_read`), the source's figures from the read value, each when it changed: Codex's `total_token_usage` and `rate_limits` (the tail decoder keeps `info.total_token_usage`'s whole-number fields beside `rate_limits`, and the newest `turn_context` line's `payload.model`, capture U4, at most 256 bytes: `files["codex"]` is `{rate_limits?, timestamp?, total_token_usage?, model?}`), Copilot's sums (which gain `tokens` of each kind and the newest record's `model` in `Sums::entry`), Claude's sums (task 3.3).

`acp/v1/decode.rs`'s `prompt_result` reads `usage` and `_meta.quota.model_usage` tolerant per field: a field that isn't a non-negative whole number is absent and counted in the report's `odd`; an answer without them reports only the turn (`railway R5`). ACP v1 alone names these keys (`ports R14`); `agents-acp-v2` maps its own when it lands.

The reducer keeps no running totals: the ledger holds the last values. A core restart re-reads Copilot's and Claude's files from their start (their cursors are memory only) and Codex's tail; each read's totals are equal to what the ledger took, so they add nothing. Prompt answers aren't replayed after an adoption, so a turn is reported once.

### 7. Claude's transcript beside the agent

- **Which agent:** `Source::Claude`, key `claude`, when `agentInfo.name`'s last `/`-separated part is `claude-agent-acp` or `claude-code-acp` (the fixtures' `@agentclientprotocol/claude-agent-acp` and `@zed-industries/claude-code-acp`).
- **Its home:** `claude_home(env, agent_home)`: `CLAUDE_CONFIG_DIR` when set, not empty and absolute, else `.claude` in the agent's home; a relative one reads nothing (as `CODEX_HOME`). It joins `Source::ALL`, so `files_homes` resolves it at spawn and restart and the checkpoint's `files_home` map keeps it under `claude`, with no checkpoint code change.
- **The file:** `<home>/projects/<folder>/<session id>.jsonl`, the id refused unless it is a single file name (as Copilot's, `types R6`). `<folder>` is the conversation's working directory with every character but ASCII letters and digits replaced by `-`, one per UTF-16 unit as Claude Code counts them, so a character beyond the Basic Multilingual Plane is two (`claude_project_folder(cwd)`, pure); when that file isn't there, each folder of `projects/` is looked in for `<session id>.jsonl` within `dirs::DIR_ENTRIES` names and `READ_TIME`. `ReadRequest` gains the conversation's `cwd` for it. Capture U1 (claude-agent-acp 0.117.1, Claude Code 2.1.341) confirmed the folder rule on Windows (the drive's `:`, `\`, spaces, `.` and `_` each become `-`; Linux is untested and follows the same rule), that `CLAUDE_CONFIG_DIR` moves it (`<config>/projects/<folder>/<id>.jsonl`), and that a continue in a new agent appends to the same file.
- **The read:** forward from a cursor, in chunks, within `MAX_READ` and `READ_TIME`, a read stopped short going on at once and stepping nothing: Copilot's mechanism, moved to `agent_files/forward.rs` as `Cursor<S>` over either scanner, with no behaviour change for Copilot.
- **The scanner:** a complete line holding `"requestId"` and `"usage"` is decoded; any other line, and any line past `MAX_LINE` (128 KiB, wider than Copilot's 64 KiB since a response's line carries its content beside its usage: U1's were about 1.5 KiB), is passed over. A record `{type: "assistant", requestId, timestamp, message: {model, usage: {input_tokens, output_tokens, cache_read_input_tokens, cache_creation_input_tokens, cache_creation: {ephemeral_5m_input_tokens, ephemeral_1h_input_tokens}, output_tokens_details: {thinking_tokens}, server_tool_use: {web_search_requests, web_fetch_requests}}}}` (the proposal's survey; U1 confirmed it, `thinking_tokens` present). Claude may write a response's content over several lines carrying the same `requestId` (U1's four requests took one line each, so this stays a guard); the scanner holds the newest request's figures pending and replaces them while the id repeats, committing them when another id comes, and skips an id among the last 256 committed, so a request counts once (spec "A turn ends"); the ids are remembered as hashes, so the memory stays bounded. A field of the wrong type counts the record in `odd`; a record with no model, or a model name past 64 bytes, is summed under `"other"`.
- **What is kept:** `files["claude"] = {"requests": N, "models": {"<model>": {"requests", "input", "output", "cache_read", "cache_write_5m", "cache_write_1h", "thinking", "web_search", "web_fetch"}}, "timestamp": T, "odd": K}`, at most 8 models (the rest summed under `"other"`), each with its own request count so the ledger's per-model reports (`Scope::ThisModel`) carry requests on the model's row, well within `MAX_FILES_ENTRY`; nothing of messages, tool output or paths. The zone shows none of it; the dump's `files=` prints it.
- **For the ledger:** Claude's tokens come from its prompt answers (`Turn`, with `model_usage`), so the transcript fills only requests, and tokens for a conversation whose answers carried none (an older adapter) (decision 5). The ledger's one `cache_write` is the transcript's 5-minute and 1-hour cache writes added, the two kept apart in `files["claude"]`.

### 8. The agents' limits, kept as reported (decision 5, a)

The ledger keeps, per `(profile, agent)`, the last limit value the agent sent and when: Claude's `_meta["_claude/rateLimit"]` from `usage_update`, Codex's `files["codex"]["rate_limits"]`, each the raw JSON (every key, the user's rule for what agents send) at most `MAX_FILES_ENTRY`, with `reported_at` (epoch seconds, from the shell's wall clock). A value past the bound isn't kept, the previous one stays and the report's `odd` counts it. The ledger never computes, scales or corrects a share, a reset, a status or a balance from its own counts, and never shows its counts as a limit. The section parses the value with the zone's own `claude_limits` and `codex_limits` (`src/agent/model/limits.rs`, given the stored map in the shape each reads), so the zone and the section read a report the same way, and shows it with its time; a window whose reset has passed is marked so, as the zone drops it, not recomputed. Codex's credit balance shows when it is a number.

### 9. Bounds, pruning and no silent loss (`railway R5`, `process R9`)

- **Rows:** at most `MAX_ROWS` (20,000). Past it, the rows of days before the last 90 are merged into one `Before` row per profile, agent and model, oldest first, until under the bound: the all-time totals are unchanged and no day of the 7, 30 or 90-day periods is ever merged. If the bound is still passed with only recent rows (more than 20,000 profile-agent-model-days in 90 days), the save goes on over it and the core logs it once; nothing is dropped.
- **Conversations:** an entry (owners, last values, contributions) is needed only while the conversation may report again. Entries idle for 90 days, and past `MAX_CONVERSATIONS` (4,096) the longest idle, are retired: the rows keep their figures, and a later continue of a retired conversation is an `Adopted` one (decision 5), so it is never counted twice.
- **Limits:** at most 256 `(profile, agent)` entries, the oldest report replaced past it.
- **The file:** at most `MAX_LEDGER` (16 MiB) to read; a larger one is unreadable (below).
- **An unreadable file** (not JSON, a format this build doesn't know, past the bound): renamed aside to `usage-ledger-<h>.unread-<epoch>.json`, never overwritten or deleted; a new ledger starts, and each `USAGE_LEDGER` carries `kept_aside` with that name until the core restarts, so the section says it (spec "An unreadable ledger").
- **A save that fails** (disk full, permissions): the ledger stays in memory and is saved again at the next change; each `USAGE_LEDGER` carries `unsaved: "<cause>"` until a save succeeds, and the section shows it on the host (`railway R6`).

### 10. The period: UTC days, chosen by the client

A period of N days is the N UTC days ending on the client's UTC today: `USAGE.since = today − (N − 1)`; all time sends no `since` and includes `Before` rows. The server sums its rows over the range and answers totals per profile, agent and model, so the reply doesn't grow with the days. Per-UTC-day rows keep the ledger small and comparable across hosts in any time zone; a person east or west of UTC sees a day boundary that is not their midnight, said in the section's description ("Days are UTC days"). Hour rows (24 times the size) would let the client follow local midnight; not worth it for 7- to 90-day periods. On the wire `since` stays the day number as a `u32`; the client's model has its own `Day` type and turns it into that number only at the ask.

### 11. The wire: `USAGE` in protocol 4 (`process R4`–`R6`)

- **Client message 78, `USAGE` (client → core):** `{ req, since?: u32 }`. Sessionless, like `FIND_DIRS`; any client of the core may send it.
- **Core message 49, `USAGE_LEDGER` (core → client):** `{ req, rows: [{ profile?, agent, title?, model?, figures }], limits: [{ profile?, agent, source, reported_at, value }], conversations: u32, more?: { rows: u32, figures }, kept_aside?, unsaved? }`. `figures` is the record's fields, each omitted when absent, `cost` an object of currency to nano amount. At most `MAX_USAGE_ROWS` (2,048) rows, sorted by profile, agent and model, within 640 KiB encoded; past either, `more` gives how many rows were left out and their summed figures, so the sum stays whole (the section shows it as a last row, "N more rows", counted in the sum). The limits take at most 256 KiB, newest first, the oldest left out; both budgets are asserted at compile time to fit the 1 MiB frame. `conversations` counts the conversations the ledger follows whose last report is on or after `since` (every one it follows for all time). A limit's `source` is a string (`claude`, `codex`), so a newer source reaches an older client as text. Or `ERROR` when the host has no ledger (no state folder).
- **`WELCOME.usage`:** set only on a connection that negotiated 4, by a core that keeps a ledger; a client sends `USAGE` only to such a core (`DirsError::NotOffered`'s pattern: `UsageError::NotOffered`).
- **Versions meeting:** client protocol 4 is unshipped, so this amends it in place (as `agents-directory-picker` did); the field and messages are new and optional, so encodings without them are byte for byte the same (`process R5`). Brindle and its local core are the same build; a remote core of an older build has no `usage` in its `WELCOME` and the section says it keeps no ledger (spec "An older server").
- **Pinned by:** transcript fixtures for `USAGE` with and without `since`, a `USAGE_LEDGER` with rows, limits, `more`, `kept_aside` and `unsaved`, `WELCOME` with `usage`; their decoders in `fuzz.rs` (`process R6`). Sorted keys in the free-form `cost` and `value` maps.

The ledger file is its own format, `{"format": 1, "next_run": …, "rows": […], "conversations": […], "limits": […]}`: unknown fields are ignored and absent ones default, so a newer build's additions load in an older one (`process R15`); a format number it doesn't know is unreadable (decision 9). Format 1 is unreleased and amended in place until it ships (the user's rule for unshipped formats). It is written whole through a temporary file in the same folder and a rename (`process R15`).

### 12. Through restarts and upgrades (`process R1`–`R3`, `R12`)

- **Core start:** reads the file before serving (bounded by `MAX_LEDGER`), or starts an empty ledger when there is none.
- **Applying and saving:** each report is folded on the core's loop (pure, bounded work), marking the ledger changed; a save is started at most once a second (`SAVE_EVERY`), encoding on the loop and writing on a worker on `finder`'s places (one save at a time, at most `MAX_LEDGER` bytes, under `catch_unwind`), a new kind of worker named in `process R8`'s exception in the same change. A save that finds no place waits, as reads do.
- **Core restart (crash):** the ledger is what the last save held; at most `SAVE_EVERY` of reports are lost on a SIGKILL, said in the spec. The run ids are in the checkpoints and the ledger's per-run last values in the file, so the next cost report of a run adds only its change. File reads start over and add nothing (decision 6).
- **Upgrade:** the core that steps down saves synchronously after checkpointing and before releasing its lock; the new core reads the file. The same save runs on the loop at every exit the core makes (a stop as well as a step-down), after a save still on its worker ends (at most 5 s), and writes only when the file lags the ledger. **Downgrade:** an older build reads a newer format 1 by ignoring unknown fields; a format number it doesn't know is kept aside (decision 9).
- **Brindle crash or client exit:** nothing changes; the ledger is the core's.
- **The holder:** untouched (`process R1`).
- **A fault:** the fold runs in the agent step's `catch_unwind` scope (it is called from the step's output handling); a panic there fails that report only, logged, and the session goes on (`process R3`).

### 13. The client: the Usage section

`src/settings_dialog/usage_model.rs` (pure, `fcis R1`):

```rust
pub enum Period { Days7, Days30, Days90, AllTime }       // since(today: Day) -> Option<Day>
pub enum HostAnswer { Waiting, Answered(UsageLedger), Offline(String), NoLedger, Failed(String) }
pub struct UsageModel { period: Period, asked: u64, hosts: Vec<HostUsage> } // HostUsage { host, name, answer }
```

`UsageModel::rows(profiles: &[String]) -> Vec<UsageRow>` groups per host by profile, agent and model, marks a profile name not among `profiles`, and formats each figure (whole numbers with thousands separators, `cost_label` per currency, `spend_label`'s AI credits, "—" for absent); `sum()` adds the hosts that answered, per field, keeping currencies apart, and says how many of the listed hosts it covers; `limits()` gives each `(host, profile, agent)` report parsed by `claude_limits` or `codex_limits` with its time; `answer(asked, host, result)` ignores an answer for an earlier ask, so leaving the section or changing the period drops late answers (spec "Leave Usage while a host answers").

As built: `limits(now)` takes the time, to mark a window whose reset has passed; a source this build doesn't know is `Unread`, and Codex's credit balance shows only when it is a number. A row without a profile reads "No profile" and is never marked; an agent reads its title, else its name, else "Unknown agent"; a missing model reads "Unknown model"; costs are joined ", ", one per currency. The section shows only the figure columns some row or the sum reports (thirteen don't fit the dialog's width). Times read in UTC ("reported at 13:02 UTC", with the date when not today), as the days do: the crate has no local-time support.

The section is a form with no footer buttons: it applies nothing, Enter does nothing and Escape closes. Its one stop is the period; its dump line is `--- settings section=Usage period=… hosts=[…] rows=[…] sum=[…] covered=N/M …` (`docs/reference/debug-hooks.md`).

The view (`src/settings_dialog/usage.rs`, shell) builds the host list when shown: this machine, then each host in the `Hosts` global with its state. It asks this machine through `client::shared(&Host::Local, …)` (which starts the local core if none runs, as opening a local zone does) and each connected remote through `client::existing(host)` only, never connecting (spec "Usage section names the hosts it couldn't count"); offline and connecting hosts are listed with their state and not asked (a connecting host as offline, "still connecting"; a connected one with no existing connection as offline, "not connected"). Each ask runs `Connection::usage_within(since, USAGE_WAIT)` on the background executor (`process R13`), and the answer is applied to the model on the UI thread. `USAGE_WAIT` is 5 s; a host past it is `Failed("no answer in 5 s")`.

What it shows: the totals labelled "Brindle's count of the conversations it started on each host", and, apart from them, "Reported by the agents" with each profile's last limits and their times (decision 5, c). The zone is unchanged: it keeps showing the agent's own cost, credits and limits.

### 14. Design system

The section composes existing `brindle-ui` components, with one gap: a table for the totals. Composing `Item`s (one per row, the figures in its description) was considered and reads poorly: nine numeric columns across hosts, profiles and models need aligned columns to compare. So the section uses shadcn's Table (G30, approved by the user on 2026-12-13).

| Part | Follows | Difference | Kind |
| --- | --- | --- | --- |
| The "Usage" entry in the section list | Tabs, https://ui.shadcn.com/docs/components/tabs (as the dialog's vertical list today) | none | — |
| The period choice | Select, https://ui.shadcn.com/docs/components/select | none | — |
| A host's block (name, state, "Brindle's count" description) | Card, https://ui.shadcn.com/docs/components/card (CardHeader, CardTitle, CardDescription, CardContent) | none | — |
| The totals per profile, agent and model, and the sum | Table, https://ui.shadcn.com/docs/components/table (Table, TableHeader, TableRow, TableHead, TableBody, TableCell, TableFooter for the sum, TableCaption) | `brindle-ui` has no Table; equal-width columns as Response's tables (gpui 0.3.0 has no table layout, `ui/README.md`) | **gap G30, approved by the user 2026-12-13** |
| A host still answering | Spinner, https://ui.shadcn.com/docs/components/spinner | none | — |
| A host offline, refusing, without a ledger, or with an unsaved or kept-aside ledger | Alert, https://ui.shadcn.com/docs/components/alert, inside the host's Card | none | — |
| "No current profile" on a row | Badge, https://ui.shadcn.com/docs/components/badge (outline) | none | — |
| No usage in the period | Empty, https://ui.shadcn.com/docs/components/empty | none | — |
| Each reported limit window, with its time | Item, https://ui.shadcn.com/docs/components/item, holding Progress, https://ui.shadcn.com/docs/components/progress | none | — |

`src/settings_dialog/usage.rs` sets no styling (`design R5`) and joins the compose-only check in `tests/architecture.rs` (`agent_views_compose_only`'s list, renamed or extended in the same change). `Table` starts `//! Gap: G30` naming this change (`design R6`), and takes `a11y::Semantic` table semantics (`design R9`).

As built: `Table` is `brindle_ui::table::Table` (the module isn't re-exported, since `Response` already names a `Table`), read as roles `Table`, `Row`, `ColumnHeader` and `Cell` with row and column counts and indexes (`a11y::TablePlace`), its caption the table's description. Two reference parts `brindle-ui` lacked came with it: `CardDescription`, set in the header under the title as in shadcn's anatomy (`CardHeader::description`; the header grows from its one compact row to hold it), and `Badge::outline`, Vega's outline badge (`h-5 px-2 py-0.5 rounded-4xl`, the tokens' border and foreground, since a view can't set the colour).

### 15. Tests in the layers `testing` names

- **Unit, `usage/`:** `Day::of` at UTC midnight edges; `kind_of` for each agent and figure; `Ledger::apply` for every rule of decision 5 (a turn adds; a total replaces; a fall takes back newest first; a new run adds; a higher kind takes over and the old contributions go; a lower kind does nothing; an adopted conversation's first total is a baseline; currencies apart; absent stays absent); retirement and the row merge never touching the last 90 days and keeping all-time totals; the query over a range and `more` past `MAX_USAGE_ROWS`; the file's round trip, unknown fields, an unknown format, a file past `MAX_LEDGER`; `ledger_path` for each case; a fuzz test of the file decoder.
- **Unit, ACP v1:** `prompt_result` with each fixture's `usage` and `model_usage` (Claude, Codex, Antigravity, Copilot), missing and odd fields.
- **Unit, reducer:** the reports at a prompt answer (per model, under the option's model, without usage), at a cost change, at each source's read; `Origin` for new, resume, load and clear; `usage_run` through the checkpoint.
- **Unit, `agent_files/claude.rs` and `forward.rs`:** `Source::of`; `claude_home`; `claude_project_folder`; the id guard; the scanner over capture U1's fixture, every two-way split, a request on three lines counted once, a repeated id after others, a cut line, odd types, long lines; a fuzz test; Copilot's existing tests unchanged on the moved cursor.
- **Transcript:** decision 11's fixtures and fuzz decoders.
- **Real-process, `remote-agent/tests/agents.rs`** (fake ACP agent, own state folder through `BRINDLE_SERVER_DIR`): a prompt answer's usage reaching `USAGE_LEDGER`; a cost growing then a new process's cost added; a Copilot-named agent's running-total usage replaced, its records' credits filled; a Codex-named agent's turn figures replaced by a written rollout's total; a Claude-named agent's transcript requests; a continue of an unknown conversation counting only the gain; the core killed after a save and adopted, nothing counted twice; an unreadable ledger kept aside and named in the reply; a `USAGE` with `since`.
- **Unit, client:** `Period::since`, grouping, sums across hosts and currencies, the renamed-profile mark, late answers dropped, `limits()` through the zone's parsers.
- **View, GPUI test window on a real core** (`src/server/client/real_core.rs`'s support): the section lists this machine with the totals of a conversation the fake agent ran; changing the period; leaving and returning.
- **No e2e case:** the section's composed path is a client request and a view, held by the view test on a real core; `agent-first-prompt` (`testing R19`) is unchanged.
- **Manual** (`docs/manual-checks/README.md`): a real Claude, Codex, Copilot and Antigravity conversation each appear with figures matching their own displays (Claude's cost per process, Copilot's `/usage` credits), locally and over SSH; the section read with a pointer and at a large font size.

## Capture requests

All four came in on 2026-12-13 (`scripts/capture-usage-ledger.py`), and their outcomes are folded into decisions 4, 6 and 7: U1 confirmed the transcript's shape and folder rule; U2 and U3 showed Copilot's prompt usage and Claude's cost start again in a new process, so both stay `RunTotal`; U4 gave Codex's model as the `turn_context` line's `payload.model`.

Each needs a real agent. They run on brindle-windows (or A8 by the user), never from a subagent; the brindle-windows session automates them. Results go under `remote-agent/tests/fixtures/agent-files/claude/` (U1) and `remote-agent/tests/fixtures/acp/` (U2, U3), each with a `README.md` line saying how it was made, redacted as `agents-usage-copilot`'s P1.

- **U1, Claude's transcript** (blocks tasks 3.2 and 3.3). Through Brindle, a Claude agent zone: two prompts in a fresh conversation, the second using a tool, then quit, continue the conversation and send one more. Record the adapter and Claude Code versions, the session id, and the conversation's working directory. Copy `~/.claude/projects/<folder>/<id>.jsonl` keeping only lines that hold `"usage"`, every string but `type`, `model`, `requestId` (replaced by `req-1`, `req-2`, … consistently) and `timestamp` redacted. Note: the folder's name against the working directory (Linux and Windows, one path with spaces and a dot); whether `CLAUDE_CONFIG_DIR` moves it; whether the continue appended to the same file or started another under the same or a new id; how many lines each request spans; whether `thinking_tokens` appears.
- **U2, Copilot's prompt usage after a continue** (blocks task 2.2's Copilot row). One prompt, quit, `session/load` in a new agent, one more prompt, under `scripts/acp-log-wrapper.py`: whether the second answer's `usage` starts again or goes on from the first.
- **U3, Claude's cost across a continue** (confirms task 2.2's cost row). On the current adapter, two prompts, quit, continue (resume and, if offered, load), two prompts: the `cost` values in order.
- **U4, Codex's model in the rollout** (task 2.4). From a Codex rollout, the `turn_context` lines' payload keys (names only) and the model value's key.

## Risks / Trade-offs

- **[An agent's figure isn't what its kind says]** (Copilot's usage spans a continue; a future Claude cost doesn't restart) → `kind_of` is one function with a test per agent and the capture that pins it; U2 and U3 settled the two known doubts. A wrong kind over- or under-counts one agent's continues only.
- **[A day boundary that is not local midnight]** → said in the section; the rows are exact per UTC day.
- **[A SIGKILL loses the last second]** → stated in the spec; graceful stops and upgrades save first.
- **[Claude writes a request's lines apart, past the last 256 ids]** → requests from the transcript fill only the request count; U1 shows the pattern.
- **[Two Brindles share a remote host]** → one core, one ledger, both see the same counts.
- **[The state folder is on a network home]** → saves run on a worker, at most once a second, within `MAX_LEDGER`.
- **[A ledger read by a user who expects the agent's numbers]** → the section names whose count it is, and the agents' figures stay where they are shown today.

## Migration Plan

None to run. The first core of this build finds no ledger file and starts one; conversations started before it count only what they gain after a continue (decision 5). Rolling back leaves the file unread; an upgrade back picks it up. Client protocol 4's additions are optional fields and new messages.

## Open Questions

None. Both were answered by the user on 2026-12-13:

1. **The ledger's place:** the durable state folder (decision 2), so the totals survive reboots.
2. **G30, the Table component:** approved. The `Item` fallback is not needed.
