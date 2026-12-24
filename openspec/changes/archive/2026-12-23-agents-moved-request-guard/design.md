# Design

## Decisions

### 1. The point pressed is judged, not the request's move

A click is aimed at what was on screen a moment before it. So the question is what was at the pressed point, not whether the request moved. A press at a point, on a button drawn there now, counts when all through the last half second (`HOLD`):

- that same button (conversation, asker, entry, and option) was at the point or within three times its own height of it (`REACH`, about four lines of text), and
- no other button of a pending request was at the point.

This is simpler than "a request that moved within the last half second", which needs a cause for each move, and it is stronger:

- **Text arriving needs no exception.** It moves a request a line at a time, so its button stays near. A held-back rule by movement would have to tell text from other rows that grow, or make a request unanswerable while the agent writes.
- **A request that has just come** was at no place half a second ago, so it is covered by the same test, under a resting pointer or not.
- **A request that kept its place** while another went takes a press at once.
- **Any large move is caught** whatever its cause, such as a row that grows by many lines, or another row of the zone.

What it lets through: a request that slides by less than the reach onto a point where no request's button was. No click meant for another request can land there. One meant for a line of text next to it could.

The reach also bounds streaming. Text that moves a request by more than about four lines in half a second holds its buttons back. Nobody can aim at a button that moves so fast, and the keyboard still answers it.

A button of the same request counts as another button: in a narrow zone the buttons wrap, and a small move can put `Allow once` where `Reject` was.

### 2. The person's own scroll and resize move the history

A scroll moves what is under the pointer, and the person knows it. The history moves with it: each button's past places shift by what the scroll moved it, and one that came into view counts as having been there. What slid just before the scroll is still held back, at its new place. The history isn't simply dropped, or a touchpad's last tick of a scroll would let the click through.

When a request came or went in the same frame as a scroll, the frame counts as no scroll, since the two moves can't be told apart.

`MessageScroller` counts its scrolls, so the view can tell a scroll from an end that is followed. A resize is the window's size. A zone that grows because its neighbour closed counts as a move: that may not be the person's doing.

### 3. A press held back is stopped as the pointer goes down

Focus moves as the button goes down, so that is when the press is judged. It is stopped in gpui's capture phase, over the button alone, so what is drawn over a request (a menu, a sheet) is pressed as ever. The zone tree makes an inactive zone active in the same phase, before the button is reached, so it asks first. The release then has no press to complete.

Keys and assistive technology don't come as a pointer press, so nothing needs to let them through. The double click's rule stays: a second click of a run asks nothing, however slow the server is to settle the first.

### Layers

`model/request_places.rs` is pure: frames, points, and times are values (fcis R1, R2). `view/request_guard.rs` gathers a frame and reads the executor's clock. `Confirmation` in `brindle-ui` knows nothing of the rule: it reports where its buttons are and asks its owner. The proposal expected no change to `brindle-ui` and the check in `asks.rs` and `children.rs`. Only what paints a button knows where it is, and the rule covers the conversation's own requests too.

A frame costs the buttons it draws, and the history holds the distinct layouts of half a second, so nothing grows with the conversation (process R14).

### Design system

| Part | Follows | Difference |
| --- | --- | --- |
| A request's buttons | Confirmation, https://ui.shadcn.com/docs/ai-elements/radix/confirmation | none drawn; a press may be held back, with no sign of it (the user's decision, 2026-12-23) |

## Risks / Trade-offs

- **A dropped click can puzzle**, since nothing shows why. It takes a click within half a second of a change. If it does puzzle, a brief muted state of the buttons is the likely answer, as a gap to approve.
- **Clicks repeated fast stay dropped.** Clicks closer together than the system's double-click time are one run, of which only the first asks. After a press is held back, the next one that counts is the first after a short rest.
- **The bound is a judgment.** Half a second is about the time to see a change and stop a click. It is one constant.
