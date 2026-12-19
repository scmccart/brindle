# Tasks

## 1. Pure decisions

- [x] 1.1 `src/workspace/tabs.rs`: `SettingsTarget { Focus(TabId), InsertAfter(TabId) }` and `Tabs::settings_target`, with unit tests (none open, open and inactive, open and active)
- [x] 1.2 `src/workspace/tabs.rs`: `remove_preferring(order, removed, prefer)`, which activates `prefer` when it's still open and otherwise falls back to the usual pick, with unit tests (prefer present, prefer closed, last tab)
- [x] 1.3 `src/workspace/directory.rs`: the new-tab directory when the active tab has no terminal (the profile's `cwd`, else home), with a unit test

## 2. The tab kind

- [x] 2.1 `Tab.zones` → `Tab.content: TabContent { Zones, Settings }` with `Tab::zones()`. Fix every call site with an explicit settings arm (no `_ =>`), in `workspace.rs`, `workspace/*`, `zone_view.rs`, `layout.rs`, `session.rs` and `reattach.rs`
- [x] 2.2 Split, zone and Rename Tab actions do nothing when the settings tab is active. The tab menu shows Rename Tab disabled
- [x] 2.3 `session.rs` leaves the settings tab out of the recorded session, with a unit test on the recorded tabs
- [x] 2.4 The tab face reads "Settings" in the global theme, with no status, progress, bell or badge

## 3. Settings in the tab

- [x] 3.1 `OpenSettings` opens or focuses the settings tab (`settings_target`), remembering `opened_from`. Remove `OverlayKind::Settings`, its `Opens::Toggles` arm and the window-shortcut guard from `overlays.rs` and `workspace.rs`
- [x] 3.2 Closing the settings tab runs the dialog's discard (end previews, drop edits, write nothing), then `remove_preferring(opened_from)`
- [x] 3.3 `SettingsDialog` renders as a tab body: no backdrop, modal frame, close button or profile-list Close button. Escape in a list cancels or steps back without closing. Theme Apply, Fonts Apply and Clipboard Apply stay in their section
- [x] 3.4 Re-focus the settings tab's focus handle when a palette closes over it. Its section, editor, edits and previews survive switching tabs and palettes
- [x] 3.5 `--dump-screen-after` prints `--- settings` only while the settings tab is active. Rename `settings-field:close` out of the element names, and update `docs/reference/debug-hooks.md`

## 4. Tests

- [x] 4.1 Workspace window tests (`src/workspace/window_tests.rs`), each covering one behaviour:
  - open twice focuses one tab;
  - Apply and Save keep it open;
  - escape keeps it open;
  - close returns to `opened_from`;
  - close drops a preview and writes nothing;
  - a palette over it keeps its state;
  - ctrl-shift-t from it opens a tab;
  - closing all terminal tabs leaves settings;
  - closing the only settings tab closes the window.
- [x] 4.2 Update the existing settings view tests and e2e cases that use the close button, `OverlayKind::Settings` or "dialog closes" to the tab behaviour (`--action close_tab`)
- [x] 4.3 Update `README.md` (settings), `docs/code-map.md` (`workspace.rs` tabs and overlays, the settings dialog entry) and `docs/manual-checks/README.md` if a check names the dialog
