//! An agent zone's view (`agent-zones`): the conversation in a
//! [`MessageScroller`], the alert for the zone's phase, the reconnecting
//! banner and the [`PromptInput`] with its queue row.
//!
//! It draws what [`Agent`]'s [`ChatModel`] holds and never takes the
//! shared fold's lock (`process R14`); it sends nothing itself, asking the
//! agent, which decides through the model (`fcis R1`).
//!
//! Keys (design.md decision 1): in the `AgentZone` context escape stops the
//! turn and the page keys scroll; the prompt input's and its text area's
//! contexts have enter and shift-enter. Tab walks the zone's stops
//! ([`FocusStops`]): the prompt, the predicted prompt's button while it
//! shows, the Continue conversation button while an ended agent can be
//! continued, the queue row's buttons, the pending permission requests'
//! buttons, the newest failure alert's buttons, and the stop button while
//! a turn runs.
//! When a stop the focus is on goes away (the row's buttons when the slot
//! changes, the stop button when the turn ends, a permission answered, the
//! Continue button once pressed), focus goes back to the prompt.

use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use gpui::{
    App, AppContext as _, ClipboardItem, Context, ElementId, Entity, EventEmitter, ExternalPaths, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, Modifiers, ParentElement as _, Pixels, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, WeakEntity, Window, div, prelude::FluentBuilder as _,
};

use brindle_ui::{
    Alert as UiAlert, AlertAction, AlertVariant, BubblePart, Button, ButtonSize, ButtonVariant, Confirmation, ConfirmationAction,
    ConfirmationState, ConfirmationTone, FocusScope, FocusStops, Icon, ItemKey, Marker, MarkerVariant, Message, MessageFrom,
    MessageScroller, PageDirection, PromptAction, PromptFocus, PromptInput, PromptInputEvent, PromptStatus as UiStatus, Queued,
    Reasoning, Resend as UiResend, Response, RichBlock, TextAreaEvent, Tool, TooltipFor as _, TraceContent, TraceIcon,
    TraceLine, TraceStatus, TraceText, RadioGroup, RadioItem, radio_focused,
};
use brindle_ui::{
    AttachmentItem, ContextLimit, ContextValues, FooterItem, FooterMark, FooterTone, HeldWhy, LineEdit, LineKey, MenuItem, Suggestion, SuggestionKey, Suggestions, TextInputBackspace,
    TextInputPaste, TableCopy, TableFormat,
};

use crate::agent::commands::{Completion, CompletionKey, ItemKind, MenuRow, OptionItem, Pick, ValueTone};
use brindle_ui::MenuEntry;
use brindle_ui::{Badge, Breadcrumb, BreadcrumbItem, ChainOfThought, StepInset};
use brindle_ui::{DropdownMenu, DropdownTrigger, MenuEvent};
use brindle_ui::{CitationKey, Code, CodeBlock, CodeBlockSize, Diff, HoverAlign, HoverCard, HoverCardState, Sheet, SheetFooter};
use brindle_ui::a11y::Semantic as _;
use gpui::{AnyElement, px};
use brindle_ui::{ChipText, LinkKey, SelectableText, SelectionFrame, TextPress};
use brindle_ui::ScrollAreaState;
use crate::agent::asked;
use crate::agent::tool::InputOf;
use std::cell::RefCell;
use brindle_ui::{
    Attachment as UiAttachment, AttachmentSize, ChatInset, ChatSurface, Empty, FieldDescription, FieldError, PartSpace, chat_inset, drop_frame,
};

use crate::actions::{
    AgentPauseRules, AgentRemoteControlOff, AgentRemoteControlOn, AgentResumeRules, CopyRemoteControlLink,
    Copy as CopySelection, AgentAttachFile, AgentCancel, AgentClearAttachments, AgentPasteImage, AgentContinue, AgentConversations, AgentNextMode, AgentOptions, AgentResend, AgentSendNow, AgentScrollToBottom, AgentSubmit, AgentUnqueue, CopyLastAgentMessage, CopyLastCodeBlock, CopyLastTableHtml, CopyLastTableMarkdown,
    CopyQueuedPrompt, ScrollPageDown, ScrollPageUp, ScrollToBottom, ToggleAgentSteps, ToggleAgentThoughts, ToggleDetailNotices,
    AgentDismissPlan, ToggleAgentPlan, AgentNextToolCall, AgentPreviousToolCall, AgentRewind, AgentFork,
    AgentBackToMain, AgentNextSubagent, AgentPreviousSubagent, AgentStopTask, AgentPauseGoal, AgentResumeGoal, AgentClearGoal,
    AgentShowSentFile,
};
use brindle_ui::{Plan as UiPlan, PlanItem as UiPlanItem};
use crate::agent::login::MethodOffer;
use crate::agent::markdown::{LinkAction, PartPlace, link_action};
use brindle_ui::{HitTargetExt as _, PromptTarget, ResponseTarget};
use std::rc::Rc;
use crate::pointer_hook::{AgentHit, AgentStop, FailureWord, HitName, PartItem};
use crate::agent::model::sent::Looked;
use crate::agent::model::{ALWAYS_ALLOW, AlwaysAllow};
use crate::agent::model::{ALLOWED_BY_BRINDLE, ZoneSheet, CompactionTone, Inset, ShownAction, SummaryTone, MessageActions, FORK_FROM_HERE, REWIND_TO_HERE,
    self as model, AgentPhase, Attached, Block, BlockBody, Draft, DraftKey, ChatModel, Earlier, LoginRow, MethodChoice, NoOffer, Offer, PlanParts, PromptStatus,
    QueueRow, RemoteAct, RemoteLook, RemoteView, Removal, Resend, RulesAct, RulesLook, RulesView, SendNowHow, ShownPart, AttachedState, TailItem, UsageLevel, ContextShown, WorkingRow, ZoneChoice, EpochSeconds,
    BackgroundChoice, DirFit, Finished, LineFit, LinePart, LineWidths, LinePress, Place, Shown, Step, ToolLine, UserShown, Which, ChatPoint,
    AskRow, RequestKey, WAITING_BADGE, ellipsize, fit_line, short_dir,
};
use crate::agent::tool::{self, DetailPart};
use crate::motion::{self, Motion};
use crate::agent::transcript::{Attachment, EntryId, GoalAction, HoldReason, NoticeLevel, PermissionKind, PermissionOutcome, RuleDecision, Severity, ThreadId};
use crate::agent::{Agent, AgentAsk, AgentUpdate, AttachNotice};
use crate::directory_palette::directory_label;
use crate::server::homes::home_of;
use crate::settings::Settings;
use crate::links::{self, OpenError, Plan};
use crate::terminal_view::LinkFailed;
use crate::theme::Theme;

/// A link in the conversation asks before it opens (a scheme the terminal
/// opens, other than http and https): the window shows the link
/// confirmation for `uri`, and gives focus back to `back` (the zone's
/// prompt input) when it closes.
#[derive(Clone, Debug)]
pub struct ConfirmLink {
    pub uri: String,
    pub back: FocusHandle,
}

/// A press on a pending request's `Yes, and always allow in Brindle`
/// (`agents-permission-rules`, decision 11): the window opens the rule editor
/// for request `entry` of subagent `thread`, or of the main conversation.
/// Nothing is answered.
#[derive(Clone)]
pub struct RuleEditorAsk {
    pub agent: Entity<Agent>,
    /// The session the request is of ([`Agent::session_number`]).
    pub session: u64,
    pub thread: Option<ThreadId>,
    pub entry: EntryId,
}

/// What a press released on a link with `modifiers` does: nothing without
/// the terminal's link gesture ([`links::wants_links`]), else what
/// [`link_action`] says of `target` with its `plan`.
pub fn link_press(target: &str, modifiers: &Modifiers, plan: impl FnOnce(&str) -> Plan) -> Option<LinkAction> {
    links::wants_links(modifiers).then(|| link_action(target, plan(target)))
}

/// The link gesture's new state when `modifiers` change it from `was`
/// ([`links::wants_links`]: ctrl held, alt not), else `None`: only a flip
/// changes what a link's pointer shows (OpenSpec change
/// `agents-zone-focus-and-scroll` decision 6).
pub fn link_gesture_flip(was: bool, modifiers: &Modifiers) -> Option<bool> {
    let now = links::wants_links(modifiers);
    (now != was).then_some(now)
}

/// Whether a focused permission button gives focus to the prompt after a
/// frame whose items in view are `in_view`: its block (`None` when the
/// request is no longer pending) isn't among them (decision 4).
pub fn gives_back(block: Option<usize>, in_view: &Range<usize>) -> bool {
    block.is_none_or(|block| !in_view.contains(&block))
}

/// What an agent zone does with a link pressed with the gesture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkStep {
    /// Hand it to the opener now.
    Open,
    /// Ask first: the window's link confirmation.
    Confirm,
    /// Tell the window why not, on its config line.
    Fail(String),
}

/// The step for `action` on `target`: a refusal is the terminal's
/// failure text (`railway R8`: the action, then the cause).
pub fn link_step(target: &str, action: LinkAction) -> LinkStep {
    match action {
        LinkAction::Open => LinkStep::Open,
        LinkAction::Confirm => LinkStep::Confirm,
        LinkAction::Refuse(refusal) => LinkStep::Fail(links::failure_text(target, &OpenError::Refused(refusal))),
    }
}

/// The list item's padding above and below a block: a message's parts
/// draw one bubble, so only its outer edges are padded; every other block
/// is padded on both.
pub fn item_padding(block: &Block) -> (bool, bool) {
    // A step of an open group: its inset sets it apart (OpenSpec change
    // `agents-tool-steps`, decision 5), so its border meets the next's.
    if let Inset::Step { .. } = block.inset {
        return (false, false);
    }
    match &block.body {
        BlockBody::UserText { .. } | BlockBody::AgentPart { .. } => {
            let edges = bubble_part(block.part, block.last).edges();
            (edges.top, edges.bottom)
        }
        BlockBody::Tool { .. }
        | BlockBody::Thought { .. }
        | BlockBody::Permission { .. }
        | BlockBody::Notice { .. }
        | BlockBody::Failure { .. }
        | BlockBody::Relayed { .. }
        | BlockBody::Commentary { .. }
        | BlockBody::Compaction { .. }
        | BlockBody::Sent { .. }
        | BlockBody::Subagent { .. }
        | BlockBody::SubagentMessage { .. }
        | BlockBody::Question { .. } => (true, true),
        // An open group's first step's inset sets it apart from its summary.
        BlockBody::Steps { open, .. } => (true, !open),
    }
}

/// The mark after a recommended choice in an option's menu (G21).
pub const RECOMMENDED: &str = "Recommended";

/// The Continue conversation button's label.
#[cfg(test)]
pub const CONTINUE: &str = "Continue conversation";

/// The choosing screen's title (gap G16).
pub const CHOOSE_A_CONVERSATION: &str = "Choose a conversation";

/// The login row's Cancel login button's label.
pub const CANCEL_LOGIN: &str = "Cancel login";

/// The login questionnaire's submit button's label (G1).
pub const LOG_IN: &str = "Log in";

/// The login row's title (OpenSpec change `agents-login`, decision 6).
pub fn login_title(row: &LoginRow) -> Option<SharedString> {
    match row {
        LoginRow::None => None,
        LoginRow::Choose { .. } => Some("Log in to continue".into()),
        LoginRow::Running { name, .. } => Some(format!("Logging in with {name}…").into()),
    }
}

/// The questionnaire's rows (G1): one per method in the agent's order,
/// its description under it, a withheld one disabled.
pub fn login_items(methods: &[MethodChoice]) -> Vec<RadioItem> {
    methods
        .iter()
        .map(|method| RadioItem {
            key: method.id.clone(),
            label: method.name.clone(),
            description: method_description(method),
            disabled: !method.offer.usable(),
        })
        .collect()
}

/// The method the questionnaire's group has focus on: the chosen one,
/// else the first usable one (as `RadioGroup` draws it).
pub fn login_focused(row: &LoginRow, chosen: Option<&SharedString>) -> Option<SharedString> {
    let LoginRow::Choose { methods, .. } = row else { return None };
    let enabled: Vec<bool> = methods.iter().map(|method| method.offer.usable()).collect();
    let chosen = chosen.and_then(|id| methods.iter().position(|method| method.id == *id));
    radio_focused(&enabled, chosen).map(|at| methods[at].id.clone())
}

/// What a method's row says under its name: the agent's description
/// as plain text (backticks kept), then what a terminal login runs and
/// sets, or why it is withheld.
pub fn method_description(choice: &MethodChoice) -> Option<SharedString> {
    let extra = match &choice.offer {
        MethodOffer::Agent => None,
        MethodOffer::Terminal(plan) => Some(plan.shown()).filter(|shown| !shown.is_empty()),
        MethodOffer::Withheld(withheld) => Some(withheld.why.clone()),
    };
    let parts: Vec<&str> = choice.description.as_ref().map(|d| d.as_ref()).into_iter().chain(extra.as_deref()).collect();
    (!parts.is_empty()).then(|| parts.join(" · ").into())
}

/// What the prompt input shows: its status and queue row, and its reason
/// line, `reason` then the `actions`' buttons (OpenSpec change
/// `agents-session-list` decision 6).
#[derive(Debug, Clone, PartialEq)]
pub struct PromptState {
    pub status: UiStatus,
    pub queued: Option<Queued>,
    pub reason: Option<SharedString>,
    /// The reason is a refusal of what was asked, not the input's state.
    pub warning: bool,
    pub actions: Vec<ZoneChoice>,
}

impl PromptState {
    /// The first button's label: Continue conversation when it shows.
    #[cfg(test)]
    pub fn action(&self) -> Option<SharedString> {
        self.actions.first().map(|choice| choice.label().into())
    }
}

/// The focus stop of the reason line's button keyed `key`
/// ([`prompt_actions`] keys them by the choice's word).
fn choice_stop(key: &str) -> Option<AgentStop> {
    [ZoneChoice::Continue, ZoneChoice::Conversations, ZoneChoice::New].into_iter().find(|c| c.word() == key).map(|c| match c {
        ZoneChoice::Continue => AgentStop::Continue,
        ZoneChoice::Conversations => AgentStop::Conversations,
        ZoneChoice::New => AgentStop::New,
    })
}

/// An element's pointer-step name (`debug-pointer-hook`), recorded inside
/// the zone's scope (`zone_view`'s `hit_scope`).
fn hit_name(name: impl Into<HitName>) -> SharedString {
    name.into().to_string().into()
}

/// The prompt input's parts' names: its stops by their focus-line words,
/// and `prompt-add`, `submit` and `option:ID` (the option's id, as the
/// dump's `--- option id=` prints it, is its footer item's key).
fn prompt_target_name(target: PromptTarget) -> SharedString {
    let name: HitName = match target {
        PromptTarget::Text => AgentStop::Prompt.into(),
        PromptTarget::Add => AgentHit::PromptAdd.into(),
        PromptTarget::Submit => AgentHit::Submit.into(),
        PromptTarget::Stop => AgentStop::Stop.into(),
        PromptTarget::Option(key) => AgentHit::Option(key.to_string()).into(),
        PromptTarget::SendNow => AgentStop::QueuedSendNow.into(),
        PromptTarget::Remove => AgentStop::QueuedRemove.into(),
        PromptTarget::SendAgain => AgentStop::QueuedSendAgain.into(),
        PromptTarget::Discard => AgentStop::QueuedDiscard.into(),
        // An action no choice keys names nothing (the registry keeps it,
        // and no name parses as it).
        PromptTarget::Action(key) => match choice_stop(&key) {
            Some(stop) => stop.into(),
            None => return key,
        },
    };
    name.to_string().into()
}

/// A failure alert's action, as its focus stop words it.
fn failure_word(action: ShownAction) -> FailureWord {
    match action {
        ShownAction::Retry { .. } => FailureWord::Retry,
        ShownAction::NewConversation => FailureWord::NewConversation,
    }
}

/// The reason line's buttons for `choices`, each keyed by its stop's name.
pub fn prompt_actions(choices: &[ZoneChoice]) -> Vec<PromptAction> {
    choices.iter().map(|choice| PromptAction { key: choice.word().into(), label: choice.label().into() }).collect()
}

/// What the prompt input shows for the model and its continue `offer`
/// ([`Agent::offer`]). The reason is why it is disabled, else the last
/// refusal; an ended agent that can be continued shows the Continue
/// conversation button after the reason, or after a refused continue's
/// words; one that can't says why not instead (a never-started agent
/// keeps its own reason). A held prompt's row reads at `now` (a refusal
/// at a usage limit says the time to its reset).
pub fn prompt_state(model: &ChatModel, offer: &Offer, now: EpochSeconds) -> PromptState {
    let (status, reason) = match model.prompt_status() {
        // While the agent starts the input takes a prompt, which the server
        // queues (`agents-fast-start`, decision 7).
        PromptStatus::Ready | PromptStatus::Starting => (UiStatus::Ready, None),
        PromptStatus::Submitted => (UiStatus::Submitted, None),
        PromptStatus::Streaming => (UiStatus::Streaming, None),
        // The stop square stops the send (`agents-prompt-images`, flag
        // 16); the reason line says how far it got.
        PromptStatus::Sending { sent, total } => (UiStatus::Streaming, Some(SharedString::from(model::sending_text(sent, total)))),
        PromptStatus::Disabled(why) => (UiStatus::Disabled, Some(SharedString::from(why.text()))),
    };
    let refusal = model.refusal().map(|refusal| SharedString::from(refusal.to_string()));
    let reason = match offer {
        Offer::Restart | Offer::Respawn { .. } => refusal.or(reason),
        // A choosing agent's reason is the screen's (decision 6).
        Offer::None(NoOffer::NotEnded) if model.is_choosing() => {
            refusal.or_else(|| Some(SharedString::from(model.choosing_reason())))
        }
        Offer::None(NoOffer::NotEnded) => reason.or(refusal),
        Offer::None(NoOffer::NoConversation) if matches!(model.phase(), AgentPhase::NotStarted(_)) => reason.or(refusal),
        Offer::None(why @ (NoOffer::NoConversation | NoOffer::NotOffered | NoOffer::ProfileGone { .. })) => {
            Some(SharedString::from(why.text()))
        }
    };
    let warning = reason.as_ref().is_some_and(|shown| model.refusal() == Some(shown.as_ref()));
    PromptState {
        status,
        queued: queued_of(&model.queue_at(now), model.queue_waits_for(), model.send_now_offer()),
        reason,
        warning,
        actions: model.zone_choices(offer),
    }
}

/// The prompt input's suggestions for the model's completion list (OpenSpec
/// change `agents-commands`), each row keyed by its label.
pub fn suggestions_of(completion: &Completion) -> Suggestions {
    let rows = completion
        .items
        .iter()
        .map(|item| Suggestion {
            key: item.label.clone().into(),
            label: item.label.clone().into(),
            hint: item.hint.clone().map(Into::into),
            description: item.description.clone().map(Into::into),
            badge: match &item.pick {
                Pick::Command { by, .. } if by.is_brindle() => Some("Brindle".into()),
                // A command whose option holds its value (OpenSpec change
                // `agents-air-codex`, open question 3).
                Pick::Command { .. } if item.on => Some("On".into()),
                Pick::Command { .. } | Pick::Choice { .. } | Pick::File { .. } => None,
            },
        })
        .collect();
    let headings = completion.groups.headings().into_iter().map(|(heading, start)| (heading.into(), start)).collect();
    Suggestions { rows, highlighted: completion.highlighted, headings }
}

/// The prompt input's attachment items for the draft (OpenSpec change
/// `agents-prompt-context`), each keyed by its [`DraftKey`]: a link by its
/// name with its path as the detail, a text with its size, an image with
/// its type and size and its picture once `picture` has built it.
pub fn attachment_items(
    draft: &[Attached],
    picture: impl Fn(&model::Bytes) -> Option<Arc<gpui::Image>>,
) -> Vec<AttachmentItem> {
    draft
        .iter()
        .map(|Attached { key, draft }| {
            let (icon, picture) = match draft {
                Draft::Link { .. } => (Icon::FileText, None),
                // A pasted text reads as the file-text its marker is.
                Draft::Text { marker: Some(_), .. } => (Icon::FileText, None),
                Draft::Text { marker: None, .. } => (Icon::Terminal, None),
                Draft::Image { bytes, .. } => (Icon::Image, picture(bytes)),
            };
            AttachmentItem {
                key: key.0.to_string().into(),
                icon,
                name: draft.name().to_string().into(),
                detail: Some(draft.detail().into()),
                picture,
            }
        })
        .collect()
}

/// GPUI's format for an image of `kind`.
fn image_format(kind: crate::agent::transcript::ImageType) -> gpui::ImageFormat {
    use crate::agent::transcript::ImageType;
    match kind {
        ImageType::Png => gpui::ImageFormat::Png,
        ImageType::Jpeg => gpui::ImageFormat::Jpeg,
        ImageType::Gif => gpui::ImageFormat::Gif,
        ImageType::Webp => gpui::ImageFormat::Webp,
    }
}

/// The zone's pictures (OpenSpec change `agents-prompt-images`, tasks 6.2
/// and 6.4): a GPUI image for each image the zone draws, the draft's and
/// the shown rows', by its kept bytes (the same `Arc`, not equal bytes).
/// Each is built once, on a background task (it copies and hashes up to
/// 5 MiB), and dropped once nothing draws it; GPUI's `img` decodes it.
#[derive(Default)]
struct Pictures(Vec<(model::Bytes, Option<Arc<gpui::Image>>)>);

impl Pictures {
    /// The picture of `bytes`, once it is built.
    fn get(&self, bytes: &model::Bytes) -> Option<Arc<gpui::Image>> {
        self.0.iter().find(|(own, _)| Arc::ptr_eq(&own.0, &bytes.0)).and_then(|(_, picture)| picture.clone())
    }

    /// Keeps the pictures of `wanted` and drops the rest; the ones of
    /// `wanted` it had none of are given back, to build.
    fn keep(&mut self, wanted: &[model::Bytes]) -> Vec<model::Bytes> {
        self.0.retain(|(own, _)| wanted.iter().any(|bytes| Arc::ptr_eq(&own.0, &bytes.0)));
        let mut new = Vec::new();
        for bytes in wanted {
            if !self.0.iter().any(|(own, _)| Arc::ptr_eq(&own.0, &bytes.0)) {
                self.0.push((bytes.clone(), None));
                new.push(bytes.clone());
            }
        }
        new
    }

    /// `picture` was built for `bytes`: whether it is still wanted.
    fn built(&mut self, bytes: &model::Bytes, picture: Arc<gpui::Image>) -> bool {
        match self.0.iter_mut().find(|(own, _)| Arc::ptr_eq(&own.0, &bytes.0)) {
            Some((_, slot)) => {
                *slot = Some(picture);
                true
            }
            None => false,
        }
    }
}

/// What the clipboard holds, for [`model::paste_plan`]: its text, the text
/// as the prompt input would insert it, and its first image's bytes. GPUI's name for the image's format isn't kept: the
/// bytes decide (`agents-prompt-images`, decision 2).
pub fn clipboard_of(item: Option<ClipboardItem>) -> model::Clipboard {
    let Some(item) = item else { return model::Clipboard::default() };
    let image = item.entries().iter().find_map(|entry| match entry {
        gpui::ClipboardEntry::Image(image) => Some(image.bytes.clone()),
        gpui::ClipboardEntry::String(_) | gpui::ClipboardEntry::ExternalPaths(_) => None,
    });
    let text = item.text();
    let inline = text.as_deref().map(brindle_ui::text_input::many_lines).unwrap_or_default();
    model::Clipboard { text, inline, image }
}

/// The draft key a remove mark's item key names.
pub fn draft_key_of(key: &str) -> Option<DraftKey> {
    key.parse().ok().map(DraftKey)
}

/// The prompt input's footer for the options under it, each keyed by its
/// option's id.
/// A select's value tone is drawn as its footer tone: a full access mode's
/// value in the destructive colour (G22).
pub fn footer_of(items: &[OptionItem]) -> Vec<FooterItem> {
    items
        .iter()
        .map(|item| match &item.kind {
            ItemKind::Select { choices } => FooterItem::Select {
                key: item.id.clone().into(),
                label: item.name.clone().into(),
                value: item.value.clone().into(),
                choices: choices.iter().map(menu_entry_of).collect(),
                pending: false,
                tone: match item.tone {
                    ValueTone::Plain => FooterTone::Default,
                    ValueTone::Destructive => FooterTone::Destructive,
                },
            },
            ItemKind::OnOff { on } => {
                FooterItem::OnOff { key: item.id.clone().into(), label: item.name.clone().into(), on: *on, pending: false }
            }
        })
        .collect()
}

/// The `Remote` button's key among the prompt input's footer items, which
/// no option's id is.
pub const REMOTE_ITEM: &str = "brindle-remote-control";

/// The `Remote` button after the options (OpenSpec change
/// `agents-remote-control`, decision 7): its state's mark, and its menu's
/// rows, those that change it disabled with why while the agent works.
pub fn remote_item(view: &RemoteView) -> FooterItem {
    FooterItem::Status {
        key: REMOTE_ITEM.into(),
        label: "Remote".into(),
        name: view.look.name().into(),
        heading: view.look.heading().into(),
        mark: match view.look {
            RemoteLook::On => FooterMark::On,
            RemoteLook::Off | RemoteLook::Unknown => FooterMark::Off,
            RemoteLook::Changing => FooterMark::Busy,
        },
        choices: view
            .rows
            .iter()
            .map(|row| {
                let item = MenuItem::new(row.act.label()).key(row.act.key()).disabled(row.disabled.is_some());
                MenuEntry::Item(match row.disabled {
                    Some(why) => item.description(why),
                    None => item,
                })
            })
            .collect(),
    }
}

/// The `Rules` button's key, which no option's id is.
pub const RULES_ITEM: &str = "brindle-permission-rules";

/// The `Rules` button after `Remote` (OpenSpec change
/// `agents-permission-rules`, decision 10).
pub fn rules_item(view: &RulesView) -> FooterItem {
    FooterItem::Status {
        key: RULES_ITEM.into(),
        label: view.look.label().into(),
        name: view.look.name().into(),
        heading: view.heading.clone().into(),
        mark: match view.look {
            RulesLook::Active => FooterMark::On,
            RulesLook::Paused | RulesLook::Off => FooterMark::Off,
        },
        choices: view.rows.iter().map(|act| MenuEntry::Item(MenuItem::new(act.label()).key(act.key()))).collect(),
    }
}

/// The profile's starting options not yet replaced by the agent's own, as
/// the prompt input's pending footer items (`agents-fast-start`, decision
/// 9): each by its value as the profile writes it.
pub fn pending_footer(options: &[model::PendingOption]) -> Vec<FooterItem> {
    options
        .iter()
        .map(|option| FooterItem::Select {
            key: format!("pending:{}", option.key).into(),
            label: option.key.clone().into(),
            value: option.value.clone().into(),
            choices: Vec::new(),
            pending: true,
            tone: FooterTone::Default,
        })
        .collect()
}

/// A select's menu row as its dropdown's entry: a group's label, or a
/// radio item keyed by its value, checked when current.
fn menu_entry_of(row: &MenuRow) -> MenuEntry {
    match row {
        MenuRow::Group(name) => MenuEntry::Label(name.clone().into()),
        // The recommended choice's muted `Recommended` mark (G21).
        MenuRow::Choice { value, name, description, current, recommended } => {
            let item = MenuItem::new(name.clone()).key(ItemKey::new(value.clone())).checked(*current);
            let item = if *recommended { item.mark(RECOMMENDED) } else { item };
            MenuEntry::Item(match description {
                Some(description) => item.description(description.clone()),
                None => item,
            })
        }
    }
}

/// Whether a level warns.
fn warns(level: UsageLevel) -> bool {
    match level {
        UsageLevel::Normal => false,
        UsageLevel::High => true,
    }
}

/// A share in percent as a bar's, 0 to 1 (the bar clamps it).
fn share_of(percent: u64) -> f32 {
    percent as f32 / 100.
}

/// The prompt input's Context (OpenSpec change `agents-ui-ai-elements`,
/// decision 9 and G10): the model's [`ContextShown`] as the component's
/// values.
pub fn context_values_of(shown: ContextShown) -> ContextValues {
    let window = shown.window;
    ContextValues {
        trigger: shown.trigger.into(),
        warning: warns(shown.level),
        counts: window.as_ref().map(|window| window.counts.clone().into()),
        share: window.and_then(|window| window.percent).map(share_of),
        cost: shown.cost.map(Into::into),
        limits: shown
            .limits
            .into_iter()
            .map(|limit| ContextLimit {
                name: limit.name.into(),
                label: limit.label.into(),
                share: share_of(limit.percent),
                warning: warns(limit.level),
            })
            .collect(),
    }
}

/// The add button's Attach File… item, as the action is named.
pub const ATTACH_FILE: &str = "Attach File…";

/// The add button's Paste Image item, as the action is named.
pub const PASTE_IMAGE: &str = "Paste Image";

/// The add button's menu (decision 8): the zone's Attach File… and Paste
/// Image, keyed by their names.
pub fn add_items() -> Vec<MenuItem> {
    vec![MenuItem::new(ATTACH_FILE).key(ATTACH_FILE), MenuItem::new(PASTE_IMAGE).key(PASTE_IMAGE)]
}

/// How long the zone waits before drawing its limit again (decision 5):
/// from `now`, the wall clock as a time since the epoch, to `next`, the
/// whole second the note could next change at; none once it has come.
pub fn limit_wait(next: EpochSeconds, now: Duration) -> Duration {
    Duration::from_secs(next.0).saturating_sub(now)
}

/// The wall clock as a time since the epoch, for the limits' resets,
/// which are wall time (a clock before the epoch reads as the epoch).
fn wall_clock() -> Duration {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default()
}

/// The wall clock in whole seconds, for the dump's limits.
pub fn wall_now() -> EpochSeconds {
    EpochSeconds(wall_clock().as_secs())
}

/// The completion list's key for the prompt input's.
pub fn completion_key_of(key: SuggestionKey) -> CompletionKey {
    match key {
        SuggestionKey::Up => CompletionKey::Up,
        SuggestionKey::Down => CompletionKey::Down,
        SuggestionKey::Enter => CompletionKey::Enter,
        SuggestionKey::Tab => CompletionKey::Tab,
        SuggestionKey::Escape => CompletionKey::Escape,
    }
}

