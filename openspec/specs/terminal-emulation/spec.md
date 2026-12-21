# terminal-emulation Specification

## Purpose
Run programs on a pseudo-terminal and carry keyboard, mouse, paste, focus and clipboard traffic between the user and the program using xterm-compatible encodings, so shells, editors and tmux behave as they do in mainstream terminals.

## Requirements

### Requirement: Program launch environment
The terminal SHALL start each program on its own PTY, which on Windows is a pseudoconsole, with `TERM=xterm-256color`, `COLORTERM=truecolor`, `TERM_PROGRAM=Brindle` and `TERM_PROGRAM_VERSION` set, plus any environment the profile defines. Profile entries SHALL override the defaults. On Windows, environment variable names SHALL match case-insensitively, so a profile entry replaces an inherited variable whatever its case.

#### Scenario: Default environment
- **WHEN** a tab starts the user's shell
- **THEN** `echo $TERM $COLORTERM $TERM_PROGRAM` prints `xterm-256color truecolor Brindle`

#### Scenario: Profile environment override
- **WHEN** a profile sets `env = { EDITOR = "nvim" }`
- **THEN** programs in tabs opened with that profile see `EDITOR=nvim`

#### Scenario: Case-insensitive override on Windows
- **WHEN** a Windows profile sets `env = { path = "C:\\tools" }`
- **THEN** programs in its tabs see a single `Path` variable whose value is `C:\tools`

### Requirement: Launch failure is reported in the tab
If the program cannot be started, the terminal SHALL show an error naming the program and the reason, instead of failing silently.

#### Scenario: Missing program
- **WHEN** a tab is opened with a command that does not exist
- **THEN** the tab shows text saying Brindle could not start that program, along with the OS error

### Requirement: Keyboard encoding
Special keys and modifier combinations SHALL be sent as xterm byte sequences. Plain text, with no modifiers or shift only, SHALL arrive through the platform text-input path so IME composition and dead keys work.
- Cursor and Home/End keys SHALL follow application-cursor mode when unmodified.
- Modified keys SHALL use the `CSI 1;m X` and `CSI n;m ~` forms.
- Ctrl+letter SHALL send the C0 control code.
- Alt SHALL act as Meta by prefixing ESC.

#### Scenario: Control codes reach the program
- **WHEN** the user presses ctrl-c or ctrl-b
- **THEN** the program receives byte 0x03 or 0x02 respectively

#### Scenario: Application cursor mode
- **WHEN** the program has enabled application cursor mode and the user presses Up
- **THEN** the program receives `ESC O A` (otherwise `ESC [ A`)

#### Scenario: Modified arrow
- **WHEN** the user presses ctrl-left
- **THEN** the program receives `ESC [ 1 ; 5 D`

#### Scenario: Alt as meta
- **WHEN** the user presses alt-f
- **THEN** the program receives `ESC f`

#### Scenario: Text is not double-sent
- **WHEN** the user types a plain letter
- **THEN** the program receives that character exactly once

### Requirement: Mouse reporting
When the program enables mouse tracking (modes 1000, 1002 or 1003), mouse presses, releases, drags, motion and wheel events SHALL be reported to the program.
- Coordinates SHALL be relative to the terminal's own grid.
- SGR encoding (1006) SHALL be used when enabled; otherwise UTF-8 (1005) or legacy X10 encoding.
- Holding shift SHALL bypass reporting: a shift-drag selects text instead, and a shift-right-click is handled as a right press that isn't reported (see "Right-click paste").
- A ctrl-click on a link SHALL bypass reporting and open the link instead, as defined by the `links` capability.

#### Scenario: SGR click
- **WHEN** SGR mouse mode is on and the user left-clicks column 5, row 10
- **THEN** the program receives `ESC [ < 0 ; 5 ; 10 M` and, on release, the same ending in `m`

#### Scenario: Shift overrides reporting
- **WHEN** mouse reporting is on and the user shift-drags
- **THEN** text is selected and nothing is sent to the program

#### Scenario: Right press reported
- **WHEN** SGR mouse mode is on, `right_click = "paste"`, and the user right-clicks column 6, row 2
- **THEN** the program receives `ESC [ < 2 ; 6 ; 2 M` and its release, and nothing is pasted

#### Scenario: Shift-right-click pastes over reporting
- **WHEN** SGR mouse mode is on, `right_click = "paste"`, no text is selected, and the user shift-right-clicks
- **THEN** the clipboard is pasted and no mouse report is sent

#### Scenario: Shift-right-click over a selection
- **WHEN** SGR mouse mode is on, `right_click = "paste"`, the user shift-drags to select text and then shift-right-clicks
- **THEN** the selection is cleared, the clipboard is pasted, and no mouse report is sent

