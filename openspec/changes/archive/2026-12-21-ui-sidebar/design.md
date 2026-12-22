# Design

## Context

See proposal.md, "Why". Today the settings tab body (`SettingsDialog::render`, `src/settings_dialog.rs`) is a hand-styled row: a 140px column of section rows with its own padding, accent and border, a `SettingsSections` key context whose up, down, home and end move the shown section (`SettingsSectionPrev`/`Next`/`First`/`Last`), one focus handle for the whole list (`sections_handle`), and an error line it tints itself. The list reads to assistive technology as a vertical tab list of tabs (`sections_semantics`, `section_semantics`). The same file also draws the Theme section's list and editor (`render_list`, `render_field`, `render_editor`) with hand-set styling, which is why the file sits on `docs/architecture/README.md`'s `design R5` row.

`brindle-ui` has no Sidebar, no Skeleton, no sidebar tokens, a Sheet on side `right` only, no `panel-left` icon and no `Main` role. Components are `RenderOnce` builders controlled by their owner; state they need across frames is the owner's, held in a GPUI-free model (`ui/README.md`, "Components"). The crate does no IO and binds no keys itself (`ports R2`; `default_bindings()` returns them).

The reference is shadcn/ui at `c1ead5c92572ce6e95dc7bb3221feaf2b3aa59a7`, Radix base, Vega style. Read for this design: `apps/v4/registry/bases/radix/ui/sidebar.tsx` (every part, its classes, `SIDEBAR_WIDTH` 16rem, `SIDEBAR_WIDTH_MOBILE` 18rem, `SIDEBAR_WIDTH_ICON` 3rem, the `sidebar_state` cookie of 7 days, ctrl or meta + b on `window`), `apps/v4/registry/bases/radix/hooks/use-mobile.ts` (narrow below 768px of `window.innerWidth`), `apps/v4/registry/styles/style-vega.css` ("MARK: Sidebar" and "MARK: Skeleton"), `apps/v4/registry/bases/radix/ui/skeleton.tsx`, `apps/v4/registry/themes.ts` (the neutral sidebar colours), `apps/v4/content/docs/components/radix/sidebar.mdx`, `apps/v4/registry/bases/radix/ui/collapsible.tsx` (Radix's Collapsible root, trigger and content, with no classes of their own: Vega styles none of them), `apps/v4/content/docs/components/radix/collapsible.mdx`, the examples `apps/v4/examples/radix/collapsible-demo.tsx`, `sidebar-group-collapsible.tsx` and `sidebar-menu-collapsible.tsx`, and the blocks `apps/v4/registry/bases/radix/blocks/sidebar-01` (an application page: a sidebar beside an inset whose header holds the trigger, a vertical separator and a breadcrumb) and `sidebar-13` (a settings dialog: a non-collapsible sidebar beside a header with a breadcrumb).

## Decisions the user made (2026-12-21)

These are the user's answers to the proposal's open questions and to this design's gaps; they are not reopened here.

1. **All of shadcn's Sidebar, and its Collapsible**, are built in `brindle-ui`. Collapsible (root, trigger, content) is built so sidebar groups and sub-menus can collapse as the Sidebar docs show; settings doesn't use it. The Sidebar: SidebarProvider, Sidebar (side, variant sidebar/floating/inset, collapsible offcanvas/icon/none), SidebarHeader, SidebarFooter, SidebarContent, SidebarGroup with its label, action and content, SidebarMenu, SidebarMenuItem, SidebarMenuButton (active, sizes, a tooltip while collapsed to icons), SidebarMenuAction, SidebarMenuBadge, SidebarMenuSkeleton, SidebarMenuSub and its items and buttons, SidebarSeparator, SidebarTrigger, SidebarRail, SidebarInset, and the mobile sheet, which in a desktop app is the narrow-window sheet. SidebarInput is in the reference's source and is built too. Later changes need the rest.
2. **Keyboard: shadcn's model.** Each menu button is its own Tab stop; there is no single stop moved with arrows. The toggle shortcut is not shadcn's ctrl+b (tmux's prefix in a terminal), neither window-wide nor scoped to the sidebar's area: it is a Brindle command, "Toggle Sidebar", on ctrl-shift-b, global in the window, terminal and agent zone focus included, toggling the active tab's sidebar, listed in the command palette only while the active tab has one, and rebindable like any action (G-SB5).
3. **Settings composes it.** The section list is a SidebarMenu and the section content sits in a SidebarInset. `src/settings_dialog.rs` leaves the `design R5` exception and joins `agent_views_compose_only`.
4. **Gaps G-SB1 to G-SB5 approved** as proposed (below, "Gaps").

## Goals / Non-Goals

**Goals:**
- Every part of the reference's Sidebar, with its variants, sizes and states, controlled by its owner, and the differences each classified below.
- The settings tab body built from the Sidebar and other `brindle-ui` components, setting no styling (`design R5`).

**Non-Goals:**
- **Collapsible sections in settings.** Collapsible is built and shown in the gallery's sidebar; the settings tab has one group and no sub-menus.
- **Remembering the collapsed state across launches.** The reference writes a cookie; Brindle keeps it in the owner for the owner's lifetime (D9).
- **Right-to-left layout** (G-SB3).
- **Styling the Theme, Profiles, Fonts and Clipboard sections' contents.** They stay on the `design R5` row until each next changes (D12).
- Any new config key, or any change to the wire, state files or the terminal server. (Where a `[keybindings]` key acts does change: D18.)

## Layers

| Part | Kind | Crate and module |
|---|---|---|
| `SidebarState`, `WindowWidth`, `SidebarPresentation`, `presentation`, `SidebarState::toggled`, `skeleton_width` | pure (GPUI-free model and functions, unit-tested in the file) | `brindle-ui`, `components/sidebar.rs`, `components/sidebar_menu.rs` |
| The sidebar's looks: widths per presentation and variant, menu and sub-menu button looks, group label, action, badge and skeleton looks | pure style functions, as `button_style` | `brindle-ui`, `style.rs` |
| The sidebar tokens and their neutral values | pure values | `brindle-ui`, `theme.rs` |
| `SidebarProvider`, `Sidebar` and the other parts, `Skeleton`, Sheet's left side | `RenderOnce` builders (shell) | `brindle-ui`, `components/` |
| The sidebar scope (the state the parts read while drawn) | element, as `ThemeScope` | `brindle-ui`, `components/sidebar.rs` |
| `Collapsible`, `CollapsibleTrigger`, `CollapsibleContent` and the collapsible scope | `RenderOnce` builders and a scope element (shell) | `brindle-ui`, `components/collapsible.rs` |
| `ToggleSidebar` ("Toggle Sidebar", `toggle_sidebar`, ctrl-shift-b in `Workspace`) | action table | `brindle`, `src/actions.rs` |
| Handling `ToggleSidebar` only while the active tab has a sidebar, and passing it to that tab's view | entity (shell) | `brindle`, `src/workspace.rs` |
| Deriving the sidebar tokens from a terminal theme | pure | `brindle`, `src/theme.rs` |
| Which settings stops exist for a presentation (`section_stops`) and `FocusFacts` | pure | `brindle`, `src/settings_dialog.rs` |
| `SettingsDialog`: holds `SidebarState` and the focus handles, composes the parts | entity (shell) | `brindle`, `src/settings_dialog.rs` |
| The Theme section's list and editor, moved | view code, unchanged | `brindle`, `src/settings_dialog/themes_view.rs` |

No platform seam is touched: the narrow-window test reads `Window::viewport_size`, the same on every platform. No crate reference changes direction (`ports R1`–`R3`); `brindle-ui` still names `gpui` and `log` alone.

## Decisions

### D1. Files and parts

`ui/src/components/sidebar.rs` holds the provider, the sidebar, header, footer, content, separator, input, trigger, rail, inset and the G-SB1 inset header and content, and the state model. `ui/src/components/sidebar_menu.rs` holds the group and its label, action and content, the menu, item, button, action, badge, skeleton, sub-menu, sub-item and sub-button. `ui/src/components/skeleton.rs` holds `Skeleton`, and `ui/src/components/collapsible.rs` the Collapsible (D17). Each starts `//! Follows:` with its docs URL (`design R6`): `https://ui.shadcn.com/docs/components/sidebar` twice, `https://ui.shadcn.com/docs/components/skeleton`, `https://ui.shadcn.com/docs/components/collapsible`. Two sidebar files, not one, keep each under the size `menu.rs` already reaches; `tests/architecture.rs` reads every `components/*.rs`, so both are checked. Alternative: one `sidebar.rs` of every part (rejected for its size) or a `components/sidebar/` directory (rejected: the R6, R8 and R9 checks read `components/*.rs` alone).

### D2. Controlled state, presentation as a closed enum

The owner holds `SidebarState { open: bool, open_mobile: bool }` (the reference's `open` and `openMobile`: two independent facts, not exclusive states, so two fields and not an enum, `types R1`). `SidebarState::default()` is open with the sheet closed (`defaultOpen = true`, `openMobile = false`). The provider takes the state and `on_change(&SidebarState, window, cx)`, the reference's controlled `open`/`onOpenChange` and `setOpenMobile`.

What is drawn is one value, computed by a pure function from the state, the sidebar's `SidebarCollapsible` and the window's width:

```rust
pub enum WindowWidth { Narrow, Wide }            // window_width(px): below 768px is Narrow
pub enum SidebarCollapsible { Offcanvas, Icon, None }
pub enum Collapse { Offcanvas, Icon }
pub enum SidebarPresentation {
    Fixed,                    // collapsible none: always drawn expanded, at every width
    Sheet { open: bool },     // Narrow and collapsible: the narrow-window sheet
    Expanded,
    Collapsed(Collapse),
}
```

The types rule out a sheet collapsed to icons, a non-collapsible sidebar that collapses, and a collapse mode of none. `SidebarState::toggled(self, WindowWidth)` flips `open_mobile` when narrow and `open` when wide, as `toggleSidebar`. `SidebarPresentation::menu_reachable()` (the menu is drawn: `Fixed`, `Expanded`, `Collapsed(Icon)`, `Sheet { open: true }`) and `traps_focus()` (`Sheet { open: true }`) are what an owner's stop list reads. The reference's `state` (`expanded`/`collapsed`) is `presentation`'s wide half.

Alternative: the provider keeps the state itself, as the reference's uncontrolled `defaultOpen`. Rejected as a constraint: a `RenderOnce` builder keeps nothing across frames, the same reason a `Toggle`'s owner holds `pressed`.

### D3. Parts read the state from a scope, as React's context

The provider wraps its children in a sidebar scope: an element that makes `SidebarContext { state, width, on_change }` readable while its children are laid out, prepainted and painted, restoring the outer one after, as `ThemeScope` does for tokens (gpui renders a `RenderOnce` child inside its parent's `request_layout`, so a part's `render` runs inside the scope). `Sidebar` adds its `presentation` the same way for the parts inside it. A part copies what it needs (the toggle's new state, the presentation) into its handlers when it renders, so a click handled after the frame needs no scope. A part drawn outside any provider draws as expanded and wide, and its trigger asks nothing. Alternative: pass the state to every part (`SidebarMenuButton::new(id, label, &state)`): rejected, because every part's API would differ from the reference's and an owner could pass two parts two states.

The provider takes an id, `SidebarProvider::new(id, state)`, as `Collapsible::new(id, open)` does. The parts' own ids are fixed (`ui-sidebar-rail`, `ui-sidebar-content`), and gpui keys an element's state by the path of ids above it, so without the provider's id every sidebar in a window shares one rail's state: the rails away from the pointer cancel the tooltip of the one under it.

### D4. Toggling: trigger, rail and the Toggle Sidebar command

The trigger (`Button::icon_only(id, Icon::PanelLeft, "Toggle Sidebar")`, ghost, `IconSm`) and the rail (a 1rem strip, `ResizeLeft` or `ResizeRight` pointer by side and state, no focus handle, a button node named `Toggle Sidebar`) call `on_change(state.toggled(width))`. `brindle-ui` binds no key for the Sidebar and has no sidebar action: the reference's provider-owned ctrl+b listener is replaced by the owner's own command (G-SB5), and an owner toggles with the same `state.toggled(window_width(..))`.

In Brindle the command is the app's, declared as the other window commands are in `src/actions.rs`: `ToggleSidebar` in the `actions!` list, an `ACTIONS` entry `("toggle_sidebar", Some("Toggle Sidebar"), …)` (its label lists it in the palette, its name makes it bindable from the config and `--action`), and `KeyBinding::new("ctrl-shift-b", ToggleSidebar, w)` in `default_bindings()`'s `Workspace` context, where `ctrl-shift-t`, `ctrl-shift-p` and `ctrl-shift-,` sit, so it acts from a terminal or an agent zone too (the `Workspace` element is their ancestor, and no `Terminal` or `AgentZone` binding takes ctrl-shift-b; ctrl-b itself still reaches the shell). `Workspace::render` registers `.on_action(cx.listener(Self::toggle_sidebar))` only while the active tab has a sidebar, as it registers `DismissNotices` only while a notice shows and `UnlockSecrets` only while secrets are locked; the palette lists only actions the dispatch tree can handle (`palette_lists_only_available_actions`), so "Toggle Sidebar" is listed exactly then, and `palette_lists` needs no new fact. `Workspace::toggle_sidebar` calls the active tab's view (today the settings tab: `SettingsDialog::toggle_sidebar`), which sets its `SidebarState` to `toggled(window_width(..))`. Whether a tab has a sidebar is a pure fact of its content (`TabContent::has_sidebar`: `Settings(_)` yes, `Zones(_)` no, matched without a `_ =>` arm), unit-tested.

The narrow-window sheet is drawn as the provider's last child, not `deferred` (D5): it sits under `Workspace` and `SettingsDialog` in the dispatch tree, so escape inside the sheet finds `UiSheet`, and ctrl-shift-b still reaches `Workspace`.

### D5. The narrow-window sheet

The provider and the owner read `window_width(window.viewport_size().width)` (logical pixels, the reference's `innerWidth`; the breakpoint is in pixels in both, so it doesn't move with the text size). In `Sheet { .. }` the sidebar draws no column; while open it draws `Sheet` on its side over the provider's area, 18rem wide, on `sidebar` with no padding, no close button, and its title `Sidebar` and description `Displays the mobile sidebar.` unseen but read (the reference's `sr-only` header and `[&>button]:hidden`). These are `sidebar.tsx`'s own classes on `SheetContent`, so they are crate-private options of `Sheet` the Sidebar sets, not Brindle additions. The sheet is not drawn `deferred`: `primitives/overlay.rs` says a modal view is never deferred, because the app renders its modals last in the window's tree where tree order paints them above the rest, and a deferred sheet would paint over, and take presses from, the command palette, the confirmations and the Secrets dialogs. `Sidebar` hands the sheet it builds to its `SidebarProvider` (a slot beside `SidebarFacts`), whose last child draws it, so tree order puts it over the inset beside it and under the modals, and, being inside the provider, it reads the theme scope as any part does, so no token set is carried in. The rail goes the same way, through a slot of its own drawn just before the sheet, positioned from the provider's side by the sidebar's edge: the inset is an opaque later sibling and would otherwise paint over the rail's 2px line and its hover strip, which the reference's `z-20` rail keeps above the inset.

The Sheet's contract stays its owner's: the owner keeps Tab among the sheet's stops (`traps_focus()`), moves focus to the sheet's first stop when it opens and gives it back when it closes. Escape and a press on the overlay ask `on_change` with `open_mobile: false`. Choosing a menu button in the sheet leaves it open, as the reference's component does; an owner that wants it closed sets `open_mobile` itself.

### D6. Sheet gains the left side

`Sheet::side(SheetSide::{Left, Right})`, default `Right`: the reference's `side` prop, of which Brindle draws the two sides it uses (`top` and `bottom` wait for a use, `types R12`). Left draws the panel at the area's start with `border-r`. Not an addition (`design R8`): the reference has both sides.

### D7. Sidebar tokens

`Tokens` gains `sidebar`, `sidebar_foreground`, `sidebar_primary`, `sidebar_primary_foreground`, `sidebar_accent`, `sidebar_accent_foreground`, `sidebar_border` and `sidebar_ring`, shadcn's variables. `neutral_light()` and `neutral_dark()` take `apps/v4/registry/themes.ts`'s neutral values (light `#fafafa`, `#0a0a0a`, `#171717`, `#fafafa`, `#f5f5f5`, `#171717`, `#e5e5e5`, `#a1a1a1`; dark `#171717`, `#fafafa`, `oklch(0.488 0.243 264.376)` clamped to sRGB, `#fafafa`, `#262626`, `#fafafa`, white at 10%, `#737373`), each with its source value in a comment as the others have. The docs page's Theming snippet gives the dark ring as `oklch(0.439 0 0)`; the registry's theme file is what `shadcn init` writes, so it wins, and `ui/README.md` notes the docs' value.

`src/theme.rs` derives them for the window and zone sets from the set's own: `sidebar` = `card`, `sidebar_foreground` = `card_foreground`, `sidebar_primary`(`_foreground`) = `primary`(`_foreground`), `sidebar_accent`(`_foreground`) = `accent`(`_foreground`), `sidebar_border` = `border`, `sidebar_ring` = `ring`. The neutral sets put the sidebar a shade off the background in light and on the card in dark; the derived sets' card is already a mix of background towards foreground, which gives the same separation. The legibility test (`ui_tokens_are_legible_for_every_builtin`) gains the three sidebar pairs (spec `ui-theme-tokens`, "Legible sidebar pairs"). Alternative: draw the sidebar from existing tokens with no new fields. Rejected: the parts would name tokens the reference doesn't, and a set could never give its sidebar a colour of its own.

### D8. Keyboard model

Each enabled `SidebarMenuButton`, `SidebarMenuAction`, `SidebarGroupAction` and `SidebarMenuSubButton` given `.focus(&handle)` is a stop; without a handle it is not, as `Button`. Enter and space act on key-down through `activates` (the listed "Enter and space act on key-down"); a primary click activates and focuses the control without a ring (`focus_from_pointer`). Arrows, home and end are bound to nothing there. The owner lists the stops in `FocusStops::stops` in drawn order, and drops them while `menu_reachable()` is false. A focused control shows a 2px band in `sidebar_ring` (the reference's `ring-2 ring-sidebar-ring`, drawn with `FocusRing` as the listed "focus ring is a band" deviation, at the sidebar's width and colour).

### D9. No persistence

The reference keeps the open state in a `sidebar_state` cookie for 7 days. `brindle-ui` does no IO (`ports R2`, `brindle_ui_does_no_io_of_its_own`), so it writes nothing, and an owner that wants the state kept writes it itself. The settings tab keeps its `SidebarState` in `SettingsDialog`, for the tab's life: a new settings tab starts expanded. Alternative: a config key or a state-file field for it. Rejected for now: no persisted state is needed by the settings tab, and a key is a config change (`process R15`) that waits for a sidebar whose state is worth keeping.

### D10. Skeletons

`Skeleton` is shadcn's (`bg-muted rounded-md animate-pulse`): a block on `muted` drawn at the pulse's strength for the step its owner gives (`.pulse(step)` of `SKELETON_STEPS`), steady at full strength without one; it takes no focus and has no node. `SidebarMenuSkeleton` is `h-8 gap-2 rounded-md px-2`, an optional `size-4` skeleton and a `h-4` bar whose maximum width is `skeleton_width(&id)`: a pure hash of the skeleton's id into 50% to 90%. The reference draws a random width once per mount and keeps it; a `RenderOnce` builder has no mount, so a random width would change every frame, and the id gives the reference's "fixed while it is drawn".

### D11. The settings tab's composition

After block `sidebar-01`, the reference's application page:

```
SidebarProvider (state from SettingsDialog)
├── Sidebar (side left, variant sidebar, collapsible offcanvas)
│   ├── SidebarContent
│   │   └── SidebarGroup
│   │       └── SidebarGroupContent
│   │           └── SidebarMenu: one SidebarMenuItem per section, each a SidebarMenuButton
│   │               (its label, active when shown, its own focus handle, `settings-section:NAME`)
│   └── SidebarRail
└── SidebarInset
    ├── SidebarInsetHeader (G-SB1): SidebarTrigger, vertical Separator, Breadcrumb (G-SB4)
    └── SidebarInsetContent (G-SB1): the section's content, then the error as a destructive Alert
```

The section buttons have no icons, as `sidebar-01`'s. `collapsible offcanvas` is the reference's default and what `sidebar-01` uses; `icon` would need an icon per section, and `none` (as `sidebar-13`, a dialog) would leave the Toggle Sidebar command and the narrow-window sheet with nothing to do in settings, which the user asked for. The secrets dialogs stay last in the tree. The error line, tinted by hand today, becomes `Alert::untitled(id)` in the destructive variant. The settings tab opens with focus on the section's first stop, as today.

Tab order follows the drawn order: the section buttons (while `menu_reachable()`), the trigger, the section's stops, its footer buttons, wrapping. While the sheet is open, its section buttons alone (`traps_focus()`). The pure `section_stops(presentation) -> SectionStops::{Menu, SheetOnly, NoMenu}` decides which, unit-tested; `stops()` gathers the handles for it. When the list goes out of sight with a section button focused, whether the window narrowed or the command collapsed it, focus goes to the trigger. While the sheet is open it is modal: the list, editor and footer behind it take no keys, and the Toggle Sidebar command does nothing while a Secrets dialog is open. A sheet left open when the window widens is closed for good.

### D12. The Theme section's drawing moves out

To join `agent_views_compose_only`, `src/settings_dialog.rs` must hold no styling call, and the Theme section's list and editor (swatches in a theme's own colours, labels, notes) are drawn there by hand. They move unchanged to `src/settings_dialog/themes_view.rs` (an `impl SettingsDialog` block, as `remotes_view.rs`), which joins the `design R5` row beside `clipboard.rs`, `fonts.rs` and `profiles.rs`, and ends there the next time the Theme section changes. Alternative: compose the Theme section now. Rejected for this change: its swatches have no shadcn counterpart, so it needs gaps of its own, and the section's behaviour doesn't change here.

### D13. The section actions and the dump

`SettingsSectionPrev`, `Next`, `First` and `Last` stay in `ACTIONS` as unlabelled actions (`settings_section_next`, …): the e2e cases drive sections with them and a user may bind them. Their `SettingsSections` bindings (up, down, home, end) and the `SettingsSections` context go, with `sections_handle`. Each section has its own focus handle, keyed by its `Section` (`types R3`). `FocusFacts::on_sections` becomes "a section's button has focus", and `focus_target` keeps its rule: focus stays on the button whose section was just shown.

The focus line's `stop=` word for a section button is `section NAME` (`section Fonts`), and for the trigger `Toggle Sidebar`. The hit names: `settings-section:NAME` moves onto each menu button, the trigger is `settings-field:Toggle Sidebar`, the rail `settings-field:Sidebar rail`, and `settings-field:sections` goes. `docs/reference/debug-hooks.md` changes with them. The `--- settings` line is unchanged.

### D14. Semantics

Following the reference's elements (`design R9`): the menu a `List`, each item a `ListItem` at its place of the count, each menu button, menu action, group action, trigger and rail a `Button` named by its text or the name its constructor takes (an action has no text: `SidebarMenuAction::new(id, icon, name)`, as `Button::icon_only`), a sub-menu button a `Link` (the reference's `<a>`), the inset `Main` (a new `a11y::Role::Main`, mapped to AccessKit's `Main`), and the sheet a dialog named `Sidebar`, described `Displays the mobile sidebar.`. The header, footer, content, group, label, separator, badge and skeletons have no node. A collapsed-to-icons button keeps its label as its name. The active button's `selected` state is G-SB2. Settings exposes its body as the spec `accessibility` delta says.

### D15. Width changes don't animate

The reference slides and resizes over 200ms (`transition-[left,right,width] duration-200 ease-linear`). Brindle's sidebar changes at once: the listed "Only opening animates" (gpui 0.3.0 has no CSS transitions). The narrow-window sheet fades in as every overlay does.

### D16. The responsive exception

`ui/README.md`'s "No responsive breakpoints" says layouts are always shadcn's `sm:` ones. The Sidebar's 768px breakpoint is the one exception, from user decision 1 (the mobile sheet), with its `md:` rules (the inset variant's margins, the rail and actions' larger hit areas) applied by `WindowWidth`. The deviation's text says so.

### D17. Collapsible

shadcn's Collapsible is Radix's primitive with no classes of its own: `Collapsible` (the root: `open`, `onOpenChange`, `defaultOpen`, `disabled`), `CollapsibleTrigger` (a `<button>` with `aria-expanded` and `aria-controls`, or `asChild` on the owner's control) and `CollapsibleContent` (rendered only while open). In `ui/src/components/collapsible.rs`:

- `Collapsible::new(id, open)` with `.on_open_change(|&bool, window, cx|)` and `.disabled(bool)`: a column holding the owner's children inside a collapsible scope (`CollapsibleContext { open, disabled, on_open_change }`), the D3 mechanism, so the trigger and the content can sit anywhere inside it, as the Sidebar examples nest them inside a group label or a menu item. Controlled only: the owner holds `open` and starts it at its own default (the reference's `defaultOpen`), the same constraint as the provider's.
- `CollapsibleTrigger::new(id, name)`: Radix's unstyled trigger, a button around the owner's children that takes the owner's focus handle, flips on a primary click and on enter or space (`activates`), and draws nothing of its own but the focus ring; named by its constructor, as a control whose content may be an icon.
- `CollapsibleContent::new()`: its children while open, nothing (no room, no stops) while closed.
- **Triggers on other controls** stand in for `asChild`: `Button::collapsible_trigger()`, `SidebarGroupLabel::collapsible_trigger()` and `SidebarMenuButton::collapsible_trigger()` read the nearest collapsible scope, flip it when activated, and expose its expanded state (as `SidebarMenuButton::expanded` does, D14). These are the controls the reference's examples put under `CollapsibleTrigger asChild` (`collapsible-demo`'s ghost icon button, `sidebar-group-collapsible`'s label, `sidebar-menu-collapsible`'s menu button). They aren't Brindle additions but the shape `asChild` takes without a `Slot` (the constraint the table names).
- **Semantics** (`design R9`): a trigger is a `Button` with `expanded` set, answering `Assistive::{Expand, Collapse}` through its keyboard path; the content has no node, as Radix's has no role. `aria-controls` has no counterpart (listed "no relations").
- **The examples' trigger looks**: `sidebar-group-collapsible` gives the label `text-sm hover:bg-sidebar-accent hover:text-sidebar-accent-foreground` and a trailing `ChevronDownIcon` turned 180° while open; `sidebar-menu-collapsible` ends the button in a `ChevronRightIcon` turned 90° while open. A view can't set those classes (`design R5`), so the two `collapsible_trigger()` options draw them (G-SB6). The turn is drawn as the icon it ends at (`chevron-up`, `chevron-down`), with no transition.

Sub-menus inside an icon-collapsed sidebar stay hidden (`SidebarMenuSub`'s `group-data-[collapsible=icon]:hidden`), whatever their collapsible says.

### D18. Where a config key acts

`user_bindings` binds every config key in `Terminal` only, so a rebound `toggle_sidebar` could never act in the settings tab, the only tab with a sidebar. The user chose (2026-12-21) that a config key acts wherever its action's default does:

- An action whose defaults include a `Workspace` binding is window-wide. Its config key is bound in `Terminal`, as now, and in `Workspace` too. The set is derived from `default_bindings()` by a pure function, not listed a second time.
- `"none"` names no action, so it is judged by its key: when a default binds that key in `Workspace`, the `none` is bound there too.
- A key that types text (its first keystroke has no ctrl, alt or platform modifier and isn't a function key) stays in `Terminal` only, or it couldn't be typed in a field or a prompt. A pure function decides, on the parsed keystroke.
- A nearer context still wins, as gpui resolves it: a key `AgentZone` or a text input binds itself keeps that meaning there.
- Accepted: on layouts that type characters with ctrl-alt (AltGr), a user who binds such a key to a window-wide action loses that character in text fields, as they already do in a terminal.

Binding both contexts keeps a config key ahead of a default in `Terminal`, as today. One config entry can now make two bindings, but at most one finding.

## Design system

The reference: https://ui.shadcn.com/docs/components/sidebar (and the parts' source above) unless the row says otherwise. Kinds: **constraint** (names its gpui fact or rule), **approved gap** (the user chose it, with the date), **gap to approve** (an id below; not built until answered).

| Part | Follows | Difference | Kind |
|---|---|---|---|
| SidebarProvider | Sidebar, `SidebarProvider` | Controlled only: the owner holds `SidebarState`; no `defaultOpen` with internal state | constraint: a `RenderOnce` builder keeps no state across frames (as `Toggle`'s `pressed`) |
| SidebarProvider | Sidebar, `SidebarProvider` | No `sidebar_state` cookie | constraint: `ports R2`, `brindle_ui_does_no_io_of_its_own` |
| SidebarProvider | Sidebar, `SidebarProvider` | Fills its owner's area (`size_full`), not `min-h-svh` | constraint: a tab's body is an area of the window under the tab strip (the Sheet's listed "covers its owner's area") |
| SidebarProvider | Sidebar, "Width" | `.width(rems)` and `.width_icon(rems)` are the source's `--sidebar-width` and `--sidebar-width-icon`; no `--sidebar-width-mobile` | none: the docs name a mobile variable the source never reads; the source's fixed 18rem is followed |
| Sidebar | Sidebar, `Sidebar` | An in-flow column as tall as the provider's area, not `fixed inset-y-0 h-svh` beside a gap element | constraint: as the provider's row (it would cover the tab strip) |
| Sidebar | Sidebar, `Sidebar` | Collapsing and expanding change at once, no 200ms slide | constraint: listed "Only opening animates" (gpui 0.3.0 has no CSS transitions) |
| Sidebar | Sidebar, `Sidebar` | No `dir` prop | approved gap (G-SB3, approved by the user 2026-12-21) |
| Narrow-window sheet | Sidebar (mobile) and https://ui.shadcn.com/docs/components/sheet | Covers the provider's area, not the viewport; fades in, no slide | constraint: listed Sheet and "Only opening animates" deviations |
| Narrow-window sheet | `use-mobile.ts` | Narrow from `Window::viewport_size`'s width, read each render, not a media query | constraint: gpui has no media queries; the window's logical width is `innerWidth` |
| Sheet side left | https://ui.shadcn.com/docs/components/sheet | Sides left and right only, no top or bottom | constraint: `types R12` (a variant for a meaning the code has) |
| SidebarTrigger | Sidebar, `SidebarTrigger`; https://ui.shadcn.com/docs/components/button | none (ghost `icon-sm`, lucide `panel-left`, named `Toggle Sidebar`) | |
| SidebarRail | Sidebar, `SidebarRail` | none but the `title` drawn as a Tooltip, below (1rem strip, 2px hover line in `sidebar-border`, resize pointer, no Tab stop) | |
| Toggle shortcut | `sidebar.tsx`, `SIDEBAR_KEYBOARD_SHORTCUT` (ctrl or meta + b on `window`) | No shortcut in the component; the app's "Toggle Sidebar" command on ctrl-shift-b, global in the window, toggling the active tab's sidebar, listed in the palette only while the active tab has one, rebindable (D4) | approved gap (G-SB5, approved by the user 2026-12-21) |
| SidebarHeader, SidebarFooter, SidebarContent, SidebarSeparator | Sidebar | none (`gap-2 p-2`; content scrolls with no scroll bar; separator `mx-2` in `sidebar-border`) | |
| SidebarInput | Sidebar, `SidebarInput`; https://ui.shadcn.com/docs/components/input | none (`h-8 w-full bg-background shadow-none`, a crate-private height of `Input`) | |
| SidebarGroup, label, action, content | Sidebar, `SidebarGroup` | No `asChild`: parts take children and a press handler | constraint: gpui has no `Slot`; an element can't take another's props |
| SidebarMenu, item, button | Sidebar, `SidebarMenuButton` | No `asChild` (the button takes its icon and label; `expanded` stands for the `aria-expanded`/`data-open` a dropdown or collapsible trigger would set) | constraint: as above |
| SidebarMenuButton tooltip | Sidebar; https://ui.shadcn.com/docs/components/tooltip | Shown at the pointer after 500 ms, on hover only, not `side="right"` on focus too | constraint: listed Tooltip deviations ("Placed at the pointer", "Hover only") |
| Focus ring of the menu's controls | Sidebar (`focus-visible:ring-2 ring-sidebar-ring`) | A 2px band outside the control; no `overflow-hidden` on a menu button or sub-menu button | constraint: listed "The focus ring is a 3px band", here at the sidebar's 2px; the ring is a child outside the button's box, which the button's own overflow would clip to its corners (the label truncates itself) |
| SidebarRail | Sidebar, `SidebarRail` (`title="Toggle Sidebar"`); https://ui.shadcn.com/docs/components/tooltip | The native `title` is drawn as the Tooltip component (`Toggle Sidebar`, no shortcut), with its 500 ms rest and placement, expanded and collapsed; the tooltip has no hitbox (the rail's presses, pointer and hover line are unchanged) and adds no node (the rail's own node is already named `Toggle Sidebar`) | approved by the user 2026-12-21 (shadcn has a Tooltip component for it, as the trigger's and the icon-collapsed menu buttons' tooltips use) |
| Active menu and sub-menu button | Sidebar (`data-active`, no ARIA state) | The active button's node is selected | approved gap (G-SB2, approved by the user 2026-12-21) |
| SidebarMenuAction, SidebarMenuBadge | Sidebar | none but the next row (`showOnHover` from group hover and the item's handles' `contains_focused`; a 0.5rem larger hit area in a narrow window) | |
| SidebarMenuAction | Sidebar (`aria-expanded:opacity-100`, a Radix trigger's state) | No `expanded` state: an action asks its owner and holds no popup; no option is added until an app needs one | constraint: as `asChild` above (an action can't take a trigger's `aria-expanded`) |
| SidebarMenuSkeleton | Sidebar, `SidebarMenuSkeleton` | Width from the id's hash, not random per mount | constraint: a `RenderOnce` builder has no mount and keeps no state; a random width would change every frame |
| Skeleton | https://ui.shadcn.com/docs/components/skeleton | Pulses at the owner's step, not a CSS animation | constraint: listed "Spinner and Shimmer step from the owner's clock" (each frame is a whole-window render) |
| SidebarMenuSub, item, button | Sidebar | The sub-button's press asks the owner; no `href`. The sub-menu's `translate-x-px` and the button's `-translate-x-px` are drawn as 1px `left` offsets | constraint: as Breadcrumb's listed link (an app has no `href`) |
| SidebarInset | Sidebar, `SidebarInset` | none (`main`, the inset variant's `m-2 ml-0 rounded-xl shadow-sm` while wide) | |
| Inset header and content | blocks `sidebar-01` page markup (`header flex h-16 shrink-0 items-center gap-2 border-b px-4`, `div flex flex-1 flex-col gap-4 p-4`) | Parts with no component counterpart | approved gap (G-SB1, approved by the user 2026-12-21) |
| Sidebar tokens | Sidebar, "Theming"; `registry/themes.ts` | none in the neutral sets; Brindle's derived sets map them from their own tokens (D7) | |
| Settings: section list | blocks `sidebar-01` | Labels without icons, one group without a label | none (`sidebar-01`'s items have no icons; `sidebar-13`'s settings list is one unlabelled group) |
| Settings: header breadcrumb | https://ui.shadcn.com/docs/components/breadcrumb; blocks `sidebar-01`, `sidebar-13` | One item, the section, not a parent link before it | approved gap (G-SB4, approved by the user 2026-12-21) |
| Settings: error line | https://ui.shadcn.com/docs/components/alert | none (destructive Alert, untitled) | |
| Collapsible | https://ui.shadcn.com/docs/components/collapsible | Controlled only: the owner holds `open`; no `defaultOpen` with internal state | constraint: a `RenderOnce` builder keeps no state across frames |
| CollapsibleTrigger | Collapsible, `CollapsibleTrigger` | No `asChild`: a button, a sidebar group label or a sidebar menu button acts as the trigger through `collapsible_trigger()` | constraint: gpui has no `Slot` |
| CollapsibleTrigger | Collapsible, `CollapsibleTrigger` | No `aria-controls` | constraint: listed "Accessibility states gpui can't set" (no relations) |
| CollapsibleContent | Collapsible, `CollapsibleContent` | No `forceMount`, no `--radix-collapsible-content-height` for an animation | constraint: listed "Only opening animates" (nothing to animate with); content is drawn only while open, as Radix's default |
| Collapsible group label and menu button | examples `sidebar-group-collapsible`, `sidebar-menu-collapsible` | The examples' trigger looks (label `text-sm` with a hover accent and a chevron, menu button's trailing chevron) drawn by the parts, the chevron's turn shown as the icon it ends at, at once | approved gap (G-SB6, approved by the user 2026-12-21) (the turn without transition is a constraint: gpui 0.3.0 can't rotate a `div`, listed "Only opening animates") |

## Gaps

The user answers these before they are built (`design R3`). Each solution is built from shadcn/ui components and marked as a Brindle addition where it adds a part (`design R8`). G-SB1 to G-SB5 were approved by the user on 2026-12-21 as proposed; G-SB6 waits for an answer.

- **G-SB1 (approved by the user 2026-12-21). An inset header and an inset content part.** shadcn draws a page's header and body in the page's own markup (`sidebar-01`: `<header className="flex h-16 shrink-0 items-center gap-2 border-b px-4">` holding `SidebarTrigger className="-ml-1"`, `Separator orientation="vertical" className="mr-2 data-vertical:h-4"` and a `Breadcrumb`; then `<div className="flex flex-1 flex-col gap-4 p-4">`). A Brindle view can't set that padding, border or height (`design R5`). Proposed: `SidebarInsetHeader` (that header: the trigger, the 1rem vertical separator, then the owner's children) and `SidebarInsetContent` (that body, scrolling), in `sidebar.rs`, each `//! Brindle addition (G-SB1): …` and listed in `ui/README.md`. Without it, settings can't leave `design R5`.
- **G-SB2 (approved by the user 2026-12-21). The active button reads as selected.** The reference sets `data-active` alone, so a screen reader can't tell the shown section. Today's settings list reads its shown section as a selected tab. gpui 0.3.0 has no `aria-current` setter (listed "Accessibility states gpui can't set"). Proposed: `Semantics` with `selected: true` on the active `SidebarMenuButton` and `SidebarMenuSubButton` (AccessKit's selected, which Orca and Narrator read), as `//! Brindle addition (G-SB2): …`. The spec deltas (`ui-components` "Sidebar semantics", `accessibility`) are written with it. (The alternative was the description `current` read after the name, as `TabTrigger::description`, G32.)
- **G-SB3 (approved by the user 2026-12-21). No right-to-left.** The reference's `dir` passes a direction to the narrow-window sheet, and its classes flip in RTL. Brindle lays out left-to-right everywhere (the tab list's listed "left-to-right only"). Proposed: leave `dir` out and list it as a missing feature; `side` still places the sidebar right.
- **G-SB4 (approved by the user 2026-12-21). The settings breadcrumb holds the section alone.** `sidebar-01` and `sidebar-13` show a parent link (`Settings`, hidden below `md`) before the page. Brindle's settings have no page above the sections to link to, and `Settings` is already the tab's title. Approved: a one-item `Breadcrumb` whose item is the shown section as the current page.
- **G-SB5 (approved by the user 2026-12-21). The toggle shortcut is a Brindle command, not the component's ctrl+b.** The reference's provider listens for ctrl or meta + b on the whole page. In Brindle ctrl-b belongs to the terminal (tmux's prefix), and the user wanted the toggle global rather than limited to focus inside the sidebar. Approved: `brindle-ui` binds no key; the app's `ToggleSidebar` ("Toggle Sidebar", `toggle_sidebar`) is bound to ctrl-shift-b in the `Workspace` context, acts from any focus in the window, toggles the active tab's sidebar, and is handled, so listed in the palette, only while the active tab has one (D4). Brindle's window shortcuts are ctrl-shift-letter, and ctrl-shift-b was free.
- **G-SB6 (approved by the user 2026-12-21). The collapsible sidebar triggers' looks.** shadcn's examples style a group label acting as a collapsible's trigger in the page's markup (`sidebar-group-collapsible`: `text-sm hover:bg-sidebar-accent hover:text-sidebar-accent-foreground`, then `ChevronDownIcon className="ml-auto … group-data-[state=open]/collapsible:rotate-180"`), and end a menu button acting as one in `ChevronRightIcon className="ml-auto … rotate-90"` while open. A view can't set those classes (`design R5`). Proposed: `SidebarGroupLabel::collapsible_trigger()` and `SidebarMenuButton::collapsible_trigger()` draw them, the label's chevron `chevron-down` closed and `chevron-up` open, the button's `chevron-right` closed and `chevron-down` open, each `//! Brindle addition (G-SB6): …` and listed in `ui/README.md`. Without it a collapsible group or sub-menu still works, but shows no chevron and the label keeps its `text-xs` look. Alternative: the trigger options only flip and expose state, and the chevrons wait for a change that needs them.

## Types and failures

The closed enums are `WindowWidth`, `SidebarCollapsible`, `Collapse`, `SidebarPresentation`, `SidebarSide::{Left, Right}`, `SidebarVariant::{Sidebar, Floating, Inset}`, `SidebarMenuButtonVariant::{Default, Outline}`, `SidebarMenuButtonSize::{Default, Sm, Lg}`, `SidebarMenuSubButtonSize::{Sm, Md}`, `SheetSide::{Left, Right}` and the app's `SectionStops`. The Collapsible adds no enum: its state is the owner's `bool`, and whether a control is a collapsible's trigger is the builder call, not a flag beside another. Each holds the reference's values only, and each is listed in `tests/architecture.rs`'s `REFERENCE_VARIANTS`, so an unlisted variant fails `brindle_additions_are_listed`. `SidebarPresentation` rules out the states D2 names. Section focus handles are keyed by `Section`, never by index.

The change has no expected failure of its own: the Sidebar does no IO, and a failed icon path is logged once, as every icon's. The settings tab's errors keep their place (now in the destructive Alert in the inset's content).

No wire message, protocol version, config key or state file changes, so `process R4`–`R6` and `R15` aren't engaged; nothing runs in the terminal server.

## Rules relied on and exceptions

- `design R1`–`R9`: the table above; R6 for the new files; R8 for G-SB1, G-SB2 and G-SB6; R9 for every part with a click handler or focus handle, the Collapsible's trigger included.
- `fcis R1`, `R5`, `R8`: the decisions (presentation, toggling, widths, looks, skeleton width, settings stops) are pure, with tests in their files.
- `ports R2`: no IO in `brindle-ui` (D9), and no key bound for the Sidebar; the toggle command is the app's (`src/actions.rs`).
- `types R1`, `R2`, `R3`, `R12`: the enums above, no `_ =>` arms, handles keyed by `Section`, sides only as used.
- `process R13`, `R14`: `render` reads only the window's size; nothing blocks.
- `testing R1`, `R13`, `R16`: the test plan below.
- **Exception ended:** `docs/architecture/README.md`'s `design R5` row drops `src/settings_dialog.rs` and gains `src/settings_dialog/themes_view.rs` (D12), which ends when the Theme section next changes; `agent_views_compose_only` gains `src/settings_dialog.rs`, and `design-system.md`'s enforcement list says so.

## Testing

- **Unit (`brindle-ui`, in each file):** `presentation` for every collapsible, width and state; `toggled` narrow and wide; `window_width` at 767 and 768px; the style functions' widths (16rem, 3rem, 4rem for floating and inset collapsed to icons, 0 offcanvas collapsed, 18rem sheet), menu and sub-menu button looks per variant, size, active, hovered and disabled; `skeleton_width` within 50%–90% and stable for an id; the neutral sidebar tokens; `default_bindings` binding no key to the Sidebar.
- **`TestAppContext` (`brindle-ui`):** trigger and rail ask `on_change` with the toggled state; resting on the rail shows the `Toggle Sidebar` tooltip, expanded and collapsed, and a press under it still asks; ctrl-b with a menu button focused asks nothing; a Collapsible's own trigger, a button, a group label and a menu button acting as its trigger flip it by click, enter and space, a disabled one asks nothing, and closed content draws nothing and holds no stop; tab through three buttons in a `FocusScope`, enter and space activate, down does nothing; an offcanvas-collapsed menu draws no button; a narrow window draws the sheet while open and escape asks to close it; a skeleton's width is the same across two frames.
- **Accessibility tree (`src/test_support/a11y.rs`, `components`):** the list, list items with their places, buttons and their names (collapsed to icons included), the sub-menu link, the `Main` inset, the sheet's dialog named `Sidebar`, G-SB2's selected state, and a collapsible trigger's expanded state and its Expand and Collapse actions.
- **App unit:** `TabContent::has_sidebar`; `palette_lists_only_available_actions` with `ToggleSidebar` available and not; the ctrl-shift-b binding in `Workspace` (`src/actions.rs`'s binding tests); `section_stops` per presentation; `focus_target` with a section button focused; the sidebar token derivation and the legibility test's sidebar pairs (`src/theme.rs`).
- **Window tests (`src/workspace/window_tests/settings.rs`, GPUI test window):** the Tab order (sections, trigger, list), enter on a section button shows it with focus staying, arrows do nothing, the editor holds its section on enter and on a click, ctrl-shift-b collapses and reopens, the palette's "Toggle Sidebar" collapses it and isn't listed while a terminal tab is active, a config binding to `toggle_sidebar` works, a collapsed list is skipped by Tab, the narrow-window sheet (the test window resized to 600px) opens from the trigger, shows a section and closes on escape with focus back on the trigger, a new settings tab starts expanded, the header's breadcrumb names the section, ctrl-b in a terminal tab leaves the settings tab's list as it was, and the accessibility scenarios of the `accessibility` delta. The existing tests that pressed up, down, home and end on the section list change to the new keys.
- **e2e:** the settings cases keep driving sections with `settings_section_*`; `tests/e2e/cases/settings.rs`'s focus check on `sections` reads `section Profiles`. No new case: no behaviour here needs the launched app.
- **Gallery:** a Sidebar page (each variant and collapsible mode, sides, a group with a label and action, items with actions, badges, skeletons and a sub-menu, the inset header and content, a collapsible group and a collapsible sub-menu, and a Collapsible on its own after `collapsible-demo`) and `--check` entries for the trigger, Tab through the menu, opening a collapsible group by keyboard, the rail's tooltip (shown at rest, hidden by a press that still toggles), and the icon-collapsed tooltip's presence. It opens a window: asked first (`testing R5`).
- **Manual (`docs/manual-checks/README.md`):** the rail's resize pointer, hover line and `Toggle Sidebar` tooltip, the icon-collapsed tooltip on a real pointer, resizing a real window across 768px with the settings tab open, and a screen reader reading the section buttons (`docs/manual-checks/accessibility.md`).

## Risks / Trade-offs

- [The scope (D3) relies on gpui rendering a `RenderOnce` child inside its parent's `request_layout`] → `ThemeScope` relies on the same and has a `TestAppContext` test; the sidebar scope gets one that a menu button inside the provider reads its state.
- [The sheet's keys and its place under the modals (D4, D5)] → a `TestAppContext` test presses escape with focus in the open sheet, and window tests press ctrl-shift-b there and press a command palette row that overlaps the open sheet.
- [ctrl-shift-b must beat whatever a terminal or agent zone does with it] → no `Terminal` or `AgentZone` binding takes it today. No tab today has both a sidebar and a terminal (settings holds none), so a window test can't press it from a terminal under a sidebar; a binding test pins that ctrl-shift-b is bound in `Workspace` alone and that no inner context binds it, and the first change that puts a sidebar beside zones adds that window test.
- [Derived sets may miss 4.5:1 for `accent_foreground` on `accent`, a pair the legibility test hasn't checked] → the test finds it at once; the fix is in the derivation, not the test. The old section list already drew its shown section in that pair.
- [The settings section list grows from 140px to 16rem and moves onto the sidebar colour, the error line becomes an Alert, and the content gains a header] → the reference's look, which the user asked for; called out in the PR.
- [Each section a Tab stop lengthens the Tab cycle by seven stops and a trigger] → the reference's model, the user's decision 2; collapsing the list removes them.
- [Moving the Theme section's drawing (D12) could read as dodging the rule] → the move is code-only and the row names it with the event that ends it.

## Migration Plan

One PR; nothing to migrate. User key bindings to `settings_section_*` keep working; the arrow keys on the section list stop moving it (the proposal's **BREAKING** line, `!` in the PR title). Rollback is the PR's revert.

## Open Questions

None.
