# Proposal

**Depends on:** `settings-in-a-tab` (the settings tab body this change restyles).
**Next:** nothing depends on it.

**Status: proposal stage (2026-12-19).** Deferred from `settings-in-a-tab`, whose review found that the settings tab body sets its own colours and padding (`design R5`, finding S5). The user chose to merge `settings-in-a-tab` under the existing `design R5` exception and track the component here. This change has no design, specs or tasks yet.

## Why

Settings became a tab of their own, and the body is now a page: a vertical section list beside the selected section's content, filling the tab. `brindle-ui` has no component for that layout. Its Tabs are horizontal only, and it has no Sidebar or page surface. So `src/settings_dialog.rs` keeps hand-set styling under the `design R5` exception, which was meant to end the next time the view changed.

## What Changes

- **A Sidebar component in `brindle-ui`**, following shadcn's Sidebar (https://ui.shadcn.com/docs/components/sidebar) at the pinned reference: a vertical, keyboard-operable menu of items with an active item, beside a content inset. The design says which parts Brindle needs: collapsing, groups and icons are likely out.
- **The settings tab body composes it.** The section list becomes a Sidebar menu, and the content sits in its inset, with no styling set in the view.
- **`src/settings_dialog.rs` leaves the `design R5` exception** and joins `agent_views_compose_only` in `tests/architecture.rs`.

## Open questions

1. Which Sidebar parts to build: the menu and inset only, or also groups, a header and a footer (the settings sections have none today)?
2. Whether the section list's keyboard model (a single Tab stop with up and down) is the Sidebar's own, or the settings view's.

## Capabilities

### Modified Capabilities
- `ui-components`: the Sidebar component.
- `settings-dialog`: possibly none, if the look and keys stay the same. The design decides.

## Impact

- `ui/src/components/` (new `sidebar.rs`), `ui/README.md` (the component and its differences), `src/settings_dialog.rs`, `tests/architecture.rs` (`agent_views_compose_only`), `docs/architecture/README.md` (the `design R5` row).
