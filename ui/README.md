# brindle-ui

Brindle's shared UI components on GPUI 0.3.0, modelled on
[shadcn/ui](https://ui.shadcn.com): design tokens, overlay primitives, a
component set and the single-line `TextInput`. Brindle's own surfaces (the
settings dialog, the palettes, the find bar) are rebuilt on it in later
changes; nothing in the crate is specific to Brindle.

## Boundary

The crate depends on `gpui` and the `log` facade (a failed icon is logged once), and nothing else. It never depends on `brindle`,
`brindle-term-core` or `alacritty_terminal`, and knows nothing of terminals,
config or the app's actions table. The dependency direction is
`brindle → brindle-ui → gpui`, and a new dependency here is a change to that
rule, not a convenience.

## What is in it

- **Tokens** (`theme.rs`): `Tokens`, shadcn's token set (background/foreground
  pairs for card, popover, primary, secondary, muted, accent and destructive,
  plus border, input, ring and the radius), held in the `UiTheme` global and
  read through `cx.ui_theme()` (`ActiveTheme`), by value: the innermost
  theme scope's set while one is drawn, else the window's.
  `cx.window_theme()` reads the window's set whatever the scope (an owner
  inside a scope keeps its focus ring in it), and `cx.scoped_theme()` the
  scope's alone, for what a component carries to a tooltip it builds.
  `Tokens::neutral_light()` and
  `neutral_dark()` are shadcn's neutral sets. Mapping a terminal theme to
  tokens is the app's job. Beside it, the `UiFont` global holds the chrome's
  font family, read through `cx.ui_font()` (`ActiveFont`; GPUI's
  `.SystemUIFont` while unset). The app sets it with the tokens
  (`UiFont::set`) and on its own root; the crate's roots that GPUI draws
  apart from the app's tree (tooltips, the dragged tab) apply it themselves.
- **Styles** (`style.rs`): variants and sizes as enums, resolved by pure
  functions (`button_style`, `input_style`, …), the role `cva` plays in
  shadcn. Sizes are in rems, so everything follows the window's text size.
