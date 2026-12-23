# Functional core, imperative shell

In Brindle every decision is a pure function or a GPUI-free model, and the code around it (a GPUI entity, a connection thread, an event-loop handler, `main.rs`) only gathers inputs, calls it and applies the result. The split is by module and type inside `brindle` and `brindle-remote-agent`, and by crate for `brindle-term-core` and `brindle-transcript`, which are pure as a whole. Code review enforces the **Rules** section; reviewers cite rules by number (`fcis R3`).

## Why

Brindle's shell is expensive to test: a view needs a window, a server role needs a process, and the suite that drives them takes minutes and opens windows. Every decision left inside a view or a thread can only be checked there. Decisions kept pure are checked in milliseconds by `cargo test` on Linux and Windows alike, including the ones about the other platform's data. The server core and the app also have to agree exactly on parsing, marks and status, or a replay drifts; sharing one pure crate is what keeps them identical.

## The idea

- A decision takes values and returns values. Time, environment variables and anything else ambient are arguments.
- A view holds a model and dispatches on what it returns. A thread or loop reads, calls a pure function, and writes.
- The boundary is plain data, never a GPUI handle, a socket or a callback into the world.

```rust
// src/zone_feed/pace.rs: the pacing decision is pure, and `now` is a parameter.
pub fn step(last_update: Option<Instant>, quick: u32, now: Instant) -> (u32, Option<Duration>) { … }

// The event task around it only reads the clock and waits:
let (quick, wait) = pace::step(self.last_update, self.quick, Instant::now());
if let Some(wait) = wait { timer(wait).await; }
```

## Idioms

**Ambient inputs as arguments.** The caller reads the environment; the helper decides.

```rust
// src/terminal/cmdline.rs
pub fn windows_editor_command(visual: Option<&str>, editor: Option<&str>, path: &str) -> (String, Vec<String>)
// src/reattach.rs: seconds are passed in, never read
pub fn age(started: u64, now: u64) -> Option<String>
// src/notify/policy.rs
impl RateLimiter { pub fn allow(&mut self, tab: u64, source: Source, now: Instant) -> bool }
```

**A probe for a path the function derived.** When the decision is "the first candidate that exists", the function builds the candidates and asks a read-only probe about each (R5); the shell passes the real check, and tests pass a closure over a set.

```rust
// remote-protocol/src/scope.rs: whether the user manager's socket exists, whether a PATH entry's systemd-run is executable
pub fn decide(no_scope: Option<&OsStr>, runtime_dir: Option<&OsStr>, path: Option<&OsStr>,
              exists: impl Fn(&Path) -> bool, executable: impl Fn(&Path) -> bool) -> Outcome
// src/terminal/cmdline.rs: pwsh, then powershell, in each PATH entry; the shell passes `|path| path.is_file()`
pub fn windows_default_program(path_dirs: impl IntoIterator<Item = PathBuf>, comspec: Option<&str>,
                               is_file: impl Fn(&Path) -> bool) -> (String, Vec<String>)
```

**A model under a view.** The model owns the state and every rule about it; the view owns focus, entities and painting.

```rust
// src/picker/sessions.rs: pure. `answer` applies one endpoint's listing; `view` builds the rows and the row to keep.
pub struct SessionsModel { … }
// The workspace holds it in PaletteKind::Sessions { model } and only passes answers in and rows out.
```

