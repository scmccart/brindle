# Design

## Context

See proposal.md for why. What the code does today:

- **Uploads.** `client/upload.rs` (`Uploads`, pure) sends one upload at a time on a connection, in pieces of `MAX_PIECE` (1 MiB less 36 bytes). `Connection::upload_written` sends the next piece when the writer thread has written the last one. Written means that the pipe to `ssh` took it. `ssh` takes in up to its channel window, 2 MiB, before the far `sshd` has read any of it. So more than 2 MiB is on its way, and a key press goes behind all of it.
- **Downloads.** A zone asks for a piece of at most 1 MiB with `AGENT_READ_ATTACHMENT` and asks for the next when it came (`SentModel::next_read`), one read at a time for each zone. So one zone puts at most 1 MiB in front of an echo, and three zones 3 MiB. On a fast link the wait for each next question wastes time.
- **Everything else is small or paced already.** The core stops reading terminals and requests of a client with more than 1 MiB queued (`process R9`). That mark protects the core's memory. It is far above what a slow link carries in a tenth of a second.
- **The relay** copies whole frames both ways, and each side counts the other as alive by whole frames (Brindle for 30 s, the relay for 60 s). By that arithmetic, a frame of 1 MiB ends the link of a remote under about 280 kbit/s down or 140 kbit/s up. This was read from the code, not measured. Smaller pieces remove it.

## Measurements

Taken on 2026-12-24 with the code of `51c35fc8`, before anything was designed. A client that uses Brindle's own `Uploads` and thread layout types into a `cat` in a terminal session while files go to or from an agent session, through `brindle-remote relay`. The link is a program that carries a set number of bits a second with a 20 ms delay each way, and holds 256 KiB that it hasn't sent. It stands between real `ssh` and `sshd`, in a container with no network. Times are from a key press to its echo, in ms, as median / 90th percentile / longest. One run for each setting.

| Link and transfer | Today | Paced prototype | Speed today → paced |
| --- | --- | --- | --- |
| 2, 10, and 100 Mbit/s, no transfer | 41 / 41 / 42 | | |
| 2 Mbit/s, upload | 9,286 / 12,081 / 12,818 | 86 / 129 / 152 | 1.98 → 1.83 Mbit/s |
| 2 Mbit/s, download | 2,147 / 3,796 / 4,257 | 79 / 132 / 186 | 1.96 → 1.61 |
| 2 Mbit/s, three zones reading | 10,357 / 12,164 / 12,643 | 75 / 109 / 151 | 2.09 → 1.62 |
| 10 Mbit/s, upload | 1,887 / 2,454 / 2,591 | 73 / 105 / 111 | 9.60 → 9.31 |
| 10 Mbit/s, download | 451 / 808 / 875 | 77 / 98 / 108 | 9.22 → 9.29 |
| 10 Mbit/s, three zones reading | 2,088 / 2,460 / 2,577 | 77 / 101 / 115 | 9.68 → 9.40 |
| 10 Mbit/s, upload and download | 1,094 / 2,565 / 3,340 | 80 / 106 / 148 | 11.9 → 10.2 (both together) |
| 100 Mbit/s, upload | 195 / 278 / 305 | 74 / 83 / 111 | 73 → 66 |
| 100 Mbit/s, download | 74 / 120 / 139 | 71 / 85 / 97 | 57 → 69 |
| 100 Mbit/s, three zones reading | 232 / 275 / 293 | 79 / 82 / 88 | 83 → 78 |

What they say:

- **The problem is as large as the user feared, and uploads are the worst of it.** One image sent with a prompt is worse than one download. Several zones reading are as bad as an upload.
- **At 100 Mbit/s it is small.** The change is for home uplinks, hotel networks, and phones.
- **Smaller pieces alone don't help** (decision 3).
- **Without `ssh`,** as for a container, an upload at 10 Mbit/s made a key wait 0.67 s. A container is usually on this machine, so its link is seldom that slow.

