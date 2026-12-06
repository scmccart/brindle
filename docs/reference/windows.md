# Windows: building, testing and pitfalls

The Windows port (OpenSpec change `port-to-windows`) builds on `x86_64-pc-windows-msvc` with the MSVC toolchain and the Windows 11 SDK.

## Building

- The same `cargo build`, `cargo build --release` and `cargo test --workspace` commands work in PowerShell or Git Bash. The release build needs the SDK's `fxc.exe`: on `PATH`, in SDK 10.0.26100.0, or named by `GPUI_FXC_PATH`.
- Platform code is behind `cfg`: `target_os = "linux"` for D-Bus, Wayland and X11 captures, `unix` for `libc`, `windows` for the `windows` crate. `src/win.rs` holds small Windows helpers. Process info is in `terminal/process.rs` (the seam `port-to-macos` uses), and the primary selection is in `src/primary.rs`. Which modules may hold a platform `cfg` is `ports R4` in `docs/architecture/ports-and-adapters.md`.
- `.gitattributes` keeps every text file LF, because `include_str!` embeds assets and shell scripts.
- The Windows icons (`assets/windows/brindle.ico` and `brindle-256.png`, for toasts) are rendered from `assets/brindle.svg` by `scripts/render-icons.sh` and committed; re-run it after changing the SVG.

## Testing on Windows

- On Windows `BRINDLE_E2E=1 cargo test --test e2e` lists only the Windows cases (`tests/e2e/cases/win.rs`: the ConPTY host and fallback, passthrough, glyph widths, closing mid-output, titles, PowerShell integration, the caption hit-test, a background tab's menu, an elevated and an unelevated instance at once, and the `windows-agent-*` cases: a turn and the close confirmation (`agent.rs`'s own cases), the completion list of slash commands (`agent_options.rs`'s `command_completion`, which only Windows registers), an `@` word's files attached as a link (`attach.rs`'s `agent-file-mention`), an agent split of a PowerShell zone by its key (`windows-agent-split`, `mixed.rs`'s `agent_beside_shell`, which only Windows registers), a batch file's `cmd /c` hint, a PNG attached by `--attach-file` and sent as image content (`windows-agent-image-attach`, `images.rs`'s `attach`, which only Windows registers), a tool call's diff and its permission detail (`windows-agent-tool-diff`, `agent.rs`'s `permission_detail`, which only Windows registers), an exited agent continued by resume in its holder's pipe session, an agent login chosen, cancelled and chosen again, a `cmd /c` profile's terminal login method withheld, a terminal login program's exit status through ConPTY (0 starting the agent again, 1 showing the methods), a PowerShell command's output and a drive-letter link attached to a prompt (`windows-agent-attach`), an agent's Markdown plan opened by its action and removed (`windows-agent-plan`, `agent_plans.rs`'s `markdown`, which only Windows registers), and `-p -` from a file, from cmd's `<` and with no standard input handle at all, which `winproc::start_without_stdin` gives through `CreateProcessW`) plus the fonts cases (`settings-fonts`, `ui-font-config`, from `cases/fonts.rs`), the link cases that print through either shell (`links-opener-fails` and `links-notice-expires`, from `cases/links.rs`), the `local-server-*` cases that apply to Windows and the `remote-*` cases, which skip unless `BRINDLE_REMOTE_AGENT` names a Linux helper or one is beside the binary (an unpacked zip's), and `tests/perf` runs only its self-test.
- Each Windows case that opens a window gets a private server directory (`target/tmp/e2e/<case>/server`) and needs `brindle-remote.exe` beside the binary (or `BRINDLE_SERVER_HELPER`), not older than its sources, or, beside a `BRINDLE_E2E_BIN` outside this build such as an unpacked zip's, of the binary's release; `windows-e2e` on CI builds the helper, and with it the fake ACP agent, first.
- **Linux checks from a Windows machine:** push the branch, then ask the coding-agent session on the Linux machine (reached remotely) to fetch it and run `cargo test --locked`, `cargo build --release --locked` and `scripts/with-xvfb env BRINDLE_E2E=1 cargo test --test e2e`. Its user approves each run. The Linux CI jobs run the same commands on every push.
- GUI runs on a Windows desktop (any Brindle window, `--dump-screen-after` included) steal focus as on Linux `:0`, so ask first. There is no `scripts/with-xvfb` equivalent on Windows.

## Pitfalls found on the way

- `--send` turns `\t`, `\e`, `\r` and `\n` into controls, so Windows paths in steps use `/`.
- `brindle.exe` is a GUI program: PowerShell doesn't wait for it unless its output is piped, or it is run with `Start-Process -Wait` (which waits for the whole process tree, a server Brindle started included; wait on the `-PassThru` process with `WaitForExit()` instead).
- Elevated PowerShell (as on CI) sets its own console title.
- GPUI answers `WM_NCHITTEST` for the last mouse position, so probes send a `WM_MOUSEMOVE` to the window first. That is a message, not input.
- Windows acts on a caption press (drag, double-click, the caption buttons) only when GPUI leaves it unhandled, and GPUI's focus transfer counts as handling it. So the tab strip occludes the focusable workspace, and the caption buttons have no handlers there.
- The shell reads no icon through a symlink, such as WinGet's `Links\brindle.exe`, so the shortcut's icon location is the resolved exe.
- Test processes aren't DPI-aware, so Windows scales down the window rectangles they read. Probes call `SetThreadDpiAwarenessContext(PER_MONITOR_AWARE_V2)` first to work in Brindle's physical pixels.
- Pure helpers that read Windows paths and are tested on Linux can't use `Path` (it splits only on `/` there); see the agent's `conpty::cmdline::program_stem`.
- Commit subjects must start lowercase, so not with "Windows" or "PowerShell".
- Every GPUI main-thread wake is a posted message, and Windows hands out `WM_PAINT` and `WM_QUIT` only when none is waiting, so a task that wakes without pause freezes the window (no paint, no quit). The event loops are paced for this (`zone_feed/pace.rs`).
- cmd retitles the console for every command it runs, so a loop in cmd sends a title per iteration.
- GPUI destroys a dropped window in a task, which never runs once the message loop has ended, so on a quit the window's platform state outlives `App::shutdown`, and with it the input handler holding the focused `TerminalView` (and its `Terminal`): their drops never run. What a quit must do is done explicitly (`Workspace::quit`), not in a `Drop` (`process R16`).