- **Primitives** (`primitives/`):
  - `layer`: the per-window `LayerStack`. Escape and outside presses act on
    the top layer only, and dismissals apply after the event, so a press
    outside a popover and the dialog under it closes the popover alone.
  - `Overlay<V>`: the open/close lifecycle of a `ManagedView`: it records
    what had focus, pushes a layer, focuses the view's initial handle (else
    its first stop, else itself), wraps it in a `FocusScope`, turns Escape
    and outside presses into a `Dismiss` request, and gives focus back on
    close. Its kind is an `OverlayKind`: `Modal` (`Overlay::modal()`, a
    backdrop that blocks the pointer) or `NonModal { blocks_outside }`
    (`Overlay::non_modal()` for a popover). A non-modal slot can block the
    pointer outside its view while open
    (`Overlay::new(OverlayKind::NonModal { blocks_outside: true })`, a
    select's menu): an outside press then only requests dismissal and
    reaches nothing beneath. `Overlay::tokens(Some(set))` (or `set_tokens`
    on a kept slot, and `ContextMenu::set_tokens`) draws the view in that
    set, the scope inside the `deferred` it may be lifted into.
  - `ThemeScope` (`ThemeScope::new(tokens, child)`), a Brindle addition
    with no shadcn counterpart (a web page would scope CSS variables on an
    element): draws `child` with `tokens` as the active set in its layout,
    prepaint and paint, restoring the outer set after each, so the
    innermost of nested scopes wins and list items laid out in prepaint
    follow it too. It swaps the set through the `UiTheme` global's cell, so
    it notifies no one and redraws nothing outside it. It can't reach a
    `deferred` child or a tooltip, both drawn after it has ended: a scope
    goes inside a deferred element (`Overlay::tokens`), and the crate's
    components carry the scope's set to their tooltips (`Tooltip::tokens`,
    filled at render by `Button`, `Toggle`, tab triggers, `Badge` and
    `Response`'s links). `TooltipFor` on a plain element can't, and keeps
    the window's set.
  - `FocusScope` and `FocusStops`: Tab and shift-Tab cycle through the stops a
    view lists, and never leave it. `on_step(callback)` tells the owner
    which stop Tab or shift-Tab just focused (not a focus a press moved),
    so it can bring a stop in a scrolled list into view.
  - `Anchored` and `place`: a box against its trigger on a side, aligned to
    its start, centre or end, flipping and clamping to stay in the window,
    or in a region of it given to `Anchored::within` (`place_within`).
    The trigger may be a zero-size rectangle (a point, for a context menu).
    `available_height` is the tallest a box may be beside its trigger (the
    larger room above or below it, or the window's height for a side
    placement, less the 8px `EDGE_MARGIN`), which caps a menu's height.
  - `ListNav` and `Typeahead`: roving highlight over enabled options, with or
    without wrapping, and type-to-select.
  - `focus_visible`: the per-window `Modality` (keyboard or pointer) that
    decides whether a focused control shows its ring. Only the keystroke
    observer that `brindle_ui::init` registers sets it back to keyboard
    after a pointer press, so an app that skips `init` loses its rings
    after the first click. A modifier pressed and let go alone (the ctrl
    of a ctrl-click) doesn't count. `FocusRing` draws the ring, for an app's own
    focusable element too.
  - `hit_targets`: the bounds a window's named elements were painted at in
    its last frame, for a test hook that presses an element by name. Off
    until the app calls `enable_hit_targets`; `.hit_target(name)` wraps an
    element (adding no layout node), `hit_scope(prefix, …)` records the
    names inside it as `PREFIX/NAME`, and the owner calls
    `clear_hit_targets` as its root renders. Records rely on every view
    repainting each frame, so a `cached` view would lose its children's.
    See "Test instrumentation" for the components' namers.
  - `text_selection` (pure, OpenSpec change `agents-chat-selection`):
    selecting drawn text. `Granularity::{Char, Word}` (`from_clicks`: a click
    count above two acts as two) and its `snap`, `word_bounds` (the word,
    or run of other characters, at an offset; `TextInput`'s and
    `TextArea`'s double click use it too), `floor_char`, `row_quads` (a
    range's quad per drawn row, a row it goes past to its end, a tail past
    a line break), `nearest` (where a point lands among drawn texts: the
    text holding it, one it is beside, the upper one's end in a gap, the
    first above them all, the last's end below them all), `edge_speed`
    (how fast a drag past a scroller's edge scrolls) and `edge_scroll` (a
    step of it, stopped once the end it goes toward is in view; one each
    `EDGE_STEP`).
  - `columns` (the crate's own): `table::Table`'s column widths.
    `text_width` measures a text whole and at its widest unbroken part
    (held to 12 ems of the text size, so a path, a URL or kana breaks
    inside its own cell and doesn't squeeze the numbers beside it),
    `column_tracks` turns what each column holds into the flex terms every
    row shares (pure), and `LaidOut` lays a cell's own element out before
    the columns are decided.
  - `selectable`: `SelectableText`, one text drawn with the range its
    owner names as selected (`.selected(range)`), in Zed's paint order:
    the runs' backgrounds, then the selection's quads in the foreground at
    28% (`SELECTION_OPACITY`, G31), then the glyphs, so a selection covers
    inline code's surface and sits under its glyphs. It shows the I-beam
    while the owner takes presses (`.on_press(|TextPress { text, offset,
    clicks, shift }, …|)`), and the pointing hand over a pressable range
    (`.pressable(ranges, modifiers, on_range)`, a response's links and
    citations) while the modifiers are held; it keeps no selection and
    writes no clipboard. `SelectionFrame<K>` is the owner's record of the
    texts drawn in its last frame (cleared as it renders, filled as each
    text paints: key, bounds clipped to the content mask and whole,
    layout), whose `hit(point, keep)` gives the text and offset a drag is
    over, and `shows_start(key)` and `shows_end(key)` whether a text's
    start and end were drawn in view.
  - `chip_text`: `ChipText` (G37), a `SelectableText` whose text holds
    chips: each `TOKEN_CHAR` is an `AttachmentSize::Inline` chip, laid out
    and wrapped by `token_rows` as a text area's token is, with the
    selection quads, the I-beam and the press of a `SelectableText`. A
    press on a chip is the owner's (`.on_chip(|index, …|)`, on the release
    over the same chip, `.chip_targets(names)` for the pointer steps), and
    the text and chips record into the owner's `SelectionFrame`, so a drag
    selects across them and the owner copies a chip as its label
    (`TextLeaf::chips`). A sent message's placed attachments.
- **Components** (`components/`), in two kinds:
  - stateless `RenderOnce` builders, controlled by their owner: `Button`
    (variants default, destructive, outline, secondary, ghost, link; sizes
    default, sm, lg, icon, icon-sm, icon-xs; the icon sizes are squares of
    2.25, 2 and 1.5rem, and the icon inside is 1rem, 0.75rem in icon-xs),
    `Input` (a frame around a `TextInput`), `Checkbox`, `Switch`, `Toggle`,
    the `Dialog` chrome and `PopoverContent`. A focusable control takes its
    `FocusHandle` from the owner (`.focus(&handle)`); without one it can't
    take keyboard focus. A control a person can't read a name from takes
    one in its constructor ("Accessibility" below):
    `Button::icon_only(id, icon, name)`, `Toggle::icon_only(id, icon, name)`,
    `Checkbox::new(id, name, checked)`, `Switch::new(id, name, checked)`,
    `RadioGroup::new(id, name, focus, items)`, `Dialog::new(id, name)`,
    `PopoverContent::new(id, name)` and `Progress::new(id, name, share)`;
    `Alert::new(id, title)`, `Alert::untitled(id)` and
    `Breadcrumb::new(id, items)` take the id their node needs.
    - `FIELD_HEIGHT` (36px, shadcn's `h-9`) is an `Input`'s height. An owner
      gives each row's control line at least that (`min_h`) with the control
      centred (whatever it is: a field, a select, a switch, a checkbox), and
      puts an error message under it at its natural height.
    - `Button::lead` and `Button::trailing_icon`: muted words before the
      label and an icon after it, the spans and `ChevronDownIcon` a Model
      Selector trigger holds inside its button (`agents-ui-reference-gaps`).
    - `Toggle` (`Toggle::new(id, "Aa")` or `Toggle::icon_only(id, icon, name)`):
      shadcn's toggle, a button with a `pressed` state the owner holds.
      Variants default and outline, sizes default, sm and lg (`h-9`, `h-8`,
      `h-10`, each also the min width, so an icon or one letter makes a
      square). A primary click, or enter or space while focused, calls
      `on_click(&new_state, …)`; pressed, it is the accent pair, unpressed a
      transparent control that hovers muted (`toggle_style`). Disabled, it
      is drawn at half opacity, asks nothing and takes no focus. Without a
      focus handle a press on it moves focus nowhere, not even to an
      ancestor that tracks focus (a find bar's query keeps it).
    - `Tooltip` (`Tooltip::new("New tab").shortcut("ctrl-shift-t")`): a
      label and an optional shortcut as `Kbd` keycaps, drawn inverted
      (`foreground` behind `background` text, `text-xs`, `tooltip_style`).
      `TooltipFor` puts one on an element: `.tooltip_for(label, shortcut)`
      with fixed strings, or `.tooltip_with(|window, cx| Tooltip::new(..))`
      to work the text out (a shortcut from the keymap) when it is shown.
      Either way the view is built only when it shows. It works on any
      stateful element (`div().id(..)`) and on `Button` and `Toggle`, which
      drop it while disabled. gpui's `tooltip` shows it after a 500 ms rest
      and hides it when the pointer leaves, on a press and on a scroll; the
      shown view hides itself on Escape (`intercept_keystrokes`, which sees
      the key before any binding and lets it go on). A `Tooltip` also
      renders in place, as the gallery shows its look. `Tooltip::tokens`
      draws it in a set of its own (see `ThemeScope`), at the window's text
      size.
    - `TabList` (`TabList::new(id).active(ix).children(triggers)`) and
      `TabTrigger` (`TabTrigger::new(id, label)`): shadcn's tab list and
      triggers, with what a window's tab strip adds. The owner keeps the
      triggers and which one is active and is asked to change them:
      `on_activate(&TabActivate { index, by })` (`by` is the pointer or the
      keyboard, so the owner decides where focus goes), `on_close(&index)`
      and `on_move(&TabMove { from, to })` (`from` is the dragged trigger's
      own `ElementId`, since triggers may move during a drag, and `to` the
      index of the trigger it was dropped on); `on_trigger_bounds` reports where
      the triggers were laid out. One look, shadcn's default (pill) list
      (`tab_list_style`); shadcn's `line` variant is deliberately not
      offered. A trigger may carry its own `surface` and `text_color`, drawn
      whether it is active or not (`tab_style`). The
      list is one keyboard stop through the handle `.focus(&handle)` gives
      it, with focus resting on the active trigger: left and right activate
      the previous and next enabled trigger, wrapping, home/PageUp and
      end/PageDown the first and last (`tab_key`, `tab_target`). A primary
      press asks to activate and moves no focus. A trigger takes leading
      elements (an icon, status and bell dots), trailing adornments, a tooltip,
      `disabled` (half opacity, skipped, asks nothing) and `closable`: a
      ghost `IconXs` close button (its X 16px at a 2px stroke, in the
      trigger's text colour) shown on the active trigger and on a hovered
      one, whose press asks to close and doesn't activate; a middle
      press on a closable trigger asks to close it too. With
      `on_context_menu`, a secondary press on an enabled trigger asks for
      its menu (`TabContextMenu`: the index and the press, for
      `ContextMenu::open_on_press`) and goes no further. `trigger_width`
      (`TabWidth::new(min, max)`) lets triggers shrink to the minimum and
      grow with their label to the maximum, cutting it with an ellipsis
      (plain `min_w_0().truncate()`; a trigger whose label is too long is
      exactly the maximum width, whatever the label).
      With `on_move`, a trigger dragged onto another of the same list
      (`DraggedTab`, carrying the trigger's id and previewed as a pill with
      its label) asks to move there, and a 2px primary bar marks the side it
      will land on (`drop_target`, from where the dragged trigger is now).
      `edge_bar(EdgeBar::new(fraction, color))` lays a 2px bar
      (`EDGE_BAR_HEIGHT`) over the bottom edge of a trigger, inside its
      rounded corners, filling `fraction` of the width from the left (a
      progress bar); it takes no room and no press.
      `badge(Badge::new(label, color))` puts a badge right after the
      label, before the adornments; as the trigger narrows, the label is cut
      first, down to its first `TITLE_KEEPS` (8) characters (`kept_title`,
      measured in the trigger's font), then a label badge (an icon badge
      isn't cut).

    Four of the builders are not controls:
    - `Badge` (`Badge::new("web", color)`): shadcn's badge, outline
      variant, its text and border in the one colour given (`text-xs`,
      `font-medium`, `rounded-md`, `px-1.5`). It is placed by
      `TabTrigger::badge` and `CardHeader::badge`, which cut it with an
      ellipsis once the title beside it is down to what it keeps.
      `Badge::icon(Icon::TriangleAlert, color)` is an icon alone (16px, a
      2px stroke) in that colour, with no box, and isn't cut. Either takes a
      `tooltip(text)`. `Badge::outline(label)` is the reference's outline
      badge (Vega's `h-5 px-2 py-0.5 rounded-4xl`, a pill) in the tokens'
      colours (`border-border text-foreground`), and a
      badge is an element of its own where no trigger or header places it
      (a table cell). `Badge::destructive(label)` is the reference's
      destructive badge (Vega's `bg-destructive/10 text-destructive`, the
      tokens' `destructive_tint` behind, the outline badge's pill), as a
      breadcrumb item that waits shows it (G26). `Badge::secondary(label)`
      is the reference's secondary badge (Vega's `bg-secondary
      text-secondary-foreground`, its border transparent, the outline
      badge's pill), as the git row's muted states show it (G35).
      `Badge::label_width(label, window, cx)` is how wide one of those
      pill badges draws, for an owner fitting badges in a row in prepaint
      (the git row) without knowing the badge's metrics.
    - `Separator` (`Separator::horizontal()` / `vertical()`): a one-pixel
      rule in the border colour that takes no focus and no pointer events.
    - `Label` (`components/label.rs`, shadcn's Label: `Label::new(id,
      text)`): `flex items-center gap-2 text-sm leading-none font-medium`,
      drawn beside its control as shadcn's Switch demo does. `.disabled(true)`
      is `peer-disabled`: half opacity, the not-allowed cursor, no click.
      `.on_click(…)` is the one difference: Radix forwards a click to the
      control `htmlFor` names, and gpui has no `htmlFor`, so the owner runs
      the control's own handler (and focuses it) there. It sets no node:
      the control carries the name. `FieldLabel` doesn't compose it.
    - `Kbd` (`Kbd::new("ctrl-shift-t")`): keycaps from a keymap string, one
      per key with the names unchanged. Strokes separated by a space
      (`ctrl-k ctrl-c`) are groups with a wider gap between them. `keycaps`
      does the splitting, `.colors(background, foreground)` replaces the
      muted tokens (an inverted tooltip). It prints what the keymap prints;
      mapping `cmd` or `super` per platform is the keymap's job.
    - `Card` (`Card::new(id).header(CardHeader::new(id).title(..)).child(content)`):
      shadcn's card, compact, for a titled pane: a bordered, `rounded-lg`
      surface (`card_style`; a 1px `CARD_BORDER`) with an optional header
      row over its content, which fills the rest of the card with no
      padding. `CardHeader` is a `CARD_HEADER_HEIGHT` (28px) row with a
      `leading` adornment (a status dot), the `title` on one line cut with
      an ellipsis (`min_w_0().truncate()`), drawn muted with `title_muted(true)`,
      and `action`s at its end (icon buttons) over a border line, with an
      optional `edge_bar` (an `EdgeBar`, as a tab trigger's) along its
      bottom edge, above the line, and an optional `badge` after the title
      (cut as on a tab trigger; the actions then keep to the end through an
      auto margin). `description(CardDescription::new(text))` puts
      shadcn's muted `text-sm` description under that row, wrapping, and
      the header grows to hold it. The slot's
      text colour is the muted one, which a `Button` takes only when given
      it (`text_color`), since a button sets its own. It is a stateful element, so the owner gives it handlers
      (a press, `on_context_menu`); `Card::on_header_bounds` reports where it
      was laid out. `.colors(CardColors { surface, text, muted, border,
      surround, ring })` takes the owner's colours (a terminal's), each defaulting
      to the card, foreground, muted foreground, border and background
      tokens, and the ring to the tokens' focus ring (a card in a theme
      scope is given the window's). `.ring(true)` draws the focus ring outside the border; the
      owner decides when (`shows_ring`). The card paints the four pieces
      outside its rounded edge in `surround` above its content and below
      its border (`corner_cutouts`), so a content that paints a square
      background to its corners (a terminal) stays inside the rounded
      border with no clipping. Refine its layout (`size_full`, `flex_1`)
      through `Styled`.
  - entities the owner creates, keeps and subscribes to: `Select`
    (`SelectEvent::Changed`, only on a change), `Combobox`
    (`ComboboxEvent::Changed`, only on a change) and `Command`
    (`CommandEvent::Confirmed` / `Cancelled`), plus `TextInput`
    (`TextInputEvent::Changed`).
    - **Keys:** every item of a list the owner can replace has an `ItemKey`,
      its identity as shadcn's `value` is: `CommandItem`, `SelectOption`
      and `MenuItem` take their label as the key unless given one
      (`.key(..)`), which an owner whose labels can repeat does. A
      component keeps an item by its key across a refresh and names the
      chosen item by it: `SelectEvent::Changed(key)`,
      `ComboboxEvent::Changed(key)` and `MenuEvent::Selected(key)`. A
      select's or combobox's choice is kept by key (`set_options` keeps it
      only if an option still has it, else the placeholder shows), and the
      owner finds a key among its items as they are then (`option_keyed`,
      `item_keyed`, `entry_keyed`). An index is valid only in the call that
      computed it: `CommandEvent::Confirmed(index)` is read in the same
      update, and an index an owner passes in (`Select::new`,
      `set_selected`) is turned into the key at once.

    `Combobox` is shadcn's combobox, a popover
    holding a `Command`: a trigger drawn as a select's that opens, below it
    and at least its width, a searchable list of options in
    `CommandGroup`s with the chosen one highlighted and checked
    (`CommandItem::checked`); enter or a click chooses, escape or an outside
    press closes, and a character typed on the closed trigger opens it
    searching for that character. `Combobox::set_groups(groups, selected,
    cx)` replaces the options, and an open list keeps its search and
    highlighted option, by its key. The panel is placed only once the
    trigger has been measured (`panel_width(None, min)` is the least
    width). `Command::set_groups(groups, keep, cx)`
    replaces the items and leaves the filter text alone: with `keep: None`
    the first enabled match is highlighted and the list returns to the top,
    and with `keep: Some(key)`, an `ItemKey` the new groups have, that item
    stays highlighted while it matches and is enabled (else the first enabled
    match is) and the list keeps its scroll offset, moving only as far as the
    highlighted row needs to be in view (`CommandRows::scroll_after`, a
    `Scroll`). A key the new groups don't have is as `None`.
    `CommandRows::build` takes the kept item's index in the new groups.
    `Popover` is a `RenderOnce` whose open state
    lives in keyed state; its trigger closure wires `PopoverTrigger::on_click`
    into the trigger's own click.
    - Menus: `Menu` is the content both openers show, a list of `MenuEntry`
      (`Item(MenuItem)` with a label, an optional `description` line under
      it in the muted colour, an optional `shortcut` drawn as `Kbd` keycaps
      and `disabled`; or `Separator`, which has no label and no key). It
      emits `MenuEvent::Selected(key)`, the chosen item's `ItemKey`, which
      the owner finds among its current entries (`entry_keyed`); Escape and
      an outside press only close it. It
      blocks the pointer outside it, has its height capped at the room
      beside its anchor and scrolls, keeping the highlight in view. The
      highlight starts on nothing; up/down (and ctrl-p/ctrl-n) move over the
      enabled items without wrapping, home/PageUp and end/PageDown go to the
      ends, typing matches labels (`MenuNav`), and enter or space selects. A
      primary release on an enabled item selects it; the release ending the
      press that opened the menu selects only after a move of more than
      10px (`menu_item_release`), so press, drag and release is one gesture.
      Focus goes back to what had it when the menu opened.
    - `ContextMenu`: the owner renders it anywhere (it takes no room) and
      opens it from a target's secondary press with
      `.on_context_menu(|event, window, cx| …)` (`ContextMenuTarget`) and
      `ContextMenu::open_on_press(event, entries, …)`, or at a point from a
      key or code with `open(at, entries, …)`. The menu's corner goes at the
      pointer, flipping to its left near the window's right edge and shifted
      up near the bottom. On a Command item (G24, `agents-air-session-management`)
      the owner opens it from `CommandEvent::ItemMenu`: at the pointer for a
      right press, below the item's start for shift-F10 (a
      conversations-palette row's Rename… and Archive, Unarchive on the
      archived stage).
    - `DropdownMenu::new(trigger, entries)`: renders its trigger from the
      closure (a `Button` with no `on_click`, and a focus handle for the
      keys) and opens the menu below it, start-aligned and 4px away, on a
      primary press or enter, space or down from the focused trigger
      (`trigger_key_opens`). A second press on the trigger closes it.
      `set_disabled(true)` makes it open nothing (draw the trigger disabled
      too).
    - An app that keeps its own overlay slot for menus (Brindle's workspace)
      creates a `Menu` with `Menu::new(entries, MenuAnchor::at(point) or
      MenuAnchor::below(bounds), press, cx)`, opens it in a `menu_overlay()`
      slot and draws it with `render_menu`.
- **Icons** (`icon.rs`): lucide's shapes drawn from polylines, circles and
  rounded rectangles (`Stroke::Rect`) in the text colour, sized in rems:
  `Check`, `ChevronDown`, `ChevronUp`, `X`, `Search`, `Plus`, `Minus`,
  `Square`, `Copy`, `AppWindow`, `ArrowUp`, `ArrowDown`, `Columns2`, `Rows2`,
  `ArrowLeft`, `ArrowRight`,
  `Lock`, `TriangleAlert`, `ClipboardPaste`, `Ban`, and for the AI elements
  `Send`, `Brain`, `FileText`, `Pencil`, `Trash`, `Move`, `Terminal`,
  `Globe`, `Wrench`, `CircleAlert`, `LoaderCircle`, `ShieldCheck`, `Image`,
  `Circle`, `CircleDot`, `CircleCheck`, `CircleMinus`, `Info`, `ShieldX`, `Route`, `ChevronRight`, `CornerDownRight`, `Plug`, `Sparkles`, `MessageSquare`, `MessageCircle`, `Undo2` and `GitFork` (lucide's arcs and
  curves flattened into chords once, the path data quoted beside each).
  `IconElement::turn` (and `Button::icon_turn`) draws one turned about its
  centre, a spinner's frame under gpui's `with_animation`. Strokes have butt caps and miter joins, since
  gpui doesn't expose lucide's round caps (so `TriangleAlert`'s dot is a
  short rule). Lucide's stroke (2 on its 24 grid) scales with the
  icon, which leaves a 16px icon 1.33px thin; `IconElement::min_stroke`
  (and `Button::icon_min_stroke`, with `Button::icon_size` for a bigger
  icon than the button size's) sets a minimum in pixels, and
  `LEGIBLE_ICON_STROKE` (2px) is the one window chrome uses: a tab strip's
  buttons, the caption buttons, a trigger's close button and an icon badge. Other icons
  keep lucide's weight.
- **`TextInput`** (`text_input.rs`) and **`filter`** (`fuzzy_match`, the
  case-insensitive subsequence match palettes use). `max_len(bytes)`
  (shadcn's Input with `maxLength`) stops typing, pasting and composing
  there, cut at the last whole character; an agent's question card stops
  each input at `MAX_ANSWER_TEXT`.
- **`TextArea`** (`text_area.rs`), the multi-line text input: the same
  `EditState` in `Lines::Many` (`\r\n` and `\r` become `\n`, tab stays,
  other controls go), wrapped at its width with gpui's `shape_text`, growing
  to `max_lines` rows (`DEFAULT_MAX_LINES`, 8) and then scrolling to keep
  the cursor in view. Up and down move by shown row keeping a goal column
  (`motion_vertical` over the pure `WrapMap` of the last layout), home and
  end go to the shown row's ends, shift-enter breaks the line. It binds no
  escape, tab or shift-tab, passes enter on (`TextAreaEnter`) unless an
  input method is composing (`composing()`), and passes up at its first row
  and down at its last, so an owner's keys reach them. The IME window sits
  at the cursor on its wrapped row. `set_read_only(true)` keeps the text,
  takes no edits and draws no caret. `TextAreaEvent::Changed` follows every
  edit the person makes (`set_text` sends none). An owner that sends the text
  while the person types on calls `hand_over()`, then `take_handed` once it is
  accepted: that text goes, what was typed around it stays with the cursor,
  selection, and composition on it, and an edit inside it keeps it all.
  `hand_over_rest()` hands over what is outside that text (`rest()`) behind
  it, for the next `take_handed`, and `last_handed_is_whole()` says whether
  the text handed over last is still unedited;
  `put_before` puts text in front the same way. `copy_passes_when_empty()`
  passes a copy key with nothing selected on to the contexts around it
  (the prompt input sets it, so an agent zone's `Copy` copies the
  conversation's selection), and `collapse_selection` clears the
  selection, keeping the cursor. Its owner can put inline tokens in the text
  (G37, `insert_token(InlineToken { id, label })` at the cursor,
  `remove_token(id)`, `replace_token(id, text)`, and `tokens()`): each is one
  `TOKEN_CHAR` in `text()`, so the cursor, a selection, word moves, Backspace,
  and delete take it as one unit; text that arrives any other way never makes
  one. It is drawn as an `Inline` `Attachment` with a `file-text` icon and
  wraps whole (`token_rows.rs`, which lays out a line that holds one), copy
  and the accessible value give its label, and
  `TextAreaEvent::TokensRemoved(ids)` says which are gone after an edit, or
  after the owner's own `set_text`, `rewrite`, or `take_handed` took the text
  around them (a token the owner names itself isn't said). An owner's `replace`
  and `rewrite` keep the tokens the new text gives back: those in what it
  repeats of the old one's start and end, and those between when it holds as
  many. `revision()` moves on with every change of the text, the
  selection, or the cursor. **`Textarea`**
  (`components/textarea.rs`) is `Input`'s frame around one: the input
  border, the ring while focused, the destructive colour when invalid, at
  least 4rem tall, and a press in its padding focuses the area with the
  cursor at the end.
- **ScrollBar** (`components/scroll_bar.rs`, Scroll Area's scrollbar): a
  vertical track (`w-2.5`, `p-px`) drawn beside its owner's content, always,
  so the content's width doesn't change, with a `bg-border rounded-full`
  thumb while the content is taller than its view. The owner gives
  `ScrollMetrics { view, content, offset }` and hears `ScrollBarEvent`s: a
  thumb's drag (`DragStarted`, `DraggedTo { offset }`, `DragEnded`) and a
  press on the track (`Page { toward_end }`). `thumb_of` (at least 2rem
  long) and `dragged_offset` are pure. It takes no focus (OpenSpec change
  `agents-ui-reference-gaps`).
- **ScrollArea** (`components/scroll_area.rs`, Scroll Area): content in a
  view at most `.max_height` tall, with a `ScrollBar` over the view's end
  while it doesn't fit; content that fits has no bar. The owner keeps a
  `ScrollAreaState` (the offset, the focus handle, the wheel's last step)
  and lists its handle among its stops while `scrolls()`. The wheel
  scrolls the area, then what is around it once it is at its end, and a
  scroll already going on elsewhere isn't caught (`wheel_step`, pure); the
  arrow keys, page up and down, home, end and space scroll it while it has
  focus (`key_offset`, pure). A press takes no focus (OpenSpec change
  `agents-permission-input-scroll`).
- **The AI elements** (`components/`), named after shadcn/ui's AI Elements
  and drawn from the tokens; they know nothing of agents:
  - `MessageScroller` (an entity): gpui's `list` with
    `ListAlignment::Bottom`, laying out only the items in view and 512px
    around, with a `ScrollBar` at its end from the list's scrollbar
    offsets (a drag away from the end is `Follow::Away`, a track press
    pages). The owner keeps the items, renders one by index
    (`MessageScroller::new(count, render_item, cx)`) and reports changes
    with `splice(range, count)` (a changed item is replaced by itself) or
    `reset(count)`. `Follow` (`AtEnd`, `Away`) comes from the list's scroll
    events (`Follow::after_scroll`): at the end it stays there as items are
    added or grow; away, the items in view stay put and an outline
    `arrow-down` button shows, which scrolls to the end and follows again
    (`scroll_to_end`). `scroll_page(PageDirection)` is the owner's page keys'
    way in (`page_scroll`, pure), and a page down that reaches the end
    follows it (`Follow::after_draw`). `scroll_by(delta)` is a drag's held
    past the view's edge (from `viewport()`, where the last frame drew the
    view), and `hold_follow(bool)` keeps the view in place
    while a drag is held, even at the end, showing no scroll button; let
    go at the end, it follows again (`agents-chat-selection`). `scrolls()`
    counts the scrolls, by the person or the owner, and no move that items
    changing make (`agents-moved-request-guard`). A top row (an agent zone's "Earlier
    messages") is the owner's to render (`with_top_row(render_top)`) and to
    show (`show_top_row(bool)`, `refresh_top_row()` after it changes): it is
    the list's first item, which the owner's indices don't count, so a page
    up from the first item's top scrolls it into view.
    `top_row_in_view()` says whether the last frame showed it, and
    `on_top_row_view(callback)` is told when that changes;
    `on_width(callback)` is told the view's width after each frame that
    laid it out at a new one. (GPUI's list
    draws its top padding above whichever item is at its scroll position,
    so the row can't live in the padding.) Where the view is as items
    change, its rules (OpenSpec change `agents-zone-focus-and-scroll`):
    (1) following, the end stays in view whatever changes; away, (2) a
    splice before the item at the top shifts its index and keeps its
    offset, (3) one after it leaves it, (4) one that replaces it keeps its
    index (or the last new item) and its offset, so an item growing at the
    top keeps its lines in view, and (5) one that removes it puts the next
    item at the top; (6) an insert at the owner's start leaves whether the
    row is in view to the next frame, and away with the row the first item
    in view puts the item that was first at the view's top, moving up by
    what showed of the row; (7) an item at the top that shrank to its
    offset or less gives the top to the next one; (8) `remeasure_all()`
    measures every item again (a text size or font the owner changed),
    keeping the item at the top at the same fraction of its height. Rules 7
    and 8 settle after the frame that measured the item, one frame late.
    The pure parts are `top_after_splice`, `settle_anchor` and
    `inserts_at_start`. `reveal(ix)` scrolls the least distance that shows
    an item whole, or its top when it is taller than the view, from what
    the last frame showed (the pure `reveal_plan`), following the end again
    when that shows the end; an item drawn whole stays put. An item the
    last frame didn't draw takes a second frame when it is below the view,
    since gpui knows its height only once it is drawn (the pure
    `end_at_bottom`).
    `on_items_view(callback)` tells the owner its items with any part in
    view, after each frame that changed them (not while a reveal is still
    moving the view).
  - `Message` and `Bubble` (shadcn's Message): one turn's content in a
    `Bubble` of `BubbleVariant::Muted` (rounded and padded on `muted`) or
    `Ghost` (no surface, no padding). The person's (`MessageFrom::User`)
    is a muted bubble at the end, as wide as its text up to four fifths of
    the row, always one `BubblePart::Whole` bubble whatever its size (its
    parts would each fit their own text); the other side's (`Assistant`) a
    ghost one at the start, filling the row. A long message of the other
    side drawn as several list items uses `BubblePart::{First, Middle,
    Last}`: a muted bubble rounds and pads only its outer edges
    (`BubblePart::edges`); ghost parts fill the row, so they line up. `Message::action(..)` adds a button to the footer
    under a whole message or its last part, always shown.
  - `PromptInput` (an entity owning its `TextArea`, on an `InputGroup`):
    the queue row above the frame (a muted `xs` `Item`, G6), the
    suggestions above it on a popover's panel (G13; grouped under
    `Suggestions::headings` as Command's `CommandGroup` headings, each
    before the row its group starts at by the pure `suggestion_lines`, the
    owner's highlight a row index across the groups), then one frame: the
    reason (`set_reason`, an `InputGroupText`) and its outline `sm`
    actions (`set_actions`, G2) in the first `block-start` addon, the
    attachments in the next, the `InputGroupTextarea`, and the `block-end`
    addon, wrapping. While the status is `Disabled`, the frame and fill
    are at half opacity (`InputGroup::disabled`, after `has-disabled:`),
    the read-only text is dimmed as before and the `block-end` addon is
    wrapped at half opacity, while the reason and its actions stay at full
    opacity, being what can be acted on (`agents-fast-start`, decision
    15). The `block-end` addon holds the tools: the add button (an outline `icon-sm` round `plus`
    opening a `DropdownMenu` of the owner's `set_add_items`, each chosen one
    `PromptInputEvent::Add(key)`), the owner's items (`set_footer`) as
    outline `sm` Model Selector buttons (`FooterItem`, a closed enum of
    `Select`, `OnOff`, and `Status`, G48), a select and an on/off one reading its label muted (`Button::lead`),
    then its value (`On` or `Off` for an on/off one; a select's in the
    destructive colour with `FooterTone::Destructive`, G22) and a
    `chevron-down` (`Button::trailing_icon`); a pending one (the option an agent will take
    once started) disabled: half opacity, no hover or pointer, asking
    nothing; one with choices opens a `DropdownMenu` below it, headed by a
    `DropdownMenuLabel` of its label, then a select's choices or an on/off
    one's `On` and `Off` (keys `FOOTER_ON`, `FOOTER_OFF`), the current one
    checked, a choice's `MenuItem::mark` (G21) at its end (the pattern's `PromptInputSelect`; a choice is
    `PromptInputEvent::FooterChoice`), the first `ml-auto`, then the Context
    (`set_context`, a `ContextUsage` whose `HoverCardState` the input
    holds, with its timer) and the round
    submit button, which reads the owner's `PromptStatus`: `Ready` an
    `arrow-up` (disabled while the text is blank), `Submitted` a turning
    `loader-circle` (disabled, though enter still asks to submit, so the
    owner can keep a prompt behind the one on its way), `Streaming` a `square` that asks to stop,
    `Disabled` the arrow disabled and the text read-only. It emits
    `PromptInputEvent::{Submit(text), Stop, RemoveQueued, ResendQueued, Action, Add, Footer, FooterChoice}`,
    and `Selected` as its text area's selection becomes non-empty (an
    owner with a selection of its own clears it; `collapse_selection`
    goes the other way). An owner can take enter, tab and shift-tab on the
    text as one edit (`set_line_edit`, G33), ctrl-enter always submits,
    and the owner's predicted prompt shows as ghost text in the empty input
    (`set_ghost`, G39; `ghost_visible`, with the pure `ghost_shown`,
    `ghost_fill` and `ghost_line`), which tab fills in
    (an owner that shows the reason and its actions elsewhere, a chat's
    empty state, hides the reason line with `set_actions_shown(false)` and
    draws the actions with `action_handle`, keeping their stops)
    and never changes its own text: the owner says a prompt is sent
    (`hand_over`, or `hand_over_rest` for one behind it) and taken
    (`take_handed`), and gives one that wasn't sent
    back (`put_back`, on a line before the draft). The pure rules are
    `button_request`, `enter_submits`, `escape_stops` and `is_blank`. The
    queue row (`set_queued(Some(Queued::..))`) shows the text's first line
    as its title, then `queued` and a ghost `x` (remove) for
    `Queued::Waiting`, or `not sent · REASON` (`HeldWhy::NotSent`; the
    owner's words alone for a text that may have been sent,
    `HeldWhy::Unsure`) with ghost `send` (send
    again, disabled with its
    `Resend::Unavailable` reason as the tooltip) and `x` (discard) for
    `Queued::Held`. Its focus stops for the owner's scope: the text area
    (`Focusable`), the reason line's action while it shows
    (`action_stop()`), the row's enabled buttons (`row_stops()`), and the stop
    button while streaming (`stop_button()`); `focused(window, cx)` says
    which of them has focus (`PromptFocus`), for an owner that reports it.
    `set_attachments(Vec<AttachmentItem>)` shows the owner's attachments
    in a wrapping row in the frame's top addon, above the text area, each a
    `sm` `Attachment`: the owner's icon or picture, the name cut with an ellipsis, an
    optional muted detail (`12 KiB`) and a ghost `x` that asks the owner
    to remove it (`PromptInputEvent::RemoveAttachment(key)`); none hides
    the row. The attachments are no focus stops (`row_stops()` is unchanged):
    the owner removes them by key, with backspace at the text's start or
    a command.
  - `Reasoning`: a collapsible `TraceLine` over a `TraceContent`:
    `.running(step, position)` draws a spinner and `Thinking` shimmering,
    otherwise `circle-check` and `Thought`; the owner holds `open` and
    flips it from `on_toggle`.
  - `ChainOfThought` and `StepInset` (`components/chain_of_thought.rs`,
    AI Elements' Chain of Thought): the summary `TraceLine` of a run of
    steps, collapsible, its icon a spinner with its title shimmering while
    `.running(step, position)`, `circle-alert` in `destructive` when
    `.failed`, `circle-dot` while `.waiting`, else `circle-check`, an
    optional muted `.description` (`+16 −4`); the owner holds `open` and
    flips it from `on_toggle`, and a press moves no focus. `StepInset`
    is the open content's inset (`mt-2 mb-1 ml-[calc(--spacing(2)-1px)]
    border-l pr-1 pl-4`) round one step. Constraint: in a virtualized
    list each step is an item of its own, so each is wrapped in its own
    `StepInset` (`first` takes `mt-2`, `last` `mb-1`, outside the border),
    and consecutive insets' borders meet into one line.
  - `Tool`: a `TraceLine` for one tool call: the owner's icon
    (`TraceIcon`), the title on one line (`one_line`) cut with an
    ellipsis, an optional `.summary` as its description, kept whole, and a
    `TraceStatus` (no border, no badge). With `.opens_sheet(on_open)` it
    ends in `chevron-right` and a primary press asks the owner to open the
    call's sheet (the pattern's "Output in a Sheet", the line needing an
    `.id`; `TraceLine::opens_sheet` underneath); its output is never drawn
    below the line. Without it: no chevron, and a press does nothing.
    `.below(words)` puts words below the title, wrapped (G50).
  - `Plan` (`components/plan.rs`): an agent's plan, a collapsible
    `TraceLine` (lucide `route`, the owner's `.title` such as
    `Plan: Run the tests`, and `.progress` such as `3 of 7 done` as its
    description) over the owner's content in a `TraceContent`; the owner
    holds `open` and flips it from `.on_toggle`. `.on_dismiss` puts a
    ghost `x` button beside the line, outside the part a press flips.
    Open, the content is no taller than `.max_height` (12 rem unless set)
    and scrolls within itself. Its steps are `PlanItem`s, trace lines of
    their own: `PlanStatus::trace` (completed plain, in progress running,
    pending and cancelled at pending's strength), a shape of its own for
    each status, a cancelled step's text struck through and a
    `.high(true)` step's `arrow-up` as its description (both Brindle
    additions, G14). Nothing in it takes focus. An agent zone draws its
    goal first in the plans area as the pattern's line alone (lucide
    `target`, `Goal: OBJECTIVE`, no content and no buttons; a Brindle
    addition, G25), composed in the app from `TraceLine`.
  - `Diff` (`components/diff.rs`): one file's change as a `CodeBlock` at
    the `sm` size, its lines the owner's `CodeLine`s (`CodeLineVariant`,
    one number, text, `hunk_start`): `.header(op, path, from)` gives the
    block's muted lead word and its title (`from → path` for a move or
    copy), the copy button's tooltip "Copy diff" (`COPY_DIFF`) asks the
    owner through `.on_copy`, and `.show_all` is the block's footer. No
    focus, no diffing.
  - `Item` (`components/item.rs`, shadcn's Item): optional media (an icon
    in a small bordered square on `muted`), a title, a muted description
    and the owner's children in its content, and actions at the row's end
    or, with `.footer(true)`, in a footer under the content;
    `ItemVariant::{Default, Outline, Muted}` and `ItemSize::{Default, Sm,
    Xs}`. Plain, it takes no focus; its actions are the owner's buttons.
    `ItemGroup` (shadcn's item group) stacks items with the gap of their
    size. What an item is is one closed enum, `ItemRole::{Plain, Option,
    Button}`, and what a group is another, `GroupRole::{Plain, ListBox,
    List}`: `ItemGroup::listbox(name)` and `Item::option(ItemOption)` make
    a listbox of options (G34), `ItemGroup::list()` and
    `Item::button(ItemButton)` a list of focusable buttons (G32).
  - `Confirmation`: while `ConfirmationState::Requested`, an outline `sm`
    `Item` (the owner's `.icon`, `shield-check` unless given, the title, an optional `.description`, the
    owner's children as a detail) with one small button per
    `ConfirmationAction` (keyed by `ItemKey`, a focus stop through the
    owner's handle), `on_action(key)`; a detail moves the actions to the
    item's footer (G3). Once `Accepted`, `Rejected` or `Cancelled`, a
    `TraceLine`: `shield-check` or `shield-x`, the title and the label as
    its description (`ConfirmationState::outcome`), or below the title and
    wrapped with `.label_below(true)` (G50).
    `.tone(ConfirmationTone::Destructive)` marks a request as a risk: while
    `Requested` its media is `triangle-alert` in `destructive`, over the
    `destructive_tint` with a `destructive` border (`confirmation_frame`
    decides). An action may be `disabled` (muted, no stop, asking nothing).
    An action's label wraps (G43) on up to `ACTION_LINES` (6) lines, the
    last cut with an ellipsis, in a button never wider than the row, on one
    line given by the owner. Whether one was cut is what the button drew
    (`Button::cut`, in the font and width it has), not a count of its
    characters; a cut one is said whole in a line of the confirmation's
    detail above the owner's children (`in_full`, `Option, in full: …`) and
    in a tooltip (`action_tip`, at most `TIP_LEN`), and the button is named
    by the whole label. A label the owner has only the start of
    (`ConfirmationAction::incomplete`) is said above either way, as `Option
    (the rest of it isn't kept): …`. A button's state is kept by its place
    and key, so actions an agent keyed alike each have their own.
    `.spoken(text)` gives its alert node the text its detail shows, since a
    code block's text is no node of its own; nothing drawn changes.
    A double click asks once, where shadcn's button would run its handler
    twice: the first click may take the request out of the owner's list and
    bring another one's button under the pointer
    (`agents-breadcrumb-menus`). For slower clicks, `.on_placed(|key,
    bounds| …)` tells the owner where each frame paints each button, and
    `.holds_back(|point, cx| …)` asks it, as the primary button goes down
    on one, whether the press goes nowhere: it asks for nothing, takes no
    focus, and reaches nothing around it. Nothing drawn changes, and keys
    and assistive technology always ask (`agents-moved-request-guard`).
  - `RadioGroup` (`components/radio_group.rs`, shadcn's Radio Group): a
    column of `RadioItem { key, label, description, disabled }` rows, each
    a round `size-4` radio (a `primary` dot when chosen) beside its label
    and muted description; a disabled row at half strength. As Radix's,
    the group is one stop (the owner's handle), its focused row the chosen
    one or the first enabled; the arrows move to the next or previous
    enabled row, wrapping, and choose it (`radio_step`, `radio_focused`),
    space chooses the focused row, and a press chooses its row; every
    choice asks the owner (`on_choose(key)`). The agent zone's login
    questionnaire (G1) is a group of the methods and a `Log in` button.
    An agent's question adds the row its focus moves to
    (`on_focus_row`, G27) and a last `Other` row with an inline input
    (`RadioOther`, G28); a checkbox group's `Other` row is `CheckboxOther`
    (G28). The number keys (`number_keys`, G32) choose the Nth enabled
    row, and a checkbox group takes `FieldGroup::checkbox_keys` (G32).
  - `ChoicePreview` (`components/choice_preview.rs`, gap G27): the owner's
    choice list with a `Card` (`CardContent`, shadcn's padded content)
    holding the owner's preview beside it, or below it
    (`PreviewPlacement::Below`); no card without a preview.
  - A password input (`TextInput::masked`, shadcn's Input with
    `type="password"`, gap G-S1): its text drawn and read as a bullet per
    grapheme, with no reveal control, never copied or cut; paste and an
    input method's commit work as in any input. Also, as a browser's
    password field does, a word motion goes to an end and a double press
    selects all, so no word boundary shows, `describe` omits the text, its
    node is a password input, and an input method is handed only the text
    it is composing.
  - `Marker` (`components/marker.rs`, the Chat pattern's marker): one
    line of muted `text-xs` in a conversation, with an optional `.spinner`
    and a `.shimmer`ing text, `MarkerVariant::Default` or `Separator` (the
    text centred with a border line each side). Its `.icon`,
    `.destructive` tone and `.on_press` link-style text are Brindle
    additions (G4). No focus.
  - `Breadcrumb` (`components/breadcrumb.rs`, shadcn's Breadcrumb): a
    trail of muted `text-sm` items on wrapping lines, each item's text one
    line ending in an ellipsis when it doesn't fit, `BreadcrumbItem::Page` (the
    current page, in the foreground colour), `Link` (muted, the foreground
    under the pointer; a press asks the owner and takes no focus) or
    `Ellipsis` (`ellipsis` in a `size-5` box), a `chevron-right` at
    `size-3.5` drawn by the list between each pair. Its gap is `gap-1.5`
    at every width, a press has no `href`, and an item's text truncates
    rather than wrapping (see the deviations). The
    owner composes a tooltip around it. `Breadcrumb::badge(item, badge)`
    puts a `Badge` after an item's text (G26, a Brindle addition), and
    `Breadcrumb::after(item, element)` any element there, with
    `BreadcrumbItem::Slot` an item holding nothing else (G26 widened, as
    shadcn's `BreadcrumbItem` is an `li` of any children;
    `agents-git-in-breadcrumb`). No focus.
  - `Spinner` (`components/spinner.rs`, shadcn's Spinner): a small spinner, lucide
    `loader-circle` turned a twelfth of a turn per `step` (of
    `SPINNER_STEPS`), at `rems(0.5)` by default. It asks for no animation
    frame: the owner moves `step` from a clock of its own and re-renders.
  - `Shimmer` (`components/shimmer.rs`): one line of muted text with a
    brighter band at `position` (in characters, `shimmer::levels`), cut
    with an ellipsis. Like `Spinner`, the owner moves the position; no run
    is dimmer than `muted_foreground`.
  - `TraceLine`, `TraceContent` and `TraceText` (`components/trace.rs`,
    shadcn's Trace): the line the Reasoning, Tool, Terminal and Plan
    patterns draw a step on. An icon (or a `Spinner`), a one-line title cut
    with an ellipsis, a muted description kept whole, and a
    `TraceStatus` (`Plain`, `Running` with a shimmering title, `Pending`
    at half strength, `Error` in `destructive`; `trace_colors` decides).
    The title is as wide as its text (shrinking to fit) and the
    description, chevron and `action`s follow it at `gap-2`, always shown.
    `.below(words)` adds words on a line of their own under the title, from
    its left edge, wrapped and never cut (G50).
    With an `open` state it is a collapsible's trigger: a chevron, a press
    asks the owner to flip it, and `action`s sit beside it, outside the
    part a press flips. `TraceContent` is the open content (indented after
    a border line, muted). Nothing takes focus (gap G9).
  - `Alert`: shadcn's alert (`AlertVariant::{Default, Destructive}`,
    `alert_style`), lucide `circle-alert` by default, with the children as
    the description. Its action slot (shadcn's `AlertAction`, `.action(..)`
    with `AlertAction::new(label).key(..).focus(&handle)` and
    `.on_action(..)`) holds outline `sm` buttons at its top end in the
    owner's order, each a keyboard stop through the owner's handle asking
    the owner by key (a failure's Retry and New conversation).
  - `suggestion::Suggestions` (AI Elements' Suggestion, named by its
    module, as the prompt input's completion list holds the flat
    `Suggestion` and `Suggestions`): a row of outline `sm` buttons
    (`shrink-0`, `gap-2`) put above the prompt input, each label on one
    line (a run of line breaks one space), the row scrolling sideways when
    they don't fit. Each `suggestion::Suggestion::new(label).key(..)
    .focus(&handle)` is a keyboard stop through the owner's handle, and a
    press, enter or space asks the owner with its key (`on_suggest`).
  - `Response` (`components/response.rs`): rich text the owner gives as
    plain data, `Response::new(id, blocks)` over `Arc<RichBlock>`s. The data
    types (`RichBlock`, `HeadingLevel`, `ListKind`, `ListItem`, `Task`,
    `Code`, `Table` with `ColumnAlign`, `Inline` with `RunStyle` runs and
    `InlineLink`s, checked by `Inline::new`) hold no entity or callback, and
    the crate reads no markup: the app's Markdown renderer builds them.
    Paragraphs and headings are one `StyledText` each (`text_runs`, over
    `spans`): strong bold, emphasis italic, strikethrough struck, code in
    the owner's family (`.code_font`) in the foreground on `muted`, muted
    runs in `muted_foreground`, links in the `link` token, underlined;
    headings bold at 1.25, 1.125 and 1 rem (levels 1–3) and the size
    around them after. Lists have a marker column (`list_marker`: `•`, the
    number from the list's `start`, a task mark drawn as a checkbox but
    taking no focus) with nested blocks indented beside it; quotes a
    `border` bar and `muted_foreground` text; rules a `border` line; code
    blocks are `CodeBlock`s; tables a grid of equal-width columns
    (`grid_cols(n)`) in a `border` frame, the header bold with a line
    under it, lines between rows, each column aligned from its
    `ColumnAlign`, cells wrapping. A `Table` given a `Piece`
    (`with_piece`: `First`, `Middle` or `Last`) draws one run of a longer
    table its owner lays out as several blocks, one under another: the
    head and the frame's top only in the first, the bottom only in the
    last, and a line under every row but the table's last, so the pieces
    read as one grid. With `.on_copy_table(|TableCopy, …|)` (Brindle
    addition G38) each whole table and last piece has a row of two buttons
    under its frame, outside it, `Copy Markdown` and `Copy HTML`
    (`TableFormat`, `label`): small muted text with no background or border
    at the frame's left edge, the foreground colour under the pointer,
    wrapping onto lines in a narrow table; a press reports the table
    (`block`, and `index` among the block's tables, every one counted, the
    pieces of a split one too) and the form, takes no focus and leaves it
    where it was, and the response writes no clipboard. Without the
    owner no buttons are drawn. Every paragraph, heading, table cell and code
    block's code is a `SelectableText` (OpenSpec change
    `agents-chat-selection`), numbered in the walk `text_leaves(blocks)`
    gives (each text's index, shown string and place); `leaf_copy_text`
    is what a copy of ranges of them gives (tabs between a row's cells,
    line breaks between rows and list items, an item's marker when its
    text is covered from its start, blank lines between other blocks, code
    as it is). A selectable response (`.selectable(&frame, key)`) records
    each text in its owner's `SelectionFrame`, draws the ranges the owner
    names (`.selected([(text, range)])`) and reports a press that no link
    took (`.on_select_press(|TextPress, …|)`); it keeps no selection of its
    own and never writes the clipboard. Links: a press and release on the
    same link calls `.on_link(|link, modifiers, …|)` with the modifiers
    held at the release; while the response takes select presses, a link
    takes a press only with the owner's `.link_modifiers(Modifiers)` held
    (a plain press on one selects), otherwise with any; the pointing hand
    shows over a link only while those modifiers are held
    (`holds_modifiers`). A link with a `tooltip` reports the pointer
    coming and going (`.on_link_hover(Option<LinkKey>)`) and its owner,
    holding a `HoverCardState` as for a citation's card, names the open
    one (`.open_link_tooltip`): the `Tooltip` is drawn above the link's
    start; with no such owner (gpui keeps its tooltip helpers to its own
    elements) a link shows no tooltip. Citations
    (Inline Citation, `Inline::cite`, `InlineCitation`): a run on
    `secondary` in `secondary_foreground`; a press calls `.on_citation`,
    the pointer over a citation or its card calls
    `.on_citation_hover(Option<CitationKey>)`, and the owner's
    `HoverCardState` names the open card (`.open_citation`), drawn above
    the run's start with the title (else the label) `font-medium`, the
    description muted and the target `xs` muted. A pointer
    move redraws when the held modifiers change that; for a still pointer,
    the owner redraws on its own `on_modifiers_changed`.
  - `CodeBlock` (`components/code_block.rs`, shadcn's Code Block, default
    variant): a `rounded-lg` frame in the input colour, no fill in a light
    set and the input colour at 30% in a dark one, whose header holds an
    optional muted lead word (`.lead`), the title in the foreground,
    `font-medium`, on one line (`flex_1().min_w_0().truncate()`: it fills
    the row beside the button and is cut with an ellipsis when it doesn't
    fit, never wrapped) and a ghost `IconXs` lucide `copy`
    button that keeps its size (tooltip "Copy code", `COPY_CODE`, or
    `.copy_tooltip`). Under it the code in the owner's family (`.font`),
    keeping its breaks and spaces and wrapping long lines (without the one
    line break that ends it, which `Code::new` takes off once), or the
    owner's lines (`CodeBlock::lines`, `CodeLine`s): `CodeLineVariant::
    {Default, Added, Removed}`, an added line on `muted` with `+`, a
    removed one on `destructive_tint` with a destructive `−`
    (`code_line_background`), an optional number column, a `border` line
    above a hunk's first line, each line a whole number of device pixels
    tall (`whole_pixel_line_height`, so wrapped lines meet however taffy
    rounds). `CodeBlockSize::{Default, Sm}`: `text-sm` and `px-4`, or
    `text-xs` and `px-3`. `.show_all` adds a footer with a ghost `Xs`
    `Show all` button (`SHOW_ALL`). Its buttons are always shown, take no
    focus and keep focus where it was on a press; copy gives the owner
    the whole text (`.on_copy`, or a response's `.on_copy_code`) and
    never writes the clipboard. `.joined(above, below)` draws one run of
    a longer text the owner lays out as several blocks: joined above, no
    header; a joined edge has no border, rounding or padding.
    `.code_text(SelectableText)` draws a block of code as a selectable
    text (a response does): the code alone is text, never the header, a
    line number or a sign (Code Block's `select-none`).
    `.scroll_area(state, lines, title)` (G42) draws a code longer than
    `lines` lines, as they wrap, in a `ScrollArea` that tall, under
    `title` while it scrolls, highlighted or not. Syntax
    highlighting is the reference's (its "Syntax Highlighting" section: a
    hook gives the owner coloured spans): the block tokenizes nothing and
    takes a `CodeHighlight` (`.highlight`) from its owner, spans of
    seven `CodeToken` roles (comment, keyword, string, constant, entity,
    variable, tag) over its text, checked by `CodeHighlight::new` (inside
    the text, on char boundaries, in order, apart, none empty; a prefix
    may be all there is, and the rest draws plain). The roles are the
    reference's `github-light` and `github-dark` colour groups, and their
    colours are tokens (`Tokens::code_*`: the reference's own in the
    neutral sets, pushed where short of 4.5:1 on every backdrop in
    `Tokens::code_backgrounds`: the block's own, a pending permission's,
    `muted` and `destructive_tint`), so a theme scope recolours them. They
    are drawn as runs of the text the block already has (`code_runs`; a
    `StyledText`, or the `.code_text`'s `SelectableText`), so the text,
    its selection, copy text, size and line height are the unhighlighted
    block's, and a highlight over another text than the one shown is
    ignored. `CodeLine.highlight` does the same for a line beside its sign
    and number (`Diff::highlights`, one per row), and
    `Response::code_highlights` takes one per code block in
    `code_blocks`' order. The differences from Shiki are listed with the
    approved gaps.
  - `Sheet` (`components/sheet.rs`, shadcn's Sheet, side `right`): drawn
    by its owner as the last child of the `relative` area it covers (an
    agent zone, not the window): an overlay (`bg-black/10`) and a panel
    at the end side, as tall as the area, `w-3/4` up to `max-w-sm`, on
    `popover` with a `border-l` and `shadow-lg`, holding the title (in
    the owner's code family with `.title_font(family)`, the reference's
    `font-mono` title for a path or a command in `trace-sheet`), an
    optional description, the owner's content, which scrolls within (or,
    `.scrolls_itself()`, fills the body and scrolls itself: a
    `MessageScroller` with its scrollbar, `agents-ui-reference-gaps`), the
    reference's `SheetFooter` when given (`.footer(SheetFooter::new()…)`:
    `mt-auto flex flex-col gap-2 p-4` below the content, which then drops
    its `pb-4`; a task's `Stop`, `agents-air-background-work`), and
    a ghost `IconSm` close button. Escape (`Dismiss` in the `UiSheet`
    context), the close button and a press on the overlay ask the owner
    through `.on_close`; the owner keeps Tab among the sheet's stops and
    gives focus back on closing (`.focus`, `.close_focus`); a press in the
    panel that no control takes focuses the panel. `.side(SheetSide)`
    puts it at the left (border on its right) instead; the Sidebar's narrow
    window draws one through a crate-private constructor that has no
    header and no close button.
  - Sidebar (`components/sidebar.rs`, `sidebar_menu.rs`, shadcn's Sidebar):
    `SidebarProvider::new(id, state)` (the owner's `SidebarState`,
    `.on_change`, `.width`, `.width_icon`; it makes the state readable to
    its parts, and its id keeps their element state apart from another
    sidebar's in the window), `Sidebar`
    (`.side`, `.variant` of `Sidebar`, `Floating` and `Inset`,
    `.collapsible` of `Offcanvas`, `Icon` and `None`; 16rem, 3rem collapsed
    to icons, a sheet in a window narrower than 768px), `SidebarHeader`,
    `SidebarFooter`, `SidebarContent`, `SidebarSeparator`, `SidebarInput`,
    `SidebarTrigger` (a ghost `IconSm` button, `panel-left`, `Toggle
    Sidebar`), `SidebarRail`, `SidebarGroup` with its label, action and
    content, `SidebarMenu` with `SidebarMenuItem`, `SidebarMenuButton`
    (icon, ellipsis label, active, variant, size, `expanded`, disabled,
    tooltip), `SidebarMenuAction`, `SidebarMenuBadge`,
    `SidebarMenuSkeleton`, and `SidebarMenuSub` with its item and button,
    and `SidebarInset` (the `main` region, named by `.name(..)` for a screen
    reader: the shown section's name in the settings tab) with `SidebarInsetHeader` and
    `SidebarInsetContent` (Brindle additions). Each menu button is its own
    Tab stop through the owner's handle; enter, space and a click activate
    it; the arrow keys do nothing. The state's pure model (`SidebarState`,
    `SidebarPresentation`, `presentation`) and the looks (`style.rs`:
    `sidebar_style`, `sidebar_menu_button_style` and the rest) are unit
    tested without a window.
  - `Collapsible` (`components/collapsible.rs`, shadcn's Collapsible):
    `Collapsible::new(id, open)` with `.on_open_change` and `.disabled`,
    `CollapsibleTrigger::new(id, name)` (a button holding the owner's
    children, the owner's focus handle, enter, space and a click) and
    `CollapsibleContent` (drawn only while open). The root's state is
    readable to the parts inside it, so a sidebar group label or a menu
    button can be the trigger (`collapsible_trigger()`).
  - `Skeleton` (`components/skeleton.rs`, shadcn's Skeleton): a muted,
    rounded block that pulses at the owner's step.
  - Field (`components/field.rs`, shadcn's Field): `FieldSet` (a column
    under its legend, `gap-6`, `gap-3` holding choices; a named set is a
    group), `FieldLegend` (`font-medium`, `text-base` or `text-sm` as a
    label), `FieldGroup` (`gap-7`, `gap-3` as a checkbox group), `Field`
    (the label over the control, `gap-3`, or a checkbox's row beside it),
    `FieldLabel` (`text-sm font-medium`, ` *` after a required field's),
    `FieldDescription` (muted `text-sm`) and `FieldError` (`destructive`
    `text-sm`), each wrapping. The owner names a field's control by its
    label (gpui has no `aria-labelledby`).
  - `Empty` (`components/empty.rs`, shadcn's Empty): centred in its area,
    an optional media icon in a `size-10` square on `muted`, the title
    (`text-lg font-medium`), an optional muted description, then the
    owner's content (its buttons). No border.
  - `Progress` (`components/progress.rs`, shadcn's Progress,
    `Progress::new(id, name, share)`): a `h-1.5`
    track on `muted`, its indicator in `primary` filling the owner's share
    from the start, clamped to the track (`progress_share`); a progress
    indicator node reading the share as 0 to 100.
  - `table::Table` (`components/table.rs`, shadcn's Table, gap G30 of
    `agents-usage-ledger`, `Table::new(id, name)`): `TableHeader`,
    `TableBody` and `TableFooter` of `TableRow`s keyed by their item,
    each of `TableHead` and `TableCell` cells (a cell's text, then the
    owner's elements after it, `.align(ColumnAlign)` for a number's
    column), and a `TableCaption`. `text-sm`; a `border-b` line under
    every row but the body's last and the footer's last (`row_look`); a
    row on `muted/50` under the pointer; the footer on `muted/50` with a
    line over it, `font-medium`; head cells `h-10 px-2 font-medium`, body
    cells `p-2`; the caption muted `text-sm` `mt-4` under it, centred.
    Columns are sized to their content (`primitives::columns`), as many as
    the widest row's cells (`table_columns`), a shorter row padded: each at
    its widest cell, a cell's own elements included, with the spare shared
    in proportion; when they don't fit, the ones that can wrap between
    words give way, so numbers, dates and words stay whole while there is
    room. Texts are measured when one changes, not each frame. The table
    isn't virtualized: every row is laid out each frame. A `table` node named by the
    owner and described by the caption, with its row and column counts; a
    `row` node per row at its index; a `columnheader` or `cell` node per
    cell, named by its text or `.name(..)`, at its row and column. Named
    from `brindle_ui::table`: the top-level `Table` is Response's.
  - `HoverCard` and `HoverCardState` (`components/hover_card.rs`,
    shadcn's Hover Card): the card, drawn above its trigger and
    end-aligned by default (`side="top"`, `align="end"`, 4px away;
    `HoverCard::align(HoverAlign::Start)` is Radix's `align="start"`) on the popover's
    colours, `w-64 p-4 shadow-md`, while the owner says it is open, with an
    `on_hover` callback for the pointer over the trigger or the card; and
    the timing, a pure model of Radix's open and close delays
    (`HOVER_OPEN_DELAY`, `HOVER_CLOSE_DELAY`) from the pointer's moves and
    the times the owner passes in, with `next_change` for the owner's
    timer. Neither part takes focus (G9). The open card occludes what it
    is drawn over, as every overlay's panel does (`occlude`): a press, a
    hover style, a cursor, a tooltip or the wheel over it doesn't reach
    what is under it, and a press on it moves no focus. A citation's
    card (`Response`) does the same.
  - `ContextUsage` (`components/context.rs`, AI Elements' Context): a
    `HoverCard` whose trigger is an outline `sm` button reading the
    owner's text (`7% context`), and whose card reads `Context` and the
    counts (`29.8k / 400k`) over a `Progress` bar of the share (none for a
    window of no size), then the cost row and a section per limit window
    (Brindle additions, G10). Plain values in (`ContextValues`,
    `ContextLimit`); the trigger and a warning section in the owner's
    warning colour (`warning_color`).
  - `Attachment` (`components/attachment.rs`, shadcn's Attachment): a
    `rounded-lg` bordered box of media (an icon in a square on `muted`, or
    a picture covering it), a title cut with an ellipsis, an optional
    muted description and the owner's actions; `AttachmentState::{Done,
    Uploading, Error}` (uploading shimmers the title at the owner's
    `.shimmer` position, error draws the border and description
    destructive), `AttachmentSize::{Default, Sm, Inline}` (`Inline`, G37, the
    icon and the title alone in a box within a line of text), and `.on_press`
    asking the owner. It takes no focus.
  - `Thumbnail` (`components/thumbnail.rs`, gap G44): a picture an agent
    sent, as a tile on the `Attachment`'s bordered `rounded-md` box: a
    picture area of the muted colour with the picture contained in it, and
    the file's name under it cut to one line. The area's height comes from
    the picture's own size (`thumbnail_picture_height`, 24 to 132 px, 132 px
    wide) before it loads, so the tile never changes size: a waiting or
    loading tile shows a steady `Skeleton`, a failed one the `Image` icon,
    and the title says which in its accessible name (`thumbnail_name`:
    `x, loading`, `x`, `x, can't be drawn`). `.tip` is its tooltip (a
    `Tooltip::wide`) and its node's description: what the cut name leaves
    out. `.on_press` asks the owner; no focus.
  - `ImageView` (`components/image_view.rs`, gap G45, a `Dialog`'s shape
    with the Carousel's buttons): a panel over the whole area of its
    owner (an agent zone), a header with the file's name (`.tip` its
    tooltip, as the thumbnail's), `2 of 3` and a
    `Show in Folder` button and a close button, and under it the picture
    contained in the room left, with a round outline `previous` and `next`
    button each side (`ArrowLeft`, `ArrowRight`, disabled at an end, as
    the Carousel's are), or a `Progress` bar while it loads and the reason
    when it can't be drawn. Keys in the `UiImageView` context: Left and `<`
    ask for the previous, Right and `>` the next, Escape closes
    (`Dismiss`); a press on the panel outside the picture and the controls
    closes. The owner holds the focus handles (`ImageViewFocus`) and puts
    focus back to where it was. Its accessible name is the file's name
    described by its place.
  - `InputGroup` (`components/input_group.rs`, shadcn's Input Group): a
    `rounded-md` frame in the input colour (`input/30` in a dark set),
    the ring and the ring colour while the owner says its control is
    focused; `InputGroupAddon` rows above (`BlockStart`) or under
    (`BlockEnd`) the control, wrapping; `InputGroupTextarea`, a text area
    with no frame of its own, a press in its padding focusing it at the
    end; `InputGroupText`, muted `text-sm`; `input_group_button`, a ghost
    `xs` button.
- **Actions** (`actions.rs`): `brindle_ui::TextInput*`, `TextArea*`,
  `PromptSubmit`/`PromptStop`, `Dismiss`, `FocusNext`/`FocusPrev` and
  `ListUp`/`ListDown`/`ListFirst`/`ListLast`/`ListConfirm`, bound by
  `default_bindings()` in the key contexts `TextInput`, `TextArea`,
  `PromptInput`, `UiLayer`, `UiCommand`, `UiFocusScope`, `UiList` and
  `UiImageView` (`ImagePrevious`, `ImageNext`). A text
  area shares every editing key of a text input but home and end.

## Deviations from shadcn

The components follow shadcn/ui and the Radix primitives (or cmdk, for
`Command`) under it, keys and pointer included (the `ui-components` spec,
"Components follow shadcn and Radix behaviour"). Every known difference is
listed here with its reason; a difference that isn't listed is a bug. Apps
add no keys around a component: a need shadcn doesn't meet goes into the
component and onto this list, or is dropped. The select trigger's key table
is pinned by `closed_trigger_keys_match_radix` (`components/select.rs`) and
the gallery's `select-closed-trigger-keys-match-radix` check; the dropdown
trigger's by `trigger_keys_match_radix` (`components/dropdown_menu.rs`) and
the gallery's `dropdown-enter-space-down-open-below-the-trigger-other-keys-do-not`
check; the tab list's by `keys_map_as_radixs_roving_focus`
(`components/tabs.rs`) and the gallery's
`tabs-home-end-pageup-pagedown-go-to-the-ends-other-keys-do-nothing` check.

Everywhere:

- **Enter and space act on key-down.** A focused control's `on_click` gets
  a `ClickEvent::Keyboard` on the key-down (`activates`), and gpui's own
  keyboard click, which fires on the key-up for whatever has focus then, is
  ignored. A browser's button clicks on enter key-down but on space key-up.
  Reason: gpui's key-up click isn't paired with its key-down, so a key that
  confirms in an overlay and sends focus back to the opener would click the
  opener on release and open the overlay again. A held key activates once.
- **The focus ring is a 3px band drawn just outside the control**, not a
  box shadow. It looks the same as shadcn's `ring-[3px] ring-ring/50`.
  Reason: gpui 0.2.2's Blade and DirectX shadow shaders drew nothing for a
  shadow with no blur (0.3.0's do), and a gpui shadow still fills the area under the
  control, so it would tint transparent controls.
- **Only opening animates.** Overlays fade in over 150 ms, with no zoom or
  slide and no exit animation. Hover, focus and a switch's thumb change at
  once, with no CSS-style transitions. Reason: gpui 0.3.0 can't transform a
  `div`, and its springs (`Animation::with_spring`) aren't adopted yet.
- **Accessibility states gpui can't set.** Components expose their roles,
  names, values and states through gpui 0.3.0's AccessKit tree
  ("Accessibility" below), less what gpui 0.3.0 has no setter for:
  - no disabled state: a disabled control drops its click action and its
    focus, so it offers nothing, but isn't announced as unavailable
    (gpui's `aria_*` setters have no `disabled`);
  - no modal flag on a dialog (no `aria-modal` setter), and confirmations
    are dialogs, not alert dialogs (Brindle has no AlertDialog; follow-up
    `ui-alert-dialog`);
  - no live regions: a toast, an alert or a log's new row isn't announced
    as it appears (no `aria-live` setter);
  - no relations: a tooltip isn't its trigger's description, a field's
    label isn't its control's `labelledby`, a tab doesn't point to its
    panel (no relation setters), so the owner passes names as strings;
  - the active descendant is set on the highlighted option, and gpui
    honours it only while the focused node is the option's ancestor
    (`aria_active_descendant`), so a command list's combobox is the
    element around its filter and list ("Accessibility" below);
  - a breadcrumb's current page has no `aria-current` (no setter).
- **No responsive breakpoints.** Layouts are always shadcn's `sm:` ones, for
  example a dialog's footer is always a row. Reason: these are desktop
  windows. The one exception is the Sidebar's narrow window (below 768px,
  the reference's `use-mobile.ts`), which the model reads from the window's
  width each render (`window_width`), because the sidebar becomes a sheet.

Sidebar, Collapsible, Skeleton, and Sheet's side (`ui-sidebar`):

- **The provider is controlled only.** The owner holds `SidebarState`
  (`open`, `open_mobile`) and is asked through `on_change`; there is no
  `defaultOpen` with state kept inside, no `sidebar_state` cookie (a
  `RenderOnce` builder keeps no state across frames, and the crate does no
  IO). The same holds for `Collapsible`'s `open`.
- **The provider fills its owner's area** (`size_full`), not `min-h-svh`,
  and the sidebar is an in-flow column as tall as that area, not a `fixed`
  panel beside a gap element: a tab's body is an area under the tab strip.
  A sidebar on the right is out of flow and the inset leaves its room, so
  the `Sidebar` goes before the `SidebarInset` among the provider's
  children.
- **`Sidebar::new()` takes no id**: the narrow-window sheet has a fixed
  one, `ui-sidebar-sheet`, since a window has one open sheet at a time.
- **Collapsing and expanding change at once, with no 200ms slide**
  ("Only opening animates"). The collapsible's content has no
  `--radix-collapsible-content-height` and no `forceMount`; it is drawn
  only while open, as Radix's default.
- **No `dir` prop** (right-to-left, G-SB3): Brindle lays out left to right
  everywhere; `side` still places the sidebar on the right. A missing
  feature.
- **No toggle shortcut in the component** (G-SB5): the reference's provider
  listens for ctrl or meta + b on the whole page, which is the terminal's
  (tmux's prefix). The app binds its own `Toggle Sidebar` command.
- **The narrow-window sheet covers the provider's area**, not the viewport,
  and fades in without a slide. The sheet's sides are left and right only
  (no top or bottom), and no `--sidebar-width-mobile`: the source's fixed
  18rem is followed.
- **`asChild` is missing**: a group label, a menu button and a trigger take
  their children, icon and press handler directly, and a button, a sidebar
  group label or a sidebar menu button acts as a `CollapsibleTrigger`
  through `collapsible_trigger()`. `SidebarMenu` and `SidebarMenuSub` take
  typed items (`SidebarMenuItem`, `SidebarMenuSubItem`) so each item knows
  its place of the count for assistive technology, and a `SidebarMenuItem`
  takes its button, action and badge by name (the action's `show_on_hover`
  reads group hover and the item's `focus_within` handles).
- **A menu button's tooltip** is shown at the pointer after the pause, on
  hover only, and only while the sidebar is collapsed to icons in a wide
  window ("Placed at the pointer", "Hover only").
- **The focus ring of the menu's controls is a 2px band** outside the
  control in `sidebar-ring`, as the "focus ring is a 3px band" deviation
  but at the sidebar's `ring-2`. For that reason a menu button and a
  sub-menu button have no `overflow-hidden`, which the reference sets: the
  ring is a child element outside the button's box, which the button's own
  overflow would clip to its corners. The label still truncates itself
  with an ellipsis at the button's width, less its action's room.
- **The rail's `title="Toggle Sidebar"` is drawn as the Tooltip
  component** (approved by the user 2026-12-21): the reference's native
  browser tooltip has no counterpart in a window, so the rail shows the
  `Tooltip` (`Toggle Sidebar`, no shortcut), with its 500 ms rest and its
  placement, expanded and collapsed alike. The tooltip has no hitbox, so
  the rail's presses, resize pointer and hover line are unchanged, and it
  adds no node: the rail's own node is already named `Toggle Sidebar`.
- **The sub-menu's `translate-x-px` and its buttons' `-translate-x-px`**
  are drawn as a 1px `left` offset on the sub-menu and the opposite one on each
  button, so the border line sits 1px right of the buttons' edge as in the
  reference.
- **`SidebarMenuAction` has no `expanded` state**: the reference's
  `aria-expanded:opacity-100` (an action that stays visible while the menu
  it opens is expanded) is not drawn, because an action here asks its owner and
  holds no popup of its own. No option is added for it until an app needs one.
- **A menu skeleton's width comes from its id's hash**, between 50% and
  89%, not random per mount: a builder has no mount, and a random width
  would change every frame. `Skeleton` pulses at the owner's step
  (`.pulse(step)`), as Spinner does.
- **A sub-menu button asks its owner** on a press; an app has no `href`.
- **The dark `--sidebar-ring`** is the registry's (`#737373`), which
  `Tokens::neutral_dark()` uses; the docs' theming page gives
  `oklch(0.439 0 0)` for it, and the registry's wins.
- **The parts read the sidebar they are drawn in through a scope**, so a
  part outside a `Sidebar` draws as in an expanded one. Collapsed off-canvas, the sidebar draws no header, content, footer,
  separator, input or menu part (the reference moves the panel off the
  screen); its rail alone is drawn.
- **A `SidebarInput`** is the owner's `TextInput` (an `Input` 2rem tall on
  `background`, no shadow).

Button, Checkbox, Label, Switch, Toggle:

- **A checkbox has no indeterminate state** (`checked` is a `bool`). It is a
  missing feature, not a different behaviour.
- **A toggle without a focus handle is not a Tab stop, and a press on it
  moves focus nowhere.** Radix's toggle is a `<button>`, always in the tab
  order, and a press focuses it. Reason: a `RenderOnce` builder keeps no
  handle of its own (as for Dialog's close `X`), and a find bar's option
  toggles must leave focus in its query. With a handle it behaves as
  Radix's. A button without a handle doesn't take focus either, but its
  press still bubbles to an ancestor that tracks focus.
- **A toggle has no `aria-invalid` state**, so shadcn's invalid ring and
  border aren't drawn. A missing feature.
- **A `Label` has no `htmlFor`: its click goes to the owner's `on_click`,
  which runs the control's own handler and focuses it.** Radix's label
  forwards the click itself. Reason: gpui has no element-to-element
  reference (nor `aria-labelledby`), so the owner names the control and
  routes the click.

Tooltip (shadcn's is Radix's Tooltip; ours is gpui's `tooltip` with the
crate's look):

- **No delay group, and a fixed 500 ms delay.** The delay is gpui's
  (`TOOLTIP_SHOW_DELAY`), with no skip-delay when the pointer moves from
  one trigger to the next. shadcn's `TooltipProvider` sets
  `delayDuration={0}` (Radix's default is 700 ms) and Radix skips the delay
  for 300 ms after a tooltip closed. Reason: gpui 0.2.2 didn't expose the
  delay (0.3.0's `tooltip_show_delay` isn't adopted yet), and 0.3.0 still
  keeps the shown tooltip's state private.
- **Placed at the pointer, not beside the trigger.** gpui puts the tooltip
  1px below and right of the pointer where it rested, flipped to the other
  side of the pointer at the window's edges. Radix centres it on a side of
  the trigger (`top`, `sideOffset` 0 in shadcn), with collision handling.
  Reason: gpui places tooltips itself and gives the view no anchor.
- **No arrow.** shadcn draws `TooltipPrimitive.Arrow`. Reason: the
  placement is the pointer's, not a side of the trigger, so an arrow would
  point at nothing in particular, and gpui 0.3.0 can't rotate a `div`.
- **Hover only: focusing the trigger from the keyboard shows nothing.**
  Radix opens a tooltip on keyboard focus too. Reason: gpui's tooltip
  follows the pointer alone.
- **The pointer can't move onto the tooltip to keep it open.** Radix keeps
  hoverable content open (`disableHoverableContent` false). Reason: the
  spec says a tooltip takes no pointer events (gpui's `hoverable_tooltip`
  would make it hoverable).
- **Any wheel event over the window hides it** (gpui's rule). Radix closes
  a tooltip only when an element containing its trigger scrolls.
- **One line, no wrapping.** shadcn's content is `text-balance` and wraps
  at the page's width. Reason: gpui lays a tooltip out at its smallest
  size, so wrapping text would break at every word.
- **No open fade or zoom.** shadcn animates `fade-in-0 zoom-in-95`. Reason:
  gpui shows the tooltip view as is (see "Only opening animates").

Input (shadcn's is a native `<input>`, so the reference is a browser's text
field; the editing is `TextInput`'s):

- **No undo or redo** (ctrl-z, ctrl-shift-z, ctrl-y), **no ctrl-delete**
  (delete the next word) and **no context menu** (no right or middle
  button handling). These are missing features.
- **A triple click selects a word, not the whole text.** Any click count of
  2 or more selects the word under the pointer (`mouse_down`). A missing
  feature.
- **Extra keys:** ctrl-e and ctrl-shift-e (end, select to end), ctrl-w
  (delete the previous word), ctrl-shift-a, ctrl-shift-c and ctrl-shift-v
  (select all, copy and paste). Reason: these are Brindle's text-input
  bindings, moved into the crate unchanged; the ctrl-shift keys match the
  terminal's own (ctrl-shift-a is the terminal's select-all).
- **No disabled state.** `Input` has no `disabled`. A missing feature.

Breadcrumb:

- **`gap-1.5` at every width.** shadcn's list widens to `sm:gap-2.5`.
  Reason: that is a viewport breakpoint, and a zone isn't a viewport.
- **An item's text truncates** (`min-w-0 truncate`: one line, an
  ellipsis), where shadcn's list is `wrap-break-word`; the items still
  wrap onto lines as whole items (`flex-wrap`). Reason: GPUI keeps one
  text layout per element, and a wrapping `min-w-0` item can be measured
  at no width in some hosts (a fixed column in a flex row) and keep those
  lines, painting a letter a line inside a right-sized box; text that
  doesn't wrap has one layout. Chosen by the user, 2026-12-09.
- **The list places the separators**, one between each pair, rather than
  the owner placing `BreadcrumbSeparator`s. The drawn result is the
  reference's. Reason: the component composes its items, one rule and no
  owner mistakes.
- **A link's press asks the owner** and takes no focus, rather than
  following an `href`. Reason: an app has no URLs to follow.

Dialog:

- **The close `X` is a Tab stop only when the owner gives it a handle**
  (`close_focus`) and lists that handle among its stops. In shadcn it is
  always a button in the tab order. Reason: a `RenderOnce` builder keeps no
  focus handle of its own.
- **`Overlay::ignore_outside_press`** (a "sticky" dialog), or
  `set_ignore_outside_press(true)` on a slot whose views differ (Brindle's
  palettes: only the ones that ask a question are sticky), makes a press on
  the backdrop request nothing. This matches Radix's
  `onPointerDownOutside={(e) => e.preventDefault()}`, so it is a different
  API rather than a different behaviour. The backdrop still blocks the
  pointer, and Escape still dismisses.
- **A height the owner sets is capped at the window less 2rem**, as its
  width is (a `w` or `h` refinement, such as the settings dialog's 760x460,
  is held in by `max_w`/`max_h` unless the owner sets those). shadcn caps
  only the width and lets the page scroll past a tall dialog. Reason: a gpui
  window has no page to scroll.

Popover:

- **Focus goes back to the trigger however the popover closed**, an
  outside press on another control included (that control's click still
  runs, but it doesn't keep focus). Radix's non-modal popover leaves focus
  where the outside press put it. Reason: the spec's "Focus returns when an
  overlay closes" is unconditional, and a terminal behind the popover then
  sees no focus change (add-brindle-ui design, "Overlay lifecycle").
- **Tab stays inside an open popover.** Every overlay is a `FocusScope`.
  Radix's non-modal popover doesn't trap focus, so Tab can leave it, and
  focus moving outside closes it. Reason: `Overlay` wraps every view in a
  `FocusScope` (add-brindle-ui design, "Focus scope"). A non-modal variant
  without one hasn't been needed so far.

Inline Citation:

- **The chip is a text run, not a Badge.** Reason: gpui lays a paragraph
  out as one `StyledText`, whose runs can't hold an element, and a run
  takes a background but no padding, radius or font size of its own, so
  the chip reads at its paragraph's size (OpenSpec change
  `agents-ui-reference-gaps`, decision 3). Its card is anchored at the
  run's first character from the text's layout.

Scroll Area:

- **The scrollbar is drawn beside the content, not over it, and always.**
  Reason: gpui has no native scrollbar to hide, and a list's scroll
  offsets come from `ListState`, so `ScrollBar` is the reference's own
  drawn scrollbar kept in a gutter, the content's width the same whether
  the thumb shows (OpenSpec change `agents-ui-reference-gaps`, decision 9).
  It doesn't fade in on hover or scroll (Radix's `type="hover"`), and a
  track press pages rather than jumping to the press.
- **`ScrollArea`'s thumb is `muted_foreground`, not `border`**
  (`ScrollBar::over_content`). Reason: shadcn's dark `border` is translucent
  and shows on any surface, but a theme's here is opaque and made for its
  background, so on a tinted surface (a permission request) it can't be
  seen: its contrast there is 1.03.
- **`ScrollArea` takes the wheel itself.** Reason: a gpui scroll container
  scrolls and lets the event through, so the area and the list around it
  would both move. gpui reports no start or end of a wheel's scroll, so a
  step within half a second of the last, with the pointer still, goes on
  with the same scroll, as Chromium decides it.
- **`ScrollArea` is a group while it scrolls**, where Radix's has no role.
  Reason: a keyboard stop with no node is read as nothing.
- **In a code block the area's ring is round the code, under the header**,
  and the block doesn't clip it. Reason: gpui clips a child's ring to a
  parent that hides its overflow.

Select:

- **ctrl-p and ctrl-n** open the closed menu, as up and down do, and move
  the highlight in the open menu. Radix binds neither. Reason: they are the
  `UiList` keys every list in the crate shares, as in Brindle's palettes.
- **A menu inside a popover blocks the pointer less.** Opened over another
  non-modal layer, the menu renders inline in that layer's view
  (`Overlay`'s nesting rule), so what the popover paints after the select
  sits above the menu's pointer-blocking cover and still takes presses.
  Reason: gpui 0.2.2 forbade a deferred draw inside another (0.3.0 allows
  one; not adopted yet).
- **The menu is always placed like a popover**: below the trigger,
  start-aligned, at least as wide as it, at most 24rem high (`max-h-96`),
  scrolled past that with a scrollbar, and flipped above when it doesn't
  fit. Radix sizes the menu to the room it finds and scrolls with its
  up/down scroll buttons, and its default `item-aligned` position overlays
  the trigger with the selected option. Reason: placement is shared with
  `Popover` (`Anchored`).
- **No groups, labels or separators in the menu**, and one trigger size
  (`h-9`). These are missing features.
- **Any primary press opens the menu**, with ctrl held too, and on the press
  for every pointer (`Select::mouse_down`). Radix opens on the press only for
  a mouse without ctrl, and opens on the release for touch and pen. Reason:
  gpui 0.3.0's mouse events carry no pointer type on Linux and Windows, and Radix's ctrl rule is
  for macOS, where ctrl-click is a context-menu click; Linux and Windows have
  no such click.
- **Typeahead on the closed trigger changes the value at once**, one
  `SelectEvent::Changed` per character that moves the selection
  (`Select::key_down`). That follows Radix, whose closed trigger calls
  `onValueChange` on each typeahead match, but an owner that writes on every
  change (the settings dialog's General section writes `config.toml`) writes
  once per matching character.

Menus (`ContextMenu` and `DropdownMenu`; shadcn's are Radix's ContextMenu and
DropdownMenu, both over Radix's Menu, modal by default). The pointer
gesture and keys were compared against Radix's source (`packages/react/menu`,
`dropdown-menu` and `context-menu` in radix-ui/primitives) and shadcn's
new-york-v4 `dropdown-menu` and `context-menu`, read while implementing the
ui-chrome change. What matches: down, PageUp and Home highlight the first
enabled item from none, up, PageDown and End the last; up and down don't
wrap (`loop` is off by default); enter and space select; a space during a
typeahead search is part of the search; Tab does nothing; the pointer
highlights an enabled item it moves over and clears the highlight over a
disabled one or on leaving; a primary release on an enabled item selects
it wherever the press came; a release elsewhere does nothing (so a dragged
release outside keeps the menu open, unlike `Select`, whose Radix
counterpart closes there); outside pointer events are blocked; the
dropdown's trigger opens on a primary press, on enter or space (which
toggle in Radix, and the trigger only has focus while closed) and on down;
it sits 4px below the trigger (shadcn's `sideOffset`); the height is capped
at the available height and scrolls. The differences:

- **The release that ends the opening press selects only after a move of
  more than 10px.** Radix's item selects on any pointer-up that didn't
  follow a press on that item (`isPointerDownRef`), with no threshold.
  Reason: the spec takes `Select`'s gesture rule; and with our context
  menu's corner under the pointer, a release after a slight move would
  otherwise land on the first item and select it.
- **The dropdown is aligned to the trigger's start.** Radix's popper
  content defaults to `align="center"`, and shadcn's `DropdownMenuContent`
  passes only `sideOffset={4}`, so its default menu is centred under the
  trigger (a call site opts into `align="start"`). Reason: the spec
  (anchored below the trigger, aligned to its start).
- **The context menu's corner is at the pointer** (`sideOffset` 0). Radix's
  `ContextMenuContent` uses `side="right" sideOffset={2} align="start"`, so
  its corner is 2px right of the pointer. Reason: the spec's "corner at
  (200, 40)"; the threshold above covers what the 2px did.
- **Opening by key highlights nothing.** Radix's menu focuses the first
  enabled item when the trigger was opened from the keyboard
  (`isUsingKeyboardRef`), and nothing when opened by the pointer. Reason:
  the spec ("opening it moves the highlight to nothing; the first down key
  highlights the first enabled item"), the same for both ways in.
- **Focus always goes back to what had it when the menu opened.** Radix's
  dropdown focuses its trigger on close, except after a right-click outside
  (or when non-modal); its context menu returns focus as ours does. Reason:
  the spec's "Focus returns when an overlay closes" is unconditional; a
  trigger with a focus handle gets focus back either way, and one without
  (Brindle's `⌄`) leaves it with the terminal.
- **A ctrl-press opens the dropdown, on the press for every pointer.**
  Radix's trigger ignores a press with ctrl and opens on pointer-down only
  for a mouse. Reason: as for `Select` (no pointer type in gpui's events;
  ctrl-click is a macOS context-menu click).
- **The context menu opens on the secondary press on every platform.**
  Radix opens on the browser's `contextmenu` event, which comes on the
  press on Linux and macOS and on the release on Windows, and also from the
  keyboard (the Menu key, shift-F10). Reason: gpui has no context-menu
  event; the spec says press. No key opens it: `ContextMenu::open(at, …)`
  is there for an app's own binding.
- **No long press.** Radix opens a context menu after a 700 ms touch or pen
  press. Reason: gpui's events carry no pointer type.
- **ctrl-p and ctrl-n move the highlight**, as in every `UiList`. Radix
  binds neither.
- **Shortcuts are `Kbd` keycaps**, not shadcn's `DropdownMenuShortcut` text
  (`ml-auto text-xs tracking-widest text-muted-foreground`). Reason: the
  ui-chrome design draws every shortcut with `Kbd`. In the neutral tokens
  `muted` and `accent` are the same colour, so on the highlighted row the
  keycaps' boxes don't show (their text does).
- **Items may carry a description line** under the label. An addition: a
  Radix item is whatever its children are. Typeahead matches labels only;
  Radix matches an item's `textValue`, which defaults to its text content
  (description and shortcut included), by prefix, so the two differ only
  for a query longer than the label.
- **The height cap is the larger room above or below the trigger** (for the
  context menu, the window's height), less the 8px edge margin. Radix's
  `--radix-*-content-available-height` comes from floating-ui's `size`
  middleware with no collision padding.
- **The dropdown trigger's press stops there**, so an ancestor's handlers
  (one that tracks focus, a window menu) don't run; the context target's
  secondary press too.
- **No submenus, checkbox items, `inset` or `destructive` items, and no
  open or close animation beyond the fade** (see "Only opening animates").
  Missing features. Radio items (`MenuItem::checked`, a `size-4` check at
  the item's end when checked) and group labels (`MenuEntry::Label`, muted
  `text-xs font-medium`) are built; a group is the items under its label,
  with no `DropdownMenuGroup` element of its own.

Combobox (shadcn's is its Popover with a Command inside, a recipe rather
than a component):

- **The trigger is drawn as a select's**, with a down chevron. shadcn's
  example uses an outline button with `ChevronsUpDown`. Reason: in a form
  beside selects (the settings dialog), the two look alike; the crate has no
  `ChevronsUpDown` icon.
- **Choosing the chosen option again keeps it.** shadcn's example clears the
  value on that. Reason: a field that must hold a value (a font family) has
  no empty state.
- **It opens like a select**: on the press, and on enter, space, up and down
  key-downs; a typed character opens it searching. A Radix popover trigger
  opens on its click only. Reason: as for `Select` (no click handler, so
  gpui's keyboard click on key-up never reopens it).

Command (shadcn's command is cmdk):

- **Filtering keeps declaration order.** Items are kept or hidden by a
  case-insensitive subsequence match (`filter`) and never re-ranked. cmdk
  scores the matches and sorts items and groups by score. Reason: the same
  match rule as Brindle's palettes, kept in one place.
- **Up and down wrap at the ends.** cmdk wraps only with `loop`. Reason: it
  matches Brindle's palettes.
- **Home and end move the filter's caret**, since the text input's bindings
  are nearer the focus. cmdk takes them to the first and last item. cmdk's
  alt- and meta-arrow jumps between groups aren't provided either.
- **Escape is the list's own `Cancelled`** (`UiCommand`), so an inline list
  reports it. cmdk leaves escape to the dialog around it. Reason: an inline
  list (in no overlay) still needs a way to be cancelled. A hosting overlay
  turns it into its own dismissal, so in a dialog the behaviour is the
  same.
- **A separator hides only beside a group the filter emptied.** cmdk hides
  every separator while the search isn't empty (unless `alwaysRender`).
  Reason: cmdk's rule drops lines between two groups that are both still
  listed (add-brindle-ui design, "Command separators").

Tabs (`TabList` and `TabTrigger`; shadcn's are Radix's Tabs over its
RovingFocusGroup). Compared against Radix's `packages/react/tabs` source and
shadcn's new-york-v4 `tabs`, read while implementing the ui-chrome change.
What matches: the list is one Tab stop, entered on the active trigger; left
and right move to the previous and next enabled trigger and activate it
(automatic activation, Radix's default), wrapping at the ends (`loop`
defaults to true on Radix's `TabsList`); home and PageUp go to the first,
end and PageDown to the last; up and down do nothing in the horizontal list;
a key with ctrl, alt, shift or super held is left alone; a disabled trigger
is skipped and a press on it does nothing; a non-primary press activates
nothing; the pill and line looks, sizes, colours (dark ones included) and the
focus ring are shadcn's. The differences, mostly what a window's tab strip
needs:

- **A primary press activates but moves no focus**, and no press anywhere on
  the list does. Radix's trigger focuses itself on the press, then
  activates. Reason: the owner decides where focus goes (`TabActivate::by`):
  Brindle's strip keeps it in the tab's terminal, and its list takes focus
  only from the keyboard.
- **Focus follows activation.** The list has one focus handle and focus
  rests on whichever trigger the owner made active, so an owner that ignores
  an arrow's request leaves focus where it was. Radix moves focus to the
  next trigger whatever the owner does with the value. Reason: a
  `RenderOnce` builder keeps no handle per trigger.
- **Enter, space and Escape are left to the owner.** Radix's trigger
  activates on enter and space, which in automatic mode changes nothing,
  since the focused trigger is already the active one. Reason: the owner can
  use them (Brindle's strip sends focus back to the terminal on them).
- **A ctrl-press activates.** Radix's trigger ignores a press with ctrl.
  Reason: as for `Select` (ctrl-click is a macOS context-menu click).
- **Closable triggers** (an addition): a ghost `IconXs` close button at the
  trigger's end, shown on the active trigger and on a hovered one, and
  keeping its room when hidden so a trigger's width doesn't change under the
  pointer. Its press asks the owner to close the trigger and doesn't
  activate it, start a drag or move focus. Reason: a tab strip closes tabs.
- **A middle press closes a closable trigger, on the press.** Radix's
  trigger does nothing on a middle press; a browser's tab strip closes on
  the middle release (`auxclick`). Reason: tab strips close on a middle
  click, and Brindle's strip has always done it on the press.
- **A secondary press asks for the trigger's menu** (an addition): with
  `on_context_menu`, a secondary press on an enabled trigger tells the owner
  which trigger and hands it the press, moves no focus and goes no further
  (an ancestor's secondary press, such as a strip's window menu, doesn't
  run); without the handler it bubbles on as before. It neither activates
  the trigger nor opens a menu itself: the owner does both, typically
  activating the trigger and opening a `ContextMenu` on the press. Radix's
  Tabs have no menu; one would wrap the trigger in a `ContextMenu.Trigger`.
  Reason: a tab strip's tabs have a menu (rename, move, close), and the list
  draws the triggers, so it is the only place that can hear the press.
- **Adornments and a tooltip** (additions): leading elements (an icon,
  status and bell dots; `leading_icon` sets an icon at the trigger's 14px
  size, which shadcn's trigger gives the svg it holds), trailing adornments and a tooltip on the trigger and
  on its close button. Radix's trigger takes any children, so the slots are
  an API shape rather than a behaviour; the tooltip is gpui's (see Tooltip).
  Reason: a tab shows its program's state and its whole title.
- **Widths** (an addition): with `trigger_width`, a trigger is as wide as its
  label between a minimum and a maximum, shrinks towards the minimum when
  the list runs out of room, and cuts its label with an ellipsis. shadcn's
  triggers are `flex-1`, so in a list stretched wider than its content they
  share its width evenly; ours keep their own width (without
  `trigger_width`, their content's), and the rest of the list stays empty.
  Reason: a tab strip's tabs are as wide as their titles up to a limit,
  never spread across the window.
- **Drag to reorder** (an addition): with `on_move`, a trigger dragged onto
  another trigger of the same list asks the owner to move it there, and a
  2px primary bar marks the side it will land on. Reason: tab strips
  reorder tabs.
- **Per-trigger colours** (an addition): a trigger may carry its own
  `surface` and `text_color`. It is drawn on its surface in its text colour
  (its icons and close button too) whether active or not: the active one's
  text at full opacity and the trigger still raised with `shadow-sm`, an
  inactive one's at 60% until hovered, then full. Colours not given come
  from the tokens, so a list without them looks as shadcn's does. Reason: a
  window's tab strip draws each tab in its own terminal's background and
  foreground (a profile can theme a tab differently from the window),
  background tabs included.
- **An edge bar** (an addition): `TabTrigger::edge_bar` lays a 2px bar
  (`EdgeBar`) over the bottom edge of the trigger, inside its rounded
  corners, filling a share of its width from the left in the owner's
  colour; the trigger keeps its size and the bar takes no press. Reason: a
  tab shows its program's progress (OSC 9;4), as Windows Terminal's tabs
  do.
- **A badge** (an addition): `TabTrigger::badge` puts a `Badge` after the
  label. The label gives way first, down to its first 8 characters, and
  then a label badge, which (unlike shadcn's `shrink-0` badge) is cut with
  an ellipsis; an icon badge (`Badge::icon`, an addition: no box, and a
  tooltip) keeps its size. The trigger keeps its height. Reason: a tab
  names the context its program runs in (OSC 3008: a container, or a
  warning for `run0`), and a long label shouldn't hide that, nor a long
  badge the label.
- **A window's strip drops the pill's surface (owner styling, not the component).** Brindle's strip gives its `TabList` a transparent background, no left padding and a gap between faces, through `Styled`, since each face has its own surface. The component still draws shadcn's pill unless told otherwise.
- **One look, the pill.** shadcn also has a `line` variant (no surfaces, an
  underline under the active trigger); it isn't offered. Reason: the spec
  ("Tab list look"): hand checking found it far from shadcn's base look,
  and nothing here needs it.
- **Triggers fill the list's height.** shadcn's are `h-[calc(100%-1px)]`.
  Reason: gpui has no `calc()`; the difference is a pixel.
- **Horizontal and left-to-right only, automatic activation only, and no
  `TabsContent`.** Radix has `orientation`, `dir` and
  `activationMode="manual"`, and its content panels. Missing features; the
  owner shows what the active trigger stands for.

Card (`Card` and `CardHeader`; shadcn's new-york-v4 `card`, which is plain
markup with no Radix primitive under it). Compared against shadcn's `card`
source from recollection while implementing the zones-shadcn change. What
matches: a `bg-card text-card-foreground` surface with a 1px `border`, a
header with a title and an action slot at its end (`CardAction`), and the
content below it. The differences, mostly what a terminal pane needs:

- **Rounded corners are painted over the content**, not clipped. shadcn's
  card relies on CSS rounding and `overflow` (or on its padding keeping the
  content off the corners). Reason: gpui 0.3.0 clips to rectangles only,
  and a terminal paints a square background to its box with less padding
  than the radius, so the card paints the area outside its rounded edge in
  the owner's `surround` colour above the content and below the border.
  The pieces are paint only: a press on one reaches the content beneath.
- **`rounded-lg`, not `rounded-xl`, and no `shadow-sm`.** Reason: cards sit
  edge to edge in a window, 6px apart, where a larger radius eats terminal
  cells and a shadow would fall on the neighbour.
- **Compact and flush.** shadcn's card is `py-6 gap-6` with `px-6`
  sections; here the content has no padding at all and the header is one
  28px `text-xs` row (`pl-2.5 pr-0.5 gap-1.5`), with a description, when
  given, under it (`pr-2.5 pb-2.5` round it). Reason: the content is a
  terminal, whose own padding is the inset.
- **The header always has a border line under it.** shadcn draws one only
  with `.border-b` on the header. Reason: the header and a terminal's
  first row would otherwise run together.
- **No separate `CardTitle`, and a `CardFooter` with no padding.** The
  title is a `CardHeader` property, laid out with plain truncation (one
  line, ellipsis), and the content is the card's children (`CardContent`
  for shadcn's padded content). `CardFooter` (`agents-question-steps`) is
  shadcn's `flex items-center` row of a card's buttons without its `px-6`,
  which `CardContent` already gives: the owner puts it inside the content.
  Its `end` items are grouped at the row's end (`justify-between`); the
  tree reads the start group, then the end group, as drawn, with no
  reversed row, so the keyboard's order is the owner's stops.
- **A leading adornment** (an addition): before the title, a status dot.
- **An edge bar** (an addition): `CardHeader::edge_bar`, the tab trigger's
  `EdgeBar` along the header's bottom edge, above its line, taking no room.
  Reason: a pane shows its program's progress, as its tab does.
- **A badge** (an addition): `CardHeader::badge`, after the title and cut
  as on a tab trigger. Reason: a pane names its program's context, as its
  tab does.
- **Owner colours** (an addition): `CardColors` replaces the surface, text,
  muted, border and surround colours one by one; the ring stays the
  tokens'. Reason: a pane is drawn in its terminal's colours, as a tab
  face is.
- **The ring is a prop** (`ring(bool)`), not `focus-visible` on the card.
  Reason: the card isn't focusable itself; its owner knows whether the
  pane inside has keyboard focus.

**Textarea and text area.** shadcn's `Textarea` is a `<textarea>`; here
the editing is the crate's own, so these are differences from a browser's:

- **Enter is the owner's.** A text area binds enter to `TextAreaEnter`,
  which passes it on unless an input method is composing; a line break is
  shift-enter. Reason: every owner (a prompt) sends on enter, and a
  browser's textarea has no way to say "composing" to its page's keys.
- **A lone enter or tab no owner binds inserts nothing.** gpui hands an
  unbound enter or tab to the input handler as `\n` or `\t`; the area drops
  those (`is_unbound_key_text`), so a key reaching no binding does nothing
  instead of typing. Pasted and composed text keeps its breaks and tabs.
- **End on a wrapped row stops before the wrap**, so the cursor stays on
  that row (a browser shows it at the next row's start).
- **Up at the first row and down at the last go to the owner** (a browser
  moves to the text's start or end); with shift they extend the selection
  to the start or end, as a browser does.
- **No ctrl-shift-e.** `Input`'s extra select-to-end key isn't a text
  area's (shift-end is). Reason: Brindle's prompt input is a text area in
  an agent zone, where ctrl-shift-e is the zone's Split Terminal Right, and
  the text area's binding, nearer the focus, would take it.
- **Read-only, not disabled:** `set_read_only` keeps the text, takes no
  edits and draws it at half opacity with no caret.
  Reason: a prompt input shows its draft while it can't send.

**AI elements.** Anatomy and behaviour after shadcn/ui's AI Elements; no
code comes from there.

*Reference* (`design R1`, `docs/architecture/design-system.md`):

- Docs: https://ui.shadcn.com/docs/components and
  https://ui.shadcn.com/docs/ai-elements.
- Source: https://github.com/shadcn-ui/ui at
  `c1ead5c92572ce6e95dc7bb3221feaf2b3aa59a7`, the Radix base, the Vega
  style (`apps/v4/registry/styles/style-vega.css`).

Each component's module doc names its counterpart (`//! Follows:`). Every
difference below is a *constraint* (naming the gpui fact or rule that
forces it), an *approved gap* (naming the change and gap id), or a
*defect*, listed until it is fixed (`design R2`–`R4`).

*Constraints:*

- **An agent message's footer actions are ghost `IconXs`** (copy, Rewind,
  and Fork; AI Elements' `MessageAction` is icon-sm): the user's
  decision, 2026-12-14 (`agents-air-session-management`).
- **The scroll button is outline**, not ghost: it floats over the
  messages, which a ghost button's transparent face would show through.
  It takes no focus; the owner's keyboard path is `scroll_to_end`.
- **A change that contains the list's top item resets the offset to that
  item's start** (gpui's `ListState::splice`). An owner splices only the
  items that changed, so a growing last item moves nothing above it.
- **Spinner and Shimmer step from the owner's clock** (shadcn's `Spinner`
  and AI Elements' `Shimmer` animate in CSS): gpui 0.2.2's repeating
  animation asked for a frame per display frame (0.3.0's `with_steps` and
  `with_max_fps` aren't adopted yet), and with no view caching
  each is a whole-window render, so the owner steps them 10 times a
  second and only while they show.
- **Alert's title wraps** (shadcn clamps it to one line): an app's titles
  name a failure and its cause and are read whole.
- **Alert's action slot is the row's last item** (shadcn's is absolute at
  `top-2.5 right-3` over an alert padded `pr-18`): gpui can't pad the text
  by the slot's measured width, so several buttons in an absolute slot
  would cover the title. It sits at the same place, and the text wraps
  before it.
- **No scroll fade** (Suggestion's row has `scroll-fade-x`, its ends
  fading out): gpui 0.3.0 has no mask over a scrolled child, and a
  gradient laid over the ends would need the colour beneath the row,
  which the component doesn't know, so the row's ends are cut straight, and its scroll bar is hidden as the
  reference's `scrollbar-none` hides it.
- **Response reads no markup** (AI Elements' renders Markdown through
  Streamdown): it draws blocks the owner parsed, so the crate keeps its
  closed dependency list (`ports R3`) and knows no Markdown. It renders
  **no HTML** and **loads no images** (the owner hands an image over as a
  muted text with a link).
- **Response's table columns are equal-width** (a browser sizes them to
  their content), and cells wrap; gpui 0.3.0 has no table layout (its grid
  sizes columns to content, not adopted yet).
- **`table::Table`'s cells wrap** where the reference keeps a cell on one
  line (`whitespace-nowrap`) in a container that scrolls sideways, so a
  long cell takes more lines rather than being scrolled to, and a head cell
  is at least `h-10` rather than exactly. Its columns are sized to their
  content as a browser sizes the reference's (until 2026-12-22 they were
  equal-width). gpui 0.3.0 has no table layout and tells an element its
  width only after its height is settled, so the widths are decided as flex
  terms that every row shares (`primitives::columns::column_tracks`). Below
  the width of its longest words, where a browser's table overflows,
  words break, those of the columns that wrap before any number.
- **A trace line's in-progress plan step is lucide `circle-dot`**, a still
  shape: icons are strokes, and the owner's clock moves only spinners and
  shimmers.
- **The link gesture is the owner's:** a press on a link is reported with
  its modifiers and the owner decides (Brindle opens on ctrl-click, as in
  its terminals); the pointing hand shows only while the owner's modifiers
  are held.
- **Selectable text is drawn by Brindle** (a browser selects a message's
  text and a code block's code natively; OpenSpec change
  `agents-chat-selection`): gpui has no native text selection, and
  `StyledText::with_highlights` can't be combined with the runs a response
  sets, so `SelectableText` paints the selection itself between the runs'
  backgrounds and the glyphs, and the owner holds it. The pointer is set
  per hitbox (the I-beam over a text the owner selects in).
- **A link's tooltip goes through the owner** (`agents-chat-selection`):
  gpui 0.3.0 keeps its tooltip helpers to its own elements, so a
  selectable text can't show one itself; the response reports the hovered
  link and draws the tooltip its owner names open, as a citation's card.

*Approved gaps* (OpenSpec change `agents-ui-ai-elements` unless named):

- **G9, keyboard stops.** Trace lines (Reasoning, Tool, Plan and its
  dismiss button), the code block's copy button, the attachments' remove
  buttons, links, the footer items and the scroll button take no focus: a
  conversation holds many, and Tab through each would bury the prompt.
  The owner gives each a keyboard path (an action).
- **G12, no syntax highlighting in inline code, no Mermaid diagrams and
  no math**: inline code stays plain (Streamdown highlights it neither),
  and a `math` or `mermaid` fence is shown as its source, until
  `agents-markdown-math-diagrams`. Code blocks are highlighted
  (`agents-code-highlighting`), by spans their owner computes with TextMate
  grammars, not Shiki (a constraint: gpui has no JavaScript engine; the
  grammar format and state model are the same), in seven colour roles of
  the reference's themes (a constraint: tokens are colours, so a bold
  heading's weight or an inserted line's background is drawn in the
  foreground), and a block is plain until its owner's job returns
  (`process R13`: no tokenizing on the UI thread). A set derived from a
  terminal theme takes its code colours from the theme's ANSI palette
  (gap H1, approved 2026-12-18), which the reference has no counterpart
  for.
- **G2, the reason line's action**: one labelled button after the reason,
  for what to do while the input can't send (an agent zone's Continue
  conversation), a focus stop right after the text area.
- **G6, the queue row**: a text queued apart from the draft, which none of
  its buttons touch.
- **G7, no thought duration**: a thought's line reads `Thought` alone.
- **The confirmation's destructive tone** (`agents-zone-attention`): a
  pending request takes shadcn's destructive Alert look (the icon in the
  destructive colour, a destructive border) over `destructive_tint`, the
  card mixed at most 12 % toward `destructive` while `card_foreground`
  keeps 4.5:1 and `destructive` 3:1 on it; answered, it is plain again.
- **The plan above the prompt input, starting closed** (`agents-plans`).
- **G18, relayed text as a Marker line** (`agents-ui-reference-gaps`,
  approved 2026-12-06): AI Elements have no text the agent sends on the
  person's side mid-turn, so it is a `Marker` with `corner-down-right`,
  its text on one line (`Marker::truncate`), nested under its turn's line,
  a press opening the whole text in the owner's `Sheet`.
- **G19, an on/off option as a Model Selector menu**
  (`agents-ui-reference-gaps`, approved 2026-12-06): Model Selector has only
  menus, so an on/off footer item (`FooterItem::OnOff`) is a button like
  the others reading its name muted, then `On` or `Off` and a chevron, its
  menu holding `On` and `Off` under a `DropdownMenuLabel`. It reverses G17
  (an outline `Toggle`, pressed while on), which didn't read as on; `Toggle`
  stays for other uses.
- **G23, a breadcrumb row in the dock above the prompt input**
  (`agents-zone-breadcrumb`, approved by the user 2026-12-08): shadcn and
  AI Elements have no slot above the prompt input's group, so an agent
  zone's dock holds a row of its own there, with nothing but the dock's
  spacing, a `Breadcrumb` of the zone's directory at its start and, while
  the session has background work, the background-work `DropdownMenu` at
  its end (`agents-air-background-work`).
- **G27, a choice list with a preview** (`agents-form-elicitation`,
  approved by the user 2026-12-12): shadcn has no choice list with a
  preview, so `ChoicePreview` lays the list and a `Card` holding the
  preview side by side, or the card below when the owner says the area is
  narrow; the card shows the focused choice's preview, else the chosen
  one's (`RadioGroup::on_focus_row` tells the owner the focused row).
- **G28, an `Other` row with an inline input** (`agents-form-elicitation`,
  approved 2026-12-12, widened to a note beside a pick): a radio group's or
  checkbox group's last `Other` row holds an `Input` after its label, as
  the Claude CLI's picker does, and typing chooses or checks the row
  (`RadioGroup::other`, `CheckboxOther`). The note beside a single-select's
  pick is an ordinary `Field` with an `Input` under the group.
- **G29, a date as text** (`agents-form-elicitation`, approved
  2026-12-12): a `date` or `date-time` field is a text `Input` with its
  format as the placeholder (`YYYY-MM-DD`, `YYYY-MM-DDThh:mm:ssZ`) and the
  format check, rather than shadcn's Date Picker (a Calendar in a Popover,
  which `brindle-ui` lacks).
- **G30, a table** (`agents-usage-ledger`, approved by the user
  2026-12-13): `brindle-ui` had no Table, and the settings dialog's Usage
  section compares nine figures across hosts, profiles and models, which
  rows of `Item`s read poorly; `table::Table` follows shadcn's Table, with
  the constraints listed above.
- **G31, the selection's colour** (`agents-chat-selection`, approved by the
  user 2026-12-14): the foreground at 28% under the text, as `TextArea`
  draws, from the scoped tokens. Vega styles no selection on body text (the
  browser's default highlight shows, which no token names).
- **G24, a Context Menu on a Command item**
  (`agents-air-session-management`, approved by the user 2026-12-13):
  shadcn's Command items have one action, and the reference shows no menu
  on one, so a conversations-palette row's per-row actions (Rename… and
  Archive, Unarchive on the archived stage) are a Context Menu on the row,
  opened by a right press or shift-F10 (`Command::set_item_menus`).
- **G25, the agent's goal as a plan line** (`agents-air-background-work`,
  approved by the user 2026-12-13): no AI Elements pattern shows a
  standing objective, so an agent zone draws its session's goal as the
  Plan pattern's line (a `TraceLine`), first in the plans area: lucide
  `target` in place of `route`, the title `Goal: OBJECTIVE`, the status
  and the agent's tokens and time when it sends them as the description
  (`active · 6149 tokens · 17s`), running while active; no content when
  open and no buttons (the palette holds the controls). Composed in the
  app (`src/agent/view.rs`), so no component changes.
- **G26, attention on a breadcrumb item** (`agents-air-background-work`,
  approved by the user 2026-12-13): shadcn's Breadcrumb has no badge, so
  an item whose conversation waits for an answer and isn't shown carries a
  destructive `Badge` reading `waiting` after its text
  (`Breadcrumb::badge`). `agents-git-in-breadcrumb` (2026-12-25) widened
  the slot after an item's text from a `Badge` to the owner's element
  (`Breadcrumb::after`, `BreadcrumbItem::Slot`) so the agent zone's git
  badges (G35) can follow the directory inside its item, as shadcn's
  `BreadcrumbItem` takes any children; built as a widening of this gap and
  flagged to the user in that change's design for confirmation.
- **G34, a selectable list of `Item`s** (`remotes-named`, approved by the
  user 2026-12-18): shadcn has no selectable list (no listbox) at the pinned
  reference, and the settings dialog's Remotes section lists each remote's
  name, its target and how many profiles name it, one row selected, up and
  down to move. The list is an `ItemGroup` of `Sm` `Item`s, the selected row
  the `Muted` variant, an outline `Badge` (`used by 2 profiles`) as the row's
  action, the group a listbox and each item an option
  (`ItemGroup::listbox`, `Item::option`). A `Command` list was the other
  proposal, and was set aside: it has listbox semantics, but a search model
  the list doesn't need.
- **G-SE1, a list of variable rows** (`secrets-editors-and-global-switch`,
  approved by the user 2026-12-21): shadcn has no repeatable key/value list,
  and the settings dialog's profile and remote editors need one for an
  Environment (a variable and its value) and for Secrets (a variable and a
  secret's name). The list is a `FieldGroup` of rows: two `Input`s side by
  side (a Secrets row's second field a `Combobox` over the store's secrets),
  then a ghost icon `Button` to Remove; an outline `sm` `Button` with a
  `Plus` to Add sits under the last row; an invalid row shows its
  `FieldError` beneath it; with no rows a `FieldDescription` reads "No
  variables". Composed in the app (`src/settings_dialog/var_list.rs`) from
  those components.
- **G35, a git row in the dock below the breadcrumb row**
  (`agents-git-status`, approved by the user 2026-12-18): shadcn and AI
  Elements have no status row above a prompt input, as G23 found, so an
  agent zone's dock holds a row of its own directly below the breadcrumb's
  row (the prompt input's place, the dock's last row while a subagent
  shows): a plain flex row of `Badge`s (outline, `secondary` for a muted
  state such as `no git`) as one `HoverCard` trigger that is one tab stop,
  its card open on hover or focus, one line whose badges drop from its end
  as the room shrinks, the branch's kept. Composed in the app
  (`AgentView::git_row` in `src/agent/view.rs`) from `Badge`, `HoverCard`
  and the dock column, so nothing joins "Brindle additions"; `Badge`'s
  `secondary` is the reference's own variant.
- **G37, inline tokens in a text area** (`agents-prompt-paste-attachment`,
  approved by the user 2026-12-18): a `<textarea>` holds text alone, and no
  reference part puts anything inline in one; the Prompt Input's attachments
  stand above its text. `TextArea::insert_token` puts one unit in the text
  that stands for something of the owner's (a large paste kept as an
  attachment, and later a file mention), drawn as an Attachment at
  `AttachmentSize::Inline`: below the reference's `xs`, whose `size-7` media
  square is taller than a line of the prompt's text. The icon stands with no
  square, at `size-3`; the box is `rounded-sm`, 1.25rem high within its line
  of 1.4rem, `px-1`, and a pixel clear of the text on each side. gpui's shaped
  text has no inline box, so `token_rows.rs` wraps a line that holds a token
  itself, with gpui's own line wrapper.
  The same chip stands in a sent message (`ChipText`, "Primitives"): an
  attachment placed in the text by where it stood in the prompt, drawn in
  the user's bubble with the message's own text around it, at the same
  `Inline` size through `token_rows::chip_box`, which the text area's token
  shares, so there is no second layout or styling. It adds no keyboard stop,
  and a press on it opens the sheet as the listed attachment does.
- **G38, two copy buttons under a table**
  (`agents-table-copy`, approved by the user in the mockup of 2026-12-22,
  and moved by `agents-table-copy-below`, approved in the mockup of
  2026-12-26): AI Elements' Response has no control on a table of its own;
  Streamdown, which it renders through, wraps a table in a `bg-sidebar`
  frame with a row of muted icon controls above it. The first answer drew
  that row, with two ghost `Sm` text buttons in it; the user found it read
  as the table's own header row. The buttons now sit below the frame,
  outside it (`Response::on_copy_table`, "Brindle additions"), as small
  muted text with no background or border, brighter under the pointer,
  shown always and pointer-only as a code block's copy button is, with the
  keyboard's path two palette commands for the last table. `Button` has no
  variant with that look (`ghost` fills under the pointer and `link` is the
  primary colour), so `Response` draws the two labels itself as button
  nodes and `Button` gains no option.
- **G32, a form's step tabs and review** (`agents-question-steps`,
  approved by the user 2026-12-18): option (a), a row of badges, one per
  question labelled with its short title, the current one highlighted,
  answered ones with a check and `n of N` beside the row, drawn as a
  shadcn Tabs list so the badges are real tabs a person can jump with by
  pointer and keyboard; a last `Review` tab listing every answer, each row
  one button, and holding the only `Submit`; and the number and arrow keys
  on a select. Its additions: `TabTrigger::description`, `Item::button`
  and `ItemGroup::list`, `RadioGroup::number_keys` and
  `FieldGroup::checkbox_keys`, each in "Brindle additions".
- **G33, list authoring in the prompt input** (`agents-prompt-list-editing`,
  approved by the user 2026-12-18): the reference's Prompt Input is a plain
  `textarea` and AI Elements has no list editing, so enter on a list item
  continues or ends the list, tab and shift-tab nest and outdent it, and
  ctrl-enter always sends. Behaviour only, nothing drawn: the rules live in
  the app (`brindle-ui` reads no Markdown), which gives the prompt input a
  callback that answers one edit of the current line
  (`PromptInput::set_line_edit`).
- **G39, ghost text in the prompt input** (`agents-prompt-ghost-text-send-now`,
  approved by the user 2026-12-22, from the mockup): the reference's Prompt
  Input is a plain `textarea` with a placeholder, and has no suggested text
  with an accept key. A prediction the owner gives
  (`PromptInput::set_ghost`) shows in the empty input where the placeholder
  would be, faded as the placeholder is, on one line ending in an ellipsis
  when it doesn't fit, with a `Kbd` `Tab` after it, while the input has no
  text, no composition and no attachment. It is never text: the area holds
  none of it, a copy never reads it, and its node says `Suggestion: …. Press
  Tab to use it` in the placeholder's place. Tab, bound only while it shows
  (the `PromptGhost` key context), fills the input with the whole
  prediction as one edit; shift-tab and enter are not taken. The placeholder
  is kept and shows again when the prediction goes. The gpui fact behind the
  parts: a text area paints one faded string, so the key hint can't sit
  inside it, and the prompt input draws the ghost over the empty area. The
  text area has no undo, so the fill has no undo step of its own.
- **G40, an indented menu item** (`agents-breadcrumb-menus`, approved with
  the change's mockup): shadcn's Dropdown Menu has no item nested under
  another, and the conversation menu lists each subagent under the one
  that started it. `MenuItem::indent` sets how many levels an item sits in
  (0.75rem each, at most six), the item's text starting that far in; the
  item is otherwise a plain one, with the keys, check and mark of the rest.
- **G41, a menu as a breadcrumb item, in one row** (`agents-breadcrumb-menus`,
  approved with the change's mockup): shadcn's Breadcrumb has `BreadcrumbItem`
  parts for a link, a page and an ellipsis, and its dropdown example puts a
  `DropdownMenu` around the ellipsis; an item whose button is a stop with
  a name and a badge, and a list that never wraps, are not there.
  `BreadcrumbItem::Menu` is a `DropdownMenu` the owner holds, drawn as the
  item, with `Breadcrumb::badge` (G26) after it; `Breadcrumb::one_line`
  makes the list one row, and `Breadcrumb::cap` sets a text item's greatest
  width, the owner having measured the room (`join_width` gives the space
  between two items, `Button::trailing_icon_width` a button's width);
  `Breadcrumb::tooltip` puts shadcn's Tooltip over one page item, not over
  the trail, so a menu button beside it has none.
- **G43, option buttons that wrap** (`agents-permission-looks`, approved by
  the user on 2026-12-23 with the change's mockup): shadcn's `Button` is
  `whitespace-nowrap`, and has no class that wraps a label, so a permission
  request's long option (Codex's `Yes, and don't ask again for commands that
  start with …`, 198 characters) ran out of its border at both ends and the
  person couldn't read what they allowed for good. `Button::wrap(lines)`
  lets a label wrap on up to that many lines (the last cut with an
  ellipsis, the button as wide as its text up to its row and as tall as its
  lines, no shorter than the size's height, the text at the left); a label
  that fits on one line draws as it did. `Confirmation` wraps every action's
  label on `ACTION_LINES` (6) lines, so an option of the server's bound
  (4,096 characters) takes six lines and can't push the other options out of
  reach. A label is cut when its button drew it in more lines
  (`Button::cut` shapes it again at the width it was laid out in), and then
  the confirmation says it whole in a line of its detail, and in a tooltip
  of its text. shadcn's `max-w-xs` tooltip wraps; gpui lays a tooltip out at its
  smallest size, so `Tooltip::wide` draws one of a long text 20rem wide
  (`max-w-xs`) with its text wrapped, and the crate's other tooltips stay on
  one line.
- **G44, a thumbnail tile** (`agents-sent-files`, approved with the change's
  mockup of 2026-12-23): shadcn's Attachment has a picture covering the
  media square at a fixed size, but no tile whose picture keeps its own
  proportions inside a fixed width, takes its final size before the picture
  is decoded, or shows a picture that failed. `Thumbnail` is the Attachment's
  bordered box (`rounded-md`, the border colour, `text-xs` title) with an
  area of the muted colour over it; see its entry above.
- **G45, an image view** (`agents-sent-files`, approved with the change's
  mockup of 2026-12-23): shadcn's Dialog is a centred modal box and its
  Carousel steps through slides with round outline buttons, but neither
  fills an agent zone with one picture the person steps through, with
  the picture's place (`2 of 3`), a way to show it in its folder, and arrow
  keys. `ImageView` takes the Dialog's panel parts (title, description,
  close button), the Carousel's two buttons and the Progress bar; see its
  entry above.
- **G46, a subagent's task under its line** (`agents-subagent-spawn-line`,
  approved by the user 2026-12-24: one button per subagent line, the task as
  its description): shadcn's Subagent opens a collapsible with the
  task, but Brindle's press shows the subagent's conversation and the task
  is a second line of the trigger. `Marker::repeats_a_press` makes the
  pressed task text no button of its own for assistive technology, since
  its press repeats the line's; `TraceLine::also_described` and
  `Tool::also_described` add words that only assistive technology reads
  after the line's description (the task). Nothing about the look changes.
- **G47, a menu item that keeps the menu open** (`agents-menus-hide-finished`,
  approved by the user 2026-12-24 with the change's mockup): shadcn's
  `DropdownMenuItem` stays open when its `onSelect` handler calls
  `preventDefault`, and the conversation and tasks menus' `Show N finished`
  row needs that. gpui has no event to prevent, so the item says it in
  advance: `MenuItem::keeps_open`. The owner is told of the choice as of
  any item, focus stays in the menu, and `Menu::replace_entries` swaps the
  open menu's entries, highlighting the item named by its key. The look is
  the plain item's.
- **G48, a status button in the prompt input's footer**
  (`agents-remote-control`, approved by the user 2026-12-22 with the
  change's mockup): the reference's Model Selector buttons name a choice,
  and none says that something is on. `FooterItem::Status` is the same
  outline `sm` button with its word alone and no chevron: while on, a dot
  before it, shadcn's `AvatarBadge` at its small size (`size-2`, round, in
  the primary colour) without the ring that sets it off from a picture;
  while off, or not known, the word muted; while it changes, muted with a
  turning `loader-circle`, and no menu. Its menu is a `DropdownMenu` as the
  options' are, headed by the owner's words. Its accessible name is the
  owner's too, since the word says nothing of the state.
- **G49, a textarea in the code font** (`agents-permission-rules`, approved
  by the user 2026-12-26): the reference's textarea takes a font by a class
  (`font-mono`), and a component here sets its own styling, so
  `Textarea::code_font` offers it. Nothing else of the textarea changes.
- **G50, words below a trace line's title** (`agents-rules-joined-commands`,
  approved by the user 2027-01-01): the reference's `TraceDescription` is
  `shrink-0` after the title, on one line, so the names of the rules that
  allowed a call's parts ran out of a narrow zone. `TraceLine::below` and
  `Tool::below` put them on a line of their own below the title, always, in
  a wide zone and with one rule too, so that a line doesn't change its form
  with the zone's width. They start at the title's left edge, in the
  description's colour and size, take as many lines as they need, and are
  never cut. The icon, the title with its ellipsis, the description, and
  the chevron stay on the first line. `Confirmation::label_below` draws an
  answered request the same way when rules answered it and its call isn't
  there to say so, since its label ran out of a narrow zone too (approved
  by the user 2027-01-01). A line without such words is as it was.
- **G-S1, a masked input** (`env-secrets`, approved by the user
  2026-12-19): gpui has no password input, and the Secrets section's Set
  and Replace form takes a value that must never show. `TextInput::masked`
  matches shadcn's `Input type="password"`: a `•` per grapheme, copy and cut
  refused, paste and an input method's commit kept, and no reveal control
  (the reference has none either). A grapheme is a base character with its
  combining marks, joiners, variation selectors and emoji modifiers, a flag
  and a Hangul syllable's jamo (`text_input::masked`): `brindle-ui` names no
  segmentation crate (`ports R3`), so segmentation is approximate and an
  exotic script's marks may draw a mask of their own (one bullet too many,
  never a character shown). Its node is a password input
  (`Role::PasswordInput`) holding the masks, and it hands a platform input
  method only the text being composed (`text_for_range`), never the rest of
  the value, as a browser keeps a password field's value from IME
  prediction. The agent form's secret field uses the same mode.

*Defects* (to be fixed by `agents-ui-ai-elements`, its task named):

- **Enter submits while streaming, and the submit button is a stop only
  while streaming** (3.8; kept by G9's stops, listed there).
- **The warning colour is the owner's** (`set_held_color`,
  `ContextUsage::warning_color`): the tokens have no warning colour.
- **The suggestions push the frame down** rather than floating over the
  conversation: they are drawn on a popover's panel in the input's own
  column (G13), since a deferred list over the conversation lost its
  presses in a host whose input is at the top.

Not verified against the upstream source here, so worth a check before
relying on them:

- Radix's switch not blocking enter. The crate now follows that reading:
  enter and space both toggle a `Switch`.
- Radix's select pointer details, which the crate follows: the 10px
  threshold (`DRAG_THRESHOLD`) for a release to count as a drag, a dragged
  release outside the content (the trigger included) closing the menu, and
  outside pointer events
  being blocked while it is open (`disableOutsidePointerEvents`).
- cmdk's `vimBindings` default. cmdk also binds ctrl-j and ctrl-k, which
  the crate doesn't.
- Whether the current shadcn `SelectContent` defaults to `popper` or
  `item-aligned`.
- From recollection, not from a source: browsers firing `contextmenu` on the
  secondary press on Linux and macOS and on its release on Windows,
  floating-ui's `size` middleware leaving out collision padding by default,
  and browsers' tab strips closing a tab on the middle release (`auxclick`).
- The tabs' dark look (shadcn's active pill on `input` at 30% with an
  `input` border) has unit tests of its colours but hasn't been looked at in
  a capture; only the light tokens have.

## Test instrumentation

The hit-target namers let an owner name the parts of a component it can't
reach, so a test hook can press them by name (`primitives::hit_targets`,
OpenSpec change `debug-pointer-hook`). Each takes a function of a closed
enum of the component's own parts, or of an index, and returns a plain
string; without one nothing is recorded, and with recording off (no
`enable_hit_targets`) nothing is either:

- `CodeBlock::hit_target(name)`: the copy button.
- `Response::hit_targets(|ResponseTarget| …)`: `CopyCode`, `CopyTable`
  (with its `format`), `Link` and
  `Citation`, each `{ block, index }`, the response's top-level block and
  the K-th of its kind in it from 0 in document order, nested ones
  included. A link or citation is recorded as its first character's box.
- `Response::text_targets(|text| …)`: each text by its index in the walk
  (`text_leaves`), recorded over its bounds.
- `TabList::hit_targets(|TabPart| …)`: `Face(ix)` and `Close(ix)` by the
  trigger's place; a close button only while it shows.
- `Menu::set_hit_targets(|ix| …)` and `DropdownMenu::set_hit_targets`:
  each item by its index among the entries, separators and labels counted,
  as `Menu::highlighted` counts.
- `Command::set_hit_targets(|rank| …)`: each item row drawn by its rank
  among the matches, as `CommandRows::highlight` counts.
- `PromptInput::hit_targets(|PromptTarget| …)`: `Text`, `Add`, `Submit`
  (`Stop` while streaming), `Option(key)` for a footer item, the queue
  row's `Remove`, `SendAgain` and `Discard`, and `Action(key)` for a reason
  line's action.
- `Confirmation::hit_targets(|key| …)` and `Alert::hit_targets(|key| …)`:
  each action's button, by the action's key.
- `RadioGroup::hit_targets(|value| …)`: each row, by its value, and the
  `Other` row's input by its `RadioOther::input_key`.
- `CheckboxOther::hit_targets(checkbox, input)`: the `Other` row's
  checkbox and its input.
- `TraceLine::hit_target(name)`, and `Tool::hit_target` and
  `ChainOfThought::hit_target`, which pass it on: the part a press acts on
  (icon, title, description and chevron), not the row's empty end.
  `Reasoning::hit_target(name)` names its line the same way.
- `Sheet::close_hit_target(name)` and `Dialog::close_hit_target(name)`:
  the close button.
- `MessageScroller::set_end_hit_target(name)`: the scroll-to-end button,
  while it shows.
- A modal overlay records its backdrop as `backdrop` (`BACKDROP_TARGET`),
  the window's bounds: the crate's one name of its own.

They draw nothing and change no anatomy, size, variant or state, like
gpui's `debug_selector`, so they are not Brindle additions (`design R8`;
the change's design, Open Question 1).

## Brindle additions

A variant, part or option a component has that its counterpart at the
pinned reference lacks (`design R8`). Each is named in its component's
module doc on a line `//! Brindle addition (GAP): \`NAME\`…`, and listed
here as `` `NAME` (GAP) ``; `tests/architecture.rs`
(`brindle_additions_are_listed`) checks both lists against each other, and
that each component enum it names holds only the reference's variants and
the additions listed for it.

- `PlanStatus::Cancelled` (G14): a cancelled plan step, `circle-minus`, its
  text struck through at pending's strength.
- `PlanItem::high` (G14): a high-priority step's `arrow-up` as its
  description.
- `TraceLine::struck` (G14): a trace line's title struck through, for a
  cancelled step.
- `ConfirmationTone::Destructive` (agents-zone-attention): a pending
  request's warning icon, tint and destructive border.
- `Marker::truncate` (G18): a marker's text on one line ending in an
  ellipsis (a relayed text's line, `agents-ui-reference-gaps`).
- `Marker::icon` (G4): an icon before a marker's text (a notice's `info`,
  `triangle-alert` or `circle-alert`).
- `Marker::destructive` (G4): a marker's icon and text in the destructive
  colour (an error notice, a failed fetch).
- `Marker::on_press` (G4): a marker's text as a link-style button that asks
  the owner and takes no focus (the failed Earlier row's retry).
- `Marker::repeats_a_press` (G46): a pressed marker
  that is no button of its own for assistive technology, its press
  repeating another control's (a subagent's task under its line).
- `TraceLine::also_described` (G46): words that assistive technology reads
  after the line's description and nothing shows (the task a subagent's
  line shows beneath it).
- `Tool::also_described` (G46): the same words, on a tool line.
- `TraceLine::below` (G50): words on a line of their own below the title,
  wrapped and never cut (the rules that decided a tool call).
- `Tool::below` (G50): the same words, on a tool line.
- `Confirmation::label_below` (G50): an answered request's label below its
  title in that way (the rules that answered it).
- `CodeBlock::show_all` (G8): a footer holding a small ghost `Show all`
  button that asks the owner and takes no focus (a capped tool detail).
- `Button::wrap` (G43): a label that wraps on up to a number of lines,
  where shadcn's button never does (a permission request's long option),
  and `Button::cut`, whether it was cut at its last line.
- `Tooltip::wide` (G43): a tooltip of a long text at a fixed width, its
  text wrapped (a long option's whole text, a sent picture's name and
  path).
- `CodeBlock::scroll_area` (G42): a long code in a Scroll Area under its
  header, which then says how much there is (a permission request's raw
  input, the user's decision of 2026-12-23).
- `CodeLine::number` (G11): a line's number, the owner's, in one column
  before its sign (a diff's new line, a removed line's old one).
- `ContextValues::cost` (G10): a `Cost` row ending the Context card's
  usage.
- `ContextValues::limits` (G10): a section per account limit window in
  the Context card (its name, what it reads, a bar).
- `ContextValues::warning` (G10): the Context trigger's text in the
  owner's warning colour.
- `Suggestion::badge` (agents-exit-command): a muted outline `Badge` after
  a suggestion's description, which is cut before it (a row of Brindle's own
  command in the prompt input's list).
- `InputGroupText::warning` (agents-fast-start): the text in the destructive
  colour.
- `PromptInput::set_reason_warning` (agents-fast-start): the reason line in
  the destructive colour with a warning icon before it (a refused prompt:
  one is already queued).
- `MenuItem::mark` (G21): muted words at a menu item's end in
  `DropdownMenuShortcut`'s place and look, the highlight's foreground
  while highlighted (a recommended model or effort's `Recommended`,
  `agents-air-extensions`; a subagent's state in the conversation menu,
  `agents-breadcrumb-menus`).
- `ChainOfThought::waiting` (agents-tool-steps): a run held on the
  person's answer, drawn with `circle-dot` and no motion.
- `FooterTone::Destructive` (G22): a footer select's value
  (`FooterItem::Select`'s `tone`) in the destructive colour, its label
  muted (an agent's full access mode, `agents-air-extensions`).
- `FooterItem::Status` (G48): a footer button that says whether something
  is on (`FooterMark::{Off, On, Busy}`): a dot before its word, the word
  muted, or a turning spinner (an agent zone's `Remote`,
  `agents-remote-control`).
- `RadioGroup::on_focus_row` (G27): the group telling its owner the row
  its focus moves to, for a `ChoicePreview` (an agent's question,
  `agents-form-elicitation`).
- `RadioGroup::other` (G28): a last `Other` row holding an input inline
  after its label, its own stop after the group; the owner chooses the row
  as the input's text changes.
- `CheckboxOther` (G28): a checkbox group's last `Other` row, its checkbox,
  its label and an input inline after the label; the owner checks the row
  as the input's text changes.
- `Command::set_item_menus` (G24): an owner that takes item menus is told
  of a secondary press on an enabled item, shift-F10 on the highlighted
  one (`ListItemMenu`, bound in `UiCommand`), or assistive technology's
  context-menu request on one, as `CommandEvent::ItemMenu { item, via }`,
  and opens a `ContextMenu` for that item: at the pointer for a press
  (`ItemMenuVia::Press`), below the item's start for a key
  (`ItemMenuVia::Key`, the item's bounds as last drawn). A right press
  highlights the item. A list without item menus ignores all three (a
  conversations-palette row's Rename… and Archive,
  `agents-air-session-management`).
- `Breadcrumb::badge` (G26): a `Badge` after an item's text, inside the
  item (a destructive `waiting` on the trail's conversation that waits,
  `agents-air-background-work`).
- `Breadcrumb::after` (G26): any element after an item's text, inside the
  item, the slot of `Breadcrumb::badge` widened (the git badges after the
  zone's directory, `agents-git-in-breadcrumb`).
- `BreadcrumbItem::Slot` (G26): an item that holds nothing but what
  `Breadcrumb::after` gives it (the badges first in the line once the
  directory is gone, `agents-git-in-breadcrumb`).
- `MenuItem::indent` (G40): an item nested under another, its text
  starting 0.75rem in for each level (the conversation menu's subagents,
  `agents-breadcrumb-menus`).
- `MenuItem::keeps_open` (G47): an item whose choice leaves the menu open,
  with `Menu::replace_entries` (the conversation and tasks menus' `Show N
  finished`, `agents-menus-hide-finished`).
- `BreadcrumbItem::Menu` (G41): a `DropdownMenu` the owner holds, as an
  item of the trail, with `Breadcrumb::one_line` and `Breadcrumb::cap`
  (the zone's dock line, `agents-breadcrumb-menus`).
- `TextArea::insert_token` (G37): an inline token in a text area's text, one
  unit for the cursor and Backspace, whose removal by an edit the owner is
  told (a large paste's place in the prompt, `agents-prompt-paste-attachment`).
- `Textarea::code_font` (G49): a textarea's text in the code font, shadcn's
  `font-mono` class, for code that is edited (a permission rule's filter,
  `agents-permission-rules`).
- `AttachmentSize::Inline` (G37): an attachment within a line of text, its
  icon and its title alone, no taller than the line and cut at its width (an
  inline token, and a placed attachment in a sent message's text,
  `ChipText`).
- `Response::on_copy_table` (G38): two buttons under each table's frame
  (a split table's last piece), outside it, `Copy Markdown` and `Copy
  HTML`, as small muted text with no background or border at the frame's
  left edge, brighter under the pointer, that ask the owner and take no
  focus (`agents-table-copy`, `agents-table-copy-below`). They are two
  button nodes `Response` draws itself, since `Button`'s `ghost` fills
  under the pointer and its `link` is the primary colour. Streamdown's
  table wrapper has a `bg-sidebar` frame with a row of controls above the
  table, which the user found read as the table's own header row, so ours
  sit below; its controls are muted icon buttons, a copy menu of Markdown,
  CSV and TSV that also writes a `text/html` flavour, a download menu and a
  fullscreen button, disabled while a message streams. Ours are two text
  buttons for the two forms the user asked for (no CSV, TSV, download or
  fullscreen), plain text only (gpui 0.3.0 can't write an HTML flavour),
  and live while a message streams; the user approved this in the mockups
  of 2026-12-22 and 2026-12-26.
- `ItemGroup::listbox` (G34): an item group that is a listbox named by the
  owner, its options in a vertical column (the settings dialog's Remotes
  list, `remotes-named`).
- `Item::option` (G34): an item that is an option of such a group
  (`ItemOption`): its own node named by its title, selected as the owner
  says (the owner draws the selected one `Muted`), at its place of the
  count, and described by its description or by the words the owner gives
  (`ItemOption::spoken`, for a badge's text).
- `RadioGroup::number_keys` (G32): 1 to 9 choose the Nth enabled row
  while the group has focus, the `Other` row counted last (`radio_digit`);
  a digit past the last row, a modified digit and a digit typed in the
  `Other` row's input are left alone, and the owner is told the row a
  digit chose so it can focus that input (an agent's question,
  `agents-question-steps`).
- `FieldGroup::checkbox_keys` (G32): a checkbox group's keys
  (`checkbox_key`): up and down move focus between the group's
  checkboxes, wrapping as the radio group's arrows do, and 1 to 9 focus
  and toggle the Nth; nothing while focus is in the `Other` row's input.
- `TabTrigger::description` (G32): the trigger's accessible description,
  read after its name through `a11y::Semantic` (a question step's mark in
  words, `answered` or `needs an answer`), drawn nowhere
  (`agents-question-steps`).
- `Item::button` (G32): an item that is one focusable button
  (`ItemButton`): the owner's focus handle, a press on enter, space and a
  primary click, a hover accent and the focus ring, and a button node named
  by the owner (a review row's `Name: Ada`).
- `ItemGroup::list` (G32): an item group that is a list, each item a list
  item at its place of the count (the review step's rows).
- `PromptInput::set_line_edit` (G33): the owner's edit of the current line
  on enter, tab and shift-tab (`LineKey`, `LineEdit`), which the agent
  zone uses for Markdown lists, and ctrl-enter, which always submits
  (`agents-prompt-list-editing`).
- `PromptInput::set_ghost` (G39): the owner's predicted prompt as faded
  text in the empty input's place, on one line ending in an ellipsis when it
  doesn't fit, with a `Kbd` `Tab` after it; tab fills the input with it
  (`agents-prompt-ghost-text-send-now`).
- `SidebarInsetHeader` (G-SB1): the page header the reference's block
  `sidebar-01` writes in its own markup: a 4rem row padded 1rem at its
  sides with a border under it, holding the sidebar trigger, a 1rem
  vertical separator and the owner's children (`ui-sidebar`).
- `SidebarInsetContent` (G-SB1): that block's page body, `flex flex-1
  flex-col gap-4 p-4`, which scrolls.
- `SidebarMenuButton` (G-SB2): an active button reads as selected to
  assistive technology (AccessKit's selected); the reference's `data-active`
  carries no ARIA state.
- `SidebarMenuSubButton` (G-SB2): the same for the sub-menu's link.
- `SidebarGroupLabel` (G-SB6): as a collapsible's trigger
  (`collapsible_trigger()`) it is `text-sm` on the accent under the pointer
  with a `chevron-down` that becomes `chevron-up` while open, as the
  reference's `sidebar-group-collapsible` example writes in its own markup.
- `SidebarMenuButton` (G-SB6): as a collapsible's trigger it ends in a
  `chevron-right` that becomes `chevron-down` while open, as the
  `sidebar-menu-collapsible` example does.

What an `Item` is and what an `ItemGroup` is are one closed enum each
(`ItemRole::{Plain, Option, Button}`, `GroupRole::{Plain, ListBox, List}`),
so the G34 and G32 roles above can't be combined: a builder replaces the
role an earlier one set.

## Accessibility

gpui 0.3.0 builds an AccessKit tree while assistive technology is active
(Orca, Narrator, VoiceOver), and only then. A node is an element with an
id and a role; everything else is layout.

- **The primitive** (`a11y.rs`): a closed `Role` enum mapped to
  AccessKit's in one match, and a `Semantics` value (role, name,
  description, error, `Value::Text { text, placeholder }` or
  `Value::Range`, selected, expanded, checked, required, place in its
  set, a table's counts or a row's or cell's place in it (`TablePlace`),
  orientation, active descendant). gpui 0.3.0 has no setter for
  AccessKit's `required`, `invalid` or error message, so the applier
  reads them in the description (`spoken_description`), each part after
  a full stop and in this order: `Required` for a required control, then
  its error as its `FieldError` shows it, then its own description
  (`Required. Name takes at most 8 characters. Your full name`). The
  error comes before the note, which can be long. `TextInput`,
  `Checkbox`, `RadioGroup` and a named `FieldSet` take `.required(..)`
  and an error (`TextInput::set_error`, else `.error(..)`), as an agent's
  question card sets them for its required fields and its shown
  problems. A component builds it with a pure function next to it
  (`button_semantics`, `option_semantics`, `progress_semantics`, …, unit
  tested) and applies it with `a11y::Semantic::semantics`, the only code
  that calls gpui's `aria_*` setters (`design R9`, checked by
  `tests/architecture.rs`). `Semantic::text_child` adds a synthetic label
  holding plain text (a message's).
- **Required names.** A control that shows no text (an icon-only button or
  toggle, a checkbox, a switch, a progress bar, a dialog, a popover) takes
  its name in its constructor. A control with visible text is named by it
  unless `.name(..)` gives another; a text input, a text area, a select, a
  combobox, a command list and the message scroller take theirs from
  `with_name`/`set_name`.
- **Keyed ids.** A list's rows take ids from their item's key, not their
  index (`ui-option-<key>`, `ui-menu-item-<key>`), so a node keeps its
  identity when the list is filtered or rebuilt and a screen reader keeps
  its place. gpui rejects two nodes with one id among siblings, which is
  why `Alert`, `Breadcrumb` and a status `Spinner` take an id.
- **Assistive actions.** `Semantic::on_assistive(Assistive::{Click, Expand,
  Collapse, ShowContextMenu}, ..)` runs the control's keyboard path:
  `activates` answers `Click` as enter does, a dropdown trigger, select,
  combobox and collapsible trace line answer `Expand`/`Collapse`, and a
  tab trigger `ShowContextMenu` (its owner gets
  `TabMenuVia::Assistive(bounds)`).
- **What has no node.** Decorative parts (separators, keycaps, shimmer,
  badges, cards, items, a hover card's content, a spinner without an id)
  say so in their module doc.
- **How to test.** `brindle-ui` has no JSON parser (`ports R3`), so the
  tree a component builds is pinned in the app crate:
  `src/test_support/a11y.rs` activates a test window's tree, reads
  `Window::debug_a11y_tree_json`, and finds nodes by role and name; its
  `components` tests cover each component. gpui 0.3.0 can't send an
  assistive action to a test window, so a test checks the action a node
  offers, and the keyboard path behind it is the component's own test.
  Screen readers themselves are checked by hand
  (`docs/manual-checks/accessibility.md`).

## Notes for component authors

Truncation and wrapping, as `ui/src/truncation_tests.rs` (a
`TestAppContext` layout proof against gpui 0.3.0) shows them:

- **One-line labels:** a one-line label that must give way in a flex row
  is `min_w_0().truncate()` over `one_line(text)` (gpui breaks a line at
  every `\n` even without wrapping), with `flex_1()` to fill the row or
  without it to hug its text, or `flex_none()` when it must never shrink.
  It is cut with an ellipsis at the width the row gives it, whatever it
  measured before in the frame or the width the row had in the frame
  before (`a_truncated_label_beside_a_fixed_button_is_cut_at_the_room_left`,
  `a_label_is_cut_again_at_each_frames_width`,
  `a_bare_min_w_0_label_hugs_its_text_and_is_cut_when_short_of_room`);
  a flex basis and a maximum width hold too
  (`a_label_with_a_basis_grows_to_its_whole_width_and_shrinks_before_its_basis_last`),
  and so does a box between a minimum and maximum width, which a long
  label holds at exactly its maximum
  (`a_trigger_with_a_long_label_is_exactly_its_maximum_width`), even laid
  out at its min-content size, as a dragged view is
  (`a_view_laid_out_at_min_content_shows_its_label_on_one_line_up_to_its_maximum`).
- **Wrapping text in a row:** a text that may wrap either fills its row
  (`flex_1().min_w_0()`: grow from a zero basis) or hugs its text and
  shrinks when short of room (a bare `min_w_0()`); in a row that has a
  width, either wraps at it
  (`a_wrapping_text_with_a_bare_min_w_0_wraps_at_its_rows_width`).
- **Wrapping text in a column sized to fit (`items_start`):** give the row
  or text the column's width (`w_full()`). This one still holds in gpui
  0.3.0, and not because of the text measure: a row aligned to the start
  is laid out at its content's max-content width, so a long text in a
  row that hugs it runs past the column's end on one line (the comment on
  `a_wrapping_text_with_a_bare_min_w_0_wraps_at_its_rows_width` has the
  numbers).

## Wiring an app

```rust
use brindle_ui::{Tokens, UiTheme};

Application::new().run(|cx| {
    // Once at startup: registers the keystroke observer behind
    // focus-visible, binds no keys.
    brindle_ui::init(cx);
    // The crate's keys, chained into the app's own defaults so that a
    // config reload, which clears and rebinds every key, restores them.
    cx.bind_keys(brindle_ui::default_bindings());
    // The active token set. Components read it on each render, so
    // `UiTheme::set` with another set redraws everything.
    UiTheme::set(Tokens::neutral_light(), cx);
    // …
});
```

Overlays go through `Overlay<V>`, where `V` is the app's own view: a
`ManagedView` (`Focusable + EventEmitter<DismissEvent> + Render`) that also
implements `FocusStops`, lists its focusable controls in Tab order, and
renders a `Dialog` or a `PopoverContent`. The view's own `focus_handle` must
be tracked in its tree (`div().track_focus(&self.focus)`): dismiss requests
are dispatched to it. A view that handles the `Dismiss` action itself stays
open (to show an error, say); otherwise the layer emits `DismissEvent` for it.

```rust
struct Owner { rename: Overlay<RenameDialog>, /* … */ }

// Opening: `slot` finds the overlay in the owner again when the view
// dismisses itself.
let view = cx.new(|cx| RenameDialog::new(cx));
self.rename.open(view, |owner| &mut owner.rename, window, cx);

// Rendering. A modal overlay is the LAST child of the window's root: gpui
// 0.2.2 refused a deferred draw inside another (0.3.0 allows it), so modal layers are never
// deferred, and tree order is their z-order. Its backdrop is absolute at
// the window's origin and blocks what is beneath.
div()
    .size_full()
    .child(self.content(cx))
    .children(self.rename.render(window, cx))
```

Non-modal overlays (`Popover`, a `Select`'s menu) are rendered where their
trigger is and lift themselves above the window through `deferred`, a
dialog's body included. Close popovers before opening a dialog (Brindle's
one-overlay-at-a-time rule): a non-modal layer still open when a dialog opens
paints above its backdrop.

A view hosting a `Command` lists `command.focus_handle(cx)` in its stops,
turns `CommandEvent::Cancelled` into `DismissEvent`, and on `Confirmed`
closes (emits `DismissEvent`) before acting on the item. A host whose
closing has side effects in its owner reports it in an event of its own
instead and never emits `DismissEvent`, and the owner closes the slot:
Brindle's palette sends `PaletteEvent::Dismissed`, so the workspace's rules
for ended sessions and orphaned tabs always run.

## Gallery

```sh
cargo run -p brindle-ui --example gallery                     # opens on the first page
cargo run -p brindle-ui --example gallery -- --page button    # opens on a page, by its slug
cargo run -p brindle-ui --example gallery -- --check          # every page's checks, from inside the app
cargo run -p brindle-ui --example gallery -- --check --page button   # only that page's checks
```

Without the fontconfig development package, `-p brindle-ui` alone fails to
build: build with `cargo build --workspace --example gallery`, as CI does
(the workspace turns on the `dlopen` feature the app builds with) and
run `target/debug/examples/gallery` with the same arguments.

The gallery is one page per component behind a `Sidebar` (the `ui-sidebar`
component the settings tab uses), grouped as the reference's docs group
them: **Components** (alphabetical by title), **AI Elements** (in the order
of its docs index), and **Brindle** (the parts with no counterpart: icons,
the table, theme scopes). A group's label collapses it, the header's trigger
and the rail (or ctrl-shift-b) collapse the sidebar to icons, a narrow
window turns it into a sheet, and the inset's header holds the trigger and a
breadcrumb, `Group › Page`. Only the selected page is drawn, and the dark
switch is in the sidebar's footer. Each page shows one component in every
variant and size with the demo state its checks need: for example the
Dialog page has a dialog that refuses to be dismissed, the Popover page a
popover in each corner, the Tabs page its tab lists (a strip with closable,
reorderable triggers, a crowded list, the long title alone), the Response
page a response with every block kind beside a code block, and the Sidebar
page an interactive sidebar (its search input, group action, item actions,
badge, sub-menu, skeletons, a collapsible group, and the inset) with every
variant on both sides beside it.

Every component whose module's `Follows:` line names a docs page of its own
has a page of its own, with the component by itself in its variants, sizes
and states: Badge, Hover Card, Input Group, Message, Message Scroller,
Skeleton, Textarea and Trace among the components, Prompt Input and
Suggestion among the AI Elements, and Choice Preview (no docs page) under
Brindle. A demo may use more than one component: Conversation keeps the
whole composition of messages, suggestion and prompt input. `TextInput` has
no page, as the engine inside the Input frame; the Input page's Password row
shows its masked look. The module list in `ui/src/components/mod.rs` is read
by a unit test, which fails for a component no page shows, and for a module
that shares a page without being one of the listed parts of another
component (`menu`, `sidebar_menu`, `edge_bar`, `diff`, `scroll_bar` and
`shimmer`).

The code is `ui/examples/gallery/`:

- `catalogue.rs`: `Page`, `Group`, `catalogue()`, and each page's title, slug
  (what `--page` takes), docs URL and the component modules it shows.
- `nav.rs`: the sidebar layout, the `OpenPage` action a sidebar item
  dispatches, and the gallery's own ctrl-shift-b binding.
- `cli.rs`: the command line (`--check`, `--page NAME`). An unknown NAME
  prints the slugs, and an argument the gallery doesn't take names it; both
  exit with status 2.
- `main.rs` and `state.rs`: the `Gallery` view (its focus stops, render and
  the `--check` entry point) and the demo state every page keeps while the
  person is on another.
- `pages/<slug>.rs`: one module per page, with its section of the page, its
  demo state and its checks; `pages/body.rs` picks the selected page's body
  and its Tab stops.
- `check.rs` and `registry.rs`: the checker, and every check registered with
  its page.
- `x11.rs` (Linux): reads the gallery's own window from the X server, for the
  checks of what is drawn.

**A check names its page.** In `registry.rs` each check is a
`case!("check-name", Page, check_fn)`; the runner opens that page first, by
dispatching `OpenPage(page)` as a press on the page's sidebar item does,
then runs the check, which finds its controls drawn. Opening a page clears
the bounds the last one recorded, so a control a page doesn't draw fails its
check in a full run and under `--page` alike. A check that has to look at
another page opens it itself (`c.open_page(page)`). Check names are stable. Besides each page's own, `every-page-draws` opens every page in turn
and `sidebar-item-opens-its-page` chooses an item (by Enter and by a pointer
press) and reads the page it opened.

`--check` drives the scenarios of the `ui-components` spec (the Verify
clauses of the change's tasks 4.x and 5.1–5.7) and prints one `ok NAME`,
`FAIL NAME: why` or `SKIP NAME: why` line per check, exiting non-zero when
any failed, the app panicked or the run hung. Key presses go through gpui's
own key dispatch (`Window::dispatch_keystroke`); key releases and pointer
events are handed to the gallery's own window with `Window::dispatch_event`
(`PlatformInput`s, in this process: nothing is injected into the desktop),
on Linux and on Windows alike. A check of what is drawn (a focus ring, a
border, a corner) reads the window's pixels: `PrintWindow` on Windows, and
on Linux the X server's copy of the window (`x11.rs`, which opens libX11 at
run time), so on Linux run it on a private X server, where nothing covers
the window. With no X server to read (a Wayland session, no `DISPLAY`) those
checks skip with that reason, and fail instead when `BRINDLE_TEST_REQUIRE`
lists `gallery-pixels`, as CI's gallery step does, so nothing skips there.
Every wait is for frames the window draws (`Checker::tick`), or a condition
checked frame by frame (`Checker::until`), or the time a component's own
timer takes (a tooltip's delay, the typeahead's window); none is a pause that
a slow machine could outrun. Headless, under `scripts/with-xvfb`, no window
opens on the desktop:

```sh
scripts/with-xvfb target/debug/examples/gallery --check
BRINDLE_TEST_REQUIRE=gallery-pixels scripts/with-xvfb target/debug/examples/gallery --check   # as CI runs it
```

Without it the commands open a window on the desktop, so ask before running
them on a machine someone is using. The whole run takes one to one and a
half minutes in a debug build (a check opens its page unless the last one
left it open, and waits for two frames after every key and press; a few wait
on a component's own timer: a tooltip's delay, the typeahead's window, an
overlay's fade); CI runs it in the `test` job
([`docs/reference/ci.md`](../docs/reference/ci.md)).

The example's unit tests (the catalogue's and the navigation's) are not
`--check`: they open no window, and `cargo test --workspace` runs them
because `ui/Cargo.toml` marks the example `test = true`.

## Testing

```sh
cargo test -p brindle-ui                           # the pure parts: layers, focus cycle, placement, lists, menus, tab keys, styles, tokens, EditState
cargo clippy -p brindle-ui --all-targets           # the gallery included
```

Every decision is a pure function with unit tests; the GPUI glue around
them is thin. The text area and the AI elements also have `TestAppContext`
tests (gpui's `test-support`, a dev-dependency only), which drive keys,
clicks and input-method text through a headless window
(`test_support::app()`). gpui keeps a `debug_selector`'s last bounds from
frame to frame, so a test that something is no longer drawn records the
paint itself. GUI behaviour is checked by the gallery's `--check` (headless
under `scripts/with-xvfb`, in CI's `test` job), and by Brindle's end-to-end
suite as each surface adopts a component. The accessibility tree a component builds is tested from the
app crate (`cargo test -p brindle test_support::a11y`, "Accessibility"
above). Run alone, `brindle-ui`'s tests need
`RUST_FONTCONFIG_DLOPEN=on` on Linux (the workspace build sets it
through the app's `yeslogic-fontconfig-sys` feature).