`FontsState` (settings dialog), `EditState` (`brindle-ui`'s text input) and `layout::group` follow the same shape.

**Owned mutation.** A model's methods take `&mut self` and change only the model. That is this repo's form of a state transition: ownership makes the change visible at the call site, and nothing else is touched.

**The other platform's data.** A helper that reads Windows paths or command lines is plain string code, so it compiles and is tested on Linux: `conpty::cmdline::program_stem` splits on `/` and `\` itself, because `Path` splits only on `/` there, and `server_dir::check_pipe_name` reads a pipe name as text. Win32 codes and states are plain values too: `pipe_state` keeps a Windows pipe's read and write states with the error codes written as numbers, and a Windows-only test compares each with the `windows` crate's constant.

## How it applies here

### Whole pure modules (checked by `tests/architecture.rs`)

Every line of production code in these is pure. `the_pure_modules_read_nothing_ambient` holds each file to R2 and R3, and its list is this table's. A directory module is listed file by file (its test-only `harness.rs` aside), so a file added to it is listed too.

| Pure code | What it decides |
| --- | --- |
| `brindle-term-core` (whole crate) | parsing, OSC 133 marks, OSC 7501 status records, replay rendering, the emulator's state |
| `brindle-transcript` (whole crate) | the transcript's events, their encoding and decoding, and the fold both sides apply them with |
| `term-core/src/progress.rs` | a terminal's OSC 9;4 progress after each report, and which of its terminals' progress a tab's bar shows |
| `term-core/src/context.rs` | a terminal's OSC 3008 context stack after each start or end, its limits, and the badge its notable context gives |
| `term-core/src/pointer.rs` | a terminal's OSC 22 pointer shape stacks after each set, push or pop, the names Brindle shows, and the reply each query gets |
| `term-core/src/kitty.rs` | what one OSC 99 chunk says: its id, payload type, metadata and checked payload, or that it is ignored |
| `term-core/src/directory.rs` | a directory written one way for its host's path style (`normal_dir`), whether two directories are one (`same_dir`), and what lies below one (`dir_within`) |
| `transcript/src/cut.rs` | what an entry keeps when it is cut to a byte bound, kind by kind, and which entry can stand in place of which: never one that would answer a request (OpenSpec change `agents-breadcrumb-menus`) |
| `transcript/src/form.rs` | whether a question's answer fits its form (`check`: each field's kind, bounds, format and pattern, the choices, and the `Other` answers), the words for each problem, and an answered question's summary (OpenSpec change `agents-form-elicitation`) |
| `transcript/src/list_pages.rs` | how a list of commands or options splits into page events within one event's room, a select too large for a page continuing its choices on the next, so the core's live list and a replay page the same way (OpenSpec change `agents-bounds-no-silent-loss`) |
| `src/notify/kitty.rs` | how a terminal's OSC 99 chunks come together into notifications, the replies and reports written back byte for byte, what a click or a close writes, and which notifications are open, replaced or closed |
| `src/grid_size.rs` | grid cell dimensions, limits (`clamped`), and attach sizes (`listed`) shared by terminals and relay requests |
| `src/icon/model.rs` | the app icon a theme gives (shipped or themed), its SVG, PNGs and `.ico`, a window's icon sizes, the launcher refresh's plan over gathered facts, the render generations, and where `--install-desktop` puts the shortcut's icon (`themed-app-icon`) |
| `src/tab_note.rs` | terminal notice-line formatting (`line`, stripping C0/C1 controls) and repeat suppression (`NoteGate`) |
| `src/session_env/mod.rs` | child and merged session environments (`child_env`, `merged_env`, `merge_environment`) for terminals, agents, and relay spawns |
| `src/session_env/wait.rs` | which starts wait for the base environment, who goes on after a read, and what the zone's overlay says (`Waits`, `waiting_text`) |
| `src/secrets/{names,plan,lock,notices}.rs`, `src/secrets/store/{blob,key_slot}.rs` | env secrets (`env-secrets`, `secrets-unlock-on-request`): secret and variable names and the redacting `SecretValue`, the scope merge into a start's plain and wanted environment and its resolution, the lock state machine (a prompt only on an asked unlock, the window warning), the unset and warning texts, the Windows store's versioned blob, and the key slot a workstation lock's forget wins against an unlock under way |
| `src/zone_feed/events.rs` | the shared event gate (`EventGate`, `EVENT_MARKS`), admitting, merging, and dropping side events at high/low marks |
| `src/pointer_hook.rs` | the pointer debug steps as data: parsing a step's cell or element name (`HitName`, closed and worded as the dump words things), where a name resolves among a frame's records (`resolve`, `Miss`), the input events a step is dispatched as (`plan`, `input`, `Held`), the checks on held presses (`check_holds`), and the dump's `--- hit` and miss lines |
| `src/terminal/{keys,mouse}.rs` | xterm key and mouse encodings |
| `src/terminal/pointer.rs` | the platform pointer each OSC 22 shape shows as, and which pointer the grid shows (link, selection, program, Brindle's own) |
| `src/terminal/cmdline.rs` | the Windows default program, the Unix and Windows editor commands, the Unix default program, and the terminal title rules (`program_title`, `terminal_automatic_title`) |
| `src/terminal/feedback.rs` | the label a mouse copy or paste shows at the pointer: its text, whether it shows, fades or is gone at a moment, when it must next be drawn, and that a new one replaces the old |
| `src/terminal/dir_check.rs` | whether the directory a local program last reported exists, from checks the terminal runs off the UI thread: which directory to check next, one at a time, and which answer still counts |
| `src/notify/policy.rs` | whether to notify, the notification's text, rate limits |
| `src/tray/model.rs` | the background indicator (OpenSpec change `server-tray-indicator`): which sessions are in the background, the counts, tooltip and menu rows it shows, what a pick from its menu does against the newest listing, the tray process's life (`step`: start grace, leaving and retaking, the unreachable bound, turned off, replaced), the Linux fallback's notifications and the test stand-in's lines |
| `src/tray/start.rs` | whether Brindle starts a tray (`start_plan`), the Windows copy's plan, directory and set-aside names, and which glyph a taskbar theme shows |
| `src/agent/transcript.rs` | the app's one door to `brindle-transcript` (its re-exports), and the status a live or listed agent session's activity shows |
| `src/agent/spawn.rs` | what an agent session's start asks for: its command, directory and environment, local or remote |
| `src/agent/close.rs` | whether closing zones asks first (a working or blocked agent among them), and the question's words |
| `src/server/agent.rs` | client-side agent session outcomes (`NotSent`, `ReplyError`, `StartFailure`), decoded sink payloads (`ConversationPage`, `AttachmentChunk`, `FoundFiles`), the protocol 4 gate (`agent_start`), and `SPAWN_AGENT`/`AGENT_RESTART` request structs (`Keeping`, `AgentSpawnRequest`, `AgentRestartRequest`) |
| `src/server/client/endpoint_env.rs` | which environment a remote start runs in: the messages that start a program, the endpoint's environments from `RELAY_HOST`, the login shell's or the SSH session's for each start, the request's over it, and the fallback line's words |
| `src/server/client/upload.rs` | a connection's uploads: one at a time, the others waiting their turn; an upload's begin, then its pieces one at a time as the writer takes each, then its end; what a stop and a lost link do |
| `src/agent/login.rs` | what an agent's terminal login runs: its command and arguments, the variables it applies and the ones it leaves out (`DENIED_ENV`), whether the profile's command re-parses its arguments (a batch file, `cmd /c`, `ssh`) and withholds it, and the environment the login's zone gets |
| `src/agent/shared.rs` | the fold an agent session's reader and its zone share: the transcript from the server's events, and what changed since the zone last looked |
| `src/agent/markdown.rs` | the app's one door to `pulldown-cmark` (`only_the_markdown_module_names_the_parser`): an agent message's or thought's Markdown as `brindle-ui`'s rich-text blocks, one part per top-level block, with bare URLs, tooltips and the nesting and table-width bounds; what a press on a link an agent wrote does; each table's start in its source (`Part.tables`) and its cells as written (`table_at`); and the dump's words for a part |
| `src/agent/table_copy.rs` | a table in an agent message or thought as Markdown (each cell as written, the delimiter row rebuilt from the alignments) or as plain HTML (a closed set of elements, all text escaped, a link kept only for `http`, `https` and `mailto`), over the parser-free `SourceTable` that `markdown.rs` reads (OpenSpec change `agents-table-copy`) |
| `src/agent/tool.rs` | a tool call's detail in an agent zone: its parts (text, diff and output lines a part at a time, locations, raw values, the marks for what was left out), the summary on its line, what its copy buttons copy, and whether its row is open (`row_state`, over `[agent]`'s policy, the user's choice and a pending permission) |
| `src/agent/asked.rs` | what a pending permission request shows of what it approves (OpenSpec change `agents-permission-command`): the command and every field of its raw input, each left out only when a part Brindle made already draws its key and value, the command last, by the buttons, with blank and direction-turning characters written out |
| `src/agent/model/{mod,phase,ledger,queue,prompt,prompt_list,startup,login,recovery,choosing,paging,attention,dump,options,attach,mention,usage,limits,quota,plan,question,sheet,failure,suggestion,change,notices,points,children,background,selection}.rs`, `src/agent/model/list/{mod,change,blocks,steps,facts}.rs` | everything an agent zone shows and decides: the conversation it shows (the main one or a subagent's), the breadcrumb's trail, Next and Previous Subagent, the background-work menu's rows and trigger, a task's sheet, which user messages offer Rewind and Fork, the rewind confirmation's words, the draft a rewind puts back, and the rewind and fork palettes' rows, a waiting question's draft, its problems, the values a submit sends and the preview shown, the one sheet it shows and which tool call Previous and Next Tool Call open, the agent's plans, their summary lines, items and whether they show open, the next prompt's attachments, the `@` word's file searches (one in flight, the latest query behind it), the rows their answer gives and what choosing one attaches, what sending them sends, dropped files and the conversation's kept-text rows; its blocks and their splices, the rendered parts of its agent messages and thoughts, the queue row, the failure alert, a failure record's Retry and New conversation actions, a compaction's marker line, the predicted prompt's button and its label, the login row and what a choice, Cancel login or a login zone's end does, the prompt's status and sends, the early prompt, what enter, tab and shift-tab do on a list item of the prompt (its continuing, ending, nesting and numbering), the start's steps, pending options and times, thoughts, permissions, status, notices, title, the context's usage note, which of the agent's quota windows show and how they are named, whether a rename is sent, the conversation's selection (a press, a drag, its slices, what a copy gives, and following the list), and dump; the absorb's two halves and the draw, the facts kept as copies are applied, and the step groups; and whether a server's protocol can start an agent session |
| `src/agent/conversations.rs` | an agent's earlier conversations (OpenSpec change `agents-session-list`): which zone lists them and in which directory, where a chosen one opens, which one `-c` continues, the "ago" times, and the conversations palette's states, rows, archived stage, row menu and dump, and where a listed conversation is renamed and whether it can be archived (`agents-air-session-management`) |
| `src/agent/mentions.rs` | file mentions in an agent zone's prompt (OpenSpec change `agents-file-mentions`): where an `@` word is under the cursor and what it asks for, and the text once a chosen file's word is taken out |
| `src/agent/commands.rs` | an agent zone's slash commands and session options (OpenSpec change `agents-commands`): what a prompt beginning with `/` is, the option commands and their long names, the completion list and its keys, what a submit does before anything is sent, the options under the prompt input, the next mode and the options palette's rows |
| `src/layout.rs` | the layout a tab is detached with (`record`), and which tabs and splits a launch rebuilds from them (`group`) |
| `src/zone_tree.rs` | a local tab's split tree of zones (`ZoneTree`, `ZoneId`): a split, a removal, each zone's rectangle and which zone a directional move focuses; and where a split's new zone runs and starts (`split_target`) |
| `src/start_dir.rs` | where a new zone starts, as one order (`remote_start`, `local_start`): a requested directory or the active zone's (when the profile pins none), the profile's `cwd`, a remote's `cwd`, then home (`~` on a remote); and a remote's default directory under a config (`remote_default`) (OpenSpec change `remotes-default-directory`) |
| `src/reattach.rs` | which profile a session takes, which sessions are swept into tabs, which endpoints stay connected |
| `src/ids.rs` | stable window identities (`TabId`, `TabTarget`, `ZoneId`) |
| `src/mark.rs` | whether a tab's face or a zone's header leads with a dot or a spinner (`Mark`, `mark`) |
| `src/recent_dirs.rs` | the directories agent zones were started in, per host (`RecentDirs`): recording, forgetting, equality (a trailing separator, Windows case), the bounds, and the file's text in and out (OpenSpec change `agents-directory-picker`) |
| `src/agent_options.rs` | the option values agent profiles remember (`Remembered`): remembering, forgetting, renaming, the bounds, and the file's text in and out, keeping the tables it doesn't know (OpenSpec change `agents-option-memory`) |
| `src/directory_palette.rs` | the directory palette's model (`DirectoryModel`), for agent and terminal profiles: its rows and their order, the typed path per path style, folders folded and labelled, the lookup in flight and the latest text behind it, what an answer marks, a choice, tab's completion, the highlight kept by value and the dump line, and a directory in full or shown from its host's home (`expand`, `shown`) (OpenSpec changes `agents-directory-picker`, `profiles-ask-directory`, `agents-remote-home-paths`) |
| `src/workspace/{tabs,launch,overlays,previews,notices,targets}.rs` | which agent zone takes a terminal's output; which tab is active once one is added, removed, switched to or moved, and where a new one goes; the directory a new tab starts in; what asking for an overlay does while another shows; the theme and profile a tab shows while the settings dialog previews them; which transient notices the config line shows, and when the next one goes |
| `src/palette_rows.rs` | plain palette rows and groups (`PaletteRow`, `PaletteGroup`) |
| `src/picker/sessions.rs` | the sessions palette's state and rows: what each endpoint listed, the sessions killed from it and the failed kills, the highlighted row, whether every endpoint has answered |
| `src/settings_dialog/remotes.rs` | the settings dialog's Remotes section (`RemotesState`, OpenSpec change `remotes-named`): the list of the `[remotes.<name>]` tables and which profiles name each, the remote editor and its fields, the name rules, the rename held for a warning, the delete refused while a profile names the remote, and the `ConfigEdit` each save or delete asks for |
| `src/settings_dialog/themes.rs` | the settings dialog's Theme section (`ThemesState`): the theme list and its selection by name, the theme editor and its fields (`FieldId`), what deleting a theme refuses, and the `ConfigEdit` each operation writes |
| `src/settings_dialog/usage_model.rs` | the settings dialog's Usage section (`UsageModel`, OpenSpec change `agents-usage-ledger`): the period and its first UTC day, which ask is current and the late answers it drops, each host's answer, the rows by host, profile, agent and model with a name no current profile has marked, the sum of the hosts that answered with each currency apart, and the limits each agent reported, read by the zone's parsers with a past reset marked |
| `ui/src/filter.rs`, `ui/src/primitives/placement.rs`, `ui/src/primitives/text_selection.rs` | filtering, where an overlay goes, and selecting drawn text (OpenSpec change `agents-chat-selection`): where a point lands among texts, what a word is, a selected range's quads row by row, and how fast a drag past a scroller's edge scrolls |
| `remote-protocol/src/{client,holder,wire,version,relay,upgrade}.rs` | encoding, decoding, version negotiation, whether a build is newer |
| `remote-protocol/src/{access,hresult}.rs` | who may use a pipe, and an `HRESULT`'s Win32 code |
| `remote-agent/src/conpty/cmdline.rs` | launch-line quoting, the program and environment a session starts with |
| `remote-agent/src/server/core/attachments.rs` | the attachment store: the cache and attachments directories, a store's name, a spawn's keep time, which uploads a connection holds and a prompt takes, what an attach, a change of what a session references, an adoption and a session's end write and remove, and which store directories a sweep removes |
| `remote-agent/src/server/core/files.rs` | a client's file search of an agent session's directory: what a query is, which entries are listed and which directories descended, how a path ranks, which ignore files apply where and in what order (OpenSpec change `agents-file-mentions-ignore-files`: the repository's root found in the listing or above, a nested repository starting afresh), and where the breadth-first walk stops (its depth, entry and time bounds, the clock read through the `Tree` it is given, which also reads the ignore files) |
| `remote-agent/src/server/core/ignore.rs` | one ignore file's patterns (OpenSpec change `agents-file-mentions-ignore-files`): gitignore's grammar parsed from bytes the shell read, its bounds, case folding per path style, and whether a path is left out or taken back, matched without backtracking and within a count of steps per path (no clock) |
| `remote-agent/src/server/core/dirs.rs` | a client's directory lookup (OpenSpec change `agents-directory-picker`): what a request may ask, a typed path split into the folder to read and the start of a name per path style, `~`, which folders match and in what order, and where the read stops (its name, entry and time bounds, the reader, the directory probe and the clock passed in) |
| `remote-agent/src/server/core/git.rs` | a directory's git state (OpenSpec change `agents-git-status`): which directory may be read, the commands and their environment (git's redirecting variables left out), how `git status --porcelain=v2`, `rev-parse` and `diff-index --shortstat` read, a record cut short at the output's cap left out, how each command's end folds into one closed `GitState` (the retry without untracked files, not a repository, git's own refusal, no git, too slow), which agent events end work, and when a directory is read again (`GitSchedule`: 5 s start to start, one trailing read, `now` passed in) |
| `remote-agent/src/server/{core,holder}/policy.rs` | the server core's `Lifecycle` (when it accepts clients, the reconnect grace, when it exits), what a `HELLO` gets, the queue marks, where spawns go and which holders drain, what a client's leaving, an exit and the grace period's end do to a session, which attaches are refused, which sessions a returning owner gets back, which foreground programs are looked at, when an agent session is checkpointed, whether an agent's or a shared process's checkpoint is appended or whole, which holders take pipe spawns, which agent spawns are refused, what a client below protocol 4 is shown and refused; the holder's spawn refusals, when an exited session is drained, when it starts a core |
| `remote-agent/src/server/login_env.rs` | reading a login shell's environment for the relay: the command each shell is run as (or why it can't be), the `login-env` role's dump and how it is read and bounded, which variables come from the relay's own environment, the passwd basics an endpoint's environment gets, and each failure's words |
| `remote-agent/src/server/platform/{ready_arg,ensure_dir,pipe_state,wait,piped}.rs`, `remote-agent/src/conpty/{choice,hosts}.rs`, `remote-agent/src/pty/{program,stat}.rs` | beside a platform seam: a role's ready argument, whether the server directory is used, made or refused, a pipe's read and write states, a Win32 wait's timeout in milliseconds, a pipe session's Windows creation flags, handle list and job limit, its program, command line and environment, the batch-file hint and its hang-up steps, the directory an agent session works in, which ConPTY is loaded, which processes a console's hang-up ends, a Linux session's shell, home, start directory and `TERM`, and `/proc` stat fields |
| `remote-agent/src/acp/{envelope,forms,dialect}.rs`, `remote-agent/src/acp/v1/{decode,encode}.rs` | what a line from an ACP agent is: its JSON-RPC envelope and its request id kept as sent; the forms the reducer reads and the requests it asks for, in Brindle's own types; which ACP version a session speaks; and, per version, how its messages read into the forms (updates by kind, tool calls, permission requests, stop reasons, the `initialize` answer and a version refusal's versions) and the bytes of each line the core writes |
| `remote-agent/src/acp/scan.rs` | the top level of a line too long to keep (OpenSpec change `agents-bounds-no-silent-loss`): its `id`, `method`, and `jsonrpc` found wherever they sit, in bounded state fed as the line is dropped, and when the scan gives up (not an object, a repeated or unreadable `id` or `method`, a capture past its bound) |
| `remote-agent/src/acp/diff.rs` | a file change's hunks from its old and new text: which lines changed (`similar`'s Myers, with no deadline), the context around them, their 1-based starts, how many lines are kept within the item limit, and the line count past which texts aren't compared |
| `remote-agent/src/acp/patch.rs` | a file change from a Git patch (`agents-air-extensions` decision 5): its operation from the headers, its hunks and their 1-based starts, the lines kept within the item limit as `diff.rs` keeps them, and why a patch is refused (several files, no hunk, a bad header, counts that disagree, a binary patch, a rename, or past `MAX_PATCH`) |
| `remote-agent/src/acp/air.rs` | JetBrains' AIR records read from a `_meta` value (`agents-air-extensions` decision 3): whether the namespace and each record are of version 1, each record's shape and the enum values Brindle maps, and why a present record wasn't read (another version, or malformed) |
| `remote-agent/src/acp/limits.rs` | the bounds on what an agent session holds and sends (an entry's text, every other field, a permission's options and ids, a terminal id, a session id, the log and the prompt) and their sums: that every event fits a frame and every checkpoint a holder (OpenSpec change `agents-event-bounds`) |
| `remote-agent/src/agent_files/mod.rs` | which agent has files beside it the server reads (`Source`, from its `initialize` name), each source's key and home, and whether a session id is one file name (OpenSpec changes `agents-usage-codex`, `agents-usage-copilot` and `agents-usage-ledger`) |
| `remote-agent/src/agent_files/copilot.rs` | where Copilot keeps its event logs (`COPILOT_HOME`, else `.copilot` in the agent's home) and which file is a session's (refusing an id that isn't one file name), and the sums of a log's `session.usage_record` lines fed in pieces of any size, skipping cut, long and unreadable lines (OpenSpec change `agents-usage-copilot`) |
| `remote-agent/src/agent_files/claude.rs` | where Claude Code keeps its transcripts (`CLAUDE_CONFIG_DIR`, else `.claude` in the agent's home), the project folder a working directory names and which file is a session's (refusing an id that isn't one file name), and the sums of a transcript's responses by model, fed in pieces of any size: a request's repeated lines counted once, the last 256 ids skipped, at most 8 models, skipping cut, long and unreadable lines (OpenSpec change `agents-usage-ledger`) |
| `remote-agent/src/agent_files/forward.rs` | the forward read Copilot's and Claude's logs share: where a read goes on from (the same file, not shrunk), whether it ended, found nothing or is behind, and a log's complete lines from pieces of any size, a long line passed over unbuffered (OpenSpec changes `agents-usage-copilot` and `agents-usage-ledger`) |
| `remote-agent/src/agent_files/codex.rs` | where Codex keeps its rollouts (`CODEX_HOME`, else `.codex` in the agent's home), which day folders to look in and which file is a session's, and the newest `token_count` record's `rate_limits` in a rollout's tail, skipping cut, long and unreadable lines (OpenSpec change `agents-usage-codex`) |
| `remote-agent/src/usage/{mod,fold,file,query}.rs` | the usage ledger (OpenSpec change `agents-usage-ledger`): a report's UTC day, a reported cost in whole nanos, which kind owns each figure of a conversation and how a report joins the count (a total replaces, a turn adds, records fill only what nothing else reports, a higher kind takes back what a lower one counted, a continue the ledger doesn't know counts only its gain), how a cost is paid for by the profile's setting and the agent's login (`billing_of`) and that costs paid for differently are never summed, the limits and plans kept as reported, the bounds (old days merged into their months, idle conversations retired), the totals and the conversations of a span of days within a reply's rows and bytes, a conversation's total cost, the ledger file's format 1 and where it goes (OpenSpec change `agents-billing-plan` for the payment, months, conversations and plans) |
| `remote-agent/src/usage/{agy,readers}.rs` | Antigravity's limits as `agy usage` prints them (OpenSpec change `agents-usage-antigravity`): which program is Antigravity's, the commands and their environment, the JSON groups and the text rows as pools of used shares, a bad bucket or row counted and left out, the exit 2 that asks for the text form, how each run's end becomes one closed outcome (read, not found, Antigravity's own error line, too slow, unreadable), and when a profile may be read again: once a minute, a request during a read joining it |
| `remote-agent/src/acp/uri.rs` | a path on the agent's host as a `file://` URI: which bytes are percent-encoded, and how a Unix, a Windows drive and a UNC path are written (OpenSpec change `agents-prompt-context`) |
| `remote-agent/src/acp/base64.rs` | an image's bytes as standard base64 for ACP's `image` content: the alphabet, the padding and the encoded length (OpenSpec change `agents-prompt-images`) |
| `remote-agent/src/acp/plain.rs` | a command's output as plain text: which escape sequences and controls are removed, what a carriage return leaves of a line, which line is held until its line break, when an unterminated string form stops hiding text, and how a character split across two pieces reads |
| `remote-agent/src/acp/{lines,rpc}.rs` | where the agent's stdout splits into lines, which lines are too long, what a cut front drops, and how many bytes a checkpoint covers; the next request id, which request a response answers, which permission requests wait (at most 16) and by which id each is answered, and the ACP version the session speaks |
| `remote-agent/src/acp/reduce/{mod,lifecycle,turn,tools,permission,login,list,text,options,attach,starting,restore,clear,plans,terminals,rename,info,question,usage,cursors,rewind,fork,send_now,asks,children}.rs` | what an ACP agent's messages, a client's agent commands and the holder's events do to an agent session: the start sequence and why it failed, what a session or usage update keeps and how it merges into what was kept, what a prompt answer, a cost and a read beside the agent report to the usage ledger, which option a starting value names and which choice it means, which option values a conversation keeps and which a continue sets back, which plans a session keeps and when one changed, what a dismissal removes and keeps away, chunk runs merged into entries, tool calls by id, which permission requests and questions wait and how each is answered, which subagents are held, which of their logs are full or short and what a trim or a cut leaves of one, which of their requests the main conversation is told of and when one is settled, which forms are shown whole or declined whole, which commands an agent's terminal requests start, end and read back, and what a command's events answer, when a prompt is sent, waits, is held (and why) or is refused, how a waiting prompt is sent now (into the turn, or after stopping it) and where the agent's answer about it puts it, a prompt's attachments (a link's resolved path, a kept text embedded or linked, the parts in order, the directories a start names), a cancel, a clear (when its new conversation is opened, what the cut drops, what it carries and closes, and when it restarts the agent instead), when a rename is sent and what its answer names, which user entry a session cursor points at, when a rewind, a fork, an archive or a listed conversation's rename is sent and what each answer does, which text is cleaned and bounded, when a run of bad lines becomes a notice, what an exit, a fault and lost output leave, the log's trim, what joining a greeted process starts, which routed lines a session owns, when a prompt waits for its process's room, and when to checkpoint, let its process go (and why) or tick |
| `remote-agent/src/acp/share.rs` | one agent process's connection, shared by the zones it serves (OpenSpec change `agents-shared-process`): the greeting sent once and what its answer gives every member, which request ids each member's slot draws, where each line of the process's stdout goes and which member owns it, which forks the process remembers, and how much room is left for input |
| `remote-agent/src/acp/quota.rs` | when an agent process is asked for its account's limits (OpenSpec change `agents-quota-status`): at its greeting, after a turn with no update, at a client's ask, each floored, one request out at a time, and when an unanswered one is let go |
| `remote-agent/src/acp/checkpoint/{mod,format,state,adopt,connection}.rs` | an agent session's checkpoint bytes, whether a checkpoint reads (its format, its state, the entries it names), and what an adoption leaves: the session as it was, the requests an earlier core's cut left awaited, its truncated tail's losses, a new session for one never checkpointed, or a conversation that could not be restored; and a shared agent process's connection checkpoint (`BACN`) and whether it reads |
| `remote-agent/src/fake_acp/script.rs` | the test binary `brindle-fake-acp-agent`'s script: its steps (`record`, `expect`, `expect-response`, `send`, `send-raw`, `respond`, `respond-error` with its optional `data`, `respond-to` and `respond-error-to` by request id, `stderr`, `wait-file`, `record-env`, `exit`), its `args` sections and which one the agent's arguments choose, and why a script is refused, the method and id of a line it reads, the answer lines it writes, and the environment text `record-env` writes |

### Pure items in shell modules (held by review)

These modules mix pure items with shell code, which a text search can't tell apart, so review holds the items to R2, R3 and R5.

| Pure code | What it decides |
| --- | --- |
| `src/zone_feed/pace.rs` (`step`, `draw_wait`) | when the event task waits; when an agent zone draws its growing messages |
| `src/session.rs` (`merge_windows`, `drop_lost_zones`, `record_zones`, `resolve_tab`) | which windows, tabs and zones a launch restores, and the zones a tab is saved with |
| `src/settings.rs` (`Settings::new`, `Settings::zoomed`) | the fonts and sizes a config and a preview resolve to, and the zoom a key leaves |
| `src/settings_dialog.rs` (`Model`, `focus_target`), `src/settings_dialog/profiles.rs` (`ProfilesState`, `ProfileEditor`), `src/settings_dialog/fonts.rs` (`FontsState`), `src/settings_dialog/clipboard.rs` (`ClipboardState`) | overlay state and rows, which buttons are enabled, where focus goes, and the `ConfigEdit` each operation writes |
| `ui/src/text_input.rs` (`EditState`) | editing |
| `src/desktop.rs` (`without_verbatim_prefix`) | a Windows path without its verbatim `\\?\` prefix |
| `src/notify/mod.rs` (`escape_markup`) | a notification's text as D-Bus markup |
| `src/notify/toast.rs` (`xml`, `action_key`) | a toast's XML, with its buttons and silence, and the action a toast's activation arguments stand for |
| `src/instance.rs` (`socket_path_in`, `pipe_name_for`) | where the instance listens: its socket's path and its pipe's name |

The shell is the GPUI entities (`Workspace`, `ZoneTreeView`, `TerminalView`, `Palette`, the settings dialog), `TerminalElement`'s paint, the connection's reader and writer threads, the holder's and the server core's loop handlers, and `main.rs`.

## Rules

- **R1.** A decision MUST be a pure function or a method of a GPUI-free model: what to show, send, open, keep or drop; an ordering, a grouping or a policy. The entity, thread or handler around it gathers inputs, calls it and applies the result. A decision inside the shell can only be tested with a window or a server.
- **R2.** Pure code MUST take time as an argument (`now: Instant`, seconds as `u64`) and MUST NOT call `Instant::now()` or `SystemTime::now()`. Random values (tokens, session keys) are made in the shell and passed in.
- **R3.** Pure code MUST NOT read the environment, files, `/proc`, sockets, GPUI globals or mutable statics. The caller reads them and passes values.
- **R4.** `brindle-term-core` and `brindle-transcript` MUST stay pure as crates: no filesystem, network, process, environment, thread or clock call, and no dependency beyond their closed lists (`alacritty_terminal`, `base64` and `parking_lot` for `brindle-term-core`; `serde` and `serde_json` for `brindle-transcript`). `brindle-term-core` is what makes the server core's emulator and the app's agree, and `brindle-transcript` is what makes the core's transcript and the one Brindle folds from its events agree.
- **R5.** Pure functions and models MUST take and return plain values: no `Entity`, `Window`, `App` or `Context`, no `Task`, no socket or handle, no callback that reaches the world. A view holds its model; the model never holds the view. A probe is allowed: a read-only `Fn(&Path) -> bool` (or a check of the same kind) that answers one question about a path the function itself derived, such as whether a candidate is a file. The shell passes the real check; tests pass a closure over plain values. A callback that acts, waits, or reads an entity, a window or a process is not a probe.
- **R6.** Parsing, marks, status and replay logic MUST live in `brindle-term-core` and be used by both the app and the server core. Never fork that logic into `src/` or `remote-agent/`: the two would drift, and replays would differ from what the client drew.
- **R7.** A pure helper MUST compile and be tested on every platform, whichever platform's data it handles. Don't `cfg`-gate logic; `cfg` belongs to the seam that calls it (`ports R4`). Don't use `Path` on another platform's paths.
- **R8.** Every pure function and model MUST ship with unit tests in its own file's `#[cfg(test)] mod tests` that need no display, server, clock or sleep (`testing R1`). R8 binds production code (as `ports R4` defines it: each crate's `src/` and build scripts). Test code is out of its scope: the e2e and perf harnesses' own pure helpers are held by the harness's `--self-test` (`testing R3`).
- **R9.** A function that decides *and* acts SHOULD be split: return what to do as data (rows and the index to keep, the tabs to open, the frame to send), and let the caller do it. Reach for a callback parameter only when the output must interleave with a stream in order, or for a probe (R5).
- **R10.** A new conditional in a view, a thread or a loop handler SHOULD be questioned in review. If it chooses between outcomes from state, it moves into the model or a pure function, and the shell dispatches on a richer return value.

## Anti-patterns

- **A view method that compares fields to decide what a palette lists or which tab opens.** Instead: the model returns the rows or the choice (R1).
- **`Instant::now()` inside a policy or a limiter.** Instead: `now` is a parameter (R2).
- **`std::env::var` inside a helper that picks a program or a path.** Instead: the caller passes the values (R3), as `windows_editor_command` takes `visual` and `editor`.
- **A callback that reads an entity, a window or a process inside pure code.** It is not a probe. Instead: the shell gathers the value (R5).
- **A copy of an OSC or mark rule in the app "because the server doesn't need it".** Instead: one implementation in `brindle-term-core` (R6).
- **A helper behind `#[cfg(windows)]` that only manipulates strings.** Instead: ungated and tested everywhere (R7).
- **Checking a rule through the e2e suite because the rule lives in a view.** Instead: move the rule into a model and unit-test it; keep one e2e case for the wiring.

## Enforcement

- `tests/architecture.rs` checks R4: `term_core_does_no_io_and_reads_no_clock` and `transcript_does_no_io_and_reads_no_clock` (source searches), and `crates_below_the_app_name_only_their_allowed_dependencies` (the closed dependency lists). `the_wire_modules_do_no_io` holds the same for the protocol's message modules.
- `the_pure_modules_read_nothing_ambient` checks R2 and R3 for the whole pure modules (the first table in "How it applies here"). Their production code calls no clock, names nothing of `std::{fs, net, process, env, thread}`, declares no mutable static (`OnceLock`, `LazyLock`, `Mutex`, `RwLock`, `Cell`, `Atomic…`, `static mut`, `thread_local!`) and calls no file-system method (`.is_file()`, `.exists()`, `.metadata()` and the like), so a probe is passed in. The search follows `use` items (grouped, nested, renamed, globs) and full paths, as every source search in that file does, and skips test code. `the_pure_module_list_matches_the_fcis_table` keeps its list equal to the table, `every_pure_module_exists` keeps each file real, and `a_pure_module_reading_the_world_is_found` plants each kind of read and a test-only `Instant::now()` that must not count.
- `platform_cfgs_stay_in_their_seams` (`ports R4`) holds R7's `cfg` half in production code: outside the seams and `ports R4`'s excepted files nothing is platform-gated, and `brindle-term-core` has no platform `cfg` at all.
- `the_neutral_code_is_never_gated` holds R7's `cfg` half inside the seams too, for the code every platform calls, wherever it sits:
  - **Modules:** the whole pure modules (`PURE_MODULES`, the first table) and `NEUTRAL_MODULES` (`remote-protocol/src/server_dir.rs`, which reads the working directory, so it isn't a whole pure module). A lint-only `cfg_attr` aside, their production code and their own `mod` declaration have no platform `cfg`, and each ancestor's declaration has none or exactly `cfg(any(target_os = "linux", windows))`, Brindle's two platforms.
  - **Items:** `NEUTRAL_ITEMS`, the second table's items in files that have platform `cfg`s, a seam or a file on `ports R4`'s exception (`desktop::without_verbatim_prefix`, `notify::escape_markup`, `notify::toast::{xml, action_key}`, `instance::{socket_path_in, pipe_name_for}`). Each `fn` is at column 0, so not inside an inline module, with no platform `cfg` among its attributes.
  - `every_neutral_module_and_item_exists` keeps both lists real, and `a_gated_neutral_module_is_found`, `a_gated_neutral_item_is_found` and `a_lint_only_cfg_attr_and_test_code_do_not_count` plant each case.
- Testing on every platform, keeping `Path` off another platform's paths, and keeping the other pure items in shell modules ungated are review matters.
- R1 and R5–R10 otherwise rely on review, as do R2 and R3 for the pure items in shell modules (the second table). Only the reviewer stops an item row, such as `pace::step` or `session::resolve_tab`, from calling `Instant::now()`; the check stops a whole module.

## PR checklist

- [ ] New decisions are pure functions or model methods; shell changes only gather, call, apply and dispatch.
- [ ] Pure code takes time and environment values as arguments and reads nothing ambient.
- [ ] No GPUI handle, socket or world-reaching callback crosses into pure code.
- [ ] Nothing was added to `brindle-term-core` or `brindle-transcript` that does IO, reads a clock or starts a thread.
- [ ] Parsing, marks, status and replay changes are in `brindle-term-core`, used by both sides.
- [ ] Pure helpers are ungated and have unit tests that run on every platform.

## References

- The architecture plugin's `functional-core-imperative-shell` skill.
- `docs/code-map.md`: `terminal/`, `brindle-term-core`, `picker.rs`, `settings.rs`.
- `openspec/changes/archive/` for `add-brindle-ui` and `terminal-server`, which set the crate split.