#### Scenario: Ctrl-click on a link overrides reporting
- **WHEN** mouse reporting is on and the user ctrl-clicks a URL
- **THEN** the URL opens and nothing is sent to the program

### Requirement: Wheel scrolling
The mouse wheel SHALL:
- send wheel reports when the program has enabled mouse reporting;
- otherwise, in the alternate screen with alternate-scroll mode (1007) on, send arrow keys;
- otherwise scroll the scrollback.

#### Scenario: Scrolling a pager
- **WHEN** `less` is running (alternate screen, no mouse reporting) and the user scrolls up
- **THEN** `less` receives Up arrow sequences and scrolls its content

#### Scenario: Scrolling history
- **WHEN** a shell prompt is showing and the user scrolls up
- **THEN** earlier output from the scrollback becomes visible

### Requirement: Paste
Pasted text SHALL be wrapped in `ESC [200~` … `ESC [201~` when the program has enabled bracketed paste, with any ESC bytes removed from the pasted text. Otherwise newlines SHALL be converted to carriage returns. Pasting or typing SHALL scroll the view back to the bottom and clear any selection.

#### Scenario: Bracketed paste cannot end early
- **WHEN** bracketed paste is on and the clipboard contains `x ESC[201~ y`
- **THEN** the program receives `ESC[200~x[201~yESC[201~`

### Requirement: Focus reporting
When the program enables focus events (mode 1004), the terminal SHALL send `ESC [ I` when it gains focus and `ESC [ O` when it loses focus. Focus counts as lost when the window is deactivated.

#### Scenario: tmux focus-events
- **WHEN** tmux runs with `focus-events on` and the user switches to another window
- **THEN** tmux receives `ESC [ O`

### Requirement: OSC 52 clipboard
Programs SHALL be able to set the clipboard and the primary selection through OSC 52. On platforms without a system primary selection, such as Windows, the primary selection is Brindle's own, as described under "Selection and copy". Reading the clipboard through OSC 52 SHALL be refused unless the configuration enables it.

#### Scenario: Copy from tmux
- **WHEN** tmux, with `set-clipboard on`, copies a selection
- **THEN** the system clipboard contains that text

#### Scenario: Clipboard read refused by default
- **WHEN** a program requests the clipboard contents through OSC 52 and `osc52_paste` is false
- **THEN** no clipboard contents are sent to the program

#### Scenario: Primary selection through OSC 52 on Windows
- **WHEN** a program in a Windows tab sets the primary selection with `ESC ] 52 ; p ; aGk= BEL`
- **THEN** a middle click in any Brindle tab pastes `hi`, and the system clipboard is unchanged

### Requirement: Selection and copy
The user SHALL be able to select text with the mouse:
- drag for a simple selection;
- double-click for a word;
- triple-click for a line;
- ctrl- or alt-drag for a block. A ctrl-drag that starts on a link SHALL NOT select; alt-drag SHALL block-select anywhere.

Finishing a selection SHALL copy it to the primary selection, and to the clipboard as well when `copy_on_select` is enabled. The setting in effect when the selection finishes SHALL decide, so a reload or the settings dialog changes it for open tabs too. A middle click SHALL paste the primary selection. Dragging past the top or bottom edge SHALL scroll.

On platforms without a system primary selection, such as Windows, the primary selection SHALL be a buffer shared by all of Brindle's windows. It is not visible to other applications.

#### Scenario: Copy with keybinding
- **WHEN** the user selects text and presses ctrl-shift-c
- **THEN** the clipboard contains the selected text

#### Scenario: Block selection from a link
- **WHEN** the user alt-drags starting on a URL
- **THEN** a block of text is selected and the URL is not opened

#### Scenario: Middle-click paste on Windows
- **WHEN** on Windows, with `copy_on_select` off, the user selects text in one tab and middle-clicks in another Brindle tab
- **THEN** the selected text is pasted there, and the system clipboard is unchanged

#### Scenario: Copy on select after a reload
- **WHEN** a tab is open with `copy_on_select = false`, the config is changed to `copy_on_select = true` and reloaded, and the user drags over text in that tab
- **THEN** the clipboard contains the selected text

### Requirement: Scrollback
Each terminal SHALL keep `scrollback_lines` lines of history. The user SHALL be able to scroll by line, by page, and to the top or bottom, and to clear the scrollback. ctrl-shift-up and ctrl-shift-down SHALL scroll by one line in a terminal with no shell-integration prompt marks. In a terminal with marks, they jump between prompts as defined by the `shell-integration` capability. Line scrolling stays available as the bindable `scroll_line_up` and `scroll_line_down` actions.

