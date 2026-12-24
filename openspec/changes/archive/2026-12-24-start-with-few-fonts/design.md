# Design

## Context

See `proposal.md`, "Why". `Settings` (`src/settings.rs`) resolves the terminal font and the chrome's family once per config load from the installed families (`TextSystem::all_font_names`), by the pure `resolve_family` and `resolve_ui_family`. Their last resorts, `monospace` and `.SystemUIFont`, are names GPUI's Linux text system can't load, and `TextSystem::resolve_font` panics when neither the family nor GPUI's own fallback stack loads. `platform_has_family` already tells whether a family loads, by resolving it under `catch_unwind` and checking the resolved font is its own. A family loads only if it has the glyph `m` (`cosmic_text_system.rs`, `load_family`), which is why an emoji or symbol font never does.

## Goals / Non-Goals

**Goals:** no font set makes GPUI's `resolve_font` panic; a machine that works today gets the same families, without a probe of more than the chosen candidate; no fonts at all end the launch with one line.

**Non-Goals:** bundling a font (a licence notice, size, and a look nobody approved); a notification or window for the failure; changing GPUI.

## Decisions

**D1: The choice is pure, over a probe it is given.** `resolve_family(preferred, installed, can_load)` and `resolve_ui_family(preferred, installed, can_load)` return `Option<String>`: the first candidate, in the order below, that is installed and for which `can_load(family)` holds. The candidate lists are the ones used today, so where the first candidate loads, the result is today's, and the probe is called once per function. The decision stays in `settings.rs`, which `fcis`'s table already names, and is tested there with a fake `can_load` (`fcis R1`, `R3`, `R8`).

| | terminal | chrome |
|---|---|---|
| 1 | `font.family`, in the installed spelling | `ui_font.family` |
| 2 | DejaVu, Liberation, Noto, Ubuntu, Cascadia, Consolas monospace | `BUILTIN_UI_FAMILIES` |
| 3 | an installed family whose name has "mono" | GPUI's fallback stack |
| 4 | another monospace-looking name (code, courier, consol, fixed, typewriter) | a proportional family |
| 5 | GPUI's fallback stack | a monospace-looking family |
| 6 | a proportional family | |
| last | a family whose name says emoji, symbols, icons, or dingbats | the same |

GPUI's fallback stack is `Helvetica`, `Segoe UI`, `Ubuntu`, `Adwaita Sans`, `Cantarell`, `Noto Sans`, `DejaVu Sans`, and `Arial` (`TextSystem::new`, gpui 0.3.0), after the two families it reads its own names as (`IBM Plex Sans` and `Lilex`): what `.SystemUIFont` and `monospace` resolved to before, so a machine that worked keeps its font, and not the first proportional family in the alphabet, which can be one for another script. A family that can't draw Latin text has no glyph `m`, which `can_load` refuses. A name that starts with `.` or `@` (GPUI's own, Windows' vertical variants) is never a candidate. A name that says only emoji or symbols comes last in both lists, though `can_load` already refuses nearly all of them. The terminal's step 3 keeps today's "mono" rule, so a machine whose choice came from it keeps it. **Alternative:** one sorted pass over every installed family. It would change the choice on machines that work today (JetBrains Mono over Fira Code).

**D2: The probe is `platform_has_family`, made silent.** Brindle passes `|family| can_load_family(text_system, family)`. GPUI's `resolve_font` prints the panic message from its hook even when `catch_unwind` takes the panic, and a probe of a family that doesn't load (an emoji font alone) would print a message and a backtrace before the line this change adds. The first probe puts one hook in front of the panic hook, once (`Once`), which passes every panic to the hook it found unless a thread-local flag says this thread is probing; the probe only sets the flag, with a guard that clears it when the probe ends or panics, so threads probing at once (parallel tests) can't leave a silent hook behind, and another thread's panic is still reported. **Alternative:** swapping `take_hook` and `set_hook` around each probe, a race between threads. Probing is only done on the candidates tried, in order, so a machine where the first candidate loads makes one call per function, and the family is one the first frame resolves anyway. **Alternative:** a second font database (`CosmicTextSystem::new`), which scans the fonts a second time. **Alternative:** compare with `all_font_names` alone, which can't tell a family that fails to load.

**D3: No usable font is a value, shown on stderr before the app starts.** `Settings::try_new` returns `Result<Settings, NoUsableFonts>`, a unit error whose text is the one line. The terminal's and the chrome's choice are both `None` only when no installed family loads, so it is one error (`types R1`: when only one of the two is `None`, both use the other's family). `main` calls `Settings::from_platform` first in the app's `run` closure, before the server or any window exist, prints `brindle: …` through `console_output` and `show_unprinted` as other refusals do, and exits with status 1 (`railway R1`, `R3`). The text system exists only inside `run`, so this is the earliest point; the instance lock and listener already made are released at exit, and the next launch replaces the socket. A config reload that finds no usable font (the fonts were removed while Brindle ran) logs it and keeps the families in use (D4).

**D4: A preview and a reload.** `Settings::set_font_preview` takes the probe too, and resolves a previewed family that doesn't load as a config naming it would, to the next candidate that does, so choosing an emoji font in the dialog doesn't panic. The dialog's family lists, which come from the installed names, stay as they are. `Settings::reloaded` does what `from_platform` does, but when no family loads any more it keeps the families in use, so the config's other changes still apply.

**D5: Other names.** The code reads no other family: the terminal element, the agent view's code spans, the link confirmation, and brindle-ui's components take the families from `Settings` (`font()`, `ui_font_family()`), and `brindle_ui::UiFont` is set before the first window. brindle-ui's default for an unset `UiFont`, `.SystemUIFont`, is reached only by its own gallery and tests, which run on fonts the CI installs. The gallery's code family, whose last resort was `monospace`, takes the first installed family instead.

**D6: Tests, by layer (`testing R1`, `R13`).** The pure choices: unit tests with a fake `can_load` for every row of D1, the machines of the investigation, and that a normal machine calls the probe once. A fake `PlatformTextSystem` under a real `TextSystem` shows that every family `try_new` picks resolves without a panic, and that `.SystemUIFont` on the same fonts does panic, so the test would have failed before. Two e2e cases (`fonts-none`, `fonts-lone-monospace`) set `FONTCONFIG_FILE` on the child alone, as `testing R7` allows, since only the launched app reads the real font database; the second skips where DejaVu Sans Mono isn't installed. The CI jobs that run the suite install `fonts-dejavu-core`, which has it.

## Design system

No part a person sees changes on a machine with the usual fonts. On a machine without them, the chrome is drawn in a family it didn't use before (a lone Lato, a monospace family), through the same `brindle-ui` components and tokens; no component, spacing, or colour is added or changed. The one new text is a line on standard error, which is not part of the window.

## Risks / Trade-offs

- [A machine whose `monospace` fallback worked, with a proportional GPUI fallback font in the terminal, now gets a monospace family when one is installed] → the terminal is then in the family the user would expect; a machine with a monospace family in the lists is unaffected.
- [The panic hook is process-wide] → it is installed once and silences only the thread that sets its flag.
- [A family that loads can still lack glyphs] → GPUI falls back per glyph, as for any font.

## Migration Plan

None: a code change with no config key, wire message, or state file.
