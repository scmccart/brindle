# Proposal

## Why

gpui 0.2.2's text measure kept a text's first size for any later measure without a wrap width, so `truncate()` and `text_ellipsis` on a flex item cut nothing, and a bare `min_w_0()` text could wrap at a narrower width measured earlier in the same layout. Brindle worked around both: `trigger_label` (a one-line clamp laid over an invisible unwrapped copy) for every one-line label that must give way in a flex row, and layout rules (`flex_1().min_w_0()`, `w_full()`) written up as the "Ellipsis pitfall" and the "Wrapping text pitfall". gpui 0.3.0, adopted in `gpui-0-3` (PR #227), keys its measure cache on the exact wrap width and truncation width (`gpui-0.3.0/src/elements/text.rs` 648–708, pinned upstream by `text_measurement_depends_only_on_its_inputs`). The workarounds can go once a test shows plain truncation cuts in Brindle's real layouts; until then the docs say "the workaround stays until a layout test shows it can go".

## What Changes

- **A layout proof first.** `TestAppContext` window tests in `brindle-ui` reproduce each layout the workarounds were written for: a label beside a fixed button, a label with a flex basis and a maximum width (a title before a badge), a trigger growing to its maximum width, a row narrowed in the next frame, a view laid out at its min-content size (the dragged tab's preview), and a wrapping text with a bare `min_w_0()` and an automatic basis. They show that plain truncation cuts, with an ellipsis, at the width the row gives.
- **`trigger_label` goes.** Each of its uses becomes plain truncation (`min_w_0().truncate()`, with the site's own flex sizing) over `one_line(text)`: tab triggers and the dragged tab's preview (`tabs.rs`), card header and tab titles beside a badge (`badge.rs`'s `title_and_badge`) and a badge's own label, code block labels, attachment titles, trace and tool row titles, and the prompt input's suggestion rows. The shimmer's one-line clamp becomes plain truncation too. **BREAKING** (crate API only): `brindle_ui::trigger_label` is removed; the app names it nowhere but in a comment. `one_line` stays: gpui still breaks a line at every `\n` whatever the white-space setting.
- **One fallback, decided by the test.** If plain truncation can't hold a tab trigger at exactly its maximum width (the reason the invisible copy existed), the tab trigger and the dragged tab keep a private sizing copy under plain truncation, written up as a constraint; every other site still moves.
- **The pitfall notes become style notes.** `ui/README.md`'s "Notes for component authors" and its Tabs, Card and Code Block entries, and `docs/code-map.md`'s two pitfall entries, drop the workaround. `flex_1().min_w_0()` (fill the row) and a bare `min_w_0()` (hug the text, shrink when short of room) are stated as the choice they now are, for each case the test shows is safe; any case the test shows is still unsafe keeps its rule, with the test named.
- **No change in what a person sees.** Every label keeps an end ellipsis. Start and middle ellipses (`text_ellipsis_start`, `text_ellipsis_middle`, new in gpui 0.3.0) have no counterpart in the pinned shadcn/ui reference or in any spec, so they are not used here; design.md lists the labels that might want them (file names, paths) as a follow-up.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `ui-components`: "Text wraps at its container's width" extends its "whatever was measured before" guarantee to one-line labels: a label cuts at the width it is given, whatever it measured before in the frame or the width its row had in the frame before. A new requirement, "Tab trigger label at the maximum width", pins what `trigger_label`'s hidden copy guaranteed: a trigger whose label is too long is exactly its maximum width, the label cut with an ellipsis, whatever the text.

## Impact

- `brindle-ui`: `ui/src/components/{tabs,badge,card,code_block,attachment,trace,prompt_input,shimmer,mod}.rs`; the gallery (`ui/examples/gallery.rs`) gains one check; layout tests in those files and a new `#[cfg(test)]` module, `ui/src/truncation_tests.rs`.
- The app: a comment in `src/zone_view.rs`; no behaviour change. The existing checks rerun unchanged: `agent::view`'s `the_connecting_line_reads_across_a_split_zone`, the gallery's `message-parts-line-up`, `code-block-label-one-line` and `prompt-reason-wraps`, and the e2e case `agent-markdown-layout`.
- Docs: `ui/README.md`, `docs/code-map.md`.
- No dependency, wire, config or state-file change. No new crate reference (`ports R3`).
- Overlap: `ui-accessibility` edits the same component files (roles and names, not layout); the two changes are independent and either can land first.