#### Scenario: Page up
- **WHEN** the user presses shift-pageup
- **THEN** the view moves up one page of history

#### Scenario: Line scroll without shell integration
- **WHEN** the shell emits no prompt marks and the user presses ctrl-shift-up
- **THEN** the view moves up one line of history

### Requirement: Grid follows the view size
A terminal's grid SHALL be resized to the number of whole cells that fit in its area after padding, and the PTY SHALL be told the new size.

#### Scenario: Window resize
- **WHEN** the user makes the window wider
- **THEN** `tput cols` reports the larger column count

### Requirement: Pseudoconsole host on Windows
On Windows, each local tab's program SHALL run on the ConPTY build that ships with Brindle (`conpty.dll` and `OpenConsole.exe`), hosted by the terminal server. Only that exact build SHALL be loaded, never a different `conpty.dll` found beside an executable, on `PATH` or in the current directory. When it can't be, the built-in ConPTY SHALL be used, and the server's log SHALL say what was missing. `BRINDLE_CONPTY=inbox` in Brindle's environment SHALL force the built-in ConPTY for the tabs that Brindle opens, for tests.

#### Scenario: Shipped host
- **WHEN** a tab opens in Brindle run from the release zip or installed with WinGet
- **THEN** the tab's console host process is the shipped `OpenConsole.exe`, not `conhost.exe`

#### Scenario: Planted DLL is ignored
- **WHEN** a directory on `PATH`, the directory Brindle was started from, or the directory of a `cargo install`ed `brindle.exe` or `brindle-remote.exe` contains a `conpty.dll` that differs from the shipped one
- **THEN** it isn't loaded

#### Scenario: Fallback
- **WHEN** the shipped ConPTY can't be loaded, or `BRINDLE_CONPTY=inbox` is set
- **THEN** tabs still open through the built-in ConPTY, and a warning is logged once

### Requirement: Output reaches Brindle as written on Windows
With the shipped ConPTY host, the escape sequences a Windows program writes SHALL reach Brindle unchanged and in order with its text. This covers mouse and focus modes, bracketed paste, synchronized updates, the alternate screen, and OSC 0/2, 7, 8, 9, 52, 133 and 777. Color queries (OSC 4, 10, 11) SHALL be answered by Brindle, not by the console host.

#### Scenario: Mouse in a Windows TUI
- **WHEN** a program in a Windows tab enables SGR mouse reporting and the user clicks column 5, row 10
- **THEN** the program receives `ESC [ < 0 ; 5 ; 10 M`

#### Scenario: Background query
- **WHEN** a program in a Windows tab sends `ESC ] 11 ; ? BEL`
- **THEN** it receives the active theme's background color

#### Scenario: Notification lands with its text
- **WHEN** a program prints `building`, then an OSC 9 notification, then `done`
- **THEN** the notification is raised after `building` is on screen, and before `done` is

### Requirement: Built-in ConPTY limits on Windows
When Brindle has fallen back to Windows' built-in ConPTY, "Output reaches Brindle as written on Windows" does not apply: that host can drop mouse modes and synchronized updates, and it repaints output. Every other requirement SHALL still hold. Typing, resizing, scrollback, titles and closing tabs SHALL keep working.

#### Scenario: Typing with the fallback
- **WHEN** a tab runs through the built-in ConPTY and the user types `echo hi` and enter in PowerShell
- **THEN** `hi` is printed

### Requirement: Glyph widths agree with the grid on Windows
On Windows, with the shipped ConPTY host, the console SHALL measure characters the way Brindle's grid does, one code point at a time, so that text written through console APIs lands in the columns Brindle draws it in. The built-in host has its own fixed measure, and this requirement doesn't apply to it.

#### Scenario: Emoji with a variation selector
- **WHEN** a Windows program writes `❤️` (U+2764 U+FE0F) at column 0 and then reads its cursor position from the console
- **THEN** the console reports column 1, the column where Brindle draws the next character

#### Scenario: Combining mark
- **WHEN** a Windows program writes `e` followed by U+0301 at column 0 and then reads its cursor position from the console
- **THEN** the console reports column 1

### Requirement: Closing a tab never blocks on Windows
Closing a Windows tab, or its program exiting, SHALL release its pseudoconsole without blocking Brindle's window or the terminal server's other sessions. That holds even while the program is still writing output.

#### Scenario: Close during output
- **WHEN** a Windows tab is running a command that prints continuously and the user closes the tab
- **THEN** the tab closes at once and the window stays responsive

#### Scenario: Other sessions keep streaming
- **WHEN** two Windows tabs print continuously and the user closes one of them
- **THEN** the other tab keeps receiving output without a pause

