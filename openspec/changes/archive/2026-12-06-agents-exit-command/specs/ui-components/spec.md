## MODIFIED Requirements

### Requirement: Prompt input suggestions
Given suggestions, a prompt input SHALL show them as a list above its textarea: each row a label, an optional hint and an optional description cut to one line, then an optional badge, with the row the owner names highlighted. The list SHALL take no focus, so typing goes on in the textarea. A primary press on a row SHALL ask the owner to accept it. The owner SHALL hold the rows and the highlight; the prompt input SHALL change neither, nor its text.

#### Scenario: Shown above the text
- **WHEN** the owner gives a prompt input three suggestions with the second highlighted
- **THEN** three rows show above the textarea, the second highlighted, and the textarea keeps focus

#### Scenario: A press asks the owner
- **WHEN** the user presses the third row
- **THEN** the owner is asked to accept the third suggestion, and the text is unchanged until the owner changes it

#### Scenario: Taken away
- **WHEN** the owner gives no suggestions
- **THEN** no list shows

#### Scenario: A badge
- **WHEN** the owner gives two suggestions, the second with the badge `Brindle` and a long description
- **THEN** the second row ends with an outline badge reading `Brindle`, its description cut before the badge, and the first row has none
