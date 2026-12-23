## ADDED Requirements

### Requirement: A permission alert reads every field
A pending permission's alert SHALL hold as text every field of the request's raw input, also one that its row leaves out because a text or a file change draws it, and for each file change its file and how many lines it adds and removes. When something of the request is missing, the text SHALL say so as the row does.

#### Scenario: A field that a file change draws
- **WHEN** a screen reader is active and an agent asks permission for an edit whose diff and raw input change `safe` to `evil`
- **THEN** the alert's text holds `old_string: safe` and `new_string: evil`