### Requirement: The window stays responsive during continuous output
While any terminal in a window (a local tab or zone, or a remote terminal) receives output continuously, the window SHALL keep repainting that terminal's latest output, SHALL keep handling input and actions, and Brindle SHALL still quit when asked. Updates during continuous output MAY be grouped, but output that arrives after a quiet spell SHALL be shown without added delay.

#### Scenario: Flooding tab keeps painting
- **WHEN** a Windows tab runs `for /L %i in (1,0,2) do @echo flood %i` in `cmd` for several seconds
- **THEN** the window repaints with new `flood` lines while the loop runs and Windows never reports it as not responding

#### Scenario: Quitting while a tab floods
- **WHEN** a tab is printing continuously and Brindle is asked to quit (for example by `--dump-screen-after`)
- **THEN** Brindle prints its dump and exits within a second of the deadline

#### Scenario: Echo after a quiet spell
- **WHEN** a tab has had no output for a while and the user types a character that the shell echoes
- **THEN** the echo is painted on the next frame, with no pacing delay added

### Requirement: Sessions get the launching Brindle's environment
A local tab's program SHALL see a base environment, with the defaults and profile entries of "Program launch environment" applied, never the environment of the Brindle that started the server. On Linux the base SHALL be the environment of the Brindle process that opened it. On Windows the base SHALL be the user's system and user variables as they are at that start, as Windows builds them for a new sign-in, with the `BRINDLE_*` variables of the opening Brindle's environment laid over them.

#### Scenario: Second Brindle with a different environment
- **WHEN** on Linux a Brindle started with `FOO=1` is running, and a second Brindle started with `FOO=2` opens a tab
- **THEN** `echo $FOO` in the second Brindle's tab prints `2`

#### Scenario: Case-insensitive override through the server
- **WHEN** on Windows a profile sets `env = { path = "C:\\tools" }` and the server was started by another Brindle
- **THEN** programs in that profile's tabs see a single `Path` variable whose value is `C:\tools`

#### Scenario: A variable set after Brindle launched
- **WHEN** Brindle runs on Windows, and the user adds the user variable `API_URL=https://example.test` in the Environment Variables dialog and then opens a new tab
- **THEN** `echo $env:API_URL` in the new tab prints `https://example.test`, and tabs that were already open don't have it

#### Scenario: A variable removed after Brindle launched
- **WHEN** Brindle was launched on Windows while the user variable `OLD_TOKEN` existed, and the user deletes it in the Environment Variables dialog and opens a new tab
- **THEN** the new tab's program has no `OLD_TOKEN`

#### Scenario: Launch environment doesn't leak on Windows
- **WHEN** on Windows Brindle is launched from a shell that set `FOO=1` only in its own session, and the user opens a tab
- **THEN** the tab's program has no `FOO`

#### Scenario: Brindle's own variables are kept
- **WHEN** on Windows Brindle is launched with `BRINDLE_LOG=debug` in its environment, and the user opens a tab
- **THEN** the tab's program has `BRINDLE_LOG=debug`

#### Scenario: Path joined and expanded
- **WHEN** on Windows the system `Path` is `C:\Windows\system32` and the user `Path` is `%USERPROFILE%\bin`, and the user opens a tab
- **THEN** the tab's `Path` holds `C:\Windows\system32` followed by the user's profile directory's `bin`, with no `%USERPROFILE%` left in it

### Requirement: Brindle reconnects when the core restarts
When Brindle's connection to the terminal server's core ends, Brindle SHALL reconnect, starting a core if none is running, and get its sessions back. Each tab's screen SHALL then match its session's. The replay SHALL NOT ring the bell, raise notifications or change status dots beyond what the session's current state shows. Input typed while reconnecting SHALL be sent once reconnected.

#### Scenario: Core killed
- **WHEN** the core is killed with SIGKILL while a local tab is running `htop`
- **THEN** within a few seconds the tab shows `htop` again, responds to keys, and `htop` has the same pid

#### Scenario: No bell from the replay
- **WHEN** a session's output since the last screen save contains a bell and an OSC 9 notification, and the core restarts
- **THEN** reconnecting raises no bell dot and no notification

### Requirement: A session lost for good is reported in the tab
When Brindle can't get a session back, because its holder ended, the core no longer has it, or no core is reachable within a bounded time, the tab SHALL keep its last screen and show a line saying the session was lost and why, instead of closing. When no core was reachable, the reason SHALL include the last error Brindle met while trying. A tab whose session was lost, exited or let go after an emulator failure SHALL NOT act on a session that later got the same id: its input, resizes and close SHALL NOT reach that session.

#### Scenario: Holder killed
- **WHEN** the holder of a local tab's session is killed with SIGKILL
- **THEN** the tab stays open with its last screen and a line saying the session was lost

