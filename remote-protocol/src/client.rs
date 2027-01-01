//! The terminal server's client protocol, between a client (Brindle, or the
//! `brindle-remote` management commands) and the core. This is protocols 1
//! to 4.
//!
//! Frames use the crate's header (`type: u8`, `len: u32 BE`). `DATA` is
//! binary: a `u32` BE session id, then the bytes (input from the client,
//! output from the core). Every other message is a JSON object; unknown
//! fields are ignored and missing optional fields take their defaults, so
//! fields can be added within a version. A new message type needs a new
//! version.
//!
//! | type | name            | direction     | payload                                                        |
//! |-----:|-----------------|---------------|----------------------------------------------------------------|
//! |    1 | `DATA`          | both          | session, bytes                                                 |
//! |    2 | `HELLO`         | client → core | `min, max, client_version, client_token, linger_secs?, process_info?` |
//! |    3 | `SPAWN`         | client → core | `req, command, args, cwd, env, cols, rows, cell_w, cell_h, scrollback, policy, profile?, cwd_required?` |
//! |    4 | `RESIZE`        | client → core | `session, cols, rows, cell_w, cell_h`                          |
//! |    5 | `CLOSE`         | client → core | `session`                                                      |
//! |    6 | `ATTACH`        | client → core | `req, session, cols, rows, page?`                              |
//! |    7 | `DETACH`        | client → core | `session, layout?`                                             |
//! |    8 | `LIST`          | client → core | `req`                                                          |
//! |    9 | `KILL`          | client → core | `req, target: {"session": id} \| "all"`                        |
//! |   10 | `STATUS`        | client → core | `req`                                                          |
//! |   11 | `STOP`          | client → core | `req`                                                          |
//! |   12 | `STEP_DOWN`     | client → core | `req`                                                          |
//! |   13 | `REPARENT`      | client → core | `session, hwnd` (reserved; a Linux core refuses it)            |
//! |   14 | `SET_LAYOUT`    | client → core | `session, layout?` (protocol 3 only)                           |
//! |   15 | `SPAWN_AGENT`   | client → core | `req, command, args, cwd, env, policy, profile?, conversation?, start?, attachments_dir?, attachments_keep_days?, suggestions?, alone?, billing?, tools?` (protocol 4) |
//! |   16 | `AGENT_PROMPT`  | client → core | `req, session, text, attachments?` (protocol 4)                |
//! |   17 | `AGENT_CANCEL`  | client → core | `session` (protocol 4)                                         |
//! |   18 | `AGENT_PERMISSION` | client → core | `req, session, entry, option?, thread?` (protocol 4)        |
//! |   19 | `AGENT_UNQUEUE` | client → core | `req, session` (protocol 4)                                    |
//! |   20 | `AGENT_RESEND`  | client → core | `req, session` (protocol 4)                                    |
//! |   21 | `AGENT_RESTART` | client → core | `req, session, command, args, env, suggestions?, alone?, billing?, tools?` (protocol 4) |
//! |   22 | `AGENT_LOGIN`   | client → core | `req, session, method` (protocol 4)                            |
//! |   23 | `AGENT_FETCH`   | client → core | `req, session, before, max_bytes, thread?` (protocol 4)        |
//! |   24 | `AGENT_SET_OPTION` | client → core | `req, session, option, value` (protocol 4)                  |
//! |   25 | (retired)       |               | was `AGENT_ATTACH`, never reused                               |
//! |   26 | `AGENT_READ_ATTACHMENT` | client → core | `req, session, store?, id, offset?, length?, within?` (protocol 4) |
//! |   27 | `AGENT_UPLOAD_BEGIN` | client → core | `req, session, upload, kind, name, bytes, acks?` (protocol 4) |
//! |   28 | `AGENT_UPLOAD_CHUNK` | client → core | session, upload, bytes (binary; protocol 4)               |
//! |   29 | `AGENT_UPLOAD_END` | client → core | `req, session, upload` (protocol 4)                         |
//! |   31 | `AGENT_LIST`    | client → core | `req, session, cursor? (a reply's next), archived?` (protocol 4) |
//! |   64 | `AGENT_CHOOSE`  | client → core | `req, session, conversation?, suggestions?` (protocol 4)       |
//! |   65 | `AGENT_FIND_FILES` | client → core | `req, session, query` (protocol 4)                          |
//! |   66 | `AGENT_DISMISS_PLAN` | client → core | `req, session, plan?` (protocol 4)                        |
//! |   67 | `FIND_DIRS`     | client → core | `req, check?, complete?` (protocol 4)                          |
//! |   68 | `AGENT_RETRY`   | client → core | `req, session, entry` (protocol 4)                             |
//! |   69 | `AGENT_CLEAR`   | client → core | `req, session, command, args, env, terminals?, suggestions?` (protocol 4) |
//! |   70 | `AGENT_REWIND`  | client → core | `req, session, entry` (protocol 4)                             |
//! |   71 | `AGENT_FORK`    | client → core | `req, session, entry?` (protocol 4)                            |
//! |   72 | `AGENT_ARCHIVE` | client → core | `req, session, conversation, archived` (protocol 4)            |
//! |   73 | `AGENT_RENAME`  | client → core | `req, session, conversation, title` (protocol 4)               |
//! |   74 | `AGENT_WATCH`   | client → core | `req, session, thread?` (protocol 4)                           |
//! |   75 | `AGENT_STOP_TASK` | client → core | `req, session, task` (protocol 4)                            |
//! |   76 | `AGENT_GOAL`    | client → core | `req, session, action` (protocol 4)                            |
//! |   77 | `AGENT_REPLY`   | client → core | `req, session, entry, reply` (protocol 4)                      |
//! |   78 | `USAGE`         | client → core | `req, since?, until?, conversations?` (protocol 4)             |
//! |   79 | `GIT_STATUS`    | client → core | `req, dir` (protocol 4)                                        |
//! |   81 | `QUOTA_READ`    | client → core | `req, session?, readers?: [{profile, program, env}]` (protocol 4) |
//! |   82 | `AGENT_SEND_NOW` | client → core | `req, session` (protocol 4)                                  |
//! |   83 | `AGENT_REMOTE`  | client → core | `req, session, on` (protocol 4)                                |
//! |   84 | `AGENT_RULES`   | client → core | `req, session?, profile, rules: {host, lists: [{list, state, rules: [{number, name?, decision, when}], why?}], own?}` (protocol 4) |
//! |   85 | `AGENT_RULES_PAUSE` | client → core | `req, session, paused` (protocol 4)                        |
//! |   86 | `AGENT_RULE_TRY` | client → core | `req, session, entry, thread?, when?` (protocol 4)           |
//! |   32 | `WELCOME`      | core → client | `protocol, core_version, core_build, pid, holder_protocols, find_files?, find_dirs?, clear?, usage?, manage?, background?, quota?, git?, home?, send_now?, paced?, small_pictures?, remote?, rules?` |
//! |   33 | `ERROR`         | core → client | `req?, session?, message, picture?`                            |
//! |   34 | `SPAWNED`       | core → client | `req, session, pid, key?`                                      |
//! |   35 | `EXIT`          | core → client | `session, code?`                                               |
//! |   36 | `REPLAY_START`  | core → client | `req?, session, pid`                                           |
//! |   37 | `REPLAY_END`    | core → client | `session`                                                      |
//! |   38 | `SESSIONS`      | core → client | `req, sessions: [{session, pid, attached, command, cwd, policy, cols, rows, key?, title?, started?, profile?, owned?, detached_secs?, layout?, agent?}]` |
//! |   39 | `SERVER_STATUS` | core → client | `req, core_version, core_build, protocols, holder_protocols, pid, uptime_secs, clients, holders` |
//! |   40 | `OK`            | core → client | `req`                                                          |
//! |   41 | `PROCESS`       | core → client | `session, name?, cwd?` (protocol 2 only)                       |
//! |   42 | `TRANSCRIPT`    | core → client | `session, thread?, events: [object]` (protocol 4)              |
//! |   43 | `AGENT_PAGE`    | core → client | `req, session, thread?, events: [object], last?: {more}` (protocol 4) |
//! |   44 | `ATTACHMENT`    | core → client | session, req, id, offset, total, bytes (binary; protocol 4)    |
//! |   45 | `AGENT_CONVERSATIONS` | core → client | `req, session, conversations: [{id, title?, updated?, archived?, state?, prompted?}], next? (Brindle's cursor), index?` (protocol 4) |
//! |   46 | `AGENT_FILES`   | core → client | `req, session, query, paths, partial?` (protocol 4)            |
//! |   48 | `AGENT_FORKED`  | core → client | `req, session, conversation: {id, cwd}` (protocol 4)           |
//! |   49 | `USAGE_LEDGER`  | core → client | `req, rows, limits, conversations, more?, kept_aside?, unsaved?, listed?, more_conversations?, plans?` (protocol 4) |
//! |   50 | `GIT`           | core → client | `req?, dir, state: {kind, …}` (protocol 4)                     |
//! |   51 | `QUOTA`         | core → client | `req, limits` (protocol 4)                                     |
//! |   52 | `AGENT_UPLOAD_GOT` | core → client | session, upload, got (binary; protocol 4)                   |
//! |   53 | `AGENT_RULE_TRIED` | core → client | `req, session, state, suggestions?: [{allows: {kind, …}, filter}], would_allow?, why?` (protocol 4) |
//!
//! The two directions share one number space: clients' messages are below
//! 32 and from 64, the core's from 32 to 63.
//!
//! Exchanges:
//! - `HELLO` → `WELCOME`, or `ERROR` naming both ranges ([`negotiate`]).
//!   After `WELCOME`, the core replays each session it still holds for the
//!   client's `client_token` (`REPLAY_START` without `req`, `DATA`…,
//!   `REPLAY_END`).
//! - `SPAWN` → `SPAWNED` or `ERROR`; `ATTACH` → `REPLAY_START`, `DATA`…,
//!   `REPLAY_END`, or `ERROR`.
//! - `LIST` → `SESSIONS`; `STATUS` → `SERVER_STATUS`; `KILL`, `STOP` and
//!   `STEP_DOWN` → `OK` or `ERROR`.
//! - `RESIZE`, `CLOSE`, `DETACH`, `REPARENT` and `SET_LAYOUT` have no reply; a refused one
//!   gets an `ERROR` with its `session`.
//!
//! Fields marked `?` were added within protocol 1. They are left out when
//! empty, so messages that don't use them encode exactly as before.
//! - `key` identifies a session across server lifetimes, where its id may
//!   be reused (a new core starts its ids at 1).
//! - `title` is the session's title as its emulator keeps it, `started` its
//!   start time in unix seconds, and `profile` the client's name for what
//!   started it, kept for clients that attach it later.
//! - `linger_secs` (a `HELLO` field, capped by the core) asks the core to keep
//!   the client's `kill` sessions that long after its connection ends, and
//!   `process_info` asks for `PROCESS`.
//! - `owned` (a session has an owner and no client is attached) and
//!   `detached_secs` (seconds since a client was last attached) tell a client
//!   whether a detached session's owner may still come back.
//! - `layout` (on `DETACH`, and in `SESSIONS` while the session stays
//!   detached) is the client's record of where the session sat, which the
//!   core keeps in the session's meta without reading it, up to
//!   [`MAX_LAYOUT`] bytes of JSON, and drops when a client attaches it.
//!
//! Protocol 2 adds `PROCESS`, sent only on connections that negotiated 2 and
//! set `process_info`: the session's foreground program name and working
//! directory when either changed (a field is `null` when unknown). Nothing
//! else differs from protocol 1, so a core that speaks both and a client that
//! speaks only 1 agree on 1.
//!
//! Protocol 3 adds `SET_LAYOUT`, which a client sends only on a connection that
//! negotiated 3: it replaces the layout of a session the client has attached,
//! as `DETACH`'s `layout` does, so a client that ends without detaching still
//! leaves its last one. The core refuses it with an `ERROR` naming the session
//! on a connection below 3, from a client without the session attached, or for
//! a session it doesn't have. Nothing else differs from protocol 2.
//!
//! Protocol 4 adds agent sessions: an ACP agent the core runs on plain pipes
//! and speaks ACP to, whose conversation clients see as transcript events.
//! The new messages are sent only on connections that negotiated 4:
//! - `SPAWN_AGENT` → `SPAWNED` or `ERROR` starts one; `command` is required
//!   to be non-empty (the core refuses an empty one), there is no grid.
//! - `AGENT_PROMPT`, `AGENT_PERMISSION` (`entry` is the permission request's
//!   entry id; no `option` answers it cancelled), `AGENT_UNQUEUE` (discards
//!   the queue slot's prompt) and `AGENT_RESEND` (sends a held prompt again)
//!   → `OK` or `ERROR`; `AGENT_CANCEL` has no reply, and a refused one gets
//!   an `ERROR` with its `session`. Only the client that has the session
//!   attached may send them. Whether a prompt was sent or queued, the client
//!   learns from the events, not the reply.
//! - `AGENT_RESTART` → `OK` or `ERROR` starts a new agent process for an
//!   agent session whose agent ended (exited, or lost with its holder), to
//!   continue its conversation in the same log; the client sends the
//!   program to run, and the conversation's directory is the session's.
//!   Only the client that has the session attached may send it, and the
//!   core refuses it for a session whose agent hasn't ended or can't
//!   continue. The outcome arrives as transcript events.
//! - `AGENT_LOGIN` → `OK` or `ERROR` logs in an agent that needs a login
//!   with one of the login methods its "login required" state carries,
//!   which the core runs (ACP's `authenticate`); the agent's state then
//!   says it is logging in. Only the client that has the session attached
//!   may send it, and the core refuses it for a method the agent doesn't
//!   offer or one the client runs (a terminal login), while the agent
//!   doesn't need a login, and while a login runs. While a login runs,
//!   `AGENT_CANCEL` cancels it rather than a turn. The outcome arrives as
//!   transcript events.
//! - `SPAWN_AGENT`'s `conversation` (`id`, `cwd`) asks the new agent to
//!   continue that conversation (by `session/load` or `session/resume`)
//!   instead of starting one, for a client whose session the server no
//!   longer has; left out, the agent starts a new one.
//! - `TRANSCRIPT` carries a session's transcript events, each a JSON object
//!   this crate doesn't read: `brindle-transcript` encodes and decodes them
//!   on both sides. It is checked only to be an array of objects, and a
//!   frame holds whole events ([`pack_transcript`]). Events the server
//!   encoded once are packed from their bytes without being read
//!   ([`JsonObject`], [`transcript_frames`], [`page_frames`]; OpenSpec
//!   change `agents-checkpoint-deltas`), into the same frames. `ATTACH` of an agent
//!   session is answered with `REPLAY_START`, `TRANSCRIPT`…, `REPLAY_END`,
//!   then live `TRANSCRIPT`s; its `cols` and `rows` are ignored.
//! - Paging (OpenSpec change `agents-log-paging`, amending protocol 4
//!   before it shipped): an agent session's replay is a page of its newest
//!   whole entries (`brindle-transcript`'s `Transcript::page`), about 256
//!   KiB, behind a `window` event when older entries were left out.
//!   `ATTACH`'s `page` asks for a smaller page, in bytes (the core clamps
//!   it to its own; left out, the core's). `AGENT_FETCH` → `AGENT_PAGE`…
//!   or `ERROR` asks for the entries before entry `before`, up to
//!   `max_bytes` (clamped the same way): one or more `AGENT_PAGE` frames of
//!   whole events with the request's `req` ([`pack_page`]), the last with
//!   `last: {more}`, saying whether older entries remain; an empty page is
//!   one frame. Only the client that has the session attached, and whose
//!   replay of it has ended, may fetch.
//! - `SessionInfo.agent` (`activity`, `name?`) is set for agent sessions,
//!   which only protocol 4 lists, with size 0×0; it is left out otherwise.
//!   [`AgentActivity`] is this crate's own closed enum, in program status's
//!   names.
//! - Listing (OpenSpec change `agents-session-list`, amending protocol 4
//!   before it shipped): `SPAWN_AGENT`'s `start: "choose"` starts an agent
//!   that answers `initialize` and then waits, its state `choosing`, with
//!   no conversation. `AGENT_CHOOSE` → `OK` or `ERROR` ends the wait:
//!   with `conversation`, the agent continues that conversation in the
//!   session's directory; without, it starts a new one. `AGENT_LIST` →
//!   `AGENT_CONVERSATIONS` or `ERROR` asks a ready or choosing agent for a
//!   page of its conversations in the session's directory, `cursor` being
//!   an earlier reply's `next`; the core keeps no list. Only the client
//!   that has the session attached may send either. `next` is Brindle's
//!   own cursor, which the client passes back unread (OpenSpec change
//!   `agents-bounds-no-silent-loss`, decision 10, amending protocol 4 in
//!   place): it reads on through an agent's page of more than one reply's
//!   conversations before the agent's next page, and a `cursor` no reply
//!   gave is refused with an `ERROR` saying so.
//! - Options (OpenSpec change `agents-commands`, amending protocol 4
//!   before it shipped): the agent's slash commands and session options
//!   travel as transcript events. `AGENT_SET_OPTION` → `OK` or `ERROR`
//!   asks a ready agent to set option `option` (an id the session's
//!   options list) to `value` ([`OptionValue`]): `OK` means asked (or
//!   already so), and the agent's answer arrives as transcript events.
//!   Any client attached to the session may send it, during a turn too.
//! - Attachments (OpenSpec changes `agents-prompt-context` and
//!   `agents-prompt-images`, amending protocol 4 before it shipped): an
//!   upload is `AGENT_UPLOAD_BEGIN` → `OK` or `ERROR` (its kind, name and
//!   whole length, checked before any data), `AGENT_UPLOAD_CHUNK`s of at
//!   most [`MAX_PIECE`] bytes (unanswered), and `AGENT_UPLOAD_END` → `OK`
//!   or `ERROR`, keeping a text or an image for the session as the
//!   connection's upload `upload`, one at a time on a connection; an end
//!   of anything but a complete upload in progress removes it.
//!   `AGENT_PROMPT`'s `attachments` ([`PromptAttachment`], in order) names
//!   links and uploads, and a prompt naming an upload the connection
//!   doesn't hold is refused. One may have a place, `at`, a byte offset
//!   into the prompt's `text` (OpenSpec change
//!   `agents-prompt-paste-attachment`, amending protocol 4 by the user's
//!   rule): the agent gets the text before it, the attachment, and the
//!   text after, and one without a place follows the text. A place past
//!   the text or inside a character is answered with `ERROR`, and nothing
//!   is queued or sent. An upload is the connection's until a prompt
//!   takes it; the core removes a refused prompt's uploads and a closed
//!   connection's untaken ones. `AGENT_READ_ATTACHMENT` → `ATTACHMENT` or
//!   `ERROR` reads a piece of a kept file back from an offset, by the id a
//!   user entry or the queue slot names, each answer giving the whole
//!   length; the client asks for the next as one arrives. `SPAWN_AGENT`'s
//!   `attachments_dir` and `attachments_keep_days` say where the session
//!   keeps them and for how long after it ends. Only the client that has
//!   the session attached may send these.
//! - Paced transfers (OpenSpec change `remotes-pace-transfers`, its design
//!   decision 8, amending protocol 4 in place, the user's decision as its
//!   only consumer): a core that takes them says so with `WELCOME`'s
//!   `paced`, set only on a connection that negotiated 4, and a client asks
//!   for either half only of such a core. `AGENT_UPLOAD_BEGIN`'s `acks`
//!   asks that each `AGENT_UPLOAD_CHUNK` is answered by an
//!   `AGENT_UPLOAD_GOT`, in order: `got` is how many of that upload's bytes
//!   have reached the core, whether or not the upload has failed meanwhile.
//!   Without `acks` no piece is answered. `AGENT_READ_ATTACHMENT`'s
//!   `length` asks for at most that many bytes; left out, or over
//!   [`MAX_PIECE`], as many as a piece holds, and 0 is refused as
//!   malformed. A client may have several reads on their way at once, and
//!   the core answers them in the order they came.
//! - Small pictures (OpenSpec change `agents-small-thumbnails`, its design
//!   decision 8, amending protocol 4 in place by the same rule): a core that
//!   makes them says so with `WELCOME`'s `small_pictures`, set only on a
//!   connection that negotiated 4, and a client asks only such a core.
//!   `AGENT_READ_ATTACHMENT`'s `within` ([`PictureEdge`], of the store
//!   `sent` alone) asks for the copy's image scaled to fit that edge, as a
//!   PNG: `ATTACHMENT`'s offsets and total are then the PNG's. It is made
//!   when it is first asked for, so the answer can take seconds, and answers
//!   to other requests may come before it. An `ERROR` with a `picture`
//!   ([`NoPicture`]) says why there is none; one without it, that the copy
//!   isn't kept, or that too many wait.
//! - File searches (OpenSpec change `agents-file-mentions`, amending
//!   protocol 4 before it shipped): a core that takes them says so with
//!   `WELCOME`'s `find_files`, set only on a connection that negotiated 4,
//!   and a client sends `AGENT_FIND_FILES` only to such a core (one from
//!   before it would refuse the unknown type). `AGENT_FIND_FILES` →
//!   `AGENT_FILES` or `ERROR` asks for the files under an agent session's
//!   working directory whose paths match `query` (at most
//!   [`MAX_FIND_QUERY`] bytes): at most [`MAX_FOUND`] paths, relative to
//!   that directory with `/` between names, best first, with `partial`
//!   when a bound stopped the walk early. Only the client that has the
//!   session attached may send it; the agent never can.
//! - Directory lookups (OpenSpec change `agents-directory-picker`, amending
//!   protocol 4 before it shipped): a core that takes them says so with
//!   `WELCOME`'s `find_dirs`, set only on a connection that negotiated 4,
//!   and a client sends `FIND_DIRS` only to such a core. `FIND_DIRS` →
//!   `DIRS` or `ERROR` asks, with no session, which of at most
//!   [`MAX_DIR_CHECKS`] paths (`check`) are directories on the core's host
//!   (`checked` answers each in order with the absolute directory it names,
//!   or null), and for the folders a typed path (`complete`) completes to:
//!   `dir`, the absolute directory it names if it is one, and at most
//!   [`MAX_DIR_NAMES`] `names` of its parent's folders (its own when it
//!   ends in a separator) that start with its last part, with `partial`
//!   when a bound stopped the read. A request with neither field, too many
//!   checks, a path over [`MAX_DIR_PATH`] bytes or a relative one is refused
//!   with `ERROR`. `SPAWN_AGENT`'s `cwd_required` makes the core refuse a
//!   start whose `cwd` isn't an absolute directory there, rather than start
//!   the agent in its home directory.
//! - Titles (OpenSpec change `agents-session-info`, amending protocol 4
//!   before it shipped): `AGENT_SET_TITLE` → `OK` or `ERROR` asks a ready
//!   agent whose conversation takes a title (its `retitle`) to store
//!   `title` as the conversation's: `OK` means asked (or already so), and
//!   the agent's answer arrives as the conversation's event. `LIST`'s
//!   `AgentInfo` carries the conversation's title.
//! - Plans (OpenSpec change `agents-plans`, amending protocol 4 before it
//!   shipped): the transcript's `plan` and `plan_removed` events carry the
//!   agent's plans, and `AGENT_DISMISS_PLAN` → `OK` or `ERROR` asks the
//!   core to put away plan `plan` (an id, the empty one being ACP v1's
//!   unnamed plan), or every plan the session holds when it is absent,
//!   whatever the agent's state. The agent isn't told; the plan stays away
//!   until the agent sends it changed. `WELCOME` gains no flag: a core
//!   from before it sends no plans, so its client has none to dismiss.
//! - AIR extensions (OpenSpec change `agents-air-extensions`, its design
//!   decision 14, amending protocol 4 in place before it shipped): the
//!   transcript gains failure and compaction entries, the `revised`,
//!   `compacted` and `suggested` events, and optional fields, which this
//!   crate carries without reading. `AGENT_RETRY` → `OK` or `ERROR` asks
//!   the core to send user entry `entry`'s text and attachments again as a
//!   new prompt, refused with the reason when the entry isn't a user entry
//!   the log holds, a turn runs, a prompt waits, or the agent isn't ready;
//!   only the client that has the session attached may send it.
//!   `SPAWN_AGENT`'s, `AGENT_CHOOSE`'s and `AGENT_RESTART`'s `suggestions`
//!   ([`Suggestions`]) turns the predicted next prompt off with `off`; left
//!   out, it is on, so an older client's requests keep it. `WELCOME` gains
//!   no flag: Brindle and its core are always the same build's.
//! - Clears (OpenSpec change `agents-clear-rename`, its design decision 2,
//!   amending protocol 4 in place before it shipped): a core that takes them
//!   says so with `WELCOME`'s `clear`, set only on a connection that
//!   negotiated 4, and a client sends `AGENT_CLEAR` only to such a core.
//!   `AGENT_CLEAR` → `OK` or `ERROR` asks the core to start a new
//!   conversation with the session's running agent: `OK` means under way,
//!   and the transcript's `cleared` event and the new conversation follow.
//!   It is refused with the reason when the agent isn't ready (a running
//!   turn doesn't count against it) or a clear is under way; only the
//!   client that has the session attached may send it. It carries what
//!   `AGENT_RESTART` does (command, arguments, environment, terminals,
//!   suggestions): an agent that refuses a second conversation is started
//!   again with them, and the new one opened there.
//! - Questions (OpenSpec change `agents-form-elicitation`, its design
//!   decision 7, amending protocol 4 in place before it shipped): the
//!   transcript gains the question entry and the `replied` event, which
//!   this crate carries without reading. `AGENT_REPLY` → `OK` or `ERROR`
//!   answers waiting question `entry` with `reply` ([`Reply`]): `submit`
//!   with the values by field key, or `skip`. It is refused with the reason
//!   when the entry isn't a waiting question, a value doesn't fit its form,
//!   or the agent can't take answers; only the client that has the session
//!   attached may send it. `WELCOME` gains no flag: Brindle and its core
//!   are always the same build's.
//! - Usage (OpenSpec change `agents-usage-ledger`, its design decision 11,
//!   amending protocol 4 in place before it shipped): a core that keeps a
//!   usage ledger says so with `WELCOME`'s `usage`, set only on a
//!   connection that negotiated 4, and a client sends `USAGE` only to such
//!   a core. `USAGE` → `USAGE_LEDGER` or `ERROR` asks, with no session, for
//!   the ledger's totals since UTC day `since` (days since 1970-01-01), or
//!   for all time without it: `rows` ([`UsageRow`]) by profile, agent and
//!   model, sorted so, at most [`MAX_USAGE_ROWS`], with `more` giving how
//!   many were left out and their summed figures; `limits`
//!   ([`UsageLimits`]), the last limits each profile's agent reported, as it
//!   sent them; `conversations`, how many the ledger counted; `kept_aside`,
//!   the name an unreadable ledger file was kept under; and `unsaved`, why
//!   the ledger couldn't be saved. A figure no agent reported is left out
//!   ([`UsageFigures`]), never zero, and a cost is per currency. `ERROR`
//!   answers a host with no ledger (no folder to keep it in).
//! - Quota (OpenSpec change `agents-quota-status`, its design decision 7,
//!   amending protocol 4 in place, the user's decision as its only
//!   consumer): a core that takes `QUOTA_READ` says so with `WELCOME`'s
//!   `quota`, set only on a connection that negotiated 4, and a client
//!   sends it only to such a core. `QUOTA_READ` → `QUOTA` asks, with no
//!   session, for fresh limits: the core asks each agent process that
//!   offers ACP's quota and wasn't asked or heard from in the last minute,
//!   and answers once each asked one has answered, or after 4 seconds,
//!   with `limits` ([`UsageLimits`]) as `USAGE_LEDGER` carries them. A
//!   quota snapshot's entry has `source` `quota`, which an older client
//!   reads as a source it doesn't know. The conversation's quota rides in
//!   its `Conversation` event's `details.quota`, and a turn refused at a
//!   usage limit is a failed turn with `limit`, both optional fields of
//!   the transcript.
//! - Antigravity's limits (OpenSpec change `agents-usage-antigravity`, its
//!   design decision 7, amending the released protocol 4 in place, the
//!   user's decision as its only consumer): `QUOTA_READ` may name a
//!   `session`, whose agent's limits the core reads when its program is
//!   Antigravity's `agy`, and `readers` ([`QuotaReader`]), agent profiles
//!   with their program and environment, at most [`MAX_QUOTA_READERS`],
//!   whose limits the core reads with `agy usage` when the program is
//!   `agy` ([`names_agy`]), at most once a minute per profile, and the
//!   answer waits for those reads as for the agents asked. A
//!   [`UsageLimits`] entry may carry `failed`, why and when the last read
//!   of the profile's limits failed, and then may have no `value` when no
//!   read ever succeeded. A core without this change ignores both fields
//!   and answers with what it has.
//! - Billing (OpenSpec change `agents-billing-plan`, its design decision 8,
//!   amending the released protocol 4 in place, the user's decision as its
//!   only consumer): `SPAWN_AGENT`'s and `AGENT_RESTART`'s `billing`
//!   ([`BillingSetting`]) says how the profile's agent is paid for, left
//!   out when the agent's own report decides. A [`UsageFigures`]' cost is
//!   split by how it was paid for, `billed`, `subscription` and `cost` (not
//!   known), which are never summed. `USAGE` may end on UTC day `until`,
//!   and with `conversations` asks for the conversations active in the
//!   span too: `listed` ([`UsageConversation`]), newest first, at most
//!   [`MAX_USAGE_CONVERSATIONS`], each with its whole totals, and
//!   `more_conversations`, how many were left out. `listed` is there, maybe
//!   empty, whenever it was asked for, so its absence is a core that
//!   ignored `until` and `conversations`. `plans` ([`UsagePlan`]) is how
//!   each profile's agent was last paid for. A conversation's own login and
//!   total ride in its `Conversation` event's `details.login` and
//!   `details.spent`. No message carries an account's email, organization
//!   or user name: the core drops them as it reads the agent's.
//! - Git state (OpenSpec change `agents-git-status`, its design decision 4,
//!   amending the released protocol 4 in place, the user's decision as its
//!   only consumer): a core that reads git state says so with `WELCOME`'s
//!   `git`, set only on a connection that negotiated 4, and a client sends
//!   `GIT_STATUS` only to such a core. `GIT_STATUS` asks, with no session,
//!   for the git state of absolute directory `dir` on the core's host (at
//!   most [`MAX_DIR_PATH`] bytes; a relative or longer one is refused with
//!   `ERROR`), and makes the client a watcher of it. Its optional `command`
//!   is the program and leading arguments each git read of the directory
//!   runs, before the read's own arguments (`["git", "-c",
//!   "core.fsmonitor=false"]`, or a wrapper script), `["git"]` when absent;
//!   one that [`check_git_command`] refuses (empty, more than
//!   [`MAX_GIT_COMMAND_WORDS`] words, a word over [`MAX_DIR_PATH`] bytes or
//!   holding a NUL, an empty program) is refused with `ERROR`, and a program
//!   that can't be started is `no_git`. The core answers with
//!   `GIT` whenever a read of a directory ends, to every client watching it:
//!   with the asker's `req` in the copy to a client whose `GIT_STATUS` the
//!   read answers, without it in one pushed after an agent's tool call or
//!   turn ended there. `state` ([`GitState`]) is tagged `kind`: `repo` with
//!   [`GitRepo`]'s fields (absent ones left out; `changed` counts the
//!   changed files, each once), `not_a_repo`, `no_git`, `refused` with
//!   git's `message`, or `timed_out`; an unknown `kind` is refused. A core
//!   from before it never sets `git`, so its client asks nothing.
//! - The home directory (OpenSpec change `agents-remote-home-paths`, its
//!   design decision 2, an optional field of protocol 4): `WELCOME`'s
//!   `home` is the directory the core expands `~` with, an absolute path in
//!   its host's form, set only on a connection that negotiated 4 and left
//!   out when the core knows none. A client takes one that isn't absolute
//!   on that host, is over [`MAX_DIR_PATH`] bytes, or has a control
//!   character (one that turns the text's direction included) as not said,
//!   as it does a core's from before it. It is said anew on every
//!   connection.
//! - Sending a waiting prompt now (OpenSpec change
//!   `agents-prompt-ghost-text-send-now`, its design decision 7, amending
//!   the released protocol 4 in place, the user's decision as its only
//!   consumer): a core that takes `AGENT_SEND_NOW` says so with
//!   `WELCOME`'s `send_now`, set only on a connection that negotiated 4,
//!   and a client sends it only to such a core. `AGENT_SEND_NOW` → `OK` or
//!   `ERROR` asks that the prompt waiting in the queue slot go before the
//!   running turn ends. The core chooses how: into the turn when the agent
//!   takes messages there (its ready state's `steering`), else by stopping
//!   the turn and sending the prompt at its end. `OK` means the slot moved
//!   (to `sending`, or the prompt was sent, as nothing ran), and what the
//!   agent then says arrives as transcript events. It is refused, with the
//!   reason, with no waiting prompt or while the agent isn't ready; only
//!   the client that has the session attached may send it. The transcript
//!   gains the slot `sending`, the hold reason `unconfirmed`, and the ready
//!   state's `steering`, which this crate carries without reading.
//! - Remote Control (OpenSpec change `agents-remote-control`, its design
//!   decision 5, amending the released protocol 4 in place by the same
//!   rule): a core that takes `AGENT_REMOTE` says so with `WELCOME`'s
//!   `remote`, set only on a connection that negotiated 4, and a client
//!   sends it only to such a core. `AGENT_REMOTE` → `OK` or `ERROR` asks
//!   that the agent's Remote Control be turned on or off (`on`). `OK` means
//!   the agent was asked; what it answers arrives as transcript events. It
//!   is refused, with the reason and without asking the agent, when the
//!   agent doesn't offer it, isn't ready, or is working; only the client
//!   that has the session attached may send it. The transcript gains the
//!   `remote_control` event, which this crate carries without reading.
//! - Permission rules (OpenSpec change `agents-permission-rules`, its design
//!   decision 8, amending the released protocol 4 in place by the same
//!   rule): a core that takes them says so with `WELCOME`'s `rules`, set only
//!   on a connection that negotiated 4, and a client sends `SPAWN_AGENT`'s
//!   `rules` and the three messages below only to such a core. The `rules` of
//!   a session are both of the user's lists, each `ready` with its rules or
//!   `broken` with why and those that could be read ([`RulesForm`]); what
//!   can't be read breaks its list. `AGENT_RULES` → `OK` or `ERROR` replaces
//!   all the rules of a session, which only the client that has it attached
//!   may do, or, with no `session`, those of every detached agent session
//!   that the profile `profile` started. `AGENT_RULES_PAUSE` → `OK` or
//!   `ERROR` pauses or resumes the rules of a session, from that client
//!   too. `AGENT_RULE_TRY` → `AGENT_RULE_TRIED` or `ERROR`, from that client
//!   too, is for writing a rule: it answers no request and changes nothing.
//!   It names a permission request that waits, by its entry as
//!   `AGENT_PERMISSION` does, and `state` ([`RuleTried`]) is `waits` with the
//!   filters that would allow the request and, when the try has a filter
//!   (`when`), whether that one would, with the command as rules see it
//!   (`command`) when that isn't the log's (OpenSpec change
//!   `agents-rules-joined-commands`); `gone` when the request waits no more;
//!   `lost` when the core doesn't have it to read again; or `refused` with
//!   `why`, when this core can't use the filter. The core holds one try of a
//!   client and begins at most 10 a second: a newer one takes the place of
//!   one that waits, which gets an `ERROR`. The transcript gains the `rules` event, the outcome `ruled`, and
//!   what a request asked its `by_hand`, which this crate carries without
//!   reading. A core from before it ignores `SPAWN_AGENT`'s `rules`, and
//!   asks about everything.
//! - Managing conversations (OpenSpec change
//!   `agents-air-session-management`, its design decision 13, amending
//!   protocol 4 in place before it shipped): a core that takes the four
//!   requests below says so with `WELCOME`'s `manage`, set only on a
//!   connection that negotiated 4, and a client sends them only to such a
//!   core. Only the client that has the session attached may send them.
//!   `AGENT_REWIND` → `OK` or `ERROR` asks the agent to rewind the
//!   conversation to before user entry `entry`: `OK` comes once the agent
//!   has rewound, after the transcript's `rewound` event, and a refusal
//!   gives the agent's reason. `AGENT_FORK` → `AGENT_FORKED` or `ERROR`
//!   asks the agent to copy the conversation up to before user entry
//!   `entry`, or all of it without one, as a new conversation, which
//!   `AGENT_FORKED` names (`id`, `cwd`) for the client to continue in a
//!   new session. `AGENT_ARCHIVE` → `OK` or `ERROR` archives listed
//!   conversation `conversation` with `archived`, or unarchives it
//!   without, and `AGENT_RENAME` → `OK` or `ERROR` gives it the title
//!   `title`; neither may name the session's own conversation.
//!   `AGENT_LIST`'s `archived` asks for the archived conversations, and
//!   `AGENT_CONVERSATIONS`' `index` says the agent serves its index, whose
//!   rows say whether they are `archived`, their `state`
//!   ([`RowState`]), and when they were last `prompted`. The transcript
//!   gains a user entry's `point` and the `pointed` and `rewound` events,
//!   which this crate carries without reading.
//! - Background work (OpenSpec change `agents-air-background-work`, its
//!   design decision 14, amending protocol 4 in place before it shipped):
//!   a core that takes the three requests below and threads says so with
//!   `WELCOME`'s `background`, set only on a connection that negotiated 4,
//!   and a client sends them, and a `thread`, only to such a core. Only the
//!   client that has the session attached may send them. A **thread** is a
//!   subagent's conversation, numbered by the core from 1 in spawn order;
//!   `thread` absent is the main conversation. `AGENT_WATCH` with a
//!   `thread` is answered by `AGENT_PAGE` frames with its `req` and
//!   `thread` holding the thread's newest page, then the thread's live
//!   `TRANSCRIPT`s with its `thread`; without one it stops the watch and
//!   is answered `OK`. One thread is watched per connection and session, a
//!   later watch replacing the last; an unknown thread is refused.
//!   `AGENT_FETCH` and `AGENT_PERMISSION` with a
//!   `thread` name that thread's entries. `AGENT_STOP_TASK` → `OK` or
//!   `ERROR` asks the agent to stop background task `task`, answered once
//!   the agent answers; `AGENT_GOAL` → `OK` or `ERROR` asks it to pause,
//!   resume or clear its goal ([`GoalAction`]). The transcript gains the
//!   `child`, `task`, `task_removed` and `goal` events, a tool call's
//!   `backgrounded` and the `subagent` hint, which this crate carries
//!   without reading.
//! - Subagents' requests in the main conversation (OpenSpec change
//!   `agents-breadcrumb-menus`, its design decisions 4 and 5, amending the
//!   released protocol 4 in place, the user's decision as its only
//!   consumer): the main transcript gains the `asked` event, a subagent's
//!   permission request that waits on a person, with its tool call, and
//!   `ask_settled`, both also outside a watch of its thread, and a replay
//!   ends with those still waiting. It is answered as any of the thread's
//!   requests, by `AGENT_PERMISSION` with the `thread`; the first answer
//!   counts. A thread's transcript gains `cut`, an entry in place of the
//!   larger one held. A `child` lost its `log`: every held subagent has
//!   one. This crate carries them without reading. `WELCOME` gains no flag.
//! - Brindle's MCP server (OpenSpec change `agents-mcp-server`, its design
//!   decisions 9 and 15, amending the released protocol 4 in place by the
//!   same rule): `SPAWN_AGENT`'s and `AGENT_RESTART`'s `tools` asks that the
//!   agent is given the server, with which it sends files to the user, and
//!   is left out when it isn't. The transcript gains the `sent` entry, the
//!   `sent_looked` event and the outcome `allowed_by_brindle`, which this
//!   crate carries without reading. The server itself speaks [`crate::tools`]
//!   on the same socket. `WELCOME` gains no flag: a core that predates
//!   `tools` ignores it.
//! - Shared agent processes (OpenSpec change `agents-shared-process`, its
//!   design decision 15, amending protocol 4 in place before it shipped):
//!   agent sessions started the same way (profile, command, arguments,
//!   environment and terminals) on one core share one agent process, each
//!   its own ACP session. `SPAWN_AGENT`'s and `AGENT_RESTART`'s `alone`
//!   asks for an agent process of the session's own, which no other
//!   session joins (a profile's `share_process = false`); left out, the
//!   session shares, so an older client's requests do. A core from before
//!   it ignores the field and never shares. `WELCOME` gains no flag.
//! - Required terminal directories (OpenSpec change
//!   `profiles-ask-directory`, its design decision 5, amending the released
//!   protocol 4 in place, the user's decision as its only consumer):
//!   `SPAWN`'s `cwd_required` makes the core refuse a terminal start whose
//!   `cwd` (with `~` the user's home) isn't an absolute directory there,
//!   with an `ERROR` naming it (`<dir> isn't a directory here`), rather than
//!   start the program in its home directory, as `SPAWN_AGENT`'s does. A
//!   core from before it ignores the field and starts the program in home,
//!   as it did; a core that knows it speaks 4, so a client sets it whatever
//!   the link agreed. `WELCOME` gains no flag.
//!
//! A client below 4 isn't shown agent sessions, and is refused an `ATTACH`
//! of one with an `ERROR` naming the session. Nothing else differs from
//! protocol 3.