/// The prompt input's list editing (OpenSpec change
/// `agents-prompt-list-editing`): the pure module's answer to a key, as the
/// component's edit.
fn list_edit(key: LineKey, text: &str, selection: Range<usize>) -> Option<LineEdit> {
    let edit = match key {
        LineKey::Enter => model::on_enter(text, selection),
        LineKey::Indent => model::on_indent(text, selection),
        LineKey::Outdent => model::on_outdent(text, selection),
    }?;
    Some(LineEdit { range: edit.range, text: edit.text, cursor: edit.cursor })
}

/// A queued prompt's text as its row shows it, its attachments counted
/// after it (`next · 2 attachments`).
fn counted(text: &SharedString, attachments: usize) -> SharedString {
    match (model::attachment_count(attachments), text.is_empty()) {
        (Some(count), true) => count.into(),
        (Some(count), false) => format!("{text} · {count}").into(),
        (None, _) => text.clone(),
    }
}

/// The prompt input's queue row for the model's [`QueueRow`], a waiting
/// prompt's row saying what it waits for when `until` does
/// (`agents-form-elicitation`, decision 10), a `Send now` button on it
/// while the model offers one (`send_now`: what it will do, as its tooltip
/// says), and a sending row's remove button while the model allows it
/// (`agents-prompt-ghost-text-send-now`).
pub fn queued_of(row: &QueueRow, until: Option<&'static str>, send_now: Option<SendNowHow>) -> Option<Queued> {
    match row {
        QueueRow::None => None,
        QueueRow::Waiting { text, attachments } => Some(Queued::Waiting {
            text: counted(text, *attachments),
            until: until.map(SharedString::from),
            send_now: send_now.map(|how| SharedString::from(how.tooltip())),
        }),
        QueueRow::Sending { text, attachments, how: _, removal } => Some(Queued::Sending {
            text: counted(text, *attachments),
            remove: match removal {
                Removal::No => None,
                Removal::Remove => Some(SharedString::from("Remove queued prompt")),
                Removal::Discard => Some(SharedString::from("Discard")),
            },
        }),
        QueueRow::Held { text, attachments, why, resend, reason } => Some(Queued::Held {
            text: counted(text, *attachments),
            why: match reason {
                // The agent may have it, so the row doesn't say it wasn't
                // sent.
                HoldReason::Unconfirmed => HeldWhy::Unsure(why.clone()),
                HoldReason::Cancelled
                | HoldReason::Failed
                | HoldReason::Stopped { .. }
                | HoldReason::LoginRequired
                | HoldReason::AgentStopped
                | HoldReason::OutputLost => HeldWhy::NotSent(why.clone()),
            },
            resend: match resend {
                Resend::Available => UiResend::Available,
                Resend::Unavailable(why) => UiResend::Unavailable(why.clone()),
            },
        }),
    }
}

/// How a block of a message split into several list items draws its
/// bubble: whole, or the first, a middle or the last part.
pub fn bubble_part(part: usize, last: bool) -> BubblePart {
    match (part == 0, last) {
        (true, true) => BubblePart::Whole,
        (true, false) => BubblePart::First,
        (false, false) => BubblePart::Middle,
        (false, true) => BubblePart::Last,
    }
}

/// The space above a part of a message inside its bubble.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartGap {
    /// The first part, or one continuing a long table: its rows join the
    /// rows above.
    None,
    /// A part continuing a long list: the list's own gap between items
    /// (`gap-1`).
    Item,
    /// A later block: a response's gap between blocks (`gap-3`).
    Block,
}

/// The space above `block`, a part of a message (OpenSpec change
/// `agents-markdown-long-blocks`, decision 4), so the parts of a long
/// table or list read as one.
pub fn part_gap(block: &Block) -> PartGap {
    if block.part == 0 {
        return PartGap::None;
    }
    match &block.body {
        BlockBody::AgentPart { block: rich, continues: true } => match &**rich {
            RichBlock::Table(_) => PartGap::None,
            RichBlock::List { .. } => PartGap::Item,
            RichBlock::Paragraph(_)
            | RichBlock::Heading { .. }
            | RichBlock::Code(_)
            | RichBlock::Quote(_)
            | RichBlock::Rule => PartGap::Block,
        },
        BlockBody::AgentPart { continues: false, .. }
        | BlockBody::UserText { .. }
        | BlockBody::Thought { .. }
        | BlockBody::Tool { .. }
        | BlockBody::Permission { .. }
        | BlockBody::Relayed { .. }
        | BlockBody::Commentary { .. }
        | BlockBody::Notice { .. }
        | BlockBody::Failure { .. }
        | BlockBody::Compaction { .. }
        | BlockBody::Sent { .. }
        | BlockBody::Question { .. }
        | BlockBody::Subagent { .. }
        | BlockBody::SubagentMessage { .. }
        | BlockBody::Steps { .. } => PartGap::Block,
    }
}

/// A part's gap as the chat area's spacing.
fn part_space(gap: PartGap) -> PartSpace {
    match gap {
        PartGap::None => PartSpace::None,
        PartGap::Item => PartSpace::Item,
        PartGap::Block => PartSpace::Block,
    }
}

/// A notice's marker (gap G4): its icon, and whether it is drawn in the
/// destructive colour (an error, as an error trace line is).
pub fn notice_marker(level: NoticeLevel) -> (Icon, bool) {
    match level {
        NoticeLevel::Info => (Icon::Info, false),
        NoticeLevel::Warning => (Icon::TriangleAlert, false),
        NoticeLevel::Error => (Icon::CircleAlert, true),
    }
}

/// A failure record's alert (OpenSpec change `agents-air-extensions`,
/// decision 7): an error's destructive variant with `circle-alert`, a
/// warning's default one with `triangle-alert`.
pub fn failure_look(severity: Severity) -> (AlertVariant, Icon) {
    match severity {
        Severity::Error => (AlertVariant::Destructive, Icon::CircleAlert),
        Severity::Warning => (AlertVariant::Default, Icon::TriangleAlert),
    }
}

fn allows(kind: PermissionKind) -> bool {
    match kind {
        PermissionKind::AllowOnce | PermissionKind::AllowAlways => true,
        PermissionKind::RejectOnce | PermissionKind::RejectAlways => false,
    }
}

/// A permission option's button: an allow option is destructive while
/// the request is pending, a reject option an outline (decision 4).
pub fn permission_variant(kind: PermissionKind) -> ButtonVariant {
    if allows(kind) { ButtonVariant::Destructive } else { ButtonVariant::Outline }
}

/// What a conversation item's height depends on besides its text and the
/// width (which the list follows itself): the text size and the two
/// families (OpenSpec change `agents-zone-focus-and-scroll` decision 3).
/// The zone doesn't read the terminal's line height; a change that makes
/// it do so adds it here.
#[derive(Clone, Debug, PartialEq)]
pub struct Measure {
    pub size: Pixels,
    pub ui_family: SharedString,
    pub code_family: SharedString,
}

/// The measure in effect: the profile's size, else the terminal size in
/// effect (zoom included), and the UI and code families.
fn measure_of(font_size_override: Option<f32>, cx: &App) -> Measure {
    let settings = Settings::get(cx);
    Measure {
        size: settings.font_size(font_size_override),
        ui_family: settings.ui_font_family(),
        code_family: settings.font().family,
    }
}

/// The zone's directory as the breadcrumb's root says it, and its full
/// path for the tooltip (OpenSpec change `agents-zone-breadcrumb`; the
/// label's rules are `agents-directory-picker` decision 16's, its `~` the
/// zone's host's home as far as it is known).
fn crumb_root_of(agent: &Agent, cx: &App) -> Option<(SharedString, SharedString)> {
    let dir = agent.directory()?.to_string_lossy().into_owned();
    let host = agent.host();
    let style = host.path_style(crate::terminal::process::LOCAL_PATH_STYLE);
    let home = home_of(host, cx);
    let remote = (!host.is_local()).then(|| host.name());
    let text = directory_label(&dir, home.as_deref(), remote.as_deref(), style);
    Some((text.into(), agent.full_dir(cx).unwrap_or(dir).into()))
}

/// What of the dock's line its width keeps, as its last prepaint measured
/// it (`agents-breadcrumb-menus`, decision 3): the fit, the room in pixels
/// it was made for, and the conversation's label as the fit cuts it.
#[derive(Clone, Debug, PartialEq)]
struct LineKept {
    fit: LineFit,
    room: f32,
    /// What the line was measured for: the git badges' count, so a fit for
    /// another row is never used.
    git: usize,
    conversation: Option<SharedString>,
}

/// What the line's trigger buttons read, as the model gave them: the
/// conversation button's words and badge, the tasks button's words, and
/// the directory's full path, which the conversation's tooltip takes over
/// once the width leaves the directory no room.
#[derive(Clone, Debug, Default)]
struct CrumbWords {
    conversation: SharedString,
    waiting: bool,
    tasks: Option<(SharedString, SharedString)>,
    path: Option<SharedString>,
}

impl CrumbWords {
    /// The conversation item's tooltip on the line `kept` leaves
    /// ([`model::conversation_tip`]).
    fn conversation_tip(&self, kept: Option<&LineKept>) -> Option<SharedString> {
        let kept = kept?;
        let gone = self.path.as_ref().filter(|_| kept.fit.dir == DirFit::Gone);
        model::conversation_tip(&self.conversation, kept.conversation.is_some(), gone.map(SharedString::as_ref)).map(SharedString::from)
    }
}

/// How wide a git row badge reading `label` takes in the row (OpenSpec
/// change `agents-git-status`, decision 7): the badge's own width
/// ([`Badge::label_width`]) and the row's `gap-1` after it. Measured in
/// prepaint; no IO.
fn git_badge_width(label: &SharedString, window: &mut Window, cx: &mut App) -> f32 {
    let gap = window.rem_size() * 0.25;
    f32::from(Badge::label_width(label.clone(), window, cx) + gap)
}

/// An agent zone's view.
pub struct AgentView {
    agent: Entity<Agent>,
    scroller: Entity<MessageScroller>,
    /// The shown subagent's conversation (OpenSpec change
    /// `agents-air-background-work`, decision 13): a scroller of its own,
    /// so the main one keeps its place hidden, started over empty with
    /// each list the model starts ([`ChatModel::subagent_epoch`], the one
    /// it holds), and opening at its end.
    subagent_scroller: Entity<MessageScroller>,
    subagent_epoch: u64,
    /// The shown subagent's Earlier row as the model last gave it.
    subagent_earlier: Earlier,
    /// The shown subagent's trim marker's count as the model last gave it.
    subagent_trimmed: Option<u64>,
    /// Which conversation the view last drew: focus moves with a change.
    shown_which: Which,
    /// The shown subagent's conversation's own stop, focused while it
    /// shows in the prompt input's place.
    conversation_focus: FocusHandle,
    /// The dock line's two menus (`agents-breadcrumb-menus`, decision 1):
    /// the conversation's and the tasks', each a dropdown whose trigger
    /// button is a stop, and what their triggers read.
    conversation_menu: Entity<DropdownMenu>,
    tasks_menu: Entity<DropdownMenu>,
    conversation_button: FocusHandle,
    tasks_button: FocusHandle,
    crumb_words: Rc<RefCell<CrumbWords>>,
    /// Whether the line shows its tasks button now.
    tasks_shown: bool,
    /// Whether the conversation button is a menu now (the session holds a
    /// subagent), so a stop.
    conversation_menu_shown: bool,
    /// The subagents' pending requests' buttons, in the order they are
    /// drawn, keyed by thread, entry and option (`types R3`).
    asks: Vec<((ThreadId, EntryId, SharedString), FocusHandle)>,
    /// The boxes that the pending requests shown draw their raw inputs in
    /// (OpenSpec change `agents-permission-input-scroll`), in their order:
    /// each keeps its place between frames, and is a stop while it scrolls.
    inputs: Vec<(InputKey, ScrollAreaState)>,
    /// The task Stop in the sheet's footer, a stop beside its close button.
    sheet_stop: FocusHandle,
    /// A user message's sheet's `Copy`, a stop beside its close button
    /// (OpenSpec change `agents-user-bubble-one-part`, decision 6).
    sheet_copy: FocusHandle,
    prompt: Entity<PromptInput>,
    /// The paste that just attached its text, while nothing has come between
    /// it and the next (`agents-prompt-paste-attachment`, decision 5).
    last_paste: Option<model::LastPaste>,
    /// The key held down, whose repeats stop nothing (OpenSpec change
    /// `agents-stop-own-turn`, decision 6).
    held_key: model::HeldKey,
    /// When a large paste last attached or inserted its text, for
    /// [`model::paste_repeats`].
    large_paste_at: Option<Instant>,
    /// The first frame with an editable input was asked to stamp the
    /// start's `typable` time (`agents-fast-start`, decision 11).
    typable_asked: bool,
    /// The `Show whole message` buttons of the trimmed user messages of the
    /// conversation shown, in its order, keyed by entry (`types R3`).
    messages: Vec<(EntryId, FocusHandle)>,
    /// The pending permission requests' buttons, in the conversation's
    /// order, keyed by entry and option (`types R3`).
    permissions: Vec<((EntryId, SharedString), FocusHandle)>,
    /// How many times `refresh` rebuilt [`Self::permissions`] (OpenSpec
    /// change `agents-absorb-cost`, task 8.1).
    #[cfg(test)]
    permission_rebuilds: usize,
    /// The newest failure alert's buttons (OpenSpec change
    /// `agents-air-extensions`, decision 7), keyed by entry and action
    /// (`types R3`): stops after the pending permissions'.
    failures: Vec<((EntryId, ShownAction), FocusHandle)>,
    /// The waiting questions' cards' controls, in the conversation's order
    /// (OpenSpec change `agents-form-elicitation`, decision 10): their stops
    /// come after the pending permissions' and before the failure's.
    questions: Vec<question::QuestionCard>,
    /// Where the cards' previews sit, for the conversation's width the
    /// last frame laid out.
    placement: model::Placement,
    /// The breadcrumb's root, the zone's directory, as last drawn: its
    /// label and full path (OpenSpec change `agents-zone-breadcrumb`).
    crumb_root: Option<(SharedString, SharedString)>,
    /// The login row as the model last gave it.
    login: LoginRow,
    /// The login questionnaire's chosen method, by id (`types R3`; G1 of
    /// `agents-ui-ai-elements`), kept across a refresh while offered.
    login_choice: Option<SharedString>,
    /// The questionnaire's radio group, one stop.
    login_group: FocusHandle,
    /// `Log in`, a stop once a method is chosen.
    login_submit: FocusHandle,
    /// Cancel login's handle, a stop while a login runs.
    cancel_login: FocusHandle,
    theme: Theme,
    /// The profile's font size, else the terminal size in effect.
    font_size_override: Option<f32>,
    /// The Earlier row as the model last gave it (OpenSpec change
    /// `agents-log-paging` decision 11): the scroller's top row while there
    /// is one; the view wants the motion clock while it loads.
    earlier: Earlier,
    /// What the items were last measured at; `remeasure_if_changed`, from
    /// `set_profile` and the Settings observer, refreshes it.
    measure: Measure,
    /// Whether the modifiers held last made the link gesture.
    link_gesture: bool,
    /// The pictures of the images the zone draws.
    pictures: Pictures,
    /// The timer that draws the limit again when its note could next
    /// change, and that moment (OpenSpec change `agents-usage-claude`,
    /// decision 5): one at most, none while no limit shows.
    limit_timer: Option<(EpochSeconds, gpui::Task<()>)>,
    /// The zone's one sheet (gap G15, OpenSpec change
    /// `agents-ui-reference-gaps` decision 5): its panel's and its close
    /// button's handles. It shows the model's sheet ([`ZoneSheet`]).
    sheet_panel: FocusHandle,
    sheet_close: FocusHandle,
    /// The handle of the attachment row last pressed (`row_from`), which
    /// the row tracks so closing its sheet gives focus back to it.
    row_focus: FocusHandle,
    row_from: Option<(EntryId, usize)>,
    /// What had focus when a tool call's or a relayed text's sheet opened.
    sheet_return: Option<FocusHandle>,
    /// The image view's focus handles (`view/sent.rs`).
    image: sent::ImageFocus,
    /// The body of a tool call's or a relayed text's sheet (OpenSpec change
    /// `agents-ui-reference-gaps`, decision 5): a scroller over
    /// `sheet_items`, the items of `sheet_for`.
    sheet_scroller: Entity<MessageScroller>,
    sheet_items: Vec<SheetItem>,
    sheet_for: ZoneSheet,
    /// The zone's one citation card (OpenSpec change
    /// `agents-ui-reference-gaps`, decision 3): the citation the pointer
    /// is over or last left (its block's entry and part, and its key in
    /// that block's response), the card's state and the timer that
    /// moves it on.
    citation: Option<CitedAt>,
    citation_card: HoverCardState,
    citation_timer: Option<gpui::Task<()>>,
    /// The zone's one link tooltip (OpenSpec change `agents-chat-selection`,
    /// decision 3), as the citation card: the link the pointer is over or
    /// last left, the tooltip's state and its timer.
    link_tip: Option<CitedAt<(Which, LinkKey)>>,
    link_tip_state: HoverCardState,
    link_tip_timer: Option<gpui::Task<()>>,
    /// The conversation's texts as the last frame drew them, which a drag
    /// is hit-tested over (decision 4): cleared as the zone renders.
    selection_frame: SelectionFrame<TextAt>,
    /// Holds back a press on a request that just came under the pointer
    /// (OpenSpec change `agents-moved-request-guard`).
    request_guard: RequestGuard,
    /// A text took the press going down now, so the zone's press rule
    /// keeps the selection it started.
    text_pressed: bool,
    /// Where a held drag's pointer last was, and the edge scroll that
    /// steps while it rests past the scroller's edge (decision 9).
    drag_pointer: Option<gpui::Point<Pixels>>,
    edge_scroll: Option<gpui::Task<()>>,
    /// A tool call's sheet's title and description, its parts taken out
    /// into `sheet_items`, so drawing it builds nothing.
    sheet_head: Option<model::ToolSheet>,
    /// A user message's sheet's description (its size), worked out by
    /// `sync_sheet` when the message changes, so drawing the sheet scans
    /// nothing (`process R14`).
    sheet_description: Option<SharedString>,
    /// A user message's sheet was just asked for: its entry and when, until
    /// the frame that draws it schedules the log line of how long it took.
    sheet_opening: Option<(EntryId, Instant)>,
    /// The git row (OpenSpec change `agents-git-status`, decision 7): its
    /// parts as the model last gave them, `None` for no row; its one stop;
    /// its hover card's state and timer; and which badges the row's width
    /// keeps, as its last prepaint measured them.
    git_view: Option<model::GitView>,
    git_focus: FocusHandle,
    git_card: HoverCardState,
    git_timer: Option<gpui::Task<()>>,
    line_kept: Rc<RefCell<Option<LineKept>>>,
    /// The items in view of each conversation, for the code and the pictures
    /// there.
    in_view: InView,
    /// What the zone's code is highlighted with, and the job in line for it
    /// (`agents-code-highlighting`, `view/highlights.rs`).
    highlighting: Highlighting,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<LinkFailed> for AgentView {}
impl EventEmitter<ConfirmLink> for AgentView {}
impl EventEmitter<RuleEditorAsk> for AgentView {}

impl Focusable for AgentView {
    /// The prompt input's: focusing the zone puts the caret in the prompt;
    /// while a subagent shows, its conversation's.
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.home_focus(cx)
    }
}

impl FocusStops for AgentView {
    /// The prompt, the predicted prompt's button while it shows, the
    /// Continue conversation button while it shows, the queue row's
    /// buttons, the login row's method buttons or its Cancel login, the
    /// pending permissions' buttons, the newest failure's buttons, the
    /// `Show whole message` buttons of trimmed messages (OpenSpec change
    /// `agents-user-bubble-one-part`), then the stop button while a turn
    /// runs.
    /// While the zone's sheet is open, its close button alone, with its
    /// footer's button: focus stays inside it (gaps G8, G15).
    fn stops(&self, cx: &App) -> Vec<FocusHandle> {
        if let Some(stops) = self.image_stops(cx) {
            return stops;
        }
        if self.sheet_open(cx) {
            let mut stops = vec![self.sheet_close.clone()];
            stops.extend(self.sheet_stop_task(cx).map(|_| self.sheet_stop.clone()));
            stops.extend(matches!(self.agent.read(cx).model().sheet(), ZoneSheet::Message { .. }).then(|| self.sheet_copy.clone()));
            return stops;
        }
        // A subagent's conversation takes no prompt (decision 13): its own
        // stop, then its pending requests' buttons and its trimmed
        // messages'.
        if self.agent.read(cx).model().shown_which() == Which::Subagent {
            let mut stops = vec![self.conversation_focus.clone()];
            stops.extend(self.permission_stops());
            stops.extend(self.messages.iter().map(|(_, handle)| handle.clone()));
            // The line's stops: the conversation button, the tasks button,
            // then the git row's, just before the conversation going round
            // (`agents-breadcrumb-menus`, `agents-git-status` decision 7).
            stops.extend(self.line_stops());
            return stops;
        }
        let prompt = self.prompt.read(cx);
        let mut stops = vec![prompt.focus_handle(cx)];
        stops.extend(prompt.action_stops());
        stops.extend(prompt.row_stops());
        stops.extend(self.login_stops());
        // The subagents' requests' come after the main conversation's own
        // (`agents-breadcrumb-menus`, decision 4).
        stops.extend(self.permission_stops());
        stops.extend(self.question_stops(cx).into_iter().map(|(_, handle)| handle));
        stops.extend(self.failures.iter().map(|(_, handle)| handle.clone()));
        stops.extend(self.messages.iter().map(|(_, handle)| handle.clone()));
        stops.extend(prompt.stop_button());
        // The line's stops, just before the prompt going round: the
        // conversation button, the tasks button, then the git row's
        // (`agents-breadcrumb-menus`; `agents-git-status`, decision 7).
        stops.extend(self.line_stops());
        stops
    }
}