#### Scenario: Closing a lost tab after its id was reused
- **WHEN** the holder and then the core of a local tab's session are killed with SIGKILL, the tab says its session was lost, the user opens a new tab whose session gets the same id, and then types into the lost tab and closes it
- **THEN** the new tab's program receives none of that input and keeps running

#### Scenario: No core comes back
- **WHEN** a local tab's core is killed and every attempt to start another fails, for longer than Brindle waits
- **THEN** the tab's lost line says no terminal server came back in that time, followed by the error from the last attempt

### Requirement: An unusable terminal server is reported in the tab
Local tabs SHALL always run in the terminal server; Brindle SHALL NOT run their programs on PTYs or pseudoconsoles of its own. When Brindle can't find the `brindle-remote` binary, can't start or reach the server, or shares no protocol version with the running server, each local tab it opens SHALL show an error naming the reason, as for a program that can't start. Brindle SHALL try the server again for the next tab.

#### Scenario: Missing helper
- **WHEN** no `brindle-remote` is found beside Brindle, `BRINDLE_SERVER_HELPER` is unset (and on Linux `BRINDLE_REMOTE_AGENT` too), and the user opens a local tab
- **THEN** the tab shows an error saying the terminal server helper was not found, with how to point Brindle at it

#### Scenario: No common protocol version
- **WHEN** the running server speaks none of Brindle's protocol versions and refuses the upgrade
- **THEN** the tab shows an error naming both versions, and the running server and its sessions are untouched

#### Scenario: Recovery
- **WHEN** a tab showed a missing-helper error, the helper is then installed, and the user opens another local tab
- **THEN** the new tab runs in the server

### Requirement: Local terminals run in the terminal server
On Linux and Windows, each local tab and zone SHALL run its program in a session of the terminal server (`terminal-server`), with the close rule of `tabs`: closing it ends the program, quitting or a crash leaves it detached, and `-e` command terminals (`brindle terminal -e`) end with Brindle. Brindle SHALL start the server when none is running. Every other requirement here, and titles, directories, shell integration, status and notifications, SHALL behave as with a PTY owned by Brindle.

#### Scenario: Tab program runs under the server
- **WHEN** a local Linux tab starts the user's shell
- **THEN** the shell's parent process is the terminal server, not Brindle, and `brindle-remote list` lists its session as attached

#### Scenario: Windows tab program runs under the server
- **WHEN** a local Windows tab starts PowerShell
- **THEN** PowerShell's parent process is a terminal server holder, not Brindle, and `brindle-remote list` lists its session as attached

#### Scenario: Closing a tab ends its program
- **WHEN** the user closes a local tab that is running `sleep 1000`
- **THEN** `sleep` is gone and the session is no longer listed

#### Scenario: Quitting keeps every program
- **WHEN** the user quits Brindle with local tabs open
- **THEN** their programs keep running and their sessions are listed as detached

#### Scenario: Command tab ends with Brindle
- **WHEN** Brindle is killed while a `brindle terminal -e sleep 1000` tab is open
- **THEN** that `sleep` is gone within a few seconds

#### Scenario: Titles and directories
- **WHEN** the user runs `cd /var/log` and then `htop` in a local tab, and splits the zone while `htop` runs
- **THEN** the tab title shows `htop`, and the new zone starts in `/var/log`

#### Scenario: Titles and directories on Windows
- **WHEN** the user runs `cd C:\Windows` in a local PowerShell tab with Brindle's integration script loaded, then `python`, and splits the zone while Python runs
- **THEN** the tab title shows `python`, and the new zone starts in `C:\Windows`

### Requirement: An emulator failure is confined to its tab
When Brindle's emulator fails on a session's output, Brindle SHALL let go of that session without ending it, leaving it detached and running, and the tab SHALL stay open, showing in place of its screen that Brindle can't show the session and that it can be attached again. Closing that tab SHALL leave the session running. The other tabs, on the same endpoint too, SHALL keep working.

#### Scenario: Emulator fails on one zone's output
- **WHEN** a window has two local zones and Brindle's emulator fails on the output of one zone's session
- **THEN** that zone stays open and says Brindle can't show the session any more and that it can be attached again, the session is listed as detached with its program still running, and the other zone keeps showing its program's output and taking input

#### Scenario: Closing a tab whose emulator failed
- **WHEN** Brindle's emulator failed on a tab's output and the user closes that tab
- **THEN** the session stays listed as detached and its program keeps running

