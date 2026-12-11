# Design

## Context

See proposal.md, "Why". The facts this design rests on:

- **gpui 0.3.0's measure.** `TextMeasure::measure` (`gpui-0.3.0/src/elements/text.rs` 648–708) computes a wrap width (only for `WhiteSpace::Normal`) and a truncation width (only with a `text_overflow`: the known width, else a definite available width, times the line clamp when there is one), and reuses the cached size only when both match exactly. Only the final layout's lines are kept for painting (`text.rs` ~774). Across frames, `reuse_measurement` hands over the previous frame's lines only when the text and its style are unchanged, and the size is still checked against the new widths. Upstream pins this with `text_measurement_depends_only_on_its_inputs` (`text.rs` 1381). gpui 0.2.2 returned the cached size for any measure without a wrap width, and didn't key on truncation at all (limits report, section 12: `~/.cache/claude-tasks/brindle/gpui-0-3/limits-report.md`).
- **`truncate()`** is `overflow_hidden().whitespace_nowrap().text_ellipsis()` (`styled.rs` 139). A nowrap text's min-content width is its whole width, so a truncated flex item needs `min_w_0()` (or a definite width) to shrink, as in CSS.
- **`trigger_label`** (`ui/src/components/tabs.rs` 798) is a `relative flex_1 min_w_0 overflow_hidden` box holding an invisible unwrapped copy of the text (which sizes the box) and, laid over it at `inset_0`, the same text as a one-line clamp with an ellipsis (`one_line_ellipsis`, 755). It does two jobs: it makes the cut happen at all under 0.2.2, and it makes a too-long label's box exactly as wide as the room, never a few pixels short (the cut text alone measures to the last whole glyph plus the ellipsis), so a tab trigger at its maximum width doesn't change width as its text does.
- **Its uses** (all in `brindle-ui`; the app names it only in a comment at `src/zone_view.rs` 1944):

  | Site | File | Sizing over `trigger_label`'s `flex_1` |
  | --- | --- | --- |
  | Dragged tab preview | `tabs.rs` 258 | none; the view is laid out at min-content under `max_w(TAB_DRAG_MAX_WIDTH)` |
  | Tab trigger title, card header title | `badge.rs` 165, 170 (`title_and_badge`, called from `tabs.rs` 602 and `card.rs` 117) | none without a badge; with one, `flex_basis(kept.min(whole)).max_w(whole)` |
  | A badge's label | `badge.rs` 110 | none, inside a `flex_shrink(BADGE_SHRINK) min_w_0 overflow_hidden` box |
  | Code block label | `code_block.rs` 317 | none, beside a `flex_none` lead and the copy button |
  | Attachment title | `attachment.rs` 156 | none |
  | Trace line title (tool rows, plans, steps) | `trace.rs` 224 | `flex_initial` |
  | Prompt input suggestion heading | `prompt_input.rs` 907 | none, inside a `w_full` row |
  | Suggestion label, hint, description | `prompt_input.rs` 927, 928, 930 | `flex_initial`, `flex_initial`, `min_w(rems(3.))` |

