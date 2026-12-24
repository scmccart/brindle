## MODIFIED Requirements

### Requirement: A permission alert reads every field
A pending permission's alert SHALL hold as text every field of the request's raw input, also one that its row leaves out because a text or a file change draws it, and for each file change its file and how many lines it adds and removes. Right before the command it SHALL hold `From the request:`, as the row has it, with no length: the input is read whole. When something of the request is missing, the text SHALL say so as the row does.

#### Scenario: A field that a file change draws
- **WHEN** a screen reader is active and an agent asks permission for an edit whose diff and raw input change `safe` to `evil`
- **THEN** the alert's text holds `old_string: safe` and `new_string: evil`

#### Scenario: A command
- **WHEN** a screen reader is active and an agent asks permission titled `Run command?` to run `npm publish` in `/srv/app`
- **THEN** the alert's text is `In /srv/app`, `From the request:`, and `npm publish`, a line each