impl AgentView {
    pub fn new(
        agent: Entity<Agent>,
        theme: Theme,
        font_size_override: Option<f32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let prompt = cx.new(|cx| PromptInput::new(cx).hit_targets(prompt_target_name));
        prompt.update(cx, |prompt, cx| {
            prompt.set_held_color(theme.ansi[3].hsla(), cx);
            prompt.set_add_items(add_items(), cx);
            prompt.set_line_edit(list_edit);
        });
        let count = agent.read(cx).model().item_count();
        let view = cx.weak_entity();
        let (top, told, gave, widened) = (view.clone(), view.clone(), view.clone(), view.clone());
        let window_handle = window.window_handle();
        let scroller = cx.new(|cx| {
            let mut scroller =
                MessageScroller::new(count, move |ix, window, cx| render_block(&view, Which::Main, ix, window.is_a11y_active(), cx), cx);
            scroller.set_name(CONVERSATION);
            scroller.set_end_hit_target(hit_name(AgentHit::ScrollToBottom));
            scroller
                .with_top_row(move |_, cx| earlier_row(&top, Which::Main, cx))
                // The row came into view, or went: a fetch may be due.
                .on_top_row_view(move |in_view, cx| {
                    told.update(cx, |this, cx| {
                        this.agent.update(cx, |agent, cx| agent.fetch_if_due(in_view, !in_view, cx));
                    })
                    .ok();
                })
                // A focused permission's block may have left the view.
                .on_items_view(move |in_view, cx| {
                    window_handle
                        .update(cx, |_, window, cx| gave.update(cx, |this, cx| this.give_back(in_view, window, cx)))
                        .ok();
                })
                // A question card's previews go below its options in a
                // narrow conversation.
                .on_width(move |width, cx| {
                    widened.update(cx, |this, cx| this.follow_placement(width, cx)).ok();
                })
        });
        let sheet_view = cx.weak_entity();
        let sheet_scroller = cx.new(|cx| MessageScroller::new(0, move |ix, _, cx| render_sheet_item(&sheet_view, ix, cx), cx));
        let (sub_view, sub_top, sub_told, sub_seen) = (cx.weak_entity(), cx.weak_entity(), cx.weak_entity(), cx.weak_entity());
        let subagent_scroller = cx.new(|cx| {
            let mut scroller = MessageScroller::new(
                0,
                move |ix, window, cx| render_block(&sub_view, Which::Subagent, ix, window.is_a11y_active(), cx),
                cx,
            );
            scroller.set_name(SUBAGENT_CONVERSATION);
            scroller.set_end_hit_target(hit_name(AgentHit::ScrollToBottom));
            scroller
                .with_top_row(move |_, cx| earlier_row(&sub_top, Which::Subagent, cx))
                .on_top_row_view(move |in_view, cx| {
                    sub_told
                        .update(cx, |this, cx| {
                            this.agent.update(cx, |agent, cx| agent.subagent_fetch_if_due(in_view, !in_view, cx));
                        })
                        .ok();
                })
                .on_items_view(move |in_view, cx| {
                    sub_seen.update(cx, |this, cx| this.view_moved(Which::Subagent, in_view, cx)).ok();
                })
        });
        // The line's two menus: ghost `sm` buttons that are stops of the
        // zone, in the order the spec gives (`agents-breadcrumb-menus`,
        // decision 1 and the stops' order); the keyboard opens them with
        // enter, space or down, and closing returns focus to the button.
        let crumb_words: Rc<RefCell<CrumbWords>> = Rc::default();
        let line_kept: Rc<RefCell<Option<LineKept>>> = Rc::default();
        let conversation_button = cx.focus_handle();
        let tasks_button = cx.focus_handle();
        let conversation_menu = {
            let (words, kept, handle) = (crumb_words.clone(), line_kept.clone(), conversation_button.clone());
            cx.new(|_| {
                DropdownMenu::new(
                    move |trigger: &DropdownTrigger, _: &mut Window, _: &mut App| {
                        let (words, kept) = (words.borrow(), kept.borrow());
                        let label = kept
                            .as_ref()
                            .and_then(|kept| kept.conversation.clone())
                            .unwrap_or_else(|| words.conversation.clone());
                        // The whole name whatever the width cuts, with the
                        // badge's word (gap G26) and what waits.
                        let name = match words.waiting {
                            true => format!("{}, {WAITING_BADGE} for approval in another conversation", words.conversation).into(),
                            false => words.conversation.clone(),
                        };
                        let mut button = Button::new("agent-crumb-conversation", label)
                            .dropdown(trigger)
                            .trailing_icon(Icon::ChevronDown)
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::Sm)
                            .focus(&handle)
                            .name(name);
                        // None over its own open menu.
                        if let Some(tip) = words.conversation_tip(kept.as_ref()).filter(|_| !trigger.open) {
                            button = button.tooltip_for(tip, None);
                        }
                        button.hit_target(hit_name(AgentStop::ConversationMenu))
                    },
                    Vec::<MenuEntry>::new(),
                )
            })
        };
        conversation_menu.update(cx, |menu, _| menu.set_hit_targets(|ix| hit_name(AgentHit::ConversationItem(ix))));
        let tasks_menu = {
            let (words, kept, handle) = (crumb_words.clone(), line_kept.clone(), tasks_button.clone());
            cx.new(|_| {
                DropdownMenu::new(
                    move |trigger: &DropdownTrigger, _: &mut Window, _: &mut App| {
                        let words = words.borrow();
                        let short = kept.borrow().as_ref().is_some_and(|kept| kept.fit.tasks_short);
                        let (full, narrow) = words.tasks.clone().unwrap_or_default();
                        // `2` for `2 tasks`: the words are its tooltip.
                        let tip = (short && narrow != full && !trigger.open).then(|| full.clone());
                        let button = Button::new("agent-crumb-tasks", if short { narrow } else { full.clone() })
                            .dropdown(trigger)
                            .trailing_icon(Icon::ChevronDown)
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::Sm)
                            .focus(&handle)
                            .name(full);
                        match tip {
                            Some(tip) => button.tooltip_for(tip, None),
                            None => button,
                        }
                        .hit_target(hit_name(AgentStop::TasksMenu))
                    },
                    Vec::<MenuEntry>::new(),
                )
            })
        };
        tasks_menu.update(cx, |menu, _| menu.set_hit_targets(|ix| hit_name(AgentHit::TasksItem(ix))));
        let area = prompt.read(cx).area().clone();
        let conversation_focus = cx.focus_handle();
        let git_focus = cx.focus_handle();
        let prompt_focus = prompt.focus_handle(cx);
        // The zone gaining focus (its prompt, the shown subagent's
        // conversation, or the git row) asks for its git state
        // (`agents-git-status`, decision 5).
        let focused_in = |handle: &FocusHandle, window: &mut Window, cx: &mut Context<Self>| {
            cx.on_focus_in(handle, window, |this, _, cx| this.agent.update(cx, |agent, cx| agent.git_focused(cx)))
        };
        let mut subscriptions = vec![
            focused_in(&prompt_focus, window, cx),
            focused_in(&conversation_focus, window, cx),
            focused_in(&git_focus, window, cx),
        ];
        subscriptions.extend([
            // Nothing may come between two pastes for the second to insert
            // the text: not a key but a paste, a press (the zone's capture
            // listener), or the input losing focus (decision 5).
            cx.on_focus_out(&prompt_focus, window, |this, _, _, _| this.last_paste = None),
            cx.observe_keystrokes(|this, event, _, _| {
                let paste = event.action.as_deref().is_some_and(|action| action.partial_eq(&TextInputPaste));
                if model::ends_second_paste(event.keystroke.is_modifier_key(), paste) {
                    this.last_paste = None;
                }
            }),
            cx.subscribe_in(&agent, window, |this, _, update: &AgentUpdate, _, cx| this.on_update(update, cx)),
            cx.observe_in(&agent, window, |this, _, window, cx| this.sync(window, cx)),
            // The continue offer reads the config's profiles: an edit can
            // take the button away or bring it back. A zoom, a font
            // preview or a reload may change what the items measure at.
            cx.observe_global_in::<Settings>(window, |this, window, cx| {
                this.remeasure_if_changed(cx);
                this.sync(window, cx);
            }),
            cx.subscribe(&prompt, |this, _, event: &PromptInputEvent, cx| this.on_prompt(event, cx)),
            cx.subscribe_in(&conversation_menu, window, |this, _, event: &MenuEvent, window, cx| {
                let MenuEvent::Selected(key) = event;
                this.choose_background(BackgroundMenu::Conversation, key, window, cx);
            }),
            cx.subscribe_in(&tasks_menu, window, |this, _, event: &MenuEvent, window, cx| {
                let MenuEvent::Selected(key) = event;
                this.choose_background(BackgroundMenu::Tasks, key, window, cx);
            }),
            cx.subscribe(&area, |this, _, event: &TextAreaEvent, cx| {
                this.agent.update(cx, |agent, cx| agent.seen(cx));
                // A token the person deleted takes its attachment with it.
                if let TextAreaEvent::TokensRemoved(ids) = event {
                    this.agent.update(cx, |agent, cx| agent.tokens_removed(ids, cx));
                }
            }),
            // The completion list follows the text and the cursor (OpenSpec
            // change `agents-commands`): any change of the area's.
            cx.observe(&area, |this, area, cx| {
                let area = area.read(cx);
                let (text, cursor, composing) = (area.text().to_string(), area.cursor(), area.composing());
                let tokens: Vec<u64> = area.tokens().map(|(_, token)| token.id).collect();
                this.agent.update(cx, |agent, cx| agent.typed_marked(&text, &tokens, cursor, composing, cx));
                if this.agent.read(cx).model().enter_behind() {
                    let whole = this.prompt.read(cx).area().read(cx).last_handed_is_whole();
                    this.agent.update(cx, |agent, cx| agent.entered_text(whole, cx));
                }
            }),
            // Before any action or text input takes it: a key meant for the
            // picture that a request just closed does nothing.
            {
                let (view, zone_window) = (cx.weak_entity(), window.window_handle().window_id());
                cx.intercept_keystrokes(move |event, window, cx| {
                    // Also before its action: whether the key repeats.
                    if window.window_handle().window_id() == zone_window {
                        let now = cx.background_executor().now();
                        view.update(cx, |view, _| view.held_key.pressed(&event.keystroke, now)).ok();
                    }
                    let held = window.window_handle().window_id() == zone_window
                        && view.upgrade().is_some_and(|view| view.read(cx).holds_back_key(&event.keystroke, window, cx));
                    if held {
                        cx.stop_propagation();
                    }
                })
            },
            // A closed zone can't keep the clock running.
            cx.on_release({
                let id = cx.entity_id();
                move |_, cx| Motion::want(id, false, cx)
            }),
            // Nor start a highlight job it will not draw.
            cx.on_release({
                let id = cx.entity_id();
                move |this, cx| {
                    this.highlighting.close();
                    if cx.has_global::<Highlighter>() {
                        cx.global_mut::<Highlighter>().leave(id);
                    }
                }
            }),
        ]);
        let mut this = Self {
            agent,
            scroller,
            subagent_scroller,
            subagent_epoch: 0,
            subagent_earlier: Earlier::None,
            subagent_trimmed: None,
            shown_which: Which::Main,
            conversation_focus,
            conversation_menu,
            tasks_menu,
            conversation_button,
            tasks_button,
            crumb_words,
            tasks_shown: false,
            conversation_menu_shown: false,
            asks: Vec::new(),
            inputs: Vec::new(),
            sheet_stop: cx.focus_handle(),
            sheet_copy: cx.focus_handle(),
            prompt,
            last_paste: None,
            held_key: model::HeldKey::default(),
            large_paste_at: None,
            typable_asked: false,
            messages: Vec::new(),
            permissions: Vec::new(),
            #[cfg(test)]
            permission_rebuilds: 0,
            failures: Vec::new(),
            questions: Vec::new(),
            placement: model::Placement::Beside,
            crumb_root: None,
            login: LoginRow::None,
            login_choice: None,
            login_group: cx.focus_handle(),
            login_submit: cx.focus_handle(),
            cancel_login: cx.focus_handle(),
            theme,
            font_size_override,
            earlier: Earlier::None,
            measure: measure_of(font_size_override, cx),
            link_gesture: false,
            pictures: Pictures::default(),
            limit_timer: None,
            sheet_panel: cx.focus_handle(),
            sheet_close: cx.focus_handle(),
            row_focus: cx.focus_handle(),
            row_from: None,
            sheet_return: None,
            image: sent::ImageFocus::new(cx),
            sheet_scroller,
            sheet_items: Vec::new(),
            sheet_for: ZoneSheet::Closed,
            citation: None,
            citation_card: HoverCardState::closed(Instant::now()),
            citation_timer: None,
            link_tip: None,
            link_tip_state: HoverCardState::closed(Instant::now()),
            link_tip_timer: None,
            selection_frame: SelectionFrame::new(),
            request_guard: RequestGuard::default(),
            text_pressed: false,
            drag_pointer: None,
            edge_scroll: None,
            sheet_head: None,
            sheet_description: None,
            sheet_opening: None,
            git_view: None,
            git_focus,
            git_card: HoverCardState::closed(Instant::now()),
            git_timer: None,
            line_kept,
            in_view: InView::default(),
            highlighting: Highlighting::new(),
            _subscriptions: subscriptions,
        };
        this.refresh(cx);
        this.sync_questions(window, cx);
        this.sync_sheet(cx);
        this.follow_earlier(cx);
        this.refresh_motion(cx);
        this
    }

    /// Wants the motion clock while the working row shows, the Earlier row
    /// loads, or the shown conversation has a step group that spins (a
    /// running subagent holds one live after its turn).
    fn refresh_motion(&self, cx: &mut Context<Self>) {
        let loads = |earlier: &Earlier| match earlier {
            Earlier::Loading { .. } => true,
            Earlier::None | Earlier::Available { .. } | Earlier::Failed { .. } => false,
        };
        let loading = loads(&self.earlier) || loads(&self.subagent_earlier);
        let model = self.agent.read(cx).model();
        let working = model.working_row().is_some() || model.working_row_of(Which::Subagent).is_some() || model.steps_moving();
        // The startup block's running step spins and shimmers.
        let starting = self.agent.read(cx).model().tail_now().iter().any(|item| matches!(item, TailItem::Step(..)));
        Motion::want(cx.entity_id(), working || loading || starting, cx);
    }

    /// The model's Earlier row: the scroller shows it while there is one
    /// and draws it again when it changes; while it shows in view, a fetch
    /// may be due (a page that left it in view, a reconnect's replay).
    fn follow_earlier(&mut self, cx: &mut Context<Self>) {
        let earlier = self.agent.read(cx).model().earlier().clone();
        if earlier != self.earlier {
            let shown = earlier != Earlier::None;
            self.scroller.update(cx, |scroller, cx| {
                scroller.show_top_row(shown, cx);
                scroller.refresh_top_row(cx);
            });
            self.earlier = earlier;
            self.refresh_motion(cx);
        }
        if self.scroller.read(cx).top_row_in_view() {
            self.agent.update(cx, |agent, cx| agent.fetch_if_due(true, true, cx));
        }
        // The shown subagent's, in its own scroller.
        // Its top row is the Earlier row, or, with nothing earlier to fetch,
        // the trim marker (`agents-breadcrumb-menus`, decision 7).
        let (earlier, trimmed) = {
            let model = self.agent.read(cx).model();
            (model.subagent_earlier(), model.subagent_trimmed())
        };
        if earlier != self.subagent_earlier || trimmed != self.subagent_trimmed {
            let shown = earlier != Earlier::None || trimmed.is_some();
            self.subagent_scroller.update(cx, |scroller, cx| {
                scroller.show_top_row(shown, cx);
                scroller.refresh_top_row(cx);
            });
            self.subagent_earlier = earlier;
            self.subagent_trimmed = trimmed;
            self.refresh_motion(cx);
        }
        if self.agent.read(cx).model().shown_which() == Which::Subagent && self.subagent_scroller.read(cx).top_row_in_view() {
            self.agent.update(cx, |agent, cx| agent.subagent_fetch_if_due(true, true, cx));
        }
    }

    pub fn agent(&self) -> &Entity<Agent> {
        &self.agent
    }

    pub fn prompt(&self) -> &Entity<PromptInput> {
        &self.prompt
    }

    /// The zone's stop with keyboard focus, for the dump's focus line
    /// (`agent stop=…`): `prompt`, `continue`, `queued:remove`,
    /// `queued:send-now`, `queued:send-again`, `queued:discard`,
    /// `permission:<entry>:<option>`, `ask:<thread>:<entry>:<option>`,
    /// `failure:<entry>:<action>`, `breadcrumb-conversation`,
    /// `breadcrumb-tasks`, `git` or `stop`. The words are
    /// [`AgentStop`]'s, which the pointer steps name the stops by, so the
    /// focus line and the names are one vocabulary.
    pub fn focused_stop(&self, window: &Window, cx: &App) -> Option<String> {
        self.focused_agent_stop(window, cx).map(|stop| stop.to_string())
    }

    /// The zone's stop with keyboard focus, as a pointer step names it.
    pub fn focused_agent_stop(&self, window: &Window, cx: &App) -> Option<AgentStop> {
        if let Some(stop) = self.image_stop(window) {
            return Some(stop);
        }
        if self.sheet_close.is_focused(window) {
            return Some(AgentStop::SheetClose);
        }
        if self.sheet_panel.is_focused(window) {
            return Some(AgentStop::Sheet);
        }
        if self.sheet_stop.is_focused(window) {
            return Some(AgentStop::SheetStop);
        }
        if self.conversation_focus.is_focused(window) {
            return Some(AgentStop::Conversation);
        }
        if let Some((entry, index)) = self.row_from
            && self.row_focus.is_focused(window)
        {
            return Some(AgentStop::Attachment(entry.0, index));
        }
        if let Some(stop) = self.prompt.read(cx).focused(window, cx) {
            return Some(match stop {
                PromptFocus::Text => AgentStop::Prompt,
                PromptFocus::SendNow => AgentStop::QueuedSendNow,
                PromptFocus::Remove => AgentStop::QueuedRemove,
                PromptFocus::SendAgain => AgentStop::QueuedSendAgain,
                PromptFocus::Discard => AgentStop::QueuedDiscard,
                PromptFocus::Stop => AgentStop::Stop,
                // Keyed by the choice's word (`prompt_actions`).
                PromptFocus::Action(key) => choice_stop(&key)?,
            });
        }
        if self.login_group.is_focused(window) {
            return Some(match login_focused(&self.login, self.login_choice.as_ref()) {
                Some(id) => AgentStop::Login(id.to_string()),
                None => AgentStop::LoginGroup,
            });
        }
        if self.login_submit.is_focused(window) {
            return Some(AgentStop::LoginSubmit);
        }
        if self.cancel_login.is_focused(window) {
            return Some(AgentStop::LoginCancel);
        }
        if self.conversation_button.is_focused(window) {
            return Some(AgentStop::ConversationMenu);
        }
        if self.tasks_button.is_focused(window) {
            return Some(AgentStop::TasksMenu);
        }
        if self.git_focus.is_focused(window) {
            return Some(AgentStop::Git);
        }
        if let Some((key, _)) = self.inputs.iter().find(|(_, area)| area.focus_handle().is_focused(window)) {
            return Some(key.stop());
        }
        if let Some(((thread, entry, option), _)) = self.asks.iter().find(|(_, handle)| handle.is_focused(window)) {
            return Some(AgentStop::Ask(thread.0, entry.0, option.to_string()));
        }
        if let Some(((entry, action), _)) = self.failures.iter().find(|(_, handle)| handle.is_focused(window)) {
            return Some(AgentStop::Failure(entry.0, failure_word(*action)));
        }
        if let Some((stop, _)) = self.question_stops(cx).into_iter().find(|(_, handle)| handle.is_focused(window)) {
            return Some(stop);
        }
        if self.sheet_copy.is_focused(window) {
            return Some(AgentStop::SheetCopy);
        }
        if let Some((entry, _)) = self.messages.iter().find(|(_, handle)| handle.is_focused(window)) {
            return Some(AgentStop::ShowMessage(entry.0));
        }
        self.permissions
            .iter()
            .find(|(_, handle)| handle.is_focused(window))
            .map(|((entry, option), _)| AgentStop::Permission(entry.0, option.to_string()))
    }

    /// Whether the zone's sheet shows: an open attachment, a tool call's or
    /// a relayed text's.
    fn sheet_open(&self, cx: &App) -> bool {
        let model = self.agent.read(cx).model();
        match model.sheet() {
            ZoneSheet::Tool { .. }
            | ZoneSheet::Relayed { .. }
            | ZoneSheet::Commentary { .. }
            | ZoneSheet::Compaction { .. }
            | ZoneSheet::Message { .. }
            | ZoneSheet::Task { .. } => true,
            ZoneSheet::Attachment { .. } | ZoneSheet::Closed => model.open_attachment().is_some(),
            // Drawn over the zone, and not as a sheet.
            ZoneSheet::Image { .. } => false,
        }
    }

    /// The model's sheet's items, kept in the sheet's scroller: a new sheet
    /// starts its scroller again; the same one splices from its first
    /// changed item, so one growing part is measured again alone.
    fn sync_sheet(&mut self, cx: &mut Context<Self>) {
        let model = self.agent.read(cx).model();
        let sheet = model.sheet();
        let mut head = None;
        let items = match &sheet {
            ZoneSheet::Relayed { entry } => {
                model.relayed_text(*entry).map(|text| vec![SheetItem::Text(text.to_string().into())]).unwrap_or_default()
            }
            // The whole commentary, as the relayed text's (`agents-air-codex`).
            ZoneSheet::Commentary { entry } => {
                model.commentary_text(*entry).map(|text| vec![SheetItem::Text(text.to_string().into())]).unwrap_or_default()
            }
            // One item per part, so a growing output measures one again.
            ZoneSheet::Tool { entry } => match model.tool_sheet(*entry) {
                Some(mut sheet) => {
                    let parts = std::mem::take(&mut sheet.parts);
                    head = Some(sheet);
                    parts.into_iter().map(SheetItem::Part).collect()
                }
                None => Vec::new(),
            },
            // The summary, one item, in the sheet's scroller.
            ZoneSheet::Compaction { entry } => model
                .compaction_summary(*entry)
                .map(|summary| vec![SheetItem::Text(summary.to_string().into())])
                .unwrap_or_default(),
            // A task's own sheet (`agents-air-background-work`, decision
            // 10): a labelled line each for its kind, state, description,
            // summary and output file.
            ZoneSheet::Task { id } => model
                .task_sheet(id)
                .map(|sheet| {
                    sheet.rows.into_iter().map(|(label, text)| SheetItem::Text(format!("{label}: {text}").into())).collect()
                })
                .unwrap_or_default(),
            // The whole message, one selectable text (OpenSpec change
            // `agents-user-bubble-one-part`, decision 6).
            // The list's own shared string: nothing is copied here.
            ZoneSheet::Message { entry } => {
                model.sheet_message(model.shown_which(), *entry).map(|text| vec![SheetItem::Message(*entry, text)]).unwrap_or_default()
            }
            ZoneSheet::Attachment { .. } | ZoneSheet::Image { .. } | ZoneSheet::Closed => Vec::new(),
        };
        self.sheet_head = head;
        let mut changed = true;
        if sheet != self.sheet_for {
            self.sheet_for = sheet;
            self.sheet_description = message_description(&items);
            self.sheet_items = items;
            let count = self.sheet_items.len();
            // A sheet opens at the top of what it shows, a running call's
            // output growing below (OpenSpec change `agents-tool-steps`,
            // decision 8).
            self.sheet_scroller.update(cx, |scroller, cx| scroller.reset_at_start(count, cx));
        } else if items != self.sheet_items {
            let from = self.sheet_items.iter().zip(&items).take_while(|(old, new)| old == new).count();
            let (old, new) = (self.sheet_items.len(), items.len());
            self.sheet_description = message_description(&items);
            self.sheet_items = items;
            self.sheet_scroller.update(cx, |scroller, cx| scroller.splice(from..old, new - from, cx));
        } else {
            changed = false;
        }
        // What the sheet shows changed, or the open attachment's text did:
        // its code is highlighted (`view/highlights.rs`).
        if changed || self.attachment_changed(cx) {
            self.highlight_sheet(cx);
        }
    }

    /// A press on a tool call's line, the `Show all` of a pending
    /// permission's detail (decision 5) or a relayed text's line (G18):
    /// `sheet` in place of whichever showed, focus going into it and back,
    /// on closing, to what had it.
    fn open_sheet(&mut self, sheet: ZoneSheet, window: &mut Window, cx: &mut Context<Self>) {
        self.note_return(window, cx);
        self.agent.update(cx, |agent, cx| agent.open_sheet(sheet.clone(), cx));
        if self.agent.read(cx).model().sheet() == sheet {
            window.focus(&self.sheet_panel, cx);
        }
        cx.notify();
    }

    /// `Show whole message` pressed: user message `entry` opens whole in
    /// the zone's sheet (OpenSpec change `agents-user-bubble-one-part`,
    /// decision 6), focus going back to its button on closing.
    fn show_message(&mut self, entry: EntryId, window: &mut Window, cx: &mut Context<Self>) {
        // Timed to the end of the first frame that draws it (`render`), for
        // the perf case `agent-user-paste`.
        self.sheet_opening = Some((entry, Instant::now()));
        self.open_sheet(ZoneSheet::Message { entry }, window, cx);
        if let Some((_, handle)) = self.messages.iter().find(|(own, _)| *own == entry) {
            self.sheet_return = Some(handle.clone());
        }
    }

    /// Keeps what has focus, to give it back when the sheet closes, unless
    /// focus is in the sheet already (one sheet replacing another).
    fn note_return(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.sheet_panel.is_focused(window) && !self.sheet_close.is_focused(window) {
            self.sheet_return = window.focused(cx);
        }
    }

    /// Previous or Next Tool Call ([`model::Direction`]): the call it names
    /// in the zone's sheet, focus going into it.
    fn step_tool_call(&mut self, direction: model::Direction, window: &mut Window, cx: &mut Context<Self>) {
        self.note_return(window, cx);
        if self.agent.update(cx, |agent, cx| agent.step_tool_sheet(direction, cx)) {
            window.focus(&self.sheet_panel, cx);
        }
        cx.notify();
    }

    fn previous_tool_call(&mut self, _: &AgentPreviousToolCall, window: &mut Window, cx: &mut Context<Self>) {
        self.step_tool_call(model::Direction::Previous, window, cx);
    }

    fn next_tool_call(&mut self, _: &AgentNextToolCall, window: &mut Window, cx: &mut Context<Self>) {
        self.step_tool_call(model::Direction::Next, window, cx);
    }

    /// A press on an attachment's row (gap G15): the row opens in the
    /// zone's sheet, closing what it showed, focus going into the sheet; a
    /// press on the open row closes it, focus staying on the row.
    fn press_attached(&mut self, entry: EntryId, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.sheet_return = None;
        self.row_from = Some((entry, index));
        self.agent.update(cx, |agent, cx| agent.press_row(entry, index, cx));
        if self.agent.read(cx).model().open_row() == Some((entry, index)) {
            window.focus(&self.sheet_panel, cx);
        } else {
            window.focus(&self.row_focus, cx);
        }
        cx.notify();
    }

    /// A press on the chip of a placed attachment in a message's text
    /// (`agents-prompt-paste-attachment`, decision 7): the attachment opens
    /// as a listed one does, but the chip is no keyboard stop, so closing
    /// it takes focus home.
    fn press_chip(&mut self, entry: EntryId, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.sheet_return = None;
        self.row_from = None;
        self.agent.update(cx, |agent, cx| agent.press_row(entry, index, cx));
        if self.agent.read(cx).model().open_row() == Some((entry, index)) {
            window.focus(&self.sheet_panel, cx);
        }
        cx.notify();
    }

    /// Escape, the close button or a press outside the sheet: an
    /// attachment's closes, focus going back to its row; a tool call's or a
    /// relayed text's closes, focus going back to what had it when it opened (else the
    /// prompt).
    fn close_sheet(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let sheet = self.agent.read(cx).model().sheet();
        if let Some((entry, index)) = self.agent.read(cx).model().open_row() {
            self.agent.update(cx, |agent, cx| agent.press_row(entry, index, cx));
            // A chip's has no row to go back to.
            let back = if self.row_from.is_some() { self.row_focus.clone() } else { self.home_focus(cx) };
            window.focus(&back, cx);
        } else if matches!(
            sheet,
            ZoneSheet::Relayed { .. }
                | ZoneSheet::Commentary { .. }
                | ZoneSheet::Tool { .. }
                | ZoneSheet::Compaction { .. }
                | ZoneSheet::Message { .. }
                | ZoneSheet::Task { .. }
        ) {
            self.agent.update(cx, |agent, cx| agent.close_sheet(cx));
            let back = self.sheet_return.take().unwrap_or_else(|| self.home_focus(cx));
            window.focus(&back, cx);
        }
        window.prevent_default();
        cx.notify();
    }

    /// The zone's sheet, while it is open.
    fn sheet(&self, cx: &mut Context<Self>) -> Option<Sheet> {
        let code_font = Settings::get(cx).font().family;
        let view = cx.weak_entity();
        let model = self.agent.read(cx).model();
        let sheet = if let ZoneSheet::Relayed { .. } = model.sheet() {
            Sheet::new("agent-sheet", RELAYED_TITLE).scrolls_itself().child(self.sheet_scroller.clone())
        } else if let ZoneSheet::Compaction { .. } = model.sheet() {
            Sheet::new("agent-sheet", COMPACTION_TITLE).scrolls_itself().child(self.sheet_scroller.clone())
        } else if let ZoneSheet::Commentary { .. } = model.sheet() {
            Sheet::new("agent-sheet", COMMENTARY_TITLE).scrolls_itself().child(self.sheet_scroller.clone())
        } else if let Some((_, _, attachment, state)) = model.open_attachment() {
            let (name, description) = match attachment {
                Attachment::Image { name, kind, bytes, .. } => (name.clone(), format!("{kind} \u{b7} {}", model::size(*bytes))),
                Attachment::Text { name, bytes, .. } => (name.clone(), model::size(*bytes)),
                Attachment::Link { name, path, .. } => (name.clone(), path.clone()),
            };
            let picture = match state {
                AttachedState::Image(bytes) => self.pictures.get(bytes),
                AttachedState::Closed
                | AttachedState::Loading { .. }
                | AttachedState::Text { .. }
                | AttachedState::Gone(_)
                | AttachedState::Undrawable => None,
            };
            let lights = match (attachment, state) {
                (Attachment::Text { id, .. }, AttachedState::Text { text, .. }) => self.attachment_lights(*id, text),
                (Attachment::Text { .. } | Attachment::Image { .. } | Attachment::Link { .. }, _) => None,
            };
            Sheet::new("agent-sheet", name.clone())
                .description(description)
                .children(attached_sheet_content(&name, state, picture, &code_font, lights))
        } else if let ZoneSheet::Tool { .. } = model.sheet() {
            // The head `sync_sheet` kept: the call's title, in the code
            // family for a command, and its summary or kind.
            let head = self.sheet_head.as_ref()?;
            Sheet::new("agent-sheet", head.title.clone())
                .when(head.command, |sheet| sheet.title_font(code_font.clone()))
                .when_some(head.description.clone(), Sheet::description)
                .scrolls_itself()
                .child(self.sheet_scroller.clone())
        } else if let ZoneSheet::Message { .. } = model.sheet() {
            // The whole message in the sheet's scroller, its size as the
            // description `sync_sheet` kept (OpenSpec change
            // `agents-user-bubble-one-part`).
            Sheet::new("agent-sheet", MESSAGE_TITLE)
                .when_some(self.sheet_description.clone(), Sheet::description)
                .scrolls_itself()
                .child(self.sheet_scroller.clone())
        } else if let ZoneSheet::Task { id } = model.sheet() {
            // Its name as the title, its lines in the sheet's scroller.
            let head = model.task_sheet(&id)?;
            Sheet::new("agent-sheet", head.title).scrolls_itself().child(self.sheet_scroller.clone())
        } else {
            return None;
        };
        // The reference's footer, holding the task's Stop while the agent
        // can stop it (decision 10).
        let stop = self.sheet_stop_task(cx).map(|_| {
            let view = view.clone();
            SheetFooter::new().child(
                Button::new("agent-sheet-stop", STOP_TASK)
                    .variant(ButtonVariant::Outline)
                    .size(ButtonSize::Sm)
                    .focus(&self.sheet_stop)
                    .on_click(move |_, _, cx| {
                        view.update(cx, |view, cx| view.stop_sheet_task(cx)).ok();
                    })
                    .hit_target(hit_name(AgentStop::SheetStop)),
            )
        });
        // A user message's footer holds its Copy, which writes the whole
        // message.
        let copy = match model.sheet() {
            // The text is read in the click, not here: drawing copies
            // nothing of a pasted megabyte (`process R14`).
            ZoneSheet::Message { entry } => {
                let view = view.clone();
                Some(
                    SheetFooter::new().child(
                        Button::new("agent-sheet-copy", COPY_MESSAGE)
                            .variant(ButtonVariant::Outline)
                            .size(ButtonSize::Sm)
                            .focus(&self.sheet_copy)
                            .on_click(move |_, _, cx| {
                                let Some(this) = view.upgrade() else { return };
                                let agent = this.read(cx).agent.clone();
                                let model = agent.read(cx).model();
                                let text = model.sheet_message(model.shown_which(), entry);
                                if let Some(text) = text {
                                    cx.write_to_clipboard(ClipboardItem::new_string(text.to_string()));
                                }
                                this.update(cx, |_, cx| cx.notify());
                            })
                            .hit_target(hit_name(AgentStop::SheetCopy)),
                    ),
                )
            }
            ZoneSheet::Relayed { .. }
            | ZoneSheet::Commentary { .. }
            | ZoneSheet::Compaction { .. }
            | ZoneSheet::Tool { .. }
            | ZoneSheet::Task { .. }
            | ZoneSheet::Attachment { .. }
            | ZoneSheet::Image { .. }
            | ZoneSheet::Closed => None,
        };
        Some(
            sheet
                .when_some(stop.or(copy), Sheet::footer)
                .focus(&self.sheet_panel)
                .close_focus(&self.sheet_close)
                .close_hit_target(hit_name(AgentStop::SheetClose))
                .on_close(move |window, cx| {
                    view.update(cx, |view, cx| view.close_sheet(window, cx)).ok();
                }),
        )
    }

    /// The login row's stops (G1): the questionnaire's group while a
    /// method is usable, then `Log in` once one is chosen; Cancel login
    /// while a login runs.
    fn login_stops(&self) -> Vec<FocusHandle> {
        match &self.login {
            LoginRow::None => Vec::new(),
            LoginRow::Choose { methods, .. } => {
                let mut stops = Vec::new();
                if methods.iter().any(|method| method.offer.usable()) {
                    stops.push(self.login_group.clone());
                }
                if self.login_choice.is_some() {
                    stops.push(self.login_submit.clone());
                }
                stops
            }
            LoginRow::Running { .. } => vec![self.cancel_login.clone()],
        }
    }

    /// The questionnaire's group and `Log in` handles.
    #[cfg(test)]
    pub fn login_handles(&self) -> (FocusHandle, FocusHandle) {
        (self.login_group.clone(), self.login_submit.clone())
    }

    /// The questionnaire's chosen method.
    #[cfg(test)]
    pub fn login_choice(&self) -> Option<&SharedString> {
        self.login_choice.as_ref()
    }

    /// Cancel login's handle.
    #[cfg(test)]
    pub fn cancel_login_handle(&self) -> &FocusHandle {
        &self.cancel_login
    }

    pub fn scroller(&self) -> &Entity<MessageScroller> {
        &self.scroller
    }

    /// The shown subagent's conversation's scroller, for the tests.
    #[cfg(test)]
    pub fn subagent_scroller(&self) -> &Entity<MessageScroller> {
        &self.subagent_scroller
    }

    /// The scroller of the conversation shown, which the page keys move.
    fn shown_scroller(&self, cx: &App) -> &Entity<MessageScroller> {
        match self.agent.read(cx).model().shown_which() {
            Which::Main => &self.scroller,
            Which::Subagent => &self.subagent_scroller,
        }
    }

    /// Where focus goes in the zone: the prompt input, or, while a
    /// subagent shows, its conversation (decision 13).
    fn home_focus(&self, cx: &App) -> FocusHandle {
        match self.agent.read(cx).model().shown_which() {
            Which::Main => self.prompt.read(cx).focus_handle(cx),
            Which::Subagent => self.conversation_focus.clone(),
        }
    }

    /// The open sheet's panel's handle: focus in the sheet is in it.
    pub fn sheet_focus(&self) -> &FocusHandle {
        &self.sheet_panel
    }

    /// The line's conversation menu, for the tests.
    #[cfg(test)]
    pub fn conversation_menu(&self) -> &Entity<DropdownMenu> {
        &self.conversation_menu
    }

    /// The line's tasks menu, for the tests.
    #[cfg(test)]
    pub fn tasks_menu(&self) -> &Entity<DropdownMenu> {
        &self.tasks_menu
    }

    /// The line's conversation button's handle, for the tests.
    #[cfg(test)]
    pub fn conversation_button(&self) -> &FocusHandle {
        &self.conversation_button
    }

    /// The line's tasks button's handle, for the tests.
    #[cfg(test)]
    pub fn tasks_button(&self) -> &FocusHandle {
        &self.tasks_button
    }

    /// The focus handle of subagent `thread`'s request `entry`'s button
    /// `option`, while it is pending, for the tests.
    #[cfg(test)]
    pub fn ask_handle(&self, thread: ThreadId, entry: EntryId, option: &str) -> Option<&FocusHandle> {
        self.asks.iter().find(|((t, e, o), _)| *t == thread && *e == entry && o == option).map(|(_, handle)| handle)
    }

    /// The task Stop's handle in the sheet's footer, for the tests.
    #[cfg(test)]
    pub fn sheet_stop_handle(&self) -> &FocusHandle {
        &self.sheet_stop
    }

    /// The shown subagent's conversation's handle, for the tests.
    #[cfg(test)]
    pub fn conversation_handle(&self) -> &FocusHandle {
        &self.conversation_focus
    }

    /// A row of the background-work menu chosen (decision 9): a
    /// conversation shows; a task opens its sheet, focus going into it.
    fn choose_background(&mut self, from: BackgroundMenu, key: &ItemKey, window: &mut Window, cx: &mut Context<Self>) {
        match BackgroundChoice::of_key(key) {
            Some(BackgroundChoice::Finished(finished)) => self.list_finished(from, finished, cx),
            Some(BackgroundChoice::Conversation(shown)) => self.show_conversation(shown, window, cx),
            Some(BackgroundChoice::Task(id)) => {
                self.note_return(window, cx);
                self.agent.update(cx, |agent, cx| agent.open_task(&id, cx));
                if self.sheet_open(cx) {
                    window.focus(&self.sheet_panel, cx);
                }
                cx.notify();
            }
            None => {}
        }
    }

    /// The last row of a menu `from` was chosen (`agents-menus-hide-finished`,
    /// decision 2): the open menu gets its entries again from the model with
    /// the finished rows listed or hidden, and the highlight stays on that
    /// row, now its other half. The menu is still open, with focus where it
    /// was.
    fn list_finished(&mut self, from: BackgroundMenu, finished: Finished, cx: &mut Context<Self>) {
        let model = self.agent.read(cx).model();
        let (dropdown, entries) = match from {
            BackgroundMenu::Conversation => (&self.conversation_menu, model.conversation_menu(finished)),
            BackgroundMenu::Tasks => (&self.tasks_menu, model.tasks_menu(finished)),
        };
        let Some(open) = dropdown.read(cx).menu().cloned() else {
            return;
        };
        let toggle = model::finished_key(&entries);
        open.update(cx, |menu, cx| menu.replace_entries(entries, toggle.as_ref(), cx));
    }

    /// Shows `shown`, from a subagent's line, a crumb or the menu; focus
    /// follows ([`AgentView::follow_shown`]).
    fn show_conversation(&mut self, shown: Shown, window: &mut Window, cx: &mut Context<Self>) {
        self.agent.update(cx, |agent, cx| agent.show(shown, cx));
        self.follow_shown(window, cx);
    }

    /// The conversation shown changed: the subagent's scroller opens at its
    /// end, and focus moves from the prompt input to the conversation, or
    /// back, when it was in the zone's place that went.
    fn follow_shown(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let which = self.agent.read(cx).model().shown_which();
        if which == self.shown_which {
            return;
        }
        self.shown_which = which;
        let (from, to) = match which {
            Which::Main => (self.conversation_focus.clone(), self.prompt.read(cx).focus_handle(cx)),
            Which::Subagent => (self.prompt.read(cx).focus_handle(cx), self.conversation_focus.clone()),
        };
        let focused = window.focused(cx);
        if focused.is_none() || focused.as_ref() == Some(&from) || from.contains_focused(window, cx) {
            window.focus(&to, cx);
        }
        // Its scroller has nothing to say: its view is where it was.
        self.look_at_pictures(which, Looked::Again, cx);
        cx.notify();
    }

    /// The task the open sheet's footer can stop: a task's own sheet's, or
    /// the backgrounded call's whose sheet shows (decision 10).
    fn sheet_stop_task(&self, cx: &App) -> Option<String> {
        let model = self.agent.read(cx).model();
        match model.sheet() {
            ZoneSheet::Task { id } => model.task_sheet(&id).filter(|sheet| sheet.stop).map(|_| id),
            ZoneSheet::Tool { entry } => model.call_task(entry),
            ZoneSheet::Relayed { .. }
            | ZoneSheet::Commentary { .. }
            | ZoneSheet::Compaction { .. }
            | ZoneSheet::Message { .. }
            | ZoneSheet::Attachment { .. }
            | ZoneSheet::Image { .. }
            | ZoneSheet::Closed => None,
        }
    }

    /// The sheet's Stop pressed: the agent is asked to stop its task; the
    /// button goes once the task's new state comes.
    fn stop_sheet_task(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.sheet_stop_task(cx) {
            self.agent.update(cx, |agent, cx| agent.stop_task(&id, cx));
        }
    }

    /// Takes the tab's profile's theme (the notices' red and the held
    /// row's warning colour, the ANSI red and yellow, as there are no
    /// warning tokens) and font size (`None`: the terminal size in effect),
    /// as the config now has them or the settings dialog previews them.
    /// Everything else the zone draws, its root's background and text
    /// included, takes the theme scope's tokens it is drawn in: the
    /// theme's zone tokens, which `ZoneTreeView` keeps and wraps the zone
    /// in.
    pub fn set_profile(&mut self, theme: Theme, font_size_override: Option<f32>, cx: &mut Context<Self>) {
        let held = theme.ansi[3].hsla();
        self.prompt.update(cx, |prompt, cx| prompt.set_held_color(held, cx));
        self.theme = theme;
        self.font_size_override = font_size_override;
        // A theme changes colours only; a size may change the heights.
        self.remeasure_if_changed(cx);
        cx.notify();
    }

    /// Measures every item again, keeping the view's place, when what they
    /// measure at changed; otherwise nothing (decision 3).
    fn remeasure_if_changed(&mut self, cx: &mut Context<Self>) {
        let measure = measure_of(self.font_size_override, cx);
        if measure != self.measure {
            self.measure = measure;
            self.scroller.update(cx, |scroller, cx| scroller.remeasure_all(cx));
        }
    }

    /// The size the conversation and the prompt are drawn at: the
    /// profile's font size, else the terminal size in effect (zoom
    /// included).
    pub fn font_size(&self, cx: &App) -> Pixels {
        Settings::get(cx).font_size(self.font_size_override)
    }

    fn on_update(&mut self, update: &AgentUpdate, cx: &mut Context<Self>) {
        match update {
            AgentUpdate::Splices(splices) => {
                self.scroller.update(cx, |scroller, cx| {
                    for splice in splices {
                        scroller.splice(splice.range.clone(), splice.count, cx);
                    }
                });
                self.highlight_splices(Which::Main, splices, cx);
                self.look_at_pictures(Which::Main, Looked::Again, cx);
            }
            AgentUpdate::SubagentSplices { epoch, splices } => {
                // A list started over since: these splices are of one gone.
                if *epoch < self.subagent_epoch {
                    return;
                }
                self.follow_subagent_epoch(*epoch, cx);
                self.subagent_scroller.update(cx, |scroller, cx| {
                    for splice in splices {
                        scroller.splice(splice.range.clone(), splice.count, cx);
                    }
                });
                self.highlight_splices(Which::Subagent, splices, cx);
                self.look_at_pictures(Which::Subagent, Looked::Again, cx);
            }
            AgentUpdate::ClearDraft => self.prompt.update(cx, |prompt, cx| prompt.set_text("", cx)),
            AgentUpdate::PromptTaken => self.prompt.update(cx, |prompt, cx| prompt.take_handed(cx)),
            AgentUpdate::SetDraft(text) => self.prompt.update(cx, |prompt, cx| prompt.put_back(text, cx)),
            AgentUpdate::SetDraftAt(text, cursor) => {
                self.prompt.update(cx, |prompt, cx| prompt.set_text_at(text, *cursor, cx));
            }
            AgentUpdate::TakeTokens(ids) => {
                let area = self.prompt.read(cx).area().clone();
                area.update(cx, |area, cx| {
                    for id in ids {
                        area.remove_token(*id, cx);
                    }
                });
            }
        }
    }

    fn on_prompt(&mut self, event: &PromptInputEvent, cx: &mut Context<Self>) {
        match event {
            PromptInputEvent::Submit(_) => self.send(cx),
            PromptInputEvent::Stop => self.stop(cx),
            PromptInputEvent::RemoveQueued => self.agent.update(cx, |agent, cx| agent.unqueue(cx)),
            PromptInputEvent::ResendQueued => self.agent.update(cx, |agent, cx| agent.resend(cx)),
            PromptInputEvent::SendNow => self.agent.update(cx, |agent, cx| agent.send_now(cx)),
            PromptInputEvent::SuggestionKey(key) => {
                let key = completion_key_of(*key);
                self.agent.update(cx, |agent, cx| agent.completion(Some(key), None, cx));
            }
            PromptInputEvent::SuggestionPressed(label) => {
                let label = label.to_string();
                self.agent.update(cx, |agent, cx| agent.completion(None, Some(&label), cx));
            }
            PromptInputEvent::Footer(id) => {
                let id = id.to_string();
                self.agent.update(cx, |agent, cx| agent.footer_pressed(&id, cx));
            }
            PromptInputEvent::FooterChoice { item, choice } if item.as_ref() == REMOTE_ITEM => {
                if let Some(act) = RemoteAct::keyed(choice) {
                    self.agent.update(cx, |agent, cx| agent.remote_act(act, cx));
                }
            }
            PromptInputEvent::FooterChoice { item, choice } if item.as_ref() == RULES_ITEM => {
                if let Some(act) = RulesAct::keyed(choice) {
                    self.agent.update(cx, |agent, cx| agent.rules_act(act, cx));
                }
            }
            PromptInputEvent::FooterChoice { item, choice } => {
                let (item, choice) = (item.to_string(), choice.to_string());
                self.agent.update(cx, |agent, cx| agent.footer_chose(&item, &choice, cx));
            }
            PromptInputEvent::RemoveAttachment(key) => {
                if let Some(key) = draft_key_of(key) {
                    self.agent.update(cx, |agent, cx| agent.remove_attachment(key, cx));
                }
            }
            PromptInputEvent::Add(key) => match key.as_ref() {
                ATTACH_FILE => self.agent.update(cx, |agent, cx| agent.ask_attach_file(cx)),
                PASTE_IMAGE => self.paste_image_now(cx),
                _ => {}
            },
            PromptInputEvent::Action(key) => {
                let choice = [ZoneChoice::Continue, ZoneChoice::Conversations, ZoneChoice::New]
                    .into_iter()
                    .find(|choice| choice.word() == key.as_ref());
                self.agent.update(cx, |agent, cx| match choice {
                    Some(ZoneChoice::Continue) => agent.continue_conversation(cx),
                    Some(ZoneChoice::Conversations) => agent.ask_conversations(cx),
                    Some(ZoneChoice::New) => agent.new_conversation(cx),
                    None => {}
                });
            }
            // One selection per zone (OpenSpec change `agents-chat-selection`,
            // decision 7): one made in the prompt clears the conversation's.
            PromptInputEvent::Selected => self.clear_selection(cx),
        }
    }

    /// The agent changed: the prompt input and the permission stops follow
    /// the model, and a stop that had focus and went away hands it back to
    /// the prompt.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let before = self.stops(cx);
        let epoch = self.agent.read(cx).model().subagent_epoch();
        self.follow_subagent_epoch(epoch, cx);
        self.refresh(cx);
        self.sync_questions(window, cx);
        self.sync_sheet(cx);
        self.follow_earlier(cx);
        // The working row came or went.
        self.refresh_motion(cx);
        let after = self.stops(cx);
        let focused = window.focused(cx);
        // A sheet that closed on its own (its entry left the zone): focus
        // goes back to what had it before it opened, while that is still a
        // stop, else to the prompt.
        let in_sheet =
            self.sheet_panel.is_focused(window) || self.sheet_close.is_focused(window) || self.sheet_stop.is_focused(window);
        if in_sheet && !self.sheet_open(cx) {
            let back = self.sheet_return.take().filter(|back| after.contains(back)).unwrap_or_else(|| self.home_focus(cx));
            window.focus(&back, cx);
        } else if self.sheet_stop.is_focused(window) && !after.contains(&self.sheet_stop) {
            // The sheet's Stop went with its task's end, or the agent's
            // word that it can't stop it, while the sheet stays: `before`
            // can't tell, since the model had already changed, so focus
            // stays in the sheet, on its close.
            window.focus(&self.sheet_close, cx);
        } else if focused.as_ref().is_some_and(|focused| before.contains(focused) && !after.contains(focused)) {
            let home = self.home_focus(cx);
            window.focus(&home, cx);
        }
        // The image view closed on its own (its image left, or a request
        // came): focus goes back.
        self.picture_closed(window, cx);
        self.follow_shown(window, cx);
        // A drag whose entry left lets the scroller follow again.
        self.follow_drag(cx);
        cx.notify();
    }

    /// The model started the shown subagent's list over (`epoch`, newer
    /// than the view's): its scroller starts over empty, at its end, the
    /// list's splices to come filling it.
    fn follow_subagent_epoch(&mut self, epoch: u64, cx: &mut Context<Self>) {
        if epoch <= self.subagent_epoch {
            return;
        }
        self.subagent_epoch = epoch;
        self.subagent_scroller.update(cx, |scroller, cx| scroller.reset(0, cx));
        // Its code is of a list that is gone, and what is in view may be
        // another conversation's now.
        self.in_view.set(Which::Subagent, 0..0);
        self.highlight_shown(cx);
    }

    /// Builds the picture of `bytes` on a background task (`process R13`),
    /// then draws it where it is still wanted. Bytes that aren't an image
    /// GPUI knows stay without one, their icon shown.
    fn build_picture(&mut self, bytes: model::Bytes, cx: &mut Context<Self>) {
        let Some(kind) = crate::agent::transcript::image_type(&bytes.0) else { return };
        let source = bytes.0.clone();
        let build = cx
            .background_executor()
            .spawn(async move { Arc::new(gpui::Image::from_bytes(image_format(kind), source.to_vec())) });
        cx.spawn(async move |this, cx| {
            let picture = build.await;
            this.update(cx, |view, cx| {
                if view.pictures.built(&bytes, picture) {
                    view.refresh(cx);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Keeps one timer for the limit's next change (decision 5), replaced
    /// only when that moment moves: it refreshes the zone, which reads the
    /// clock again. None while no limit shows. Not the motion clock, which
    /// would step a label that changes once a minute at most ten times a
    /// second.
    fn time_limit(&mut self, next: Option<EpochSeconds>, clock: Duration, cx: &mut Context<Self>) {
        let Some(next) = next else {
            self.limit_timer = None;
            return;
        };
        if self.limit_timer.as_ref().is_some_and(|(at, _)| *at == next) {
            return;
        }
        let wait = limit_wait(next, clock);
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = this.update(cx, |this, cx| {
                this.limit_timer = None;
                this.refresh(cx);
                cx.notify();
            });
        });
        self.limit_timer = Some((next, task));
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let agent = self.agent.read(cx);
        // The limits' resets are wall time: the clock is read here, once,
        // and the model's note, the Context card and a refused turn's held
        // row take it (`fcis R2`).
        let clock = wall_clock();
        let now = EpochSeconds(clock.as_secs());
        let state = prompt_state(agent.model(), &agent.offer(cx), now);
        // While a question holds prompts, the placeholder says a message
        // waits (OpenSpec change `agents-form-elicitation`, decision 10).
        let placeholder = agent.model().prompt_placeholder();
        let choosing = agent.model().is_choosing();
        let login = agent.model().login_row();
        let choice = model::kept_login_choice(self.login_choice.as_ref(), &login);
        // A stop that goes takes its handle with it, as a method's button
        // did, so focus left on it is let go (`sync` hands it back).
        if self.login_choice.is_some() && choice.is_none() {
            self.login_submit = cx.focus_handle();
        }
        if matches!(self.login, LoginRow::Choose { .. }) && !matches!(login, LoginRow::Choose { .. }) {
            self.login_group = cx.focus_handle();
        }
        self.login_choice = choice;
        self.login = login;
        let suggestions = agent.model().completion().map(suggestions_of);
        // The predicted prompt, ghost text in the empty input
        // (`agents-prompt-ghost-text-send-now`): the input draws one line
        // of it, and Tab fills it whole.
        let ghost = agent.model().suggestion().map(|text| SharedString::from(text.to_string()));
        let mut footer = footer_of(&agent.model().option_items());
        footer.extend(pending_footer(agent.model().pending_options()));
        footer.extend(agent.model().remote_view().as_ref().map(remote_item));
        footer.extend(agent.model().rules_view().as_ref().map(rules_item));
        let next_change = agent.model().limits_note(now).and_then(|view| view.next_change);
        let context = agent.model().context(now).map(context_values_of);
        let crumb_root = crumb_root_of(agent, cx);
        // The git row's parts, worked out when the model changes so drawing
        // it builds nothing (`agents-git-status`, decision 7).
        // Its stop goes with the row; the handle stays, with its focus
        // listener, and `sync` moves focus left on it to the zone's home.
        self.git_view = agent.model().git().view();
        let wanted = agent.model().drawn_images();
        let pictures = &self.pictures;
        let attachments = attachment_items(agent.model().attachments(), |bytes| pictures.get(bytes));
        for bytes in self.pictures.keep(&wanted) {
            self.build_picture(bytes, cx);
        }
        self.crumb_root = crumb_root;
        self.prompt.update(cx, |prompt, cx| {
            if prompt.area().read(cx).placeholder().as_ref() != placeholder {
                prompt.set_placeholder(placeholder, cx);
            }
            prompt.set_status(state.status, cx);
            prompt.set_queued(state.queued, cx);
            prompt.set_attachments(attachments, cx);
            prompt.set_reason(state.reason, cx);
            prompt.set_reason_warning(state.warning, cx);
            prompt.set_actions(prompt_actions(&state.actions), cx);
            // G16: a choosing agent's reason and buttons are the empty
            // state's, in the conversation's place.
            prompt.set_actions_shown(!choosing, cx);
            prompt.set_suggestions(suggestions, cx);
            prompt.set_ghost(ghost, cx);
            prompt.set_footer(footer, cx);
            prompt.set_context(context, cx);
        });
        self.time_limit(next_change, clock, cx);
        // The newest failure's buttons, each handle kept by its key while
        // its stop stays.
        let model = self.agent.read(cx).model();
        let failures = model.failure_stops();
        if !failures.iter().eq(self.failures.iter().map(|(key, _)| key)) {
            let mut kept = std::mem::take(&mut self.failures);
            for key in failures {
                let handle = match kept.iter().position(|(own, _)| *own == key) {
                    Some(at) => kept.swap_remove(at).1,
                    None => cx.focus_handle(),
                };
                self.failures.push((key, handle));
            }
        }
        // The trimmed messages' buttons, the same way.
        let trimmed = self.agent.read(cx).model().trimmed_messages();
        if !trimmed.iter().eq(self.messages.iter().map(|(entry, _)| entry)) {
            let mut kept = std::mem::take(&mut self.messages);
            for entry in trimmed {
                let handle = match kept.iter().position(|(own, _)| *own == entry) {
                    Some(at) => kept.swap_remove(at).1,
                    None => cx.focus_handle(),
                };
                self.messages.push((entry, handle));
            }
        }
        self.refresh_background(cx);
        self.refresh_inputs(cx);
        let agent = self.agent.read(cx);
        // The conversation shown's: a subagent's requests are answered in
        // its conversation (decision 13).
        let pending = agent.model().shown_permission_buttons();
        // The set (16 requests at most) as the handles were built from:
        // kept while it is the same, as while a message streams.
        let keys = pending.iter().flat_map(|(entry, options)| options.iter().map(move |option| (*entry, option)));
        if keys.eq(self.permissions.iter().map(|((entry, option), _)| (*entry, option))) {
            return;
        }
        #[cfg(test)]
        {
            self.permission_rebuilds += 1;
        }
        let mut kept = std::mem::take(&mut self.permissions);
        for (entry, options) in pending {
            for option in options {
                let key = (entry, option);
                let handle = match kept.iter().position(|(own, _)| *own == key) {
                    Some(at) => kept.swap_remove(at).1,
                    None => cx.focus_handle(),
                };
                self.permissions.push((key, handle));
            }
        }
    }

    /// The stops of the pending requests the conversation shown draws, its
    /// own, then its subagents': each request's boxes that scroll, as they
    /// are drawn, then its buttons.
    fn permission_stops(&self) -> Vec<FocusHandle> {
        let own = self.permissions.iter().map(|((entry, _), handle)| (None, *entry, handle));
        let asks = self.asks.iter().map(|((thread, entry, _), handle)| (Some(*thread), *entry, handle));
        let mut stops = Vec::new();
        let mut before = None;
        for (asker, entry, handle) in own.chain(asks) {
            if before.replace((asker, entry)) != Some((asker, entry)) {
                let boxes = self.input_boxes(asker, entry).into_iter().filter(|input| input.area.scrolls());
                stops.extend(boxes.map(|input| input.area.focus_handle().clone()));
            }
            stops.push(handle.clone());
        }
        stops
    }

    /// Keeps a request's boxes while the conversation shown draws it.
    fn refresh_inputs(&mut self, cx: &App) {
        let model = self.agent.read(cx).model();
        let drawn_in = model.shown();
        let blocks = model.blocks_of(model.shown_which());
        let own = model.shown_pending_permissions().into_iter().filter_map(|(entry, _)| {
            let block = blocks.get(model.permission_block(entry)?)?;
            Some((None, entry, &block.body))
        });
        let asks = model.ask_rows().iter().map(|row| (Some(row.thread), row.entry, &row.block.body));
        let mut keys = Vec::new();
        for (asker, entry, body) in own.chain(asks) {
            let BlockBody::Permission { detail, .. } = body else { continue };
            for shown in detail.iter() {
                if let DetailPart::Input { of, .. } = shown.part {
                    keys.push(InputKey { drawn_in, asker, entry, of });
                }
            }
        }
        if keys.iter().eq(self.inputs.iter().map(|(key, _)| key)) {
            return;
        }
        let mut kept = std::mem::take(&mut self.inputs);
        for key in keys {
            let area = match kept.iter().position(|(own, _)| *own == key) {
                Some(at) => kept.swap_remove(at).1,
                None => ScrollAreaState::new(cx),
            };
            self.inputs.push((key, area));
        }
    }

    /// Whether a press at `at` lands on a request it was hardly meant for,
    /// and so does nothing at all. Under a sheet no request is pressed.
    pub fn holds_back_press(&self, at: gpui::Point<Pixels>, cx: &App) -> bool {
        !self.sheet_open(cx) && self.request_guard.holds_back(at, cx)
    }

    /// The end of a frame for the guard: the requests pending in the
    /// conversation shown, its own and its subagents'.
    fn end_guarded_frame(&self, cx: &App) -> gpui::Canvas<()> {
        let drawn_in = self.agent.read(cx).model().shown();
        let own = self.permissions.iter().map(|((entry, _), _)| (None, *entry));
        let asks = self.asks.iter().map(|((thread, entry, _), _)| (Some(*thread), *entry));
        let mut waiting: Vec<RequestKey> = own.chain(asks).map(|(asker, entry)| RequestKey { drawn_in, asker, entry }).collect();
        waiting.dedup();
        // A sheet or the image view over the zone covers the buttons.
        let covered = self.sheet_open(cx) || self.agent.read(cx).model().image().is_some();
        self.request_guard.end(waiting, self.shown_scroller(cx).read(cx).scrolls(), covered)
    }

    /// The boxes of the request of `asker`, or of the conversation shown
    /// itself, whose entry is `entry`.
    fn input_boxes(&self, asker: Option<ThreadId>, entry: EntryId) -> Vec<InputBox> {
        let own = self.inputs.iter().filter(|(key, _)| (key.asker, key.entry) == (asker, entry));
        own.map(|(key, area)| InputBox { of: key.of, area: area.clone(), stop: key.stop() }).collect()
    }

    /// The box `handle` is the stop of, if it is one's.
    fn input_of(&self, handle: &FocusHandle) -> Option<InputKey> {
        self.inputs.iter().find(|(_, area)| area.focus_handle() == handle).map(|(key, _)| *key)
    }

    /// The pending request whose button or box `handle` is, if it is one.
    fn permission_of(&self, handle: &FocusHandle) -> Option<EntryId> {
        let input = self.input_of(handle).filter(|key| key.asker.is_none()).map(|key| key.entry);
        input.or_else(|| self.permissions.iter().find(|(_, own)| own == handle).map(|((entry, _), _)| *entry))
    }

    /// Brings the block of the permission button or question control Tab
    /// just focused into view (a question's whole card, or its top when it
    /// is taller than the view); any other stop is in the prompt area,
    /// always shown.
    fn reveal_permission(&mut self, handle: &FocusHandle, cx: &mut Context<Self>) {
        if let Some(Some(item)) = self.request_item(handle, cx) {
            self.shown_scroller(cx).clone().update(cx, |scroller, cx| scroller.reveal(item, cx));
        }
    }

    /// Where the conversation shown draws the request whose button or
    /// control `handle` is: `Some(None)` for a request that is gone, `None`
    /// for a handle that is no request's.
    fn request_item(&self, handle: &FocusHandle, cx: &App) -> Option<Option<usize>> {
        let model = self.agent.read(cx).model();
        if let Some(entry) = self.permission_of(handle) {
            return Some(model.permission_block(entry));
        }
        if let Some((thread, entry)) = self.ask_of(handle) {
            return Some(model.ask_item(thread, entry));
        }
        self.question_of(handle, cx).map(|entry| model.question_block(entry))
    }

    /// The subagent's pending request whose button or box `handle` is, if it
    /// is one the main conversation draws.
    fn ask_of(&self, handle: &FocusHandle) -> Option<(ThreadId, EntryId)> {
        if let Some(InputKey { asker: Some(thread), entry, .. }) = self.input_of(handle) {
            return Some((thread, entry));
        }
        self.asks.iter().find(|(_, own)| own == handle).map(|((thread, entry, _), _)| (*thread, *entry))
    }

    /// A frame changed the items in view of conversation `which` to
    /// `in_view`: the code there is highlighted first, and the pictures there
    /// are read.
    fn view_moved(&mut self, which: Which, in_view: Range<usize>, cx: &mut Context<Self>) {
        self.in_view.set(which, in_view);
        self.highlight_view(cx);
        self.look_at_pictures(which, Looked::Moved, cx);
    }

    /// A frame changed the items in view to `in_view`: a focused permission
    /// button or question control whose block left the view gives focus to
    /// the prompt, as a stop that left the model does (`sync`). Nothing is
    /// answered, and a question's values are kept.
    fn give_back(&mut self, in_view: Range<usize>, window: &mut Window, cx: &mut Context<Self>) {
        self.view_moved(Which::Main, in_view.clone(), cx);
        let Some(focused) = window.focused(cx) else { return };
        let Some(item) = self.request_item(&focused, cx) else { return };
        if gives_back(item, &in_view) {
            let home = self.home_focus(cx);
            window.focus(&home, cx);
        }
    }

    /// The focus handle of permission request `entry`'s button `option`,
    /// while it is pending.
    #[cfg(test)]
    pub fn permission_handle(&self, entry: EntryId, option: &str) -> Option<&FocusHandle> {
        self.permissions.iter().find(|((own, id), _)| *own == entry && id == option).map(|(_, handle)| handle)
    }

    /// A failure alert's button (decision 7): Retry asks the server to send
    /// its prompt again; New conversation runs what the zone's own New
    /// conversation button runs.
    fn failure_action(&mut self, action: ShownAction, cx: &mut Context<Self>) {
        match action {
            ShownAction::Retry { prompt } => self.agent.update(cx, |agent, cx| agent.retry(prompt, cx)),
            ShownAction::NewConversation => self.agent.update(cx, |agent, cx| agent.new_conversation(cx)),
        }
    }

    /// The focus handle of the newest failure's button `action`, while it
    /// shows.
    #[cfg(test)]
    pub fn failure_handle(&self, action: ShownAction) -> Option<&FocusHandle> {
        self.failures.iter().find(|((_, own), _)| *own == action).map(|(_, handle)| handle)
    }

    /// The line's stops, in the line's order ([`model::line_stops`],
    /// `agents-git-in-breadcrumb`): the git badges while they show, the
    /// conversation button while it is a menu, the tasks button while there
    /// is one.
    fn line_stops(&self) -> Vec<FocusHandle> {
        model::line_stops(self.git_view.is_some(), self.conversation_menu_shown, self.tasks_shown)
            .into_iter()
            .filter_map(|part| match part {
                LinePart::Git => Some(self.git_focus.clone()),
                LinePart::Conversation => Some(self.conversation_button.clone()),
                LinePart::Tasks => Some(self.tasks_button.clone()),
                LinePart::Directory => None,
            })
            .collect()
    }

    /// The dock's one line (OpenSpec changes `agents-breadcrumb-menus`,
    /// decisions 1 and 3, and `agents-git-in-breadcrumb`): the breadcrumb's
    /// first segment holds the zone's directory and, after it, the git
    /// badges; then the conversation button (a menu while the session holds
    /// a subagent, with the destructive `waiting` badge while a request
    /// waits that the conversation shown doesn't show, gap G26) and the tasks
    /// button while the session has tasks. The parts and their order are
    /// [`model::line_segments`]'. It is one row at any width and font
    /// size: a prepaint canvas measures every part and [`fit_line`] gives up
    /// the git details, the directory and the words in the design's order;
    /// the two buttons never go. Its height is the row's, whether or not
    /// git has badges, so the conversation never moves when they arrive, and
    /// its right end is empty.
    fn line(&self, window: &Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        let model = self.agent.read(cx).model();
        let dock = model.dock_line();
        let git = self.git_view.clone();
        let git_count = git.as_ref().map_or(0, |view| view.badges.len());
        let kept = self.line_kept.borrow().clone().filter(|kept| kept.git == git_count);
        let fit = kept.as_ref().map(|kept| kept.fit.clone());
        let dir = self.crumb_root.clone();
        let dir_shown = fit.as_ref().map_or(DirFit::Full, |fit| fit.dir);
        let mut git_row = self.git_row(fit.as_ref(), window, cx);
        let directory = dir.is_some() && dir_shown != DirFit::Gone;
        let segments = model::line_segments(directory, git_row.is_some(), dock.tasks.is_some());
        let mut items = Vec::new();
        let mut after = None;
        let mut cap = None;
        let mut directory_at = None;
        let mut conversation_at = 0;
        for segment in &segments {
            let at = items.len();
            for part in segment {
                match part {
                    LinePart::Directory => {
                        if let Some((label, _)) = &dir {
                            directory_at = Some(at);
                            items.push(match dir_shown {
                                DirFit::Short => BreadcrumbItem::page(short_dir(label)),
                                DirFit::Full | DirFit::Gone => BreadcrumbItem::page(label.clone()),
                            });
                        }
                    }
                    LinePart::Git => {
                        // The badges after the directory, in its item; alone,
                        // in an item of their own.
                        if !segment.contains(&LinePart::Directory) {
                            items.push(BreadcrumbItem::Slot);
                        }
                        after = git_row.take().map(|row| (at, row));
                    }
                    LinePart::Conversation => {
                        conversation_at = at;
                        let label: SharedString = kept
                            .as_ref()
                            .and_then(|kept| kept.conversation.clone())
                            .unwrap_or_else(|| SharedString::from(dock.conversation.label.clone()));
                        if dock.conversation.menu {
                            items.push(BreadcrumbItem::Menu(self.conversation_menu.clone()));
                        } else {
                            cap = fit.as_ref().and_then(|fit| fit.conversation_max);
                            items.push(BreadcrumbItem::page(label));
                        }
                    }
                    LinePart::Tasks => items.push(BreadcrumbItem::Menu(self.tasks_menu.clone())),
                }
            }
        }
        let mut trail = Breadcrumb::new("agent-trail", items).one_line();
        if let Some((at, row)) = after {
            trail = trail.after(at, row);
        }
        if let Some(width) = cap {
            trail = trail.cap(conversation_at, px(width));
        }
        // The directory's full path is the tooltip, over the directory alone.
        if let (Some((_, full)), Some(at)) = (&dir, directory_at) {
            trail = trail.tooltip(at, full.clone());
        }
        // What the width takes from a conversation that is no button (its
        // button has a tooltip of its own).
        let tip = self.crumb_words.borrow().conversation_tip(kept.as_ref()).filter(|_| !dock.conversation.menu);
        if let Some(tip) = tip {
            trail = trail.tooltip(conversation_at, tip);
        }
        if dock.conversation.waiting {
            trail = trail.badge(conversation_at, Badge::destructive(WAITING_BADGE));
        }
        let measure = self.measure_line(&dock, git.as_ref(), dir.as_ref().map(|(label, _)| label.clone()), cx);
        div()
            .debug_selector(|| "agent-trail".into())
            .relative()
            .flex()
            .items_center()
            .w_full()
            .min_w_0()
            .min_h(gpui::rems(2.))
            .overflow_hidden()
            .child(measure)
            .child(div().min_w_0().child(trail))
            .into_any_element()
    }

    /// A prepaint canvas over the line that measures each part and stores
    /// what [`fit_line`] keeps at the line's width, drawing the line again
    /// when that changed (decision 3). Measured with the text system and
    /// the components' own width functions, never in `render`.
    fn measure_line(
        &self,
        dock: &model::DockLine,
        git: Option<&model::GitView>,
        dir: Option<SharedString>,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let stored = self.line_kept.clone();
        let handle = cx.weak_entity();
        let git = git.cloned();
        let labels: Vec<SharedString> = git
            .iter()
            .flat_map(|view| view.badges.iter().map(|badge| SharedString::from(badge.label.clone())))
            .collect();
        let conversation = SharedString::from(dock.conversation.label.clone());
        let (menu, waiting) = (dock.conversation.menu, dock.conversation.waiting);
        let tasks = dock.tasks.as_ref().map(|tasks| (SharedString::from(tasks.words.clone()), SharedString::from(tasks.short.clone())));
        gpui::canvas(
            move |bounds, window, cx| {
                let room = f32::from(bounds.size.width);
                let rem = window.rem_size();
                let button = |label: &SharedString, window: &mut Window, cx: &mut App| {
                    f32::from(Button::trailing_icon_width(label.clone(), ButtonVariant::Ghost, ButtonSize::Sm, window, cx))
                };
                let badge = f32::from(Badge::label_width(WAITING_BADGE, window, cx)) + f32::from(rem * 0.375);
                let join = f32::from(brindle_ui::breadcrumb_join_width(window));
                let ellipsis = SharedString::from("…");
                // The conversation: a button with a menu, else a page.
                let text = |label: &SharedString, window: &mut Window, cx: &mut App| {
                    f32::from(brindle_ui::breadcrumb_text_width(label.clone(), window, cx))
                };
                let (full, least) = if menu {
                    (button(&conversation, window, cx), button(&ellipsis, window, cx))
                } else {
                    (text(&conversation, window, cx), text(&ellipsis, window, cx))
                };
                let extra = if waiting { badge } else { 0. };
                let widths = LineWidths {
                    dir: dir.as_ref().map(|label| (text(label, window, cx), text(&SharedString::from(short_dir(label)), window, cx))),
                    conversation: full + extra,
                    conversation_least: least + extra,
                    tasks: tasks.as_ref().map(|(words, short)| (button(words, window, cx), button(short, window, cx))),
                    join,
                    // The item's own gap, between the directory and the badges.
                    git_gap: f32::from(rem * 0.375),
                    git: labels.iter().map(|label| git_badge_width(label, window, cx)).collect(),
                    // The branch cut to its ellipsis and a few letters.
                    branch_least: git_badge_width(&SharedString::from("…"), window, cx) * 3.,
                };
                let fit = fit_line(git.as_ref(), &widths, room);
                // The conversation's label as the fit cuts it: the longest
                // prefix with an ellipsis that fits what the fit left it.
                let cut = fit.conversation_max.map(|max| {
                    let fits = |candidate: &str| {
                        let candidate = SharedString::from(candidate.to_string());
                        let width = if menu { button(&candidate, window, cx) } else { text(&candidate, window, cx) };
                        width + extra <= max + 0.5
                    };
                    SharedString::from(ellipsize(&conversation, fits))
                });
                let kept = LineKept { fit, room, git: labels.len(), conversation: cut };
                if stored.borrow().as_ref() != Some(&kept) {
                    *stored.borrow_mut() = Some(kept);
                    cx.defer(move |cx| {
                        handle.update(cx, |_, cx| cx.notify()).ok();
                    });
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full()
        .into_any_element()
    }

    /// The dock line's menus and the subagents' request buttons follow the
    /// model: the buttons' words, each menu's entries, and one handle per
    /// request button kept by its key while its stop stays.
    fn refresh_background(&mut self, cx: &mut Context<Self>) {
        let model = self.agent.read(cx).model();
        let line = model.dock_line();
        *self.crumb_words.borrow_mut() = CrumbWords {
            conversation: line.conversation.label.clone().into(),
            waiting: line.conversation.waiting,
            tasks: line.tasks.as_ref().map(|tasks| (tasks.words.clone().into(), tasks.short.clone().into())),
            path: self.crumb_root.as_ref().map(|(_, full)| full.clone()),
        };
        self.tasks_shown = line.tasks.is_some();
        self.conversation_menu_shown = line.conversation.menu;
        // A menu opens folded: only the toggle's choice puts the finished
        // rows in an open one (`list_finished`).
        let (conversation, tasks) = (model.conversation_menu(Finished::Hidden), model.tasks_menu(Finished::Hidden));
        for (menu, entries) in [(&self.conversation_menu, conversation), (&self.tasks_menu, tasks)] {
            menu.update(cx, |menu, _| {
                if menu.entries() != entries.as_slice() {
                    menu.set_entries(entries);
                }
            });
        }
        // The requests' buttons, keyed by thread, entry and option.
        let keys = self.agent.read(cx).model().ask_buttons();
        if !keys.iter().eq(self.asks.iter().map(|(key, _)| key)) {
            let mut kept = std::mem::take(&mut self.asks);
            for key in keys {
                let handle = match kept.iter().position(|(own, _)| *own == key) {
                    Some(at) => kept.swap_remove(at).1,
                    None => cx.focus_handle(),
                };
                self.asks.push((key, handle));
            }
        }
    }

    fn submit(&mut self, _: &AgentSubmit, _: &mut Window, cx: &mut Context<Self>) {
        self.send(cx);
    }

    /// Enter with what the input holds: what goes is taken out of it once
    /// the server took it, whatever was typed around it by then. Behind a
    /// typed prompt that waits for its answer the enter is for the rest.
    fn send(&mut self, cx: &mut Context<Self>) {
        let composing = self.prompt.read(cx).area().read(cx).composing();
        let behind = self.agent.read(cx).model().typed_ahead();
        let area = self.prompt.read(cx).area().read(cx);
        let whole = area.text().to_string();
        let (rest, rest_tokens) = area.rest();
        let on_its_way = if behind && rest != whole {
            self.agent.update(cx, |agent, cx| agent.prompt_rest(&rest, &rest_tokens, composing, cx))
        } else {
            let tokens = self.tokens(cx);
            self.agent.update(cx, |agent, cx| agent.prompt_marked(&whole, &tokens, composing, cx))
        };
        if on_its_way {
            self.prompt.update(cx, |prompt, cx| if behind { prompt.hand_over_rest(cx) } else { prompt.hand_over(cx) });
        }
    }

    /// The ids of the prompt input's inline tokens, in the order of their
    /// characters in its text.
    fn tokens(&self, cx: &App) -> Vec<u64> {
        self.prompt.read(cx).area().read(cx).tokens().map(|(_, token)| token.id).collect()
    }

    fn cancel(&mut self, _: &AgentCancel, _: &mut Window, cx: &mut Context<Self>) {
        self.stop(cx);
    }

    /// One stop for a press, however long the key is held: a repeat isn't
    /// the second stop, which ends the agent's own turn without its word
    /// (OpenSpec change `agents-stop-own-turn`, decision 6).
    fn stop(&mut self, cx: &mut Context<Self>) {
        if !self.held_key.repeats() {
            self.agent.update(cx, |agent, cx| agent.cancel(cx));
        }
    }

    fn unqueue(&mut self, _: &AgentUnqueue, _: &mut Window, cx: &mut Context<Self>) {
        self.agent.update(cx, |agent, cx| agent.unqueue(cx));
    }

    /// `agent_send_now`: as the queue row's `Send now`; when it can't, the
    /// notice line says why.
    fn send_now(&mut self, _: &AgentSendNow, _: &mut Window, cx: &mut Context<Self>) {
        self.agent.update(cx, |agent, cx| agent.send_now(cx));
    }

    fn resend(&mut self, _: &AgentResend, _: &mut Window, cx: &mut Context<Self>) {
        self.agent.update(cx, |agent, cx| agent.resend(cx));
    }

    /// `agent_continue`: as the Continue conversation button; when it
    /// isn't offered, nothing is started and the notice line says why
    /// (OpenSpec change `agents-resume-asks-directory`).
    fn continue_conversation(&mut self, _: &AgentContinue, _: &mut Window, cx: &mut Context<Self>) {
        self.agent.update(cx, |agent, cx| agent.continue_conversation(cx));
    }

    /// `agent_conversations`: as the Conversations… button, for the zone's
    /// profile and directory.
    fn conversations(&mut self, _: &AgentConversations, _: &mut Window, cx: &mut Context<Self>) {
        self.agent.update(cx, |agent, cx| agent.ask_conversations(cx));
    }

    /// `agent_options`: the window's options palette on the zone.
    fn options(&mut self, _: &AgentOptions, _: &mut Window, cx: &mut Context<Self>) {
        self.agent.update(cx, |agent, cx| agent.ask_options(None, cx));
    }

    /// `agent_rewind`: the window's rewind palette on the zone (OpenSpec
    /// change `agents-air-session-management`).
    fn rewind_palette(&mut self, _: &AgentRewind, _: &mut Window, cx: &mut Context<Self>) {
        self.agent.update(cx, |_, cx| cx.emit(AgentAsk::RewindPalette));
    }

    /// `agent_fork`: the window's fork palette on the zone.
    fn fork_palette(&mut self, _: &AgentFork, _: &mut Window, cx: &mut Context<Self>) {
        self.agent.update(cx, |_, cx| cx.emit(AgentAsk::ForkPalette));
    }

    /// `agent_back_to_main` (OpenSpec change `agents-air-background-work`,
    /// decision 13).
    fn back_to_main(&mut self, _: &AgentBackToMain, window: &mut Window, cx: &mut Context<Self>) {
        self.show_conversation(Shown::Main, window, cx);
    }

    /// `agent_next_subagent` and `agent_previous_subagent`.
    fn next_subagent(&mut self, _: &AgentNextSubagent, window: &mut Window, cx: &mut Context<Self>) {
        self.agent.update(cx, |agent, cx| agent.step_subagent(Step::Next, cx));
        self.follow_shown(window, cx);
    }

    fn previous_subagent(&mut self, _: &AgentPreviousSubagent, window: &mut Window, cx: &mut Context<Self>) {
        self.agent.update(cx, |agent, cx| agent.step_subagent(Step::Previous, cx));
        self.follow_shown(window, cx);
    }

    /// `agent_stop_task`: the window's palette of the tasks to stop.
    fn stop_task_palette(&mut self, _: &AgentStopTask, _: &mut Window, cx: &mut Context<Self>) {
        self.agent.update(cx, |_, cx| cx.emit(AgentAsk::StopTaskPalette));
    }

    /// `agent_show_sent_file`: the window's palette of the sent files that
    /// can be shown in their folder.
    fn sent_palette(&mut self, _: &AgentShowSentFile, _: &mut Window, cx: &mut Context<Self>) {
        self.agent.update(cx, |_, cx| cx.emit(AgentAsk::SentPalette));
    }

    /// `agent_pause_goal`, `agent_resume_goal` and `agent_clear_goal`
    /// (decision 12).
    fn pause_goal(&mut self, _: &AgentPauseGoal, _: &mut Window, cx: &mut Context<Self>) {
        self.agent.update(cx, |agent, cx| agent.goal_action(GoalAction::Pause, cx));
    }

    fn resume_goal(&mut self, _: &AgentResumeGoal, _: &mut Window, cx: &mut Context<Self>) {
        self.agent.update(cx, |agent, cx| agent.goal_action(GoalAction::Resume, cx));
    }

    fn clear_goal(&mut self, _: &AgentClearGoal, _: &mut Window, cx: &mut Context<Self>) {
        self.agent.update(cx, |agent, cx| agent.goal_action(GoalAction::Clear, cx));
    }

    /// `agent_remote_control_on`, `agent_remote_control_off`, and
    /// `copy_remote_control_link` (OpenSpec change `agents-remote-control`):
    /// each as its row of the `Remote` button's menu.
    fn remote_on(&mut self, _: &AgentRemoteControlOn, _: &mut Window, cx: &mut Context<Self>) {
        self.agent.update(cx, |agent, cx| agent.remote_act(RemoteAct::TurnOn, cx));
    }

    fn remote_off(&mut self, _: &AgentRemoteControlOff, _: &mut Window, cx: &mut Context<Self>) {
        self.agent.update(cx, |agent, cx| agent.remote_act(RemoteAct::TurnOff, cx));
    }

    fn copy_remote_link(&mut self, _: &CopyRemoteControlLink, _: &mut Window, cx: &mut Context<Self>) {
        self.agent.update(cx, |agent, cx| agent.remote_act(RemoteAct::CopyLink, cx));
    }

    /// `agent_pause_rules` and `agent_resume_rules` (OpenSpec change
    /// `agents-permission-rules`): each as its row of the `Rules` button's
    /// menu.
    fn pause_rules(&mut self, _: &AgentPauseRules, _: &mut Window, cx: &mut Context<Self>) {
        self.agent.update(cx, |agent, cx| agent.rules_act(RulesAct::Pause, cx));
    }

    fn resume_rules(&mut self, _: &AgentResumeRules, _: &mut Window, cx: &mut Context<Self>) {
        self.agent.update(cx, |agent, cx| agent.rules_act(RulesAct::Resume, cx));
    }

    /// `agent_next_mode`: the mode after the current one.
    fn next_mode(&mut self, _: &AgentNextMode, _: &mut Window, cx: &mut Context<Self>) {
        self.agent.update(cx, |agent, cx| agent.next_mode(cx));
    }

    /// `agent_attach_file`: the window asks for a path.
    fn attach_file(&mut self, _: &AgentAttachFile, _: &mut Window, cx: &mut Context<Self>) {
        self.agent.update(cx, |agent, cx| agent.ask_attach_file(cx));
    }

    /// `agent_clear_attachments`.
    fn clear_attachments(&mut self, _: &AgentClearAttachments, _: &mut Window, cx: &mut Context<Self>) {
        self.agent.update(cx, |agent, cx| agent.clear_attachments(cx));
    }

    /// Backspace in the prompt input, before the text area takes it (a
    /// capture listener): at the very start of the text with nothing
    /// selected it removes the last attachment, and the text area never
    /// sees the key; otherwise it goes on to the text area.
    fn backspace(&mut self, _: &TextInputBackspace, window: &mut Window, cx: &mut Context<Self>) {
        let area = self.prompt.read(cx).area().read(cx);
        if !area.is_focused(window) {
            return;
        }
        let selection = area.selection();
        let (at_start, selected) = (selection.end == 0, !selection.is_empty());
        if self.agent.update(cx, |agent, cx| agent.backspace_at_start(at_start, selected, cx)) {
            cx.stop_propagation();
        }
    }

    /// Paste in the prompt input, before the text area takes it (a capture
    /// listener; OpenSpec changes `agents-prompt-images`, decision 6, and
    /// `agents-prompt-paste-attachment`, decisions 1 and 5): the same text
    /// again right after one that was attached is inserted in its marker's
    /// place; a large text is attached, with a marker at the cursor; an
    /// image alone is attached; any other text pastes through the text area.
    /// The text area never sees a paste that is taken here.
    fn paste(&mut self, _: &TextInputPaste, window: &mut Window, cx: &mut Context<Self>) {
        let area = self.prompt.read(cx).area().clone();
        if !area.read(cx).is_focused(window) {
            return;
        }
        let now = cx.background_executor().now();
        if model::paste_repeats(self.large_paste_at, now) {
            // A held key's repeat after a large paste: nothing more, and
            // the window starts again, so the repeats that follow are
            // swallowed for as long as the key is down.
            self.large_paste_at = Some(now);
            cx.stop_propagation();
            return;
        }
        let clipboard = clipboard_of(cx.read_from_clipboard());
        let (text, selection, revision, takes_text) = {
            let area = area.read(cx);
            (area.text().to_string(), area.selection(), area.revision(), !area.read_only())
        };
        let room = model::PasteRoom { text: &text, selection: selection.clone(), takes_text };
        let last = self.last_paste.take();
        let second = model::second_paste(last.as_ref(), revision, &clipboard, &room, self.agent.read(cx).model().pasteable());
        match second {
            model::SecondPaste::Inline { marker, text } => {
                if self.agent.update(cx, |agent, cx| agent.inline_paste(marker, cx)) {
                    cx.stop_propagation();
                    self.large_paste_at = Some(now);
                    area.update(cx, |area, cx| area.replace_token(marker.0, &text, cx));
                    return;
                }
            }
            model::SecondPaste::TooLong { name } => {
                cx.stop_propagation();
                self.agent.update(cx, |agent, cx| agent.stays_attached(&name, cx));
                return;
            }
            model::SecondPaste::No => {}
        }
        match model::paste_plan(clipboard, false, &room) {
            model::Paste::Attach { text, lines, why } => {
                cx.stop_propagation();
                // The chips the paste replaces go with their attachments.
                let replacing: Vec<u64> =
                    area.read(cx).tokens().filter(|(at, _)| selection.contains(at)).map(|(_, token)| token.id).collect();
                let Some(pasted) = self.agent.update(cx, |agent, cx| agent.attach_paste(&text, lines, why, &replacing, cx)) else { return };
                self.large_paste_at = Some(now);
                let token = brindle_ui::InlineToken { id: pasted.marker.0, label: pasted.labels.marker.into() };
                if area.update(cx, |area, cx| area.insert_token(token, cx)) {
                    let revision = area.read(cx).revision();
                    self.last_paste = Some(model::LastPaste { marker: pasted.marker, revision });
                } else {
                    // Not in the text, so not an attachment.
                    self.agent.update(cx, |agent, cx| agent.tokens_removed(&[pasted.marker.0], cx));
                }
            }
            model::Paste::Image(draft) => {
                cx.stop_propagation();
                self.agent.update(cx, |agent, cx| agent.attach_draft(draft, model::PASTED_IMAGE, cx));
            }
            model::Paste::Text(_) | model::Paste::Nothing | model::Paste::Refused(_) => {}
        }
    }

    /// `agent_paste_image`: the clipboard's image is attached whatever else
    /// it holds, or the notice line says why not.
    fn paste_image(&mut self, _: &AgentPasteImage, _: &mut Window, cx: &mut Context<Self>) {
        self.paste_image_now(cx);
    }

    fn paste_image_now(&mut self, cx: &mut Context<Self>) {
        let room = model::PasteRoom { text: "", selection: 0..0, takes_text: false };
        match model::paste_plan(clipboard_of(cx.read_from_clipboard()), true, &room) {
            model::Paste::Image(draft) => {
                self.agent.update(cx, |agent, cx| agent.attach_draft(draft, model::PASTED_IMAGE, cx));
            }
            model::Paste::Refused(why) => self.agent.update(cx, |_, cx| cx.emit(AttachNotice(why.text()))),
            model::Paste::Text(_) | model::Paste::Attach { .. } | model::Paste::Nothing => {}
        }
    }

    fn copy_queued(&mut self, _: &CopyQueuedPrompt, _: &mut Window, cx: &mut Context<Self>) {
        // A prompt of an attachment alone has no text to copy.
        if let Some(text) = self.agent.read(cx).model().queued_text().filter(|text| !text.is_empty()).map(str::to_string) {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    fn copy_last(&mut self, _: &CopyLastAgentMessage, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = self.agent.read(cx).model().last_agent_message() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    /// `copy_last_code_block`: the clipboard is left alone when no agent
    /// message has a code block.
    fn copy_last_code(&mut self, _: &CopyLastCodeBlock, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = self.agent.read(cx).model().last_code_block() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    /// `copy_last_table_markdown` and `copy_last_table_html`: the clipboard
    /// is left alone when no agent message has a table.
    fn copy_last_table(&mut self, format: TableFormat, cx: &mut Context<Self>) {
        if let Some(text) = self.agent.read(cx).model().last_table_copy(format) {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    /// The pointer came over citation `key` of block `at` (`Some`) or left
    /// that block's citations and card (`None`): the zone's one card
    /// follows ([`citation_hover`]), a timer moving it on.
    fn hover_citation(&mut self, at: (EntryId, usize), key: Option<CitationKey>, now: Instant, cx: &mut Context<Self>) {
        let (citation, card) = citation_hover(self.citation, self.citation_card, at, key, now);
        self.citation = citation;
        self.set_citation_card(card, cx);
    }

    fn set_citation_card(&mut self, card: HoverCardState, cx: &mut Context<Self>) {
        if self.citation_card != card {
            self.citation_card = card;
            cx.notify();
        }
        self.citation_timer = card.next_change().map(|at| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(at.saturating_duration_since(Instant::now())).await;
                let _ = this.update(cx, |this, cx| this.citation_card_at(Instant::now(), cx));
            })
        });
    }

    /// The citation card as it stands at `now`, past its delays.
    fn citation_card_at(&mut self, now: Instant, cx: &mut Context<Self>) {
        let card = self.citation_card.at(now);
        self.set_citation_card(card, cx);
    }

    /// The git row's hover card follows the pointer over its trigger
    /// (`over`) at `now`, past Radix's delays, as the citation card does.
    fn set_git_card(&mut self, card: HoverCardState, cx: &mut Context<Self>) {
        if self.git_card != card {
            self.git_card = card;
            cx.notify();
        }
        self.git_timer = card.next_change().map(|at| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(at.saturating_duration_since(Instant::now())).await;
                let _ = this.update(cx, |this, cx| {
                    let card = this.git_card.at(Instant::now());
                    this.set_git_card(card, cx);
                });
            })
        });
    }

    /// The git row (OpenSpec change `agents-git-status`, decision 7): the
    /// badges `GitView` gives, those the row's width keeps, as one hover
    /// card trigger and one stop, its card open while the pointer rests
    /// on it or the stop has focus; `None` for no row, which takes no
    /// height. The same whichever conversation the zone shows.
    fn git_row(&self, fit: Option<&LineFit>, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let view = self.git_view.clone()?;
        // What the line's last prepaint kept of the badges, and the room it
        // left them (`agents-breadcrumb-menus`, decision 3).
        let fitted = fit.filter(|fit| fit.git.len() == view.badges.len());
        let badges = view
            .badges
            .iter()
            .enumerate()
            .filter(|(ix, _)| fitted.is_none_or(|fit| fit.git[*ix]))
            .map(|(_, badge)| match view.tone {
                model::RowTone::Normal => Badge::outline(badge.label.clone()),
                model::RowTone::Stale | model::RowTone::Muted => Badge::secondary(badge.label.clone()),
            });
        let open = self.git_card.open || self.git_focus.is_focused(window);
        let host = {
            let host = self.agent.read(cx).host();
            if host.is_local() { "this machine".to_string() } else { host.name() }
        };
        // The card's lines while it shows, and as the trigger's description
        // while assistive technology reads the tree (the card itself adds
        // no node).
        let lines = (open || window.is_a11y_active()).then(|| view.card(&host, wall_now()));
        let semantics = brindle_ui::a11y::Semantics::new(brindle_ui::a11y::Role::Button)
            .name(view.name.clone())
            .maybe_description(lines.as_ref().map(|lines| SharedString::from(lines.join(". "))));
        let lines = lines.filter(|_| open);
        // The row as wide as its badges, at most the room, so the branch's
        // label, last, is cut with an ellipsis when it alone doesn't fit.
        let row = div()
            .id("agent-git-row")
            .debug_selector(|| "agent-git".into())
            .track_focus(&self.git_focus)
            .semantics(&semantics)
            .flex()
            .items_center()
            .gap_1()
            .min_w_0()
            .overflow_hidden()
            .when_some(fitted.map(|fit| fit.git_room), |row, room| row.max_w(px(room)))
            .children(badges)
            .hit_target(hit_name(AgentStop::Git));
        // The row is at the line's start: its card opens from its left end.
        let card = HoverCard::new("agent-git-card", row).align(HoverAlign::Start).on_hover({
            let view = cx.weak_entity();
            move |over, _, cx| {
                view.update(cx, |this, cx| {
                    let card = this.git_card.hover(over, Instant::now());
                    this.set_git_card(card, cx);
                })
                .ok();
            }
        });
        let card = match lines {
            Some(lines) => card.open(
                div()
                    .debug_selector(|| "agent-git-card".into())
                    .flex()
                    .flex_col()
                    .children(lines.into_iter().map(|line| div().child(line))),
            ),
            None => card,
        };
        Some(div().flex().flex_none().min_w_0().child(card).into_any_element())
    }

    /// Block `at`'s open citation card, if its citation's.
    fn open_citation(&self, at: (EntryId, usize)) -> Option<CitationKey> {
        self.citation.filter(|cited| self.citation_card.open && (cited.entry, cited.part) == at).map(|cited| cited.key)
    }

    /// The pointer came over link `key` of block `at` (`Some`) or left that
    /// block's links (`None`): the zone's one link tooltip follows, as the
    /// citation card does (OpenSpec change `agents-chat-selection`,
    /// decision 3).
    /// The list it is in is part of the link's key, so a subagent's
    /// conversation's links show their tooltips too.
    fn hover_link(&mut self, which: Which, at: (EntryId, usize), key: Option<LinkKey>, now: Instant, cx: &mut Context<Self>) {
        let key = key.map(|key| (which, key));
        let (link, state) = citation_hover(self.link_tip, self.link_tip_state, at, key, now);
        self.link_tip = link;
        self.set_link_tip(state, cx);
    }

    fn set_link_tip(&mut self, state: HoverCardState, cx: &mut Context<Self>) {
        if self.link_tip_state != state {
            self.link_tip_state = state;
            cx.notify();
        }
        self.link_tip_timer = state.next_change().map(|at| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(at.saturating_duration_since(Instant::now())).await;
                let _ = this.update(cx, |this, cx| {
                    let state = this.link_tip_state.at(Instant::now());
                    this.set_link_tip(state, cx);
                });
            })
        });
    }

    /// List `which`'s block `at`'s open link tooltip, if its link's.
    fn open_link_tip(&self, which: Which, at: (EntryId, usize)) -> Option<LinkKey> {
        self.link_tip
            .filter(|link| self.link_tip_state.open && (link.entry, link.part) == at && link.key.0 == which)
            .map(|link| link.key.1)
    }

    // The conversation's selection (OpenSpec change `agents-chat-selection`).

    /// A primary press on text `at` of list `which` (decision 10): the
    /// model starts or extends the selection, and the prompt's selection
    /// goes (one selection per zone, decision 7). The zone's press rule
    /// still focuses the prompt.
    fn press_text(&mut self, which: Which, at: ChatPoint, press: &TextPress, cx: &mut Context<Self>) {
        self.text_pressed = true;
        self.agent.update(cx, |agent, _| agent.select_press(which, at, press.clicks, press.shift));
        self.prompt.update(cx, |prompt, cx| prompt.collapse_selection(cx));
        self.follow_drag(cx);
        cx.notify();
    }

    /// The scrollers follow the selection's drag (decision 9): each is held
    /// from following its end while its list's drag is held, and the edge
    /// scroll stops once no drag is held in the conversation shown.
    fn follow_drag(&mut self, cx: &mut Context<Self>) {
        let model = self.agent.read(cx).model();
        let held = [Which::Main, Which::Subagent].map(|which| model.selection_of(which).dragging());
        let shown = model.selection_of(model.shown_which()).dragging();
        for (scroller, hold) in [(self.scroller.clone(), held[0]), (self.subagent_scroller.clone(), held[1])] {
            if scroller.read(cx).follow_held() != hold {
                scroller.update(cx, |scroller, cx| scroller.hold_follow(hold, cx));
            }
        }
        if !shown {
            self.drag_pointer = None;
            self.edge_scroll = None;
        }
    }

    /// The zone's press rule's half for the selection: a press that no
    /// text took clears it.
    fn press_landed(&mut self, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.text_pressed) {
            self.clear_selection(cx);
        }
    }

    /// Drops the shown conversation's selection.
    fn clear_selection(&mut self, cx: &mut Context<Self>) {
        let which = self.agent.read(cx).model().shown_which();
        if self.agent.update(cx, |agent, _| agent.clear_selection(which)) {
            cx.notify();
        }
        self.follow_drag(cx);
    }

    /// The pointer moved to `position` while a drag is held (decision 4):
    /// the head goes to the point it lands on among the anchor entry's
    /// texts drawn in the last frame; the model holds it within its reach.
    /// Past the scroller's edge, or within its band, the edge scroll starts
    /// (decision 9).
    fn drag_selection(&mut self, position: gpui::Point<Pixels>, cx: &mut Context<Self>) {
        self.drag_pointer = Some(position);
        self.drag_head(position, cx);
        if self.edge_scroll.is_none() && self.edge_step_size(position, cx).is_some() {
            self.edge_scroll = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(brindle_ui::primitives::text_selection::EDGE_STEP).await;
                    let going = this.update(cx, |view, cx| view.edge_step(cx)).unwrap_or(false);
                    if !going {
                        break;
                    }
                }
            }));
        }
    }

    /// How far the edge scroll steps with the pointer at `position`: by
    /// [`text_selection::edge_scroll`](brindle_ui::primitives::text_selection::edge_scroll)
    /// over the shown scroller's view, stopped once the end of the drag's
    /// reach it goes toward is drawn in view.
    fn edge_step_size(&self, position: gpui::Point<Pixels>, cx: &App) -> Option<Pixels> {
        let model = self.agent.read(cx).model();
        let which = model.shown_which();
        let (first, last) = model.selection_reach(which)?;
        let viewport = self.drag_scroller(cx).read(cx).viewport()?;
        let key = |point: ChatPoint| TextAt { which, place: point.place, entry: point.entry, part: point.part, text: point.text };
        brindle_ui::primitives::text_selection::edge_scroll(
            position.y,
            viewport.top(),
            viewport.bottom(),
            self.selection_frame.shows_start(&key(first)),
            self.selection_frame.shows_end(&key(last)),
        )
    }

    /// One step of the edge scroll: the head goes to the text under the
    /// resting pointer in the frame the last step drew, then the shown
    /// scroller moves on; whether it goes on (it stops with the drag, with
    /// the pointer back between the bands, and at the reach's end).
    fn edge_step(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(position) = self.drag_pointer else {
            self.edge_scroll = None;
            return false;
        };
        self.drag_head(position, cx);
        let Some(step) = self.edge_step_size(position, cx) else {
            self.edge_scroll = None;
            return false;
        };
        self.drag_scroller(cx).clone().update(cx, |scroller, cx| scroller.scroll_by(step, cx));
        cx.notify();
        true
    }

    /// The scroller a held drag's edge scroll moves: the sheet's while the
    /// drag began in the sheet's message, else the conversation shown's.
    fn drag_scroller(&self, cx: &App) -> &Entity<MessageScroller> {
        let model = self.agent.read(cx).model();
        match model.selection_of(model.shown_which()).anchor() {
            Some(anchor) if anchor.place == Place::Sheet => &self.sheet_scroller,
            Some(_) | None => self.shown_scroller(cx),
        }
    }

    /// The head of a held drag goes to where `position` lands among the
    /// anchor entry's texts drawn in the last frame.
    fn drag_head(&mut self, position: gpui::Point<Pixels>, cx: &mut Context<Self>) {
        let model = self.agent.read(cx).model();
        let which = model.shown_which();
        let Some(anchor) = model.selection_of(which).anchor() else { return };
        let hit = self
            .selection_frame
            .hit(position, |text| text.which == which && text.place == anchor.place && text.entry == anchor.entry);
        let Some((text, offset)) = hit else { return };
        let at = ChatPoint { place: text.place, entry: text.entry, part: text.part, text: text.text, offset };
        if self.agent.update(cx, |agent, _| agent.select_drag(which, at)) {
            cx.notify();
        }
    }

    /// The button came up on a drag: the selection is made, and nothing is
    /// written anywhere (decision 11).
    fn release_selection(&mut self, cx: &mut Context<Self>) {
        let which = self.agent.read(cx).model().shown_which();
        if self.agent.update(cx, |agent, _| agent.select_release(which)) {
            cx.notify();
        }
        self.follow_drag(cx);
    }

    /// `Copy` (decision 7): the conversation's selection's text, as
    /// decision 6 lays it out; with nothing selected the clipboard is left
    /// alone.
    fn copy_selection(&mut self, _: &CopySelection, _: &mut Window, cx: &mut Context<Self>) {
        let model = self.agent.read(cx).model();
        if let Some(text) = model.selection_text(model.shown_which()) {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    /// A press released on a link in the conversation, with `modifiers`:
    /// with the link gesture it opens, asks first or says why not
    /// ([`link_press`], [`link_step`]); without it nothing happens.
    pub fn press_link(&mut self, target: &str, modifiers: Modifiers, cx: &mut Context<Self>) {
        let Some(action) = link_press(target, &modifiers, links::plan_here) else { return };
        match link_step(target, action) {
            LinkStep::Open => {
                let failed = links::open_reporting(target, crate::settings::Settings::get(cx).link_opener());
                cx.spawn(async move |this, cx| {
                    if let Some(text) = failed.await {
                        this.update(cx, |_, cx| cx.emit(LinkFailed(text))).ok();
                    }
                })
                .detach();
            }
            LinkStep::Confirm => {
                let back = self.prompt.read(cx).focus_handle(cx);
                cx.emit(ConfirmLink { uri: target.to_string(), back });
            }
            LinkStep::Fail(text) => {
                log::warn!("{text}");
                cx.emit(LinkFailed(text));
            }
        }
    }

    /// A press on Brindle's own option of pending request `entry`, of subagent
    /// `thread` or of the conversation shown: asks for the rule editor.
    pub fn open_rule_editor(&mut self, thread: Option<ThreadId>, entry: EntryId, cx: &mut Context<Self>) {
        let thread = thread.or_else(|| match self.agent.read(cx).model().shown() {
            Shown::Child(thread) => Some(thread),
            Shown::Main => None,
        });
        let session = self.agent.read(cx).session_number();
        cx.emit(RuleEditorAsk { agent: self.agent.clone(), session, thread, entry });
    }

    fn toggle_thoughts(&mut self, _: &ToggleAgentThoughts, _: &mut Window, cx: &mut Context<Self>) {
        self.agent.update(cx, |agent, cx| agent.toggle_thoughts(cx));
    }

    /// `toggle_agent_steps` (OpenSpec change `agents-tool-steps`).
    fn toggle_steps(&mut self, _: &ToggleAgentSteps, _: &mut Window, cx: &mut Context<Self>) {
        self.agent.update(cx, |agent, cx| agent.toggle_steps(cx));
    }

    fn toggle_detail_notices(&mut self, _: &ToggleDetailNotices, _: &mut Window, cx: &mut Context<Self>) {
        self.agent.update(cx, |agent, cx| agent.toggle_detail_notices(cx));
    }

    fn scroll_to_end(&mut self, cx: &mut Context<Self>) {
        self.shown_scroller(cx).clone().update(cx, |scroller, cx| scroller.scroll_to_end(cx));
    }

    fn page(&mut self, dir: PageDirection, cx: &mut Context<Self>) {
        self.shown_scroller(cx).clone().update(cx, |scroller, cx| scroller.scroll_page(dir, cx));
    }

    /// The login row (decision 6): `brindle-ui`'s confirmation, one plain
    /// action per method in the agent's order with its description,
    /// withheld ones disabled, none focused; Cancel login while one runs.
    /// A note (a refused login, a login program's exit) under the title.
    /// The agent's plans above the prompt input (OpenSpec change
    /// `agents-plans`): one block per plan, in the order the agent first
    /// sent them, open or closed together; a press on a line opens or
    /// closes them, and its dismiss mark asks the server to put that plan
    /// away. It reads the parts the model built at absorb.
    fn plans(&self, view: WeakEntity<AgentView>, cx: &App) -> Option<impl IntoElement + use<>> {
        let plans = self.agent.read(cx).model().plans();
        // The goal's line first (gap G25, decision 12): the Plan pattern's
        // line, lucide `target`, no content and no buttons.
        let goal = self.agent.read(cx).model().goal().map(|goal| {
            let line = model::goal_line(goal);
            TraceLine::new(TraceIcon::Icon(Icon::Target), line.title)
                .id("agent-goal")
                .description(line.description)
                .status(if line.running { TraceStatus::Running } else { TraceStatus::Plain })
        });
        if plans.is_empty() && goal.is_none() {
            return None;
        }
        let open = plans.open();
        let code_font = Settings::get(cx).font().family;
        let blocks = plans.plans().iter().map(|shown| {
            let id = shown.id().to_string();
            let element = |part: &str| ElementId::Name(format!("agent-plan-{part}:{id}").into());
            let (agent, dismissed) = (self.agent.downgrade(), self.agent.downgrade());
            let plan_id = id.clone();
            let block = UiPlan::new(element("block"), open)
                .on_toggle(move |_, _, cx| {
                    agent.update(cx, |agent, cx| agent.toggle_plan(cx)).ok();
                })
                .on_dismiss(move |_, cx| {
                    let plan = Some(plan_id.clone());
                    dismissed.update(cx, |agent, cx| agent.dismiss_plan(plan, cx)).ok();
                });
            let (title, progress) = shown.summary.line();
            let block = block.title(title).when_some(progress, |block, progress| block.progress(progress));
            if !open {
                return block;
            }
            let view = view.clone();
            let block = match &shown.parts {
                PlanParts::Items { items, .. } => block.children(items.iter().enumerate().map(|(index, item)| {
                    let text = response(
                        view.clone(),
                        element(&format!("item-{index}")),
                        item.parts.iter().map(|part| part.block.clone()),
                        code_font.clone(),
                    );
                    UiPlanItem::new(model::plan_status(&item.status))
                        .spoken(element(&format!("step-{index}")), item.text.clone())
                        .high(item.priority == crate::agent::transcript::Priority::High)
                        .child(text)
                })),
                PlanParts::Markdown { parts, path, .. } => block
                    .child(response(view, element("text"), parts.iter().map(|part| part.block.clone()), code_font.clone()))
                    .children(path.clone().map(|path| TraceText::new(path).font(code_font.clone()))),
            };
            block.children(model::left_out(&shown.parts).map(TraceText::new))
        });
        Some(
            div()
                .debug_selector(|| "agent-plans".into())
                .flex()
                .flex_col()
                .gap_1()
                .children(goal.map(|line| div().debug_selector(|| "agent-goal".into()).child(line)))
                .children(blocks),
        )
    }

    fn login_row(&self, view: WeakEntity<AgentView>, cx: &App) -> Option<impl IntoElement + use<>> {
        let title = login_title(&self.login)?;
        let note = self.agent.read(cx).model().login_note().map(str::to_string);
        let mut row = Confirmation::new("agent-login", title, ConfirmationState::Requested);
        match &self.login {
            LoginRow::None => return None,
            LoginRow::Choose { methods, .. } => {
                // G1: a questionnaire, a radio group of the methods (one
                // stop), then `Log in`, available once one is chosen.
                let chosen = self.login_choice.clone();
                let group = RadioGroup::new("agent-login-methods", "Login method", &self.login_group, login_items(methods))
                    .hit_targets(|id| hit_name(AgentStop::Login(id.to_string())))
                    .chosen(chosen.clone())
                    .on_choose(move |id, _, cx| {
                        let id = id.clone();
                        view.update(cx, |view, cx| {
                            view.login_choice = Some(id);
                            cx.notify();
                        })
                        .ok();
                    });
                let agent = self.agent.downgrade();
                let submit = Button::new("agent-login-submit", LOG_IN)
                    .size(ButtonSize::Sm)
                    .disabled(chosen.is_none())
                    .focus(&self.login_submit)
                    .on_click(move |_, _, cx| {
                        if let Some(method) = chosen.clone() {
                            agent.update(cx, |agent, cx| agent.choose_login(&method, cx)).ok();
                        }
                    });
                row = row
                    .child(div().debug_selector(|| "agent-login-methods".into()).child(group))
                    .child(
                        div()
                            .debug_selector(|| "agent-login-submit".into())
                            .flex()
                            .child(submit.hit_target(hit_name(AgentStop::LoginSubmit))),
                    );
            }
            LoginRow::Running { .. } => {
                row = row
                    .action(ConfirmationAction::new(CANCEL_LOGIN).key("cancel").focus(&self.cancel_login))
                    .hit_targets(|_| hit_name(AgentStop::LoginCancel));
                let agent = self.agent.downgrade();
                row = row.on_action(move |_: &ItemKey, _, cx| {
                    agent.update(cx, |agent, cx| agent.cancel_login(cx)).ok();
                });
            }
        }
        let row = row.children(note.map(|note| div().debug_selector(|| "agent-login-note".into()).child(FieldError::new(note))));
        Some(div().debug_selector(|| "agent-login".into()).child(row))
    }

    /// The choosing screen (gap G16): while the agent waits for a
    /// conversation to be chosen, an Empty in the conversation's place,
    /// `Choose a conversation`, the reason, and the prompt input's buttons
    /// as its content, keeping their handles, so their stops and order.
    fn choosing_screen(&self, view: WeakEntity<AgentView>, cx: &App) -> Option<impl IntoElement + use<>> {
        if !self.agent.read(cx).model().is_choosing() {
            return None;
        }
        let prompt = self.prompt.read(cx);
        let buttons = prompt.actions().iter().enumerate().filter_map(|(ix, action)| {
            let handle = prompt.action_handle(&action.key)?;
            let (view, key) = (view.clone(), action.key.clone());
            let id = ElementId::Name(format!("agent-choosing-{ix}").into());
            let name = choice_stop(&action.key).map(hit_name);
            Some(
                Button::new(id, action.label.clone())
                    .variant(ButtonVariant::Outline)
                    .size(ButtonSize::Sm)
                    .focus(handle)
                    .on_click(move |_, _, cx| {
                        let event = PromptInputEvent::Action(key.clone());
                        view.update(cx, |view, cx| view.on_prompt(&event, cx)).ok();
                    })
                    .maybe_hit_target(name),
            )
        });
        let mut empty = Empty::new(CHOOSE_A_CONVERSATION).icon(Icon::FileText);
        if let Some(reason) = prompt.reason() {
            empty = empty.description(reason.clone());
        }
        Some(
            div()
                .debug_selector(|| "agent-choosing".into())
                .size_full()
                .child(empty.child(div().debug_selector(|| "agent-choosing-buttons".into()).flex().gap_2().children(buttons))),
        )
    }

    /// The alert for the zone's phase: its text, the agent's own words in
    /// a scrollable block, and a command on a monospace line of its own (a
    /// Windows batch file's `cmd /c …` form).
    fn alert(&self, cx: &App) -> Option<impl IntoElement + use<>> {
        let agent = self.agent.read(cx);
        let (command, endpoint) = agent.names();
        let alert = agent.model().alert(command, &endpoint)?;
        let mono = Settings::get(cx).font().family;
        let variant = if alert.destructive { AlertVariant::Destructive } else { AlertVariant::Default };
        Some(
            div().debug_selector(|| "agent-alert".into()).child(
                UiAlert::new("agent-alert", alert.text)
                    .variant(variant)
                    .icon(Icon::CircleAlert)
                    .when_some(alert.detail, |a, detail| {
                        a.child(
                            div()
                                .id("agent-alert-detail")
                                .max_h(gpui::rems(8.))
                                .overflow_y_scroll()
                                .whitespace_normal()
                                .child(detail),
                        )
                    })
                    .when_some(alert.mono, |a, line| {
                        a.child(div().debug_selector(|| "agent-alert-mono".into()).child(TraceText::new(line).font(mono)))
                    }),
            ),
        )
    }
}

/// Draws block `ix` of the conversation, from the model as it is.
/// The conversation log's name.
pub const CONVERSATION: &str = "Conversation";

/// The shown subagent's conversation log's name (OpenSpec change
/// `agents-air-background-work`).
pub const SUBAGENT_CONVERSATION: &str = "Subagent conversation";

/// The task Stop in a sheet's footer (decision 10).
const STOP_TASK: &str = "Stop";

/// A message's author and its spoken text ([`message_speech`]).
type Speech = (SharedString, Option<SharedString>);

/// What a message says to a screen reader: its author (`You`, or the
/// agent's name) and, on its first part and only while the window's tree
/// is active, its text, the copy button's.
pub fn message_speech(from: MessageFrom, agent: &str, first: bool, a11y_active: bool, text: Option<&str>) -> Speech {
    let author = match from {
        MessageFrom::User => brindle_ui::default_author(from).into(),
        MessageFrom::Assistant => SharedString::from(agent.to_string()),
    };
    let spoken = (first && a11y_active).then(|| text.map(|text| SharedString::from(text.to_string()))).flatten();
    (author, spoken)
}

fn render_block(view: &WeakEntity<AgentView>, which: Which, ix: usize, a11y_active: bool, cx: &mut App) -> gpui::AnyElement {
    let Some(entity) = view.upgrade() else { return div().into_any_element() };
    let this = entity.read(cx);
    let blocks = this.agent.read(cx).model().blocks_of(which).len();
    if ix >= blocks {
        let model = this.agent.read(cx).model();
        let tail = model.tail_of(which);
        return match tail.get(ix - blocks) {
            Some(TailItem::Working) => match model.working_row_of(which) {
                Some(row) => working_row(&row, Motion::step(cx)),
                None => div().into_any_element(),
            },
            Some(TailItem::Step(..)) => {
                // The startup steps come after the subagents' requests.
                let asked = tail.iter().take_while(|item| matches!(item, TailItem::Ask { .. })).count();
                let rows = model.startup_rows(cx.background_executor().now());
                match rows.get(ix - blocks - asked) {
                    Some(row) => startup_row(row, Motion::step(cx)),
                    None => div().into_any_element(),
                }
            }
            // A subagent's request in the main conversation (decision 4).
            Some(TailItem::Ask { thread, entry, .. }) => {
                match model.ask_rows().iter().find(|row| row.thread == *thread && row.entry == *entry) {
                    Some(row) => {
                        let handles: Vec<(SharedString, FocusHandle)> = this
                            .asks
                            .iter()
                            .filter(|((t, e, _), _)| t == thread && e == entry)
                            .map(|((_, _, option), handle)| (option.clone(), handle.clone()))
                            .collect();
                        let code_font = Settings::get(cx).font().family;
                        let boxes = this.input_boxes(Some(*thread), *entry);
                        let request = RequestKey { drawn_in: model.shown(), asker: Some(*thread), entry: *entry };
                        let guard = (&this.request_guard, request);
                        let always = this.agent.read(cx).model().always_allow_of(&row.block.body);
                        let element = ask_element(view.clone(), row, this.ask_lights(row), (&handles, always), &boxes, &code_font, guard);
                        chat_inset(ChatInset::Item { top: true, bottom: true }).child(element).into_any_element()
                    }
                    None => div().into_any_element(),
                }
            }
            None => div().into_any_element(),
        };
    }
    let Some(block) = this.agent.read(cx).model().blocks_of(which).get(ix).cloned() else { return div().into_any_element() };
    // Sent files, drawn by `sent.rs` from where the agent runs.
    if let BlockBody::Sent { caption, files } = &block.body {
        return sent::element(this, view, which, &block, caption.as_ref(), files, cx);
    }
    // The view's stops are the conversation shown's.
    let shown = this.agent.read(cx).model().shown_which() == which;
    // A permission's buttons' handles by option, a failure's by action.
    let handles: Vec<(SharedString, FocusHandle)> = this
        .permissions
        .iter()
        .filter(|((entry, _), _)| shown && *entry == block.entry)
        .map(|((_, option), handle)| (option.clone(), handle.clone()))
        .chain(
            this.failures
                .iter()
                .filter(|((entry, _), _)| which == Which::Main && *entry == block.entry)
                .map(|((_, action), handle)| (SharedString::from(action.word()), handle.clone())),
        )
        .collect();
    // A pending request's raw inputs' boxes.
    let boxes = if shown { this.input_boxes(None, block.entry) } else { Vec::new() };
    let code_font = Settings::get(cx).font().family;
    // The entry's parts' places in the dump's numbering, which its items'
    // names follow; only while names are recorded.
    let places: Rc<[PartPlace]> = if brindle_ui::hit_targets_enabled(cx) {
        this.agent.read(cx).model().part_places_of(which, block.entry).into()
    } else {
        Rc::from([])
    };
    // The row an attachment sheet was opened from holds the focus to give
    // back (gap G15).
    let row_focus = match this.row_from {
        Some((entry, index)) if which == Which::Main && entry == block.entry => Some((index, this.row_focus.clone())),
        Some(_) | None => None,
    };
    // The focus stop of a trimmed message's `Show whole message`
    // (OpenSpec change `agents-user-bubble-one-part`, decision 6).
    let message_focus = this.messages.iter().find(|(entry, _)| shown && *entry == block.entry).map(|(_, handle)| handle.clone());
    // A message's author and, on its first part while the tree is
    // active, its text.
    let model = this.agent.read(cx).model();
    // A placed attachment is spoken as its label, in its place.
    let (agent, text) = (model.agent_label(), (a11y_active && block.part == 0).then(|| model.message_copy_of(which, block.entry)).flatten());
    let speech = |from| message_speech(from, &agent, block.part == 0, a11y_active, text.as_deref());
    let speech = (speech(MessageFrom::User), speech(MessageFrom::Assistant));
    // A waiting question's card, from the view's controls (OpenSpec change
    // `agents-form-elicitation`, decision 10): the main conversation's
    // alone, whose questions the model keeps drafts for.
    let card = if let BlockBody::Question { message, summary: None } = &block.body
        && which == Which::Main
    {
        Some(question::card(view, this, block.entry, message, cx))
    } else {
        None
    };
    // A user message's Rewind and Fork, under its last part (OpenSpec
    // change `agents-air-session-management`, decision 10), as the model
    // says now; a subagent's messages offer neither.
    let actions = if block.last && model::user_part(&block.body) && which == Which::Main {
        this.agent.read(cx).model().message_actions(block.entry)
    } else {
        MessageActions::default()
    };
    let working = this.agent.read(cx).model().working_row_of(which).is_some();
    // A tool call's line: its own, a subagent's or a backgrounded
    // command's (decisions 6 and 7), as the records say now.
    let line = if let BlockBody::Tool { status, exit_failed, .. } = &block.body {
        this.agent.read(cx).model().tool_line(which, block.entry, (*status, *exit_failed, working))
    } else {
        ToolLine::Own
    };
    // The block's texts' part of the selection (`agents-chat-selection`).
    let selecting = Selecting {
        which,
        frame: this.selection_frame.clone(),
        slices: this.agent.read(cx).model().selection_of(which).slices(&block),
        link_tip: this.open_link_tip(which, (block.entry, block.part)),
        names: brindle_ui::hit_targets_enabled(cx),
    };
    let request = RequestKey { drawn_in: this.agent.read(cx).model().shown(), asker: None, entry: block.entry };
    let always = this.agent.read(cx).model().always_allow_of(&block.body);
    let body = card.unwrap_or_else(|| block_element(
        view.clone(),
        &block,
        Held { handles: &handles, always, boxes: &boxes, code_font, guard: (&this.request_guard, request) },
        actions,
        speech,
        (
            UserFocus { row: row_focus, message: message_focus },
            LineMotion { working, last: ix + 1 == blocks, step: Motion::step(cx) },
            this.open_citation((block.entry, block.part)).filter(|_| which == Which::Main),
            places,
            line,
            this.block_lights(which, &block, cx),
        ),
        selecting,
    ));
    let (top, bottom) = item_padding(&block);
    // An open step group's steps, each inset on its own (decision 5).
    let body = match block.inset {
        Inset::Step { first, last } => StepInset::new(first, last).child(body).into_any_element(),
        Inset::None => body,
    };
    chat_inset(ChatInset::Item { top, bottom }).child(body).into_any_element()
}

/// A subagent's pending request as the main conversation draws it
/// (`agents-breadcrumb-menus`, decision 4): the same `Confirmation` as a
/// main request, titled with the subagent's name (`Explore asks: Run
/// command?`), its call's detail inside it, its buttons stops of the zone's.
/// Only a person's press on a button answers it, naming its thread; its
/// `Show all` and copy buttons read the request, not an entry of main.
fn ask_element(
    view: WeakEntity<AgentView>,
    row: &AskRow,
    lights: Vec<PartLights>,
    (handles, always): (&[(SharedString, FocusHandle)], Option<AlwaysAllow>),
    boxes: &[InputBox],
    code_font: &SharedString,
    (guard, request): Guarding,
) -> gpui::AnyElement {
    let (thread, entry) = (row.thread, row.entry);
    let BlockBody::Permission { title, description, options, detail, spoken, call, .. } = &row.block.body else {
        return div().into_any_element();
    };
    let mut confirmation = Confirmation::new(
        ElementId::Name(format!("agent-ask-{}-{}", thread.0, entry.0).into()),
        title.clone(),
        ConfirmationState::Requested,
    )
    .tone(ConfirmationTone::Destructive)
    .spoken(spoken.clone())
    .hit_targets(move |option| hit_name(AgentStop::Ask(thread.0, entry.0, option.as_str().to_string())));
    if let Some((kind, review)) = call {
        confirmation = confirmation.icon(tool::tool_icon(*kind, *review));
    }
    if let Some(description) = description {
        confirmation = confirmation.description(description.clone());
    }
    for option in options.iter() {
        let mut action = ConfirmationAction::new(asked::option_label(&option.name)).incomplete(option.cut)
            .key(ItemKey::new(option.id.clone()))
            .variant(permission_variant(option.kind));
        if let Some((_, handle)) = handles.iter().find(|(own, _)| *own == option.id) {
            action = action.focus(handle);
        }
        confirmation = confirmation.action(action);
    }
    let id = |k| ElementId::Name(format!("agent-ask-detail-{}-{}-{k}", thread.0, entry.0).into());
    let parts = request_parts(&view, id, detail, lights, boxes, code_font, Some(thread));
    let confirmation = confirmation
        .when(!parts.is_empty(), |c| c.child(div().debug_selector(|| "agent-ask-detail".into()).flex().flex_col().children(parts)));
    let confirmation = brindle_option(confirmation, always.as_ref(), handles)
        .on_action(move |key: &ItemKey, _, cx| {
            let option = key.as_str().to_string();
            let editor = always.as_ref().is_some_and(|always| always.key == option);
            view.update(cx, |view, cx| match editor {
                true => view.open_rule_editor(Some(thread), entry, cx),
                false => view.agent.update(cx, |agent, cx| agent.answer_ask(thread, entry, &option, cx)),
            })
            .ok();
        });
    div().debug_selector(|| "agent-ask".into()).child(guard.over(confirmation, request)).into_any_element()
}

/// Brindle's own option, last in a pending request's row
/// (`agents-permission-rules`, decision 11), and why it is off when it is.
fn brindle_option(confirmation: Confirmation, always: Option<&AlwaysAllow>, handles: &[(SharedString, FocusHandle)]) -> Confirmation {
    let Some(always) = always else { return confirmation };
    let mut action = ConfirmationAction::new(ALWAYS_ALLOW)
        .key(ItemKey::new(always.key.clone()))
        .variant(permission_variant(PermissionKind::AllowAlways))
        .disabled(always.off.is_some());
    if let Some((_, handle)) = handles.iter().find(|(own, _)| *own == always.key) {
        action = action.focus(handle);
    }
    confirmation.when_some(always.off.clone(), |c, why| c.child(FieldDescription::new(why))).action(action)
}

/// The handles a user message's bubble tracks: the attachment row whose
/// sheet was opened from it (gap G15), with its index, and the `Show whole
/// message` button's stop.
#[derive(Clone)]
struct UserFocus {
    row: Option<(usize, FocusHandle)>,
    message: Option<FocusHandle>,
}

/// What a block's texts need to be selected (OpenSpec change
/// `agents-chat-selection`): the list they are drawn in, the frame they
/// record themselves in, the ranges the selection paints in them, the
/// block's open link tooltip, and whether hit targets are named.
struct Selecting {
    which: Which,
    frame: SelectionFrame<TextAt>,
    slices: Vec<(usize, Range<usize>)>,
    link_tip: Option<LinkKey>,
    names: bool,
}

impl Selecting {
    /// The frame's key of text `text` of block `(entry, part)`.
    fn key(&self, entry: EntryId, part: usize) -> impl Fn(usize) -> TextAt + 'static {
        let which = self.which;
        move |text| TextAt { which, place: Place::Chat, entry, part, text }
    }

    /// A press on text `press.text` of block `(entry, part)`, for the view.
    fn on_press(
        &self,
        view: &WeakEntity<AgentView>,
        entry: EntryId,
        part: usize,
    ) -> impl Fn(&TextPress, &mut Window, &mut App) + 'static {
        let (view, which) = (view.clone(), self.which);
        move |press, _, cx| {
            let at = ChatPoint { place: Place::Chat, entry, part, text: press.text, offset: press.offset };
            view.update(cx, |view, cx| view.press_text(which, at, press, cx)).ok();
        }
    }

    /// The range text 0 paints, for a block of one text.
    fn first(&self) -> Option<Range<usize>> {
        self.slices.iter().find(|(text, _)| *text == 0).map(|(_, range)| range.clone())
    }

    /// A response of block `(entry, part)` made selectable: its texts in
    /// the frame, their ranges, their presses, their names (`text:N.P.K`,
    /// a text `n` named `base + n` in part `group`), and its links'
    /// tooltips through the view.
    fn response(
        &self,
        view: &WeakEntity<AgentView>,
        response: Response,
        (entry, part): (EntryId, usize),
        (group, base): (usize, usize),
    ) -> Response {
        let (hover, which) = (view.clone(), self.which);
        let response = response
            .selectable(&self.frame, self.key(entry, part))
            .selected(self.slices.iter().cloned())
            .on_select_press(self.on_press(view, entry, part))
            .on_link_hover(move |key, _, cx| {
                hover.update(cx, |view, cx| view.hover_link(which, (entry, part), key, Instant::now(), cx)).ok();
            })
            .open_link_tooltip(self.link_tip);
        if self.names {
            response.text_targets(move |text| hit_name(AgentHit::Text(PartItem { entry: entry.0, part: group, index: base + text })))
        } else {
            response
        }
    }
}

