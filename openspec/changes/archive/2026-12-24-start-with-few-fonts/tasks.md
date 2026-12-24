# Tasks

## 1. The pure choice

- [x] 1.1 Make `resolve_family` and `resolve_ui_family` in `src/settings.rs` take a `can_load` probe and return `Option<String>`, in the orders of design D1, each family tried once; verify with unit tests of every row of the table, of the investigation's machines (none, a lone monospace family, Lato, Liberation Sans, Ubuntu Mono, an emoji font alone, an emoji font with Lato), of a configured family that can't load, of GPUI's own and Windows' vertical names never offered, and that a machine with the usual fonts makes one probe each and gets the families it got before
- [x] 1.2 Add `NoUsableFonts` and `Settings::try_new`, with the one line's text; verify with unit tests that no family that loads is refused, one that loads starts, and the line is one line naming `fonts-dejavu-core`, `dejavu-sans-fonts`, and `ttf-dejavu`
- [x] 1.3 Make `set_font_preview` take the probe; verify with a unit test that a previewed family that doesn't load gives way to the next that does, and that the earlier preview tests still hold

## 2. The probe and the launch

- [x] 2.1 Add `can_load_family` (`platform_has_family` with the panic hook silenced), `Settings::from_platform` returning the refusal, `Settings::reloaded`, and `set_font_preview_on_platform`; verify with a unit test over a fake `PlatformTextSystem` under a real `TextSystem` that for each set of few fonts the families picked resolve to themselves and the old last resorts (`.SystemUIFont`, `monospace`) panic, and that a set of no loadable family is refused
- [x] 2.2 End the launch in `main`'s `run` closure, before the first global is set, with `refuse_launch` (one line on standard error, status 1); keep the families in use on a reload with none; verify with the e2e case of 4.1
- [x] 2.3 Change the gallery's code family so that it never names `monospace` while a family is installed; verify with `cargo build --workspace --example gallery`

## 3. Docs

- [x] 3.1 Update README, `assets/default-config.toml`, `docs/code-map.md` (`settings.rs`), `docs/architecture/functional-core-imperative-shell.md`'s table, `docs/reference/e2e.md`, and the audit ledger; verify the ledger's checker passes for the new cases and `openspec validate start-with-few-fonts --strict` passes

## 4. End-to-end cases

- [x] 4.1 Add `Run::expect_refused` and the case `fonts-none` (an empty font directory, `FONTCONFIG_FILE` on the child alone); verify it failed on the code before this change (exit 101) and passes after, with no panic, one `brindle:` line naming the packages, exit status 1, and no terminal server
- [x] 4.2 Add the case `fonts-lone-monospace` (DejaVu Sans Mono alone), skipping where the font isn't installed; verify it failed before this change and passes after, with DejaVu Sans Mono for both families and a shell's output on the screen
- [x] 4.3 Check the CI jobs that run the suite install `fonts-dejavu-core` (`.github/workflows/ci.yml`: the `test` job and the e2e job do, and name the case in a comment); verify with `grep`
- [x] 4.4 Run the investigation's case table again against the fixed binary, headless, and record it in the notes for the review; verify every row that panicked starts, and no row does
  (2026-12-24: 22 runs of the table's sets, four launches each: every row that panicked started, with no panic on any stderr; the sets with no loadable family, none and Noto Color Emoji alone, exit 1 with the line)

## 5. Manual checks

- None. A launcher's start with no font shows its line in the journal, which the e2e case reads from the log.
