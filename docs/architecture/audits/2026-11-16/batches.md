# Batches of the 2026-11-16 audit

Each batch's result file is `<id>.md` in this directory. Each batch names the model and effort it ran on.

## b00 (app-views, 4 files, 2072 lines)

Ran on sonnet/high.

- `Cargo.toml`
- `build.rs`
- `src/actions.rs`
- `src/config_edit.rs`

## b01 (app-views, 5 files, 2997 lines)

Ran on sonnet/high.

- `src/desktop.rs`
- `src/find_bar.rs`
- `src/latency.rs`
- `src/layout.rs`
- `src/main.rs`

## b02 (app-views, 7 files, 1983 lines)

Ran on sonnet/high.

- `src/notify/activation.rs`
- `src/notify/dbus.rs`
- `src/notify/mod.rs`
- `src/notify/osc.rs`
- `src/notify/policy.rs`
- `src/notify/toast.rs`
- `src/picker.rs`

## b03 (app-views, 4 files, 2335 lines)

Ran on sonnet/high.

- `src/primary.rs`
- `src/reattach.rs`
- `src/settings.rs`
- `src/zone_view.rs`

## b04 (app-views, 1 files, 2540 lines)

Ran on sonnet/high.

- `src/settings_dialog.rs`

## b05 (app-views, 2 files, 2794 lines)

Ran on sonnet/high.

- `src/settings_dialog/fonts.rs`
- `src/settings_dialog/profiles.rs`

## b06 (app-views, 5 files, 2458 lines)

Ran on sonnet/high.

- `src/terminal_element.rs`
- `src/terminal_view.rs`
- `src/test_support.rs`
- `src/theme.rs`
- `src/win.rs`

## b07 (app-views, 1 files, 3087 lines)

Ran on sonnet/high.

- `src/workspace.rs`

## b09 (remote-agent, 8 files, 1507 lines)

Ran on sonnet/high.

- `remote-agent/Cargo.toml`
- `remote-agent/build.rs`
- `remote-agent/src/conpty/api.rs`
- `remote-agent/src/conpty/cmdline.rs`
- `remote-agent/src/conpty/console.rs`
- `remote-agent/src/conpty/mod.rs`
- `remote-agent/src/liveness.rs`
- `remote-agent/src/main.rs`

## b10 (remote-agent, 8 files, 2904 lines)

Ran on sonnet/high.

- `remote-agent/src/pty.rs`
- `remote-agent/src/pty/unix.rs`
- `remote-agent/src/server/build_id.rs`
- `remote-agent/src/server/check.rs`
- `remote-agent/src/server/cli.rs`
- `remote-agent/src/server/conn.rs`
- `remote-agent/src/server/core.rs`
- `remote-agent/src/server/core/clients.rs`

## b11 (remote-agent, 8 files, 2256 lines)

Ran on sonnet/high.

- `remote-agent/src/server/core/holders.rs`
- `remote-agent/src/server/core/manage.rs`
- `remote-agent/src/server/core/process.rs`
- `remote-agent/src/server/core/screen.rs`
- `remote-agent/src/server/core/sessions.rs`
- `remote-agent/src/server/daemon.rs`
- `remote-agent/src/server/dir.rs`
- `remote-agent/src/server/event_loop.rs`

## b12 (remote-agent, 12 files, 2851 lines)

Ran on sonnet/high.

- `remote-agent/src/server/holder.rs`
- `remote-agent/src/server/mod.rs`
- `remote-agent/src/server/platform/mod.rs`
- `remote-agent/src/server/platform/unix/conn.rs`
- `remote-agent/src/server/platform/unix/daemon.rs`
- `remote-agent/src/server/platform/unix/dir.rs`
- `remote-agent/src/server/platform/unix/event_loop.rs`
- `remote-agent/src/server/platform/unix/listen.rs`
- `remote-agent/src/server/platform/unix/lock.rs`
- `remote-agent/src/server/platform/unix/mod.rs`
- `remote-agent/src/server/platform/unix/pty.rs`
- `remote-agent/src/server/platform/unix/sys.rs`

## b13 (remote-agent, 4 files, 2625 lines)

Ran on sonnet/high.

- `remote-agent/src/server/platform/windows/conn.rs`
- `remote-agent/src/server/platform/windows/daemon.rs`
- `remote-agent/src/server/platform/windows/dir.rs`
- `remote-agent/src/server/platform/windows/event_loop.rs`