**As built.** The same setup on the same day, once the change was built, with the client driving the real `Uploads`, `Reads`, and `Pacer` against the real core. "Today" was run again beside it, on the unpaced lane, and came out as above. Every byte read was checked. One run for each setting. Other work went on on the machine, a load of 1 to 6 on 16 threads.

| Link and transfer | Today | As built | Speed today → as built |
| --- | --- | --- | --- |
| 2, 10, and 100 Mbit/s, no transfer | 42 / 44 / 46 | 42 / 42 / 44 | |
| 2 Mbit/s, upload | 9,372 / 12,136 / 12,927 | 93 / 140 / 178 | 1.97 → 1.84 Mbit/s |
| 2 Mbit/s, download | 2,142 / 3,797 / 4,231 | 83 / 120 / 183 | 1.95 → 1.66 |
| 2 Mbit/s, three zones reading | 10,353 / 12,190 / 12,663 | 74 / 123 / 167 | 2.09 → 1.52 |
| 2 Mbit/s, upload and download | 8,319 / 14,764 / 16,495 | 80 / 128 / 207 | 2.47 → 2.19 (both together) |
| 10 Mbit/s, upload | 1,881 / 2,421 / 2,589 | 85 / 107 / 122 | 9.53 → 8.81 |
| 10 Mbit/s, download | 468 / 821 / 888 | 73 / 105 / 121 | 9.20 → 8.84 |
| 10 Mbit/s, three zones reading | 2,101 / 2,475 / 2,585 | 83 / 111 / 136 | 9.65 → 8.80 |
| 10 Mbit/s, upload and download | 1,137 / 2,607 / 3,383 | 82 / 106 / 130 | 11.8 → 9.7 (both together) |
| 100 Mbit/s, upload | 213 / 270 / 317 | 72 / 84 / 86 | 70 → 67 |
| 100 Mbit/s, download | 82 / 134 / 138 | 70 / 85 / 110 | 57 → 73 |
| 100 Mbit/s, three zones reading | 242 / 286 / 311 | 81 / 85 / 99 | 82 → 80 |
| 100 Mbit/s, upload and download | 130 / 283 / 386 | 73 / 92 / 146 | 85 → 100 (both together) |

**The app itself,** by decision 10's performance case at 10 Mbit/s (key press to the echo's arrival, 30 keys, headless; the pipe holds 256 KiB, without `ssh`'s 2 MiB):

| Brindle | Without attachments (p50 / p95 / longest) | While 40 MiB of attachments go |
| --- | --- | --- |
| `main` (`a9fdfde6`) | 41 / 42 / 42 | 818 / 891 / 898 |
| As built, two runs | 41 / 41 / 41 and 41 / 42 / 42 | 68 / 95 / 104 and 70 / 102 / 104 |

**What the setup leaves out.** Real TCP: its send buffer, and queues in routers. `ssh`'s 2 MiB window bounds what those can add to an upload, since it counts everything `sshd` hasn't taken: letting the simulated link hold 1 MiB in place of 256 KiB changed nothing (1,889 ms against 1,887). For a download the 1 MiB piece is the bound. Lost packets and a link shared with other programs weren't simulated either.

## Goals / Non-Goals

**Goals:**

- A key press or its echo waits about 0.1 s at most behind Brindle's own file transfers, on links from about 1 Mbit/s.
- Transfers stay about as fast as they are.
- Every decision is a pure function of values and a time passed in.

**Non-Goals:**

- A second connection (decision 9).
- Pacing what isn't a file: a terminal's output, an attach's replay, a conversation's pages. A long conversation's replay can hold up an echo in the same way, once, when a tab is opened. If that turns out to matter, the core can send pages by the same pacer's rule. This change doesn't measure it.
- Waits that other programs on the same link cause.

## Layers

