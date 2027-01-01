//! The zone's dump lines (`--dump-screen-after`).

use crate::agent::login::MethodOffer;
use crate::agent::asked::Says;
use crate::agent::tool;
use crate::agent::transcript::{
    AgentState, Attachment, CompactionStatus, CompactionTrigger, Conversation, DiffLine, Entry, EntryId, Exit, FailureCategory, FileOp,
    ItemStatus, ModeKind, NoticeLevel, NoticeWeight, OptionCategory, OptionControl, PermissionOutcome, PlanBody, Priority, SessionDetails,
    Severity, ToolHint, ToolItem, ToolKind, ToolStatus, TurnState, status_of,
};
use crate::agent::transcript::form::Summary as AnswerSummary;
use crate::agent::transcript::{AgentTurn, FieldKind, QuestionOutcome};
use brindle_term_core::status::State;
use crate::links::Plan;

use super::{ChatModel, Finished, Removal, SendNowHow, Shown, ZoneSheet};
use crate::agent::transcript::{NotShown, SendingHow, SentFiles, SentState};
use super::list::ChatList;
use crate::agent::transcript::{ChildEnd, ChildState};
use super::attach::{AttachedState, Draft};
use super::limits::EpochSeconds;
use super::usage::UsageLevel;
use super::blocks::BlockBody;
use super::login::LoginRow;
use super::paging::Earlier;
use super::phase::{AgentPhase, Link, PromptStatus, SessionLife};
use super::plan::{Plans, Summary};
use super::question::{Counter, FieldDraft, SingleChoice, StepTab};
use super::rules::{by_hand_word, ruled_word};

/// `menu`'s lines (`agents-breadcrumb-menus`, decision 2): `--- menu NAME`,
/// then one `--- menu-item NAME N "LABEL"` per item, N its index among the
/// menu's entries (labels and separators counted), with `indent=D` below
/// the first level, `description`, `checked`, `mark` and `keeps-open` (the
/// `Show N finished` row, `agents-menus-hide-finished`).
fn menu_lines(out: &mut String, name: &str, menu: &[brindle_ui::MenuEntry]) {
    out.push_str(&format!("--- menu {name}\n"));
    for (index, entry) in menu.iter().enumerate() {
        let Some(item) = entry.item() else {
            continue;
        };
        out.push_str(&format!("--- menu-item {name} {index} {:?}", item.label.as_ref() as &str));
        if item.indent > 0 {
            out.push_str(&format!(" indent={}", item.indent));
        }
        if let Some(description) = &item.description {
            out.push_str(&format!(" description={:?}", description.as_ref() as &str));
        }
        if item.checked == Some(true) {
            out.push_str(" checked");
        }
        if let Some(mark) = &item.mark {
            out.push_str(&format!(" mark={:?}", mark.as_ref() as &str));
        }
        if item.keeps_open {
            out.push_str(" keeps-open");
        }
        out.push('\n');
    }
}

/// The `--- agent-selection` line of `list`'s selection (OpenSpec change
/// `agents-chat-selection`, decision 12), while there is one: each end as
/// `N.P.K:B`, numbered as `--- block` lines and `text:` names number them
/// (a long table's or list's parts one group, its texts counted on; a
/// thought's texts in part 0; a user message's text 0 in its part 0), or
/// `sheet:N.0.0:B` for a point in the sheet's whole user message, the
/// byte offset after the colon, ` dragging` while the drag is held, then
/// what `Copy` would give.
fn selection_line(list: &ChatList) -> Option<String> {
    let selection = list.selection();
    let (from, to) = selection.ends()?;
    let name = |point: super::ChatPoint| {
        // A point in the sheet's text: `sheet:N.0.0:B` (OpenSpec change
        // `agents-user-bubble-one-part`, decision 6).
        if point.place == super::Place::Sheet {
            return format!("sheet:{}.0.0:{}", point.entry, point.offset);
        }
        let thought = matches!(list.held(point.entry), Some(Entry::Thought { .. }));
        let (part, text) = match list.part_places(point.entry).get(point.part) {
            _ if thought => (0, point.text),
            Some(place) => (place.group, place.texts + point.text),
            None => (point.part, point.text),
        };
        format!("{}.{part}.{text}:{}", point.entry, point.offset)
    };
    let text = list.selection_text().unwrap_or_default();
    let dragging = if selection.dragging() { " dragging" } else { "" };
    Some(format!("--- agent-selection from={} to={}{dragging} {text:?}\n", name(from), name(to)))
}

/// A `--- field` line's `value=`: a typed text, a number as typed and a
/// note or `Other` text quoted, a boolean `yes` or `no`, a select's pick
/// by its value (`none` before one), a multi-select's checked values as a
/// list, and a secret field's value `hidden` once it holds one, never the
/// value itself (decision 15).
fn field_value(secret: bool, value: &FieldDraft) -> String {
    let empty = match value {
        FieldDraft::Text(text) | FieldDraft::Number(text) => text.is_empty(),
        FieldDraft::Boolean(_) => false,
        FieldDraft::Single(choice) => choice.is_none(),
        FieldDraft::Multi { checked, other } => checked.is_empty() && other.is_none(),
    };
    if secret && !empty {
        return "hidden".to_string();
    }
    match value {
        FieldDraft::Text(text) | FieldDraft::Number(text) => format!("{text:?}"),
        FieldDraft::Boolean(checked) => if *checked { "yes" } else { "no" }.to_string(),
        FieldDraft::Single(None) => "none".to_string(),
        FieldDraft::Single(Some(SingleChoice::Option { value, note })) if note.is_empty() => format!("{value:?}"),
        FieldDraft::Single(Some(SingleChoice::Option { value, note })) => format!("{value:?} note={note:?}"),
        FieldDraft::Single(Some(SingleChoice::Other(text))) => format!("other={text:?}"),
        FieldDraft::Multi { checked, other } => {
            let mut out = format!("{:?}", checked.iter().collect::<Vec<_>>());
            if let Some(other) = other {
                out.push_str(&format!(" other={other:?}"));
            }
            out
        }
    }
}

/// What an `--- attached` line adds for its row's state: how much has
/// arrived while it loads; a text shown, with its whole length when only
/// its start shows; why it is gone. Never an image's bytes.
fn attached_state(out: &mut String, state: &AttachedState) {
    match state {
        AttachedState::Loading { got, total } => out.push_str(&format!(" got={got} total={total}")),
        AttachedState::Text { text, total } => {
            if *total > text.len() as u64 {
                out.push_str(&format!(" shown={} total={total}", text.len()));
            }
            out.push_str(&format!(" {text:?}"));
        }
        AttachedState::Gone(why) => out.push_str(&format!(" why={why:?}")),
        AttachedState::Closed | AttachedState::Image(_) | AttachedState::Undrawable => {}
    }
}
use super::queue::{QueueRow, Resend, hold_word, stop_word};
use super::recovery::Offer;

/// A tool entry's content in the dump (decision 12), open or not: a
/// A sent-files entry's file lines (OpenSpec change `agents-mcp-server`,
/// task 5.6): `--- sent entry=N index=I name="…" path="…"`, then `bytes=N`
/// of a file that is there, `why=missing|not-a-file|unreadable|network|
/// too-slow|hidden` of one that isn't shown, or `looking` while its look
/// isn't done. The name and path are the entry's own, already made safe.
///
/// A picture adds ` type=png|jpeg|gif|webp width=W height=H thumbnail=
/// waiting|loading|shown|failed` (OpenSpec change `agents-sent-files`), and
/// a file whose press is downloading or failed ` showing=downloading|failed`.
fn sent_lines(model: &ChatModel, id: EntryId, entry: &Entry) -> String {
    let Entry::Sent { files, .. } = entry else { return String::new() };
    let line = |index: usize, name: &str, path: &str, what: String| {
        format!("--- sent entry={id} index={index} name={name:?} path={path:?} {what}\n")
    };
    match files {
        SentFiles::Looking { files } => {
            files.iter().enumerate().map(|(index, file)| line(index, &file.name, &file.path, "looking".into())).collect()
        }
        SentFiles::Looked { files } => files
            .iter()
            .enumerate()
            .map(|(index, file)| {
                let what = match &file.state {
                    SentState::There { original, .. } => format!("bytes={}{}", original.bytes, model.sent_picture_words(id, index, file)),
                    SentState::NotShown { why } => format!("why={}", not_shown_word(*why)),
                };
                line(index, &file.name, &file.path, what)
            })
            .collect(),
    }
}

/// The image view's line: `--- image-view entry=N index=I at=A of=O
/// state=loading|shown|failed name="NAME"`, while it is open.
pub(super) fn image_view_line(model: &ChatModel) -> String {
    let (ZoneSheet::Image { entry, index }, Some(image)) = (model.sheet(), model.image()) else { return String::new() };
    let state = match &image.state {
        super::pictures::ImageState::Loading { .. } | super::pictures::ImageState::Decoding => "loading",
        super::pictures::ImageState::Shown => "shown",
        super::pictures::ImageState::Failed(_) => "failed",
    };
    let name = model.shown_held(entry).and_then(|held| {
        let Entry::Sent { files: SentFiles::Looked { files }, .. } = held else { return None };
        files.get(index).map(|file| file.name.clone())
    });
    format!("--- image-view entry={entry} index={index} at={} of={} state={state} name={:?}\n", image.at, image.of, name.unwrap_or_default())
}

fn not_shown_word(why: NotShown) -> &'static str {
    match why {
        NotShown::Missing => "missing",
        NotShown::NotAFile => "not-a-file",
        NotShown::Unreadable => "unreadable",
        NotShown::Network => "network",
        NotShown::TooSlow => "too-slow",
        NotShown::Hidden => "hidden",
    }
}

/// `--- item` line per content item, a `--- hunk` line per hunk after its
/// diff's, a `--- location` line per location, and a `--- raw` line for
/// each raw value its detail shows. Nothing for the other entries.
fn tool_lines(id: EntryId, entry: &Entry) -> String {
    let Entry::Tool { content, locations, input, result, .. } = entry else { return String::new() };
    let mut out = String::new();
    for (index, item) in content.iter().enumerate() {
        out.push_str(&format!("--- item entry={id} index={index} kind="));
        match item {
            ToolItem::Text { text, cut } => {
                out.push_str(&format!("text cut={} {text:?}\n", if *cut { "yes" } else { "no" }));
            }
            ToolItem::Diff(change) => {
                let op = match &change.op {
                    FileOp::Add => "add".to_string(),
                    FileOp::Delete => "delete".to_string(),
                    FileOp::Modify => "modify".to_string(),
                    FileOp::Move { from } => format!("move from={from:?}"),
                    FileOp::Copy { from } => format!("copy from={from:?}"),
                    FileOp::Other { name } => format!("other:{name}"),
                };
                let lines = change.hunks.iter().flat_map(|hunk| &hunk.lines);
                let added = lines.clone().filter(|line| matches!(line, DiffLine::Added(_))).count();
                let removed = lines.filter(|line| matches!(line, DiffLine::Removed(_))).count();
                out.push_str(&format!(
                    "diff op={op} path={:?} added={added} removed={removed} omitted={}\n",
                    change.path, change.omitted
                ));
                for hunk in &change.hunks {
                    let text: Vec<String> = hunk
                        .lines
                        .iter()
                        .map(|line| match line {
                            DiffLine::Context(text) => format!(" {text}"),
                            DiffLine::Added(text) => format!("+{text}"),
                            DiffLine::Removed(text) => format!("-{text}"),
                        })
                        .collect();
                    out.push_str(&format!(
                        "--- hunk entry={id} index={index} old={} new={} {:?}\n",
                        hunk.old_start,
                        hunk.new_start,
                        text.join("\n")
                    ));
                }
            }
            ToolItem::Output(output) => {
                out.push_str("output");
                if let Some(command) = &output.command {
                    out.push_str(&format!(" command={command:?}"));
                }
                if let Some(cwd) = &output.cwd {
                    out.push_str(&format!(" cwd={cwd:?}"));
                }
                let exit = match &output.exit {
                    Some(Exit::Code { code }) => code.to_string(),
                    Some(Exit::Signal { name }) => format!("signal:{name}"),
                    None => "none".to_string(),
                };
                out.push_str(&format!(" exit={exit} omitted={} {:?}\n", output.omitted, output.text));
            }
        }
    }
    for location in locations {
        out.push_str(&format!("--- location entry={id} path={:?}", location.path));
        if let Some(line) = location.line {
            out.push_str(&format!(" line={line}"));
        }
        out.push('\n');
    }
    // Raw values only where the detail shows them: with no content items.
    if content.is_empty() {
        for (which, value) in [(tool::Raw::Input, input), (tool::Raw::Result, result)] {
            if let Some(text) = value {
                out.push_str(&format!("--- raw entry={id} which={} {text:?}\n", which.word()));
            }
        }
    }
    out
}

/// The `--- usage` line (decisions 9 and 15), when the agent gave a usage
/// or a cost: `used=U size=S percent=P` for the usage, `cost=AMOUNT
/// currency="C"` for the cost, then the level and the Context trigger's
/// text (OpenSpec change `agents-ui-ai-elements`, decision 13), both of
/// the usage and cost alone (the limits have their own lines). Copilot's
/// AI credits, when they are the spend shown, take the cost's place as
/// `credits=NANO` (OpenSpec change `agents-usage-copilot`, decision 10).
fn usage_line(conversation: &Conversation) -> String {
    let spend = super::usage::conversation_spend(&conversation.details);
    let Some(note) = super::usage::context_of(conversation.usage, spend.as_ref(), Vec::new(), None) else {
        return String::new();
    };
    let mut line = String::from("--- usage");
    if let Some(usage) = conversation.usage {
        let percent = note.window.as_ref().and_then(|window| window.percent);
        let percent = percent.map_or_else(|| "none".to_string(), |percent| percent.to_string());
        line.push_str(&format!(" used={} size={} percent={percent}", usage.used, usage.size));
    }
    match &spend {
        Some(super::usage::Spend::Cost(cost)) => {
            line.push_str(&format!(" cost={} currency={:?}", cost.amount, cost.currency));
        }
        Some(super::usage::Spend::Credits { nano }) => line.push_str(&format!(" credits={nano}")),
        // The ledger's total stands in `label`; the agent process's own
        // cost stays on the line beside it as `cost=`, and the total is
        // `spent=` in billionths, so nothing is reconciled silently.
        Some(super::usage::Spend::Total(total)) => {
            if let Some(cost) = &conversation.details.cost {
                line.push_str(&format!(" cost={} currency={:?}", cost.amount, cost.currency));
            }
            let total: Vec<String> = total
                .iter()
                .map(|spent| format!("{}:{}:{}", billing_word(spent.billing), spent.currency, spent.nano.get()))
                .collect();
            line.push_str(&format!(" spent={}", total.join(",")));
        }
        None => {}
    }
    line.push_str(&format!(" level={} label={:?}\n", note.level.name(), note.trigger));
    line
}

/// How a cost was paid for, as the dump's `spent=` names it.
fn billing_word(billing: super::super::transcript::Billing) -> &'static str {
    use super::super::transcript::Billing;
    match billing {
        Billing::Billed => "billed",
        Billing::Subscription => "subscription",
        Billing::Unknown => "unknown",
    }
}

impl ChatModel {
    /// The `--- limits` line and a `--- limit` line per window (OpenSpec
    /// change `agents-usage-claude`, decision 6), when the conversation
    /// holds limits (the agent's quota, else Claude's, else Codex's:
    /// `agents-usage-codex`, decision 9, and `agents-quota-status`,
    /// decision 9): the level and label the zone shows at `now`, the
    /// source, a quota's read time and pools, the overage as sent, then
    /// each window the zone can show in order with its length when it says
    /// one, its percent, reset, status, and whether it is shown or expired.
    fn limits_lines(&self, conversation: &Conversation, now: EpochSeconds) -> String {
        let Some(from) = super::quota::limits_of(&conversation.details) else {
            return String::new();
        };
        let Some(zone) = self.zone_limits() else {
            return String::new();
        };
        let mut out = limits_lines(&zone.limits, self.limits_note(now), now);
        // ` source=… observed=… pools=[…]` before the line's end.
        out.insert_str(out.find('\n').unwrap_or(out.len()), &source_fields(&from));
        out
    }
}

/// The `--- limits` line's source, and for a quota its read time and each
/// pool as `ID:STATE:METERS` (`STATE` as sent, `unstated` when not).
fn source_fields(from: &super::quota::LimitsFrom) -> String {
    let mut fields = format!(" source={}", from.word());
    if let super::quota::LimitsFrom::Quota(quota) = from {
        let pools: Vec<String> = quota
            .pools
            .iter()
            .map(|pool| {
                let state = if pool.state.is_unstated() { "unstated" } else { pool.state.as_str() };
                format!("{}:{state}:{}", pool.id, pool.meters.len())
            })
            .collect();
        fields.push_str(&format!(" observed={} pools=[{}]", quota.observed_at, pools.join(",")));
        if quota.omitted > 0 {
            fields.push_str(&format!(" omitted={}", quota.omitted));
        }
    }
    fields
}

