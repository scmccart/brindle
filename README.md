# Brindle

[![CI](https://github.com/scmccart/brindle/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/scmccart/brindle/actions/workflows/ci.yml)

A GPU-accelerated terminal emulator for Linux and Windows 11, written in Rust
on [GPUI](https://crates.io/crates/gpui), the toolkit Zed is built with.
Terminal emulation comes from `alacritty_terminal`; rendering goes through
GPUI's wgpu renderer on Linux (Vulkan, or OpenGL ES where no Vulkan device is
available) and its Direct3D 11 renderer on Windows.

- **Tabs** in a client-side-decorated title bar: drag to reorder, middle-click to close.
  A new tab starts in the active tab's directory: on Linux the foreground
  program's, on Windows the one its shell last reported (see
  [Shell integration](#shell-integration)).
- **Zones**: split any tab into a binary tree of zones, with a terminal
  (ctrl-shift-e right, ctrl-shift-o down) or an agent (ctrl-shift-alt-e,
  ctrl-shift-alt-o) beside the active one, or any profile you choose; one tab
  can hold terminals and agents, local and remote, each zone a card in its own
  profile's colours with a header bar and controls once the tab has two or
  more. Move between them with alt-arrows (the active zone gets a focus ring
  when you move by keyboard), and close a zone with ctrl-shift-x.
- **Profiles**: command, args, working directory, environment, theme and font size per
  profile, editable in the settings dialog.
- **Secrets**: API keys and tokens kept in the operating system's store (the Secret
  Service on Linux, Windows Hello and Credential Manager on Windows), mapped to
  environment variables per profile, remote or globally, and never written to a
  file. See [Secrets](#secrets).
- **Agent tabs**: a profile with `type = "agent"` runs an ACP (Agent Client
  Protocol) agent in the terminal server and shows its conversation in a zone:
  prompts, a queued prompt, tool calls, permission requests and thoughts, kept
  across quits like a terminal's session. See [Agent tabs](#agent-tabs).
- **Shell integration** (OSC 133, and VS Code's OSC 633): jump between prompts, select or
  copy the last command's output or command line, and see failed commands marked in the
  gutter.
- **Desktop notifications** from OSC 9, OSC 777, kitty's OSC 99 and bells in tabs
  you can't see; clicking one takes you to its tab. OSC 99 notifications can be
  updated, closed, given buttons and silenced, and report clicks back.
- **Progress bars** from ConEmu's OSC 9;4 (cargo, winget): a thin bar along the
  bottom of the tab, and of each zone's header in a split tab.
- **Context badges** from systemd's OSC 3008 (`run0`, containers, VMs, remote
  logins): a yellow warning icon on a tab while it runs as root. On Windows the
  same icon marks a tab whose program runs elevated (labelled Administrator).
- **Pointer shapes** from OSC 22, with kitty's stack and queries: a resize
  pointer over an editor's split border, a hand over a button.
- **Themes**: five built in, plus your own. The settings (ctrl-shift-,) open in a tab of their own and
  preview themes live on your open tabs and has an editor for custom themes.
- **Fonts**: the terminal font's family, size and line height, and the family of
  the tab strip, dialogs and menus, picked from your installed fonts in the
  settings with a live preview.

## Remote hosts and containers

Profiles can run on a Linux host over SSH or inside an existing Docker/Podman
container. Brindle keeps drawing the terminal locally, and the programs run in
the endpoint's own terminal server (see [Terminal server](#terminal-server)),
which Brindle reaches through `brindle-remote relay`, one connection per
endpoint for all its tabs. The `brindle-remote` helper is copied to a
versioned cache on first connection (user-only on an SSH host) and reused
while its build matches. Output remains the terminal's original byte stream,
so OSC 7 directories, OSC 9/777/99 notifications, OSC 7501 program status, OSC 9;4
progress, OSC 3008 contexts, OSC 22 pointer shapes, clipboard/color replies and
shell-integration marks work as in a local tab.
A split that runs the split zone's own profile stays on the same endpoint and
inherits its remote directory; one that runs another profile runs where that
profile says, so a tab can hold a local shell beside a shell on a host, and a
directory never crosses from one host to another.

A remote is a named `[remotes.<name>]` table, and a profile runs on it by
naming it with `remote = "<name>"`. Several profiles can name one remote, so
its host, user and port are written once. SSH uses your normal OpenSSH
configuration, agent and host aliases:

```toml
[remotes.A8]
type = "ssh"
host = "A8"

[remotes.A8-dev]
type = "ssh"
host = "A8"
user = "dev"
port = 22

[[profiles]]
name = "A8"
remote = "A8"

[[profiles]]
name = "A8 dev"
remote = "A8-dev"
```

`identity_file` and `ssh_args` are optional SSH fields. Brindle never stores
credentials and leaves host-key verification to OpenSSH. A remote's name may
use letters, digits, `-`, `_` and `.`.

#### Where a remote tab starts

A new tab, a restored tab that has no recorded directory, a split onto the
remote, and an agent all start in a directory, never in the terminal server's
own (`/`). The first of these that applies wins:

1. a directory asked for (`brindle terminal -d`, a restored tab's recorded one,
   or one chosen in the directory palette: see "Asking for a directory");
2. the active zone's directory, when it runs on the same host and the profile
   sets no `cwd` (a split of that zone follows it even so, as above);
3. the profile's `cwd`;
4. the remote's `cwd`, an optional key of its `[remotes.<name>]` table (the
   settings dialog's "Default directory"), which must be absolute (`/srv/app`)
   or start with `~` (`~/src`), else the config line reports it and it reads as
   unset;
5. the home directory on the host (`~`, which the host expands).

The remote's `cwd` is a default, not a pin: it never stops a tab following
the active zone, and it is not part of the remote's identity, so changing it
keeps the connection and the restored tabs. On this machine a directory that
has gone (a profile's `cwd` that was removed) starts the program in your home
directory. A directory chosen in the directory palette is never swapped so:
when it isn't a directory on the host by the time the tab starts, the tab says
"`<dir>` isn't a directory on NAME" (the remote's name, or "this machine") and
starts nothing.

```toml
[remotes.build]
type = "ssh"
host = "builder"
cwd = "/srv/app"
```

For an already-running container:

```toml
[remotes.devbox]
type = "container"
container = "my-devbox"

[remotes.devbox-podman]
type = "container"
engine = "podman"
container = "my-devbox"
user = "1000"

[[profiles]]
name = "dev container"
remote = "devbox"

[[profiles]]
name = "dev container (podman)"
remote = "devbox-podman"
```

The engine defaults to `docker`. A profile that names a remote the file doesn't
define, or still has an inline `remote = { … }` table (see "Moving an inline
remote table" below), opens a tab that says so and starts nothing: it never
runs on this machine instead. Brindle keeps the helper in a root-owned
directory, `/tmp/brindle-helper-<version>-<digest>`, which every user of the
container runs it from and only root can write, and starts it with `exec -i` as
the profile user. The helper stays there for later connections of the same
build, and other builds' directories are removed. If something that isn't
root's already has that name, Brindle runs nothing from it, leaves it alone and
says so in the tab. It does not create or start containers.

Official Windows archives include the static x86-64 Linux helper beside
`brindle.exe`, and so does `scripts/install.ps1` (see "On Windows" below).
For a Windows source build, `scripts/run-throwaway.ps1` builds that helper in
Docker (through `scripts/linux-helper.ps1`, which `install.ps1` shares) when
it is missing, older than its sources or not the binary's release, and points
Brindle at it for the run. To build it by hand instead, build it in Docker
and point Brindle at it:

```powershell
docker run --rm -v "${PWD}:/src" -w /src rust:1.100.0 sh -c `
  "apt-get update -qq && apt-get install -y -qq musl-tools && rustup target add x86_64-unknown-linux-musl && cargo build --locked --release -p brindle-remote-agent --target x86_64-unknown-linux-musl"
$env:BRINDLE_REMOTE_AGENT = "$PWD/target/x86_64-unknown-linux-musl/release/brindle-remote"
```

### A remote's name is its identity

Everything Brindle records about a remote is recorded under its name: the
remote each restored tab and zone ran on, the recent directories of agents
started there, the options remembered for its agents, its connection and the
group its sessions are listed under. Change a remote's host, user or port
under the same name and all of that carries on to the new target (tabs that
are open stay on the target they opened on until they are closed). Two
names for one host are two connections.

Renaming a remote therefore leaves that record behind: restored tabs don't
reattach by it, and the recent directories and remembered options of the old
name start empty under the new one (usage totals are kept: the host's ledger
is kept by profile). The settings dialog warns before it renames one and
rewrites the `remote` of every profile that names it; renaming by hand in
`config.toml` has the same effect without the warning.

#### Moving an inline remote table

Earlier builds took the remote as an inline table on each profile. That form
is no longer read: the file still loads, the profile is reported as a config
finding, and its launches are refused in the tab until it names a remote.
Brindle never rewrites `config.toml` by itself, so move each table by hand.
Before:

```toml
[[profiles]]
name = "A8 shell"
remote = { type = "ssh", host = "A8", user = "ubuntu", connect_at_launch = true, attachments_dir = "/data/brindle" }
```

After (the same keys move to a named table, and the profile names it;
profiles that had the same table name the same remote):

```toml
[remotes.A8]
type = "ssh"
host = "A8"
user = "ubuntu"
connect_at_launch = true
attachments_dir = "/data/brindle"

[[profiles]]
name = "A8 shell"
remote = "A8"
```

Because the name is now what is recorded, the first launch after the move
doesn't reattach remote tabs from the earlier record (their sessions stay
detached on the host, reachable from "Attach Session…"), and recent remote
directories and remembered remote agent options start empty, once.

### Remote tabs persist

Remote tabs follow the same rules as local ones. Closing a zone or a tab ends
its program on the host. Quitting Brindle, a crash or a dropped network leaves
it running in the host's terminal server, detached, and the next launch
attaches it again with its screen: a restored remote zone takes back its own
session, once Brindle has connected to its host. A tab opened with
`brindle terminal -e` ends at quit, as a local one does. `brindle-remote list` on the host shows
the sessions.

Brindle notices a connection that has gone silent within about half a minute.
The host's tabs then say it was lost, and Brindle reconnects, pausing up to
30 s between tries for as long as a tab uses the host. Each tab gets its screen
back with its program still running (the same pid), and what you typed
meanwhile is sent once it is back. A session the host no longer has (ended
there with `brindle-remote kill`, say) shows the red "session lost" line, and
its tab stays open.

A host is normally connected when its first tab opens, and the connection
ends a few seconds after its last tab closes. To connect at every launch
instead, set `connect_at_launch = true` in the remote's table (it is the
"Connect at launch" switch in the settings dialog's Remotes editor, for SSH
and container targets alike):

```toml
[remotes.builder]
type = "ssh"
host = "builder"
connect_at_launch = true

[remotes.devbox-eager]
type = "container"
container = "my-devbox"
connect_at_launch = true

[[profiles]]
name = "build host"
remote = "builder"

[[profiles]]
name = "dev container (eager)"
remote = "devbox-eager"
```

Brindle then connects in the background and keeps the connection while it
runs, so the host's detached sessions open as tabs soon after the window
does, without opening a tab of the profile first, and whether or not a
profile names the remote. The window doesn't wait for
it. A host that can't be reached counts as offline and is retried, at most 60 s
apart. A stopped container is never started: it is offline too.

On a host that runs systemd, run `loginctl enable-linger` once, as the user
Brindle logs in as. Without lingering, the server runs inside your SSH login's
session. If the host's systemd ends a user's processes at logout
(`KillUserProcesses=yes` in `logind.conf`), closing your last login there ends
the server and every remote tab's session with it. A container's server ends
with the container.

"Attach Session…" in the command palette lists the detached sessions of every
host Brindle is connected to, under a heading for each: this machine first,
then the remote hosts in profile order, newest first within each. A host that
is still connecting, or offline, has a row that says so and does nothing when
chosen. Enter attaches a remote session in a new tab with the profile it was
started with (else the first profile of that host), and ctrl-shift-delete ends
it on its host.

### Terminal server

On Linux and Windows, every local tab runs in the terminal server, which is
`brindle-remote` in two roles. Holders (`brindle-remote hold`) own the PTYs
and are the programs' parents; the core (`brindle-remote serve`) runs an
emulator per session, so a client that attaches or reconnects gets the
screen replayed. Brindle starts them when the first local tab opens, and they
exit when nothing is left to serve. The core can be restarted or upgraded
without ending a session: a newer core takes the holders over and rebuilds
every screen, and holders of an older build drain, taking no new sessions.
Their sockets, locks and logs (`core.log`, `holder-*.log`) are in
`$BRINDLE_SERVER_DIR`, else `$XDG_RUNTIME_DIR/brindle`, else
`~/.cache/brindle/run`. A socket path must fit in 108 bytes, so keep a custom
`BRINDLE_SERVER_DIR` short. On Windows the directory is
`%LOCALAPPDATA%\brindle\run` (`run-elevated` for an elevated Brindle), or
`%BRINDLE_SERVER_DIR%`, and the roles run from a per-build copy of
`brindle-remote.exe`, so a rebuild or an upgrade never needs a running one
replaced.

The helper is therefore required, found through `BRINDLE_SERVER_HELPER`, else
on Linux `BRINDLE_REMOTE_AGENT`, else `brindle-remote-linux-x86_64` or
`brindle-remote` beside `brindle`, and on Windows `brindle-remote.exe` beside
`brindle.exe`. (On Windows `BRINDLE_REMOTE_AGENT` still names the Linux helper
for remote profiles.) Without it, a new tab says so and tries again for the
next one. The Linux release archive and `scripts/install.sh` ship it.

`brindle-remote list`, `kill`, `status` and `stop` manage the server from a
shell on both platforms, with the same `BRINDLE_SERVER_DIR`; none of them
starts one.

Closing a zone or a tab ends its programs. Quitting Brindle (ctrl-shift-q,
closing its window, a crash, or the desktop stopping it at logout) leaves
every local tab's programs running in the server, detached, and the next
launch attaches them again. A command run with `brindle terminal -e` ends at quit instead. A session
also ends when its program exits, and if Brindle's connection drops (say the
core crashes) the tabs reconnect and get their screens back; a session the
server no longer has shows a red "session lost" line and the tab stays open.

Every launch except `--no-restore` attaches the detached sessions, quietly (a
replayed bell or notification doesn't fire again): restored zones take back
their own sessions ([session restore](#session-restore)), and any others
(sessions a `--no-restore` launch left, say) open as tabs after them, oldest
first. To pick one by hand, "Attach Session…" in the command palette lists
the detached sessions, newest first, with their directory and age: enter
attaches one into a new tab, ctrl-shift-delete ends the selected one. It lists
remote hosts' sessions too, in groups ([Remote tabs persist](#remote-tabs-persist)).
`brindle --attach ID` opens session `ID` (from `brindle-remote list`) as a
tab, or a tab saying why it can't.

The server's roles run in systemd scopes of their own
(`brindle-serve-*.scope`, `brindle-hold-*.scope`, and the background
indicator's `brindle-tray-*.scope`) when there is a systemd
user manager, so logging out of a desktop that stops Brindle's app scope
doesn't take the sessions with it. When the machine runs out of memory and
the kernel kills a program in a session, that program ends alone, and the
sessions go on. `systemd-oomd` (on by default on some distributions), which
ends a whole scope when memory runs short, and a systemd before 253 can still
end all of a machine's sessions at once. `BRINDLE_NO_SCOPE=1` starts the
roles without a scope.

When a Brindle whose `brindle-remote` is newer than the running core (after a
reinstall, say) opens its first local tab, it hands the sessions over to a core
of the new build, and their programs carry on. `brindle-remote status` then
shows the old holders draining until their sessions end.

These commands manage the server of that directory, and never start one:

```sh
brindle-remote list [--json]     # id, pid, attached/detached, owned/unowned, time detached, policy, age, title, command, directory
brindle-remote kill ID           # hang one session up (kill --all for every one)
brindle-remote status [--json]   # the core's version, pid and uptime, and its holders
brindle-remote stop              # hang every session up; the core and holders exit
brindle-remote check --holder-protocols 1,2   # whether this binary can take those holders over
```

With no server running, `list` prints nothing and `status` says so. An
agent session is listed with `agent: <activity>` (`idle`, `working`,
`blocked`, `done` or `error`) in the title's place, and `--json` gives it an
`agent` object; `kill` and `stop` end it as they end a terminal, without
asking.

#### Background sessions indicator

While the server has sessions no Brindle is attached to (10 s after a quit
or a crash left them), a small Brindle icon shows in the Windows
notification area, or as a StatusNotifierItem on Linux (KDE Plasma, GNOME
with the AppIndicator extension, and other panels that host one). Its
tooltip counts the terminals and agents in the background and how many
agents wait for you, and the icon gets a dot while one does. A click opens
Brindle, which attaches them; the menu lists each session (choosing one
opens Brindle with just that one), and ends with a submenu that stops the
server ("Stop Terminal Server") when every session is in the background, or
ends only the background ones otherwise. On Linux with no panel to host the
icon, a desktop notification says the same and opens Brindle when clicked.
The icon goes once nothing is in the background, and its process
(`brindle --tray`, one per server directory, started by Brindle when a local
tab opens) exits when the server has no sessions or has been gone for 15 s;
it never starts a server or keeps one running. `brindle --install-desktop`
installs the icon's symbolic glyphs, so panels recolour it; without them the
tray serves its own copy. An elevated Brindle on Windows starts none.

To turn it off:

```toml
[server]
tray = false   # default true
```

Saving the key off ends a running indicator; turning it back on starts one
at once if a local tab is open.

## Building

On Debian/Ubuntu:

```sh
sudo apt install build-essential pkg-config libxkbcommon-dev libxkbcommon-x11-dev \
  libxcb1-dev libfreetype-dev
cargo build --release
./target/release/brindle
```

Wayland, fontconfig, Vulkan and EGL are loaded at runtime (dlopen), so only their
runtime libraries are needed, and every desktop install has them.

`cargo build` also builds the `brindle-remote` helper into the same directory,
where `brindle` finds it for the [terminal server](#terminal-server).

`ui/` is `brindle-ui`, the shared component crate (see [`ui/README.md`](ui/README.md)).
Its gallery shows every component, in light and dark:

```sh
cargo run -p brindle-ui --example gallery              # opens the gallery window
cargo run -p brindle-ui --example gallery -- --check   # drives the components' spec scenarios, prints ok/FAIL/SKIP per check
```

Both open a window. `--check` exits non-zero when a check fails; its pointer
and key-release checks run on Windows and are skipped elsewhere.

`rust-toolchain.toml` pins the Rust version that CI and releases build with.
rustup installs it on the first `cargo` run in the checkout.

On Windows 11 (Windows 10 isn't supported), install the MSVC toolchain and the
Windows 11 SDK (Visual Studio Build Tools with "Desktop development with C++"),
then, in PowerShell:

```powershell
scripts/fetch-conpty.ps1
cargo build --release
.\target\release\brindle.exe
```

`scripts/fetch-conpty.ps1` downloads Microsoft's packaged ConPTY (the console
host Windows Terminal ships, MIT-licensed), checked against a pinned hash, and
the build embeds it in `brindle-remote.exe`, the terminal server's helper,
which hosts each tab with it, so what
programs write reaches the terminal unchanged: mouse modes, synchronized
updates, hyperlinks, notifications and color queries. A build made without it
warns, and its tabs fall back to the ConPTY built into Windows, which repaints
output instead of passing it through and drops mouse modes. The helper logs a
warning when it falls back. `BRINDLE_CONPTY=inbox` in a profile's environment
picks the inbox host for that session. Run the script before
`cargo install --path .` too.

GPUI's release build compiles its shaders with the SDK's `fxc.exe`, which it
looks for on `PATH` and in SDK 10.0.26100.0. With another SDK version, point
`GPUI_FXC_PATH` at it, for example
`$env:GPUI_FXC_PATH = "${env:ProgramFiles(x86)}\Windows Kits\10\bin\<version>\x64\fxc.exe"`.

`Cargo.lock` starts from the gpui repository's v0.3.0 lockfile; keep its
transitive versions, and add a dependency with `cargo update -p` for it alone.

## Testing

```sh
cargo test                                      # unit tests; no display needed
BRINDLE_E2E=1 cargo test --test e2e             # end-to-end suite
BRINDLE_E2E=1 cargo test --test e2e -- titles   # only cases whose names contain "titles"
BRINDLE_E2E=1 cargo test --test e2e -- --list   # list the cases
BRINDLE_E2E=1 cargo test --test e2e -- --shard 2/3  # every 3rd case, from the 2nd
```

The end-to-end suite in `tests/e2e/` runs Brindle and checks what it shows:
screen text, window pixels and replies to color queries. It is opt-in because
it opens Brindle windows (under Xwayland, display `:0` unless
`BRINDLE_E2E_DISPLAY` says otherwise) and needs `bash` and `less`. Without `BRINDLE_E2E=1`, `cargo test` skips it.
Each case keeps its logs, screen dumps and window captures in
`target/tmp/e2e/<case>/`.

Cases that need a debug-only fault switch are skipped, with the reason, when the binary under test has none (`cargo test --release`, or `BRINDLE_E2E_BIN` naming a release build); `BRINDLE_E2E_SWITCHES_REQUIRED=1`, as CI sets, makes that a failure.

The Linux clipboard cases read and set the clipboard with `xclip`, as another program would, and skip with the reason when it is missing; `BRINDLE_E2E_CLIPBOARD_REQUIRED=1`, as CI sets, makes that a failure.

To run the suite headless, the way CI does, wrap it in `scripts/with-xvfb`
(after `sudo apt install xvfb x11-utils xclip openbox mesa-vulkan-drivers libegl1 libegl-mesa0 libgl1-mesa-dri dbus`):

```sh
BRINDLE_E2E=1 scripts/with-xvfb cargo test --test e2e
```

It starts a private X server with a window manager, renders with Mesa's
software Vulkan driver, sets a UTF-8 locale and gives the run its own session
bus, so nothing opens on the desktop.

CI (`.github/workflows/ci.yml`) checks the new commits' messages, and runs the
unit tests, a release build, and the end-to-end suite that way on Ubuntu
26.04, for pushes to `main` and every pull request. One job builds the
suite and what it runs, and `scripts/e2e-bundle` packs that build as an
artifact. The suite is split into 3 shards that run as separate jobs, each
from that one build. A failed shard uploads its `target/tmp/e2e/` as an
artifact, and `cargo test --test e2e -- --shard K/3` reruns it locally.
A Windows job runs the
release build, the unit tests and the harness self-tests on `windows-latest`.

### Performance

```sh
cargo build --release                               # the suite times the release build
BRINDLE_PERF=1 cargo test --test perf               # every case (opens windows)
BRINDLE_PERF=1 cargo test --test perf -- latency    # only cases matching "latency"
BRINDLE_PERF=1 cargo test --test perf -- --list     # list the cases
BRINDLE_PERF_BASELINE=target/tmp/perf/latest BRINDLE_PERF=1 cargo test --test perf
                                                    # show changes against the last run
```

The performance suite in `tests/perf/` measures two things in a local shell tab,
and one in an agent zone:

- **Throughput:** how fast Brindle drains output, measured with
  [vtebench](https://github.com/alacritty/vtebench), the same method other
  terminals publish numbers with. On first use the suite clones a pinned commit
  into `target/perf-tools/vtebench` and builds it there, which needs network
  access. Set `BRINDLE_PERF_VTEBENCH` to use your own checkout instead.
- **Keystroke latency:** `brindle --latency-bench N` types N keystrokes through
  GPUI's own key handling (no synthetic OS input), then prints percentiles for
  three stages, each measured from when Brindle received the key:
  - `output`: the program's echo arrived;
  - `paint`: the terminal painted it;
  - `frame`: the next frame began.

  This is not key-to-photon latency: GPU, compositor and display time are not
  included. `brindle --latency-log FILE` records the same timings for real
  typing, as JSON lines, and prints a summary on exit.
- **Markdown streaming** (`agent-markdown-stream`): the time an agent zone
  takes to show a 64 KiB Markdown reply, from when a test agent starts
  answering until Brindle sees the reply's last line and quits, streamed in 32-byte chunks and again in one, and the
  difference. It needs the test agent `brindle-fake-acp-agent`, which
  `cargo build --release` builds beside Brindle.
- **Long conversation attach** (`agent-attach-long`): the time from a launch
  to its restored agent tab showing the end of a conversation of about
  15 MiB, which it attaches again and pages, until Brindle quits on it. It
  needs the same test agent.
- **Tool output streaming** (`agent-tool-output`): the time an agent zone
  takes to show the end of a command's 1 MiB output in its tool call's open
  row, streamed in 4 KiB pieces and again in one, and the difference. It
  needs the same test agent.

The suite reports numbers and never fails on them. Run it on an idle machine and
compare runs made on the same machine. Each run is kept in
`target/tmp/perf/<UTC time>/` (`latest` points at the newest) with a
`summary.toml`, and the CPU governor and display are recorded with it.
`BRINDLE_PERF_SAMPLES` changes the keystrokes per latency case (500),
`BRINDLE_PERF_BIN` the binary, and `BRINDLE_PERF_DISPLAY` the X display (`:0`).

## Commit messages

Commits follow [Conventional Commits](https://www.conventionalcommits.org/):
`type(scope): subject`, with a lower-case scope, a subject that starts
lowercase (acronyms such as README are fine), and `!` after the scope for a
breaking change, as in `feat(settings)!: rename a config key`. Merges keep their
`Merge …` subjects.

[commitlint](https://commitlint.js.org/) checks them, with the rules in
`commitlint.config.mjs`. It needs Node 22.12 or later:

```sh
git config core.hooksPath scripts/hooks   # once per clone: check each new commit
scripts/lint-commits                      # check the commits not on origin/main
```

## Installing

On Linux x86-64, one command installs the latest release as you: `brindle`
and its remote helper in `~/.local/bin`, with the launcher entry and icon. It
works with `sh` or `bash`, checks the download against the release's
`SHA256SUMS` before installing anything, says so when `brindle` can't run on
the system (it needs the glibc and libraries named below), and uses `sudo`
only to write a `PREFIX` you can't:

```sh
curl -fsSL https://github.com/scmccart/brindle/releases/latest/download/install.sh | sh
```

Run it again to update; a Brindle that is already running keeps its old build
until it quits. `BRINDLE_VERSION` picks another release and `PREFIX` another
directory, and `--uninstall` removes it all again, keeping your config in
`~/.config/brindle`:

```sh
curl -fsSL https://github.com/scmccart/brindle/releases/latest/download/install.sh | env BRINDLE_VERSION=0.4.0 sh
curl -fsSL https://github.com/scmccart/brindle/releases/latest/download/install.sh | env PREFIX=/usr/local sh
curl -fsSL https://github.com/scmccart/brindle/releases/latest/download/install.sh | sh -s -- --uninstall
```

The one-command installers (`install.sh` here, `install.ps1` on Windows) come
with the releases after 0.3.0. Each release's copy installs that release
unless told another, and its `SHA256SUMS` lists them. That checksum catches a
corrupt download, not a compromised release; for provenance, check the
attestation as below. `BRINDLE_DOWNLOAD_BASE` points either script at a
directory of built assets instead (`file:///DIR`), which is how CI tests them.
The scripts are `scripts/get.sh` and `scripts/get.ps1` in a checkout.

To install by hand instead: each
[GitHub release](https://github.com/scmccart/brindle/releases) has a Linux
x86-64 archive, `brindle-<version>-x86_64-unknown-linux-gnu.tar.gz`, holding
`brindle`, the static remote helper `brindle-remote-linux-x86_64` and the
licences, plus a `SHA256SUMS` file. It's built on Ubuntu 26.04, so it needs a
glibc at least that new, along with the runtime libraries of the build
dependencies above (xkbcommon, xcb, FreeType), which desktop installs have.
Keep the helper beside `brindle`, where local tabs (the terminal server) and
remote profiles look for it:

```sh
sha256sum -c --ignore-missing SHA256SUMS
tar -xzf brindle-<version>-x86_64-unknown-linux-gnu.tar.gz
install -Dm755 -t ~/.local/bin brindle-<version>-x86_64-unknown-linux-gnu/brindle \
  brindle-<version>-x86_64-unknown-linux-gnu/brindle-remote-linux-x86_64
~/.local/bin/brindle --install-desktop   # launcher entry, icon and the tray's glyphs
```

To update, install the new release's files the same way.

Each release's archives, and the binaries in them (`brindle`,
`brindle-remote-linux-x86_64`, `brindle.exe`, `brindle-remote.exe`), carry a
[build provenance attestation](https://docs.github.com/en/actions/security-guides/using-artifact-attestations-to-establish-provenance-for-builds)
from the release workflow. With the GitHub CLI, check a download, or a binary
you unpacked from one, before running it:

```sh
gh attestation verify brindle-<version>-x86_64-unknown-linux-gnu.tar.gz -R scmccart/brindle
gh attestation verify ~/.local/bin/brindle -R scmccart/brindle
```

From a checkout, after installing the build dependencies above:

```sh
scripts/install.sh                     # binary to ~/.local/bin, plus launcher entry and icon
PREFIX=/usr/local scripts/install.sh   # system-wide; builds as you, uses sudo only to copy
```

The script always installs under `$PREFIX/share`, even if `XDG_DATA_HOME` is
set; `brindle --install-desktop` on its own follows `XDG_DATA_HOME`. To update,
re-run the script. A Brindle that is already running keeps running the
old build until it quits; launching it again only raises it.

With cargo, the binary registers itself:

```sh
cargo install --locked --path .
brindle --install-desktop
```

The launcher entry runs the binary by its absolute path, so it works even when
`~/.cargo/bin` isn't on the desktop session's `PATH`. After moving or upgrading
the binary, run `brindle --install-desktop` again so the entry stays current.

The icon follows your global theme: its tile takes the theme's background and
its coat the accent, and the default theme (brindle-dark) keeps the shipped
icon. `brindle --install-desktop` writes the config theme's icon, and a running
Brindle rewrites an installed icon when the config's theme changes (a theme
only previewed in the settings dialog stays out of it). Into a `--prefix`
(`scripts/install.sh`'s system-wide installs) it writes the shipped icon, which
the running Brindle leaves alone. On Windows a window's taskbar button and
Alt-Tab follow a preview too; the Start Menu shortcut points at an icon file
in Brindle's state directory, except for an elevated install, which keeps the
executable's icon. A taskbar pin made before this release keeps the shipped
icon until you pin Brindle again from its shortcut.

To uninstall, quit Brindle and run the script the install left behind, which
finds its own `PREFIX`:

```sh
sh ~/.local/share/brindle/uninstall.sh
```

In a checkout, `scripts/uninstall.sh` (with the same `PREFIX`) does the same,
as does the one-command installer's `--uninstall`, also for releases up to
0.4.0, which came without the script. All three stop your terminal server
first. If it has sessions they ask before ending them: `--force` doesn't ask,
and `--keep-server` leaves the server and its sessions running. The server is
per user, so this includes sessions another Brindle install of yours started,
and not those of other users of a system-wide install. Run it from a terminal
other than Brindle.

After `cargo install`, run `brindle --uninstall-desktop` and then
`cargo uninstall brindle`. Your config in `~/.config/brindle` is kept either
way.

### On Windows

In PowerShell 5.1 or 7, one command installs the latest release for you,
without elevation: `brindle.exe`, the terminal server's helper
`brindle-remote.exe` and the Linux remote helper in
`%LOCALAPPDATA%\Programs\brindle`, that directory on your user `PATH`, and a
Start Menu shortcut. It checks the zip against the release's `SHA256SUMS`
before installing anything, and reports a failure as an error, leaving your
PowerShell open:

```powershell
irm https://github.com/scmccart/brindle/releases/latest/download/install.ps1 | iex
```

Run it again to update, even while Brindle runs: the running Brindle keeps its
old build until it quits, and the next launch reattaches its sessions through
the new version's terminal server. `iex` can't pass parameters, so the script
reads `$env:BRINDLE_VERSION` (another release), `$env:BRINDLE_PREFIX` (another
directory) and `$env:BRINDLE_UNINSTALL` (remove it all again, keeping your
config and session state). The variables stay set in that PowerShell, so the
script block form, which takes `-Version`, `-Prefix` and `-Uninstall`, suits a
one-off:

```powershell
$env:BRINDLE_UNINSTALL = 1; irm https://github.com/scmccart/brindle/releases/latest/download/install.ps1 | iex
& ([scriptblock]::Create((irm https://github.com/scmccart/brindle/releases/latest/download/install.ps1))) -Uninstall
```

To install by hand instead: the terminal server's helper,
`brindle-remote.exe`, carries the packaged ConPTY and unpacks it to
`%LOCALAPPDATA%\brindle\conpty\<version>` on first run; it must sit beside
`brindle.exe`. Each [GitHub release](https://github.com/scmccart/brindle/releases) has a
zip, `brindle-<version>-x86_64-pc-windows-msvc.zip`, with `brindle.exe`,
`brindle-remote.exe`, the Linux remote helper and the licences (`SHA256SUMS`
beside it lists its hash, and `gh attestation verify` checks it and both exes
as above); unpack it anywhere, keeping the two exes together,
and run `brindle.exe`. Once releases are published to WinGet, it installs as
the `brindle` command on `PATH`, with the terminal server's `brindle-remote`
(`brindle-remote status`, `list`, `kill`, `stop`) beside it:

```powershell
winget install scmccart.brindle
winget upgrade scmccart.brindle
```

`--location DIR` installs it in another directory. Each release run uploads
the manifest for its signed zip as the `brindle-winget-manifest` workflow
artifact, which is what to submit to `microsoft/winget-pkgs`.

WinGet doesn't add Start Menu entries for programs like this, so add one
yourself, and remove it before uninstalling (WinGet doesn't know about it):

```powershell
brindle --install-desktop     # a Start Menu shortcut for this brindle.exe
brindle --uninstall-desktop
winget uninstall scmccart.brindle
```

From a checkout, `scripts/install.ps1` does it all. It fetches the packaged
ConPTY, builds `brindle.exe` and `brindle-remote.exe`, builds the matching
Linux remote helper in Docker (Linux containers; `-RemoteAgent PATH` uses a
helper you already have, which must be this version), and installs the three
together in `%LOCALAPPDATA%\Programs\brindle` (`-Prefix DIR` picks another
directory). It then adds that directory to your user `PATH` and creates the
Start Menu shortcut. Re-run it to update. Prefer it to `cargo install`, which
leaves out the Linux helper, so remote profiles would upload a stale one or
none.

To uninstall a script or one-command install, quit Brindle and run the
`uninstall.ps1` it left beside `brindle.exe`:

```powershell
powershell -ExecutionPolicy Bypass -File "$env:LOCALAPPDATA\Programs\brindle\uninstall.ps1"
```

In a checkout, `scripts/uninstall.ps1` (with the same `-Prefix`) does the same,
as does the one-command installer's uninstall option, also for releases up to
0.4.0, which came without the script. They stop your terminal server first. If
it has sessions they ask before ending them: `-Force` doesn't ask, and
`-KeepServer` leaves the server and its sessions running (with `iex`,
`$env:BRINDLE_FORCE` and `$env:BRINDLE_KEEP_SERVER`). The server is per user,
so this includes sessions another Brindle install of yours started, and not an
elevated Brindle's. Run it from a terminal other than Brindle. The
`uninstall.ps1` in an unpacked zip or a WinGet install removes nothing unless
given `-Prefix`: use `winget uninstall` for the latter.

Uninstalling any of these ways keeps your config in
`%APPDATA%\brindle` and session state in `%LOCALAPPDATA%\brindle`. `scripts/package-windows.ps1`
builds the release zip from a release build, and `scripts/winget-manifest.ps1`
writes its WinGet manifest.

#### Where a Windows tab's variables come from

Each new local program on Windows (a tab, a split, an agent, an agent started
again, and Continue conversation) gets its environment built afresh from your
system and user variables as they are at that moment, as Windows builds a new
sign-in's: `Path` is the system and user parts joined, and `%VAR%` references
are expanded. So a variable you add or change in the Environment Variables
dialog (or with `setx`) reaches the next tab you open, with no restart of
Brindle (which runs one instance for every window); tabs already open keep
what they had. Variables of the shell or shortcut that launched Brindle don't
reach its programs, except Brindle's own `BRINDLE_*` ones. To give programs a
variable that only Brindle should set, put it in a profile's `env` or, for a
key, in [Secrets](#secrets). Brindle's terminal defaults (`TERM`,
`COLORTERM`, `TERM_PROGRAM`, and `TERM_PROGRAM_VERSION`), the profile's
`env`, and its secrets go over your variables. If Windows can't build the
block, nothing starts: the tab, split, or agent zone (a restored tab and
Continue conversation too) shows why with a Check again button, and its
program starts once a read works, in every window that waits. It never runs
with the environment Brindle was launched with; a start that also waits for
[Secrets](#secrets) shows that first. A profile's bare `command` (`pwsh.exe`, an
agent's `claude`) is found on that same `Path`, so a program that only the
`PATH` of the shell or CI step that launched Brindle names isn't found: put its
directory in your user `Path`, or give the profile the program's full path.
On Linux a local program gets the environment of the Brindle that opened it,
and a remote one the endpoint's.

## Usage

```
brindle [--no-restore]              # the window: the restored tabs, else the default profile
brindle terminal [PROFILE] [-d DIR] [-e COMMAND ARGS...]   # a terminal tab
brindle agent [PROFILE] [-d DIR] [-p PROMPT] [-c | -r | -o KEY=VALUE...]   # an agent tab
brindle --attach ID                 # a detached terminal server session
brindle --list-actions | --list-themes | --shell-integration bash|zsh|fish|pwsh
brindle --export-ui-tokens          # the built-in themes' UI tokens as CSS
brindle --install-desktop | --uninstall-desktop [--prefix DIR]
brindle secret set NAME < FILE | rm NAME | list   # the OS store; see Secrets
```

`brindle terminal` opens a terminal tab of PROFILE (matched without regard to
case; the default profile when it names none), in DIR, running COMMAND instead
of the profile's program. PROFILE and `-d` may come in either order, and `-e`
comes last: it takes every argument after it. `--config FILE`, `--no-restore`
and the debug options go before or after the subcommand. A PROFILE no profile
has is refused (status 2, listing the profiles) rather than opening another.

Brindle has one window. Launching it again while it runs (from the desktop or
a shell) hands the launch to the running Brindle and exits: the window comes
to the front, and `brindle terminal` or `--attach` open their tab there as the
active one, with `-e` starting in the directory it was typed in.
`brindle terminal` alone opens a new default-profile tab (a running Brindle
from before the subcommand only comes to the front). The running Brindle
checks the profile against its own config, so a profile added to the config
is found once it has reloaded the file, and an unknown one is refused with
the profiles it has. A launch with the debug options (`--send`, `--action`,
`--dump-screen-after`, …) runs on its own instead, restoring nothing and
recording nothing. Brindles with different `BRINDLE_STATE_DIR`s are separate.

### Upgrading from the flat options

The flat launch options are gone, with no deprecation period: each is now a
usage error that says what to type instead. Desktop launchers, shortcuts and
scripts that pass them need changing:

| Before | Now |
| --- | --- |
| `brindle -p NAME` | `brindle terminal NAME` |
| `brindle -d DIR` | `brindle terminal -d DIR` |
| `brindle -e COMMAND …` | `brindle terminal -e COMMAND …` |

A profile name that no profile has used to open the default profile with a
dim line saying so; it is now refused with status 2, before any window opens.
`brindle agent` opens an agent tab (see [Agent tabs](#agent-tabs)).

On first launch Brindle writes a commented config to
`~/.config/brindle/config.toml`. The file is reloaded automatically when it changes.

Fonts are two tables. `[font]` is the terminal's: `family` (a list, the first
installed one is used), `size` (4 to 96) and `line_height` (0.8 to 3.0).
`[ui_font]` is the chrome's (the tab strip, zone headers, dialogs, menus and
tooltips) and takes only `family`, a list too; without one installed, Brindle
uses the first installed of Inter, Cantarell, Ubuntu Sans, Ubuntu, Noto Sans,
DejaVu Sans, Liberation Sans, Segoe UI Variable Text and Segoe UI, else a
proportional family, then any family, that can draw text. The terminal, with
none of its list installed, takes a common monospace family, else any
monospace family, else a proportional one. Brindle needs one font: with none
installed it prints a line naming the packages that have one
(`fonts-dejavu-core`, `dejavu-sans-fonts`, `ttf-dejavu`) and exits with
status 1.

```toml
[ui_font]
family = ["Inter", "Segoe UI"]
```

| Keys | Action |
|---|---|
| ctrl-shift-t / ctrl-shift-w | new / close tab |
| ctrl-tab, ctrl-pageup/down | switch tab |
| alt-1 … alt-9 | go to tab (9 = last) |
| ctrl-shift-pageup/down | move tab |
| ctrl-shift-e / ctrl-shift-o | split with a terminal right / down (see [Splitting zones](#splitting-zones)) |
| ctrl-shift-alt-e / ctrl-shift-alt-o | split with an agent right / down |
| ctrl-shift-x | close zone |
| alt-arrows | move between zones |
| ctrl-shift-p | command palette (every command, with its shortcut) |
| ctrl-shift-space | new tab with a profile (a list you can filter by typing) |
| the strip's `⌄` | profile menu (see below) |
| right-click a tab / a zone header | tab menu / zone menu (see below) |
| ctrl-alt-1 … ctrl-alt-9 | new tab with profile N |
| ctrl-shift-c / ctrl-shift-v | copy / paste (middle click pastes the primary selection; with `right_click = "paste"`, right-click pastes the clipboard over a selection too, clearing it, and a program that reports the mouse gets the click instead; shift-right-click pastes in Brindle there. See [Clipboard](#clipboard)) |
| shift-pageup/down, shift-home/end | scrollback |
| ctrl-shift-up / ctrl-shift-down | previous / next prompt ([shell integration](#shell-integration)); one line without it |
| ctrl-shift-f | find in the scrollback (see below) |
| ctrl-= / ctrl-- / ctrl-0 | font size |
| ctrl-shift-, | settings (profiles, theme picker with live preview, custom theme editor, fonts, clipboard; also the `⌄` menu's Settings) |
| ctrl-shift-b | Toggle Sidebar: show or hide the settings tab's section list (Brindle does nothing in a terminal tab, which has no sidebar, so the key reaches the program there as ^B, tmux's prefix; plain ctrl-b stays the terminal's too) |
| ctrl-, | edit config |

Your own keys in `[keybindings]` act where the action's own key does. The key of
a window-wide action (`new_tab`, `toggle_sidebar`, the others in the table above that
work anywhere in the window) works in a terminal, an agent zone and the settings tab,
and `"ctrl-shift-b" = "none"` frees that key everywhere its default acts. A key that
types text on its own (no ctrl, alt or Super, and not a function key) works while a
terminal has focus only, so it can still be typed in a field or a prompt. On a layout
that types characters with ctrl-alt (AltGr), binding such a key to a window-wide
action loses that character in text fields, as it already does in a terminal.

The `⌄` button at the end of the tab strip opens the profile menu: every profile
in config order, each with what it runs and its ctrl-alt-N key. Up/down move,
enter opens the profile in a new tab, typing jumps to a profile whose name
starts with the text, and escape, a click outside or `⌄` again closes the menu.
It ends with Settings, which opens the settings tab (or goes to it, when it is open).
The ctrl-shift-space list is the one to use to filter by name.

Right-clicking a tab makes it the active tab and opens its menu at the pointer:
Rename Tab, Move Tab Left, Move Tab Right (each disabled at its end of the
strip) and Close Tab. Right-clicking a zone header focuses that zone and
opens its menu: Split Terminal Right and Down, Split Agent Right and Down,
Split Right With Profile… and Split Down With Profile… (each disabled where the
zone is too small to split, and a kind's where the config has no profile of
it), then Close Zone. Each item shows its key and does what the key does; the
menus take the profile menu's keys.

Four actions have no default key, for working without a mouse: bind
`open_profile_menu` to open the profile menu below `⌄`, `open_tab_menu` to open
the active tab's menu below it, `open_zone_menu` to open the active zone's menu
below its header (at the top-left of a tab with one zone, which has no header),
and `focus_tab_strip` to put keyboard focus on the tab strip, where left/right
(wrapping), home and end switch tabs and enter or escape go back to the
terminal.

The settings open in a tab of their own, after the tab you were on, and opening them
again goes to that tab rather than opening a second. Saving or applying keeps the tab
open, and so does escape (which only steps back inside a section); closing the tab
(ctrl-shift-w, or its close button) ends any theme or font preview and drops what
you had not saved, then goes back to the tab you opened the settings from. The settings
tab is not recorded when Brindle quits, so a restored window opens without it.

The settings have seven sections: Profiles, Remotes, Secrets, Theme, Fonts, Clipboard and Usage. They are a
sidebar at the left of the tab, under a header with its toggle button and the shown section's name. Each
section's button is a Tab stop of its own, the first stops of the tab (shift-tab from where the dialog opens
reaches the toggle button, and a second the last section's button): tab moves from button to button without
showing anything, and enter, space or a click shows that section with focus staying on its button; the arrow
keys, home and end do nothing there. ctrl-shift-b (Toggle Sidebar, in the command palette
while the settings tab is active; bind it as `toggle_sidebar`), the toggle button and the sidebar's edge
hide the list and bring it back; hidden, its buttons are no Tab stops. In a window narrower than 768px the list is
a sheet from the left, opened the same ways, which escape or a click outside closes, giving focus back to the
toggle button. ctrl-tab, ctrl-pagedown, ctrl-shift-tab and ctrl-pageup switch the window's tabs from every stop, as in any tab.
An editor with unsaved changes keeps its section until you save or
discard. It opens on Profiles, with the sidebar shown.

In the Theme section, the theme list has focus: up/down (and home/end) preview a
theme and enter applies it as the default; escape puts the previous theme back.
Tab moves from the list to its buttons and back, as in the profile list.
Built-in themes carry a lock and can't be edited or deleted: `n` makes an editable copy of the selected theme, `e` edits a custom theme and `d` deletes one. In the editor, every valid
color shows on the tabs as you type. Saving
updates `config.toml` in place: your comments and the rest of the file are kept.

The Remotes section, after Profiles, lists the `[remotes.<name>]` tables with
their targets (`ssh:A8`, `container:box`) and how many profiles use each. `n`
makes one, `e` or enter edits one, and `d` deletes one that no profile names
(one that is used is refused, with the profiles listed). The editor has the
remote's name, its type (`ssh` or `container`) with that type's fields,
Default directory (the remote's `cwd`; blank means the home directory there,
and a value that isn't absolute or `~`-led blocks saving), Connect at launch
and Attachments (where an agent on the remote keeps attached text). Saving under a changed name first warns that restored tabs, recent
directories and remembered agent options won't carry over, then rewrites the
profiles that name it.

The Profiles section lists your profiles with their ctrl-alt-N numbers. Enter or `e` edits one, `n` makes a new one, `c` duplicates
the selected one, `d` deletes it, and alt-up/alt-down reorder the list. The
editor covers every profile setting, including its Remote (`none`, or one of
the remotes under Remotes, with its target shown beneath and an Edit remote
button that opens it) and Ask for directory (the `ask_cwd` key: `default`,
`always` or `never`, with what `default` does for the profile's type beneath
it); arguments are written as shell words, and environment and secrets are
lists of rows, each a variable and its value (or the secret it takes its value
from), added with Add and dropped with Remove. A profile's theme and font size show
on its open tabs while you edit; the other settings apply to new tabs. Renaming
a profile keeps its open tabs linked to it and updates `default_profile`.

Agent profiles are edited there too. A new profile has a Type, `terminal` or
`agent` (a saved profile's type can't change), and an agent profile's editor
adds Starting options (a row of option and value per entry: an option's
category, id or name, and one of its choices, or `true` or `false`; a row
with a repeated key, or a key or value missing, is marked and Save waits),
Run commands (the `terminals` key: whether the agent may have commands run on
its host), Share agent process (the `share_process` key: whether its zones
share one agent process), Brindle tools (the `brindle_tools` key: whether its
agents are given the tool that shows you files, on by default), and Billing (the `billing` key: how its agent is
paid for, "Automatic", "Subscription" or "API, billed per use"). A save writes only the settings you changed, so the rest of a
hand-written table, its comments included, stays as it was. It reaches
running zones no further than their theme and font size: a running agent keeps
its settings, and new zones, continued conversations and splits take the
saved ones, with starting options applying to new conversations.

In both editors, tab and shift-tab move through the fields, then the buttons, then the
section buttons and the sidebar's toggle button, and wrap around without leaving the settings (up and
down don't move between fields). Enter saves from a text field or a checkbox;
on a focused button, enter or space presses that button alone. A choice field (a profile's theme or remote, or a remote's type or
container engine) works like a select: enter, space, up or down opens its menu, where
up/down move, enter picks and escape closes the menu; left and right do nothing.
Otherwise escape discards the editor's changes and goes back to the list; in a list it
does nothing (it never closes the tab). Closing the tab (its close button or
ctrl-shift-w) drops unsaved changes from anywhere.

The Fonts section has four fields, always editable: Terminal font, Size, Line
height and UI font. A font field shows the first installed family of its
config list, or "Default" for Brindle's own list; it opens like a select, onto a
searchable list of your installed families (the terminal font's lists the
monospace ones first, once Brindle has measured them): type to filter, up/down
move, enter picks and escape closes the list. Every valid change shows in the
window at once, a profile's own font size still winning on its tabs. Apply (or
enter in Size or Line height) writes the changed values and stays on the section:
a chosen family goes to the front of that table's `family` list, keeping the
others after it as fallbacks, and "Default" removes the list. Cancel, escape
or another section drop the changes.

The Clipboard section has two switches, which apply to terminals: Copy on select (`copy_on_select`; an agent zone's conversation copies only on Copy, as its hint says) and Right-click pastes (`right_click = "paste"`, which pastes over a selection too, clearing it; see [Clipboard](#clipboard)). Apply (or enter) writes the changed ones, and open tabs follow at once; Cancel, escape or another section drop the changes.

Plain `ctrl-<letter>` always goes to the program, so a program's own keys (tmux's prefix, say) work as usual.

### Splitting zones

A tab's zones can run any profiles: terminals and agents, on this machine or
on remote hosts, side by side. Each zone keeps the profile it started with,
and draws in that profile's theme and font size; the tab's face on the strip
takes the active zone's colours, and its title is the active zone's.

- **Split Terminal** (ctrl-shift-e right, ctrl-shift-o down) and **Split
  Agent** (ctrl-shift-alt-e, ctrl-shift-alt-o) add a zone of that kind beside
  the active one, running the first of: the active zone's own profile when it
  is of that kind, the default profile when it is, the only profile of that
  kind. With several and none of these, a palette asks which (escape splits
  nothing); with none, the config line says so.
- **Split Right With Profile…** and **Split Down With Profile…** (no default
  keys) list every profile, the default first, so you can add, say, an SSH
  shell beside a local one.
- The new zone starts in the active zone's directory when both run on the
  same host (an agent zone's is the one its session started in), even when
  its profile sets `cwd`; on another host it starts in the profile's `cwd`,
  else the remote's `cwd` (see "Where a remote tab starts"), else the home
  directory there.
- A zone header's split buttons split with another zone of its own kind.
  A terminal login's zone (an agent's login program) can't be split.
- `split_zone_right` and `split_zone_down`, the names from before, still
  work in `[keybindings]` and `--action` as the terminal splits.

### Agent tabs

A profile with `type = "agent"` runs its command as an
[ACP](https://agentclientprotocol.com) agent (Agent Client Protocol, version
1) instead of a terminal. The agent runs in the terminal server, like a
terminal tab's program, so it keeps working while Brindle is closed and its
tab comes back at the next launch. Its arguments, directory, environment,
theme, font size and remote target mean what they do for a terminal profile;
the command is required.

```toml
[[profiles]]
name = "Agent"
type = "agent"
command = "my-acp-agent"
args = ["--acp"]
cwd = "/home/me/src/project"
env = { MY_AGENT_LOG = "warn" }
font_size = 14
options = { mode = "plan", model = "sonnet" }

[[profiles]]
name = "Claude"
type = "agent"
command = "npx"
args = ["-y", "@agentclientprotocol/claude-agent-acp"]
```

Claude runs through its ACP adapter, `@agentclientprotocol/claude-agent-acp`.
The older `@zed-industries/claude-code-acp` (the `claude-code-acp` command)
still runs but offers only the models of its time, since the model list
under the prompt input is the adapter's. On Windows `npx` is a batch file:
run it as `command = "cmd"` with `args = ["/c", "npx", "-y",
"@agentclientprotocol/claude-agent-acp"]`.

`options` sets the agent's session options (the selectors under the prompt
input) at the start of each new conversation, before the agent takes a
prompt, so a `-p` first prompt runs with them. A key names an option by its
category (`mode`, `model`, `model_config`, `thought_level`), else by its id,
else by its name, ignoring case; a value names a choice by its value or its
name, and `true` or `false` turns an on/off option on or off. The model is
set first, since changing it can change the other options, then the rest in
the keys' alphabetical order. One the agent
doesn't offer, or refuses, is a notice in the conversation, and the rest are
still set. The profile's values don't apply to a continued conversation: it
keeps the values it had (see below). On a terminal
profile `options` is ignored, and the config line says so.

`remember_options = true` makes each new conversation of the profile start
with the option values you last chose in its conversations (in the options
palette, the selectors under the prompt input, an option command such as
`/model opus`, or Next Agent Mode), over the profile's `options` for the
same key; a `brindle agent -o` value wins over both. A choice counts once
the agent shows it current: the agent's own changes, starting values, and
changes made from another Brindle don't. The values are kept per profile on
this machine, in `agent-options.toml` in the state directory, follow a
rename made in the settings dialog, and never apply to a continued
conversation. Forget Remembered Options in the command palette, in a zone
of such a profile, goes back to the profile's `options`. A remembered mode
is whatever you chose, a permissive one included; each new conversation's
starting mode is a `Mode:` notice in it. The key is off by default; on a
terminal profile it is ignored, and the config line says so.

```toml
[[profiles]]
name = "Claude"
type = "agent"
command = "npx"
args = ["-y", "@agentclientprotocol/claude-agent-acp"]
options = { model = "sonnet" }
remember_options = true
```

An agent may ask the terminal server to run a command for it (ACP's
`terminal/create`). The command runs where the agent runs: this machine for
a local profile, the remote host for an SSH profile, inside the container for
a container profile. It runs as the agent's user, with the agent's
environment, in the directory the agent names. Its output shows in the tool
call's row as it runs, with how it ended, and the agent reads the same text
back. The server ends the command when the agent releases it or exits, or
when the terminal server restarts or is upgraded. **Such a command runs
outside any sandbox the agent applies to the commands it runs itself**, such
as Codex's `read-only` and `workspace-write` modes, so set `terminals =
false` on a profile whose agent you rely on to confine its commands. The
key is `true` by default, applies only to agent profiles, and is an error on
a terminal profile:

```toml
[[profiles]]
name = "Codex (sandboxed)"
type = "agent"
command = "codex-acp"
terminals = false    # don't run commands for the agent
```

An agent may show you files with Brindle's own `send_files` tool (`files`,
one to 20 paths, and an optional `caption`). A picture (PNG, JPEG, GIF, or
WebP of up to 50 megapixels and 50 MiB) is a thumbnail in the conversation
with its name, which takes its final size before it loads; a press on it
opens the picture over the zone, scaled to fit and never enlarged, with its
name and place among the conversation's pictures, previous and next buttons
(the left and right arrows, `<` and `>`), Show in Folder, and a close button.
From the keyboard, `Open Sent Image` in the command palette
(`agent_open_sent_image` for a key of your own) opens the newest one. The
tooltip of a thumbnail has the whole name and where the picture was sent from.
Escape, the close button, or a press outside the picture closes it, with focus
back where it was, and the other zones of a split stay usable. A permission
request or a question that arrives while the picture is open closes it, so
that the request isn't hidden, and for half a second the keys you were
pressing for the picture do nothing, so that Escape doesn't stop the turn. A
GIF or WebP shows its first frame. A picture that would take more than 256 MiB
to draw, and a lossless WebP of more than about 340 KiB, which may, is an icon
with its name, and Show in Folder still shows it.
Every other file is a row, by its name and size, under a line saying how many;
a press on a row of this machine's shows the file selected in its folder in
your file manager, and never opens or runs it. From the keyboard, `Show Sent
File in Folder…` in the command palette (`agent_show_sent_file` for a key of
your own) lists the shown conversation's files, newest first. An agent on a
remote (SSH or a container) gets the tool from the remote's own terminal
server, and its rows name the remote and the file's path there under the
file's name (`A8:~/out/report.pdf`), since the same path here is another file.
Where the remote's server kept a copy, a press downloads it to this computer,
showing how much has arrived on the row (and a failure with its reason, which
a new press tries again), and then shows the file in its folder. A file that
can't be shown has its row in the error state, with why under it (not found,
not a file, can't be read, on another computer, took too long to look at, or a
hidden character in its path), and a file that has gone, or become a link,
since says so when pressed.

A download is kept under `~/.brindle/sessions` (`%USERPROFILE%\.brindle\sessions`
on Windows; `BRINDLE_SESSIONS_DIR` names another), in a folder for each
session and send, readable by you alone and made without execute permission.
It is never overwritten, even if you edited it. A session's folder goes when
nothing in it was written or shown for `[agent] attachments_keep_days` (see
Attachments; never sooner than a day, so 0 doesn't take a file from under
you), and all downloads together keep to 1 GiB, the least recently used first.
Move a file worth keeping out of it. On Windows a remote's download carries
the mark of a file from the internet, so opening it warns as such a file
does. A name is made safe by one rule on every platform (a leading dot,
characters Windows refuses, and trailing dots and spaces are replaced or
removed, a name too long is cut), and one that Explorer reads by showing it
(`desktop.ini`, shortcuts and search connectors such as `.lnk`, `.url`, and
`.searchConnector-ms`, themes, and other files of that kind) is saved with
`.txt` added, which the row says (`saved as NAME`). On
Linux `~/.brindle` is a hidden directory, which a program installed as a snap
(Ubuntu's Firefox, for one) may not read: the file manager shows and selects
the file, but copy it out first if such a program can't open it.

The agent may send any file you can read, without a question. A row names it
in your own conversation, and the terminal server on the agent's host keeps a
copy of a file of up to 50 MiB, so that you still get what was sent when the
file changes. The copy is readable by you alone, the agent isn't told where it
is, and it goes when the session ends. It is under the attachments directory,
so an agent that is held back only by a rule about paths could look for it
there. Two things go beyond a row: a picture is drawn without a press, within
the limits above, so one that an agent was led to send is read and shown at
once, and a file you press on a remote is copied to this computer. Neither
leaves your machines. Nothing is opened, run, or sent on, and the answer the agent gets holds
no contents. The terminal server never follows a link onto another computer or looks at a
network path (`\\host\share`), and on Windows a OneDrive folder whose list isn't on the
computer yet can make your OneDrive connect to get it, as copying a file that
is only online makes it download the file. The agent is told only
`Shown: NAME` or `Not shown: NAME (not found, or not a readable file)` for
each file, and why an image can only be a link (such as `over 50 megapixels`),
but no size, time, real path, or contents; a session may call the
tool 30 times in 10 minutes. A conversation that is loaded again (a fork, a
continued conversation, a restore) shows the files its calls sent as they are
now: one that has gone shows as not found.

The tool is for Claude (`@agentclientprotocol/claude-agent-acp`), Codex, and
Antigravity. Copilot CLI (1.0.129) is given the tool and doesn't use it. When
one of these agents asks permission to use the tool, and its request is
certainly for Brindle's own `send_files`, Brindle answers it with Allow once
itself, with no request, no mark on the tab, and `Brindle allowed send_files`
on the call's line. You are asked about any other as usual, a tool of another
server that is titled alike included. An agent profile's `brindle_tools = false`
(the profile editor's "Brindle tools" switch, on by default, an error on a
terminal profile) gives the agent no tool; it applies when an agent starts or
a conversation is continued. A profile whose own command crosses into
another system (`wsl.exe codex-acp`, `docker exec …`, or `ssh host …` as a
local profile's command) runs the agent where Brindle's program isn't, so the
tool can't start there: use a remote profile for that. When an agent never
started the tool, a detail notice says so at the end of its first turn, or of
the next one if you stopped that or it failed.
With Remote Control on, Claude is asked to send a file with both its own
`SendUserFile` and this tool, which reach the phone and the window. Brindle
never approves `SendUserFile`.

The agent is given a token for the tool, which ends when its zone is closed,
cleared, or continued; it lets whoever has it put rows into that one
conversation, 30 calls in 10 minutes, and learn whether a file is there. Some
Claude adapters pass the token on in `claude`'s command line, which other
users of a Linux machine can read: `@agentclientprotocol/claude-agent-acp`
0.112.0 when `CLAUDE_CODE_EXECUTABLE` is set, and the older
`@zed-industries/claude-code-acp` always. They can't reach your terminal
server with it. Version 0.119.0 of the adapter no longer does this.
Antigravity keeps the token in its database of the conversation, also after
the zone is closed. It is worth nothing by then. The tool's name on a host,
`brindle-` and eight digits, is made once and kept in the terminal server's
state directory in the file `mcp-server-name`. Tests that press a row name a
program in `BRINDLE_FOLDER_OPENER` to run in place of the file manager, with
the file's path as its one argument; it is not `BRINDLE_LINK_OPENER`, which
may be a browser.

Antigravity (1.5.16 and later) is told two lines beside its own instructions
when a conversation starts, is cleared, or is continued, so that it keeps the
plan that Brindle shows: "You are running in Brindle, a GUI client." and
"Track multi-step work with your plan tool (`update_steps`). Keep it current."
The terminal server's `core.log` has them each time. No other agent is told
anything. If Antigravity refuses the lines, the conversation opens without
them, and a detail notice says so.

Zones of one agent profile share one agent process on each host: a second
zone, a split or a fork of the profile opens its conversation in the agent
already running there, rather than starting the agent again, as long as it
would start the same way (the same command, arguments, environment and
`terminals`; a profile edited since starts a new one, and running zones keep
theirs). Closing a zone or `/exit` ends only that zone's conversation. After
the last zone closes, the agent stays about a minute, so a zone opened soon
after joins it; quitting Brindle doesn't wait for it. If the agent itself
crashes or is killed, every zone it served shows the exit, adding "N other
zones used this agent process and stopped with it", and each zone's
Continue conversation starts the agent again, the first one starting it and
the rest joining. Set `share_process = false` (the Settings dialog's "Share
agent process" switch) to give each zone of a profile, a fork's included,
an agent process of its own. The key is `true` by default, applies only to
agent profiles, and is an error on a terminal profile. Codex can't continue
a fork while the process that made it runs, so with sharing off a Codex
fork's zone shows Codex's refusal until the source zone's agent has ended:

```toml
[[profiles]]
name = "Codex (one process per zone)"
type = "agent"
command = "codex-acp"
share_process = false    # each zone runs its own agent
```

An agent profile's `billing` says how its agent is paid for, which decides
how Settings › Usage counts its cost: `auto` (the default) follows what the
agent reports of its login (a subscription, or an API key, a cloud provider
or a gateway, which are billed per use), `subscription` counts its cost as a
subscription's list-price figure, and `api` counts it as billed, whatever the
agent reports. An agent that reports nothing of its login, with `auto`, has
its cost counted as of unknown payment. Brindle never reads environment
variables or credential files to guess, so set `billing` for an agent that
says nothing (an `ANTHROPIC_API_KEY` in a profile's `env` doesn't count). A
value other than the three is reported on the config line, naming the
profile, and read as `auto`; on a terminal profile the key is ignored and
reported.

```toml
[[profiles]]
name = "Claude (API key)"
type = "agent"
command = "claude-agent-acp"
billing = "api"          # its cost is billed, whatever Claude reports
```

`brindle agent [PROFILE] [-d DIR] [-p PROMPT]` opens an agent tab of PROFILE
(the config's `default_profile` when it is an agent profile, else the first
agent profile), in DIR (else the profile's `cwd`, else the directory it was
typed in). `-p PROMPT` is a first prompt, sent once the agent is ready, and
`-p -` reads it from standard input (a file or a pipe, at most 256 KiB of
UTF-8; one trailing line break is dropped). `-c` (`--continue`) continues
the latest of the agent's conversations in that directory, and `-r`
(`--resume`) opens the list of them to choose one (see
[Earlier conversations](#earlier-conversations)); they can't be given
together, and a first prompt is sent once the chosen conversation is ready.
A running Brindle from before them refuses such a launch, which then says so
and exits with status 1. `-o KEY=VALUE` (`--option`, repeatable) gives the
new conversation a starting value over the profile's `options` for this
launch alone, KEY named as an `options` key is (`-o mode=plan -o
model=opus`, `-o "Fast mode=true"`; exactly `true` or `false` is an on/off
value): a key the profile also sets (ASCII case ignored) takes the launch's
value, and the launch's are set after the profile's others. A later New
conversation, a split, or another tab of the profile starts with the
profile's values alone. A value with no `=`, an empty key or value, one
over 1 KiB or holding a control character, a key given twice, more than 32
values (counting the profile's), `-o` with `-c` or `-r`, and `-o` outside
`brindle agent` are refused with status 2; a running Brindle from before
`-o` refuses the launch, which says so and exits with status 1. A terminal
profile named after
`agent`, an agent profile named after `terminal`, and `agent` in a config
with no agent profile are refused with status 2. As with `brindle terminal`,
a launch beside a running Brindle is handed to it. From `brindle --help`:

```
    brindle agent [PROFILE] [-d DIR] [-p PROMPT] [-o KEY=VALUE]... [OPTIONS]
                                 Open an agent tab
```

An agent zone shows the conversation, newest at the bottom, with the prompt
input under it. Tool calls show as rows with their status, a permission
request as buttons for its options, and the agent's thoughts as closed
blocks that Toggle Agent Thoughts opens. A run of two or more tool calls,
thoughts and permission requests is grouped under one summary line: while
the turn works it reads `Working…` (standing for the working row) with the
steps open under it, and once the reply follows it closes to `Took 3 steps`,
`, 1 failed` when a call failed, with the lines its file changes added and
removed (`+16 −4`); a click on the summary opens or closes the group, Toggle
Agent Steps opens or closes them all, and a group with a permission request
waiting stays open. A tool call is one line; a click
on it opens a sheet beside the conversation with what the agent sent with
it, whole: the diffs of the files it edits (added lines green, removed
red), a command's output as it runs and how it ended, its text, and the
files it works on. The sheet opens at the top of what it shows, the scroll
button taking it to the end, which it then follows. A
title of several lines (a long command) shows whole, with a copy button, at
the top of the sheet. Previous Tool Call opens the newest call's sheet, and
with a sheet open Previous Tool Call and Next Tool Call step to the call
before or after it; escape closes it. A permission request shows its
call's diff above its buttons, a long item cut (a diff keeps its start, an
output its end) with Show all opening the call's sheet. An agent's review
of a call before it runs (Codex's Guardian review: a `think` call whose raw
value holds a `review`) shows as a line with a shield, its status and risk
on it (`approved · risk low`, `in review`), and its report, line for line,
in its sheet. Each diff and output has a copy button (a diff copies as a
unified diff). The zone's status dot follows the agent: working, blocked
(waiting on a permission), done or error, as a program's status does; a done
or error dot goes once you type in the prompt input. An agent's tab title is
the name it gives, else the profile's.

A long conversation opens at its newest messages: an attach (a relaunch, Attach
Session…) shows the newest 256 KiB of it, and an "Earlier messages" row above
the first loads the rest a page at a time as you scroll up to it (with the
wheel or shift-pageup), keeping what you are reading where it is. While a page
loads the row turns a spinner; one that couldn't be loaded says why, and loads
again when you scroll back to it or press it.

The agent's messages and thoughts are drawn as Markdown (CommonMark, with
GitHub's strikethrough, task lists, tables and autolinks): headings,
emphasis, inline code, code blocks in the terminal's font with a label and a
copy button, lists, quotes, rules, tables as a grid, and links. A line break
inside a paragraph reads as a space, as CommonMark says. A message is drawn
again from its whole text as it streams, so a code fence not yet closed shows
as code to the end. Code is coloured by its language (34 of them, from the
fence's word, or from a file's name in a file change's sheet, a permission
request's diff and an open text attachment) in the zone's theme: it shows plain
at once and takes its colours a moment later, from a background job that runs
one at a time for the whole app, the zones taking turns, so typing and
scrolling never wait for it and no zone's code holds up another's.
The languages are Bash, C, C++, C#, CSS, Dart, Diff, Dockerfile, Go, GraphQL,
HCL, HTML, INI, Java, JavaScript, JSON, JSX, Kotlin, LaTeX, Lua, Makefile,
Markdown, PHP, PowerShell, Python, Ruby, Rust, SQL, Swift, TOML, TSX,
TypeScript, XML and YAML, under the names and short forms fences use (`rs`,
`py`, `sh`, `ts`, ...). A very long block is coloured to a limit (2,000 lines,
256 KiB, 4,096 bytes a line, 20,000 coloured pieces), and so is one that costs
two seconds more of a processor than ordinary code of its size, which only
text made to be slow does, on a busy machine too; the rest of it is plain, and
stays so. With more code in view than a zone draws in colour at once (40,000
pieces) or keeps (16 MiB), some of it is plain until the rest leaves the view.
Command output and code in a plan stay plain. Copying and selecting are of the plain
text. Raw HTML shows as written, images are never fetched (they
show as a muted `[image: ALT]` and their target, as a link), and footnotes,
math and smart punctuation stay as written. Your own messages, tool and
permission titles and notices stay plain text. Copying a message, or Copy
Last Agent Message, copies its Markdown source; Copy Last Code Block
(`copy_last_code_block`, no default key) copies the last code block of the
latest message that has one. Every table drawn as a grid in a message or
thought (not one of more than 32 columns, which is drawn as code with its own
copy button, nor one in tool output or a plan) has two small buttons under
it, Copy Markdown and Copy HTML, that copy the whole table as the agent wrote
it (a long table shows them once, under its end, and is copied whole, not by
the parts it is drawn in, and a table still streaming as far as it has come,
rows not yet drawn included).
The Markdown is the table's own cells, with a delimiter row for its
alignment; a reference link's label is kept as written and its definition,
elsewhere in the message, isn't copied. The HTML is a plain
`<table>` that holds only the table's text, emphasis, code, links to
`http`, `https`, and `mailto:` (a bare URL in a cell is one too), and line
breaks, with everything else from the agent escaped, so a pasted table runs
nothing. Both go on the clipboard
as plain text, because the clipboard Brindle writes has no HTML flavour.
Copy Last Table as Markdown (`copy_last_table_markdown`) and Copy Last Table
as HTML (`copy_last_table_html`), with no default keys, copy the last table of
the latest message that has one. The buttons are for the pointer: they take
no tab stop, so a keyboard user copies from the palette.

Links in a message are drawn underlined in the link colour. Ctrl-click opens
one, as in a terminal, and a plain click does nothing; the pointer is a hand
over a link while ctrl is held, and a link whose text differs from its
target shows the target when the pointer rests on it. `http` and `https`
links open at once. A link of another scheme Brindle opens (`mailto:`,
`file:`, `ssh:`, …) asks first, in a dialog showing the whole link, with
Cancel focused (enter and escape cancel, as does a click outside it) and
Open. Links Brindle wouldn't open in a terminal are refused the same way,
the line under the tab strip saying why.

Text in the conversation selects as on a page: drag across a message's or
an open thought's paragraphs, headings, list items, quotes, table cells and
code blocks (a selection stays within the message it started in), double-click
a word, or shift-click to move a selection's end. Held past the
conversation's top or bottom, a drag scrolls it, faster the farther the
pointer is, until the message's start or end is in view; while a drag is held
the conversation doesn't jump to new messages. Copy
(ctrl-c, ctrl-shift-c or ctrl-insert, and Copy in the palette) copies the
selected text, plain, without its Markdown; while the prompt input has a
selection of its own the keys copy that instead, and selecting in one
clears the other. Copy with nothing selected leaves the clipboard alone.
Finishing a selection copies nothing by itself: the Clipboard settings
(`copy_on_select`, `right_click`) and the primary selection apply to
terminals only. A press elsewhere clears the selection, and focus stays in
the prompt input throughout. A link in a selection stays a link: a plain
press or drag on it selects, and ctrl-click opens it.

| Keys | Action |
|---|---|
| enter / shift-enter | send the prompt / add a line; on a list item (`-`, `*`, `+`, `1.`, `1)`, a task box), enter continues the list, and on an empty item ends it |
| ctrl-enter | send the prompt from any line, a list item included |
| ctrl-c / ctrl-shift-c / ctrl-insert | copy the selected text (the prompt input's selection, else the conversation's) |
| escape | stop the agent's turn |
| tab / shift-tab | on a list item in the prompt input, nest it under the item above, with the lines nested under it / outdent a nested item (ordered lists are renumbered); otherwise move between the prompt input, the queued prompt's buttons, a permission request's buttons and the stop button; enter or space presses the button |
| shift-pageup/down | scroll the conversation |

A list is only edited by those keys: pasted text and text typed by hand are
left alone, a line in a fenced code block is never a list item, and while an
input method composes or a `/` or `@` list shows, the keys do what they do
without a list. To send a prompt that ends in a list item, press ctrl-enter
(or enter twice: the first ends the list, the second sends).

You don't have to wait for a prompt to be accepted before you send the next:
enter meanwhile is remembered, and the text goes by itself once the first one is
accepted. Escape takes that back, and so does editing the text or removing one
of its attachments; press enter again to send what is left.

A prompt sent while the agent works waits in a row above the input, and is
sent when the turn ends normally; another one stays in the input. A turn that
is stopped, fails or ends for a limit holds the waiting prompt instead (the
row says why), which you can send again or discard. The row's Send now button
(also the Send Queued Prompt Now command) gives the waiting prompt to the agent
at once: into the turn it runs when the agent takes a message mid-turn,
otherwise after stopping the turn (its tooltip says which). The row then reads
`Sending…`. If the agent never says whether it took the message, the row reads
`the agent may have received it`, and only you send it again. The agent's
predicted next prompt shows as faint ghost text in the empty input; Tab fills the input with it and nothing sends it until you press
enter. Commands in the palette
while an agent zone has focus: Send Prompt, Stop Agent Turn, Remove Queued
Prompt, Send Queued Prompt Now, Send Held Prompt Again, Copy, Copy Queued Prompt, Copy Last Agent Message,
Copy Last Code Block, Copy Last Table as Markdown, Copy Last Table as HTML,
Toggle Agent Thoughts, Toggle Agent Steps, Previous
Tool Call, Next Tool Call and Scroll Agent to Bottom (the actions
`agent_submit`, `agent_cancel`, `agent_unqueue`, `agent_send_now`, `agent_resend`, `copy`,
`copy_queued_prompt`, `copy_last_agent_message`, `copy_last_code_block`,
`copy_last_table_markdown`, `copy_last_table_html`,
`toggle_agent_thoughts`, `toggle_agent_steps`,
`agent_previous_tool_call`, `agent_next_tool_call`, `toggle_detail_notices`,
`agent_scroll_to_bottom`; the tool call ones have no default key),
with the zone and tab commands; the terminal's commands aren't listed there.

An agent that reports a plan of its task shows it above the prompt input,
where it stays in view as the conversation scrolls: one line per plan,
`3 of 7` and the step in progress for a checklist, or a text plan's title.
A press on the line opens the items (each with a mark for its status: a
circle, a dotted circle in progress, a check, a dash when cancelled) or the
text, and closes them again; the `×` at its end dismisses that plan. A plan
stays after the turn ends until the agent replaces or removes it, or you
dismiss it; a dismissed plan comes back only if the agent changes it.
Toggle Agent Plan and Dismiss Agent Plan (`toggle_agent_plan`,
`agent_dismiss_plan`, no default keys) do the same from the palette, which
lists them only while the zone has a plan.

Split Agent Right or Down (ctrl-shift-alt-e, ctrl-shift-alt-o) in an agent
zone opens another agent zone, with a session of its own, on the same
profile, and from a terminal zone opens one beside it in the terminal's
directory; ctrl-shift-e and ctrl-shift-o open a terminal beside the agent
(see [Splitting zones](#splitting-zones)). Closing a zone or tab whose agent is working or waiting
on a permission, or whose prompt is still on its way, asks first, naming the agents, with Cancel focused (enter and
escape cancel; tab then enter closes); closing an idle one, and quitting,
don't ask. Detached agent sessions are listed in the sessions palette ("Attach
Session…") as `agent · <activity>`, followed by the conversation's title when
it has one, and `brindle-remote list` lists them too. Once the agent reports
how full its context is, the row under the prompt input ends with it
(`Context 7% · 29.8k/400k`), in the warning colour from 80%. Renaming an agent
tab (Rename Tab) renames its conversation too, when the agent takes a title.

An agent that works through subagents shows each as a line in the conversation,
where it started: its name, what state it is in (`running` while it works,
`waiting for approval` while it asks, and nothing once it completed), and
under it the task it was started with. Each message sent to it later has a
line of its own, where it was sent, with the message under it. A press on any
of these lines shows the subagent's own conversation, and so does a press on
its row in the conversation menu (the conversation button in the line under
the prompt) or Next Subagent and Previous Subagent; Back to Main Conversation
shows the main one again. The conversation menu and the tasks menu list what
runs or waits, and the ones that ended, however they ended, are behind the
menu's last row, `Show 6 finished`: it lists them in place with the menu still
open and then reads `Hide finished`. A conversation that ended stays listed
while it is shown, or has one under it that runs. The menu opens folded every
time.

An agent that needs a login says so, with its own message: log in through the
agent's own command line, then open a new tab. An agent that exits, or speaks
another ACP version, leaves its conversation readable.

#### Attachments

A prompt can take up to 8 attachments, shown in a row above the input: a
file, as a link the agent reads itself, a text of at most 5 MiB, such as a
command's output, or an image (PNG, JPEG, GIF or WebP) of at most 5 MiB,
with up to 8 MiB of images in one prompt. An image shows as a small
picture in its item. A larger attachment is refused on the notice line,
never cut.

- **Send Last Command Output to Agent** (`send_last_output_to_agent`, no
  default key), in a terminal with [shell integration](#shell-integration),
  takes what Copy Last Command Output would copy, named by its command line,
  to the window's agent zone: the only one, or the one you choose from a
  list, the most recently used first. That zone is shown with its input
  focused, and nothing is sent until you send the prompt. When there is no
  output to take, the notice line says why: the shell sends no prompt marks,
  or the output has left the scrollback (a command that prints more lines
  at once than `scrollback_lines` holds loses its marks with them).
- **Attach File…** (`agent_attach_file`) asks for a path on the agent's host,
  relative to the agent's directory or absolute.
- **`@` and part of a path** in the input lists the files in the agent's
  directory that match it, on the agent's host, the best first (`@ma` finds
  `src/main.rs`; `@` alone lists them all). Up and down move, enter or tab
  attaches the highlighted file as a link and takes the `@` word out of the
  text, a click on a row does the same, and escape closes the list. Hidden
  files show only when what you type starts with `.`, and `.git`,
  `node_modules`, `target` and the like are never listed. What the
  project's ignore files leave out isn't listed either, as `git` and `rg`
  would leave it out: in a git repository each directory's `.gitignore`
  (the repository's root's too, when the agent works in a subdirectory)
  and `.git/info/exclude`, and `.ignore` (in the agent's directory and
  below, and in a repository up to its root), which wins over `.gitignore`. Your global excludes file isn't read, and an ignore file
  over 256 KiB is passed over, as are the ones past the first 2 MiB of
  them in one search. Attach File still takes an ignored file.
  An address such as `me@example.com` lists nothing, and a prompt
  sent with an `@` word you didn't choose from the list is sent as typed.
- **Dropping files** on an agent zone attaches them. A file that is an
  image by its bytes (whatever its name) is attached as an image, wherever
  the agent runs. Any other file is a link for an agent on this machine,
  and its text for one over SSH or in a container (a directory, or a file
  that isn't UTF-8 text, is refused).
- **Pasting** (ctrl-v, ctrl-shift-v or shift-insert) into an agent's prompt attaches the clipboard's
  text when it is long: more than 256 lines or 16 KiB, or more than the
  prompt's 256 KiB bound allows with what is already typed. It is kept whole
  as an attachment named `pasted text` (`pasted text 2` and on), a chip
  such as `pasted text · 300 lines` stands at the cursor, and the notice line
  says so. The chip is one character to the cursor, backspace and delete, so
  removing it removes the attachment, and removing the attachment removes the
  chip. Paste again at once, with no key, click or focus change between, and
  the chip is replaced by the text itself, typed in (a paste that would pass
  the prompt's bound says so on the notice line, and the chip stays; holding
  ctrl-v inserts the text once, as its first repeat, and the repeats after
  it do nothing). A Brindle command such as `/exit`
  with a chip in the input doesn't run, and the line beside the input says
  why. Sent, the agent gets the text before the chip, the pasted text
  as an attachment (embedded, or a link to its kept file for an agent that
  takes no embedded context, or over 64 KiB), then the text after it, in that
  order, and the message shows the chip in its place; a press on the chip
  opens the attachment. A prompt that holds only the chip is sent as it
  stands. Otherwise a paste attaches the clipboard's
  image, such as a screenshot, when it holds one; shorter text is typed,
  as before. **Paste Image** (`agent_paste_image`, no
  default key) attaches only the image, and says so when the clipboard has
  none Brindle can send (SVG, BMP and TIFF aren't sent).
- **Backspace** at the very start of the input removes the last attachment,
  the `×` on an item removes that one, and **Clear Attachments**
  (`agent_clear_attachments`) removes them all.

Enter with no text sends nothing, attachments or not, except for a pasted text's chip, which is sent by itself. On enter the
attachments go to the server first, in pieces: while they do, the prompt
input shows how much has gone ("sending attachments: 1 MiB of 5 MiB"), and
escape or the stop button stops the send, keeping the text and the
attachments. A queued prompt keeps its attachments, counted in its row, and
so does one held and sent again. In the conversation, a sent text or image
is a row under its message; a click opens it, read back from the server,
and closes it again. A long text's row shows its first 256 KiB and says
how long the whole is.

The server keeps each attached text and image in a private directory of the
session's on the agent's host, so the agent can read it again: under
`~/.cache/brindle/attachments` (on Windows `%LOCALAPPDATA%\brindle\cache\attachments`),
or where `attachments_dir` says, at most 64 MiB a session. A text is kept
exactly as sent. A text of at most 64 KiB is sent inside the prompt to an
agent that takes embedded context (every agent we know of); a longer one,
or any for an agent that doesn't, is sent as a link to its file. An image
is sent inside the prompt to an agent that takes images, and as a link to
its file to one that doesn't. The attachments stay while the session
lives, and for `attachments_keep_days` after it ends (0 removes them when
it ends):

```toml
[agent]
attachments_dir = "~/scratch/brindle-attachments"  # local agents
attachments_keep_days = 14                          # 0 to 3650

[[profiles]]
name = "Claude on A8"
type = "agent"
command = "npx"
args = ["-y", "@agentclientprotocol/claude-agent-acp"]
# An agent on a remote keeps its attachments there: its user's cache directory,
# or the remote's own attachments_dir.
remote = "a8"

[remotes.a8]
type = "ssh"
host = "a8"
attachments_dir = "~/att"
```

#### Where an agent starts

An agent profile without a `cwd`, opened from a window that has a tab (a
shortcut, the New Tab menu, the palette, or a split onto another host), asks
where first. The directory palette lists the active zone's directory when it
runs on the same host, the remote's `cwd` when the host is a remote that sets
one (marked `remote directory`), the directories recently chosen or started in
on that host (marked `not found` when one is gone: `picker_kill`, Ctrl+Shift+Delete by
default, forgets it), and home (named: your home directory here, `~` on a
remote, never the profile's or the remote's `cwd`). Type a path to list its folders (on the agent's
own host, so over SSH they are the remote's), Tab completes what they share,
and Enter starts the agent there: the path you typed is highlighted, not a
recent directory below it, until you move the highlight. A path that isn't a
directory can't be chosen. A directory under the host's home shows with `~`, on this machine and
on a remote alike, here, in the zone's breadcrumb (whose tooltip has the full
path), and in the conversations palette (while you type a full path, the
directory palette lists full paths); a remote's full paths show whole until
it is connected, and while its terminal server is from before it said its home
directory. A path written with `~` on a remote is kept so, and the zone, its
splits, and its new conversations start in the agent's own home there, which a
profile's `env` may set to another. Escape starts nothing. `brindle agent`, a profile with a `cwd`, a
restore, and a split on the same host (which keeps the zone's directory) never
ask. The zone shows its directory beside the context meter.

#### Asking for a directory

A profile's `ask_cwd` key decides whether its new zones ask in the directory
palette first, for terminal and agent profiles alike:

- absent: an agent profile asks when it sets no `cwd` (above); a terminal
  profile never asks;
- `ask_cwd = true`: every new tab or split of the profile asks, even when it
  sets a `cwd`, which is then the palette's first row, marked `profile
  directory`, and highlighted, so Enter accepts it (a split offers the split
  zone's directory as its `active zone` row);
- `ask_cwd = false`: it never asks, and starts where a new terminal tab would
  (the active zone's directory on the same host unless the profile sets a
  `cwd`, else the profile's, the remote's, or home).

The window's first tab, a restore, `brindle terminal` and `brindle agent`
never ask, whatever `ask_cwd` says. A directory chosen for a terminal is
listed as recent in the next palette of that host, agents' included, and the
tab starts there or not at all (see "Where a remote tab starts"). The
settings dialog's profile editor sets it as "Ask for directory": `default`,
`always` or `never`.

```toml
[[profiles]]
name = "Project"
cwd = "~/src"
ask_cwd = true     # ask every time, ~/src first
```

#### Earlier conversations

An agent that offers ACP's `session/list` can list the conversations it had
in a directory, newest first. Agent Conversations… (`agent_conversations`)
in an agent zone lists its agent's conversations in the zone's directory,
and Continue Agent Conversation… (`agent_continue_conversation`, from any
zone, listed when the config has an agent profile) lists them for the
agent profile you pick (asked when there are several, the active zone's
first). A profile that asks for its directory when it opens in a new tab
(`ask_cwd = true`, or an agent profile with neither `ask_cwd` nor `cwd`)
asks here too, with the same directory palette, and lists the conversations
of the directory you choose; with `ask_cwd = false`, or a `cwd`, it lists at
once, in the active zone's directory on the same host, else the profile's.
An agent zone's own Agent Conversations… never asks: it lists the zone's
directory. Neither has a default key. The list
reuses a ready agent of that profile and directory, else starts one that
waits for the choice, which must start in a directory you chose, so one that
has gone says so in the list instead of listing the home directory's. The
directory you chose becomes a recent one only once you open a conversation
from its list. Each row is the conversation's title (an untitled one
reads `Untitled` and the start of its id), with when it was last active,
and "open" when a zone shows it; "More…" loads the next page. Choosing a
conversation a zone shows goes to that zone; choosing another from a
stopped or choosing agent zone of the list's own directory continues it
there; from anywhere else, a stopped zone in another directory included, it
asks where: Split Right, Split Down or New Tab (escape goes back to the
list). Escape closes the list, and an agent started only for it.

An agent that exits, is lost or can't go on shows, beside the reason, up to
three buttons after the prompt input in tab order: Continue conversation
(when the agent can continue that one), Conversations… (the list, when it
can list) and New conversation (starts the profile again in a new session).
The Continue conversation button's command is Restart Agent and Continue
(`agent_continue`) in the command palette, listed only in a zone whose
stopped agent can continue; bound to a key and pressed in an agent zone whose
agent can't be continued, it changes nothing and the notice line says why
(the agent hasn't ended, or can't continue conversations). A terminal zone has
no such command.
A zone whose profile is gone from the config offers none. A tab opened with
`-c` or `-r`, or a zone whose choice was refused, shows the choosing screen:
its reason ("choose a conversation, or start a new one", "no earlier
conversation in …", or the agent's refusal) and the Conversations… and New
conversation buttons. A zone that is still choosing when Brindle quits is
closed, so it isn't restored. An agent that can't list says so in the list
instead of rows, as does a list the agent failed.

#### Commands and options

Typing `/` at the start of the prompt (after any spaces) lists the agent's
slash commands above the input, then Brindle's option commands; typing
narrows the list. Up and down move through it, enter or tab write the
highlighted command's name and a space, and escape closes it until the text
stops being a command; a press on a row takes it. An agent command is sent
when you send the prompt, as text. A row of Brindle's own (the option
commands below, `/exit`, `/clear` and `/rename`) carries a `Brindle` badge.

`/exit` is Brindle's own too: sent alone from an agent zone's prompt (or
`/brindle:exit`), it closes the zone as Close Zone does, ending the agent's
session, and nothing reaches the agent. While the agent is working or waiting
for a permission it asks first, as Close Zone does, with Cancel focused. The
tab's last zone closes the tab, and the window's last tab its window.
Typed in full, `/exit` and enter close the zone at once; a partial word
completes first. An agent command named `exit` is left out of the list,
since Brindle's wins. `/exit` needs the prompt input to take text, so a zone
whose agent is starting or has exited is closed with Close Zone or its ×.

`/clear` starts a new conversation with the same agent, keeping its options
(mode, model and the rest), and leaves the old one to the agent: an agent
that lists its conversations keeps it under Agent Conversations…, and the
notice line says so. The agent's process goes on; an agent that can't hold
a second conversation is started again for it, and if that fails the old
conversation stays, to be continued. While the agent is working or waiting
for a permission, or a prompt is still on its way, `/clear` asks first, with
Cancel focused; confirming stops the turn, or the prompt's uploads, then clears. A cleared zone drops its tab's manual title when it
is the tab's active zone. `/clear` is listed only when the terminal server
can clear (a server from before it can't).

`/rename Build` renames the conversation, and the tab takes the title: an
agent that takes a title (Claude, Codex) is asked directly, without a turn,
and one with its own `rename` command (Copilot) is sent `/rename Build` as a
prompt. `/rename` alone asks for the title in a prompt. It is listed only
where one of those works; elsewhere text starting `/rename` goes to the
agent as typed, and Rename Tab stays as it is.

The session's options (its mode, model, and anything else the agent
offers) show under the input; a press on one lists its choices, or flips a
toggle. Each option is also a command of Brindle's: `/mode plan` or
`/model sonnet` sets it at once, during a turn too, and `/model` alone lists
its choices. When an agent command has the same name, Brindle's is
`/brindle:model`, which always works. Agent Options… (`agent_options`)
lists the options and their choices, and Next Agent Mode
(`agent_next_mode`) steps the mode, wrapping; neither has a default key. A
new value shows once the agent takes it; a refusal says why on the
window's config line, or in the conversation when the agent refused. An
agent that stops takes its commands and options with it, and a continued
one brings its own. Some agents forget a conversation's model or mode when
they continue it (Claude its model, Codex and Antigravity both), so when Continue
conversation starts the agent again, the terminal server sets back each
value the conversation had and the agent's answer lost, model first, before
the zone shows the agent ready, with a notice for each. One the agent no
longer offers is a warning notice instead. A conversation continued into a
new session (`-c`, `-r`, one chosen from the list, or a tab whose session
was lost, after a reboot or a stopped terminal server) gets back the values
it last had in this Brindle the same way, each notice saying it was set
back as Brindle last had it. Brindle keeps each conversation's values, per
host, in `agent-options.toml` in the state directory, whatever the
profile's `remember_options`; a conversation Brindle never showed, such as
one started from the agent's own command line, starts with the agent's
values.

After the options, a Claude conversation shows a `Remote` button for Remote
Control, with which claude.ai/code or the Claude mobile app goes on with it.
The button has a dot while Remote Control is on, is muted while it is off,
and turns a spinner while it changes. Its menu opens the session's link,
copies it, and turns Remote Control on or off, which has to wait until
Claude isn't working. Escape stops a change that takes too long, and a second
press ends one that Claude doesn't answer. The command palette has the same as Turn Agent Remote
Control On, Turn Agent Remote Control Off, and Copy Remote Control Link (the
actions `agent_remote_control_on`, `agent_remote_control_off`, and
`copy_remote_control_link`; none has a default key), each while it applies.
Brindle says it is on only once Claude has: at a start, where Claude's own
`remoteControlAtStartup` setting may turn it on, or in its answer to
`/remote-control`. An answer Brindle can't read is shown in the
conversation, and the button then has no dot, since the state isn't known.
Typing `/remote-control` or `/remote-control off` still works, as a prompt.
The button's link goes to no log or screen dump of Brindle's; one that such
a typed command prints is part of the conversation, as any answer is.

Not yet: logging in from the zone (`agents-login`), going on after an agent exits (`agents-session-recovery`),
and ACP version 2
(`agents-acp-v2`), each a change of its own; nor the agent's file and
terminal access, or finding or selecting text in a conversation.

**Release note:** a Brindle from before agent tabs rejects a config with an
agent profile (`type` is an unknown key to it): it shows the error on its
config line and runs on the default settings. Keep agent profiles out of a
config that an older Brindle also reads.

#### Permission rules

Rules in the config answer an agent's permission requests, so that you
don't have to press Allow for each test run. `[[agent.rules]]` is for every
agent profile, and `[[profiles.rules]]` for the profile above it:

```toml
[[agent.rules]]
name = "no rm"
decision = "deny"
when = 'mentions("rm")'

[[agent.rules]]
name = "pushes"
decision = "ask"
when = 'mentions("push")'

[[profiles]]
name = "Claude"
type = "agent"
command = "claude-agent-acp"

[[profiles.rules]]
name = "tests"
decision = "allow"
when = 'runs("cargo test")'

[[profiles.rules]]
decision = "allow"
when = '.kind == "edit" and inside(.cwd)'
```

| Key | Is |
| --- | --- |
| `decision` | `allow`, `ask` (show it to you, also when another rule allows it), or `deny` |
| `when` | the filter: which requests the rule is for |
| `name` | optional, up to 80 characters, how Brindle names the rule |

A `deny` that matches wins, then an `ask`, then an `allow`. **Everything else
is shown to you, as without rules**, and so is every doubt: a `deny` or `ask`
rule that fails, a list with an error, a request that Brindle can't read
whole, one that asks for more than one thing, a plan, and one that names
Brindle's own files. A list has at most 256 rules and 64 KiB, and a filter
4 KiB. The config line names a rule that can't be used, with its line. Until
it is fixed no rule of either list allows anything, and the `deny` and `ask`
rules that can be read go on.

A rule that allows chooses the agent's option to allow once, and one that
denies its option to reject once, never one that lasts. The call's line in
the conversation says which rule it was: `Allowed by rule "tests"`.

**A filter** is written in jq's syntax, of which it can use a small part:
`.a.b`, `.[0]`, `.[]`, `|`, `,`, `//`, `and`, `or`, `not`, the comparisons,
`any`, `all`, `length`, `type`, `startswith`, `endswith`, `contains`, and
`ascii_downcase`. It has three functions of Brindle's, which look at the
whole request:

- `runs("cargo test")` is for allowing. It is true for one simple command
  that begins with these words, in the session's directory or below it. It
  isn't for `cargo test && rm -rf ~`, nor for any command with `;`, `|`, `$`,
  a redirect, or the like.
- `mentions("rm")` is for denying. It is true when the word stands anywhere
  in the command. A part of a command's options isn't a good thing to deny by:
  `rm -r -f`, `rm -fr`, and `rm --recursive` are written in many ways.
- `inside(.cwd)` is true when every path that the request names is in that
  directory. A path with `..`, or with a name below the directory that starts
  with a dot (`.git`, `.envrc`), isn't.

The fields of a request:

| Field | Is |
| --- | --- |
| `.kind` | `execute` for a command, `mcp` for an MCP tool, else `edit`, `read`, `delete`, `move`, `search`, `fetch`, or `other` |
| `.command`, `.directory` | the command, and the directory it runs in when the agent says one |
| `.paths`, `.locations` | the files it names; an `allow` rule sees them for a read, an edit, or a delete only |
| `.mcp` | `{"server": …, "tool": …}` |
| `.rawInput` | what the agent sent for the tool, in the agent's own words |
| `.title` | the title, which the model words |
| `.options` | the kinds of the options it offers |
| `.profile`, `.cwd`, `.host` | the profile's name, the session's directory, and `local` or the remote's name |

More filters:

```jq
.command == "cargo test 2>&1 | tail -20" and (.directory == null or .directory == .cwd)
.kind == "read" and inside(.cwd)
.mcp.server == "github" and .mcp.tool == "list_issues"
.kind == "fetch" and (.rawInput.url | startswith("https://docs.rs/"))
.host == "local" and runs("make")
```

Of the agents tried, only Codex says a command's directory, so a filter that
goes by it has to say what holds without one.

Brindle warns once, on the notice line, of a rule that may do what you didn't
mean, such as one that goes by a title.

After a `deny`, Claude goes on working. Codex, Copilot, and Antigravity end
their turn, as when you press Reject.

**The rules decide on the terminal server**, so they go on while Brindle is
closed. A conversation starts with the config's rules. A change of the config
applies at once, to later requests only, and to every conversation, a
detached one too, once Brindle is connected to its server. Each conversation
says that its rules changed. While a conversation has rules, a `Rules` button
stands after the options. It has a dot while they decide, and its menu says
how many there are, pauses them, and opens the config. While they are paused
every request is shown to you, `deny` or not, until you resume them. (Brindle's
own tool, with which an agent shows you files, is allowed before any rule is
looked at, paused or not. `brindle_tools = false` in the profile turns it
off.) The command palette has Pause Permission Rules and Resume Permission Rules (the
actions `agent_pause_rules` and `agent_resume_rules`; neither has a default
key). On a server from before the rules, everything is asked, and the button
says so. A session knows its profile by its name. When two agent profiles
have one name and either has rules, no rule allows anything for them, and
nothing is allowed for a profile or a remote that the config doesn't have any
more. That holds for a terminal server that two Brindles with two configs use,
too, such as a remote that two machines connect to: when one connects whose
config lacks a profile, the other's detached conversations of it ask about
everything until the other connects again. With a profile of the same name in
both, the last one to connect says the rules.

**What isn't protected.** Rules save you presses. They don't lock an agent
in. They guard against what the model chooses: a tool, its arguments, and
its texts. They also guard against an agent program that changes or makes a
mistake: what Brindle doesn't recognize, it asks you about. They can't guard
against an agent program that is itself hostile. It runs as you, and it
needn't ask at all. Also:

- An allowed program can do anything you can. `cargo test` runs the
  project's `build.rs`, its tests, and `.cargo/config.toml`, which the agent
  may be allowed to edit. Allowing edits in a project and one of its build
  commands is allowing any code.
- Such a program can also write the config, or answer permission requests at
  the server's socket itself, since it runs as the same user. That is so
  with no rules, too.
- `runs("cargo test")` trusts the `cargo` that the agent's shell finds. An
  alias or a function of that name comes before `PATH`, and on Windows `cmd`
  looks in the current directory first, so an allowed edit of `cargo.bat` in
  the project changes what the rule runs.
- **Any arguments after the words are allowed, and those of many programs run
  another program or write a file.** `cargo test --config FILE`,
  `git -c core.fsmonitor=PROGRAM status`,
  `git grep --open-files-in-pager=PROGRAM`, `git fetch --upload-pack=PROGRAM`,
  `rg --pre=PROGRAM`, `go test -exec PROGRAM`, `just --command PROGRAM`,
  `make SHELL=PROGRAM`, and `make CC=PROGRAM` run any program.
  `git diff --output=FILE`, `git log --output=FILE`, and `sort -o FILE`
  overwrite any file. A rule that looks as if it only reads can write. To
  allow one command and no other, name it whole with `.command == "…"`, and
  its directory.
- **`git status` runs a program too, with no argument at all**, when the
  repository's `config` names one (`core.fsmonitor`). Git takes any folder
  with `HEAD`, `config`, `objects`, and `refs` in it for a repository.
  `inside` refuses `.git`, but not a folder of the project with those names,
  so allowed edits and an allowed `git status` below them run any program.
- A fetch's `prompt` goes to a model with the page, and a rule for a URL
  allows any prompt. The one who writes the rule doesn't see it.
- `runs` takes a command that says no directory for one in the session's. An
  agent whose shell stays where a `cd` left it may not say.
- **`inside` doesn't follow links.** It goes by the path as it is written, so
  `docs/notes` is inside even when `docs` links elsewhere, and an allowed
  edit there changes a file outside the project. On Linux and in WSL it tells
  `/mnt/c/w/SECRET` from `/mnt/c/w/secret`, which Windows' own disks don't.
- A `deny` by a path's or a command's text finds that text only. A link, a
  variable, or a script reaches the same file by another name.
- What an agent does without asking never reaches a rule. A `deny` isn't a
  ban.

### Secrets

API keys and tokens that programs read from their environment belong in your
operating system's secret store, not in the config, a profile's `env` table or
a user-level variable. The config names a secret, and Brindle looks its value
up each time it starts a program that maps it and puts it in that program's
environment. No file Brindle writes (config, session state, checkpoints),
log or debug dump holds a value.

| | Linux | Windows |
|---|---|---|
| Store | the freedesktop Secret Service: gnome-keyring, KWallet, KeePassXC or whichever provider owns it | Credential Manager, each value encrypted with a key that only a Windows Hello verification (PIN or biometric) yields |
| Unlock | the provider's own prompt when you choose Unlock, or none when the keyring is already open (a login at the desktop opens it) | Windows Hello when you choose Unlock, once a run and again after each workstation lock (the first ever may ask twice: once to make Brindle's key, once to use it) |
| Without it | a notice on the tab and a window warning with Unlock, which checks again (a provider started after Brindle is found then, or at the next start); no fallback file keyring | the same, when Hello isn't set up |

Secret names are 1 to 64 letters, digits, `.`, `_` and `-`, compared exactly.
A secret that every program Brindle starts should get is listed in the
top-level `global_secrets`, and its variable is its own name, so it must be
a variable name too (a letter or `_`, then letters, digits or `_`). A remote
and a profile map variables to secret names in `secrets` tables:

```toml
global_secrets = ["GITHUB_TOKEN"]  # every program Brindle starts

[remotes.A8]
type = "ssh"
host = "A8"
secrets = { OPENAI_API_KEY = "openai-work" }   # programs on this remote

[[profiles]]
name = "home"
env = { MODEL = "small" }
secrets = { OPENAI_API_KEY = "openai-personal" }   # this profile's programs
```

| Scope | Plain values | Secret mappings |
|---|---|---|
| Global | none | `global_secrets` (a list of names) |
| Remote | none | `[remotes.NAME] secrets` |
| Profile | `env` | `secrets` |

A program's environment is built from `global_secrets`, then its
remote's `secrets`, then its profile's `env` and `secrets`, a later scope's variable
replacing an earlier one's, so the profile above gets `openai-personal`'s
value. A variable named in both `env` and `secrets` of one scope is a config
error naming the scope and the variable, and so is a value where a secret's
name belongs (`GITHUB_TOKEN = { value = "…" }`) or a `global_secrets` entry
that isn't a name. The old top-level `[secrets]` table is gone: Brindle
reports it on the config line and applies none of it, so move each entry
`VAR = "name"` to `global_secrets = ["name"]` after naming the secret
`VAR` (Set a secret under that name in Settings, or `brindle secret set VAR`),
or into a profile's or a remote's `secrets` table, which keep their form. Mappings reach local tabs,
remote tabs and agent zones alike, and a Continue conversation or an agent
restart looks the values up again.

Store the values in Settings, in the Secrets section (Set, Replace and
Delete; each secret's row shows its name and where it is used, a Global
switch that lists it in `global_secrets` at once, and a used name the store
doesn't hold is marked missing). While secrets are
locked the section still lists the store's names on Windows (on Linux only
the names your config maps, since Brindle never searches a locked
keyring), but Set, Replace and Delete wait for its Unlock; into a store holding no Brindle secret yet, the
first Save asks for the unlock itself. You can also store them from a shell:

```
pass show openai | brindle secret set openai
brindle secret list
brindle secret rm openai
```

`secret set` reads the value from standard input only (never an argument,
which a process listing would show), refuses a terminal and an empty input,
and drops one trailing newline. Usage errors exit 2, a failed store 1. The
command never shows an unlock prompt. On Windows `list` reads names from a
locked store too. When the store is locked to it (on Windows, always, since a
new process has no Hello key), `set` and `rm` hand the change to the running
Brindle, which makes it only while its secrets are unlocked; otherwise they
exit 1 with `secrets are locked; unlock them in Brindle`. So on Windows they
work only beside a running, unlocked Brindle. On Linux a locked keyring is
never searched (a provider such as KeePassXC may answer a search with its
own unlock window), so `list` hands over the same way.

Brindle never asks for an unlock on its own: the prompt (the provider's, or
Windows Hello) shows only when the store holds a Brindle secret and you
choose Unlock, in the window's warning, the command palette's Unlock
Secrets, the Secrets section's alert, or the Unlock button of a waiting
zone. Starts, session restores, reconnects, agents and limit reads read what
they can without one. While secrets are locked and the store holds a
Brindle secret, a program that maps one doesn't start: its zone shows an
overlay naming the variables it waits for, with Unlock (Check again while
the store is missing), and the window shows a warning with Unlock. One
unlock starts every waiting zone, in every window; a dismissed or failed
prompt leaves them waiting, and a zone you close starts nothing. A waiting
zone is restored as one waiting again. A limit reader isn't waited for: it
reads again at its next trigger once you unlocked. A store holding no
Brindle secret warns of nothing, since an unlock would give nothing, and
a mapped secret it lacks is simply unset. On Linux Brindle can't look into a locked keyring without
risking a prompt, so it goes by what it last saw there open (saved, as
`secrets` or `none` and nothing more, in its state directory's
`secrets-held`), or, before it has seen it open, by whether your config maps
a secret. A program already running keeps what it was started with. A mapped variable that isn't set is
left out of a local program's environment, so a value Brindle itself
inherited doesn't stand in for it (on a relay connection the remote's own
exported value stays). The unlock lasts until Brindle quits or the
workstation locks (where Brindle can tell: logind on Linux, the session lock
on Windows), and a lock while the prompt shows closes it. After a lock,
Windows needs Hello again at the next Unlock; on Linux the provider decides
whether its store stays open. If the provider locks its store on its own
(KeePassXC's idle lock, Seahorse), the next start waits and the warning
offers Unlock again.

**What this protects.** Values aren't found at rest, and Brindle offers no way
to show one: not in Settings, the command line, the palette, a log or a dump.
It does not hide a value from the program that receives it: a program that
has the variable can print it, and other processes of yours can read it from
`/proc/<pid>/environ` or with a debugger. Syncing secrets between machines,
and secrets in files or arguments, aren't covered.

### Clipboard

Ctrl-shift-c copies the selection and ctrl-shift-v pastes the clipboard. With
`copy_on_select = true`, finishing a drag-selection copies it too. Middle click
pastes Brindle's own primary selection. These settings apply to terminals
only: an agent zone's conversation copies only on Copy, and sets no primary
selection (see [Agent tabs](#agent-tabs)). With `right_click = "paste"`, a
right-click pastes the clipboard, over a selection too, which clears the
selection; with an empty clipboard nothing is pasted and the selection stays.

A program that reports the mouse (htop, or vim with the mouse on) gets the
clicks, right-clicks included, and copies and pastes in its own way. Shift
gives the mouse back to Brindle, so shift-drag selects and shift-right-click
pastes there.

A copy or paste made with the mouse shows a small label beside the pointer:
"Copied" with a copy icon, "Pasted" with a paste icon, or "Nothing to paste"
with a ban icon when a right-click found no text on the clipboard. It fades after about a second, and it takes
no clicks, so a click on it reaches the terminal.

On Windows, copied text has CRLF line ends, as Windows Terminal's copies do:
some applications, Excel cells among them, read a bare line feed as nothing. Text a program sets with OSC 52 is copied as
the program sent it. Paste sends each line end as a carriage return, which is
what terminal programs expect.

### Links

Hold ctrl over a URL (`http`, `https`, `file`, `mailto`, `ftp`, `ssh`, `git`, …)
or over text a program marked as an OSC 8 hyperlink: the link is underlined
and the pointer becomes a hand. Ctrl-click opens it with `xdg-open`, even in
programs that use the mouse themselves (vim, htop, tmux with `mouse on`).
Ctrl-clicks elsewhere still reach those programs. Trailing punctuation and
enclosing brackets aren't part of a link, and a URL that wraps onto the next
row is still one link. Ctrl-drag no longer block-selects when it starts on a
link; alt-drag still does. Links in an agent's messages take the same
ctrl-click, but those an agent wrote with a scheme other than `http` or
`https` ask first (see "Agent tabs").

A link is whatever a program printed, so Brindle opens only what it would
detect itself:

- **Schemes:** `http`, `https`, `ftp`, `file`, `ssh`, `git`, `gemini`,
  `gopher`, `ipfs`, `ipns`, `mailto`, `news` and `magnet`, in any case. An OSC 8
  hyperlink with another scheme (`vscode:`, `ms-settings:`, a Windows path
  such as `C:\tool.exe`) is underlined but not opened.
- **`file:` links:** only when the host is empty, `localhost` or this
  machine's name. On Windows a file is shown selected in Explorer instead of
  opened, so a click never runs a program; a directory opens in Explorer.
  Only a path on a drive letter (`file:///C:/…`) is taken there.
- **Quotes and spaces** in a link are percent-encoded before it is opened.

When a link isn't opened, or the opener fails, the line under the tab strip
says why, naming the link, and the terminal is left alone. The notice goes
after 10 seconds, or when you press its × button or run "Dismiss Notices"
(`dismiss_notices`) from the command palette; config errors on that line
stay until the config is fixed.

To open links with something other than `xdg-open`, set
`BRINDLE_LINK_OPENER` to a program; it gets the link as its only argument.
"Copy Link Under Mouse" (`copy_link`) in the command palette copies the link
under the mouse; it has no default key, so bind one if you want it.

### Find

ctrl-shift-f (or "Find" in the command palette) opens a find bar over the
focused terminal. Matches are highlighted as you type, and the current one is
scrolled into view.

| Keys in the find bar | Action |
|---|---|
| enter / shift-enter | next match up (older output) / down |
| alt-c | match case (off by default) |
| alt-r | regular expression (off by default: the text matches literally) |
| escape | close, and put the view back where it was |

The bar shows the current match's number, counted from the newest output, and
the total. Clicking the terminal leaves the bar open, so you can type into the
program while the matches stay highlighted. `find_next`, `find_previous`
and `find_close` can be bound to keys of your own. Themes can set the highlight
colors with `search_match_background`, `search_match_foreground`,
`search_focused_match_background` and `search_focused_match_foreground`;
otherwise they come from the theme's yellow.

**Breaking change:** ctrl-shift-p used to open the profile list and now opens the
command palette. The profile list is on ctrl-shift-space (the strip's `⌄` button
opens the profile menu instead); to get the old key back, bind
`"ctrl-shift-p" = "open_profile_picker"`.

### Session restore

Every launch reopens the tabs you had when Brindle last quit (the old
`restore_session` setting is ignored; restoring is always on), then opens
what it asked for (`brindle terminal`'s tab or `--attach`'s session) as the active tab:

- the window's size, its tabs in order, and its active tab;
- each tab's zone split tree, with each zone's own profile and host, each zone in its shell's last directory and the active zone focused;

On Linux, a local tab or zone gets its terminal server session back: the same
program, still running, with its screen and scrollback. A zone whose session
has ended since (after a reboot or `brindle-remote stop`, say) isn't restored:
the other side of its split takes its place, and a tab with nothing left is
dropped. When nothing at all is left, Brindle opens one tab with the default
profile. On Windows, shells start fresh in the recorded directory. A remote
zone gets its session back from its host once Brindle has connected to it, and
the host's other detached sessions open as tabs after the local ones. In a tab
across hosts each zone comes back on its own: a host that is slow or down
leaves its zones connecting or failed while the others work. Detached sessions
that are swept back rather than restored come back as one tab per host, each
with that host's zones. A state
file written by more than one window (before Brindle had one) comes back as one
window, with the first window's size.
`brindle --no-restore` skips restoring once, and leaves the detached
sessions alone.

The state is written to `~/.local/state/brindle/session.toml`
(`$XDG_STATE_HOME/brindle/`, or `$BRINDLE_STATE_DIR` when it is set) a second
or two after anything changes, and again on quit, so a crash or logout loses
at most the last couple of seconds. On Windows it is
`%LOCALAPPDATA%\brindle\session.toml`, and an elevated Brindle keeps its own in
`%LOCALAPPDATA%\brindle\state-elevated\`, so it runs beside an unelevated one as
a separate Brindle with its own session. The directories agents started in are kept beside it, in `recent-dirs.toml` (version 1, per host, the newest 20 each; the file belongs to the Brindle that owns the session, and one written by a newer Brindle is left alone). The option values agent profiles with `remember_options` remember are kept beside it too, in `agent-options.toml` (version 1, per profile, the newest 32 values each and the 64 profiles last written; written the same way and kept by `--no-restore`, its tables a Brindle doesn't know kept as they were, one that can't be read replaced at the next change, and one written by a newer Brindle left alone), with the values each conversation last had while its agent was ready (per host and conversation, the 128 last changed), which a continue into a new session brings. If a profile or directory has gone
since then, the default profile or the home directory is used. Closing the last tab forgets the
tabs, and quitting keeps everything that is open. A state that can't be saved,
such as one with a tab in a directory whose name isn't valid UTF-8, leaves the
file as it was, with a line in the log, until it can be saved again.

### Shell integration

Shells can mark their prompts and command output with OSC 133 sequences, or with
VS Code's OSC 633 (`A` to `D` are the same marks, `E` reports the command line and
`P;Cwd=` the directory), so a shell set up for VS Code's terminal works too. Brindle
ships scripts that do this for bash, zsh, fish and PowerShell. Load one at the
**end** of your shell's startup file, after your prompt theme and anything that
sets `PROMPT_COMMAND` or defines `prompt`:

```sh
eval "$(brindle --shell-integration bash)"    # ~/.bashrc
eval "$(brindle --shell-integration zsh)"     # ~/.zshrc
brindle --shell-integration fish | source     # ~/.config/fish/config.fish
```

```powershell
brindle --shell-integration pwsh | Out-String | Invoke-Expression   # $PROFILE
```

The PowerShell script works in PowerShell 7 and Windows PowerShell 5.1, and also
reports the current directory (OSC 7). On Windows, where Brindle can't read
another program's directory, that report is what a new tab and a restored tab
start in; without it they start in your home directory. Tools that report the
directory themselves with OSC 7, ConEmu's OSC 9;9 or OSC 633 `P;Cwd=` (oh-my-posh, starship and
the like, when configured to) work the same way. Only a directory on a drive
letter counts: a report of a network path (`\\server\share`) or a device path
is ignored, so map a drive to have new tabs follow you there.

The same scripts are in [`shell-integration/`](shell-integration/) if you'd rather
`source` a file. Brindle never edits your startup files or injects the scripts
itself. They only emit escape sequences, and terminals that don't understand
them ignore them. With a script loaded:

- **ctrl-shift-up / ctrl-shift-down** scroll so the previous or next prompt is at
  the top of the view. In a terminal without marks they still scroll one line.
  To keep line scrolling on those keys, bind `"ctrl-shift-up" = "scroll_line_up"`
  and `"ctrl-shift-down" = "scroll_line_down"`.
- **Select Last Command Output** and **Copy Last Command Output** are in the
  command palette, once the terminal has received a prompt mark, as Copy Last
  Command Line is (below); a terminal that has received none (a shell without
  the scripts, say) doesn't list them, and a key bound to them does nothing. They have no default key; bind
  `select_last_output` or `copy_last_output`. Copy leaves your selection alone.
- **Copy Last Command Line** (`copy_last_command`, no default key) copies the last
  command as you typed it. It is in the palette only once the terminal has received a
  prompt mark, so a shell with no script loaded doesn't list it, and a key bound to it
  does nothing there. The scripts report each line with OSC 633 `E` (fish 4
  reports it on its own output mark), so a right prompt or a wrapped line never gets
  in; without a report it copies the text between the command's `B` and `C` marks.
  bash reports a line only when it adds a history entry, so a command
  `HISTCONTROL` or `HISTIGNORE` leaves out is read from the screen instead.
- A thin red bar (the theme's red) marks prompts whose command exited non-zero.
  Turn it off with `mark_failed_commands = false`.

Marks follow their text as it scrolls, reflows on resize, and is cleared. bash needs 4.4 or newer
for output marks. fish's script doesn't mark where the command line starts, so a
failure bar covers only the first line of a multi-line fish prompt.

### Desktop notifications

Programs can raise a desktop notification with OSC 9 or OSC 777, and a bell
raises one too:

```sh
printf '\033]9;Build finished\a'                  # OSC 9: a message
printf '\033]777;notify;Tests;12 passed\a'        # OSC 777: title and body
sleep 3; printf '\a'                              # a bell; switch tabs meanwhile
```

By default a tab notifies only when it isn't in front of you: it's a background
tab, or its window isn't focused. The notification's title names the tab, and
clicking it raises the window and switches to that tab. ConEmu's numbered
`OSC 9;N` commands (progress `9;4`, working directory `9;9`, …) never notify.
Bells notify at most once every 5 seconds per tab, and programs can send a
burst of three, then one every 2 seconds, so a bell storm can't flood the
desktop. Configure it in `config.toml`:

```toml
[notifications]
bell = true          # bells
osc9 = true          # OSC 9
osc777 = true        # OSC 777
osc99 = true         # kitty's OSC 99, see below (off: no replies either)
osc7501 = true       # program status (OSC 7501), see below
agent = true         # agent tabs: a permission, a finished turn, a failure
when = "unfocused"   # or "always"
```

An agent tab notifies when its agent asks for a permission (with the request's
title), ends a turn normally (`Done`) or fails (with the failure's message),
titled with the agent's name and the tab's. The same focus rule and rate limits
apply, and a conversation replayed when Brindle attaches to it again notifies
nothing. `notifications.agent = false` keeps the tab's status dot and drops the
notifications.

The `[agent]` table's `tool_details` and `tool_details_when_done` are gone:
a tool call's detail opens in its sheet. A config that still sets them
loads, and its config line names them as ignored until you delete them.

An agent's plan starts closed, one line; `plan_details = "open"` in the
`[agent]` table shows its items at once. Opened or closed by hand, it stays so
in that zone.

How many of Brindle's own notices the conversation draws is `transcript`, in
the same table:

```toml
[agent]
transcript = "normal"   # "quiet", "normal" or "verbose"
```

`verbose` draws every notice; `normal` leaves out Brindle's own bookkeeping
(how many commands or options were kept, permission options left out, content
items it couldn't read); `quiet` also leaves out information, and keeps
warnings and errors. Messages, tool calls, permissions and plans are drawn at
every level, and a hidden notice stays in the log. A saved change applies to
the open zones, and **Toggle Detail Notices** in the command palette (the
action `toggle_detail_notices`) draws or hides a zone's hidden notices until
the zone closes.

After a turn, an agent that can predict your next prompt (Claude, through
claude-agent-acp, and Codex, through codex-acp) offers it as a button above
the prompt input; a press sends it, leaving what you typed as it is. Each
prediction costs the agent one more model request per turn, so
`prompt_suggestions` in the same table turns it off:

```toml
[agent]
prompt_suggestions = false   # default true
```

Written either way, the key also sets Codex's own
`CODEX_ACP_PROMPT_SUGGESTIONS` to match when Brindle starts an agent, unless
the profile's `env` sets it; left out, Codex keeps its own default.

A saved change hides the button in the open zones at once; the agent stops
predicting from the next session Brindle starts or continues.

A zone in a git repository shows its git state in the first part of the line
above the prompt input, right after the directory: the repository's name
(below its top level), the branch, a linked worktree, how far it is ahead of
or behind its upstream, the lines added and removed, and how many files
changed. The line reads

```
~/src/brindle (main) (wt paste) (↑2) (+19 −4) (●3)  ›  Main conversation ⌄  ›  1 task ⌄
```

and in a narrow zone gives up the details first, then the directory's
words, and then the directory itself, so the git state stays first:

```
…/brindle (main)  ›  Main conversation ⌄  ›  1 ⌄
```

Hover or focus the git state for a card with the details; tab reaches it
first on the line, before the conversation and tasks menus. The terminal server on the agent's host reads the state when the
zone opens or gains focus, and after the agent's tool calls, at most once
every 5 seconds a directory. `no git`, `git error` and `git slow` say why
there is nothing to show.

Those reads run `git status` and `git diff-index` with the repository's own
config, as any `git status` there would: an fsmonitor hook runs, and a clean
filter runs on files whose stat data is stale. `git_command`, set only in
the config file, is the program the reads run and any words to put before
each read's own arguments, the program first:

```toml
[agent]
git_command = ["git", "-c", "core.fsmonitor=false"]   # default ["git"]
```

It applies to every host, local and remote, from the next read; a program
the host hasn't got shows `no git`. The program is a bare name, looked up on
the host's `PATH`, or an absolute path (`/opt/git/bin/git`, `C:\Git\cmd\git.exe`);
a relative path such as `./git` or `bin/git` would name a different file on
each platform, so it is refused. An empty list, an empty program, a relative
path, more than 16 words, or a word over 4096 bytes or holding a NUL is a
config error, which the config line shows while Brindle uses the defaults.

#### kitty's notification protocol (OSC 99)

Programs that speak [kitty's desktop notification protocol][osc99] can do more
than raise a notification. Brindle supports:

- **Titles and bodies, in chunks** (`d=0` holds a notification for more), plain
  or base64 (`e=1`, cut anywhere between chunks), named by `i=`.
- **Updates and closes:** a notification with the id of one still open replaces
  it; `p=close` closes it, and `p=alive` lists the terminal's open ids.
- **Clicks:** `a=focus` (the default) raises the window and shows the tab, as for
  other notifications; `a=report` writes `ESC ] 99;i=<id>; ESC \` back to the
  program; `a=-focus` leaves the window where it is. `c=1` reports the close too.
- **Buttons** (`p=buttons`, labels separated by U+2028, up to 4): shown as
  freedesktop actions where the notification service shows them, and as toast
  buttons on Windows. With `a=report`, pressing button N writes
  `ESC ] 99;i=<id>;N ESC \`, without raising the window. Some services hide or
  fold actions, so a program asking a question should keep its tab as a fallback.
- **When and how:** `o=unfocused` and `o=invisible` can only make a notification
  quieter than `when`; `s=silent` (base64) shows it without a sound; on Linux,
  `u=` sets its urgency and `w=` its timeout.
- **The query** `p=?`, answered with what Brindle supports there.

Icons, named sounds, application names and types are ignored. Replies go only to
the program's own terminal.

```sh
printf '\033]99;i=build:d=0;Build\033\\\033]99;i=build:p=body;running\033\\'
sleep 5
printf '\033]99;i=build:d=0;Build\033\\\033]99;i=build:p=body;3 failed\033\\'  # updates it
printf '\033]99;i=build:p=close;\033\\'                  # and closes it
```

[osc99]: https://sw.kovidgoyal.net/kitty/desktop-notifications/

#### Program status

Programs that speak the [Program Status Protocol][osc7501] (OSC 7501: Claude
Code, Codex, Terraform, Homebrew, …) tell Brindle what they are doing, and each
tab shows a dot before its title for it: yellow while the program is **blocked** on you (a
permission, a question, a login), red when it **failed**, green when it is
**done** with something you haven't looked at, and grey while it is **working**.
A `blocked`, `done` or `error` report also raises a desktop notification, with
the program's message when it sent one. `working` and `blocked` end at the
program's next shell prompt or when it exits; `done` and `error` stay until you
type into that tab. Brindle answers the protocol's `OSC 7501 ; ?` query, so
programs that check first know to report. Any shell can report:

```sh
status() { printf '\033]7501;state=%s:msg=%s\033\\' "$1" "$(printf %s "$2" | base64 | tr -d '\n')"; }
status working "Syncing photos"
rsync -a ~/Photos backup:/photos && status done "Photos synced" || status error "rsync failed"
```

`notifications.osc7501 = false` keeps the dots and drops the notifications.

[osc7501]: https://gist.github.com/mitchellh/7acae3abd8355c1c00287d67e96c913a

#### Progress

Programs that report progress with ConEmu's `OSC 9;4`, as Windows Terminal and
Ghostty show it, get a 2-pixel bar along the bottom of their tab, and of their
zone's header in a split tab. The tab shows its most pressing zone: an error,
then a pause, then the least far along, then one of unknown length.

```sh
printf '\033]9;4;1;30\033\\'   # normal, 30%: the muted foreground, a third of the way
printf '\033]9;4;2\033\\'      # error, at the last percent: the theme's red
printf '\033]9;4;4;50\033\\'   # paused, 50%: the theme's yellow
printf '\033]9;4;3\033\\'      # under way, length unknown: a faint bar across the tab
printf '\033]9;4;0\033\\'      # done: no bar
```

The bar also goes at the next shell prompt (with shell integration), when the
program exits and on a reset, and a detached tab keeps it in the terminal
server. It never notifies.

Recent cargo releases report build progress this way only in terminals they
recognise (Windows Terminal, ConEmu, Ghostty, WezTerm), not yet Brindle, so
turn it on for Brindle with `CARGO_TERM_PROGRESS_TERM_INTEGRATION=true` or in
`~/.cargo/config.toml`:

```toml
[term]
progress.term-integration = true
```

winget reports its downloads and installs the same way.

#### Context badges

systemd 257 and later announce where a terminal's output comes from with
OSC 3008, the UAPI group's [context signalling][uapi15]: `run0` (elevation),
`systemd-nspawn` and `machinectl` (containers and VMs), ssh logins with
systemd on the far side, and more. Brindle keeps each terminal's stack of
contexts and shows the innermost notable one as a badge after the tab's title
(the active zone's), and after each zone header's title in a split tab:

- an elevation or privilege change (`elevate`, `chpriv`), or a login session
  whose target user is `root` (what `run0` reports): a warning icon in
  the theme's yellow, with no name beside it; resting the pointer on it shows
  the target user ("Running as root"). Brindle leaves what the program shows
  itself alone: `run0` tints the background red and puts a glyph in the title;
- a remote host (`remote`), a container or a VM: `user@host`, the host, or the
  container's or VM's name, in the muted foreground.

On Windows the elevation badge comes from the system instead. A local tab whose
foreground program runs elevated shows the same warning icon, and resting the
pointer on it shows "Running as Administrator". Brindle reads the token of the
tab's newest child process, so a program started as administrator from the
tab's shell shows it, whether Brindle runs elevated or not. Windows `sudo` in
inline mode doesn't: its elevated shell is no longer a child of the tab's
process by the time its prompt shows, so the badge shows for about a second at
most. An elevated Brindle's tabs show it too, since their programs
are elevated. It takes precedence over any context a program announces, so
a program can't swap the warning for a muted label. It comes up within about
a second of the program's start and goes within about a second of its exit,
as the tab's title does. A program started elevated in its own window
(`Start-Process -Verb RunAs`) counts too, while it runs as the tab's newest
child. When Brindle can't read a program's token (a process it isn't allowed
to open), no badge shows, so an elevated program can go unmarked.

Shell and command contexts, and sessions for any other user, show no badge. Labels are cut to 24
characters, and a narrow tab cuts its title to 8 characters before it cuts a
label badge.

```sh
printf '\033]3008;start=a1;type=elevate;user=me;targetuser=root\033\\'  # a yellow warning icon
printf '\033]3008;start=s1;type=session;targetuser=root\033\\'          # what run0 sends: the same icon
printf '\033]3008;start=c1;type=container;container=web\033\\'          # "web", muted
printf '\033]3008;end=a1\033\\'   # ends a1 and everything started inside it: no badge
```

Contexts outlive resets, prompts and full-screen programs; they end when their
program sends the end, or when the terminal's program exits. A detached tab keeps
them in the terminal server. Up to 32 nest, and malformed sequences are ignored.
A context whose end never arrives (an ssh connection that dropped) keeps its
badge until the zone's program exits.

The badge is informational: any program can print these sequences, so a badge
can be spoofed, and Brindle grants nothing on the strength of one.

[uapi15]: https://uapi-group.org/specifications/specs/osc_context/

On Windows, notifications are toasts from "Brindle". Brindle registers that name
for your user account the first time it shows one (under
`HKCU\Software\Classes\AppUserModelId\Brindle.Terminal`), so toasts work without
a Start Menu shortcut too; `brindle --uninstall-desktop` removes the entry.
Clicking a toast brings its window to the front with its tab active. If Windows
won't hand Brindle the foreground, the taskbar button flashes instead. Turn
Brindle's toasts off or on under Settings > System > Notifications; while they're
off, Brindle logs one warning and carries on.

### Pointer shapes

Programs that use the mouse can set the pointer over their terminal with
OSC 22, xterm's sequence with [kitty's extensions][kitty-pointer]: a stack per
screen (primary and alternate) of up to 16 shapes, and queries.

```sh
printf '\033]22;ew-resize\033\\'          # set: replaces the top of the stack
printf '\033]22;>pointer\033\\'           # push
printf '\033]22;<\033\\'                  # pop
printf '\033]22;\033\\'                   # Brindle's own pointer again
printf '\033]22;?pointer,wait\033\\'      # query: the reply is ESC ] 22 ; 1,0 ESC \
printf '\033]22;?__current__\033\\'       # the shape set now, or 0
```

As in kitty, a set or push applies each listed name in turn (`>a,b` pushes
both, `=a,b` leaves `b`), and skips names Brindle can't show. It shows
`default`, `text`, `vertical-text`, `pointer`, `crosshair`, `grab`,
`grabbing`, `not-allowed`, `no-drop`, `alias`, `copy`, `context-menu`,
`ew-resize`, `ns-resize`, `e-resize`, `w-resize`, `n-resize`, `s-resize`,
`nwse-resize`, `nesw-resize`, `col-resize` and `row-resize`; there is no
`wait`, `progress`, `help`, `cell`, `move`, `zoom-in` or `zoom-out` pointer to
show, and queries answer `0` for them. `__default__` answers `text` and
`__grabbed__` `default`.

The shape applies over the terminal's grid only, never the tab strip or zone
headers. A ctrl-hovered link still shows the hand, and dragging a selection
the text beam. With no shape set, the pointer is Brindle's own: the arrow while
the program reports the mouse, the text beam otherwise. A reset and the
program's exit empty both stacks, and an attached or reconnected tab starts
with Brindle's own pointer (the terminal server doesn't keep the stacks).

[kitty-pointer]: https://sw.kovidgoyal.net/kitty/pointer-shapes/

### Using tmux

tmux is an ordinary program here. A profile whose command is `tmux` opens it in
a tab, and tmux's prefix and bindings work as they do in any terminal:

```toml
[[profiles]]
name = "tmux"
command = "tmux"
args = ["new-session", "-A", "-s", "main"]
```

`new-session -A` attaches to `main` if it exists and creates it otherwise.
Brindle's terminal server already keeps ordinary tabs alive across quit, so the
tmux running in such a tab keeps going when Brindle quits.

### Upgrading from a version with tmux support

Versions with tmux support had control mode and classic tmux profiles. Those
settings are gone: a config that still sets `tmux_session_end` at the top level,
or `tmux`, `tmux_session` or `tmux_args` in a profile, still loads, and Brindle
logs one warning for each such key and ignores it. Saved tmux tabs are skipped
on the first launch, and the other tabs restore as before.

A profile that used tmux opens its plain shell until you give it the command.
Replace its tmux keys with two lines:

```toml
command = "tmux"
args = ["new-session", "-A", "-s", "main"]
```

If the profile used `tmux_args` for its own server, put those options first in
`args`, for example `["-L", "work", "new-session", "-A", "-s", "work"]`.

## License

MIT or Apache-2.0, at your option.