| Part | Kind | Where |
| --- | --- | --- |
| How much may be on its way (`Pacer`) | pure, takes `now` | new `src/server/client/pace.rs` |
| Which upload piece goes next | pure | `src/server/client/upload.rs` |
| Which read goes next, and putting its pieces in order (`Reads`) | pure | new `src/server/client/reads.rs` |
| Reading the clock, queueing frames, telling the zones | shell | `src/server/client/connection.rs` |
| Which copy a zone wants, and how much of it was taken | pure | `src/agent/model/{sent,pictures,attach}.rs` |
| Acknowledging a piece, reading a range | shell | `remote-agent/src/server/core/kept.rs` |
| Whether the core offers it | pure | `remote-agent/src/server/core/policy.rs` |
| The messages | codec | `remote-protocol/src/client.rs` |

No crate reference, platform `cfg`, or seam is added. `pace.rs` and `reads.rs` join `PURE_MODULES` and `fcis`'s table.

## Decisions

### 1. The sender learns what arrived from the core

An upload's pieces are acknowledged: the core answers each with `AGENT_UPLOAD_GOT { session, upload, got }`, `got` being the bytes of that upload it has handled. For a download, the answer to a read is the acknowledgement. Either way Brindle knows, for each piece, when it asked or sent and when the news came back: the piece's trip.

- **Every piece is answered,** also one that comes after the upload failed, or after its session was detached or ended. The client counts each until then, and one that was never answered would narrow the window for good. So the core keeps which upload a connection asked about apart from the upload itself, until its end, the next begin, or the connection's.
- **Rejected: bytes written.** That is today's rule, and the measurements show how wrong it is over `ssh`. `process`'s anti-patterns warn of "an ack message to prove an ordering the transport already gives". This one proves a time of arrival, which the transport doesn't give.
- **Rejected: a credit window** that the core opens as it reads. The core doesn't know the link's speed, so it would need the same measuring on the other side, for no gain.
- **Rejected: timing what exists.** Only the start and the end of an upload are answered, seconds apart.
- **Rejected: asking the operating system** how much of a socket is unsent. The socket belongs to `ssh`, and what `ssh` holds itself isn't in it.

### 2. The target is a waiting time, and the window follows it

`Pacer` keeps a window: the most bytes that may be on their way. One for uploads and one for downloads, for each connection.

- **What a trip says.** The shortest recent trip is the link's own delay. What a trip takes beyond that is time spent waiting in queues.
- **The rule.** Once for each window's worth of arrivals: `window = window × (shortest + 40 ms) / trip`, by at most a factor of 2 up or down. It grows only when the window was what held the transfer back. If nothing waits, it grows. If pieces wait longer than 40 ms, it shrinks. It settles where they wait about 40 ms.
- **Why 40 ms and not 100.** A key also waits for the piece in front of it, and the window overshoots for a moment when a transfer starts. With 60 ms the prototype's 90th percentile at 2 Mbit/s was 192 ms, with 40 ms it was 129. At 40 ms a download at 2 Mbit/s takes about a fifth longer than today (with 60 ms, a tenth), and three zones reading there lose 27 % of their speed as built. At 10 Mbit/s a transfer one way was at most 3 % slower in the prototype and is up to a tenth slower as built. At 100 Mbit/s an upload is 5 % to a tenth slower and a download faster.
- **Bounds.** It starts at 16 KiB, never goes under 8 KiB, and never over 2 MiB. More than 2 MiB can't be on its way over `ssh`, and would wait in the core and reach its marks. One piece is always allowed when nothing is on its way, so a transfer always goes on.
- **Measuring the link's own delay again.** The shortest trip is kept for 10 s. Then the window goes to its floor until the pieces sent since have arrived, and their shortest trip is the new one. Otherwise a link that became slower would look like one long queue for ever. In the simulation this costs about 2 % of the speed at a 40 ms round trip.
- **After a pause.** A window that nothing used for 10 s starts over at 16 KiB. The network may be another one by then, and a window of 2 MiB that was right for it would put 8 s in front of a key at 2 Mbit/s before the first answer says so. (Found while building.)
- **A simulation** with this rule over 0.25 to 1,000 Mbit/s and round trips of 10 to 150 ms kept the longest wait under about 180 ms from 1 Mbit/s up, the median under 71 ms, and used at least 79 % of the link up to 100 Mbit/s. Above that the 2 MiB bound is what holds a long link back, as `ssh`'s own window does today.

