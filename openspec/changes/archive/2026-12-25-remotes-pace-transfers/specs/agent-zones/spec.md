# Spec Delta

## MODIFIED Requirements

### Requirement: Sending attachments shows progress and can be stopped
While a prompt's attachments are being sent to the server, the prompt input SHALL show that it is sending and how much of them the server has (for a server that acknowledges nothing, such as this machine's, how much was written to it), and SHALL start no second send before the prompt is accepted. Escape, or the prompt input's stop button, SHALL stop the send: nothing reaches the agent, the server keeps nothing of it, and the text and the attachments stay in the prompt input.

#### Scenario: Progress
- **WHEN** the user sends a prompt with a 5 MiB image over a slow connection
- **THEN** the prompt input shows it is sending, with the amount sent growing, and then the user message appears

#### Scenario: Progress is what arrived
- **WHEN** 1 MiB of a 5 MiB image has reached a remote's server
- **THEN** the prompt input says that about 1 MiB was sent, and not what Brindle has handed to `ssh`

#### Scenario: Stopped
- **WHEN** the user presses escape while the image is half sent
- **THEN** the send stops, the agent receives nothing, and the text and the image are still in the prompt input
