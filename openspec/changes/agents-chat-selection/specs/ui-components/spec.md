## MODIFIED Requirements

### Requirement: Response links
A response SHALL draw each link run in the link colour, underlined. A press released over the same link SHALL be reported to the owner with the link and the modifiers held. The response SHALL show a pointing hand over a link only while the modifiers the owner names are held. A link with a tooltip SHALL report the pointer coming and going to the owner, and SHALL show its tooltip above the link while the owner names it as open.

#### Scenario: Press on a link
- **WHEN** the user presses and releases on a link run with ctrl held
- **THEN** the owner is told which link, with ctrl among the modifiers

#### Scenario: Release elsewhere
- **WHEN** the user presses on a link, moves off it and releases
- **THEN** nothing is reported

#### Scenario: A link's tooltip
- **WHEN** a link has the tooltip `Docs`, the pointer comes over it, and the owner names it as open
- **THEN** a tooltip reading `Docs` shows above the link

## ADDED Requirements

### Requirement: Selectable text in a response
A selectable response SHALL draw the range of each of its texts (paragraphs, headings, list items, quotes, table cells, code) that its owner names as selected: under the glyphs and over the runs' backgrounds, row by row, a row the range goes past drawn to its end. Code line numbers and diff markers SHALL NOT be text. It SHALL keep no selection of its own and SHALL NOT write the clipboard. A single text drawn alone, such as a user message's, SHALL behave the same.

#### Scenario: A selected range
- **WHEN** the owner names bytes 4 to 14 of the paragraph `Run cargo test first` as selected
- **THEN** `cargo test` is drawn on the selection colour and the rest of the paragraph isn't

#### Scenario: A range over a wrapped line
- **WHEN** a paragraph wraps onto three rows and the owner names a range from the first row's middle to the third row's middle as selected
- **THEN** the first row is covered from the range's start to the row's end, the second row whole, and the third from its start to the range's end

#### Scenario: Inline code stays covered
- **WHEN** the owner names a range over the inline code run `cargo` as selected
- **THEN** the selection colour shows over the code run's muted surface, under its glyphs

#### Scenario: Line numbers aren't text
- **WHEN** a numbered code block's whole code is selected
- **THEN** its line numbers aren't drawn selected

### Requirement: Presses on selectable text
Over a selectable text a response SHALL show the text pointer, and SHALL report a primary press to the owner with the text's index in reading order, the offset in that text nearest the pointer, the click count and whether shift was held. A press with the owner's link modifiers held on a link or a citation SHALL act on it instead, and report no press.

#### Scenario: A press reports its place
- **WHEN** the user presses before the `c` of `Run cargo` in the second text of a selectable response
- **THEN** the owner is told text 1, offset 4, one click, no shift

#### Scenario: A link pressed with its modifiers
- **WHEN** the owner's link modifiers are ctrl and the user presses and releases on a link with ctrl held
- **THEN** the owner is told of the link and of no press on the text

### Requirement: A textarea can pass on a copy key with nothing selected
A textarea SHALL copy its selection on its copy keys. Its owner MAY ask it to pass a copy key on to the contexts around it when nothing is selected, so that an outer binding of the same key acts; without that, a copy key with nothing selected SHALL do nothing and go no further. An owner SHALL be able to clear the textarea's selection, keeping its cursor.

#### Scenario: Passed on when empty
- **WHEN** a textarea whose owner asked it to pass copy keys on has no selection, an outer context binds ctrl-c, and the user presses ctrl-c in the textarea
- **THEN** the outer binding acts

#### Scenario: Kept when something is selected
- **WHEN** the same textarea has `word` selected and the user presses ctrl-c
- **THEN** the clipboard holds `word` and the outer binding doesn't act

### Requirement: A message scroller scrolled by its owner during a drag
A message scroller SHALL let its owner scroll it by a distance, keeping its rules for what stays in view, and SHALL let its owner hold it from following its end; while held, items added or growing at the end SHALL NOT move the items in view, and once released it SHALL follow its end again if it was at its end.

#### Scenario: Scrolled by the owner
- **WHEN** a message scroller is scrolled to its top and its owner scrolls it down by 40 pixels
- **THEN** the items in view are 40 pixels higher, and the scroll button shows

#### Scenario: Held from following
- **WHEN** a message scroller is at its end, its owner holds it from following, and an item is added at the end
- **THEN** the items in view don't move until the owner lets it follow again
