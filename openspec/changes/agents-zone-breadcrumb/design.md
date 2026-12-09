# Design

## Context

`agents-directory-picker` decision 16 gave the zone its directory as an `InputGroupText` at the end of the prompt input's `block-end` addon, before the Context trigger: `place_of` (`src/agent/view.rs`) builds a `PromptPlace { text, full }` from `directory_label` (`src/agent/directory.rs`, pure, unit-tested), and `refresh` hands it to `PromptInput::set_place`. That decision rejected the zone header (the workspace's, shown only when a tab has two or more zones) and the tab title (the session title's). This change keeps both rejections: the new row is the agent zone's own, drawn by `AgentView` in every tab.

`AgentView::render` lays the zone out as a `ChatSurface` with one `FocusScope` column: the banner and notes (`ChatInset::Notice`), the conversation (`flex_1`), then the dock (`ChatInset::Dock`: plans, alert, login, suggestion, the prompt input). The sheet sits over the whole zone.

`agents-air-background-work` (proposal stage) decided, with the user on 2026-12-06, that opening a subagent replaces the conversation and that a shadcn Breadcrumb above it says which one is shown (`Main › code-reviewer`), its first item leading back, shown only when the session has a child; a Model Selector-style dropdown of children sits beside it.

## Goals / Non-Goals

**Goals:**
- The directory at the zone's top left, as the first item of a Breadcrumb, always shown.
- A `brindle-ui` Breadcrumb complete enough (link, separator, ellipsis) that the subagent trail adds items, not parts.
- A header row that leaves its end free for the background-work dropdown.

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
- Item: `inline-flex items-center gap-1.5`, built by the owner as `BreadcrumbItem::page(text)` or `BreadcrumbItem::link(text, on_press)`.
- Link: muted, `hover:text-foreground`; a press asks the owner (`on_press`) and takes no focus.
- Page: `text-foreground font-normal`.
- Separator: `chevron-right` at `size-3.5`, drawn between items by the component (shadcn has the owner place `BreadcrumbSeparator`; here the list puts one between each pair, which is what every shadcn example does).
- Ellipsis: `more-horizontal` at `size-4` in a `size-5` box, as an item kind (`BreadcrumbItem::Ellipsis`), for depth.

The item is a closed enum (`Page`, `Link`, `Ellipsis`) holding only the reference's parts (`design R8`). A tooltip is composed by the owner around an item (shadcn Tooltip), as the place's is today. The model is plain data, so the component is a `RenderOnce` with no state; its tests are a gallery entry and a GPUI test-window test of the debug selectors (`breadcrumb-item-N`, `breadcrumb-separator-N`).

### 3. A header row at the zone's top (gap G23)

A new `ChatInset::Header` (`px-3 pt-2`, the notice inset's padding), the first child of the zone's column, `flex items-center justify-between min-w-0`: the Breadcrumb at its start, its end empty (reserved for the background-work dropdown). It doesn't scroll: it is outside the scroller like the banner. No border, no background, no height of its own beyond the text.

shadcn has no counterpart for a header row inside a chat surface; AI Elements' Conversation has none either. This is gap **G23**, proposed here and **not built until the user approves it** (`design R3`). The proposal: the row is nothing but Notice's padding around a Breadcrumb, so it introduces no visual part of its own.

*Rejected:* the Breadcrumb inside `ChatInset::Notice` with no new inset: the banner and notes are alerts that come and go; a header that is always there is its own slot, and the background-work dropdown needs the row's end. *Rejected:* an `Item`-style header with a bottom border (a page header): no reference, and the zone header already draws a line in multi-zone tabs.

### 4. The prompt input loses its place

`PromptInput`'s `place` field, `Place` (`PromptPlace`), `set_place` and `place()` go: nothing else uses them, and keeping an unused part invites drift. The `block-end` addon goes back to the reason's space and the Context trigger. `place_of` becomes `crumb_root_of(agent) -> Option<(SharedString, SharedString)>` (label and full path) and the view holds the value it last drew, refreshed in `refresh` as the place was.

### 5. Layers

- Pure: `directory_label` is unchanged (`fcis R1`); `crumb_root_of` only reads the agent and calls it, as `place_of` does.
- `brindle-ui`: `Breadcrumb` takes text, an optional press callback, nothing of agents or paths (`ports R2`).
- Shell: `AgentView` composes `ChatInset::Header` + `Breadcrumb` and sets no styling (`design R5`).
- No wire, config or state file change, so `process R4`–`R6` and `R1`–`R3` don't apply; the terminal server is untouched.

### Design system

| Part | Follows | Difference | Kind |
|---|---|---|---|
| The directory crumb | Breadcrumb, `BreadcrumbPage` — https://ui.shadcn.com/docs/components/breadcrumb | none | — |
| Its tooltip (full path) | Tooltip — https://ui.shadcn.com/docs/components/tooltip | none | — |
| Breadcrumb list | `BreadcrumbList` | `gap-1.5` at every width: `sm:` is a viewport breakpoint and the zone isn't a viewport (gpui has no media queries) | constraint |
| Separators | `BreadcrumbSeparator` | placed by the list between items rather than by the owner | constraint (the component composes children; one rule, no owner mistakes) — the drawn result is the reference's |
| Link, ellipsis (built, unused here) | `BreadcrumbLink`, `BreadcrumbEllipsis` | a press asks the owner and takes no focus (no `href` in an app) | constraint |
| Header row | none | a row with Notice's padding at the zone's top | **gap to approve (G23)** |

## Risks / Trade-offs

- [A very narrow zone] → the list wraps as the reference does, and the label is already capped at 40 characters; the conversation loses one text line of height.
- [The directory leaves the user's eye line while typing] → it was muted text at the far end of the bottom row; the top left is where a reader looks for "where".
- [G23 is refused] → the fallback is the Breadcrumb as the first child of `ChatInset::Notice` with no reserved end, which changes task 3.1 only.

## Migration Plan

None: no saved state, key or wire message changes. Rollback is a revert.
