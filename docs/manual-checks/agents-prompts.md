# Agent zones, second round: manual checks

These are the checks the e2e suite can't make for the agent changes since `agents.md`:

| Section | PR | Change | On `main`? |
|---|---|---|---|
| 1 | #154 | agents-zone-focus-and-scroll: focus and reading place | yes |
| 2 | #155 | agents-event-bounds: event and entry bounds | yes |
| 3 | #160 | agents-prompt-context: attaching output, files and dropped files | yes |
| 4 | #162 | agents-prompt-images: images and uploads in pieces | not yet |
| 5 | #161 | agents-option-defaults: a profile's starting options | not yet |

The suite never sends real keys or pointer presses, never drops files and never runs a real agent. So these need a person, a real pointer and the free-tier agents.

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
- **Remote zones:** add one SSH profile (`remote = { type = "ssh", host = "<host>" }`). Also add one container profile (Docker Desktop on Windows), for the remote checks in sections 3 and 4.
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

- [ ] **A reply over 1 MiB,** such as a very long code listing.
  - It continues in a new bubble, cut at a line break.
  - The joined text is the whole reply.
  - After a quit and relaunch, the same bubbles show.
- [ ] **An agent's edit of a file of tens of thousands of lines.**
  - The diff row shows the first lines and says how many were omitted.
  - The session stays usable.
- [ ] **A tool call with a large raw input.**
  - Its raw input ends with `…`.
  - The zone stays responsive.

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
- [ ] **A large output.** Attach a command output of a few MiB, send it, then open its row: it shows the first 256 KiB, with the line "the first 256 KiB of N MiB".
- [ ] **A slow send.** Over SSH on a slow link, send about 8 MiB of images.
  - The input shows "sending attachments: X of Y".
  - Escape mid-send stops it, and the text and the attachments stay.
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

## Not yet testable

These are built but not merged:
- `agents-session-info`: context usage under the prompt, renaming the conversation with its tab, and the listed title.
- `agents-client-terminals`: an agent's commands run in Brindle's terminals.
- `agents-file-mentions`: `@` file completion.

Their checks join this file as they land.