/// The limits lines for `limits` as the zone shows them (`view`, the
/// shown window's label with a stale read's note).
fn limits_lines(limits: &super::limits::Limits, view: Option<super::limits::LimitsView>, now: EpochSeconds) -> String {
    let view = view.unwrap_or_else(|| super::limits::limits_note(limits, now));
    let level = view.shown.as_ref().map_or(UsageLevel::Normal, |shown| shown.level);
    let mut out = format!("--- limits level={}", level.name());
    if let Some(shown) = &view.shown {
        out.push_str(&format!(" label={:?}", shown.label));
    }
    if let Some(overage) = &limits.overage {
        if let Some(status) = &overage.status {
            out.push_str(&format!(" overage={status}"));
        }
        if let Some(using) = overage.using {
            out.push_str(&format!(" using-overage={}", if using { "yes" } else { "no" }));
        }
        if let Some(reason) = &overage.reason {
            out.push_str(&format!(" overage-reason={reason:?}"));
        }
    }
    out.push('\n');
    for (index, window) in limits.windows.iter().enumerate() {
        let percent = window.used.map_or_else(|| "none".to_string(), |used| used.percent().to_string());
        let resets = window.resets_at.map_or_else(|| "none".to_string(), |at| at.0.to_string());
        out.push_str(&format!("--- limit window={}", window.name.0));
        if let Some(minutes) = window.minutes {
            out.push_str(&format!(" minutes={minutes}"));
        }
        out.push_str(&format!(" percent={percent} resets={resets} status={}", window.status.word()));
        if view.shown.as_ref().is_some_and(|shown| shown.index == index) {
            out.push_str(" shown");
        }
        if view.expired.get(index).copied().unwrap_or(false) {
            out.push_str(" expired");
        }
        out.push('\n');
    }
    out
}

/// The `--- session-info` line (decision 14), when the agent said anything
/// of its session beyond its title, usage and cost: `updated="TIME"`, then
/// what it sent that Brindle keeps as sent, as compact JSON with its keys
/// in order (`info=` from `session_info_update`, `usage=` from
/// `usage_update`, `files=` what the server read of the session from the
/// agent's own files, `agents-usage-codex` decision 9), then how many keys
/// the bound left out.
fn session_info_line(details: &SessionDetails) -> String {
    // The quota has its own `--- limits` line (`agents-quota-status`).
    let SessionDetails { updated_at, cost: _, info, usage, files, quota: _, omitted, login: _, spent: _ } = details;
    if updated_at.is_none() && info.is_empty() && usage.is_empty() && files.is_empty() && *omitted == 0 {
        return String::new();
    }
    let mut line = String::from("--- session-info");
    if let Some(time) = updated_at {
        line.push_str(&format!(" updated={time:?}"));
    }
    for (name, map) in [("info", info), ("usage", usage), ("files", files)] {
        if !map.is_empty() {
            line.push_str(&format!(" {name}={}", sorted_json(&serde_json::Value::Object(map.clone()))));
        }
    }
    if *omitted > 0 {
        line.push_str(&format!(" omitted={omitted}"));
    }
    line.push('\n');
    line
}

/// An item's status in the dump: `pending`, `in-progress`, `completed`,
/// `cancelled` or `other:NAME`.
fn item_status_word(status: &ItemStatus) -> String {
    match status {
        ItemStatus::Pending => "pending".into(),
        ItemStatus::InProgress => "in-progress".into(),
        ItemStatus::Completed => "completed".into(),
        ItemStatus::Cancelled => "cancelled".into(),
        ItemStatus::Other { name } => format!("other:{name}"),
    }
}

/// An item's priority in the dump: `high`, `medium`, `low` or
/// `other:NAME`.
fn priority_word(priority: &Priority) -> String {
    match priority {
        Priority::High => "high".into(),
        Priority::Medium => "medium".into(),
        Priority::Low => "low".into(),
        Priority::Other { name } => format!("other:{name}"),
    }
}

/// The `--- plan` line of each plan (OpenSpec change `agents-plans`,
/// decision 7), in the order the agent first set them: a checklist's
/// followed by a `--- plan-item` line per item, open or closed; a Markdown
/// plan's ending with its text.
fn plan_lines(plans: &Plans) -> String {
    let mut out = String::new();
    let open = if plans.open() { "yes" } else { "no" };
    for shown in plans.plans() {
        let id = shown.id();
        match (&shown.plan.body, &shown.summary) {
            (PlanBody::Items { items, omitted }, Summary::Items { done, total, current }) => {
                out.push_str(&format!("--- plan id={id:?} kind=items done={done} total={total} open={open}"));
                if let Some(current) = current {
                    out.push_str(&format!(" current={current:?}"));
                }
                if *omitted > 0 {
                    out.push_str(&format!(" omitted={omitted}"));
                }
                out.push('\n');
                for (index, item) in items.iter().enumerate() {
                    out.push_str(&format!(
                        "--- plan-item plan={id:?} index={index} status={} priority={} {:?}\n",
                        item_status_word(&item.status),
                        priority_word(&item.priority),
                        item.text
                    ));
                }
            }
            (PlanBody::Markdown { text, path, cut }, Summary::Markdown { title }) => {
                out.push_str(&format!("--- plan id={id:?} kind=markdown open={open} title={title:?}"));
                if let Some(path) = path {
                    out.push_str(&format!(" path={path:?}"));
                }
                if *cut {
                    out.push_str(" cut=yes");
                }
                out.push_str(&format!(" {text:?}\n"));
            }
            // A summary is built from its own plan's body.
            (PlanBody::Items { .. }, Summary::Markdown { .. }) | (PlanBody::Markdown { .. }, Summary::Items { .. }) => {}
        }
    }
    out
}

/// `value` as compact JSON with every object's keys in order, whatever
/// order the map keeps them in.
fn sorted_json(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let fields: Vec<String> = keys
                .into_iter()
                .map(|key| format!("{}:{}", serde_json::Value::String(key.clone()), sorted_json(&map[key])))
                .collect();
            format!("{{{}}}", fields.join(","))
        }
        serde_json::Value::Array(items) => {
            format!("[{}]", items.iter().map(sorted_json).collect::<Vec<_>>().join(","))
        }
        serde_json::Value::Null | serde_json::Value::Bool(_) | serde_json::Value::Number(_) | serde_json::Value::String(_) => {
            value.to_string()
        }
    }
}

fn state_word(phase: &AgentPhase) -> String {
    match phase {
        AgentPhase::Connecting => "connecting".into(),
        AgentPhase::NotStarted(_) => "not-started".into(),
        AgentPhase::Live(AgentState::Starting { .. }) => "starting".into(),
        AgentPhase::Live(AgentState::Choosing { .. }) => "choosing".into(),
        AgentPhase::Live(AgentState::Ready { .. }) => "ready".into(),
        AgentPhase::Live(AgentState::LoginRequired { .. }) => "login-required".into(),
        AgentPhase::Live(AgentState::LoggingIn { .. }) => "logging-in".into(),
        AgentPhase::Live(AgentState::Failed { .. }) => "failed".into(),
        AgentPhase::Live(AgentState::Exited { code: Some(code), .. }) => format!("exited:{code}"),
        AgentPhase::Live(AgentState::Exited { code: None, .. }) => "exited:signal".into(),
        AgentPhase::Live(AgentState::Lost { .. }) => "holder-lost".into(),
        AgentPhase::Lost { .. } => "lost".into(),
        AgentPhase::Broken { .. } => "broken".into(),
    }
}

fn turn_word(turn: &TurnState) -> String {
    match turn {
        TurnState::Idle => "idle".into(),
        TurnState::Working => "working".into(),
        TurnState::Blocked => "blocked".into(),
        TurnState::Cancelling => "cancelling".into(),
        TurnState::Ended { stop } => format!("ended:{}", stop_word(stop)),
        TurnState::Failed { .. } => "failed".into(),
    }
}

fn tool_kind_word(kind: ToolKind) -> &'static str {
    match kind {
        ToolKind::Read => "read",
        ToolKind::Edit => "edit",
        ToolKind::Delete => "delete",
        ToolKind::Move => "move",
        ToolKind::Search => "search",
        ToolKind::Execute => "execute",
        ToolKind::Think => "think",
        ToolKind::Fetch => "fetch",
        ToolKind::SwitchMode => "switch_mode",
        ToolKind::Other => "other",
    }
}

fn tool_status_word(status: ToolStatus) -> &'static str {
    match status {
        ToolStatus::Pending => "pending",
        ToolStatus::InProgress => "in_progress",
        ToolStatus::Completed => "completed",
        ToolStatus::Failed => "failed",
    }
}

impl ChatModel {
    /// The dump's lines for this zone (decision 15), zone `zone`, with the
    /// conversation `at_end` or away from it and the continue `offer`
    /// ([`Self::offer`], which needs the config's profiles); each link's
    /// action from what `plan` says of its target (`links::plan_here` in
    /// Brindle); the limits as they read at `now`, the wall clock
    /// (OpenSpec change `agents-usage-claude`, decision 6).
    pub fn describe(&self, zone: u64, at_end: bool, offer: &Offer, plan: &dyn Fn(&str) -> Plan, now: EpochSeconds) -> String {
        self.lines(Some(zone), Some(at_end), offer, plan, now)
    }

    /// What `--wait-for` matches in an agent zone: the dump's lines,
    /// without the zone's id and the scroll position.
    pub fn wait_text(&self, offer: &Offer, plan: &dyn Fn(&str) -> Plan, now: EpochSeconds) -> String {
        self.lines(None, None, offer, plan, now)
    }

    fn lines(
        &self,
        zone: Option<u64>,
        at_end: Option<bool>,
        offer: &Offer,
        plan: &dyn Fn(&str) -> Plan,
        now: EpochSeconds,
    ) -> String {
        let mut out = String::from("--- agent");
        if let Some(zone) = zone {
            out.push_str(&format!(" zone={zone}"));
        }
        out.push_str(&format!(" state={}", state_word(self.session.phase())));
        match self.session.phase() {
            AgentPhase::Live(
                AgentState::LoginRequired { message, .. }
                | AgentState::Failed { message }
                | AgentState::Choosing { message: Some(message) },
            ) => {
                out.push_str(&format!(" message={message:?}"));
            }
            // The failure as logged, the server's cause verbatim (on
            // Windows a batch file's `cmd /c` form included).
            AgentPhase::NotStarted(failure) => out.push_str(&format!(" message={:?}", failure.to_string())),
            AgentPhase::Live(
                AgentState::Starting { .. }
                | AgentState::Ready { .. }
                | AgentState::LoggingIn { .. }
                | AgentState::Exited { .. }
                | AgentState::Lost { .. }
                | AgentState::Choosing { message: None },
            )
            | AgentPhase::Connecting
            | AgentPhase::Lost { .. }
            | AgentPhase::Broken { .. } => {}
        }
        if let AgentPhase::Live(AgentState::Ready { name: Some(name), .. }) = self.session.phase() {
            out.push_str(&format!(" name={name:?}"));
        }
        let live = matches!(self.session.phase(), AgentPhase::Live(_));
        let activity = if live { status_of(self.activity()).name() } else { "none" };
        let status = self.shown_status().map_or("none", State::name);
        let link = match self.session.link() {
            Link::Up => "up",
            Link::Reconnecting => "reconnecting",
        };
        let session = match self.session.life() {
            SessionLife::Open => "open",
            SessionLife::Ended => "ended",
        };
        out.push_str(&format!(
            " turn={} activity={activity} status={status} link={link} session={session} continue={}",
            turn_word(self.session.turn()),
            offer.word()
        ));
        // A turn refused at a usage limit, in the zone's words with the
        // time to its reset (`agents-quota-status`, decision 5).
        if let Some(words) = self.limit_failure(Some(now)) {
            out.push_str(&format!(" limit-failure={words:?}"));
        }
        // A rewind sent from here waits for its answer
        // (`agents-air-session-management`, decision 10).
        if self.rewinding() {
            out.push_str(" rewinding");
        }
        // `[agent] prompt_suggestions`, only when off (`agents-air-extensions`).
        match self.suggestions_setting() {
            crate::config::Suggestions::On => {}
            crate::config::Suggestions::Off => out.push_str(" suggestions=off"),
        }
        if let Some(directory) = &self.directory {
            out.push_str(&format!(" cwd={directory:?}"));
        }
        out.push('\n');
        out.push_str(&self.background_lines());
        // The agent's own turn while it runs (`agents-form-elicitation`,
        // decision 14), so the line above reads as before when it doesn't.
        match self.session.agent_turn() {
            AgentTurn::Idle => {}
            AgentTurn::Running => out.push_str("--- agent-turn state=running\n"),
            AgentTurn::Stopping => out.push_str("--- agent-turn state=stopping\n"),
        }
        // The start's steps and the profile's options not yet replaced
        // (`agents-fast-start`, decisions 8 and 9).
        for row in self.startup_steps() {
            out.push_str(&format!("--- startup step={} state={} {:?}\n", row.step.word(), row.state.word(), row.label));
        }
        for option in self.pending_options() {
            out.push_str(&format!("--- pending-option key={:?} value={:?}\n", option.key, option.value));
        }
        out.push_str(&self.login_lines());
        // The git row's state (OpenSpec change `agents-git-status`,
        // decision 6), once the zone has asked.
        if let Some(fields) = super::git::dump_fields(&self.git) {
            out.push_str("--- git");
            if let Some(zone) = zone {
                out.push_str(&format!(" zone={zone}"));
            }
            out.push_str(&format!(" state={fields}\n"));
        }
        for note in self.notes() {
            out.push_str(&format!("--- note {note:?}\n"));
        }
        out.push_str(&self.list_lines(now));
        out.push_str(&plan_lines(&self.plans));
        // Each step group before its first entry (OpenSpec change
        // `agents-tool-steps`, decision 9), every entry still listed: the
        // shown conversation's (`agents-air-background-work`, decision
        // 13), none while a subagent's watch's page hasn't come.
        let main = self.shown() == Shown::Main;
        let list = if main { Some(&self.list) } else { self.threads.shown_list() };
        let entries = list.map_or(&[][..], ChatList::entries);
        let mut groups = list.into_iter().flat_map(ChatList::step_groups).peekable();
        for (id, entry) in entries.iter().filter(|(_, entry)| !self.notice_hidden(entry)) {
            let Some(list) = list else { break };
            while let Some((key, open, title)) = groups.next_if(|(key, _, _)| key <= id) {
                out.push_str(&format!("--- steps key={key} open={open} title={:?}\n", title.as_ref()));
            }
            out.push_str(&format!("--- entry {id} {}\n", self.entry_line_in(list, *id, entry)));
            if let Entry::Failure(failure) = entry
                && let Some(details) = &failure.details
            {
                out.push_str(&format!("--- failure-details entry={id} {details:?}\n"));
            }
            out.push_str(&list.part_lines(*id, plan));
            // Attachment rows and question cards are the main
            // conversation's: a subagent's log can't be prompted.
            if main {
                out.push_str(&self.attached_lines(*id, entry));
            }
            out.push_str(&tool_lines(*id, entry));
            out.push_str(&sent_lines(self, *id, entry));
            if main {
                out.push_str(&self.question_lines(*id, entry));
            }
        }
        out.push_str(&image_view_line(self));
        // The shown conversation's selection (OpenSpec change
        // `agents-chat-selection`, decision 12).
        out.push_str(&list.and_then(selection_line).unwrap_or_default());
        let hidden = self.notices_hidden();
        if hidden > 0 {
            out.push_str(&format!("--- notices-hidden count={hidden}\n"));
        }
        if let Some(row) = self.working_row() {
            out.push_str(&format!("--- working {:?}\n", row.text().as_ref()));
        }
        // A queued prompt's attachments counted only when it has some, so
        // the line without them reads as before.
        let counted = |count: usize| if count > 0 { format!(" attachments={count}") } else { String::new() };
        match &self.queue {
            QueueRow::None => {}
            QueueRow::Waiting { text, attachments } => {
                out.push_str(&format!("--- queued waiting{} {:?}\n", counted(*attachments), text.as_ref()));
                // What Send now would do, on a line of its own while its
                // button shows.
                match self.send_now_offer() {
                    Some(SendNowHow::Steer) => out.push_str("--- send-now how=steer\n"),
                    Some(SendNowHow::Stop) => out.push_str("--- send-now how=stop\n"),
                    None => {}
                }
            }
            QueueRow::Sending { text, attachments, how, removal } => {
                let how = match how {
                    SendingHow::Steering => "steering",
                    SendingHow::Stopping => "stopping",
                };
                let remove = match removal {
                    Removal::No => "no",
                    Removal::Remove => "remove",
                    Removal::Discard => "discard",
                };
                out.push_str(&format!(
                    "--- queued sending how={how} remove={remove}{} {:?}\n",
                    counted(*attachments),
                    text.as_ref()
                ));
            }
            QueueRow::Held { text, attachments, reason, resend, .. } => {
                let resend = match resend {
                    Resend::Available => "yes",
                    Resend::Unavailable(_) => "no",
                };
                out.push_str(&format!(
                    "--- queued held reason={} resend={resend}{} {:?}\n",
                    hold_word(reason),
                    counted(*attachments),
                    text.as_ref()
                ));
            }
        }
        out.push_str(&format!("--- conversation entries={}", self.list.entries().len()));
        if let Some(at_end) = at_end {
            out.push_str(if at_end { " at=end" } else { " at=away" });
        }
        match &self.earlier() {
            Earlier::None => out.push_str(" earlier=none"),
            Earlier::Available { count } => out.push_str(&format!(" earlier={count}")),
            Earlier::Loading { .. } => out.push_str(" earlier=loading"),
            Earlier::Failed { count, why } => out.push_str(&format!(" earlier={count} fetch-error={:?}", why.as_ref())),
        }
        out.push('\n');
        // The prompt input, its draft and its completion list aren't drawn
        // while a subagent is shown (`agents-air-background-work`, decision
        // 13), so their lines go too.
        if main {
            out.push_str(&self.prompt_lines(offer));
        }
        // The predicted prompt, whole, while its button shows
        // (`agents-air-extensions`, decision 8): not while a subagent is
        // shown, which [`ChatModel::suggestion`] already answers.
        if let Some(suggestion) = self.suggestion() {
            out.push_str(&format!("--- suggestion {suggestion:?}\n"));
        }
        if main && let Some(completion) = &self.completion {
            out.push_str(&completion.lines());
        }
        out
    }

