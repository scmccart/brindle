---
paths:
  - "remote-agent/src/**"
  - "remote-agent/build.rs"
  - "remote-agent/Cargo.toml"
trigger: glob
globs: "remote-agent/src/**, remote-agent/build.rs, remote-agent/Cargo.toml"
description: "Rules for brindle-remote-agent: server core, holder, relay, platform seams, module bands, and ACP."
---
# brindle-remote-agent: the terminal server's roles, the relay, the CLI

You are editing the `brindle-remote` helper, which holds the user's running programs. Read `docs/architecture/process-architecture.md` and `docs/architecture/ports-and-adapters.md` before non-trivial changes, then `railway-oriented-programming.md`.

- The holder parses nothing and has no policy; what it stores is opaque bytes the server core owns. Don't add features to it (`process R1`).
- Session state in the server core must survive a core restart: checkpoint it or send it with `SET_META`, or say what a restart does to it (`process R2`).
- A call on outside data is confined per session; a panic breaks one emulator, not the server (`process R3`).
- `server/core.rs`, `server/core/` and `server/holder.rs` name no `libc::`, `windows::` or `std::os::` item. What they need from the system is an item in `server/platform/{unix,windows}`, under the same name in both (`ports R5`).
- Platform modules are thin: they gather, translate handles and call. What they decide is in an ungated pure module beside them, tested on every platform: `server/platform/{ready_arg,ensure_dir,pipe_state,wait,piped,follow,small}.rs` (`piped`: a pipe session's Windows flags, handle list and job, its program and the batch-file hint, its hang-up steps; `follow`: how a path that isn't trusted is followed to its file), `conpty/{cmdline,choice,hosts}.rs` (`launch_line`, the program, the environment, which ConPTY, which processes a hang-up ends) and `pty/{program,stat}.rs`. A new decision goes into one of them, or a new one in `fcis`'s "Whole pure modules" table and `PURE_MODULES` (`ports R7`, `fcis R7`).
- The relay runs on Linux only: `relay` (and `liveness`) are declared under `target_os = "linux"`, and every other platform, macOS included, refuses `relay`. Platform `cfg`s in production code stay in their seams: `server/platform/`, `pty`, `conpty`, the relay's `server/relay.rs` and `liveness.rs`, and `server/picture.rs`, with the files on `docs/architecture/README.md`'s `ports R4` row excepted until `port-to-macos` (`ports R4`).
- One thread per role on the readiness loop; handlers do IO through a source's owner; queues have marks; closes are graceful (`process R8`–`R10`). R8's bounded workers make progress in each run when they re-queue themselves, and readers of an agent's files refuse non-regular files before opening them.
- Only `brindle-remote thumbnail` (`server/picture.rs`, Linux only) decodes an image, and only once it has shut itself in: no step of `shut_in` may be skipped or made optional, and its list of system calls says why each one is there (`process R8`). A step or a call that changes, changes in its tests too: `server/picture.rs`' own, which say the list again, and `tests/mcp/small_picture.rs`, which has each step fail.
- Liveness is stamped on the reader thread, never where output is copied (`process R18`).
- No `gpui`, no `anyhow`, no dependency beyond the five shared crates it builds on (`brindle-remote-protocol`, `brindle-rules`, `brindle-term-core`, `brindle-transcript`, and, on Linux only, `brindle-pictures`), `agent-client-protocol-schema`, `similar` (only in `src/acp/diff.rs`), `libc`, `windows` and `embed-resource` (`ports R3`).
- ACP is decoded only in `src/acp/`: no other file names `agent_client_protocol_schema`, so the core's shell reaches ACP through `acp::reduce` and never decodes it itself (`ports R3`). Transcript events are built and encoded with `brindle-transcript`, never redefined here.
- One module per ACP version (`ports R14`): `acp/v1/` alone names `agent_client_protocol_schema::v1` and v1's method and field names; the session's `Dialect` is matched only in `acp/dialect.rs`; the reducer (`acp/reduce/`), `acp/rpc.rs` and the checkpoint (`acp/checkpoint/`) read `acp/forms.rs` and `acp/envelope.rs`, never a version. A version's error codes are read only in its module; the shared code matches `forms::Failure` from `Dialect::failure`. A new message is a form in `forms.rs`, a `Dialect` method, and that version's decoder or encoder.

If the app needs something from here, move it to `brindle-remote-protocol`, `brindle-term-core`, `brindle-transcript`, `brindle-pictures`, or `brindle-rules`: the app never depends on this crate.

- Keep dependencies within or down the helper's bands (`ports R15`: `server` → `acp`/`agent_files`/`usage`/`conpty`/`liveness` → `pty`, and `server/core` and `server/holder` never name each other).

Enforced by: `tests/architecture.rs` (`acp_versions_stay_in_their_modules`, `acp_error_codes_stay_in_their_version`, `the_server_core_and_holder_name_no_platform_type`, `platform_cfgs_stay_in_their_seams`, `helper_modules_stay_in_their_bands`, `the_neutral_code_is_never_gated`, which keeps the pure modules beside the seams free of platform `cfg`s, `the_pure_modules_read_nothing_ambient`, `crates_below_the_app_name_only_their_allowed_dependencies`, `only_the_acp_modules_name_the_schema_crate`) and the real-role tests in `remote-agent/tests/`.
