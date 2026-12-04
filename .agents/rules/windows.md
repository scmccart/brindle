---
paths:
  - "src/win.rs"
  - "src/notify/toast.rs"
  - "src/server/client/windows.rs"
  - "remote-protocol/src/win.rs"
  - "remote-agent/src/conpty/**"
  - "remote-agent/src/server/platform/windows/**"
  - "tests/e2e/cases/win.rs"
  - "tests/common/winproc.rs"
  - "scripts/*.ps1"
  - "assets/windows/**"
trigger: glob
globs: "src/win.rs, src/notify/toast.rs, src/server/client/windows.rs, remote-protocol/src/win.rs, remote-agent/src/conpty/**, remote-agent/src/server/platform/windows/**, tests/e2e/cases/win.rs, tests/common/winproc.rs, scripts/*.ps1, assets/windows/**"
description: "Rules for Windows-only code, the Windows e2e cases and the PowerShell scripts."
---
# Windows code, cases and scripts

You are editing Windows-only code, a Windows e2e case or a PowerShell script. Read `docs/reference/windows.md` first: it has the build requirements, which e2e cases run on Windows and what they need, and the pitfalls found on the way. Add a new pitfall there when you find one.

- Platform `cfg`s stay in the seam that owns the concern (`ports R4`); what a seam decides goes in an ungated pure module beside it, tested on Linux too (`ports R7`, `fcis R7`). Such helpers never use `Path` on a Windows path: on Linux it splits only on `/`.
- Every GPUI main-thread wake is a posted message, and Windows hands out `WM_PAINT` and `WM_QUIT` only when none is waiting, so a loop that wakes the UI thread is paced (`zone_feed/pace.rs`).
- What a quit must do is done in `Workspace::quit`, never in a `Drop`: on Windows a dropped window's state outlives `App::shutdown` (`process R16`).
- Probes in Windows cases send messages, never input: a `WM_MOUSEMOVE` before a `WM_NCHITTEST`, and `SetThreadDpiAwarenessContext(PER_MONITOR_AWARE_V2)` before reading window rectangles.
- `brindle.exe` is a GUI program: a script or case waits on its process (`-PassThru` and `WaitForExit()`), not with `Start-Process -Wait`, which also waits for the server Brindle started.
- GUI runs on a Windows desktop steal focus: ask first. There is no `scripts/with-xvfb` on Windows.

Enforced by: `tests/architecture.rs` (`platform_cfgs_stay_in_their_seams`, `the_neutral_code_is_never_gated`), `build-windows.yml`'s clippy and tests, and the Windows e2e jobs (`docs/reference/ci.md`).
