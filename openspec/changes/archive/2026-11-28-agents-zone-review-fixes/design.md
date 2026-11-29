# Design

## Context

See proposal.md for why. This design rests on the following facts, from `main` at c5adaeac, the user's two screenshots and brindle-windows' captures (`origin/capture/zone-review` 69c92be, kept here as `remote-agent/tests/fixtures/acp/codex-acp-2.12.1-command-tool-call.log` and `copilot-1.0.117-apply-patch.log`).

- **Tool row titles.** `brindle_ui::Tool` draws its title through `trigger_label` (`ui/src/components/tabs.rs`):
  - An invisible copy with `whitespace_nowrap` sizes the label.
  - A copy with `line_clamp(1)` and `text_ellipsis` is laid over it.
  - Neither copy stops a `\n` from breaking the line. gpui 0.2.2's `TextLayout::layout` cuts a clamped text at `width × line_clamp` of the whole string, counting every character's advance and ignoring line breaks, and only then shapes it, breaking at each `\n`. So the shown copy is one row's width of characters spread over several lines, cut with "…" (the "co…"). The invisible copy is the whole text, one line per `\n`, so the row is as tall as the uncut title (the dead space). The row's icon and badge are centred in that height, which is why `>_` sat 150 pixels below the title in the screenshot.
- **Codex's command row** (the capture's `tool_call`):
  - `kind` is `execute`.
  - `title` and `rawInput.command` are the same 714-character string, with 10 line feeds and no carriage return.
  - `content` is one `terminal` item; `_meta.terminal_info` names no command.
  - The title is Codex's display form of the argv: `"C:\\Program Files\\PowerShell\\7\\pwsh.exe" -Command "@'…'@ | Set-Content …"`. The JSON's `\\\\` decodes to two backslashes, so the doubled backslashes are in Codex's text, not Brindle's doing.
  - The here-string is Markdown with a blank line (`\n\n`) between its paragraphs. Every source line the screenshot shows followed by an empty line is one of those: Brindle drew each `\n` as one break, so nothing was double-spaced by Brindle.
  - The output block's label is `output · exit 0`, since `terminal_info` names no command. So the whole command was shown only in the broken title.
- **Codex's Guardian review** (the capture's second `tool_call`):
  - `kind` is `think`, `title` is `Guardian Review` and `status` is `in_progress`.
  - `rawInput` has `review: {status: "inProgress", riskLevel: null, …}` and `targetItemId` (the command's call id).
  - Its content is one text item, `Status: In progress\nAction: exec …`.
  - The completing `tool_call_update` has `rawOutput.review: {status: "approved", riskLevel: "low", userAuthorization: "high", rationale: …}`, and a text item that adds `Risk: low`, `Authorization: high` and `Rationale: …` lines.
  - The helper keeps a raw value as its indented JSON text, cut at `RAW_LIMIT` (`v1/decode.rs`'s `raw`). Brindle draws a `think` call as an ordinary tool row with `Icon::Brain` (`view.rs`'s `tool_icon`). The text item is Markdown, so its single line breaks join into one paragraph, and the here-string's `# Cycles…` line becomes a heading inside it.
- **Copilot's diff** (the capture's completing update):
  - It is one `diff` item, `oldText: ""`, with a `newText` of 13 lines, LF only, the longest 258 characters.
  - The helper makes it one hunk of 13 added lines (`acp/diff.rs`). There is no hunk border and no part boundary (`DETAIL_LINES` is 50) between the screenshot's lines 8 and 9.
  - The screenshot's pixels (column 1500, rows 860 to 980) show the line at y = 916 as one row of exactly the zone's background, `(26, 27, 38)`, between two rows of `diff_added`. So it is a gap, not a darker line drawn on top.