use std::collections::BTreeMap;
use std::fmt;
use std::io;
use std::num::NonZeroU64;

use serde::{Deserialize, Serialize};

use crate::Frame;
use crate::wire::{self, RequestId, SessionId};

pub use crate::rules::{AllowedCommand, RULE_TRY_REPLACED, RuleAllows, RuleDecision, RuleForm, RuleListForm, RuleSuggestion, RuleTried, RulesForm};
pub use crate::version::{NegotiationError, VersionRange, negotiate};

/// The client protocol versions this build speaks.
pub const PROTOCOLS: VersionRange = VersionRange::new(1, 4);

pub const MSG_DATA: u8 = 1;
pub const MSG_HELLO: u8 = 2;
pub const MSG_SPAWN: u8 = 3;
pub const MSG_RESIZE: u8 = 4;
pub const MSG_CLOSE: u8 = 5;
pub const MSG_ATTACH: u8 = 6;
pub const MSG_DETACH: u8 = 7;
pub const MSG_LIST: u8 = 8;
pub const MSG_KILL: u8 = 9;
pub const MSG_STATUS: u8 = 10;
pub const MSG_STOP: u8 = 11;
pub const MSG_STEP_DOWN: u8 = 12;
pub const MSG_REPARENT: u8 = 13;
/// Protocol 3.
pub const MSG_SET_LAYOUT: u8 = 14;
/// Protocol 4.
pub const MSG_SPAWN_AGENT: u8 = 15;
/// Protocol 4.
pub const MSG_AGENT_PROMPT: u8 = 16;
/// Protocol 4.
pub const MSG_AGENT_CANCEL: u8 = 17;
/// Protocol 4.
pub const MSG_AGENT_PERMISSION: u8 = 18;
/// Protocol 4.
pub const MSG_AGENT_UNQUEUE: u8 = 19;
/// Protocol 4.
pub const MSG_AGENT_RESEND: u8 = 20;
/// Protocol 4.
pub const MSG_AGENT_RESTART: u8 = 21;
/// Protocol 4.
pub const MSG_AGENT_LOGIN: u8 = 22;
/// Protocol 4.
pub const MSG_AGENT_FETCH: u8 = 23;
/// Protocol 4 (`agents-commands`).
pub const MSG_AGENT_SET_OPTION: u8 = 24;
// 25 was `AGENT_ATTACH` (`agents-prompt-context`), replaced by the upload
// in pieces before it shipped (`agents-prompt-images`): retired, never
// given to another message.
/// Protocol 4 (`agents-prompt-context`).
pub const MSG_AGENT_READ_ATTACHMENT: u8 = 26;
/// Protocol 4 (`agents-prompt-images`).
pub const MSG_AGENT_UPLOAD_BEGIN: u8 = 27;
/// Protocol 4 (`agents-prompt-images`).
pub const MSG_AGENT_UPLOAD_CHUNK: u8 = 28;
/// Protocol 4 (`agents-prompt-images`).
pub const MSG_AGENT_UPLOAD_END: u8 = 29;
/// Protocol 4 (`agents-session-info`).
pub const MSG_AGENT_SET_TITLE: u8 = 30;
/// Protocol 4 (`agents-session-list`).
pub const MSG_AGENT_LIST: u8 = 31;
/// Protocol 4 (`agents-session-list`): the first of the clients' second
/// block, since 32 to 63 are the core's.
pub const MSG_AGENT_CHOOSE: u8 = 64;
/// Protocol 4 (`agents-file-mentions`), sent only to a core whose
/// `WELCOME` has `find_files`.
pub const MSG_AGENT_FIND_FILES: u8 = 65;
/// Protocol 4 (`agents-plans`).
pub const MSG_AGENT_DISMISS_PLAN: u8 = 66;
/// Protocol 4 (`agents-directory-picker`), sent only to a core whose
/// `WELCOME` has `find_dirs`.
pub const MSG_FIND_DIRS: u8 = 67;
/// Protocol 4 (`agents-air-extensions`).
pub const MSG_AGENT_RETRY: u8 = 68;
/// Protocol 4 (`agents-clear-rename`), sent only to a core whose `WELCOME`
/// has `clear`.
pub const MSG_AGENT_CLEAR: u8 = 69;
/// Protocol 4 (`agents-form-elicitation`): the first client number free
/// after the designed changes' claims (70 to 76).
pub const MSG_AGENT_REPLY: u8 = 77;
/// Protocol 4 (`agents-usage-ledger`), sent only to a core whose `WELCOME`
/// has `usage`.
pub const MSG_USAGE: u8 = 78;
/// Protocol 4 (`agents-git-status`), sent only to a core whose `WELCOME`
/// has `git`.
pub const MSG_GIT_STATUS: u8 = 79;
/// Protocol 4 (`agents-quota-status`), sent only to a core whose `WELCOME`
/// has `quota`: the first client number free after the designed changes'
/// claims (79 and 80).
pub const MSG_QUOTA_READ: u8 = 81;
/// Protocol 4 (`agents-prompt-ghost-text-send-now`), sent only to a core
/// whose `WELCOME` has `send_now`.
pub const MSG_AGENT_SEND_NOW: u8 = 82;
/// Protocol 4 (`agents-remote-control`), sent only to a core whose
/// `WELCOME` has `remote`.
pub const MSG_AGENT_REMOTE: u8 = 83;
/// Protocol 4 (`agents-permission-rules`), sent only to a core whose
/// `WELCOME` has `rules`, as are the next two.
pub const MSG_AGENT_RULES: u8 = 84;
pub const MSG_AGENT_RULES_PAUSE: u8 = 85;
pub const MSG_AGENT_RULE_TRY: u8 = 86;
/// Protocol 4 (`agents-air-session-management`), sent only to a core whose
/// `WELCOME` has `manage`, as are the next three.
pub const MSG_AGENT_REWIND: u8 = 70;
pub const MSG_AGENT_FORK: u8 = 71;
pub const MSG_AGENT_ARCHIVE: u8 = 72;
pub const MSG_AGENT_RENAME: u8 = 73;
/// Protocol 4 (`agents-air-background-work`), sent only to a core whose
/// `WELCOME` has `background`, as are the next two.
pub const MSG_AGENT_WATCH: u8 = 74;
pub const MSG_AGENT_STOP_TASK: u8 = 75;
pub const MSG_AGENT_GOAL: u8 = 76;
pub const MSG_WELCOME: u8 = 32;
pub const MSG_ERROR: u8 = 33;
pub const MSG_SPAWNED: u8 = 34;
pub const MSG_EXIT: u8 = 35;
pub const MSG_REPLAY_START: u8 = 36;
pub const MSG_REPLAY_END: u8 = 37;
pub const MSG_SESSIONS: u8 = 38;
pub const MSG_SERVER_STATUS: u8 = 39;
pub const MSG_OK: u8 = 40;
/// Protocol 2.
pub const MSG_PROCESS: u8 = 41;
/// Protocol 4.
pub const MSG_TRANSCRIPT: u8 = 42;
/// Protocol 4.
pub const MSG_AGENT_PAGE: u8 = 43;
/// Protocol 4 (`agents-prompt-context`).
pub const MSG_ATTACHMENT: u8 = 44;
/// Protocol 4 (`agents-session-list`).
pub const MSG_AGENT_CONVERSATIONS: u8 = 45;
/// Protocol 4 (`agents-file-mentions`).
pub const MSG_AGENT_FILES: u8 = 46;
/// Protocol 4 (`agents-directory-picker`).
pub const MSG_DIRS: u8 = 47;
/// Protocol 4 (`agents-air-session-management`).
pub const MSG_AGENT_FORKED: u8 = 48;
/// Protocol 4 (`agents-usage-ledger`): the first core number free after
/// `agents-air-session-management`'s claim (48).
pub const MSG_USAGE_LEDGER: u8 = 49;
/// Protocol 4 (`agents-git-status`).
pub const MSG_GIT: u8 = 50;
/// Protocol 4 (`agents-quota-status`): the first core number free after
/// `agents-git-status`'s claim (50).
pub const MSG_QUOTA: u8 = 51;
/// Protocol 4 (`remotes-pace-transfers`), sent only for an upload whose
/// begin has `acks`.
pub const MSG_AGENT_UPLOAD_GOT: u8 = 52;
/// Protocol 4 (`agents-permission-rules`), sent only for an
/// `AGENT_RULE_TRY`.
pub const MSG_AGENT_RULE_TRIED: u8 = 53;

/// Bytes for one session: input from the client, output from the core.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Data {
    pub session: SessionId,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hello {
    pub min: u32,
    pub max: u32,
    /// The client's release, for the core's log and `status`.
    #[serde(default)]
    pub client_version: String,
    /// Random per Brindle process; a reconnecting client gets back the
    /// sessions it owns under this token.
    pub client_token: String,
    /// How long the core keeps this client's `kill` sessions running after
    /// its connection ends, so a reconnect gets them back; 0 hangs them up
    /// at once. The core caps it.
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub linger_secs: u32,
    /// Asks for `PROCESS` messages (protocol 2).
    #[serde(default, skip_serializing_if = "is_false")]
    pub process_info: bool,
}

impl Hello {
    pub fn range(&self) -> VersionRange {
        VersionRange::new(self.min, self.max)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Welcome {
    /// The negotiated version; everything after `WELCOME` uses it.
    pub protocol: u32,
    pub core_version: String,
    pub core_build: String,
    pub pid: u32,
    /// The H1 versions of the holders the core is driving.
    #[serde(default)]
    pub holder_protocols: Vec<u32>,
    /// The core takes `AGENT_FIND_FILES` (protocol 4, OpenSpec change
    /// `agents-file-mentions`); set only on a connection that negotiated 4.
    #[serde(default, skip_serializing_if = "is_false")]
    pub find_files: bool,
    /// The core takes `FIND_DIRS` (protocol 4, OpenSpec change
    /// `agents-directory-picker`); set only on a connection that negotiated 4.
    #[serde(default, skip_serializing_if = "is_false")]
    pub find_dirs: bool,
    /// The core takes `AGENT_CLEAR` (protocol 4, OpenSpec change
    /// `agents-clear-rename`); set only on a connection that negotiated 4.
    #[serde(default, skip_serializing_if = "is_false")]
    pub clear: bool,
    /// The core keeps a usage ledger and takes `USAGE` (protocol 4,
    /// OpenSpec change `agents-usage-ledger`); set only on a connection
    /// that negotiated 4.
    #[serde(default, skip_serializing_if = "is_false")]
    pub usage: bool,
    /// The core takes `AGENT_REWIND`, `AGENT_FORK`, `AGENT_ARCHIVE` and
    /// `AGENT_RENAME` (protocol 4, OpenSpec change
    /// `agents-air-session-management`); set only on a connection that
    /// negotiated 4.
    #[serde(default, skip_serializing_if = "is_false")]
    pub manage: bool,
    /// The core takes `AGENT_WATCH`, `AGENT_STOP_TASK`, `AGENT_GOAL` and a
    /// `thread` (protocol 4, OpenSpec change `agents-air-background-work`);
    /// set only on a connection that negotiated 4.
    #[serde(default, skip_serializing_if = "is_false")]
    pub background: bool,
    /// The core takes `QUOTA_READ` (protocol 4, OpenSpec change
    /// `agents-quota-status`); set only on a connection that negotiated 4.
    #[serde(default, skip_serializing_if = "is_false")]
    pub quota: bool,
    /// The core reads git state and takes `GIT_STATUS` (protocol 4,
    /// OpenSpec change `agents-git-status`); set only on a connection that
    /// negotiated 4.
    #[serde(default, skip_serializing_if = "is_false")]
    pub git: bool,
    /// The home directory the core expands `~` with, an absolute path in
    /// its host's form (protocol 4, OpenSpec change
    /// `agents-remote-home-paths`); left out when it knows none, and set
    /// only on a connection that negotiated 4.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub home: Option<String>,
    /// The core takes `AGENT_SEND_NOW` (protocol 4, OpenSpec change
    /// `agents-prompt-ghost-text-send-now`); set only on a connection that
    /// negotiated 4.
    #[serde(default, skip_serializing_if = "is_false")]
    pub send_now: bool,
    /// The core answers the pieces of an upload that asks for it, and takes
    /// a length on a read (protocol 4, OpenSpec change
    /// `remotes-pace-transfers`); set only on a connection that negotiated 4.
    #[serde(default, skip_serializing_if = "is_false")]
    pub paced: bool,
    /// The core makes small pictures of sent images (protocol 4, OpenSpec
    /// change `agents-small-thumbnails`); set only on a connection that
    /// negotiated 4.
    #[serde(default, skip_serializing_if = "is_false")]
    pub small_pictures: bool,
    /// The core takes `AGENT_REMOTE` (protocol 4, OpenSpec change
    /// `agents-remote-control`); set only on a connection that negotiated 4.
    #[serde(default, skip_serializing_if = "is_false")]
    pub remote: bool,
    /// The core takes permission rules (protocol 4, OpenSpec change
    /// `agents-permission-rules`); set only on a connection that negotiated
    /// 4.
    #[serde(default, skip_serializing_if = "is_false")]
    pub rules: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Policy {
    /// The session ends when its client closes it or is gone.
    #[default]
    Kill,
    /// The session keeps running unattached when its client is gone.
    Detach,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Spawn {
    pub req: RequestId,
    /// `None` runs the user's login shell.
    #[serde(default)]
    pub command: Option<String>,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub cwd: Option<String>,
    /// The program's complete environment; the server adds nothing.
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    pub cols: u16,
    pub rows: u16,
    #[serde(default)]
    pub cell_w: u16,
    #[serde(default)]
    pub cell_h: u16,
    /// The emulator's scrollback limit, in lines.
    #[serde(default)]
    pub scrollback: u32,
    #[serde(default)]
    pub policy: Policy,
    /// The client's name for what started the session (a profile).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    /// Whether `cwd` must be an absolute directory on the server's host,
    /// with `~` the user's home (OpenSpec change `profiles-ask-directory`,
    /// amending protocol 4 in place): left out, one that isn't starts the
    /// program in the home directory; set, the server refuses the start
    /// with an `ERROR` naming it, as `SPAWN_AGENT`'s `cwd_required` does.
    #[serde(default, skip_serializing_if = "is_false")]
    pub cwd_required: bool,
}

debug_without_env_values!(Spawn { req, command, args, cwd, cols, rows, cell_w, cell_h, scrollback, policy, profile, cwd_required });

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Spawned {
    pub req: RequestId,
    pub session: SessionId,
    pub pid: u32,
    /// The session's key; empty from a core that predates keys.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub key: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Resize {
    pub session: SessionId,
    pub cols: u16,
    pub rows: u16,
    #[serde(default)]
    pub cell_w: u16,
    #[serde(default)]
    pub cell_h: u16,
}

/// A message that names only a session: `CLOSE`, `REPLAY_END`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionRef {
    pub session: SessionId,
}

/// `DETACH`: the session keeps running with no client.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Detach {
    pub session: SessionId,
    /// The client's record of where the session sat (its tab), kept for
    /// whichever client attaches it later. Opaque to the core.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<serde_json::Value>,
}

/// `SET_LAYOUT` (protocol 3): the layout of a session the client has
/// attached, replacing the one it had; `None` clears it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetLayout {
    pub session: SessionId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<serde_json::Value>,
}

/// The largest layout the core keeps (`DETACH`, `SET_LAYOUT`), as encoded
/// JSON.
pub const MAX_LAYOUT: usize = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Exit {
    pub session: SessionId,
    /// `None` when the program was ended by a signal.
    #[serde(default)]
    pub code: Option<i32>,
    /// Set when the session ended because the server lost it (its holder
    /// ended), not because its program exited: why. A client keeps such a
    /// tab open and says so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lost: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attach {
    pub req: RequestId,
    pub session: SessionId,
    pub cols: u16,
    pub rows: u16,
    /// Protocol 4: the most an agent session's replay page holds, in
    /// bytes; the core clamps it to its own. Left out when unset, so an
    /// `ATTACH` without it encodes as before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplayStart {
    /// The `ATTACH` this answers; `None` for a reconnect's replays.
    #[serde(default)]
    pub req: Option<RequestId>,
    pub session: SessionId,
    pub pid: u32,
}

/// A request with nothing but its id: `LIST`, `STATUS`, `STOP`, `STEP_DOWN`,
/// and the `OK` reply.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Request {
    pub req: RequestId,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KillTarget {
    Session(SessionId),
    All,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kill {
    pub req: RequestId,
    pub target: KillTarget,
}

/// Reserved in protocol 1 for Windows; a Linux core answers with `ERROR`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reparent {
    pub session: SessionId,
    pub hwnd: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorMessage {
    #[serde(default)]
    pub req: Option<RequestId>,
    #[serde(default)]
    pub session: Option<SessionId>,
    pub message: String,
    /// Why there is no small picture, when that was asked for (protocol 4,
    /// `agents-small-thumbnails`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<NoPicture>,
}

/// Why the core has no small picture of a copy that it keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoPicture {
    /// It is no image, or one that can't be drawn, whoever tries.
    Undrawable,
    /// The core couldn't try: the client may read the copy itself.
    Unavailable,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionInfo {
    pub session: SessionId,
    pub pid: u32,
    #[serde(default)]
    pub attached: bool,
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default)]
    pub policy: Policy,
    #[serde(default)]
    pub cols: u16,
    #[serde(default)]
    pub rows: u16,
    /// Empty from a core that predates keys.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub key: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    /// Unix seconds; 0 when unknown.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub started: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    /// An owner is set and no client is attached: the owner may still come
    /// back for the session. Always false while attached.
    #[serde(default, skip_serializing_if = "is_false")]
    pub owned: bool,
    /// Seconds since a client was last attached; 0 when attached or unknown.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub detached_secs: u64,
    /// The layout its last client detached it with ([`Detach::layout`]);
    /// none while attached.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<serde_json::Value>,
    /// Set for an agent session (protocol 4), which is listed with size 0×0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<AgentInfo>,
}

/// What the session list says about an agent session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentInfo {
    pub activity: AgentActivity,
    /// The name the agent gave in `initialize`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The conversation's title, when it has one, whatever the agent's
    /// state (OpenSpec change `agents-session-info`, decision 7).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// When the agent last said the conversation changed, as it sent it
    /// (ACP's `updatedAt`, an ISO 8601 time), when it has (OpenSpec change
    /// `agents-session-info`, decision 14). An older server sends none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
}

/// What an agent session is doing, in program status's names: `working`
/// while starting or in a turn, `blocked` on a permission request, `done`
/// after a turn that ended with `end_turn`, `idle` with no turn or after a
/// cancelled one, `error` when the agent or its turn stopped otherwise.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentActivity {
    Idle,
    Working,
    Blocked,
    Done,
    Error,
}

/// `SPAWN_AGENT` (protocol 4): an ACP agent run on plain pipes, with no
/// grid. The core refuses an empty `command`.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpawnAgent {
    pub req: RequestId,
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub cwd: Option<String>,
    /// The agent's complete environment; the server adds nothing.
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default)]
    pub policy: Policy,
    /// The client's name for what started the session (a profile).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    /// A conversation for the agent to continue instead of starting one;
    /// the session then runs in the conversation's `cwd`, which ACP ties
    /// the conversation to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation: Option<AgentConversation>,
    /// How the agent starts when no `conversation` is named: left out, a
    /// new conversation; `choose`, none until a client sends
    /// `AGENT_CHOOSE` (OpenSpec change `agents-session-list`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<SpawnStart>,
    /// Where the session keeps attached text on the agent's host, `~`
    /// expanded with the server's home there (OpenSpec change
    /// `agents-prompt-context`); left out, the server's cache directory's
    /// `attachments`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachments_dir: Option<String>,
    /// How many days kept text stays after the session ends; left out,
    /// 14. The server clamps it to 3650.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachments_keep_days: Option<u32>,
    /// Starting values for the agent's session options, which the server
    /// sets once the agent answers `session/new` and before it is ready
    /// (OpenSpec change `agents-option-defaults`): at most
    /// [`MAX_STARTING_OPTIONS`]. A conversation continued by resume or load
    /// gets none of them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<StartingOption>,
    /// Whether the agent is offered ACP's terminal methods, so the server
    /// runs commands for it on its host, as its user, with its environment
    /// (OpenSpec change `agents-client-terminals`). Left out, it isn't.
    #[serde(default, skip_serializing_if = "is_false")]
    pub terminals: bool,
    /// Whether `cwd` must be an absolute directory on the server's host
    /// (OpenSpec change `agents-directory-picker`): left out, one that isn't
    /// starts the agent in the home directory; set, the server refuses the
    /// start with an `ERROR` naming it.
    #[serde(default, skip_serializing_if = "is_false")]
    pub cwd_required: bool,
    /// Whether the agent is asked to predict the next prompt (OpenSpec
    /// change `agents-air-extensions`, decision 8). Left out, it is.
    #[serde(default, skip_serializing_if = "Suggestions::is_on")]
    pub suggestions: Suggestions,
    /// Whether the session runs in an agent process of its own, which no
    /// other session joins (OpenSpec change `agents-shared-process`,
    /// decision 15: the profile's `share_process = false`). Left out, the
    /// session joins a running agent process started the same way, or
    /// starts one others may join.
    #[serde(default, skip_serializing_if = "is_false")]
    pub alone: bool,
    /// How the profile says its agent is paid for (OpenSpec change
    /// `agents-billing-plan`, decision 2). Left out, the agent's own report
    /// of its login decides.
    #[serde(default, skip_serializing_if = "BillingSetting::is_auto")]
    pub billing: BillingSetting,
    /// Whether the agent is given Brindle's own MCP server, with which it
    /// sends files to the user (OpenSpec change `agents-mcp-server`,
    /// decision 15: the profile's `brindle_tools`). Left out, it is given
    /// none.
    #[serde(default, skip_serializing_if = "is_false")]
    pub tools: bool,
    /// The user's permission rules for the session (OpenSpec change
    /// `agents-permission-rules`, decision 8). Left out, it has none, and
    /// every request is a person's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rules: Option<Box<RulesForm>>,
    /// The rules start paused: the session continues a conversation whose
    /// rules were, a fork's or one that lost its session
    /// (`agents-permission-rules`, decision 8). The core pauses a fork whose
    /// source it knows to be paused whatever this says.
    #[serde(default, skip_serializing_if = "is_false")]
    pub rules_paused: bool,
}

debug_without_env_values!(SpawnAgent {
    req, command, args, cwd, policy, profile, conversation, start, attachments_dir, attachments_keep_days, options, terminals,
    cwd_required, suggestions, alone, billing, tools, rules, rules_paused,
});

/// How an agent profile says its agent is paid for (its `billing`;
/// `SPAWN_AGENT`'s and `AGENT_RESTART`'s `billing`; OpenSpec change
/// `agents-billing-plan`, decision 2). `auto` is left out, so a request
/// that doesn't say, or comes from a client that predates it, leaves it to
/// what the agent reports of its login.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BillingSetting {
    #[default]
    Auto,
    /// Under a subscription, whatever the agent reports.
    Subscription,
    /// Billed per use, whatever the agent reports.
    Api,
}

impl BillingSetting {
    /// Whether this is the value that encodes as nothing (`serde`'s
    /// `skip_serializing_if` wants a function).
    pub fn is_auto(&self) -> bool {
        matches!(self, Self::Auto)
    }
}

/// Whether an agent session keeps the agent's predicted next prompt
/// (`SPAWN_AGENT`'s, `AGENT_CHOOSE`'s and `AGENT_RESTART`'s
/// `suggestions`; OpenSpec change `agents-air-extensions`, decision 8):
/// with `off`, the server asks the agent not to predict and keeps no
/// prediction it sends anyway. `on` is left out, so a request that doesn't
/// say, or comes from a client that predates it, keeps predictions.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Suggestions {
    #[default]
    On,
    Off,
}

impl Suggestions {
    /// Whether this is the value that encodes as nothing (`serde`'s
    /// `skip_serializing_if` wants a function).
    pub fn is_on(&self) -> bool {
        matches!(self, Self::On)
    }
}

/// The most starting values one `SPAWN_AGENT` may carry (as many as a
/// session keeps options).
pub const MAX_STARTING_OPTIONS: usize = 32;

/// The longest starting option name or text, in bytes (as an option id).
pub const MAX_STARTING_TEXT: usize = 1024;

/// One of `SPAWN_AGENT`'s starting values: the option it names (by
/// category, id or name, which the server matches against what the agent
/// offers) and its value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartingOption {
    pub option: String,
    pub value: StartingValue,
}

/// A starting value as the profile wrote it: a text, matched against a
/// choice's value or name, or an on/off value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StartingValue {
    Text { text: String },
    Flag { on: bool },
}

/// `SPAWN_AGENT`'s `start`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpawnStart {
    /// Initialize the agent, then wait for a choice.
    Choose,
}

/// The `ERROR` text answering an `AGENT_LIST` whose agent doesn't offer a
/// list of conversations. A client tells this refusal apart by it (the
/// choosing screen then offers New conversation alone), so the core writes
/// exactly this.
pub const LIST_NOT_OFFERED: &str = "the agent can't list conversations";

/// `AGENT_LIST` (protocol 4): a page of the agent's earlier conversations
/// in the session's directory, after `cursor` (an earlier reply's `next`,
/// passed back unread), answered by `AGENT_CONVERSATIONS`. A `cursor` no
/// reply gave is refused with an `ERROR`, "the cursor isn't one this
/// session gave" (OpenSpec change `agents-bounds-no-silent-loss`, decision
/// 10).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentList {
    pub req: RequestId,
    pub session: SessionId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
    /// Asks for the archived conversations rather than the others, of an
    /// agent that serves its index (OpenSpec change
    /// `agents-air-session-management`, decision 8).
    #[serde(default, skip_serializing_if = "is_false")]
    pub archived: bool,
}

/// `AGENT_CHOOSE` (protocol 4): ends a choosing session's wait, continuing
/// the agent's conversation `conversation` in the session's directory, or
/// starting a new one when it is left out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentChoose {
    pub req: RequestId,
    pub session: SessionId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation: Option<String>,
    /// As [`SpawnAgent::suggestions`] says, for the conversation chosen.
    #[serde(default, skip_serializing_if = "Suggestions::is_on")]
    pub suggestions: Suggestions,
    /// The values the chosen conversation last had in the client, as
    /// [`AgentConversation::kept`] says; refused without a `conversation`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kept: Vec<KeptOption>,
}

/// `AGENT_CONVERSATIONS` (protocol 4): the answer to an `AGENT_LIST`, in the
/// agent's order, with `next` to ask for the page after it. `next` is
/// Brindle's own cursor, not the agent's (OpenSpec change
/// `agents-bounds-no-silent-loss`, decision 10): when the agent's page held
/// more conversations than one reply keeps, it asks for the rest of that
/// page, then the agent's next page. The client passes it back unread.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentConversations {
    pub req: RequestId,
    pub session: SessionId,
    #[serde(default)]
    pub conversations: Vec<ListedConversation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<String>,
    /// The agent serves its index (AIR's `sessionIndex`; OpenSpec change
    /// `agents-air-session-management`, decision 8): it lists archived
    /// conversations, and archives and renames them.
    #[serde(default, skip_serializing_if = "is_false")]
    pub index: bool,
}

/// One conversation of an `AGENT_CONVERSATIONS`: the agent's id for it, its
/// title, and when it was last active, as the agent's text; from an agent
/// that serves its index, whether it is archived, its state, and when it
/// was last prompted, as the agent's text (`agents-air-session-management`,
/// decision 8).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedConversation {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub archived: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<RowState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompted: Option<String>,
}

/// What a listed conversation is doing, as an agent's index says
/// (`agents-air-session-management`, decision 8): AIR's `running`, `idle`,
/// `requires_action`, `reviewing` and `error`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RowState {
    Running,
    Idle,
    NeedsInput,
    Reviewing,
    Failed,
}

/// An agent's conversation, as `SPAWN_AGENT` names one to continue: the ACP
/// session id the agent gave, and the directory it was started in.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentConversation {
    pub id: String,
    pub cwd: String,
    /// The option values the conversation last had in the client, which
    /// the server sets back once the agent answers the continue and before
    /// it is ready (OpenSpec change `agents-option-restore-fresh`): at most
    /// [`MAX_STARTING_OPTIONS`]. Left out, nothing is brought.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kept: Vec<KeptOption>,
}

/// The longest name of a [`KeptOption`]'s option or value, in bytes (as
/// the server bounds every held option's name).
pub const MAX_KEPT_NAME: usize = 256;

/// An option's value as a conversation last had it (OpenSpec changes
/// `agents-option-restore` and `agents-option-restore-fresh`): the option's
/// id and name, the exact value, and that value's name (a choice's name,
/// else `on` or `off`). Matched by id and exact value against what the
/// continuing agent offers. The id and value are at most
/// [`MAX_STARTING_TEXT`] bytes, the names at most [`MAX_KEPT_NAME`], with no
/// control characters, and the id isn't empty.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptOption {
    pub id: String,
    pub name: String,
    pub value: OptionValue,
    pub shown: String,
}