- **The same workaround without the name:** `Shimmer` (`shimmer.rs` 124–131) is `w_full min_w_0 overflow_hidden whitespace_normal line_clamp(1) text_ellipsis`, the clamp `one_line_ellipsis` uses.
- **Plain truncation already in use**, which cut nothing in a flex item under 0.2.2 and needs no edit now: `menu.rs` 645 and 648, `command.rs` 600, 648 and 650, `select.rs` 636 and 870, `combobox.rs` 444 (all `flex_1 min_w_0 truncate`, or `truncate` alone), `breadcrumb.rs` 88 and 92 and `marker.rs` 134 (a bare `min_w_0 truncate`; the marker's is the relayed line, `agent::view` 2425), and the struck trace title (`trace.rs` 214–223, `min_w_0 overflow_hidden whitespace_nowrap text_ellipsis`).
- **The wrapping pitfall's rule** is followed, with comments citing 0.2.2, at `code_block.rs` 311–315 and `input_group.rs` 217–219, and by `Message`'s other side, `PromptInput`'s reason and `Confirmation`'s stacked actions (`docs/code-map.md` 128).
- **Tests that pin the cases today:** `code_block.rs`'s `a_short_label_is_one_line_in_a_message` and `a_label_too_long_is_one_line_and_the_copy_button_stays_whole`; `trace.rs`'s `a_multi_line_title_is_one_line_high`; `tool.rs`'s `a_multi_line_title_keeps_the_line_one_line_high`; `prompt_input.rs`'s reason tests; `src/agent/view/tests.rs`'s `the_connecting_line_reads_across_a_split_zone`; the gallery's `--check` cases `message-parts-line-up`, `code-block-label-one-line`, `prompt-reason-wraps` and `text-paints-inside-its-box` (real fonts, `ui/examples/gallery.rs` 3953–3960); and the e2e case `agent-markdown-layout`.
- **gpui's test window can show it.** `VisualTestContext::debug_bounds(selector)` gives a laid-out element's bounds, `VisualTestContext::draw(origin, space, f)` lays an element out in given available space (min-content included), and a `StyledText`'s `layout()` handle (a `TextLayout`, an `Rc` that survives the frame) reads back the text actually shaped, ellipsis included (`TextLayout::text`, `bounds`, `line_layouts`). The test platform's `NoopTextSystem` advances every glyph 0.6 em, so widths are exact and predictable; kerning and real fonts are the gallery's to check.

## Goals / Non-Goals

**Goals:**

- A runnable proof, in the test layer that answers the question, that plain truncation cuts at the room given in every layout `trigger_label` and the pitfall rules covered, including across frames.
- No `trigger_label` and no one-line clamp used as a truncation workaround left in `brindle-ui`; the docs describe the layout rules as choices, not defences.
- Nothing a person sees changes: the same labels, cut at the same places with an end ellipsis, triggers at the same widths.

**Non-Goals:**

- Start or middle ellipses (decision 6).
- Touching the sites that already use plain truncation, beyond covering their pattern in the proof.
- `one_line` and `kept_title`: both stay as they are (gpui still breaks a line at every `\n` with `whitespace_nowrap`, and the kept title is a measure of its own).
- Changing which rows fill (`flex_1`) and which hug their text: each site keeps its sizing, only the workaround around it goes.

## Decisions

### 1. The proof is a `TestAppContext` module in `brindle-ui`, reading the shaped text

A new `#[cfg(test)] mod truncation_tests;` in `ui/src/lib.rs` (file `ui/src/truncation_tests.rs`) lays out, in a test window (`test_support::app()`, `add_window_view`, `VisualTestContext::draw` for min-content), the layouts below. Each label is a `StyledText` child under exactly the style chain its site will use, so the test can read back what was shaped through the `TextLayout` it keeps (`text()` ends with `…` or equals the whole text) as well as the box (`debug_bounds`). A `div`'s string child and a `StyledText` go through the same `TextLayout::measure`, so the chain, not the child type, is what is proved.

| Test | Layout (the site it stands for) | Asserts |
| --- | --- | --- |
| `a_truncated_label_beside_a_fixed_button_is_cut_at_the_room_left` | a 200px row: label `flex_1 min_w_0 truncate`, a `flex_none` 24px box (code block header, suggestion rows, select and menu rows) | label box ends where the box starts; shaped text ends `…` and is no wider than the label box; one line high |
| `a_truncated_label_that_fits_is_whole` | the same row with a short text | shaped text equals the text; no `…` |
| `a_label_is_cut_again_at_each_frames_width` | one view drawn at 600px, 160px, then 600px in successive frames | each frame's shaped text and box equal a fresh view's at that width |
| `a_label_with_a_basis_grows_to_its_whole_width_and_shrinks_before_its_basis_last` | `title_and_badge`'s chain (`flex_1 min_w_0 truncate flex_basis(kept) max_w(whole)`), a shrinkable badge box, then an `ml_auto` 24px action (card header, tab trigger with a badge) | wide: label whole, badge right after it; narrower: label cut first down to its basis, then the badge |
| `a_trigger_with_a_long_label_is_exactly_its_maximum_width` | a `min_w(80) max_w(240)` padded flex box holding the label `flex_1 min_w_0 truncate`, in a 600px row (tab trigger) | trigger width is exactly 240px, for two different too-long texts; text ends `…` |
| `a_view_laid_out_at_min_content_shows_its_label_on_one_line_up_to_its_maximum` | `VisualTestContext::draw` with `AvailableSpace::MinContent` of a `max_w(240)` box around the label (`DraggedTab`) | one line; width is the whole text's when shorter than 240px, else 240px with the text cut |
| `a_bare_min_w_0_label_hugs_its_text_and_is_cut_when_short_of_room` | a row: label `min_w_0 truncate` (no grow), then a 24px box (`Marker::truncate`, breadcrumb items) | short text: box as wide as the text; long text: cut at the room left |
| `a_wrapping_text_with_a_bare_min_w_0_wraps_at_its_rows_width` | the code block header's shape inside a `Message` in a 600px column (`items_start`): a lead, a `min_w_0 whitespace_normal` text (no grow), the copy button; then the same at 240px in the next frame | `rust` one line, as wide as its text (0px and one letter a line was the 0.2.2 failure); a long text wraps at the row's width, no line a single letter; the 240px frame matches a fresh draw |
| `a_shimmer_is_one_line_cut_at_its_width` | `Shimmer` with `truncate` in a 160px box | one line high, within the box |

Alternatives: an e2e case (pixels from the launched app) answers a question a test window can already answer, against `testing R1` and `R13`; the gallery alone opens a window (`testing R5`) and checks real fonts, which is a complement (decision 5), not the proof; a unit test of `TextMeasure` is gpui's, and upstream has it. Bounds alone can't tell a cut text from one clipped by `overflow_hidden`, which is why the proof reads the shaped text.

### 2. Each site writes plain truncation inline; `trigger_label` is removed

Every former `trigger_label(text)` becomes `div().min_w_0().truncate().child(one_line(text))` plus the site's sizing (`flex_1`, `flex_initial`, the basis and maximum, `min_w(rems(3.))`), so what used to be overridden on `trigger_label`'s `flex_1` is now written once and read as is. `brindle_ui::trigger_label` and the private `one_line_ellipsis` are deleted, and `mod.rs`'s export list drops the name. `one_line` stays public.

Alternatives: keep `trigger_label` with a plain-truncation body (keeps a name whose reason is gone and that says "trigger" at eight non-trigger sites, and keeps a `flex_1` that half the sites override); a new crate-private `label(text)` helper (saves four calls a site, but hides each site's sizing again, which is what the pitfall notes kept tripping over). The app is unaffected: it names `trigger_label` only in a comment. **BREAKING** for the crate's API only; `brindle-ui` has no other consumer.

### 3. The tab trigger's exact width is the one place the test may keep a copy

The invisible copy's second job (decision context) is the one plain truncation might not do: if a flex item's final measure isn't given its shrunk width as a known dimension, the cut text's own width (a few pixels short) could set the trigger's. The proof's `a_trigger_with_a_long_label_is_exactly_its_maximum_width` and the gallery check in decision 5 decide it:

- **Both pass** (expected: Taffy measures a shrunk flex item again at its final width, which `measure` takes as the known width and returns as the box): the tab trigger and the dragged tab use plain truncation like every other site.
- **Either fails:** `tabs.rs` keeps a private `label_at_room(text)` for those two sites only: plain truncation over an invisible `whitespace_nowrap` copy (no line clamp), documented in `ui/README.md`'s Tabs entry as a constraint naming the failing test. Every other site still moves.

Alternative: keep the copy on the tab trigger without testing (keeps a workaround the change exists to retire, on a guess).

### 4. Pitfall notes become style notes only where a proof test passes

`ui/README.md`'s "Notes for component authors" and `docs/code-map.md` lines 127–128 are rewritten from the proof's results:

- "Ellipsis pitfall" goes; in its place, one note: a one-line label that must give way in a flex row is `min_w_0().truncate()` over `one_line(text)`, with `flex_1()` to fill the row or without it to hug the text.
- "Wrapping text pitfall" becomes a choice: `flex_1().min_w_0()` fills the row; a bare `min_w_0()` hugs the text and shrinks when short of room; `w_full()` in an `items_start` column fills it. Each is named as safe by the proof test that shows it.
- If a proof test fails, its pitfall paragraph stays, rewritten to say it still holds in gpui 0.3.0 and naming the failing test; the code at the sites it covers keeps its rule. Nothing in the docs then claims what no test shows.

The rule-following code (`code_block.rs`, `input_group.rs`, `Message`, `PromptInput`'s reason, `Confirmation`) keeps its sizing: `flex_1().min_w_0()` and `w_full()` are the right style for those rows either way. Only the comments citing gpui 0.2.2 are reworded to give the style reason.

Alternative: switch those sites to a bare `min_w_0()` to prove the point in production (a visible change for no gain; the proof test is the evidence).

### 5. Real fonts: the existing gallery checks, and one new one

The `NoopTextSystem` has no kerning, and gpui's truncation sums per-character advances (it skips the cut when the shaped text fits, `text.rs` 690–703), so the last pixels are a real-font question. The gallery's `--check` (run headless under `scripts/with-xvfb`, `testing R5`) reruns `message-parts-line-up`, `code-block-label-one-line`, `prompt-reason-wraps` and `text-paints-inside-its-box` unchanged, and gains `tab-trigger-long-label-at-maximum-width`: the gallery's long-title trigger, alone in a list of its own inside `recorded(..)`, measures exactly the maximum width plus the list's padding (within the checks' `HALF`). The e2e case `agent-markdown-layout` and `cargo test -p brindle agent::view` rerun unchanged.

### 6. No start or middle ellipsis in this change

gpui 0.3.0's `text_ellipsis_start` and `text_ellipsis_middle` would suit labels whose end matters: a file attachment's title (its extension), a tool row whose title is a path, a terminal title ending in the working directory, the sessions palette's paths. But the pinned reference has none: shadcn/ui cuts with Tailwind's `truncate` (end only, CSS has no middle form), and no spec asks for another position. Using either would be a gap to approve and a Brindle addition (`design R3`, `R8`). It is listed as a follow-up for a proposal-only change (Open Questions).

### 7. Overlap with `ui-accessibility`

`ui-accessibility` (merging now) adds roles, names and actions to the same components (`tabs.rs`, `card.rs`, `badge.rs`, `trace.rs`, `attachment.rs`, `code_block.rs`, `prompt_input.rs`). It names a tab, a card or an attachment from the label string the component holds, not from text nodes, and Brindle's text elements carry no ids, so the invisible copy never reached its tree and removing it changes nothing there. The two touch different lines of the same files; the tasks here name no item that change adds, so either lands first and the other rebases with textual conflicts only.

### Layers

All of it is `brindle-ui` rendering code (`RenderOnce` components and their style chains), the shell side of `fcis`. No decision moves: `one_line` and `kept_title` stay pure with their unit tests (`fcis R1`, `R8`). No crate reference, dependency, closed enum, wire message, config key or state file changes (`ports R3`; `process R4`–`R6` don't apply). There is no new failure path. The app's only edit is a comment in `src/zone_view.rs`. Rules relied on: `testing R1`, `R5`, `R13` (where the proof lives), `design R1`, `R2`, `R4` (no difference added, one possible constraint in decision 3).

### Design system

Nothing a person sees is meant to change. Each part keeps its counterpart and its existing listed differences; the only possible new entry is decision 3's constraint.

| Part | Follows | Difference |
| --- | --- | --- |
| Tab trigger label, dragged tab | Tabs, https://ui.shadcn.com/docs/components/tabs | existing listed addition (shrinks between a minimum and maximum, label cut); constraint only if decision 3's fallback is taken (gpui measure fact, named test) |
| Card header title | Card, https://ui.shadcn.com/docs/components/card | existing listed difference (title on one line with an ellipsis); none new |
| Badge label | Badge, https://ui.shadcn.com/docs/components/badge | existing listed addition (cut with an ellipsis); none new |
| Code block label | Code Block, https://ui.shadcn.com/docs/components/code-block | existing listed difference (label on one line, cut with an ellipsis); none new |
| Attachment title | Attachment, https://ui.shadcn.com/docs/components/attachment | none new |
| Trace line and tool row title | Trace, https://ui.shadcn.com/docs/components/trace; Tool, https://ui.shadcn.com/docs/ai-elements/radix/tool | none new |
| Prompt input suggestions | Prompt Input, https://ui.shadcn.com/docs/ai-elements/radix/prompt-input | none new |
| Shimmer | AI Elements `shimmer` utility, https://ui.shadcn.com/docs/ai-elements | none new |

## Risks / Trade-offs

- [A site's look shifts by a pixel or two: the invisible copy made a cut label's box the full room, plain truncation's box is the room too only if Taffy measures it at its final width] → the proof asserts box widths, decision 3 keeps a copy where the test says it's needed, and the gallery checks real fonts.
- [A label holding `\n` grows tall again if a site forgets `one_line`] → every former site keeps `one_line`; `trace.rs`'s and `tool.rs`'s multi-line title tests, and a new one per suggestion row and attachment title in their files, pin it.
- [The noop text system hides a kerning case where a label that fits is cut] → gpui skips the cut when the shaped text fits; the gallery's real-font checks cover the labels that matter.
- [`ui-accessibility` lands first and moves lines in the same files] → textual rebase only (decision 7).
- [A proof test fails] → that part of the workaround stays, documented as still needed in 0.3.0 with the test's name; the change still lands the parts that pass.

## Migration Plan

None: an internal refactor of one crate with no state, config or wire format. Rollback is a revert of the change's commits.

## Open Questions

1. **Start and middle ellipses as a follow-up.** *Decided 2026-12-11: as recommended.* Recommendation: once this lands, add a proposal-only change, `ui-ellipsis-position`, proposing `text_ellipsis_middle` for attachment titles and `text_ellipsis_start` for path-like labels (tool rows titled by a path, the sessions palette's directories), as a gap for the user to approve under `design R3` and a Brindle addition (`R8`). It changes nothing here.
2. **Removing `brindle_ui::trigger_label` outright.** *Decided 2026-12-11: remove it, as recommended.* Recommendation: remove it (decision 2). The crate has no consumer outside this repository, and the app names it only in a comment. A deprecated alias would keep the workaround's name in the API for no reader.
