# Performance suite

`tests/perf/` is a separate opt-in target that reports numbers rather than pass/fail, so it isn't part of e2e ([`e2e.md`](e2e.md)):

```sh
cargo build --release                              # it times target/release/brindle
BRINDLE_PERF=1 cargo test --test perf              # every case (opens windows: ask first)
BRINDLE_PERF=1 cargo test --test perf -- --self-test
BRINDLE_PERF=1 cargo test --test perf -- --list --shard 1/2  # every 2nd selected case, from the 1st
```

## Cases

- `latency-shell` (`--latency-bench`).
- `throughput-brindle` (vtebench at a pinned commit, fetched into `target/perf-tools/vtebench`).
- `agent-markdown-stream` (`tests/perf/agent.rs`): the fake ACP agent, found through `tests/common/fake_agent.rs` beside the release build, holds a 64 KiB Markdown reply with a 1,500-line fence behind a gate the case opens once the agent has the prompt, then sends it in 2,048 32-byte `agent_message_chunk`s, and in a second run as one chunk; each time runs from the gate to Brindle's exit, a `--wait-for` of the reply's last line then `--action quit`, so both include one step interval (1 s); `summary.toml`'s `[stream]` table keeps both times and their difference. The agent writes its chunks back to back, so Brindle's pacing merges them into a few absorbs: it measures a burst. A third run, `trickled` (OpenSpec change `agents-absorb-cost`), sends the same chunks with `pace 10`, about 20.5 s, a reply trickling in; the streamed and trickled runs set `RUST_LOG=brindle=debug,warn` and read the zone's `agent renders=N bytes=B` line (logged when the zone is left) from `brindle.log`, kept as `streamed_renders`, `trickled_renders` and their bytes beside `trickled_ms`. It skips without the fake agent, and stops its terminal server between the runs, keeping each run's server log in `streamed/`, `whole/` and `trickled/`.
- `agent-latency-quiet` and `agent-latency-trickle` (`agents-absorb-cost` decision 9): a `Shell` tab with the agent split beside it, the prompt sent once the zone is ready, focus back in the shell, then `--latency-bench`, beside an idle zone and beside one whose 64 KiB reply trickles in with `pace 10`; the trickle case records `stream_outlasted`, whether the reply still streamed when the bench ended, from a file the agent writes after its last chunk.
- `agent-latency-table` (OpenSpec change `agents-markdown-long-blocks`, decision 1): the same layout beside a zone whose reply holds a 1,000-item numbered list and ends with a 1,000-row, 4-column table, in view, its turn held running behind a gate the case opens after the bench, so the working row's motion redraws the window as the bench types.
- `agent-attach-long` (also `tests/perf/agent.rs`, OpenSpec change `agents-log-paging`): a live run shows a conversation of 1,900 8 KiB thoughts, each followed by a short message, about 15 MiB, under the server's 16 MiB log limit, and quits, leaving it detached; a second launch restores its tab, attaching it, and quits one step interval after a `--wait-for` of its last entry; `summary.toml`'s `[attach]` table keeps the time from that launch to its exit. It skips without the fake agent.
- `agent-tool-output` (OpenSpec change `agents-tool-content`, flag 13): the agent starts a command's tool call, its row open, then behind the gate sends 1 MiB of output in 256 4 KiB `terminal_output_delta`s in `_meta`, in a second run as one, and in a third (`small`, OpenSpec change `agents-checkpoint-deltas`) in 32,768 32-byte ones, then the exit; each time runs from the gate to Brindle's exit on a `--wait-for` of the output's last line, which the row's kept 64 KiB holds, and `summary.toml`'s `[stream]` table keeps all three, as `agent-markdown-stream`'s. It skips without the fake agent.
- `agent-tool-heavy` (`agents-checkpoint-deltas`): behind the gate the agent makes 3,000 tool calls, each a `tool_call`, a permission request it withdraws with `$/cancel_request` and a completing update, then writes one 8 MiB `tool_call_update` line in 64 KiB `send-part` pieces, then a last message; the time runs from the gate to Brindle's exit on a `--wait-for` of that message, one step interval included, and `summary.toml`'s `[tool_heavy]` table keeps it. It skips without the fake agent.

## Runs

- Under `scripts/with-xvfb`, which sets `BRINDLE_PERF_DISPLAY` to its display, the cases open no windows on the desktop.
- Each run goes to `target/tmp/perf/<UTC time>/` with a `summary.toml`. `BRINDLE_PERF_BASELINE=<run dir>` prints changes against an earlier run.
- Each case runs in a terminal server of its own, `/tmp/brindle-perf-<pid>-<n>`, with `BRINDLE_NO_SCOPE=1`, and is stopped and checked as e2e cases are: a role left running or run in a systemd scope fails the case, keeping its numbers out of `summary.toml`. The suite needs `brindle-remote` beside the release binary (`cargo build --release` builds it) and stops when it is missing or older than its sources. The run notes say `server = "private per case"`, which tells runs from before this apart (they used the user's server).
- Filters, `--list` and `--shard K/N` (round-robin after the filters) select cases as in e2e.
- `tests/common/` holds what both suites share (`Result`, `ensure!`, the case selection `Selection` with `parse_shard`/`take_shard` and their self-test, and `server.rs`: the isolation, server directories, helper check and stop step; `winproc.rs` on Windows).
- Latency probes live in `src/latency.rs`. They are a GPUI global that exists only with `--latency-log` or `--latency-bench`. A probe completes on the paint whose grid includes output newer than the key, tracked by each `Terminal`'s `OutputMarker`, so repaints the key itself causes don't count.
