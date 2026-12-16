## MODIFIED Requirements

### Requirement: A launch's first prompt
A tab opened by `brindle agent … -p PROMPT` SHALL hand PROMPT to the terminal server as the zone's first prompt once its session is set up, whether or not the agent is ready, and SHALL send it only once; the server queues it until the agent is ready (see `agent-sessions`' "Prompts while the agent starts"), and the queue row SHALL show it as queued meanwhile. When the session is never set up (the agent session can't start, is lost, or Brindle can't show it), PROMPT SHALL be left in the prompt input as a draft, unsent. When the agent needs a login before it is ready and offers a method Brindle can run, PROMPT SHALL stay queued and SHALL be sent once the agent is ready after a login in that zone. When it offers no method Brindle can run, PROMPT SHALL be left in the prompt input as a draft, unsent, with no queue row, whether the login demand came before or after PROMPT was handed to the server; one the server had queued SHALL be taken out of its queue. When the agent fails or exits before it is ready, the queue row SHALL show PROMPT as not sent. A prompt not yet handed to the server when Brindle quits SHALL be dropped; one the server has queued SHALL be sent when the agent is ready, whether or not Brindle is attached, and restoring or attaching the session SHALL NOT send it again.

#### Scenario: Sent when ready
- **WHEN** the user runs `brindle agent Agent -p hi` and the agent takes a second to become ready
- **THEN** the queue row shows `hi` as queued while the agent starts, then the conversation shows the user message `hi` once the agent is ready, the row is gone, and the agent receives it once

#### Scenario: Ready before the session is set up
- **WHEN** the user runs `brindle agent Agent -p hi`, and the agent is ready before Brindle has finished setting up the session
- **THEN** once the session is set up the conversation shows the user message `hi`, no reason is shown beside the input, and the agent receives `hi` once

#### Scenario: Not sent again after a restore
- **WHEN** a tab opened with `-p hi` sent its prompt, and the user quits and relaunches
- **THEN** the restored conversation shows `hi` once, and the agent receives no second prompt

#### Scenario: Ready live right after a replay
- **WHEN** a tab opened with `-p hi` reconnects while its agent is starting, and the agent becomes ready live just after the reconnect's replay, before the zone has shown the replay
- **THEN** the agent receives `hi` once, and the input is empty

#### Scenario: Quit while the agent starts
- **WHEN** the user runs `brindle agent Agent -p hi`, quits while the agent hasn't answered `initialize`, and the agent later becomes ready
- **THEN** the agent receives `hi` once, and a relaunch shows the user message `hi` once

#### Scenario: The session never starts
- **WHEN** the user runs `brindle agent Agent -p hi` and profile `Agent`'s command is `no-such-agent`
- **THEN** the zone says Brindle could not start `no-such-agent`, and `hi` is in the prompt input, unsent

#### Scenario: The agent exits before it is ready
- **WHEN** the user runs `brindle agent Agent -p hi` and the agent exits before answering `initialize`
- **THEN** the zone says the agent exited, and the queue row shows `hi` as not sent because the agent stopped, with discard available and send-again not

#### Scenario: Login demanded
- **WHEN** the user runs `brindle agent Agent -p hi` and the agent needs a login and offers no method
- **THEN** the zone says the agent needs a login, `hi` is in the prompt input, unsent, and there is no queue row

#### Scenario: Login demanded after the prompt was queued
- **WHEN** the user runs `brindle agent Agent -p hi`, the session is set up while the agent starts so that the server queues `hi`, and the agent then needs a login and offers no method
- **THEN** the zone says the agent needs a login, `hi` is in the prompt input, unsent, there is no queue row, and the agent never receives `hi`

#### Scenario: Sent after a login
- **WHEN** the user runs `brindle agent Agent -p hi`, the agent needs a login, and the user logs in with one of its methods
- **THEN** `hi` shows as queued in the queue row while the login runs, and once the agent is ready the conversation shows the user message `hi`, the row is gone, and the agent receives `hi` once

#### Scenario: Login cancelled, then done
- **WHEN** the user runs `brindle agent Agent -p hi`, cancels a first login, and completes a second
- **THEN** the agent receives `hi` once, after the second login