/// `AGENT_RESTART` (protocol 4): run the agent again for a session whose
/// agent ended, continuing its conversation. The core refuses an empty
/// `command`.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentRestart {
    pub req: RequestId,
    pub session: SessionId,
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    /// The agent's complete environment; the server adds nothing.
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// Whether the agent started again is offered the terminal methods,
    /// as [`SpawnAgent::terminals`] says.
    #[serde(default, skip_serializing_if = "is_false")]
    pub terminals: bool,
    /// As [`SpawnAgent::suggestions`] says, for the conversation continued.
    #[serde(default, skip_serializing_if = "Suggestions::is_on")]
    pub suggestions: Suggestions,
    /// As [`SpawnAgent::alone`] says, for the agent process the
    /// conversation continues in.
    #[serde(default, skip_serializing_if = "is_false")]
    pub alone: bool,
    /// As [`SpawnAgent::billing`] says, from here on.
    #[serde(default, skip_serializing_if = "BillingSetting::is_auto")]
    pub billing: BillingSetting,
    /// As [`SpawnAgent::tools`] says, for the agent started again.
    #[serde(default, skip_serializing_if = "is_false")]
    pub tools: bool,
}

debug_without_env_values!(AgentRestart { req, session, command, args, terminals, suggestions, alone, billing, tools });

/// `AGENT_LOGIN` (protocol 4): log the agent in with the login method whose
/// id is `method`, which the core runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentLogin {
    pub req: RequestId,
    pub session: SessionId,
    pub method: String,
}

/// `AGENT_SET_OPTION` (protocol 4, OpenSpec change `agents-commands`): set
/// the session option whose id is `option` to `value`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentSetOption {
    pub req: RequestId,
    pub session: SessionId,
    pub option: String,
    pub value: OptionValue,
}

/// `AGENT_SET_TITLE` (protocol 4, OpenSpec change `agents-session-info`):
/// give the session's conversation the title `title`, which the core
/// cleans as it cleans an agent's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentSetTitle {
    pub req: RequestId,
    pub session: SessionId,
    pub title: String,
}

/// `AGENT_DISMISS_PLAN` (protocol 4, OpenSpec change `agents-plans`): put
/// away the session's plan `plan`, or every plan it holds when `None`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentDismissPlan {
    pub req: RequestId,
    pub session: SessionId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
}

/// `AGENT_RETRY` (protocol 4, OpenSpec change `agents-air-extensions`,
/// decision 13): send user entry `entry`'s text and attachments again as a
/// new prompt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentRetry {
    pub req: RequestId,
    pub session: SessionId,
    pub entry: u64,
}

/// `AGENT_REPLY` (protocol 4, OpenSpec change `agents-form-elicitation`,
/// decision 7): the answer to waiting question `entry`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentReply {
    pub req: RequestId,
    pub session: SessionId,
    pub entry: u64,
    pub reply: Reply,
}

/// What an `AGENT_REPLY` answers: the values by field key, which the core
/// checks against the question's form, or the question skipped.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Reply {
    Submit { values: BTreeMap<String, serde_json::Value> },
    Skip,
}

/// `AGENT_CLEAR` (protocol 4, OpenSpec change `agents-clear-rename`,
/// decision 2): start a new conversation with the session's running agent,
/// sent only to a core whose `WELCOME` has `clear`. The rest is what
/// `AGENT_RESTART` carries, used only when the agent refuses a second
/// conversation and the core starts it again for the clear (decision 3's
/// fallback): the core keeps no agent's environment.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentClear {
    pub req: RequestId,
    pub session: SessionId,
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub terminals: bool,
    #[serde(default, skip_serializing_if = "Suggestions::is_on")]
    pub suggestions: Suggestions,
}

debug_without_env_values!(AgentClear { req, session, command, args, terminals, suggestions });

impl AgentClear {
    /// The `AGENT_RESTART` a refused second conversation starts the agent
    /// again with, `billing` and `tools` being the session's own: a clear
    /// changes neither how its agent is paid for nor whether it is given
    /// Brindle's MCP server.
    pub fn restart(&self, billing: BillingSetting, tools: bool) -> AgentRestart {
        AgentRestart {
            req: self.req,
            session: self.session,
            command: self.command.clone(),
            args: self.args.clone(),
            env: self.env.clone(),
            terminals: self.terminals,
            suggestions: self.suggestions,
            alone: false,
            billing,
            tools,
        }
    }
}

/// `AGENT_REWIND` (protocol 4, OpenSpec change
/// `agents-air-session-management`, decision 4): rewind the conversation to
/// before user entry `entry`, sent only to a core whose `WELCOME` has
/// `manage`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentRewind {
    pub req: RequestId,
    pub session: SessionId,
    pub entry: u64,
}

/// `AGENT_FORK` (protocol 4, `agents-air-session-management`, decision 5):
/// copy the conversation up to before user entry `entry`, or all of it
/// when `None`, as a new conversation; answered by `AGENT_FORKED`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentFork {
    pub req: RequestId,
    pub session: SessionId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<u64>,
}

/// `AGENT_FORKED` (protocol 4, `agents-air-session-management`, decision
/// 5): the answer to an `AGENT_FORK`, naming the new conversation for the
/// client to continue in a session of its own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentForked {
    pub req: RequestId,
    pub session: SessionId,
    pub conversation: AgentConversation,
}

/// `AGENT_ARCHIVE` (protocol 4, `agents-air-session-management`, decision
/// 6): archive listed conversation `conversation`, or unarchive it when
/// `archived` is false.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentArchive {
    pub req: RequestId,
    pub session: SessionId,
    pub conversation: String,
    pub archived: bool,
}

/// `AGENT_RENAME` (protocol 4, `agents-air-session-management`, decision
/// 7): give listed conversation `conversation` the title `title`, which the
/// core cleans as it cleans an agent's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentRename {
    pub req: RequestId,
    pub session: SessionId,
    pub conversation: String,
    pub title: String,
}

/// `AGENT_WATCH` (protocol 4, OpenSpec change `agents-air-background-work`,
/// decision 14): follow subagent thread `thread`'s conversation, or stop
/// following one when `None`; sent only to a core whose `WELCOME` has
/// `background`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentWatch {
    pub req: RequestId,
    pub session: SessionId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<u32>,
}

/// `AGENT_STOP_TASK` (protocol 4, `agents-air-background-work`, decision
/// 8): ask the agent to stop background task `task`, by the agent's id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentStopTask {
    pub req: RequestId,
    pub session: SessionId,
    pub task: String,
}

/// `AGENT_GOAL` (protocol 4, `agents-air-background-work`, decision 12):
/// ask the agent to pause, resume or clear its goal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentGoal {
    pub req: RequestId,
    pub session: SessionId,
    pub action: GoalAction,
}

/// What an `AGENT_GOAL` asks of the agent's goal. This crate's own, as the
/// transcript's `GoalAction` is `brindle-transcript`'s (`ports R1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GoalAction {
    Pause,
    Resume,
    Clear,
}

/// The value an `AGENT_SET_OPTION` sets: one of a select option's choices,
/// by its value, or a toggle's state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OptionValue {
    Choice { value: String },
    Toggle { on: bool },
}

/// `AGENT_FETCH` (protocol 4): the entries before entry `before`, up to
/// `max_bytes` of them (the core clamps it), answered by `AGENT_PAGE`s.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentFetch {
    pub req: RequestId,
    pub session: SessionId,
    pub before: u64,
    pub max_bytes: u32,
    /// The subagent thread whose entries are fetched, or the main
    /// conversation's when `None` (`agents-air-background-work`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<u32>,
}

/// `AGENT_PAGE` (protocol 4): one frame of an `AGENT_FETCH`'s or an
/// `AGENT_WATCH`'s answer, whole transcript events in order; the last frame
/// carries `last`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentPage {
    pub req: RequestId,
    pub session: SessionId,
    /// The subagent thread the events are of, or the main conversation
    /// when `None` (`agents-air-background-work`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<u32>,
    #[serde(default)]
    pub events: Vec<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last: Option<PageEnd>,
}

/// How a fetch's answer ends: whether older entries remain.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageEnd {
    pub more: bool,
}

impl AgentPage {
    /// Refuses events that aren't JSON objects.
    fn check(&self) -> io::Result<()> {
        match self.events.iter().position(|event| !event.is_object()) {
            None => Ok(()),
            Some(index) => Err(wire::invalid(format!(
                "AGENT_PAGE event {index} of session {} isn't a JSON object",
                self.session
            ))),
        }
    }
}

/// `AGENT_PROMPT` (protocol 4): plain text for the agent, sent now or
/// queued, with its attachments in order (OpenSpec change
/// `agents-prompt-context`; left out when there are none).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentPrompt {
    pub req: RequestId,
    pub session: SessionId,
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<PromptAttachment>,
}

impl AgentPrompt {
    /// A prompt of `text` alone.
    pub fn text(req: RequestId, session: SessionId, text: impl Into<String>) -> Self {
        Self {
            req,
            session,
            text: text.into(),
            attachments: Vec::new(),
        }
    }
}

/// One of an `AGENT_PROMPT`'s attachments: a file on the agent's host, by
/// its path as the user gave it, or a text or an image this connection
/// uploaded (`AGENT_UPLOAD_BEGIN` to `AGENT_UPLOAD_END`), by its `upload`
/// number; its kind is the one its begin stated.
///
/// `at` is its place in the prompt's text (OpenSpec change
/// `agents-prompt-paste-attachment`, decision 6): a byte offset into
/// [`AgentPrompt::text`], on a character's boundary and at most its length.
/// The agent gets the text before it, the attachment, then the text after;
/// two at one place go in the list's order. One without a place goes after
/// the text. The core refuses a prompt with a place that isn't in its text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PromptAttachment {
    Link {
        path: String,
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<u64>,
    },
    Upload {
        upload: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<u64>,
    },
}

/// What an upload says it is (OpenSpec change `agents-prompt-images`,
/// design decision 3): text, or one of the four image types. The core
/// checks the bytes agree. `brindle-transcript`'s `ImageType` names the
/// same four.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UploadKind {
    Text,
    Png,
    Jpeg,
    Gif,
    Webp,
}

/// `AGENT_UPLOAD_BEGIN` (protocol 4, OpenSpec change `agents-prompt-images`,
/// amending it before it shipped): an upload of `bytes` bytes of `kind`,
/// named `name`, starts as the connection's upload `upload`, a number the
/// client picks, unique on its connection, which a later `AGENT_PROMPT`
/// names. Checked before any data and answered `OK` or `ERROR`; one upload
/// at a time on a connection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentUploadBegin {
    pub req: RequestId,
    pub session: SessionId,
    pub upload: u64,
    pub kind: UploadKind,
    pub name: String,
    pub bytes: u64,
    /// Each piece is answered by an `AGENT_UPLOAD_GOT` (OpenSpec change
    /// `remotes-pace-transfers`); asked only of a core whose `WELCOME` has
    /// `paced`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub acks: bool,
}

/// The longest header of the binary attachment messages: `ATTACHMENT`'s
/// session, request, id, offset and total.
const PIECE_HEADER: usize = 4 + 4 * 8;

/// The most data one `AGENT_UPLOAD_CHUNK` or `ATTACHMENT` carries: what a
/// frame holds beside the longer header, so a piece of this size fits
/// either.
pub const MAX_PIECE: usize = crate::MAX_FRAME_PAYLOAD_SIZE - PIECE_HEADER;

/// `AGENT_UPLOAD_CHUNK` (protocol 4, `agents-prompt-images`): the upload's
/// next bytes, at most [`MAX_PIECE`], unanswered unless the begin asked
/// (`acks`). Binary: the session (`u32` BE), the upload (`u64` BE), then the
/// bytes. A piece that would pass the stated length ends the upload, which
/// its end then reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentUploadChunk {
    pub session: SessionId,
    pub upload: u64,
    pub data: Vec<u8>,
}

/// `AGENT_UPLOAD_GOT` (protocol 4, OpenSpec change
/// `remotes-pace-transfers`): the answer to one `AGENT_UPLOAD_CHUNK` of an
/// upload whose begin had `acks`. `got` is how many bytes of that upload
/// have reached the core so far, a failed upload's too. Binary: the session
/// (`u32` BE), then the upload and `got` (each `u64` BE), and nothing after.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgentUploadGot {
    pub session: SessionId,
    pub upload: u64,
    pub got: u64,
}

/// `AGENT_UPLOAD_END` (protocol 4, `agents-prompt-images`): `OK` when the
/// upload in progress got exactly its stated bytes of its kind, then kept
/// until a prompt takes it; any other end (short, past its length, of the
/// wrong type, not text, or of an upload already ended and untaken) is an
/// `ERROR`, and the upload's file is removed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentUploadEnd {
    pub req: RequestId,
    pub session: SessionId,
    pub upload: u64,
}

/// `AGENT_READ_ATTACHMENT` (protocol 4, `agents-prompt-context`, given its
/// offset by `agents-prompt-images`): a piece of what the session keeps as
/// attachment `id` (an id from a user entry's or the queue slot's
/// attachments), from byte `offset`, answered by `ATTACHMENT` or `ERROR`.
/// The client asks for the next piece when one arrives. `store` says which
/// of the session's two stores the id is of (`agents-sent-files`, decision
/// 5); only what the session's log names there is read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentReadAttachment {
    pub req: RequestId,
    pub session: SessionId,
    #[serde(default, skip_serializing_if = "KeptStore::is_attachments")]
    pub store: KeptStore,
    pub id: u64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub offset: u64,
    /// The most bytes wanted (OpenSpec change `remotes-pace-transfers`),
    /// never 0; left out, as many as a piece holds. Sent only to a core
    /// whose `WELCOME` has `paced`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length: Option<NonZeroU64>,
    /// The image small (OpenSpec change `agents-small-thumbnails`), as a PNG
    /// with no edge over this: of the store `sent` alone, and sent only to a
    /// core whose `WELCOME` has `small_pictures`. Left out, the copy itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub within: Option<PictureEdge>,
}

/// The longest edge of a small picture, in pixels: 16 to 512.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "u32", into = "u32")]
pub struct PictureEdge(u32);

impl PictureEdge {
    pub const LEAST: u32 = 16;
    pub const MOST: u32 = 512;

    /// None outside its bounds.
    pub const fn new(px: u32) -> Option<Self> {
        if px >= Self::LEAST && px <= Self::MOST { Some(Self(px)) } else { None }
    }

    pub const fn px(self) -> u32 {
        self.0
    }
}

impl TryFrom<u32> for PictureEdge {
    type Error = String;

    fn try_from(px: u32) -> Result<Self, Self::Error> {
        Self::new(px).ok_or_else(|| format!("a small picture's edge of {px} px, not {} to {}", Self::LEAST, Self::MOST))
    }
}

impl From<PictureEdge> for u32 {
    fn from(edge: PictureEdge) -> Self {
        edge.0
    }
}

impl AgentReadAttachment {
    fn decode(frame: &Frame) -> io::Result<Self> {
        let read: Self = wire::from_json("AGENT_READ_ATTACHMENT", frame)?;
        match (read.store, read.within) {
            (KeptStore::Attachments, Some(_)) => Err(wire::invalid("AGENT_READ_ATTACHMENT asks for a small picture of an attachment")),
            (KeptStore::Attachments, None) | (KeptStore::Sent, _) => Ok(read),
        }
    }

    /// The most bytes the answer holds: the length asked for, at most
    /// [`MAX_PIECE`].
    pub fn most(&self) -> u64 {
        self.length.map_or(MAX_PIECE as u64, |length| length.get().min(MAX_PIECE as u64))
    }
}

/// Which of an agent session's stores a read is of: the attachments of its
/// prompts, or the copies of the files its agent sent. Each numbers its own.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeptStore {
    #[default]
    Attachments,
    Sent,
}

impl KeptStore {
    fn is_attachments(&self) -> bool {
        match self {
            Self::Attachments => true,
            Self::Sent => false,
        }
    }
}

/// `ATTACHMENT` (protocol 4): the answer to an `AGENT_READ_ATTACHMENT`, at
/// most [`MAX_PIECE`] bytes of the kept file from `offset`, and how long
/// the whole is. Binary: the session (`u32` BE), then the request, the id,
/// the offset and the total (each `u64` BE), then the bytes. A piece past
/// the end is empty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttachmentPiece {
    pub req: RequestId,
    pub session: SessionId,
    pub id: u64,
    pub offset: u64,
    pub total: u64,
    pub data: Vec<u8>,
}

/// The `u64`s after a binary attachment message's session id, and the
/// bytes after them: `N` of them, or why not.
fn split_numbers<'a, const N: usize>(name: &str, rest: &'a [u8]) -> io::Result<([u64; N], &'a [u8])> {
    let mut numbers = [0; N];
    let mut rest = rest;
    for number in &mut numbers {
        let Some((head, tail)) = rest.split_first_chunk::<8>() else {
            return Err(wire::invalid(format!("{name} is too short for its {N} numbers")));
        };
        *number = u64::from_be_bytes(*head);
        rest = tail;
    }
    if rest.len() > MAX_PIECE {
        return Err(wire::invalid(format!("{name} carries {} bytes, over {MAX_PIECE}", rest.len())));
    }
    Ok((numbers, rest))
}

impl AgentUploadChunk {
    fn encode(&self) -> io::Result<Frame> {
        if self.data.len() > MAX_PIECE {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("an upload piece of {} bytes is over {MAX_PIECE}", self.data.len())));
        }
        let mut bytes = Vec::with_capacity(8 + self.data.len());
        bytes.extend_from_slice(&self.upload.to_be_bytes());
        bytes.extend_from_slice(&self.data);
        wire::session_bytes(MSG_AGENT_UPLOAD_CHUNK, self.session, &bytes)
    }

    fn decode(frame: &Frame) -> io::Result<Self> {
        let (session, rest) = wire::split_session("AGENT_UPLOAD_CHUNK", frame)?;
        let ([upload], data) = split_numbers::<1>("AGENT_UPLOAD_CHUNK", rest)?;
        Ok(Self { session, upload, data: data.to_vec() })
    }
}

impl AgentUploadGot {
    fn encode(&self) -> io::Result<Frame> {
        let bytes = [self.upload.to_be_bytes(), self.got.to_be_bytes()].concat();
        wire::session_bytes(MSG_AGENT_UPLOAD_GOT, self.session, &bytes)
    }

    fn decode(frame: &Frame) -> io::Result<Self> {
        let (session, rest) = wire::split_session("AGENT_UPLOAD_GOT", frame)?;
        let ([upload, got], after) = split_numbers::<2>("AGENT_UPLOAD_GOT", rest)?;
        if !after.is_empty() {
            return Err(wire::invalid(format!("AGENT_UPLOAD_GOT has {} bytes after its numbers", after.len())));
        }
        Ok(Self { session, upload, got })
    }
}

impl AttachmentPiece {
    fn encode(&self) -> io::Result<Frame> {
        if self.data.len() > MAX_PIECE {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("an attachment piece of {} bytes is over {MAX_PIECE}", self.data.len())));
        }
        if !piece_fits(self.offset, self.data.len(), self.total) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "an attachment piece past its total"));
        }
        let mut bytes = Vec::with_capacity(32 + self.data.len());
        for number in [self.req, self.id, self.offset, self.total] {
            bytes.extend_from_slice(&number.to_be_bytes());
        }
        bytes.extend_from_slice(&self.data);
        wire::session_bytes(MSG_ATTACHMENT, self.session, &bytes)
    }

    fn decode(frame: &Frame) -> io::Result<Self> {
        let (session, rest) = wire::split_session("ATTACHMENT", frame)?;
        let ([req, id, offset, total], data) = split_numbers::<4>("ATTACHMENT", rest)?;
        if !piece_fits(offset, data.len(), total) {
            return Err(wire::invalid(format!(
                "ATTACHMENT carries {} bytes from {offset}, past its total of {total}",
                data.len()
            )));
        }
        Ok(Self { req, session, id, offset, total, data: data.to_vec() })
    }
}

/// Whether a piece of `len` bytes from `offset` lies within a file of
/// `total` bytes: an empty one always does (the end, or past it).
fn piece_fits(offset: u64, len: usize, total: u64) -> bool {
    len == 0 || offset.checked_add(len as u64).is_some_and(|end| end <= total)
}

/// The longest query an `AGENT_FIND_FILES` carries, in bytes of UTF-8; the
/// core refuses a longer one.
pub const MAX_FIND_QUERY: usize = 256;

/// The most paths an `AGENT_FILES` holds.
pub const MAX_FOUND: usize = 50;

/// The longest path an `AGENT_FILES` holds, in bytes (`brindle-transcript`'s
/// `MAX_PATH`); the core leaves out a longer one.
pub const MAX_FOUND_PATH: usize = 4 * 1024;

/// The most an `AGENT_FILES` takes beside its paths, escaped: its numbers,
/// field names, its query escaped to at most six times its bytes, and each
/// path's quotes and comma.
const FILES_ENVELOPE: usize = 6 * MAX_FIND_QUERY + 4 * MAX_FOUND + 512;

const _: () = assert!(2 * MAX_FOUND * MAX_FOUND_PATH + FILES_ENVELOPE <= crate::MAX_FRAME_PAYLOAD_SIZE);

/// `AGENT_FIND_FILES` (protocol 4, OpenSpec change `agents-file-mentions`):
/// the files under the agent session's working directory whose paths match
/// `query`, answered by `AGENT_FILES` or `ERROR`. Sent only to a core whose
/// `WELCOME` has `find_files`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentFindFiles {
    pub req: RequestId,
    pub session: SessionId,
    #[serde(default)]
    pub query: String,
}

/// `AGENT_FILES` (protocol 4, `agents-file-mentions`): the answer to an
/// `AGENT_FIND_FILES`, its query as the core read it and at most
/// [`MAX_FOUND`] paths, relative to the session's working directory with
/// `/` between names, best first; `partial` when a bound stopped the walk
/// before it saw the whole tree.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentFiles {
    pub req: RequestId,
    pub session: SessionId,
    #[serde(default)]
    pub query: String,
    #[serde(default)]
    pub paths: Vec<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub partial: bool,
}

/// The most paths a `FIND_DIRS` checks.
pub const MAX_DIR_CHECKS: usize = 32;

/// The longest path a `FIND_DIRS` or `DIRS` holds, in bytes; the core
/// refuses a longer one in a request and leaves a longer name out.
pub const MAX_DIR_PATH: usize = 4 * 1024;

/// The most folder names a `DIRS` completion holds.
pub const MAX_DIR_NAMES: usize = 50;

/// The most a `DIRS` takes beside its paths and names, escaped.
const DIRS_ENVELOPE: usize = 512;

const _: () = assert!(
    2 * (MAX_DIR_CHECKS + 2 + MAX_DIR_NAMES) * MAX_DIR_PATH + DIRS_ENVELOPE <= crate::MAX_FRAME_PAYLOAD_SIZE
);

/// `FIND_DIRS` (protocol 4, OpenSpec change `agents-directory-picker`):
/// which of `check` are directories on the core's host, and the folders
/// `complete` completes to, answered by `DIRS` or `ERROR`. Sent only to a
/// core whose `WELCOME` has `find_dirs`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FindDirs {
    pub req: RequestId,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub check: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub complete: Option<String>,
}

/// `DIRS` (protocol 4, `agents-directory-picker`): the answer to a
/// `FIND_DIRS`: `checked` has one entry per `check`, in order, the absolute
/// directory it names or none.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dirs {
    pub req: RequestId,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checked: Vec<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub complete: Option<DirCompletion>,
}

/// The folders a typed path completes to (`DIRS.complete`): `path` as the
/// core read it, `dir` the absolute directory it names if it is one, and
/// `names` the folders of its parent (its own when it ends in a separator)
/// that start with its last part, at most [`MAX_DIR_NAMES`], sorted without
/// regard to case; `partial` when a bound stopped the read.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DirCompletion {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dir: Option<String>,
    #[serde(default)]
    pub names: Vec<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub partial: bool,
}

/// The most rows a `USAGE_LEDGER` holds; past it, `more` sums the rest.
pub const MAX_USAGE_ROWS: usize = 2048;

/// The most conversations a `USAGE_LEDGER` lists; past it,
/// `more_conversations` counts the rest.
pub const MAX_USAGE_CONVERSATIONS: usize = 50;

/// `USAGE` (protocol 4, OpenSpec change `agents-usage-ledger`, decision
/// 11): the ledger's totals since UTC day `since` (days since 1970-01-01),
/// or for all time without it, answered by `USAGE_LEDGER` or `ERROR`. Sent
/// only to a core whose `WELCOME` has `usage`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    pub req: RequestId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<u32>,
    /// The last UTC day of the span, included (OpenSpec change
    /// `agents-billing-plan`, decision 4); left out, today.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<u32>,
    /// Whether to list the conversations active in the span
    /// (`agents-billing-plan`, decision 5).
    #[serde(default, skip_serializing_if = "is_false")]
    pub conversations: bool,
}

/// `USAGE_LEDGER` (protocol 4, `agents-usage-ledger`): the answer to a
/// `USAGE`. `rows` are sorted by profile, agent and model, at most
/// [`MAX_USAGE_ROWS`]; `more` counts and sums the rows left out, so the sum
/// stays whole. `kept_aside` names the file an unreadable ledger was kept
/// under, and `unsaved` says why the ledger couldn't be saved. `listed`,
/// `more_conversations` and `plans` are `agents-billing-plan`'s.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageLedger {
    pub req: RequestId,
    #[serde(default)]
    pub rows: Vec<UsageRow>,
    #[serde(default)]
    pub limits: Vec<UsageLimits>,
    /// How many conversations the ledger counted.
    #[serde(default)]
    pub conversations: u32,
    /// Boxed, so `ToClient` stays small.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub more: Option<Box<UsageMore>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kept_aside: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unsaved: Option<String>,
    /// The conversations active in the span, the last active first, at most
    /// [`MAX_USAGE_CONVERSATIONS`]: there, maybe empty, when the `USAGE`
    /// asked for them, and left out otherwise, as by a core that doesn't
    /// know `until` and `conversations`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listed: Option<Vec<UsageConversation>>,
    /// How many conversations of the span `listed` left out.
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub more_conversations: u32,
    /// How each profile's agent was last paid for, sorted by profile and
    /// agent.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub plans: Vec<UsagePlan>,
}

/// A conversation in a `USAGE_LEDGER` (`agents-billing-plan`, decision 5):
/// `session` the id its agent gave it, `title` its own title, `model` the
/// one most of its tokens went to, `first_day` and `last_day` the UTC days
/// it first and last reported, and `figures` its whole totals, whatever the
/// span.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageConversation {
    #[serde(default)]
    pub agent: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub session: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub first_day: u32,
    pub last_day: u32,
    #[serde(default)]
    pub figures: UsageFigures,
}

/// How a profile's agent was last paid for (`agents-billing-plan`, decision
/// 7): what a cost it reported then counted as, and the label and plan of
/// the login it reported (`Claude Max`, `max`), at `reported_at` in unix
/// seconds. Never the account's email, organization or user name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsagePlan {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    #[serde(default)]
    pub agent: String,
    pub billing: UsageBilling,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
    pub reported_at: u64,
}

/// How a cost is paid for: per use, under a subscription (the amount is
/// what the use would cost at list prices), or not known.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UsageBilling {
    Billed,
    Subscription,
    Unknown,
}

/// One profile's agent and model in a `USAGE_LEDGER`: `profile` as the
/// client named it when the conversation started, `agent` the agent's
/// name (`agentInfo.name`, empty when it sent none) and `title` its
/// display name, and `model` the model the figures name.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageRow {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    #[serde(default)]
    pub agent: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default)]
    pub figures: UsageFigures,
}

/// The rows a `USAGE_LEDGER` left out: how many, and their figures summed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageMore {
    pub rows: u32,
    #[serde(default)]
    pub figures: UsageFigures,
}

/// The figures of a ledger row, each left out when no agent reported it
/// (absent is not zero). AI credits are Copilot's nano-AIU, premium
/// requests thousandths, and a cost one whole nano amount per currency,
/// never summed across them, nor across how it was paid for (OpenSpec
/// change `agents-billing-plan`, decision 3): `billed` per use,
/// `subscription` at list prices, and `cost` when that isn't known.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageFigures {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_read: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_write: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requests: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turns: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credits_nano: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub premium_milli: Option<u64>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub cost: BTreeMap<String, u64>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub billed: BTreeMap<String, u64>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub subscription: BTreeMap<String, u64>,
}

/// The last limits a profile's agent reported, as it sent them: `source`
/// says whose shape `value` has (`claude` for Claude's `_claude/rateLimit`,
/// `codex` for Codex's `rate_limits`), and `reported_at` is when, in unix
/// seconds. The ledger never computes a share, a reset or a balance.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageLimits {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    #[serde(default)]
    pub agent: String,
    pub source: String,
    pub reported_at: u64,
    /// Null, and left out, for an entry with only a failure (OpenSpec
    /// change `agents-usage-antigravity`).
    #[serde(default, skip_serializing_if = "serde_json::Value::is_null")]
    pub value: serde_json::Value,
    /// Why and when the last read of the profile's limits failed
    /// (`agents-usage-antigravity`, decision 5): beside the last kept
    /// `value`, or alone when no read succeeded. Left out when none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed: Option<LimitsFailure>,
}

/// A failed read of a profile's limits: when, in unix seconds, and why,
/// as the reader said it (Antigravity's own `Error:` line, or that the
/// program wasn't found, took too long, or printed what couldn't be read).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LimitsFailure {
    pub at: u64,
    pub reason: String,
}

/// The most [`QuotaReader`]s a `QUOTA_READ` names that the core reads; the
/// rest are left out.
pub const MAX_QUOTA_READERS: usize = 16;

/// `QUOTA_READ` (protocol 4, OpenSpec change `agents-quota-status`,
/// decision 7): fresh limits, answered by `QUOTA`. The core asks each of
/// its agent processes that offers quota and wasn't asked or heard from in
/// the last minute, and answers once each asked one has answered, or after
/// 4 seconds. Sessionless, as `USAGE`; sent only to a core whose `WELCOME`
/// has `quota`. `session` and `readers` (OpenSpec change
/// `agents-usage-antigravity`, decision 7) name Antigravity's limits to
/// read too, each left out when unset.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuotaRead {
    pub req: RequestId,
    /// An agent session whose agent's limits to read: a zone's ask.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<SessionId>,
    /// Agent profiles whose limits to read, running or not: the Usage
    /// section's ask. At most [`MAX_QUOTA_READERS`] are read.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub readers: Vec<QuotaReader>,
}

/// An agent profile whose limits a `QUOTA_READ` asks for: its name, its
/// program as configured, and the environment the client starts it with
/// (sorted). The core reads only a program [`names_agy`] says is
/// Antigravity's.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuotaReader {
    pub profile: String,
    pub program: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
}

debug_without_env_values!(QuotaReader { profile, program });

/// Whether `program` is Antigravity's CLI, whose limits `agy usage` reads
/// (OpenSpec change `agents-usage-antigravity`, decision 1): its file name,
/// case aside and with `.exe` or `.cmd` dropped, is `agy`. The client
/// names only such profiles in `readers`, and the core checks again, so a
/// client never makes the core run another program this way. Pure.
pub fn names_agy(program: &str) -> bool {
    let name = program.rsplit(['/', '\\']).next().unwrap_or(program).to_ascii_lowercase();
    let stem = name.strip_suffix(".exe").or_else(|| name.strip_suffix(".cmd")).unwrap_or(&name);
    stem == "agy"
}

/// `QUOTA` (protocol 4, `agents-quota-status`): the answer to a
/// `QUOTA_READ`, the limits the ledger then keeps, the same entries
/// `USAGE_LEDGER`'s `limits` carries and within its budget. A quota
/// snapshot's entry has `source` `quota`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Quota {
    pub req: RequestId,
    #[serde(default)]
    pub limits: Vec<UsageLimits>,
}

/// The longest text a `GIT`'s state holds (a branch, an upstream, a
/// commit, a path), in bytes; the core cuts a longer one at a character's
/// end.
pub const MAX_GIT_TEXT: usize = MAX_DIR_PATH;

/// The longest message a `GIT`'s `refused` state holds, in bytes; the core
/// cuts a longer one at a character's end.
pub const MAX_GIT_MESSAGE: usize = 4 * 1024;

/// The most a `GIT` takes beside its texts, escaped: its numbers, field
/// names and tags.
const GIT_ENVELOPE: usize = 1024;

// The largest `GIT`: its directory and, in a repository, its top level,
// prefix, branch, commit twice, upstream and worktree's three texts, each
// escaped to at most six times its bytes; a refusal's message is smaller.
const _: () = assert!(6 * 10 * MAX_GIT_TEXT + GIT_ENVELOPE <= crate::MAX_FRAME_PAYLOAD_SIZE);
const _: () = assert!(MAX_GIT_MESSAGE <= 9 * MAX_GIT_TEXT);

/// `GIT_STATUS` (protocol 4, OpenSpec change `agents-git-status`, decision
/// 4): the git state of absolute directory `dir` on the core's host,
/// answered by `GIT` or `ERROR`, and a watch of it: each later read's `GIT`
/// comes too. Sessionless; sent only to a core whose `WELCOME` has `git`.
/// `command` is the program and leading arguments the directory's reads
/// run ([`check_git_command`]), [`DEFAULT_GIT_COMMAND`] when absent.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitStatus {
    pub req: RequestId,
    pub dir: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<Vec<String>>,
}

/// The command a git read runs when `GIT_STATUS` names none: `git`, found
/// on the core's `PATH`.
pub const DEFAULT_GIT_COMMAND: &str = "git";

/// The most words a `GIT_STATUS`'s `command` has, its program included.
pub const MAX_GIT_COMMAND_WORDS: usize = 16;

// The largest `GIT_STATUS`: its directory and its command's words, each
// escaped to at most six times its bytes.
const _: () = assert!(6 * (1 + MAX_GIT_COMMAND_WORDS) * MAX_DIR_PATH + GIT_ENVELOPE <= crate::MAX_FRAME_PAYLOAD_SIZE);

/// Why `command`, a git read's program and leading arguments (the
/// `GIT_STATUS` field and Brindle's `[agent] git_command`), is refused, or
/// `Ok`: it has a program, at most [`MAX_GIT_COMMAND_WORDS`] words, none
/// over [`MAX_DIR_PATH`] bytes and none holding a NUL (which no program's
/// argument can), and its program is a bare name looked up on `PATH` or an
/// absolute path, never a relative one with a separator in it. Pure; the client checks it when it reads its config and
/// the core again, the field coming from outside the process.
pub fn check_git_command(command: &[String]) -> Result<(), String> {
    let Some(program) = command.first() else {
        return Err("a git command names its program first, and this one is empty".into());
    };
    if program.is_empty() {
        return Err("a git command's program is an empty string".into());
    }
    if program_is_relative_path(program) {
        return Err(format!("a git command's program {program:?} is a relative path; name a program on PATH or give an absolute path"));
    }
    if command.len() > MAX_GIT_COMMAND_WORDS {
        return Err(format!("a git command has at most {MAX_GIT_COMMAND_WORDS} words, not {}", command.len()));
    }
    if let Some(long) = command.iter().find(|word| word.len() > MAX_DIR_PATH) {
        return Err(format!("a git command's word is at most {MAX_DIR_PATH} bytes, not {}", long.len()));
    }
    if command.iter().any(|word| word.contains('\0')) {
        return Err("a git command's word holds a NUL".into());
    }
    Ok(())
}

