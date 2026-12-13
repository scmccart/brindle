# Spec Delta

## MODIFIED Requirements

### Requirement: Dialog sections
The dialog SHALL show a list of sections beside the selected section's content. The sections SHALL be "Profiles", "Theme", "Fonts", "Clipboard" and "Usage", in that order, and the dialog SHALL open on "Profiles". The section SHALL NOT change while an editor has unsaved edits, by any key or a click (see "Section list keyboard" and "Leaving a section").

#### Scenario: Profiles section first
- **WHEN** the dialog opens
- **THEN** the section list shows "Profiles", "Theme", "Fonts", "Clipboard" and "Usage", and "Profiles" is selected

#### Scenario: Theme section
- **WHEN** the dialog opens and the user selects "Theme"
- **THEN** the theme list is shown with the active theme selected

#### Scenario: Editor holds the section
- **WHEN** the profile editor has unsaved edits and the user clicks "Theme", or moves focus to the section list and presses down
- **THEN** the profile editor stays open with its edits

#### Scenario: Last section wraps
- **WHEN** the section list has focus on "Usage" and the user presses down
- **THEN** "Profiles" is shown

#### Scenario: Keyboard-only section change
- **WHEN** the user opens the dialog, presses shift-tab, then down
- **THEN** focus is on the section list with its focus indicator, Theme is shown, and tab then moves focus into the Theme section's list

#### Scenario: Section shortcuts from anywhere
- **WHEN** a choice field, a list, a text field or a button in the dialog has focus and the user presses ctrl-tab
- **THEN** the next section is shown

#### Scenario: Switch to Profiles
- **WHEN** the user previews `tokyo-night` in the theme list and then selects "Profiles"
- **THEN** the tabs show the active theme again and the profile list is shown

#### Scenario: Leave Fonts unapplied
- **WHEN** the user previews size 18 in the Fonts section and then selects "Theme"
- **THEN** the terminals return to the config's size and the theme list is shown

#### Scenario: Leave Clipboard unapplied
- **WHEN** the user turns on "Right-click pastes" in the Clipboard section and then selects "Profiles"
- **THEN** nothing is written, and the Clipboard section shows the config's values when it is selected again

## ADDED Requirements

### Requirement: Section list keyboard
The section list SHALL be a vertical tab list: a single Tab stop, the first of the dialog's, where up and down select the previous and next section (wrapping), and home and end the first and last, each shown at once while focus stays on the list, the shown section showing a focus indicator while the list has keyboard focus. ctrl-tab and ctrl-pagedown (next) and ctrl-shift-tab and ctrl-pageup (previous) SHALL change the section from anywhere in the dialog.

#### Scenario: End reaches Usage
- **WHEN** the section list has focus on "Profiles" and the user presses end
- **THEN** "Usage" is shown and focus stays on the list

### Requirement: Leaving a section
Leaving the Theme section SHALL drop an unapplied theme preview and select the active theme again, leaving the Fonts section SHALL drop its unapplied changes and their preview, and leaving the Clipboard section SHALL drop its unapplied changes. Leaving the Usage section SHALL drop the answers it still waits for; it has nothing to apply.

#### Scenario: Leave Usage while a host answers
- **WHEN** the Usage section waits for a remote host's answer and the user selects "Profiles"
- **THEN** the profile list is shown, and the late answer changes nothing until "Usage" is selected again and asks anew

### Requirement: Usage section totals
The Usage section SHALL show, for a period chosen from "7 days", "30 days", "90 days" and "All time" (7 days when first shown), each reachable host's usage ledger totals by agent profile, agent and model, and a sum of the hosts that answered. A period of N days SHALL be the N UTC days ending today. The section SHALL ask again when shown and when the period changes, never blocking the dialog.

#### Scenario: Two hosts
- **WHEN** this machine's ledger holds 1000 output tokens for profile `Claude` and a connected SSH host's holds 500 for profile `Codex`, both today, and the user opens "Usage"
- **THEN** the section shows each host's row and a sum of 1500 output tokens

#### Scenario: A shorter period
- **WHEN** a host's ledger holds a turn from 20 days ago, and the user picks "7 days"
- **THEN** that turn is not in the totals, and picking "30 days" shows it

#### Scenario: Waiting for a host
- **WHEN** a host has not answered yet
- **THEN** the section shows it as loading and the other hosts' totals, and the user can still change section

### Requirement: Usage section names the hosts it couldn't count
The section SHALL list each remote host the process has a connection to, and this machine. A host that is offline, refused the request or keeps no ledger SHALL be listed with why, and SHALL NOT count in the sum. The section SHALL NOT connect to a remote host to read its ledger.

#### Scenario: An offline host
- **WHEN** a remote host is offline
- **THEN** the section lists it as offline with its error, and the sum says it covers the other hosts

#### Scenario: An older server
- **WHEN** a host's server keeps no ledger
- **THEN** the section lists the host as keeping no usage ledger

### Requirement: Usage section keeps Brindle's count apart from the agents' figures
The section SHALL label its totals as Brindle's count of the conversations it started. It SHALL show each profile's last reported limits apart from them, as the agent reported them and with the time of the report in UTC (with its date when it isn't today's), and SHALL NOT reconcile the two: where an agent's own figure and Brindle's count differ, each is shown as it is.

#### Scenario: Limits as reported
- **WHEN** a Claude profile's last report put its five-hour window at 42%, reported today at 13:02 UTC
- **THEN** the section shows that window at 42% as reported at "13:02 UTC", apart from the totals

#### Scenario: A conversation's cost in its zone
- **WHEN** a Claude conversation was continued once, its zone shows the cost its current agent process reports, and the ledger holds the cost of both processes
- **THEN** the zone keeps showing the agent's figure, and the section shows the ledger's count

### Requirement: Usage section keeps a renamed profile's rows
Rows SHALL keep the profile name their conversations were started with. A row whose name is no current profile SHALL say so.

#### Scenario: A deleted profile
- **WHEN** the ledger holds rows for profile `Work` and no profile is named `Work`
- **THEN** the section shows those rows under `Work`, marked as no current profile