    /// The prompt input's lines: its draft's, then `--- prompt status=…`.
    fn prompt_lines(&self, offer: &Offer) -> String {
        let mut out = self.draft_lines();
        let status = self.prompt_status();
        out.push_str(&format!("--- prompt status={}", status.word()));
        if let PromptStatus::Sending { sent, total } = status {
            out.push_str(&format!(" sent={sent} total={total}"));
        }
        if let Some(refusal) = &self.refusal {
            out.push_str(&format!(" refusal={refusal:?}"));
        }
        if self.is_choosing() {
            out.push_str(&format!(" reason={:?}", self.choosing_reason()));
        }
        let choices = self.zone_choices(offer);
        if !choices.is_empty() {
            let words: Vec<&str> = choices.iter().map(|choice| choice.word()).collect();
            out.push_str(&format!(" actions={}", words.join(",")));
        }
        out.push('\n');
        out
    }

    /// A user entry's `--- attached` line per attachment (OpenSpec change
    /// `agents-prompt-context`, decision 10): a kept text's id, size and
    /// row state, and its text only while shown; a link's path and name.
    fn attached_lines(&self, id: EntryId, entry: &Entry) -> String {
        let Entry::User { attachments, .. } = entry else { return String::new() };
        let mut out = String::new();
        for (index, attachment) in attachments.iter().enumerate() {
            out.push_str(&format!("--- attached entry={id} index={index} "));
            // Where it stands in the message's text, when it has a place
            // (`agents-prompt-paste-attachment`, decision 7).
            let at = attachment.at().map_or(String::new(), |at| format!(" at={at}"));
            match attachment {
                Attachment::Text { id: kept, name, bytes, .. } => {
                    let state = self.row_state(id, index);
                    out.push_str(&format!("kind=text id={} name={name:?} bytes={bytes}{at} state={}", kept.0, state.name()));
                    attached_state(&mut out, state);
                }
                Attachment::Image { id: kept, name, kind, bytes, .. } => {
                    let state = self.row_state(id, index);
                    out.push_str(&format!(
                        "kind=image id={} type={} name={name:?} bytes={bytes}{at} state={}",
                        kept.0,
                        kind.name(),
                        state.name()
                    ));
                    attached_state(&mut out, state);
                }
                Attachment::Link { path, name, .. } => out.push_str(&format!("kind=link path={path:?} name={name:?}{at}")),
            }
            out.push('\n');
        }
        out
    }

    /// A question's card lines (OpenSpec change `agents-form-elicitation`,
    /// task 4.4). While it waits: the `--- card` line (whether `Submit` is
    /// enabled, and why its last reply was refused), a `--- field` line per field with its kind, flags, draft
    /// value and the problem shown, and a `--- preview` line per select
    /// showing one. Once it has its outcome: a `--- summary` line per
    /// answered field, or one saying how it ended.
    fn question_lines(&self, id: EntryId, entry: &Entry) -> String {
        let Entry::Question { form, outcome, .. } = entry else { return String::new() };
        let mut out = String::new();
        if outcome.is_some() {
            match self.question_summary(id) {
                Some(AnswerSummary::Values(lines)) => {
                    for (label, value) in lines {
                        out.push_str(&format!("--- summary entry={id} {label:?} {value:?}\n"));
                    }
                }
                Some(AnswerSummary::Skipped) => out.push_str(&format!("--- summary entry={id} declined\n")),
                Some(AnswerSummary::Cancelled) => out.push_str(&format!("--- summary entry={id} cancelled\n")),
                Some(AnswerSummary::NoLongerNeeded) => out.push_str(&format!("--- summary entry={id} no-longer-needed\n")),
                None => {}
            }
            return out;
        }
        let Some(draft) = self.question_draft(id) else { return out };
        let submit = if self.question_submits(id) { "enabled" } else { "disabled" };
        out.push_str(&format!("--- card entry={id} submit={submit}"));
        // The step of a card that has step tabs (`agents-question-steps`,
        // decision 10): a one-field card's line reads as it always did.
        if let Some(tabs) = self.question_step_tabs(id) {
            match (tabs.counter, tabs.tabs.get(tabs.active)) {
                (Counter::Field { index, of }, Some(StepTab::Field { key, .. })) => {
                    out.push_str(&format!(" step={key:?} {index}/{of}"));
                }
                (Counter::Field { .. }, Some(StepTab::Review) | None) | (Counter::Review { .. }, _) => {
                    out.push_str(" step=review");
                }
            }
        }
        if let Some(why) = self.question_refusal(id) {
            out.push_str(&format!(" refused={why:?}"));
        }
        out.push('\n');
        let problems = self.question_problems(id);
        for field in &form.fields {
            let kind = match &field.kind {
                FieldKind::Text { .. } => "text",
                FieldKind::Number { .. } => "number",
                FieldKind::Integer { .. } => "integer",
                FieldKind::Boolean { .. } => "boolean",
                FieldKind::Single { .. } => "single",
                FieldKind::Multi { .. } => "multi",
            };
            out.push_str(&format!("--- field entry={id} key={:?} kind={kind}", field.key));
            if field.required {
                out.push_str(" required");
            }
            if field.secret {
                out.push_str(" secret");
            }
            let value = draft.fields.get(&field.key).map_or_else(|| "none".to_string(), |value| field_value(field.secret, value));
            out.push_str(&format!(" value={value}"));
            if let Some(problem) = problems.get(&field.key) {
                out.push_str(&format!(" problem={:?}", problem.to_string()));
            }
            out.push_str(&format!(" {:?}\n", field.label()));
        }
        for field in &form.fields {
            if let Some(preview) = self.question_preview(id, &field.key) {
                out.push_str(&format!("--- preview entry={id} key={:?} {preview:?}\n", field.key));
            }
        }
        out
    }

    /// A `--- draft` line per attachment the next prompt takes, each
    /// holding its text.
    fn draft_lines(&self) -> String {
        let mut out = String::new();
        let places = self.marked_places();
        for (index, draft) in self.drafts().iter().enumerate() {
            match draft {
                // A pasted text says its lines, and a marked one where its
                // token stands in the text the prompt sends
                // (`agents-prompt-paste-attachment`, decision 3).
                Draft::Text { name, text, lines, marker } => {
                    let lines = lines.map_or(String::new(), |lines| format!(" lines={lines}"));
                    let at = marker
                        .and_then(|marker| places.iter().find(|mark| mark.marker == marker))
                        .map_or(String::new(), |mark| format!(" at={}", mark.at));
                    out.push_str(&format!(
                        "--- draft index={index} kind=text name={name:?} bytes={}{lines}{at} {text:?}\n",
                        text.len()
                    ));
                }
                Draft::Link { path, name } => {
                    out.push_str(&format!("--- draft index={index} kind=link path={path:?} name={name:?}\n"));
                }
                // Its type and size, never its bytes (`agents-prompt-images`,
                // decision 8).
                Draft::Image { name, kind, bytes } => out.push_str(&format!(
                    "--- draft index={index} kind=image type={} name={name:?} bytes={}\n",
                    kind.name(),
                    bytes.len()
                )),
            }
        }
        out
    }

    /// The `--- commands` line and an `--- option` line per option, in the
    /// order the input shows them (OpenSpec change `agents-commands`,
    /// decision 8); nothing for an empty list.
    fn list_lines(&self, now: EpochSeconds) -> String {
        let mut out = String::new();
        if !self.commands.is_empty() {
            // How many are skills, only when some are (`agents-air-extensions`).
            let skills = self.commands.iter().filter(|command| command.skill.is_some()).count();
            let skills = if skills > 0 { format!(" skills={skills}") } else { String::new() };
            // How many set an option the session has, only when some do
            // (`agents-air-codex`).
            let sets = crate::agent::commands::setting_commands(&self.commands, &self.options);
            let sets = if sets > 0 { format!(" sets={sets}") } else { String::new() };
            out.push_str(&format!("--- commands count={}{skills}{sets}\n", self.commands.len()));
        }
        for item in self.option_items() {
            let Some(option) = self.options.iter().find(|option| option.id == item.id) else { continue };
            let category = match &option.category {
                OptionCategory::Mode => "mode".to_string(),
                OptionCategory::Model => "model".to_string(),
                OptionCategory::ModelConfig => "model_config".to_string(),
                OptionCategory::ThoughtLevel => "thought_level".to_string(),
                OptionCategory::Other { name } => format!("other:{name}"),
            };
            let (kind, current, choices) = match &option.kind {
                OptionControl::Select { current, choices } => {
                    ("select", format!("{current:?}"), format!(" choices={}", choices.len()))
                }
                OptionControl::Toggle { on } => ("toggle", if *on { "on" } else { "off" }.to_string(), String::new()),
            };
            // A choice standing for the agent's default, and what it
            // resolves to, when the agent says (`agents-ui-reference-gaps`).
            let default = option
                .default
                .as_ref()
                .map(|d| format!(" default={:?} resolves={:?}", d.choice, d.resolves_to))
                .unwrap_or_default();
            // The agent's recommended choice, and the current choice's mode
            // kind, when it says (`agents-air-extensions`, decisions 4 and 9).
            let recommended = option.recommended.as_ref().map(|r| format!(" recommended={r:?}")).unwrap_or_default();
            let mode = match &option.kind {
                OptionControl::Select { current, choices } => choices
                    .iter()
                    .find(|choice| choice.value == *current)
                    .and_then(|choice| choice.mode)
                    .map(|mode| format!(" mode={}", mode_word(mode)))
                    .unwrap_or_default(),
                OptionControl::Toggle { .. } => String::new(),
            };
            out.push_str(&format!(
                "--- option id={:?} category={category} kind={kind} current={current} name={:?}{choices}{default}{recommended}{mode}\n",
                option.id, option.name
            ));
        }
        // The button after the options (`agents-remote-control`, decision 7).
        out.push_str(&self.remote_line());
        // And the one after it (`agents-permission-rules`, decision 10).
        out.push_str(&self.rules_line());
        // How full the context is (OpenSpec change `agents-session-info`,
        // decision 9), after the options as the note follows them.
        // With the session's cost (decision 15), and then everything else
        // the agent said of the session (decision 14). The account's limits
        // between them (`agents-usage-claude`, decision 6).
        if let Some(conversation) = self.session.conversation() {
            out.push_str(&usage_line(conversation));
            out.push_str(&self.limits_lines(conversation, now));
            out.push_str(&session_info_line(&conversation.details));
        }
        out
    }

    /// The login row's dump lines (decision 11): one `--- login choice`
    /// per method, or `--- login running`; a note beside the row ends the
    /// last one as ` refusal="…"`.
    fn login_lines(&self) -> String {
        let mut lines: Vec<String> = match self.login_row() {
            LoginRow::None => return String::new(),
            LoginRow::Running { method, name, terminal: _ } => {
                vec![format!("--- login running method={:?} {:?}", method.as_ref(), name.as_ref())]
            }
            LoginRow::Choose { methods, .. } => methods
                .iter()
                .map(|choice| {
                    let kind = match choice.offer {
                        MethodOffer::Agent => "agent",
                        MethodOffer::Terminal(_) | MethodOffer::Withheld(_) => "terminal",
                    };
                    let mut line =
                        format!("--- login choice method={:?} kind={kind} {:?}", choice.id.as_ref(), choice.name.as_ref());
                    if let Some(description) = &choice.description {
                        line.push_str(&format!(" description={:?}", description.as_ref()));
                    }
                    match &choice.offer {
                        MethodOffer::Agent => {}
                        MethodOffer::Terminal(plan) => {
                            line.push_str(&format!(" args={:?} env={:?}", plan.appended.join(" "), plan.env_text()));
                            if !plan.dropped.is_empty() {
                                line.push_str(&format!(" dropped={:?}", plan.dropped.join(",")));
                            }
                        }
                        MethodOffer::Withheld(withheld) => line.push_str(&format!(" withheld={:?}", withheld.why)),
                    }
                    line
                })
                .collect(),
        };
        if let (Some(note), Some(last)) = (self.login.note(), lines.last_mut()) {
            last.push_str(&format!(" refusal={note:?}"));
        }
        lines.into_iter().map(|line| line + "\n").collect()
    }

    /// The session's work beside its main conversation (OpenSpec change
    /// `agents-air-background-work`, decision 13): the shown conversation
    /// while the session holds a subagent, one line per subagent and per
    /// task, and the goal; nothing without any, so the dump reads as
    /// before.
    fn background_lines(&self) -> String {
        let mut out = String::new();
        let children = self.subagents();
        if !children.is_empty() {
            match self.shown() {
                Shown::Main => out.push_str("--- shown main\n"),
                Shown::Child(thread) => {
                    let name = children.iter().find(|child| child.thread == thread).map_or("", |child| child.name.as_str());
                    out.push_str(&format!("--- shown thread={} name={name:?}\n", thread.0));
                }
            }
        }
        for child in children {
            let parent = child.parent.map_or_else(|| "main".to_string(), |parent| parent.0.to_string());
            let state = entry_state_word(&child.state);
            out.push_str(&format!("--- child thread={} parent={parent} name={:?} state={state}", child.thread.0, child.name));
            if let Some(call) = child.call {
                out.push_str(&format!(" call={call}"));
            }
            out.push('\n');
        }
        for task in self.background_tasks() {
            out.push_str(&format!("--- task id={:?} kind={} state={}", task.id, task.kind.name(), task.state.name()));
            if let Some(thread) = task.thread {
                out.push_str(&format!(" thread={}", thread.0));
            }
            if let Some(call) = task.call {
                out.push_str(&format!(" call={call}"));
            }
            out.push('\n');
        }
        if let Some(goal) = self.threads.goal() {
            out.push_str(&format!("--- goal status={}", goal.status.name()));
            let counts = [("tokens", goal.tokens), ("budget", goal.budget), ("seconds", goal.seconds)];
            for (name, count) in counts {
                if let Some(count) = count {
                    out.push_str(&format!(" {name}={count}"));
                }
            }
            out.push_str(&format!(" objective={:?}\n", goal.objective));
        }
        // The dock's line and its two menus as the zone draws them
        // (`agents-breadcrumb-menus`, decisions 1 and 2): the conversation
        // button's words, whether it carries the `waiting` badge and the
        // tasks button's words, then each menu's items by their index among
        // the menu's entries, as `breadcrumb-conversation-item:N` and
        // `breadcrumb-tasks-item:N` count them.
        // Only once the line holds more than the main conversation's page,
        // so the dump of a zone with no background work reads as before.
        let line = self.dock_line();
        if line.conversation.menu || line.tasks.is_some() {
            out.push_str(&format!("--- line conversation={:?}", line.conversation.label));
            if line.conversation.menu {
                out.push_str(" menu");
            }
            if line.conversation.waiting {
                out.push_str(&format!(" {}", super::WAITING_BADGE));
            }
            if let Some(tasks) = &line.tasks {
                out.push_str(&format!(" tasks={:?}", tasks.words));
            }
            out.push('\n');
        }
        // Each menu as it opens, finished rows hidden, then as its last row
        // lists them (`conversation-all`, `tasks-all`), when it has one.
        let menus = [
            ("conversation", line.conversation.menu, self.conversation_menu(Finished::Hidden), self.conversation_menu(Finished::Shown)),
            ("tasks", line.tasks.is_some(), self.tasks_menu(Finished::Hidden), self.tasks_menu(Finished::Shown)),
        ];
        for (name, held, folded, all) in menus {
            if !held {
                continue;
            }
            menu_lines(&mut out, name, &folded);
            if folded != all {
                menu_lines(&mut out, &format!("{name}-all"), &all);
            }
        }
        // A subagent's pending requests the main conversation shows,
        // oldest first (decision 4), with the title it draws and what it
        // says it approves.
        for row in self.threads.ask_rows() {
            if let BlockBody::Permission { title, options, .. } = &row.block.body {
                let words: Vec<&str> = options.iter().map(|option| option.name.as_ref()).collect();
                out.push_str(&format!(
                    "--- ask thread={} entry={} title={:?} options={words:?}{}\n",
                    row.thread.0, row.entry.0, title.as_ref() as &str, asked_words(&row.block.body)
                ));
            }
        }
        // The trim marker above the shown subagent's first entry
        // (decision 7).
        if let Some(count) = self.subagent_trimmed() {
            out.push_str(&format!("--- trimmed count={count}\n"));
        }
        out
    }

    #[cfg(test)]
    pub(super) fn entry_line(&self, id: EntryId, entry: &Entry) -> String {
        self.entry_line_in(&self.list, id, entry)
    }

