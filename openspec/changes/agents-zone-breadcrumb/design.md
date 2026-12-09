# Design

## Context

`agents-directory-picker` decision 16 gave the zone its directory as an `InputGroupText` at the end of the prompt input's `block-end` addon, before the Context trigger: `place_of` (`src/agent/view.rs`) builds a `PromptPlace { text, full }` from `directory_label` (`src/agent/directory.rs`, pure, unit-tested), and `refresh` hands it to `PromptInput::set_place`. That decision rejected the zone header (the workspace's, shown only when a tab has two or more zones) and the tab title (the session title's). This change keeps both rejections: the new row is the agent zone's own, drawn by `AgentView` in every tab.

The user first asked for the directory at the zone's top left; after the first draft (a header row there) they chose, on 2026-12-08, a slot in the dock directly above the prompt input, to keep this context near the prompt (decision 3).

`AgentView::render` lays the zone out as a `ChatSurface` with one `FocusScope` column: the banner and notes (`ChatInset::Notice`), the conversation (`flex_1`), then the dock (`ChatInset::Dock`: plans, alert, login, suggestion, the prompt input). The sheet sits over the whole zone.

`agents-air-background-work` (proposal stage) decided, with the user on 2026-12-06, that opening a subagent replaces the conversation and that a shadcn Breadcrumb above it says which one is shown (`Main › code-reviewer`), its first item leading back, shown only when the session has a child; a Model Selector-style dropdown of children sits beside it.

## Goals / Non-Goals

**Goals:**
- The directory directly above the prompt input, as the first item of a Breadcrumb, always shown.
- A `brindle-ui` Breadcrumb complete enough (link, separator, ellipsis) that the subagent trail adds items, not parts.
- A dock row that leaves its end free for the background-work dropdown.

**Non-Goals:**
- Any crumb after the directory, the children dropdown, Back to Main, or a pressable root: `agents-air-background-work`.
- Choosing another directory from the crumb (decision 16's deferred "change directory" press).
- Changing the label's text rules (`directory_label`) or the dump's `cwd="…"`.

## Decisions

### 1. The root crumb is the directory, and it replaces `Main`

The trail's first item names where the session works, not "Main": the directory is what tells two zones apart, and a subagent works in the same session. When `agents-air-background-work` lands, the root turns from the current page into a link (back to the main conversation), exactly as shadcn's breadcrumb turns an earlier page into `BreadcrumbLink`. That proposal's "shows only when the session has a child" no longer holds: the row always shows, and grows. This change edits that proposal's bullet to say so, so its design starts from here.

*Rejected:* `Main` as the root and the directory after it: the directory isn't a child of the conversation. *Rejected:* keeping the label in the prompt input and starting the trail later: the user asked for the move now, and one place for "where am I" is the point.

### 2. A `Breadcrumb` component in `brindle-ui`

`ui/src/components/breadcrumb.rs`, `//! Follows: https://ui.shadcn.com/docs/components/breadcrumb`, from `apps/v4/registry/bases/radix/ui/breadcrumb.tsx` and the Vega style at the pin:

- `Breadcrumb` (the `nav`): holds a list; no styling of its own.
- List: `flex flex-wrap items-center wrap-break-word text-muted-foreground gap-1.5 text-sm` (`sm:gap-2.5` is a viewport breakpoint; the zone is not a viewport, so `gap-1.5` is the one used: a constraint, see the table).
- Item: `inline-flex items-center gap-1.5`, its text `min-w-0 truncate` (a deviation, below), built by the owner as `BreadcrumbItem::page(text)` or `BreadcrumbItem::link(text, on_press)`.
- Link: muted, `hover:text-foreground`; a press asks the owner (`on_press`) and takes no focus.
- Page: `text-foreground font-normal`.
- Separator: `chevron-right` at `size-3.5`, drawn between items by the component (shadcn has the owner place `BreadcrumbSeparator`; here the list puts one between each pair, which is what every shadcn example does).
- Ellipsis: `more-horizontal` at `size-4` in a `size-5` box, as an item kind (`BreadcrumbItem::Ellipsis`), for depth.

*An item's text truncates (user, 2026-12-09).* The reference's `wrap-break-word` lets one item's text wrap. In GPUI that needs the text's box at `min-w-0`, and such an item is measured at no width in some hosts (the gallery's fixed column in a flex row; Taffy's intrinsic pass hands the text a definite width of 0): GPUI's text element keeps one layout, the last measured, and reuses it when a later pass asks for its content size, so the box is right and the text inside is painted a letter a line. Text that doesn't wrap has no wrap width and one layout, so each item's text is one line ending in an ellipsis when its line is too short; the list still wraps whole items onto lines. The user chose this over the wrapping text. *Rejected:* patching GPUI's text cache: the project doesn't patch GPUI.

The item is a closed enum (`Page`, `Link`, `Ellipsis`) holding only the reference's parts (`design R8`). A tooltip is composed by the owner around an item (shadcn Tooltip), as the place's is today. The model is plain data, so the component is a `RenderOnce` with no state; its tests are a gallery entry and a GPUI test-window test of the debug selectors (`breadcrumb-item-N`, `breadcrumb-separator-N`).

### 3. A row in the dock, directly above the prompt input (gap G23, approved)

The dock (`ChatInset::Dock`: `flex-none flex-col gap-2 px-3 pt-1 pb-3`) gains one child, always present, between the suggestion and the prompt input's drop frame: a row `flex items-center justify-between min-w-0` holding the Breadcrumb at its start, its end empty (reserved for the background-work dropdown). It takes the dock's padding and gap and sets none of its own (`design R5`: only layout), so no new `ChatInset` is needed. The dock order becomes plans, alert, login, suggestion, breadcrumb, prompt input.

shadcn has no counterpart for a row in a chat dock above the prompt input; AI Elements' Prompt Input has no slot above its group. This is gap **G23**, which the user approved on 2026-12-08: a row with nothing of its own but the dock's spacing around a Breadcrumb.

**Scrolling and height.** The dock is `flex-none` under the conversation's `flex-1 min-h-0` column, so the row's line is taken from the conversation's height. It is present from the first frame, and a narrow zone truncates the crumb on its one line, so its height doesn't change today. When it does (later, crumbs added and wrapped onto a second line), the message scroller's own rules hold: following its end, it lays out from the bottom and keeps the end in view; scrolled away, it keeps its top item and offset (`message_scroller.rs` rules 1–4). No new code; a view test pins it (spec "The breadcrumb keeps the conversation's end in view").

**Narrow zones.** The crumb's text truncates with an ellipsis on its one line (decision 2's deviation, user 2026-12-09), the full path still in its tooltip. The row's `min-w-0` lets the label shrink inside it rather than widen the dock. The tooltip is the Tooltip component's, which places itself inside the window.

*Rejected (user, 2026-12-08):* a header row at the zone's top, above the banner (this change's first draft): far from where the user reads while typing. *Rejected:* the workspace's zone header, as decision 16 of `agents-directory-picker` did: it shows only in tabs of two or more zones. *Rejected:* the crumb inside the prompt input's `block-start` addon: that addon is the reason's and the attachments' (decision 15 of `agents-fast-start`), and the trail is the zone's, not the draft's; it would also move with the input group's focus ring. *Rejected:* staying in the `block-end` addon: it competes with the reason and the Context trigger for width, which is what the user asked to leave.

