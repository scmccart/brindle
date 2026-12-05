# Design

## Context

See proposal.md for why. This design rests on:

- **The reference, read 2026-11-30.** shadcn/ui's AI Elements (https://ui.shadcn.com/docs/ai-elements): 21 patterns, each "a composition of shadcn/ui components that you copy into your project", released 2026-10-14 with two new components, Trace and Code Block (`apps/v4/content/docs/changelog/2026-10-ai-elements.mdx`). The source is https://github.com/shadcn-ui/ui at `c1ead5c92572ce6e95dc7bb3221feaf2b3aa59a7` (main, 2026-11-30): the patterns' docs under `apps/v4/content/docs/ai-elements/radix/`, their code in `apps/v4/examples/radix/<pattern>-*.tsx`, the components in `apps/v4/registry/bases/radix/ui/*.tsx`, and each component's sizes and colours in one of eight style sheets, `apps/v4/registry/styles/style-<style>.css` (Vega, the first, is "Clean, neutral, and familiar", the look `brindle-ui` already follows; the AI Elements docs render their examples in Rhea, which rounds more). The patterns compose these components, among others: Message (`MessageGroup`, `Message align=start|end`, `MessageAvatar`, `MessageContent`, `MessageHeader`, `MessageFooter`), Bubble (`variant` default, secondary, muted, tinted, outline, ghost, destructive; `align`), Message Scroller, Trace (`TraceLine status=running|error|pending`, icon, title, description, collapsible lines), Code Block (`variant` default or destructive, `size` default or sm, header, title, actions, copy button, footer, lines `default|added|removed|highlighted`), Attachment (`state` idle, uploading, processing, error, done; `size`; `orientation`; media, content, title, description, actions, trigger, group), Marker (`variant` default, separator, border), Spinner (lucide `Loader2Icon`, `size-4`), the `shimmer` utility, Item, Empty, Questionnaire, Collapsible, Hover Card, Progress and Input Group.
- **What Brindle has.** `brindle-ui` has components named after AI Elements (`MessageScroller`, `Message`/`Bubble`, `PromptInput`, `Reasoning`, `Tool`, `Confirmation`, `Plan`, `Loader`, `Shimmer`, `Response`, `CodeBlock`, `Diff`), each listing its differences in `ui/README.md` ("AI elements", 24 bullets). It has none of Trace, Attachment, Marker, Spinner (as such), Item, Empty, Questionnaire, Collapsible, Hover Card, Progress or Input Group. `src/agent/view.rs` composes them and styles about a dozen parts itself (the audit's last rows).
- **GPUI 0.2.2** has no CSS: no gradient-filled text, no `content-visibility`, no hover cards, no transitions, and no view caching, so a repeating animation redraws the whole window (`ui/README.md`, "Loader and Shimmer step from the owner's clock"). A long message is several list items so a streamed chunk re-lays out one (`agents-markdown` decisions 5 and 6).

## Why the agent screens drifted

The user asked for the agent screens to follow shadcn/ui and asks why they don't. The causes, with what shows each:

1. **No pinned reference.** `ui/README.md` says "Anatomy and behaviour after shadcn/ui's AI Elements" with no URL, version or commit, and no design names one. So each designer took the reference from wherever they found it, and nobody could check a component against it. The anatomy the repo records is not shadcn/ui's: it compares against parts such as `PromptInputAttachment`'s remove buttons, a tool header that is "a collapsible's trigger" and a plan that "is a card with a collapsible body" (`ui/README.md`, "AI elements"; `ui/src/components/tool.rs`, `plan.rs`), none of which shadcn/ui's patterns have. Its patterns put thoughts, tool calls, plans and to-do lists on one Trace line, which the repo never mentions. shadcn/ui's page has a section "Migrating from AI SDK Elements" that maps an earlier library's files (conversation, prompt-input, attachments, tool, plan, queue, …) onto its patterns, so that earlier library is the likely source, but the repo can't say, because it pinned nothing. `agents-profiles`, which set this anatomy, was proposed on 2026-11-24, six weeks after shadcn/ui released its AI Elements and the components they are made of (2026-10-14).
2. **A written-down difference was as good as following.** The `ui-components` requirement "Components follow shadcn and Radix behaviour" and `.claude/rules/ui.md` say a difference "is listed with its reason in `ui/README.md`; an unlisted difference is a defect". So listing one made it legal. It covers keyboard and pointer behaviour only, not anatomy, sizes or variants. Of the 24 AI-elements differences listed, one cites the user's choice (the permission tint, `agents-zone-attention`).
3. **Designs didn't name the counterpart.** Of the 32 archived `agents-*` designs, three name AI Elements (`agents-profiles`, `agents-markdown`, `agents-markdown-layout-fixes`) and two more name shadcn (`agents-tool-content`, `agents-zone-attention`). The later ones that add UI (`agents-login`, `agents-commands`, `agents-log-paging`, `agents-prompt-context`, `agents-prompt-images`, `agents-file-mentions`, `agents-session-info`, `agents-plans`) put it under "The zone and `brindle-ui` (`ports R2`)", the crate-boundary rule, and grew the nearest component with a setter of its own: `PromptInput::set_suggestions`, `set_footer`, `set_footer_note`, `set_attachments`, the queue row, the reason line's action, `Tool::summary` and `open`, `Confirmation`'s action descriptions. AI Elements' Context, Queue, Attachment and Trace were never weighed: `agents-session-info` decision 5 rejected "a bar (a new component, for the same information)" without looking at Context.
4. **Flags were taken as recommended.** Choices away from the reference were made by the implementer and flagged, then built as recommended without an answer: `agents-markdown-layout-fixes` F1 ("the user didn't choose this": the agent's message keeps a bubble; "Flags F1–F3 were taken as recommended"), `agents-session-info` decisions 5 and 6, `agents-plans` decision 6.
5. **No gate.** `openspec/config.yaml`'s design rules ask for layers, closed enums, wire versions, restarts and architecture citations, nothing about the design system. `docs/architecture/` has no rule on it, so the `architecture-review` skill never checks it, and `tests/architecture.rs` checks only `brindle-ui`'s dependencies and IO. CLAUDE.md doesn't mention shadcn.
6. **The app crate draws its own parts.** `src/agent/view.rs` makes 46 styling calls (`text_size`, `text_color`, `bg`, `border_*`, `rounded`, `opacity`, padding, `font_family`): it sets colours, sizes, borders, padding and opacity on the Earlier row, the working row, notices, the banner and notes, attachment rows and their open state, the picture box, tool locations and marks, the plan's path and omitted line, the login note, the alert's detail and command line, and the drop outline. `.claude/rules/app.md` says "a reusable component, in `ui/`", but nothing stops a one-off.
7. **The instruction lived in one session's memory.** The user's "follow shadcn" correction (2026-11-15, the settings dialog's field heights) is an assistant memory of the main session, about layout and sizing in `brindle-ui`. Designs, subagents and reviews read CLAUDE.md, `.claude/rules/` and `openspec/config.yaml`, which never said it.
8. **The primitives were missing.** Without Collapsible, Hover Card, Progress, Input Group, Trace, Attachment or Marker in `brindle-ui`, each change built a narrower one-off instead of the component AI Elements compose.

## Goals / Non-Goals

**Goals:**
- Every part of an agent zone follows a named shadcn/ui component or AI Elements pattern at the pinned commit, in anatomy, sizes, variants and states, or is a constraint of GPUI or an approved gap.
- Every such part is a `brindle-ui` component; the agent view only composes.
- The repo makes the next UI design name its counterpart, and makes review and a test catch one that doesn't.

**Non-Goals:**
- Building anything for a gap beyond the answer the user gave it ("Gaps" below, all 17 answered on 2026-12-03).
- Window chrome (tab strip, zone headers, palettes, the settings dialog, the close and link confirmations). The guard binds them when they are next changed (`design-system.md`'s scope, decision 12); this change touches only the zone header's spinner.
- Behaviour that isn't the look: what is sent, kept, fetched, bounded or restored. No wire message, config key or state file changes, and the terminal server is untouched, so a core restart, a Brindle crash and an upgrade do to the zone what they do today (`process R1`–`R3`, `R12`).
- Syntax highlighting, Markdown math and diagrams, and drawing images an agent sends (G12 below: plain code here; the follow-up change `agents-code-highlighting`, proposal only, weighs the dependency and where it lives).

## Layer map

| Part | Kind | Crate and module |
| --- | --- | --- |
| Closed state types of the new components (`TraceStatus`, `BubbleVariant`, `AttachmentState`, `CodeLine`, `MarkerVariant`) and their pure helpers (a progress share clamped to its track, a hover card's open and close from pointer times) | pure | `brindle-ui`, beside each component |
| Bubble, Message parts, Trace, Attachment, Marker, Spinner, Progress, Hover Card, Input Group, Code Block lines | components (elements; `PromptInput` stays an entity) | `brindle-ui`, `ui/src/components/` |
| Mapping the zone's model onto component states: a tool call's status and exit onto a trace line, a thought onto Reasoning's, a plan onto steps, usage onto Context, an answered permission onto a line | pure, unit-tested (`fcis R1`, `R5`, `R8`) | `brindle`, `src/agent/model/` beside what each maps (`usage.rs`, `plan.rs`, `blocks.rs`), and `src/agent/tool.rs` |
| Composing the zone | shell (`AgentView::render` and its item renderers) | `src/agent/view.rs` |
| The guard's checks | test | `tests/architecture.rs` |

No crate reference changes and `brindle-ui`'s closed list stays `gpui` and `log` (`ports R1`–`R3`): every new component is drawn with gpui's own elements and the crate's icons. A hover card's timing is a pure model fed pointer times by its element (`fcis R2`), as `Follow` is for the scroller.

## The audit

Each part of an agent zone today, what it follows at the pinned reference, and how it differs. "Realign" means this change makes it follow; "constraint" is a GPUI limit, kept and listed; "approved" is a difference the user chose before; "G*n*" is a gap in the next section, waiting for the user. Sizes are the Vega style's unless the row says otherwise.

| Brindle part (today) | Follows | Deviations today | Verdict |
| --- | --- | --- | --- |
| Conversation list: `MessageScroller` (`ui`), items padded `px_3`, parts `pt_1`/`pb_1` | Chat: Message Scroller (viewport, content, items, button) | Scroll button is `outline`, the reference's `secondary` `icon-sm`; turns aren't spaced as Message Scroller's content (`gap-8`); no empty state | Realign button and spacing. Laying out only items near the view is a constraint (gpui `list`, no `content-visibility`) |
| Agent message: `Message` `From::Assistant` in a bordered `Bubble` on the card, filling the row, drawn in `BubblePart`s | Chat, Message: `Message align=start > MessageContent > ` Markdown, no Bubble | A bordered card bubble around the reply (`agents-markdown-layout-fixes` F1, never chosen by the user) | Realign (decision 4) |
| Person's message: muted bubble at the end, up to 80%, `rounded-lg px-4 py-3` | Message: `Message align=end > MessageContent > Bubble variant=muted align=end` (Vega: `rounded-xl px-3 py-2 text-sm leading-relaxed`, `max-w-[80%]`) | Radius and padding | Realign |
| A message's copy button: ghost `icon-xs`, drawn only under the pointer | Message: `MessageFooter` under the content, ghost `icon-sm` buttons in tooltips, always shown, aligned with the turn | Hover-only, smaller | Realign; that it isn't a keyboard stop is G9 |
| Markdown: `Response`, blocks from Brindle's own parser | Message: Markdown (Streamdown), fenced code as Code Block | Own parser, no HTML, images, math or diagrams; table columns equal-width | Constraint: `brindle-ui`'s closed dependency list (`ports R3`) and gpui's lack of table layout; listed |
| Code block: `CodeBlock`, label and always-shown copy above code on the muted surface | Code Block: `CodeBlockHeader > CodeBlockTitle` + `CodeBlockActions > CodeBlockCopyButton` (ghost `icon-xs`); default variant `border-input`, no fill in light, `input/30` in dark, `rounded-lg`, content `px-4 py-4 leading-relaxed`; `size=sm`; `wrap` | Muted fill; header layout; no small size; no highlighting | Realign; highlighting is G12 |
| Thought: `Reasoning`, lucide `brain`, "Thought", chevron, pointer-only trigger, open while streaming and closed once another entry follows | Reasoning: `Trace > TraceCollapsible > TraceCollapsibleTrigger > TraceLine`; running: spinner, "Thinking", `status=running` (shimmer); done: `circle-check`, "Thought"; duration as `TraceDescription`; open while running, the person's toggle wins; content under the left rule | Icon, titles, no shimmer, content not under the rule, no duration | Realign (decision 5); duration is G7; stops G9 |
| Tool call row: `Tool`, a bordered row (`rounded-md border px-3 py-2`) with icon, title, summary, badge `pending`/`running`/`done`/`failed`, chevron | Tool and Terminal: a `TraceLine` with icon, title, description; `status` running (shimmer), pending (dimmed), error (destructive), none when done; a `TraceCollapsible` once it has detail; Terminal: a non-zero exit is `error` | Border and badge; status as words; a failed command's exit isn't `error` | Realign (decision 5) |
| Tool detail: separate list items (a `Diff`, `CodeBlock`s for output, title and raw value, a muted mono list of locations, marks) | Tool, Terminal: `TraceCollapsibleContent > CodeBlock size=sm > CodeBlockContent wrap` (`max-h-64`); a diff as Code Block `added`/`removed` lines; nested trace lines | `Diff` is its own component with green and red tints and two number columns; locations and marks styled in the view; no height cap | Realign (decision 6); the two number columns are G11; uncapped height G8; splitting into list items is a constraint (streaming cost, `agents-tool-content`) |
| Review row (a `think` call's review) | Tool (a trace line with its description) | As tool rows | Realign with them |
| Permission row: `Confirmation` (alert frame `rounded-lg border px-4 py-3`), destructive tone and tint while pending, the call's detail inside, reject options first; answered, the outcome in the row | Confirmation: `Item variant=outline size=sm > ItemMedia variant=icon` + `ItemContent > ItemTitle, ItemDescription` + `ItemActions > Button outline sm` (deny) then `Button sm` (approve); answered, the part is a Tool line | Alert frame, not Item; tone and tint (approved, `agents-zone-attention`, 2026-11-25); detail inside the request; the answer stays a row of its own | Realign to Item (decision 7); tone approved; detail G3 |
| Login row: `Confirmation` with stacked, described actions; Cancel login | none | — | G1 |
| Phase alert (can't start, exited, needs login): `Alert` with a scrolling detail and a monospace command styled in the view | Alert (component) | Detail box and command line styled in the view | Realign: the parts become `brindle-ui`'s (an alert description, a Code Block `sm` for the command) |
| Banner (reconnecting) and notes: muted `text-xs` lines at 80% opacity | none | — | G5 |
| Notices (entries): `text-xs`, 70% opacity, or the warning or error colour | Marker (a line in the conversation) | Tone | G4 |
| Working row: `Shimmer` in a padded div | Message's typing indicator: `Marker role=status > MarkerContent` with the shimmer | Wrapper styled in the view | Realign to a Marker |
| Earlier row: centred muted row, `Loader` while loading, a pressable destructive line on failure | Checkpoint and Message Scroller's history: `Marker variant=separator` | Styled in the view; failure tone and press | Realign to a separator Marker with a Spinner; failure is G4 |
| `Loader`: lucide `loader-circle`, turned by the owner's clock | Spinner: lucide `Loader2Icon` (the same shape), `size-4`, `animate-spin` | Steps at the owner's 100 ms clock | Constraint (a gpui animation redraws the whole window each frame); renamed `Spinner` |
| `Shimmer`: colour runs between `muted_foreground` and `foreground`, owner's clock | the `shimmer` utility (a gradient over the text) | Runs, not a gradient | Constraint (gpui can't fill text with a gradient) |
| Prompt input: `PromptInput`, a `Textarea` frame, the toolbar under the frame (reason line, submit), footer items in a row below | Prompt Input: one `InputGroup`: `block-start` addon (attachments), `InputGroupTextarea`, `block-end` addon (an outline `icon-sm` add button, option menus from `ml-auto`, submit `icon-sm` default `rounded-full`) | Toolbar and options outside the frame; no add button; submit's look | Realign (decision 8) |
| Submit: `arrow-up` ready, turning `loader-circle` submitted, `square` streaming | Prompt Input: `ArrowUpIcon` idle; "keep the spinner and stop icons for the other statuses" | Size and variant | Realign |
| Reason line and its action (Continue conversation, Conversations…, New conversation) | none | — | G2 |
| Queue row (a queued or held prompt) | none: shadcn/ui's Queue is an agent's to-do list | — | G6 |
| Prompt attachments: chips (icon, name, detail, remove mark), not stops | Prompt Input: `Attachment size=sm` in the `block-start` addon: `AttachmentMedia` icon, `AttachmentContent > AttachmentTitle`, `AttachmentActions > AttachmentAction` (ghost `icon-xs`, `x`) | Chip anatomy | Realign; not stops is G9 |
| Image preview in a chip, scaled whole | `AttachmentMedia variant=image` (square, cover) | Scaled whole, not cover | Realign |
| Session options: "Auto · Opus · Medium" labels under the input, opening the window's palette | Model Selector: an `InputGroupButton size=sm variant=outline` per option (value and chevron) in the `block-end` addon, each opening a `DropdownMenu` of grouped radio items; "keep it on Command if you need search" | Dots, labels and palette | Realign: menus on the buttons; `agent_options` keeps the palette for search and the keyboard. Toggles are G17 |
| Context usage and cost: footer note `Context 7% · 29.8k/400k · $0.20`, warning colour from 80% | Context: `HoverCard > HoverCardTrigger > Button outline sm` reading `7% context`; card: "Context" and `used / limit`, `Progress`, breakdown rows | A text note, no card, no bar | Realign (decision 9); cost, the warning colour and limits are G10 |
| Slash-command and `@` file completion list above the text | none: Suggestion is a row of chips that send their label | — | G13 |
| Plan: `Plan`, a trigger line (chevron, label, count, current step, dismiss mark inside) above the prompt input, starting closed; items with four status marks and a priority mark | Plan: `Trace > TraceCollapsible > TraceCollapsibleTrigger > TraceLine` (`route` icon, "Plan: …", `TraceDescription` "2 of 5 done", `running` while streaming), steps `circle-check` / `circle-dot` (running) / `circle` (pending, dimmed); actions beside the trigger, never inside | Own component; dismiss mark inside the trigger; cancelled and priority marks; placement above the prompt input and closed start (approved, `agents-plans`, 2026-11-25) | Realign (decision 5); placement and closed start approved; cancelled and priority G14 |
| Attachments in the conversation: rows in the person's bubble (icon, name, size, chevron) opening to text or a picture | Attachment in the person's Message | Styled in the view; opening in place | Realign the rows to Attachment; opening is G15 |
| Choosing screen (continue, choose, or start new) | Chat's empty state: `Empty > EmptyHeader > EmptyMedia, EmptyTitle, EmptyDescription` | — | G16 |
| Drop highlight: a transparent border that turns `ring` while files hover | Input Group's focus look | Styled in the view | Realign: the frame's ring |
| Keyboard stops: the prompt, Continue, the queue and permission and login buttons, stop | shadcn/ui: every trigger and button is a stop (Trace: "keyboard … support from the trigger that wraps each line") | Conversation lines, copy buttons, chips, options and the plan are not stops | G9 |

## Decisions

### 1. One pinned reference (the user's, 2026-11-30)

- **Docs:** https://ui.shadcn.com/docs/ai-elements (the Radix pages, `/docs/ai-elements/radix/<pattern>`) for patterns, https://ui.shadcn.com/docs/components for components.
- **Source:** https://github.com/shadcn-ui/ui at `c1ead5c92572ce6e95dc7bb3221feaf2b3aa59a7`: anatomy and props from `apps/v4/registry/bases/radix/ui/`, compositions from `apps/v4/examples/radix/`, sizes and colours from `apps/v4/registry/styles/style-vega.css` (open question 1).
- **Radix base**, because `ui-components` already follows Radix's keyboard and pointer behaviour.
- **Moving the pin** (a newer commit, another style) is a change of its own, which re-runs the audit.
- *Rejected:* tracking `main` (a reference that moves under a review can't be checked); the earlier AI SDK Elements library (not the user's reference, and shadcn/ui's page maps it onto these patterns).

### 2. Three kinds of difference (`design R2`–`R4`, decision 12)

A difference from the reference is one of: a **constraint**, which gpui or a rule of this repo forces (it names the fact: no gradient text, whole-window redraws, `ports R3`'s closed dependency list), listed in `ui/README.md` without approval, the least deviation that meets it; an **approved gap**, which names the change and date the user approved it; or a **defect**. The 24 bullets of `ui/README.md`'s "AI elements" list are re-sorted into these three by this audit; the defects go.

### 3. The components first, and only the variants Brindle uses (`types R1`, `R12`)

`brindle-ui` gains Bubble, the Message parts (`MessageContent`, `MessageFooter`), Trace (line, icon, title, description, collapsible trigger and content), Attachment, Marker, Spinner (`Loader` renamed), Progress, Hover Card, Item (for Confirmation), Input Group (frame, addons, button, text, textarea) and Code Block's line variants, header, title, actions and `sm` size. Each names its counterpart in its module doc. Only variants with a use today are ported (Bubble `muted` and `ghost`; Attachment states `done`, `uploading`, `error`; Marker `default` and `separator`; Item `outline` at size `sm`; Code line `default`, `added`, `removed`), as closed enums matched without `_` arms; porting another later is additive.

- *Rejected:* restyling the existing components in place. Their anatomy is the problem: a `Tool` with a badge can't become a trace line by changing its padding, and the four one-row components (`Reasoning`, `Tool`, `Plan`, the tool detail) are one thing in the reference.

### 4. Messages: no bubble for the agent

An agent's message is `Message` (start) with its Markdown directly in `MessageContent`, as in Chat; the person's is a muted `Bubble` at the end. With no surface behind the agent's text, a message drawn in parts needs no `BubblePart` edges for it, so the parts' straight edges hold by construction; the person's message is one part. `MessageFooter` holds the copy button under the last part, always shown. The `agent-markdown-layout` e2e case, which measures the bubble's right border, measures the code block's frame instead.

- *Rejected:* keeping the bordered bubble (F1 of `agents-markdown-layout-fixes`, which the user never chose and the reference doesn't have).

### 5. One Trace for thoughts, tool calls and the plan

Reasoning, Tool, Terminal and Plan are each a trace line, a collapsible one once it has something to show. The model maps each to a line, purely (`fcis R1`):

| Entry | Icon | Title | Description | Status |
| --- | --- | --- | --- | --- |
| Thought, streaming | Spinner | `Thinking` | — | running |
| Thought, done | `circle-check` | `Thought` | — (G7) | none |
| Tool call | its kind's icon (`terminal`, `file-text`, `pencil`, `globe`, `wrench`, `shield-check` for a review) | the agent's title, one line | the summary (`+12 −3`, `exit 1`, `approved · risk low`) | pending → pending; in progress → running while the turn works, else pending; completed → none, or error when its last command exited non-zero or by a signal; failed → error |
| Plan | `route` | `Plan: ` and the step in progress, else the first pending one (the reference's `Plan: …`); a Markdown plan's title | `3 of 7 done` | running while the turn works and a step is in progress |
| Plan step | `circle-check` / `circle-dot` / `circle` | the item's text | — | none / running while the turn works / pending |

Open state keeps today's owners and rules (thoughts open while streaming and closed once another entry follows, `[agent] tool_details`, `tool_details_when_done`, `plan_details`, the toggle actions); the reference's "the person's choice wins" is already how a pressed row behaves. The plan keeps its approved place above the prompt input. Its dismiss mark moves beside the trigger, as the reference's "buttons cannot sit inside a trigger".

- *Rejected:* keeping `Reasoning`, `Tool` and `Plan` as three components with a shared look: the reference's point is one composition, and three would drift apart again.

### 6. Tool detail through Code Block

A diff is a Code Block `size=sm` whose lines are `added`, `removed` or `default`, its header the path (and the earlier path for a move or copy) with the copy action; command output is a Code Block `sm` as Terminal draws it, its header the command and exit. Locations become nested trace lines (`file-text`, the path, the line as description). The `diff_added` and `diff_removed` tokens go: the reference draws an added line on `muted` with `+` and a removed one on `destructive` at low strength with `−` (risks). A long detail stays split into list items, each part drawn as a piece of one frame (`Diff::joined`'s rule, moved to Code Block), since one element per detail would re-lay out the whole output per chunk.

### 7. Confirmation as an Item

A pending permission is an outline `Item` (`size=sm`): its kind's icon as media, the title, the tool call's description line, and the actions, reject options first as outline buttons and allow options as destructive ones (the approved tone keeps its tint, border and warning icon while pending). Answered, it becomes a trace line: `shield-check` or `shield-x`, the request's title, the chosen option's name (or `Cancelled`) as its description, so the dump's `outcome=` and the spec's "shows the chosen option" hold.

### 8. Prompt Input on an Input Group

One frame: the `block-start` addon holds the attachments, then the text area, then the `block-end` addon with, in order, the add button (an outline `icon-sm` round button opening a menu of Attach File… and Paste Image, the existing actions), the options' buttons (the first `ml-auto`), the Context trigger and submit. The frame shows the ring while the text area has focus and while files hover. The reason line and its actions open the `block-end` addon (G2), the queue row is a muted `xs` Item of its own above the frame (G6), and the completion list a Command list in a popover above the frame (G13). On/off options are Toggles among the option buttons (G17). `PromptInput` stays one entity owning its text area and stops (`fcis R5` is unchanged: its rules stay in the GPUI-free `EditState` and the model). The stops stay today's (G9).

### 9. Context

`Context` (new, plain values in): a Hover Card whose trigger is an outline `sm` button reading `7% context`, and whose card reads `Context` and `29.8k / 400k`, then a Progress bar of the share. With a window of size 0 the trigger reads `29.8k context` and the card has no bar. The model's `usage_note` becomes `context_of(usage) -> Option<ContextShown>` (pure). The dump's `--- usage` line keeps its fields; its `label` is the trigger's text (`command-line` delta). Cost, the 80% warning and the account's limits are Brindle additions (G10, approved): the card ends in a `Cost` footer row, the trigger is drawn in `warning` from 80% or when a limit window warns, and each limit window is a section of the card (its name, a Progress bar, `resets in 2d`). With no usage the trigger reads the cost (`$0.25`), else the nearest limit (`Week 50%`). The `limits_note` model of `agents-usage-claude` gives the windows; the footer note goes.

### 10. Spinner, shimmer and markers

`Loader` becomes `Spinner`; it and the shimmer keep stepping from the window's motion clock (constraint, `agents-zone-attention` decision 1). The working row is a `Marker` whose content shimmers; the Earlier row a separator `Marker` reading `Earlier messages`, with a Spinner while a page is on its way. The zone header's and tab face's spinners are the same `Spinner`.

### 11. The view only composes (`fcis R1`, `R10`; `design R5`)

`src/agent/view.rs` builds components from the model's values and sets no colour, text size, border, radius, opacity, padding or font: the zone's root takes its tokens, rem and fonts from a `brindle-ui` scope, as `RemScope` and `ThemeScope` do. Every decision the look needs (which status, which title, which icon, open or closed) is a pure mapping with unit tests beside the model it reads.

### 12. The guard

- **`docs/architecture/design-system.md` (`design`)**, a normative doc in the others' form (Why, Rules, Anti-patterns, Enforcement, PR checklist), with rules:
  - **R1.** Every part a person sees MUST follow a named shadcn/ui component or AI Elements pattern at the pinned reference (`ui/README.md`'s "Reference": the docs URL, the repository, the commit, the base and the style), in anatomy, sizes, variants and states.
  - **R2.** A design that adds or changes UI MUST carry a "Design system" table: each part, the component or pattern it follows by name and docs URL, and every difference with its kind (constraint, approved gap, gap to approve).
  - **R3.** A part with no counterpart is a gap: the design proposes a solution built from shadcn/ui components, and it is not built until the user approves it. An implementer's flag that departs from the reference waits for the user's answer; it is never "taken as recommended".
  - **R4.** A constraint names the gpui fact or repo rule that forces it and is the least deviation that meets it.
  - **R5.** App views compose `brindle-ui` components and set no colours, text sizes, borders, radii, opacity, padding or fonts.
  - **R6.** Each `brindle-ui` component's module doc starts with `Follows:` and its counterpart's docs URL, or `Gap:` and the change that approved it.
  - **R7.** The pin moves only in a change of its own, which re-runs the audit.
- **README rows:** the doc table, "Read by layer" (`ui/**` and the views in `src/**`: design), and the exceptions table: R5 binds the agent view now and every other view when it is next changed, listing the views that predate it.
- **`openspec/config.yaml`:** a design rule ("For a change that adds or changes anything a person sees, include a Design system table … gaps listed for the user, not built until answered (`design R2`, `R3`)") and a tasks rule (a UI task names the component it builds or follows).
- **`tests/architecture.rs`:** `ui_components_name_their_counterpart` (each `ui/src/components/*.rs` but `mod.rs` starts `//! Follows:` with a `https://ui.shadcn.com/` URL, or `//! Gap:` naming a change under `openspec/changes/`, archived or not) and `agent_views_compose_only` (no `.text_size(`, `.text_color(`, `.bg(`, `.border`, `.rounded`, `.opacity(`, padding or `.font_family(` call in `src/agent/view.rs` and `src/agent/view/`, by the existing `offenders` search; its list of views grows as R5's exception shrinks). Each has a planted-offender test, as the error-code check does.
- **Where agents read:** `.claude/rules/ui.md` and `app.md` gain the rule and the pinned URLs; CLAUDE.md's "Architecture rules" lists `design-system.md`; the `architecture-review` skill reads `docs/architecture/`, so review checks it with no change of its own.
- *Rejected:* a rule in `openspec/config.yaml` alone (it reaches designs, not reviews or code); a rule in `ports` (the crate boundary is a different concern, and citing `ports R2` for UI is how designs skipped the question, cause 3); a screenshot comparison against shadcn's site (the toolkits differ; anatomy and sizes are what can be checked).

### 13. The dump (`testing R2`)

Lines describe state, not looks, so they stay: `--- entry … tool … status=…`, `--- working`, `--- plan`, `--- attached`, `--- draft`, `--- option`, `--- prompt`. Two change: `--- usage`'s `label` is the Context trigger's text, and a permission's answered line keeps `outcome=` with the rest unchanged.

### 14. Tests (`testing R1`, `R5`, `R13`, `R16`)

Pure mappings get unit tests in their files. Each new component gets `TestAppContext` tests of its anatomy by `debug_selector` (a ghost bubble has no surface, a running trace line shimmers, an error line is destructive, an Input Group's ring follows its control's focus, a hover card opens and closes from the pure model) and a gallery entry with `--check` scenarios for what keys can drive. The agent view's tests (`src/agent/view/tests.rs`) check the composition. E2e: `agent-markdown-layout` measures the code block's frame, not a bubble; `agent-permission-style` keeps its tint capture on the Item; a new `agent-ai-elements` capture checks, in the `e2e` theme, that the agent's reply has no surface behind it, the person's bubble is muted, and a running tool line has no border. What only a pointer or the eye can check goes on CLAUDE.md's manual list.

## Gaps

Each is something Brindle needs that shadcn/ui's AI Elements don't define. Each proposal is built only from shadcn/ui components. The user answered all 17 on 2026-12-03; each entry ends with its answer, and the spec deltas and tasks build what was approved.

**Governance of Brindle additions (the user's answer for G4, G8, G10, G11, G14: mark and test).** A variant, part or option a component has that its counterpart lacks is a *Brindle addition*. Each is named in its component's module doc on a line `//! Brindle addition (Gn): …`, and listed in `ui/README.md`'s "Brindle additions" with the same gap id; `tests/architecture.rs` (`brindle_additions_are_listed`) holds each new component's closed enums to the reference's variants plus the listed additions, so a variant that is neither fails, as does a marked addition missing from the README or a README line with no marked addition.

- **G1. Login methods.** An agent offers several ways to log in, each with a description, some withheld (a terminal login under `cmd /c`), and Cancel login while one runs. *Proposal:* Confirmation's anatomy: an `ItemGroup` of outline `sm` Items, one per method, its name as `ItemTitle`, its description as `ItemDescription` and a `Log in` button as `ItemActions` (disabled, with the reason as description, when withheld); while one runs, one Item with a Spinner as media and `Cancel login`. *Alternative:* a Questionnaire (single choice, then Submit), which costs a second press. Recommended: the Items. **Approved, the alternative (2026-12-03):** a Questionnaire: a Radio Group of the methods, one row each (its name, its description under it), a withheld one disabled with its reason as its description, nothing chosen at first; then one `Log in` submit button, disabled until a method is chosen. The group is one keyboard stop (arrows move and choose, as Radix's), then `Log in`. While a login runs, a Spinner, `Logging in with …` and `Cancel login`.
- **G2. The disabled prompt's reason and its actions.** Why the prompt can't send (`connecting to the terminal server`, `the agent has exited`) and Continue conversation. *Proposal:* the reason as an `InputGroupText` at the start of the `block-end` addon, and each action an outline `sm` `InputGroupButton` beside it, keeping its stop right after the text area. **Approved as proposed (2026-12-03).** The addon wraps, so the add button, options, Context and submit move to a line of their own in a narrow zone.
- **G3. A pending permission's detail.** The diff or command a permission is about, shown inside the request. *Proposal:* a Code Block `sm` in the Item's content, between the description and the actions. **Approved as proposed (2026-12-03):** with a detail, the actions move to an `ItemFooter` under it.
- **G4. Notices and failed status lines.** Info, warning and error notices, and the Earlier row's failure (pressable to retry). Marker has no tone. *Proposal:* a Marker with an icon (`info`, `triangle-alert`, `circle-alert`), the error one in `destructive` as an error trace line is; the failed Earlier row a Marker whose content is a link-style button. **Approved as proposed (2026-12-03), a Brindle addition:** Marker's icon and its destructive tone (`MarkerTone`).
- **G5. The banner and notes above the conversation** (reconnecting, a profile's note, an endpoint's note). *Proposal:* a shadcn `Alert` (default variant, no title) per line, above the conversation. **Approved as proposed (2026-12-03).**
- **G6. The queued or held prompt.** shadcn/ui's Queue is a to-do list, not a prompt queue. *Proposal:* an `Item size=xs variant=muted` in the Input Group's `block-start` addon, above the attachments: the text as title, `queued` or `not sent · reason` as description, and remove, send again and discard as ghost `icon-xs` actions with tooltips, which stay stops. **Approved with a change (2026-12-03): above the input**, the Item a row of its own between the conversation and the Input Group's frame (where today's queue row is), not inside the frame.
- **G7. A thought's duration.** Reasoning shows `12s`, measured on the server; ACP sends no time. *Proposal:* none shown (the title alone), rather than timing entries in the server core. **Approved as proposed (2026-12-03): no duration.**
- **G8. Tool detail height.** The reference caps output at `max-h-64` with a scroll inside; Brindle shows it whole in the conversation, split into list items. *Proposal:* keep it uncapped (a scroll box inside a scrolled list is a second scroll to manage from the keyboard, and the split keeps streaming cheap). **Answered otherwise (2026-12-03): cap and "Show all".** A diff's or an output's Code Block shows its first 16 lines (the reference's `max-h-64` at the `sm` size's line height) and then a `Show all` button (ghost `xs`) that opens the whole item in a Sheet, the one G15 uses. No scroll box inside the list. A Brindle addition (`CodeBlock`'s `Show all` footer), marked per the governance above.
- **G9. Keyboard stops.** In shadcn/ui every trigger and button is a stop; Brindle keeps conversation lines, copy buttons, attachment actions, option buttons, the Context trigger and the plan out of Tab so a long conversation doesn't bury the prompt, with an action for each. *Proposal:* keep that, listed as an approved gap. *Alternative:* follow the reference, with Tab walking every line. **Approved as proposed (2026-12-03): kept out of Tab**, an approved exception.
- **G10. Cost, the warning colour and limits in Context.** The reference's card has no cost row, no warning and no rate-limit windows. *Proposal:* a footer row in the card, `Cost` and `$0.20`; the trigger in `warning` from 80%; and, for `agents-usage-*`, one section per limit window (name, a Progress bar, `resets in 2d`), the trigger warning when any window is high. **Approved as proposed (2026-12-03), Brindle additions:** the cost footer, the trigger's warning look and the limit sections. `agents-usage-claude` has since put Claude's nearest limit in the footer note; it moves into the card here (decision 9).
- **G11. Two line numbers in a diff.** Code Block numbers one column. *Proposal:* number by the new file, a removed line by the old, in Code Block's one column. **Approved as proposed (2026-12-03), a Brindle addition** (a code block line's number given by the owner).
- **G12. Syntax highlighting, math, diagrams.** Code Block highlights; it would need a dependency `brindle-ui` doesn't have (`ports R3`). *Proposal:* not now; plain code, as today. **Approved (2026-12-03): plain code in this change**, and a proposal-only follow-up change, `agents-code-highlighting`, for the dependency, where it lives, and math and diagrams.
- **G13. Slash-command and `@` file completions.** *Proposal:* a `Command` list (shadcn/ui's) in a Popover anchored above the Input Group, highlighted row and keys as today, the text area keeping focus. **Approved as proposed (2026-12-03).**
- **G14. A cancelled step and a high-priority step in the plan.** *Proposal:* cancelled as `circle-minus` with the step's text struck and dimmed (`pending`'s opacity); high priority as an `arrow-up` icon in the step's description. **Approved as proposed (2026-12-03), Brindle additions** (a plan step's cancelled status and its priority mark).
- **G15. Opening an attachment in the conversation.** A kept text or image opens in place. *Proposal:* the Attachment's trigger toggles a Code Block `sm` (text) or the picture below it, as now; a Sheet, as the Tool pattern's sheet variant uses, is the alternative. **Approved, the alternative (2026-12-03): a Sheet.** A press on a kept text or image's Attachment opens a side Sheet over the zone (title the name, description the size, then the text as a Code Block or the picture, or how much has come, or why it can't show); escape, its close button or a press outside close it, and focus goes back to the row the attachment was opened from (the user's correction, 2026-12-04): the press focuses the row, which is still no tab stop (G9), and closing the sheet returns focus to it. One sheet at a time per zone.
- **G16. The choosing screen.** *Proposal:* Chat's empty state: an `Empty` in the conversation's place with an icon, `Choose a conversation`, the reason, and the three buttons as `EmptyContent`. **Approved as proposed (2026-12-03).** The buttons keep their stops and order.
- **G17. On/off options.** Model Selector has only menus. *Proposal:* a shadcn `Toggle` (outline, `sm`) with the option's name, pressed when on, among the option buttons. **Approved as proposed (2026-12-03).**

Approved earlier and kept: the permission's destructive tone and tint (`agents-zone-attention`, 2026-11-25); the plan above the prompt input, starting closed (`agents-plans`, 2026-11-25).

## Open questions (the user's)

Recorded 2026-12-04, when the user asked for the change to be applied with its gaps answered: the change lands on one branch, the guard with the rest (question 3), and the others are taken as recommended (Vega; the `agents-usage-*` proposals wait for this change; no other source named). Each is listed in the applying report for the user to confirm, and moving to another style is a change of its own (decision 1).

1. **Style.** Vega (recommended: the rest of `brindle-ui` already matches it, so the window keeps one look) or Rhea (what the AI Elements docs render: rounder bubbles, `rounded-2xl` input group on `input/50`).
2. **Order with `agents-usage-*`.** Recommended: those proposals wait for G10, so limits are drawn once, in Context.
3. **Landing.** Recommended: the guard (task group 1) lands first in its own PR, the components and the zone after the gaps are answered.
4. **Unresolved reference.** The brief named AI Elements that shadcn/ui's set doesn't define: Response, Actions, Loader, Branch, Shimmer, Attachments, Code Block and Conversation are, per its migration table, the Message pattern's Markdown, `MessageFooter` actions, Spinner, nothing, the `shimmer` utility, the Attachment component, the Code Block component and Chat; Branch, Sources and Inline Citation have no use in an ACP zone today. If the user meant another source for any of them, the audit's row changes.

## Risks / Trade-offs

- [The agent's reply loses its frame, so turns read less apart on a zone's card] → the person's muted bubble at the end, the spacing between turns and the trace lines separate them, as in the reference; the e2e capture and a manual check in three themes.
- [Diffs lose their green: added lines are `muted`] → the `+` sign and the removed line's tint carry it, as `ui-components` already requires that colour is never the only cue.
- [The usage counts move into a hover card, which a keyboard user can't open] → the trigger keeps the share, the dump keeps the counts, and G9 asks whether the trigger becomes a stop.
- [A large change to every agent screen at once] → staged groups, each green on its own; components land behind the gallery before the zone uses them.
- [The architecture test's text search misses a styling call written another way] → review (`design R5`) is the backstop, as for the other text-search checks.

## Migration Plan

1. The user answers the gaps and open questions; this change is updated to match (its specs for each approved gap). Done 2026-12-03 and 2026-12-04 ("Gaps", "Open questions").
2. The guard and the pinned reference land first (task group 1), so the rest is built under it.
3. Components, then the zone, then e2e and the manual checks. Nothing persisted changes, so a rollback is a revert.
