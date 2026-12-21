# Spec Delta

## MODIFIED Requirements

### Requirement: The settings dialog exposes its sections and fields
The settings tab SHALL be exposed as the window's tab panel named `Settings`, as any tab's body is named by its title, and not as a dialog. It SHALL hold the section list as a list of section buttons, each named by its section, at its place of the seven, with the shown section's button selected, and the section's content as the main region, named by the section, nested in it. The sidebar trigger SHALL be a button named `Toggle Sidebar`. Each field's control SHALL be named by the field's label, and a field's note SHALL be its control's description.

#### Scenario: A field named by its label
- **WHEN** a screen reader is active and focus moves to the Clipboard section's `Copy on select` switch
- **THEN** the focused node is a switch named `Copy on select` whose state reads its value

#### Scenario: Choosing a section
- **WHEN** the Fonts section is chosen
- **THEN** the `Fonts` button node is selected and the main region is named `Fonts`, inside the window's tab panel named `Settings`

#### Scenario: Moving through the sections
- **WHEN** a screen reader is active, "Profiles" is shown, and focus moves by tab from the `Profiles` button to the next
- **THEN** the focused node is a button named `Remotes`, not selected, second of seven in the list
