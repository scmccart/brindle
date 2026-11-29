# Design

## Context

See proposal.md for why. Facts this design rests on, from main at 3542577f (2026-11-28):

- **Attach File** (`agents-prompt-context`, as built): `agent_attach_file` asks for a path and adds `Draft::link(path)` to the zone's draft, `name` the path's last component, both cleaned; it is sent as `PromptAttachment::Link { path, name }`, and the reducer resolves a relative path against the session's working directory (`acp/reduce/attach.rs`'s `resolve`) and sends a `resource_link` with its `file://` URI. The server never looks at a linked file. A prompt takes at most 8 attachments (`TooMany`, on the notice line).
- **The suggestion list** (`agents-commands`, decisions 6 and 7): `commands::completion(text, cursor, …) -> Option<Completion { stage, query, range, items, highlighted }>`, kept in `ChatModel::completion` with `dismissed`; `completion_key` maps up, down, enter, tab and escape to `CompletionAction`s before the prompt input's own handling; `PromptInput::set_suggestions` draws the rows (no focus, no keyboard stop); a press on a row is `suggestion_pressed(label)`. The dump prints `--- completion[ command="NAME"] query=… highlighted=N` and one row per item.
- **The server** (`agents-sessions` Risks; "The server answers the agent's requests"): an agent can't make the core read files or run commands; it answers `fs/*` with `-32601`. The core is one thread on a readiness loop (`process R8`) whose `Waker` (`server/platform/{unix,windows}/event_loop.rs`) has a `wake()` kept for worker threads and never used yet.
- **An agent session's directory** is absolute on its host: `platform::agent_directory` resolves the spawn's `cwd` with the session's `HOME`, and a continued conversation's `cwd` is the one the agent recorded; both are the session's `meta.cwd`.
- **Client protocol 4** is unreleased: v0.3.0 (2026-11-04) is the last release and shipped protocols 1 to 3 (`git tag`, `CHANGELOG.md`), so 4 is amended in place, as `agents-prompt-context` did. Client message numbers 25 to 31 and 64 are taken or kept (25, 26 and 31 used; 27 to 30 kept for `agents-prompt-images` and `agents-session-info`); the core's are used to 45.
- **A connection's negotiated protocol** is kept per link (`connection.rs`'s `LinkPhase::Up(Negotiated)`), and agent requests go through `Running::agent_request`, whose answer reaches the zone's sink by request id (`Waiting::Agent`).

## Goals / Non-Goals

**Goals:**
- `@` and a few letters list matching files of the session's working directory, on the agent's host, and choosing one attaches exactly what Attach File would.
- A search never stalls the core, never runs for the agent, never leaves the working directory, and is bounded in time, depth, entries and results.
- Nothing is attached without a choice, and an `@` that isn't a mention costs nothing but a search.
- A server that can't search leaves `@` as plain text, silently.
- The list's keys and code are the slash list's.

**Non-Goals:** honouring `.gitignore`, `.ignore` and `.git/info/exclude` (decision 4; a follow-up, `agents-file-mentions-ignore-files`); listing or attaching directories; listing outside the working directory or across a symbolic link; keeping `@path` in the prompt's text; searching file contents; a cache of the tree, on either side; a keyboard stop; a new setting; mentions in `brindle agent -p`'s first prompt; changing Attach File, drops or the attachment bounds.

## Layer map

