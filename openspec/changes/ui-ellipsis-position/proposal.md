# Proposal

**Depends on:** `ui-truncate-labels` (every one-line label cut with plain truncation), implemented and archived.
**Next:** nothing depends on it.

**Status: proposal stage.** This change has no design, specs or tasks yet. `ui-truncate-labels` listed it as a follow-up (its design's decision 6 and Open Question 1). (`.openspec.yaml` sets `skip_specs` only so that the proposal validates on its own. The design stage removes it and writes the specs.)

## Why

Every label Brindle cuts loses its end: `truncate()` puts the ellipsis last. For some labels the end is what a person reads them for: an attachment's file name ends in its extension, a tool row titled by a path ends in the file it touches, a terminal's title often ends in its working directory, and the sessions palette's directories differ at their ends. gpui 0.3.0 adds `text_ellipsis_start` and `text_ellipsis_middle`, which cut at the start or in the middle instead. The pinned reference has neither: shadcn/ui cuts with Tailwind's `truncate` (CSS has no middle form), and no spec asks for another position. So each use would be a gap for the user to approve (`design R3`) and a Brindle addition (`design R8`).

## What Changes

- An attachment's title is cut in the middle, so its extension shows (`text_ellipsis_middle`).
- Path-like labels are cut at the start, so their last parts show (`text_ellipsis_start`): a tool row whose title is a path, the sessions palette's directories.
- Each is listed in `ui/README.md`'s "Brindle additions" with the change that approved it, and the gallery shows one of each.

## Open questions, to answer before a design

1. **Which labels:** the attachment title and path-like tool rows are the clearest cases; whether a terminal tab's title (often `user@host: ~/dir`) and a zone header's follow, or keep the end ellipsis as shadcn's tabs do.
2. **Telling a path from a title:** a tool row's title is sometimes a path and sometimes a sentence. Whether the agent's tool kind (a read or an edit) decides, a pure test on the text, or the owner passes the position.
3. **The component API:** a position argument on the components that cut (`Attachment`, `TraceLine`, the palette's rows), or a style refinement the owner sets.
4. **Real fonts:** gpui's start and middle cuts sum per-character advances like the end cut; whether the gallery needs a check that a middle-cut name keeps its whole extension.
