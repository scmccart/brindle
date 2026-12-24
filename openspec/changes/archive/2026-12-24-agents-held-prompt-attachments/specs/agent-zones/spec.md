## ADDED Requirements

### Requirement: What a held prompt takes with it
A prompt held until its session is set up, or held again because the agent wasn't ready or needed a login, SHALL go with the attachments that were in the input's row at its enter. One attached afterwards SHALL stay for the next prompt. One removed from the row before the prompt goes SHALL NOT go with it, and a prompt left with neither text nor a pasted attachment SHALL NOT be sent. Deleting a pasted attachment's marker SHALL NOT change the prompt.

#### Scenario: Attached after the enter
- **WHEN** the session isn't set up yet, and the user attaches `a.rs`, types `early`, presses enter, and attaches `b.rs`
- **THEN** once the session is set up `early` goes with `a.rs` alone, and `b.rs` stays in the row

#### Scenario: Removed while held
- **WHEN** `early` is held with `a.rs`, and the user presses the remove mark of `a.rs`
- **THEN** `early` goes without `a.rs`

#### Scenario: Held again
- **WHEN** `early` went with `a.rs`, the user attached `b.rs` since, and the server refuses `early` because the agent asked for a login
- **THEN** after the login `early` goes with `a.rs` alone

#### Scenario: Only a pasted text, removed
- **WHEN** a held prompt is a pasted attachment's marker alone, and the user presses that attachment's remove mark
- **THEN** nothing is sent when the session is set up, and the next enter sends what the input then holds

#### Scenario: A launch's prompt
- **WHEN** the user runs `brindle agent Agent -p hi` and attaches `a.rs` before the session is set up
- **THEN** `hi` goes without it, and `a.rs` stays in the row

## MODIFIED Requirements

### Requirement: Attachments in the prompt input
An agent zone SHALL show the attachments waiting to go with the next prompt as a row of items above the prompt input's text, each with its kind, its name and, for text, its size. Sending the prompt SHALL send them with it and clear them once the server accepts it; one attached after its enter SHALL stay for the next prompt, and a refused prompt SHALL keep its attachments. Blank text SHALL NOT be sent, unless it holds a pasted attachment's marker. The items SHALL NOT be keyboard stops.

#### Scenario: Sent with the prompt
- **WHEN** the prompt input holds one text attachment and the user types `why?` and presses enter
- **THEN** the agent receives the prompt with the attachment, and the input has neither text nor attachments

#### Scenario: Attached during the send
- **WHEN** a prompt's text attachment is still being sent to the server and the user attaches the file `late.rs`
- **THEN** the prompt goes without `late.rs`, which is still in the prompt input's row once the prompt is accepted

#### Scenario: Attachments need words
- **WHEN** the prompt input holds an attachment and no text, and the user presses enter
- **THEN** nothing is sent, and the attachment stays

#### Scenario: A marker alone
- **WHEN** the prompt input holds only the marker of a pasted attachment, and the user presses enter
- **THEN** the agent receives the attachment alone, with no text

#### Scenario: Refused
- **WHEN** the server refuses a prompt that has an attachment
- **THEN** the text and the attachment both stay, with the reason beside the input
