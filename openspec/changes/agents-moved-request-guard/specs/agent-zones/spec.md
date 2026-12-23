## MODIFIED Requirements

### Requirement: A subagent's request in the main conversation
A subagent's pending permission request SHALL show at the main conversation's end as a request there does, its title naming the subagent, with its tool call's detail and its options. Several SHALL show oldest first. Choosing an option SHALL answer it for that subagent. Once it is answered in any conversation, or cancelled, it SHALL go from the main one, and a press meant for it SHALL NOT answer the one that takes its place. It SHALL also show in the subagent's own conversation.

#### Scenario: Asked and allowed
- **WHEN** the main conversation is shown and subagent `Explore` asks to run `npm test`, titled `npm test`
- **THEN** its end shows a request titled `Explore asks to run a command` with `npm test` above its buttons, and once the user presses `Allow once`, `Explore` goes on and the request is gone

#### Scenario: An edit
- **WHEN** subagent `Plan` asks to edit `src/a.rs`
- **THEN** the request in the main conversation shows the change to `src/a.rs`

#### Scenario: Answered in its own conversation
- **WHEN** the user opens `Explore`'s conversation, answers the request there, and goes back
- **THEN** the main conversation no longer shows it

#### Scenario: A double click with another request waiting
- **WHEN** `Explore` and then `Plan` ask permission, and the user double-clicks `Allow once` on `Plan`'s request
- **THEN** `Plan`'s request alone is allowed, though `Explore`'s takes its place under the pointer

#### Scenario: Two slow clicks
- **WHEN** `Explore` and then `Plan` ask permission, the user clicks `Allow once` on `Plan`'s request, `Explore`'s takes its place under the pointer, and the user clicks again 400 ms later
- **THEN** `Plan`'s request alone is allowed, and a click half a second or more after `Explore`'s came there allows `Explore`'s

#### Scenario: Withdrawn under the pointer
- **WHEN** the pointer rests on `Allow once` of `Plan`'s request, `Plan` withdraws it, `Explore`'s takes its place, and the user clicks at that moment
- **THEN** nothing is answered, and keyboard focus stays where it was

## ADDED Requirements

### Requirement: A press on a request that just came under the pointer
A press of the pointer on a pending permission request's button, in any conversation of an agent zone, SHALL count only when, all through the half second before it, that button was within three times its own height of the pressed point, and no other request button was at that point. Enter, space, and a press by assistive technology SHALL always count. The person's own scroll, or resize of the window, SHALL hold nothing back.

#### Scenario: A new request under a resting pointer
- **WHEN** a request comes and its `Allow once` is drawn under a pointer that rests there, and the user clicks within half a second
- **THEN** nothing is answered, and a click after that half second answers it

#### Scenario: While the agent writes
- **WHEN** a request waits while text arrives in the same conversation, moving it by a line every 150 ms, and the user clicks its `Allow once` where it is
- **THEN** the request is allowed

#### Scenario: Another one goes and this one stays
- **WHEN** two requests wait at the conversation's end, the user allows the upper one, which goes, and at once clicks `Allow once` on the lower one, which hasn't moved
- **THEN** the lower one is allowed

#### Scenario: Scrolled under the pointer
- **WHEN** the user scrolls the conversation until a waiting request's `Allow once` is under the pointer, and clicks at once
- **THEN** the request is allowed

#### Scenario: From the keyboard
- **WHEN** a request has just taken another's place, tab brings focus to its `Allow once`, and the user presses enter at once
- **THEN** the request is allowed

### Requirement: A press held back does nothing
A press on a permission request's button that doesn't count SHALL answer nothing, move no focus, make no zone the active one, and change no selection. The request's buttons SHALL look as they always do.

#### Scenario: In an inactive zone
- **WHEN** a request comes under the pointer in an agent zone that isn't the active one, and the user clicks within half a second
- **THEN** nothing is answered, and the active zone and keyboard focus stay as they were
