# Proposal

## Why

Brindle shows nothing to a screen reader: `ui/README.md` lists "No accessibility tree" as a difference from shadcn/ui, because gpui 0.2.2 had no accessibility API. gpui 0.3.0, adopted in `gpui-0-3`, builds an AccessKit tree (roles, names and states on `div`, action handlers, Linux and Windows adapters), so the gap can close now, and the components and surfaces can expose what their Radix counterparts expose.

## What Changes

- **brindle-ui semantics.** A small pure primitive, `ui/src/a11y.rs`, describes a node (a closed `Role`, a name, and its states) as a value, and one extension applies it to a `div`. Every interactive or structural component sets the role and states of its Radix counterpart: button, toggle, checkbox, switch, radio group, tabs, dialog and sheet, popover, dropdown and context menu, select, combobox, command list (a combobox input over a listbox whose highlighted option is the active descendant), tooltip, progress, spinner, alert and confirmation, collapsibles (tool rows, reasoning, chain of thought), breadcrumb, text input, textarea, prompt input, and message scroller.
- **Names are required where nothing visible names a control.** **BREAKING** (crate API only): icon-only buttons and toggles, checkboxes, switches, progress bars and dialogs take an accessible name in their constructors; the app passes one at every call site.
- **Stable node ids.** List rows that were keyed by index (command items, select options, menu items) are keyed by their `ItemKey` or value, so a node keeps its identity across a filter or a rebuild. Dialogs, popovers and progress bars get an element id.
- **Assistive-technology actions.** A component's AccessKit `Click` runs its keyboard activation path, not gpui's synthetic pointer click; selects, comboboxes, dropdown triggers and collapsibles also answer `Expand` and `Collapse`; a tab trigger answers `ShowContextMenu`.
- **The app's surfaces.** The tab strip is a tab list of the window's tabs with the content as its tab panel; each zone is a named group, and splits are splitters; a terminal is a focusable, named region (its tab or zone title, the program's status as its description); an agent zone exposes its conversation as a log of messages (author and plain text) and its prompt input; the close and link confirmations, the palettes, the find bar, the notice line and the settings dialog (its sections as a vertical tab list, every field's control named by its label) expose their roles.
- **Out of scope, proposed later as proposal-only changes:** the terminal's screen text, cursor and output announcements (`terminal-screen-text`); Markdown structure in responses (`agent-response-semantics`); an AlertDialog component for confirmations (`ui-alert-dialog`); states gpui 0.3.0 cannot set (disabled, modal, live regions, labelled-by), which wait on gpui.
- **Docs.** `ui/README.md` replaces the gap with the constraints that remain and an "Accessibility" section; `docs/architecture/design-system.md` gains a rule that components expose their counterpart's semantics, checked by `tests/architecture.rs`; `docs/code-map.md` and `docs/manual-checks/README.md` (Orca on Linux, Narrator on Windows) are updated.

## Capabilities

### New Capabilities
- `accessibility`: what Brindle's own surfaces expose to assistive technology: the window's tab strip and panel, zones and splits, the terminal region, agent zones' conversation and prompt, dialogs, palettes, the find bar, the notice line and the settings dialog, and when the tree is built.

### Modified Capabilities
- `ui-components`: components expose their Radix counterpart's role, name and states; controls with no visible name require one; list options keep their node identity across rebuilds; assistive-technology actions run the keyboard path.

## Impact

- `ui/src/a11y.rs` (new), `ui/src/lib.rs`, most of `ui/src/components/*.rs`, `ui/src/text_input.rs`, `ui/src/text_area.rs`; the gallery example's call sites.
- App call sites of the changed constructors, and `src/workspace.rs`, `src/zone_view.rs`, `src/terminal_view.rs`, `src/agent/view.rs`, `src/settings_dialog.rs`, `src/picker.rs`, `src/find_bar.rs`, `src/close_confirm.rs`, `src/link_confirm.rs`, `src/settings.rs`; a test helper in `src/test_support/` that reads the tree in GPUI test windows.
- No new crate: the AccessKit types come through `gpui::accesskit` and `gpui`'s re-exported `Role`, so `ports R3`'s closed lists are unchanged.
- No wire, config or state-file change. No visual change.
- The tree is built only while assistive technology is active, so a session without one pays only for the property values components set.
