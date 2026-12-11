# Design

## Context

See proposal.md, "Why". The facts this design rests on, in gpui 0.3.0 (`~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/gpui-0.3.0`):

- **The tree.** `src/window/a11y.rs` builds an AccessKit `TreeUpdate` each frame during prepaint and sends it to the platform adapter, but only while assistive technology is active (`src/window.rs:4559-4565`; `Window::is_a11y_active` at 8041). A node exists only for an element that has both an element id (its `GlobalElementId` becomes the `NodeId`) and a role. A plain `div` has no role. A text element with an id becomes a `Label` node whose value is its text (`src/elements/text.rs:181-190`); Brindle's text has no ids, so it is not in the tree today.
- **The setters** (`src/elements/div.rs:1356-1560`, on `StatefulInteractiveElement`): `role`, `accessibility_id`, `aria_label`, `aria_description`, `aria_keyshortcuts`, `aria_active_descendant` (set on the highlighted child, honoured only while a focused ancestor is in the tree), `aria_selected`, `aria_expanded`, `aria_toggled(Toggled)`, the numeric value, min, max and step, `aria_value`, `aria_placeholder`, `aria_orientation`, `aria_level`, position and size in set, row and column index and count, `on_a11y_action`, and `a11y_synthetic_children` for nodes that are no element.
- **What is missing.** No setter for disabled, modal, a live region, labelled-by or described-by, and no `Role::Terminal` in AccessKit 0.24.1's `Role`.
- **Actions.** A node gets `Click` when it has click listeners and `Focus` when it tracks a focus handle (`div.rs:3718-3723`). With no `on_a11y_action` listener, `Click` falls back to a synthesized left press and release at the node's centre, and `Focus` focuses its handle (`window.rs:8089-8120`).
- **Focus.** The focused element's node is reported as focused when it has an id and a role; otherwise gpui logs once and the screen reader announces the whole window (`a11y.rs:190-256`).
- **Tests.** `VisualTestContext::simulate_accessibility_activation` (`src/app/test_context.rs:1068`, `test-support`) activates the test window's tree, and `Window::debug_a11y_tree_json` (`window.rs:8046`) returns the last update as JSON: per node, its role, label, description, value, placeholder, selected, expanded, toggled, orientation, numeric values, level, position and size in set, table indices, its children and its actions, plus the window's focused node and active descendant (`src/window/a11y/debug.rs`). It does not show `accessibility_id`.
- **Types.** `gpui` re-exports `accesskit` (`src/gpui.rs:5`) and `Role`, `Toggled`, `Orientation` and `AccessibleAction` (`:112`). `brindle-ui` therefore needs no new dependency (`ports R3`'s list for `ui` stays `gpui`, `log`, dev-only `gpui_platform`), and neither does the app.
- **Adapters.** Linux's `accesskit_unix` comes with gpui's `wayland` and `x11` features, which Brindle enables; Windows uses `accesskit_windows` (limits report, section 3).

Brindle today: every component in `ui/src/components/` is a `RenderOnce` builder or an entity; most interactive ones take an element id, and controls activate through one helper, `activates` (`ui/src/components/mod.rs:333`). Some ids are list indices (`("ui-command-item", item_ix)` in `command.rs:617`, `("ui-select-option", ix)` in `select.rs:841`), menu items have none, and `Dialog::new()`, `Progress::new(share)` and popover content take no id. `Button::icon_only(id, icon)`, `Toggle::icon_only`, `Checkbox::new(id, checked)`, `Switch::new(id, checked)` and `Progress::new(share)` take no name.

## Goals / Non-Goals

**Goals:**
- Every component's role, name and states are computed by a pure function from the values the component already holds, and unit-tested without a window.
- One path sets semantics on an element, used by `brindle-ui` and the app's views alike.
- A screen reader can find, name, focus and operate every control Brindle draws, and tell which tab, zone, terminal, dialog or message it is in.
- The tree's shape for each surface is pinned by tests in GPUI test windows.

**Non-Goals:**
- The terminal's text, cursor, selection or output announcements (follow-up `terminal-screen-text`).
- Markdown structure inside a response (headings, lists, tables, code as their own nodes; follow-up `agent-response-semantics`).
- States gpui 0.3.0 cannot set: disabled, modal, live regions, labelled-by. They wait on gpui (see Risks).
- `accessibility_id` (UIA `AutomationId`) for UI automation: nothing consumes it yet.
- macOS: Brindle doesn't build there.
- Any visual change, a new key binding, or a change to keyboard behaviour.

## Decisions

### 1. A pure `Semantics` value and one applier, in `ui/src/a11y.rs`

`brindle-ui` gets a module `a11y` with:

- `Role`, a closed Brindle enum of the roles Brindle uses: `Button`, `CheckBox`, `Switch`, `RadioGroup`, `RadioButton`, `TabList`, `Tab`, `TabPanel`, `Dialog`, `Menu`, `MenuItem`, `MenuItemCheckBox`, `ComboBox`, `ListBox`, `ListBoxOption`, `Tooltip`, `ProgressIndicator`, `Status`, `Alert`, `TextInput`, `MultilineTextInput`, `SearchInput`, `Group`, `Region`, `Search`, `Splitter`, `Log`, `Article`, `Navigation`, `Link`, `Toolbar`. `Role::accesskit(self) -> gpui::Role` is the one mapping, matched without a `_` arm (`types R2`). A variant is added when a part uses it (`types R12`).
- `Semantics { role, name: Option<SharedString>, description, value: Option<Value>, state: State, set: Option<SetPosition>, orientation: Option<Orientation>, active_descendant: bool }`, where:
  - `Checked { On, Off }` (no `Mixed`: Brindle's checkbox has no indeterminate state; `types R12`), mapped to `Toggled`;
  - `State` holds `selected: Option<bool>`, `expanded: Option<bool>` and `checked: Option<Checked>`, each `None` when the role doesn't carry it;
  - `Value` is `Text { text, placeholder }` or `Range { now, min, max }`, so a text value can't carry a range and a progress bar can't carry a placeholder (`types R1`);
  - `SetPosition { position, size }` has a constructor that refuses `position == 0` or `position > size` (1-based, as AccessKit wants; `types R5`, `R11`).
- One pure function per component, beside its other pure helpers in its own file: `button_semantics(label, pressed)`, `checkbox_semantics(name, checked)`, `tab_semantics(label, active, position)`, `option_semantics(label, highlighted, position)`, and so on. Each has unit tests in the same file (`fcis R1`, `R8`).
- `trait Semantic: StatefulInteractiveElement { fn semantics(self, s: &Semantics) -> Self }`, implemented for every `StatefulInteractiveElement`, which calls the gpui setters, and `fn on_assistive(self, action: Assistive, handler) -> Self`, where `Assistive` is a closed enum `{ Click, Expand, Collapse, ShowContextMenu }` mapped to AccessKit's `Action`. Neither decides anything (`fcis R9`): they are the only place outside tests that names gpui's accessibility setters (checked, decision 8).

Alternatives: **direct gpui calls in each component** is less code, but every decision (which state a role carries, the 1-based position, a toggle's pressed state) would sit in `render`, testable only in a window, and a component could set a state its role doesn't carry. **A wrapper element** that writes `accesskit::Node` itself (`Element::write_a11y_info`) could set disabled and modal, but it means a hand-written element round every component and a second path beside gpui's; rejected while gpui's setters cover what Brindle needs, and kept as the route if disabled becomes pressing (Open Questions). **Using `accesskit::Role` directly** in `Semantics` lets any of its 170 roles in and can't be matched exhaustively; the closed enum lists what the spec names.

### 2. Names: visible text by default, required where there is none

A component with visible text names itself by it (a button's label, a tab's title, a menu item's label without its description, as the existing "Menu item descriptions" requirement already says). Where nothing visible names a control, the constructor takes the name, so it cannot be forgotten (`types R11`):

- `Button::icon_only(id, icon, name)`, `Toggle::icon_only(id, icon, name)`;
- `Checkbox::new(id, name, checked)`, `Switch::new(id, name, checked)`, `RadioGroup::new(id, name, focus, items)`;
- `Progress::new(id, name, share)`;
- `Dialog::new(id, name)`, `Sheet::new(id, title)` (already named), `PopoverContent::new(id, name)`;
- `TextInput` and `TextArea` take `set_name`, and the prompt input names its text area `Prompt`;
- `Spinner` is named `Loading` unless `.name(...)` is given (shadcn's spinner has `aria-label="Loading"`);
- `TabTrigger`'s close button is named `Close <label>` by the component.

A field's label reaches its control because the owner passes the same text twice (the `Field` label and the control's name). gpui has no labelled-by, so `Field` can't link them itself.

Alternatives: **an optional `.name()` setter** is less churn but leaves unnamed controls possible, which is the defect this change closes. **Deriving names from tooltips** fails because tooltips are built lazily when shown (`Tooltip` closures), so their text isn't known at render.

### 3. Stable ids from item keys, never indices

A node's identity is its `GlobalElementId` path, so any element id in the path that is an index changes the node when a list is filtered or grows at the front (`types R3`). Changes:

- command items: `("ui-command-item", item.key)` from `ItemKey`, not `item_ix`; select and combobox options by their value; menu items by their `ItemKey`;
- message scroller rows: the owner's id per row (the agent view's `block.entry`, the transcript entry id), which the agent view already uses for its handles;
- tab triggers already use `tab_trigger_id(tab.id)`, zones `("agent-zone", id)` and `("zone-header", id)` from `ZoneId`; settings sections `section.label()`;
- `Dialog`, `Progress` and `PopoverContent` get ids (decision 2); `TextInput` and `TextArea` use fixed ids inside their own entity, which gpui's view element already scopes by entity id.

The setting of `aria_active_descendant` and of `position`/`size` uses the index of the row as drawn, which is valid within the render that computed it (`types R3`).

### 4. Assistive actions run the keyboard path

`activates` (`ui/src/components/mod.rs`) gains an `on_assistive(Assistive::Click, …)` listener that builds the same `ClickEvent::Keyboard` the key-down path builds and calls the same handler. Every control that uses `activates` (button, toggle, checkbox, switch, radio, tab trigger, suggestion, attachment, collapsible triggers, menu and option rows) then acts as for enter: once, with the keyboard focus-visible modality, through the component's own disabled check. Triggers that open something (select, combobox, dropdown trigger, tool row, reasoning, chain of thought) also take `Expand` and `Collapse`, each a no-op when already in that state, decided by a pure `expand_request(open, action) -> Option<bool>`. A tab trigger takes `ShowContextMenu`, raising the `TabContextMenu` it raises for a right-click with the trigger's bounds as the anchor, and the workspace opens the tab menu below the tab.

Alternative: **gpui's fallback**, a synthetic pointer press at the node's centre. It presses whatever is on top there (a popover over the control, or nothing for a row scrolled out), sets the pointer modality so no focus ring shows, and for a tab trigger arms the drag. Rejected.

`Focus` keeps gpui's default (it focuses the tracked handle). `SetValue`, `ReplaceSelectedText` and `SetTextSelection` on text inputs are left out: screen readers type through the input method, which works today.

### 5. What the terminal exposes: a named, focusable region

`TerminalView`'s root (`div().id("terminal")`, `src/terminal_view.rs:876`) gets `Role::Region`, named `Terminal <title>` from its zone or tab title, with the program's status (from `program-status`) as its description. It already tracks the focus handle, so focus in a terminal announces the region.

Alternatives: **`Document` or `MultilineTextInput` with the visible screen as text** (synthetic `TextRun` children per row, built only while the tree is active) is what a screen reader user ultimately needs, but it needs a design of its own: which rows (the viewport, or scrollback too), the cursor as a caret, selection, how output is announced when gpui has no live regions, and reading the grid in prepaint without contending with the parser's lock (`process R14`). That is `terminal-screen-text`. **`Application`** tells some screen readers to pass all keys through; Orca and Narrator have no browse mode over a native window, so it buys nothing and misreports the node.

### 6. Work only the tree needs is gated on `is_a11y_active`

Most semantics are cheap (a role, a `SharedString` clone, a bool), so components set them every frame. What costs (a message's plain text, joined from its parts) is computed only when `window.is_a11y_active()`, read in the view and passed into the pure function as a value (`fcis R3`). gpui forces a redraw when the tree activates (`window.rs:8031-8040`), so the gated values appear on the next frame.

### 7. The app's surfaces

All through the same `Semantic::semantics` applier and pure functions in the module that owns the surface (`fcis R1`), with no styling (`design R5`):

| Surface | Node | Where |
|---|---|---|
| Tab strip | `TabList` named `Tabs`; each trigger `Tab` named by title, `selected`, position of count; description from a pure `tab_description(status, bell, progress, badge)` | `ui/src/components/tabs.rs` (roles), `src/workspace.rs` (description) |
| Window content | `TabPanel` named by the active tab's title | `src/workspace.rs` |
| Zones | `Group` named by the zone's title; splits' dividers `Splitter` with the split's orientation | `src/zone_view.rs` |
| Zone header buttons | named by their tooltip's label text, which the view already holds as a `&'static str` | `src/zone_view.rs` |
| Terminal | `Region` named `Terminal <title>`, description its status | `src/terminal_view.rs` |
| Find bar | `Search` group; `SearchInput` named `Find`; count `Status` | `src/find_bar.rs` |
| Agent conversation | `MessageScroller` as `Log` named `Conversation`; each message `Article` named `You` or the agent's name, its plain text as one synthetic `Label` child (decision 6); a pending permission `Alert` | `ui/src/components/message_scroller.rs`, `message.rs`, `confirmation.rs`; `src/agent/view.rs` |
| Agent prompt | `MultilineTextInput` named `Prompt` with value and placeholder; its buttons named | `ui/src/components/prompt_input.rs`, `ui/src/text_area.rs` |
| Confirmations | `Dialog` named by title | `src/close_confirm.rs`, `src/link_confirm.rs` |
| Palettes | `Dialog` named by prompt or placeholder; `Command` as `ComboBox` input, `ListBox`, options with active descendant | `src/picker.rs`, `ui/src/components/command.rs` |
| Settings dialog | `Dialog` named `Settings`; sections `TabList` (vertical) of `Tab`; section body `TabPanel`; every control named by its field label, notes as descriptions | `src/settings_dialog.rs`, `src/settings_dialog/*.rs` |
| Notice line | `Status` with the notice's text | `src/settings.rs` (config line) and the view that draws it |

The message's text node uses `a11y_synthetic_children` on the message's element, not ids on each text element, so the Markdown renderer is untouched (decision 5's follow-up adds structure).

### 8. A design rule and its check

`docs/architecture/design-system.md` gains **R9**: each `brindle-ui` component that takes a click handler, a focus handle or a list of items MUST set its counterpart's semantics through `a11y::Semantic::semantics`, and nothing outside `ui/src/a11y.rs` calls gpui's `role(` or `aria_` setters. `tests/architecture.rs` gets `ui_components_set_semantics` (each `ui/src/components/*.rs` file that calls `activates(`, `on_click(`, `track_focus(` or builds a `list(` also calls `.semantics(`) and `aria_setters_stay_in_the_applier` (no `.aria_` call, no `.on_a11y_action(` and no `gpui::Role` or `accesskit::Role` path outside `ui/src/a11y.rs` in `ui/` and `src/`; a bare `.role(` can't be searched for, since `src/workspace.rs` has a palette kind's `role()`), each with a test that its search finds a planted case (`a_component_without_semantics_is_found`). `.agents/rules/ui.md` names the rule.

Alternative: **review alone**. Rejected: the gap existed for a year without anyone noticing, which is what a check is for.

### 9. Tests: pure first, then the tree in GPUI test windows; no e2e case

- **Unit** (`testing R1`): each `*_semantics` function and `Role::accesskit`, `SetPosition::new`, `expand_request`, `tab_description`, the message's plain-text join.
- **Tree tests in GPUI test windows** (`testing R13`): a helper `src/test_support/a11y.rs` activates the tree (`simulate_accessibility_activation`), reads `debug_a11y_tree_json`, parses it with `serde_json` (already the app's dependency) into a small typed `A11yTree` (nodes with role, label, value, states, set position, children, and the focused and active-descendant nodes), and offers `find(role, name)`. Tests: `src/workspace/window_tests/a11y.rs` for the strip, panel, zones, terminal, find bar, palettes, confirmations and notice line; `src/agent/view/tests.rs` for the log, messages, permission and prompt; `src/settings_dialog/tests.rs` for sections and field names. A component test in the app crate (`src/test_support/a11y.rs`'s own tests, over a small view composing `brindle-ui` components) pins the tree facts that belong to `brindle-ui` (focused node, active descendant, option identity across a filter, a click action running once). `brindle-ui`'s own window tests stay as they are, since the crate has no JSON parser (`ports R3`); see Open Questions.
- **Not e2e.** The tree is built only when the platform reports assistive technology, which the e2e harness can't simulate under Xvfb, and a test window shows everything the tree holds.
- **Manual** (`testing R16`): Orca on Linux (GNOME on Wayland and on X11) and Narrator on Windows 11, a check sheet `docs/manual-checks/accessibility.md` listed from `docs/manual-checks/README.md`.

### 10. Layers

| Part | Kind | Crate / module |
|---|---|---|
| `Role`, `Semantics`, `State`, `Value`, `SetPosition`, `Checked`, `Role::accesskit` | pure | `brindle-ui`, `ui/src/a11y.rs` |
| `*_semantics`, `expand_request`, a close button's name | pure | each component's file in `ui/src/components/` |
| `Semantic::semantics` applier | shell glue (no decision) | `ui/src/a11y.rs` |
| `activates`' `Click` listener | shell | `ui/src/components/mod.rs` |
| `tab_description`, `terminal_name`, `message_text`, `zone_name` | pure | `src/workspace.rs`, `src/terminal_view.rs`, `src/agent/view.rs`, `src/zone_view.rs` (pure items in shell modules) |
| Views setting semantics | shell | the app's views |
| Tree reader for tests | test code | `src/test_support/a11y.rs` |

No platform seam is touched: the adapters are gpui's, enabled by features Brindle already turns on, so there is no new `cfg` (`ports R4`). No wire, config or state file changes, so `process R4`–`R6` and the server's restart and upgrade behaviour are unaffected. There are no expected failures to show: a missing name is a compile error (decision 2), and a node gpui can't build (no id) is a defect the tree tests catch.

### 11. Design system

Semantics follow each component's counterpart at the pinned reference (shadcn/ui at `c1ead5c92572ce6e95dc7bb3221feaf2b3aa59a7`, Radix base), whose ARIA is Radix's (or cmdk's).

| Part | Follows | Docs | Semantics | Difference (kind) |
|---|---|---|---|---|
| Button | Button | https://ui.shadcn.com/docs/components/button | `button`, name | none |
| Toggle | Toggle | https://ui.shadcn.com/docs/components/toggle | `button`, `aria-pressed` | none |
| Checkbox | Checkbox | https://ui.shadcn.com/docs/components/checkbox | `checkbox`, `aria-checked` | no `mixed` (existing listed difference); name passed, not `<label for>` (constraint: gpui has no labelled-by) |
| Switch | Switch | https://ui.shadcn.com/docs/components/switch | `switch`, `aria-checked` | name passed (constraint: no labelled-by) |
| Radio group | Radio Group | https://ui.shadcn.com/docs/components/radio-group | `radiogroup`, `radio` checked | none |
| Tabs, tab strip, settings sections | Tabs | https://ui.shadcn.com/docs/components/tabs | `tablist`, `tab` selected, `tabpanel`, `aria-orientation` | no `aria-controls` (constraint: gpui has no relation setters) |
| Dialog, confirmations, settings | Dialog | https://ui.shadcn.com/docs/components/dialog | `dialog` named by title | no `aria-modal` (constraint: no setter); confirmations are `dialog`, not `alertdialog` (gap: Brindle has no AlertDialog; follow-up `ui-alert-dialog`) |
| Sheet | Sheet | https://ui.shadcn.com/docs/components/sheet | `dialog` named by title | no `aria-modal` (constraint) |
| Popover | Popover | https://ui.shadcn.com/docs/components/popover | `dialog` | none |
| Dropdown and context menus | Dropdown Menu, Context Menu | https://ui.shadcn.com/docs/components/dropdown-menu, https://ui.shadcn.com/docs/components/context-menu | `menu`, `menuitem`, `menuitemcheckbox`; trigger `aria-expanded` | trigger has no `aria-haspopup` (constraint: no setter) |
| Select | Select | https://ui.shadcn.com/docs/components/select | trigger `combobox` expanded, `listbox`, `option` selected | none |
| Combobox | Combobox | https://ui.shadcn.com/docs/components/combobox | `combobox`, `listbox`, `option` | none |
| Command, palettes | Command (cmdk) | https://ui.shadcn.com/docs/components/command | input `combobox`, `listbox`, `option` selected, active descendant | active descendant set on the option, not the input (constraint: gpui's `aria_active_descendant` API); group headings not exposed (constraint: no `aria-labelledby` for `group`) |
| Tooltip | Tooltip | https://ui.shadcn.com/docs/components/tooltip | `tooltip` with text | trigger has no `aria-describedby` (constraint: lazy tooltip, no relation setter) |
| Progress, tab progress | Progress | https://ui.shadcn.com/docs/components/progress | `progressbar` 0–100 | none |
| Spinner | Spinner | https://ui.shadcn.com/docs/components/spinner | `status` named `Loading` | none |
| Alert, confirmation | Alert, Confirmation | https://ui.shadcn.com/docs/components/alert, https://ui.shadcn.com/docs/ai-elements/radix/confirmation | `alert` | not announced on appearance (constraint: no live regions) |
| Tool, reasoning, chain of thought | Collapsible (Tool, Reasoning, Chain of Thought) | https://ui.shadcn.com/docs/ai-elements/radix/tool | trigger `button` expanded | none |
| Breadcrumb | Breadcrumb | https://ui.shadcn.com/docs/components/breadcrumb | `navigation` named `breadcrumb`, `link`s | no `aria-current` (constraint: no setter) |
| Input, input group, text input | Input, Input Group | https://ui.shadcn.com/docs/components/input | text input, value, placeholder | none |
| Textarea, prompt input | Textarea, Prompt Input | https://ui.shadcn.com/docs/components/textarea, https://ui.shadcn.com/docs/ai-elements/radix/prompt-input | multi-line text input | none |
| Conversation, messages | Message Scroller, Message | https://ui.shadcn.com/docs/components/message-scroller, https://ui.shadcn.com/docs/components/message | `log`; messages `article` | new messages not announced (constraint: no live regions) |
| Separator, badge, kbd, shimmer, empty, card, item | their counterparts | (as in `ui/README.md`) | no node (decorative, as Radix's `decorative` separator) | none |
| Terminal region, zones, splitters, find bar, notice line | no counterpart: app surfaces, not components | — | `region`, `group`, `separator` (AccessKit `Splitter`), `search`, `status` | no visual part is added, so no gap to approve; listed here for completeness |

No variant, part or option is added to any component, so there are no Brindle additions (`design R8`). The one gap is AlertDialog, left as it is today (follow-up).

## Risks / Trade-offs

- [gpui can't set disabled, modal, live regions or relations] → Disabled controls read as enabled (they take no focus, and actions on them do nothing); a screen reader's review mode can leave a dialog; new messages and alerts aren't announced. Listed in `ui/README.md` as constraints naming the missing gpui setters; a follow-up asks gpui for them (Open Questions).
- [A label child of every message doubles the text held per frame while a screen reader runs] → Only rows in view are drawn by `list`, and the text is computed only while the tree is active (decision 6).
- [Constructor changes touch many call sites at once] → Do them component by component, each with its callers, so each commit builds (tasks group 2).
- [The debug JSON is gpui's developer tooling, not a stable API] → Read only through `src/test_support/a11y.rs`, so a format change is fixed in one place.
- [AccessKit's Linux adapter needs the AT-SPI bus, which some sessions don't start] → A screen reader starts it; the manual check confirms Orca on GNOME Wayland and X11.
- [Index-to-key id changes could break pointer handling keyed on element ids (hover, drag)] → Command, select and menu tests already drive the pointer; they run unchanged.

## Migration Plan

No user-facing migration: no config, state or wire change. The constructor changes are internal to the workspace; the gallery example and the app move in the same commits. Rollback is a revert.

## Open Questions

- **Ask gpui for disabled, modal and live-region setters?** *Left for the user (2026-12-11): filing upstream is outward-facing; not done overnight.* Recommendation: yes, file an upstream issue once this lands, with Brindle's cases (disabled buttons, modal dialogs, a conversation log). Until then, the constraints stand; a hand-written element writing the `accesskit::Node` directly is the fallback if a screen reader user reports a disabled control as a blocker.
- **Let `brindle-ui` have `serde_json` as a dev-dependency so its own window tests can read the tree?** *Decided 2026-12-11: not now, as recommended.* Recommendation: not now. The app crate's tests cover the components' tree facts; revisit if `brindle-ui` gains components the app doesn't compose. It would change `ports R3`'s closed list.
- **Report a disabled control through its description (`unavailable`) until gpui can?** *Decided 2026-12-11: no, as recommended.* Recommendation: no. It is a workaround screen readers would read differently from a real state, and it would have to be removed later.
- **Localization.** Names such as `Close build`, `Prompt` and `Conversation` are English, as the rest of the interface is. No change until Brindle is localized.
