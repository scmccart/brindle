## ADDED Requirements

### Requirement: Forgetting a profile's remembered options
The `agent_forget_options` action SHALL forget the remembered option values of the active agent zone's profile, so its new conversations start with the profile's `options` again, and SHALL say so on the window's notice line. The command palette SHALL list it as Forget Remembered Options while the active zone is an agent zone of a profile with `remember_options = true`, and not otherwise.

#### Scenario: Back to the profile's values
- **WHEN** profile `Claude` sets `options = { model = "sonnet" }` and remembers the model `opus`, and the user runs Forget Remembered Options in a `Claude` zone
- **THEN** the notice line says `Claude`'s remembered options were forgotten, the zone's own options are unchanged, and a new tab of `Claude` starts with the starting value `model` `sonnet`

#### Scenario: Not listed for a profile that doesn't remember
- **WHEN** the active zone is an agent zone of a profile without `remember_options`, and the user opens the command palette
- **THEN** Forget Remembered Options isn't listed

### Requirement: Remembered values show as pending
An agent zone of a remembering profile starting a new conversation SHALL show the remembered values, merged with the profile's and a launch's, as its pending starting options (see "Pending starting options").

#### Scenario: Pending remembered model
- **WHEN** profile `Claude` remembers the model `opus` and the user opens a new tab of `Claude`
- **THEN** the zone shows `opus` under the prompt input as pending until the agent reports its options