### Requirement: Failures about a running session are shown in its tab
When the terminal server reports an error about a session a tab shows, or Brindle can't send a message to that session, the tab SHALL show one dim line saying what failed and why. The text SHALL be shown without any control characters it carries. A line that would repeat the previous one, with no output from the session in between, SHALL NOT be added again. A line due while the tab's screen is still being replayed SHALL be shown after the replay.

#### Scenario: Holder fails on a session's input
- **WHEN** a local tab's holder fails while handling that session's input, and the session keeps running
- **THEN** the tab shows a dim line naming the terminal server's error, and keeps taking input

#### Scenario: Repeated error
- **WHEN** the terminal server reports the same error about a session three times with no output between
- **THEN** the tab shows that line once

### Requirement: Right-click paste
A right press that isn't reported to the program (see "Mouse reporting") SHALL, when `right_click` is `"paste"`, clear any selection in the terminal and paste the clipboard, as the paste key does. When the clipboard holds no text it SHALL do neither. With `right_click = "none"`, the default, it SHALL do nothing and leave any selection. The setting at the press SHALL decide, so a reload changes it for open tabs. Its release SHALL NOT be reported either.

#### Scenario: Paste at a prompt
- **WHEN** `right_click = "paste"`, the clipboard holds `echo pasted`, no text is selected, and the user right-clicks in a shell's terminal and presses enter
- **THEN** the shell runs `echo pasted` and the screen shows `pasted`

#### Scenario: Off by default
- **WHEN** the config sets no `right_click`, the clipboard holds `echo pasted`, and the user right-clicks in a shell's terminal
- **THEN** nothing is typed into the shell

#### Scenario: Nothing happens over a selection
- **WHEN** the config sets no `right_click`, the clipboard holds `echo pasted`, and the user selects text in a shell's terminal and right-clicks
- **THEN** nothing is typed into the shell, and the text stays selected

#### Scenario: Over a selection, clears and pastes
- **WHEN** `right_click = "paste"`, `copy_on_select = false`, the clipboard holds `echo pasted`, and the user selects text in a shell's terminal and right-clicks
- **THEN** the selection is cleared, `echo pasted` is typed into the shell, and the clipboard still holds `echo pasted`

#### Scenario: Select, then right-click to paste it
- **WHEN** `right_click = "paste"` and `copy_on_select = true`, and the user selects `ls -la` in a shell's terminal and right-clicks
- **THEN** the selection is cleared and `ls -la` is typed into the shell

#### Scenario: Pastes once the selection is cleared
- **WHEN** `right_click = "paste"`, the clipboard holds `echo pasted`, and the user selects text in a shell's terminal, left-clicks in it to clear the selection, then right-clicks
- **THEN** `echo pasted` is typed into the shell

#### Scenario: Bracketed like the paste key
- **WHEN** `right_click = "paste"`, the program has enabled bracketed paste, no text is selected, and the user right-clicks
- **THEN** the program receives the clipboard text between `ESC [200~` and `ESC [201~`

#### Scenario: Turned on by a reload
- **WHEN** a tab is open with no `right_click` in the config, the config is changed to `right_click = "paste"` and reloaded, and the user right-clicks in that tab with no text selected
- **THEN** the clipboard is pasted

#### Scenario: Empty clipboard
- **WHEN** `right_click = "paste"`, the clipboard holds no text, and the user right-clicks over a selection
- **THEN** nothing is sent to the program, and the selection stays

#### Scenario: A program that uses the mouse
- **WHEN** `right_click = "paste"`, htop reports the mouse, and the user right-clicks over a selection
- **THEN** htop receives the right press, and nothing is pasted or cleared; shift-right-click instead clears the selection and pastes

### Requirement: Pointer shape sequences
A terminal SHALL recognise `ESC ] 22 ; <body> ST`, ended by BEL or ST, however the output is split into reads. The body is an optional first character and a comma-separated list of names. With `=` or no first character, each name SHALL set the top of the stack in turn (pushing onto an empty stack); an empty name, as in an empty body, sets Brindle's own pointer. With `>`, each name SHALL be pushed in turn. With `<`, the top SHALL be popped (if any) and the names ignored.

