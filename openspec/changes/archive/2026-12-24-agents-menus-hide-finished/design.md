# Design

## Context

- `conversation_menu` and `tasks_menu` (`src/agent/model/background.rs`) are pure and list every row. `AgentView::refresh_background` gives each `DropdownMenu` its entries on every sync, and an open menu keeps the entries it opened with (`DropdownMenu::set_entries`), so a row that ends or starts while a menu is open changes nothing in it.
- A choice closes the menu (`forward_selection`), then the view acts on the key (`choose_background`).

## Goals / Non-Goals

**Goals:** the approved mockup; the toggle keeping the menu open, highlighted, and in view.

**Non-Goals:** following the model while a menu is open; a remembered fold; a setting.

## Decisions

### 1. What is hidden

A pure `Finished` (`Hidden`, `Shown`) is an argument of both menu functions; the view's default is `Hidden`.

**Conversation menu** (`conversation_menu(children, shown, main_waits, waiting, finished)`). A subagent row is *kept* when it is not ended, is the conversation on screen, or is in `waiting` (a request of its own waits); and a row is shown when it or any row under it is kept. So an ended parent with a live child stays, and so does one above the conversation on screen: without it, that conversation would sit indented under nothing. The rest, every kind of end alike, is hidden. N is the number hidden. `Subagents` is drawn only with a row under it; `Main conversation` always is.

**Tasks menu** (`tasks_menu(children, tasks, finished)`). A task is hidden when its state is not live (`TaskState::is_live`: completed, failed, stopped, lost). Tasks have no approval state. A heading with every task hidden is hidden, separators with it. With nothing live the menu is the toggle row alone.

**The toggle** is the last row after a `MenuEntry::Separator`: `Show N finished` (key `finished:show`) while folded and N > 0, `Hide finished` (key `finished:hide`) while expanded and folding would hide something, none otherwise. A menu with no other row has no separator before it. N counts rows, not headings.

### 2. Choosing it keeps the menu open

`brindle-ui` follows shadcn's `DropdownMenuItem` with `onSelect={(e) => e.preventDefault()}`: `MenuItem::keeps_open(true)`. A choice of such an item emits `MenuEvent::Selected` as any other, and the opener doesn't close the menu or move focus (`forward_selection` reads the flag from the entries the menu holds). Gap G47 (`ui/README.md`) names the addition, since the reference has it as an event handler and Brindle as a field.

The owner replaces the open menu's entries with `Menu::replace_entries(entries, highlight, cx)`. The highlight is given by key, never by index (`types R3`), so it survives a change of row count. Typeahead starts over.

`BackgroundChoice::Finished(Finished)` names the toggle: choosing `finished:show` makes `Finished::Shown`, `finished:hide` makes `Hidden`. The view rebuilds the same menu's entries from the model with that argument, and gives `replace_entries` the other toggle's key. It holds no flag: "every opening starts folded" holds because `refresh_background` only ever sets folded entries, and an expanded list lives in the open `Menu` alone.

### 3. Focus, highlight, scroll, place

- **Focus** stays in the menu: nothing closes, so nothing returns focus to the button. Escape or an outside press closes as before and returns it.
- **Highlight:** the toggle row stays highlighted, now `Hide finished` (or back), so enter or space again folds. The pointer still moves the highlight, and a click chooses the row under it as drawn then.
- **Scroll:** the menu scrolls to the highlighted row after the rebuild, so the toggle, the last row, stays in view whichever way the height changed. A long expanded list scrolls inside its height cap (`MenuAnchor::max_height`), as any long menu does.
- **Place:** the menu is placed below the trigger and flips above when it fits better there, each frame. The dock line sits just above the input, near the window's bottom, so the menu normally opens above and grows upward, the toggle (the last row) staying where it was under the pointer. Opened low in a tall window, it grows downward, and flips above only when it no longer fits below and more room is above. No code of ours moves the menu.

### 4. Typing, screen readers

- **Typing** is the menu's typeahead over item labels: `s` finds `Show N finished` as it finds any label, and `h` finds `Hide finished`. Nothing new.
- **Screen readers:** the toggle is a menu item named by its label, `Show 6 finished` and then `Hide finished`; its set position counts it among the items (`item_positions`). It is the active descendant after the choice, so the new name is read. No state word is added.

### 5. Rows that end or start while the menu is open

An open menu keeps its entries, so no row moves or vanishes under the pointer. The only rebuild is the toggle's, from the model as it is then: expanding shows every row there is, and folding hides the ended ones, rows that ended meanwhile among them. That is the person's own choice, made with the pointer on the toggle row, not on another.

## Layer map

- **Pure:** `Finished`, `BackgroundChoice::Finished`, the two menu functions and the toggle row, in `model/background.rs`; the keep-open lookup (`keeps_open(entries, key)`) and `MenuNav` with a highlight by key, in `brindle-ui`'s `menu.rs`.
- **Shell:** `Menu::replace_entries`, the opener's `forward_selection`, and `AgentView::choose_background`, which gather, call, and apply.

## Design system

| Part | Follows | Difference |
| --- | --- | --- |
| The toggle row | shadcn `DropdownMenuItem` with a prevented `onSelect`: https://ui.shadcn.com/docs/components/dropdown-menu | `MenuItem::keeps_open`, a field in place of an event handler (approved gap G47, 2026-12-24) |
| The separator over it | shadcn `DropdownMenuSeparator` | none |

## Risks / Trade-offs

- [Holding enter on the toggle folds and expands it at the key's repeat rate] → the menu's confirm action carries no repeat flag; accepted, as a held enter on any menu item chooses it again.
- [An expanded menu is built from the model as it is, so its states may be newer than the rows around them] → each row is drawn whole; accepted (decision 5).

## Migration Plan

None: no config, wire, or state.