| Part | Kind | Crate and module |
| --- | --- | --- |
| `AGENT_FIND_FILES`, `AGENT_FILES`, `WELCOME.find_files`, the result bounds | wire | `brindle-remote-protocol`, `remote-protocol/src/client.rs` |
| The search: the query, which entries are listed and descended, the ranking, the bounds, over a directory reader and a clock probe passed in | pure (whole module) | `brindle-remote-agent`, `remote-agent/src/server/core/files.rs` (new) |
| Reading one directory's entries (name, kind, hidden), links not followed | platform seam | `remote-agent/src/server/platform/{unix,windows}/files.rs` (new), neutral `Found` in `platform/mod.rs` |
| The worker threads, the searches in flight, the answers back through the `Waker`; the gate and the session checks | shell (the core's loop and a worker) | `remote-agent/src/server/core/finder.rs` (new), `core/policy.rs`, `core/clients.rs` |
| Whether the link offers searches, `Running::find_files`, routing `AGENT_FILES` | shell (connection threads) | `brindle`, `src/remote/local/connection.rs`, `session.rs`, `src/remote/mod.rs` |
| The mention word in a text, what a choice leaves in it | pure (whole module) | `brindle`, `src/agent/mentions.rs` (new) |
| The searches the zone asks for, the rows, a choice becoming a link draft, the dump | GPUI-free model | `src/agent/model/mention.rs` (new), `commands.rs`, `model/options.rs`, `model/dump.rs` |
| Sending the search, the answer to the model, the rows to the prompt input | shell (entities, the sink) | `src/agent/mod.rs`, `sink.rs`, `view.rs` |

No crate reference and no closed dependency list changes (`ports R1`, `R3`). `brindle-ui` is unchanged: the rows are `PromptInput::set_suggestions`' (`ports R2`). The core names no platform type: the directory read is a `server/platform/` item under one name on both platforms (`ports R5`), and what it gathers is decided in the pure `files.rs` (`ports R7`, `fcis R1`–`R3`). Both new whole pure modules join fcis's table and `PURE_MODULES`.

## Decisions

### 1. One request: matches for a query under the whole tree (open question 1; decided by the implementer, flagged)

`AGENT_FIND_FILES { req, session, query }` asks for the files under the session's working directory whose path matches `query`, answered by `AGENT_FILES { req, session, query, paths, partial? }` or `ERROR`.

- **Matches across the tree, not one directory's entries.** One directory at a time would make the client walk the tree over the link, a round trip per level, and could not rank `@main` to `src/agent/main.rs` from the top. One query, one answer.
- **Ranked on the server** (`files::rank`, pure): the path, lower-cased, with `/` separators, against the query, lower-cased. Class 0: the file's name starts with the query (a query without `/`); class 1: the path contains the query; class 2: the query's characters are in the path in order (a fuzzy match, as `brindle-ui`'s `fuzzy_match` is). No class: not listed. Within a class, shorter paths first (in characters), then by path. An empty query lists every file, so `@` alone shows the shortest paths: the top-level files first.
- **`paths`** are relative to the working directory, joined with `/` on every platform, in rank order, at most `MAX_FOUND` (50). `query` echoes the request's (cleaned) query, so the client knows which text they answer without remembering the request. `partial` (omitted when false) says a bound stopped the walk before it saw the whole tree.
- **Only files** are listed: directories are a non-goal of `agents-prompt-context`, and a link to one is never followed (decision 3).
- *Rejected:* a listing of one directory (above); ranking in Brindle (the server would send every path); the query as a glob (users type a few letters).

### 2. Bounds, and a worker thread off the readiness loop (open question 1; decided by the implementer, flagged)

| Bound | Value |
| --- | --- |
| `MAX_QUERY` | 256 bytes; a longer query is refused |
| `MAX_FOUND` | 50 results |
| `SEARCH_DEPTH` | 16 directory levels below the working directory |
| `SEARCH_ENTRIES` | 50,000 directory entries read |
| `SEARCH_TIME` | 250 ms of walking |
| `MAX_SEARCHES` | 4 searches in flight in the core, past which one is refused (`too many file searches are running`) |
| a path | `brindle-transcript`'s `MAX_PATH` (4 KiB); a longer one is skipped |

- **The walk runs on a worker thread**, one per search, so a large or slow tree (a network mount, a cold cache) never stalls the core's loop and every other session on it. The worker owns nothing of the core: it gets the root, the query and the bounds, runs `files::search` with the platform's directory reader and a clock probe, and sends its `Outcome` on an `mpsc` channel, then calls the loop's `Waker::wake()`. The loop drains the channel each turn (`finder.rs`), and sends `AGENT_FILES` or `ERROR` to the client that asked, if it is still connected; an answer for a client that went is dropped. The worker runs under `catch_unwind`, so a panic answers `ERROR` (`the search failed`) and frees its place (`process R3`).
- **`process R8` gains a stated exception**, written into the rule: the core may run bounded worker threads for work that would block the loop on the file system (a file search), which touch no source, take values in and send one value back through the loop's `Waker`; it ends if the walk ever moves into the loop with non-blocking directory reads. The `Waker`'s `wake()` loses its `dead_code` allowance on both platforms.
- **Why these numbers.** 50 rows is more than a list above the input shows; the time bound keeps an answer under a quarter of a second, and the entry bound keeps a tree of a million files from costing more than one directory pass of a large project; 4 in flight is more than one zone ever sends (decision 7) while bounding threads a client can make the core start (`process R9`). 50 paths of 4 KiB, escaped to twice their bytes, fit one frame (asserted beside the message).
- **The walk is breadth first**, by depth then name, so shallow files are seen before deep ones when a bound cuts it short, which agrees with "shortest first".
- *Rejected:* walking on the loop with a time slice (a 250 ms stall per keystroke for every session); one long-lived worker with a queue (a slow search would hold up the next); a cache of the tree (it goes stale, and costs memory per session).

### 3. What is listed (open question 2; decided by the implementer, flagged)

- **Hidden entries are left out** unless the query starts with `.`: a name starting with `.`, and on Windows also one with the hidden attribute. A hidden directory isn't descended either; with a query that starts with `.`, both are.
- **Some directories are never descended**, whatever the query: `.git`, `.hg`, `.svn`, `.jj`, `node_modules`, `target` and `__pycache__` (`files::SKIPPED`). They are version-control internals and build outputs, the bulk of most trees.
- **A symbolic link is never followed.** A link that leads to a file is listed by its own path, as a file (the agent reads through it on its own host, as it would a path typed into Attach File); a link to a directory, or one that leads nowhere, is left out. On Windows a junction counts as a link. So nothing outside the working directory is ever read, whatever the links in it say.
- **Names that aren't UTF-8, or that hold a control character, are skipped**: they can't be shown or sent as typed.
- **Depth** is `SEARCH_DEPTH` (decision 2). A directory that can't be read is skipped; a working directory that can't be read (removed, no permission) is refused: `ERROR` `can't read the session's directory: …`.

### 4. Ignore files are not honoured (open question 2; decided by the implementer, flagged)

`.gitignore`, `.ignore` and `.git/info/exclude` aren't read. A faithful parser is more than a small one: nested files per directory, negation, anchoring, `**`, directory-only patterns, character classes and their escapes, and the order they override each other in; a partial one would hide files a user meant to mention. The fixed list of decision 3 keeps out the bulk of what they ignore in practice. The parser is recorded as the proposal-only change `agents-file-mentions-ignore-files`, which would add the pure parser beside `files.rs` with no wire change.

### 5. What an agent may learn (open question 3; decided by the implementer, flagged)

- **The request is a client's, never the agent's.** Only the client that has the session attached may send it (`attached_session`), as `AGENT_READ_ATTACHMENT`; the agent's `fs/*` requests are still answered `-32601`. `agents-sessions`' bound holds unchanged: an agent can't make the core read a file or a directory.
- **Only inside the working directory.** The walk starts at the session's `meta.cwd` and descends only through names `read_dir` returned (never `.` or `..`), never through a link. The query is never a path: it is only matched against what the walk found, so no query reaches outside the tree, and no canonicalization is needed for the walk to stay inside it.
- **An agent session only.** A terminal session's `AGENT_FIND_FILES` is refused (`session N is not an agent session`). The session's agent may be in any state, starting, stopped or exited, since the directory is the session's.
- What a client learns is names under a directory its user already chose, on a host whose server runs as that user: nothing it couldn't list in a terminal there.

### 6. A choice becomes a link attachment; `@query` leaves the text (open question 4; decided by the implementer, flagged)

- Choosing a row removes the mention word (`@` and its query) from the prompt's text, with one space next to it when that leaves two together, puts the cursor where the word was, and adds `Draft::link(path)` to the draft: the same draft Attach File makes from the same path, so the agent receives the same `resource_link`. A ninth is refused on the notice line as Attach File's is, and then the text keeps its word.
- *Rejected: keeping `@path` in the text*, as Claude Code does. The text would then say the path twice (in the words and in the link), the agent would see `@` syntax it may read its own way, removing the attachment wouldn't remove the words, and editing the words wouldn't change the link. An item keeps one source of truth, which the attachment row shows and backspace at the start removes.

### 7. When the list shows, and what is asked (open questions 5 and 6; decided by the implementer, flagged)

- **The mention word** (`mentions::word(text, cursor) -> Option<Mention { range, query }>`, pure): the run of characters around the cursor without whitespace, when it starts with `@` at the start of the text or after whitespace, the cursor is after the `@`, and the rest holds only path-like characters: letters and digits (any script), `.`, `_`, `-`, `/`, `\`, `~` and `+`. So `me@example.com`, `@` inside a word, `@{` and a second `@` are no mention. `\` is turned into `/` in what is sent.
- **The slash list comes first**: with a slash command word or an option command's choices under the cursor, that list shows and no mention is looked for.
- **Searching follows the typing.** The model (`model/mention.rs`) keeps `Asking::{ Idle, Waiting { req, query }, Behind { req, query, next } }`: a new mention query is asked at once when nothing is waiting; while one waits, only the latest query typed waits behind it, and is asked when the answer comes (`types R1`: a "next" without a request waiting can't be built). So a zone has at most one search in flight. A query already asked isn't asked again until it changes. The answer is taken only while the zone still shows a mention.
- **The rows** are the latest answer's paths that still match the query typed (`brindle-ui`'s `fuzzy_match`), until the answer for that query replaces them, so the list doesn't blink out between keys and never shows a row the text rules out. With no row, no list shows, as for an unmatched slash word. The list is `Stage::Files`, each row `Pick::File { path }` labelled by its path.
- **Keys** (`commands::completion_key`): up and down move, wrapping; enter and tab take the highlighted file (decision 6); escape dismisses the list until the text stops being that mention word. None sends the prompt, moves focus or stops a turn. A press on a row takes it. The same code as the slash list's: `Completion`, `ChatModel::completion_key` and `suggestion_pressed`, with a third stage.
- **Nothing is attached without a choice:** sending a prompt with `@src/main.rs` typed out sends that text, as typed, with no attachment.

### 8. Older servers, and how a client knows (open question 7; decided by the implementer, flagged)

- **`WELCOME` gains `find_files: bool`**, omitted when false, which a core sets only on a connection that negotiated protocol 4. It is a capability, not a version: protocol 4 is unreleased, and a core from before this change (a development build) would close the connection on an unknown message type, so the client must know before it sends one.
- **The connection keeps it with the link** (`Negotiated { protocol, find_files }`), and `Running::find_files` refuses at once with `NotSent::NotOffered` when the link up, or the last one, doesn't offer it; a request that waits for a link is never carried to the next (`Carry::Never`, as a fetch), since its answer would be stale.
- **The zone does nothing visible**: `NotOffered` returns the model to `Idle` with no rows, and the `@` stays text. Each changed query asks again, which costs nothing and finds a newer core after an upgrade.
- *Rejected:* a new client protocol 5 (a version per feature, for an unreleased protocol); trying and treating the core's error as "not offered" (an old core drops the connection rather than answering).

### 9. Hosts and Windows

The core runs on the agent's host, so local, SSH and container sessions search the same way: through the relay the request is one more client message. On Windows the working directory is a Windows path and the walk reads it with Windows' names; what is sent and shown is relative and uses `/`, which the existing link rules take as they take a typed `src/main.rs` (`resolve`, `uri::file`). Hidden includes the hidden attribute there (decision 3).

### 10. The wire (`process R4`–`R7`)

- **Numbers:** `AGENT_FIND_FILES` is 65, the next of the clients' second block after `AGENT_CHOOSE` (64), leaving 27 to 30 to the changes they are kept for; `AGENT_FILES` is 46, the next of the core's. Flagged: both are amendments of protocol 4.
- **Additive:** `WELCOME.find_files` and `AGENT_FILES.partial` are optional, defaulted and omitted when unset, so every existing fixture is unchanged byte for byte (`process R5`). A client never sends `AGENT_FIND_FILES` without `find_files`, and a core gates it as every agent message (`agent_request_refusal`, below protocol 4).
- **Transcripts:** new `remote-protocol/tests/fixtures/client-agent-find-files.hex` (a welcome offering it, a search answered, an empty answer, a partial one) and `client-agent-find-files-refused.hex` (a long query, a session not attached, a terminal session, too many in flight, an unreadable directory); every existing fixture stays. Both messages join `fuzz.rs`, the documented-field-name, unknown-field, missing-field and wrong-direction tests. The frame bound: `2 * MAX_FOUND * (MAX_PATH + 4) + 1 KiB <= MAX_FRAME_PAYLOAD_SIZE`, asserted.
- **No transcript event and no checkpoint field** is added: a search is a request and its answer, and nothing of it is kept (`agents-checkpoint-deltas` decision 4 and `agents-event-bounds` have nothing to classify), so the client's two-phase absorb (`agents-absorb-cost`) is untouched: the answer is a life event of the sink, one per request the zone sent.

### 11. Failures (`railway R6`, `R8`)

| Failure | Shown |
| --- | --- |
| The server doesn't offer searches | nothing: `@` stays text (decision 8) |
| A refusal (too many in flight, query too long, directory unreadable), or the link went down | nothing in the zone: the list keeps the rows it had while they match, and the next changed query asks again; the refusal is logged at `debug` |
| A ninth attachment chosen | the notice line, as Attach File's; the text keeps its word |
| A file removed between the list and the send | the agent says it can't read it, as for a typed path |

A search that fails says nothing on the zone because nothing the user asked for failed: they typed a word, and a missing list is the honest result. The core logs a worker panic.

### 12. Restarts, crashes and upgrades (`process R1`–`R3`, `R12`)

Nothing of a search is kept. A core restart or upgrade ends the connection, so searches in flight are lost with it; a worker that finishes after its core is gone just ends (its channel is closed). The client's waiting request fails with the link, and the zone asks again on the next key. A Brindle crash leaves a worker running for at most `SEARCH_TIME`, and its answer is dropped with the connection. The holder is untouched.

### 13. The dump (`testing R2`)

`--- completion files query="ma" highlighted=0[ partial]` followed by one row per path, as the slash list's rows print; `partial` when the answer the rows come from said so. `wait_text` holds it, as it holds the slash list's. CLAUDE.md's dump paragraph gains it.

### 14. Tests

- **Unit:** `files::search` over a fake tree (ranking and its order, an empty query, hidden entries with and without a leading `.`, the skipped directories, links to files and to directories, names that aren't text, each bound with `partial`, an unreadable root and subdirectory); `mentions::word` (start, after whitespace, an e-mail address, a second `@`, the cursor before the `@`, `\`) and `mentions::remove`; the model's `Asking` (one in flight, the latest behind it, a query not asked twice, `NotOffered`, a refusal, an answer for an older query, the rows filtered while waiting); `completion_key` for `Stage::Files`; the choice attaching the link and the ninth refused; the connection's `NotOffered` and routing; the sink; the dump line.
- **Protocol:** the two transcripts, fuzzing, the frame bound.
- **Real roles** (`remote-agent/tests/`, the fake ACP agent): a search of a session's directory returns its files ranked and leaves out hidden, skipped and linked-directory entries; a client without the session attached and a terminal session are refused; `WELCOME` offers it on protocol 4 only.
- **E2E:** `agent-file-mention` (typing `@ma` lists the files, a hidden file and `node_modules` are left out, down and enter attach the second as a link and remove the word, the prompt's `resource_link` is the session's file; escape closes the list; `me@main` shows none; `@.hid` lists the hidden file) and `windows-agent-file-mention` (the same case on Windows, with `/` in the rows).
- **Manual:** a pointer press on a row; the list over SSH and in a container with a real agent (only latency differs).

## Risks / Trade-offs

- [Ignore files aren't read, so generated files in other directories show] → the fixed list covers the common bulk; `agents-file-mentions-ignore-files` is the follow-up.
- [A huge tree is searched only in part] → breadth first within 250 ms and 50,000 entries, so the shallow files are always seen; `partial` is in the answer and the dump.
- [A search per key over SSH] → one in flight per zone, the latest behind it, and the stale rows kept while they match, so typing never queues requests.
- [`target` and the other names are skipped even where they hold sources] → such a file can still be attached with Attach File.
- [A worker thread in a one-thread role] → bounded in number, time and work, touching no source, written into `process R8` as its exception.
- [An old development core closes on an unknown type] → the client sends nothing without `WELCOME.find_files`.
- [The row label is the whole path, which may be wide] → the list draws its rows as the slash list does; a path rarely passes a zone's width.

## Migration Plan

Nothing to migrate: no state, no setting, no event. An older Brindle never sends the request, and a newer one never sends it to a core that doesn't offer it.

## The implementer's decisions, flagged

Decisions 1 to 8 answer the proposal's seven questions (the request and its bounds, what is listed, ignore files, what an agent may learn, text or item, when the list shows and its keys, older servers), and decision 10 picks the message numbers. Each is decided by the implementer and flagged for review.