#### Scenario: Push and pop
- **WHEN** a program prints `ESC ] 22 ; >pointer ESC \`, then `ESC ] 22 ; >wait,progress,default ESC \`, then `ESC ] 22 ; < ESC \`
- **THEN** the terminal's pointer shape is `pointer`

#### Scenario: Several names pushed at once
- **WHEN** a program prints `ESC ] 22 ; >pointer,crosshair ESC \`, then `ESC ] 22 ; < ESC \`
- **THEN** the terminal's pointer shape is `pointer`

#### Scenario: Several names set at once
- **WHEN** a program prints `ESC ] 22 ; pointer,crosshair ESC \`
- **THEN** the terminal's pointer shape is `crosshair`, and one pop leaves Brindle's own

#### Scenario: Reset
- **WHEN** a program pushed `crosshair` and prints `ESC ] 22 ; ESC \`
- **THEN** the pointer over the terminal is Brindle's own again

#### Scenario: Reset keeps the entries below
- **WHEN** a program pushed `pointer` and `crosshair`, prints `ESC ] 22 ; ESC \`, and then `ESC ] 22 ; < ESC \`
- **THEN** the terminal's pointer shape is `pointer`

### Requirement: Pointer shape stacks
Each terminal SHALL keep a separate stack for its primary and alternate screen, of up to 16 entries; a push onto a full stack SHALL drop the bottom entry. A sequence SHALL act on the screen active when it arrived. A full reset and the process exiting SHALL empty both. A terminal attached or reconnected to its session SHALL start with both empty.

#### Scenario: Alternate screen keeps its own
- **WHEN** a shell pushes `pointer`, a full-screen program then switches to the alternate screen and pushes `crosshair`, and then exits it
- **THEN** the pointer shape over the terminal is `pointer`

#### Scenario: Seventeen pushes
- **WHEN** a program pushes 17 shapes and then pops 16 times
- **THEN** the stack is empty and the pointer is Brindle's own

### Requirement: Supported pointer shapes
Brindle SHALL show `default`, `text`, `vertical-text`, `pointer`, `crosshair`, `grab`, `grabbing`, `not-allowed`, `no-drop`, `alias`, `copy`, `context-menu`, `ew-resize`, `ns-resize`, `e-resize`, `w-resize`, `n-resize`, `s-resize`, `nwse-resize`, `nesw-resize`, `col-resize` and `row-resize`, each as the platform pointer of that meaning. Other names are skipped, so a list falls back to the names Brindle shows, and a sequence naming none of them SHALL leave the stack as it was.

#### Scenario: Fallback list
- **WHEN** a program prints `ESC ] 22 ; zoom-in,pointer ESC \`
- **THEN** the pointer over the terminal is the pointing hand

#### Scenario: Nothing supported
- **WHEN** a program has set `crosshair` and prints `ESC ] 22 ; zoom-in ESC \`
- **THEN** the pointer over the terminal stays the crosshair

### Requirement: Pointer shape precedence
Over a terminal's grid, the pointer SHALL be the hand while a link is ctrl-hovered, the text beam while a selection is being dragged, and otherwise the top of the active screen's stack. With an empty stack, or Brindle's own on top, it SHALL be Brindle's own: the arrow while the program reports the mouse, the text beam otherwise. The program's shape SHALL NOT apply outside the grid.

#### Scenario: Link over a program shape
- **WHEN** a program has set `crosshair` and the user holds ctrl over a link in that terminal
- **THEN** the pointer is the pointing hand, and the crosshair returns when ctrl is released

### Requirement: Pointer shape queries
A body starting with `?` SHALL be a query, answered on that terminal's PTY as `ESC ] 22 ; <reply> ESC \`, with one comma-separated answer per name: for a shape name `1` or `0`, whether Brindle shows it; for `__current__` the top of the active screen's stack, or `0` when the stack is empty or Brindle's own is on top; for `__default__` `text`, and for `__grabbed__` `default`.

#### Scenario: Support query
- **WHEN** a program prints `ESC ] 22 ; ?pointer,crosshair,no-such-name,wait ESC \`
- **THEN** it reads `ESC ] 22 ; 1,1,0,0 ESC \`

#### Scenario: Current
- **WHEN** a program pushed `grab` and prints `ESC ] 22 ; ?__current__ ESC \`
- **THEN** it reads `ESC ] 22 ; grab ESC \`

#### Scenario: Mixed query on an empty stack
- **WHEN** a program that set no shape prints `ESC ] 22 ; ?__current__,pointer,__default__ ESC \`
- **THEN** it reads `ESC ] 22 ; 0,1,text ESC \`

### Requirement: Clipboard shared with other applications
Every copy Brindle makes (the copy keys, `copy_on_select`, Copy Link, the Copy Last commands and OSC 52) SHALL write the system clipboard, readable by other applications while Brindle runs, and paste SHALL read the plain text another application put there. A clipboard holding no text SHALL paste nothing. On Linux the primary selection SHALL be the desktop's, shared the same way both ways.

#### Scenario: Copy to another application
- **WHEN** the user selects `hello` in a tab and presses ctrl-shift-c, then pastes in a text editor
- **THEN** the editor receives `hello`

#### Scenario: Paste from another application
- **WHEN** the user copies `echo from-editor` in a text editor, then presses ctrl-shift-v in a tab at a shell prompt
- **THEN** the shell's line reads `echo from-editor`, not yet run

#### Scenario: Rich text pastes as plain text
- **WHEN** the user copies a bold link from a web page, then pastes in a tab
- **THEN** the tab receives the link's visible text, with no markup

#### Scenario: Image on the clipboard
- **WHEN** the clipboard holds only an image, and the user pastes in a tab
- **THEN** nothing is sent to the program

#### Scenario: OSC 52 reaches other applications
- **WHEN** a program prints `ESC ] 52 ; c ; aGk= BEL`, and the user then pastes in a text editor
- **THEN** the editor receives `hi`

#### Scenario: Primary selection from another application on Linux
- **WHEN** on Linux the user selects `abc` in a text editor and middle-clicks in a tab
- **THEN** the tab receives `abc`

#### Scenario: A copy outlives its tab
- **WHEN** the user copies text in a tab, closes that tab, and pastes in another application
- **THEN** the application receives the copied text

### Requirement: Copied line ends
Text Brindle copies from the grid SHALL join its lines with the platform's line end: `\r\n` on Windows, `\n` elsewhere. A line the program wrapped SHALL be copied as one line. Trailing blanks of a row SHALL NOT be copied. Text a program sets through OSC 52 SHALL be written as the program sent it.

#### Scenario: Two lines on Windows
- **WHEN** on Windows the user selects two printed lines `one` and `two` and copies them, then pastes in Notepad
- **THEN** the clipboard holds `one\r\ntwo`, and Notepad shows two lines

#### Scenario: Wrapped line
- **WHEN** a program prints a 100-character line in an 80-column tab, and the user triple-clicks it and copies
- **THEN** the clipboard holds the 100 characters with no line end inside

#### Scenario: Paste with Windows line ends
- **WHEN** the clipboard holds `a\r\nb` and bracketed paste is off
- **THEN** the program receives `a\rb`

### Requirement: Mouse clipboard feedback
A copy or paste made with the mouse SHALL show a small label at the pointer for about one second, then fade out: "Copied" when finishing a selection copies it to the clipboard (`copy_on_select`), "Pasted" when a right-click pastes, and "Nothing to paste" when a right-click finds no text on the clipboard. The label SHALL NOT take focus, catch the pointer or move the grid. Key and palette copies and pastes SHALL show none.

#### Scenario: Copy on select
- **WHEN** `copy_on_select = true` and the user drags over text and releases
- **THEN** "Copied" shows beside the pointer and is gone about a second later

#### Scenario: Right-click paste
- **WHEN** `right_click = "paste"`, the clipboard holds text, and the user right-clicks in a shell's terminal
- **THEN** the text is pasted and "Pasted" shows beside the pointer

#### Scenario: Primary only
- **WHEN** `copy_on_select = false` and the user finishes a selection
- **THEN** no label shows, since the clipboard didn't change

#### Scenario: Keys show nothing
- **WHEN** the user presses ctrl-shift-c over a selection, or ctrl-shift-v
- **THEN** no label shows

#### Scenario: Clicks pass through
- **WHEN** "Copied" is showing and the user clicks where it is drawn
- **THEN** the click reaches the grid as if no label were there

### Requirement: A start waits while the Windows environment can't be read
When Windows can't build the base environment for a local start, the start SHALL spawn nothing and SHALL wait, as a start waits for a secrets unlock (see `secrets`): its tab, split or zone SHALL show an overlay that says the user's current environment variables couldn't be read, with the reason Windows gave, and offers Check again. Check again SHALL read the base again. When a read succeeds, every start waiting for it, in every window, SHALL go on. When it fails again, the starts SHALL keep waiting and the overlay SHALL show the new reason. A restored tab SHALL wait in the same way. A start SHALL NOT fall back to Brindle's own environment. A start waiting for a secrets unlock as well SHALL show the secrets overlay first, and the environment overlay once secrets no longer hold it back.

#### Scenario: The environment can't be read
- **WHEN** on Windows the base environment can't be built, and the user opens a tab
- **THEN** no program starts in the tab, and the tab shows an overlay naming the reason, with Check again

#### Scenario: Check again after the read works
- **WHEN** two tabs in two windows wait because the base environment couldn't be read, the read now works, and the user presses Check again in one of them
- **THEN** both tabs' programs start, with the base environment as it is now

#### Scenario: Check again while the read still fails
- **WHEN** a tab waits because the base environment couldn't be read, and the user presses Check again while it still can't be read
- **THEN** no program starts, and the overlay shows the reason from the new read

#### Scenario: Never Brindle's own environment
- **WHEN** on Windows the base environment can't be built and Brindle was launched with `FOO=1`
- **THEN** no program is started with `FOO=1` from Brindle's environment
