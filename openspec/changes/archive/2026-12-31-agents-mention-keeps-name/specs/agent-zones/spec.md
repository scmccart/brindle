## MODIFIED Requirements

### Requirement: Choosing a mentioned file
While the file list shows, up and down SHALL move its highlight, enter and tab SHALL attach the highlighted file as a link, exactly as Attach File attaches the same path, and escape SHALL close the list until the text stops being that word. None of these SHALL send the prompt, move keyboard focus or stop a turn. A press on a row SHALL choose that file.

#### Scenario: Enter attaches
- **WHEN** the list for `look at @mai` shows `src/main.rs` highlighted and the user presses enter
- **THEN** the prompt input shows a link attachment `main.rs`, its text is `look at @main.rs `, nothing is sent, and the list is closed

#### Scenario: Then the prompt carries the link
- **WHEN** the user types `please` and presses enter
- **THEN** the agent receives the prompt `look at @main.rs please` with a link to `src/main.rs` in the session's directory

#### Scenario: Escape closes the list
- **WHEN** the file list shows and the user presses escape
- **THEN** the list closes, the text is unchanged, and nothing is attached

#### Scenario: A ninth attachment
- **WHEN** the prompt input holds 8 attachments and the user chooses a mentioned file
- **THEN** the notice line says a prompt takes at most 8 attachments, 8 remain, and the text keeps its `@` word

## ADDED Requirements

### Requirement: A chosen file's name stays in the text
Choosing a mentioned file SHALL write the `@` word out as `@` and the file's name, without its directory, with one space after it and the cursor past that space. An `@` word that is the name of an attached link SHALL show no list, unless the text holds more such words than there are links of that name. Removing the attachment SHALL leave the text unchanged.

#### Scenario: In the middle of a sentence
- **WHEN** the text is `fix @ma now` with the cursor after `@ma`, and the user chooses `src/main.rs`
- **THEN** the text is `fix @main.rs now`, with the cursor before `now`

#### Scenario: Back on the word
- **WHEN** a chosen file's text is `look at @main.rs `, and the user deletes the last space and presses enter
- **THEN** no list shows, and the prompt is sent with one link to `src/main.rs`

#### Scenario: Another file of the same name
- **WHEN** `src/a/mod.rs` was chosen, and the user types `@mod.rs` once more
- **THEN** the list shows the files that match `mod.rs`