/// What a block's trace line needs to move: whether the turn works,
/// whether the block is the conversation's last, and the motion clock's
/// step.
#[derive(Clone, Copy)]
struct LineMotion {
    working: bool,
    last: bool,
    step: u32,
}

impl LineMotion {
    /// A running line's spinner step and shimmer position for `title`.
    fn running(self, title: &str) -> (u32, f32) {
        (motion::spinner_step(self.step), motion::shimmer_position(self.step, title.chars().count()))
    }
}

/// The Earlier row's words.
const EARLIER_MESSAGES: &str = "Earlier messages";

/// The Earlier row (OpenSpec change `agents-log-paging` decision 11), the
/// scroller's top row, in the zone's tokens: "Earlier messages", with the
/// stepped loader while a page is on its way; after a failure, why,
/// pressable to ask again. It takes no focus: shift-pageup scrolls it into
/// view, which asks.
fn earlier_row(view: &WeakEntity<AgentView>, which: Which, cx: &mut App) -> gpui::AnyElement {
    let Some(entity) = view.upgrade() else { return div().into_any_element() };
    let this = entity.read(cx);
    let earlier = match which {
        Which::Main => this.earlier.clone(),
        Which::Subagent => this.subagent_earlier.clone(),
    };
    let agent = this.agent.downgrade();
    let marker = match earlier {
        // A subagent's log that lost entries and has none to fetch: the
        // trim marker, as it draws (a `Marker` separator; no dashed form),
        // no focus and nothing to press (decision 7).
        Earlier::None if which == Which::Subagent && this.subagent_trimmed.is_some() => {
            let words = model::trim_marker_words(this.subagent_trimmed.unwrap_or_default());
            return chat_inset(ChatInset::Marker)
                .child(Marker::new(words).variant(MarkerVariant::Separator).debug_selector("agent-trimmed"))
                .into_any_element();
        }
        Earlier::None => {
            return div().debug_selector(|| "agent-earlier".into()).into_any_element();
        }
        Earlier::Available { .. } => Marker::new(EARLIER_MESSAGES).variant(MarkerVariant::Separator),
        Earlier::Loading { .. } => Marker::new(EARLIER_MESSAGES)
            .variant(MarkerVariant::Separator)
            .spinner(motion::spinner_step(Motion::step(cx))),
        Earlier::Failed { why, .. } => Marker::new(format!("Earlier messages couldn't be loaded: {why}"))
            .variant(MarkerVariant::Separator)
            .icon(Icon::CircleAlert)
            .destructive(true)
            .on_press(move |_, cx| {
                agent
                    .update(cx, |agent, cx| match which {
                        Which::Main => agent.retry_fetch(cx),
                        Which::Subagent => agent.retry_subagent_fetch(cx),
                    })
                    .ok();
            }),
    };
    chat_inset(ChatInset::Marker)
        .child(marker.debug_selector("agent-earlier").hit_target(hit_name(AgentHit::Earlier)))
        .into_any_element()
}