### 4. The prompt input loses its place

`PromptInput`'s `place` field, `Place` (`PromptPlace`), `set_place` and `place()` go: nothing else uses them, and keeping an unused part invites drift. The `block-end` addon goes back to the reason's space and the Context trigger. `place_of` becomes `crumb_root_of(agent) -> Option<(SharedString, SharedString)>` (label and full path) and the view holds the value it last drew, refreshed in `refresh` as the place was.

### 5. Layers

- Pure: `directory_label` is unchanged (`fcis R1`); `crumb_root_of` only reads the agent and calls it, as `place_of` does.
- `brindle-ui`: `Breadcrumb` takes text, an optional press callback, nothing of agents or paths (`ports R2`).
- Shell: `AgentView` composes the dock row and the `Breadcrumb`, and sets no styling (`design R5`).
- No wire, config or state file change, so `process R4`–`R6` and `R1`–`R3` don't apply; the terminal server is untouched.

### Design system

| Part | Follows | Difference | Kind |
|---|---|---|---|
| The directory crumb | Breadcrumb, `BreadcrumbPage` — https://ui.shadcn.com/docs/components/breadcrumb | none | — |
| Its tooltip (full path) | Tooltip — https://ui.shadcn.com/docs/components/tooltip | none | — |
| Breadcrumb list | `BreadcrumbList` | `gap-1.5` at every width: `sm:` is a viewport breakpoint and the zone isn't a viewport (gpui has no media queries) | constraint |
| Separators | `BreadcrumbSeparator` | placed by the list between items rather than by the owner | constraint (the component composes children; one rule, no owner mistakes) — the drawn result is the reference's |
| Link, ellipsis (built, unused here) | `BreadcrumbLink`, `BreadcrumbEllipsis` | a press asks the owner and takes no focus (no `href` in an app) | constraint |
| Dock row above the prompt input | none | a row in the dock, the dock's spacing only, the trail at its start and its end reserved | approved gap (G23, user, 2026-12-08) |

## Risks / Trade-offs

- [The conversation loses a line of height to the row] → one `text-sm` line plus the dock's `gap-2`; the place's addon line it replaces didn't grow the input, so this is a net loss of about one line, accepted for the trail's room.
- [A very narrow zone hides the end of the directory's label] → the label ends in an ellipsis, and the tooltip carries the full path; the row stays one line, so the conversation keeps its height.
- [The row sits between the suggestion and the input it fills] → the suggestion is still adjacent to the dock's input block, one row up; the user chose this order.

## Migration Plan

None: no saved state, key or wire message changes. Rollback is a revert.
