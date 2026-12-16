# Design

## Decisions

1. **The draft, always** (the user's decision of 2026-12-15). With no method Brindle can run, the prompt can't go from this zone, so a queued one would sit unsendable. Leaving the queue to the user (discard) was the other outcome; it disagreed with the order where the demand comes first.
2. **The client unqueues; the server is unchanged.** The server keeps a waiting prompt through a login demand so that a login the zone runs sends it (`agents-fast-start`, decision 2). It can't tell whether the zone can run a method (`agents-login`, decision 9's withheld methods are the client's), so the zone decides and sends `AGENT_UNQUEUE`, which the server takes in any phase.
3. **Only the launch's prompt, only while it waits.** `Early::Queued(text)` is set when the server answers the handed launch prompt `OK`. It acts only while the agent's state is login-required with no usable method, the session is open, and the server's slot is waiting with the same text, so a prompt of the user's queued later is never touched. It is forgotten when the agent is ready, fails, exits or is lost, or the session ends: the server sent it, or holds it as not sent, which the spec already covers. A typed prompt's text stays in the input until the server takes it, so it needs nothing.
4. **No wait in the tests.** The real-core regression test gates `session/new`'s error on a file the test opens only once the queue row shows the prompt, forcing the order that failed on CI.