/// The working row (decision 2): a marker, its words shimmering at the
/// motion clock's `step`.
fn working_row(row: &WorkingRow, step: u32) -> gpui::AnyElement {
    let text = row.text();
    let position = motion::shimmer_position(step, text.chars().count());
    chat_inset(ChatInset::Working).child(Marker::new(text).shimmer(position).debug_selector("agent-working")).into_any_element()
}

/// One step of the startup block (`agents-fast-start`, decision 8): a done
/// step is a check and its past-tense words; the running one a spinner and
/// its words shimmering, with its seconds once past one.
fn startup_row(row: &model::StepRow, step: u32) -> gpui::AnyElement {
    let marker = match row.state {
        model::StepState::Done => Marker::new(row.label.clone()).icon(Icon::Check),
        model::StepState::Running => {
            let text = match row.elapsed {
                Some(seconds) => format!("{} · {seconds} s", row.label),
                None => row.label.clone(),
            };
            let position = motion::shimmer_position(step, text.chars().count());
            Marker::new(text).spinner(motion::spinner_step(step)).shimmer(position)
        }
    };
    chat_inset(ChatInset::Working).child(marker.debug_selector("agent-startup")).into_any_element()
}

/// Rich-text `blocks` as a [`Response`] in `code_font`, its links acting
/// on ctrl ([`AgentView::press_link`]) and its code blocks' copy buttons
/// writing the clipboard.
fn response(
    view: WeakEntity<AgentView>,
    id: ElementId,
    blocks: impl IntoIterator<Item = Arc<RichBlock>>,
    code_font: SharedString,
) -> Response {
    Response::new(id, blocks)
        .code_font(code_font)
        .link_modifiers(Modifiers::control())
        .on_link({
            let view = view.clone();
            move |link, modifiers, _, cx| {
                let target = link.target.clone();
                view.update(cx, |view, cx| view.press_link(&target, modifiers, cx)).ok();
            }
        })
        // A citation acts on its target as a link does (decision 3).
        .on_citation(move |citation, modifiers, _, cx| {
            let target = citation.target.clone();
            view.update(cx, |view, cx| view.press_link(&target, modifiers, cx)).ok();
        })
        .on_copy_code(|text, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(text.to_string())))
}

