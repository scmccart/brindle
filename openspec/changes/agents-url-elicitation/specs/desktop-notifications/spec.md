## ADDED Requirements

### Requirement: Link request notifications
An agent zone whose status becomes `blocked` for a link request SHALL raise the notification "Agent question notifications" describes, with the same title, focus rule, rate limits, and replay rule. Its body SHALL be the request's message, cut to its first line, then on a second line the site, ending ` · +N more` when N more of the zone's requests wait. It SHALL NOT hold the address.

#### Scenario: In a background tab
- **WHEN** the agent of profile `Fake`, in a background tab with no manual title, asks to open `https://example.com/login?state=abc` with the message `Sign in to Example`, and nothing else waits
- **THEN** a notification appears titled `Fake needs an answer`, with the body `Sign in to Example` then `example.com`