/// Whether `program` is a path that isn't absolute (`./git`, `bin/git`,
/// `C:git`): it has a separator (`/` or `\`, the value possibly being
/// checked for a Windows host) or a drive prefix, and isn't led by `/`, `\\`
/// or a drive and separator. A Unix child resolves such a path against the
/// read's repository, a Windows one against the core's directory, so it
/// would name a different file on each. A bare name (looked up on `PATH`)
/// is not one. A string rule, since `std::path::Path` reads a Windows path
/// by the host it runs on.
fn program_is_relative_path(program: &str) -> bool {
    let bytes = program.as_bytes();
    let drive = bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
    let absolute = program.starts_with('/')
        || program.starts_with("\\\\")
        || (drive && bytes.len() >= 3 && matches!(bytes[2], b'/' | b'\\'));
    !absolute && (drive || program.contains(['/', '\\']))
}

/// `GIT` (protocol 4, `agents-git-status`): a read of directory `dir`
/// ended with `state`. `req` is the asker's, only in the copy to a client
/// whose `GIT_STATUS` this read answers; a read the agent's work brought is
/// pushed to every watcher without one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Git {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub req: Option<RequestId>,
    pub dir: String,
    pub state: GitState,
}

/// What a read of a directory's git state came to (`types R1`), tagged
/// `kind` on the wire; an unknown `kind` is refused.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum GitState {
    /// The directory is in a repository (boxed, so a `GIT` keeps
    /// `ToClient` small; the wire is the same).
    Repo(Box<GitRepo>),
    /// Git says the directory is in no repository.
    NotARepo,
    /// `git` can't be started on the host (not installed, or not on the
    /// core's `PATH`).
    NoGit,
    /// Git refused the directory, with its message (such as a repository
    /// owned by another user), or printed what couldn't be read.
    Refused { message: String },
    /// `git status` ran past its time even without untracked files.
    TimedOut,
}

/// A repository's state as one read saw it. A field left out wasn't read:
/// `oid` for an unborn branch, `top` and `prefix` when `rev-parse` failed,
/// `untracked` when the status was read without untracked files, `lines`
/// when the diff failed or the branch is unborn.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitRepo {
    pub head: Head,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oid: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upstream: Option<Upstream>,
    /// Set only for a linked worktree.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree: Option<Worktree>,
    /// The top-level directory, absolute, as git resolves it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top: Option<String>,
    /// The directory below `top`, `/` between names; empty at the top
    /// level itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefix: Option<String>,
    #[serde(default)]
    pub staged: u32,
    #[serde(default)]
    pub unstaged: u32,
    #[serde(default)]
    pub conflicted: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub untracked: Option<u32>,
    /// The changed files, each once: the status's entries, so a file both
    /// staged and changed again counts once (untracked files only when
    /// `untracked` was counted).
    #[serde(default)]
    pub changed: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lines: Option<GitLines>,
    /// The status ran past the output the core reads: the counts are of
    /// what it read.
    #[serde(default, skip_serializing_if = "is_false")]
    pub partial: bool,
}

/// What `HEAD` is, tagged `kind`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Head {
    /// On branch `name`.
    Branch { name: String },
    /// At commit `oid`, on no branch.
    Detached { oid: String },
    /// On branch `name`, which has no commit yet.
    Unborn { name: String },
}

/// The branch's upstream: its name, the commits ahead of and behind it,
/// and whether it is gone (the branch names one its remote no longer has).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Upstream {
    pub name: String,
    #[serde(default)]
    pub ahead: u32,
    #[serde(default)]
    pub behind: u32,
    #[serde(default, skip_serializing_if = "is_false")]
    pub gone: bool,
}

/// A linked worktree: its name (under the main repository's `worktrees/`),
/// its path, and the main worktree's path.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Worktree {
    pub name: String,
    pub path: String,
    pub main: String,
}

/// Lines added and removed against `HEAD`, staged and unstaged together.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitLines {
    pub added: u32,
    pub removed: u32,
}

/// `AGENT_PERMISSION` (protocol 4): the answer to the permission request in
/// entry `entry`, the option chosen, or none to answer it cancelled.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentPermission {
    pub req: RequestId,
    pub session: SessionId,
    pub entry: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub option: Option<String>,
    /// The subagent thread whose log holds the request, or the main
    /// conversation when `None` (`agents-air-background-work`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<u32>,
}

/// A request about an agent session with nothing but its ids:
/// `AGENT_UNQUEUE`, `AGENT_RESEND` and `AGENT_SEND_NOW` (protocol 4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentRequest {
    pub req: RequestId,
    pub session: SessionId,
}

/// `AGENT_REMOTE` (protocol 4, `agents-remote-control`, decision 5): ask
/// the agent to turn its Remote Control on, or off.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentRemote {
    pub req: RequestId,
    pub session: SessionId,
    pub on: bool,
}

/// `AGENT_RULES` (protocol 4, `agents-permission-rules`, decision 8):
/// `rules` replace all the rules of a session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentRules {
    pub req: RequestId,
    /// The session, which the client has attached; left out, every agent
    /// session of `profile` that no client has.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<SessionId>,
    /// The client's name for what started it, as [`SpawnAgent::profile`].
    pub profile: String,
    pub rules: RulesForm,
}

/// `AGENT_RULES_PAUSE` (protocol 4, `agents-permission-rules`, decision 8):
/// no rule of the session decides anything while they are paused.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentRulesPause {
    pub req: RequestId,
    pub session: SessionId,
    pub paused: bool,
}

/// `AGENT_RULE_TRY` (protocol 4, `agents-permission-rules`, decision 8): what
/// a rule could say to allow the permission request in entry `entry`, and
/// whether the filter `when` would.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentRuleTry {
    pub req: RequestId,
    pub session: SessionId,
    pub entry: u64,
    /// The subagent thread whose log holds the request, or the main
    /// conversation when `None`, as [`AgentPermission::thread`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<String>,
}

/// `AGENT_RULE_TRIED` (protocol 4, `agents-permission-rules`, decision 8): the
/// answer to `AGENT_RULE_TRY` `req`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentRuleTried {
    pub req: RequestId,
    pub session: SessionId,
    #[serde(flatten)]
    pub tried: RuleTried,
}

/// `TRANSCRIPT` (protocol 4): a session's transcript events, each a JSON
/// object `brindle-transcript` gives meaning to.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Transcript {
    pub session: SessionId,
    /// The subagent thread the events are of, or the main conversation
    /// when `None` (`agents-air-background-work`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<u32>,
    #[serde(default)]
    pub events: Vec<serde_json::Value>,
}

impl Transcript {
    /// Refuses events that aren't JSON objects.
    fn check(&self) -> io::Result<()> {
        match self.events.iter().position(|event| !event.is_object()) {
            None => Ok(()),
            Some(index) => Err(wire::invalid(format!(
                "TRANSCRIPT event {index} of session {} isn't a JSON object",
                self.session
            ))),
        }
    }
}

/// The most a `TRANSCRIPT` takes around its events:
/// `{"session":4294967295,"thread":4294967295,"events":[]}`, the longest
/// ids' (a subagent thread's, `agents-air-background-work`); each event
/// after the first adds a comma.
pub const TRANSCRIPT_ENVELOPE: usize = 54;

/// The most an `AGENT_PAGE` takes around its events:
/// `{"req":18446744073709551615,"session":4294967295,"thread":4294967295,
/// "events":[],"last":{"more":false}}`, the longest ids'. No smaller than
/// [`TRANSCRIPT_ENVELOPE`], so an event that fits a page fits a
/// `TRANSCRIPT` (`acp::limits` I1 in `brindle-remote-agent`).
pub const AGENT_PAGE_ENVELOPE: usize = 103;

/// The `TRANSCRIPT` messages that carry `events` for `session` in order,
/// each holding whole events and fitting one frame. An event that can't fit
/// a frame on its own is an `InvalidInput` error, as is one that isn't a
/// JSON object; the core's reducer keeps every event within
/// `brindle_transcript::MAX_EVENT`, which fits (`acp::limits` I1).
pub fn pack_transcript(
    session: SessionId,
    events: Vec<serde_json::Value>,
) -> io::Result<Vec<Transcript>> {
    Ok(pack_events(session, events, TRANSCRIPT_ENVELOPE)?
        .into_iter()
        .map(|events| Transcript { session, thread: None, events })
        .collect())
}

/// The `AGENT_PAGE` messages that answer fetch `req` with `events` for
/// `session` in order: whole events per frame, `last` on the final one,
/// and one frame with no events for an empty page. Refused as
/// [`pack_transcript`] refuses.
pub fn pack_page(
    req: RequestId,
    session: SessionId,
    events: Vec<serde_json::Value>,
    more: bool,
) -> io::Result<Vec<AgentPage>> {
    let mut pages: Vec<AgentPage> = pack_events(session, events, AGENT_PAGE_ENVELOPE)?
        .into_iter()
        .map(|events| AgentPage {
            req,
            session,
            thread: None,
            events,
            last: None,
        })
        .collect();
    if pages.is_empty() {
        pages.push(AgentPage {
            req,
            session,
            thread: None,
            events: Vec::new(),
            last: None,
        });
    }
    if let Some(page) = pages.last_mut() {
        page.last = Some(PageEnd { more });
    }
    Ok(pages)
}

/// `events` cut into groups of whole events that each fit a frame with an
/// `envelope` of that many bytes around them. One event too large for a
/// frame alone is an error; the server's reducer keeps every event within
/// `brindle_transcript::MAX_EVENT`, which leaves at least
/// [`AGENT_PAGE_ENVELOPE`] (the server's `acp::limits`, invariant I1).
fn pack_events(
    session: SessionId,
    events: Vec<serde_json::Value>,
    envelope: usize,
) -> io::Result<Vec<Vec<serde_json::Value>>> {
    let mut lens = Vec::with_capacity(events.len());
    for (index, event) in events.iter().enumerate() {
        if !event.is_object() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("transcript event {index} of session {session} isn't a JSON object"),
            ));
        }
        lens.push(serde_json::to_vec(event).map_or(usize::MAX, |bytes| bytes.len()));
    }
    let groups = group_events(session, &lens, envelope)?;
    let mut events = events.into_iter();
    Ok(groups
        .into_iter()
        .map(|group| events.by_ref().take(group.len()).collect())
        .collect())
}

/// The groups of consecutive events, by index, whose encoded lengths
/// `lens` fit a frame each with an `envelope` around them and a comma
/// between two: what [`pack_events`] and the packers of encoded events
/// share. One event too large for a frame alone is an `InvalidInput`
/// error naming it.
fn group_events(
    session: SessionId,
    lens: &[usize],
    envelope: usize,
) -> io::Result<Vec<std::ops::Range<usize>>> {
    let mut groups = Vec::new();
    let mut start = 0;
    let mut size = envelope;
    for (index, &len) in lens.iter().enumerate() {
        if envelope.saturating_add(len) > crate::MAX_FRAME_PAYLOAD_SIZE {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "transcript event {index} of session {session} is {len} bytes, past a frame's {}",
                    crate::MAX_FRAME_PAYLOAD_SIZE
                ),
            ));
        }
        if index > start && size + 1 + len > crate::MAX_FRAME_PAYLOAD_SIZE {
            groups.push(start..index);
            start = index;
            size = envelope;
        }
        size += len + usize::from(index > start);
    }
    if start < lens.len() {
        groups.push(start..lens.len());
    }
    Ok(groups)
}

/// The bytes of one encoded JSON object, a transcript event the server
/// encoded once (OpenSpec change `agents-checkpoint-deltas`, decision 9):
/// packed into frames as they are, never read again here. Only its first
/// and last bytes are checked; what is between is its encoder's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsonObject(Vec<u8>);

/// Bytes [`JsonObject::new`] refused: they don't start with `{` and end
/// with `}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotAnObject;

impl fmt::Display for NotAnObject {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the encoded event isn't a JSON object")
    }
}

