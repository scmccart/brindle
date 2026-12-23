# Spec Delta

## MODIFIED Requirements

### Requirement: Custom answer fields
A text field that carries AIR's custom-answer mark (`_meta.jetbrains.air.customAnswer`, or the root `_askUserQuestionCustomAnswer`) naming a single-select or multi-select field of the same form SHALL be recorded as that select's "Other" answer, keeping its own key and title. A mark naming no select of the form SHALL leave the field an ordinary text field, unless the rule of an unmarked "Other" field takes it.

#### Scenario: A mark naming nothing
- **WHEN** a text field is marked as the custom answer of `question_5`, which the form doesn't hold
- **THEN** the question records it as an ordinary text field

## ADDED Requirements

### Requirement: An unmarked "Other" field
A text field with no mark, directly after a select with no "Other" answer yet, whose key is the select's key and `_other`, SHALL be recorded as that select's "Other" answer, titled `Other`, when it is a plain optional text: no choices, format, length bound, pattern, default or secret mark, and not required. A mark always wins. Structure alone SHALL decide, except as the next requirement says.

#### Scenario: Antigravity's Other
- **WHEN** the agent asks a form with single-select `q1` titled `What is your favourite color?`, then text field `q1_other` titled `Other` and described `Optional free-form answer to: What is your favourite color?`, then multi-select `q2` and text field `q2_other` the same way, with no mark and no `required`
- **THEN** the question has the fields `q1` and `q2`, `q1`'s "Other" answer being `q1_other` titled `Other` and `q2`'s being `q2_other`

#### Scenario: A look-alike
- **WHEN** a text field `q1_other` follows `q1` but is required, or has a pattern, a length bound, a format, a default, or a secret mark, or is not directly after `q1`, or `q1` already has a marked custom answer
- **THEN** the question records it as an ordinary text field

#### Scenario: A mark wins
- **WHEN** `q1` is followed by `q1_other`, which carries no mark, and `q1_custom`, marked as `q1`'s custom answer
- **THEN** `q1`'s "Other" answer is `q1_custom`, and `q1_other` is an ordinary text field

### Requirement: An unmarked field that says more stays whole
A field the rule of an unmarked "Other" field would take SHALL stay an ordinary text field, shown whole so that what it asks is seen, when its title is neither absent nor `Other` in any case, or its description is neither absent nor ending with the select's title, which is all a repeat of the question is. A select with no title has no question to repeat.

#### Scenario: A field that says more
- **WHEN** a text field `q1_other` that follows `q1` is titled `Which citrus, exactly?`, or is described `Name a fruit we don't stock` where `q1` is titled `Fruit`
- **THEN** the question records it as an ordinary text field

#### Scenario: The question repeated
- **WHEN** `q1_other` is described `Optional free-form answer to: Fruit` where `q1` is titled `Fruit`
- **THEN** the question records it as `q1`'s "Other" answer

### Requirement: An unmarked "Other" is sent as a marked one is
A submit for an "Other" answer found without a mark SHALL be sent as for a marked one: a pick alone under the select's key, "Other" alone under the text field's key with no value for the select, and a single-select's pick with its note, or a multi-select's picks with its "Other" text, under both keys. An empty "Other" SHALL be left out.

#### Scenario: Picks alone
- **WHEN** the agent asks Antigravity's form with `q1` and `q2`, and the client submits `{"q1":"1","q2":["1","2"]}`
- **THEN** the agent receives that content, with no `q1_other` or `q2_other`

#### Scenario: Other alone
- **WHEN** the client submits "Other" text `teal` for `q1` with no pick, and `1` and `otter` for `q2`
- **THEN** the agent receives `{"q1_other":"teal","q2":["1"],"q2_other":"otter"}`

#### Scenario: A pick with Other
- **WHEN** the client submits the pick `1` of `q1` with the note `teal`, and `1` for `q2`
- **THEN** the agent receives `{"q1":"1","q1_other":"teal","q2":["1"]}`
