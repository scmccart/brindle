# Design

## Context

See proposal.md for why. Today:

- `brindle-ui`'s `CodeBlock` (`ui/src/components/code_block.rs`) draws either the owner's text (`CodeBlock::new`, one text child in the code family, in `foreground`) or the owner's `CodeLine`s (`CodeBlock::lines`: variant, number, text, hunk start), each a whole number of device pixels tall. `Diff` (`diff.rs`) builds `CodeLine`s from a file change's rows. `Response` (`response.rs`) draws a message's `RichBlock`s. Its module doc says there is no highlighting (G12 of `agents-ui-ai-elements`; the line is in `ui/README.md`'s approved gaps).
- Since `agents-chat-selection` (2026-12-15), a response draws each code block's code as the block's `code_text`, a `SelectableText` (`ui/src/primitives/selectable.rs`) numbered in the text walk (`text_leaves`) beside every paragraph, heading and table cell: `("response-code", n)` is that number, not the code block's place among code blocks. A `SelectableText` already takes the runs a response sets (`.runs`), and paints a selection under the glyphs, so highlighting needs no new text element. A block of `CodeLine`s (`Diff`, `CodeBlock::lines`) draws its text as plain divs: it is not selectable text, and keeps its sign and number columns outside any selection. `Response`'s own `Draw::codes` resets for each top-level block (it numbers the copy buttons' hit names), so it is no index for highlights either.
- The Table Copy change (G38, `agents-table-copy`, 2026-12-22) added a header to a response's tables and nothing to its code blocks. The gallery is one page per component behind a sidebar (`ui-gallery-navigation`, 2026-12-22): the Code Block page is `ui/examples/gallery/pages/code_block.rs`, and a `Diff` shares it.
- The app parses Markdown in `src/agent/markdown.rs` (the one door to `pulldown_cmark`). A fenced block's label is the first word of its info string; `kind_word` gives the dump `code:LANG`. `ChatModel` (`src/agent/model/blocks.rs`) renders each agent message or thought into `Part`s again as its text streams and splices only the blocks that differ. A part's `range.start` in the source stays put while the message grows after it.
- Tool content is drawn from `tool::detail` (`src/agent/tool.rs`): `Text` items are Markdown, `Diff` items carry the path and hunks, `Output` items are command output. A tool call's detail shows in the call's sheet, and, cut to its first or last lines with `Show all`, in a permission request (`detail_element` in `src/agent/view.rs`); a long diff is drawn as several `Diff` blocks, one per run of lines, so a block's highlights are those of its run's rows. An opened text attachment shows in the zone's sheet as a `CodeBlock` titled with its name (`attached_sheet_content`).
- `Theme::tokens_over` (`src/theme.rs`) derives the window's and a zone's `brindle_ui::Tokens` from a terminal theme, pushing colours to a contrast with `Color::legible_on`. `ui_tokens_are_legible_for_every_builtin` checks the pairs for the five built-in themes.
- Nothing in `Cargo.lock` tokenizes code. `regex-syntax` 0.8, `regex-automata` 0.4, `flate2`, `serde`, `fnv`, `once_cell`, `thiserror` 2 and `walkdir` are already there.

The pinned reference (shadcn-ui/ui `c1ead5c92572ce6e95dc7bb3221feaf2b3aa59a7`, `apps/v4/registry/bases/radix/lib/highlighter.tsx` and `hooks/use-highlighted-code.ts`, Code Block docs "Syntax Highlighting"):

- Highlighting is optional and lives beside the component, not in it: a hook returns one node of coloured spans per line, which the owner puts in `CodeBlockLine`s.
- Shiki with its JavaScript regex engine and TextMate grammars, 13 languages loaded on first use (bash, css, diff, html, javascript, json, jsx, markdown, python, sql, tsx, typescript, yaml) with aliases (js, md, py, sh, shell, shellscript, ts, yml, zsh), and `ansi` for terminal output. A language not listed is plain text.
- Two themes, `github-light` and `github-dark`, switched with the page's colour scheme.
- Streaming: the complete lines are tokenized once, carrying the grammar state to the next; the last, incomplete line is tokenized from that state on every render. A trailing line break isn't an extra line.

## Goals / Non-Goals

**Goals:**
- Highlight code where its language is known, as the reference does, from colours a theme scope controls.
- Keep the UI thread free: no tokenizing in `render`, `prepaint` or an event handler.
- Keep `brindle-ui` free of new dependencies, and the grammars behind one door in the app.
- Bound the work for any input an agent can send.

**Non-Goals:**
- Math and diagrams (decision 11, `agents-markdown-math-diagrams`).
- Command output's ANSI colours (gap H2, approved 2026-12-18: the proposal-only change `agents-tool-output-ansi`).
- Highlighting in terminal zones, inline code, tool titles, raw values and reviews.
- A config key for token colours, a theme file's own code colours, or a choice of highlighting theme.
- Any wire message, transcript event, checkpoint or terminal server change: highlighting is a drawing of what Brindle already holds, so a core restart, a Brindle crash and an upgrade do to it only what they do to the blocks (`process R1`–`R3`, `R12`). After any of them a block draws plain until its highlight is computed again.

## Decisions

### 1. The dependency: `two-face` on `syntect`, Oniguruma, no themes

`two-face` 0.5.3 (bat's syntax set for `syntect` 5.3.0), with `default-features = false` and `syntect-onig`, and `syntect` with `default-features = false` and `parsing` and `regex-onig`. Brindle uses only parsing (`SyntaxSet`, `ParseState`, `ScopeStack`); it maps scopes to its own token roles (decision 6), so no theme data is built in.

The engine is Oniguruma, not fancy-regex (the user's decision, 2026-12-18). Its reasons:

- It enables PowerShell and the JavaScript (Babel) grammar, which give JSX its proper grammar; two-face's fancy build excludes both (decision 9). One engine and one token model cover them, rather than a second engine beside syntect for two languages.
- Oniguruma is bundled C, built through `cc` by `onig_sys`. The build already compiles C on both platforms (`freetype-sys` and `wayland-backend` on Linux, `embed-resource` on Windows), so it adds a C source, not a new kind of step. bat ships its Windows builds on onig.
- It is faster than fancy-regex on these grammars, and its licence is BSD-2-Clause.

Why TextMate grammars and not tree-sitter (asked and accepted, 2026-12-18): they are what the reference's Shiki uses, so the same grammars colour the same code; one crate carries every language, against ~35 grammar crates; about 1.5 MiB against 8–15 MiB; and no grammar ABI to keep in step across crates. Tree-sitter would be the base if Brindle ever needs structure (an editor, an outline), not colour alone.

| Candidate | Licence | Size added | Build | Languages | Fit |
| --- | --- | --- | --- | --- | --- |
| **`two-face` + `syntect` (onig)** (chosen) | two-face MIT OR Apache-2.0; syntect MIT; `onig`, `onig_sys` MIT; Oniguruma BSD-2-Clause; bincode MIT; grammars: Sublime's Packages licence, MIT, Apache-2.0, ISC, Unlicense, WTFPL (two-face's `acknowledgements_full.md`, no copyleft among those listed; some grammars ship no licence file, see decision 14) | grammar dump about 1 MiB (the fancy build's 937 KiB, two-face's README, plus the grammars it drops); code est. 0.4–0.6 MiB with Oniguruma; about +1.5 MiB on a 31.8 MiB release binary, ~5% (measured in task 1.1) | Rust plus Oniguruma's bundled C, built by `onig_sys` through `cc`; new lock entries est. `syntect`, `two-face`, `onig`, `onig_sys`, `bincode` 1.3.3, the rest already locked (the exact set is confirmed when added with `cargo update -p two-face`, task 1.1) | ~150, all the reference's, PowerShell, and JSX on the Babel grammar | TextMate grammars like the reference's Shiki, and the same line-by-line state model |
| `two-face` + `syntect` (fancy) | as chosen, with fancy-regex MIT and bit-set, bit-vec MIT OR Apache-2.0 in place of onig and Oniguruma | grammar dump 937 KiB | pure Rust; `fancy-regex` 0.16 brings `bit-set` 0.8 and `bit-vec` 0.8 beside the 0.11 and 0.10 already locked | ~150, without PowerShell and Babel JSX (jsx would use the TSX grammar) | the same model, but slower, and two languages the user needs are missing |
| `syntect` alone, its default syntaxes | MIT; Sublime's Packages licence | dump 360 KiB | as chosen, minus two-face | ~75, no TypeScript, TSX, TOML, Dockerfile, Kotlin, Swift | misses the reference's `typescript` and `tsx`, which agents write most |
| `tree-sitter` 0.27 + a grammar crate per language | MIT (runtime); grammars mostly MIT, each to check | est. 8–15 MiB for ~35 grammars (their parse tables) | a C build per grammar; each grammar crate pins a runtime ABI, so ~35 crates move together | what the crates exist for | precise and incremental, but highlight queries are per grammar, and the build, size and version churn are the largest; the base for structure, not for colour |
| A second engine for PowerShell and JSX beside fancy | — | — | two engines | — | two token models and two state models for two languages: rejected for Oniguruma's one |
| A hand-written lexer set | Brindle's | small | none | what is written | est. 3–5k lines for the reference's list, weak on heredocs, template literals and nested comments; every language a maintenance item |
| `giallo` 0.6 | EUPL-1.2 | — | — | — | copyleft: rejected on licence |

The lock rule (`AGENTS.md`): the dependency is added to the root `Cargo.toml` and resolved with `cargo update -p two-face` alone; no existing entry moves. The new entries are confirmed then (task 1.1); a duplicate of an already locked crate at another version is accepted if small, and named in this decision.

**Measured (task 1.1, 2026-12-23, Linux, Rust 1.100.0).** The lock adds exactly five entries and moves none: `bincode` 1.3.3 (MIT), `onig` 6.5.3 (MIT), `onig_sys` 69.9.3 (MIT; the bundled Oniguruma is BSD-2-Clause, "Copyright (c) 2002-2021 K.Kosako"), `syntect` 5.3.0 (MIT) and `two-face` 0.5.3+bat-0.27.0 (MIT OR Apache-2.0); no duplicate of a locked crate. `cargo update -p two-face` could not be used (it refuses before the entry exists, and `cargo fetch` re-resolved ten unrelated edges), so the five blocks were written into `Cargo.lock` by hand and `cargo metadata --locked` and every `--locked` build accept it. Brindle also names `onig_sys` directly (already locked; `default-features = false`), only to set Oniguruma's retry limits (decision 5), which adds one edge and no entry. A release build from nothing: 2 min 21 s against 2 min 23 s for the base (noise; `onig_sys` is one C library of about 60 files); `brindle` 53,024,712 bytes against 51,328,424 (+1.70 MB, +3.3%: the grammar dump is about 1 MB uncompressed plus the parser and Oniguruma), `brindle-remote` unchanged at 10,835,800. The first `tokenize` of a one-line Rust text, grammar set decode included, takes 2.8 ms in the release binary (the set loads each syntax's contexts when first used), the second 40 microseconds. The Windows MSVC build of Oniguruma's C is checked by CI's Windows job, not here: a `cargo clippy --target x86_64-pc-windows-msvc` from Linux type-checks all the Rust (with stand-in `llvm-rc`, `cc` and `ar`, since there is no MSVC here) but compiles no C.

`bincode` 1.3.3 is RUSTSEC-2025-0141 ("unmaintained", informational: its team ended development and calls 1.3.3 complete). Brindle has no advisory job in CI. It decodes only the dump compiled into the binary, never bytes from outside the process, so the advisory's risk doesn't reach a decoder of untrusted input (`railway R5`). A later `two-face`/`syntect` release that drops it is taken by a change of its own.

### 2. Where it lives

| Part | Kind | Crate and module |
| --- | --- | --- |
| `CodeToken` (closed enum of the seven roles), `CodeHighlight` (spans over a text, checked by its constructor), `CodeHighlight::slice`, the run builder (spans and tokens to text runs) | pure data and helpers | `brindle-ui`, `ui/src/components/code_block.rs` |
| The seven code colours in `Tokens`, and the neutral sets' values | tokens | `brindle-ui`, `ui/src/theme.rs` |
| `Language` (closed enum of the first list), `language_for_fence`, `language_for_path` | pure, unit-tested (`fcis R1`) | `brindle`, `src/agent/highlight/language.rs` |
| The scope-to-role table, `role_for(scopes)` | pure, unit-tested | `src/agent/highlight/scopes.rs` |
| `HighlightCache` and `CodeKey`: what to compute, results, bounds, eviction | GPUI-free model (`fcis R2`) | `src/agent/highlight/cache.rs` |
| `tokenize(grammars, job) -> Done`: one job's lines from a resume point | pure given the grammars (`fcis R1`); the only file naming `syntect` and `two_face` | `src/agent/highlight/engine.rs` |
| `Turns` (whose job runs next) and `Drawn` (what one redraw is handed) | pure, unit-tested | `src/agent/highlight/turns.rs`, `src/agent/highlight/drawn.rs` |
| `ThreadClock`: the time that passed and the thread's processor time | a platform seam (`ports R4`) | `src/agent/highlight/clock.rs` |
| `Grammars`, the GPUI global holding the lazily decoded syntax set | shell, created in `main.rs` (`ports R11`) | the type in `src/agent/highlight/engine.rs` (it holds the syntax set), set in `src/main.rs` |
| Asking for jobs after a splice, running them on the background executor, applying results, notifying | shell (`AgentView`'s entity) | `src/agent/mod.rs` / `src/agent/view.rs` |
| Code colours derived from a terminal theme | pure | `src/theme.rs`, `Theme::tokens_over` |

`brindle-ui` keeps `gpui` and `log` (`ports R2`, `R3`): it never sees a grammar, only spans the owner hands it. No new crate: the app may add dependencies, and a crate would only add a closed list to keep. `agent` is band 4 (`ports R15`); `highlight` is a module inside it and names nothing above it. An architecture test, `only_the_highlight_engine_names_syntect`, holds the door as `only_the_markdown_module_names_the_parser` holds pulldown-cmark's.

### 3. Off the UI thread, always

`process R13` and `R14`: the tokenizer never runs on the UI thread, and nothing in `render` or `prepaint` asks for work.

- When `ChatModel` splices blocks, opens a sheet or redraws a tool's detail, the entity collects the code those blocks show (each with its `CodeKey` and `Language`) and gives it to `HighlightCache::want`, which returns the jobs to start. It is the same place the entity already applies splices; `render` only reads `HighlightCache::get`.
- One job in flight in the whole app, whatever the zones. A job takes what the zone's cache wants at its start, the code in view first and then the key waiting longest, up to a per-job budget (64 KiB of source); what is left, or what arrived meanwhile, is a later job's. So a fast stream coalesces into a few jobs.
- **Zones take turns** (`highlight/turns.rs`, final review and the user's decision of 2026-12-23). There is no limit on how much a zone highlights in all, so the line for the one job is what keeps a zone of slow code from holding up another. A job ends after 250 ms (`SLICE`), between two lines, and a zone with more to do asks again at the back. A zone whose code is in view goes before one whose code is not, but no zone goes ahead of a waiting one twice, so a zone waits for the job that is out and for one turn of each other zone at most. Before, two zones in view with always more to do held the turn between them for ever. Tested by counting turns: beside a zone of 2,500 blocks whose every line takes a whole slice, another zone's block waits for one job. A zone that closes stops its job at the end of the line it is on and leaves the line.
- **What is shown** is worked out by the entity from the items in view of the conversation that shows (the main one's, whose items go on into the subagents' requests, or a subagent's) and from the sheet, after a scroll, after a splice and when another conversation shows (review S1). So code that appears in a block already in view is shown without a scroll.
- `cx.background_spawn` runs the job by a clock started on its thread; the entity applies the result with `HighlightCache::settle`, which drops a stale one (its key's generation moved on, or its key is gone) and names the keys drawn otherwise now, and notifies only when there are some.
- The entity keeps the file changes the sheet and the pending requests show, each whole with the highlight of its rows. One goes when nothing shows it any more, and a job builds again only the rows of a change it coloured (review S3: six closed sheets of 200 rows were kept, and ten chunks of an unrelated fence built 12,000 rows; now nothing is kept and none is built).
- A block draws plain until its highlight is applied. For a short block that is a frame or two; the first block after launch also waits for the grammars to decode (next point).
- The grammar set (`two_face::syntax::extra_newlines()`) is decoded by the first job that needs it, on the background thread, into a `OnceLock` held by the `Grammars` global `main.rs` creates before the window opens (`ports R11`). Its decode time is measured in task 1.1 and logged once at debug level.

### 4. Streaming

As the reference: `CodeKey` names a block across redraws; the cache keeps, per key, the text up to its last complete line that is done, the spans for it and the `Resume` after it (`syntect`'s `ParseState` and its `ScopeStack`; `Clone`, but with Oniguruma `ParseState` is not `Send`, because its match regions are raw pointers to arrays the library allocated for that one region, so `Resume` carries a documented `unsafe impl Send`: moving it to the background thread and back is as sound as moving a `Vec`, and nothing shares it).

- A later text that starts with the done prefix resumes there: only the new complete lines are tokenized, then the tail (the incomplete last line) from the saved state, whose state is never saved. The tail is coloured at most one job behind the text.
- A text that doesn't start with the done prefix (an edit, Markdown re-reading the block as something else), or a changed language, starts the key again, under a new generation.
- `CodeKey` is a closed enum: `Message { entry, start }` (the part's start in the message's source, stable while the message grows after it), `Nested { entry, start, index }` (the `index`th code block, in `Response`'s document order, inside a list or quote part), `ToolText { entry, item, start, index }`, `Diff { entry, item, hunk, side }` (one key for each side of each hunk, decision 10, so each is tokenized from a fresh state; the sheet's and a permission request's copy of the item share them, as they share its text, and a cut copy takes the rows it shows of the same spans), `Attachment { id }`. No key is an index into the drawn list, so a splice above a block doesn't re-highlight it (`types R5`). `entry` is a number in a log, so each of the first four also names the log and where it is drawn (`List`): `Main`, `Subagent(thread)`, or `Ask(thread)` for a subagent's request in the main conversation, whose parts are numbered by the request where the subagent's own conversation numbers them by the call. So two subagents' code with one entry number, or a request's and main's, never share a key (review S4).

### 5. Bounds

Agents send what they like, so every cost has a ceiling (`railway R5`; the zone's other bounds are `agents-event-bounds`'s):

- A block is highlighted up to its 2,000th line and its 256 KiB; past either, the rest is plain. The cut is reported (`state=cut` in the dump).
- A line over 4,096 bytes of content (a carriage return and the newline are not counted) ends highlighting at that line: a regex engine's cost grows with the line, and skipping one line would leave the state wrong for the rest.
- The parser's saved state ends highlighting when its debug text is over 128 KiB (about 64 KiB of memory; real code's is a few KiB, a hundred nested scopes 14 KB). The grammars stop their scope stack at about a hundred scopes on their own, so scope depth is no bound, but a line of `<div>` in the JavaScript grammars piles up contexts that have no scope (219 KB for one 4,096-byte line), and the cache's 8 MiB could not hold that; the state is measured once when a job ends.
- `engine::tokenize` returns an `Output` that is always within those bounds, with the `Cut` that stopped it; a `syntect` parse error on a line (`ParsingError`) ends highlighting there, as a cut, and is logged at debug level: a value, not a panic (`railway R1`). A panic inside the engine (a pattern Oniguruma refuses to compile, which syntect's `regex()` turns into one) is caught at the door and is the same cut.
- **What limits one line's time.** Oniguruma runs C code that nothing can interrupt from outside, and its defaults let a single search run for 10 million backtracking steps a start position with no limit on the whole search: with them one line of 4,096 spaces in the INI grammar took 18 seconds (143 s for 8 lines), Markdown's backticks 1.4 s, and an ordinary prose Markdown file 1.2 s. Three things now bound it (review of groups 1 to 3, B1). `onig_sys`'s `onig_set_retry_limit_in_match` and `_in_search`, set once before the first match (both 20,000 retries), make a runaway search end as no match, as syntect already reads an Oniguruma error; the 4,096-byte line bound keeps the number of start positions down; and a job asks between lines whether to go on (`engine::tokenize_while`, the question a closure over the clock it is given and a stop flag, so tests count lines and never time). A job ends after 250 ms (`SLICE`) with the lines it has and the state after them, and its key goes to the back of the line; and the cache tells it to stop at once when its zone closes, its key is forgotten or its text moved on. The first measurements (the retry limits were 20,000 and 200,000, and the worst line 0.16 s) missed Python: a quote that opens a string and then a repeated unit (`x = "${${${...`, a line of 4,096 bytes) took 1.7 to 3.2 s a line, `$x = ".{>.{>...` up to 5.7 s, one 64 KiB job of such lines 28 to 48 s and a whole 256 KiB fence 137 s, with nothing able to stop it. Now (Debug test build, dependencies at opt-level 2, a machine under other load): the same lines cost 0.14 to 0.19 s each (4 lines in 0.55 to 0.75 s; 1.5 s a line under the old 200,000), a job of them ends in 0.29 to 0.38 s (the slice plus the line it was in). The 20,000 limit changed no span on 5,007 real files (this repository, `/usr/share` and crate sources) against no limit at all (the review's measurement).
- **A block that costs too much is cut** (final review B1). A block that costs two seconds more of a processor's time than ordinary code of its size (`TOTAL_TIME`) is drawn plain from there, `state=cut cut=time` (`Cut::Time`), and keeps the colours it has. How busy the machine is does not count: ordinary code is highlighted to its end, later on a slower or busier machine. The cost is the job's thread's own processor time (`highlight/clock.rs`: `CLOCK_THREAD_CPUTIME_ID`, `GetThreadTimes`), which doesn't grow while other programs have the processor, less 8 microseconds for each byte read and half a millisecond a piece (`cache::over`), so what is judged is time together with bytes read. The clock is a value (`cache::Clock`), and the tests give a slow one.
  - Why both: by the time that passed, an ordinary file cost up to 33 microseconds a byte with 48 busy threads on 16 processors, near a hostile line's 45 to 75; by processor time, 0.2 to 1.5 alone and 2.7 at worst with that load (3,600 files in 16 languages). Processor time alone would still cut a large block on a slow machine. The review's suggestion (a job is slow only if it read under 16 KiB in its 250 ms) is the same 16 microseconds a byte by the wall clock, which that load passes.
  - Measured (release, 16 processors, 119 real Rust files over 40 KB, 11 MB, one zone): with 0, 16 and 48 busy threads added, none is left plain. Before, a zone gave up for good after 24 files with 16 threads and after 5 with 48. Hostile Python, whole, streamed, or rewritten and forgotten and wanted again: cut after 2.4 to 2.5 s of a processor at each load, in 6 to 13 jobs.
  - What it leaves: a text just under the allowance costs 8 microseconds a byte, 2.1 s for the largest block, and has its two seconds besides, so the most one text costs is about 4 s, and more only as the agent sends it again rewritten. Ten times what ordinary code takes, on one background thread, and never the others' turns.
- **A cut block stays cut.** What a block cost is kept when its text is rewritten, also in mid-job, and when it is put out of the cache or paged out and wanted again, so evicting it, adding it again, scrolling, or sending a prompt gives it no new two seconds. The ledger that remembers forgotten blocks holds 4,096. A full one forgets the blocks that cost least, so a cut block gets a new two seconds only after 4,096 other blocks have been cut and forgotten, more than two hours of a processor. Another session in the zone begins anew (`ChatModel::log`), since its entries take the old ones' numbers; only the person starts one (New conversation, or continuing one in a new session), and a replay after a reconnect, a clear, whose numbers go on, or an agent's own turn is none.
- **No limit on a zone** (the user's decision, 2026-12-23: with a limit for each block none is needed for the zone). 16 slow jobs or 60 s in all switched a zone off for good, which a busy machine or a long conversation of ordinary code reached. What a hostile zone can do instead is keep one background thread busy with block after block; decision 3's turns keep that from the other zones.
- **A redraw is handed at most 40,000 spans** (`highlight/drawn.rs`, `DRAWN_SPANS`; review S2), in the order the zone draws its code, and the rest is plain in that redraw. One text ends at 20,000 (`Cut::Spans`; `<a<a<a` makes a span a byte), and so do one file change's rows, but a list, a quote or a thought is one block drawn whole and may hold any number of fences: a list of twelve handed a redraw 120,000 spans, 240,000 text runs, and hands it 40,000, 80,000 runs, now. Two texts' worth, so two long blocks that meet in the view are both coloured.
- Each zone's cache holds at most 2,000 keys and 16 MiB of text, spans and resume states, a draw's copy counted from the start (it was 8 MiB and the copies). It forgets a key whose entry leaves the zone (`ChatModel`'s paging and bounds) or whose sheet closes. What is not shown goes first, least recently drawn before the rest; a shown key takes room only from keys that aren't. Of shown code that doesn't fit, what came first stays coloured and the rest is read once at most and left plain: its size is remembered with its cost, and it is taken in again when there is room for that (review S2: 40 dense fences ran 34 more jobs each time they were noted).
- `CodeHighlight::new` checks its spans (inside the text, sorted, apart, on char boundaries); spans that fail draw plain (`types R4`), as an `Inline` that fails does.

### 6. Colours: seven roles

The reference colours tokens with the `github-light` and `github-dark` themes. Their token rules fall into seven colour groups, which become `CodeToken`'s variants and seven `Tokens` fields (`code_comment`, `code_keyword`, `code_string`, `code_constant`, `code_entity`, `code_variable`, `code_tag`). Anything else is the code's foreground.

| Role | TextMate scopes (the innermost scope some rule matches decides, then the rule with the most segments, then the most parent scopes) | github-light | github-dark | From a terminal theme (gap H1, approved 2026-12-18) |
| --- | --- | --- | --- | --- |
| comment | `comment`, `punctuation.definition.comment`, `string.comment` | `#6a737d` | `#6a737d` | the muted foreground |
| keyword | `keyword`, `storage`, `storage.type`, `markup.deleted`, `meta.diff.header.from-file`, `punctuation.definition.deleted` | `#d73a49` | `#f97583` | red (`ansi[1]`) |
| string | `string`, `punctuation.definition.string`, `string punctuation.section.embedded source`, `source.regexp`, `string.regexp`, `string.other.link`, `constant.other.reference.link` | `#032f62` | `#9ecbff` | cyan (`ansi[6]`) |
| constant | `constant`, `entity.name.constant`, `variable.other.constant`, `variable.other.enummember`, `variable.language`, `support`, `support.constant`, `support.variable`, `meta.property-name`, `meta.module-reference`, `string variable`, `markup.heading`, `markup.inline.raw`, `meta.diff.header`, `meta.separator`, `meta.output` | `#005cc5` | `#79b8ff` | blue (`ansi[4]`) |
| entity | `entity`, `entity.name`, `meta.diff.range` | `#6f42c1` | `#b392f0` | magenta (`ansi[5]`) |
| variable | `variable`, `punctuation.definition.list.begin.markdown`, `markup.changed`, `punctuation.definition.changed` | `#e36209` | `#ffab70` | yellow (`ansi[3]`) |
| tag | `entity.name.tag`, `markup.quote`, `markup.inserted`, `meta.diff.header.to-file`, `punctuation.definition.inserted`, `string.regexp constant.character.escape` | `#22863a` | `#85e89d` | green (`ansi[2]`) |
| plain (the foreground) | `variable.parameter.function`, `variable.other`, `storage.modifier.package`, `storage.modifier.import`, `storage.type.java`, `markup.bold`, `markup.italic`, `invalid`, `message.error` | the foreground | the foreground | the foreground |

The table is `github-light.json`'s and `github-dark.json`'s `tokenColors` (Shiki `@shikijs/themes`, MIT, read only for the mapping, nothing copied into the binary), grouped by the colour each rule gives, checked in task 1.2. It corrects the plan's first table, which was a guess: the themes colour all of `support` blue (a `constant`, not an entity), `entity.other.attribute-name` purple (an entity, not a variable), and `variable.other.*` the foreground (so a property is plain). Four things the themes do that a role can't: the dark theme's regular expressions are `#dbedff`, not the string's colour (drawn as `string`); a regular expression's escape is bold green (drawn as `tag`, not bold); `invalid.*` is a red of its own, italic (drawn plain: no role, and an error colour on code the grammar half-understood misleads); a heading is bold blue and bold and italic text keep the foreground but their weight or slope (drawn in the heading's colour or plain: tokens are colours only). `scopes.rs` is this table as data, with VS Code's and Shiki's rule: the innermost scope of the stack that some rule matches decides (so a `comment` inside a `string` is a comment, and `punctuation.definition.string` is a string), then the rule with the most dotted segments, then the one with the most parent scopes (`string variable`). Only the innermost 32 scopes are read, so a deep stack costs a token no more than a shallow one.

- **Neutral sets** (`Tokens::neutral_light`, `neutral_dark`): the github colours, so the gallery and any un-themed window match the reference exactly.
- **Derived sets** (`Theme::tokens_over`, both the window's and a zone's; gap H1, approved 2026-12-18): the ANSI colours in the last column, each pushed to 4.5:1 against every background a code line can have in that set (`Tokens::code_backgrounds`, five): the block's own over each surface it sits on (no fill in a light set, `input` at 30% in a dark one, over the card, the window's background and a pending permission's destructive tint: a diff in a permission request sits on it), an added line's `muted` and a removed line's `destructive_tint`. The ui crate keeps the one list, so the neutral sets (pushed in `brindle-ui` by `push_legible`, the same 5% steps) and the derived ones (pushed in `src/theme.rs` over the same list) can't disagree. So a profile's theme scope recolours its code, `Theme` changes and previews follow (`ui-theme-tokens`'s existing requirements), and every built-in stays legible (`ui_tokens_are_legible_for_every_builtin` gains the seven pairs per background).
- Colour is never the only cue: the text reads the same plain, and the copy text is unchanged.
- **Selected code keeps its colours (review S5, decided by the user on 2026-12-23).** The selection's fill is drawn behind the text and the code colours stay on it, so the worst code colour on the selection reads at 2.25 to 2.90 to 1 (the review's measure), below the 4.5:1 kept on the block's own backgrounds. This is accepted: the selection is short-lived and the text is the same plain. The manual check asks to note any theme where it is too faint to read.

### 7. What is highlighted

| Where | Language from | Highlighted |
| --- | --- | --- |
| Fenced code in agent messages and thoughts | the fence's first word | yes |
| Fenced code in a tool's text item (it is Markdown) | the fence's first word | yes |
| A file change's lines, in a tool call's sheet and in a permission request | the change's path (decision 10) | yes |
| An opened text attachment in the sheet | the attachment's name | yes |
| Indented code, a fence with no word, an unknown word | — | plain (the reference's `text`) |
| Command output | — | plain (gap H2, approved 2026-12-18: the reference renders ANSI colours there; `agents-tool-output-ansi` holds that) |
| A subagent's request in the main conversation: its file change and its text | as above | yes |
| Fenced code in the agent's plan | — | plain (confirmed by the user on 2026-12-23; a plan is rendered and drawn by the same `markdown::render_whole` and `response()` as every other text, and asks for no highlight) |
| Tool titles, raw input and result, reviews, locations | — | plain |
| Inline code | — | plain (Streamdown doesn't highlight it either) |
| A table too wide to draw (shown as its source) | — | plain |

The proposal's "a `cat` of a path" is dropped: a command's output isn't reliably one file (`cat a b`, `cat x | head`, a pager's prompt), and wrong colours mislead more than none.

### 8. Language detection

- **Fence:** the label `markdown.rs` already takes (the info string's first word), lowercased, matched against each `Language`'s names and aliases. Aliases are the reference's (js, md, py, sh, shell, shellscript, ts, yml, zsh) plus common ones (`rs`, `golang`, `c++`, `cs`, `kt`, `rb`, `jsonc`, `htm`, `patch`, `terraform`, `tf`, `gql`, `ps1`, `pwsh`, `ps`). `console` and `terminal` (a session transcript of prompts and output) are not aliases of bash: they stay plain.
- **Path:** the extension, lowercased (`.rs`, `.tsx`, `.yml`, `.jsx`, `.tf`, `.tfvars`, `.hcl`, `.dart`, `.graphql`, `.gql`, `.ps1`, `.psm1`, `.psd1`), then the whole file name (`Dockerfile`, `Makefile`, `GNUmakefile`, `.bashrc`, `Cargo.lock` as TOML), on the last component of a Unix or Windows path.
- **No guessing from content.** `syntect` can sniff a first line (`#!/bin/sh`), but a wrong guess colours prose as code; a fence with no language stays plain, as in the reference.

### 9. The first language list

The reference's 13 (bash, css, diff, html, javascript, json, jsx, markdown, python, sql, tsx, typescript, yaml) plus the languages agents most often write in a coding conversation: c, cpp, csharp, go, java, kotlin, lua, php, ruby, rust, swift, toml, xml, ini, dockerfile, makefile, latex (`latex` also takes `tex` and `math`, so a math fence reads as source in colour until `agents-markdown-math-diagrams`), and the user's four (2026-12-18): hcl, dart, graphql and powershell. 34 in all. `Language` is a closed enum, each variant naming its `two-face` syntax; a unit test finds every variant's syntax in the set, so a `two-face` update that renames one fails at `cargo test`, not at run time.

- `jsx` uses the JavaScript (Babel) grammar, which Oniguruma enables (decision 1); it also takes `.jsx`.
- `javascript` and `js` (and `.js`, `.mjs`, `.cjs`) use the JavaScript (Babel) grammar too: it is the better JavaScript grammar (modern syntax, JSX inside `.js` files, which React code often has), and one grammar for both keeps them alike. Recommended, and taken; if task 1.4's snippets show a regression, `javascript` goes back to bat's plain JavaScript syntax with no other change.
- `hcl` uses bat's **Terraform** syntax: bat has no HCL grammar, and Terraform's is HCL with Terraform's blocks. Names and aliases `hcl`, `terraform`, `tf`; paths `.tf`, `.tfvars`, `.hcl`. Task 1.4 checks that a plain HCL snippet (no Terraform block, such as a Nomad job or a Packer file) reads well.
- `dart` (`.dart`), `graphql` (alias `gql`; `.graphql`, `.gql`) and `powershell` (aliases `ps1`, `pwsh`, `ps`; `.ps1`, `.psm1`, `.psd1`) use bat's syntaxes of those names; PowerShell's needs Oniguruma (decision 1).
- Adding a language later is a variant and its names, with no other change.

### 10. Diffs

A file change's hunks are partial files, and a removed line and an added one are different versions. Each hunk is tokenized twice, from a fresh state: its old side (context and removed lines, in order) and its new side (context and added lines). Each drawn line takes its side's spans (a context line the new side's). This is the reference's own approach for a diff block (its streaming example tokenizes the diff's lines without their markers), done per side so a removed line doesn't break the state of the added ones. The sign column, numbers and tints are unchanged and drawn as today; only the text's colours change.

### 11. Math and diagrams split out

AI Elements' Message renders `$…$` and `math` fences with KaTeX and `mermaid` fences with Mermaid (Streamdown). In gpui:

- Math needs a TeX layout engine (boxes, glue, stretchy delimiters, a math font with an OpenType MATH table) drawn with gpui text and quads, or rendered to an image. The Rust options are a full typesetter (Typst's crates: large, many dependencies) or small, unmaintained or MathML-only crates; none fits gpui's text system as it is.
- Diagrams need a graph layout engine (Mermaid's flowchart, sequence and class layouts) and a renderer; gpui can draw an SVG as an image through `resvg`, already locked, but no Rust crate we have verified lays out Mermaid's language.
- Each is a dependency question at least as large as this change, with its own design-system gaps (how an unrenderable formula shows, how a diagram is copied or zoomed).

So this change keeps both as source code blocks (G12's approved plain code, carried) and the proposal-only change `agents-markdown-math-diagrams` holds the questions. `math`, `latex` and `tex` fences are highlighted as LaTeX source meanwhile; `mermaid` fences stay plain source, labelled.

### 12. Brindle-ui: spans as plain data

- `CodeHighlight::new(text, spans) -> Option<CodeHighlight>`: spans of `(Range<usize>, CodeToken)` over the text, checked; it may cover only a prefix of a longer text (a cut, a streaming block), the rest drawn plain.
- `CodeBlock::highlight(CodeHighlight)` colours `CodeBlock::new`'s text: the one text child is drawn with runs (`foreground` between spans), still one element, so the cheap streaming draw stays. Which element is the block's choice and no owner's: a `StyledText` of the runs, or, when the owner gave a `code_text` (a response does), that `SelectableText` with its `.runs`. Selecting, the selection's ranges and quads, a press's offsets and the copy text are the text's, so they are the same as unhighlighted.
- `CodeLine` gains `highlight: Option<CodeHighlight>` over its own text, drawn the same way (a `StyledText`; a line's text is not selectable) beside the sign and number.
- `Diff::highlights(Arc<[Option<CodeHighlight>]>)`, one per row, for decision 10; a `Diff` that draws a run of a longer diff is given its run's rows.
- `Response::code_highlights(Arc<[Option<CodeHighlight>]>)`: the `n`th code block in the blocks' document order (quotes and lists entered, in item order, as `text_leaves` walks them) takes the `n`th entry. `response::code_blocks(blocks)` gives that order as a pure function both the owner and the component use, so they can't disagree. The component keeps its own counter for it: `("response-code", n)`'s `n` is the text walk's number and `Draw::codes` restarts at each top-level block, and neither is that order.
- The run builder (spans and tokens to `TextRun`s) is pure and unit-tested. Drawing reads the colours from the active tokens, so a theme scope recolours a highlight with no new job.
- The module doc keeps `//! Follows: https://ui.shadcn.com/docs/components/code-block` and loses the G12 sentence; highlighting is the reference's, not a Brindle addition, so `CodeToken`'s variants are the reference themes' colour groups and need no addition line (`design R8`).

### 13. The dump

After each code block's `--- block` line, and after each `--- item … kind=diff` line and each shown attachment, a line `--- highlight entry=N part=K[ index=I] language=NAME|none state=plain|pending|done|cut` (`plain` for no language, `pending` while a job is due or running, `cut` at a bound). View tests and the e2e case wait on `state=done`. It is documented in `docs/reference/debug-hooks.md`; no existing line changes, so the e2e cases' expected screens only gain lines they don't match on.

### 14. Licences and notices

Brindle is MIT OR Apache-2.0; each new crate is MIT or MIT OR Apache-2.0 (decision 1). Oniguruma, compiled into the binary from `onig_sys`'s bundled source, is BSD-2-Clause, whose notice must ship with binaries: `packaging/grammar-notices.txt` begins with Oniguruma's copyright and licence text (from the locked `onig_sys`'s bundled `COPYING`). The grammars are data compiled into the binary, most under permissive licences that ask for their notices and one without a licence file at all (**review S6, decided by the user on 2026-12-23: ship two-face's set as it is, INI included, as `bat` does.** The known gap, stated plainly and possibly incomplete: two-face's listing holds only the licences that ask for acknowledgement, so it says nothing about a grammar whose repository has none; of the 34 languages INI's, from `clintberry/sublime-text-2-ini` at bat 0.27.0's pin, has none, while Kotlin's is the Unlicense and GraphQL's WTFPL, which ask for nothing, and the 20 languages from Sublime's `Packages` fall under its root licence, a plain grant to copy, use, modify, sell and distribute; elsewhere in the set Less, F#, Verilog, Fortran, Todo.txt and SSH config have none, and the list was found by looking at upstream repositories, so other grammars may have none either. **Updating `two-face` is checked for GPL grammars first**, before the regenerated notices are committed: SSH config's grammar became GPL-3.0 upstream in May 2026, and the pinned one is from before that, so a newer `two-face` may bring a copyleft grammar in; the comment on `two-face` in `Cargo.toml` and the doc of `regenerate_grammar_notices` in `engine.rs` say so too): the same file then holds two-face's acknowledgements at the pinned version, the Windows zip's `THIRD-PARTY-NOTICES.txt` appends it after ConPTY's, and the Linux archive gains a `THIRD-PARTY-NOTICES.txt` of it (both packaging checks list the file). A unit test in `engine.rs` (`two_face::acknowledgement::listing()`, which needs no feature) fails when the file no longer matches the locked version's listing, and an ignored test regenerates it, so a `two-face` update can't ship stale notices; Oniguruma's part is checked by hand when `onig_sys` moves.

### Architecture

- `fcis R1`–`R3`: language detection, the scope map, the cache's decisions, tokenizing given the grammars, the run builder and the derived colours are pure, unit-tested. The entity gathers code after splices, spawns, applies, notifies.
- `fcis R5`, `R8`: the cache is a GPUI-free model the entity owns, as `ChatModel` is.
- `types R2`, `R4`, `R5`: `CodeToken`, `Language` and `CodeKey` are closed enums, matched with no `_ =>` arm; `CodeHighlight` can't hold a span outside its text; keys are identities, not list indexes.
- `railway R1`, `R5`: a parse failure is a cut, a bad span is plain; nothing from an agent can panic the highlighter.
- `ports R2`, `R3`, `R11`, `R15`: `brindle-ui` gains no dependency; the grammars' global is made in `main.rs`; `highlight` lives in band 4.
- `process R13`, `R14`: tokenizing on the background executor only, one job in the app, nothing in `render` or `prepaint`, and a bounded number of spans a redraw.
- `fcis R2`, `ports R4`: the cache takes the clock as a value; what asks the system for a thread's time is one seam.
- `design R1`–`R8`: the Design system table below. `agent_views_compose_only` still holds: the view passes highlights to components and sets no colour.
- No exception is needed.

### Design system

| Part | Follows (pinned reference) | Differences and kind |
| --- | --- | --- |
| A highlighted code block in a message | Code Block, "Syntax Highlighting" (https://ui.shadcn.com/docs/components/code-block, the Radix page), `useHighlightedCode` | Spans drawn as runs of the block's one text element (a `StyledText`, or the response's `SelectableText`), not per-line nodes: constraint, none visible (gpui draws runs in one text). Drawn plain until its job returns: constraint (`process R13`: no tokenizing on the UI thread). TextMate grammars from bat's set through `syntect`, not Shiki's: constraint (no JavaScript engine in gpui; the same grammar format and state model) |
| Its colours, neutral sets | `github-light` / `github-dark` (the reference's `themes`) | None: the same colours, grouped in seven roles (anything the themes colour outside the seven, such as a bold heading's weight or an inserted line's background, is drawn in the foreground: constraint, `brindle-ui`'s tokens are colours only) |
| Its colours, sets derived from a terminal theme | as above | **Gap H1, approved 2026-12-18:** taken from the theme's ANSI colours, pushed legible, so a profile's theme scope (`agents-zone-theme-scope`) recolours code with the rest of the zone |
| A highlighted diff | Code Block "Diff" with `useHighlightedCode` (the streaming example's diff block) | Each side tokenized on its own (decision 10): none visible beyond better colours |
| A highlighted attachment in the sheet | Code Block in a Sheet (G15, approved 2026-12-03) | None |
| Languages | the reference's 13 and aliases | 21 more (decision 9), the user's choice of 2026-12-18 included (hcl, dart, graphql, powershell; JSX and JavaScript on the Babel grammar; the engine Oniguruma, decision 1): the reference says "add the languages you need", so within it. HCL through bat's Terraform grammar: constraint (bat has no HCL grammar) |
| Command output | Code Block's `ansi` language (Terminal) | **Gap H2, approved 2026-12-18:** stays plain; ANSI colours are the proposal-only change `agents-tool-output-ansi` |
| Math and diagram fences | Message's Markdown (Streamdown) | Source code blocks: approved gap G12 (2026-12-03), carried to `agents-markdown-math-diagrams` |
| Inline code, tool titles, raw values | Message's Markdown, Tool | None: the reference doesn't highlight them |

The user answered gaps H1 and H2 on 2026-12-18 (both approved, task 0.1), and chose the engine and the languages the same day. No gap is open; everything else follows the reference or is a named constraint.

## Risks / Trade-offs

- [Oniguruma is C, built by `onig_sys` through `cc` on every platform; a toolchain or flag difference can fail one platform's build] → task 1.1 builds it on Linux and through the Windows MSVC CI job before anything else is written on it; both already compile C (`freetype-sys`, `wayland-backend`, `embed-resource`), and bat ships Windows builds on onig.
- [Some grammars' patterns are slow on long lines] → off the UI thread, one job in the app with the zones taking turns, the 4,096-byte line bound and the block bounds; the perf suite's agent stream case is run before and after (task 5.4).
- [The grammar set's first decode delays the first highlight] → lazy, on the background thread; measured and logged; blocks are readable plain meanwhile.
- [~1.5 MiB more binary] → measured in task 1.1 and reported; the fancy and syntect-only rows stay the alternatives.
- [`bincode` 1.3.3 is unmaintained] → decodes only the embedded dump; a future `syntect` without it is taken in its own change.
- [Derived ANSI colours can sit close to each other in some themes (cyan strings, blue constants)] → roles stay readable without colour, and the manual check in task 5.5 looks at each built-in theme.
- [HCL drawn through the Terraform grammar] → task 1.4's plain HCL snippet; if it reads badly, `hcl` and `.hcl` go plain and `terraform`, `tf`, `.tf` and `.tfvars` stay.
- [Mapping drift: a two-face update renames a syntax or changes scopes] → the unit test resolving every `Language`, and the scope-map tests on fixed snippets per language.
- [A streaming fence briefly shows its tail plain] → at most one job behind; the same as a slow first highlight.

### Measured on the shell (task 5.4, 2026-12-23)

`agent-markdown-stream` (its 1,500-line ```` ```rust ```` fence is highlighted on the branch) and `agent-latency-trickle`, release builds, headless under `scripts/with-xvfb` with lavapipe, on a shared 16-core machine whose load average is noted per pair; the branch against `main` at 166b7312, alternating runs:

| Run (load average at its start) | stream: streamed ms | one chunk ms | trickled ms | trickle echo p50 / p95 ms | paint p50 / p95 ms | frame p50 / p95 ms |
| --- | --- | --- | --- | --- | --- | --- |
| branch (20) | 2,451 | 2,326 | 21,606 | 0.30 / 3.96 | 10.8 / 19.7 | 25.9 / 45.5 |
| main (15) | 2,285 | 2,272 | 21,531 | 0.27 / 3.75 | 10.6 / 18.4 | 25.7 / 36.1 |
| branch (13) | 2,295 | 2,320 | 21,638 | 0.24 / 1.02 | 9.6 / 16.5 | 23.8 / 31.3 |
| main (7) | 2,285 | 2,321 | 21,535 | 0.23 / 0.34 | 9.3 / 15.9 | 24.2 / 31.0 |

Under comparable load (the last pair) the branch is within noise of `main` on the trickle's key echo (p50 0.24 against 0.23 ms), paint and frame times, and on the stream's time (2,295 against 2,285 ms): the highlight job's work is not on the UI thread, and the trickled reply's key echo stays well inside one frame. The first pair, at load 15 to 20, is noisier on both sides and shows the same ordering only slightly; the tails (p95) follow the load, not the build. Both builds print the harness's note that the trickled reply ended before the bench did, so the bench ran partly beside an idle zone; that is how the case already behaves on `main`. Neither case needed a `highlighted` run beside it, since both name Rust.

After the final review's fixes, against `main` at d17c5aa9, three pairs, alternating, the load average at the start and at the end of each run:

| Run (load, start to end) | stream: streamed ms | one chunk ms | trickled ms | trickle echo p50 / p95 ms | paint p50 / p95 ms | frame p50 / p95 ms |
| --- | --- | --- | --- | --- | --- | --- |
| branch (6.6 to 2.8) | 2,294 | 2,283 | 21,569 | 0.28 / 0.42 | 9.8 / 16.8 | 24.6 / 31.1 |
| main (2.8 to 2.3) | 2,280 | 2,275 | 21,639 | 0.28 / 0.41 | 8.6 / 16.3 | 23.6 / 31.1 |
| branch (2.3 to 13.9) | 2,325 | 2,314 | 21,605 | 0.94 / 3.67 | 9.9 / 19.7 | 24.7 / 44.7 |
| main (13.9 to 18.8) | 2,294 | 2,304 | 21,588 | 1.05 / 3.27 | 10.1 / 18.9 | 25.4 / 44.5 |
| branch (18.8 to 8.2) | 2,327 | 2,319 | 21,556 | 0.27 / 0.39 | 9.2 / 16.5 | 23.9 / 30.9 |
| main (8.2 to 5.4) | 2,277 | 2,286 | 21,580 | 0.25 / 0.39 | 10.5 / 16.5 | 25.3 / 31.3 |

The echo, paint and frame times are `main`'s within noise in each pair, so a shell beside the zone echoes as promptly. The streamed reply takes 14 to 50 ms longer than `main`'s in each pair, 1 to 2% of a time that holds a step interval of 1 s.

## Migration Plan

Additive: no config, wire, checkpoint or state file changes. Rolling back is removing the dependency and the module; blocks draw plain as today.

## Open Questions

- None. The user's answers of 2026-12-18 (H1 and H2 approved, Oniguruma as the engine, the 34 languages) are recorded above and in task 0.1, and those of 2026-12-23 (selected code, the grammars' licences, no limit on a zone, plans plain) in decisions 5, 6, 7 and 14.