/// A response's items' names in entry `entry`, as the dump numbers them
/// (`N.P.K`): the response's top-level block `b` is the entry's rendered
/// part `first + b`, at the place `places` gives it (a long table's or
/// list's later parts count on from the group's earlier ones).
fn item_names(entry: EntryId, first: usize, places: Rc<[PartPlace]>) -> impl Fn(ResponseTarget) -> SharedString + 'static {
    move |target| {
        let (ResponseTarget::CopyCode { block, index }
        | ResponseTarget::CopyTable { block, index, .. }
        | ResponseTarget::Link { block, index }
        | ResponseTarget::Citation { block, index }) = target;
        let place = places.get(first + block).copied().unwrap_or(PartPlace { group: first + block, ..PartPlace::default() });
        let item = |base: usize| PartItem { entry: entry.0, part: place.group, index: base + index };
        hit_name(match target {
            ResponseTarget::CopyCode { .. } => AgentHit::CopyCode(item(place.codes)),
            ResponseTarget::CopyTable { format: TableFormat::Markdown, .. } => AgentHit::CopyTableMarkdown(item(place.tables)),
            ResponseTarget::CopyTable { format: TableFormat::Html, .. } => AgentHit::CopyTableHtml(item(place.tables)),
            ResponseTarget::Link { .. } => AgentHit::Link(item(place.links)),
            ResponseTarget::Citation { .. } => AgentHit::Citation(item(place.citations)),
        })
    }
}