- **Where the gap comes from:**
  - gpui lays out in device pixels with taffy's rounding on. Taffy rounds a node's location relative to its parent on its own, but its size from the unrounded absolute position (`round(abs + size) − round(abs)`), and gpui adds the rounded relative locations to place a node (`TaffyLayoutEngine::layout_bounds`).
  - So when a diff's lines sit at a fractional offset and each is a fractional number of device pixels tall, one line's bottom and the next line's top can differ by a device pixel either way: an overlap, which the opaque tint hides, or a gap, which shows the zone's background. A line height of `0.875rem × φ` (22.65 px at a 16 px rem) is fractional at any scale.
  - A scratch test (13 rows of the capture's lengths, in a test window at scale 2 under a spacer of 0.1 to 0.9 px) found such a gap or overlap at 4 to 8 of the 12 boundaries for every spacer but 0.5 px. Wrapping isn't the cause: it only changes which boundaries land where.
- **The open/closed default:**
  - `agents-tool-content` made a row open while its call runs and closed once it finishes (`ToolPolicy::default()`, `config.rs`'s `AgentConfig::default`, `assets/default-config.toml`), at the user's request.
  - A pending permission shows its call's detail inside the permission row whatever the settings (`row_state` returns `WithPermission` first), and the call's own row shows its line alone.
- **The size checks:**
  - #155's are in `agents-event-bounds` (`agent-tool-bounds` and the helper's and the transcript's bound tests).
  - #162's are on `feat/agents-prompt-images-2`: `agent-image-bounds` and `agent-text-large`, and `attach.rs`'s and the core's `attachments.rs` tests.

## Goals / Non-Goals

**Goals:**
- Fix each reported fault at its cause, each with a test that failed first.
- Make tool rows start closed.
- Show a review's status and risk on its line.
- Make the README's Claude profile run the current adapter.
- Say which size checks need no person.

**Non-Goals:**
- Sticky row headers, which are `agents-sticky-row-headers`.
- Unquoting Codex's command text into an argv.
- Linking a review row to the call it reviews.
- Colouring a denied review.
- Changing the conversation's spacing.
- Any wire, transcript, checkpoint or config-key change other than the default.

## Layer map

| Part | Kind | Crate and module |
| --- | --- | --- |
| `one_line` (line breaks to spaces) | pure, unit-tested | `brindle-ui`, `components/tabs.rs`, used by `trigger_label` |
| `whole_pixel_line_height` and the diff lines' line height | pure function; the component reads the window's scale and rem size in `render` | `brindle-ui`, `components/diff.rs` |
| `Icon::ShieldCheck` | data | `brindle-ui`, `icon.rs` |
| `Review`, `ReviewStatus`, `review(entry)`; `DetailPart::{Title, Report}`; `has_detail` with a long title | pure (a whole pure module) | `brindle`, `src/agent/tool.rs` |
| The review on a row's line, its summary, the dump's `review=` | pure model | `src/agent/model/{blocks,dump}.rs` |
| Drawing a title or report part, the review's icon | view | `src/agent/view.rs` |
| `tool_details`' default | pure (boundary parse) | `src/config.rs`, `assets/default-config.toml` |

Nothing changes in `brindle-remote-agent`, `brindle-transcript` or `brindle-remote-protocol`: the helper gains only the two capture logs and replay tests that read them. No crate reference changes (`ports R1`, `R3`), and `brindle-ui` still knows nothing of agents. Its additions take plain text and pixels (`ports R2`).

## Decisions

Decision 1 is the user's. Decisions 2 to 10 were **decided by the implementer, flagged**.

### 1. Tool rows start closed (the user's decision)

- **The change:**
  - `ToolPolicy::default()` becomes `{ running: Closed, done: Closed }`.
  - `AgentConfig::default`'s `tool_details` becomes `Shown::Closed`.
  - `assets/default-config.toml` and the README say `tool_details = "closed"`.
  - `tool_details_when_done` stays `"closed"`. `tool_details = "open"` brings back the old behaviour.
- **Unchanged:**
  - `row_state`'s order (a pending permission, then the hand, then the policy).
  - The pending permission's detail, shown whatever the settings, is `agents-tool-content`'s rule, and it stays.
- **What changes in the specs:**
  - "Tool call rows open while they run" keeps its name, since the brief asks for a MODIFIED requirement. Its text says rows start closed, and that `tool_details = "open"` opens them while they run.
  - Permission rows' "After the answer" says the call's own row is again as the settings and the hand leave it: closed by default, showing its detail when opened.
- **Why:** the user asked for it.
- **Config:** a config that sets the key keeps its value. One that doesn't gets closed rows. This is a changed default, so it is a breaking change for release-please (`!` in the title).

### 2. A trigger label is one line, whatever its text (flagged)

- **The change:** `brindle_ui::one_line(text) -> SharedString` turns each run of line breaks (`\r`, `\n`, or both) into one space, and returns the same `SharedString` when there are none, so there is no allocation in the common case. `trigger_label` passes both copies through it.
- **What it fixes:**
  - The row is one line high, so there is no dead space.
  - The title is cut once, at the label's width, with "…".
  - It reads as one line of the command, not as several broken ones.
- **Why here:** the component's contract is "one line"; every caller (tool rows, diff paths, tab titles, pane headers) needs it, and the fix is a property of the component, not of tool rows.
- **Cost:** a scan for a line break. The label is built in `render`, but the scan is linear in a title that the event bounds already cap, and allocates only when there is a break (`process R14`).
- **Alternative rejected:** cutting the title at its first line. A command's first line is often `"…pwsh.exe" -Command "@'`, which says less than the joined line does.

### 3. A long title shows whole in the open detail (flagged)

- **The change:**
  - A tool entry whose title has a line break has a detail (`has_detail`).
  - Its detail starts with `DetailPart::Title { text }`: the whole title as the agent sent it, drawn as a `CodeBlock` in the code font. The block is labelled `command` for an `execute` call and `title` otherwise, and has its copy button.
- **Why:** with decision 2, the row shows one cut line. Codex sends the command only in the title (and `rawInput.command`, which isn't shown beside content), so without this nothing shows the whole command.
- **What is left as sent:**
  - The blank lines between the here-string's paragraphs are the bytes'.
  - The doubled backslashes are Codex's quoting. Unquoting them would mean guessing a shell's rules for an agent-specific display string, so they show as sent (flagged).
- **The dump:** it prints no new line for the part, since the tool line already carries the whole title, escaped. `open=` reads `no` rather than `none` for a call whose only detail is its long title.

### 4. Diff lines are a whole number of device pixels tall (flagged)

- **The change:** `whole_pixel_line_height(font_size, scale) -> Pixels` returns `round(font_size × φ × scale) / scale`: gpui's default relative line height, rounded to device pixels. `Diff::render` sets it as the line height of its lines' container, from the window's scale factor and the lines' font size (`0.875rem` at the window's rem size).
- **Why it works:**
  - Every line, wrapped or not, is then a whole number of device pixels tall.
  - So its unrounded absolute position has the same fraction as its parent's, whatever that is.
  - Taffy then rounds each line's location and size the same way, and consecutive lines meet exactly.
- **Alternatives rejected:**
  - A background on the lines' container. Lines have three tints, so a gap between two added lines would still show the wrong colour.
  - Overlapping each line by a pixel. That hides the symptom, and doubles a translucent tint where lines overlap.
- **Other components:**
  - A code block's lines are one text, so there is no seam inside it.
  - A response's blocks have gaps on purpose.
  - Only the diff tiles coloured rows.

### 5. A review is a tool row with a review look (flagged)

- **The decision:** a `tool_call` of kind `think` is a tool call, not the agent's thought stream. Brindle already reduces it into `Entry::Tool`, and keeps it so.
- **What makes a review:**
  - `tool::review(entry) -> Option<Review>` reads the entry's raw result, then its raw input. Each is the helper's JSON text, parsed with `serde_json`.
  - The first one that is an object with a `review` object whose `status` is a string gives `Review { status: ReviewStatus, risk: Option<String> }`.
  - `ReviewStatus` is `InProgress | Approved | Aborted | Other(String)`. These are the statuses the captures show: Codex 2.12.1's `inProgress`, `approved`, and `aborted` after a `session/cancel` (`codex-acp-2.12.1-guardian-aborted.log`). Any other word, such as a denial that no capture shows yet, is kept as sent.
  - An aborted review's failing update sends no `rawInput`. The helper keeps the earlier one (`Patch::Keep`), and its `rawOutput` names the review `aborted`, so the row stays a review and reads `aborted`. The badge says `failed`.
  - `risk` is `riskLevel` when it is a string.
  - Only an entry of kind `Think` is read.
- **Why generic:** nothing names Codex. The shape (`kind: think` and `review.status`) is the test, so another agent that reports reviews the same way gets the same row. No `Dialect` change is needed, since the helper already passes both raw values through.
- **What a value that isn't JSON does:** a raw value cut at `RAW_LIMIT` no longer parses, and the row is then an ordinary `think` row. That is a value, not a failure (`railway R5`).
- **The look:**
  - `Icon::ShieldCheck` (lucide `shield-check`, approximated with polylines as the other icons are) in place of the brain.
  - The row's summary is the review's words, so the status and the risk read at a glance: `approved · risk low`, `in review`, `aborted`, or another status's own word, such as `denied · risk high`.
  - The badge stays the call's own status.
- **The detail:**
  - A review's text items show as `DetailPart::Report { text }`: plain text with its line breaks kept, in the code font, labelled `review`. They are not Markdown, because the report is a `Key: value` list whose single line breaks Markdown would join.
  - The text item stays the content item it is (`--- item … kind=text`).
- **Not done:** linking to `targetItemId`'s row, and colouring a denied review. Both were left out as not cheap or not asked for.
- **Types:** `Review` exists only for a `Think` entry with a status (`types R1`); a row is never half a review.

### 6. The dump's review fields (flagged)

- **The fields:** a tool line of a review gains ` review=WORD` after the summary, then ` risk=LEVEL` when there is one. WORD is `in_progress`, `approved`, `aborted` or `other:NAME`. For example: `open=no items=1 summary="approved · risk low" review=approved risk=low "Guardian Review"`.
- **Where they go:** after `summary=`, so the `open=… items=N` prefixes the e2e cases match still match.
- **`open=`:** the dump's `open=` already reports the row as drawn, so the new default reads `open=no` for a running call. No field is added for the default, since `open=` is the default's effect.

### 7. The README's Claude profile (flagged)

- **The change:** the agent profile examples run `command = "npx"` and `args = ["-y", "@agentclientprotocol/claude-agent-acp"]`, with a note on the Windows form (`cmd`, `["/c", "npx", …]`). The Agent tabs section says the old `@zed-industries/claude-code-acp` is superseded and offers older models.
- **Others checked:**
  - `git grep claude-code-acp` finds only README.md:943 outside tests, fixtures and archives.
  - The manual-check doc already names `claude-agent-acp`.

### 8. Size checks covered by cases (flagged)

- **The rule:** each size check in `docs/manual-checks/agents-prompts.md` sections 2 and 4 is marked "Covered by `<case>` (<what it asserts>)", or by the named unit test where no e2e hook reaches.
- **What can't be covered:** a pointer press to open a row, and real network slowness can't be driven by the suite, so only those keep a box, saying why.

### 9. The bubble spacing is as designed (investigated, not changed; flagged)

- **Where the space comes from:** about 50 logical pixels above and below a user bubble add up from:
  - `Message`'s `pt_2`/`pb_2`;
  - the item padding's `pt_1`/`pb_1`;
  - the hover actions row under every whole message (a copy button, `IconXs`, about 24 px, plus `pt_1`), which is laid out while invisible so that showing it on hover moves nothing (`agents-zone-focus-and-scroll`).
- **Verdict:** intended, so not a bug. A tighter layout would overlay the actions row instead of reserving it. That is a design choice for the user, and is left for a later change.

### 10. Tests come from the bytes (flagged)

- **Helper replay tests:** each capture is replayed through the reducer (`acp::reduce`'s `replay`), and the test asserts what this design rests on:
  - Codex's title holds 10 line feeds and no carriage return, and its backslashes are doubled in the bytes.
  - Copilot's diff is one hunk of 13 added lines.
  - The review's raw result holds `"status": "approved"`.
- **Brindle and brindle-ui tests:** they use the captured values (the title, the line lengths, the raw result's JSON) as literals, since neither crate may parse the logs' framing or depend on the helper.

## Testing

| Behaviour | Test (layer, `testing` doc) | Fails first because |
| --- | --- | --- |
| A multi-line title keeps the row one line high and is cut once | `ui` `tool.rs`: `a_multi_line_title_keeps_the_row_one_line_high` (component layout in gpui's test window) | The row is as tall as the title's lines |
| `one_line` | `ui` `tabs.rs` unit test | It doesn't exist |
| Diff lines meet at any offset | `ui` `diff.rs`: `wrapped_lines_meet_at_any_offset` (the capture's lengths, spacers of 0.1 to 0.9 px) | The scratch test found gaps |
| The long title in the detail; a review read from raw values | `src/agent/tool.rs` unit tests | Neither exists |
| The row's summary and the dump's `review=` | `src/agent/model` tests | Neither exists |
| The new defaults | `config.rs` and `tool.rs` unit tests | They pin open |
| The captures' facts | `remote-agent` `acp::reduce` replay tests | They pin the bytes (they pass at once: they check the cause, not a fix) |
| The default closed; a review row in the dump | e2e `agent-tool-settings` (defaults) and a new `agent-tool-review` | They read `open=yes` / no `review=` |

The e2e cases that check open rows while a call runs set `[agent] tool_details = "open"`:
- `agent-tool-diff`;
- `agent-tool-output`;
- `agent-permission-detail`'s "allowed" run;
- `agent-tool-settings`' reload.

The perf case `agent-tool-output` sets it too, so it measures the same work.

These are manual only, since they need a pointer press or a real agent:
- the look of a long title, of a review row and of a diff;
- opening and closing a row.

They go in the doc's "Round 2 fixes".

## Risks / Trade-offs

- **Users who liked open rows** get closed ones after an update. The key brings them back, and the release note says so.
- **Rounding the line height** changes a diff line's height by up to half a device pixel. Diffs and code blocks may differ by that much in line pitch, which isn't visible.
- **A review whose raw values were cut** at `RAW_LIMIT` loses its review look. Its text still shows.
- **`one_line` applies to every trigger label.** A tab title with a newline (from OSC 0/2) now reads joined instead of broken. That is the label's contract, so it is a fix there too.

## Migration Plan

None. The configuration's default is the only stored behaviour that changes.
