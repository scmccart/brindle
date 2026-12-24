# Proposal

**Depends on:** nothing unbuilt.
**Next:** nothing depends on it.

**Status:** from an investigation of 2026-12-24 (`~/.cache/claude-tasks/brindle/font-panic/report.md`, kept outside the repository): Brindle panics at start, or when a terminal tab or an agent's inline code is first drawn, on a Linux machine whose few fonts include none of a short list of names.

## Why

Brindle's last-resort font families, `.SystemUIFont` for the chrome and `monospace` for the terminal, are not families that GPUI's Linux text system can load. It matches a name only against the families it found, and it has no generic names. When the fonts a machine has include none of Brindle's lists (no fonts at all, a lone monospace font, Lato, Liberation Sans alone, Ubuntu Mono alone), the first text drawn panics in GPUI's `resolve_font`, and Brindle exits with 101 and a backtrace. A font that is installed can also be unusable: Noto Color Emoji alone fails even when named in the config, because GPUI takes a font as a primary one only if it has the glyph `m`.

A person on a minimal image or over WSLg or X forwarding sees no window, and no hint of which package to install.

## What Changes

- **A last resort that loads.** The terminal font and the chrome's font are each the first candidate that GPUI can really load, as `platform_has_family` already tells for a family: for the terminal, the config's list, the common monospace families, a family named "mono", another monospace-looking family, then a proportional one; for the chrome, the config's list, the built-in list, a proportional family, then a monospace one. A family that is only emoji or symbols comes last, and one that can't draw text never wins. Where today's choice loads, the choice is the same family.
- **Nothing usable ends the launch.** When no installed family loads, Brindle prints one line on standard error, naming the usual packages (`fonts-dejavu-core`, `dejavu-sans-fonts`, `ttf-dejavu`), and exits with status 1 before a window opens or a terminal server starts. No panic, no backtrace.
- **No other font name can panic.** The settings dialog's preview resolves a previewed family that doesn't load as a config naming it would, to the next one that does, a config reload with no usable font keeps the families in use, and the gallery's code family no longer names `monospace`. Nothing else in Brindle names a family GPUI must resolve: the terminal, the agent zones, and brindle-ui's components take theirs from the settings.
- No bundled font, no new dependency, and no new setting. A machine with the usual fonts looks as it did.

## Out of scope

- Bundling a font so that `.SystemUIFont` resolves everywhere. It adds a licence notice, binary size, and a look nobody has approved.
- Showing the failure in a window or a desktop notification. Without a font a window can't show text, and stderr is where a launcher's journal reads it.
- A change to GPUI.

## Capabilities

### New Capabilities
- None.

### Modified Capabilities
- `configuration`: the UI font fallback, and the launch with no usable font.
- `terminal-rendering`: the terminal font's fallbacks.

## Impact

- `src/settings.rs`: the two pure choices and their probe, `Settings::try_new`, and the preview; `src/main.rs`: the refusal at launch and the reload's handling; `src/workspace.rs`: the preview's probe.
- `ui/examples/gallery/state.rs`: the code family.
- `tests/e2e/`: a start with no fonts and one with a lone monospace font, with `FONTCONFIG_FILE` set on the child only; `.github/workflows/ci.yml` is checked, and unchanged where the jobs already install `fonts-dejavu-core`.
- Docs: README, `assets/default-config.toml`, `docs/code-map.md`, `docs/architecture/functional-core-imperative-shell.md` (its table), `docs/reference/e2e.md`, `docs/reference/e2e-audit-ledger.md`.
