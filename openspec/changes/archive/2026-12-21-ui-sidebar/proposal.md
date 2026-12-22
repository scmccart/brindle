# Proposal

**Depends on:** `settings-in-a-tab` (the settings tab body this change restyles, merged).
**Next:** the changes after `secrets-editors-and-global-switch` that the user said will need a Sidebar (2026-12-21); none is proposed yet.

**Status: planned (2026-12-21).** Deferred from `settings-in-a-tab`, whose review found that the settings tab body sets its own colours and padding (`design R5`, finding S5). The user merged `settings-in-a-tab` under the existing `design R5` exception and tracked the component here. On 2026-12-21 the user answered the proposal's open questions: build all of shadcn's Sidebar and shadcn's Collapsible with it, give the Sidebar shadcn's keyboard model, toggle it with a global Brindle shortcut rather than shadcn's ctrl+b, and compose it in the settings tab. The same day the user approved gaps G-SB1 to G-SB5 (design.md, "Decisions the user made" and "Gaps").

## Why

The settings tab is a page now: a vertical section list beside the shown section's content. `brindle-ui` has no component for that layout, so `src/settings_dialog.rs` keeps hand-set styling under the `design R5` exception, which was meant to end the next time the view changed. Later changes need a full application sidebar too, so the component is built whole, as shadcn has it, rather than as the two pieces settings uses.

## What Changes

- **A Sidebar component in `brindle-ui`**, following shadcn's Sidebar (https://ui.shadcn.com/docs/components/sidebar) at the pinned reference, with every part the reference has: the provider and its open state, the sidebar (sides left and right; variants sidebar, floating and inset; collapsible offcanvas, icon and none), header, footer, content, separator, input, groups with a label, an action and content, the menu with its items, buttons (active state, variants default and outline, sizes default, sm and lg, a tooltip while collapsed to icons), actions, badges, skeletons and sub-menus, the trigger, the rail, the inset, and the narrow-window sheet (shadcn's mobile sheet, below 768px).
- **Shadcn's sidebar tokens.** The token set gains `sidebar`, `sidebar-foreground`, `sidebar-primary`, `sidebar-primary-foreground`, `sidebar-accent`, `sidebar-accent-foreground`, `sidebar-border` and `sidebar-ring`, at shadcn's neutral values in the built-in sets and derived from the terminal theme in Brindle's sets.
- **A Skeleton component** (shadcn's Skeleton), which the menu skeleton is built from, and shadcn's left side on the Sheet, which the narrow-window sidebar opens from.
- **A Collapsible component in `brindle-ui`**, following shadcn's Collapsible (https://ui.shadcn.com/docs/components/collapsible): the root with its open state, the trigger and the content, so sidebar groups and sub-menus can collapse as the Sidebar docs show. Settings doesn't use it.
- **A "Toggle Sidebar" command, ctrl-shift-b by default**, global in the window: it toggles the active tab's sidebar wherever focus is, a terminal or an agent zone included, is listed in the command palette only while the active tab has a sidebar, and can be rebound as `toggle_sidebar`. shadcn's ctrl+b isn't bound: in a terminal it is tmux's prefix.
- **The settings tab body composes the Sidebar.** The section list is a sidebar menu at the start side, and the section's content sits in its inset under a header holding the sidebar's trigger and the section's name. The section list can be collapsed and reopened, and in a narrow window it opens as a sheet.
- **BREAKING (keys): each section is its own Tab stop.** The section list stops being one Tab stop moved with up, down, home and end: each section's button is a stop, enter, space or a click shows it, and up, down, home and end do nothing there. The section actions (`settings_section_next` and the rest) stay for `--action` and user bindings, unbound.
- **The settings tab's sections read as a list of buttons** to assistive technology, not as a vertical tab list, and the content as the main region.
- **`src/settings_dialog.rs` leaves the `design R5` exception** and joins `agent_views_compose_only` in `tests/architecture.rs`. The Theme section's list and editor, which are drawn in that file today and are not otherwise changed, move to a file of their own that stays on the exception.

## Capabilities

### New Capabilities

None: the Sidebar and the Skeleton belong to `ui-components`.

### Modified Capabilities
- `ui-components`: the Sidebar and its parts, the Collapsible, the Skeleton, the sidebar tokens in the component token set and its neutral sets, and the Sheet's left side.
- `ui-theme-tokens`: the sidebar tokens in Brindle's window and zone token sets.
- `settings-dialog`: the section list as a sidebar (each section a Tab stop, collapsing, the narrow-window sheet, the inset's header), the Toggle Sidebar command, and the keyboard requirements that named the old single-stop list.
- `accessibility`: the settings tab's sections exposed as a list of buttons with the shown one selected, and its content as the main region.
- `configuration`: a key the config gives a window-wide action (such as `new_tab` or `toggle_sidebar`) works anywhere in the window, not only in a terminal, and `"none"` turns a key off everywhere it acts (the user's choice, 2026-12-21).

## Impact

- `ui/src/components/` (new `sidebar.rs`, `sidebar_menu.rs`, `skeleton.rs` and `collapsible.rs`; `sheet.rs` gains the left side), `ui/src/style.rs` (the sidebar's styles), `ui/src/theme.rs` (the sidebar tokens), `ui/src/a11y.rs` (a `Main` role), `ui/src/icon.rs` (`panel-left` and the chevrons), the gallery, and `ui/README.md` (the components, their differences and the Brindle additions). `brindle-ui` binds no key for the Sidebar.
- `src/actions.rs` (the `ToggleSidebar` action, labelled "Toggle Sidebar", named `toggle_sidebar`, ctrl-shift-b in the `Workspace` context; the section list's arrow bindings go), `src/workspace.rs` (handles `ToggleSidebar` only while the active tab has a sidebar, so the palette lists it only then), `src/theme.rs` (deriving the sidebar tokens), `src/settings_dialog.rs` (the tab body, its stops and focus facts), a new `src/settings_dialog/themes_view.rs` (the Theme section's list and editor, moved), the settings window tests and e2e cases that used the single-stop list, and `src/test_support/a11y.rs`.
- `tests/architecture.rs` (`COMPOSING_VIEWS`, `REFERENCE_VARIANTS`), `docs/architecture/README.md` (the `design R5` row), `docs/architecture/design-system.md` (its enforcement list), `README.md` (ctrl-shift-b in the keybindings table), `docs/code-map.md`, `docs/reference/debug-hooks.md` (the focus line's words for the section buttons and the trigger) and `docs/manual-checks/README.md`.
- `src/actions.rs`'s `user_bindings` (where a config key acts, design D18).
- No wire, protocol or state file changes, and no new config key.