    /// [`ChatModel::entry_line`] of entry `id` of `list`, the shown
    /// conversation's (OpenSpec change `agents-air-background-work`,
    /// decision 13).
    fn entry_line_in(&self, list: &ChatList, id: EntryId, entry: &Entry) -> String {
        match entry {
            // Its point's uses, only when it has one (OpenSpec change
            // `agents-air-session-management`, decision 10), so a line
            // without reads as before.
            Entry::User { text, attachments, point, steered } => {
                let attachments =
                    if attachments.is_empty() { String::new() } else { format!(" attachments={}", attachments.len()) };
                let point = point.as_ref().map(|point| format!(" point={}", super::points::point_word(point.uses))).unwrap_or_default();
                // `open=yes` while the zone's sheet shows the whole message
                // (OpenSpec change `agents-user-bubble-one-part`).
                let open = if self.sheet == (ZoneSheet::Message { entry: id }) { " open=yes" } else { "" };
                // Given to a turn already running (OpenSpec change
                // `agents-prompt-ghost-text-send-now`, decision 9).
                let steered = if *steered { " steered=yes" } else { "" };
                format!("user{attachments}{point}{steered}{open} {text:?}")
            }
            // Its phase, and for a commentary step whether its sheet shows
            // (`agents-air-codex`); an unphased message as before.
            Entry::Agent { text, phase, .. } => {
                let phase = phase.map(|phase| format!(" phase={}", phase.name())).unwrap_or_default();
                let step = if list.commentary_step(id) {
                    let open = if self.sheet == (ZoneSheet::Commentary { entry: id }) { "yes" } else { "no" };
                    format!(" step=yes open={open}")
                } else {
                    String::new()
                };
                format!("agent{phase}{step} {text:?}")
            }
            Entry::Thought { text } => format!("thought open={} {text:?}", list.thought_open(id)),
            // Its whole text on one line, what it is nested under, and
            // whether the sheet shows it (`agents-ui-reference-gaps`).
            Entry::Relayed { text } => {
                let after = super::blocks::relayed_parent(list.entries(), id).map(|m| format!(" after={m}")).unwrap_or_default();
                let open = if self.sheet == (ZoneSheet::Relayed { entry: id }) { "yes" } else { "no" };
                format!("relayed{after} open={open} {:?}", super::blocks::relayed_line(text))
            }
            Entry::Tool { call, title, kind, status, content, more, hint, .. } => {
                // The items left out and the row's summary, each only when
                // there is one (flags 31 and 33), after `items=` so the
                // `open=… items=N` prefixes still match.
                // A review's words are its summary, then its status and
                // risk (`agents-zone-review-fixes`), before the title.
                let more = if *more > 0 { format!(" more={more}") } else { String::new() };
                let review = tool::review(entry);
                let summary = review
                    .as_ref()
                    .map(tool::review_words)
                    .or_else(|| tool::summary(entry))
                    .map(|s| format!(" summary={:?}", s.as_ref()))
                    .unwrap_or_default();
                let review = review
                    .map(|review| {
                        let risk = review.risk.as_ref().map(|risk| format!(" risk={risk}")).unwrap_or_default();
                        format!(" review={}{risk}", review.status.word())
                    })
                    .unwrap_or_default();
                // Its hint, and a command's description, before the title,
                // which stays the call's own (`agents-air-extensions`).
                let hint = match hint {
                    None => String::new(),
                    Some(ToolHint::Command { description }) => format!(" hint=command command-title={description:?}"),
                    Some(ToolHint::Mcp { .. }) => " hint=mcp".into(),
                    Some(ToolHint::Skill { .. }) => " hint=skill".into(),
                    Some(ToolHint::Subagent) => " hint=subagent".into(),
                    Some(ToolHint::Message { thread, text }) => format!(" hint=message thread={} message={text:?}", thread.0),
                };
                // Whether Brindle answered the call's permission itself
                // (`agents-mcp-server`, task 5.6).
                let allowed = if list.entries().iter().any(|(_, held)| {
                    matches!(held, Entry::Permission { call: Some(held_call), outcome: Some(PermissionOutcome::AllowedByBrindle { .. }), .. }
                        if held_call == call)
                }) {
                    " allowed-by=brindle"
                } else {
                    ""
                };
                format!(
                    "tool call={call:?} kind={} status={} open={} items={}{more}{summary}{review}{hint}{allowed} {title:?}",
                    tool_kind_word(*kind),
                    tool_status_word(*status),
                    // `yes` while the zone's sheet shows it.
                    if self.sheet == (ZoneSheet::Tool { entry: id }) { "yes" } else { list.tool_state(id, entry).word() },
                    content.len()
                )
            }
            Entry::Permission { call, title, options, outcome, description, asks } => {
                let call = call.as_ref().map(|call| format!(" call={call:?}")).unwrap_or_default();
                // The agent's order, not the row's (the spec's "Debug hooks
                // in an agent zone").
                let options: Vec<String> = options.iter().map(|o| format!("{}:{:?}", o.id, o.name)).collect();
                let outcome = match outcome {
                    None => "pending".to_string(),
                    Some(PermissionOutcome::Selected { option }) => format!("selected:{option}"),
                    Some(PermissionOutcome::Cancelled) => "cancelled".to_string(),
                    Some(PermissionOutcome::AllowedByBrindle { option }) => format!("brindle:{option}"),
                    Some(PermissionOutcome::Ruled { by, .. }) => ruled_word(by),
                };
                // Why no rule may answer it (`agents-permission-rules`).
                let by_hand = by_hand_word(asks.as_ref().and_then(|asked| asked.by_hand.as_ref()));
                // The parts of its tool call's detail shown with it, only
                // when there are some (decision 12).
                // The command, or what is missing, only as the row says it
                // (`agents-permission-command`).
                let shown = list.own_block(id).map(|(_, body)| asked_words(body)).unwrap_or_default();
                // The agent's description of it (`agents-air-extensions`).
                let description = description.as_ref().map(|d| format!(" description={d:?}")).unwrap_or_default();
                format!("permission{call} options={} outcome={outcome}{shown}{by_hand}{description} {title:?}", options.join("|"))
            }
            // Its outcome and message; the card's lines come with it
            // (`agents-form-elicitation`, task 4.4).
            Entry::Question { call, message, outcome, .. } => {
                let outcome = match outcome {
                    None => "waiting",
                    Some(QuestionOutcome::Answered { .. }) => "answered",
                    Some(QuestionOutcome::Skipped) => "declined",
                    Some(QuestionOutcome::Cancelled) => "cancelled",
                    Some(QuestionOutcome::Withdrawn) => "withdrawn",
                };
                let call = call.as_ref().map(|call| format!(" call={call:?}")).unwrap_or_default();
                format!("question{call} outcome={outcome} {message:?}")
            }
            Entry::Notice { level, weight, text } => {
                let level = match level {
                    NoticeLevel::Info => "info",
                    NoticeLevel::Warning => "warn",
                    NoticeLevel::Error => "error",
                };
                let weight = match weight {
                    NoticeWeight::Normal => "",
                    NoticeWeight::Detail => " weight=detail",
                };
                format!("notice level={level}{weight} {text:?}")
            }
            // Its details follow on their own line (`--- failure-details`).
            Entry::Failure(failure) => {
                let actions: Vec<&str> = super::failure::shown_actions(id, list.entries(), self.zone_now()).iter().map(|action| action.word()).collect();
                let actions = if actions.is_empty() { String::new() } else { format!(" actions={}", actions.join(",")) };
                let reason = failure.reason.as_ref().map(|r| format!(" reason={r:?}")).unwrap_or_default();
                format!(
                    "failure severity={} category={} revision={}{actions}{reason} {:?}",
                    severity_word(failure.severity),
                    category_word(failure.category),
                    failure.revision,
                    failure.title
                )
            }
            Entry::Compaction { status, facts, error, summary, .. } => {
                let mut line = format!("compaction status={}", compaction_status_word(status));
                if let Some(trigger) = &facts.trigger {
                    line.push_str(&format!(" trigger={}", trigger_word(trigger)));
                }
                for (key, value) in [("before", facts.before), ("after", facts.after), ("took", facts.took_ms)] {
                    if let Some(value) = value {
                        line.push_str(&format!(" {key}={value}"));
                    }
                }
                if let Some(error) = error {
                    line.push_str(&format!(" error={error:?}"));
                }
                // `yes` while the zone's sheet shows its summary.
                let open = if self.sheet == (ZoneSheet::Compaction { entry: id }) { " open=yes" } else { "" };
                format!("{line} summary={}{open}", summary.len())
            }
            // Each file's own line comes with its row (`agents-mcp-server`,
            // task 5.6).
            Entry::Sent { caption, files } => {
                let state = match files {
                    SentFiles::Looking { .. } => "looking",
                    SentFiles::Looked { .. } => "looked",
                };
                let caption = caption.as_ref().map(|caption| format!(" {caption:?}")).unwrap_or_default();
                format!("sent files={} state={state}{caption}", files.len())
            }
            // The subagent's name, state and task as its record says now,
            // and whether a call is linked, so the line's words can be read
            // without a pointer (`agents-subagent-spawn-line`, decision 13).
            Entry::Subagent { thread } => match self.threads.children().iter().find(|child| child.thread == *thread) {
                Some(child) => {
                    let task = if child.task.is_empty() { String::new() } else { format!(" task={:?}", child.task) };
                    let linked = if child.call.is_some() { " linked" } else { "" };
                    format!("subagent thread={} name={:?} state={}{task}{linked}", thread.0, child.name, entry_state_word(&child.state))
                }
                None => format!("subagent thread={} state=unknown", thread.0),
            },
            // The line's own name, the record's.
            Entry::SubagentMessage { thread, task } => {
                let task = task.as_ref().map(|task| format!(" task={task:?}")).unwrap_or_default();
                match self.threads.children().iter().find(|child| child.thread == *thread) {
                    Some(child) => format!("subagent-message thread={} name={:?}{task}", thread.0, child.name),
                    None => format!("subagent-message thread={} state=unknown{task}", thread.0),
                }
            }
        }
    }
}

/// A subagent's state as the dump's `--- child` and subagent entry lines
/// say it.
fn entry_state_word(state: &ChildState) -> String {
    match state {
        ChildState::Running => "running".to_string(),
        ChildState::Blocked => "blocked".to_string(),
        ChildState::Ended { end } => match end {
            ChildEnd::Completed => "completed".to_string(),
            ChildEnd::Failed => "failed".to_string(),
            ChildEnd::Cancelled => "cancelled".to_string(),
            ChildEnd::Disconnected => "disconnected".to_string(),
            ChildEnd::Other { name } => format!("other:{name}"),
        },
    }
}

/// What a pending request's `body` says it approves, after its line's
/// options: the count of its detail's parts, then the command, or what is
/// missing, the directory that isn't the session's, and whether there are
/// other parameters, only as the row says it (`agents-permission-command`).
fn asked_words(body: &BlockBody) -> String {
    let BlockBody::Permission { detail, says, directory, parameters, .. } = body else { return String::new() };
    if detail.is_empty() {
        return String::new();
    }
    let says = match says {
        Says::Shown => String::new(),
        Says::Command { text, cut } => format!(" command={:?}{}", text.as_ref(), if *cut { " cut=yes" } else { "" }),
        Says::Unread => " command=unread".into(),
        Says::NoCommand => " command=none".into(),
        Says::NoDetails => " details=none".into(),
        Says::Incomplete => " details=incomplete".into(),
        Says::Garbled => " details=unread".into(),
    };
    let cwd = directory.as_ref().map(|cwd| format!(" cwd={:?}", cwd.as_ref())).unwrap_or_default();
    let parameters = if *parameters { " parameters=yes" } else { "" };
    // An input's length by the buttons is drawn only while its box scrolls.
    let parts = detail.iter().filter(|shown| !matches!(shown.part, tool::DetailPart::InputLength { .. })).count();
    format!(" detail={parts}{says}{cwd}{parameters}")
}

fn severity_word(severity: Severity) -> &'static str {
    match severity {
        Severity::Warning => "warning",
        Severity::Error => "error",
    }
}

fn category_word(category: FailureCategory) -> &'static str {
    match category {
        FailureCategory::Service => "service",
        FailureCategory::Limit => "limit",
        FailureCategory::Request => "request",
        FailureCategory::Connection => "connection",
        FailureCategory::Unknown => "unknown",
    }
}

fn compaction_status_word(status: &CompactionStatus) -> String {
    match status {
        CompactionStatus::InProgress => "in_progress".into(),
        CompactionStatus::Completed => "completed".into(),
        CompactionStatus::Failed => "failed".into(),
        CompactionStatus::Cancelled => "cancelled".into(),
        CompactionStatus::Other { name } => format!("other:{name}"),
    }
}

fn trigger_word(trigger: &CompactionTrigger) -> String {
    match trigger {
        CompactionTrigger::Manual => "manual".into(),
        CompactionTrigger::Automatic => "automatic".into(),
        CompactionTrigger::Idle => "idle".into(),
        CompactionTrigger::Other { name } => format!("other:{name}"),
    }
}

fn mode_word(mode: ModeKind) -> &'static str {
    match mode {
        ModeKind::Standard => "standard",
        ModeKind::Plan => "plan",
        ModeKind::AutoReview => "auto_review",
        ModeKind::FullAccess => "full_access",
    }
}

#[cfg(test)]
mod tests {
    use super::super::harness::*;
    use super::super::*;
    use super::*;
    use std::collections::BTreeMap;
    use crate::agent::transcript::{ContextUsage, Continuation, Cost, Event};

    /// `agents-transcript-verbosity` 3.3: a zone at `normal` lists the
    /// notices it draws and counts the hidden; shown with the toggle, a
    /// detail notice says its weight and the count line goes.
    #[test]
    fn the_dump_lists_drawn_notices_and_counts_the_hidden() {
        let mut zone = Zone::ready();
        zone.feed(&[
            added(1, Entry::Notice { level: NoticeLevel::Warning, weight: NoticeWeight::Detail, text: "the agent offered 112 commands; 100 are kept".into() }),
            added(2, Entry::Notice { level: NoticeLevel::Warning, weight: NoticeWeight::Normal, text: "a line was lost".into() }),
        ]);
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        assert!(dump.contains("--- entry 2 notice level=warn \"a line was lost\"\n"), "{dump}");
        assert!(!dump.contains("are kept"), "{dump}");
        assert!(dump.contains("--- notices-hidden count=1\n"), "{dump}");

        zone.model.toggle_detail_notices();
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        assert!(
            dump.contains("--- entry 1 notice level=warn weight=detail \"the agent offered 112 commands; 100 are kept\"\n"),
            "{dump}"
        );
        assert!(dump.contains("--- entry 2 notice level=warn \"a line was lost\"\n"), "{dump}");
        assert!(!dump.contains("notices-hidden"), "{dump}");
    }

