# Agent zones, second round: manual checks

These are the checks the e2e suite can't make for the agent changes since `agents.md`:

| Section | PR | Change | On `main`? |
|---|---|---|---|
| 1 | #154 | agents-zone-focus-and-scroll: focus and reading place | yes |
| 2 | #155 | agents-event-bounds: event and entry bounds | yes |
| 3 | #160 | agents-prompt-context: attaching output, files and dropped files | yes |
| 4 | #162 | agents-prompt-images: images and uploads in pieces | not yet |
| 5 | #161 | agents-option-defaults: a profile's starting options | not yet |
| 6 | this PR | agents-zone-review-fixes: round 2 fixes | not yet |
| 7 | (feat/agents-plans) | agents-plans: the agent's plan above the prompt input | not yet |
| 8 | (feat/agents-prompt-list-editing) | agents-prompt-list-editing: lists in the prompt input | not yet |

The suite never sends real keys or pointer presses, never drops files and never runs a real agent. So these need a person, a real pointer and the free-tier agents.

Size limits are not manual checks. Where a test covers one, the check below says "Covered by" and names the test and what it asserts. A box stays only for what no test can see, and it says why. The unit tests run in plain `cargo test`; the e2e cases run with a fake agent under `scripts/with-xvfb`.

Tick each box as you go. Note anything odd under the check, with the platform and theme. Unless a check names one platform, do it on Windows and on Linux.

## Setup

