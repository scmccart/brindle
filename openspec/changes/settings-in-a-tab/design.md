# Design

## Context

The settings dialog is a `UiOverlay<SettingsDialog>` that `Workspace` owns (`src/workspace.rs`). `overlays.rs` decides how it meets the palettes and menus (`OverlayKind::Settings`, `Opens::Toggles`). Previews go through `Workspace`'s preview state (`workspace/previews.rs`). The strip's tabs are `tabs: Vec<Tab>`, and each `Tab` owns a `zones: Entity<ZoneTreeView>`. The pure `tabs::Tabs` model keeps the active tab by `TabId`. `env-secrets` needs room for a Secrets section and two new editor fields, and the user decided (2026-12-19):
- settings is a whole tab of its own kind;
- opening settings again focuses the tab;
- Save and Apply don't close it, and only closing the tab does;
- it is left out of session restore;
- escape never closes it.

## Goals / Non-Goals

**Goals:**
- One settings tab per window, opened or focused by the existing entry points.
- Every section, editor, confirmation and preview behaves as today, except closing.
- Window shortcuts and palettes work while settings is active.

**Non-Goals:**
- Settings as a zone, split beside a terminal.
- Restoring the settings tab.
- Visual redesign of the sections. The dialog's panel content moves into the tab as it is.
- A confirmation before closing with unsaved edits. Closing drops them, as the dialog's close button does today.

## Decisions

### 1. A tab kind, not a second list

`Tab.zones` becomes `Tab.content: TabContent` with `enum TabContent { Zones(Entity<ZoneTreeView>), Settings(Entity<SettingsDialog>) }`, plus `Tab::zones(&self) -> Option<&Entity<ZoneTreeView>>`. That gives one strip order, one `TabId` space and one `tabs::Tabs` model, so switching, moving, alt-N, the strip's keyboard focus and the tab menu all work unchanged.
- **Kind checks:** every place that reads `.zones` (about 160 across `workspace.rs`, `zone_view.rs`, `layout.rs`, `session.rs`, `reattach.rs` and `workspace/*`) must handle the settings tab explicitly. That is usually `if let Some(zones)` or `continue`, never a `_ =>` arm (`railway R3`).
- **Fields that mean nothing to settings:** `bell`, `status`, `agent_working`, `progress` and `context` stay on `Tab` and are never set for a settings tab. The face reads them as today, so they draw nothing.
- **Rejected:** a separate `settings: Option<…>` beside `tabs`, with a strip marker. Every index and order computation would then need two sources.

### 2. Opening and focusing

`OpenSettings` (the shortcut, palette command and profile menu) asks the pure `tabs` model where the tab goes. `Tabs::settings_target(order, settings_id: Option<TabId>) -> SettingsTarget`, where `enum SettingsTarget { Focus(TabId), InsertAfter(TabId) }`, is a pure function with unit tests. `Workspace` remembers the tab active when settings opened (`opened_from: Option<TabId>`) and on close prefers it over the model's usual neighbour pick. That is a new `Removed` rule in `tabs.rs`: `remove_preferring(order, removed, prefer)`, with unit tests.

### 3. Closing

Closing the settings tab, by any of the usual close paths since it's an ordinary tab now, ends previews (`Workspace::end_previews`) and drops the dialog entity with its edits, writing nothing: the same result as the overlay's close button, then it removes the tab. There is no `SettingsDialog::discard`: the tab's subscriptions go with the entity.
- **Removed:** the dialog's close button, the profile list's Close button, escape-closes and Apply-closes. Each section's "close on apply" becomes "stay, show the list or form with the saved values".
- **Kept:** the sections' own escape behaviour, in a list or an editor, minus the final "close the dialog" step.

### 4. Overlays

`OverlayKind::Settings` leaves `overlays.rs`, and the "window shortcuts held while open" guard goes. Palettes open over the settings tab as over a terminal tab, and the settings entity keeps its state underneath. The stop that last had focus (its section's first stop when none did) is re-focused when a palette closes over it or the tab is shown again, as a terminal's focus handle is.

### 5. Previews across tabs

Previews already live on `Workspace` and apply to tabs that follow the previewed theme or font. They stay while the settings tab is open, whether it's active or not, and end when it closes. That needs no new state.

### 6. Session record and dumps

- **Session record:** `session.rs` skips `TabContent::Settings` when recording.
- **New tabs:** the new-tab directory rule (the active tab's active terminal) has no terminal to read when settings is active, so it falls back to the profile's directory or home. That is a pure rule in `workspace/directory.rs`, with a unit test.
- **Dumps:** `--dump-screen-after` prints `--- settings` only while the settings tab is active. Its tab line shows the title `Settings`.

### 7. Layers

- **Pure:** `tabs.rs` (`settings_target`, `remove_preferring`) and the new-tab directory fallback.
- **Shell:** `Workspace` (holding the entity, open, focus and close), `session.rs` (the skip) and the debug dump.
- **UI:**
  - `SettingsDialog` renders as a tab body, without the overlay's backdrop, close button or modal frame.
  - The face draws "Settings" in the global theme as the live preview shows it (`Previews::global_theme`), like the tab's body and the strip.
- **Platform and crates:** no platform code and no crate changes.
- **Rules:** `fcis R1` (decisions in `tabs.rs`), `types R3` (ids, not positions), `railway R3` (no wildcard on `TabContent`) and `process R16` (closing the tab writes nothing, so it has no quit-path impact).

### Design system

| Part | Follows (pinned reference) | Differences |
|---|---|---|
| Settings tab body (sections list beside content) | the existing settings panel, shadcn "Sidebar"-style section nav per `ui/README.md`; https://ui.shadcn.com/docs/components/sidebar | constraint: it fills the tab body where the dialog was a centred panel. Same components, no new ones. `brindle-ui` has no Sidebar or page-surface component (its Tabs are horizontal only), so the body and section list keep the hand-set styling `design R5` lists for `src/settings_dialog.rs`; the user chose (2026-12-19) to keep that exception here and build a Sidebar component in the follow-up change `ui-sidebar`. |
| Removed close button | none | none |
| Tab face "Settings" | existing tab face | none |

One gap, named in the table: a Sidebar component for the settings tab, deferred by the user to the proposal-only change `ui-sidebar`.

## Risks / Trade-offs

- **[Many `.zones` call sites]** → The type change makes the compiler list every one. Each gets an explicit settings arm, and the Workspace window tests cover switching, moving and closing with the settings tab.
- **[Previews persisting while you work in another tab]** could surprise. → Intended: it's how you see a theme on a real terminal. It ends when the settings tab closes or on Cancel.
- **[The dialog's model is read once, when the tab opens]** It doesn't observe config reloads, so a long-lived settings tab can list stale profiles, themes or remotes after an external edit (Open Config now works while it is open). Writes stay surgical and the profile save guards its position and name. → Known limitation: closing and reopening the tab refreshes it. A refresh on reload when no editor is dirty is a follow-up.
- **[Tests built around the overlay]** View tests, e2e cases and debug-hook docs reference the close button and `OverlayKind::Settings`. → They move to the tab in this change.

## Migration Plan

None. This is UI only, with no config or state changes.
