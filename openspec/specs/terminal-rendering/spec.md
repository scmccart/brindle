# terminal-rendering Specification

## Purpose
Draw a terminal grid with the GPU renderer, faithfully and legibly: colors, text attributes, cursor, selection, wide and box-drawing characters, IME pre-edit, and font selection.

## Requirements

### Requirement: GPU rendering
All terminal content and window chrome SHALL be drawn with GPUI's GPU renderer: Vulkan on Linux, or OpenGL ES when no Vulkan device is available, and Direct3D 11 on Windows 11. On Windows the window SHALL be per-monitor DPI aware, so it stays sharp at every display scale and when moved between monitors with different scales.

#### Scenario: Window opens with GPU rendering
- **WHEN** Brindle starts on a Linux desktop with Vulkan available
- **THEN** a window appears and the terminal grid is drawn through GPUI

#### Scenario: Linux without Vulkan
- **WHEN** Brindle starts on a Linux desktop that has OpenGL ES through EGL but no Vulkan device
- **THEN** a window appears and the terminal grid is drawn through GPUI's OpenGL ES backend

#### Scenario: Window opens on Windows
- **WHEN** Brindle starts on Windows 11
- **THEN** a window appears and the terminal grid is drawn through GPUI's Direct3D 11 renderer

#### Scenario: High-DPI display
- **WHEN** Brindle runs on a Windows display scaled to 150%
- **THEN** text and chrome are rendered at the display's native resolution, not stretched from 100%

### Requirement: Colors and attributes
The renderer SHALL show:
- the 16 theme colors, the 256-color palette and 24-bit color;
- bold, italic, dim, inverse, hidden and strikethrough text;
- single, double and curly (undercurl) underlines in their own color.

Colors a program changes at runtime (OSC 4/10/11/12) SHALL override the theme.

#### Scenario: True color
- **WHEN** a program prints text with `ESC [ 38;2;255;128;0 m`
- **THEN** the text is drawn in that orange

#### Scenario: Undercurl
- **WHEN** a program sets a curly underline in red (as editors do for diagnostics)
- **THEN** a red wavy underline is drawn under the text

### Requirement: Grid alignment
Every glyph SHALL be placed at its cell's column. A glyph with an unusual advance width SHALL NOT shift the glyphs after it. Wide (CJK) characters SHALL take two cells, and color emoji and fallback glyphs SHALL render.

#### Scenario: Mixed-width line
- **WHEN** a line contains ASCII text, `漢字`, an emoji, and more ASCII text
- **THEN** the trailing ASCII text starts exactly at its expected column

### Requirement: Box drawing and block elements
Box-drawing characters (light, heavy, double, rounded and dashed lines) and block elements (U+2580–U+259F) SHALL be drawn as geometry that fills the cell, so adjacent characters join without gaps at any line height.

#### Scenario: tmux borders join
- **WHEN** tmux draws vertical pane borders with `│` on consecutive rows
- **THEN** they appear as one continuous line, with no gaps between rows

### Requirement: Cursor
The renderer SHALL draw the cursor shape the program requests (block, beam or underline, via DECSCUSR), falling back to the configured default. The cursor SHALL be a hollow block when the terminal is not focused. A focused cursor SHALL blink when blinking is enabled, but stay solid while there is recent typing or output.

#### Scenario: Unfocused cursor
- **WHEN** the window loses focus
- **THEN** the cursor is drawn as an outline

#### Scenario: Beam cursor from the program
- **WHEN** a shell sends `ESC [ 6 q`
- **THEN** the cursor is drawn as a thin bar

### Requirement: Selection highlight
Selected cells SHALL be drawn with the theme's selection background (and selection foreground, if the theme sets one).

#### Scenario: Selection shown
- **WHEN** the user drags across text
- **THEN** the dragged cells are highlighted

### Requirement: IME pre-edit
Text that an input method is still composing SHALL be drawn at the cursor with an underline. The input method's candidate window SHALL be placed at the cursor.

#### Scenario: Composing with an IME
- **WHEN** the user composes text with an input method
- **THEN** the in-progress text appears underlined at the cursor until it is committed

### Requirement: Font selection
The terminal font SHALL be the first installed family from `font.family` that loads. If none is, a common monospace family SHALL be used, else another installed monospace family, else a proportional one, whichever loads. Missing glyphs SHALL fall back to symbol, emoji and CJK fonts. Ligatures SHALL be disabled.

#### Scenario: Preferred font missing
- **WHEN** `font.family = ["Nonexistent", "DejaVu Sans Mono"]`
- **THEN** text is drawn in DejaVu Sans Mono

#### Scenario: No monospace family installed
- **WHEN** the only installed family is Liberation Sans
- **THEN** terminals are drawn in Liberation Sans, and Brindle doesn't panic

#### Scenario: A monospace family of an unusual name
- **WHEN** the installed families are Lato and Fira Code, and `font.family` is empty
- **THEN** terminals are drawn in Fira Code

### Requirement: Font zoom
The user SHALL be able to increase, decrease and reset the font size across all tabs (ctrl-=, ctrl--, ctrl-0). The grid SHALL re-fit to the new cell size.

#### Scenario: Zoom in
- **WHEN** the user presses ctrl-=
- **THEN** text gets larger and the terminal reports fewer columns and rows

### Requirement: Search match highlight
While a terminal's find bar is open, cells inside a search match SHALL be drawn with the theme's search match background and foreground, and cells inside the current match with the theme's focused match colors. A selected cell SHALL keep the selection colors even inside a match. Highlights SHALL follow the text when the view scrolls.

#### Scenario: Matches highlighted
- **WHEN** the user searches for `needle` and two lines on screen contain it
- **THEN** both `needle`s are drawn in the search colors, the current one in the focused match colors

#### Scenario: Selection wins
- **WHEN** the user selects text that contains a match
- **THEN** the selected cells are drawn in the selection colors