    /// `agents-git-status` 4.3: no git line before the zone asks; once it
    /// has, `--- git zone=ID state=…` (no zone in the wait text), the
    /// state's fields after.
    #[test]
    fn the_dump_has_a_git_line_once_the_zone_asks() {
        use brindle_remote_protocol::client::GitState;
        let mut zone = Zone::ready();
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        assert!(!dump.contains("--- git"), "{dump}");

        let style = brindle_term_core::shell_integration::PathStyle::Posix;
        let dir = zone.model.git_mut().trigger(GitTrigger::Opened, Some("/w"), style, true).expect("asks");
        zone.model.git_mut().sent(Ok(7));
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        assert_eq!(dir, "/w");
        assert!(dump.contains("--- git zone=1 state=reading\n"), "{dump}");

        zone.model.git_mut().answered(Some(7), "/w", GitState::NoGit, DUMP_NOW);
        assert!(zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW).contains("--- git zone=1 state=no-git\n"));
        assert!(zone.model.wait_text(&found(&zone.model), &linux, DUMP_NOW).contains("--- git state=no-git\n"));
    }

    /// `agents-form-elicitation` 4.4: a waiting question's card, each
    /// field with its kind, flags, value and the problem shown, a secret's
    /// value hidden, and the preview shown; once answered, its summary.
    #[test]
    fn the_dump_shows_a_questions_card_and_its_summary() {
        use super::super::question::FieldEdit;
        use crate::agent::transcript::{Field, FormValue};
        let mut asked = question(Some("call_1"), "Which size?");
        if let Entry::Question { form, .. } = &mut asked {
            form.fields.push(Field {
                key: "token".into(),
                title: Some("Token".into()),
                description: None,
                required: false,
                secret: true,
                kind: FieldKind::Text { format: None, min_length: None, max_length: None, pattern: None, default: None },
            });
        }
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user("go")), turn(TurnState::Working), added(2, asked), turn(TurnState::Blocked)]);
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        let card = [
            "--- entry 2 question call=\"call_1\" outcome=waiting \"Which size?\"",
            "--- card entry=2 submit=disabled step=\"size\" 1/3",
            "--- field entry=2 key=\"size\" kind=single required value=none \"Size\"",
            "--- field entry=2 key=\"name\" kind=text value=\"\" \"Name\"",
            "--- field entry=2 key=\"token\" kind=text secret value=\"\" \"Token\"",
        ]
        .join("\n");
        assert!(dump.contains(&format!("{card}\n--- conversation")), "{dump}");

        zone.model.edit_question(EntryId(2), "size", FieldEdit::Picked("l".into()));
        zone.model.edit_question(EntryId(2), "name", FieldEdit::Typed("Ada Lovelace".into()));
        zone.model.leave_field(EntryId(2), "name");
        zone.model.edit_question(EntryId(2), "token", FieldEdit::Typed("s3cret".into()));
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        let card = [
            "--- card entry=2 submit=disabled step=\"size\" 1/3",
            "--- field entry=2 key=\"size\" kind=single required value=\"l\" \"Size\"",
            "--- field entry=2 key=\"name\" kind=text value=\"Ada Lovelace\" problem=\"takes at most 8 characters\" \"Name\"",
            "--- field entry=2 key=\"token\" kind=text secret value=hidden \"Token\"",
            "--- preview entry=2 key=\"size\" \"Large preview\"",
        ]
        .join("\n");
        assert!(dump.contains(&card), "{dump}");
        assert!(!dump.contains("s3cret"), "a secret never shows: {dump}");

        // A refused reply's reason is on the card's line.
        zone.model.sent(7, super::super::ledger::Sent::Reply(EntryId(2)));
        zone.model.replied(7, Err(crate::server::agent::ReplyError::Failed("question 2: no".into())));
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        assert!(dump.contains("--- card entry=2 submit=disabled step=\"size\" 1/3 refused=\"question 2: no\"\n"), "{dump}");

        let values = BTreeMap::from([
            ("size".to_string(), FormValue::Text("l".into())),
            ("token".to_string(), FormValue::Hidden),
        ]);
        zone.feed(&[replied(2, QuestionOutcome::Answered { values })]);
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        let summary = [
            "--- entry 2 question call=\"call_1\" outcome=answered \"Which size?\"",
            "--- summary entry=2 \"Size\" \"Large\"",
            "--- summary entry=2 \"Token\" \"answered, hidden\"",
        ]
        .join("\n");
        assert!(dump.contains(&summary), "{dump}");
        assert!(!dump.contains("--- card"), "{dump}");
        zone.feed(&[added(3, question(None, "And?")), replied(3, QuestionOutcome::Withdrawn)]);
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        assert!(dump.contains("--- entry 3 question outcome=withdrawn \"And?\"\n--- summary entry=3 no-longer-needed\n"), "{dump}");
    }

    /// `agents-question-steps` 1.6 and 1.7: the card line names the step of
    /// a card with step tabs and nothing of a one-field card's; a declined
    /// question reads `declined`, a cancelled one `cancelled`, a withdrawn
    /// one `no-longer-needed`.
    #[test]
    fn the_dump_names_the_step_and_a_declined_question() {
        use super::super::question::{Direction, QuestionStep};
        use crate::agent::transcript::{Field, Form};
        let one = Entry::Question {
            call: None,
            message: "Name?".into(),
            form: Form {
                title: None,
                description: None,
                fields: vec![Field {
                    key: "name".into(),
                    title: Some("Name".into()),
                    description: None,
                    required: false,
                    secret: false,
                    kind: FieldKind::Text { format: None, min_length: None, max_length: None, pattern: None, default: None },
                }],
            },
            outcome: None,
        };
        let mut zone = Zone::ready();
        zone.feed(&[added(1, one), added(2, question(None, "Which size?"))]);
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        assert!(dump.contains("--- card entry=1 submit=enabled\n"), "a one-field card reads as before: {dump}");
        assert!(dump.contains("--- card entry=2 submit=disabled step=\"size\" 1/2\n"), "{dump}");
        zone.model.question_neighbour(EntryId(2), Direction::Following);
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        assert!(dump.contains("--- card entry=2 submit=disabled step=\"name\" 2/2\n"), "{dump}");
        zone.model.question_jump(EntryId(2), QuestionStep::Review);
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        assert!(dump.contains("--- card entry=2 submit=disabled step=review\n"), "{dump}");

        zone.feed(&[
            replied(1, QuestionOutcome::Skipped),
            replied(2, QuestionOutcome::Cancelled),
            added(3, question(None, "And?")),
            replied(3, QuestionOutcome::Withdrawn),
        ]);
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        assert!(dump.contains("outcome=declined \"Name?\"\n--- summary entry=1 declined\n"), "{dump}");
        assert!(dump.contains("outcome=cancelled \"Which size?\"\n--- summary entry=2 cancelled\n"), "{dump}");
        assert!(dump.contains("outcome=withdrawn \"And?\"\n--- summary entry=3 no-longer-needed\n"), "{dump}");
        assert!(!dump.contains("skipped"), "{dump}");
    }

    /// `agents-form-elicitation` 4.6: the agent's own turn's line, after the
    /// `--- agent` line, only while it runs.
    #[test]
    fn the_dump_shows_the_agents_own_turn() {
        let mut zone = Zone::ready();
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        assert!(!dump.contains("agent-turn"), "{dump}");
        zone.feed(&[agent_turn(AgentTurn::Running)]);
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        let mut lines = dump.lines();
        assert!(lines.next().unwrap().contains(" activity=working status=working "), "{dump}");
        assert_eq!(lines.next(), Some("--- agent-turn state=running"), "{dump}");
        assert!(dump.contains("--- working \"Fake is working\"\n"), "{dump}");
        zone.feed(&[agent_turn(AgentTurn::Stopping)]);
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        assert!(dump.contains("--- agent-turn state=stopping\n"), "{dump}");
        assert!(dump.contains("--- working \"Stopping…\"\n"), "{dump}");
        zone.feed(&[agent_turn(AgentTurn::Idle)]);
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        assert!(!dump.contains("agent-turn"), "{dump}");
        assert!(dump.lines().next().unwrap().contains(" status=idle "), "{dump}");
    }

    /// Decision 15: the dump's lines, and what `--wait-for` matches.
    #[test]
    fn the_dump_describes_the_zone() {
        let mut zone = Zone::ready();
        zone.feed(&[
            added(1, user("hi")),
            turn(TurnState::Working),
            added(2, agent("Hello!")),
            added(3, thought("Considering")),
            added(4, Entry::tool("call_1".into(), "Read main.rs".into(), ToolKind::Read, ToolStatus::Pending)),
            tool_completed(4),
            added(5, permission("Run cargo test?")),
            added(6, Entry::Notice { level: NoticeLevel::Warning, weight: NoticeWeight::Normal, text: "1 line was not an ACP message".into() }),
            queue(waiting()),
        ]);
        let expected = "\
--- agent zone=1 state=ready name=\"Fake Agent\" turn=working activity=working status=working link=up session=open continue=none:not-ended
--- entry 1 user \"hi\"
--- entry 2 agent \"Hello!\"
--- block entry=2 part=0 kind=paragraph \"Hello!\"
--- steps key=3 open=true title=\"Took 3 steps\"
--- entry 3 thought open=false \"Considering\"
--- block entry=3 part=0 kind=paragraph \"Considering\"
--- entry 4 tool call=\"call_1\" kind=read status=completed open=none items=0 \"Read main.rs\"
--- entry 5 permission call=\"call_2\" options=reject-once:\"Reject\"|allow-once:\"Allow once\" outcome=pending detail=1 details=incomplete \"Run cargo test?\"
--- entry 6 notice level=warn \"1 line was not an ACP message\"
--- working \"Working…\"
--- queued waiting \"next\"
--- conversation entries=6 at=end earlier=none
--- prompt status=streaming
";
        assert_eq!(zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW), expected);
        let wait = zone.model.wait_text(&found(&zone.model), &linux, DUMP_NOW);
        assert!(wait.starts_with("--- agent state=ready name=\"Fake Agent\" turn=working"), "{wait}");
        assert!(wait.contains("--- conversation entries=6 earlier=none\n"), "{wait}");

        let mut zone = Zone::new(None);
        zone.model.set_note("the profile \"Old\" is gone; this tab uses \"Fake\"");
        zone.model.not_started(StartFailure::TooOld { endpoint: "A8".into() });
        zone.model.submit("x", false);
        let dump = zone.model.describe(2, false, &found(&zone.model), &linux, DUMP_NOW);
        assert_eq!(
            dump,
            "--- agent zone=2 state=not-started message=\"the terminal server on A8 is too old for agent sessions; \
             it will update once its terminals have ended\" turn=idle activity=none status=none link=up session=open \
             continue=none:no-conversation\n\
             --- note \"the profile \\\"Old\\\" is gone; this tab uses \\\"Fake\\\"\"\n\
             --- conversation entries=0 at=away earlier=none\n\
             --- prompt status=disabled\n"
        );
        assert_eq!(zone.model.note(), Some("the profile \"Old\" is gone; this tab uses \"Fake\""));
        let mut held = Zone::ready();
        held.feed(&[queue(held_slot())]);
        held.model.sent(1, held.model.sent_prompt("next", false));
        held.model.replied(1, Err("the agent isn't ready".into()));
        let dump = held.model.describe(1, true, &found(&held.model), &linux, DUMP_NOW);
        assert!(dump.contains("--- queued held reason=stopped:max_tokens resend=yes \"next\"\n"), "{dump}");
        assert!(dump.ends_with("--- prompt status=ready refusal=\"the agent isn't ready\"\n"), "{dump}");
        assert_eq!(held.model.banner("A8"), None);
        held.model.set_link(Link::Reconnecting);
        assert_eq!(held.model.link(), Link::Reconnecting);
        assert_eq!(held.model.banner("A8").as_deref(), Some("reconnecting to A8…"));
        assert!(held.model.describe(1, true, &found(&held.model), &linux, DUMP_NOW).contains("link=reconnecting"));
    }

    // agents-plans 4.4: the `--- plan` and `--- plan-item` lines.

    fn plan_item(text: &str, status: ItemStatus, priority: Priority) -> crate::agent::transcript::PlanItem {
        crate::agent::transcript::PlanItem { text: text.into(), status, priority }
    }

    fn plan_event(id: &str, body: PlanBody) -> Event {
        Event::Plan { plan: crate::agent::transcript::Plan { id: id.into(), body } }
    }

    #[test]
    fn the_dump_has_a_line_per_plan_and_per_item_after_the_lists() {
        let mut zone = Zone::ready();
        zone.feed(&[
            added(1, user("go")),
            plan_event("", PlanBody::Items {
                items: vec![
                    plan_item("Read the test", ItemStatus::Completed, Priority::Medium),
                    plan_item("Fix it", ItemStatus::InProgress, Priority::Medium),
                ],
                omitted: 0,
            }),
            plan_event("design", PlanBody::Markdown {
                text: "# Migration\nMove the \"store\".".into(),
                path: Some("/p/PLAN.md".into()),
                cut: false,
            }),
        ]);
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        let expected = "\
--- plan id=\"\" kind=items done=1 total=2 open=no current=\"Fix it\"
--- plan-item plan=\"\" index=0 status=completed priority=medium \"Read the test\"
--- plan-item plan=\"\" index=1 status=in-progress priority=medium \"Fix it\"
--- plan id=\"design\" kind=markdown open=no title=\"Migration\" path=\"/p/PLAN.md\" \"# Migration\\nMove the \\\"store\\\".\"
--- entry 1 user \"go\"
";
        assert!(dump.contains(expected), "{dump}");
        // `--wait-for` matches them, and a toggle shows on every plan.
        assert!(zone.model.wait_text(&found(&zone.model), &linux, DUMP_NOW).contains("done=1 total=2"));
        assert!(zone.model.toggle_plan());
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        assert!(dump.contains("--- plan id=\"\" kind=items done=1 total=2 open=yes"), "{dump}");
        assert!(dump.contains("--- plan id=\"design\" kind=markdown open=yes"), "{dump}");
        let ids: Vec<&str> = zone.model.plans().plans().iter().map(|shown| shown.id()).collect();
        assert_eq!(ids, ["", "design"]);
        // Removed, the lines go.
        zone.feed(&[Event::PlanRemoved { id: String::new() }, Event::PlanRemoved { id: "design".into() }]);
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        assert!(!dump.contains("--- plan"), "{dump}");
    }

    #[test]
    fn plan_lines_name_every_status_and_priority_and_say_what_was_left_out() {
        let statuses = [
            (ItemStatus::Pending, "pending"),
            (ItemStatus::InProgress, "in-progress"),
            (ItemStatus::Completed, "completed"),
            (ItemStatus::Cancelled, "cancelled"),
            (ItemStatus::Other { name: "blocked".into() }, "other:blocked"),
        ];
        let priorities = [
            (Priority::High, "high"),
            (Priority::Medium, "medium"),
            (Priority::Low, "low"),
            (Priority::Other { name: "urgent".into() }, "other:urgent"),
        ];
        for (status, word) in &statuses {
            assert_eq!(item_status_word(status), *word);
        }
        for (priority, word) in &priorities {
            assert_eq!(priority_word(priority), *word);
        }
        let mut zone = Zone::ready();
        zone.feed(&[
            plan_event("steps", PlanBody::Items {
                items: vec![
                    plan_item("a\nb\t\"c\"", ItemStatus::Completed, Priority::High),
                    plan_item("d", ItemStatus::Cancelled, Priority::Other { name: "urgent".into() }),
                ],
                omitted: 44,
            }),
            plan_event("notes", PlanBody::Markdown { text: "no heading\nhere".into(), path: None, cut: true }),
        ]);
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        let expected = "\
--- plan id=\"steps\" kind=items done=1 total=2 open=no omitted=44
--- plan-item plan=\"steps\" index=0 status=completed priority=high \"a\\nb\\t\\\"c\\\"\"
--- plan-item plan=\"steps\" index=1 status=cancelled priority=other:urgent \"d\"
--- plan id=\"notes\" kind=markdown open=no title=\"no heading\" cut=yes \"no heading\\nhere\"
";
        assert!(dump.contains(expected), "{dump}");
    }

    /// `remote-login-environment` 5.4: an endpoint note shows below a
    /// restore's, each its own dump line, and a later start's replaces it.
    #[test]
    fn an_endpoint_note_shows_below_a_restores_note() {
        const FELL_BACK: &str = "the login shell's environment on A8 wasn't read (it took longer than 10 s), \
                                 so this program has the SSH session's environment";
        let mut zone = Zone::ready();
        assert_eq!(zone.model.notes().count(), 0);
        zone.model.set_endpoint_note(FELL_BACK);
        assert_eq!(zone.model.notes().collect::<Vec<_>>(), [FELL_BACK]);
        assert_eq!(zone.model.note(), None);
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        assert!(dump.contains(&format!("--- note {FELL_BACK:?}\n")), "{dump}");

        zone.model.set_note("the profile \"Old\" is gone; this tab uses \"Fake\"");
        let again = "the login shell's environment on A8 wasn't read (no login shell is set), \
                     so this program has the SSH session's environment";
        zone.model.set_endpoint_note(again);
        assert_eq!(
            zone.model.notes().collect::<Vec<_>>(),
            ["the profile \"Old\" is gone; this tab uses \"Fake\"", again]
        );
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        let notes: Vec<&str> = dump.lines().filter(|line| line.starts_with("--- note ")).collect();
        assert_eq!(
            notes,
            [
                "--- note \"the profile \\\"Old\\\" is gone; this tab uses \\\"Fake\\\"\"".to_string(),
                format!("--- note {again:?}"),
            ]
        );
    }

    /// `agents-air-codex` 4.1 and the spec's "Codex's plan command" and "On
    /// in the list": the commands line counts the commands that set an
    /// option, and `/plan`'s completion row ends `(On)` while it holds.
    #[test]
    fn the_dump_counts_commands_that_set_an_option() {
        use crate::agent::transcript::SetsOption;
        let mut zone = with_lists();
        let plan = SlashCommand {
            name: "plan".into(),
            description: "Plan first".into(),
            hint: None,
            skill: None,
            sets: Some(SetsOption { option: "mode".into(), value: "plan".into(), reset: Some("auto".into()) }),
            prefix: false,
        };
        let compact = SlashCommand { name: "compact".into(), description: "Free up context".into(), hint: None, skill: None, sets: None, prefix: false };
        zone.feed(&[Event::commands(vec![plan, compact])]);
        let wait = zone.model.wait_text(&found(&zone.model), &linux, DUMP_NOW);
        assert!(wait.contains("--- commands count=2 sets=1\n"), "{wait}");
        zone.model.typed("/pl", 3, false);
        let wait = zone.model.wait_text(&found(&zone.model), &linux, DUMP_NOW);
        assert!(wait.contains("/plan    Plan first\n"), "off: {wait}");
        let mut options = zone.model.options.clone();
        if let OptionControl::Select { current, .. } = &mut options[0].kind {
            *current = "plan".into();
        }
        zone.feed(&[Event::options(options)]);
        zone.model.typed("/pl", 3, false);
        let wait = zone.model.wait_text(&found(&zone.model), &linux, DUMP_NOW);
        assert!(wait.contains("/plan    Plan first  (On)\n"), "{wait}");
    }

    /// `agents-commands` 4.4: the lists' lines after the notes and before
    /// the entries, the completion's after the prompt line, names escaped;
    /// `--wait-for` sees them too; an agent with neither has no line.
    #[test]
    fn the_dump_shows_the_commands_the_options_and_the_completion() {
        assert!(!Zone::ready().model.describe(1, true, &found(&Zone::ready().model), &linux, DUMP_NOW).contains("--- option"));
        let mut zone = with_lists();
        zone.feed(&[added(1, user("hi"))]);
        zone.model.typed("/co", 3, false);
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        let lines: Vec<&str> = dump.lines().collect();
        let at = |prefix: &str| lines.iter().position(|line| line.starts_with(prefix)).unwrap_or_else(|| panic!("{prefix}: {dump}"));
        assert_eq!(lines[at("--- commands")], "--- commands count=2");
        assert_eq!(
            lines[at("--- option")..at("--- option") + 3],
            [
                "--- option id=\"mode\" category=mode kind=select current=\"auto\" name=\"Mode\" choices=2",
                "--- option id=\"model\" category=model kind=select current=\"opus\" name=\"Model\" choices=2",
                "--- option id=\"fast\" category=other:speed kind=toggle current=off name=\"Fast \\\"mode\\\"\"",
            ]
        );
        assert!(at("--- commands") < at("--- entry"), "{dump}");
        assert_eq!(lines[at("--- completion")], "--- completion query=\"co\" highlighted=0");
        assert!(at("--- prompt") < at("--- completion"), "{dump}");
        assert_eq!(lines[at("--- completion") + 1], "/compact  <how>  about compact");
        let wait = zone.model.wait_text(&found(&zone.model), &linux, DUMP_NOW);
        assert!(wait.contains("--- commands count=2\n") && wait.contains("--- completion query=\"co\""), "{wait}");
    }

    /// Decision 11: block and link lines follow each agent message's and
    /// thought's entry line; user messages have none.
    #[test]
    fn the_dump_shows_each_part_and_link() {
        let mut zone = Zone::ready();
        zone.feed(&[
            added(1, user("**hi**")),
            added(2, agent("Try:\n\n```rust\nfn main() {}\n```\nSee [docs](https://example.com) or <mailto:a@example.com> [x](javascript:void).")),
            added(3, thought("- [ ] check `x`\n- see https://t.example")),
        ]);
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        let expected = "\
--- entry 1 user \"**hi**\"
--- entry 2 agent \"Try:\\n\\n```rust\\nfn main() {}\\n```\\nSee [docs](https://example.com) or <mailto:a@example.com> [x](javascript:void).\"
--- block entry=2 part=0 kind=paragraph \"Try:\"
--- block entry=2 part=1 kind=code:rust \"fn main() {}\\n\"
--- block entry=2 part=2 kind=paragraph \"See docs or mailto:a@example.com x.\"
--- link entry=2 part=2 target=\"https://example.com\" text=\"docs\" action=open
--- link entry=2 part=2 target=\"mailto:a@example.com\" text=\"mailto:a@example.com\" action=confirm
--- link entry=2 part=2 target=\"javascript:void\" text=\"x\" action=refuse:scheme
--- entry 3 thought open=false \"- [ ] check `x`\\n- see https://t.example\"
--- block entry=3 part=0 kind=list \"- [ ] check x\\n- see https://t.example\"
--- link entry=3 part=0 target=\"https://t.example\" text=\"https://t.example\" action=open
--- conversation entries=3 at=end earlier=none
";
        assert!(dump.contains(expected), "{dump}");
        assert!(!dump.contains("--- block entry=1"), "{dump}");
        let wait = zone.model.wait_text(&found(&zone.model), &linux, DUMP_NOW);
        assert!(wait.contains("--- block entry=2 part=1 kind=code:rust \"fn main() {}\\n\"\n"), "{wait}");
        assert!(wait.contains("--- link entry=2 part=2 target=\"https://example.com\" text=\"docs\" action=open\n"), "{wait}");
        // The plan is the caller's: Windows refuses a file link with no drive.
        zone.feed(&[added(4, agent("[f](file:///etc/hosts)"))]);
        let windows = |uri: &str| crate::links::plan(uri, "thishost", true);
        assert!(zone.model.wait_text(&found(&zone.model), &windows, DUMP_NOW).contains("action=refuse:no-drive\n"));
    }

    /// `agents-air-codex` 3.3 and the spec's "Message phases in the dump":
    /// a commentary step's line names its phase and whether its sheet
    /// shows; an answer names its phase; an unphased message is unchanged;
    /// a commentary that ended its turn is no step.
    #[test]
    fn the_dump_names_a_messages_phase_and_a_commentary_step() {
        use crate::agent::transcript::{MessagePhase, StopReason};
        let mut zone = Zone::ready();
        zone.feed(&[
            added(1, user("go")),
            turn(TurnState::Working),
            added(2, Entry::agent_in("Checking.", Some(MessagePhase::Commentary))),
        ]);
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        assert!(dump.contains("--- entry 2 agent phase=commentary step=yes open=no \"Checking.\"\n"), "{dump}");
        assert!(zone.model.open_sheet(ZoneSheet::Commentary { entry: EntryId(2) }));
        let wait = zone.model.wait_text(&found(&zone.model), &linux, DUMP_NOW);
        assert!(wait.contains("--- entry 2 agent phase=commentary step=yes open=yes \"Checking.\"\n"), "{wait}");
        zone.feed(&[added(3, Entry::agent_in("Done.", Some(MessagePhase::FinalAnswer)))]);
        let wait = zone.model.wait_text(&found(&zone.model), &linux, DUMP_NOW);
        assert!(wait.contains("--- entry 3 agent phase=final_answer \"Done.\"\n"), "{wait}");
        assert!(wait.contains("--- entry 2 agent phase=commentary step=yes"), "{wait}");
        // A turn ended on commentary: a message, no step.
        zone.feed(&[
            turn(TurnState::Ended { stop: StopReason::EndTurn }),
            added(4, user("again")),
            turn(TurnState::Working),
            added(5, Entry::agent_in("Looking.", Some(MessagePhase::Commentary))),
            turn(TurnState::Ended { stop: StopReason::Cancelled }),
            added(6, user("hi")),
            added(7, agent("Hello!")),
        ]);
        let wait = zone.model.wait_text(&found(&zone.model), &linux, DUMP_NOW);
        assert!(wait.contains("--- entry 5 agent phase=commentary \"Looking.\"\n"), "{wait}");
        assert!(wait.contains("--- entry 7 agent \"Hello!\"\n"), "{wait}");
    }

    /// OpenSpec change `agents-user-bubble-one-part`: a user entry's line
    /// says `open=yes` while its message's sheet shows.
    #[test]
    fn a_user_line_says_while_its_message_sheet_is_open() {
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user("go")), added(2, agent("ok"))]);
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        assert!(dump.contains("--- entry 1 user \"go\"\n"), "{dump}");
        assert!(zone.model.open_sheet(ZoneSheet::Message { entry: EntryId(1) }));
        let wait = zone.model.wait_text(&found(&zone.model), &linux, DUMP_NOW);
        assert!(wait.contains("--- entry 1 user open=yes \"go\"\n"), "{wait}");
        assert!(!wait.contains("--- entry 2 agent open"), "{wait}");
    }

    /// OpenSpec change `agents-user-bubble-one-part`, task 3.4: a selection
    /// made in the message's sheet names its ends `sheet:N.0.0:B`, and its
    /// text is what `Copy` would give; the line goes with the sheet.
    #[test]
    fn the_selection_line_names_a_point_in_the_messages_sheet() {
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user("go and see")), added(2, agent("ok"))]);
        assert!(zone.model.open_sheet(ZoneSheet::Message { entry: EntryId(1) }));
        let at = |offset| ChatPoint { place: crate::agent::model::Place::Sheet, entry: EntryId(1), part: 0, text: 0, offset };
        zone.model.select_press(Which::Main, at(3), 1, false);
        zone.model.select_drag(Which::Main, at(6));
        zone.model.select_release(Which::Main);
        let wait = zone.model.wait_text(&found(&zone.model), &linux, DUMP_NOW);
        assert!(wait.contains("--- agent-selection from=sheet:1.0.0:3 to=sheet:1.0.0:6 \"and\"\n"), "{wait}");
        zone.model.close_sheet();
        let wait = zone.model.wait_text(&found(&zone.model), &linux, DUMP_NOW);
        assert!(!wait.contains("--- agent-selection"), "it went with the sheet: {wait}");
    }

    /// OpenSpec change `agents-ui-reference-gaps`, decision 10: a relayed
    /// entry's line (nested, one line, open while its sheet shows), a
    /// citation line after its block's links, a tool call's `open=yes`
    /// while its sheet shows, and a resolved default on its option's line.
    #[test]
    fn the_dump_shows_relayed_text_citations_sheets_and_defaults() {
        use crate::agent::transcript::{Citation, ToolStatus};
        let mut zone = Zone::ready();
        let item = vec![crate::agent::transcript::ToolItem::Text { text: "x".into(), cut: false }];
        zone.feed(&[
            added(1, user("go")),
            added(2, super::super::harness::tool_entry("c1", ToolStatus::Completed, item)),
            added(3, Entry::Relayed { text: "keep\ngoing".into() }),
            added(4, agent("See [docs](https://example.com).")),
            Event::Cited {
                id: EntryId(4),
                citation: Citation {
                    at: 32,
                    uri: "https://docs.rs/gpui".into(),
                    name: "gpui".into(),
                    title: Some("gpui".into()),
                    description: None,
                },
            },
        ]);
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        assert!(dump.contains("--- entry 3 relayed after=2 open=no \"keep going\"\n"), "{dump}");
        let expected = "\
--- block entry=4 part=0 kind=paragraph \"See docs. docs.rs\"
--- link entry=4 part=0 target=\"https://example.com\" text=\"docs\" action=open
--- citation entry=4 part=0 target=\"https://docs.rs/gpui\" text=\"docs.rs\" title=\"gpui\" action=open
";
        assert!(dump.contains(expected), "{dump}");
        assert!(zone.model.open_sheet(ZoneSheet::Relayed { entry: EntryId(3) }));
        let wait = zone.model.wait_text(&found(&zone.model), &linux, DUMP_NOW);
        assert!(wait.contains("--- entry 3 relayed after=2 open=yes \"keep going\"\n"), "{wait}");
        assert!(zone.model.open_sheet(ZoneSheet::Tool { entry: EntryId(2) }));
        let wait = zone.model.wait_text(&found(&zone.model), &linux, DUMP_NOW);
        assert!(wait.contains("--- entry 2 tool call=\"c1\" kind=edit status=completed open=yes items=1"), "{wait}");
        assert!(wait.contains("--- entry 3 relayed after=2 open=no"), "{wait}");
        let mut effort = SessionOption {
            id: "effort".into(),
            name: "Effort".into(),
            description: None,
            category: OptionCategory::ThoughtLevel,
            kind: OptionControl::Select {
                current: "default".into(),
                choices: vec![crate::agent::transcript::OptionChoice { value: "default".into(), name: "Default".into(), description: None, group: None, efforts: None, mode: None }],
            },
            default: None,
            recommended: None,
        };
        effort.default = Some(crate::agent::transcript::OptionDefault { choice: "default".into(), resolves_to: "high".into() });
        zone.feed(&[Event::options(vec![effort])]);
        let wait = zone.model.wait_text(&found(&zone.model), &linux, DUMP_NOW);
        assert!(
            wait.contains("--- option id=\"effort\" category=thought_level kind=select current=\"default\" name=\"Effort\" choices=1 default=\"default\" resolves=\"high\"\n"),
            "{wait}"
        );
    }

    /// Was the e2e case `agent-markdown-links` (OpenSpec change
    /// `e2e-move-down`): every kind of link in one message, each a `--- link`
    /// line with its target, text and action, a bare `file:` URL found as
    /// one too, for this host and another; a URL in a code span is no link.
    #[test]
    fn the_dump_shows_every_kind_of_link_and_none_in_code() {
        let mut zone = Zone::ready();
        let answer = "See [inline](https://example.com/inline) and:\n\n\
            - [ref][r]\n\
            - bare https://example.com/bare\n\
            - <mailto:dev@example.com>\n\
            - [x](javascript:void)\n\
            - file://otherhost/share/x\n\
            - file:///tmp/x\n\
            - ![pic](https://example.com/p.png)\n\
            - `https://example.com/code`\n\n\
            [r]: https://example.com/ref\n";
        zone.feed(&[added(1, user("hi")), added(2, agent(answer))]);
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        let links: Vec<&str> = dump.lines().filter(|line| line.starts_with("--- link ")).collect();
        assert_eq!(
            links,
            [
                "--- link entry=2 part=0 target=\"https://example.com/inline\" text=\"inline\" action=open",
                "--- link entry=2 part=1 target=\"https://example.com/ref\" text=\"ref\" action=open",
                "--- link entry=2 part=1 target=\"https://example.com/bare\" text=\"https://example.com/bare\" action=open",
                "--- link entry=2 part=1 target=\"mailto:dev@example.com\" text=\"mailto:dev@example.com\" action=confirm",
                "--- link entry=2 part=1 target=\"javascript:void\" text=\"x\" action=refuse:scheme",
                "--- link entry=2 part=1 target=\"file://otherhost/share/x\" text=\"file://otherhost/share/x\" action=refuse:other-host",
                "--- link entry=2 part=1 target=\"file:///tmp/x\" text=\"file:///tmp/x\" action=confirm",
                "--- link entry=2 part=1 target=\"https://example.com/p.png\" text=\"[image: pic] https://example.com/p.png\" action=open",
            ],
            "{dump}"
        );
        let list = dump.lines().find(|line| line.starts_with("--- block entry=2 part=1 ")).expect("the list");
        assert!(list.ends_with("\\n- https://example.com/code\""), "the code span's URL is shown: {list}");
    }

    /// `agents-markdown-long-blocks` decision 5: a table split into parts
    /// is one `--- block` line, its head once and every row, `part=K`
    /// counting top-level blocks, its links all under that `K`.
    #[test]
    fn a_split_table_is_one_block_line_in_the_dump() {
        let mut zone = Zone::ready();
        let mut table = String::from("| [h](https://h.example) | b |\n| - | - |\n");
        for n in 1..=120 {
            table.push_str(&format!("| {n} | {} |\n", if n == 75 { "[r](https://r.example)" } else { "x" }));
        }
        zone.feed(&[added(1, agent(&format!("Rows:\n\n{table}\nDone.")))]);
        assert_eq!(zone.model.list.rendered(EntryId(1)).unwrap().len(), 5, "rendered as five parts");
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        let rows: Vec<String> = (1..=120).map(|n| format!("{n} | {}", if n == 75 { "r" } else { "x" })).collect();
        let expected = format!(
            "--- block entry=1 part=0 kind=paragraph \"Rows:\"\n\
             --- block entry=1 part=1 kind=table {:?}\n\
             --- link entry=1 part=1 target=\"https://h.example\" text=\"h\" action=open\n\
             --- link entry=1 part=1 target=\"https://r.example\" text=\"r\" action=open\n\
             --- block entry=1 part=2 kind=paragraph \"Done.\"\n",
            format!("h | b\n{}", rows.join("\n"))
        );
        assert!(dump.contains(&expected), "{dump}");
        assert_eq!(dump.matches("--- block entry=1").count(), 3, "{dump}");
    }

    #[test]
    fn a_split_list_is_one_block_line_numbered_on() {
        let mut zone = Zone::ready();
        let list: String = (1..=120).map(|n| format!("{n}. item {n}\n")).collect();
        zone.feed(&[added(1, agent(&list))]);
        assert_eq!(zone.model.list.rendered(EntryId(1)).unwrap().len(), 3, "rendered as three parts");
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        let items: Vec<String> = (1..=120).map(|n| format!("{n}. item {n}")).collect();
        let expected = format!("--- block entry=1 part=0 kind=list {:?}\n", items.join("\n"));
        assert!(dump.contains(&expected), "{dump}");
        assert_eq!(dump.matches("--- block entry=1").count(), 1, "{dump}");
    }

    /// `agents-prompt-context` 4.6 (decision 10): a user entry's count and
    /// `--- attached` lines in each row state, the draft's lines before the
    /// prompt's, the queued count, and escaping; `--wait-for` sees them all.
    #[test]
    fn the_dump_shows_attachments_the_draft_and_the_queued_count() {
        use crate::agent::transcript::{Attachment, AttachmentId, Slot};
        let mut zone = Zone::ready();
        let kept = Attachment::Text { id: AttachmentId(5), name: "cargo \"test\"".into(), bytes: 262_144, at: None };
        let link = Attachment::Link { path: "src/main.rs".into(), name: "main.rs".into(), at: None };
        zone.feed(&[
            added(1, user_with("why does this fail?", vec![kept.clone(), link])),
            queue(Slot::Waiting { text: "next".into(), attachments: vec![kept] }),
        ]);
        zone.model.attach(Draft::text("output from zsh", "a\tb\n")).unwrap();
        zone.model.attach(Draft::link("C:\\w\\a.rs")).unwrap();
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        let expected = "\
--- entry 1 user attachments=2 \"why does this fail?\"
--- attached entry=1 index=0 kind=text id=5 name=\"cargo \\\"test\\\"\" bytes=262144 state=closed
--- attached entry=1 index=1 kind=link path=\"src/main.rs\" name=\"main.rs\"
--- queued waiting attachments=1 \"next\"
--- conversation entries=1 at=end earlier=none
--- draft index=0 kind=text name=\"output from zsh\" bytes=4 \"a\\tb\\n\"
--- draft index=1 kind=link path=\"C:\\\\w\\\\a.rs\" name=\"a.rs\"
--- prompt status=ready
";
        assert!(dump.ends_with(expected), "{dump}");
        let wait = zone.model.wait_text(&found(&zone.model), &linux, DUMP_NOW);
        assert!(wait.contains("--- draft index=0 kind=text name=\"output from zsh\" bytes=4 \"a\\tb\\n\"\n"), "{wait}");

        let entry = EntryId(1);
        zone.model.press_row(entry, 0);
        zone.model.sent(7, Sent::Read { entry, index: 0 });
        assert!(zone.model.wait_text(&found(&zone.model), &linux, DUMP_NOW).contains("state=loading got=0 total=262144\n"));
        let first = vec![b'x'; 1024];
        assert_eq!(zone.model.attachment_piece(7, 0, 262144, &first), ReadGoes::On { upto: 1024 });
        let loading = zone.model.wait_text(&found(&zone.model), &linux, DUMP_NOW);
        assert!(loading.contains("state=loading got=1024 total=262144\n"), "{loading}");
        zone.model.attachment_piece(7, 1024, 262144, &vec![b'y'; 262144 - 1024]);
        let shown = zone.model.wait_text(&found(&zone.model), &linux, DUMP_NOW);
        assert!(shown.contains("state=shown \"xxx"), "{shown}");
        zone.model.press_row(entry, 0);
        assert!(zone.model.wait_text(&found(&zone.model), &linux, DUMP_NOW).contains("state=closed\n"), "closed, its text dropped");
        assert_eq!(zone.model.press_row(entry, 0), RowPress::Read { id: 5, until: 262144 });
        zone.model.sent(8, Sent::Read { entry, index: 0 });
        zone.model.replied(8, Err(ReplyError::Failed("attachment 5 is no longer kept".into())));
        let gone = zone.model.wait_text(&found(&zone.model), &linux, DUMP_NOW);
        assert!(gone.contains("state=gone why=\"the attachment is no longer kept\"\n"), "{gone}");
    }

    /// `agents-prompt-images` 4.5: an image's `--- attached` line in each
    /// row state and its `--- draft` line give its type and size and never
    /// its bytes; a long text shown in part says how much; the prompt line
    /// says `sending` with the bytes sent and the total; `--wait-for` sees
    /// them all.
    #[test]
    fn the_dump_shows_images_a_long_texts_view_and_a_send() {
        use crate::agent::transcript::{Attachment, AttachmentId, ImageType};
        let mut zone = Zone::ready();
        let png = |len: usize| {
            let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
            bytes.resize(len, 7);
            bytes
        };
        let shot = Attachment::Image { id: AttachmentId(3), name: "shot.png".into(), kind: ImageType::Png, bytes: 10, at: None };
        let long = Attachment::Text { id: AttachmentId(4), name: "log".into(), bytes: 3 * 1024 * 1024, at: None };
        zone.feed(&[added(1, user_with("look", vec![shot, long]))]);
        let entry = EntryId(1);
        let line = |zone: &Zone| zone.model.wait_text(&found(&zone.model), &linux, DUMP_NOW);
        assert!(line(&zone).contains(
            "--- attached entry=1 index=0 kind=image id=3 type=png name=\"shot.png\" bytes=10 state=closed\n"
        ));
        zone.model.press_row(entry, 0);
        zone.model.sent(7, Sent::Read { entry, index: 0 });
        assert!(line(&zone).contains("type=png name=\"shot.png\" bytes=10 state=loading got=0 total=10\n"));
        zone.model.attachment_piece(7, 0, 10, &png(10));
        let shown = line(&zone);
        assert!(shown.contains("bytes=10 state=shown\n"), "{shown}");
        assert!(!shown.contains("PNG\\r"), "never its bytes: {shown}");
        zone.model.press_row(entry, 0);
        zone.model.press_row(entry, 0);
        zone.model.sent(8, Sent::Read { entry, index: 0 });
        zone.model.attachment_piece(8, 0, 10, b"GIF89a\0\0\0\0");
        assert!(line(&zone).contains("bytes=10 state=undrawable\n"), "its bytes aren't its type");

        zone.model.press_row(entry, 1);
        zone.model.sent(9, Sent::Read { entry, index: 1 });
        zone.model.attachment_piece(9, 0, 3 * 1024 * 1024, &[b'z'; 256 * 1024]);
        let view = line(&zone);
        assert!(view.contains("kind=text id=4 name=\"log\" bytes=3145728 state=shown shown=262144 total=3145728 \"zzz"), "{view}");

        zone.model.attach(Draft::image("pasted image", png(2150)).unwrap()).unwrap();
        let drafted = line(&zone);
        assert!(drafted.contains("--- draft index=0 kind=image type=png name=\"pasted image\" bytes=2150\n"), "{drafted}");
        zone.model.submit("what is it?", false);
        let SendStep::Upload(_) = zone.model.start_send("what is it?") else { panic!("an upload first") };
        zone.model.uploading(10);
        zone.model.upload_progress(10, 1024);
        let sending = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        assert!(sending.ends_with("--- prompt status=sending sent=1024 total=2150\n"), "{sending}");
        assert!(line(&zone).contains("--- prompt status=sending sent=1024 total=2150\n"));
    }

    /// `agents-prompt-paste-attachment` 4.5: a pasted text's `--- draft`
    /// line says its lines and where its marker stands in the input's text,
    /// and a sent message's `--- attached` line where its attachment stands.
    #[test]
    fn the_dump_shows_where_a_pasted_text_stands() {
        use crate::agent::transcript::{Attachment, AttachmentId};
        let mut zone = Zone::ready();
        let marker = zone.model.attach_paste("one\ntwo\n", 2, &[]).unwrap().marker;
        zone.model.attach(Draft::text("out", "x")).unwrap();
        zone.model.typed_marked(&format!("look at {} now", brindle_ui::TOKEN_CHAR), &[marker.0], 8, false);
        let dump = zone.model.wait_text(&found(&zone.model), &linux, DUMP_NOW);
        assert!(dump.contains("--- draft index=0 kind=text name=\"pasted text\" bytes=8 lines=2 at=8 \"one\\ntwo\\n\"\n"), "{dump}");
        assert!(dump.contains("--- draft index=1 kind=text name=\"out\" bytes=1 \"x\"\n"), "{dump}");

        let kept = Attachment::Text { id: AttachmentId(4), name: "pasted text".into(), bytes: 8, at: Some(8) };
        let link = Attachment::Link { path: "src/a.rs".into(), name: "a.rs".into(), at: Some(0) };
        zone.feed(&[added(1, user_with("look at  now", vec![kept, link]))]);
        let dump = zone.model.wait_text(&found(&zone.model), &linux, DUMP_NOW);
        assert!(dump.contains("--- attached entry=1 index=0 kind=text id=4 name=\"pasted text\" bytes=8 at=8 state=closed\n"), "{dump}");
        assert!(dump.contains("--- attached entry=1 index=1 kind=link path=\"src/a.rs\" name=\"a.rs\" at=0\n"), "{dump}");
    }

    /// `agents-session-info` decision 9: the usage line after the option
    /// lines and before the entries, in `--wait-for`'s text too; none
    /// without usage, `percent=none` with a size of 0.
    #[test]
    fn the_dump_shows_the_contexts_usage_after_the_options() {
        let mut zone = with_lists();
        zone.feed(&[added(1, user("hi")), session_info(None, None, false)]);
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        assert!(!dump.contains("--- usage"), "no usage, no line: {dump}");

        zone.feed(&[session_info(None, Some((29_754, 400_000)), false)]);
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        let lines: Vec<&str> = dump.lines().collect();
        let at = |prefix: &str| lines.iter().position(|line| line.starts_with(prefix)).unwrap_or_else(|| panic!("{prefix}: {dump}"));
        let line = "--- usage used=29754 size=400000 percent=7 level=normal label=\"7% context\"";
        assert_eq!(lines[at("--- usage")], line);
        assert_eq!(at("--- usage"), at("--- option") + 3, "right after the options: {dump}");
        assert!(at("--- usage") < at("--- entry"), "{dump}");
        let wait = zone.model.wait_text(&found(&zone.model), &linux, DUMP_NOW);
        assert!(wait.contains(&format!("{line}\n")), "{wait}");

        zone.feed(&[session_info(None, Some((340_000, 400_000)), false)]);
        let wait = zone.model.wait_text(&found(&zone.model), &linux, DUMP_NOW);
        assert!(wait.contains("percent=85 level=high label=\"85% context\"\n"), "{wait}");
        zone.feed(&[session_info(None, Some((950, 0)), false)]);
        let wait = zone.model.wait_text(&found(&zone.model), &linux, DUMP_NOW);
        assert!(wait.contains("--- usage used=950 size=0 percent=none level=normal label=\"950 context\"\n"), "{wait}");

        // The session's cost (decision 15) before the level, alone when
        // the agent gave no usage; then everything else it said
        // (decision 14) on its own line, its JSON's keys in order.
        let cost = Cost { amount: serde_json::Number::from_f64(0.2040919).unwrap(), currency: "USD".into() };
        let mut details = SessionDetails {
            updated_at: Some("2026-11-28T19:06:34.589Z".into()),
            cost: Some(cost),
            ..SessionDetails::default()
        };
        details.info.insert("_meta".into(), serde_json::json!({"codex": {"threadStatus": {"type": "idle"}}}));
        details.usage.insert(
            "_meta".into(),
            serde_json::json!({"_claude/rateLimit": {"utilization": 0.59, "status": "allowed"}, "_claude/model": "m"}),
        );
        let with = |usage: Option<ContextUsage>, details: &SessionDetails| Event::Conversation {
            conversation: Conversation { usage, details: Box::new(details.clone()), ..conversation(Continuation::Resume) },
        };
        zone.feed(&[with(Some(ContextUsage { used: 43_983, size: 1_000_000 }), &details)]);
        let wait = zone.model.wait_text(&found(&zone.model), &linux, DUMP_NOW);
        let usage = "--- usage used=43983 size=1000000 percent=4 cost=0.2040919 currency=\"USD\" level=normal label=\"4% context\"\n";
        let info = "--- session-info updated=\"2026-11-28T19:06:34.589Z\" info={\"_meta\":{\"codex\":{\"threadStatus\":{\"type\":\"idle\"}}}} usage={\"_meta\":{\"_claude/model\":\"m\",\"_claude/rateLimit\":{\"status\":\"allowed\",\"utilization\":0.59}}}\n";
        assert!(wait.contains(&format!("{usage}{info}")), "{wait}");
        details.omitted = 2;
        zone.feed(&[with(None, &details)]);
        let wait = zone.model.wait_text(&found(&zone.model), &linux, DUMP_NOW);
        assert!(wait.contains("--- usage cost=0.2040919 currency=\"USD\" level=normal label=\"$0.20\"\n"), "{wait}");
        assert!(wait.contains(" omitted=2\n"), "{wait}");
        zone.feed(&[with(None, &SessionDetails::default())]);
        let wait = zone.model.wait_text(&found(&zone.model), &linux, DUMP_NOW);
        assert!(!wait.contains("--- usage") && !wait.contains("--- session-info"), "{wait}");

        // The conversation's total as the host's ledger counts it
        // (`agents-billing-plan`, decision 6): `spent=` in billionths by
        // how it was paid for, the label reading it, and the agent
        // process's own cost still there as `cost=`.
        let spent = |billing, currency: &str, nano| crate::agent::transcript::SpentCost {
            billing,
            currency: currency.into(),
            nano: crate::agent::transcript::Nano::new(nano),
        };
        use crate::agent::transcript::Billing;
        let counted = SessionDetails {
            cost: Some(Cost { amount: serde_json::Number::from_f64(0.12).unwrap(), currency: "USD".into() }),
            spent: vec![spent(Billing::Billed, "USD", 150_000_000), spent(Billing::Subscription, "USD", 100_000_000)],
            ..SessionDetails::default()
        };
        zone.feed(&[with(None, &counted)]);
        let wait = zone.model.wait_text(&found(&zone.model), &linux, DUMP_NOW);
        assert!(
            wait.contains(
                "--- usage cost=0.12 currency=\"USD\" spent=billed:USD:150000000,subscription:USD:100000000 level=normal label=\"$0.15, $0.10 list price\"\n"
            ),
            "{wait}"
        );

        // Copilot's credits (`agents-usage-copilot`, decision 10): the
        // line alone for them, `credits=` in the cost's place, and the
        // sums as read on `--- session-info`.
        let copilot = |entry: serde_json::Value| {
            let mut details = SessionDetails::default();
            details.files.insert("copilot".into(), entry);
            details
        };
        let sums = copilot(serde_json::json!({"credits_nano": 1_250_000_000_u64, "cost": 1.33, "records": 2, "status": "complete"}));
        zone.feed(&[with(None, &sums)]);
        let wait = zone.model.wait_text(&found(&zone.model), &linux, DUMP_NOW);
        assert!(wait.contains("--- usage credits=1250000000 level=normal label=\"1.25 AI credits\"\n"), "{wait}");
        assert!(
            wait.contains("files={\"copilot\":{\"cost\":1.33,\"credits_nano\":1250000000,\"records\":2,\"status\":\"complete\"}}"),
            "{wait}"
        );
        zone.feed(&[with(Some(ContextUsage { used: 29_754, size: 400_000 }), &sums)]);
        let wait = zone.model.wait_text(&found(&zone.model), &linux, DUMP_NOW);
        let line = "--- usage used=29754 size=400000 percent=7 credits=1250000000 level=normal label=\"7% context\"\n";
        assert!(wait.contains(line), "{wait}");
        // No record read: no credits, so no line.
        zone.feed(&[with(None, &copilot(serde_json::json!({"credits_nano": 0, "records": 0})))]);
        let wait = zone.model.wait_text(&found(&zone.model), &linux, DUMP_NOW);
        assert!(!wait.contains("--- usage"), "{wait}");
        // Not Copilot: never `credits=`.
        zone.feed(&[with(Some(ContextUsage { used: 29_754, size: 400_000 }), &details)]);
        let wait = zone.model.wait_text(&found(&zone.model), &linux, DUMP_NOW);
        assert!(wait.contains("--- usage ") && !wait.contains("credits="), "{wait}");

        // An agent with no options has the line alone.
        let mut plain = Zone::ready();
        plain.feed(&[session_info(None, Some((1, 1_048_576)), false)]);
        let dump = plain.model.describe(1, true, &found(&plain.model), &linux, DUMP_NOW);
        assert!(dump.contains("--- usage used=1 size=1048576 percent=0 level=normal label=\"0% context\"\n"), "{dump}");
    }

    /// OpenSpec change `agents-usage-claude` decision 6: the `--- limits`
    /// line and a `--- limit` line per window, after `--- usage` and before
    /// `--- session-info`; none without limits; no label and every window
    /// `expired` once every reset has passed.
    #[test]
    fn the_dump_shows_the_limits_between_the_usage_and_the_session_info() {
        let mut zone = Zone::ready();
        zone.feed(&[session_info(None, Some((29_754, 400_000)), false)]);
        let wait = zone.model.wait_text(&found(&zone.model), &linux, DUMP_NOW);
        assert!(!wait.contains("--- limits") && !wait.contains("--- limit "), "no limits, no lines: {wait}");

        let (five, week) = (DUMP_NOW.0 + 3 * 3_600 + 20 * 60, DUMP_NOW.0 + 2 * 86_400 + 5 * 3_600);
        let rate_limit = serde_json::json!({
            "status": "allowed_warning", "resetsAt": week, "rateLimitType": "seven_day", "utilization": 0.81,
            "overageStatus": "rejected", "overageDisabledReason": "org_level_disabled", "isUsingOverage": false,
            "unifiedWindows": {
                "five_hour": {"utilization": 0.17, "resetsAt": five, "status": "allowed"},
                "seven_day": {"utilization": 0.81, "resetsAt": week, "status": "allowed_warning", "surpassedThreshold": 0.75}
            }
        });
        let mut details = SessionDetails::default();
        details.usage.insert("_meta".into(), serde_json::json!({ "_claude/rateLimit": rate_limit }));
        let usage = Some(ContextUsage { used: 29_754, size: 400_000 });
        zone.feed(&[Event::Conversation {
            conversation: Conversation { usage, details: Box::new(details), ..conversation(Continuation::Resume) },
        }]);
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        let expected = format!(
            "--- usage used=29754 size=400000 percent=7 level=normal label=\"7% context\"\n\
             --- limits level=high label=\"Week 81% · resets 2d\" overage=rejected using-overage=no overage-reason=\"org_level_disabled\" source=claude\n\
             --- limit window=five_hour percent=17 resets={five} status=allowed\n\
             --- limit window=seven_day percent=81 resets={week} status=warning shown\n\
             --- session-info usage="
        );
        assert!(dump.contains(&expected), "{dump}");
        assert!(!dump.contains(" minutes=") && !dump.contains(" files="), "Claude's lines unchanged, nothing read: {dump}");
        let wait = zone.model.wait_text(&found(&zone.model), &linux, DUMP_NOW);
        assert!(wait.contains("--- limits level=high label=\"Week 81% · resets 2d\" "), "--wait-for matches it: {wait}");

        // Every reset passed: no label, each window expired.
        let later = EpochSeconds(week);
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, later);
        let expected = format!(
            "--- limits level=normal overage=rejected using-overage=no overage-reason=\"org_level_disabled\" source=claude\n\
             --- limit window=five_hour percent=17 resets={five} status=allowed expired\n\
             --- limit window=seven_day percent=81 resets={week} status=warning expired\n"
        );
        assert!(dump.contains(&expected), "{dump}");
    }

    /// OpenSpec change `agents-quota-status` 4.3: the agent's quota first,
    /// with its read time and pools, the windows the zone shows, a read
    /// past six hours saying so, and a turn refused at a limit in the
    /// zone's words.
    #[test]
    fn the_dump_shows_the_quota_its_pools_and_a_refused_turn() {
        let mut zone = Zone::ready();
        let observed = DUMP_NOW.0 - 7 * 3_600 - 600;
        let five = DUMP_NOW.0 + 2 * 3_600 + 600;
        let quota = crate::agent::transcript::QuotaSnapshot::from_value(&serde_json::json!({
            "source": "acp", "observed_at": observed, "omitted": 1, "pools": [
                {"id": "plan", "state": "available", "meters": [
                    {"id": "five_hour", "window": "PT5H", "share": 109, "resets_at": five, "status": "ok"}]},
                {"id": "extra_usage", "state": "unavailable"},
            ]
        }))
        .expect("a snapshot");
        let mut details = SessionDetails { quota: Some(quota), ..SessionDetails::default() };
        details.usage.insert("_meta".into(), serde_json::json!({"_claude/rateLimit": {"rateLimitType": "seven_day", "utilization": 0.5}}));
        zone.feed(&[Event::Conversation { conversation: Conversation { details: Box::new(details), ..conversation(Continuation::Resume) } }]);
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        let expected = format!(
            "--- limits level=normal label=\"5h 10% · resets 2h · read 7h ago\" source=quota observed={observed} \
             pools=[plan:available:1,extra_usage:unavailable:0] omitted=1\n\
             --- limit window=5h percent=10 resets={five} status=allowed shown\n"
        );
        assert!(dump.contains(&expected), "{dump}");
        assert!(!dump.contains("window=seven_day"), "never merged with Claude's: {dump}");

        zone.feed(&[Event::Turn {
            state: TurnState::Failed {
                message: "Usage limit reached".into(),
                limit: Some(crate::agent::transcript::LimitHit {
                    pool: Some("plan".into()),
                    meter: Some("five_hour".into()),
                    resets_at: Some(five),
                }),
            },
        }]);
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        assert!(dump.contains(" turn=failed ") && dump.contains(" limit-failure=\"Usage limit reached (5h) · resets 2h\""), "{dump}");
    }

    /// OpenSpec change `agents-usage-codex` decision 9, the spec's "Codex's
    /// windows" and "What the server read": Codex's windows with their
    /// lengths, and its entry on the `--- session-info` line as read, with
    /// its keys in order, even when the agent said nothing else.
    #[test]
    fn the_dump_shows_codexs_windows_and_what_the_server_read() {
        let mut zone = Zone::ready();
        let (five, week) = (DUMP_NOW.0 + 3 * 3_600 + 20 * 60, DUMP_NOW.0 + 2 * 86_400 + 5 * 3_600);
        let mut details = SessionDetails::default();
        details.files.insert(
            "codex".into(),
            serde_json::json!({
                "timestamp": "2026-12-11T14:23:05.123Z",
                "rate_limits": {
                    "limit_id": "codex",
                    "primary": {"used_percent": 42.0, "window_minutes": 300, "resets_at": five},
                    "secondary": {"used_percent": 81.0, "window_minutes": 10_080, "resets_at": week},
                    "credits": {"has_credits": false, "unlimited": false, "balance": null},
                    "plan_type": "plus"
                }
            }),
        );
        zone.feed(&[Event::Conversation { conversation: Conversation { details: Box::new(details), ..conversation(Continuation::Resume) } }]);
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        let expected = format!(
            "--- limits level=high label=\"Week 81% · resets 2d\" source=codex\n\
             --- limit window=primary minutes=300 percent=42 resets={five} status=allowed\n\
             --- limit window=secondary minutes=10080 percent=81 resets={week} status=allowed shown\n\
             --- session-info files={{\"codex\":{{\"rate_limits\":{{\"credits\":{{\"balance\":null,\"has_credits\":false,\"unlimited\":false}},\"limit_id\":\"codex\",\"plan_type\":\"plus\",\"primary\":{{\"resets_at\":{five},\"used_percent\":42.0,\"window_minutes\":300}},\"secondary\":{{\"resets_at\":{week},\"used_percent\":81.0,\"window_minutes\":10080}}}},\"timestamp\":\"2026-12-11T14:23:05.123Z\"}}}}\n"
        );
        assert!(dump.contains(&expected), "{dump}");
        let wait = zone.model.wait_text(&found(&zone.model), &linux, DUMP_NOW);
        assert!(wait.contains(" files={\"codex\":{\"rate_limits\":{"), "--wait-for matches it: {wait}");

        // After `usage=` and before `omitted=`.
        let mut details = SessionDetails { omitted: 1, ..SessionDetails::default() };
        details.usage.insert("used".into(), serde_json::json!(5));
        details.files.insert("codex".into(), serde_json::json!({"rate_limits": "busy"}));
        zone.feed(&[Event::Conversation { conversation: Conversation { details: Box::new(details), ..conversation(Continuation::Resume) } }]);
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        assert!(dump.contains("--- session-info usage={\"used\":5} files={\"codex\":{\"rate_limits\":\"busy\"}} omitted=1\n"), "{dump}");
        assert!(!dump.contains("--- limits"), "unreadable limits, no lines: {dump}");
    }

    /// OpenSpec change `agents-air-extensions` task 4.6: failure records,
    /// compactions, the predicted prompt, recommended choices, tool hints,
    /// permission descriptions, the skills count and the setting off.
    #[test]
    fn the_dump_shows_airs_records() {
        use crate::agent::transcript::{
            CompactionFacts, CompactionStatus, CompactionTrigger, FailureAction, ModeKind, OptionChoice, Severity, SkillMark,
            SlashCommand, StopReason,
        };
        let mut zone = Zone::ready();
        let mut record = failure("i1", 2, Severity::Error, "You've hit your usage limit", vec![FailureAction::Retry, FailureAction::NewSession]);
        record.details = Some("Resets at 5pm".into());
        record.reason = Some("rate_limit".into());
        let facts = CompactionFacts {
            trigger: Some(CompactionTrigger::Automatic),
            before: Some(180_000),
            after: Some(42_000),
            took_ms: Some(5_300),
        };
        let Entry::Permission { call, title, options, outcome, .. } = permission("npm test") else { unreachable!() };
        let asked = Entry::Permission { call, title, description: Some("Reason: verify".into()), asks: None, options, outcome };
        let commands = vec![
            SlashCommand { name: "compact".into(), description: "Free up context".into(), hint: None, skill: None, sets: None, prefix: false },
            SlashCommand {
                name: "review".into(),
                description: "a skill".into(),
                hint: None,
                skill: Some(SkillMark { path: "/skills/review.md".into() }),
                sets: None,
                prefix: false,
            },
        ];
        let choice = |value: &str, mode: ModeKind| OptionChoice {
            value: value.into(),
            name: value.into(),
            description: None,
            group: None,
            efforts: None,
            mode: Some(mode),
        };
        let mode = SessionOption {
            id: "mode".into(),
            name: "Mode".into(),
            description: None,
            category: OptionCategory::Mode,
            kind: OptionControl::Select {
                current: "bypass".into(),
                choices: vec![choice("default", ModeKind::Standard), choice("bypass", ModeKind::FullAccess)],
            },
            default: None,
            recommended: Some("default".into()),
        };
        zone.feed(&[
            Event::commands(commands),
            Event::options(vec![mode]),
            added(1, user("go")),
            turn(TurnState::Working),
            added(2, command_call("c1", "cargo test", Some("Run the tests"))),
            added(3, asked),
            added(4, compaction(CompactionStatus::Completed, facts, "The summary.")),
            added(5, Entry::Failure(record)),
            turn(TurnState::Ended { stop: StopReason::EndTurn }),
            Event::Suggested { text: Some("Run the tests".into()) },
        ]);
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        for line in [
            "--- commands count=2 skills=1\n",
            "--- option id=\"mode\" category=mode kind=select current=\"bypass\" name=\"Mode\" choices=2 recommended=\"default\" mode=full_access\n",
            " hint=command command-title=\"Run the tests\" \"cargo test\"\n",
            " description=\"Reason: verify\" \"npm test\"\n",
            "--- entry 4 compaction status=completed trigger=automatic before=180000 after=42000 took=5300 summary=12\n",
            "--- entry 5 failure severity=error category=limit revision=2 actions=retry,new_conversation reason=\"rate_limit\" \"You've hit your usage limit\"\n--- failure-details entry=5 \"Resets at 5pm\"\n",
            "--- suggestion \"Run the tests\"\n",
        ] {
            assert!(dump.contains(line), "{line:?} in:\n{dump}");
        }
        assert!(!dump.contains("suggestions=off"), "on is the default: {dump}");

        // Off: the agent line says so and the suggestion line goes.
        zone.model.set_suggestions(crate::config::Suggestions::Off);
        assert!(zone.model.open_sheet(ZoneSheet::Compaction { entry: EntryId(4) }));
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        assert!(dump.lines().next().is_some_and(|line| line.contains(" suggestions=off")), "{dump}");
        assert!(!dump.contains("--- suggestion "), "{dump}");
        assert!(dump.contains(" summary=12 open=yes\n"), "{dump}");
    }

    /// OpenSpec change `agents-chat-selection` task 3.5: the selection's
    /// line after the entries, `dragging` while the drag is held, its text
    /// escaped onto one line; none without a selection.
    #[test]
    fn the_selection_line_names_its_ends_and_text() {
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user("say \"hi\" there")), added(2, agent("One.\n\nThe quick brown fox."))]);
        let dump = |zone: &Zone| zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        assert!(!dump(&zone).contains("--- agent-selection"), "no selection");
        let at = |entry, part, offset| ChatPoint { place: crate::agent::model::Place::Chat, entry: EntryId(entry), part, text: 0, offset };
        zone.model.select_press(Which::Main, at(2, 1, 4), 1, false);
        zone.model.select_drag(Which::Main, at(2, 1, 9));
        let text = dump(&zone);
        assert!(text.contains("--- agent-selection from=2.1.0:4 to=2.1.0:9 dragging \"quick\"\n"), "{text}");
        let entries_end = text.find("--- entry 2 ").unwrap();
        assert!(text.find("--- agent-selection").unwrap() > entries_end, "after the entries: {text}");
        zone.model.select_release(Which::Main);
        assert!(dump(&zone).contains("--- agent-selection from=2.1.0:4 to=2.1.0:9 \"quick\"\n"));
        // Backwards, in a user part: from is the start; quotes escaped.
        zone.model.select_press(Which::Main, at(1, 0, 8), 1, false);
        zone.model.select_drag(Which::Main, at(1, 0, 4));
        zone.model.select_release(Which::Main);
        assert!(dump(&zone).contains("--- agent-selection from=1.0.0:4 to=1.0.0:8 \"\\\"hi\\\"\"\n"), "{}", dump(&zone));
    }

    /// Task 3.5: a long table's later part counts its texts on from the
    /// group's earlier parts, as `text:N.P.K` names do.
    #[test]
    fn a_continued_tables_texts_count_on_in_the_selection_line() {
        let mut source = String::from("| h | i |\n|---|---|\n");
        for n in 0..crate::agent::markdown::TABLE_ROWS + 5 {
            source.push_str(&format!("| r{n} | x |\n"));
        }
        let mut zone = Zone::ready();
        zone.feed(&[added(1, agent(&source))]);
        let parts: Vec<_> = zone.model.blocks().iter().filter(|block| block.entry == EntryId(1)).collect();
        assert_eq!(parts.len(), 2, "the table in two parts");
        let first_texts = brindle_ui::text_leaves(match &parts[0].body {
            BlockBody::AgentPart { block, .. } => vec![block.as_ref()],
            other => panic!("{other:?}"),
        })
        .len();
        assert_eq!(first_texts, 2 + 2 * crate::agent::markdown::TABLE_ROWS, "the head and the first part's rows");
        let at = |offset| ChatPoint { place: crate::agent::model::Place::Chat, entry: EntryId(1), part: 1, text: 0, offset };
        zone.model.select_press(Which::Main, at(0), 1, false);
        zone.model.select_drag(Which::Main, at(3));
        zone.model.select_release(Which::Main);
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        let row = crate::agent::markdown::TABLE_ROWS;
        let want = format!("--- agent-selection from=1.0.{first_texts}:0 to=1.0.{first_texts}:3 \"r{row}\"\n");
        assert!(dump.contains(&want), "{want}{dump}");
    }

    /// `agents-mcp-server` 5.6, "Sent files in the dump": the entry's line
    /// has the kind, how many, its state and its caption, then a `--- sent`
    /// line for each file with its name and path and its size or why not,
    /// which `--wait-for` matches as well; a file whose look isn't done
    /// says `looking`.
    #[test]
    fn the_dump_shows_sent_files_a_line_each() {
        use crate::agent::transcript::{Event, NotShown, Original, SentFile, SentPath, SentState};
        let paths = SentPath::all(&["/p/a.png", "/p/gone.png", "/p/net.png"]).expect("files");
        let mut zone = Zone::ready();
        let looking = Entry::Sent { caption: Some("Before and after".into()), files: SentFiles::Looking { files: paths.clone() } };
        zone.feed(&[added(1, user("go")), added(2, looking)]);
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        assert!(dump.contains("--- entry 2 sent files=3 state=looking \"Before and after\"\n"), "{dump}");
        assert!(dump.contains("--- sent entry=2 index=1 name=\"gone.png\" path=\"/p/gone.png\" looking\n"), "{dump}");
        let states = [
            SentState::There {
                original: Original { path: Some("/p/a.png".into()), bytes: 2048, modified: None },
                copy: Default::default(),
            },
            SentState::NotShown { why: NotShown::Missing },
            SentState::NotShown { why: NotShown::Network },
        ];
        let files = paths.into_iter().zip(states).map(|(path, state)| SentFile::new(path, state)).collect();
        zone.feed(&[Event::SentLooked { id: EntryId(2), files }]);
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        let wait = zone.model.wait_text(&found(&zone.model), &linux, DUMP_NOW);
        for text in [&dump, &wait] {
            assert!(text.contains("--- entry 2 sent files=3 state=looked \"Before and after\"\n"), "{text}");
            assert!(text.contains("--- sent entry=2 index=0 name=\"a.png\" path=\"/p/a.png\" bytes=2048\n"), "{text}");
            assert!(text.contains("--- sent entry=2 index=1 name=\"gone.png\" path=\"/p/gone.png\" why=missing\n"), "{text}");
            assert!(text.contains("--- sent entry=2 index=2 name=\"net.png\" path=\"/p/net.png\" why=network\n"), "{text}");
        }
    }

    /// Every reason has a word of its own in the dump, and the words
    /// differ.
    #[test]
    fn every_reason_a_file_isnt_shown_has_its_own_word() {
        let words: Vec<_> = crate::agent::transcript::NotShown::ALL.iter().map(|why| not_shown_word(*why)).collect();
        let mut sorted = words.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), words.len(), "{words:?}");
        assert_eq!(words, ["missing", "not-a-file", "unreadable", "network", "too-slow", "hidden"]);
    }

    /// `agents-permission-rules` 6.1: the dump says which rule decided a
    /// request, and why no rule may decide one that waits.
    #[test]
    fn the_dump_says_what_the_permission_rules_did() {
        use crate::agent::transcript::{Asked, ByHand, PermissionOutcome, RuleDecision, RuleList, RuleRef, RuledBy};
        let rule = RuleRef { list: RuleList::Global, number: 1, name: Some("cargo test".into()), decision: RuleDecision::Allow };
        let mut zone = Zone::ready();
        let Entry::Permission { title, options, .. } = permission("Run it") else { unreachable!() };
        let with = |outcome, by_hand| Entry::Permission {
            call: None,
            title: title.clone(),
            description: None,
            asks: Some(Asked { by_hand, ..Asked::default() }),
            options: options.clone(),
            outcome,
        };
        let ruled = PermissionOutcome::Ruled { option: "allow-once".into(), by: RuledBy::One(rule) };
        zone.feed(&[added(1, user("go")), turn(TurnState::Working)]);
        zone.feed(&[added(2, with(Some(ruled), None)), added(3, with(None, Some(ByHand::OwnFiles)))]);
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        let line = |start: &str| dump.lines().find(|line| line.starts_with(start)).unwrap_or_else(|| panic!("no {start}:\n{dump}"));
        assert!(line("--- entry 2 permission").contains(" outcome=rule:allow:\"cargo test\" "), "{dump}");
        assert!(line("--- entry 3 permission").contains(" outcome=pending ") && dump.contains(" by_hand=own_files "), "{dump}");
    }

    /// `agents-mcp-server` 5.6, "Brindle's own approval in the dump": a
    /// call whose permission Brindle answered says `allowed-by=brindle`
    /// and the dump has no pending permission; one a person answered, or
    /// that waits, doesn't say it.
    #[test]
    fn the_dump_says_a_call_was_allowed_by_brindle() {
        use crate::agent::transcript::PermissionOutcome;
        let outcomes = [
            (Some(PermissionOutcome::AllowedByBrindle { option: "allow-once".into() }), true),
            (Some(PermissionOutcome::Selected { option: "allow-once".into() }), false),
            (None, false),
        ];
        for (outcome, allowed) in outcomes {
            let mut zone = Zone::ready();
            let Entry::Permission { call, title, description, asks, options, .. } = permission("Send files") else { unreachable!() };
            zone.feed(&[added(1, user("go")), turn(TurnState::Working), added(2, in_progress("call_2", Vec::new()))]);
            zone.feed(&[added(3, Entry::Permission { call, title, description, asks, options, outcome: None })]);
            if let Some(outcome) = outcome {
                zone.feed(&[Event::Answered { id: EntryId(3), outcome }]);
            }
            let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
            let tool = dump.lines().find(|line| line.starts_with("--- entry 2 tool ")).expect("the call's line");
            assert_eq!(tool.contains(" allowed-by=brindle "), allowed, "{tool}");
            if allowed {
                assert!(!dump.contains("outcome=pending"), "no pending permission: {dump}");
            }
        }
    }
}
