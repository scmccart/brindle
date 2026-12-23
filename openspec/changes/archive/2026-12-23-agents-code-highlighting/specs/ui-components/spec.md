## ADDED Requirements

### Requirement: Highlighted code blocks
A code block SHALL take, from its owner, highlight spans over its text: each span a range of the text and one of seven token roles (comment, keyword, string, constant, entity, variable, tag). It SHALL draw each span's text in its role's colour from the active token set and the rest in the foreground, in the owner's code font, keeping line breaks and spaces. Spans MAY cover only the start of the text; the rest SHALL be drawn plain. The component SHALL do no tokenizing of its own.

#### Scenario: A keyword and a string
- **WHEN** the owner gives a code block `let s = "x";` with a keyword span over `let` and a string span over `"x"`
- **THEN** `let` is drawn in the keyword colour, `"x"` in the string colour, and the rest in the foreground

#### Scenario: Spans over the start only
- **WHEN** the owner gives a three-line code block with spans covering only its first line
- **THEN** the first line is drawn in its spans' colours and the other two in the foreground

#### Scenario: Recoloured by a theme scope
- **WHEN** a highlighted code block is drawn inside a theme scope of another token set
- **THEN** its spans are drawn in that set's code colours, with no new spans from the owner

### Requirement: Highlights change only colours
Spans that fall outside the text, overlap, are out of order or split a character SHALL be ignored and the text drawn plain. A highlight SHALL change neither the text the copy button gives the owner nor the block's size, padding or line height.

#### Scenario: Bad spans
- **WHEN** the owner gives spans one of which ends past the end of the text
- **THEN** the whole block is drawn in the foreground, as with no spans

#### Scenario: Selecting highlighted code
- **WHEN** a response draws a highlighted code block as selectable text and its owner selects a range of it
- **THEN** the selection is drawn under the same glyphs and records the same text and bounds as it does for the block unhighlighted, and the text is in the same place

#### Scenario: The same copy text
- **WHEN** the user presses the copy button of a highlighted code block
- **THEN** the owner is given exactly the text it would be given with no highlight

### Requirement: Highlighted code block lines
A code block line SHALL take highlight spans over its own text, drawn as a highlighted code block's are, beside its sign and number. An added or removed line SHALL keep its sign, sign colour and background under the colours, so colour is never the only cue, and every line SHALL stay a whole number of device pixels tall. A diff block SHALL take one optional highlight per line it draws and give each to its line.

#### Scenario: A highlighted removed line
- **WHEN** a diff block draws a removed line `-fn a() {}` whose text has a keyword span over `fn`
- **THEN** the line shows `−` in the destructive colour on the destructive tint, and `fn` in the keyword colour

#### Scenario: Wrapped highlighted lines meet
- **WHEN** a diff block draws 13 highlighted added lines, two of them wrapping, at a fractional offset from the window's top
- **THEN** each line's bottom is the next line's top, and no background shows between them

### Requirement: Highlighted code in responses
A response SHALL take one optional highlight per code block it draws, the `n`th in the blocks' document order (nested blocks in lists and quotes included) taking the `n`th, and draw each code block with its highlight. The component set SHALL give owners that order as a function of the blocks, so an owner computes highlights for the blocks the response will draw.

#### Scenario: Two code blocks
- **WHEN** a response draws a paragraph, a code block, a list whose item holds a code block, and a third code block, with three highlights
- **THEN** the first highlight colours the first code block, the second the one in the list, and the third the last

### Requirement: Code token colours in the built-in sets
Each token set SHALL carry a colour for each of the seven code token roles. The built-in neutral light set's SHALL be the reference's `github-light` theme's colours and the neutral dark set's its `github-dark` theme's, except that a colour short of 4.5:1 on a code line's background in that set SHALL be pushed to 4.5:1. The light colours are comment `#6a737d`, keyword `#d73a49`, string `#032f62`, constant `#005cc5`, entity `#6f42c1`, variable `#e36209` and tag `#22863a`.

#### Scenario: The dark colours
- **WHEN** the built-in dark token set's code colours are read before any push
- **THEN** they are comment `#6a737d`, keyword `#f97583`, string `#9ecbff`, constant `#79b8ff`, entity `#b392f0`, variable `#ffab70` and tag `#85e89d`

#### Scenario: Neutral light string
- **WHEN** a highlighted code block is drawn with the built-in light token set active
- **THEN** a string span is drawn in `#032f62`

#### Scenario: Legible on every line background
- **WHEN** the built-in light and dark token sets are checked
- **THEN** each code colour has at least 4.5:1 contrast against the block's backgrounds (over the card, the window's background and a pending permission's tint), the muted colour and the destructive tint of its set
