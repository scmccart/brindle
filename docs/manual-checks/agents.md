# Agent zones: manual checks

These are the checks the e2e suite can't make for agent zones. They cover the agent stack merged on 2026-11-25 (#122 to #133): agent sessions in the terminal server, agent profiles and zones, Markdown, continuing an ended or lost agent, and logging in. The suite never sends real keys or pointer presses, and it never runs a real agent. So these need a person, a real pointer, IBus, and the free-tier agents on this machine.

Tick each box as you go. Note anything odd under the check, with the platform and theme.

## Setup

Build from `main` and run against a private state and server, so your daily Brindle and its saved session aren't touched. The run uses the config file you name in place, so edits to it apply live:

```sh
cargo build --release
scripts/run-throwaway.sh --config /tmp/agents-check.toml
```

On Windows:

```powershell
cargo build --release
scripts/run-throwaway.ps1 -Config C:/Temp/agents-check.toml
```

Use this config. It holds one profile per live agent. Codex and Claude come through their ACP adapters, and Claude only on Haiku, used sparingly.

```toml
[[profiles]]
name = "Copilot"
type = "agent"
command = "copilot"
args = ["--acp"]

[[profiles]]
name = "Codex"
type = "agent"
command = "npx"
args = ["-y", "@agentclientprotocol/codex-acp@2.12.0"]

[[profiles]]
name = "Antigravity"
type = "agent"
command = "agy"
args = ["acp"]
```

- **Windows:** run the npx agents through `command = "cmd"` and `args = ["/c", "npx", …]`.
- **Antigravity's terminal-login checks on Windows:** the profile must run `agy` directly, because a `cmd /c` profile withholds that method.
- **Over SSH:** give a profile `remote = "<name>"`, with `[remotes.<name>]` set to `type = "ssh"` and `host = "<host>"`.
- **Opening an agent:** use the strip's `⌄` menu, or `brindle agent NAME`.

## 1. Agent sessions in the terminal server (#122)

- [ ] **Upgrade with tabs open (Linux).** With tabs open in your daily Brindle, reinstall it with `scripts/install.sh` and start the new build. The tabs reattach with their scrollback: the holder moves from H1 2 to H1 3, and the new core adopts the old holder's sessions. `brindle-remote list` shows the sessions as before.
- [ ] **Windows zip.** Unpack the `brindle-windows-x64` release artifact and open a local tab. `brindle-remote.exe`'s Properties → Details still show the version and icon.

## 2. Agent profiles and zones (#123)

- [ ] **A real agent end to end, on Linux and on Windows** (through `cmd /c npx …`):
  - a turn, a tool call, and a permission;
  - a queued prompt, and a held one sent again;
  - cancel, and close with its confirmation;
  - quit and relaunch: the conversation restores, and the first prompt isn't sent again;
  - the sessions palette lists the agent with its status.
- [ ] **IME in the prompt input (IBus):**
  - ctrl-shift-u `e9` space gives `é`;
  - enter while composing commits the composition and doesn't send;
  - the candidate window sits at the cursor on a wrapped line.
- [ ] **Scrolling:** wheel scrolling a conversation, both following the end and leaving it.
- [ ] **A desktop notification from an agent in a background tab** (D-Bus on Linux, a toast on Windows): for a permission, for `Done` and for a failure. Clicking it shows the agent tab.
- [ ] **The settings dialog with an agent profile:**
  - its `agent` mark and note read in a light and a dark theme;
  - presses on the disabled Edit and Duplicate do nothing.
- [ ] **A profile theme unlike the chrome's:** only the card takes the profile's background and foreground, and the components keep the chrome's colours.
- [ ] **A large profile `font_size`:** the whole zone scales, paddings included, while tooltips stay at the window's size.
- [ ] **`brindle agent … -p -`:**
  - in an interactive Linux shell, it's refused at once, without waiting for typing;
  - on Windows, `Get-Content -Raw task.md | brindle agent … -p -` in PowerShell 7 and in 5.1 sends the file's text, both run alone and handed to a running Brindle;
  - `-p -` with nothing redirected, in PowerShell and in cmd, is refused with status 2.

## 3. Markdown in agent zones (#127)