/// A table's copy button, pressed: the `copy.index`-th table of rendered
/// part `part` of agent message or thought `entry` of the conversation
/// `which` (the one drawn), as `copy.format` says,
/// to the clipboard as plain text. Built now, from the entry's text, and
/// not while drawing; a table the entry no longer has leaves the clipboard
/// alone (OpenSpec change `agents-table-copy`).
fn copy_table(view: &WeakEntity<AgentView>, which: Which, entry: EntryId, part: usize, copy: TableCopy, cx: &mut App) {
    let Some(view) = view.upgrade() else { return };
    let text = view.read(cx).agent.read(cx).model().table_copy(which, entry, part, copy.index, copy.format);
    if let Some(text) = text {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
    }
}

/// Writes the copy text of item `item` of tool call `entry` (a unified
/// diff, an output's text) to the clipboard.
/// `ask` is the subagent whose request the detail is, when it is one the
/// main conversation draws (`agents-breadcrumb-menus`, decision 4): its
/// entry is then in that subagent's log, and its copy text is the ask's.
fn copy_tool_item(view: &WeakEntity<AgentView>, ask: Option<ThreadId>, entry: EntryId, item: usize, cx: &mut App) {
    let Some(view) = view.upgrade() else { return };
    let model = view.read(cx).agent.read(cx).model();
    let text = match ask {
        Some(thread) => model.ask_copy_text(thread, entry, item),
        None => model.tool_copy_text(entry, item),
    };
    if let Some(text) = text {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
    }
}

/// `Show all` on a pending permission's detail: its call's sheet (OpenSpec
/// change `agents-ui-reference-gaps`, decision 5); on a subagent's request
/// in the main conversation, the subagent's conversation, where the call is
/// drawn whole.
fn show_all(view: &WeakEntity<AgentView>, ask: Option<ThreadId>, entry: EntryId, window: &mut Window, cx: &mut App) {
    view.update(cx, |view, cx| match ask {
        Some(thread) => view.show_conversation(Shown::Child(thread), window, cx),
        None => view.open_sheet(ZoneSheet::Tool { entry }, window, cx),
    })
    .ok();
}

/// A raw input that a pending request draws: in which conversation, whose
/// request it is there (`None`: that conversation's own), its entry in its
/// log, and which of its inputs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct InputKey {
    drawn_in: Shown,
    asker: Option<ThreadId>,
    entry: EntryId,
    of: InputOf,
}

impl InputKey {
    /// Its box's name as a stop.
    fn stop(&self) -> AgentStop {
        match self.asker {
            Some(thread) => AgentStop::AskInput(thread.0, self.entry.0, self.of.index()),
            None => AgentStop::PermissionInput(self.entry.0, self.of.index()),
        }
    }
}

/// The box of one of a request's raw inputs, and its stop's name.
struct InputBox {
    of: InputOf,
    area: ScrollAreaState,
    stop: AgentStop,
}

/// The parts of a pending request's `detail`, each under `id` of its place:
/// a raw input longer than [`tool::INPUT_LINES`] lines, as they wrap, in
/// its own of `boxes`, which scrolls (OpenSpec change
/// `agents-permission-input-scroll`), and the line of its length by the
/// buttons only while that box does; the rest as [`detail_element`] draws
/// them, each with its own of `lights`, which are in `detail`'s order. The
/// command and the raw inputs have none: they are drawn plain
/// (`agents-code-highlighting`, "Output and labels stay plain").
fn request_parts(
    view: &WeakEntity<AgentView>,
    id: impl Fn(usize) -> ElementId,
    detail: &[ShownPart],
    lights: Vec<PartLights>,
    boxes: &[InputBox],
    code_font: &SharedString,
    ask: Option<ThreadId>,
) -> Vec<gpui::AnyElement> {
    let lights = lights.into_iter().chain(std::iter::repeat_with(PartLights::default));
    detail
        .iter()
        .zip(lights)
        .enumerate()
        .filter_map(|(k, (shown, lights))| match &shown.part {
            DetailPart::Input { of, code, length } => {
                let block = CodeBlock::new(id(k), code.clone())
                    .font(code_font.clone())
                    .on_copy(|text, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(text.to_string())));
                Some(match boxes.iter().find(|input| input.of == *of) {
                    Some(InputBox { area, stop, .. }) => {
                        let title = format!("{}, {length}", code.label().cloned().unwrap_or_default());
                        let name = area.scrolls().then(|| hit_name(stop.clone()));
                        div().child(block.scroll_area(area, tool::INPUT_LINES, title)).maybe_hit_target(name).into_any_element()
                    }
                    None => block.into_any_element(),
                })
            }
            DetailPart::InputLength { of, text } => {
                let n = of.index();
                boxes.iter().any(|input| input.of == *of && input.area.scrolls()).then(|| {
                    div().debug_selector(move || format!("agent-input-length-{n}")).child(TraceText::new(text.clone())).into_any_element()
                })
            }
            // The muted line above the command, with the length of each
            // input above it whose box scrolls (`agents-permission-looks`).
            DetailPart::FromRequest { inputs } => {
                let scrolls = |of| boxes.iter().any(|input| input.of == of && input.area.scrolls());
                let long = inputs.iter().any(|(of, _)| scrolls(*of));
                let words = div()
                    .when(long, |d| d.debug_selector(|| "agent-from-request-long".into()))
                    .child(TraceText::new(asked::from_request_words(inputs, scrolls)));
                Some(div().debug_selector(|| "agent-from-request".into()).child(words).into_any_element())
            }
            DetailPart::Text { .. }
            | DetailPart::Diff { .. }
            | DetailPart::Output { .. }
            | DetailPart::Title { .. }
            | DetailPart::Report { .. }
            | DetailPart::Raw { .. }
            | DetailPart::Locations { .. }
            | DetailPart::Mark { .. } => Some(detail_element(view, id(k), shown, code_font, ask, lights)),
        })
        .collect()
}

/// One part of a tool call's detail (`agents-tool-content` decision 10):
/// a text item as a response, a run of a diff's lines as a [`Diff`], a run
/// of an output's or a raw value as a [`CodeBlock`], the locations as a
/// muted list, a mark in muted words.
/// A long diff or output in a permission shows its first or last lines
/// and `Show all`, which opens the call's sheet, where nothing is cut.
fn detail_element(
    view: &WeakEntity<AgentView>,
    id: ElementId,
    shown: &ShownPart,
    code_font: &SharedString,
    ask: Option<ThreadId>,
    lights: PartLights,
) -> gpui::AnyElement {
    let entry = shown.entry;
    match &shown.part {
        DetailPart::Text { .. } => response(view.clone(), id, shown.text.iter().cloned(), code_font.clone())
            .when_some(
                match lights {
                    PartLights::Text(codes) => Some(codes),
                    PartLights::Plain | PartLights::Diff(_) => None,
                },
                Response::code_highlights,
            )
            .into_any_element(),
        DetailPart::Diff { item, head, rows, more } => {
            let (copying, showing, item) = (view.clone(), view.clone(), *item);
            Diff::new(id, rows.iter().cloned())
                .font(code_font.clone())
                .when_some(
                    match lights {
                        PartLights::Diff(rows) => Some(rows),
                        PartLights::Plain | PartLights::Text(_) => None,
                    },
                    Diff::highlights,
                )
                .header(head.op.clone(), head.path.clone(), head.from.clone())
                .on_copy(move |_, cx| copy_tool_item(&copying, ask, entry, item, cx))
                .when(*more, |diff| diff.show_all(move |window, cx| show_all(&showing, ask, entry, window, cx)))
                .into_any_element()
        }
        DetailPart::Output { item, code, more, .. } => {
            let (copying, showing, item) = (view.clone(), view.clone(), *item);
            CodeBlock::new(id, code.clone())
                .size(CodeBlockSize::Sm)
                .font(code_font.clone())
                .on_copy(move |_, _, cx| copy_tool_item(&copying, ask, entry, item, cx))
                .when(*more, |block| block.show_all(move |window, cx| show_all(&showing, ask, entry, window, cx)))
                .into_any_element()
        }
        DetailPart::Title { code } => CodeBlock::new(id, code.clone())
            .font(code_font.clone())
            .on_copy(|text, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(text.to_string())))
            .into_any_element(),
        DetailPart::Report { item, code } => {
            let (view, item) = (view.clone(), *item);
            CodeBlock::new(id, code.clone())
                .font(code_font.clone())
                .on_copy(move |_, _, cx| copy_tool_item(&view, ask, entry, item, cx))
                .into_any_element()
        }
        DetailPart::Raw { code, .. } | DetailPart::Input { code, .. } => {
            CodeBlock::new(id, code.clone())
                .font(code_font.clone())
                .on_copy(|text, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(text.to_string())))
                .into_any_element()
        }
        // Nested location lines, muted, in the code family.
        DetailPart::Locations { lines } => div()
            .debug_selector(|| "agent-tool-locations".into())
            .flex()
            .flex_col()
            .children(lines.iter().map(|line| TraceText::new(line.clone()).font(code_font.clone())))
            .into_any_element(),
        DetailPart::Mark { text } => div().debug_selector(|| "agent-detail-mark".into()).child(TraceText::new(text.clone())).into_any_element(),
        DetailPart::InputLength { text, .. } => TraceText::new(text.clone()).into_any_element(),
        // `request_parts` draws it, since its words follow the boxes.
        DetailPart::FromRequest { inputs } => {
            TraceText::new(asked::from_request_words(inputs, |_| false)).into_any_element()
        }
    }
}

/// What a block's element takes of its view besides the block: the handles of
/// its buttons by option, Brindle's option on a pending request, its raw
/// inputs' boxes, the code font, and the guard over its request.
struct Held<'a> {
    handles: &'a [(SharedString, FocusHandle)],
    always: Option<AlwaysAllow>,
    boxes: &'a [InputBox],
    code_font: SharedString,
    guard: Guarding<'a>,
}

fn block_element(
    view: WeakEntity<AgentView>,
    block: &Block,
    Held { handles, always, boxes, code_font, guard: (guard, request) }: Held,
    actions: MessageActions,
    (as_user, as_agent): (Speech, Speech),
    (focus, motion, open_citation, places, line, lights): (
        UserFocus,
        LineMotion,
        Option<CitationKey>,
        Rc<[PartPlace]>,
        ToolLine,
        highlights::BlockLights,
    ),
    selecting: Selecting,
) -> gpui::AnyElement {
    let entry = block.entry;
    // The conversation the block is drawn in: an entry's number means its
    // own in each, so a copy reads this list's.
    let which = selecting.which;
    // The part's place in the dump's numbering, which its texts' names
    // count on from (`agents-chat-selection`).
    let place = places.get(block.part).copied().unwrap_or(PartPlace { group: block.part, ..PartPlace::default() });
    let names = |first: usize| item_names(entry, first, places.clone());
    let id = |what: &str| ElementId::Name(format!("agent-{what}-{}-{}", entry.0, block.part).into());
    // One part of a message: a later part is set apart from the one above
    // it as a response's blocks are (`gap-3`), inside the same bubble; one
    // continuing a long table or list as its rows or items are.
    let (gap, part) = (part_gap(block), block.part);
    let message = |view: WeakEntity<AgentView>, from: MessageFrom, content: gpui::AnyElement, under: Vec<gpui::AnyElement>| {
        let (author, spoken) = match from {
            MessageFrom::User => as_user.clone(),
            MessageFrom::Assistant => as_agent.clone(),
        };
        let (rewind_view, fork_view) = (view.clone(), view.clone());
        let copy = Button::icon_only(id("copy"), Icon::Copy, "Copy")
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::IconXs)
            .tooltip_for("Copy", None)
            .on_click(move |_, _, cx| {
                let Some(view) = view.upgrade() else { return };
                let text = view.read(cx).agent.read(cx).model().message_copy_of(which, entry);
                if let Some(text) = text {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                }
            });
        // Rewind and Fork (decision 10): Message's `MessageAction`s, a
        // ghost `icon-xs` button with a tooltip each, the copy button's size
        // (the user's decision; ui/README.md's constraints), no focus stops
        // (G9: the palette actions are the keyboard path).
        let rewind = actions.rewind.then(|| {
            Button::icon_only(id("rewind"), Icon::Undo2, REWIND_TO_HERE)
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::IconXs)
                .tooltip_for(REWIND_TO_HERE, None)
                .on_click(move |_, _, cx| {
                    let Some(view) = rewind_view.upgrade() else { return };
                    let agent = view.read(cx).agent.clone();
                    agent.update(cx, |agent, cx| agent.ask_rewind(entry, cx));
                })
                .hit_target(hit_name(AgentHit::Rewind(entry.0)))
        });
        let fork = actions.fork.then(|| {
            Button::icon_only(id("fork"), Icon::GitFork, FORK_FROM_HERE)
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::IconXs)
                .tooltip_for(FORK_FROM_HERE, None)
                .on_click(move |_, _, cx| {
                    let Some(view) = fork_view.upgrade() else { return };
                    let agent = view.read(cx).agent.clone();
                    agent.update(cx, |agent, cx| agent.fork(Some(entry), cx));
                })
                .hit_target(hit_name(AgentHit::Fork(entry.0)))
        });
        // The entry is named on its last part, whose footer holds the copy
        // button.
        Message::new(id("message"), from)
            .author(author)
            .spoken(spoken)
            .part(bubble_part(block.part, block.last))
            .child(
                chat_inset(ChatInset::Part(part_space(gap)))
                    .debug_selector(|| "agent-message-content".into())
                    .child(div().debug_selector(move || format!("agent-part {}-{part}", entry.0)).child(content)),
            )
            // A user message's trimmed text's note and button and its
            // attachments' rows, inside the same bubble under its text.
            .children(under)
            .action(
                div()
                    .debug_selector(|| "agent-message-copy".into())
                    .child(copy.hit_target(hit_name(AgentHit::CopyMessage(entry.0)))),
            )
            .when_some(rewind, |message, rewind| message.action(rewind))
            .when_some(fork, |message, fork| message.action(fork))
            .maybe_hit_target(block.last.then(|| hit_name(AgentHit::Entry(entry.0))))
    };
    match &block.body {
        // A user message is one bubble (OpenSpec change
        // `agents-user-bubble-one-part`): its text one selectable text
        // (`agents-chat-selection`), then, when it was trimmed, how many
        // lines are left and the button for the whole of it, then its
        // attachments' rows.
        BlockBody::UserText { text, shown, attached, chips } => {
            let text_hit = selecting.names.then(|| hit_name(AgentHit::Text(PartItem { entry: entry.0, part, index: 0 })));
            let content = if chips.is_empty() {
                SelectableText::new(id("user-text"), 0, text.clone())
                    .selected(selecting.first())
                    .on_press(selecting.on_press(&view, entry, part))
                    .frame(&selecting.frame, selecting.key(entry, part)(0))
                    .hit_target(text_hit)
                    .into_any_element()
            } else {
                // A placed attachment is a chip in the text, which opens
                // it as its listed item would (decision 7).
                let opens: Vec<usize> = chips.iter().map(|chip| chip.index).collect();
                let open = view.clone();
                ChipText::new(id("user-text"), 0, text.clone(), chips.iter().map(|chip| chip.label.clone()).collect())
                    .selected(selecting.first())
                    .on_press(selecting.on_press(&view, entry, part))
                    .on_chip(move |chip, window, cx| {
                        let Some(&index) = opens.get(chip) else { return };
                        open.update(cx, |view, cx| view.press_chip(entry, index, window, cx)).ok();
                    })
                    .frame(&selecting.frame, selecting.key(entry, part)(0))
                    .hit_target(text_hit)
                    .chip_targets(if selecting.names {
                        chips.iter().map(|chip| hit_name(AgentStop::Attachment(entry.0, chip.index))).collect()
                    } else {
                        Vec::new()
                    })
                    .into_any_element()
            };
            let space = |space| chat_inset(ChatInset::Part(space));
            let mut under = Vec::new();
            if let UserShown::Trimmed { more_lines, .. } = shown {
                under.push(
                    space(PartSpace::Block)
                        .child(Marker::new(model::more_lines_words(*more_lines)).debug_selector("agent-user-more"))
                        .into_any_element(),
                );
                let open = view.clone();
                let button = Button::new(id("show-message"), SHOW_WHOLE_MESSAGE)
                    .variant(ButtonVariant::Link)
                    .size(ButtonSize::Sm)
                    .when_some(focus.message.as_ref(), |button, handle| button.focus(handle))
                    .on_click(move |_, window, cx| {
                        open.update(cx, |view, cx| view.show_message(entry, window, cx)).ok();
                    })
                    .hit_target(hit_name(AgentStop::ShowMessage(entry.0)));
                under.push(
                    space(PartSpace::Item)
                        .debug_selector(|| "agent-show-message".into())
                        .child(div().flex().child(button))
                        .into_any_element(),
                );
            }
            let rows = attached.iter().map(|row| {
                let held = focus.row.as_ref().filter(|(index, _)| *index == row.index).map(|(_, handle)| handle.clone());
                attached_element(view.clone(), entry, row.index, &row.attachment, held)
            });
            // A message with attachments and no text starts with its first
            // row.
            let (content, rows) = if text.is_empty() && !attached.is_empty() {
                let mut rows = rows;
                (rows.next().unwrap_or(content), rows.collect::<Vec<_>>())
            } else {
                (content, rows.collect())
            };
            under.extend(rows.into_iter().map(|row| space(PartSpace::Block).child(row).into_any_element()));
            message(view, MessageFrom::User, content, under)
        }
        BlockBody::AgentPart { block: rich, .. } => {
            // Its citations' card is the zone's one (decision 3).
            let open = open_citation;
            let (hover, tables) = (view.clone(), view.clone());
            let content = response(view.clone(), id("response"), [rich.clone()], code_font)
                .when_some(lights.codes, Response::code_highlights)
                .on_copy_table(move |copy, _, cx| copy_table(&tables, which, entry, part, copy, cx))
                .hit_targets(names(block.part))
                .open_citation(open)
                .on_citation_hover(move |key, _, cx| {
                    hover.update(cx, |view, cx| view.hover_citation((entry, part), key, Instant::now(), cx)).ok();
                });
            let content = selecting.response(&view, content, (entry, part), (place.group, place.texts)).into_any_element();
            message(view, MessageFrom::Assistant, content, Vec::new())
        }
        BlockBody::Thought { blocks, open } => {
            // A thought's blocks are its rendered parts, one to one.
            let tables = view.clone();
            let content = response(view.clone(), id("thought-response"), blocks.iter().cloned(), code_font)
                .when_some(lights.codes, Response::code_highlights)
                .on_copy_table(move |copy, _, cx| copy_table(&tables, which, entry, copy.block, copy, cx))
                .hit_targets(names(0));
            let content = selecting.response(&view, content, (entry, part), (0, 0));
            // Streaming: the conversation's last block while the turn works.
            Reasoning::new(id("thought"), *open)
                .hit_target(hit_name(AgentHit::Thought(entry.0)))
                .when(motion.working && motion.last, |thought| {
                    let (step, position) = motion.running(brindle_ui::THINKING);
                    thought.running(step, position)
                })
                .on_toggle(move |_, _, cx| {
                    view.update(cx, |view, cx| view.agent.update(cx, |agent, cx| agent.toggle_thought(entry, cx))).ok();
                })
                .child(content)
                .into_any_element()
        }
        // Its title is `tool::line_title`'s (a command's description when it
        // has one); an MCP or skill call's icon is its hint's.
        BlockBody::Tool { kind, title, hint, status, summary, review, exit_failed, state, answer, ruled } => {
            // A subagent's line (decision 6): lucide `bot`, the subagent's
            // state, a press showing its conversation; a backgrounded
            // command's (decision 7): its task's state. Either's words
            // after the call's summary.
            let own = tool::trace_status(*status, *exit_failed, motion.working);
            let press = line.press(*state);
            let (icon, status, words) = match line {
                ToolLine::Own => (tool::line_icon(*kind, *review, *hint), own, None),
                ToolLine::Subagent(line) => (Icon::Bot, line.status, line.description),
                ToolLine::Background(line) => (tool::line_icon(*kind, *review, *hint), line.status, line.description),
                // A SendMessage call a message entry names (decision 6a):
                // its row is that entry's line, whose press shows the
                // subagent, and the call's own status, result and details
                // aren't shown.
                ToolLine::Messaged { thread, name, task } => {
                    return conversation_line(
                        view,
                        (id("tool"), hit_name(AgentHit::Tool(entry.0))),
                        (thread, tool::messaged_title(&name), task),
                        (TraceStatus::Plain, None, motion),
                    );
                }
            };
            let summary = match (crate::agent::model::line_summary(answer.as_ref(), summary.as_ref()), words) {
                (Some(summary), Some(words)) => Some(SharedString::from(format!("{summary} \u{b7} {words}"))),
                (summary, words) => summary.or(words),
            };
            Tool::new(TraceIcon::Icon(icon), title.clone(), status)
                .id(id("tool"))
                .when_some(summary, |tool, summary| tool.summary(summary))
                .when_some(ruled.clone(), Tool::below)
                .shimmer(motion.running(title).1)
                // A press shows the subagent's conversation; on any other
                // line it opens its detail in the zone's sheet (decision 5),
                // or a backgrounded line's task's sheet until the call has
                // something to show (decision 7).
                .map(|tool| match press {
                    LinePress::Conversation(thread) => tool.opens_sheet(move |window, cx| {
                        view.update(cx, |view, cx| view.show_conversation(Shown::Child(thread), window, cx)).ok();
                    }),
                    LinePress::CallSheet => tool.opens_sheet(move |window, cx| {
                        view.update(cx, |view, cx| view.open_sheet(ZoneSheet::Tool { entry }, window, cx)).ok();
                    }),
                    LinePress::TaskSheet(id) => tool.opens_sheet(move |window, cx| {
                        view.update(cx, |view, cx| view.open_sheet(ZoneSheet::Task { id: id.clone() }, window, cx)).ok();
                    }),
                    LinePress::Nothing => tool,
                })
                .hit_target(hit_name(AgentHit::Tool(entry.0)))
                .into_any_element()
        }
        // `description` (the agent's reason, then the call's summary) in
        // Confirmation's description slot.
        BlockBody::Permission { title, description, options, outcome, ruled, detail, spoken, call, .. } => {
            let state = match outcome {
                Some(PermissionOutcome::Ruled { by, .. }) => {
                    let label = ruled.clone().unwrap_or_default();
                    match by.decision() {
                        RuleDecision::Allow => ConfirmationState::Accepted { label },
                        RuleDecision::Deny => ConfirmationState::Rejected { label },
                    }
                }
                None => ConfirmationState::Requested,
                Some(PermissionOutcome::Selected { option }) => match options.iter().find(|o| o.id.as_ref() == option) {
                    Some(chosen) if allows(chosen.kind) => ConfirmationState::Accepted { label: chosen.name.clone() },
                    Some(chosen) => ConfirmationState::Rejected { label: chosen.name.clone() },
                    None => ConfirmationState::Accepted { label: option.clone().into() },
                },
                Some(PermissionOutcome::Cancelled) => ConfirmationState::Cancelled,
                Some(PermissionOutcome::AllowedByBrindle { .. }) => ConfirmationState::Accepted { label: ALLOWED_BY_BRINDLE.into() },
            };
            // Drawn as a risk while pending; the component draws an
            // answered one plain whatever its tone.
            let mut confirmation = Confirmation::new(id("permission"), title.clone(), state)
                .tone(ConfirmationTone::Destructive)
                .label_below(ruled.is_some())
                .spoken(spoken.clone())
                .hit_targets(move |option| hit_name(AgentStop::Permission(entry.0, option.as_str().to_string())));
            // Its media is the call's icon (decision 2); the destructive
            // tone's warning icon takes its place while pending.
            if let Some((kind, review)) = call {
                confirmation = confirmation.icon(tool::tool_icon(*kind, *review));
            }
            if let Some(description) = description {
                confirmation = confirmation.description(description.clone());
            }
            for option in options.iter().filter(|_| outcome.is_none()) {
                let mut action = ConfirmationAction::new(asked::option_label(&option.name)).incomplete(option.cut)
                    .key(ItemKey::new(option.id.clone()))
                    .variant(permission_variant(option.kind));
                if let Some((_, handle)) = handles.iter().find(|(own, _)| *own == option.id) {
                    action = action.focus(handle);
                }
                confirmation = confirmation.action(action);
            }
            // A pending request shows its call's detail inside its alert,
            // between the title and the buttons.
            let id = |k| ElementId::Name(format!("agent-permission-detail-{}-{k}", entry.0).into());
            let parts = request_parts(&view, id, detail, lights.parts, boxes, &code_font, None);
            let confirmation = guard.over(confirmation, request).when(!parts.is_empty(), |c| {
                c.child(div().debug_selector(|| "agent-permission-detail".into()).flex().flex_col().children(parts))
            });
            brindle_option(confirmation, always.as_ref(), handles)
                .on_action(move |key: &ItemKey, _, cx| {
                    let option = key.as_str().to_string();
                    let editor = always.as_ref().is_some_and(|always| always.key == option);
                    view.update(cx, |view, cx| match editor {
                        true => view.open_rule_editor(None, entry, cx),
                        false => view.agent.update(cx, |agent, cx| agent.answer(entry, &option, cx)),
                    })
                    .ok();
                })
                .into_any_element()
        }
        // A run of steps' summary (OpenSpec change `agents-tool-steps`): AI
        // Elements' Chain of Thought, running on the motion clock while it
        // stands for the working row; a press opens or closes the group.
        BlockBody::Steps { title, description, tone, open, key } => {
            let key = *key;
            let named = hit_name(AgentHit::Steps(key.0));
            let summary = ChainOfThought::new(id("steps"), title.clone(), *open)
                .when_some(description.clone(), |summary, description| summary.description(description))
                .on_toggle(move |_, _, cx| {
                    view.update(cx, |view, cx| view.agent.update(cx, |agent, cx| agent.toggle_step_group(key, cx))).ok();
                });
            match tone {
                SummaryTone::Running => {
                    let (step, position) = motion.running(title);
                    summary.running(step, position)
                }
                SummaryTone::Waiting => summary.waiting(),
                SummaryTone::Failed => summary.failed(true),
                SummaryTone::Done => summary,
            }
            .hit_target(named)
            .into_any_element()
        }
        BlockBody::Notice { level, text } => {
            let (icon, destructive) = notice_marker(*level);
            Marker::new(text.clone())
                .icon(icon)
                .destructive(destructive)
                .debug_selector("agent-notice")
                .into_any_element()
        }
        // An Alert (decision 7): an error's destructive variant with
        // `circle-alert`, a warning's default one with `triangle-alert`,
        // its details as the description, and the buttons it shows now in
        // its action slot, each a stop of the zone's.
        BlockBody::Failure { severity, title, details, actions } => {
            let (variant, icon) = failure_look(*severity);
            let named = actions.clone();
            let mut alert = UiAlert::new(id("failure"), title.clone()).variant(variant).icon(icon).hit_targets(
                move |key| match named.iter().find(|action| action.word() == key.as_str()) {
                    Some(action) => hit_name(AgentStop::Failure(entry.0, failure_word(*action))),
                    None => key.as_str().to_string().into(),
                },
            );
            if let Some(details) = details {
                alert = alert.description(details.clone());
            }
            for action in actions {
                let mut button = AlertAction::new(action.label()).key(action.word());
                if let Some((_, handle)) = handles.iter().find(|(own, _)| own.as_ref() == action.word()) {
                    button = button.focus(handle);
                }
                alert = alert.action(button);
            }
            let actions = actions.clone();
            div()
                .debug_selector(|| "agent-failure".into())
                .child(alert.on_action(move |key: &ItemKey, _, cx| {
                    let Some(action) = actions.iter().find(|action| action.word() == key.as_str()).copied() else {
                        return;
                    };
                    view.update(cx, |view, cx| view.failure_action(action, cx)).ok();
                }))
                .into_any_element()
        }
        // A separator Marker (decision 11): a spinner and its words
        // shimmering while it runs, destructive once failed; with a summary
        // its words open it in the zone's sheet.
        BlockBody::Compaction { line, tone, summary } => {
            let marker = Marker::new(line.clone()).variant(MarkerVariant::Separator).debug_selector("agent-compaction");
            let marker = match tone {
                CompactionTone::Running => {
                    let (step, position) = motion.running(line);
                    marker.spinner(step).shimmer(position)
                }
                CompactionTone::Plain => marker,
                CompactionTone::Destructive => marker.destructive(true),
            };
            let marker = if *summary {
                marker.on_press(move |window, cx| {
                    view.update(cx, |view, cx| view.open_sheet(ZoneSheet::Compaction { entry }, window, cx)).ok();
                })
            } else {
                marker
            };
            div().id(("agent-compaction", entry.0 as usize)).child(marker).into_any_element()
        }
        BlockBody::Relayed { line, .. } => {
            // Indented under its line as trace content; a press opens the
            // whole text in the zone's sheet (G18). No focus (G9).
            let marker = Marker::new(line.clone())
                .icon(Icon::CornerDownRight)
                .truncate()
                .debug_selector("agent-relayed")
                .on_press(move |window, cx| {
                    view.update(cx, |view, cx| view.open_sheet(ZoneSheet::Relayed { entry }, window, cx)).ok();
                });
            // Its own id, so each line's press is its own.
            div().id(("agent-relayed", entry.0 as usize)).child(TraceContent::new().child(marker)).into_any_element()
        }
        // A commentary step (OpenSpec change `agents-air-codex`, decision
        // 4): a trace line with `message-square`, its title truncating, a
        // press opening the whole text in the zone's sheet. No focus, as a
        // tool line's.
        BlockBody::Commentary { line } => TraceLine::new(TraceIcon::Icon(Icon::MessageSquare), line.clone())
            .id(id("commentary"))
            .opens_sheet(move |window, cx| {
                view.update(cx, |view, cx| view.open_sheet(ZoneSheet::Commentary { entry }, window, cx)).ok();
            })
            .hit_target(hit_name(AgentHit::Commentary(entry.0)))
            .into_any_element(),
        // An answered question's row (OpenSpec change
        // `agents-form-elicitation`, decision 10); a waiting one's card is
        // drawn by `render_block`, from the view's controls.
        BlockBody::Question { message, summary: Some(summary) } => question::summary_row(entry, message, summary),
        BlockBody::Question { summary: None, .. } => div().into_any_element(),
        // Drawn by `render_block` from where the agent runs (`sent.rs`).
        BlockBody::Sent { .. } => div().into_any_element(),
        // A subagent's start line and a line where it was messaged
        // (OpenSpec change `agents-subagent-spawn-line`, decisions 5 and 6).
        BlockBody::Subagent { thread, name, task, status, description } => conversation_line(
            view,
            (id("subagent"), hit_name(AgentHit::Subagent(entry.0))),
            (*thread, name.clone(), task.clone()),
            (*status, description.clone(), motion),
        ),
        BlockBody::SubagentMessage { thread, name, task } => conversation_line(
            view,
            (id("subagent-message"), hit_name(AgentHit::SubagentMessage(entry.0))),
            (*thread, tool::messaged_title(name), task.clone()),
            (TraceStatus::Plain, None, motion),
        ),
    }
}

