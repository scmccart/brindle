---
paths:
  - "pictures/**"
trigger: glob
globs: "pictures/**"
description: "Rules for brindle-pictures: image bytes decoded within limits, for Brindle and the remote's server."
---
# brindle-pictures: images decoded within limits

You are editing the code that decodes bytes that may be made to harm. Brindle draws with it, and `brindle-remote thumbnail` makes small pictures with it in a program that is shut in. Read `docs/architecture/functional-core-imperative-shell.md` and `docs/architecture/railway-oriented-programming.md` before non-trivial changes.

- What a decoder will hold is worked out from the bytes and refused past `MEMORY` before the decoder is asked for a pixel. A new version of `image`, or of a decoder under it, means reading `Jpeg::read`, `webp_held`, and `TABLES` against its source again.
- A JPEG's decoder is given a header rebuilt from the few segments it needs (`Jpeg::read`), never the file's own. A segment kind is added to it only once the decoder's source shows that it reads exactly that segment or fails.
- Time is bounded as memory is: Brindle decodes the open image with no deadline. Whatever a decoder does once for each piece of a file, however small the piece, is counted (`SCANS`) or bounded by the picture's size.
- What a picture's pixels don't depend on isn't given to its decoder: a PNG's profile and texts (`png_needed`), and what follows a JPEG's end (`Jpeg::end`).
- The count is worth nothing where it reads a file differently from the decoder. So a header or a layout that isn't strictly well formed is refused, and the decoder's leniency is never modelled: a name or a length that it ignores, zeros that it skips, image data where none belongs. A new kind of marker or chunk is refused until the decoder's source was read for it, and gets a case in the two `…_read_in_two_ways_is_refused` tests.
- Both sides must refuse the same images and give the same pixels: no option, feature, or limit for one side alone.
- Pure as a crate: no IO, no clock, no threads (`fcis R4`). `image` is its only dependency, and no other crate names it (`ports R3`).
- A decoder's failure or panic is an `Undrawable`, never a panic (`railway R5`).

Enforced by: `tests/architecture.rs` (`pictures_does_no_io_and_reads_no_clock`, `only_the_pictures_crate_names_the_image_crate`, `crates_below_the_app_name_only_their_allowed_dependencies`, `the_crate_roots_enable_the_restriction_lints`).