impl JsonObject {
    pub fn new(bytes: Vec<u8>) -> Result<Self, NotAnObject> {
        match (bytes.first(), bytes.last()) {
            (Some(b'{'), Some(b'}')) if bytes.len() >= 2 => Ok(Self(bytes)),
            _ => Err(NotAnObject),
        }
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

/// The `TRANSCRIPT` frames [`pack_transcript`] would make for the events
/// `events` encode, from their bytes: the same grouping and the same
/// payload, `{"session":N,"events":[…]}`, refused as it refuses. A
/// subagent `thread`'s carry it after the session, as [`Transcript`]
/// encodes it (`agents-air-background-work`).
pub fn transcript_frames(
    session: SessionId,
    thread: Option<u32>,
    events: &[JsonObject],
) -> io::Result<Vec<Frame>> {
    let lens: Vec<usize> = events.iter().map(JsonObject::len).collect();
    let head = format!("{{\"session\":{session}{},\"events\":[", thread_field(thread));
    group_events(session, &lens, TRANSCRIPT_ENVELOPE)?
        .into_iter()
        .map(|group| frame_of(MSG_TRANSCRIPT, &head, &events[group], "]}"))
        .collect()
}

/// The `AGENT_PAGE` frames [`pack_page`] would make for fetch `req`'s
/// events `events`, from their bytes: `last` on the final one, and one
/// frame with no events for an empty page. A subagent `thread`'s carry it
/// after the session, as [`AgentPage`] encodes it, for a thread's fetch
/// and a watch's answer (`agents-air-background-work`).
pub fn page_frames(
    req: RequestId,
    session: SessionId,
    thread: Option<u32>,
    events: &[JsonObject],
    more: bool,
) -> io::Result<Vec<Frame>> {
    let lens: Vec<usize> = events.iter().map(JsonObject::len).collect();
    let mut groups = group_events(session, &lens, AGENT_PAGE_ENVELOPE)?;
    if groups.is_empty() {
        groups.push(0..0);
    }
    let last = groups.len() - 1;
    let head = format!("{{\"req\":{req},\"session\":{session}{},\"events\":[", thread_field(thread));
    groups
        .into_iter()
        .enumerate()
        .map(|(index, group)| {
            let tail = if index == last {
                format!("],\"last\":{{\"more\":{more}}}}}")
            } else {
                "]}".to_owned()
            };
            frame_of(MSG_AGENT_PAGE, &head, &events[group], &tail)
        })
        .collect()
}

/// A frame's `,"thread":N` for a subagent thread, nothing for the main
/// conversation, as `skip_serializing_if` leaves it out.
fn thread_field(thread: Option<u32>) -> String {
    thread.map(|thread| format!(",\"thread\":{thread}")).unwrap_or_default()
}

/// A frame of `msg_type` whose payload is `head`, the objects joined by
/// commas, then `tail`.
fn frame_of(msg_type: u8, head: &str, objects: &[JsonObject], tail: &str) -> io::Result<Frame> {
    let len = head.len() + tail.len() + objects.iter().map(|o| o.len() + 1).sum::<usize>();
    let mut payload = Vec::with_capacity(len);
    payload.extend_from_slice(head.as_bytes());
    for (index, object) in objects.iter().enumerate() {
        if index > 0 {
            payload.push(b',');
        }
        payload.extend_from_slice(object.as_bytes());
    }
    payload.extend_from_slice(tail.as_bytes());
    Frame::new(msg_type, payload)
}

fn is_zero(value: &u64) -> bool {
    *value == 0
}

fn is_zero_u32(value: &u32) -> bool {
    *value == 0
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// The foreground program of a session and its working directory (protocol 2).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Process {
    pub session: SessionId,
    /// The foreground process's name (`comm`); `None` when unknown.
    #[serde(default)]
    pub name: Option<String>,
    /// The foreground process's working directory; `None` when unknown.
    #[serde(default)]
    pub cwd: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sessions {
    pub req: RequestId,
    #[serde(default)]
    pub sessions: Vec<SessionInfo>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HolderStatus {
    pub pid: u32,
    #[serde(default)]
    pub build: String,
    /// The H1 version the core drives this holder in.
    #[serde(default)]
    pub protocol: u32,
    #[serde(default)]
    pub sessions: u32,
    #[serde(default)]
    pub draining: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerStatus {
    pub req: RequestId,
    pub core_version: String,
    #[serde(default)]
    pub core_build: String,
    /// The client protocol versions the core speaks.
    pub protocols: VersionRange,
    /// The H1 versions the core speaks.
    pub holder_protocols: VersionRange,
    pub pid: u32,
    #[serde(default)]
    pub uptime_secs: u64,
    #[serde(default)]
    pub clients: u32,
    #[serde(default)]
    pub holders: Vec<HolderStatus>,
}

/// Messages from a client to the core.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToCore {
    Hello(Hello),
    Spawn(Spawn),
    /// Input for a session.
    Data(Data),
    Resize(Resize),
    Close(SessionRef),
    Attach(Attach),
    Detach(Detach),
    List(Request),
    Kill(Kill),
    Status(Request),
    Stop(Request),
    StepDown(Request),
    Reparent(Reparent),
    /// Protocol 3.
    SetLayout(SetLayout),
    /// Protocol 4.
    SpawnAgent(SpawnAgent),
    /// Protocol 4.
    AgentPrompt(AgentPrompt),
    /// Protocol 4: cancel the running turn.
    AgentCancel(SessionRef),
    /// Protocol 4.
    AgentPermission(AgentPermission),
    /// Protocol 4: discard the queue slot's prompt.
    AgentUnqueue(AgentRequest),
    /// Protocol 4: send a held prompt again.
    AgentResend(AgentRequest),
    /// Protocol 4, to a core that offers it: send the waiting prompt before
    /// the running turn ends.
    AgentSendNow(AgentRequest),
    /// Protocol 4, to a core that offers it: turn the agent's Remote
    /// Control on or off.
    AgentRemote(AgentRemote),
    /// Protocol 4, to a core that offers it: replace a session's
    /// permission rules, or those of a profile's detached ones.
    AgentRules(AgentRules),
    /// Protocol 4, to a core that offers it: pause or resume them.
    AgentRulesPause(AgentRulesPause),
    /// Protocol 4, to a core that offers it: try a filter on a permission
    /// request that waits.
    AgentRuleTry(AgentRuleTry),
    /// Protocol 4: run an ended agent again to continue its conversation.
    AgentRestart(AgentRestart),
    /// Protocol 4: log in an agent that needs a login.
    AgentLogin(AgentLogin),
    /// Protocol 4: fetch entries older than the client holds.
    AgentFetch(AgentFetch),
    /// Protocol 4: list the agent's earlier conversations.
    AgentList(AgentList),
    /// Protocol 4: end a choosing agent's wait.
    AgentChoose(AgentChoose),
    /// Protocol 4: set one of the session's options.
    AgentSetOption(AgentSetOption),
    /// Protocol 4: start an upload of a text or an image for a later
    /// prompt.
    AgentUploadBegin(AgentUploadBegin),
    /// Protocol 4: the next bytes of the upload in progress.
    AgentUploadChunk(AgentUploadChunk),
    /// Protocol 4: the upload is complete, or abandoned.
    AgentUploadEnd(AgentUploadEnd),
    /// Protocol 4: read a kept text back.
    AgentReadAttachment(AgentReadAttachment),
    /// Protocol 4, to a core that offers it: search the session's files.
    AgentFindFiles(AgentFindFiles),
    /// Protocol 4: give the session's conversation a title.
    AgentSetTitle(AgentSetTitle),
    /// Protocol 4: put away one of the agent's plans, or all of them.
    AgentDismissPlan(AgentDismissPlan),
    /// Protocol 4, to a core that offers it: look up directories.
    FindDirs(FindDirs),
    /// Protocol 4: send a user entry's prompt again.
    AgentRetry(AgentRetry),
    /// Protocol 4, to a core that offers it: start a new conversation.
    AgentClear(AgentClear),
    /// Protocol 4: answer a question the agent asked.
    AgentReply(AgentReply),
    /// Protocol 4, to a core that offers it: read the usage ledger.
    Usage(Usage),
    /// Protocol 4, to a core that offers it: fresh limits from the agents.
    QuotaRead(QuotaRead),
    /// Protocol 4, to a core that offers it: read a directory's git state,
    /// and watch it.
    GitStatus(GitStatus),
    /// Protocol 4, to a core that offers it: rewind the conversation.
    AgentRewind(AgentRewind),
    /// Protocol 4, to a core that offers it: fork the conversation.
    AgentFork(AgentFork),
    /// Protocol 4, to a core that offers it: archive or unarchive a listed
    /// conversation.
    AgentArchive(AgentArchive),
    /// Protocol 4, to a core that offers it: rename a listed conversation.
    AgentRename(AgentRename),
    /// Protocol 4, to a core that offers it: follow a subagent's
    /// conversation, or stop following one.
    AgentWatch(AgentWatch),
    /// Protocol 4, to a core that offers it: stop a background task.
    AgentStopTask(AgentStopTask),
    /// Protocol 4, to a core that offers it: pause, resume or clear the
    /// agent's goal.
    AgentGoal(AgentGoal),
}

impl ToCore {
    pub fn encode(&self) -> io::Result<Frame> {
        match self {
            Self::Hello(m) => wire::json(MSG_HELLO, m),
            Self::Spawn(m) => wire::json(MSG_SPAWN, m),
            Self::Data(m) => wire::session_bytes(MSG_DATA, m.session, &m.bytes),
            Self::Resize(m) => wire::json(MSG_RESIZE, m),
            Self::Close(m) => wire::json(MSG_CLOSE, m),
            Self::Attach(m) => wire::json(MSG_ATTACH, m),
            Self::Detach(m) => wire::json(MSG_DETACH, m),
            Self::List(m) => wire::json(MSG_LIST, m),
            Self::Kill(m) => wire::json(MSG_KILL, m),
            Self::Status(m) => wire::json(MSG_STATUS, m),
            Self::Stop(m) => wire::json(MSG_STOP, m),
            Self::StepDown(m) => wire::json(MSG_STEP_DOWN, m),
            Self::Reparent(m) => wire::json(MSG_REPARENT, m),
            Self::SetLayout(m) => wire::json(MSG_SET_LAYOUT, m),
            Self::SpawnAgent(m) => wire::json(MSG_SPAWN_AGENT, m),
            Self::AgentPrompt(m) => wire::json(MSG_AGENT_PROMPT, m),
            Self::AgentCancel(m) => wire::json(MSG_AGENT_CANCEL, m),
            Self::AgentPermission(m) => wire::json(MSG_AGENT_PERMISSION, m),
            Self::AgentUnqueue(m) => wire::json(MSG_AGENT_UNQUEUE, m),
            Self::AgentResend(m) => wire::json(MSG_AGENT_RESEND, m),
            Self::AgentSendNow(m) => wire::json(MSG_AGENT_SEND_NOW, m),
            Self::AgentRemote(m) => wire::json(MSG_AGENT_REMOTE, m),
            Self::AgentRules(m) => wire::json(MSG_AGENT_RULES, m),
            Self::AgentRulesPause(m) => wire::json(MSG_AGENT_RULES_PAUSE, m),
            Self::AgentRuleTry(m) => wire::json(MSG_AGENT_RULE_TRY, m),
            Self::AgentRestart(m) => wire::json(MSG_AGENT_RESTART, m),
            Self::AgentLogin(m) => wire::json(MSG_AGENT_LOGIN, m),
            Self::AgentFetch(m) => wire::json(MSG_AGENT_FETCH, m),
            Self::AgentList(m) => wire::json(MSG_AGENT_LIST, m),
            Self::AgentChoose(m) => wire::json(MSG_AGENT_CHOOSE, m),
            Self::AgentSetOption(m) => wire::json(MSG_AGENT_SET_OPTION, m),
            Self::AgentUploadBegin(m) => wire::json(MSG_AGENT_UPLOAD_BEGIN, m),
            Self::AgentUploadChunk(m) => m.encode(),
            Self::AgentUploadEnd(m) => wire::json(MSG_AGENT_UPLOAD_END, m),
            Self::AgentReadAttachment(m) => wire::json(MSG_AGENT_READ_ATTACHMENT, m),
            Self::AgentFindFiles(m) => wire::json(MSG_AGENT_FIND_FILES, m),
            Self::AgentSetTitle(m) => wire::json(MSG_AGENT_SET_TITLE, m),
            Self::AgentDismissPlan(m) => wire::json(MSG_AGENT_DISMISS_PLAN, m),
            Self::FindDirs(m) => wire::json(MSG_FIND_DIRS, m),
            Self::AgentRetry(m) => wire::json(MSG_AGENT_RETRY, m),
            Self::AgentClear(m) => wire::json(MSG_AGENT_CLEAR, m),
            Self::AgentReply(m) => wire::json(MSG_AGENT_REPLY, m),
            Self::Usage(m) => wire::json(MSG_USAGE, m),
            Self::QuotaRead(m) => wire::json(MSG_QUOTA_READ, m),
            Self::GitStatus(m) => wire::json(MSG_GIT_STATUS, m),
            Self::AgentRewind(m) => wire::json(MSG_AGENT_REWIND, m),
            Self::AgentFork(m) => wire::json(MSG_AGENT_FORK, m),
            Self::AgentArchive(m) => wire::json(MSG_AGENT_ARCHIVE, m),
            Self::AgentRename(m) => wire::json(MSG_AGENT_RENAME, m),
            Self::AgentWatch(m) => wire::json(MSG_AGENT_WATCH, m),
            Self::AgentStopTask(m) => wire::json(MSG_AGENT_STOP_TASK, m),
            Self::AgentGoal(m) => wire::json(MSG_AGENT_GOAL, m),
        }
    }

    pub fn decode(frame: &Frame) -> io::Result<Self> {
        Ok(match frame.msg_type {
            MSG_HELLO => Self::Hello(wire::from_json("HELLO", frame)?),
            MSG_SPAWN => Self::Spawn(wire::from_json("SPAWN", frame)?),
            MSG_DATA => Self::Data(decode_data(frame)?),
            MSG_RESIZE => Self::Resize(wire::from_json("RESIZE", frame)?),
            MSG_CLOSE => Self::Close(wire::from_json("CLOSE", frame)?),
            MSG_ATTACH => Self::Attach(wire::from_json("ATTACH", frame)?),
            MSG_DETACH => Self::Detach(wire::from_json("DETACH", frame)?),
            MSG_LIST => Self::List(wire::from_json("LIST", frame)?),
            MSG_KILL => Self::Kill(wire::from_json("KILL", frame)?),
            MSG_STATUS => Self::Status(wire::from_json("STATUS", frame)?),
            MSG_STOP => Self::Stop(wire::from_json("STOP", frame)?),
            MSG_STEP_DOWN => Self::StepDown(wire::from_json("STEP_DOWN", frame)?),
            MSG_REPARENT => Self::Reparent(wire::from_json("REPARENT", frame)?),
            MSG_SET_LAYOUT => Self::SetLayout(wire::from_json("SET_LAYOUT", frame)?),
            MSG_SPAWN_AGENT => Self::SpawnAgent(wire::from_json("SPAWN_AGENT", frame)?),
            MSG_AGENT_PROMPT => Self::AgentPrompt(wire::from_json("AGENT_PROMPT", frame)?),
            MSG_AGENT_CANCEL => Self::AgentCancel(wire::from_json("AGENT_CANCEL", frame)?),
            MSG_AGENT_PERMISSION => {
                Self::AgentPermission(wire::from_json("AGENT_PERMISSION", frame)?)
            }
            MSG_AGENT_UNQUEUE => Self::AgentUnqueue(wire::from_json("AGENT_UNQUEUE", frame)?),
            MSG_AGENT_RESEND => Self::AgentResend(wire::from_json("AGENT_RESEND", frame)?),
            MSG_AGENT_SEND_NOW => Self::AgentSendNow(wire::from_json("AGENT_SEND_NOW", frame)?),
            MSG_AGENT_REMOTE => Self::AgentRemote(wire::from_json("AGENT_REMOTE", frame)?),
            MSG_AGENT_RULES => Self::AgentRules(wire::from_json("AGENT_RULES", frame)?),
            MSG_AGENT_RULES_PAUSE => Self::AgentRulesPause(wire::from_json("AGENT_RULES_PAUSE", frame)?),
            MSG_AGENT_RULE_TRY => Self::AgentRuleTry(wire::from_json("AGENT_RULE_TRY", frame)?),
            MSG_AGENT_RESTART => Self::AgentRestart(wire::from_json("AGENT_RESTART", frame)?),
            MSG_AGENT_LOGIN => Self::AgentLogin(wire::from_json("AGENT_LOGIN", frame)?),
            MSG_AGENT_FETCH => Self::AgentFetch(wire::from_json("AGENT_FETCH", frame)?),
            MSG_AGENT_LIST => Self::AgentList(wire::from_json("AGENT_LIST", frame)?),
            MSG_AGENT_CHOOSE => Self::AgentChoose(wire::from_json("AGENT_CHOOSE", frame)?),
            MSG_AGENT_SET_OPTION => {
                Self::AgentSetOption(wire::from_json("AGENT_SET_OPTION", frame)?)
            }
            MSG_AGENT_UPLOAD_BEGIN => {
                Self::AgentUploadBegin(wire::from_json("AGENT_UPLOAD_BEGIN", frame)?)
            }
            MSG_AGENT_UPLOAD_CHUNK => Self::AgentUploadChunk(AgentUploadChunk::decode(frame)?),
            MSG_AGENT_UPLOAD_END => Self::AgentUploadEnd(wire::from_json("AGENT_UPLOAD_END", frame)?),
            MSG_AGENT_READ_ATTACHMENT => Self::AgentReadAttachment(AgentReadAttachment::decode(frame)?),
            MSG_AGENT_FIND_FILES => Self::AgentFindFiles(wire::from_json("AGENT_FIND_FILES", frame)?),
            MSG_AGENT_SET_TITLE => {
                Self::AgentSetTitle(wire::from_json("AGENT_SET_TITLE", frame)?)
            }
            MSG_AGENT_DISMISS_PLAN => {
                Self::AgentDismissPlan(wire::from_json("AGENT_DISMISS_PLAN", frame)?)
            }
            MSG_FIND_DIRS => Self::FindDirs(wire::from_json("FIND_DIRS", frame)?),
            MSG_AGENT_RETRY => Self::AgentRetry(wire::from_json("AGENT_RETRY", frame)?),
            MSG_AGENT_CLEAR => Self::AgentClear(wire::from_json("AGENT_CLEAR", frame)?),
            MSG_AGENT_REPLY => Self::AgentReply(wire::from_json("AGENT_REPLY", frame)?),
            MSG_USAGE => Self::Usage(wire::from_json("USAGE", frame)?),
            MSG_QUOTA_READ => Self::QuotaRead(wire::from_json("QUOTA_READ", frame)?),
            MSG_GIT_STATUS => Self::GitStatus(wire::from_json("GIT_STATUS", frame)?),
            MSG_AGENT_REWIND => Self::AgentRewind(wire::from_json("AGENT_REWIND", frame)?),
            MSG_AGENT_FORK => Self::AgentFork(wire::from_json("AGENT_FORK", frame)?),
            MSG_AGENT_ARCHIVE => Self::AgentArchive(wire::from_json("AGENT_ARCHIVE", frame)?),
            MSG_AGENT_RENAME => Self::AgentRename(wire::from_json("AGENT_RENAME", frame)?),
            MSG_AGENT_WATCH => Self::AgentWatch(wire::from_json("AGENT_WATCH", frame)?),
            MSG_AGENT_STOP_TASK => Self::AgentStopTask(wire::from_json("AGENT_STOP_TASK", frame)?),
            MSG_AGENT_GOAL => Self::AgentGoal(wire::from_json("AGENT_GOAL", frame)?),
            other => return Err(wire::unknown_type("client-to-core", other)),
        })
    }
}

/// Messages from the core to a client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToClient {
    Welcome(Welcome),
    Error(ErrorMessage),
    Spawned(Spawned),
    /// Output from a session, live or within a replay.
    Data(Data),
    Exit(Exit),
    ReplayStart(ReplayStart),
    ReplayEnd(SessionRef),
    Sessions(Sessions),
    ServerStatus(ServerStatus),
    Ok(Request),
    /// Protocol 2, and only when the client's `HELLO` asked for it.
    Process(Process),
    /// Protocol 4: an agent session's transcript events, live or within a
    /// replay.
    Transcript(Transcript),
    /// Protocol 4: a frame of an `AGENT_FETCH`'s answer.
    AgentPage(AgentPage),
    /// Protocol 4: the answer to an `AGENT_LIST`.
    AgentConversations(AgentConversations),
    /// Protocol 4: the answer to an `AGENT_READ_ATTACHMENT`.
    Attachment(AttachmentPiece),
    /// Protocol 4: the answer to an `AGENT_FIND_FILES`.
    AgentFiles(AgentFiles),
    /// Protocol 4: the answer to a `FIND_DIRS`.
    Dirs(Dirs),
    /// Protocol 4: the answer to a `USAGE`.
    UsageLedger(UsageLedger),
    /// Protocol 4: the answer to an `AGENT_FORK`.
    AgentForked(AgentForked),
    /// Protocol 4: the answer to a `QUOTA_READ`.
    Quota(Quota),
    /// Protocol 4: a read of a watched directory's git state ended.
    Git(Git),
    /// Protocol 4: how much of an upload that asked has reached the core.
    AgentUploadGot(AgentUploadGot),
    /// Protocol 4: the answer to an `AGENT_RULE_TRY`.
    AgentRuleTried(AgentRuleTried),
}

impl ToClient {
    pub fn encode(&self) -> io::Result<Frame> {
        match self {
            Self::Welcome(m) => wire::json(MSG_WELCOME, m),
            Self::Error(m) => wire::json(MSG_ERROR, m),
            Self::Spawned(m) => wire::json(MSG_SPAWNED, m),
            Self::Data(m) => wire::session_bytes(MSG_DATA, m.session, &m.bytes),
            Self::Exit(m) => wire::json(MSG_EXIT, m),
            Self::ReplayStart(m) => wire::json(MSG_REPLAY_START, m),
            Self::ReplayEnd(m) => wire::json(MSG_REPLAY_END, m),
            Self::Sessions(m) => wire::json(MSG_SESSIONS, m),
            Self::ServerStatus(m) => wire::json(MSG_SERVER_STATUS, m),
            Self::Ok(m) => wire::json(MSG_OK, m),
            Self::Process(m) => wire::json(MSG_PROCESS, m),
            Self::Transcript(m) => {
                m.check()
                    .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;
                wire::json(MSG_TRANSCRIPT, m)
            }
            Self::AgentPage(m) => {
                m.check()
                    .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;
                wire::json(MSG_AGENT_PAGE, m)
            }
            Self::AgentConversations(m) => wire::json(MSG_AGENT_CONVERSATIONS, m),
            Self::Attachment(m) => m.encode(),
            Self::AgentFiles(m) => wire::json(MSG_AGENT_FILES, m),
            Self::Dirs(m) => wire::json(MSG_DIRS, m),
            Self::UsageLedger(m) => wire::json(MSG_USAGE_LEDGER, m),
            Self::AgentForked(m) => wire::json(MSG_AGENT_FORKED, m),
            Self::Quota(m) => wire::json(MSG_QUOTA, m),
            Self::Git(m) => wire::json(MSG_GIT, m),
            Self::AgentUploadGot(m) => m.encode(),
            Self::AgentRuleTried(m) => wire::json(MSG_AGENT_RULE_TRIED, m),
        }
    }

    pub fn decode(frame: &Frame) -> io::Result<Self> {
        Ok(match frame.msg_type {
            MSG_WELCOME => Self::Welcome(wire::from_json("WELCOME", frame)?),
            MSG_ERROR => Self::Error(wire::from_json("ERROR", frame)?),
            MSG_SPAWNED => Self::Spawned(wire::from_json("SPAWNED", frame)?),
            MSG_DATA => Self::Data(decode_data(frame)?),
            MSG_EXIT => Self::Exit(wire::from_json("EXIT", frame)?),
            MSG_REPLAY_START => Self::ReplayStart(wire::from_json("REPLAY_START", frame)?),
            MSG_REPLAY_END => Self::ReplayEnd(wire::from_json("REPLAY_END", frame)?),
            MSG_SESSIONS => Self::Sessions(wire::from_json("SESSIONS", frame)?),
            MSG_SERVER_STATUS => Self::ServerStatus(wire::from_json("SERVER_STATUS", frame)?),
            MSG_OK => Self::Ok(wire::from_json("OK", frame)?),
            MSG_PROCESS => Self::Process(wire::from_json("PROCESS", frame)?),
            MSG_TRANSCRIPT => {
                let transcript: Transcript = wire::from_json("TRANSCRIPT", frame)?;
                transcript.check()?;
                Self::Transcript(transcript)
            }
            MSG_AGENT_PAGE => {
                let page: AgentPage = wire::from_json("AGENT_PAGE", frame)?;
                page.check()?;
                Self::AgentPage(page)
            }
            MSG_AGENT_CONVERSATIONS => {
                Self::AgentConversations(wire::from_json("AGENT_CONVERSATIONS", frame)?)
            }
            MSG_ATTACHMENT => Self::Attachment(AttachmentPiece::decode(frame)?),
            MSG_AGENT_FILES => Self::AgentFiles(wire::from_json("AGENT_FILES", frame)?),
            MSG_DIRS => Self::Dirs(wire::from_json("DIRS", frame)?),
            MSG_USAGE_LEDGER => Self::UsageLedger(wire::from_json("USAGE_LEDGER", frame)?),
            MSG_AGENT_FORKED => Self::AgentForked(wire::from_json("AGENT_FORKED", frame)?),
            MSG_QUOTA => Self::Quota(wire::from_json("QUOTA", frame)?),
            MSG_GIT => Self::Git(wire::from_json("GIT", frame)?),
            MSG_AGENT_UPLOAD_GOT => Self::AgentUploadGot(AgentUploadGot::decode(frame)?),
            MSG_AGENT_RULE_TRIED => Self::AgentRuleTried(wire::from_json("AGENT_RULE_TRIED", frame)?),
            other => return Err(wire::unknown_type("core-to-client", other)),
        })
    }
}

fn decode_data(frame: &Frame) -> io::Result<Data> {
    let (session, bytes) = wire::split_session("DATA", frame)?;
    Ok(Data {
        session,
        bytes: bytes.to_vec(),
    })
}

/// The core's answer to a `HELLO`: the version both speak, or the `ERROR`
/// to send back (naming both ranges) before closing the connection.
pub fn answer_hello(hello: &Hello, supported: VersionRange) -> Result<u32, ErrorMessage> {
    negotiate(hello.range(), supported).map_err(|error| ErrorMessage {
        req: None,
        session: None,
        message: error.to_string(),
        picture: None,
    })
}

#[cfg(test)]
pub(crate) mod samples {
    use super::*;

    pub fn to_core() -> Vec<ToCore> {
        vec![
            ToCore::Hello(Hello {
                min: 1,
                max: 1,
                client_version: "0.3.0".into(),
                client_token: "4f1c9a".into(),
                ..Default::default()
            }),
            ToCore::Hello(Hello {
                min: 1,
                max: 2,
                client_version: "0.4.0".into(),
                client_token: "4f1c9b".into(),
                linger_secs: 300,
                process_info: true,
            }),
            ToCore::Spawn(Spawn {
                req: 1,
                command: Some("/bin/bash".into()),
                args: vec!["-l".into()],
                cwd: Some("/home/u".into()),
                env: BTreeMap::from([("TERM".into(), "xterm-256color".into())]),
                cols: 80,
                rows: 24,
                cell_w: 9,
                cell_h: 18,
                scrollback: 10_000,
                policy: Policy::Detach,
                profile: Some("Shell".into()),
                cwd_required: false,
            }),
            // A directory chosen in the palette (`profiles-ask-directory`).
            ToCore::Spawn(Spawn {
                req: 2,
                command: None,
                args: Vec::new(),
                cwd: Some("/srv/app".into()),
                env: BTreeMap::new(),
                cols: 80,
                rows: 24,
                cell_w: 0,
                cell_h: 0,
                scrollback: 1000,
                policy: Policy::Kill,
                profile: Some("Project".into()),
                cwd_required: true,
            }),
            ToCore::Data(Data {
                session: 7,
                bytes: b"ls\r\0\xff".to_vec(),
            }),
            ToCore::Data(Data {
                session: u32::MAX,
                bytes: Vec::new(),
            }),
            ToCore::Resize(Resize {
                session: 7,
                cols: 120,
                rows: 40,
                cell_w: 10,
                cell_h: 20,
            }),
            ToCore::Close(SessionRef { session: 7 }),
            ToCore::Attach(Attach {
                req: 2,
                session: 3,
                cols: 100,
                rows: 30,
                page: None,
            }),
            ToCore::Attach(Attach {
                req: 3,
                session: 9,
                cols: 0,
                rows: 0,
                page: Some(16_384),
            }),
            ToCore::Detach(Detach {
                session: 3,
                layout: None,
            }),
            ToCore::Detach(Detach {
                session: 4,
                layout: Some(serde_json::json!({"v": 1, "zones": {"key": "k4", "active": true}})),
            }),
            ToCore::List(Request { req: 3 }),
            ToCore::Kill(Kill {
                req: 4,
                target: KillTarget::Session(3),
            }),
            ToCore::Kill(Kill {
                req: 5,
                target: KillTarget::All,
            }),
            ToCore::Status(Request { req: 6 }),
            ToCore::Stop(Request { req: 7 }),
            ToCore::StepDown(Request { req: 8 }),
            ToCore::Reparent(Reparent {
                session: 7,
                hwnd: 0x0001_0a2c,
            }),
            ToCore::SetLayout(SetLayout {
                session: 7,
                layout: Some(serde_json::json!({"v": 1, "zones": {"key": "k7"}})),
            }),
            ToCore::SetLayout(SetLayout {
                session: 8,
                layout: None,
            }),
            ToCore::SpawnAgent(SpawnAgent {
                req: 9,
                command: "npx".into(),
                args: vec!["@agentclientprotocol/claude-agent-acp".into()],
                cwd: Some("~/src".into()),
                env: BTreeMap::from([("HOME".into(), "/home/u".into())]),
                policy: Policy::Detach,
                profile: Some("Claude".into()),
                conversation: None,
                start: None,
                attachments_dir: None,
                attachments_keep_days: None,
                options: vec![
                    StartingOption {
                        option: "mode".into(),
                        value: StartingValue::Text { text: "plan".into() },
                    },
                    StartingOption {
                        option: "fast".into(),
                        value: StartingValue::Flag { on: true },
                    },
                ],
                terminals: false,
                cwd_required: false,
                suggestions: Suggestions::On,
                alone: false,
                billing: BillingSetting::Auto,
                tools: false,
                rules: Some(Box::new(crate::rules::samples::rules())),
                rules_paused: true,
            }),
            ToCore::SpawnAgent(SpawnAgent {
                req: 15,
                command: "copilot".into(),
                args: vec!["--acp".into()],
                cwd: None,
                env: BTreeMap::new(),
                policy: Policy::Kill,
                profile: Some("Copilot".into()),
                conversation: Some(AgentConversation {
                    id: "sess-4f1c".into(),
                    cwd: "/home/u/src".into(),
                    kept: vec![KeptOption {
                        id: "model".into(),
                        name: "Model".into(),
                        value: OptionValue::Choice { value: "sonnet".into() },
                        shown: "Sonnet".into(),
                    }],
                }),
                start: None,
                attachments_dir: Some("~/brindle-attachments".into()),
                attachments_keep_days: Some(0),
                options: Vec::new(),
                terminals: true,
                cwd_required: true,
                suggestions: Suggestions::Off,
                alone: true,
                billing: BillingSetting::Subscription,
                tools: true,
                rules: None,
                rules_paused: false,
            }),
            ToCore::AgentPrompt(AgentPrompt::text(10, 9, "Write notes.md\n")),
            ToCore::AgentUploadBegin(AgentUploadBegin {
                req: 25,
                session: 9,
                upload: 25,
                kind: UploadKind::Png,
                name: "shot.png".into(),
                bytes: 12,
                acks: false,
            }),
            ToCore::AgentUploadBegin(AgentUploadBegin {
                req: 30,
                session: 9,
                upload: 30,
                kind: UploadKind::Text,
                name: "notes".into(),
                bytes: 100_000,
                acks: true,
            }),
            ToCore::AgentUploadChunk(AgentUploadChunk {
                session: 9,
                upload: 25,
                data: b"\x89PNG\r\n\x1a\n\0\0\0\r".to_vec(),
            }),
            ToCore::AgentUploadEnd(AgentUploadEnd {
                req: 28,
                session: 9,
                upload: 25,
            }),
            ToCore::AgentPrompt(AgentPrompt {
                req: 26,
                session: 9,
                text: "why does this fail?".into(),
                attachments: vec![
                    PromptAttachment::Upload { upload: 25, at: Some(4) },
                    PromptAttachment::Link {
                        path: "src/main.rs".into(),
                        name: "main.rs".into(),
                        at: None,
                    },
                ],
            }),
            ToCore::AgentReadAttachment(AgentReadAttachment {
                req: 27,
                session: 9,
                store: KeptStore::Attachments,
                id: 5,
                offset: 0,
                length: None,
                within: None,
            }),
            ToCore::AgentReadAttachment(AgentReadAttachment {
                req: 29,
                session: 9,
                store: KeptStore::Sent,
                id: 5,
                offset: 1_048_540,
                length: NonZeroU64::new(16_384),
                within: PictureEdge::new(264),
            }),
            ToCore::AgentCancel(SessionRef { session: 9 }),
            ToCore::AgentPermission(AgentPermission {
                req: 11,
                session: 9,
                entry: 4,
                option: Some("allow-once".into()),
                thread: None,
            }),
            ToCore::AgentPermission(AgentPermission {
                req: 12,
                session: 9,
                entry: 5,
                option: None,
                thread: Some(2),
            }),
            ToCore::AgentUnqueue(AgentRequest {
                req: 13,
                session: 9,
            }),
            ToCore::AgentResend(AgentRequest {
                req: 14,
                session: 9,
            }),
            ToCore::AgentSendNow(AgentRequest {
                req: 15,
                session: 9,
            }),
            ToCore::AgentRemote(AgentRemote { req: 50, session: 9, on: true }),
            ToCore::AgentRemote(AgentRemote { req: 51, session: 9, on: false }),
            ToCore::AgentRules(AgentRules {
                req: 52,
                session: Some(9),
                profile: "Claude".into(),
                rules: crate::rules::samples::rules(),
            }),
            ToCore::AgentRules(AgentRules {
                req: 53,
                session: None,
                profile: "Claude".into(),
                rules: crate::rules::samples::rules(),
            }),
            ToCore::AgentRulesPause(AgentRulesPause { req: 54, session: 9, paused: true }),
            ToCore::AgentRulesPause(AgentRulesPause { req: 55, session: 9, paused: false }),
            ToCore::AgentRuleTry(AgentRuleTry { req: 56, session: 9, entry: 4, thread: None, when: None }),
            ToCore::AgentRuleTry(AgentRuleTry { req: 57, session: 9, entry: 1, thread: Some(2), when: Some("runs(\"make\")".into()) }),
            ToCore::AgentRestart(AgentRestart {
                req: 16,
                session: 9,
                command: "npx".into(),
                args: vec!["@agentclientprotocol/claude-agent-acp".into()],
                env: BTreeMap::from([("HOME".into(), "/home/u".into())]),
                terminals: true,
                suggestions: Suggestions::Off,
                alone: true,
                billing: BillingSetting::Api,
                tools: true,
            }),
            ToCore::AgentLogin(AgentLogin {
                req: 17,
                session: 9,
                method: "oauth-personal".into(),
            }),
            ToCore::AgentFetch(AgentFetch {
                req: 18,
                session: 9,
                before: 120,
                max_bytes: 262_144,
                thread: None,
            }),
            ToCore::AgentFetch(AgentFetch {
                req: 18,
                session: 9,
                before: 40,
                max_bytes: 262_144,
                thread: Some(2),
            }),
            ToCore::AgentList(AgentList {
                req: 19,
                session: 9,
                cursor: None,
                archived: false,
            }),
            ToCore::AgentList(AgentList {
                req: 20,
                session: 9,
                cursor: Some("page-2".into()),
                archived: true,
            }),
            ToCore::AgentChoose(AgentChoose {
                req: 21,
                session: 9,
                conversation: Some("sess-9a".into()),
                suggestions: Suggestions::Off,
                kept: vec![KeptOption {
                    id: "fast".into(),
                    name: "Fast mode".into(),
                    value: OptionValue::Toggle { on: true },
                    shown: "on".into(),
                }],
            }),
            ToCore::AgentChoose(AgentChoose {
                req: 22,
                session: 9,
                conversation: None,
                suggestions: Suggestions::On,
                kept: Vec::new(),
            }),
            ToCore::AgentSetOption(AgentSetOption {
                req: 23,
                session: 9,
                option: "model".into(),
                value: OptionValue::Choice {
                    value: "sonnet".into(),
                },
            }),
            ToCore::AgentSetOption(AgentSetOption {
                req: 24,
                session: 9,
                option: "fast".into(),
                value: OptionValue::Toggle { on: true },
            }),
            ToCore::AgentSetTitle(AgentSetTitle {
                req: 25,
                session: 9,
                title: "Build".into(),
            }),
            ToCore::SpawnAgent(SpawnAgent {
                req: 23,
                command: "fake-acp-agent".into(),
                start: Some(SpawnStart::Choose),
                ..Default::default()
            }),
            ToCore::AgentFindFiles(AgentFindFiles {
                req: 25,
                session: 9,
                query: "src/ma".into(),
            }),
            ToCore::AgentDismissPlan(AgentDismissPlan {
                req: 26,
                session: 9,
                plan: Some("design".into()),
            }),
            ToCore::AgentDismissPlan(AgentDismissPlan {
                req: 27,
                session: 9,
                plan: None,
            }),
            ToCore::FindDirs(FindDirs {
                req: 28,
                check: vec!["/home/u/src".into(), "~/gone".into()],
                complete: Some("/home/u/s".into()),
            }),
            ToCore::FindDirs(FindDirs { req: 29, check: Vec::new(), complete: Some("~/".into()) }),
            ToCore::SpawnAgent(SpawnAgent {
                req: 30,
                command: "fake-acp-agent".into(),
                cwd: Some("/srv/app".into()),
                cwd_required: true,
                ..Default::default()
            }),
            ToCore::AgentRetry(AgentRetry {
                req: 31,
                session: 9,
                entry: 4,
            }),
            ToCore::AgentClear(AgentClear { req: 32, session: 9, ..Default::default() }),
            ToCore::AgentClear(AgentClear {
                req: 33,
                session: 9,
                command: "fake-acp-agent".into(),
                args: vec!["--script".into(), "s".into()],
                env: BTreeMap::from([("HOME".into(), "/home/u".into())]),
                terminals: true,
                suggestions: Suggestions::Off,
            }),
            ToCore::AgentReply(AgentReply {
                req: 34,
                session: 9,
                entry: 6,
                reply: Reply::Submit {
                    values: BTreeMap::from([
                        ("name".into(), serde_json::json!("Ada")),
                        ("count".into(), serde_json::json!(3)),
                        ("ratio".into(), serde_json::json!(0.5)),
                        ("ok".into(), serde_json::json!(true)),
                        ("pick".into(), serde_json::json!("a")),
                        ("picks".into(), serde_json::json!(["a", "b"])),
                    ]),
                },
            }),
            ToCore::AgentReply(AgentReply { req: 35, session: 9, entry: 6, reply: Reply::Skip }),
            ToCore::Usage(Usage { req: 36, since: Some(20_430), ..Default::default() }),
            ToCore::Usage(Usage { req: 37, ..Default::default() }),
            // `agents-billing-plan`.
            ToCore::Usage(Usage { req: 54, since: Some(20_758), until: Some(20_787), conversations: true }),
            // `agents-air-session-management`.
            ToCore::AgentRewind(AgentRewind { req: 38, session: 9, entry: 3 }),
            ToCore::AgentFork(AgentFork { req: 39, session: 9, entry: Some(3) }),
            ToCore::AgentFork(AgentFork { req: 40, session: 9, entry: None }),
            ToCore::AgentArchive(AgentArchive { req: 41, session: 9, conversation: "sess-3c".into(), archived: true }),
            ToCore::AgentArchive(AgentArchive { req: 42, session: 9, conversation: "sess-3c".into(), archived: false }),
            ToCore::AgentRename(AgentRename {
                req: 43,
                session: 9,
                conversation: "sess-3c".into(),
                title: "Port the parser".into(),
            }),
            // `agents-air-background-work`.
            ToCore::AgentWatch(AgentWatch { req: 44, session: 9, thread: Some(2) }),
            ToCore::AgentWatch(AgentWatch { req: 45, session: 9, thread: None }),
            ToCore::AgentStopTask(AgentStopTask { req: 46, session: 9, task: "b1".into() }),
            ToCore::AgentGoal(AgentGoal { req: 47, session: 9, action: GoalAction::Pause }),
            ToCore::AgentGoal(AgentGoal { req: 48, session: 9, action: GoalAction::Resume }),
            ToCore::AgentGoal(AgentGoal { req: 49, session: 9, action: GoalAction::Clear }),
            // `agents-quota-status`.
            ToCore::QuotaRead(QuotaRead { req: 50, ..Default::default() }),
            // `agents-usage-antigravity`.
            ToCore::QuotaRead(QuotaRead {
                req: 51,
                session: Some(9),
                readers: vec![QuotaReader {
                    profile: "Antigravity".into(),
                    program: "agy".into(),
                    env: BTreeMap::from([("HOME".into(), "/home/dev".into())]),
                }],
            }),
            // `agents-git-status`.
            ToCore::GitStatus(GitStatus { req: 52, dir: "/srv/app".into(), command: None }),
            ToCore::GitStatus(GitStatus {
                req: 53,
                dir: "/srv/app".into(),
                command: Some(vec!["git".into(), "-c".into(), "core.fsmonitor=false".into()]),
            }),
        ]
    }

    /// A `USAGE_LEDGER` with every field (`agents-usage-ledger`).
    pub fn usage_ledger() -> UsageLedger {
        UsageLedger {
            req: 36,
            rows: vec![
                UsageRow {
                    profile: Some("Claude".into()),
                    agent: "@agentclientprotocol/claude-agent-acp".into(),
                    title: Some("Claude Agent".into()),
                    model: Some("claude-sonnet-5-5".into()),
                    figures: UsageFigures {
                        input: Some(1200),
                        output: Some(80),
                        cache_read: Some(11_008),
                        turns: Some(1),
                        cost: BTreeMap::from([("USD".into(), 9_030_000)]),
                        billed: BTreeMap::from([("USD".into(), 420_000_000)]),
                        subscription: BTreeMap::from([("EUR".into(), 5), ("USD".into(), 100_000_000)]),
                        ..Default::default()
                    },
                },
                UsageRow {
                    profile: None,
                    agent: String::new(),
                    title: None,
                    model: None,
                    figures: UsageFigures { turns: Some(0), ..Default::default() },
                },
            ],
            limits: vec![
                UsageLimits {
                    profile: Some("Claude".into()),
                    agent: "@agentclientprotocol/claude-agent-acp".into(),
                    source: "claude".into(),
                    reported_at: 1_765_000_000,
                    value: serde_json::json!({"rateLimitType": "five_hour", "resetsAt": 1_765_010_000, "utilization": 0.42}),
                    failed: None,
                },
                // `agents-usage-antigravity`: a failure with no kept read.
                UsageLimits {
                    profile: Some("Antigravity".into()),
                    agent: "agy".into(),
                    source: "quota".into(),
                    reported_at: 1_765_000_100,
                    value: serde_json::Value::Null,
                    failed: Some(LimitsFailure { at: 1_765_000_100, reason: "agy wasn't found on this host".into() }),
                },
            ],
            conversations: 3,
            more: Some(Box::new(UsageMore {
                rows: 2,
                figures: UsageFigures { credits_nano: Some(1_250_000_000), premium_milli: Some(3000), ..Default::default() },
            })),
            kept_aside: Some("usage-ledger-1f2e.unread-1765000000.json".into()),
            unsaved: Some("No space left on device (os error 28)".into()),
            listed: Some(vec![UsageConversation {
                agent: "@agentclientprotocol/claude-agent-acp".into(),
                title: Some("Fix the parser".into()),
                session: "sess-4f1c".into(),
                profile: Some("Claude".into()),
                model: Some("claude-sonnet-5-5".into()),
                first_day: 20_426,
                last_day: 20_430,
                figures: UsageFigures {
                    output: Some(80),
                    billed: BTreeMap::from([("USD".into(), 420_000_000)]),
                    ..Default::default()
                },
            }]),
            more_conversations: 2,
            plans: vec![UsagePlan {
                profile: Some("Claude".into()),
                agent: "@agentclientprotocol/claude-agent-acp".into(),
                billing: UsageBilling::Subscription,
                label: Some("Claude Max".into()),
                plan: Some("max".into()),
                reported_at: 1_765_000_000,
            }],
        }
    }

    pub fn to_client() -> Vec<ToClient> {
        vec![
            ToClient::Welcome(Welcome {
                protocol: 1,
                core_version: "0.3.0".into(),
                core_build: "abc123".into(),
                pid: 4242,
                holder_protocols: vec![1],
                find_files: false,
                find_dirs: false,
                clear: false,
                usage: false,
                manage: false,
                background: false,
                quota: false,
                git: false,
                home: None,
                send_now: false,
                paced: false,
                small_pictures: false,
                remote: false,
                rules: false,
            }),
            ToClient::Welcome(Welcome {
                protocol: 4,
                core_version: "0.4.0".into(),
                core_build: "abc124".into(),
                pid: 4243,
                holder_protocols: vec![3],
                find_files: true,
                find_dirs: true,
                clear: true,
                usage: true,
                manage: true,
                background: true,
                quota: true,
                git: true,
                home: Some("/home/u".into()),
                send_now: true,
                paced: true,
                small_pictures: true,
                remote: true,
                rules: true,
            }),
            ToClient::AgentUploadGot(AgentUploadGot { session: 7, upload: 12, got: 65_536 }),
            ToClient::AgentRuleTried(AgentRuleTried {
                req: 57,
                session: 9,
                tried: RuleTried::Waits {
                    suggestions: vec![
                        RuleSuggestion { allows: RuleAllows::ThisCommand, filter: ".command == \"ls\"".into() },
                        RuleSuggestion { allows: RuleAllows::AnyArguments { words: "ls".into() }, filter: "runs(\"ls\")".into() },
                        RuleSuggestion { allows: RuleAllows::Unknown { kind: "later".into() }, filter: "true".into() },
                        RuleSuggestion {
                            allows: RuleAllows::Parts {
                                each: vec![
                                    AllowedCommand { words: "cargo test".into(), short: true },
                                    AllowedCommand { words: "ls".into(), short: false },
                                ],
                            },
                            filter: "runs(\"cargo test\") or runs(\"ls\")".into(),
                        },
                    ],
                    would_allow: Some(false),
                    command: Some("cargo test; ls".into()),
                },
            }),
            ToClient::AgentRuleTried(AgentRuleTried {
                req: 56,
                session: 9,
                tried: RuleTried::Waits { suggestions: Vec::new(), would_allow: None, command: None },
            }),
            ToClient::AgentRuleTried(AgentRuleTried { req: 58, session: 9, tried: RuleTried::Gone }),
            ToClient::AgentRuleTried(AgentRuleTried { req: 59, session: 9, tried: RuleTried::Lost }),
            ToClient::AgentRuleTried(AgentRuleTried { req: 60, session: 9, tried: RuleTried::Refused { why: "it is empty".into() } }),
            ToClient::Error(ErrorMessage {
                req: Some(2),
                session: Some(3),
                message: "session 3 is attached".into(),
                picture: Some(NoPicture::Undrawable),
            }),
            ToClient::Error(ErrorMessage {
                req: None,
                session: None,
                message: "no common protocol version".into(),
                picture: None,
            }),
            ToClient::Spawned(Spawned {
                req: 1,
                session: 7,
                pid: 5000,
                key: "9f2c41d07a5b3e86c1d4f0a2b7e95c13".into(),
            }),
            ToClient::Data(Data {
                session: 7,
                bytes: b"\x1b[1mhi\x1b[m\r\n".to_vec(),
            }),
            ToClient::Exit(Exit {
                session: 7,
                code: Some(3),
                lost: None,
            }),
            ToClient::Exit(Exit {
                session: 8,
                code: None,
                lost: None,
            }),
            ToClient::Exit(Exit {
                session: 9,
                code: None,
                lost: Some("its holder ended".into()),
            }),
            ToClient::ReplayStart(ReplayStart {
                req: Some(2),
                session: 3,
                pid: 5001,
            }),
            ToClient::ReplayEnd(SessionRef { session: 3 }),
            ToClient::Sessions(Sessions {
                req: 3,
                sessions: vec![SessionInfo {
                    session: 3,
                    pid: 5001,
                    attached: false,
                    command: "htop".into(),
                    cwd: Some("/tmp".into()),
                    policy: Policy::Detach,
                    cols: 100,
                    rows: 30,
                    key: "9f2c41d07a5b3e86c1d4f0a2b7e95c13".into(),
                    title: "htop".into(),
                    started: 1_794_000_000,
                    profile: Some("Shell".into()),
                    owned: true,
                    detached_secs: 42,
                    layout: Some(serde_json::json!({"v": 1, "zones": {"key": "k3"}})),
                    agent: None,
                }],
            }),
            ToClient::Sessions(Sessions {
                req: 4,
                sessions: vec![SessionInfo {
                    session: 9,
                    pid: 5009,
                    command: "npx @agentclientprotocol/claude-agent-acp".into(),
                    cwd: Some("/home/u/src".into()),
                    policy: Policy::Detach,
                    agent: Some(AgentInfo {
                        activity: AgentActivity::Blocked,
                        name: Some("claude-agent-acp".into()),
                        title: Some("Hello.txt file creation".into()),
                        updated_at: Some("2026-11-28T19:05:19.463Z".into()),
                    }),
                    ..Default::default()
                }],
            }),
            ToClient::Transcript(Transcript {
                session: 9,
                thread: None,
                events: vec![
                    serde_json::json!({"event": "added", "id": 1, "entry": {"type": "user", "text": "hi"}}),
                    serde_json::json!({"event": "turn", "state": {"turn": "working"}}),
                ],
            }),
            ToClient::Transcript(Transcript {
                session: 9,
                thread: Some(2),
                events: Vec::new(),
            }),
            ToClient::AgentPage(AgentPage {
                req: 18,
                session: 9,
                thread: None,
                events: vec![
                    serde_json::json!({"event": "added", "id": 118, "entry": {"type": "user", "text": "hi"}}),
                ],
                last: None,
            }),
            ToClient::AgentPage(AgentPage {
                req: 18,
                session: 9,
                thread: Some(2),
                events: Vec::new(),
                last: Some(PageEnd { more: true }),
            }),
            ToClient::AgentConversations(AgentConversations {
                req: 19,
                session: 9,
                conversations: vec![
                    ListedConversation {
                        id: "sess-9a".into(),
                        title: Some("Fix the upload test".into()),
                        updated: Some("2026-11-26T18:05:00Z".into()),
                        ..Default::default()
                    },
                    ListedConversation {
                        id: "sess-7f".into(),
                        title: None,
                        updated: None,
                        ..Default::default()
                    },
                ],
                next: Some("page-2".into()),
                index: false,
            }),
            ToClient::AgentConversations(AgentConversations {
                req: 20,
                session: 9,
                conversations: Vec::new(),
                next: None,
                index: false,
            }),
            // An agent's index (`agents-air-session-management`).
            ToClient::AgentConversations(AgentConversations {
                req: 38,
                session: 9,
                conversations: vec![
                    ListedConversation {
                        id: "sess-3c".into(),
                        title: Some("Port the parser".into()),
                        updated: Some("2026-12-11T23:58:40Z".into()),
                        archived: true,
                        state: Some(RowState::Running),
                        prompted: Some("2026-12-11T23:58:32.697Z".into()),
                    },
                    ListedConversation { id: "sess-3d".into(), state: Some(RowState::Idle), ..Default::default() },
                    ListedConversation { id: "sess-3e".into(), state: Some(RowState::NeedsInput), ..Default::default() },
                    ListedConversation { id: "sess-3f".into(), state: Some(RowState::Reviewing), ..Default::default() },
                    ListedConversation { id: "sess-40".into(), state: Some(RowState::Failed), ..Default::default() },
                ],
                next: None,
                index: true,
            }),
            ToClient::AgentForked(AgentForked {
                req: 39,
                session: 9,
                conversation: AgentConversation { id: "sess-41".into(), cwd: "/home/u/src".into(), kept: Vec::new() },
            }),
            ToClient::Attachment(AttachmentPiece {
                req: 27,
                session: 9,
                id: 5,
                offset: 0,
                total: 20,
                data: b"test result: FAILED\n".to_vec(),
            }),
            ToClient::Attachment(AttachmentPiece {
                req: 29,
                session: 9,
                id: 5,
                offset: 20,
                total: 20,
                data: Vec::new(),
            }),
            ToClient::AgentFiles(AgentFiles {
                req: 25,
                session: 9,
                query: "src/ma".into(),
                paths: vec!["src/main.rs".into(), "src/agent/mail.rs".into()],
                partial: false,
            }),
            ToClient::AgentFiles(AgentFiles {
                req: 26,
                session: 9,
                query: String::new(),
                paths: Vec::new(),
                partial: true,
            }),
            ToClient::Dirs(Dirs {
                req: 28,
                checked: vec![Some("/home/u/src".into()), None],
                complete: Some(DirCompletion {
                    path: "/home/u/s".into(),
                    dir: None,
                    names: vec!["src".into(), "Sites".into()],
                    partial: false,
                }),
            }),
            ToClient::Dirs(Dirs {
                req: 29,
                checked: Vec::new(),
                complete: Some(DirCompletion {
                    path: "~/".into(),
                    dir: Some("/home/u".into()),
                    names: Vec::new(),
                    partial: true,
                }),
            }),
            ToClient::ServerStatus(ServerStatus {
                req: 6,
                core_version: "0.3.0".into(),
                core_build: "abc123".into(),
                protocols: PROTOCOLS,
                holder_protocols: VersionRange::new(1, 1),
                pid: 4242,
                uptime_secs: 61,
                clients: 2,
                holders: vec![HolderStatus {
                    pid: 4243,
                    build: "abc123".into(),
                    protocol: 1,
                    sessions: 2,
                    draining: false,
                }],
            }),
            ToClient::Ok(Request { req: 7 }),
            ToClient::Process(Process {
                session: 7,
                name: Some("vim".into()),
                cwd: Some("/home/u/src".into()),
            }),
            ToClient::Process(Process {
                session: 8,
                name: None,
                cwd: None,
            }),
            ToClient::UsageLedger(usage_ledger()),
            ToClient::UsageLedger(UsageLedger { req: 37, ..Default::default() }),
            // `agents-billing-plan`: asked for, and none to list.
            ToClient::UsageLedger(UsageLedger { req: 54, listed: Some(Vec::new()), ..Default::default() }),
            // `agents-quota-status`.
            ToClient::Quota(Quota { req: 38, limits: usage_ledger().limits }),
            ToClient::Quota(Quota { req: 39, limits: Vec::new() }),
            // `agents-git-status`.
            ToClient::Git(Git { req: Some(40), dir: "/srv/app/src".into(), state: GitState::Repo(Box::new(git_repo())) }),
            ToClient::Git(Git {
                req: None,
                dir: "/srv/new".into(),
                state: GitState::Repo(Box::new(GitRepo {
                    head: Head::Unborn { name: "main".into() },
                    oid: None,
                    upstream: None,
                    worktree: None,
                    top: None,
                    prefix: None,
                    staged: 0,
                    unstaged: 0,
                    conflicted: 0,
                    untracked: None,
                    changed: 0,
                    lines: None,
                    partial: false,
                })),
            }),
            ToClient::Git(Git { req: Some(41), dir: "/tmp".into(), state: GitState::NotARepo }),
            ToClient::Git(Git { req: None, dir: "/srv/app".into(), state: GitState::NoGit }),
            ToClient::Git(Git {
                req: Some(42),
                dir: "/srv/app".into(),
                state: GitState::Refused { message: "fatal: detected dubious ownership in repository at '/srv/app'".into() },
            }),
            ToClient::Git(Git { req: Some(43), dir: "/srv/big".into(), state: GitState::TimedOut }),
        ]
    }

    /// A repository's state with every field (`agents-git-status`).
    pub fn git_repo() -> GitRepo {
        GitRepo {
            head: Head::Detached { oid: "a1b2c3d4e5f60718293a4b5c6d7e8f9012345678".into() },
            oid: Some("a1b2c3d4e5f60718293a4b5c6d7e8f9012345678".into()),
            upstream: Some(Upstream { name: "origin/main".into(), ahead: 2, behind: 1, gone: true }),
            worktree: Some(Worktree { name: "feature-x".into(), path: "/srv/app-wt".into(), main: "/srv/app".into() }),
            top: Some("/srv/app-wt".into()),
            prefix: Some("src".into()),
            staged: 1,
            unstaged: 3,
            conflicted: 1,
            untracked: Some(2),
            changed: 6,
            lines: Some(GitLines { added: 120, removed: 34 }),
            partial: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::samples::*;
    use super::*;

    fn roundtrip_wire<T>(message: &T, encode: impl Fn(&T) -> io::Result<Frame>) -> Frame {
        let frame = encode(message).unwrap();
        let mut bytes = Vec::new();
        frame.write_to(&mut bytes).unwrap();
        Frame::read_from(&mut bytes.as_slice()).unwrap()
    }

    #[test]
    fn every_client_message_roundtrips() {
        let messages = to_core();
        let mut types: Vec<u8> = Vec::new();
        for message in &messages {
            let frame = roundtrip_wire(message, ToCore::encode);
            types.push(frame.msg_type);
            assert_eq!(&ToCore::decode(&frame).unwrap(), message);
        }
        // 25 is retired (`agents-prompt-images`).
        for expected in (MSG_DATA..=MSG_AGENT_UPLOAD_END)
            .filter(|kind| *kind != 25)
            .chain([MSG_AGENT_LIST, MSG_AGENT_CHOOSE, MSG_AGENT_FIND_FILES, MSG_AGENT_DISMISS_PLAN, MSG_FIND_DIRS])
            .chain([MSG_AGENT_RETRY, MSG_AGENT_CLEAR, MSG_AGENT_REPLY, MSG_USAGE])
            .chain(MSG_AGENT_REWIND..=MSG_AGENT_RENAME)
            .chain(MSG_AGENT_WATCH..=MSG_AGENT_GOAL)
            .chain([MSG_GIT_STATUS, MSG_QUOTA_READ, MSG_AGENT_SEND_NOW, MSG_AGENT_REMOTE])
            .chain(MSG_AGENT_RULES..=MSG_AGENT_RULE_TRY)
        {
            assert!(types.contains(&expected), "no sample of type {expected}");
        }
    }

    #[test]
    fn every_core_message_roundtrips() {
        let mut types: Vec<u8> = Vec::new();
        for message in &to_client() {
            let frame = roundtrip_wire(message, ToClient::encode);
            types.push(frame.msg_type);
            assert_eq!(&ToClient::decode(&frame).unwrap(), message);
        }
        assert!(types.contains(&MSG_DATA));
        for expected in MSG_WELCOME..=MSG_AGENT_RULE_TRIED {
            assert!(types.contains(&expected), "no sample of type {expected}");
        }
    }

    #[test]
    fn data_starts_with_the_session_id() {
        let frame = ToClient::Data(Data {
            session: 0x0000_0102,
            bytes: b"ok".to_vec(),
        })
        .encode()
        .unwrap();
        assert_eq!(frame.msg_type, MSG_DATA);
        assert_eq!(frame.payload, [0, 0, 1, 2, b'o', b'k']);

        let short = Frame::new(MSG_DATA, vec![0, 0, 1]).unwrap();
        assert_eq!(
            ToCore::decode(&short).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        assert!(ToClient::decode(&short).is_err());
    }

    #[test]
    fn json_messages_use_the_documented_field_names() {
        let frame = ToCore::Kill(Kill {
            req: 4,
            target: KillTarget::Session(3),
        })
        .encode()
        .unwrap();
        assert_eq!(frame.payload, br#"{"req":4,"target":{"session":3}}"#);
        let frame = ToCore::Kill(Kill {
            req: 5,
            target: KillTarget::All,
        })
        .encode()
        .unwrap();
        assert_eq!(frame.payload, br#"{"req":5,"target":"all"}"#);
    }

    #[test]
    fn unknown_fields_are_ignored() {
        let frame = Frame::new(
            MSG_HELLO,
            br#"{"min":1,"max":2,"client_version":"9","client_token":"t","future":{"x":[1]}}"#
                .to_vec(),
        )
        .unwrap();
        assert_eq!(
            ToCore::decode(&frame).unwrap(),
            ToCore::Hello(Hello {
                min: 1,
                max: 2,
                client_version: "9".into(),
                client_token: "t".into(),
                ..Default::default()
            })
        );
        let frame = Frame::new(MSG_OK, br#"{"req":9,"note":"later"}"#.to_vec()).unwrap();
        assert_eq!(
            ToClient::decode(&frame).unwrap(),
            ToClient::Ok(Request { req: 9 })
        );
    }

    #[test]
    fn missing_optional_fields_take_defaults() {
        let frame = Frame::new(MSG_SPAWN, br#"{"req":1,"cols":80,"rows":24}"#.to_vec()).unwrap();
        assert_eq!(
            ToCore::decode(&frame).unwrap(),
            ToCore::Spawn(Spawn {
                req: 1,
                command: None,
                args: Vec::new(),
                cwd: None,
                env: BTreeMap::new(),
                cols: 80,
                rows: 24,
                cell_w: 0,
                cell_h: 0,
                scrollback: 0,
                policy: Policy::Kill,
                profile: None,
                cwd_required: false,
            })
        );
        let frame = Frame::new(MSG_ERROR, br#"{"message":"m"}"#.to_vec()).unwrap();
        assert_eq!(
            ToClient::decode(&frame).unwrap(),
            ToClient::Error(ErrorMessage {
                req: None,
                session: None,
                message: "m".into(),
                picture: None,
            })
        );
        let frame = Frame::new(MSG_REPLAY_START, br#"{"session":2,"pid":9}"#.to_vec()).unwrap();
        assert_eq!(
            ToClient::decode(&frame).unwrap(),
            ToClient::ReplayStart(ReplayStart {
                req: None,
                session: 2,
                pid: 9,
            })
        );
    }

    #[test]
    fn required_fields_and_bad_json_are_invalid_data() {
        for (msg_type, payload) in [
            (MSG_SPAWN, &br#"{"cols":80,"rows":24}"#[..]),
            (MSG_RESIZE, br#"{"cols":80,"rows":24}"#),
            (MSG_KILL, br#"{"req":1,"target":"some"}"#),
            (MSG_HELLO, br#"{"min":-1,"max":1,"client_token":"t"}"#),
            (MSG_LIST, b""),
            (MSG_LIST, b"\"req\""),
            (MSG_LIST, br#"{"req":"1"}"#),
            (MSG_STOP, b"{\"req\":1"),
        ] {
            let frame = Frame::new(msg_type, payload.to_vec()).unwrap();
            let error = ToCore::decode(&frame).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidData, "{error}");
        }
    }

    /// OpenSpec change `agents-prompt-images`, task 1.2: a piece of the
    /// largest size fits one `AGENT_UPLOAD_CHUNK` and one `ATTACHMENT`
    /// frame, with every number at its largest; one byte more is refused
    /// by the encoder, and a frame carrying it by the decoder.
    #[test]
    fn a_piece_of_the_largest_size_fits_one_frame() {
        let data = vec![0xa5; MAX_PIECE];
        let chunk = ToCore::AgentUploadChunk(AgentUploadChunk { session: u32::MAX, upload: u64::MAX, data: data.clone() });
        let frame = chunk.encode().expect("fits a frame");
        assert_eq!(ToCore::decode(&frame).unwrap(), chunk);
        let piece = ToClient::Attachment(AttachmentPiece {
            req: u64::MAX,
            session: u32::MAX,
            id: u64::MAX,
            offset: u64::MAX - MAX_PIECE as u64,
            total: u64::MAX,
            data,
        });
        let frame = piece.encode().expect("fits a frame");
        assert_eq!(frame.payload.len(), crate::MAX_FRAME_PAYLOAD_SIZE);
        assert_eq!(ToClient::decode(&frame).unwrap(), piece);

        let over = vec![0; MAX_PIECE + 1];
        let chunk = ToCore::AgentUploadChunk(AgentUploadChunk { session: 1, upload: 1, data: over.clone() });
        assert_eq!(chunk.encode().unwrap_err().kind(), io::ErrorKind::InvalidInput);
        let piece = AttachmentPiece { req: 1, session: 1, id: 1, offset: 0, total: 0, data: over.clone() };
        assert_eq!(ToClient::Attachment(piece).encode().unwrap_err().kind(), io::ErrorKind::InvalidInput);
        // A chunk's header is shorter, so a frame can carry more than a
        // piece: the decoder refuses it.
        let mut payload = vec![0, 0, 0, 1];
        payload.extend_from_slice(&1u64.to_be_bytes());
        payload.extend_from_slice(&over);
        let frame = Frame::new(MSG_AGENT_UPLOAD_CHUNK, payload).unwrap();
        assert_eq!(ToCore::decode(&frame).unwrap_err().kind(), io::ErrorKind::InvalidData);
    }

    /// Task 1.2: the binary messages are their numbers, big-endian, then
    /// the bytes; a payload too short for its numbers is invalid data
    /// naming the message.
    #[test]
    fn the_binary_attachment_messages_are_numbers_then_bytes() {
        let frame = ToCore::AgentUploadChunk(AgentUploadChunk { session: 5, upload: 2, data: b"ab".to_vec() })
            .encode()
            .unwrap();
        assert_eq!((frame.msg_type, &frame.payload[..]), (28, &b"\0\0\0\x05\0\0\0\0\0\0\0\x02ab"[..]));
        let frame = ToClient::Attachment(AttachmentPiece { req: 4, session: 5, id: 3, offset: 1, total: 3, data: b"k".to_vec() })
            .encode()
            .unwrap();
        let mut expected = vec![0, 0, 0, 5];
        for number in [4u64, 3, 1, 3] {
            expected.extend_from_slice(&number.to_be_bytes());
        }
        expected.push(b'k');
        assert_eq!((frame.msg_type, &frame.payload[..]), (44, &expected[..]));
        for len in [0, 3, 4, 11] {
            let frame = Frame::new(MSG_AGENT_UPLOAD_CHUNK, vec![0; len]).unwrap();
            let error = ToCore::decode(&frame).unwrap_err();
            assert!(error.to_string().contains("AGENT_UPLOAD_CHUNK"), "{error}");
        }
        for len in [0, 4, 35] {
            let frame = Frame::new(MSG_ATTACHMENT, vec![0; len]).unwrap();
            let error = ToClient::decode(&frame).unwrap_err();
            assert!(error.to_string().contains("ATTACHMENT"), "{error}");
        }
        // An empty piece: the end of the file, or one past it.
        let frame = Frame::new(MSG_ATTACHMENT, vec![0; 36]).unwrap();
        assert_eq!(
            ToClient::decode(&frame).unwrap(),
            ToClient::Attachment(AttachmentPiece { req: 0, session: 0, id: 0, offset: 0, total: 0, data: Vec::new() })
        );
        let past = AttachmentPiece { req: 1, session: 1, id: 1, offset: 9, total: 3, data: Vec::new() };
        let frame = ToClient::Attachment(past.clone()).encode().unwrap();
        assert_eq!(ToClient::decode(&frame).unwrap(), ToClient::Attachment(past));
    }

    /// `remotes-pace-transfers`, task 1.1: what each paced field and the
    /// acknowledgement are on the wire. A length of 0 is refused, and one
    /// over a piece is cut to it.
    #[test]
    fn paced_transfers_ask_and_acknowledge() {
        let begin = AgentUploadBegin { req: 4, session: 5, upload: 4, kind: UploadKind::Png, name: "a".into(), bytes: 3, acks: true };
        let frame = ToCore::AgentUploadBegin(begin).encode().unwrap();
        assert_eq!(
            String::from_utf8_lossy(&frame.payload),
            r#"{"req":4,"session":5,"upload":4,"kind":"png","name":"a","bytes":3,"acks":true}"#
        );
        let got = ToClient::AgentUploadGot(AgentUploadGot { session: 5, upload: 2, got: 258 });
        let frame = got.encode().unwrap();
        assert_eq!((frame.msg_type, &frame.payload[..]), (52, &b"\0\0\0\x05\0\0\0\0\0\0\0\x02\0\0\0\0\0\0\x01\x02"[..]));
        assert_eq!(ToClient::decode(&frame).unwrap(), got);
        for len in [0, 3, 4, 12, 19, 21, 28] {
            let error = ToClient::decode(&Frame::new(MSG_AGENT_UPLOAD_GOT, vec![0; len]).unwrap()).unwrap_err();
            assert!(error.kind() == io::ErrorKind::InvalidData && error.to_string().contains("AGENT_UPLOAD_GOT"), "{len}: {error}");
        }

        let read = |length: &str| {
            let payload = format!(r#"{{"req":4,"session":5,"id":3{length}}}"#).into_bytes();
            ToCore::decode(&Frame::new(MSG_AGENT_READ_ATTACHMENT, payload).unwrap())
        };
        for (length, most) in [("", MAX_PIECE as u64), (r#","length":1"#, 1), (r#","length":32768"#, 32_768), (r#","length":18446744073709551615"#, MAX_PIECE as u64)] {
            let Ok(ToCore::AgentReadAttachment(asked)) = read(length) else { panic!("{length}") };
            assert_eq!(asked.most(), most, "{length}");
        }
        for wrong in [r#","length":0"#, r#","length":-1"#, r#","length":"1""#] {
            assert_eq!(read(wrong).unwrap_err().kind(), io::ErrorKind::InvalidData, "{wrong}");
        }
        let asked = AgentReadAttachment { req: 4, session: 5, store: KeptStore::Attachments, id: 3, offset: 0, length: NonZeroU64::new(9), within: None };
        assert_eq!(ToCore::AgentReadAttachment(asked).encode().unwrap().payload, br#"{"req":4,"session":5,"id":3,"length":9}"#);
    }

    /// `agents-small-thumbnails`, task 2.1: a small picture is asked for by
    /// its edge, of a sent file alone; an edge outside its bounds, and one of
    /// an attachment, are refused where they are read. Each reason there is
    /// none is left out when there is no reason to give.
    #[test]
    fn a_small_picture_is_asked_for_by_an_edge_in_its_bounds() {
        let read = |rest: &str| {
            let payload = format!(r#"{{"req":4,"session":5,"id":3{rest}}}"#).into_bytes();
            ToCore::decode(&Frame::new(MSG_AGENT_READ_ATTACHMENT, payload).unwrap())
        };
        for (px, edge) in [(16, PictureEdge::new(16)), (264, PictureEdge::new(264)), (512, PictureEdge::new(512))] {
            let Ok(ToCore::AgentReadAttachment(asked)) = read(&format!(r#","store":"sent","within":{px}"#)) else { panic!("{px}") };
            assert!(asked.within == edge && edge.is_some_and(|edge| edge.px() == px), "{px}");
        }
        for wrong in ["0", "15", "513", "4294967295", "4294967296", "-1", "264.5", r#""264""#, "true", "[]"] {
            assert_eq!(read(&format!(r#","store":"sent","within":{wrong}"#)).unwrap_err().kind(), io::ErrorKind::InvalidData, "{wrong}");
        }
        assert_eq!(read(r#","within":264"#).unwrap_err().kind(), io::ErrorKind::InvalidData, "an attachment");
        let asked = AgentReadAttachment { req: 4, session: 5, store: KeptStore::Sent, id: 3, offset: 0, length: None, within: PictureEdge::new(264) };
        assert_eq!(ToCore::AgentReadAttachment(asked).encode().unwrap().payload, br#"{"req":4,"session":5,"store":"sent","id":3,"within":264}"#);
        let refused = |picture| ToClient::Error(ErrorMessage { req: Some(4), session: Some(5), message: "m".into(), picture });
        for (picture, said) in [
            (None, ""),
            (Some(NoPicture::Undrawable), r#","picture":"undrawable""#),
            (Some(NoPicture::Unavailable), r#","picture":"unavailable""#),
        ] {
            let frame = refused(picture).encode().unwrap();
            assert_eq!(String::from_utf8_lossy(&frame.payload), format!(r#"{{"req":4,"session":5,"message":"m"{said}}}"#));
            assert_eq!(ToClient::decode(&frame).unwrap(), refused(picture));
        }
        let odd = Frame::new(MSG_ERROR, br#"{"message":"m","picture":"later"}"#.to_vec()).unwrap();
        assert_eq!(ToClient::decode(&odd).unwrap_err().kind(), io::ErrorKind::InvalidData);
    }

    /// A security review of `agents-prompt-images`: a piece whose bytes
    /// run past the total it claims, or whose end overflows, is refused by
    /// the encoder and, from a faulty or hostile server, by the decoder.
    #[test]
    fn a_piece_past_its_total_is_refused() {
        let piece = |offset: u64, total: u64| AttachmentPiece { req: 1, session: 2, id: 3, offset, total, data: b"abcd".to_vec() };
        assert!(ToClient::Attachment(piece(0, 4)).encode().is_ok());
        assert!(ToClient::Attachment(piece(6, 10)).encode().is_ok());
        for (offset, total) in [(1, 4), (0, 3), (u64::MAX - 1, u64::MAX)] {
            assert_eq!(ToClient::Attachment(piece(offset, total)).encode().unwrap_err().kind(), io::ErrorKind::InvalidInput);
            let mut payload = 2u32.to_be_bytes().to_vec();
            for number in [1u64, 3, offset, total] {
                payload.extend_from_slice(&number.to_be_bytes());
            }
            payload.extend_from_slice(b"abcd");
            let frame = Frame::new(MSG_ATTACHMENT, payload).unwrap();
            let error = ToClient::decode(&frame).unwrap_err();
            assert!(error.kind() == io::ErrorKind::InvalidData && error.to_string().contains("past its total"), "{error}");
        }
    }

    /// `agents-git-status` decision 4: `GIT`'s state is tagged `kind`, its
    /// absent fields left out, an unknown kind refused, and the largest one
    /// fits a frame.
    #[test]
    fn git_states_are_tagged_and_the_largest_fits_a_frame() {
        assert_eq!(
            ToCore::GitStatus(GitStatus { req: 4, dir: "/srv/app".into(), command: None }).encode().unwrap().payload,
            br#"{"req":4,"dir":"/srv/app"}"#
        );
        let wrapped = GitStatus { req: 4, dir: "/a".into(), command: Some(vec!["git".into(), "-c".into(), "x=y".into()]) };
        assert_eq!(ToCore::GitStatus(wrapped).encode().unwrap().payload, br#"{"req":4,"dir":"/a","command":["git","-c","x=y"]}"#);
        let pushed = ToClient::Git(Git { req: None, dir: "/tmp".into(), state: GitState::NotARepo });
        assert_eq!(pushed.encode().unwrap().payload, br#"{"dir":"/tmp","state":{"kind":"not_a_repo"}}"#);
        let refused = ToClient::Git(Git { req: Some(2), dir: "/a".into(), state: GitState::Refused { message: "no".into() } });
        assert_eq!(refused.encode().unwrap().payload, br#"{"req":2,"dir":"/a","state":{"kind":"refused","message":"no"}}"#);
        let clean = GitRepo {
            head: Head::Branch { name: "main".into() },
            oid: Some("a1".into()),
            upstream: None,
            worktree: None,
            top: Some("/a".into()),
            prefix: Some(String::new()),
            staged: 0,
            unstaged: 0,
            conflicted: 0,
            untracked: Some(0),
            changed: 0,
            lines: None,
            partial: false,
        };
        assert_eq!(
            serde_json::to_string(&GitState::Repo(Box::new(clean.clone()))).unwrap(),
            r#"{"kind":"repo","head":{"kind":"branch","name":"main"},"oid":"a1","top":"/a","prefix":"","staged":0,"unstaged":0,"conflicted":0,"untracked":0,"changed":0}"#
        );
        // Counts may be left out; the head is required.
        let bare: GitState = serde_json::from_str(r#"{"kind":"repo","head":{"kind":"unborn","name":"main"}}"#).unwrap();
        assert!(matches!(bare, GitState::Repo(repo) if matches!(*repo, GitRepo { staged: 0, untracked: None, changed: 0, .. })));
        for payload in [
            &br#"{"dir":"/a","state":{"kind":"stashed"}}"#[..],
            br#"{"dir":"/a","state":{}}"#,
            br#"{"dir":"/a","state":{"kind":"repo"}}"#,
            br#"{"dir":"/a","state":{"kind":"repo","head":{"kind":"tag","name":"v1"}}}"#,
            br#"{"dir":"/a","state":{"kind":"refused"}}"#,
            br#"{"state":{"kind":"no_git"}}"#,
            br#"{"dir":"/a","state":{"kind":"repo","head":{"kind":"branch","name":"m"},"staged":-1}}"#,
        ] {
            let frame = Frame::new(MSG_GIT, payload.to_vec()).unwrap();
            let error = ToClient::decode(&frame).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidData, "{payload:?}");
        }
        for payload in [
            &br#"{"req":1}"#[..],
            br#"{"dir":"/a"}"#,
            br#"{"req":1,"dir":1}"#,
            br#"{"req":1,"dir":"/a","command":"git"}"#,
            br#"{"req":1,"dir":"/a","command":[1]}"#,
        ] {
            assert!(ToCore::decode(&Frame::new(MSG_GIT_STATUS, payload.to_vec()).unwrap()).is_err(), "{payload:?}");
        }
        // The largest command at its bounds fits a frame with the largest
        // directory.
        let word = "\u{1}".repeat(MAX_DIR_PATH);
        let largest_ask = ToCore::GitStatus(GitStatus {
            req: RequestId::MAX,
            dir: word.clone(),
            command: Some(vec![word.clone(); MAX_GIT_COMMAND_WORDS]),
        });
        assert_eq!(ToCore::decode(&largest_ask.encode().unwrap()).unwrap(), largest_ask);
        // Every text at its bound, of a character JSON escapes to six bytes.
        let text = "\u{1}".repeat(MAX_GIT_TEXT);
        let largest = ToClient::Git(Git {
            req: Some(RequestId::MAX),
            dir: text.clone(),
            state: GitState::Repo(Box::new(GitRepo {
                head: Head::Detached { oid: text.clone() },
                oid: Some(text.clone()),
                upstream: Some(Upstream { name: text.clone(), ahead: u32::MAX, behind: u32::MAX, gone: true }),
                worktree: Some(Worktree { name: text.clone(), path: text.clone(), main: text.clone() }),
                top: Some(text.clone()),
                prefix: Some(text.clone()),
                staged: u32::MAX,
                unstaged: u32::MAX,
                conflicted: u32::MAX,
                untracked: Some(u32::MAX),
                changed: u32::MAX,
                lines: Some(GitLines { added: u32::MAX, removed: u32::MAX }),
                partial: true,
            })),
        });
        let frame = largest.encode().unwrap();
        assert_eq!(ToClient::decode(&frame).unwrap(), largest);
        let message = "\u{1}".repeat(MAX_GIT_MESSAGE);
        let refusal = ToClient::Git(Git { req: Some(RequestId::MAX), dir: text, state: GitState::Refused { message } });
        assert!(refusal.encode().is_ok());
    }

    /// `agents-git-status` decision 1: a git command has its program first,
    /// at most its words, each within its bound and with no NUL.
    #[test]
    fn a_git_command_has_a_program_and_stays_within_its_bounds() {
        let words = |words: &[&str]| words.iter().map(|word| word.to_string()).collect::<Vec<_>>();
        assert_eq!(check_git_command(&words(&[DEFAULT_GIT_COMMAND])), Ok(()));
        assert_eq!(check_git_command(&words(&["git", "-c", "core.fsmonitor=false"])), Ok(()));
        assert_eq!(check_git_command(&words(&["/home/u/bin/git-wrapper", ""])), Ok(()), "an empty argument is an argument");
        for program in ["/usr/bin/git", "C:\\Program Files\\Git\\cmd\\git.exe", "c:/git/git.exe", "\\\\host\\share\\git.exe", "git.exe", "git-wrapper"] {
            assert_eq!(check_git_command(&words(&[program, "status"])), Ok(()), "{program}");
        }
        for program in ["./git", "bin/git-safe", "../git", "sub\\git.exe", ".\\git", "C:git", "C:"] {
            let refused = check_git_command(&words(&[program]));
            assert!(refused.as_ref().is_err_and(|why| why.contains("relative path")), "{program}: {refused:?}");
        }
        assert_eq!(check_git_command(&[]), Err("a git command names its program first, and this one is empty".into()));
        assert_eq!(check_git_command(&words(&["", "status"])), Err("a git command's program is an empty string".into()));
        let many = vec!["git".to_string(); MAX_GIT_COMMAND_WORDS + 1];
        assert_eq!(check_git_command(&many), Err(format!("a git command has at most 16 words, not {}", MAX_GIT_COMMAND_WORDS + 1)));
        assert_eq!(check_git_command(&many[1..]), Ok(()));
        let long = vec!["git".to_string(), "x".repeat(MAX_DIR_PATH + 1)];
        assert_eq!(check_git_command(&long), Err(format!("a git command's word is at most 4096 bytes, not {}", MAX_DIR_PATH + 1)));
        assert_eq!(check_git_command(&words(&["git", "a\0b"])), Err("a git command's word holds a NUL".into()));
    }

    #[test]
    fn unknown_and_wrong_direction_types_are_invalid_data() {
        for msg_type in [0, 23, 25, 30, MSG_WELCOME, MSG_OK, MSG_PROCESS, MSG_TRANSCRIPT, 43, MSG_ATTACHMENT, 45, 46, MSG_AGENT_FORKED, MSG_USAGE_LEDGER, MSG_GIT, MSG_AGENT_UPLOAD_GOT, MSG_AGENT_RULE_TRIED, 63, 66, 80, 87, 255] {
            let frame = Frame::new(msg_type, b"{}".to_vec()).unwrap();
            let error = ToCore::decode(&frame).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        }
        for msg_type in [
            0,
            MSG_HELLO,
            MSG_REPARENT,
            MSG_SPAWN_AGENT,
            MSG_AGENT_RESEND,
            MSG_AGENT_RESTART,
            MSG_AGENT_LOGIN,
            MSG_AGENT_LIST,
            MSG_AGENT_CHOOSE,
            MSG_AGENT_SET_OPTION,
            25,
            MSG_AGENT_READ_ATTACHMENT,
            MSG_AGENT_UPLOAD_BEGIN,
            MSG_AGENT_UPLOAD_CHUNK,
            MSG_AGENT_UPLOAD_END,
            MSG_AGENT_FIND_FILES,
            MSG_AGENT_DISMISS_PLAN,
            MSG_FIND_DIRS,
            MSG_USAGE,
            MSG_GIT_STATUS,
            MSG_AGENT_SEND_NOW,
            MSG_AGENT_REMOTE,
            MSG_AGENT_RULES,
            MSG_AGENT_RULES_PAUSE,
            MSG_AGENT_RULE_TRY,
            MSG_AGENT_REWIND,
            MSG_AGENT_RENAME,
            MSG_AGENT_WATCH,
            MSG_AGENT_STOP_TASK,
            MSG_AGENT_GOAL,
            43,
            255,
        ] {
            let frame = Frame::new(msg_type, b"{}".to_vec()).unwrap();
            assert!(ToClient::decode(&frame).is_err());
        }
    }

    /// `agents-usage-ledger` decision 11: absent figures and fields are
    /// left out, a cost is a map of currency to nano amount, and `since` is
    /// optional.
    #[test]
    fn usage_messages_use_the_documented_field_names() {
        assert_eq!(ToCore::Usage(Usage { req: 3, ..Default::default() }).encode().unwrap().payload, br#"{"req":3}"#);
        assert_eq!(
            ToCore::Usage(Usage { req: 3, since: Some(20_430), ..Default::default() }).encode().unwrap().payload,
            br#"{"req":3,"since":20430}"#
        );
        // `agents-billing-plan` decision 8.
        assert_eq!(
            ToCore::Usage(Usage { req: 3, since: Some(20_758), until: Some(20_787), conversations: true }).encode().unwrap().payload,
            br#"{"req":3,"since":20758,"until":20787,"conversations":true}"#
        );
        assert_eq!(
            ToClient::UsageLedger(UsageLedger { req: 3, ..Default::default() }).encode().unwrap().payload,
            br#"{"req":3,"rows":[],"limits":[],"conversations":0}"#
        );
        let row = UsageLedger {
            req: 4,
            rows: vec![UsageRow {
                profile: Some("Codex".into()),
                agent: "codex-acp".into(),
                title: None,
                model: None,
                figures: UsageFigures {
                    input: Some(0),
                    turns: Some(2),
                    cost: BTreeMap::from([("USD".into(), 5), ("EUR".into(), 7)]),
                    ..Default::default()
                },
            }],
            conversations: 1,
            ..Default::default()
        };
        assert_eq!(
            ToClient::UsageLedger(row.clone()).encode().unwrap().payload,
            br#"{"req":4,"rows":[{"profile":"Codex","agent":"codex-acp","figures":{"input":0,"turns":2,"cost":{"EUR":7,"USD":5}}}],"limits":[],"conversations":1}"#
        );
        // Everything but `req` may be left out by the core.
        let bare = Frame::new(MSG_USAGE_LEDGER, br#"{"req":4}"#.to_vec()).unwrap();
        assert_eq!(ToClient::decode(&bare).unwrap(), ToClient::UsageLedger(UsageLedger { req: 4, ..Default::default() }));
        for payload in [&br#"{}"#[..], br#"{"req":4,"rows":[{"figures":{"input":-1}}]}"#, br#"{"req":4,"limits":[{"agent":"a"}]}"#] {
            let frame = Frame::new(MSG_USAGE_LEDGER, payload.to_vec()).unwrap();
            assert!(ToClient::decode(&frame).is_err(), "{}", String::from_utf8_lossy(payload));
        }
        for payload in [&br#"{}"#[..], br#"{"req":3,"since":-1}"#, br#"{"req":3,"since":"20430"}"#] {
            let frame = Frame::new(MSG_USAGE, payload.to_vec()).unwrap();
            assert!(ToCore::decode(&frame).is_err(), "{}", String::from_utf8_lossy(payload));
        }
    }

    /// `agents-billing-plan` decision 8: a cost is split by how it was paid
    /// for, a list asked for is there even when empty, and an `auto`
    /// billing is left out of a spawn and a restart.
    #[test]
    fn billing_fields_are_left_out_when_unset() {
        let ledger = UsageLedger {
            req: 4,
            rows: vec![UsageRow {
                agent: "a".into(),
                figures: UsageFigures {
                    cost: BTreeMap::from([("USD".into(), 1)]),
                    billed: BTreeMap::from([("USD".into(), 2)]),
                    subscription: BTreeMap::from([("USD".into(), 3)]),
                    ..Default::default()
                },
                ..Default::default()
            }],
            listed: Some(Vec::new()),
            ..Default::default()
        };
        assert_eq!(
            ToClient::UsageLedger(ledger).encode().unwrap().payload,
            br#"{"req":4,"rows":[{"agent":"a","figures":{"cost":{"USD":1},"billed":{"USD":2},"subscription":{"USD":3}}}],"limits":[],"conversations":0,"listed":[]}"#
        );
        let text = |message: ToCore| String::from_utf8(message.encode().unwrap().payload).unwrap();
        for (setting, word) in [
            (BillingSetting::Auto, None),
            (BillingSetting::Subscription, Some(r#""billing":"subscription""#)),
            (BillingSetting::Api, Some(r#""billing":"api""#)),
        ] {
            let spawn = text(ToCore::SpawnAgent(SpawnAgent { req: 1, billing: setting, ..Default::default() }));
            let restart = text(ToCore::AgentRestart(AgentRestart { req: 1, billing: setting, ..Default::default() }));
            for sent in [spawn, restart] {
                assert_eq!(sent.contains("billing"), word.is_some(), "{sent}");
                assert!(word.is_none_or(|word| sent.contains(word)), "{sent}");
            }
        }
    }

    /// `agents-mcp-server` task 2.4: `tools` is left out when false, so an
    /// older spawn and restart encode as they did, and read as false.
    #[test]
    fn tools_is_left_out_of_a_spawn_and_a_restart_that_ask_for_none() {
        let text = |message: ToCore| String::from_utf8(message.encode().unwrap().payload).unwrap();
        let spawn = |tools| text(ToCore::SpawnAgent(SpawnAgent { req: 1, tools, ..Default::default() }));
        let restart = |tools| text(ToCore::AgentRestart(AgentRestart { req: 1, tools, ..Default::default() }));
        assert_eq!(spawn(false), r#"{"req":1,"command":"","args":[],"cwd":null,"env":{},"policy":"kill"}"#);
        assert_eq!(restart(false), r#"{"req":1,"session":0,"command":"","args":[],"env":{}}"#);
        for sent in [spawn(true), restart(true)] {
            assert!(sent.ends_with(r#","tools":true}"#), "{sent}");
        }
        for (msg_type, payload) in [(MSG_SPAWN_AGENT, spawn(false)), (MSG_AGENT_RESTART, restart(false))] {
            let read = ToCore::decode(&Frame::new(msg_type, payload.into_bytes()).unwrap()).unwrap();
            assert!(!matches!(
                read,
                ToCore::SpawnAgent(SpawnAgent { tools: true, .. }) | ToCore::AgentRestart(AgentRestart { tools: true, .. })
            ));
        }
    }

    #[test]
    fn hello_is_answered_with_the_highest_common_version() {
        let hello = |min, max| Hello {
            min,
            max,
            client_token: "t".into(),
            ..Default::default()
        };
        assert_eq!(answer_hello(&hello(1, 1), PROTOCOLS), Ok(1));
        assert_eq!(answer_hello(&hello(1, 2), PROTOCOLS), Ok(2));
        assert_eq!(answer_hello(&hello(1, 4), VersionRange::new(1, 3)), Ok(3));
        assert_eq!(answer_hello(&hello(1, 3), PROTOCOLS), Ok(3));
        assert_eq!(answer_hello(&hello(1, 4), PROTOCOLS), Ok(4));
        let error = answer_hello(&hello(5, 6), PROTOCOLS).unwrap_err();
        assert!(error.message.contains("5–6"), "{}", error.message);
        assert!(error.message.contains("supported 1–4"), "{}", error.message);
        assert_eq!(error.req, None);
        // A core that still speaks only protocol 1 refuses a client that
        // speaks only 2.
        let error = answer_hello(&hello(2, 2), VersionRange::new(1, 1)).unwrap_err();
        assert!(error.message.contains("supported 1"), "{}", error.message);
    }

    /// A client that speaks 1–3 and a core of the previous release (1–2)
    /// agree on 2: the client then sends no `SET_LAYOUT`.
    #[test]
    fn a_protocol_3_client_and_a_protocol_2_core_agree_on_2() {
        let client = Hello {
            min: 1,
            max: 3,
            client_token: "t".into(),
            ..Default::default()
        };
        assert_eq!(answer_hello(&client, VersionRange::new(1, 2)), Ok(2));
        assert_eq!(answer_hello(&client, PROTOCOLS), Ok(3));
    }

    /// A client that speaks 1–4 and a core of the previous release (1–3)
    /// agree on 3: the client then starts no agent session.
    #[test]
    fn a_protocol_4_client_and_a_protocol_3_core_agree_on_3() {
        let client = Hello {
            min: PROTOCOLS.min,
            max: PROTOCOLS.max,
            client_token: "t".into(),
            ..Default::default()
        };
        assert_eq!(answer_hello(&client, VersionRange::new(1, 3)), Ok(3));
        assert_eq!(answer_hello(&client, PROTOCOLS), Ok(4));
    }

    #[test]
    fn agent_messages_use_the_documented_field_names() {
        let frame = ToCore::AgentPermission(AgentPermission {
            req: 3,
            session: 2,
            entry: 7,
            option: None,
            thread: None,
        })
        .encode()
        .unwrap();
        assert_eq!(frame.payload, br#"{"req":3,"session":2,"entry":7}"#);
        // A reply's action tags it (`agents-form-elicitation`).
        let frame = ToCore::AgentReply(AgentReply {
            req: 4,
            session: 2,
            entry: 8,
            reply: Reply::Submit { values: BTreeMap::from([("n".into(), serde_json::json!(2))]) },
        })
        .encode()
        .unwrap();
        assert_eq!(frame.payload, br#"{"req":4,"session":2,"entry":8,"reply":{"action":"submit","values":{"n":2}}}"#);
        let frame = ToCore::AgentReply(AgentReply { req: 5, session: 2, entry: 8, reply: Reply::Skip }).encode().unwrap();
        assert_eq!(frame.payload, br#"{"req":5,"session":2,"entry":8,"reply":{"action":"skip"}}"#);
        let frame = ToCore::SpawnAgent(SpawnAgent {
            req: 1,
            command: "agent".into(),
            ..Default::default()
        })
        .encode()
        .unwrap();
        assert_eq!(
            frame.payload,
            br#"{"req":1,"command":"agent","args":[],"cwd":null,"env":{},"policy":"kill"}"#
        );
        // A SPAWN_AGENT without a command decodes, for the core to refuse
        // with a reason.
        let frame = Frame::new(MSG_SPAWN_AGENT, br#"{"req":1}"#.to_vec()).unwrap();
        let ToCore::SpawnAgent(spawn) = ToCore::decode(&frame).unwrap() else {
            panic!("not SPAWN_AGENT");
        };
        assert_eq!(spawn.command, "");
        assert_eq!(spawn.conversation, None);
        assert!(spawn.options.is_empty(), "no starting values");
        // Starting values (OpenSpec change `agents-option-defaults`): an
        // additive field, left out when there are none (above).
        let frame = ToCore::SpawnAgent(SpawnAgent {
            req: 1,
            command: "agent".into(),
            options: vec![
                StartingOption {
                    option: "mode".into(),
                    value: StartingValue::Text { text: "plan".into() },
                },
                StartingOption {
                    option: "fast".into(),
                    value: StartingValue::Flag { on: true },
                },
            ],
            ..Default::default()
        })
        .encode()
        .unwrap();
        assert_eq!(
            frame.payload,
            br#"{"req":1,"command":"agent","args":[],"cwd":null,"env":{},"policy":"kill","options":[{"option":"mode","value":{"kind":"text","text":"plan"}},{"option":"fast","value":{"kind":"flag","on":true}}]}"#
        );
        let ToCore::SpawnAgent(spawn) = ToCore::decode(&frame).unwrap() else {
            panic!("not SPAWN_AGENT");
        };
        assert_eq!(spawn.options.len(), 2);
        for payload in [
            &br#"{"req":1,"command":"a","options":[{"option":"mode"}]}"#[..],
            br#"{"req":1,"command":"a","options":[{"option":"mode","value":{"kind":"slider"}}]}"#,
            br#"{"req":1,"command":"a","options":[{"option":"mode","value":{"kind":"flag","on":"yes"}}]}"#,
            br#"{"req":1,"command":"a","options":{"mode":"plan"}}"#,
        ] {
            let frame = Frame::new(MSG_SPAWN_AGENT, payload.to_vec()).unwrap();
            assert!(ToCore::decode(&frame).is_err(), "{}", String::from_utf8_lossy(payload));
        }
        let frame = ToCore::SpawnAgent(SpawnAgent {
            req: 1,
            command: "agent".into(),
            conversation: Some(AgentConversation {
                id: "s1".into(),
                cwd: "/w".into(),
                kept: Vec::new(),
            }),
            ..Default::default()
        })
        .encode()
        .unwrap();
        assert_eq!(
            frame.payload,
            br#"{"req":1,"command":"agent","args":[],"cwd":null,"env":{},"policy":"kill","conversation":{"id":"s1","cwd":"/w"}}"#
        );
        let frame = ToCore::AgentRestart(AgentRestart {
            req: 2,
            session: 5,
            command: "agent".into(),
            ..Default::default()
        })
        .encode()
        .unwrap();
        assert_eq!(frame.msg_type, 21);
        assert_eq!(
            frame.payload,
            br#"{"req":2,"session":5,"command":"agent","args":[],"env":{}}"#
        );
        // An AGENT_RESTART without a command decodes, for the core to refuse
        // with a reason; without a session it doesn't.
        let frame = Frame::new(MSG_AGENT_RESTART, br#"{"req":2,"session":5}"#.to_vec()).unwrap();
        let ToCore::AgentRestart(restart) = ToCore::decode(&frame).unwrap() else {
            panic!("not AGENT_RESTART");
        };
        assert_eq!(restart.command, "");
        let frame = Frame::new(MSG_AGENT_RESTART, br#"{"req":2}"#.to_vec()).unwrap();
        assert!(ToCore::decode(&frame).is_err());
        // AGENT_LOGIN is type 22 and names its method; without one it
        // doesn't decode.
        let frame = ToCore::AgentLogin(AgentLogin {
            req: 3,
            session: 5,
            method: "chat-gpt".into(),
        })
        .encode()
        .unwrap();
        assert_eq!(frame.msg_type, 22);
        assert_eq!(
            frame.payload,
            br#"{"req":3,"session":5,"method":"chat-gpt"}"#
        );
        for payload in [
            &br#"{"req":3,"session":5}"#[..],
            br#"{"req":3,"method":"m"}"#,
            br#"{"session":5,"method":"m"}"#,
            br#"{"req":3,"session":5,"method":7}"#,
        ] {
            let frame = Frame::new(MSG_AGENT_LOGIN, payload.to_vec()).unwrap();
            assert!(ToCore::decode(&frame).is_err());
        }
        // AGENT_SET_OPTION is type 24, its value tagged by kind; a missing
        // field, a wrong type or an unknown kind doesn't decode.
        let frame = ToCore::AgentSetOption(AgentSetOption {
            req: 4,
            session: 5,
            option: "mode".into(),
            value: OptionValue::Choice {
                value: "plan".into(),
            },
        })
        .encode()
        .unwrap();
        assert_eq!(frame.msg_type, 24);
        assert_eq!(
            frame.payload,
            br#"{"req":4,"session":5,"option":"mode","value":{"kind":"choice","value":"plan"}}"#
        );
        let frame = ToCore::AgentSetOption(AgentSetOption {
            req: 4,
            session: 5,
            option: "fast".into(),
            value: OptionValue::Toggle { on: false },
        })
        .encode()
        .unwrap();
        assert_eq!(
            frame.payload,
            br#"{"req":4,"session":5,"option":"fast","value":{"kind":"toggle","on":false}}"#
        );
        for payload in [
            &br#"{"req":4,"session":5,"option":"mode"}"#[..],
            br#"{"req":4,"session":5,"value":{"kind":"toggle","on":true}}"#,
            br#"{"session":5,"option":"m","value":{"kind":"toggle","on":true}}"#,
            br#"{"req":4,"session":5,"option":7,"value":{"kind":"toggle","on":true}}"#,
            br#"{"req":4,"session":5,"option":"m","value":{"kind":"toggle","on":"yes"}}"#,
            br#"{"req":4,"session":5,"option":"m","value":{"kind":"choice"}}"#,
            br#"{"req":4,"session":5,"option":"m","value":{"kind":"number","value":3}}"#,
            br#"{"req":4,"session":5,"option":"m","value":"plan"}"#,
        ] {
            let frame = Frame::new(MSG_AGENT_SET_OPTION, payload.to_vec()).unwrap();
            assert!(ToCore::decode(&frame).is_err(), "{payload:?}");
        }
        // AGENT_PROMPT's attachments are left out when there are none, so
        // a plain prompt encodes as before, and tagged by kind otherwise.
        let frame = ToCore::AgentPrompt(AgentPrompt::text(4, 5, "hi")).encode().unwrap();
        assert_eq!(frame.payload, br#"{"req":4,"session":5,"text":"hi"}"#);
        let frame = ToCore::AgentPrompt(AgentPrompt {
            attachments: vec![
                PromptAttachment::Link {
                    path: "~/a.rs".into(),
                    name: "a.rs".into(),
                    at: None,
                },
                PromptAttachment::Upload { upload: 2, at: None },
            ],
            ..AgentPrompt::text(4, 5, "hi")
        })
        .encode()
        .unwrap();
        assert_eq!(
            frame.payload,
            br#"{"req":4,"session":5,"text":"hi","attachments":[{"kind":"link","path":"~/a.rs","name":"a.rs"},{"kind":"upload","upload":2}]}"#
        );
        // A place (`agents-prompt-paste-attachment`) is left out when there
        // is none, and any whole number from 0 decodes: whether it is in the
        // text is the core's to say.
        let placed = ToCore::AgentPrompt(AgentPrompt {
            attachments: vec![
                PromptAttachment::Upload { upload: 2, at: Some(0) },
                PromptAttachment::Link {
                    path: "~/a.rs".into(),
                    name: "a.rs".into(),
                    at: Some(u64::MAX),
                },
            ],
            ..AgentPrompt::text(4, 5, "hi")
        });
        let frame = placed.encode().unwrap();
        assert_eq!(
            String::from_utf8_lossy(&frame.payload),
            r#"{"req":4,"session":5,"text":"hi","attachments":[{"kind":"upload","upload":2,"at":0},{"kind":"link","path":"~/a.rs","name":"a.rs","at":18446744073709551615}]}"#
        );
        assert_eq!(ToCore::decode(&frame).unwrap(), placed);
        // AGENT_READ_ATTACHMENT is 26, AGENT_UPLOAD_BEGIN 27, CHUNK 28 and
        // END 29 (`agents-prompt-images`); ATTACHMENT stays 44.
        for (kind, name) in [
            (UploadKind::Text, "text"),
            (UploadKind::Png, "png"),
            (UploadKind::Jpeg, "jpeg"),
            (UploadKind::Gif, "gif"),
            (UploadKind::Webp, "webp"),
        ] {
            let frame = ToCore::AgentUploadBegin(AgentUploadBegin {
                req: 4,
                session: 5,
                upload: 4,
                kind,
                name: "cargo test".into(),
                bytes: 3,
                acks: false,
            })
            .encode()
            .unwrap();
            assert_eq!(frame.msg_type, 27);
            assert_eq!(
                String::from_utf8_lossy(&frame.payload),
                format!(r#"{{"req":4,"session":5,"upload":4,"kind":"{name}","name":"cargo test","bytes":3}}"#)
            );
        }
        let frame = ToCore::AgentUploadEnd(AgentUploadEnd { req: 6, session: 5, upload: 4 }).encode().unwrap();
        assert_eq!((frame.msg_type, &frame.payload[..]), (29, &br#"{"req":6,"session":5,"upload":4}"#[..]));
        // A read from the start leaves its offset out, and one of an
        // attachment its store.
        let read = |store, offset| {
            let read = AgentReadAttachment { req: 4, session: 5, store, id: 3, offset, length: None, within: None };
            let frame = ToCore::AgentReadAttachment(read).encode().unwrap();
            assert_eq!(frame.msg_type, 26);
            String::from_utf8(frame.payload.to_vec()).unwrap()
        };
        assert_eq!(read(KeptStore::Attachments, 0), r#"{"req":4,"session":5,"id":3}"#);
        assert_eq!(read(KeptStore::Attachments, 9), r#"{"req":4,"session":5,"id":3,"offset":9}"#);
        assert_eq!(read(KeptStore::Sent, 0), r#"{"req":4,"session":5,"store":"sent","id":3}"#);
        // A store nobody knows is no attachment's.
        let odd = Frame::new(MSG_AGENT_READ_ATTACHMENT, br#"{"req":4,"session":5,"store":"../","id":3}"#.to_vec()).unwrap();
        assert!(ToCore::decode(&odd).is_err());
        for (msg_type, payload) in [
            (MSG_AGENT_PROMPT, &br#"{"req":4,"session":5,"text":"hi","attachments":[{"kind":"upload"}]}"#[..]),
            (MSG_AGENT_PROMPT, br#"{"req":4,"session":5,"text":"hi","attachments":[{"kind":"link","path":"a"}]}"#),
            (MSG_AGENT_PROMPT, br#"{"req":4,"session":5,"text":"hi","attachments":[{"kind":"text","upload":1}]}"#),
            (MSG_AGENT_PROMPT, br#"{"req":4,"session":5,"text":"hi","attachments":{"kind":"upload","upload":1}}"#),
            (MSG_AGENT_PROMPT, br#"{"req":4,"session":5,"text":"hi","attachments":[{"kind":"upload","upload":-1}]}"#),
            (MSG_AGENT_PROMPT, br#"{"req":4,"session":5,"text":"hi","attachments":[{"kind":"upload","upload":1,"at":-1}]}"#),
            (MSG_AGENT_PROMPT, br#"{"req":4,"session":5,"text":"hi","attachments":[{"kind":"upload","upload":1,"at":"1"}]}"#),
            (MSG_AGENT_PROMPT, br#"{"req":4,"session":5,"text":"hi","attachments":[{"kind":"link","path":"a","name":"a","at":1.5}]}"#),
            (MSG_AGENT_UPLOAD_BEGIN, br#"{"req":4,"session":5,"upload":1,"kind":"png","name":"n"}"#),
            (MSG_AGENT_UPLOAD_BEGIN, br#"{"req":4,"session":5,"upload":1,"kind":"tiff","name":"n","bytes":1}"#),
            (MSG_AGENT_UPLOAD_BEGIN, br#"{"req":4,"session":5,"kind":"text","name":"n","bytes":1}"#),
            (MSG_AGENT_UPLOAD_BEGIN, br#"{"req":4,"session":5,"upload":1,"kind":"text","bytes":-1,"name":"n"}"#),
            (MSG_AGENT_UPLOAD_END, br#"{"req":4,"session":5}"#),
            (MSG_AGENT_UPLOAD_END, br#"{"session":5,"upload":1}"#),
            (MSG_AGENT_READ_ATTACHMENT, br#"{"req":4,"session":5}"#),
            (MSG_AGENT_READ_ATTACHMENT, br#"{"req":4,"session":5,"id":"3"}"#),
            (MSG_AGENT_READ_ATTACHMENT, br#"{"req":4,"session":5,"id":3,"offset":-1}"#),
        ] {
            let frame = Frame::new(msg_type, payload.to_vec()).unwrap();
            assert!(ToCore::decode(&frame).is_err(), "{payload:?}");
        }
        // SPAWN_AGENT's attachment settings are left out when unset.
        let frame = ToCore::SpawnAgent(SpawnAgent {
            req: 1,
            command: "agent".into(),
            attachments_dir: Some("/data/brindle".into()),
            attachments_keep_days: Some(0),
            ..Default::default()
        })
        .encode()
        .unwrap();
        assert_eq!(
            frame.payload,
            br#"{"req":1,"command":"agent","args":[],"cwd":null,"env":{},"policy":"kill","attachments_dir":"/data/brindle","attachments_keep_days":0}"#
        );
        // AGENT_SET_TITLE is type 30 (`agents-session-info`); a missing
        // field or a title that isn't a string doesn't decode.
        let frame = ToCore::AgentSetTitle(AgentSetTitle {
            req: 4,
            session: 5,
            title: "Build".into(),
        })
        .encode()
        .unwrap();
        assert_eq!(frame.msg_type, 30);
        assert_eq!(frame.payload, br#"{"req":4,"session":5,"title":"Build"}"#);
        for payload in [
            &br#"{"req":4,"session":5}"#[..],
            br#"{"req":4,"title":"t"}"#,
            br#"{"session":5,"title":"t"}"#,
            br#"{"req":4,"session":5,"title":null}"#,
            br#"{"req":4,"session":5,"title":7}"#,
        ] {
            let frame = Frame::new(MSG_AGENT_SET_TITLE, payload.to_vec()).unwrap();
            assert!(ToCore::decode(&frame).is_err(), "{payload:?}");
        }
        // AGENT_DISMISS_PLAN is type 66 (`agents-plans`): `plan` left out
        // for every plan, an empty one naming the unnamed plan; a missing
        // id or a plan that isn't a string doesn't decode.
        for (plan, payload) in [
            (None, &br#"{"req":4,"session":5}"#[..]),
            (Some(String::new()), br#"{"req":4,"session":5,"plan":""}"#),
            (Some("design".to_owned()), br#"{"req":4,"session":5,"plan":"design"}"#),
        ] {
            let message = ToCore::AgentDismissPlan(AgentDismissPlan { req: 4, session: 5, plan });
            let frame = message.encode().unwrap();
            assert_eq!((frame.msg_type, &frame.payload[..]), (66, payload));
            assert_eq!(ToCore::decode(&frame).unwrap(), message);
        }
        for payload in [
            &br#"{"req":4}"#[..],
            br#"{"session":5}"#,
            br#"{"req":4,"session":5,"plan":7}"#,
            br#"{"req":4,"session":5,"plan":["a"]}"#,
        ] {
            let frame = Frame::new(MSG_AGENT_DISMISS_PLAN, payload.to_vec()).unwrap();
            assert!(ToCore::decode(&frame).is_err(), "{payload:?}");
        }
        // A conversation without its id is refused.
        let frame = Frame::new(
            MSG_SPAWN_AGENT,
            br#"{"req":1,"command":"a","conversation":{"cwd":"/w"}}"#.to_vec(),
        )
        .unwrap();
        assert!(ToCore::decode(&frame).is_err());
        for (activity, name) in [
            (AgentActivity::Idle, "idle"),
            (AgentActivity::Working, "working"),
            (AgentActivity::Blocked, "blocked"),
            (AgentActivity::Done, "done"),
            (AgentActivity::Error, "error"),
        ] {
            assert_eq!(
                serde_json::to_string(&activity).unwrap(),
                format!("\"{name}\"")
            );
        }
    }

    /// `agents-file-mentions` (design decision 10): the search's messages
    /// and numbers, `WELCOME`'s offer left out when false so earlier
    /// welcomes encode as before, the answer's `partial` likewise, and
    /// what is refused.
    #[test]
    fn file_search_messages_use_the_documented_field_names() {
        let frame = ToCore::AgentFindFiles(AgentFindFiles {
            req: 4,
            session: 5,
            query: "ma".into(),
        })
        .encode()
        .unwrap();
        assert_eq!((frame.msg_type, &frame.payload[..]), (65, &br#"{"req":4,"session":5,"query":"ma"}"#[..]));
        let frame = ToClient::AgentFiles(AgentFiles {
            req: 4,
            session: 5,
            query: "ma".into(),
            paths: vec!["src/main.rs".into()],
            partial: false,
        })
        .encode()
        .unwrap();
        assert_eq!(
            (frame.msg_type, &frame.payload[..]),
            (46, &br#"{"req":4,"session":5,"query":"ma","paths":["src/main.rs"]}"#[..])
        );
        let partial = ToClient::AgentFiles(AgentFiles {
            req: 4,
            session: 5,
            partial: true,
            ..Default::default()
        });
        assert_eq!(
            partial.encode().unwrap().payload,
            br#"{"req":4,"session":5,"query":"","paths":[],"partial":true}"#
        );
        let welcome = |find_files| Welcome {
            protocol: 4,
            core_version: "0.4.0".into(),
            core_build: "b".into(),
            pid: 1,
            holder_protocols: vec![3],
            find_files,
            find_dirs: false,
            clear: false,
            usage: false,
            manage: false,
            background: false,
            quota: false,
            git: false,
            home: None,
            send_now: false,
            paced: false,
            small_pictures: false,
            remote: false,
            rules: false,
        };
        assert_eq!(
            ToClient::Welcome(welcome(false)).encode().unwrap().payload,
            br#"{"protocol":4,"core_version":"0.4.0","core_build":"b","pid":1,"holder_protocols":[3]}"#
        );
        let offered = ToClient::Welcome(welcome(true)).encode().unwrap();
        assert!(offered.payload.ends_with(br#","find_files":true}"#));
        let old = Frame::new(MSG_WELCOME, br#"{"protocol":4,"core_version":"0.4.0","core_build":"b","pid":1}"#.to_vec()).unwrap();
        assert!(matches!(ToClient::decode(&old).unwrap(), ToClient::Welcome(Welcome { find_files: false, clear: false, .. })));
        // `clear` (`agents-clear-rename`) is left out when false.
        let clearing = ToClient::Welcome(Welcome { clear: true, ..welcome(false) }).encode().unwrap();
        assert_eq!(
            clearing.payload,
            br#"{"protocol":4,"core_version":"0.4.0","core_build":"b","pid":1,"holder_protocols":[3],"clear":true}"#
        );
        assert_eq!(
            ToCore::AgentClear(AgentClear { req: 4, session: 5, ..Default::default() }).encode().unwrap().payload,
            br#"{"req":4,"session":5,"command":"","args":[],"env":{}}"#
        );
        let full = AgentClear {
            req: 4,
            session: 5,
            command: "agy".into(),
            args: vec!["acp".into()],
            env: BTreeMap::from([("HOME".into(), "/h".into())]),
            terminals: true,
            suggestions: Suggestions::Off,
        };
        assert_eq!(
            ToCore::AgentClear(full.clone()).encode().unwrap().payload,
            br#"{"req":4,"session":5,"command":"agy","args":["acp"],"env":{"HOME":"/h"},"terminals":true,"suggestions":"off"}"#
        );
        // Its restart is the same command's, billed as the session is, and
        // given Brindle's MCP server as the session is.
        let restart = full.restart(BillingSetting::Api, true);
        assert_eq!((restart.req, restart.session, restart.command.as_str()), (4, 5, "agy"));
        assert_eq!((restart.billing, restart.tools), (BillingSetting::Api, true));
        assert!(!full.restart(BillingSetting::Api, false).tools);
        assert_eq!((restart.args, restart.env, restart.terminals, restart.suggestions), (full.args, full.env, true, Suggestions::Off));
        // The restart's fields may be left out.
        let bare = Frame::new(MSG_AGENT_CLEAR, br#"{"req":4,"session":5}"#.to_vec()).unwrap();
        assert_eq!(ToCore::decode(&bare).unwrap(), ToCore::AgentClear(AgentClear { req: 4, session: 5, ..Default::default() }));
        for payload in [&br#"{"req":4}"#[..], br#"{"session":5}"#, br#"{"req":"4","session":5}"#] {
            let frame = Frame::new(MSG_AGENT_CLEAR, payload.to_vec()).unwrap();
            assert!(ToCore::decode(&frame).is_err());
        }
        // `usage` (`agents-usage-ledger`) is left out when false.
        let ledgered = ToClient::Welcome(Welcome { usage: true, ..welcome(false) }).encode().unwrap();
        assert_eq!(
            ledgered.payload,
            br#"{"protocol":4,"core_version":"0.4.0","core_build":"b","pid":1,"holder_protocols":[3],"usage":true}"#
        );
        // `manage` (`agents-air-session-management`) is left out when false.
        let managing = ToClient::Welcome(Welcome { manage: true, ..welcome(false) }).encode().unwrap();
        assert_eq!(
            managing.payload,
            br#"{"protocol":4,"core_version":"0.4.0","core_build":"b","pid":1,"holder_protocols":[3],"manage":true}"#
        );
        // `background` (`agents-air-background-work`) is left out when false.
        let background = ToClient::Welcome(Welcome { background: true, ..welcome(false) }).encode().unwrap();
        assert_eq!(
            background.payload,
            br#"{"protocol":4,"core_version":"0.4.0","core_build":"b","pid":1,"holder_protocols":[3],"background":true}"#
        );
        // `quota` (`agents-quota-status`) is left out when false.
        let quota = ToClient::Welcome(Welcome { quota: true, ..welcome(false) }).encode().unwrap();
        assert_eq!(
            quota.payload,
            br#"{"protocol":4,"core_version":"0.4.0","core_build":"b","pid":1,"holder_protocols":[3],"quota":true}"#
        );
        // `git` (`agents-git-status`) is left out when false.
        let git = ToClient::Welcome(Welcome { git: true, ..welcome(false) }).encode().unwrap();
        assert_eq!(
            git.payload,
            br#"{"protocol":4,"core_version":"0.4.0","core_build":"b","pid":1,"holder_protocols":[3],"git":true}"#
        );
        // `home` (`agents-remote-home-paths`) is left out when unknown, and
        // a core from before it says none.
        let at_home = ToClient::Welcome(Welcome { home: Some("/home/u".into()), ..welcome(false) });
        assert_eq!(
            at_home.encode().unwrap().payload,
            br#"{"protocol":4,"core_version":"0.4.0","core_build":"b","pid":1,"holder_protocols":[3],"home":"/home/u"}"#
        );
        assert_eq!(ToClient::decode(&at_home.encode().unwrap()).unwrap(), at_home);
        assert!(matches!(ToClient::decode(&old).unwrap(), ToClient::Welcome(Welcome { home: None, .. })));
        // `paced` (`remotes-pace-transfers`) is left out when false, and a
        // core from before it says none.
        let paced = ToClient::Welcome(Welcome { paced: true, ..welcome(false) }).encode().unwrap();
        assert_eq!(
            paced.payload,
            br#"{"protocol":4,"core_version":"0.4.0","core_build":"b","pid":1,"holder_protocols":[3],"paced":true}"#
        );
        assert!(matches!(ToClient::decode(&old).unwrap(), ToClient::Welcome(Welcome { paced: false, .. })));
        // `small_pictures` (`agents-small-thumbnails`) likewise.
        let small = ToClient::Welcome(Welcome { small_pictures: true, ..welcome(false) }).encode().unwrap();
        assert_eq!(
            small.payload,
            br#"{"protocol":4,"core_version":"0.4.0","core_build":"b","pid":1,"holder_protocols":[3],"small_pictures":true}"#
        );
        assert!(matches!(ToClient::decode(&old).unwrap(), ToClient::Welcome(Welcome { small_pictures: false, .. })));
        // `send_now` (`agents-prompt-ghost-text-send-now`) is left out when
        // false, and a core from before it takes none.
        let sending = ToClient::Welcome(Welcome { send_now: true, ..welcome(false) }).encode().unwrap();
        assert_eq!(
            sending.payload,
            br#"{"protocol":4,"core_version":"0.4.0","core_build":"b","pid":1,"holder_protocols":[3],"send_now":true}"#
        );
        assert!(matches!(ToClient::decode(&old).unwrap(), ToClient::Welcome(Welcome { send_now: false, .. })));
        let ask = ToCore::AgentSendNow(AgentRequest { req: 4, session: 5 }).encode().unwrap();
        assert_eq!((ask.msg_type, &ask.payload[..]), (82, &br#"{"req":4,"session":5}"#[..]));
        for payload in [&br#"{"req":4}"#[..], br#"{"session":5}"#, br#"{"req":-1,"session":5}"#, b"[]"] {
            assert!(ToCore::decode(&Frame::new(MSG_AGENT_SEND_NOW, payload.to_vec()).unwrap()).is_err());
        }
        // `remote` (`agents-remote-control`) likewise, and `on` is always
        // said.
        let remote = ToClient::Welcome(Welcome { remote: true, ..welcome(false) }).encode().unwrap();
        assert_eq!(
            remote.payload,
            br#"{"protocol":4,"core_version":"0.4.0","core_build":"b","pid":1,"holder_protocols":[3],"remote":true}"#
        );
        assert!(matches!(ToClient::decode(&old).unwrap(), ToClient::Welcome(Welcome { remote: false, .. })));
        for (on, payload) in [(true, &br#"{"req":4,"session":5,"on":true}"#[..]), (false, br#"{"req":4,"session":5,"on":false}"#)] {
            let ask = ToCore::AgentRemote(AgentRemote { req: 4, session: 5, on }).encode().unwrap();
            assert_eq!((ask.msg_type, &ask.payload[..]), (83, payload));
        }
        for payload in [&br#"{"req":4,"session":5}"#[..], br#"{"req":4,"on":true}"#, br#"{"req":4,"session":5,"on":1}"#, b"[]"] {
            assert!(ToCore::decode(&Frame::new(MSG_AGENT_REMOTE, payload.to_vec()).unwrap()).is_err());
        }
        // `rules` (`agents-permission-rules`) likewise. A `session` is left
        // out for the detached ones, and never by mistake: `profile` and
        // `rules` are always said.
        let rules = ToClient::Welcome(Welcome { rules: true, ..welcome(false) }).encode().unwrap();
        assert!(rules.payload.ends_with(br#","holder_protocols":[3],"rules":true}"#));
        assert!(matches!(ToClient::decode(&old).unwrap(), ToClient::Welcome(Welcome { rules: false, .. })));
        let none = || RulesForm { host: "local".into(), global: RuleListForm::none(), profile: RuleListForm::none(), own: Vec::new() };
        let lists = r#"{"host":"local","lists":[{"list":"global","rules":[],"state":"ready"},{"list":"profile","rules":[],"state":"ready"}]}"#;
        for (session, said) in [(Some(5), r#""session":5,"#), (None, "")] {
            let give = ToCore::AgentRules(AgentRules { req: 4, session, profile: "Claude".into(), rules: none() });
            let frame = give.encode().unwrap();
            assert_eq!(frame.msg_type, 84);
            assert_eq!(frame.payload, format!(r#"{{"req":4,{said}"profile":"Claude","rules":{lists}}}"#).as_bytes());
        }
        let pause = ToCore::AgentRulesPause(AgentRulesPause { req: 4, session: 5, paused: false }).encode().unwrap();
        assert_eq!((pause.msg_type, &pause.payload[..]), (85, &br#"{"req":4,"session":5,"paused":false}"#[..]));
        for (kind, payload) in [
            (MSG_AGENT_RULES, r#"{"req":4,"session":5,"profile":"Claude"}"#),
            (MSG_AGENT_RULES, r#"{"req":4,"session":5,"rules":{"host":"local"}}"#),
            (MSG_AGENT_RULES, r#"{"req":4,"session":"5","profile":"Claude","rules":{"host":"local"}}"#),
            (MSG_AGENT_RULES_PAUSE, r#"{"req":4,"session":5}"#),
            (MSG_AGENT_RULES_PAUSE, r#"{"req":4,"paused":true}"#),
            (MSG_AGENT_RULES_PAUSE, r#"{"req":4,"session":5,"paused":1}"#),
        ] {
            assert!(ToCore::decode(&Frame::new(kind, payload.as_bytes().to_vec()).unwrap()).is_err(), "{payload}");
        }
        // A try and its answer, whose state is beside its ids.
        let ask = |thread, when: Option<&str>| {
            let when = when.map(str::to_owned);
            ToCore::AgentRuleTry(AgentRuleTry { req: 4, session: 5, entry: 6, thread, when }).encode().unwrap()
        };
        assert_eq!((ask(None, None).msg_type, &ask(None, None).payload[..]), (86, &br#"{"req":4,"session":5,"entry":6}"#[..]));
        assert_eq!(ask(Some(1), Some("true")).payload, br#"{"req":4,"session":5,"entry":6,"thread":1,"when":"true"}"#);
        for payload in [r#"{"req":4,"session":5}"#, r#"{"req":4,"entry":6}"#, r#"{"req":4,"session":5,"entry":6,"when":["true"]}"#] {
            assert!(ToCore::decode(&Frame::new(MSG_AGENT_RULE_TRY, payload.as_bytes().to_vec()).unwrap()).is_err(), "{payload}");
        }
        let suggestion = RuleSuggestion { allows: RuleAllows::ThisUrl, filter: "true".into() };
        for (tried, said) in [
            (RuleTried::Waits { suggestions: Vec::new(), would_allow: None, command: None }, r#""state":"waits","suggestions":[]"#),
            (
                RuleTried::Waits { suggestions: vec![suggestion], would_allow: Some(true), command: None },
                r#""state":"waits","suggestions":[{"allows":{"kind":"this_url"},"filter":"true"}],"would_allow":true"#,
            ),
            (
                RuleTried::Waits { suggestions: Vec::new(), would_allow: None, command: Some("ls".into()) },
                r#""state":"waits","suggestions":[],"command":"ls""#,
            ),
            (RuleTried::Gone, r#""state":"gone""#),
            (RuleTried::Lost, r#""state":"lost""#),
            (RuleTried::Refused { why: "no".into() }, r#""state":"refused","why":"no""#),
        ] {
            let frame = ToClient::AgentRuleTried(AgentRuleTried { req: 4, session: 5, tried }).encode().unwrap();
            assert_eq!((frame.msg_type, String::from_utf8(frame.payload).unwrap()), (53, format!(r#"{{"req":4,"session":5,{said}}}"#)));
        }
        for payload in [
            r#"{"req":4,"session":5}"#,
            r#"{"req":4,"session":5,"state":"later"}"#,
            r#"{"req":4,"session":5,"state":"refused"}"#,
            r#"{"req":4,"session":5,"state":"waits","suggestions":[{"filter":"true"}]}"#,
        ] {
            assert!(ToClient::decode(&Frame::new(MSG_AGENT_RULE_TRIED, payload.as_bytes().to_vec()).unwrap()).is_err(), "{payload}");
        }
        // A start without rules is written as before.
        let spawn = |rules| ToCore::SpawnAgent(SpawnAgent { req: 1, rules, ..Default::default() }).encode().unwrap().payload;
        assert!(!String::from_utf8(spawn(None)).unwrap().contains("rules"));
        assert!(String::from_utf8(spawn(Some(Box::new(none())))).unwrap().ends_with(&format!(r#","rules":{lists}}}"#)));
        let paused = ToCore::SpawnAgent(SpawnAgent { req: 1, rules_paused: true, ..Default::default() }).encode().unwrap();
        assert!(paused.payload.ends_with(br#","rules_paused":true}"#));
        assert_eq!(
            ToCore::QuotaRead(QuotaRead { req: 4, ..Default::default() }).encode().unwrap().payload,
            br#"{"req":4}"#
        );
        // `session` and `readers` (`agents-usage-antigravity`) are left
        // out when unset, and an older core's decoder takes them.
        let reading = ToCore::QuotaRead(QuotaRead {
            req: 4,
            session: Some(7),
            readers: vec![QuotaReader { profile: "Antigravity".into(), program: "agy".into(), env: BTreeMap::new() }],
        });
        assert_eq!(
            reading.encode().unwrap().payload,
            br#"{"req":4,"session":7,"readers":[{"profile":"Antigravity","program":"agy"}]}"#
        );
        // A failure alone has no `value`; a kept value and a failure both go.
        let failed = UsageLimits {
            profile: Some("Antigravity".into()),
            agent: "agy".into(),
            source: "quota".into(),
            reported_at: 5,
            value: serde_json::Value::Null,
            failed: Some(LimitsFailure { at: 5, reason: "too slow".into() }),
        };
        assert_eq!(
            serde_json::to_string(&failed).unwrap(),
            r#"{"profile":"Antigravity","agent":"agy","source":"quota","reported_at":5,"failed":{"at":5,"reason":"too slow"}}"#
        );
        let decoded: UsageLimits = serde_json::from_str(&serde_json::to_string(&failed).unwrap()).unwrap();
        assert_eq!(decoded, failed);
        assert_eq!(
            ToClient::Quota(Quota { req: 4, limits: Vec::new() }).encode().unwrap().payload,
            br#"{"req":4,"limits":[]}"#
        );
        // `limits` may be left out; the id is required.
        let bare = Frame::new(MSG_QUOTA, br#"{"req":4}"#.to_vec()).unwrap();
        assert_eq!(ToClient::decode(&bare).unwrap(), ToClient::Quota(Quota { req: 4, limits: Vec::new() }));
        for (kind, payload) in [(MSG_QUOTA_READ, &br#"{}"#[..]), (MSG_QUOTA, br#"{"limits":[]}"#)] {
            let frame = Frame::new(kind, payload.to_vec()).unwrap();
            assert!(ToCore::decode(&frame).is_err() && ToClient::decode(&frame).is_err());
        }
        // A query left out is empty; the ids are required.
        let frame = Frame::new(MSG_AGENT_FIND_FILES, br#"{"req":4,"session":5}"#.to_vec()).unwrap();
        assert_eq!(
            ToCore::decode(&frame).unwrap(),
            ToCore::AgentFindFiles(AgentFindFiles { req: 4, session: 5, query: String::new() })
        );
        for payload in [&br#"{"session":5,"query":"a"}"#[..], br#"{"req":4,"query":"a"}"#, br#"{"req":4,"session":5,"query":1}"#] {
            let frame = Frame::new(MSG_AGENT_FIND_FILES, payload.to_vec()).unwrap();
            assert!(ToCore::decode(&frame).is_err(), "{payload:?}");
        }
        for payload in [&br#"{"session":5}"#[..], br#"{"req":4,"session":5,"paths":"a"}"#, br#"{"req":4,"session":5,"paths":[1]}"#] {
            let frame = Frame::new(MSG_AGENT_FILES, payload.to_vec()).unwrap();
            assert!(ToClient::decode(&frame).is_err(), "{payload:?}");
        }
    }

    /// The largest answer: [`MAX_FOUND`] paths at their bound, each
    /// escaping to twice its bytes, under the longest query, fits a frame.
    #[test]
    fn the_largest_file_search_answer_fits_one_frame() {
        let files = ToClient::AgentFiles(AgentFiles {
            req: u64::MAX,
            session: u32::MAX,
            query: "\"".repeat(MAX_FIND_QUERY),
            paths: vec!["\"".repeat(MAX_FOUND_PATH); MAX_FOUND],
            partial: true,
        });
        let frame = files.encode().expect("fits a frame");
        assert_eq!(ToClient::decode(&frame).unwrap(), files);
    }

    #[test]
    fn a_session_list_without_agents_encodes_as_before() {
        let info = SessionInfo {
            session: 1,
            pid: 2,
            ..Default::default()
        };
        let json = serde_json::to_string(&info).unwrap();
        assert!(!json.contains("agent"), "{json}");
        let info = SessionInfo {
            agent: Some(AgentInfo {
                activity: AgentActivity::Done,
                name: None,
                title: None,
                updated_at: None,
            }),
            ..info
        };
        let json = serde_json::to_string(&info).unwrap();
        assert!(json.ends_with(r#""agent":{"activity":"done"}}"#), "{json}");
        // A conversation's title (`agents-session-info`) is added after the
        // name, and left out when there is none, as above.
        let titled = SessionInfo {
            agent: Some(AgentInfo {
                activity: AgentActivity::Done,
                name: Some("Codex".into()),
                title: Some("Build".into()),
                updated_at: None,
            }),
            ..info.clone()
        };
        let json = serde_json::to_string(&titled).unwrap();
        assert!(
            json.ends_with(r#""agent":{"activity":"done","name":"Codex","title":"Build"}}"#),
            "{json}"
        );
        // And its time (decision 14) after the title.
        let timed = SessionInfo {
            agent: Some(AgentInfo {
                activity: AgentActivity::Done,
                name: None,
                title: Some("Build".into()),
                updated_at: Some("2026-11-28T19:05:19.463Z".into()),
            }),
            ..info
        };
        let json = serde_json::to_string(&timed).unwrap();
        assert!(
            json.ends_with(r#""agent":{"activity":"done","title":"Build","updated_at":"2026-11-28T19:05:19.463Z"}}"#),
            "{json}"
        );
        let back = ToClient::decode(&Frame::new(MSG_SESSIONS, format!(r#"{{"req":1,"sessions":[{json}]}}"#).into_bytes()).unwrap()).unwrap();
        assert!(matches!(&back, ToClient::Sessions(list) if list.sessions[0] == timed), "{back:?}");
        let frame = Frame::new(
            MSG_SESSIONS,
            br#"{"req":1,"sessions":[{"session":1,"pid":2,"agent":{"activity":"asleep"}}]}"#.to_vec(),
        )
        .unwrap();
        assert!(ToClient::decode(&frame).is_err(), "an unknown activity");
    }

    #[test]
    fn transcript_events_must_be_objects() {
        for payload in [
            &br#"{"session":1,"events":[{"event":"turn"},7]}"#[..],
            br#"{"session":1,"events":["added"]}"#,
            br#"{"session":1,"events":[null]}"#,
            br#"{"session":1,"events":{"event":"turn"}}"#,
            br#"{"events":[]}"#,
        ] {
            let frame = Frame::new(MSG_TRANSCRIPT, payload.to_vec()).unwrap();
            let error = ToClient::decode(&frame).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidData, "{error}");
        }
        let error = ToClient::Transcript(Transcript {
            session: 1,
            thread: None,
            events: vec![serde_json::json!([1])],
        })
        .encode()
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        // What the crate doesn't read it keeps as sent.
        let frame = Frame::new(
            MSG_TRANSCRIPT,
            br#"{"session":1,"events":[{"later":{"x":[1]}}]}"#.to_vec(),
        )
        .unwrap();
        let ToClient::Transcript(transcript) = ToClient::decode(&frame).unwrap() else {
            panic!("not TRANSCRIPT");
        };
        assert_eq!(transcript.events, [serde_json::json!({"later": {"x": [1]}})]);
    }

    #[test]
    fn paging_messages_use_the_documented_field_names() {
        let attach = |page| {
            ToCore::Attach(Attach {
                req: 2,
                session: 3,
                cols: 0,
                rows: 0,
                page,
            })
            .encode()
            .unwrap()
            .payload
        };
        assert_eq!(attach(None), br#"{"req":2,"session":3,"cols":0,"rows":0}"#, "as before");
        assert_eq!(
            attach(Some(4096)),
            br#"{"req":2,"session":3,"cols":0,"rows":0,"page":4096}"#
        );
        let frame = ToCore::AgentFetch(AgentFetch {
            req: 5,
            session: 3,
            before: 40,
            max_bytes: 1024,
            thread: None,
        })
        .encode()
        .unwrap();
        assert_eq!(frame.msg_type, 23);
        assert_eq!(
            frame.payload,
            br#"{"req":5,"session":3,"before":40,"max_bytes":1024}"#
        );
        let page = |last| {
            ToClient::AgentPage(AgentPage {
                req: 5,
                session: 3,
                thread: None,
                events: Vec::new(),
                last,
            })
            .encode()
            .unwrap()
        };
        assert_eq!(page(None).msg_type, 43);
        assert_eq!(page(None).payload, br#"{"req":5,"session":3,"events":[]}"#);
        assert_eq!(
            page(Some(PageEnd { more: false })).payload,
            br#"{"req":5,"session":3,"events":[],"last":{"more":false}}"#
        );
        // A page's events must be objects, both ways.
        let bad = AgentPage {
            req: 5,
            session: 3,
            thread: None,
            events: vec![serde_json::json!(1)],
            last: None,
        };
        assert_eq!(
            ToClient::AgentPage(bad).encode().unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        let frame = Frame::new(MSG_AGENT_PAGE, br#"{"req":5,"session":3,"events":[1]}"#.to_vec()).unwrap();
        assert_eq!(
            ToClient::decode(&frame).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }

    #[test]
    fn a_page_is_packed_into_frames_of_whole_events_with_last_on_the_final_one() {
        // A 3 MiB page: 48 events of 64 KiB.
        let event = |n: usize| serde_json::json!({"event": "appended", "id": n, "text": "x".repeat(64 * 1024)});
        let events: Vec<serde_json::Value> = (0..48).map(event).collect();
        let packed = pack_page(u64::MAX, u32::MAX, events.clone(), true).unwrap();
        assert!(packed.len() >= 3, "3 MiB needs at least three frames");
        let mut unpacked = Vec::new();
        for (index, page) in packed.iter().enumerate() {
            assert_eq!((page.req, page.session), (u64::MAX, u32::MAX));
            assert!(!page.events.is_empty());
            let last = index + 1 == packed.len();
            assert_eq!(page.last, last.then_some(PageEnd { more: true }));
            let frame = ToClient::AgentPage(page.clone()).encode().unwrap();
            assert!(frame.payload.len() <= crate::MAX_FRAME_PAYLOAD_SIZE);
            unpacked.extend(page.events.clone());
        }
        assert_eq!(unpacked, events);
        // An empty page is one frame.
        assert_eq!(
            pack_page(1, 2, Vec::new(), false).unwrap(),
            [AgentPage {
                req: 1,
                session: 2,
                thread: None,
                events: Vec::new(),
                last: Some(PageEnd { more: false }),
            }]
        );
        // The largest event that fits a frame on its own does, with the
        // longest ids (a thread's too, `agents-air-background-work`) and
        // `last`.
        let fill = crate::MAX_FRAME_PAYLOAD_SIZE
            - br#"{"req":18446744073709551615,"session":4294967295,"thread":4294967295,"events":[{"t":""}],"last":{"more":false}}"#.len();
        let largest = serde_json::json!({"t": "x".repeat(fill)});
        let packed = pack_page(u64::MAX, u32::MAX, vec![largest], false).unwrap();
        assert!(ToClient::AgentPage(packed[0].clone()).encode().is_ok());
        assert_eq!(
            pack_page(1, 2, vec![serde_json::json!("turn")], false).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
    }

    #[test]
    fn transcripts_are_packed_into_frames_of_whole_events() {
        let event = |n: usize| serde_json::json!({"event": "appended", "id": n, "text": "x".repeat(200 * 1024)});
        let events: Vec<serde_json::Value> = (0..12).map(event).collect();
        let packed = pack_transcript(4, events.clone()).unwrap();
        assert!(packed.len() > 1, "12 × 200 KiB needs several frames");
        let mut unpacked = Vec::new();
        for message in packed {
            assert_eq!(message.session, 4);
            assert!(!message.events.is_empty());
            let frame = ToClient::Transcript(message.clone()).encode().unwrap();
            assert!(frame.payload.len() <= crate::MAX_FRAME_PAYLOAD_SIZE);
            unpacked.extend(message.events);
        }
        assert_eq!(unpacked, events);
        assert!(pack_transcript(4, Vec::new()).unwrap().is_empty());
        // An event as large as a frame, or not an object, can't be sent.
        let huge = serde_json::json!({"text": "x".repeat(crate::MAX_FRAME_PAYLOAD_SIZE)});
        assert_eq!(
            pack_transcript(4, vec![huge]).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        assert_eq!(
            pack_transcript(4, vec![serde_json::json!("turn")]).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        // The largest event that fits a frame on its own does, a thread's
        // too (`agents-air-background-work`).
        let fill = crate::MAX_FRAME_PAYLOAD_SIZE - br#"{"session":4294967295,"thread":4294967295,"events":[{"t":""}]}"#.len();
        let largest = serde_json::json!({"t": "x".repeat(fill)});
        let packed = pack_transcript(u32::MAX, vec![largest]).unwrap();
        assert!(ToClient::Transcript(packed[0].clone()).encode().is_ok());
    }

    // `agents-checkpoint-deltas` decision 9: events encoded once are
    // packed without being read, into the frames the value packers make.

    /// Events as `serde_json::Value`s and as their encoded objects.
    fn encoded(events: &[serde_json::Value]) -> Vec<JsonObject> {
        events
            .iter()
            .map(|event| JsonObject::new(serde_json::to_vec(event).unwrap()).unwrap())
            .collect()
    }

    #[test]
    fn transcript_frames_of_encoded_events_are_the_bytes_of_pack_transcript() {
        let event = |n: usize| serde_json::json!({"event": "appended", "id": n, "text": "x\"".repeat(70 * 1024 + n)});
        // A subagent thread's too (`agents-air-background-work`).
        for (count, thread) in [(0, None), (1, None), (2, Some(1)), (30, None), (30, Some(u32::MAX))] {
            let events: Vec<serde_json::Value> = (0..count).map(event).collect();
            let frames = transcript_frames(u32::MAX, thread, &encoded(&events)).unwrap();
            let packed: Vec<Frame> = pack_transcript(u32::MAX, events)
                .unwrap()
                .into_iter()
                .map(|message| ToClient::Transcript(Transcript { thread, ..message }).encode().unwrap())
                .collect();
            assert_eq!(frames, packed, "{count} events of thread {thread:?}");
        }
    }

    #[test]
    fn page_frames_of_encoded_events_are_the_bytes_of_pack_page() {
        let event = |n: usize| serde_json::json!({"event": "appended", "id": n, "text": "y".repeat(64 * 1024)});
        let cases = [(0, false, None), (0, true, Some(2)), (1, true, None), (48, false, None), (48, true, Some(3))];
        for (count, more, thread) in cases {
            let events: Vec<serde_json::Value> = (0..count).map(event).collect();
            let frames = page_frames(u64::MAX, 7, thread, &encoded(&events), more).unwrap();
            let packed: Vec<Frame> = pack_page(u64::MAX, 7, events, more)
                .unwrap()
                .into_iter()
                .map(|page| ToClient::AgentPage(AgentPage { thread, ..page }).encode().unwrap())
                .collect();
            assert!(count < 48 || frames.len() >= 3, "a multi-frame page");
            assert_eq!(frames, packed, "{count} events, more {more}, thread {thread:?}");
        }
    }

    #[test]
    fn an_encoded_event_past_a_frame_is_refused_as_pack_transcript_refuses_it() {
        let huge = serde_json::json!({"text": "x".repeat(crate::MAX_FRAME_PAYLOAD_SIZE)});
        let refused = transcript_frames(4, None, &encoded(std::slice::from_ref(&huge))).unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::InvalidInput);
        assert_eq!(
            refused.to_string(),
            pack_transcript(4, vec![huge.clone()]).unwrap_err().to_string()
        );
        let refused = page_frames(1, 4, None, &encoded(std::slice::from_ref(&huge)), false).unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::InvalidInput);
        // The largest that fits does, as with the value packers.
        let fill = crate::MAX_FRAME_PAYLOAD_SIZE - br#"{"session":4294967295,"thread":4294967295,"events":[{"t":""}]}"#.len();
        let largest = serde_json::json!({"t": "x".repeat(fill)});
        assert_eq!(transcript_frames(u32::MAX, Some(u32::MAX), &encoded(&[largest])).unwrap().len(), 1);
    }

    #[test]
    fn json_object_refuses_bytes_that_dont_start_and_end_as_an_object() {
        for bytes in [&b""[..], b"{", b"}", b"[]", b"\"x\"", b" {}", b"{} ", b"null"] {
            assert_eq!(JsonObject::new(bytes.to_vec()), Err(NotAnObject), "{bytes:?}");
        }
        let object = JsonObject::new(b"{}".to_vec()).unwrap();
        assert_eq!((object.len(), object.as_bytes()), (2, &b"{}"[..]));
        assert!(JsonObject::new(br#"{"a":1}"#.to_vec()).is_ok());
    }

    /// Each envelope constant equals the encoded length of an empty batch
    /// with the largest ids (OpenSpec change `agents-event-bounds`).
    #[test]
    fn each_envelope_is_an_empty_batchs_length_with_the_largest_ids() {
        let transcript = Transcript {
            session: u32::MAX,
            thread: Some(u32::MAX),
            events: Vec::new(),
        };
        assert_eq!(serde_json::to_vec(&transcript).unwrap().len(), TRANSCRIPT_ENVELOPE);
        let page = AgentPage {
            req: u64::MAX,
            session: u32::MAX,
            thread: Some(u32::MAX),
            events: Vec::new(),
            last: Some(PageEnd { more: false }),
        };
        assert_eq!(serde_json::to_vec(&page).unwrap().len(), AGENT_PAGE_ENVELOPE);
        const { assert!(AGENT_PAGE_ENVELOPE >= TRANSCRIPT_ENVELOPE) };
    }

    #[test]
    fn a_protocol_1_and_2_client_and_a_protocol_1_core_agree_on_1() {
        let client = Hello {
            min: PROTOCOLS.min,
            max: PROTOCOLS.max,
            client_token: "t".into(),
            linger_secs: 300,
            process_info: true,
            ..Default::default()
        };
        assert_eq!(answer_hello(&client, VersionRange::new(1, 1)), Ok(1));
        // And the reverse: a client that speaks only 1 gets 1 from this core.
        let old_client = Hello {
            min: 1,
            max: 1,
            client_token: "t".into(),
            ..Default::default()
        };
        assert_eq!(answer_hello(&old_client, PROTOCOLS), Ok(1));
    }

    #[test]
    fn old_hello_frames_decode_with_the_new_fields_defaulted() {
        // What a protocol-1 client sent before `linger_secs` and `process_info`.
        let frame = Frame::new(
            MSG_HELLO,
            br#"{"min":1,"max":1,"client_version":"0.3.0","client_token":"t"}"#.to_vec(),
        )
        .unwrap();
        let ToCore::Hello(hello) = ToCore::decode(&frame).unwrap() else {
            panic!("not a HELLO");
        };
        assert_eq!((hello.linger_secs, hello.process_info), (0, false));
        // And a HELLO that sets neither encodes exactly as before.
        let plain = ToCore::Hello(Hello {
            min: 1,
            max: 1,
            client_version: "0.3.0".into(),
            client_token: "t".into(),
            ..Default::default()
        })
        .encode()
        .unwrap();
        assert_eq!(plain.payload, frame.payload);
        let asking = ToCore::Hello(Hello {
            min: 1,
            max: 2,
            client_token: "t".into(),
            linger_secs: 300,
            process_info: true,
            ..Default::default()
        })
        .encode()
        .unwrap();
        assert_eq!(
            asking.payload,
            br#"{"min":1,"max":2,"client_version":"","client_token":"t","linger_secs":300,"process_info":true}"#
        );
    }

    #[test]
    fn old_sessions_frames_decode_with_the_new_fields_defaulted() {
        let frame = Frame::new(
            MSG_SESSIONS,
            br#"{"req":3,"sessions":[{"session":3,"pid":5001,"attached":false,"command":"htop","cwd":"/tmp","policy":"detach","cols":100,"rows":30,"key":"k","title":"htop","started":5,"profile":"Shell"}]}"#
                .to_vec(),
        )
        .unwrap();
        let ToClient::Sessions(sessions) = ToClient::decode(&frame).unwrap() else {
            panic!("not SESSIONS");
        };
        let info = &sessions.sessions[0];
        assert_eq!((info.owned, info.detached_secs), (false, 0));
        // An unowned, never-detached session encodes without the new fields.
        let encoded = ToClient::Sessions(sessions).encode().unwrap();
        assert_eq!(encoded.payload, frame.payload);
        let info = SessionInfo {
            session: 1,
            owned: true,
            detached_secs: 7,
            ..Default::default()
        };
        let json = serde_json::to_string(&info).unwrap();
        assert!(json.ends_with(r#""owned":true,"detached_secs":7}"#), "{json}");
    }

    #[test]
    fn process_names_and_directories_are_optional() {
        let frame = Frame::new(MSG_PROCESS, br#"{"session":4}"#.to_vec()).unwrap();
        assert_eq!(
            ToClient::decode(&frame).unwrap(),
            ToClient::Process(Process {
                session: 4,
                name: None,
                cwd: None,
            })
        );
        let frame = ToClient::Process(Process {
            session: 4,
            name: Some("sleep".into()),
            cwd: Some("/tmp".into()),
        })
        .encode()
        .unwrap();
        assert_eq!(frame.msg_type, 41);
        assert_eq!(frame.payload, br#"{"session":4,"name":"sleep","cwd":"/tmp"}"#);
        // The core-bound decoder doesn't know it.
        assert!(ToCore::decode(&frame).is_err());
        // A session id is required.
        let frame = Frame::new(MSG_PROCESS, br#"{"name":"x"}"#.to_vec()).unwrap();
        assert!(ToClient::decode(&frame).is_err());
    }

    /// OpenSpec change `agents-air-session-management`, task 1.2: the four
    /// requests and `AGENT_FORKED` encode as decision 13 gives them, a whole
    /// fork leaves `entry` out, the index's fields are left out when unset
    /// so a list from an agent without it encodes as before, and a request
    /// missing a required field is refused.
    #[test]
    fn conversation_management_messages_encode_as_designed() {
        let pinned: [(ToCore, u8, &[u8]); 5] = [
            (ToCore::AgentRewind(AgentRewind { req: 4, session: 5, entry: 3 }), 70, br#"{"req":4,"session":5,"entry":3}"#),
            (ToCore::AgentFork(AgentFork { req: 4, session: 5, entry: Some(3) }), 71, br#"{"req":4,"session":5,"entry":3}"#),
            (ToCore::AgentFork(AgentFork { req: 4, session: 5, entry: None }), 71, br#"{"req":4,"session":5}"#),
            (
                ToCore::AgentArchive(AgentArchive { req: 4, session: 5, conversation: "c".into(), archived: false }),
                72,
                br#"{"req":4,"session":5,"conversation":"c","archived":false}"#,
            ),
            (
                ToCore::AgentRename(AgentRename { req: 4, session: 5, conversation: "c".into(), title: "T".into() }),
                73,
                br#"{"req":4,"session":5,"conversation":"c","title":"T"}"#,
            ),
        ];
        for (message, msg_type, payload) in pinned {
            let frame = message.encode().unwrap();
            assert_eq!((frame.msg_type, &frame.payload[..]), (msg_type, payload));
            assert_eq!(ToCore::decode(&frame).unwrap(), message);
        }
        let forked = ToClient::AgentForked(AgentForked {
            req: 4,
            session: 5,
            conversation: AgentConversation { id: "s2".into(), cwd: "/w".into(), kept: Vec::new() },
        });
        let frame = forked.encode().unwrap();
        assert_eq!(
            (frame.msg_type, &frame.payload[..]),
            (48, &br#"{"req":4,"session":5,"conversation":{"id":"s2","cwd":"/w"}}"#[..])
        );
        // The list's new fields are left out when unset.
        assert_eq!(
            ToCore::AgentList(AgentList { req: 4, session: 5, cursor: None, archived: false }).encode().unwrap().payload,
            br#"{"req":4,"session":5}"#
        );
        assert_eq!(
            ToCore::AgentList(AgentList { req: 4, session: 5, cursor: None, archived: true }).encode().unwrap().payload,
            br#"{"req":4,"session":5,"archived":true}"#
        );
        let plain = AgentConversations {
            req: 4,
            session: 5,
            conversations: vec![ListedConversation { id: "a".into(), ..Default::default() }],
            ..Default::default()
        };
        assert_eq!(
            ToClient::AgentConversations(plain).encode().unwrap().payload,
            br#"{"req":4,"session":5,"conversations":[{"id":"a"}]}"#
        );
        let indexed = AgentConversations {
            req: 4,
            session: 5,
            conversations: vec![ListedConversation {
                id: "a".into(),
                archived: true,
                state: Some(RowState::NeedsInput),
                prompted: Some("2026-12-11T23:58:32.697Z".into()),
                ..Default::default()
            }],
            next: None,
            index: true,
        };
        assert_eq!(
            ToClient::AgentConversations(indexed).encode().unwrap().payload,
            &br#"{"req":4,"session":5,"conversations":[{"id":"a","archived":true,"state":"needs_input","prompted":"2026-12-11T23:58:32.697Z"}],"index":true}"#[..]
        );
        // An unknown state is refused whole, as any unknown enum value is;
        // the server never sends one (`list_row` leaves it out).
        let frame = Frame::new(
            MSG_AGENT_CONVERSATIONS,
            br#"{"req":4,"session":5,"conversations":[{"id":"a","state":"sleeping"}]}"#.to_vec(),
        )
        .unwrap();
        assert_eq!(ToClient::decode(&frame).unwrap_err().kind(), io::ErrorKind::InvalidData);
        for (msg_type, payload) in [
            (MSG_AGENT_REWIND, &br#"{"req":4,"session":5}"#[..]),
            (MSG_AGENT_ARCHIVE, br#"{"req":4,"session":5,"conversation":"c"}"#),
            (MSG_AGENT_RENAME, br#"{"req":4,"session":5,"conversation":"c"}"#),
            (MSG_AGENT_FORK, br#"{"req":4}"#),
        ] {
            let frame = Frame::new(msg_type, payload.to_vec()).unwrap();
            assert_eq!(ToCore::decode(&frame).unwrap_err().kind(), io::ErrorKind::InvalidData, "{msg_type}");
        }
        let frame = Frame::new(MSG_AGENT_FORKED, br#"{"req":4,"session":5}"#.to_vec()).unwrap();
        assert_eq!(ToClient::decode(&frame).unwrap_err().kind(), io::ErrorKind::InvalidData);
    }

    /// OpenSpec change `agents-air-background-work`, task 1.4: the three
    /// requests encode as decision 14 gives them, a watch of main leaves
    /// `thread` out, a `thread` is left out of the four messages that carry
    /// one when unset so a main conversation's encode as before, and a
    /// request missing a required field or naming an unknown action is
    /// refused.
    #[test]
    fn background_work_messages_encode_as_designed() {
        let pinned: [(ToCore, u8, &[u8]); 7] = [
            (ToCore::AgentWatch(AgentWatch { req: 4, session: 5, thread: Some(2) }), 74, br#"{"req":4,"session":5,"thread":2}"#),
            (ToCore::AgentWatch(AgentWatch { req: 4, session: 5, thread: None }), 74, br#"{"req":4,"session":5}"#),
            (
                ToCore::AgentStopTask(AgentStopTask { req: 4, session: 5, task: "b1".into() }),
                75,
                br#"{"req":4,"session":5,"task":"b1"}"#,
            ),
            (ToCore::AgentGoal(AgentGoal { req: 4, session: 5, action: GoalAction::Pause }), 76, br#"{"req":4,"session":5,"action":"pause"}"#),
            (ToCore::AgentGoal(AgentGoal { req: 4, session: 5, action: GoalAction::Resume }), 76, br#"{"req":4,"session":5,"action":"resume"}"#),
            (ToCore::AgentGoal(AgentGoal { req: 4, session: 5, action: GoalAction::Clear }), 76, br#"{"req":4,"session":5,"action":"clear"}"#),
            (
                ToCore::AgentFetch(AgentFetch { req: 4, session: 5, before: 9, max_bytes: 1024, thread: Some(2) }),
                MSG_AGENT_FETCH,
                br#"{"req":4,"session":5,"before":9,"max_bytes":1024,"thread":2}"#,
            ),
        ];
        for (message, msg_type, payload) in pinned {
            let frame = message.encode().unwrap();
            assert_eq!((frame.msg_type, &frame.payload[..]), (msg_type, payload));
            assert_eq!(ToCore::decode(&frame).unwrap(), message);
        }
        let answer = |thread| ToCore::AgentPermission(AgentPermission { req: 4, session: 5, entry: 3, option: None, thread });
        assert_eq!(answer(None).encode().unwrap().payload, br#"{"req":4,"session":5,"entry":3}"#);
        assert_eq!(answer(Some(2)).encode().unwrap().payload, br#"{"req":4,"session":5,"entry":3,"thread":2}"#);
        let transcript = |thread| ToClient::Transcript(Transcript { session: 5, thread, events: Vec::new() });
        assert_eq!(transcript(None).encode().unwrap().payload, br#"{"session":5,"events":[]}"#);
        assert_eq!(transcript(Some(2)).encode().unwrap().payload, br#"{"session":5,"thread":2,"events":[]}"#);
        let page = |thread| ToClient::AgentPage(AgentPage { req: 4, session: 5, thread, events: Vec::new(), last: None });
        assert_eq!(page(None).encode().unwrap().payload, br#"{"req":4,"session":5,"events":[]}"#);
        assert_eq!(page(Some(2)).encode().unwrap().payload, br#"{"req":4,"session":5,"thread":2,"events":[]}"#);
        for (msg_type, payload) in [
            (MSG_AGENT_WATCH, &br#"{"req":4}"#[..]),
            (MSG_AGENT_WATCH, br#"{"req":4,"session":5,"thread":-1}"#),
            (MSG_AGENT_STOP_TASK, br#"{"req":4,"session":5}"#),
            (MSG_AGENT_GOAL, br#"{"req":4,"session":5}"#),
            (MSG_AGENT_GOAL, br#"{"req":4,"session":5,"action":"set"}"#),
            (MSG_AGENT_FETCH, br#"{"req":4,"session":5,"before":9,"max_bytes":1,"thread":"2"}"#),
        ] {
            let frame = Frame::new(msg_type, payload.to_vec()).unwrap();
            assert_eq!(ToCore::decode(&frame).unwrap_err().kind(), io::ErrorKind::InvalidData, "{msg_type}");
        }
    }

    /// OpenSpec change `agents-option-restore-fresh`, task 2.1: a
    /// conversation's kept values ride on `SPAWN_AGENT`'s `conversation` and
    /// on `AGENT_CHOOSE`, round trip, and are left out when there are none,
    /// so a message without them encodes as before.
    #[test]
    fn kept_values_ride_on_a_continue_and_are_left_out_when_none() {
        let model = KeptOption {
            id: "model".into(),
            name: "Model".into(),
            value: OptionValue::Choice { value: "sonnet".into() },
            shown: "Sonnet".into(),
        };
        let fast = KeptOption {
            id: "fast".into(),
            name: "Fast mode".into(),
            value: OptionValue::Toggle { on: false },
            shown: "off".into(),
        };
        let spawn = ToCore::SpawnAgent(SpawnAgent {
            req: 1,
            command: "agent".into(),
            conversation: Some(AgentConversation {
                id: "s1".into(),
                cwd: "/w".into(),
                kept: vec![model.clone(), fast.clone()],
            }),
            ..Default::default()
        });
        let frame = spawn.encode().unwrap();
        assert_eq!(
            frame.payload,
            br#"{"req":1,"command":"agent","args":[],"cwd":null,"env":{},"policy":"kill","conversation":{"id":"s1","cwd":"/w","kept":[{"id":"model","name":"Model","value":{"kind":"choice","value":"sonnet"},"shown":"Sonnet"},{"id":"fast","name":"Fast mode","value":{"kind":"toggle","on":false},"shown":"off"}]}}"#
        );
        assert_eq!(ToCore::decode(&frame).unwrap(), spawn);

        let choose = ToCore::AgentChoose(AgentChoose {
            req: 2,
            session: 5,
            conversation: Some("s1".into()),
            suggestions: Suggestions::On,
            kept: vec![model],
        });
        let frame = choose.encode().unwrap();
        assert_eq!(
            frame.payload,
            br#"{"req":2,"session":5,"conversation":"s1","kept":[{"id":"model","name":"Model","value":{"kind":"choice","value":"sonnet"},"shown":"Sonnet"}]}"#
        );
        assert_eq!(ToCore::decode(&frame).unwrap(), choose);

        // Without them, as before this change.
        let frame = ToCore::AgentChoose(AgentChoose {
            req: 2,
            session: 5,
            conversation: Some("s1".into()),
            suggestions: Suggestions::On,
            kept: Vec::new(),
        })
        .encode()
        .unwrap();
        assert_eq!(frame.payload, br#"{"req":2,"session":5,"conversation":"s1"}"#);

        // A kept value missing a field, or of an unknown kind, doesn't decode.
        for payload in [
            &br#"{"req":2,"session":5,"conversation":"s1","kept":[{"id":"model"}]}"#[..],
            br#"{"req":2,"session":5,"conversation":"s1","kept":[{"id":"m","name":"M","value":{"kind":"slider"},"shown":"S"}]}"#,
            br#"{"req":2,"session":5,"conversation":"s1","kept":{"model":"sonnet"}}"#,
        ] {
            let frame = Frame::new(MSG_AGENT_CHOOSE, payload.to_vec()).unwrap();
            assert!(ToCore::decode(&frame).is_err(), "{}", String::from_utf8_lossy(payload));
        }
    }

    #[test]
    fn only_antigravitys_program_is_named_agy() {
        for agy in ["agy", "AGY.EXE", "agy.cmd", "/opt/bin/agy", r"C:\Users\dev\AppData\Roaming\npm\agy.cmd", "Agy.Exe"] {
            assert!(names_agy(agy), "{agy}");
        }
        for other in ["codex-acp", "npx", "agy-wrapper", "agy.sh", "/opt/agy/bin/run", "", "agy.exe.bak", "notagy"] {
            assert!(!names_agy(other), "{other}");
        }
    }
}

/// OpenSpec change `env-secrets`, decision 6: the messages that carry a
/// program's environment print its names and never its values, and their
/// bytes on the wire are what they were.
#[cfg(test)]
mod env_redaction {
    use super::*;

    const VALUE: &str = "sk-secret-123";

    fn env() -> BTreeMap<String, String> {
        BTreeMap::from([("OPENAI_API_KEY".to_string(), VALUE.to_string())])
    }

    fn spawn() -> Spawn {
        Spawn {
            req: 1,
            command: Some("/bin/sh".into()),
            args: Vec::new(),
            cwd: None,
            env: env(),
            cols: 80,
            rows: 24,
            cell_w: 0,
            cell_h: 0,
            scrollback: 1000,
            policy: Policy::Kill,
            profile: None,
            cwd_required: false,
        }
    }

    fn every_message_with_an_environment() -> Vec<ToCore> {
        vec![
            ToCore::Spawn(spawn()),
            ToCore::SpawnAgent(SpawnAgent { req: 2, command: "codex-acp".into(), env: env(), ..Default::default() }),
            ToCore::AgentRestart(AgentRestart { req: 3, session: 4, command: "codex-acp".into(), env: env(), ..Default::default() }),
            ToCore::AgentClear(AgentClear { req: 5, session: 6, command: "codex-acp".into(), env: env(), ..Default::default() }),
            ToCore::QuotaRead(QuotaRead {
                req: 7,
                readers: vec![QuotaReader { profile: "Antigravity".into(), program: "agy".into(), env: env() }],
                ..Default::default()
            }),
        ]
    }

    #[test]
    fn a_start_message_prints_its_environment_names_and_no_value() {
        for message in every_message_with_an_environment() {
            for printed in [format!("{message:?}"), format!("{message:#?}")] {
                assert!(!printed.contains(VALUE), "{printed}");
                assert!(printed.contains("OPENAI_API_KEY"), "{printed}");
            }
        }
    }

    #[test]
    fn a_start_message_still_sends_its_environment_values() {
        for message in every_message_with_an_environment() {
            let frame = message.encode().unwrap();
            let payload = String::from_utf8(frame.payload.clone()).unwrap();
            assert!(payload.contains(r#""OPENAI_API_KEY":"sk-secret-123""#), "{payload}");
            assert_eq!(ToCore::decode(&frame).unwrap(), message);
        }
    }

    #[test]
    fn a_spawn_encodes_byte_for_byte_as_before() {
        let frame = ToCore::Spawn(spawn()).encode().unwrap();
        assert_eq!(
            String::from_utf8(frame.payload).unwrap(),
            r#"{"req":1,"command":"/bin/sh","args":[],"cwd":null,"env":{"OPENAI_API_KEY":"sk-secret-123"},"cols":80,"rows":24,"cell_w":0,"cell_h":0,"scrollback":1000,"policy":"kill"}"#
        );
    }
}