Ask the agent for a reply with a code block, a table, a bare URL, `[the docs](https://…)` and a `mailto:` link.

- [ ] **Links, with a real pointer:**
  - a link's tooltip shows its target when its text differs, and a bare URL has no tooltip;
  - the pointing hand shows over a link only while ctrl is held.

(A code block's copy press, the links' ctrl-press and plain press, and the link confirmation's Cancel, backdrop, enter and Open are the e2e cases `agent-pointer-copy`, `agent-pointer-links` and, on Windows, `windows-agent-pointer`.)
- [ ] **A table:**
  - equal-width columns;
  - a bold header with a line under it, and lines between rows;
  - each column's alignment;
  - long cells wrap.
- [ ] **Legibility** in brindle-light, brindle-dark and solarized-dark: links, inline code, code blocks and their labels, and quotes.

## 4. Continuing an ended or lost agent (#132)

- [ ] **The Continue conversation button, on Linux and on Windows:** it looks right (outline, small, after the reason) in brindle-light, brindle-dark and solarized-dark, and at a large profile font size.
- [ ] **A real agent killed mid-conversation, then continued.** On Linux, kill it with `kill`. On Windows, run it through `cmd /c npx …` and kill it in Task Manager.
  - Codex continues by resume, and its earlier turns are kept.
  - Copilot continues by load, with the notice that its replay wasn't shown.
  - A prompt held at the kill is sent again once the agent is ready. Then run a new turn.
- [ ] **The holder under a real agent killed:** the zone says the agent was lost with its holder, and Continue conversation brings it back.

## 5. Logging in to an agent (#133)

To get a zone that needs a login, log the agent out first: Codex with `codex logout`, and Antigravity by signing out in `agy`. Then sign back in from the zone.

- [ ] **A real agent login from the zone, on Linux and on Windows:**
  - Codex's ChatGPT login, and Antigravity's Google OAuth login;
  - each at the start, and again after a session expired, when the held prompt is sent again afterwards;
  - Cancel login pressed once mid-login, after which the methods are offered again.
- [ ] **Antigravity's terminal login** (`terminal-login`, which runs `agy --login`), on Linux and over SSH:
  - the login zone opens beside the agent zone, and the login completes there;
  - the zone closes, and the agent starts again, ready.
- [ ] **Antigravity's terminal login through `cmd /c`, on Windows:** a profile that runs it that way shows the method withheld.
- [ ] **The login row, on Linux and on Windows:**
  - a terminal method chosen and logged in with opens its zone beside the agent zone, and that zone takes focus;
  - Cancel login also closes a terminal login's zone;
  - each method's description reads in brindle-light, brindle-dark and solarized-dark;
  - a `-p` first prompt waiting for a login shows in the input, which takes no typing.

## 6. The zone's sheet, relayed text, citations and options (`agents-ui-reference-gaps`)

Run the throwaway as in Setup, with Codex or Copilot. Check each in brindle-light, brindle-dark and solarized-dark where it says so.

- [ ] **A citation's card:** ask the agent to cite a web page (Copilot and Codex send `resource_link`s when they search).
  - Rest the pointer on the citation's chip: after a moment its card opens above or below it, with the title, the description and the address.
  - Move onto the card: it stays open. Move off both: it closes after a moment.
  - Rest on another citation: the first card closes and the other's opens after its own delay.
  - Ctrl-click the chip: the page opens, or asks first, as a link does. A plain click does nothing.
- [ ] **The conversation's scrollbar,** in a conversation longer than the zone:
  - the thumb shows beside the messages, its length the visible share;
  - dragging it scrolls the conversation with the pointer, and letting go leaves it there;
  - pressing the track above or below the thumb pages up or down by one view.
- [ ] **A running command's sheet:** ask for a long-running command (`for i in $(seq 1 200); do echo $i; sleep 0.1; done`).
  - Press its line while it runs: the sheet opens on the right, its title the command in the monospace family, at the top of the output, with the scroll button showing.
  - Press the scroll button: it goes to the end and follows the output from there. Scroll the sheet up: it holds there while lines arrive. Scroll back to the end: it follows again.
  - Escape or the close button closes it, and focus goes back to where it was.
- [ ] **Relayed text:** Copilot sends text on your side mid-turn when it hands a subagent a task. It shows as one muted line under the turn's line, with a `↳` icon, cut with an ellipsis when long.
  - Pressing it opens a sheet titled `Sent by the agent` with the whole text.
- [ ] **Tool steps** (OpenSpec change `agents-tool-steps`), in a zone as wide as the window, asking for something that takes several tool calls:
  - while the agent works, its calls sit under one `Working…` line with a spinner, the working row gone from the end;
  - once it replies, they close under `Took N steps` (`, 1 failed` in red when one failed), the lines its edits changed (`+16 −4`) right after the title, not at the zone's far end;
  - pressing the summary opens and closes the group; Toggle Agent Steps opens or closes them all; a single call stays a plain line.
- [ ] **A long file change's sheet:** ask the agent to edit a long file. Press the call's line: the sheet opens at the diff's first line, not its end.
- [ ] **An on/off option,** with an agent that offers one (Codex's `Fast`), in the three themes:
  - its button under the input reads the name muted, then `On` or `Off`, then a chevron;
  - pressing it opens a menu headed by the name, with `On` and `Off`, the current one checked;
  - choosing the other changes the button's value, and the agent takes it (its next reply follows the setting).

## 7. Highlighted code (`agents-code-highlighting`)

Run the throwaway as in Setup, with a real agent, in a zone as wide as the window.

- [ ] **Each built-in theme reads well:** ask for a reply with a Rust, a Python, a JSON and a shell block, and a file edit whose sheet you open. In each built-in theme (brindle-dark, brindle-light, tokyo-night, gruvbox-dark, solarized-dark), in the Settings theme preview too:
  - the keywords, strings, comments, names and types are told apart at a glance, and every one reads on the block's fill, in the sheet and in a permission request's diff;
  - selecting a line of code (drag over it) keeps the text readable on the selection colour. Review finding S5 measured the worst code colour on the selection at 2.25 to 2.90 to 1, so say here which themes it is too faint in.
- [ ] **A long streaming block stays smooth while you type elsewhere:** ask for a long file's contents (a few hundred lines). While it streams, type in another zone's prompt and in a terminal zone.
  - Typing doesn't lag and the conversation doesn't jump or change height as the colours arrive.
  - The block is plain first and coloured soon after, and a block that is still open keeps the colours of its earlier lines as it grows.
- [ ] **On Windows,** the same run with a PowerShell block (it needs the Oniguruma-based grammar) and the Babel JavaScript one: both are coloured, and the first coloured block after starting Brindle doesn't freeze the window.

## 8. Files an agent sends (`agents-mcp-server`)

What only a person, a Windows machine, or a real agent can show. The presses themselves are in `README.md`.

1. **An empty drive (Windows).** With an empty card reader or optical drive as `X:`, ask an agent to send `X:\a.png`. No system dialog shows, and the row says at once that the file isn't found.
2. **OneDrive (Windows).** Ask an agent to send a file that is only online. The row shows its name and size, and the file is still only online afterwards. Then one in a folder that OneDrive hasn't filled in yet: note what the row says.
3. **Real agents.** With Claude, Codex, and Antigravity: "Run a script that draws a chart, and show me the chart." The file shows in the conversation that you asked in, and no request waits for you. Its line says `Brindle allowed send_files` for Antigravity, the one agent seen asking.
4. **A reload.** Close the conversation and continue it: the files show again, once each, in their places.
5. **Copilot.** Its zone works as before, though it never sends a file.

## Not yet testable

- **What a real pointer adds.** Presses on named elements are tested now (OpenSpec change `debug-pointer-hook`): view and `Workspace` tests press the permission and stop buttons, the queue row, thoughts, tool lines, the copy buttons, the Earlier row and the scroll button, Continue conversation and the choosing screen, the login row, the close confirmation, the zone header's splits, the palettes and the settings dialog by the names e2e cases' `--click @NAME` steps use, and e2e cases press through that hook in the launched app. What these checks keep needs a real pointer or a person: wheel scrolling and drags, hover tooltips and cards and their timing, the pointing hand and other cursor shapes, legibility, IME and real agents.
- **The newer designs.** They are designs only, not built yet: tool content, commands, prompt context and images, and plans.
