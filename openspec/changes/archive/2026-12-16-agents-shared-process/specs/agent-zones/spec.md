## ADDED Requirements

### Requirement: Closing a zone ends only that zone's session
Closing an agent zone, by Close Zone, `/exit` or closing its tab, SHALL end that zone's session and nothing else. Other zones whose sessions share its agent process SHALL keep their agent, conversation and turn, and SHALL show nothing about the close.

#### Scenario: /exit in one of two zones
- **WHEN** two agent zones of profile `Agent` share an agent process, and the user sends `/exit` in the idle one
- **THEN** that zone closes, and the other zone's next prompt is answered by the same agent process

#### Scenario: Close Zone while the other zone works
- **WHEN** two agent zones share an agent process, one runs a turn, and the user closes the other with Close Zone
- **THEN** the turn goes on to its end in the remaining zone, which shows no notice

### Requirement: A shared agent's crash in each zone
When an agent process that serves several zones crashes or is killed, each of those zones SHALL show the agent's exit as an agent's exit is shown today, with a notice saying how many other zones used the agent process and stopped with it, and SHALL offer to continue its own conversation. Nothing in a zone SHALL say its agent is shared while the agent runs.

#### Scenario: Two zones of a crashed agent
- **WHEN** two zones share an agent process that offered `session/resume`, and the process exits with status 1
- **THEN** each zone says the agent exited with status 1, shows a notice that one other zone used the agent process and stopped with it, and shows a Continue conversation button

### Requirement: A fork run alone that the agent refuses
When the zone's profile doesn't share its agent process and the agent refuses to continue the fork in the fork's own process, the fork's zone SHALL show the refusal as a refused continue is shown today: the agent can't be used, with the agent's words after "the agent couldn't continue the conversation:". The zone that forked SHALL be unchanged.

#### Scenario: Codex's fork with sharing off
- **WHEN** a profile sets `share_process = false`, the user forks a Codex conversation into a split, and Codex refuses the load because another Codex client holds the session
- **THEN** the new zone says the agent couldn't continue the conversation, followed by "Invalid request: This Codex session is in use by another Codex client", and the first zone's agent keeps running

## MODIFIED Requirements

### Requirement: Closing an agent zone with /exit
`/exit` SHALL close its agent zone as Close Zone does: at once when the agent is neither working nor waiting for permission, else after the close confirmation, and closing SHALL end the agent session in the terminal server. It SHALL be carried out whenever the prompt input takes text, during a turn too. Closing the tab's last zone SHALL close the tab, and the window's last tab SHALL close the window.

#### Scenario: An idle agent
- **WHEN** an agent zone's turn has ended and the user sends `/exit`
- **THEN** the zone closes at once and no session is listed for it, and its agent process ends as "A shared process stays warm after its last session" says: within about a minute when no other zone uses it

#### Scenario: A working agent asks first
- **WHEN** an agent zone's turn is running and the user sends `/exit`
- **THEN** the close confirmation names the working agent with Cancel focused, the prompt input is empty, and the turn goes on

#### Scenario: Cancelled
- **WHEN** that confirmation is open and the user presses escape
- **THEN** the zone stays open with focus in its empty prompt input, and the turn goes on

#### Scenario: Confirmed
- **WHEN** that confirmation is open and the user presses tab and then enter
- **THEN** the zone closes, and its agent session ends

#### Scenario: One of two zones
- **WHEN** a tab has a terminal zone and an agent zone, and the user sends `/exit` in the idle agent zone
- **THEN** the agent zone closes, the terminal zone fills the tab and has focus, and the tab stays

#### Scenario: The tab's only zone
- **WHEN** the window has two tabs, the first an idle agent zone alone, and the user sends `/exit` in it
- **THEN** that tab closes, and the other tab is active

#### Scenario: The window's only tab
- **WHEN** an idle agent zone is the only zone of a window's only tab and the user sends `/exit`
- **THEN** the window closes, and when it was Brindle's last window Brindle quits, its agent session ended rather than kept for the next launch

### Requirement: A fork opens as a chosen conversation
Fork SHALL ask the terminal server to fork before that message. The new conversation SHALL open as a conversation chosen in the conversations palette opens from a zone whose agent runs: the palette asks Split Right, Split Down or New Tab, and the new zone continues the fork. Escape at that question SHALL open nothing and say the fork is under Agent Conversations…. A refused fork SHALL show its reason on the notice line.

#### Scenario: Fork from a message into a split
- **WHEN** the user presses Fork on user message `two`, the agent forks to `f1`, and the user chooses Split Right
- **THEN** a zone to the right continues conversation `f1`, and the first zone's conversation is unchanged

#### Scenario: Escape
- **WHEN** the agent forks and the user presses escape at the question
- **THEN** no zone opens, and the notice line says the fork is under Agent Conversations…

#### Scenario: The fork's zone shares its source's agent
- **WHEN** the user forks a conversation in a zone of a profile that shares its agent process and opens the fork in a split
- **THEN** both zones' sessions are listed with the same agent pid

#### Scenario: A fork with sharing off
- **WHEN** the user forks a conversation in a zone of a profile with `share_process = false` and opens the fork in a split
- **THEN** the new zone's session is listed with an agent pid of its own