/// A line that shows a subagent's conversation when pressed (OpenSpec change
/// `agents-subagent-spawn-line`, decisions 5 to 7): the Subagent pattern's
/// trace line with lucide `bot`, the `title`, the subagent's state in words
/// as its description and its `status`; the `task` as one muted line beneath
/// it, cut with an ellipsis, in the content a trace line opens (the pattern's
/// details variant). Neither takes focus: Next and Previous Subagent reach
/// the subagent from the keyboard.
fn conversation_line(
    view: WeakEntity<AgentView>,
    (id, hit): (ElementId, SharedString),
    (thread, title, task): (ThreadId, SharedString, Option<SharedString>),
    (status, description, motion): (TraceStatus, Option<SharedString>, LineMotion),
) -> gpui::AnyElement {
    let open = {
        let view = view.clone();
        move |window: &mut Window, cx: &mut App| {
            view.update(cx, |view, cx| view.show_conversation(Shown::Child(thread), window, cx)).ok();
        }
    };
    let line = Tool::new(TraceIcon::Icon(Icon::Bot), title.clone(), status)
        .id(id.clone())
        .when_some(description, |tool, words| tool.summary(words))
        .shimmer(motion.running(&title).1)
        .opens_sheet(open.clone())
        .hit_target(hit);
    let Some(task) = task else { return line.into_any_element() };
    // The task is the line's description for assistive technology, and the
    // text under it a press like the line's, no second button.
    let line = line.also_described(task.clone());
    let task = Marker::new(task).truncate().debug_selector("agent-subagent-task").repeats_a_press().on_press(open);
    div()
        .child(line)
        .child(div().id((id, "task")).child(TraceContent::new().child(task)))
        .into_any_element()
}

/// A citation in the conversation: its block's entry and part, and its key
/// in that block's response; or a link with a tooltip, keyed so
/// (`agents-chat-selection`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CitedAt<K = CitationKey> {
    entry: EntryId,
    part: usize,
    key: K,
}

/// The items in view of each of the zone's two conversations, as their
/// scrollers last said: refreshed by a frame that changed them, and read
/// again after a splice, which may change what is at the same place.
#[derive(Debug, Default)]
struct InView {
    main: Range<usize>,
    subagent: Range<usize>,
}

impl InView {
    fn of(&self, which: Which) -> Range<usize> {
        match which {
            Which::Main => self.main.clone(),
            Which::Subagent => self.subagent.clone(),
        }
    }

    fn set(&mut self, which: Which, in_view: Range<usize>) {
        match which {
            Which::Main => self.main = in_view,
            Which::Subagent => self.subagent = in_view,
        }
    }
}

/// One of the conversation's selectable texts as the frame records it
/// (OpenSpec change `agents-chat-selection`, decision 4): the list it is
/// drawn in, where it is (the conversation, or the zone's sheet), its
/// block's entry and part, and its index in the block's walk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TextAt {
    which: Which,
    place: Place,
    entry: EntryId,
    part: usize,
    text: usize,
}

/// The zone's one citation card after the pointer comes over citation
/// `key` of block `at` (`Some`) or leaves that block's (`None`), at `now`:
/// another citation starts the card again, closed; leaving a block that
/// isn't the card's changes nothing. A link's tooltip follows the same
/// rule. Pure.
fn citation_hover<K: Copy + PartialEq>(
    citation: Option<CitedAt<K>>,
    card: HoverCardState,
    at: (EntryId, usize),
    key: Option<K>,
    now: Instant,
) -> (Option<CitedAt<K>>, HoverCardState) {
    match key {
        Some(key) => {
            let over = CitedAt { entry: at.0, part: at.1, key };
            let card = if citation == Some(over) { card } else { HoverCardState::closed(now) };
            (Some(over), card.hover(true, now))
        }
        None if citation.is_some_and(|cited| (cited.entry, cited.part) == at) => (citation, card.hover(false, now)),
        None => (citation, card),
    }
}

/// A relayed text's sheet's title (G18).
const RELAYED_TITLE: &str = "Sent by the agent";

/// A trimmed user message's button, which opens it whole in the zone's
/// sheet (OpenSpec change `agents-user-bubble-one-part`, decision 6).
const SHOW_WHOLE_MESSAGE: &str = "Show whole message";

/// A user message's sheet's title, and its footer's copy button's words.
pub const MESSAGE_TITLE: &str = "Your message";
const COPY_MESSAGE: &str = "Copy";

/// A compaction's summary's sheet's title (OpenSpec change
/// `agents-air-extensions`, decision 11).
pub const COMPACTION_TITLE: &str = "Compaction summary";

/// A commentary's sheet's title (OpenSpec change `agents-air-codex`,
/// decision 4).
pub const COMMENTARY_TITLE: &str = "Commentary";

/// Which of the line's two menus a choice came from.
#[derive(Clone, Copy)]
enum BackgroundMenu {
    Conversation,
    Tasks,
}

/// One item of a tool call's or a relayed text's sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
enum SheetItem {
    /// Text whole and plain.
    Text(SharedString),
    /// User message `entry`, whole, as one selectable text (OpenSpec change
    /// `agents-user-bubble-one-part`, decision 6). The list's own shared
    /// string: `SharedString`'s `==` compares the pointers first, so a
    /// still message costs a pointer compare, not a scan of a pasted
    /// megabyte.
    Message(EntryId, SharedString),
    /// One part of a tool call's whole detail.
    Part(ShownPart),
}

/// The description of a user message's sheet from its items: its line count
/// and size (`1,024 lines · 64 KiB`); `None` for any other sheet. Worked out
/// when the items change, never in `render`.
fn message_description(items: &[SheetItem]) -> Option<SharedString> {
    match items {
        [SheetItem::Message(_, text)] => Some(model::message_size_words(text).into()),
        [] | [SheetItem::Text(_) | SheetItem::Message(..) | SheetItem::Part(_), ..] => None,
    }
}

/// The sheet's item `ix`.
fn render_sheet_item(view: &WeakEntity<AgentView>, ix: usize, cx: &mut App) -> gpui::AnyElement {
    let Some(entity) = view.upgrade() else { return div().into_any_element() };
    match entity.read(cx).sheet_items.get(ix) {
        Some(SheetItem::Text(text)) => div().debug_selector(|| "agent-sheet-text".into()).child(text.clone()).into_any_element(),
        // Selectable: a press starts the zone's one selection in the sheet.
        Some(SheetItem::Message(entry, text)) => {
            let (entry, text) = (*entry, text.clone());
            let this = entity.read(cx);
            let which = this.agent.read(cx).model().shown_which();
            let selected = this.agent.read(cx).model().sheet_selection(which, entry, text.len());
            let key = TextAt { which, place: Place::Sheet, entry, part: 0, text: 0 };
            let pressed = view.clone();
            let content = SelectableText::new(ElementId::Name(format!("agent-sheet-message-{}", entry.0).into()), 0, text)
                .selected(selected)
                .on_press(move |press, _, cx| {
                    let at = ChatPoint { place: Place::Sheet, entry, part: 0, text: press.text, offset: press.offset };
                    pressed.update(cx, |view, cx| view.press_text(which, at, press, cx)).ok();
                })
                .frame(&this.selection_frame, key);
            div().debug_selector(|| "agent-sheet-text".into()).child(content).into_any_element()
        }
        Some(SheetItem::Part(shown)) => {
            let shown = shown.clone();
            let code_font = Settings::get(cx).font().family;
            // Keyed by its call, so one call's parts never share another's
            // state.
            let id = ElementId::Name(format!("agent-sheet-part-{}-{ix}", shown.entry.0).into());
            let lights = entity.read(cx).part_lights(&shown, cx);
            div()
                .debug_selector(|| "agent-sheet-part".into())
                .child(detail_element(view, id, &shown, &code_font, None, lights))
                .into_any_element()
        }
        None => div().into_any_element(),
    }
}

/// The tallest an image row's picture is drawn, in rems (`agents-prompt-images`).
const PICTURE_HEIGHT: f32 = 24.;

/// A user message's attachment, inside its bubble under its text (OpenSpec
/// changes `agents-prompt-context`, decision 9, and `agents-prompt-images`):
/// a link as an `sm` Attachment, its path the description; a kept text or
/// image as one with its size, which a press opens in the zone's sheet and
/// a second press closes (gap G15). The press focuses the row, which is no
/// tab stop, so closing the sheet gives focus back to it (`row_focus`: the
/// handle of the row the sheet was opened from).
fn attached_element(
    view: WeakEntity<AgentView>,
    entry: EntryId,
    index: usize,
    attachment: &Attachment,
    row_focus: Option<FocusHandle>,
) -> gpui::AnyElement {
    let id = |what: &str| ElementId::Name(format!("agent-attached-{what}-{}-{index}", entry.0).into());
    let shown = |icon: Icon, name: String, detail: String| {
        UiAttachment::new(id("attachment"), icon, name).description(detail).size(AttachmentSize::Sm)
    };
    let row = match attachment {
        Attachment::Link { path, name, .. } => div()
            .debug_selector(|| "agent-attached-link".into())
            .flex()
            .child(shown(Icon::FileText, name.clone(), path.clone()))
            .into_any_element(),
        Attachment::Text { name, bytes, .. } | Attachment::Image { name, bytes, .. } => {
            let (icon, detail, selector) = match attachment {
                Attachment::Image { kind, .. } => (Icon::Image, format!("{kind} · {}", model::size(*bytes)), "agent-attached-image"),
                Attachment::Text { .. } | Attachment::Link { .. } => (Icon::Terminal, model::size(*bytes), "agent-attached-text"),
            };
            div()
                .id(id("row"))
                .debug_selector(move || selector.into())
                .flex()
                .cursor_pointer()
                .when_some(row_focus, |row, handle| row.track_focus(&handle))
                .child(shown(icon, name.clone(), detail))
                // The press takes no focus from the zone's press rule: the
                // row's own handler focuses what it should.
                .on_mouse_down(gpui::MouseButton::Left, |_, window, _| window.prevent_default())
                .on_click(move |_, window, cx| {
                    view.update(cx, |view, cx| view.press_attached(entry, index, window, cx)).ok();
                })
                .into_any_element()
        }
    };
    row.hit_target(hit_name(AgentStop::Attachment(entry.0, index))).into_any_element()
}

/// The open attachment's sheet content (gap G15): its text as code (its
/// first 256 KiB, with a line saying how long the whole is) or its picture
/// scaled whole into the sheet's width and at most [`PICTURE_HEIGHT`] tall,
/// how much came while it loads, or why it is gone or can't be drawn.
fn attached_sheet_content(
    name: &str,
    state: &AttachedState,
    picture: Option<Arc<gpui::Image>>,
    code_font: &SharedString,
    lights: Option<brindle_ui::CodeHighlight>,
) -> Vec<gpui::AnyElement> {
    let words = |text: String| Marker::new(text).into_any_element();
    match state {
        AttachedState::Closed => Vec::new(),
        AttachedState::Loading { got, total } => vec![words(model::loading_text(*got, *total))],
        AttachedState::Text { text, total } => {
            let code = CodeBlock::new("agent-attached-code", Code::new(Some(name.to_string().into()), text.clone()))
                .size(CodeBlockSize::Sm)
                .font(code_font.clone())
                .when_some(lights, CodeBlock::highlight)
                .on_copy(|text, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(text.to_string())))
                .into_any_element();
            let line = model::long_text_line(text.len() as u64, *total)
                .map(|line| Marker::new(line).debug_selector("agent-attached-long").into_any_element());
            std::iter::once(code).chain(line).collect()
        }
        AttachedState::Image(bytes) => vec![picture_element("agent-attached-picture".into(), bytes, picture)],
        AttachedState::Gone(why) => vec![words(why.clone())],
        AttachedState::Undrawable => vec![words(model::UNDRAWABLE.into())],
    }
}

/// An open image row's picture: a box as tall as the image, at most
/// [`PICTURE_HEIGHT`], laid out from its header so nothing moves when GPUI
/// has decoded it, the image scaled whole into it and never up. Empty
/// while its picture is built.
fn picture_element(id: ElementId, bytes: &model::Bytes, picture: Option<Arc<gpui::Image>>) -> gpui::AnyElement {
    let most = gpui::rems(PICTURE_HEIGHT);
    let height = match crate::agent::transcript::image_size(&bytes.0) {
        // Its height in the zone's pixels, but no taller than the most.
        Some((_, height)) => gpui::DefiniteLength::from(gpui::px(height as f32)),
        None => most.into(),
    };
    div()
        .id(id)
        .debug_selector(|| "agent-attached-picture".into())
        .w_full()
        .h(height)
        .max_h(most)
        .when_some(picture, |d, picture| {
            d.child(gpui::StyledImage::object_fit(gpui::img(picture).size_full(), gpui::ObjectFit::ScaleDown))
        })
        .into_any_element()
}

impl Render for AgentView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The first frame whose input takes keystrokes: the time is stamped
        // once that frame is out.
        if !self.typable_asked && !matches!(self.agent.read(cx).model().prompt_status(), PromptStatus::Disabled(_)) {
            self.typable_asked = true;
            let agent = self.agent.downgrade();
            window.on_next_frame(move |_, cx| {
                agent.update(cx, |agent, cx| agent.mark_typable(cx)).ok();
            });
        }
        // The first frame that draws a user message's sheet: the time since
        // the press is logged once that frame is out, as the typable stamp
        // above is (OpenSpec change `agents-user-bubble-one-part`, decision
        // 5).
        if let Some((entry, from)) = self.sheet_opening.take()
            && self.agent.read(cx).model().sheet() == (ZoneSheet::Message { entry })
        {
            window.on_next_frame(move |_, _| log::debug!("{}", model::opened_line(entry, from.elapsed())));
        }
        // The texts this frame draws record themselves as they paint
        // (`agents-chat-selection`, decision 4).
        self.selection_frame.clear();
        self.request_guard.begin();
        self.highlighting.begin_draw();
        let model = self.agent.read(cx).model();
        // While a drag is held, it follows the pointer anywhere in the
        // window, and ends wherever the button comes up.
        let dragging = model.selection_of(model.shown_which()).dragging().then(|| drag_listeners(cx.weak_entity()));
        let endpoint = self.agent.read(cx).names().1;
        let banner = model.banner(&endpoint);
        let notes: Vec<String> = model.notes().map(str::to_string).collect();
        let alert = self.alert(cx);
        let login = self.login_row(cx.weak_entity(), cx);
        let plans = self.plans(cx.weak_entity(), cx);
        let line = self.line(window, cx);
        let family = Settings::get(cx).ui_font_family();
        // A subagent's conversation in its own scroller, the main one's kept
        // hidden with its place; no prompt input while it shows (decision
        // 13), its conversation the zone's stop in the input's place.
        let subagent = self.agent.read(cx).model().shown_which() == Which::Subagent;
        let waiting = self.agent.read(cx).waiting(cx);
        let conversation = match (waiting, self.choosing_screen(cx.weak_entity(), cx)) {
            (Some(waiting), _) => div()
                .debug_selector(|| "agent-waiting".into())
                .size_full()
                .child(crate::terminal_view::waiting::overlay(&waiting))
                .into_any_element(),
            (None, Some(screen)) => screen.into_any_element(),
            (None, None) if subagent => div()
                .debug_selector(|| "agent-subagent-conversation".into())
                .track_focus(&self.conversation_focus)
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .child(self.subagent_scroller.clone())
                .into_any_element(),
            (None, None) => self.scroller.clone().into_any_element(),
        };
        let prompt = (!subagent).then(|| {
            drop_frame::<ExternalPaths>(cx).debug_selector(|| "agent-prompt-drop".into()).child(self.prompt.clone())
        });
        let prompt_handle = self.home_focus(cx);
        let guarded_frame = self.end_guarded_frame(cx);
        let sheet = self.sheet(cx);
        let image = sent::image_view(self, cx);
        // The zone's surface: the scope's set (the zone's tokens), and its
        // text size as the rem the components inside are sized in, so they
        // follow the zone (the profile's font size, else the terminal's)
        // rather than the chrome.
        ChatSurface::new(self.font_size(cx), family, cx)
            .key_context("AgentZone")
            // The zone's press rule (OpenSpec change
            // `agents-zone-focus-and-scroll` decision 1): a press, of any
            // button, that no control under it took focuses the prompt. A
            // control that takes focus (the text area, a permission's,
            // the login row's or the queue row's buttons, stop, Continue)
            // has already focused itself and prevented the default, so
            // this does nothing for it; bubble listeners run child first.
            // Without this, the zone tree's tracked focus would take the
            // press and leave the keyboard in no stop.
            // A press that no text took clears the conversation's selection
            // (`agents-chat-selection`, decision 10).
            .capture_any_mouse_down(cx.listener(|this, _, _, _| {
                this.last_paste = None;
                // A press of the pointer is no key's repeat.
                this.held_key.released();
            }))
            .capture_key_up(cx.listener(|this, _, _, _| this.held_key.released()))
            .on_any_mouse_down({
                let view = cx.weak_entity();
                move |_, window, cx| {
                    if !window.default_prevented() {
                        brindle_ui::focus_from_pointer(&prompt_handle, window, cx);
                    }
                    view.update(cx, |view, cx| view.press_landed(cx)).ok();
                }
            })
            // A press and release inside one frame come up before the
            // drag's window listeners are drawn: the zone ends the drag.
            .on_mouse_up(gpui::MouseButton::Left, cx.listener(|this, _, _, cx| this.release_selection(cx)))
            .on_action(cx.listener(Self::copy_selection))
            .on_action(cx.listener(Self::submit))
            .on_action(cx.listener(Self::cancel))
            .on_action(cx.listener(Self::unqueue))
            .on_action(cx.listener(Self::send_now))
            .on_action(cx.listener(Self::resend))
            .on_action(cx.listener(Self::continue_conversation))
            .on_action(cx.listener(Self::conversations))
            .on_action(cx.listener(Self::options))
            .on_action(cx.listener(Self::rewind_palette))
            .on_action(cx.listener(Self::fork_palette))
            .on_action(cx.listener(Self::back_to_main))
            .on_action(cx.listener(Self::next_subagent))
            .on_action(cx.listener(Self::previous_subagent))
            .on_action(cx.listener(Self::stop_task_palette))
            .on_action(cx.listener(Self::sent_palette))
            .on_action(cx.listener(Self::open_newest_picture))
            .on_action(cx.listener(Self::pause_goal))
            .on_action(cx.listener(Self::resume_goal))
            .on_action(cx.listener(Self::clear_goal))
            .on_action(cx.listener(Self::remote_on))
            .on_action(cx.listener(Self::remote_off))
            .on_action(cx.listener(Self::copy_remote_link))
            .on_action(cx.listener(Self::pause_rules))
            .on_action(cx.listener(Self::resume_rules))
            .on_action(cx.listener(Self::next_mode))
            .on_action(cx.listener(Self::copy_queued))
            .on_action(cx.listener(Self::attach_file))
            .on_action(cx.listener(Self::clear_attachments))
            .on_action(cx.listener(Self::paste_image))
            .capture_action(cx.listener(Self::backspace))
            .capture_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::copy_last))
            .on_action(cx.listener(Self::copy_last_code))
            .on_action(cx.listener(|this, _: &CopyLastTableMarkdown, _, cx| this.copy_last_table(TableFormat::Markdown, cx)))
            .on_action(cx.listener(|this, _: &CopyLastTableHtml, _, cx| this.copy_last_table(TableFormat::Html, cx)))
            .on_action(cx.listener(Self::toggle_thoughts))
            .on_action(cx.listener(Self::toggle_steps))
            .on_action(cx.listener(Self::previous_tool_call))
            .on_action(cx.listener(Self::next_tool_call))
            .on_action(cx.listener(Self::toggle_detail_notices))
            .on_action(cx.listener(|this, _: &ToggleAgentPlan, _, cx| {
                this.agent.update(cx, |agent, cx| agent.toggle_plan(cx));
            }))
            .on_action(cx.listener(|this, _: &AgentDismissPlan, _, cx| {
                this.agent.update(cx, |agent, cx| agent.dismiss_plan(None, cx));
            }))
            // A link shows the pointing hand only while ctrl is held: a
            // modifiers change with the pointer still reaches only the
            // focused path (the prompt input, inside this), so the frame is
            // drawn again here for the links' pointer to follow it, when
            // the gesture flipped and only then (decision 6).
            .on_modifiers_changed(cx.listener(|this, event: &gpui::ModifiersChangedEvent, _, cx| {
                if let Some(now) = link_gesture_flip(this.link_gesture, &event.modifiers) {
                    this.link_gesture = now;
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, _: &AgentScrollToBottom, _, cx| this.scroll_to_end(cx)))
            .on_action(cx.listener(|this, _: &ScrollToBottom, _, cx| this.scroll_to_end(cx)))
            .on_action(cx.listener(|this, _: &ScrollPageUp, _, cx| this.page(PageDirection::Up, cx)))
            .on_action(cx.listener(|this, _: &ScrollPageDown, _, cx| this.page(PageDirection::Down, cx)))
            .size_full()
            .min_h_0()
            .child(
                FocusScope::new(&cx.entity())
                    // Tab onto a permission button brings its block into
                    // view (decision 4).
                    .on_step({
                        let view = cx.weak_entity();
                        move |handle, _, cx| {
                            view.update(cx, |this, cx| this.reveal_permission(handle, cx)).ok();
                        }
                    })
                    .size_full()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    // The banner and the notes above the conversation, an
                    // untitled Alert each (gap G5).
                    .children(banner.map(|banner| {
                        chat_inset(ChatInset::Notice)
                            .debug_selector(|| "agent-banner".into())
                            .child(UiAlert::untitled("agent-banner").icon(Icon::Info).description(banner))
                    }))
                    .children(notes.into_iter().enumerate().map(|(ix, note)| {
                        chat_inset(ChatInset::Notice)
                            .debug_selector(|| "agent-note".into())
                            .child(UiAlert::untitled(("agent-note", ix)).icon(Icon::Info).description(note))
                    }))
                    .child(div().flex_1().min_h_0().flex().flex_col().child(conversation))
                    .child(
                        chat_inset(ChatInset::Dock)
                            // Outside the scroller, so it stays in view.
                            .children(plans)
                            .children(alert)
                            .children(login)
                            // The line, directly above the input: the
                            // directory, the conversation and tasks
                            // buttons, and the git badges at its end, one
                            // row (`agents-breadcrumb-menus`; gap G23 of
                            // `agents-zone-breadcrumb`).
                            .child(line)
                            // Files hovering over the zone highlight the
                            // prompt input they would join.
                            .children(prompt),
                    ),
            )
            // Files dropped anywhere on the zone (decision 8).
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                let paths = paths.paths().to_vec();
                this.agent.update(cx, |agent, cx| agent.drop_paths(paths, cx));
            }))
            // The zone's one sheet, over the zone alone (gaps G8, G15).
            .relative()
            .children(sheet)
            .children(image)
            .children(dragging)
            .child(guarded_frame)
    }
}

/// While a drag is held (OpenSpec change `agents-chat-selection`, decision
/// 4): window-level listeners, as a terminal's drag has, so the head
/// follows the pointer outside the text and the zone, and the button
/// coming up anywhere ends it. A move with the button no longer down
/// (released outside the window) ends it too.
fn drag_listeners(view: WeakEntity<AgentView>) -> gpui::Canvas<()> {
    gpui::canvas(
        |_, _, _| (),
        move |_, _, window, _| {
            let moved = view.clone();
            window.on_mouse_event(move |event: &gpui::MouseMoveEvent, phase, _, cx| {
                if phase != gpui::DispatchPhase::Capture {
                    return;
                }
                moved
                    .update(cx, |view, cx| match event.pressed_button {
                        Some(gpui::MouseButton::Left) => view.drag_selection(event.position, cx),
                        Some(_) | None => view.release_selection(cx),
                    })
                    .ok();
            });
            let released = view.clone();
            window.on_mouse_event(move |event: &gpui::MouseUpEvent, phase, _, cx| {
                if phase != gpui::DispatchPhase::Capture || event.button != gpui::MouseButton::Left {
                    return;
                }
                released.update(cx, |view, cx| view.release_selection(cx)).ok();
            });
        },
    )
}

mod question;
mod sent;

mod request_guard;
use request_guard::{Guarding, RequestGuard};

mod highlights;
pub use highlights::Highlighter;
use highlights::{Highlighting, PartLights};

#[cfg(test)]
mod tests;