## b14 (remote-agent, 4 files, 2785 lines)

Ran on sonnet/high.

- `remote-agent/src/server/platform/windows/listen.rs`
- `remote-agent/src/server/platform/windows/lock.rs`
- `remote-agent/src/server/platform/windows/mod.rs`
- `remote-agent/src/server/platform/windows/pipe.rs`

## b15 (remote-agent, 3 files, 2183 lines)

Ran on sonnet/high.

- `remote-agent/src/server/platform/windows/pty.rs`
- `remote-agent/src/server/platform/windows/sys.rs`
- `remote-agent/src/server/relay.rs`

## b16 (tests-agent, 1 files, 2316 lines)

Ran on sonnet/high.

- `remote-agent/tests/core.rs`

## b17 (tests-agent, 4 files, 2240 lines)

Ran on sonnet/high.

- `remote-agent/tests/holder.rs`
- `remote-agent/tests/launch.rs`
- `remote-agent/tests/manage.rs`
- `remote-agent/tests/relay.rs`

## b18 (tests-agent, 6 files, 2917 lines)

Ran on sonnet/high.

- `remote-agent/tests/support/mod.rs`
- `remote-agent/tests/support/programs.rs`
- `remote-agent/tests/support/relay.rs`
- `remote-agent/tests/support/unix.rs`
- `remote-agent/tests/support/windows.rs`
- `remote-agent/tests/upgrade.rs`

## b19 (remote-protocol, 4 files, 1571 lines)

Ran on sonnet/high.

- `remote-protocol/Cargo.toml`
- `remote-protocol/src/access.rs`
- `remote-protocol/src/build_id.rs`
- `remote-protocol/src/client.rs`

## b20 (remote-protocol, 10 files, 3075 lines)

Ran on sonnet/high.

- `remote-protocol/src/endpoint.rs`
- `remote-protocol/src/fuzz.rs`
- `remote-protocol/src/holder.rs`
- `remote-protocol/src/lib.rs`
- `remote-protocol/src/ready.rs`
- `remote-protocol/src/relay.rs`
- `remote-protocol/src/scope.rs`
- `remote-protocol/src/server_dir.rs`
- `remote-protocol/src/upgrade.rs`
- `remote-protocol/src/version.rs`

## b21 (remote-protocol, 2 files, 1093 lines)

Ran on sonnet/high.

- `remote-protocol/src/win.rs`
- `remote-protocol/src/wire.rs`

## b22 (tests-protocol, 1 files, 1201 lines)

Ran on sonnet/high.

- `remote-protocol/tests/transcripts.rs`

## b23 (app-process, 3 files, 3163 lines)

Ran on sonnet/high.

- `src/config.rs`
- `src/instance.rs`
- `src/remote/client.rs`

## b24 (app-process, 5 files, 2247 lines)

Ran on sonnet/high.

- `src/remote/host.rs`
- `src/remote/hosts.rs`
- `src/remote/local.rs`
- `src/terminal/search.rs`
- `src/terminal/server.rs`

## b25 (app-process, 1 files, 3457 lines)

Ran on sonnet/high.

- `src/remote/local/connection.rs`

## b26 (app-process, 7 files, 2965 lines)

Ran on sonnet/high.

- `src/remote/local/link.rs`
- `src/remote/local/pipe.rs`
- `src/remote/local/relay.rs`
- `src/remote/local/session.rs`
- `src/remote/local/unix.rs`
- `src/remote/local/upgrade.rs`
- `src/remote/local/windows.rs`

## b27 (app-process, 2 files, 1677 lines)

Ran on sonnet/high.

- `src/remote/mod.rs`
- `src/session.rs`

## b28 (app-process, 7 files, 3073 lines)

Ran on sonnet/high.

- `src/terminal/cmdline.rs`
- `src/terminal/keys.rs`
- `src/terminal/links.rs`
- `src/terminal/mod.rs`
- `src/terminal/mouse.rs`
- `src/terminal/pace.rs`
- `src/terminal/process.rs`

## b30 (term-core, 7 files, 1990 lines)

Ran on sonnet/high.

- `term-core/Cargo.toml`
- `term-core/src/emulator.rs`
- `term-core/src/lib.rs`
- `term-core/src/notice.rs`
- `term-core/src/osc.rs`
- `term-core/src/replay.rs`
- `term-core/src/replay/tests.rs`

