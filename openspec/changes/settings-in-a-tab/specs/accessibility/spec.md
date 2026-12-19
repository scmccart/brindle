## MODIFIED Requirements

### Requirement: The settings dialog exposes its sections and fields
The settings tab SHALL be exposed as the window's tab panel named `Settings`, as any tab's body is named by its title, and not as a dialog. It SHALL hold the section list as a vertical tab list, with the shown section selected, and the section's content as a tab panel of its own named by the section, nested in it. Each field's control SHALL be named by the field's label, and a field's note SHALL be its control's description.

#### Scenario: A field named by its label
- **WHEN** a screen reader is active and focus moves to the Clipboard section's `Copy on select` switch
- **THEN** the focused node is a switch named `Copy on select` whose state reads its value

#### Scenario: Choosing a section
- **WHEN** the Fonts section is chosen
- **THEN** the `Fonts` tab node is selected and the section's tab panel is named `Fonts`, inside the window's tab panel named `Settings`
