# Tasks

Before starting:
- The user has said to build it (design.md, "Decisions", 1). Until then, none of this is to be started.
- Never run `cargo fmt`: the repository isn't rustfmt-formatted.
- Tests that make scopes run only with `BRINDLE_SCOPE_TEST=1`, which CI sets. Never provoke memory pressure outside a limit on the test's own cgroup.

## 1. Shared contracts and pure code

- [ ] 1.1 Add `oomd` to the holder protocol's `Exited` and `ExitStatus` in `remote-protocol/src/holder.rs`, left out when false, and to its module doc. Verify with transcripts (with and without it, the old bytes unchanged) and the fuzz test.
- [ ] 1.2 In `remote-protocol/src/scope.rs`, add `Needs`, `Delegate=memory` for a holder in the one question and the scope, and `BRINDLE_HOLDER_UNIT`, set on a yes and removed otherwise. Verify with unit tests of each command's arguments and environment, and that a core's are as before.
- [ ] 1.3 Add `remote-agent/src/server/platform/divide.rs`, pure: `own_scope`, a session's directory name, and the reading of `user.oomd_ooms`. Verify with unit tests: the unit matches, another unit, no variable, a cgroup v1 or hybrid listing, a path already divided, and values that are `0`, a number, empty, and not a number.
- [ ] 1.4 Add `Place` beside `PtyCommand` in `remote-agent/src/pty.rs`, and the seam's items for both platforms, Windows' answering "shared". Verify that `cargo test -p brindle --test architecture` passes.

## 2. The holder

- [ ] 2.1 Write `platform/unix/divide.rs`: divide the scope, make and open a session's cgroup, remove it, and read and set the attributes. Verify with unit tests over a plain directory that stands in for the cgroup tree: the order of the steps, and each step failing.
- [ ] 2.2 Join a `Place` between fork and exec in `pty/unix.rs` and `platform/unix/piped.rs`, with a failed join ignored. Verify with unit tests: the child writes `0` to the given file, and a file that refuses it leaves the program running with its own arguments, `-bash` as its name, and its terminal.
- [ ] 2.3 In `server/holder.rs`, divide before `daemonize`, give each start its place, remove a place when its session is forgotten, try the ones left again, and report `oomd`. Verify with real-process tests that a holder with no scope starts sessions as before, and that a missing program still answers `SPAWN_FAILED`.
- [ ] 2.4 Pass `Needs` through `daemon::start_role` and the `scoped` role. Verify by extending the real-process tests over a stand-in `systemd-run`: a holder asks for both properties, a core for one, and a refusal or a late answer costs both and starts the role once.
- [ ] 2.5 Add a sentence to `process R1` that names the holder's cgroups, in the commit that makes it true.

## 3. The core

- [ ] 3.1 Add `ProgramEnd::EndedForMemory`, made where `EXITED` and a held session's `exit` are read, and its `EXIT` with `lost`. Verify with unit tests of the fates, and a transcript of the `EXIT`.
- [ ] 3.2 Add the agent's notice: extend `policy::process_end` and step each member with it after the exit. Verify with unit tests: alone, with others, hung up by the server, and killed by hand.

## 4. With real scopes

- [ ] 4.1 Extend `holders_and_restarted_cores_run_in_scopes_of_their_own` (`remote-agent/tests/core.rs`): `unit_of` finds the scope anywhere in the path, and the assertion that programs share the holder's cgroup is turned round. Verify, with `BRINDLE_SCOPE_TEST=1`, every scenario of "A session's programs have a cgroup of their own", "The holder is left out of systemd-oomd's choice", and "Programs that outlive their session keep running".
- [ ] 4.2 In the same opt-in tests, set `user.oomd_ooms` on a session's cgroup and write `1` to its `cgroup.kill`, in place of the daemon. Verify the `EXIT`'s `lost` for a client that is there, one that was away, and one that returns to a new core; that the other sessions run on; and that without the attribute it is an exit.
- [ ] 4.3 Do the same for the fake ACP agent's process with two sessions, and for a command that it runs through `terminal/create`. Verify the logs' entries and the answer to the wait.
- [ ] 4.4 Let `scoped_unit` (`tests/common/server.rs`) find the unit anywhere in the path, so that the e2e and perf suites still see a role that ran in a scope. Verify with its self-test and a divided path.

## 5. The window

- [ ] 5.1 Verify, with a window test beside the one for a lost holder, that a tab told `lost` with this reason stays open with the line of design decision 6, and that the zone beside it takes input. No component is added or changed (Design system table).

## 6. Docs and checks

- [ ] 6.1 Update `README.md` (its paragraph on `systemd-oomd`, and what an agent's own programs share), `docs/code-map.md` (the server's directory and holder entries), and `docs/c4/4-deployment.md`.
- [ ] 6.2 Add to `docs/manual-checks/README.md`, for the user: after any kill that the `systemd-oomd` journal reports in a Brindle scope, which cgroup it names and what the tab said. This is the only check against the real daemon.
- [ ] 6.3 Run `cargo test --workspace`, clippy as CI runs it, and `openspec validate server-scope-per-session --strict`, and review the diff against `docs/architecture/`.