Sections 1 to 4 are all on `feat/agents-prompt-images-2` (#162), which is `main` plus the image change. Section 5 needs `main` once #161 has merged.

On Windows:

```powershell
git fetch origin
git switch -c manual-checks origin/feat/agents-prompt-images-2
scripts/fetch-conpty.ps1
cargo build --release
scripts/run-throwaway.ps1 -Config C:/Temp/agents-check.toml
```

- **ConPTY:** `fetch-conpty.ps1` puts the packaged ConPTY beside the build. Without it, local tabs fall back to Windows' own, which repaints output.
- **Throwaway:** the throwaway run keeps your saved session and terminal server untouched, and it uses the config file in place, so edits to it apply live.

On Linux:

```sh
git fetch origin && git switch -c manual-checks origin/feat/agents-prompt-images-2
cargo build --release
scripts/run-throwaway.sh --config /tmp/agents-check.toml
```

Use the profiles from `agents.md`'s Setup:
- **Windows:** run the npx agents through `command = "cmd"`, `args = ["/c", "npx", …]`.
- **Remote zones:** add one SSH profile (`remote = "<name>"` naming a `[remotes.<name>]` of `type = "ssh"` and `host = "<host>"`). Also add one container profile (Docker Desktop on Windows), for the remote checks in sections 3 and 4.
- **Agents:** use Claude only on Haiku, and sparingly.

### Keeping a run's record

Add `-Log` (`--log` on Linux) to the throwaway command, or `-LogFile FILE` (`--log-file FILE`), so that what goes wrong can be shared:

```powershell
$env:RUST_LOG = 'brindle=debug,warn'
scripts/run-throwaway.ps1 -Config C:/Temp/agents-check.toml -Log
```

- **`-Log`** writes Brindle's log to `brindle.log` in the throwaway directory, and implies `-Keep`: otherwise the directory, and the log with it, is removed when Brindle exits. **`-LogFile FILE`** writes it to `FILE` instead (its directory must exist) and keeps nothing else. Without either, a GUI Brindle's log is lost.
- **`RUST_LOG`** reaches Brindle untouched: `brindle=debug,warn` is the right string. The terminal server's helper doesn't read it: its logs are always in the kept directory's `server\`.
- **A kept directory** (`%TEMP%\brindle-throwaway-<8 hex>\`, `/tmp/brindle-throwaway.XXXXXX/` on Linux) holds `brindle.log` (with `-Log`), `server\core.log` and `server\holder-<build>-<n>.log`, `cache\attachments\<date-id>\<n>` (the kept texts and images) and `state\session.toml`, plus the config when it isn't yours. **There is no file for an agent's conversation log or its checkpoint**: the core and the holder keep them in memory.
- **The raw ACP wire:** to log every line between Brindle's server and an agent, run the agent behind `scripts/acp-log-wrapper.py`, which writes `c>a` (Brindle's) and `a>c` (the agent's) lines as in `remote-agent/tests/fixtures/acp/`. Use the absolute path of `python` (`(Get-Command python).Source`), and make the log's directory first:

  ```toml
  [[profiles]]
  name = "Claude (wire)"
  type = "agent"
  command = "C:/Users/<you>/AppData/Local/Programs/Python/Python313/python.exe"
  args = ["C:/Users/<you>/src/brindle/scripts/acp-log-wrapper.py", "--log", "C:/Temp/claude-acp.log", "--", "cmd", "/c", "npx", "-y", "@agentclientprotocol/claude-agent-acp"]
  ```

  The agent commands that worked behind it on Windows: Claude `cmd /c npx -y @agentclientprotocol/claude-agent-acp`, Codex `cmd /c npx -y @agentclientprotocol/codex-acp`, Copilot `copilot --acp --model auto`, Antigravity `agy acp`. On Linux, drop `cmd /c`.
- **Sharing a run:** ask the Windows session to collect the kept directory and the wrapper logs, strip personal details (the user name, email, session ids) and push them as `capture/manual-<topic>`.

## 1. Focus and reading place (#154)

- [ ] **Pointer presses leave the caret in the prompt input.** In an agent zone, press on each of these:
  - a message's text;
  - a thought's "Thought" label;
  - a tool row's line;
  - a message's copy button, which shows on hover;
  - the "Earlier messages" row;
  - the scroll-to-bottom button;
  - and right-click a message.

  After each, check that typing goes to the input, that escape stops a running turn, that tab reaches the next stop, and that shift-pageup scrolls.
- [ ] **A press on a permission's `Reject`** answers it.
- [ ] **Reading back.** Wheel up into the middle of each of these:
  - a streaming code fence;
  - a streaming thought;
  - a running command's open output.

  The lines in view stay put.
- [ ] **Reading place across a re-layout.** While you're scrolled up, do each of these:
  - reload the config (edit the file);
  - preview a theme in the settings dialog;
  - zoom in and out (ctrl-+, ctrl--).

  The entry at the top stays in place, and nothing jumps when you wheel on.
- [ ] **A permission below the view.** Scroll up, then let a permission arrive below the view.
  - Tab from the prompt scrolls the row into view, with `Reject` focused.
  - Wheel it out of view: the caret goes back to the prompt, and the request is still pending.

## 2. Event and entry bounds (#155)

- **A reply over 1 MiB.**
  - Covered by `acp::reduce::tests::a_long_reply_continues_in_new_entries_cut_at_line_breaks`. A 2.5 MiB reply, streamed in 32 KiB and in 30,000-byte chunks, becomes three agent entries of at most 1 MiB each. Each is cut at a line break when one fits, and the texts joined are the reply.
  - Covered by `a_1_mib_reply_stays_one_entry`: a reply of exactly 1 MiB stays one entry.
  - Covered by `a_20_mib_thought_leaves_the_log_within_its_limit_after_every_step`: the log stays within its limit, and the checkpoint encodes.
- [ ] **The same bubbles after a relaunch.** Make a reply over 1 MiB, quit, then relaunch. The same bubbles show.
  - Why it is still a box: no case yet sends a reply this long and then relaunches. A fake-agent case could check it, so this is a gap in the suite, flagged in this change's report, not a check only a person can make.
- **An agent's edit of a file of tens of thousands of lines.**
  - Covered by `acp::diff::tests::a_300000_line_empty_diff_keeps_what_fits_and_allocates_no_more`. A 300,000-line diff keeps at most 16,384 lines, counts the rest as omitted, and fits in one item.
  - Covered by `acp::reduce::tests::a_300000_line_empty_diff_makes_no_event_past_the_limit`: no event passes its limit.
  - Covered by `agent::tool::tests::long_items_come_in_parts_with_their_marks`: the row ends with "N more lines not shown".
- [ ] **The session stays usable** after a real agent edits such a file.
  - Why it is still a box: this is responsiveness, a feel on a real machine, not a value the dump shows.
- **A tool call with a large raw input.**
  - Covered by `acp::v1::decode::tests::a_long_raw_string_is_cut_at_its_bound_at_a_character_boundary`.
  - Covered by `acp::reduce::tests::raw_text_cuts_a_long_value_with_an_ellipsis_within_its_limit`: the raw value ends with `…` within 16 KiB.
- [ ] **The zone stays responsive** with that raw input. Why it is still a box: a feel, as above.

## 3. Attaching output, files and dropped files (#160)

- [ ] **Dropped files.** Drop files from Explorer on Windows, or the file manager on Linux.
  - On a local agent's zone, each file becomes a link.
  - On an SSH or container agent's zone, each becomes kept text, and a binary file or a directory is refused on the notice line.
  - The input is outlined while the files hover over it.
- [ ] **Pointer presses on attachments.**
  - A press on an item's `×` removes it.
  - A press on a text attachment's row opens it (`Loading…`, then the text), and a second press closes it.
- [ ] **Send Last Command Output to Agent.**
  - From a shell zone beside the agent, after a command, the output is attached.
  - With the output scrolled out of the scrollback, or in a shell without prompt marks, the notice line says why nothing was attached.
- [ ] **Look:** the draft's items, the rows and the notices in brindle-light, brindle-dark and solarized-dark.
- [ ] **Real agents** answer about a linked file and about a small embedded output.

## 4. Images and uploads in pieces (#162)

- [ ] **Pasting a screenshot.** With a screenshot on the clipboard, press ctrl-v in an agent's prompt: the draft shows an image item with a small picture.
- [ ] **Pasting text and an image together.** Copy an image from a browser, which puts both on the clipboard, then press ctrl-v: the image is attached, and the text isn't typed.
- [ ] **Paste Image refused.** Run Paste Image from the palette with a text-only clipboard, then with a TIFF on it: each is refused on the notice line.
- [ ] **Dropped images.**
  - Drop PNG, JPEG, GIF and WebP files on a local agent's zone, then on an SSH or container agent's zone: each becomes an image item.
  - A text file renamed to `.png` and dropped on the remote zone becomes a text item.
- [ ] **An image row.** Send a prompt with an image, then press its row in the conversation.
  - It opens with its picture, sized before it decodes, so nothing jumps, and another press closes it.
  - Check it in brindle-light, brindle-dark and solarized-dark.
- **A large output.**
  - Covered by `terminal::tests::a_1_mib_output_inside_the_scrollback_is_sent_whole` (a 1 MiB command output is read whole), `server::client::session::tests::a_text_past_one_piece_goes_out_as_two_pieces_then_the_end` (it goes to the core as two pieces then the end), and `remote-agent/tests/agents/prompt_context.rs::a_3_mib_text_is_kept_exactly_as_sent_and_linked` (the core keeps it exactly and links it to the agent).
  - Covered by `agent::model::attach::tests::a_long_texts_row_shows_its_first_256_kib`: a 3 MiB text's row shows its first 256 KiB, cut at a whole character, and says how long the whole is.
  - Covered by `progress_and_the_long_text_line_read_as_sizes`: the line reads "the first 256 KiB of 3 MiB".
  - Covered by `workspace::window_tests::agents::a_ninth_attachment_and_an_output_over_5_mib_are_refused_on_the_notice_line`: an output over 5 MiB is refused on the notice line with its size and the limit, the terminal keeping focus.
  - Covered by `agent::view::tests::real_core::attach::a_long_output_goes_as_a_link_to_its_kept_file`: a 120 KB output, past the 64 KiB embedded, goes whole as a link to its kept file of that size.
- **A slow send's progress and stop.**
  - Covered by `agent::model::attach::tests::a_send_goes_upload_by_upload_with_its_progress_then_prompts`: the progress counts the bytes taken of the total.
  - Covered by `progress_and_the_long_text_line_read_as_sizes`: the text reads "sending attachments: 1 MiB of 5 MiB".
  - Covered by `a_stop_mid_upload_ends_the_send_and_keeps_the_draft`: a stop mid-piece ends the send and keeps the draft.
  - Covered by `server::client::upload::tests::a_stop_ends_an_upload_at_any_point`.
  - Covered by the helper's upload tests in `server/core/attachments.rs` and `remote-agent/tests/agents/prompt_context.rs`: pieces, ends, abandoned uploads and a core restart.
  - Covered by `workspace::window_tests::agents::an_image_past_the_bounds_is_refused_on_the_notice_line_and_a_tiff_is_a_link`: an image over 5 MiB, and a prompt over 8 MiB, are refused.
- [ ] **A slow send over a real slow link.** Over SSH on a slow link, send about 8 MiB of images.
  - The progress line shows and advances.
  - Escape mid-send stops it, and the text and attachments stay.
  - Why it is still a box: the suite has no slow link, so the line shows there only for a moment. What a person sees on a real link is the check.
- [ ] **Real agents.**
  - An agent that takes images (Claude, Codex, Copilot, Antigravity) describes a pasted screenshot.
  - An agent without images gets a link to the kept file.

## 5. A profile's starting options (#161, once merged)

Switch to `main` after #161 merges, then rebuild.

- [ ] **Claude.** Give a Claude profile (`claude-agent-acp`) `options = { mode = "plan", model = "sonnet" }`, then run `brindle agent Claude -p "say hi"`.
  - The zone shows the agent starting.
  - The footer's Mode and Model read Plan and Sonnet, with a `Mode: Plan` notice.
  - Then the prompt's answer shows, with nothing else in the conversation.
- [ ] **Copilot.** Run the same with `options = { mode = "Plan" }`. Its mode values are URLs, so the name is what matches.
- [ ] **Codex.** Run the same with `options = { model = "<a listed model>", thought_level = "high" }`.
- [ ] **A misspelt key** (`options = { mdoe = "plan" }`): one warning notice names it, and the prompt is still answered.
- [ ] **A terminal profile with `options`:** the config line says `profile "NAME": options is ignored: only an agent profile takes it`.
- [ ] **A continued conversation.** Continue a conversation that was set to a non-default mode and model.
  - Known gap: Codex comes back on its defaults, and Claude keeps its mode but not its model. The queued follow-up `agents-option-restore` fixes it.
  - Note what you see.

## 6. Round 2 fixes (agents-zone-review-fixes)

These check the fixes for the problems reported in round 2. Build the branch `fix/agents-zone-review`, then run the throwaway build as in Setup.

- [ ] **Claude's current models.** Give a Claude profile `command = "npx"`, `args = ["-y", "@agentclientprotocol/claude-agent-acp"]`, the README's example. On Windows, use `cmd` with `/c npx …`.
  - The footer's Model list shows the 5.x models.
  - The old `claude-code-acp` command shows the older list, which is that adapter's own.
- [ ] **Tool rows start closed.** With no `[agent]` table, run a turn with tool calls (Codex or Copilot).
  - Each call's row shows its line alone, while it runs and once it's done.
  - A press on a row's line opens it.
  - A pending permission still shows its call's diff above its buttons. After the answer, the row is its line alone.
  - With `tool_details = "open"`, a running call's row opens until it finishes, as before.
- [ ] **A diff's wrapped lines meet.** Ask Copilot to write a short Markdown file with a few long lines (as in round 2's `apply_patch`), then open its row.
  - No thin line crosses the diff between two lines, wrapped or not.
  - Check in brindle-dark, brindle-light and solarized-dark.
  - Check at 100 %, 125 % and 150 % display scaling on Windows, and at a fractional scale on Linux if you have one.
- [ ] **A Codex command of several lines.** Ask Codex on Windows to write a file with a PowerShell here-string, as in round 2.
  - The row's title is one line, cut with `…`, with no empty space under it.
  - Opening the row shows the whole command first, in a block labelled `command`, line for line, single spaced, with a copy button that copies it.
  - Its output follows.
  - The doubled backslashes are Codex's own: its title holds `\\` in its bytes.
- [ ] **Codex's Guardian review.** In the same turn, the review shows as a tool row with a shield, not the brain.
  - Its line reads `in review` while it runs, then `approved · risk low` (or Codex's status and risk).
  - Opening it shows its report in a block labelled `review`, one line per field.
  - Press escape while a review runs: the row keeps its shield and reads `aborted`, with a failed badge.
  - Check its look in brindle-dark, brindle-light and solarized-dark.
- [ ] **Spacing around a user's message** (not changed). About 50 px above and below a user's bubble is its padding and the hover row with its copy button, as designed. Say whether it still looks too loose; a change would be its own.

## 7. The agent's plan (agents-plans)

Build the branch `feat/agents-plans`, then run the throwaway build as in Setup (`scripts/run-throwaway.sh` on Linux, `scripts/run-throwaway.ps1` on Windows). The e2e cases `agent-plan-*` cover the line, its items, the dismissal and its return, a relaunch and `plan_details` with a fake agent; these need a real pointer and real agents. The captures (design.md decision 13) show that only Claude and Copilot send a plan, and only when asked to keep a task list; Codex sends none, and Antigravity keeps its steps in its own `update_steps` tool call, which Brindle shows as the plan (`agents-antigravity-steps`).

- [ ] **A real agent's plan.** Give Claude or Copilot a task of several steps (read a file, change two functions, run the tests) and ask it to keep a task list.
  - A line above the prompt input reads `N of M` and the step in progress, and moves from step to step as the agent works.
  - It stays in view while a long reply scrolls the conversation.
  - Once the agent has finished, the plan is still there, through the next prompt.
- [ ] **Open and close with the pointer.** Press the plan's line.
  - Its items show, each with its own mark: a circle, a dotted circle for the one in progress, a check, a dash for a cancelled one. Done and cancelled ones read muted.
  - Press again: the one line is back.
  - After either press, typing goes into the prompt input.
  - Check the marks and the muted text in brindle-light, brindle-dark and solarized-dark.
- [ ] **A long open plan.** With a plan of many items (ask for a 30-step plan), open it.
  - The list is no taller than about 12 lines, and the wheel over it scrolls it alone.
  - The conversation and the prompt input stay where they are.
- [ ] **Dismiss with the pointer.** Hover the `×` at the line's end (it lights up), then press it.
  - The plan goes, and the plan does not open first.
  - When the agent next changes the plan (another step done), it shows again with the new count.
  - Toggle Agent Plan and Dismiss Agent Plan are in the palette only while a plan shows.

## 8. Lists in the prompt input (agents-prompt-list-editing)

Build the branch `feat/agents-prompt-list-editing`, then run the throwaway build as in Setup (`scripts/run-throwaway.sh` on Linux, `scripts/run-throwaway.ps1` on Windows). The rules (which line is a list item, what enter, tab and shift-tab do to it, numbering) are unit-tested in `agent::model::prompt_list`, the keys and their order in `brindle-ui`'s `actions` and `prompt_input` tests, and the zone's behaviour in `agent::view::tests::list`. These are what a GPUI test window can't show: real keys, an input method, and a screen reader.

- [ ] **A numbered list with real keys.** In an agent zone's prompt, type `Steps:`, shift-enter, `1. build`, enter, `test`, enter, `ship`.
  - Each enter starts the next number (`2. `, `3. `) and nothing is sent.
  - Put the cursor at the end of `1. build` and press enter, then type `lint`: the items after it renumber to `3. test` and `4. ship`.
  - Press enter on an empty item: its number goes, the line stays empty, and nothing is sent. Press enter again: the prompt is sent.
- [ ] **Nesting and outdenting.** Type `- a`, enter, `b`, then tab: `b` nests under `a` and the caret stays in the input. Press shift-tab: `b` is back at the top.
  - With `1. a`, `2. b`, `3. c`, tab on `b` makes `1. a`, `   1. b`, `2. c`.
  - With `1. a`, `2. b`, `   1. x`, `3. c`, tab on `b` takes `x` along: `1. a`, `   1. b`, `      1. x`, `2. c`.
  - Tab on the first item `- a` does nothing and keeps focus in the input.
- [ ] **Sending from a list.** With the caret on a list item, press ctrl-enter: the whole text is sent as it is, and the input is empty.
- [ ] **Leaving the input by keyboard.** On a line that isn't a list item, tab moves to the next stop (the predicted prompt's button when it shows, else the row or button after the input). On a top-level list item, shift-tab moves to the previous stop. With the caret in a list, shift-tab at most once per level and then once more leaves the input.
- [ ] **A line break inside an item.** Shift-enter on an item adds a line with no marker.
- [ ] **IBus.** On Linux, type `- caf`, then ctrl-shift-u `e9` and, while the candidate shows, press enter: the composition commits to `- café`, no marker is added and nothing is sent. Then press enter again: the next marker appears.
- [ ] **A command list.** Type `/co`: while the list shows, enter and tab are the list's, as before, and neither adds a marker or nests anything.
- [ ] **Orca.** On Linux with Orca running, tab from a line that isn't an item and shift-tab from a top-level item: Orca reads where focus goes (the next and previous stop), and tab on a list item nests it without leaving the input.

## Not yet testable

These are built but not merged:
- `agents-session-info`: context usage under the prompt, renaming the conversation with its tab, and the listed title.
- `agents-client-terminals`: an agent's commands run in Brindle's terminals.
- `agents-file-mentions`: `@` file completion.

Their checks join this file as they land.
