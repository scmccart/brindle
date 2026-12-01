# Design

## Context

See [proposal.md](proposal.md) for motivation. `src/notify/mod.rs` currently imports `Workspace` and `Terminal`: `Request` carries `WindowHandle<Workspace>` to call `workspace.show_tab`, and `ProgramNotice` carries `WeakEntity<Terminal>` to write OSC 99 replies (`answer_alive`, `close_program`, `on_reply`). That creates two upward dependencies from `notify/` to `terminal/` and `workspace.rs` (`docs/c4/3-components-app.md`, "Layering").

## Goals / Non-Goals

**Goals:**
- Retire both upward references from `notify/` (`terminal/` and `workspace.rs`) so `notify/` carries only plain identities and returns or emits values (`fcis R9`, `types R3`).
- Keep `BRINDLE_NOTIFY_LOG` lines, OSC 99 reply/close/alive behavior, and window activation behavior identical.
- Update `docs/c4/3-components-app.md` and `docs/code-map.md`.

**Non-Goals:**
- Moving `notify::activation` out of `src/notify/`: raising a `&mut Window` with an activation token is already a window-level platform concern with no `Workspace` or `Terminal` reference (`ports R4`).
- Changing notification rate-limiting or policy (`notify/policy.rs`).

## Decisions

- **Decision 1 — Stable identities in `Request` and `ProgramNotice` (`types R3`):**
  - Replace `Request.window: WindowHandle<Workspace>` with `gpui::WindowId` (from `window.window_handle().window_id()`).
  - Replace `Request.tab: u64` with `crate::ids::TabId`.
  - Replace `ProgramNotice.terminal: WeakEntity<Terminal>` with `source: gpui::EntityId` (`notify.terminal.entity_id()`).
  - *Alternative: identify a terminal by `ZoneId` or `(TabId, ZoneId)`.* Rejected: `ZoneId` is allocated per-tab (`ZoneId(1)` in each tab), and a zone can move between tabs, whereas `EntityId` is already the key `Notifier::open: kitty::Open<EntityId>` uses, stays globally unique across tabs, and names no `Terminal` type.
- **Decision 2 — Synchronous OSC 99 answers returned as data (`fcis R9`):**
  - `Notifier::answer_alive(source: EntityId, id: &KittyId, cx: &App) -> String` returns the alive reply text.
  - `Notifier::close_program(source: EntityId, id: &KittyId, cx: &mut App) -> Option<String>` returns the optional close report text.
  - `Workspace::on_zone_tree_event` writes any returned text to `&notify.terminal`.
- **Decision 3 — Asynchronous click and close outcomes via GPUI `EventEmitter`:**
  - Define `pub enum Outcome { Show { window: WindowId, tab: TabId, token: Option<String> }, Report { source: EntityId, text: String } }` and `pub struct NotifyEvents;` (`impl EventEmitter<Outcome> for NotifyEvents {}`) in `src/notify/mod.rs`.
  - `Notifier::init(cx)` creates `events: Entity<NotifyEvents>` and exposes `pub fn events(cx: &App) -> Option<Entity<NotifyEvents>>`.
  - `Notifier::on_reply` updates `Notifier` to compute `Effects` and clone `events`, releases the global borrow, and emits `Outcome::Report` (then `Outcome::Show`) on `events`.
  - *Alternative: per-request callback or channel.* Rejected: `NotifyEvents` fits GPUI's subscription model (`Workspace::new` subscribes once with `cx.subscribe_in`) and matches `fcis R9` (outcomes as values rather than callbacks).
- **Decision 4 — Workspace applies effects:**
  - `Workspace::on_notify_outcome` checks `*target == window.window_handle().window_id()`, calls `self.show_tab(*tab, window, cx)` (updated to take `TabId`) and `notify::activation::raise(window, token.as_deref(), cx)` on `Outcome::Show`, and locates the matching terminal across `self.tabs` (`ZoneTreeView::terminals(cx)`) to write `Outcome::Report`.

## Risks / Trade-offs

- [Terminal closed between `Reply::Action`/`Reply::Closed` and delivery] → Searching `self.tabs` for `t.entity_id() == *source` gracefully finds `None` and logs at debug level, matching the previous `WeakEntity::update` behavior.
- [Notification click arriving when `Workspace` was constructed in a unit test without `Notifier::init`] → `Workspace` stores `Option<Subscription>` from `Notifier::events(cx).map(...)`, keeping unit tests that don't initialize `Notifier` unaffected.