**Rejected: a fixed window,** such as 128 KiB. It is half a second at 2 Mbit/s and a quarter of a 100 Mbit/s link. **Rejected: a setting for the speed.** Nobody knows it, and it changes with the network.

### 3. Pieces are a quarter of the window

Between 4 and 64 KiB, so that four are on their way and an arrival says something several times in each window. Their headers cost at most 1 %.

Smaller pieces alone don't suffice. Measured with 64 KiB pieces and no window: an upload at 10 Mbit/s still made a key wait 1.7 s, since `ssh` takes the pieces as fast as they come. A download became quick to type over (48 ms) but fell to 5.5 Mbit/s of 10, and to 11 of 100, waiting a round trip for each piece.

### 4. Downloads: a zone reads a copy, the connection asks for its pieces

Today a zone asks for each piece itself. Now it asks the connection for a copy from an offset to its end, with a purpose: `Shown` (the open image, or an opened attachment), `Download`, or `Thumbnail`. `Reads` splits every zone's read into wire reads, each as long as the pacer says, takes the first purpose that has one waiting, and goes round the zones of that purpose. The pieces reach the zone in order under its one request.

- **The zone's own order stays** (`SentModel::wanted_read`): one read at a time, the open image's first. A read that gives way is dropped, and goes on later from where the copy was. What is new is that the order also holds between zones.
- **A zone that is behind.** The zone says how much it took: a picture's piece at once, a download's once it is written. `Reads` asks for no more of a read while over 4 MiB waits to be taken, until under 1 MiB does (`process R9`). The first plan had the zone hold and resume a download itself. But its pieces pass through the zone's event queue first, which nothing would have bounded while the UI thread was busy, and the same holds for a picture of 50 MiB. This way one rule bounds both, and an unpaced read keeps today's: the next piece once the last was taken.
- **Only what is shown.** An opened text shows its first 256 KiB, so its read ends there and not at the copy's end.
- **A short answer,** which no core gives before a copy's end, leaves a gap. What was asked for after it is thrown away and asked for again. An answer that can't follow goes to the zone as it is, which fails the read with today's words.
- **Not wanted any more.** The zone drops its read. `Reads` asks for nothing more of it. Answers still on their way are counted by the pacer and thrown away. A zone that is closed or detached drops its reads and stops its uploads first.
- **The session is over** (it exited, a reconnect's list lacks it, or its id went to another). Its zone no longer says what it takes, so a read that waits for that would keep the connection in use for good. Its uploads and reads go with it, and the zone is told. (Found in review.)

### 5. Both directions

Each direction has a pacer. A trip crosses both ways, so with an upload and a download at once each sees the other's queue and gives way a little: on a link of 10 Mbit/s each way they carried 10.2 Mbit/s together, where today's code carries 11.9. The echo's median was 80 ms, against 1.1 s today. The core could stamp its own clock on each answer, so that each way's wait is told apart. That is left out until someone misses the speed.

### 6. A local server, and an older one

`Lane` is `Unpaced` or `Paced(Pacer)`, chosen when a link comes up: paced for a relay whose `WELCOME` says `paced`. An unpaced lane is today's code: 1 MiB pieces, the next when the last was written, one read at a time for each zone, and nothing asked of the core. So a local agent pays nothing, and a pacer that waits for an acknowledgement nobody sends can't be built (`types R1`).

A container's link is a relay too, so it is paced. Its window reaches 2 MiB within about ten round trips of under a millisecond each.

### 7. A stop, a stall, and a lost link

- **A stop** sends the upload's end at once, as today. It used to wait behind everything on its way: 9 s at 2 Mbit/s. Now it arrives within about 0.1 s. The pieces still on their way are counted until they are acknowledged.
- **A stall.** No acknowledgement, so nothing more goes. No timer is needed: the pacer acts only when something arrives. When the network is back, trips are long, and the window shrinks and grows again. Brindle ends a silent link after 30 s, as today. Heartbeats aren't paced.
- **A lost link** takes its pacers with it, and a new link starts at 16 KiB. Pieces that were still queued for the lost one aren't written to the next, where nothing would count them. Uploads and sent-file reads fail, as today. A read of the user's own attachment goes on from what arrived, on a link of either kind. (Today it waits for the next link only if it hadn't gone out yet, and otherwise its row says that the attachment is no longer kept, which isn't so.)
- **An upload asked for while there is no link** begins on the next, once that link's lane is known, since its begin says whether pieces are acknowledged.
- **A core restart** ends the link, so it is the same. Nothing is kept in the core, the holder, or a checkpoint (`process R2`). A Brindle crash changes nothing.
- **A failed upload** (too long, or not its type) is still acknowledged, so the window doesn't fill with pieces nobody answers. Its end says why it failed.

### 8. The messages

Client protocol 4 hasn't been released, so it is amended in place, as earlier changes did:

| Message | Change |
| --- | --- |
| `WELCOME` | `paced`, left out when false, set only on protocol 4 |
| `AGENT_UPLOAD_BEGIN` | `acks`, left out when false |
| `AGENT_UPLOAD_GOT` (52, core → client) | new, binary: session (`u32`), upload (`u64`), got (`u64`) |
| `AGENT_READ_ATTACHMENT` | `length`, left out for "as much as a piece holds" |

Every existing encoding stays byte for byte (`process R5`). A new transcript `client-agent-paced` pins an upload with acknowledgements, one that fails, and reads with a length. The decoder joins `fuzz.rs`. A length of 0 is refused when read. One over a piece is cut to it.

### 9. A second connection stays out

**What it would add.** Files couldn't hold up typing in anything Brindle or `ssh` queues, with no measuring. A lost packet of a file wouldn't stall typing, since TCP delivers each connection in order on its own.

**What it wouldn't.** Both connections share the slow link. A file connection that sends as fast as it can fills the router's queue, and typing waits there too. So files would still need a pacer, or `ssh`'s own marking for bulk traffic and a router that honours it.

**What it would cost:**

- A second login for each remote: another password, one-time code, or touch of a security key. OpenSSH can share one login between connections (`ControlMaster`), but not on Windows, and the shared connection is one TCP connection again.
- Two links that fail apart: a prompt whose upload link is down while its agent's is up, two reconnects, two lines in the tab, two heartbeats.
- A change to the protocol: the core ties an upload to the connection that sent it, a session has one attached client, and two open connections must not share a token (`process R22`). So the second needs a role of its own, and the prompt must be able to name uploads of another connection.

**What would justify it,** as a setting for each remote that is off by default: with this change in place, on a real remote that someone uses, either

- the 90th percentile of the echo during a transfer is more than 100 ms above that without one, and the remote's link loses packets (1 % or more); or
- a transfer runs at under half the speed of `scp` to the same host.

The performance case of decision 10 and the same typing test on a real remote give both numbers.

### 10. Tests

- **Pure parts:** unit tests in `pace.rs`, `reads.rs`, and `upload.rs`, with made-up times.
- **The echo's delay, without a clock.** A simulated link in `pace.rs`'s tests: a queue, a rate, and a delay, stepping a made-up `Instant` from event to event. It drives the real `Uploads`, `Reads`, and `Pacer`, and sends a key every 50 ms. For each rate from 1 to 100 Mbit/s and round trips of 10, 40, and 100 ms it asserts that a key's wait behind files stays under 0.2 s and its median under 0.08 s, and that at least three quarters of the link is used. All of that is simulated time, so the machine's speed can't change it (`testing R8`). The same simulation with an unpaced lane and `ssh`'s 2 MiB must show over a second at 10 Mbit/s, so the test is known to catch the fault.
- **The connection:** with the fake relay of `connection.rs`'s tests, that no more than the window goes out while nothing is acknowledged, that a local link asks for no acknowledgement, and that a lost link starts over.
- **The core:** real-process tests in `remote-agent/tests/agents/`, for acknowledgements in order and reads with a length.
- **A performance case:** `remote-latency-upload` in `docs/reference/perf.md`. A stand-in `ssh` on the case's `PATH` runs the helper's relay behind a 10 Mbit/s, 40 ms pipe, a prompt with eight attachments of 5 MiB is sent, and `--latency-bench` types in a terminal of the same remote. (One image takes 4 s, in which an unpaced link answers five keys. The bench needs more.) `remote-latency-upload-idle` is the same without attachments. It reports numbers and never fails (`testing R14`). It belongs there because only it has the app's own threads, and because it is what decision 9 asks for.

### 11. Order

This change goes first. It fixes the worst case, uploads, which small thumbnails don't touch, and it bounds what any number of zones can do. `agents-small-thumbnails` then makes pictures show sooner. Neither makes the other unneeded: with pacing alone, six photos of 3 MiB still take 16 s to show at 10 Mbit/s, and with small thumbnails alone, sending one image still makes typing wait 2 s.

## Failures shown

Nothing new can fail. An acknowledgement for no upload, or an answer to no read, is dropped with a line in the log. An answer out of step fails that read with today's words.

## Design system

The upload's progress and the download's row look as they do. Only what the numbers count changes for the upload.

## Risks / Trade-offs

- **Files give way to a terminal that floods.** While `cat` of a huge file fills the link, a download sees long queues and shrinks to 8 KiB at a time, until the next measuring of the link's delay. The terminal's flood itself makes an echo wait, as today. → Accepted: output on the screen is what the user looks at.
- **A link whose delay jumps about,** such as a phone's, reads as queues and slows a transfer. → The floor keeps it going, and the 10 s measuring corrects it. The performance case can be run with such a link.
- **More messages:** at 10 Mbit/s about 50 acknowledgements of 25 bytes a second, and as many opens of the file being written. → Neither showed in the measurements.
- **Long round trips:** for the first second or so on a link of 150 ms, a key can wait up to 0.18 s. → Accepted.
- **The prototype isn't the implementation.** It paced both ways inside the measuring client, and used an unrelated answer of the core as the acknowledgement. → Measured again as built ("Measurements"): the echo is the same, and transfers at 10 Mbit/s are up to a tenth slower instead of 3 %.

## Migration Plan

Nothing to migrate. Without `paced` on either side everything works as today, so the helper and Brindle can be upgraded in either order.

## Decisions for the user

Decided on 2026-12-24: the user approved the change with every recommendation below. On the same day the user saw the numbers as built ("Measurements") and accepted them, with the largest loss among them: three zones reading at 2 Mbit/s get 27 % less through.

1. **How long may typing wait behind a file?** Recommended: about 0.05 s usually and 0.1 s at most. Files going one way then take at most a tenth longer than before from 10 Mbit/s up, and about a fifth longer when they go both ways at once. At 2 Mbit/s one file takes up to a fifth longer, and three zones reading together over a third (27 % less speed). Allowing 0.2 s would make the wait for one file a tenth.
2. **Should files give way to a terminal that prints a lot?** Recommended: yes. A download nearly pauses while a terminal floods the connection.
3. **Should this be a setting?** Recommended: no. It measures the link by itself, and local agents aren't affected.
4. **Should an upload's progress count what the server has?** Recommended: yes. Today, at 2 Mbit/s, it can say that everything was sent almost 10 s too early.
5. **Leave out a second connection for files, until numbers ask for it?** Recommended: yes. It would mean logging in twice for passwords, codes, and touch keys, and files would still have to be slowed down. Decision 9 names the two results that would change that.
6. **Add a performance case with a slow link?** Recommended: yes, one, which only reports numbers.
7. **Do this before the small thumbnails?** Recommended: yes. It fixes the longest waits.