## b31 (term-core, 2 files, 2062 lines)

Ran on sonnet/high.

- `term-core/src/shell_integration.rs`
- `term-core/src/status.rs`

## b32 (tests-app, 4 files, 1772 lines)

Ran on sonnet/high.

- `tests/architecture.rs`
- `tests/common/mod.rs`
- `tests/e2e/brindle.rs`
- `tests/e2e/capture.rs`

## b33 (tests-app, 12 files, 3059 lines)

Ran on sonnet/high.

- `tests/e2e/cases/cards.rs`
- `tests/e2e/cases/colors.rs`
- `tests/e2e/cases/commands.rs`
- `tests/e2e/cases/dump.rs`
- `tests/e2e/cases/fonts.rs`
- `tests/e2e/cases/input.rs`
- `tests/e2e/cases/instance.rs`
- `tests/e2e/cases/links.rs`
- `tests/e2e/cases/local_server.rs`
- `tests/e2e/cases/mod.rs`
- `tests/e2e/cases/multi_window.rs`
- `tests/e2e/cases/notify.rs`

## b34 (tests-app, 6 files, 3174 lines)

Ran on sonnet/high.

- `tests/e2e/cases/palette.rs`
- `tests/e2e/cases/profile_menu.rs`
- `tests/e2e/cases/reload.rs`
- `tests/e2e/cases/remote.rs`
- `tests/e2e/cases/restore.rs`
- `tests/e2e/cases/search.rs`

## b35 (tests-app, 10 files, 3198 lines)

Ran on sonnet/high.

- `tests/e2e/cases/settings.rs`
- `tests/e2e/cases/shell.rs`
- `tests/e2e/cases/status.rs`
- `tests/e2e/cases/tab_menu.rs`
- `tests/e2e/cases/tabs.rs`
- `tests/e2e/cases/win.rs`
- `tests/e2e/cases/zone_menu.rs`
- `tests/e2e/cases/zones.rs`
- `tests/e2e/main.rs`
- `tests/e2e/query.rs`

## b36 (tests-app, 5 files, 1002 lines)

Ran on sonnet/high.

- `tests/e2e/winproc.rs`
- `tests/perf/cases.rs`
- `tests/perf/main.rs`
- `tests/perf/report.rs`
- `tests/perf/vtebench.rs`

## b38 (ui, 1 files, 4929 lines) — **skipped at the user's request**

Assigned to sonnet/high; not run.

- `ui/examples/gallery.rs`

## b39 (ui, 8 files, 3101 lines)

Ran on sonnet/high.

- `ui/src/actions.rs`
- `ui/src/components/button.rs`
- `ui/src/components/card.rs`
- `ui/src/components/checkbox.rs`
- `ui/src/components/combobox.rs`
- `ui/src/components/command.rs`
- `ui/src/components/context_menu.rs`
- `ui/src/components/dialog.rs`

## b40 (ui, 7 files, 3148 lines)

Ran on sonnet/high.

- `ui/src/components/dropdown_menu.rs`
- `ui/src/components/input.rs`
- `ui/src/components/kbd.rs`
- `ui/src/components/menu.rs`
- `ui/src/components/mod.rs`
- `ui/src/components/popover.rs`
- `ui/src/components/select.rs`

## b41 (ui, 13 files, 2937 lines)

Ran on sonnet/high.

- `ui/src/components/separator.rs`
- `ui/src/components/switch.rs`
- `ui/src/components/tabs.rs`
- `ui/src/components/toggle.rs`
- `ui/src/components/tooltip.rs`
- `ui/src/filter.rs`
- `ui/src/icon.rs`
- `ui/src/lib.rs`
- `ui/src/primitives/focus_scope.rs`
- `ui/src/primitives/focus_visible.rs`
- `ui/src/primitives/layer.rs`
- `ui/src/primitives/mod.rs`
- `ui/src/primitives/nav.rs`

## b42 (ui, 3 files, 2792 lines)

Ran on sonnet/high.

- `ui/src/primitives/overlay.rs`
- `ui/src/primitives/placement.rs`
- `ui/src/style.rs`

## b43 (ui, 3 files, 1344 lines)

Ran on sonnet/high.

- `ui/src/text_input.rs`
- `ui/src/theme.rs`
- `ui/Cargo.toml`

## Sweeps and runs

- `m1`: ran on haiku/medium
- `m2`: ran on haiku/high
- `e1`: ran on haiku/medium
