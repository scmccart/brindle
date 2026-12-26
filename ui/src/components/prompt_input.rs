//! Follows: https://ui.shadcn.com/docs/ai-elements/radix/prompt-input
//!
//! Brindle addition (agents-exit-command): `Suggestion::badge`, a muted outline `Badge` after a suggestion's description.
//!
//! Brindle addition (agents-fast-start): `PromptInput::set_reason_warning`, the reason line in the destructive colour with a warning icon.
//!
//! Brindle addition (G22): `FooterTone::Destructive`, a footer select's value in the destructive colour, its label muted (an agent's full access mode).
//!
//! Brindle addition (G33): `PromptInput::set_line_edit`, the owner's edit of the current line on enter, tab and shift-tab (a Markdown list in an agent zone's prompt), and ctrl-enter always submitting.
//!
//! Brindle addition (G48): `FooterItem::Status`, a footer button that says whether something is on: its word with a dot before it while on, muted while off, muted with a turning spinner while it changes, its menu headed by the owner's words.
//!
//! Brindle addition (G39): `PromptInput::set_ghost`, the owner's predicted prompt as faded text in the empty input's place with a `Kbd` `Tab` after it; tab fills the input with it.
//!
//! `PromptInput`: AI Elements' prompt input, a [`Textarea`] with a submit
//! button, a queue row above it and a reason line above the text, which
//! may end with an owner's action button (OpenSpec change
//! `agents-fast-start`, decision 15: it sat beside the submit button, where
//! a long reason pushed the add button along). While the status is
//! [`PromptStatus::Disabled`] the frame, the text and the bottom row are
//! drawn at half opacity, as shadcn's disabled input group is; the reason
//! and its actions stay at full opacity, since they are what can be acted
//! on.
//!
//! An entity: it owns its [`TextArea`] (the draft) and the focus handles of
//! its buttons, and the owner gives it a [`PromptStatus`], an optional
//! [`Queued`] text, an optional reason and an optional action (a labelled
//! button after the reason: what to do instead, while the input can't
//! send), and hears back through
//! [`PromptInputEvent`]s. It never changes its text on its own: a
//! `Submit` leaves the draft for the owner to clear once the prompt is
//! taken, and the queue row's buttons ask the owner and touch nothing.
//!
//! The submit button reads the status: ready, lucide `arrow-up`, disabled
//! while the text is blank; submitted, a turning `loader-circle`, disabled;
//! streaming, lucide `square`, which asks the owner to stop; disabled, the
//! arrow disabled and the text area read-only.
//!
//! Keys: around the text area, the `PromptInput` context binds enter to
//! [`PromptSubmit`] (which a text area passes on unless an input method is
//! composing) and escape to [`PromptStop`]. Enter asks the owner to submit
//! while ready, submitted or streaming (the owner queues a prompt sent
//! during a turn, and may remember one behind a prompt on its way) with
//! text that isn't blank, and is kept from the owner otherwise.
//! Escape asks the owner to stop while streaming and goes on to the owner's
//! own escape otherwise. Ctrl-enter asks the same as enter, past any owner's
//! edit of enter ([`PromptInput::set_line_edit`], G33): it is bound to the
//! text area's pass-through and [`PromptSubmit`] only, so it submits while
//! suggestions show and does nothing while an input method composes.
//!
//! The owner's edit of the current line (G33): enter, tab and shift-tab
//! reach [`PromptLineEnter`], [`PromptLineIndent`] and [`PromptLineOutdent`]
//! before the keys they pass on to (submit, and the focus scope's next and
//! previous stop). With a callback set, each is offered to it with the
//! text and the selection ([`LineKey`]), and a returned [`LineEdit`] is
//! applied as one replacement with the cursor where it says; `None` passes
//! the key on. While an input method composes, while suggestions show
//! (their own keys come first) and while the text is read-only, the key
//! passes on unasked. With no callback the keys are as they were.
//!
//! Ghost text (G39, OpenSpec change `agents-prompt-ghost-text-send-now`):
//! the owner gives a prediction ([`PromptInput::set_ghost`]) and the input
//! decides whether it shows ([`ghost_shown`]): while it has no text, no
//! composition and no attachment, and can be typed in. It is drawn over the
//! empty text area, in the placeholder's faded colour on one line that ends
//! in an ellipsis when it doesn't fit, with a `Kbd` `Tab` after it, and the
//! text area paints no placeholder meanwhile. It is never text: the area
//! doesn't hold it, a copy or a submit never reads it, and its node says
//! `Suggestion: …. Press Tab to use it` in the placeholder's place. While it
//! shows the input's key context has `PromptGhost`, which binds tab alone to
//! [`PromptGhostAccept`]: the input is filled with the whole prediction (line
//! breaks kept, control characters not), the cursor at its end, as one edit.
//! Shift-tab and enter are not taken (enter on a blank input asks nothing),
//! so a second tab, now with text, leaves as it does elsewhere, and
//! nothing traps the keyboard. The prediction stays the owner's, so clearing
//! the text brings it back. Its line is built when it is set, from at most
//! [`GHOST_LINE_CHARS`] characters, so a long prediction costs no more per
//! frame than a short one.
//!
//! Focus stops, for the owner's [`FocusStops`](crate::FocusStops): the text
//! area ([`Focusable`]), the reason line's action while it shows
//! ([`PromptInput::action_stop`]), the queue row's enabled buttons
//! ([`PromptInput::row_stops`]) and, while streaming, the stop button
//! ([`PromptInput::stop_button`]). The submit button takes no focus while
//! ready, since enter in the text area does what it does. A button the
//! status or the row takes away takes its focus with it: the owner moves
//! focus back to the text area then.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    Animation, AnimationExt, App, AppContext, Context, Entity, EventEmitter, FocusHandle, Focusable, Hsla,
    InteractiveElement, IntoElement, KeyContext, ParentElement, Render, SharedString, Styled, Subscription, Task,
    Window, div, prelude::FluentBuilder, rems,
};

use crate::actions::{
    PromptGhostAccept, PromptLineEnter, PromptLineIndent, PromptLineOutdent, PromptStop, PromptSubmit, PromptSuggestionDown, PromptSuggestionEnter, PromptSuggestionEscape, PromptSuggestionTab,
    PromptSuggestionUp,
};
use crate::components::button::LabelTone;
use crate::components::input_group::textarea_text;
use crate::components::menu::{MenuEntry, MenuEvent, MenuItem};
use crate::components::{
    Badge, Button, ContextUsage, ContextValues, DropdownMenu, DropdownTrigger,HoverCardState, InputGroup, InputGroupAddon, InputGroupAlign, InputGroupText,
    Attachment, AttachmentSize, InputGroupTextarea, Item, ItemSize, ItemVariant, Kbd, Tooltip, TooltipFor, one_line,
};
use crate::icon::Icon;
use crate::primitives::hit_targets::HitTargetExt;
use crate::style::{ButtonSize, ButtonVariant};
use crate::text_area::{PLACEHOLDER_OPACITY, TextArea, TextAreaEvent};
use crate::theme::ActiveTheme;

/// What the owner is doing with prompts, which the submit button shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PromptStatus {
    /// Ready for a prompt: the arrow, enabled when the text isn't blank.
    #[default]
    Ready,
    /// A prompt is on its way: a spinner, disabled.
    Submitted,
    /// A turn is running: the stop square.
    Streaming,
    /// No prompt can be sent: the arrow disabled, the text read-only.
    Disabled,
}

/// A [`PromptInput`] stop that can have keyboard focus
/// ([`PromptInput::focused`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PromptFocus {
    /// The text area.
    Text,
    /// A waiting text's `Send now` button.
    SendNow,
    /// A waiting text's remove button.
    Remove,
    /// A held text's send-again button.
    SendAgain,
    /// A held text's discard button.
    Discard,
    /// The stop button.
    Stop,
    /// The reason line's action with this key.
    Action(SharedString),
}

/// A part of a [`PromptInput`] the owner can name as a hit target
/// ([`PromptInput::hit_targets`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PromptTarget {
    /// The text area.
    Text,
    /// The add button.
    Add,
    /// The submit button while it isn't the stop button.
    Submit,
    /// The submit button while a turn runs: the stop button.
    Stop,
    /// The footer item with this key ([`FooterItem::key`]).
    Option(SharedString),
    /// A waiting text's `Send now` button.
    SendNow,
    /// A waiting text's remove button.
    Remove,
    /// A held text's send-again button.
    SendAgain,
    /// A held text's discard button.
    Discard,
    /// The reason line's action with this key ([`PromptAction::key`]).
    Action(SharedString),
}

/// A button on the reason line: its owner's key for it, and its label.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PromptAction {
    pub key: SharedString,
    pub label: SharedString,
}

/// Whether a held text can be sent again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Resend {
    Available,
    /// Not now, and why (the disabled button's tooltip).
    Unavailable(SharedString),
}

/// A text queued apart from the draft, shown in a row above it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Queued {
    /// Waiting to be sent, until `until` when the owner says what it waits
    /// for: a remove button, and before it, while `send_now` holds the
    /// tooltip, a `Send now` button (what it will do).
    Waiting { text: SharedString, until: Option<SharedString>, send_now: Option<SharedString> },
    /// On its way to the agent: the row reads `Sending…` and has no `Send
    /// now`. A remove button, named by `remove` (its tooltip too), only
    /// while the owner says it can be taken back.
    Sending { text: SharedString, remove: Option<SharedString> },
    /// Kept for the person, as `why` says: send-again and discard buttons.
    Held { text: SharedString, why: HeldWhy, resend: Resend },
}

/// Why a queued text is kept for the person to send again or discard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HeldWhy {
    /// It wasn't sent, for this reason: the row reads `not sent · ` and it.
    NotSent(SharedString),
    /// The owner can't tell whether it was, and these words, the row's own,
    /// say so (OpenSpec change `agents-prompt-ghost-text-send-now`).
    Unsure(SharedString),
}

/// The row's label while its text is on its way to the agent.
pub const SENDING: &str = "Sending…";

/// The queue row's button that gives the text to the agent now.
pub const SEND_NOW: &str = "Send now";

impl Queued {
    /// A text waiting to be sent, for no reason the owner names, with no
    /// `Send now`.
    pub fn waiting(text: impl Into<SharedString>) -> Self {
        Queued::Waiting { text: text.into(), until: None, send_now: None }
    }

    pub fn text(&self) -> &SharedString {
        match self {
            Queued::Waiting { text, .. } | Queued::Sending { text, .. } | Queued::Held { text, .. } => text,
        }
    }

    /// The row's label: `queued`, `queued · ` and what it waits for,
    /// `Sending…`, `not sent · ` and the reason (G6), or the owner's words
    /// for a text that may have been sent.
    pub fn label(&self) -> SharedString {
        match self {
            Queued::Waiting { until: None, .. } => "queued".into(),
            Queued::Waiting { until: Some(until), .. } => format!("queued · {until}").into(),
            Queued::Sending { .. } => SENDING.into(),
            Queued::Held { why: HeldWhy::NotSent(reason), .. } => format!("not sent · {reason}").into(),
            Queued::Held { why: HeldWhy::Unsure(words), .. } => words.clone(),
        }
    }
}

/// A row of the suggestions above the text area: the owner's key for it,
/// its label, and an optional hint and description, each cut to one line,
/// and an optional badge after them, an addition to shadcn's command item
/// (the description is cut before the badge).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    pub key: SharedString,
    pub label: SharedString,
    pub hint: Option<SharedString>,
    pub description: Option<SharedString>,
    pub badge: Option<SharedString>,
}

/// The suggestions the owner holds, and the row it highlights.
///
/// `headings` groups the rows as Command's `CommandGroup` does: each a
/// heading and the index of the row its group starts at, in order. Empty:
/// the rows alone. The highlight is a row's index among all the rows, so
/// it moves across the groups as over one list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestions {
    pub rows: Vec<Suggestion>,
    pub highlighted: usize,
    pub headings: Vec<(SharedString, usize)>,
}

/// One line of the suggestion list: a group's heading, or a row by index.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SuggestionLine {
    Heading(SharedString),
    Row(usize),
}

/// The lines the list draws, in order: each heading before the row its
/// group starts at, then the rows. A heading past the last row, or out of
/// order, is left out.
pub fn suggestion_lines(suggestions: &Suggestions) -> Vec<SuggestionLine> {
    let mut headings = suggestions.headings.iter().peekable();
    let mut lines = Vec::with_capacity(suggestions.rows.len() + suggestions.headings.len());
    for ix in 0..suggestions.rows.len() {
        while let Some((heading, start)) = headings.next_if(|(_, start)| *start <= ix) {
            if *start == ix {
                lines.push(SuggestionLine::Heading(heading.clone()));
            }
        }
        lines.push(SuggestionLine::Row(ix));
    }
    lines
}

/// A key the suggestions take while they show, before the text area's own:
/// the owner says what each does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SuggestionKey {
    Up,
    Down,
    Enter,
    Tab,
    Escape,
}

/// A key whose effect on the current line the owner can take
/// ([`PromptInput::set_line_edit`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKey {
    Enter,
    /// Tab.
    Indent,
    /// Shift-tab.
    Outdent,
}

/// An owner's edit of the text: `range` of the text it was asked about
/// becomes `text`, and the cursor goes to byte `cursor` of the result. A
/// replacement of nothing by nothing is a key taken that changes nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineEdit {
    pub range: Range<usize>,
    pub text: String,
    pub cursor: usize,
}

/// The owner's answer to a [`LineKey`], given the text and the selection.
type LineEditFn = Rc<dyn Fn(LineKey, &str, Range<usize>) -> Option<LineEdit> + 'static>;

/// An attachment the owner's next prompt takes, shown in a row above the
/// text area: its icon, its name (cut with an ellipsis), an optional detail
/// such as `2.1 KiB`, and the owner's key for it, which a press on its
/// remove mark reports ([`PromptInputEvent::RemoveAttachment`]). An image
/// can bring its picture, drawn in the icon's place; the icon shows while
/// there is none, or while it can't be drawn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttachmentItem {
    pub key: SharedString,
    pub icon: Icon,
    pub name: SharedString,
    pub detail: Option<SharedString>,
    pub picture: Option<Arc<gpui::Image>>,
}

/// An item in the bottom addon, a Model Selector button (OpenSpec change
/// `agents-ui-reference-gaps`, decisions 6 and 8): the owner's key, its
/// label (the option's name, muted) and its value, then a chevron. A press
/// opens its menu below it, headed by the label: a select's choices, or an
/// on/off item's `On` and `Off`, the current one checked; a choice asks the
/// owner ([`PromptInputEvent::FooterChoice`], an on/off item's choices keyed
/// `on` and `off`). With no choices a press asks the owner
/// ([`PromptInputEvent::Footer`]). An on/off item can't hold choices.
///
/// `pending`: not live yet (OpenSpec change `agents-fast-start`), drawn as a
/// disabled control is, at half opacity with no hover or pointer, a press
/// asking nothing. It keeps its place.
///
/// `tone`: how a select's value reads ([`FooterTone`]); its label stays
/// muted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FooterItem {
    Select {
        key: SharedString,
        label: SharedString,
        value: SharedString,
        choices: Vec<MenuEntry>,
        pending: bool,
        tone: FooterTone,
    },
    OnOff { key: SharedString, label: SharedString, on: bool, pending: bool },
    /// Something that is on or not, as the owner's `mark` says (G48): the
    /// button reads `label` with no value and no chevron, and `name` for
    /// assistive technology, since the label says nothing of the state. A
    /// press opens the menu of `choices` headed `heading`; with none it does
    /// nothing.
    Status { key: SharedString, label: SharedString, name: SharedString, heading: SharedString, mark: FooterMark, choices: Vec<MenuEntry> },
}

/// What a status item shows of its state (G48).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FooterMark {
    /// Off, or not known: the label muted.
    #[default]
    Off,
    /// On: a dot before the label.
    On,
    /// Changing: the label muted, a turning spinner before it.
    Busy,
}

/// How a footer select's value reads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FooterTone {
    /// The button's foreground, as the reference's.
    #[default]
    Default,
    /// The value in the destructive colour, a risk the option takes (an
    /// agent's full access mode; Brindle addition G22).
    Destructive,
}

/// An on/off item's choice keys.
pub const FOOTER_ON: &str = "on";
pub const FOOTER_OFF: &str = "off";

impl FooterItem {
    pub fn key(&self) -> &SharedString {
        match self {
            Self::Select { key, .. } | Self::OnOff { key, .. } | Self::Status { key, .. } => key,
        }
    }

    pub fn label(&self) -> &SharedString {
        match self {
            Self::Select { label, .. } | Self::OnOff { label, .. } | Self::Status { label, .. } => label,
        }
    }

    /// Its menu's heading: the label, or a status's own.
    pub fn heading(&self) -> &SharedString {
        match self {
            Self::Select { label, .. } | Self::OnOff { label, .. } => label,
            Self::Status { heading, .. } => heading,
        }
    }

    pub fn pending(&self) -> bool {
        match self {
            Self::Select { pending, .. } | Self::OnOff { pending, .. } => *pending,
            Self::Status { .. } => false,
        }
    }

    /// How the value reads: a select's tone; any other item's is the
    /// default.
    pub fn tone(&self) -> FooterTone {
        match self {
            Self::Select { tone, .. } => *tone,
            Self::OnOff { .. } | Self::Status { .. } => FooterTone::Default,
        }
    }

    /// What the button reads after the label: a select's value, `On` or
    /// `Off`, and nothing for a status.
    pub fn value(&self) -> SharedString {
        match self {
            Self::Select { value, .. } => value.clone(),
            Self::OnOff { on: true, .. } => "On".into(),
            Self::OnOff { on: false, .. } => "Off".into(),
            Self::Status { .. } => "".into(),
        }
    }

    /// Its button, an outline `sm` one: the name muted, the value, and a
    /// chevron; a status's label alone, as its mark says.
    fn button(&self, id: gpui::ElementId) -> Button {
        let button = match self {
            Self::Select { label, .. } | Self::OnOff { label, .. } => {
                let tone = match self.tone() {
                    FooterTone::Default => LabelTone::Variant,
                    FooterTone::Destructive => LabelTone::Destructive,
                };
                Button::new(id, self.value()).label_tone(tone).lead(label.clone()).trailing_icon(Icon::ChevronDown)
            }
            Self::Status { label, name, mark, .. } => {
                let button = Button::new(id, label.clone()).name(name.clone());
                match mark {
                    FooterMark::On => button.dot(true),
                    FooterMark::Off => button.label_tone(LabelTone::Muted),
                    FooterMark::Busy => button.label_tone(LabelTone::Muted).icon(Icon::LoaderCircle),
                }
            }
        };
        button.variant(ButtonVariant::Outline).size(ButtonSize::Sm)
    }

    /// The menu's entries under its label: a select's choices, or `On` and
    /// `Off` with the current one checked. Empty: no menu.
    pub fn choices(&self) -> Vec<MenuEntry> {
        match self {
            Self::Select { choices, .. } | Self::Status { choices, .. } => choices.clone(),
            Self::OnOff { on, .. } => vec![
                MenuEntry::Item(MenuItem::new("On").key(FOOTER_ON).checked(*on)),
                MenuEntry::Item(MenuItem::new("Off").key(FOOTER_OFF).checked(!*on)),
            ],
        }
    }
}

/// A footer item's dropdown, kept by the item's key (`types R3`).
struct FooterMenu {
    key: SharedString,
    /// The item, which the trigger draws and follows.
    item: Rc<RefCell<FooterItem>>,
    menu: Entity<DropdownMenu>,
    _chosen: Subscription,
}

/// What a prompt input asks its owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PromptInputEvent {
    /// A key the suggestions take while they show.
    SuggestionKey(SuggestionKey),
    /// The suggestion with this key was pressed: accept it.
    SuggestionPressed(SharedString),
    /// The footer item with this key was pressed.
    Footer(SharedString),
    /// Choice `choice` (its menu item's key) was chosen from footer item
    /// `item`'s menu.
    FooterChoice { item: SharedString, choice: SharedString },
    /// Send this text (the draft, which stays until the owner clears it).
    Submit(String),
    /// Stop the running turn.
    Stop,
    /// Remove the queued text (a waiting one, or discard a held one).
    RemoveQueued,
    /// Give the waiting text to the agent now.
    SendNow,
    /// Send the held text again.
    ResendQueued,
    /// Do what the reason line's action with this key says.
    Action(SharedString),
    /// Remove the attachment with this key; the row is unchanged until the
    /// owner changes it.
    RemoveAttachment(SharedString),
    /// The add button's menu item with this key was chosen.
    Add(SharedString),
    /// The text area's selection became non-empty (the owner clears a
    /// selection of its own, OpenSpec change `agents-chat-selection`).
    Selected,
}

/// What the submit button asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromptRequest {
    Submit,
    Stop,
}

/// Whether a text counts as nothing to send.
pub fn is_blank(text: &str) -> bool {
    text.trim().is_empty()
}

/// The submit button's request, `None` while it is disabled.
pub fn button_request(status: PromptStatus, blank: bool) -> Option<PromptRequest> {
    match status {
        PromptStatus::Ready => (!blank).then_some(PromptRequest::Submit),
        PromptStatus::Streaming => Some(PromptRequest::Stop),
        PromptStatus::Submitted | PromptStatus::Disabled => None,
    }
}

/// Whether enter in the text area asks the owner to submit: while ready,
/// submitted or streaming, with text that isn't blank, and no input method
/// composing.
pub fn enter_submits(status: PromptStatus, blank: bool, composing: bool) -> bool {
    match status {
        PromptStatus::Ready | PromptStatus::Submitted | PromptStatus::Streaming => !blank && !composing,
        PromptStatus::Disabled => false,
    }
}

/// Whether escape in the text area asks the owner to stop.
pub fn escape_stops(status: PromptStatus) -> bool {
    match status {
        PromptStatus::Streaming => true,
        PromptStatus::Ready | PromptStatus::Submitted | PromptStatus::Disabled => false,
    }
}

/// The first line of a queued text, as its row shows it.
pub fn first_line(text: &str) -> &str {
    text.lines().next().unwrap_or("")
}

/// The most characters of a prediction its ghost line is built from: the
/// line is cut by width anyway, and what shows is then the same for a
/// short prediction and a very long one.
pub const GHOST_LINE_CHARS: usize = 400;

/// The key hint after the ghost text.
pub const GHOST_KEY: &str = "Tab";

/// Whether `c` reorders the text around it (an embedding, an override or an
/// isolate): a suggestion written by another program is not given the power
/// to show other words than it holds.
fn reorders_text(c: char) -> bool {
    matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// What Tab writes for the prediction `text`: all of it, with line breaks
/// kept (`\r\n` and `\r` as `\n`) and tabs, and without any other control
/// character or text-reordering one.
pub fn ghost_fill(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push('\n');
            }
            '\n' | '\t' => out.push(c),
            c if c.is_control() || reorders_text(c) => {}
            c => out.push(c),
        }
    }
    out
}

/// The one line the ghost text draws for the prediction `text`: each run of
/// white space and control characters one space, the ends trimmed, text
/// reordering characters left out, at most [`GHOST_LINE_CHARS`] characters.
pub fn ghost_line(text: &str) -> String {
    let mut out = String::new();
    let mut count = 0;
    let mut gap = false;
    for c in text.chars() {
        if reorders_text(c) {
            continue;
        }
        if c.is_whitespace() || c.is_control() {
            gap = !out.is_empty();
            continue;
        }
        let spaced = usize::from(gap);
        if count + spaced >= GHOST_LINE_CHARS {
            break;
        }
        if gap {
            out.push(' ');
            gap = false;
        }
        out.push(c);
        count += spaced + 1;
    }
    out
}

/// What assistive technology hears for the ghost line `line`: a suggestion
/// and its key.
pub fn ghost_spoken(line: &str) -> String {
    format!("Suggestion: {line}. Press {GHOST_KEY} to use it")
}

/// Whether the ghost text shows: the owner gave a prediction, the input
/// holds no text, no input method is composing, no attachment is in it, and
/// it can be typed in. Tab fills the input, and the prediction is drawn,
/// exactly while this holds.
pub fn ghost_shown(text: &str, composing: bool, attachments: usize, editable: bool, ghost: bool) -> bool {
    ghost && text.is_empty() && !composing && attachments == 0 && editable
}

/// A prediction the owner gave, with what is made of it once.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Ghost {
    /// What the owner gave, to tell a new one from the same.
    given: SharedString,
    /// What Tab writes ([`ghost_fill`]).
    fill: SharedString,
    /// What is drawn ([`ghost_line`]).
    line: SharedString,
    /// What the node says ([`ghost_spoken`]).
    spoken: SharedString,
}

impl Ghost {
    /// The ghost for `given`, none while it holds nothing but white space.
    fn new(given: SharedString) -> Option<Self> {
        let fill = ghost_fill(&given);
        if fill.trim().is_empty() {
            return None;
        }
        let line = ghost_line(&given);
        let spoken = ghost_spoken(&line);
        Some(Self { given, fill: fill.into(), line: line.into(), spoken: spoken.into() })
    }
}

/// How long the spinner takes for a turn.
const SPIN: Duration = Duration::from_millis(1000);

pub struct PromptInput {
    area: Entity<TextArea>,
    status: PromptStatus,
    queued: Option<Queued>,
    /// The owner's attachments, in a row under the queue row.
    attachments: Vec<AttachmentItem>,
    reason: Option<SharedString>,
    /// The reason is a warning: a refusal, not a state.
    reason_warning: bool,
    /// The reason line's action buttons, in order.
    actions: Vec<PromptAction>,
    /// The owner draws the actions ([`PromptInput::set_actions_shown`]).
    actions_hidden: bool,
    /// The owner's suggestions above the text area, while it gives some.
    suggestions: Option<Suggestions>,
    /// The owner's items under the text area.
    footer: Vec<FooterItem>,
    /// The owner's Context, before the submit button.
    context: Option<ContextValues>,
    /// The Context's hover card, and the timer that moves it on.
    hover: HoverCardState,
    hover_timer: Option<Task<()>>,
    /// The add button and its menu, whose items the owner gives.
    add_menu: Entity<DropdownMenu>,
    held_color: Option<Hsla>,
    stop_handle: FocusHandle,
    /// The action buttons' handles by key (`types R3`): a button keeps its
    /// handle, and its focus, while the others change.
    action_handles: Vec<(SharedString, FocusHandle)>,
    send_now_handle: FocusHandle,
    remove_handle: FocusHandle,
    resend_handle: FocusHandle,
    discard_handle: FocusHandle,
    _changed: Subscription,
    /// Watches the text area's selection for `Selected`.
    _selection: Subscription,
    /// The text area had a selection when last looked at.
    selected: bool,
    _added: Subscription,
    footer_menus: Vec<FooterMenu>,
    /// Open dropdowns whose item went or has no choices now: closed at the
    /// next render, which has the window, so that focus goes back to what
    /// had it.
    closing: Vec<Entity<DropdownMenu>>,
    /// How the owner names the parts as hit targets.
    hit_targets: Option<Rc<dyn Fn(PromptTarget) -> SharedString + 'static>>,
    /// The owner's edit of the current line (G33), when it takes any.
    line_edit: Option<LineEditFn>,
    /// The owner's prediction (G39), shown while the input is empty.
    ghost: Option<Ghost>,
}

impl EventEmitter<PromptInputEvent> for PromptInput {}

/// The add button's tooltip.
pub const ADD: &str = "Add";

/// The text area's accessible name until the owner gives another.
pub const PROMPT_NAME: &str = "Prompt";

impl Focusable for PromptInput {
    /// The text area's.
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.area.read(cx).focus_handle(cx)
    }
}

impl PromptInput {
    pub fn new(cx: &mut Context<Self>) -> Self {
        // Named `Prompt` unless the owner names it ([`PromptInput::set_name`]).
        // A copy key with nothing selected goes on to the owner's context.
        let area = cx.new(|cx| TextArea::new("", cx).with_name(PROMPT_NAME).copy_passes_when_empty());
        // The button follows the text's blankness.
        let changed = cx.subscribe(&area, |_, _, _: &TextAreaEvent, cx| cx.notify());
        let selection = cx.observe(&area, |this: &mut Self, area, cx| {
            let selected = !area.read(cx).selection().is_empty();
            if selected && !this.selected {
                cx.emit(PromptInputEvent::Selected);
            }
            this.selected = selected;
        });
        // An outline `icon-sm` round button, no stop (G9): the menu is for a
        // pointer, the owner's actions do the same from the keyboard.
        let add_menu = cx.new(|_| {
            DropdownMenu::new(
                |trigger: &DropdownTrigger, _: &mut Window, _: &mut App| {
                    div().debug_selector(|| "prompt-add".into()).child(
                        Button::icon_only("prompt-add", Icon::Plus, ADD)
                            .dropdown(trigger)
                            .variant(ButtonVariant::Outline)
                            .size(ButtonSize::IconSm)
                            .rounded_full()
                            .tooltip_for(ADD, None),
                    )
                },
                Vec::<MenuEntry>::new(),
            )
        });
        let added = cx.subscribe(&add_menu, |_, _, event: &MenuEvent, cx| match event {
            MenuEvent::Selected(key) => cx.emit(PromptInputEvent::Add(key.as_str().to_string().into())),
        });
        Self {
            area,
            status: PromptStatus::Ready,
            queued: None,
            attachments: Vec::new(),
            reason: None,
            reason_warning: false,
            actions: Vec::new(),
            actions_hidden: false,
            suggestions: None,
            footer: Vec::new(),
            context: None,
            hover: HoverCardState::closed(Instant::now()),
            hover_timer: None,
            add_menu,
            held_color: None,
            stop_handle: cx.focus_handle(),
            action_handles: Vec::new(),
            send_now_handle: cx.focus_handle(),
            remove_handle: cx.focus_handle(),
            resend_handle: cx.focus_handle(),
            discard_handle: cx.focus_handle(),
            _changed: changed,
            _selection: selection,
            selected: false,
            _added: added,
            footer_menus: Vec::new(),
            closing: Vec::new(),
            hit_targets: None,
            line_edit: None,
            ghost: None,
        }
    }

    /// The owner's predicted prompt, shown as ghost text (G39) while the
    /// input holds no text, no composition and no attachment and can be
    /// typed in; `None`, or a prediction of nothing but white space, takes it
    /// away. The prediction stays until the owner changes it, so clearing
    /// the text brings it back. It is never part of the text.
    pub fn set_ghost(&mut self, ghost: Option<SharedString>, cx: &mut Context<Self>) {
        if self.ghost.as_ref().map(|g| &g.given) == ghost.as_ref() {
            return;
        }
        self.ghost = ghost.and_then(Ghost::new);
        self.sync_ghost(cx);
        cx.notify();
    }

    /// The prediction as the owner gave it, shown or not.
    pub fn ghost(&self) -> Option<&SharedString> {
        self.ghost.as_ref().map(|ghost| &ghost.given)
    }

    /// Whether the ghost text shows now ([`ghost_shown`]).
    pub fn ghost_visible(&self, cx: &App) -> bool {
        let area = self.area.read(cx);
        // The owner's list takes tab before ghost text could; it needs text,
        // so the two never meet, but the list wins if they ever would.
        self.suggestions.is_none()
            && ghost_shown(area.text(), area.composing(), self.attachments.len(), !area.read_only(), self.ghost.is_some())
    }

    /// Tells the text area about the prediction while nothing but its own
    /// text and composition can hide it: its placeholder gives way and its
    /// node speaks the suggestion.
    fn sync_ghost(&mut self, cx: &mut Context<Self>) {
        let spoken = self
            .ghost
            .as_ref()
            .filter(|_| self.attachments.is_empty() && self.status != PromptStatus::Disabled)
            .map(|ghost| ghost.spoken.clone());
        self.area.update(cx, |area, cx| area.set_ghost(spoken, cx));
    }

    /// Tab while the ghost text shows: the whole prediction becomes the
    /// text, as one edit, the cursor at its end. The key goes on to the
    /// focus scope if nothing shows (it is bound only while something does).
    fn on_ghost_accept(&mut self, _: &PromptGhostAccept, _: &mut Window, cx: &mut Context<Self>) {
        let fill = match &self.ghost {
            Some(ghost) if self.ghost_visible(cx) => ghost.fill.clone(),
            Some(_) | None => return cx.propagate(),
        };
        self.area.update(cx, |area, cx| area.replace(0..0, &fill, fill.len(), cx));
    }

    /// The ghost text, drawn over the empty text area where the placeholder
    /// would be: faded, on one line that ends in an ellipsis, then the key.
    /// It takes no pointer events, so a press on it is the text area's.
    fn ghost_overlay(&self, ghost: &Ghost, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = cx.ui_theme();
        // The placeholder's colour, where the text area's text is.
        let faded = t.foreground.opacity(PLACEHOLDER_OPACITY);
        textarea_text(div())
            .debug_selector(|| "prompt-ghost".into())
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .w_full()
                    .min_w_0()
                    .h(window.line_height())
                    .child(
                        div()
                            .debug_selector(|| "prompt-ghost-text".into())
                            .flex_initial()
                            .min_w_0()
                            .truncate()
                            .text_color(faded)
                            .child(ghost.line.clone()),
                    )
                    .child(div().debug_selector(|| "prompt-ghost-key".into()).flex_none().child(Kbd::new(GHOST_KEY))),
            )
    }

    /// Lets the owner take enter, tab and shift-tab in the text (G33): the
    /// callback gets the key, the text and the selection, and answers with
    /// one edit to apply, or `None` to leave the key to what it does with
    /// no owner (enter submits, tab and shift-tab move focus). It is pure:
    /// it reads and returns plain values. It isn't asked while an input
    /// method composes, while a suggestion list shows, or while the text is
    /// read-only.
    pub fn set_line_edit(&mut self, edit: impl Fn(LineKey, &str, Range<usize>) -> Option<LineEdit> + 'static) {
        self.line_edit = Some(Rc::new(edit));
    }

    /// Names the text area and the buttons as hit targets
    /// ([`PromptTarget`]; `primitives::hit_targets`, test instrumentation:
    /// nothing drawn changes), each recorded while it is drawn. Without it,
    /// none is recorded.
    pub fn hit_targets(mut self, name: impl Fn(PromptTarget) -> SharedString + 'static) -> Self {
        self.hit_targets = Some(Rc::new(name));
        self
    }

    /// `element`, recorded as `target` when the owner names the parts.
    fn named(&self, target: PromptTarget, element: impl IntoElement) -> gpui::AnyElement {
        element.maybe_hit_target(self.hit_targets.as_ref().map(|name| name(target)))
    }

    /// The text area: its text, placeholder, row limit and `Changed`.
    pub fn area(&self) -> &Entity<TextArea> {
        &self.area
    }

    pub fn text<'a>(&self, cx: &'a App) -> &'a str {
        self.area.read(cx).text()
    }

    /// Replaces the draft (a taken prompt clears it), the cursor at its end.
    pub fn set_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.area.update(cx, |area, cx| {
            area.set_text(text, cx);
            area.move_to_end(cx);
        });
        cx.notify();
    }

    /// The owner sent the draft: [`PromptInput::take_handed`] takes it out
    /// once it is accepted.
    pub fn hand_over(&mut self, cx: &mut Context<Self>) {
        self.area.update(cx, |area, _| area.hand_over());
    }

    /// The owner will send what is outside the first draft it sent once that
    /// one is accepted: [`PromptInput::take_handed`] takes it out after it.
    pub fn hand_over_rest(&mut self, cx: &mut Context<Self>) {
        self.area.update(cx, |area, _| area.hand_over_rest());
    }

    /// Takes the first draft handed over out, and leaves what was typed
    /// since as the person has it ([`TextArea::take_handed`]).
    pub fn take_handed(&mut self, cx: &mut Context<Self>) {
        self.area.update(cx, |area, cx| area.take_handed(cx));
        cx.notify();
    }

    /// Puts a prompt that wasn't sent back: before the draft on a line of
    /// its own, or as the draft when there is none.
    pub fn put_back(&mut self, text: &str, cx: &mut Context<Self>) {
        if self.text(cx).is_empty() {
            return self.set_text(text, cx);
        }
        let line = format!("{text}\n");
        self.area.update(cx, |area, cx| area.put_before(&line, cx));
        cx.notify();
    }

    /// Rewrites the draft with the cursor at byte `cursor` (an owner's
    /// suggestion written in): what `text` repeats of it stays, inline
    /// tokens included ([`TextArea::rewrite`]).
    pub fn set_text_at(&mut self, text: &str, cursor: usize, cx: &mut Context<Self>) {
        self.area.update(cx, |area, cx| area.rewrite(text, cursor, cx));
        cx.notify();
    }

    /// Clears the text area's selection, its cursor kept (a selection
    /// started elsewhere in the owner).
    pub fn collapse_selection(&mut self, cx: &mut Context<Self>) {
        self.area.update(cx, |area, cx| area.collapse_selection(cx));
    }

    /// What assistive technology calls the text area.
    pub fn set_name(&mut self, name: impl Into<SharedString>, cx: &mut Context<Self>) {
        let name = name.into();
        self.area.update(cx, |area, cx| area.set_name(name, cx));
    }

    pub fn set_placeholder(&mut self, placeholder: impl Into<SharedString>, cx: &mut Context<Self>) {
        let placeholder = placeholder.into();
        self.area.update(cx, |area, cx| area.set_placeholder(placeholder, cx));
    }

    pub fn status(&self) -> PromptStatus {
        self.status
    }

    pub fn set_status(&mut self, status: PromptStatus, cx: &mut Context<Self>) {
        if self.status != status {
            self.status = status;
            let read_only = status == PromptStatus::Disabled;
            self.area.update(cx, |area, cx| area.set_read_only(read_only, cx));
            self.sync_ghost(cx);
            cx.notify();
        }
    }

    pub fn queued(&self) -> Option<&Queued> {
        self.queued.as_ref()
    }

    pub fn set_queued(&mut self, queued: Option<Queued>, cx: &mut Context<Self>) {
        if self.queued != queued {
            self.queued = queued;
            cx.notify();
        }
    }

    /// A line beside the button: why the last submit was refused, why the
    /// input is disabled.
    /// The attachments the row above the text area shows; none hides it.
    /// The items are no focus stops: removing one by key is the owner's
    /// (backspace at the text's start, a command).
    pub fn set_attachments(&mut self, attachments: Vec<AttachmentItem>, cx: &mut Context<Self>) {
        if self.attachments != attachments {
            self.attachments = attachments;
            self.sync_ghost(cx);
            cx.notify();
        }
    }

    pub fn attachments(&self) -> &[AttachmentItem] {
        &self.attachments
    }

    pub fn set_reason(&mut self, reason: Option<SharedString>, cx: &mut Context<Self>) {
        if self.reason != reason {
            self.reason = reason;
            cx.notify();
        }
    }

    /// Whether the reason is a warning (destructive colour, warning icon).
    pub fn set_reason_warning(&mut self, warning: bool, cx: &mut Context<Self>) {
        if self.reason_warning != warning {
            self.reason_warning = warning;
            cx.notify();
        }
    }

    pub fn reason(&self) -> Option<&SharedString> {
        self.reason.as_ref()
    }

    /// One button labelled `label` after the reason, keyed by its label,
    /// which asks the owner ([`PromptInputEvent::Action`]); `None` takes it
    /// away, and its focus with it (the owner moves focus back to the text
    /// area).
    pub fn set_action(&mut self, label: Option<SharedString>, cx: &mut Context<Self>) {
        let actions = label.map(|label| PromptAction { key: label.clone(), label }).into_iter().collect();
        self.set_actions(actions, cx);
    }

    /// Buttons for `actions` after the reason, in order, each asking the
    /// owner with its key ([`PromptInputEvent::Action`]); none takes them
    /// away.
    pub fn set_actions(&mut self, actions: Vec<PromptAction>, cx: &mut Context<Self>) {
        for action in &actions {
            if !self.action_handles.iter().any(|(key, _)| *key == action.key) {
                self.action_handles.push((action.key.clone(), cx.focus_handle()));
            }
        }
        if self.actions != actions {
            self.actions = actions;
            cx.notify();
        }
    }

    /// Suggestions above the text area, none taking focus: while they show,
    /// up, down, enter, tab and escape in the text area ask the owner
    /// ([`PromptInputEvent::SuggestionKey`]) rather than doing their own,
    /// enter going on to the text area while an input method composes; a
    /// press on a row asks the owner with its key. `None` (or no rows)
    /// takes them away. The owner holds the rows and the highlight, and
    /// changes the text itself.
    pub fn set_suggestions(&mut self, suggestions: Option<Suggestions>, cx: &mut Context<Self>) {
        let suggestions = suggestions.filter(|s| !s.rows.is_empty());
        if self.suggestions != suggestions {
            self.suggestions = suggestions;
            cx.notify();
        }
    }

    pub fn suggestions(&self) -> Option<&Suggestions> {
        self.suggestions.as_ref()
    }

    /// Items under the text area, separated by a middle dot, each asking
    /// the owner with its key on a press ([`PromptInputEvent::Footer`]);
    /// none is a keyboard stop.
    pub fn set_footer(&mut self, footer: Vec<FooterItem>, cx: &mut Context<Self>) {
        if self.footer != footer {
            self.footer = footer;
            self.sync_footer_menus(cx);
            cx.notify();
        }
    }

    /// Each select item keeps its dropdown by key, its trigger's label and
    /// its entries following the item; an item that went takes its own.
    fn sync_footer_menus(&mut self, cx: &mut Context<Self>) {
        let mut kept = std::mem::take(&mut self.footer_menus);
        for item in self.footer.iter().filter(|item| !item.pending() && !item.choices().is_empty()) {
            let menu = match kept.iter().position(|menu| menu.key == *item.key()) {
                Some(at) => kept.swap_remove(at),
                None => {
                    let shown = Rc::new(RefCell::new(item.clone()));
                    let (cell, key) = (shown.clone(), item.key().clone());
                    let id = gpui::ElementId::Name(format!("prompt-footer-menu-{key}").into());
                    // An outline `sm` Model Selector button with no stop
                    // (G9): the menu is for a pointer; the owner's actions
                    // do the same from the keyboard.
                    let menu = cx.new(|_| {
                        DropdownMenu::new(
                            move |trigger: &DropdownTrigger, _: &mut Window, _: &mut App| {
                                cell.borrow().button(id.clone()).dropdown(trigger)
                            },
                            Vec::<MenuEntry>::new(),
                        )
                    });
                    let item_key = key.clone();
                    let chosen = cx.subscribe(&menu, move |_, _, event: &MenuEvent, cx| match event {
                        MenuEvent::Selected(choice) => cx.emit(PromptInputEvent::FooterChoice {
                            item: item_key.clone(),
                            choice: choice.as_str().to_string().into(),
                        }),
                    });
                    FooterMenu { key, item: shown, menu, _chosen: chosen }
                }
            };
            *menu.item.borrow_mut() = item.clone();
            // Headed by its name (`DropdownMenuLabel`).
            let entries: Vec<MenuEntry> =
                std::iter::once(MenuEntry::Label(item.heading().clone())).chain(item.choices()).collect();
            menu.menu.update(cx, |menu, cx| {
                menu.set_entries(entries);
                cx.notify();
            });
            self.footer_menus.push(menu);
        }
        self.closing.extend(kept.into_iter().map(|menu| menu.menu).filter(|menu| menu.read(cx).is_open()));
    }

    /// Closes the open dropdowns that went ([`Self::closing`]), once this
    /// frame is drawn: a dropped one would keep the focus and its layer.
    fn close_gone(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.closing.is_empty() {
            return;
        }
        let gone = std::mem::take(&mut self.closing);
        window.defer(cx, move |window, cx| {
            for menu in gone {
                menu.update(cx, |menu, cx| menu.close(window, cx));
            }
        });
    }

    /// Footer item `key`'s dropdown, while it is a select.
    pub fn footer_menu(&self, key: &str) -> Option<&Entity<DropdownMenu>> {
        self.footer_menus.iter().find(|menu| menu.key.as_ref() == key).map(|menu| &menu.menu)
    }

    pub fn footer(&self) -> &[FooterItem] {
        &self.footer
    }

    /// The Context before the submit button (a hover card, no stop); none
    /// hides it.
    pub fn set_context(&mut self, context: Option<ContextValues>, cx: &mut Context<Self>) {
        if self.context != context {
            self.context = context;
            cx.notify();
        }
    }

    pub fn context(&self) -> Option<&ContextValues> {
        self.context.as_ref()
    }

    /// Whether the Context's card is open.
    pub fn context_open(&self) -> bool {
        self.hover.open
    }

    /// The add button's menu items, in order; each chosen one asks the
    /// owner with its key ([`PromptInputEvent::Add`]).
    pub fn set_add_items(&mut self, items: Vec<MenuItem>, cx: &mut Context<Self>) {
        self.add_menu.update(cx, |menu, _| menu.set_entries(items.into_iter().map(MenuEntry::Item)));
    }

    /// The add button's menu.
    pub fn add_menu(&self) -> &Entity<DropdownMenu> {
        &self.add_menu
    }

    /// The pointer came over the Context (`over`) or left it at `now`: the
    /// card follows [`HoverCardState`], and a timer moves it on at its next
    /// change.
    pub fn hover_context(&mut self, over: bool, now: Instant, cx: &mut Context<Self>) {
        self.set_hover(self.hover.hover(over, now), cx);
    }

    fn set_hover(&mut self, hover: HoverCardState, cx: &mut Context<Self>) {
        if self.hover != hover {
            self.hover = hover;
            cx.notify();
        }
        self.hover_timer = hover.next_change().map(|at| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(at.saturating_duration_since(Instant::now())).await;
                let _ = this.update(cx, |this, cx| {
                    let hover = this.hover.at(Instant::now());
                    this.set_hover(hover, cx);
                });
            })
        });
    }

    /// The first action's label.
    pub fn action(&self) -> Option<&SharedString> {
        self.actions.first().map(|action| &action.label)
    }

    /// The actions, in order.
    pub fn actions(&self) -> &[PromptAction] {
        &self.actions
    }

    /// The focus handle of the action keyed `key`, for an owner that draws
    /// the actions itself ([`PromptInput::set_actions_shown`]).
    pub fn action_handle(&self, key: &SharedString) -> Option<&FocusHandle> {
        self.action_handles.iter().find(|(k, _)| k == key).map(|(_, handle)| handle)
    }

    /// Whether the reason line (the reason and its actions' buttons) shows
    /// (the default). An owner that shows them elsewhere (a chat's empty
    /// state) hides them here: the actions keep their handles, so their
    /// stops and focus, and the owner draws them with
    /// [`PromptInput::action_handle`].
    pub fn set_actions_shown(&mut self, shown: bool, cx: &mut Context<Self>) {
        if self.actions_hidden == shown {
            self.actions_hidden = !shown;
            cx.notify();
        }
    }

    /// The first action button's handle while it shows.
    pub fn action_stop(&self) -> Option<FocusHandle> {
        self.action_stops().into_iter().next()
    }

    /// The action buttons' handles while they show, in order.
    pub fn action_stops(&self) -> Vec<FocusHandle> {
        self.actions.iter().filter_map(|action| self.action_handle(&action.key).cloned()).collect()
    }

    /// The colour of a held text's `not sent` label (the app's warning
    /// colour); the destructive colour by default.
    pub fn set_held_color(&mut self, color: Hsla, cx: &mut Context<Self>) {
        self.held_color = Some(color);
        cx.notify();
    }

    /// The queue row's enabled buttons, in order: `Send now` (while it
    /// shows) and remove for a waiting text; remove, while it can be taken
    /// back, for one being sent; send again (when available) and discard for
    /// a held one.
    pub fn row_stops(&self) -> Vec<FocusHandle> {
        match &self.queued {
            None => Vec::new(),
            Some(Queued::Waiting { send_now: Some(_), .. }) => {
                vec![self.send_now_handle.clone(), self.remove_handle.clone()]
            }
            Some(Queued::Waiting { send_now: None, .. }) => vec![self.remove_handle.clone()],
            Some(Queued::Sending { remove: Some(_), .. }) => vec![self.remove_handle.clone()],
            Some(Queued::Sending { remove: None, .. }) => Vec::new(),
            Some(Queued::Held { resend: Resend::Available, .. }) => {
                vec![self.resend_handle.clone(), self.discard_handle.clone()]
            }
            Some(Queued::Held { resend: Resend::Unavailable(_), .. }) => vec![self.discard_handle.clone()],
        }
    }

    /// The stop button's handle while it shows (streaming).
    pub fn stop_button(&self) -> Option<FocusHandle> {
        (self.status == PromptStatus::Streaming).then(|| self.stop_handle.clone())
    }

    /// Which of its stops has keyboard focus, if one of them has it (for an
    /// owner that reports where focus is).
    pub fn focused(&self, window: &Window, cx: &App) -> Option<PromptFocus> {
        let stops = [
            (self.area.read(cx).focus_handle(cx), PromptFocus::Text),
            (self.send_now_handle.clone(), PromptFocus::SendNow),
            (self.remove_handle.clone(), PromptFocus::Remove),
            (self.resend_handle.clone(), PromptFocus::SendAgain),
            (self.discard_handle.clone(), PromptFocus::Discard),
            (self.stop_handle.clone(), PromptFocus::Stop),
        ];
        let actions = self.action_handles.iter().map(|(key, handle)| (handle.clone(), PromptFocus::Action(key.clone())));
        stops.into_iter().chain(actions).find(|(handle, _)| handle.is_focused(window)).map(|(_, stop)| stop)
    }

    fn blank(&self, cx: &App) -> bool {
        is_blank(self.area.read(cx).text())
    }

    fn request(&mut self, request: PromptRequest, cx: &mut Context<Self>) {
        match request {
            PromptRequest::Submit => {
                let text = self.area.read(cx).text().to_string();
                cx.emit(PromptInputEvent::Submit(text));
            }
            PromptRequest::Stop => cx.emit(PromptInputEvent::Stop),
        }
    }

    fn on_submit(&mut self, _: &PromptSubmit, _: &mut Window, cx: &mut Context<Self>) {
        let area = self.area.read(cx);
        if enter_submits(self.status, is_blank(area.text()), area.composing()) {
            self.request(PromptRequest::Submit, cx);
        }
        // Otherwise the enter is kept: nothing is asked, and nothing
        // around the input acts on it either.
    }

    fn on_stop(&mut self, _: &PromptStop, _: &mut Window, cx: &mut Context<Self>) {
        if escape_stops(self.status) {
            self.request(PromptRequest::Stop, cx);
        } else {
            cx.propagate();
        }
    }

    /// Enter, tab or shift-tab, offered to the owner's edit of the current
    /// line (G33): applied as one replacement, or passed on to what the key
    /// does with no owner. Kept from the owner while an input method
    /// composes (enter then reaches the input method), while suggestions
    /// show and while the text is read-only, so a disabled input never
    /// holds tab.
    fn line_key(&mut self, key: LineKey, cx: &mut Context<Self>) {
        let Some(owner) = self.line_edit.clone() else {
            return cx.propagate();
        };
        let area = self.area.read(cx);
        if area.composing() || area.read_only() || self.suggestions.is_some() {
            return cx.propagate();
        }
        match owner(key, area.text(), area.selection()) {
            Some(edit) if edit.range.is_empty() && edit.text.is_empty() => {}
            Some(edit) => self.area.update(cx, |area, cx| area.replace(edit.range, &edit.text, edit.cursor, cx)),
            None => cx.propagate(),
        }
    }

    /// A key the suggestions take: the owner's while they show. Enter while
    /// an input method composes goes on to the text area, which commits it.
    fn suggestion_key(&mut self, key: SuggestionKey, cx: &mut Context<Self>) {
        let composing = key == SuggestionKey::Enter && self.area.read(cx).composing();
        if self.suggestions.is_none() || composing {
            cx.propagate();
            return;
        }
        cx.emit(PromptInputEvent::SuggestionKey(key));
    }

    /// The suggestions above the text area: a row per suggestion, its
    /// label, hint and description on one line, the highlighted one on the
    /// accent; a press asks the owner. No row takes focus.
    fn suggestion_list(&self, suggestions: &Suggestions, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = cx.ui_theme();
        let (muted, accent, accent_fg, border, radius) =
            (t.muted_foreground, t.accent, t.accent_foreground, t.border, t.radius_md());
        let (popover, popover_fg) = (t.popover, t.popover_foreground);
        let rows: Vec<gpui::AnyElement> = suggestion_lines(suggestions)
            .into_iter()
            .filter_map(|line| match line {
                SuggestionLine::Heading(heading) => Some(Err(heading)),
                SuggestionLine::Row(ix) => suggestions.rows.get(ix).map(|row| Ok((ix, row))),
            })
            .map(|line| {
                let (ix, row) = match line {
                    Ok(row) => row,
                    // CommandGroup's heading: px-2 py-1.5 text-xs
                    // font-medium text-muted-foreground.
                    Err(heading) => {
                        let selector: SharedString = format!("prompt-suggestion-heading {heading}").into();
                        return div()
                            .debug_selector(move || selector.to_string())
                            .w_full()
                            .px_2()
                            .py_1p5()
                            .text_size(rems(0.75))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(muted)
                            .child(div().min_w_0().truncate().child(one_line(heading)))
                            .into_any_element();
                    }
                };
                let key = row.key.clone();
                let highlighted = ix == suggestions.highlighted;
                let selector: SharedString = format!("prompt-suggestion-{ix}").into();
                div()
                    .id(gpui::ElementId::Name(selector.clone()))
                    .debug_selector(move || selector.to_string())
                    .flex()
                    .items_center()
                    .gap_2()
                    .w_full()
                    .min_w_0()
                    .px_2()
                    .py_0p5()
                    .rounded(radius)
                    .cursor_pointer()
                    .when(highlighted, |d| d.bg(accent).text_color(accent_fg))
                    .child(div().flex_initial().min_w_0().truncate().child(one_line(row.label.clone())))
                    .when_some(row.hint.clone(), |d, hint| {
                        d.child(div().flex_initial().min_w_0().truncate().text_color(muted).child(one_line(hint)))
                    })
                    .when_some(row.description.clone(), |d, description| {
                        d.child(
                            div()
                                .debug_selector(|| "prompt-suggestion-description".into())
                                .flex_1()
                                .min_w(rems(3.))
                                .truncate()
                                .text_color(muted)
                                .child(one_line(description)),
                        )
                    })
                    .when_some(row.badge.clone(), |d, badge| {
                        d.child(
                            div()
                                .debug_selector(|| "prompt-suggestion-badge".into())
                                .flex_none()
                                .child(Badge::new(badge, muted).element(cx)),
                        )
                    })
                    .on_mouse_down(gpui::MouseButton::Left, cx.listener(move |_, _, window, cx| {
                        // The text area keeps focus: the press is the owner's.
                        window.prevent_default();
                        cx.emit(PromptInputEvent::SuggestionPressed(key.clone()));
                        cx.stop_propagation();
                    }))
                    .into_any_element()
            })
            .collect();
        div()
            .debug_selector(|| "prompt-suggestions".into())
            .flex()
            .flex_col()
            .w_full()
            .min_w_0()
            .p_1()
            .rounded(radius)
            .border_1()
            .border_color(border)
            // G13: a Command list on a popover's panel above the frame.
            .bg(popover)
            .text_color(popover_fg)
            .shadow_md()
            .text_size(rems(0.8125))
            .children(rows)
    }

    /// The tools of the bottom addon (decision 8): the add button, the
    /// owner's items as outline `sm` Model Selector buttons (the first at
    /// the row's end, `ml-auto`), the Context and the round
    /// submit. Each item's press asks the owner; none is a stop (G9).
    fn tools(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        fn id_of(selector: &SharedString) -> gpui::ElementId {
            gpui::ElementId::Name(selector.clone())
        }
        // The dropdown's root is its trigger's size: its open menu is out of
        // flow.
        let mut children: Vec<gpui::AnyElement> = vec![self.named(PromptTarget::Add, self.add_menu.clone())];
        let items = div().debug_selector(|| "prompt-footer".into()).ml_auto().flex().flex_wrap().items_center().gap_1();
        let items = items.children(self.footer.iter().enumerate().map(|(ix, item)| {
            let key = item.key().clone();
            let selector: SharedString = format!("prompt-footer-{ix}").into();
            let target = PromptTarget::Option(key.clone());
            // A pending item is drawn disabled and asks nothing.
            if item.pending() {
                let control = item.button(id_of(&selector)).disabled(true);
                return self.named(target, div().debug_selector(move || selector.to_string()).child(control));
            }
            // With choices: its dropdown takes the press itself.
            if let Some(menu) = self.footer_menu(&key) {
                return self.named(target, div().debug_selector(move || selector.to_string()).child(menu.clone()));
            }
            // A status with no choices asks nothing (G48).
            let asks = !matches!(item, FooterItem::Status { .. });
            let press = cx.listener(move |_, _: &gpui::MouseDownEvent, window, cx| {
                // The text area keeps focus: the press is the owner's.
                window.prevent_default();
                if asks {
                    cx.emit(PromptInputEvent::Footer(key.clone()));
                }
                cx.stop_propagation();
            });
            let control = item.button(id_of(&selector));
            let control = match item {
                FooterItem::Status { mark: FooterMark::Busy, .. } => control
                    .with_animation("prompt-footer-spinner", Animation::new(SPIN).repeat(), |b, turn| b.icon_turn(turn))
                    .into_any_element(),
                FooterItem::Select { .. } | FooterItem::OnOff { .. } | FooterItem::Status { .. } => control.into_any_element(),
            };
            self.named(
                target,
                div().debug_selector(move || selector.to_string()).on_mouse_down(gpui::MouseButton::Left, press).child(control),
            )
        }));
        children.push(items.into_any_element());
        if let Some(values) = self.context.clone() {
            let warning = self.held_color.unwrap_or(cx.ui_theme().destructive);
            let hover = cx.listener(|this, over: &bool, _, cx| this.hover_context(*over, Instant::now(), cx));
            children.push(
                ContextUsage::new("prompt-context", values)
                    .open(self.hover.open)
                    .warning_color(warning)
                    .on_hover(move |over, window, cx| hover(&over, window, cx))
                    .into_any_element(),
            );
        }
        children.push(self.submit_button(cx));
        div()
            .debug_selector(|| "prompt-tools".into())
            .flex()
            .flex_1()
            .flex_wrap()
            .items_center()
            .gap_1()
            .min_w_0()
            .children(children)
    }

    fn submit_button(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let request = button_request(self.status, self.blank(cx));
        let icon = match self.status {
            PromptStatus::Ready | PromptStatus::Disabled => Icon::ArrowUp,
            PromptStatus::Submitted => Icon::LoaderCircle,
            PromptStatus::Streaming => Icon::Square,
        };
        let name = match self.status {
            PromptStatus::Streaming => "Stop",
            PromptStatus::Ready | PromptStatus::Submitted | PromptStatus::Disabled => "Send",
        };
        let mut button = Button::icon_only("prompt-submit", icon, name)
            .size(ButtonSize::IconSm)
            .rounded_full()
            .disabled(request.is_none())
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(request) = request {
                    this.request(request, cx);
                }
            }));
        button = match self.status {
            PromptStatus::Streaming => button.focus(&self.stop_handle).tooltip_for("Stop", None),
            PromptStatus::Ready => button.tooltip_for("Send", None),
            PromptStatus::Submitted | PromptStatus::Disabled => button,
        };
        let wrapper = div().debug_selector(|| "prompt-submit".into()).flex_none();
        match self.status {
            PromptStatus::Submitted => self.named(
                PromptTarget::Submit,
                wrapper.child(button.with_animation("prompt-spinner", Animation::new(SPIN).repeat(), |b, turn| b.icon_turn(turn))),
            ),
            PromptStatus::Streaming => self.named(PromptTarget::Stop, wrapper.child(button)),
            PromptStatus::Ready | PromptStatus::Disabled => self.named(PromptTarget::Submit, wrapper.child(button)),
        }
    }

    fn queue_row(&self, queued: &Queued, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let row_button = |id: &'static str, icon: Icon, name: &'static str| {
            Button::icon_only(id, icon, name).variant(ButtonVariant::Ghost).size(ButtonSize::IconXs)
        };
        let emit = |event: PromptInputEvent| cx.listener(move |_, _, _, cx| cx.emit(event.clone()));
        // The remove button, named `name` (its tooltip too).
        let remove_button = |name: SharedString| {
            self.named(
                PromptTarget::Remove,
                div().debug_selector(|| "prompt-queue-remove".into()).child(
                    Button::icon_only("prompt-queue-remove", Icon::X, name.clone())
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::IconXs)
                        .focus(&self.remove_handle)
                        .tooltip_for(name, None)
                        .on_click(emit(PromptInputEvent::RemoveQueued)),
                ),
            )
        };
        let buttons: Vec<gpui::AnyElement> = match queued {
            // An outline `xs` text button, as tall as the row's icon buttons
            // (AI Elements' `QueueItemAction`, with a label), before the
            // remove button; its tooltip says what it will do.
            Queued::Waiting { send_now, .. } => send_now
                .iter()
                .map(|tooltip| {
                    self.named(
                        PromptTarget::SendNow,
                        div().debug_selector(|| "prompt-queue-send-now".into()).child(
                            // Named by its label first, then what it does, so
                            // assistive technology says what the tooltip says.
                            Button::new("prompt-queue-send-now", SEND_NOW)
                                .name(format!("{SEND_NOW}. {tooltip}"))
                                .variant(ButtonVariant::Outline)
                                .size(ButtonSize::Xs)
                                .focus(&self.send_now_handle)
                                .tooltip_for(tooltip.clone(), None)
                                .on_click(emit(PromptInputEvent::SendNow)),
                        ),
                    )
                })
                .chain([remove_button("Remove queued prompt".into())])
                .collect(),
            Queued::Sending { remove, .. } => remove.iter().cloned().map(remove_button).collect(),
            Queued::Held { resend, .. } => {
                let resend_button = row_button("prompt-queue-resend", Icon::Send, "Send again");
                let resend = match resend {
                    Resend::Available => div()
                        .id("prompt-queue-resend-frame")
                        .child(
                            resend_button
                                .focus(&self.resend_handle)
                                .tooltip_for("Send again", None)
                                .on_click(emit(PromptInputEvent::ResendQueued)),
                        ),
                    // A disabled button shows no tooltip; its frame says
                    // why it is disabled.
                    // On a plain element, so the theme scope's set is
                    // carried by hand, as a component's tooltip carries it.
                    Resend::Unavailable(why) => {
                        let (why, scope) = (why.clone(), cx.scoped_theme());
                        div()
                            .id("prompt-queue-resend-frame")
                            .tooltip_with(move |_, _| Tooltip::new(why.clone()).in_scope(scope))
                            .child(resend_button.disabled(true))
                    }
                };
                vec![
                    self.named(PromptTarget::SendAgain, resend.debug_selector(|| "prompt-queue-resend".into())),
                    self.named(
                        PromptTarget::Discard,
                        div().debug_selector(|| "prompt-queue-discard".into()).child(
                            row_button("prompt-queue-discard", Icon::X, "Discard")
                                .focus(&self.discard_handle)
                                .tooltip_for("Discard", None)
                                .on_click(emit(PromptInputEvent::RemoveQueued)),
                        ),
                    ),
                ]
            }
        };
        // G6: a muted `xs` Item of its own above the frame, the text's first
        // line as its title, its label (`queued`, `not sent · reason`) as its
        // description, the buttons as its actions.
        buttons.into_iter().fold(
            Item::new()
                .variant(ItemVariant::Muted)
                .size(ItemSize::Xs)
                .debug_selector("prompt-queue-row")
                .title(first_line(queued.text()).to_string())
                .description(queued.label()),
            Item::action,
        )
    }

    /// The attachments' row: each item a small bordered chip, wrapping onto
    /// more lines when the row is full.
    fn attachment_row(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let items = self.attachments.iter().enumerate().map(|(ix, item)| {
            let key = item.key.clone();
            let remove = Button::icon_only(gpui::ElementId::NamedInteger("prompt-attachment-remove".into(), ix as u64), Icon::X, "Remove attachment")
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::IconXs)
                .tooltip_for("Remove attachment", None)
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(PromptInputEvent::RemoveAttachment(key.clone()))));
            let selector: SharedString = format!("prompt-attachment-{ix}").into();
            let remove_selector: SharedString = format!("prompt-attachment-remove-{ix}").into();
            // An `sm` Attachment, its picture covering its square.
            let attachment = Attachment::new(gpui::ElementId::NamedInteger("prompt-attachment".into(), ix as u64), item.icon, item.name.clone())
                .size(AttachmentSize::Sm)
                .picture(item.picture.clone())
                .action(div().debug_selector(move || remove_selector.to_string()).child(remove));
            let attachment = match item.detail.clone() {
                Some(detail) => attachment.description(detail),
                None => attachment,
            };
            div().debug_selector(move || selector.to_string()).min_w_0().child(attachment)
        });
        div()
            .debug_selector(|| "prompt-attachments".into())
            .flex()
            .flex_wrap()
            .gap_1()
            .w_full()
            .min_w_0()
            .text_size(rems(0.75))
            .children(items)
    }
}

impl Render for PromptInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.close_gone(window, cx);
        let row = self.queued.clone().map(|queued| self.queue_row(&queued, cx));
        let attachments = (!self.attachments.is_empty()).then(|| self.attachment_row(cx));
        // An outline button after the reason, at the toolbar's height.
        // The first is `prompt-action`, as with one; the others add their
        // place (`prompt-action-1`, …).
        let action: Vec<_> = self
            .actions
            .iter()
            .enumerate()
            .filter(|_| !self.actions_hidden)
            .filter_map(|(ix, action)| {
                let handle = self.action_handle(&action.key)?.clone();
                let id: SharedString = if ix == 0 { "prompt-action".into() } else { format!("prompt-action-{ix}").into() };
                let key = action.key.clone();
                Some(self.named(
                    PromptTarget::Action(action.key.clone()),
                    div().debug_selector({
                        let id = id.clone();
                        move || id.to_string()
                    })
                    .flex_none()
                    .child(
                        Button::new(id, action.label.clone())
                            .variant(ButtonVariant::Outline)
                            .size(ButtonSize::Sm)
                            .focus(&handle)
                            .on_click(cx.listener(move |_, _, _, cx| cx.emit(PromptInputEvent::Action(key.clone())))),
                    ),
                ))
            })
            .collect();
        let suggestions = self.suggestions.clone().map(|suggestions| self.suggestion_list(&suggestions, cx));
        let tools = self.tools(cx);
        let focused = window.focused(cx).is_some_and(|focus| focus == self.area.read(cx).focus_handle(cx));
        // While suggestions show, their keys are bound in this context.
        let mut context = KeyContext::default();
        context.add("PromptInput");
        if self.suggestions.is_some() {
            context.add("PromptSuggesting");
        }
        // While the ghost text shows, tab is its fill (G39).
        let ghost = self.ghost.clone().filter(|_| self.ghost_visible(cx));
        if ghost.is_some() {
            context.add("PromptGhost");
        }
        // G2: the reason and its actions open the bottom addon, keeping
        // their stops right after the text area.
        // It takes a line of its own in a narrow zone, the tools wrapping
        // under it.
        let warning = self.reason_warning && self.reason.is_some();
        let reason = (!self.actions_hidden && (self.reason.is_some() || !action.is_empty())).then(|| {
            div()
                .flex()
                .items_center()
                .gap_2()
                .flex_1()
                .min_w(rems(12.))
                .children(warning.then(|| Icon::TriangleAlert.size(rems(0.875)).color(cx.ui_theme().destructive)))
                .child(
                    InputGroupText::new(self.reason.clone().unwrap_or_default())
                        .warning(warning)
                        .debug_selector("prompt-reason"),
                )
                .children(action)
        });
        let disabled = self.status == PromptStatus::Disabled;
        let area = div()
            .debug_selector(|| "prompt-area".into())
            .key_context(context)
            .on_action(cx.listener(Self::on_submit))
            .on_action(cx.listener(Self::on_stop))
            .on_action(cx.listener(|this, _: &PromptLineEnter, _, cx| this.line_key(LineKey::Enter, cx)))
            .on_action(cx.listener(|this, _: &PromptLineIndent, _, cx| this.line_key(LineKey::Indent, cx)))
            .on_action(cx.listener(|this, _: &PromptLineOutdent, _, cx| this.line_key(LineKey::Outdent, cx)))
            .on_action(cx.listener(|this, _: &PromptSuggestionUp, _, cx| this.suggestion_key(SuggestionKey::Up, cx)))
            .on_action(cx.listener(|this, _: &PromptSuggestionDown, _, cx| this.suggestion_key(SuggestionKey::Down, cx)))
            .on_action(cx.listener(|this, _: &PromptSuggestionEnter, _, cx| this.suggestion_key(SuggestionKey::Enter, cx)))
            .on_action(cx.listener(|this, _: &PromptSuggestionTab, _, cx| this.suggestion_key(SuggestionKey::Tab, cx)))
            .on_action(cx.listener(|this, _: &PromptSuggestionEscape, _, cx| this.suggestion_key(SuggestionKey::Escape, cx)))
            .on_action(cx.listener(Self::on_ghost_accept))
            .relative()
            .child(InputGroupTextarea::new(&self.area))
            .children(ghost.map(|ghost| self.ghost_overlay(&ghost, window, cx)));
        let area = self.named(PromptTarget::Text, area);
        div()
            .flex()
            .flex_col()
            .gap_1p5()
            .w_full()
            .min_w_0()
            .children(row)
            .children(suggestions)
            .child(
                InputGroup::new()
                    .focused(focused)
                    .disabled(disabled)
                    // The reason and its actions come first, at full
                    // opacity, above the text (decision 15).
                    .children(reason.map(|reason| InputGroupAddon::new(InputGroupAlign::BlockStart).child(reason)))
                    .children(attachments.map(|row| InputGroupAddon::new(InputGroupAlign::BlockStart).child(row)))
                    // The context wraps the text area alone, so the row's
                    // and the toolbar's buttons keep their own enter.
                    .child(area)
                    .child(
                        InputGroupAddon::new(InputGroupAlign::BlockEnd)
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap_2()
                                    .w_full()
                                    .min_w_0()
                                    .when(disabled, |d| d.opacity(0.5))
                                    .child(tools),
                            ),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui::{AppContext, Bounds, EntityInputHandler, Modifiers, Pixels, VisualTestContext, actions, px};

    use super::*;
    use crate::components::{HOVER_CLOSE_DELAY, HOVER_OPEN_DELAY};
    use crate::test_support;

    actions!(prompt_input_tests, [OwnerEscape, OwnerNext, OwnerPrevious]);

    #[test]
    fn the_button_and_the_keys_follow_the_status() {
        use PromptStatus::{Disabled, Ready, Streaming, Submitted};
        assert_eq!(button_request(Ready, false), Some(PromptRequest::Submit));
        assert_eq!(button_request(Ready, true), None);
        assert_eq!(button_request(Streaming, true), Some(PromptRequest::Stop));
        assert_eq!(button_request(Streaming, false), Some(PromptRequest::Stop));
        assert_eq!(button_request(Submitted, false), None);
        assert_eq!(button_request(Disabled, false), None);
        assert!(enter_submits(Ready, false, false));
        assert!(enter_submits(Streaming, false, false));
        assert!(!enter_submits(Ready, true, false));
        assert!(!enter_submits(Ready, false, true));
        assert!(enter_submits(Submitted, false, false));
        assert!(!enter_submits(Submitted, true, false) && !enter_submits(Submitted, false, true));
        assert!(!enter_submits(Disabled, false, false));
        assert!(escape_stops(Streaming));
        assert!(!escape_stops(Ready) && !escape_stops(Submitted) && !escape_stops(Disabled));
        assert!(is_blank("") && is_blank(" \n\t ") && !is_blank(" x "));
    }

    #[test]
    fn the_row_shows_the_first_line_and_the_label() {
        assert_eq!(first_line("next\nand more"), "next");
        assert_eq!(first_line(""), "");
        let waiting = Queued::waiting("next");
        assert_eq!(waiting.label(), "queued");
        let until = Queued::Waiting { text: "next".into(), until: Some("after the question is answered".into()), send_now: None };
        assert_eq!(until.label(), "queued · after the question is answered");
        let held = |why| Queued::Held { text: "next".into(), why, resend: Resend::Available };
        let not_sent = held(HeldWhy::NotSent("the turn was stopped".into()));
        assert_eq!((not_sent.text().as_ref(), not_sent.label().as_ref()), ("next", "not sent · the turn was stopped"));
        // It may have been sent, so the row doesn't say it wasn't.
        assert_eq!(held(HeldWhy::Unsure("the agent may have received it".into())).label(), "the agent may have received it");
    }

    struct Host {
        input: Entity<PromptInput>,
        events: Rc<RefCell<Vec<PromptInputEvent>>>,
        escapes: usize,
        /// Where tab and shift-tab went on to, as a focus scope would send
        /// them: the owner's next and previous stop.
        moves: Vec<&'static str>,
        _events: Subscription,
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .key_context("Owner")
                .on_action(cx.listener(|this, _: &OwnerEscape, _, _| this.escapes += 1))
                .on_action(cx.listener(|this, _: &OwnerNext, _, _| this.moves.push("next")))
                .on_action(cx.listener(|this, _: &OwnerPrevious, _, _| this.moves.push("previous")))
                .w(px(600.))
                .p(px(10.))
                .child(self.input.clone())
        }
    }

    type Events = Rc<RefCell<Vec<PromptInputEvent>>>;

    fn host() -> (Entity<Host>, Entity<PromptInput>, Events, &'static mut VisualTestContext) {
        let mut app = test_support::app();
        app.update(|cx| {
            cx.bind_keys([
                gpui::KeyBinding::new("escape", OwnerEscape, Some("Owner")),
                gpui::KeyBinding::new("tab", OwnerNext, Some("Owner")),
                gpui::KeyBinding::new("shift-tab", OwnerPrevious, Some("Owner")),
            ])
        });
        let (host, cx) = app.add_window_view(|_, cx| {
            let input = cx.new(PromptInput::new);
            let events = Events::default();
            let sink = events.clone();
            let subscription = cx.subscribe(&input, move |_, _, event: &PromptInputEvent, _| {
                sink.borrow_mut().push(event.clone());
            });
            Host { input, events, escapes: 0, moves: Vec::new(), _events: subscription }
        });
        let (input, events) = host.read_with(cx, |host, _| (host.input.clone(), host.events.clone()));
        let cx: &'static mut VisualTestContext = Box::leak(Box::new(cx.clone()));
        cx.update(|window, cx| input.read(cx).focus_handle(cx).focus(window, cx));
        cx.run_until_parked();
        (host, input, events, cx)
    }

    fn update(input: &Entity<PromptInput>, cx: &mut VisualTestContext, f: impl FnOnce(&mut PromptInput, &mut Context<PromptInput>)) {
        cx.update(|_, cx| input.update(cx, f));
        cx.run_until_parked();
    }

    fn bounds(selector: &'static str, cx: &mut VisualTestContext) -> Option<Bounds<Pixels>> {
        cx.debug_bounds(selector)
    }

    fn click(selector: &'static str, cx: &mut VisualTestContext) {
        let at = bounds(selector, cx).unwrap_or_else(|| panic!("{selector} is drawn")).center();
        cx.simulate_click(at, Modifiers::none());
        cx.run_until_parked();
    }

    fn take(events: &Events) -> Vec<PromptInputEvent> {
        std::mem::take(&mut *events.borrow_mut())
    }

    /// The spec's "Stop while streaming": the button asks to stop, not to
    /// submit, and so does escape; ready, escape is the owner's.
    #[test]
    fn stop_while_streaming() {
        let (host, input, events, cx) = host();
        cx.simulate_input("hello");
        update(&input, cx, |input, cx| input.set_status(PromptStatus::Streaming, cx));
        click("prompt-submit", cx);
        assert_eq!(take(&events), [PromptInputEvent::Stop]);
        cx.update(|window, cx| input.read(cx).focus_handle(cx).focus(window, cx));
        cx.simulate_keystrokes("escape");
        assert_eq!(take(&events), [PromptInputEvent::Stop]);
        // While streaming, enter still submits (the owner queues it).
        cx.simulate_keystrokes("enter");
        assert_eq!(take(&events), [PromptInputEvent::Submit("hello".into())]);
        // The stop button is a stop, and takes enter itself.
        let stop = input.read_with(cx, |input, _| input.stop_button()).expect("streaming");
        cx.update(|window, cx| stop.focus(window, cx));
        cx.run_until_parked();
        cx.simulate_keystrokes("enter");
        assert_eq!(take(&events), [PromptInputEvent::Stop]);
        update(&input, cx, |input, cx| input.set_status(PromptStatus::Ready, cx));
        assert!(input.read_with(cx, |input, _| input.stop_button()).is_none());
        cx.update(|window, cx| input.read(cx).focus_handle(cx).focus(window, cx));
        cx.simulate_keystrokes("escape");
        assert!(take(&events).is_empty());
        assert_eq!(host.read_with(cx, |host, _| host.escapes), 1);
        // The draft is the owner's to clear.
        assert_eq!(input.read_with(cx, |input, cx| input.text(cx).to_string()), "hello");
    }

    /// The spec's "Blank text": ready and blank, the button is disabled
    /// and enter asks nothing; with text, both submit.
    #[test]
    fn blank_text_asks_nothing() {
        let (_, input, events, cx) = host();
        cx.simulate_keystrokes("enter");
        click("prompt-submit", cx);
        cx.simulate_input("  ");
        cx.simulate_keystrokes("enter");
        assert!(take(&events).is_empty());
        assert_eq!(input.read_with(cx, |input, cx| input.text(cx).to_string()), "  ");
        cx.simulate_input("go");
        click("prompt-submit", cx);
        assert_eq!(take(&events), [PromptInputEvent::Submit("  go".into())]);
        cx.update(|window, cx| input.read(cx).focus_handle(cx).focus(window, cx));
        cx.simulate_keystrokes("enter");
        assert_eq!(take(&events), [PromptInputEvent::Submit("  go".into())]);
        // Submitted, enter asks and the button doesn't; disabled, neither.
        let submit = || PromptInputEvent::Submit("  go".into());
        for (status, asked) in [(PromptStatus::Submitted, vec![submit(), submit()]), (PromptStatus::Disabled, vec![])] {
            update(&input, cx, |input, cx| input.set_status(status, cx));
            cx.simulate_keystrokes("enter ctrl-enter");
            assert_eq!(take(&events), asked, "{status:?}");
            click("prompt-submit", cx);
            assert!(take(&events).is_empty(), "{status:?}");
        }
        // Disabled, the text is read-only.
        cx.update(|window, cx| input.read(cx).focus_handle(cx).focus(window, cx));
        cx.simulate_input("x");
        assert_eq!(input.read_with(cx, |input, cx| input.text(cx).to_string()), "  go");
    }

    /// Enter while an input method composes commits the text and asks
    /// nothing.
    #[test]
    fn enter_while_composing_submits_nothing() {
        let (_, input, events, cx) = host();
        cx.simulate_input("ab");
        let area = input.read_with(cx, |input, _| input.area().clone());
        cx.update(|window, cx| {
            area.update(cx, |area, cx| area.replace_and_mark_text_in_range(None, "e", None, window, cx));
        });
        cx.simulate_keystrokes("enter");
        assert!(take(&events).is_empty());
    }

    /// The spec's "Queued row": a row above the text area shows the text
    /// with a remove button, which asks to remove it, by pointer and by
    /// key, and the draft is untouched.
    #[test]
    fn a_queued_row_asks_to_remove() {
        let (_, input, events, cx) = host();
        cx.simulate_input("draft");
        update(&input, cx, |input, cx| input.set_queued(Some(Queued::waiting("next")), cx));
        let row = bounds("prompt-queue-row", cx).expect("the row shows");
        let area = bounds("prompt-area", cx).expect("drawn");
        assert!(row.bottom() <= area.top(), "{row:?} above {area:?}");
        click("prompt-queue-remove", cx);
        assert_eq!(take(&events), [PromptInputEvent::RemoveQueued]);
        let stops = input.read_with(cx, |input, _| input.row_stops());
        assert_eq!(stops.len(), 1);
        cx.update(|window, cx| stops[0].focus(window, cx));
        cx.run_until_parked();
        cx.simulate_keystrokes("space");
        cx.simulate_keystrokes("enter");
        assert_eq!(take(&events), [PromptInputEvent::RemoveQueued, PromptInputEvent::RemoveQueued]);
        assert_eq!(input.read_with(cx, |input, cx| input.text(cx).to_string()), "draft");
        // Gone, the text area moves up to the top (gpui keeps a selector's
        // last bounds, so the row's own can't show it is gone).
        update(&input, cx, |input, cx| input.set_queued(None, cx));
        assert_eq!(bounds("prompt-area", cx).map(|b| b.top()), Some(px(11.)), "inside the frame's border");
        assert!(input.read_with(cx, |input, _| input.row_stops()).is_empty());
    }

    fn send_now_row(tooltip: &'static str) -> Queued {
        Queued::Waiting { text: "Also update the changelog".into(), until: None, send_now: Some(tooltip.into()) }
    }

    /// `agents-prompt-ghost-text-send-now`'s queue row: `Send now` sits
    /// before the remove button on the row, asks the owner by pointer and by
    /// key, touches no text, and is the first of the row's stops; the remove
    /// button after it still asks to remove. With no `send_now` the row is
    /// as before.
    #[test]
    fn send_now_comes_before_remove_and_asks_the_owner() {
        let (_, input, events, cx) = host();
        cx.simulate_input("draft");
        update(&input, cx, |input, cx| input.set_queued(Some(Queued::waiting("next")), cx));
        assert!(bounds("prompt-queue-send-now", cx).is_none(), "no capability, no button");
        assert_eq!(input.read_with(cx, |input, _| input.row_stops()).len(), 1);
        update(&input, cx, |input, cx| input.set_queued(Some(send_now_row("Give it to the agent now")), cx));
        let (row, now, remove) = (
            bounds("prompt-queue-row", cx).expect("the row shows"),
            bounds("prompt-queue-send-now", cx).expect("the button shows"),
            bounds("prompt-queue-remove", cx).expect("the remove button shows"),
        );
        assert!(now.right() <= remove.left(), "before the remove button: {now:?} {remove:?}");
        assert!(row.contains(&now.origin) && now.right() <= row.right() && remove.right() <= row.right(), "{row:?}");
        assert_eq!(now.size.height, remove.size.height, "as tall as the row's icon button");
        click("prompt-queue-send-now", cx);
        click("prompt-queue-remove", cx);
        assert_eq!(take(&events), [PromptInputEvent::SendNow, PromptInputEvent::RemoveQueued]);
        let stops = input.read_with(cx, |input, _| input.row_stops());
        assert_eq!(stops.len(), 2, "send now, then remove");
        for stop in &stops {
            cx.update(|window, cx| stop.focus(window, cx));
            cx.run_until_parked();
            cx.simulate_keystrokes("space");
        }
        assert_eq!(take(&events), [PromptInputEvent::SendNow, PromptInputEvent::RemoveQueued]);
        cx.update(|window, cx| stops[0].focus(window, cx));
        assert_eq!(cx.update(|window, cx| input.read(cx).focused(window, cx)), Some(PromptFocus::SendNow));
        assert_eq!(input.read_with(cx, |input, cx| input.text(cx).to_string()), "draft", "the draft is untouched");
    }

    /// The row while its text is on its way to the agent: `Sending…` in
    /// place of `queued`, no `Send now`, a remove button only while the
    /// owner says it can be taken back, named as the owner says.
    #[test]
    fn a_sending_row_reads_sending_and_offers_no_send_now() {
        let (_, input, events, cx) = host();
        update(&input, cx, |input, cx| input.set_queued(Some(send_now_row("Stop the turn, then send")), cx));
        assert!(bounds("prompt-queue-send-now", cx).is_some());
        let sending = |remove: Option<&'static str>| Queued::Sending { text: "next".into(), remove: remove.map(Into::into) };
        assert_eq!(sending(None).label(), "Sending…");
        update(&input, cx, |input, cx| input.set_queued(Some(sending(None)), cx));
        assert!(input.read_with(cx, |input, _| input.row_stops()).is_empty(), "nothing to press");
        update(&input, cx, |input, cx| input.set_queued(Some(sending(Some("Discard"))), cx));
        assert_eq!(input.read_with(cx, |input, _| input.row_stops()).len(), 1);
        click("prompt-queue-remove", cx);
        assert_eq!(take(&events), [PromptInputEvent::RemoveQueued]);
        assert_eq!(input.read_with(cx, |input, _| input.queued().map(|q| q.label())), Some("Sending…".into()));
    }

    /// In a 240px input a long text is cut and the row's buttons stay whole
    /// inside the row, `Send now` and remove side by side.
    #[test]
    fn a_narrow_row_keeps_both_buttons_whole() {
        let (host, cx) = sized(240.);
        let input = host.read_with(cx, |host, _| host.input.clone());
        update(&input, cx, |input, cx| input.set_status(PromptStatus::Ready, cx));
        let long = "An instruction long enough that it can never fit the width of a narrow row, however it wraps".into();
        let queued = Queued::Waiting { text: long, until: None, send_now: Some("Stop the turn, then send".into()) };
        update(&input, cx, |input, cx| input.set_queued(Some(queued), cx));
        let (row, now, remove) = (
            bounds("prompt-queue-row", cx).expect("drawn"),
            bounds("prompt-queue-send-now", cx).expect("drawn"),
            bounds("prompt-queue-remove", cx).expect("drawn"),
        );
        assert!(row.right() <= px(240.), "{row:?}");
        assert!(now.right() <= remove.left() && remove.right() <= row.right(), "{now:?} {remove:?} in {row:?}");
        assert!(now.size.width >= px("Send now".len() as f32 * 0.6 * 12.), "the label whole: {now:?}");
    }

    fn item(key: &str, name: &str, detail: Option<&str>) -> AttachmentItem {
        AttachmentItem {
            key: key.to_string().into(),
            icon: Icon::FileText,
            name: name.to_string().into(),
            detail: detail.map(|detail| detail.to_string().into()),
            picture: None,
        }
    }

    /// The spec's "Prompt input attachments": the row sits under the queue
    /// row and above the text area, a long name is cut to the row's width,
    /// a press on a remove mark asks the owner with its key and changes
    /// nothing, and the items add no focus stop; none hides the row.
    #[test]
    fn the_attachments_row_asks_the_owner_to_remove_and_takes_no_stop() {
        let (_, input, events, cx) = host();
        cx.simulate_input("draft");
        update(&input, cx, |input, cx| input.set_queued(Some(Queued::waiting("next")), cx));
        let stops = input.read_with(cx, |input, _| input.row_stops()).len();
        let long = "cargo test --workspace --locked -- --nocapture and a great deal more besides";
        let items = vec![item("a", long, Some("12 KiB")), item("b", "main.rs", None)];
        update(&input, cx, |input, cx| input.set_attachments(items.clone(), cx));
        let (queue, row, area) = (
            bounds("prompt-queue-row", cx).expect("the queue row shows"),
            bounds("prompt-attachments", cx).expect("the row shows"),
            bounds("prompt-area", cx).expect("drawn"),
        );
        assert!(queue.bottom() <= row.top() && row.bottom() <= area.top(), "{queue:?} {row:?} {area:?}");
        let first = bounds("prompt-attachment-0", cx).expect("drawn");
        assert!(first.right() <= row.right() + px(0.5), "the long name is cut: {first:?} in {row:?}");
        click("prompt-attachment-remove-1", cx);
        assert_eq!(take(&events), [PromptInputEvent::RemoveAttachment("b".into())]);
        assert_eq!(input.read_with(cx, |input, _| input.attachments().to_vec()), items, "the owner's to change");
        assert_eq!(input.read_with(cx, |input, _| input.row_stops()).len(), stops, "no stop added");
        update(&input, cx, |input, cx| {
            input.set_queued(None, cx);
            input.set_attachments(Vec::new(), cx);
        });
        assert_eq!(bounds("prompt-area", cx).map(|b| b.top()), Some(px(11.)), "no row: inside the frame's border");
    }

    /// `agents-prompt-images` 5.1: an item with a picture draws it in its
    /// icon's place, its bytes undecodable or not (GPUI's `img` shows the
    /// icon for one it can't draw); one without draws no picture; and a
    /// picture adds no focus stop.
    #[test]
    fn an_attachment_with_a_picture_draws_it_in_the_icons_place() {
        let (_, input, _, cx) = host();
        let stops = input.read_with(cx, |input, _| input.row_stops()).len();
        update(&input, cx, |input, cx| input.set_attachments(vec![item("a", "main.rs", None)], cx));
        assert!(bounds("attachment-picture", cx).is_none(), "no picture without one");
        let picture = Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Png, b"not a png".to_vec()));
        let with = AttachmentItem { picture: Some(picture), icon: Icon::Image, ..item("b", "pasted image", Some("PNG · 9 B")) };
        update(&input, cx, |input, cx| input.set_attachments(vec![with], cx));
        let drawn = bounds("attachment-picture", cx).expect("the picture's place is drawn");
        let row = bounds("prompt-attachment-0", cx).expect("drawn");
        assert!(drawn.left() >= row.left() && drawn.right() <= row.right(), "{drawn:?} in {row:?}");
        assert!(drawn.size.width > px(0.) && drawn.size.width == drawn.size.height, "a square: {drawn:?}");
        assert_eq!(input.read_with(cx, |input, _| input.row_stops()).len(), stops, "no stop added");
    }

    /// The spec's "Held row": send again and discard each ask the owner,
    /// and the text area's text is unchanged; send again unavailable is no
    /// stop and asks nothing.
    #[test]
    fn a_held_row_asks_to_resend_or_discard() {
        let (_, input, events, cx) = host();
        cx.simulate_input("draft");
        let held = |resend| Queued::Held { text: "next".into(), why: HeldWhy::NotSent("the turn was stopped".into()), resend };
        update(&input, cx, |input, cx| input.set_queued(Some(held(Resend::Available)), cx));
        click("prompt-queue-resend", cx);
        click("prompt-queue-discard", cx);
        assert_eq!(take(&events), [PromptInputEvent::ResendQueued, PromptInputEvent::RemoveQueued]);
        let stops = input.read_with(cx, |input, _| input.row_stops());
        assert_eq!(stops.len(), 2);
        for stop in &stops {
            cx.update(|window, cx| stop.focus(window, cx));
            cx.run_until_parked();
            cx.simulate_keystrokes("space");
        }
        assert_eq!(take(&events), [PromptInputEvent::ResendQueued, PromptInputEvent::RemoveQueued]);
        assert_eq!(input.read_with(cx, |input, cx| input.text(cx).to_string()), "draft");
        update(&input, cx, |input, cx| {
            input.set_queued(Some(held(Resend::Unavailable("the agent isn't ready".into()))), cx)
        });
        click("prompt-queue-resend", cx);
        assert!(take(&events).is_empty());
        assert_eq!(input.read_with(cx, |input, _| input.row_stops()), [stops[1].clone()]);
    }

    /// An action after the reason asks the owner, by pointer and by key,
    /// is a stop while it shows and is named by `focused`; taken away, it is
    /// no stop. The draft is untouched.
    #[test]
    fn the_reason_lines_action_asks_the_owner() {
        let (_, input, events, cx) = host();
        cx.simulate_input("draft");
        assert!(input.read_with(cx, |input, _| input.action_stop()).is_none());
        update(&input, cx, |input, cx| {
            input.set_status(PromptStatus::Disabled, cx);
            input.set_reason(Some("the agent has exited".into()), cx);
            input.set_action(Some("Continue conversation".into()), cx);
        });
        let reason = bounds("prompt-action", cx).expect("the action shows");
        let area = bounds("prompt-area", cx).expect("drawn");
        assert!(reason.bottom() <= area.top(), "{reason:?} above {area:?} (decision 15)");
        click("prompt-action", cx);
        let continuing = || PromptInputEvent::Action("Continue conversation".into());
        assert_eq!(take(&events), [continuing()]);
        let stop = input.read_with(cx, |input, _| input.action_stop()).expect("a stop");
        cx.update(|window, cx| stop.focus(window, cx));
        cx.run_until_parked();
        assert_eq!(
            cx.update(|window, cx| input.read(cx).focused(window, cx)),
            Some(PromptFocus::Action("Continue conversation".into()))
        );
        cx.simulate_keystrokes("enter");
        cx.simulate_keystrokes("space");
        assert_eq!(take(&events), [continuing(), continuing()]);
        assert_eq!(input.read_with(cx, |input, cx| input.text(cx).to_string()), "draft");
        update(&input, cx, |input, cx| input.set_action(None, cx));
        assert!(input.read_with(cx, |input, _| input.action_stop()).is_none());
    }

    /// Several actions show in order, each a stop that asks with its key;
    /// one kept while the others change keeps its handle, and its focus.
    #[test]
    fn several_actions_ask_by_key_and_keep_their_stops() {
        let (_, input, events, cx) = host();
        let action = |key: &'static str, label: &'static str| PromptAction { key: key.into(), label: label.into() };
        update(&input, cx, |input, cx| {
            input.set_status(PromptStatus::Disabled, cx);
            input.set_actions(vec![action("continue", "Continue"), action("list", "List…"), action("new", "New")], cx);
        });
        let first = bounds("prompt-action", cx).expect("the first shows");
        let second = bounds("prompt-action-1", cx).expect("the second shows");
        let third = bounds("prompt-action-2", cx).expect("the third shows");
        assert!(first.right() <= second.left() && second.right() <= third.left(), "in order");
        click("prompt-action-2", cx);
        assert_eq!(take(&events), [PromptInputEvent::Action("new".into())]);
        let stops = input.read_with(cx, |input, _| input.action_stops());
        assert_eq!(stops.len(), 3);
        cx.update(|window, cx| stops[1].focus(window, cx));
        cx.run_until_parked();
        update(&input, cx, |input, cx| input.set_actions(vec![action("list", "List…"), action("new", "New")], cx));
        assert_eq!(input.read_with(cx, |input, _| input.action_stops()), stops[1..].to_vec());
        assert_eq!(cx.update(|window, cx| input.read(cx).focused(window, cx)), Some(PromptFocus::Action("list".into())));
        cx.simulate_keystrokes("enter");
        assert_eq!(take(&events), [PromptInputEvent::Action("list".into())]);
    }

    /// OpenSpec change `agents-fast-start`, decision 15: a reason, however
    /// long, sits above the text, so the add button keeps its place whether
    /// the input is ready or disabled with one.
    #[test]
    fn a_reason_above_the_text_leaves_the_add_button_where_it_was() {
        let (_, input, _, cx) = host();
        let ready = bounds("prompt-add", cx).expect("the add button");
        update(&input, cx, |input, cx| {
            input.set_status(PromptStatus::Disabled, cx);
            input.set_reason(Some("connecting to the terminal server, which takes a while".into()), cx);
        });
        let disabled = bounds("prompt-add", cx).expect("the add button");
        assert_eq!((disabled.origin.x, disabled.size), (ready.origin.x, ready.size), "{ready:?} then {disabled:?}");
        let (reason, area) = (bounds("prompt-reason", cx).unwrap(), bounds("prompt-area", cx).unwrap());
        assert!(reason.bottom() <= area.top(), "{reason:?} above {area:?}");
    }

    /// A pending footer item keeps its place, is drawn disabled, and a
    /// press asks the owner nothing (`agents-fast-start`, decision 9).
    #[test]
    fn a_pending_footer_item_keeps_its_place_and_asks_nothing() {
        let (_, input, events, cx) = host();
        let item = |key: &'static str, pending: bool| FooterItem::Select {
            key: key.into(),
            label: key.into(),
            value: key.into(),
            choices: Vec::new(),
            pending,
            tone: FooterTone::Default,
        };
        update(&input, cx, |input, cx| input.set_footer(vec![item("mode", true), item("model", false)], cx));
        let (first, second) = (bounds("prompt-footer-0", cx).expect("shown"), bounds("prompt-footer-1", cx).expect("shown"));
        assert!(first.right() <= second.left(), "{first:?} before {second:?}");
        click("prompt-footer-0", cx);
        assert!(take(&events).is_empty(), "a pending item asks nothing");
        click("prompt-footer-1", cx);
        assert_eq!(take(&events), [PromptInputEvent::Footer("model".into())]);
        let stops = input.read_with(cx, |input, _| input.row_stops());
        assert!(stops.is_empty(), "no stop: {stops:?}");
    }

    /// A disabled prompt input showing `CONNECTING` in a host of a given
    /// width, and a line of the reason's size to measure one line by.
    struct WidthHost {
        width: f32,
        input: Entity<PromptInput>,
    }

    const CONNECTING: &str = "connecting to the terminal server";

    impl Render for WidthHost {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .flex()
                .flex_col()
                .child(div().debug_selector(|| "one-line".into()).text_size(rems(0.875)).child("x"))
                .child(div().w(px(self.width)).flex().flex_col().child(self.input.clone()))
        }
    }

    fn sized(width: f32) -> (Entity<WidthHost>, &'static mut VisualTestContext) {
        let mut app = test_support::app();
        let (host, cx) = app.add_window_view(move |_, cx| {
            let input = cx.new(|cx| {
                let mut input = PromptInput::new(cx);
                input.set_status(PromptStatus::Disabled, cx);
                input.set_reason(Some(CONNECTING.into()), cx);
                input
            });
            WidthHost { width, input }
        });
        let cx: &'static mut VisualTestContext = Box::leak(Box::new(cx.clone()));
        cx.run_until_parked();
        (host, cx)
    }

    /// The spec's "Reason line in a narrow input": at 240px the reason
    /// wraps at the input's width, holding at least `connecting` (0.6em a
    /// character in gpui's test text system, at `text-sm`) on its first line, on at most
    /// two lines.
    #[test]
    fn the_reason_wraps_at_a_narrow_inputs_width() {
        let (_, cx) = sized(240.);
        let line = bounds("one-line", cx).expect("drawn");
        let reason = bounds("prompt-reason", cx).expect("drawn");
        assert!(reason.size.width >= px("connecting".len() as f32 * 0.6 * 14.), "{reason:?}");
        assert!(reason.size.height < line.size.height * 3., "{reason:?} on more than two lines of {line:?}");
    }

    /// The spec's "After the width changes": drawn at 600px and then at
    /// 240px, the reason is laid out as a first draw at 240px lays it out.
    #[test]
    fn the_reason_follows_a_width_change() {
        let (_, fresh) = sized(240.);
        let expected = bounds("prompt-reason", fresh).expect("drawn");
        let (host, cx) = sized(600.);
        let wide = bounds("prompt-reason", cx).expect("drawn");
        assert!(wide.size.width >= expected.size.width, "{wide:?}");
        cx.update(|_, cx| {
            host.update(cx, |host, cx| {
                host.width = 240.;
                cx.notify();
            })
        });
        cx.run_until_parked();
        assert_eq!(bounds("prompt-reason", cx), Some(expected));
    }

    /// OpenSpec change `ui-truncate-labels` 2.4: in a 240px input, a row
    /// whose label, hint and description are each too long is as high as
    /// a short row (one line), its badge whole at its end inside the row,
    /// and its description at least 3rem wide.
    #[test]
    fn a_suggestion_row_too_long_for_a_narrow_input_is_one_line() {
        let (host, cx) = sized(240.);
        let input = host.read_with(cx, |host, _| host.input.clone());
        let long = Suggestion {
            key: "long".into(),
            label: "/a-command-with-a-name-much-too-long-for-the-row".into(),
            hint: Some("<an argument hint that is also far too long>".into()),
            description: Some("a description of the command\nthat runs on and on past the row's end".into()),
            badge: Some("skill".into()),
        };
        let short = Suggestion { key: "x".into(), label: "/x".into(), hint: None, description: None, badge: None };
        let rows = Suggestions { rows: vec![long, short], highlighted: 0, headings: Vec::new() };
        update(&input, cx, |input, cx| input.set_suggestions(Some(rows), cx));
        let row = bounds("prompt-suggestion-0", cx).expect("drawn");
        let one = bounds("prompt-suggestion-1", cx).expect("drawn");
        let badge = bounds("prompt-suggestion-badge", cx).expect("drawn");
        let description = bounds("prompt-suggestion-description", cx).expect("drawn");
        assert_eq!(row.size.height, one.size.height, "one line: {row:?}, a short row {one:?}");
        assert!(row.right() <= px(240.), "{row:?}");
        assert!(badge.right() <= row.right() && badge.left() >= description.right(), "{badge:?} at the end of {row:?}");
        assert!(badge.size.width >= px("skill".len() as f32 * 0.6 * 12.), "the badge whole: {badge:?}");
        assert!(description.size.width >= px(3. * 16.), "{description:?}");
    }

    fn suggestions(highlighted: usize) -> Suggestions {
        let row = |key: &'static str, hint: Option<&'static str>| Suggestion {
            key: key.into(),
            label: format!("/{key}").into(),
            hint: hint.map(Into::into),
            description: Some(format!("about {key}").into()),
            badge: None,
        };
        Suggestions {
            rows: vec![row("compact", Some("<how>")), row("context", None), row("review", None)],
            highlighted,
            headings: Vec::new(),
        }
    }

    /// The spec's "Prompt input suggestion groups": each heading before the
    /// row its group starts at; a heading out of order or past the rows is
    /// left out.
    #[test]
    fn suggestion_lines_put_each_heading_before_its_group() {
        let mut grouped = suggestions(0);
        grouped.headings = vec![("Commands".into(), 0), ("Skills".into(), 2)];
        assert_eq!(
            suggestion_lines(&grouped),
            [
                SuggestionLine::Heading("Commands".into()),
                SuggestionLine::Row(0),
                SuggestionLine::Row(1),
                SuggestionLine::Heading("Skills".into()),
                SuggestionLine::Row(2),
            ]
        );
        assert_eq!(suggestion_lines(&suggestions(0)), [0, 1, 2].map(SuggestionLine::Row));
        grouped.headings = vec![("Skills".into(), 2), ("Commands".into(), 0), ("Late".into(), 9)];
        assert_eq!(
            suggestion_lines(&grouped),
            [
                SuggestionLine::Row(0),
                SuggestionLine::Row(1),
                SuggestionLine::Heading("Skills".into()),
                SuggestionLine::Row(2),
            ]
        );
    }

    /// The spec's "Prompt input suggestion groups", drawn: the headings
    /// sit above their groups, and the highlight on the second group's row
    /// (the owner moved it there across the groups) draws there.
    #[test]
    fn grouped_suggestions_show_their_headings_and_the_highlight_crosses_them() {
        let (_, input, events, cx) = host();
        let mut grouped = suggestions(2);
        grouped.headings = vec![("Commands".into(), 0), ("Skills".into(), 2)];
        update(&input, cx, |input, cx| input.set_suggestions(Some(grouped), cx));
        let commands = bounds("prompt-suggestion-heading Commands", cx).expect("the first heading");
        let skills = bounds("prompt-suggestion-heading Skills", cx).expect("the second heading");
        let (first, second, third) = (
            bounds("prompt-suggestion-0", cx).unwrap(),
            bounds("prompt-suggestion-1", cx).unwrap(),
            bounds("prompt-suggestion-2", cx).unwrap(),
        );
        assert!(commands.bottom() <= first.top() && second.bottom() <= skills.top() && skills.bottom() <= third.top());
        cx.simulate_keystrokes("up");
        assert_eq!(take(&events), [PromptInputEvent::SuggestionKey(SuggestionKey::Up)], "the owner moves it");
        click("prompt-suggestion-2", cx);
        assert_eq!(take(&events), [PromptInputEvent::SuggestionPressed("review".into())]);
    }

    /// The spec's "Prompt input suggestions": rows above the text area,
    /// which keeps focus; a press asks the owner by key and changes no
    /// text; taken away, no list shows.
    #[test]
    fn suggestions_show_above_and_a_press_asks_the_owner() {
        let (_, input, events, cx) = host();
        cx.simulate_input("/co");
        update(&input, cx, |input, cx| input.set_suggestions(Some(suggestions(1)), cx));
        let list = bounds("prompt-suggestions", cx).expect("the list shows");
        let area = bounds("prompt-area", cx).expect("drawn");
        assert!(list.bottom() <= area.top(), "{list:?} above {area:?}");
        for ix in 0..3 {
            assert!(cx.debug_bounds(["prompt-suggestion-0", "prompt-suggestion-1", "prompt-suggestion-2"][ix]).is_some());
        }
        click("prompt-suggestion-2", cx);
        assert_eq!(take(&events), [PromptInputEvent::SuggestionPressed("review".into())]);
        assert_eq!(input.read_with(cx, |input, cx| input.text(cx).to_string()), "/co", "the owner's to change");
        let focused = cx.update(|window, cx| input.read(cx).focused(window, cx));
        assert_eq!(focused, Some(PromptFocus::Text), "the text area keeps focus");
        // Typing goes on in the text area.
        cx.simulate_input("m");
        assert_eq!(input.read_with(cx, |input, cx| input.text(cx).to_string()), "/com");
        update(&input, cx, |input, cx| input.set_suggestions(None, cx));
        assert!(input.read_with(cx, |input, _| input.suggestions().is_none()));
        let empty = Suggestions { rows: Vec::new(), highlighted: 0, headings: Vec::new() };
        update(&input, cx, |input, cx| input.set_suggestions(Some(empty), cx));
        assert!(input.read_with(cx, |input, _| input.suggestions().is_none()), "no rows, no list");
    }

    /// While suggestions show, up, down, enter, tab and escape ask the
    /// owner and do nothing else: enter submits nothing, escape doesn't
    /// stop a turn, tab and the arrows leave the text alone. Enter while an
    /// input method composes goes to the text area. Without them, the keys
    /// are as before.
    #[test]
    fn the_suggestions_take_their_keys_first() {
        let (host, input, events, cx) = host();
        cx.simulate_input("/co");
        update(&input, cx, |input, cx| {
            input.set_status(PromptStatus::Streaming, cx);
            input.set_suggestions(Some(suggestions(0)), cx);
        });
        for (key, asked) in [
            ("up", SuggestionKey::Up),
            ("down", SuggestionKey::Down),
            ("enter", SuggestionKey::Enter),
            ("tab", SuggestionKey::Tab),
            ("escape", SuggestionKey::Escape),
        ] {
            cx.simulate_keystrokes(key);
            assert_eq!(take(&events), [PromptInputEvent::SuggestionKey(asked)], "{key}");
        }
        assert_eq!(input.read_with(cx, |input, cx| input.text(cx).to_string()), "/co");
        assert_eq!(host.read_with(cx, |host, _| host.escapes), 0);
        let area = input.read_with(cx, |input, _| input.area().clone());
        cx.update(|window, cx| {
            area.update(cx, |area, cx| area.replace_and_mark_text_in_range(None, "e", None, window, cx));
        });
        cx.simulate_keystrokes("enter");
        assert!(take(&events).is_empty(), "the composition's");
        update(&input, cx, |input, cx| input.set_suggestions(None, cx));
        cx.update(|window, cx| input.read(cx).focus_handle(cx).focus(window, cx));
        cx.simulate_keystrokes("escape");
        assert_eq!(take(&events), [PromptInputEvent::Stop], "escape stops again");
    }

    /// What the owner's edit was asked: the key, the text and the selection.
    type Asked = Rc<RefCell<Vec<(LineKey, String, Range<usize>)>>>;

    /// Gives `input` an owner's edit that records what it is asked and
    /// answers with `answer`.
    fn answering(
        input: &Entity<PromptInput>,
        cx: &mut VisualTestContext,
        answer: impl Fn(LineKey, &str) -> Option<LineEdit> + 'static,
    ) -> Asked {
        let asked = Asked::default();
        let sink = asked.clone();
        update(input, cx, |input, _| {
            input.set_line_edit(move |key, text, selection| {
                sink.borrow_mut().push((key, text.to_string(), selection));
                answer(key, text)
            })
        });
        asked
    }

    /// The text area's text, and its selection.
    fn text_and_selection(input: &Entity<PromptInput>, cx: &mut VisualTestContext) -> (String, Range<usize>) {
        input.read_with(cx, |input, cx| (input.text(cx).to_string(), input.area().read(cx).selection()))
    }

    /// An owner's edit of enter: asked with the key, the text and the
    /// selection, applied as one replacement with the cursor where it says,
    /// and enter then submits nothing.
    #[test]
    fn an_owners_edit_is_applied_as_one_replacement() {
        let (_, input, events, cx) = host();
        let asked = answering(&input, cx, |key, text| {
            (key == LineKey::Enter).then(|| LineEdit { range: text.len()..text.len(), text: "\n- ".into(), cursor: text.len() + 3 })
        });
        let changes = Rc::new(RefCell::new(0));
        let counted = changes.clone();
        let area = input.read_with(cx, |input, _| input.area().clone());
        let _count = cx.update(|_, cx| cx.subscribe(&area, move |_, _: &TextAreaEvent, _| *counted.borrow_mut() += 1));
        cx.simulate_input("- a");
        assert_eq!(*changes.borrow(), 3, "three typed characters");
        cx.simulate_keystrokes("enter");
        assert_eq!(text_and_selection(&input, cx), ("- a\n- ".to_string(), 6..6));
        assert_eq!(*changes.borrow(), 4, "one replacement");
        assert_eq!(asked.borrow().last().cloned(), Some((LineKey::Enter, "- a".to_string(), 3..3)));
        assert!(take(&events).is_empty(), "nothing is submitted");
    }

    /// A completion written in and an owner's edit of a line keep the inline
    /// tokens around what they change, those within the text they were given
    /// back too (OpenSpec change `agents-prompt-paste-attachment`); a draft
    /// of a token alone can be submitted.
    #[test]
    fn a_completion_and_a_line_edit_keep_the_tokens() {
        let (_, input, events, cx) = host();
        let area = input.read_with(cx, |input, _| input.area().clone());
        let put = |id, cx: &mut VisualTestContext| {
            let token = crate::InlineToken { id, label: "pasted text".into() };
            assert!(cx.update(|_, cx| area.update(cx, |area, cx| area.insert_token(token, cx))));
        };
        let ids = |cx: &mut VisualTestContext| -> Vec<u64> {
            area.read_with(cx, |area, _| area.tokens().map(|(_, token)| token.id).collect())
        };
        put(1, cx);
        cx.simulate_keystrokes("enter");
        assert_eq!(take(&events), [PromptInputEvent::Submit("\u{FFFC}".into())]);
        cx.simulate_input(" and @ma");
        put(2, cx);
        let text = input.read_with(cx, |input, cx| input.text(cx).replace("@ma", "src/main.rs "));
        update(&input, cx, |input, cx| input.set_text_at(&text, 20, cx));
        assert_eq!(text_and_selection(&input, cx), ("\u{FFFC} and src/main.rs \u{FFFC}".to_string(), 20..20));
        assert_eq!(ids(cx), [1, 2]);
        // The whole line given back with a marker before it, as an indent.
        let _ = answering(&input, cx, |_, text| {
            Some(LineEdit { range: 0..text.len(), text: format!("- {text}"), cursor: 2 })
        });
        cx.simulate_keystrokes("enter");
        assert_eq!(text_and_selection(&input, cx), ("- \u{FFFC} and src/main.rs \u{FFFC}".to_string(), 2..2));
        assert_eq!(ids(cx), [1, 2]);
    }

    /// An owner that answers `None` leaves each key to what it does with no
    /// owner, and so does an input with no owner's edit at all.
    #[test]
    fn no_edit_lets_enter_submit_and_tab_move_focus() {
        let (host, input, events, cx) = host();
        cx.simulate_input("go");
        let keys = |cx: &mut VisualTestContext| {
            cx.simulate_keystrokes("tab");
            cx.simulate_keystrokes("shift-tab");
            cx.simulate_keystrokes("enter");
        };
        keys(cx);
        assert_eq!(take(&events), [PromptInputEvent::Submit("go".into())], "no owner");
        assert_eq!(host.read_with(cx, |host, _| host.moves.clone()), ["next", "previous"]);
        let asked = answering(&input, cx, |_, _| None);
        keys(cx);
        assert_eq!(take(&events), [PromptInputEvent::Submit("go".into())], "the owner declines");
        assert_eq!(host.read_with(cx, |host, _| host.moves.clone()), ["next", "previous", "next", "previous"]);
        let offered: Vec<LineKey> = asked.borrow().iter().map(|(key, ..)| *key).collect();
        assert_eq!(offered, [LineKey::Indent, LineKey::Outdent, LineKey::Enter]);
        assert_eq!(text_and_selection(&input, cx), ("go".to_string(), 2..2));
    }

    /// A key the owner takes with an edit of nothing changes nothing, not
    /// even the selection, and moves no focus.
    #[test]
    fn an_edit_of_nothing_takes_the_key() {
        let (host, input, events, cx) = host();
        let _ = answering(&input, cx, |_, text| Some(LineEdit { range: text.len()..text.len(), text: String::new(), cursor: 0 }));
        update(&input, cx, |input, cx| input.set_text("- a\n- b", cx));
        update(&input, cx, |input, cx| input.area().update(cx, |area, cx| area.select(2..7, cx)));
        assert_eq!(take(&events), [PromptInputEvent::Selected]);
        cx.simulate_keystrokes("tab");
        assert_eq!(text_and_selection(&input, cx), ("- a\n- b".to_string(), 2..7));
        assert!(host.read_with(cx, |host, _| host.moves.is_empty()));
        assert!(take(&events).is_empty());
    }

    /// While an input method composes, the owner isn't asked, and enter is
    /// the input method's.
    #[test]
    fn composing_keeps_the_keys_from_the_owner() {
        let (_, input, events, cx) = host();
        let asked = answering(&input, cx, |_, text| Some(LineEdit { range: 0..0, text: "x".into(), cursor: text.len() }));
        cx.simulate_input("- ab");
        let area = input.read_with(cx, |input, _| input.area().clone());
        cx.update(|window, cx| {
            area.update(cx, |area, cx| area.replace_and_mark_text_in_range(None, "e", None, window, cx));
        });
        cx.simulate_keystrokes("enter");
        assert!(asked.borrow().is_empty(), "{:?}", asked.borrow());
        assert!(take(&events).is_empty());
        assert_eq!(text_and_selection(&input, cx).0, "- abe", "no `x` inserted by the owner");
    }

    /// While suggestions show, enter and tab are the list's and the owner
    /// isn't asked; shift-tab, which the list doesn't take, passes on.
    #[test]
    fn suggestions_keep_the_keys_from_the_owner() {
        let (host, input, events, cx) = host();
        let asked = answering(&input, cx, |_, text| Some(LineEdit { range: 0..0, text: "x".into(), cursor: text.len() }));
        cx.simulate_input("/co");
        update(&input, cx, |input, cx| input.set_suggestions(Some(suggestions(0)), cx));
        for (key, asked_of) in [("enter", SuggestionKey::Enter), ("tab", SuggestionKey::Tab)] {
            cx.simulate_keystrokes(key);
            assert_eq!(take(&events), [PromptInputEvent::SuggestionKey(asked_of)], "{key}");
        }
        cx.simulate_keystrokes("shift-tab");
        assert!(asked.borrow().is_empty(), "{:?}", asked.borrow());
        assert_eq!(host.read_with(cx, |host, _| host.moves.clone()), ["previous"]);
        assert_eq!(text_and_selection(&input, cx).0, "/co");
    }

    /// A read-only input (disabled) offers the owner nothing, so tab still
    /// leaves it.
    #[test]
    fn a_disabled_input_never_holds_tab() {
        let (host, input, _, cx) = host();
        let asked = answering(&input, cx, |_, _| Some(LineEdit { range: 0..0, text: "x".into(), cursor: 1 }));
        update(&input, cx, |input, cx| input.set_status(PromptStatus::Disabled, cx));
        cx.simulate_keystrokes("tab");
        cx.simulate_keystrokes("shift-tab");
        assert!(asked.borrow().is_empty());
        assert_eq!(host.read_with(cx, |host, _| host.moves.clone()), ["next", "previous"]);
    }

    const PREDICTION: &str = "Run the tests and commit";

    /// A host whose input has the prediction as ghost text.
    fn ghosted() -> (Entity<Host>, Entity<PromptInput>, Events, &'static mut VisualTestContext) {
        let (host, input, events, cx) = host();
        update(&input, cx, |input, cx| input.set_ghost(Some(PREDICTION.into()), cx));
        (host, input, events, cx)
    }

    fn shown(input: &Entity<PromptInput>, cx: &mut VisualTestContext) -> bool {
        input.read_with(cx, |input, cx| input.ghost_visible(cx))
    }

    #[test]
    fn the_ghost_pure_rules() {
        // Shown exactly while it exists and nothing else holds the input.
        assert!(ghost_shown("", false, 0, true, true));
        assert!(!ghost_shown("", false, 0, true, false), "no prediction");
        assert!(!ghost_shown("d", false, 0, true, true), "text");
        assert!(!ghost_shown(" ", false, 0, true, true), "even blank text");
        assert!(!ghost_shown("", true, 0, true, true), "composing");
        assert!(!ghost_shown("", false, 1, true, true), "an attachment");
        assert!(!ghost_shown("", false, 0, false, true), "read-only");
        // The fill keeps line breaks and tabs, drops every other control
        // character and the characters that reorder text.
        assert_eq!(ghost_fill("a\r\nb\rc\nd\te"), "a\nb\nc\nd\te");
        assert_eq!(ghost_fill("a\u{1b}[31mb\u{0}c\u{7f}d"), "a[31mbcd", "escape, NUL and DEL");
        assert_eq!(ghost_fill("a\u{202e}b\u{2066}c"), "abc", "an override and an isolate");
        assert_eq!(ghost_fill("שלום עולם"), "שלום עולם", "right to left text is kept");
        // The line is one line: runs of white space and controls become one
        // space, the ends are trimmed.
        assert_eq!(ghost_line("  Fix it\n\nthen\r\n\t run the tests \n"), "Fix it then run the tests");
        assert_eq!(ghost_line("a\u{1b}b"), "a b");
        assert_eq!(ghost_line("a\u{202e}b"), "ab");
        assert_eq!(ghost_line("\n \t"), "");
        // A very long one is cut, by characters, never in the middle of one.
        let long = "é".repeat(GHOST_LINE_CHARS * 3);
        assert_eq!(ghost_line(&long).chars().count(), GHOST_LINE_CHARS);
        let spaced = "ab ".repeat(GHOST_LINE_CHARS);
        assert!(ghost_line(&spaced).chars().count() <= GHOST_LINE_CHARS);
        assert!(!ghost_line(&spaced).ends_with(' '));
        assert_eq!(ghost_spoken("Run it"), "Suggestion: Run it. Press Tab to use it");
        assert!(Ghost::new(" \n\t ".into()).is_none(), "blank");
        assert!(Ghost::new("\u{1b}\u{7}".into()).is_none(), "nothing but controls");
    }

    /// The ghost text shows over the empty input with its key, the text
    /// area holds nothing of it and paints no placeholder, and its node
    /// speaks the suggestion and the key.
    #[test]
    fn the_ghost_shows_over_the_empty_input_and_is_no_text() {
        let (_, input, _, cx) = host();
        update(&input, cx, |input, cx| input.set_placeholder("Send a message", cx));
        assert!(bounds("prompt-ghost", cx).is_none(), "no prediction, no ghost");
        update(&input, cx, |input, cx| input.set_ghost(Some(PREDICTION.into()), cx));
        assert!(shown(&input, cx));
        let area = bounds("input-group-textarea", cx).expect("drawn");
        let text = bounds("prompt-ghost-text", cx).expect("the ghost's text is drawn");
        let key = bounds("prompt-ghost-key", cx).expect("the key hint is drawn");
        assert!(text.right() <= key.left(), "the key follows the text: {text:?} {key:?}");
        assert!(area.contains(&text.origin) && key.right() <= area.right(), "inside the input: {area:?} {text:?} {key:?}");
        assert_eq!(text.origin.x, area.left() + px(12.), "where the text starts");
        input.read_with(cx, |input, cx| {
            assert_eq!(input.text(cx), "", "never the input's text");
            assert_eq!(input.ghost().map(|g| g.as_ref()), Some(PREDICTION));
            let area = input.area().read(cx);
            assert_eq!(area.ghost().map(|g| g.as_ref()), Some("Suggestion: Run the tests and commit. Press Tab to use it"));
            assert_eq!(area.placeholder().as_ref(), "Send a message", "the placeholder is kept for later");
        });
        // Taken away, the placeholder is the area's again.
        update(&input, cx, |input, cx| input.set_ghost(None, cx));
        assert!(!shown(&input, cx) && bounds("prompt-ghost", cx).is_none());
        assert_eq!(input.read_with(cx, |input, cx| input.area().read(cx).ghost().cloned()), None);
        // Nothing of it is selected, copied or sent.
        update(&input, cx, |input, cx| input.set_ghost(Some(PREDICTION.into()), cx));
        cx.simulate_keystrokes("ctrl-a ctrl-c");
        assert!(cx.read_from_clipboard().is_none(), "nothing copied");
    }

    /// Tab fills the input with the whole prediction as one edit, the
    /// cursor at its end, and asks the owner nothing and moves no focus; a
    /// second tab, with text now, leaves as it does elsewhere.
    #[test]
    fn tab_fills_the_input_and_a_second_tab_leaves() {
        let (host, input, events, cx) = ghosted();
        let changes = Rc::new(RefCell::new(0));
        let counted = changes.clone();
        let area = input.read_with(cx, |input, _| input.area().clone());
        let _count = cx.update(|_, cx| cx.subscribe(&area, move |_, _: &TextAreaEvent, _| *counted.borrow_mut() += 1));
        cx.simulate_keystrokes("tab");
        assert_eq!(text_and_selection(&input, cx), (PREDICTION.to_string(), PREDICTION.len()..PREDICTION.len()));
        assert_eq!(*changes.borrow(), 1, "one edit");
        assert!(host.read_with(cx, |host, _| host.moves.is_empty()), "focus stays");
        assert!(take(&events).is_empty(), "nothing is asked of the owner, nothing sent");
        assert!(!shown(&input, cx) && bounds("prompt-ghost", cx).is_none(), "gone once it is text");
        cx.simulate_keystrokes("tab");
        assert_eq!(host.read_with(cx, |host, _| host.moves.clone()), ["next"], "the second tab leaves");
        assert_eq!(text_and_selection(&input, cx).0, PREDICTION);
        // Then enter sends what is there.
        cx.simulate_keystrokes("enter");
        assert_eq!(take(&events), [PromptInputEvent::Submit(PREDICTION.into())]);
    }

    /// Filled, typed on, sent: the prompt is the prediction and what was
    /// typed after it, and the input holds nothing else.
    #[test]
    fn a_filled_prediction_can_be_edited_before_it_is_sent() {
        let (_, _, events, cx) = ghosted();
        cx.simulate_keystrokes("tab");
        cx.simulate_input(" twice");
        cx.simulate_keystrokes("enter");
        assert_eq!(take(&events), [PromptInputEvent::Submit("Run the tests and commit twice".into())]);
    }

    /// Shift-tab is never taken, with or without ghost text, so the
    /// keyboard can always leave backwards; enter asks nothing and sends
    /// nothing, and the ghost text stays.
    #[test]
    fn shift_tab_and_enter_leave_the_ghost_text_alone() {
        let (host, input, events, cx) = ghosted();
        cx.simulate_keystrokes("shift-tab");
        assert_eq!(host.read_with(cx, |host, _| host.moves.clone()), ["previous"]);
        cx.simulate_keystrokes("enter");
        cx.simulate_keystrokes("ctrl-enter");
        assert!(take(&events).is_empty(), "nothing is sent");
        assert_eq!(text_and_selection(&input, cx).0, "");
        assert!(shown(&input, cx), "still showing");
        assert_eq!(host.read_with(cx, |host, _| host.moves.len()), 1);
    }

    /// Typing replaces it, clearing the input brings it back, and a new
    /// prediction that arrives while text is there waits for the text to go.
    #[test]
    fn typing_replaces_it_and_clearing_brings_it_back() {
        let (_, input, _, cx) = ghosted();
        cx.simulate_input("d");
        assert!(!shown(&input, cx) && bounds("prompt-ghost", cx).is_none());
        assert_eq!(text_and_selection(&input, cx).0, "d");
        // A new prediction arrives as the person types: nothing changes.
        update(&input, cx, |input, cx| input.set_ghost(Some("Commit".into()), cx));
        assert_eq!(text_and_selection(&input, cx).0, "d");
        assert!(!shown(&input, cx));
        cx.simulate_keystrokes("backspace");
        assert!(shown(&input, cx), "the input is empty again");
        assert_eq!(input.read_with(cx, |input, _| input.ghost().map(|g| g.to_string())), Some("Commit".into()));
        cx.simulate_keystrokes("tab");
        assert_eq!(text_and_selection(&input, cx).0, "Commit", "the new one fills");
        // Cleared by the owner, as a sent prompt is.
        update(&input, cx, |input, cx| input.set_text("", cx));
        assert!(shown(&input, cx));
        // A prediction that arrives while it shows replaces the line.
        update(&input, cx, |input, cx| input.set_ghost(Some("Push".into()), cx));
        cx.simulate_keystrokes("tab");
        assert_eq!(text_and_selection(&input, cx).0, "Push");
    }

    /// A paste puts text in, so the ghost text goes; an attachment hides it
    /// too, and tab leaves while it is hidden.
    #[test]
    fn a_paste_or_an_attachment_hides_it() {
        let (host, input, _, cx) = ghosted();
        update(&input, cx, |input, cx| input.area().update(cx, |area, cx| area.insert("pasted", cx)));
        assert!(!shown(&input, cx));
        update(&input, cx, |input, cx| input.set_text("", cx));
        assert!(shown(&input, cx));
        let item = AttachmentItem { key: "a".into(), icon: Icon::FileText, name: "out.txt".into(), detail: None, picture: None };
        update(&input, cx, |input, cx| input.set_attachments(vec![item], cx));
        assert!(!shown(&input, cx) && bounds("prompt-ghost", cx).is_none());
        assert_eq!(input.read_with(cx, |input, cx| input.area().read(cx).ghost().cloned()), None, "nor spoken");
        cx.simulate_keystrokes("tab");
        assert_eq!(text_and_selection(&input, cx).0, "", "tab fills nothing");
        assert_eq!(host.read_with(cx, |host, _| host.moves.clone()), ["next"]);
        update(&input, cx, |input, cx| input.set_attachments(Vec::new(), cx));
        assert!(shown(&input, cx), "back once the attachment is gone");
    }

    /// An input method composing on the empty input hides the ghost text,
    /// and tab is not the fill then.
    #[test]
    fn a_composition_starting_on_it_hides_it() {
        let (host, input, _, cx) = ghosted();
        let area = input.read_with(cx, |input, _| input.area().clone());
        cx.update(|window, cx| {
            area.update(cx, |area, cx| area.replace_and_mark_text_in_range(None, "e", None, window, cx));
        });
        cx.run_until_parked();
        assert!(!shown(&input, cx) && bounds("prompt-ghost", cx).is_none());
        cx.simulate_keystrokes("tab");
        assert_eq!(text_and_selection(&input, cx).0, "e", "the composition is all there is");
        assert_eq!(host.read_with(cx, |host, _| host.moves.clone()), ["next"]);
    }

    /// The `/` and `@` lists need text, so they never meet ghost text; if
    /// they were shown anyway, tab would be theirs.
    #[test]
    fn a_list_wins_tab_over_the_ghost_text() {
        let (_, input, events, cx) = ghosted();
        update(&input, cx, |input, cx| input.set_suggestions(Some(suggestions(0)), cx));
        assert!(!shown(&input, cx));
        cx.simulate_keystrokes("tab");
        assert_eq!(take(&events), [PromptInputEvent::SuggestionKey(SuggestionKey::Tab)]);
        assert_eq!(text_and_selection(&input, cx).0, "");
    }

    /// A disabled input shows no ghost text and tab leaves it.
    #[test]
    fn a_disabled_input_shows_no_ghost_text() {
        let (host, input, _, cx) = ghosted();
        update(&input, cx, |input, cx| input.set_status(PromptStatus::Disabled, cx));
        assert!(!shown(&input, cx) && bounds("prompt-ghost", cx).is_none());
        cx.simulate_keystrokes("tab");
        assert_eq!(host.read_with(cx, |host, _| host.moves.clone()), ["next"]);
        assert_eq!(text_and_selection(&input, cx).0, "");
        update(&input, cx, |input, cx| input.set_status(PromptStatus::Ready, cx));
        assert!(shown(&input, cx));
    }

    /// A prediction of many lines, with control characters, or of nothing
    /// but white space: one drawn line, and the whole text on tab, without
    /// the controls.
    #[test]
    fn a_many_lined_prediction_draws_one_line_and_fills_whole() {
        let (_, input, _, cx) = host();
        update(&input, cx, |input, cx| input.set_ghost(Some("one\n\ntwo\u{1b}[0m\r\nthree\u{202e}".into()), cx));
        let one = bounds("prompt-ghost-text", cx).expect("drawn");
        update(&input, cx, |input, cx| input.set_ghost(Some("x".into()), cx));
        let short = bounds("prompt-ghost-text", cx).expect("drawn");
        assert_eq!(one.size.height, short.size.height, "one line");
        update(&input, cx, |input, cx| input.set_ghost(Some("one\n\ntwo\u{1b}[0m\r\nthree\u{202e}".into()), cx));
        cx.simulate_keystrokes("tab");
        assert_eq!(text_and_selection(&input, cx).0, "one\n\ntwo[0m\nthree");
        update(&input, cx, |input, cx| input.set_text("", cx));
        update(&input, cx, |input, cx| input.set_ghost(Some(" \n\t ".into()), cx));
        assert!(!shown(&input, cx), "blank is no prediction");
        assert_eq!(input.read_with(cx, |input, _| input.ghost().cloned()), None);
    }

    /// A very long prediction draws a line cut at the same length as any
    /// other long one, and fills whole.
    #[test]
    fn a_very_long_prediction_is_cut_for_drawing_and_whole_for_the_fill() {
        let (_, input, _, cx) = host();
        let long = "word ".repeat(10_000);
        update(&input, cx, |input, cx| input.set_ghost(Some(long.clone().into()), cx));
        let line = input.read_with(cx, |input, _| input.ghost.as_ref().map(|g| g.line.chars().count()));
        assert_eq!(line, Some(GHOST_LINE_CHARS - 1), "cut, never ending in a space");
        let text = bounds("prompt-ghost-text", cx).expect("drawn");
        let area = bounds("input-group-textarea", cx).expect("drawn");
        assert!(text.right() <= area.right(), "{text:?} inside {area:?}");
        cx.simulate_keystrokes("tab");
        assert_eq!(text_and_selection(&input, cx).0, long, "the whole prediction");
    }

    /// In a narrow input the line gives way to its key: the key is whole
    /// and inside the input, and the line is cut before it. A larger font
    /// keeps both inside too.
    #[test]
    fn a_narrow_input_cuts_the_line_and_keeps_the_key() {
        for (width, size) in [(240., 0.875), (200., 1.5)] {
            let mut app = test_support::app();
            let (host, cx) = app.add_window_view(move |_, cx| {
                let input = cx.new(|cx| {
                    let mut input = PromptInput::new(cx);
                    input.set_ghost(Some("Run the tests, then commit the change and push the branch to the remote".into()), cx);
                    input
                });
                WidthHost { width, input }
            });
            let cx: &'static mut VisualTestContext = Box::leak(Box::new(cx.clone()));
            cx.update(|window, _| window.set_rem_size(px(16. * size / 0.875)));
            cx.run_until_parked();
            let _ = host;
            let area = bounds("input-group-textarea", cx).expect("drawn");
            let text = bounds("prompt-ghost-text", cx).expect("drawn");
            let key = bounds("prompt-ghost-key", cx).expect("drawn");
            assert!(key.right() <= area.right() && key.left() >= text.right(), "{width}: {text:?} {key:?} in {area:?}");
            assert!(key.size.width >= px(16.), "the key is whole: {key:?}");
            assert!(text.size.width > px(0.) && text.size.width < px(width), "{width}: the line is cut to fit: {text:?}");
        }
    }

    /// Ctrl-enter asks the owner to submit, whatever the owner's edit does
    /// with enter, and while suggestions show; while an input method
    /// composes it asks nothing.
    #[test]
    fn ctrl_enter_always_submits() {
        let (_, input, events, cx) = host();
        let asked = answering(&input, cx, |_, text| Some(LineEdit { range: text.len()..text.len(), text: "\n- ".into(), cursor: text.len() + 3 }));
        cx.simulate_input("- a");
        cx.simulate_keystrokes("ctrl-enter");
        assert_eq!(take(&events), [PromptInputEvent::Submit("- a".into())]);
        assert!(asked.borrow().is_empty(), "the owner isn't asked");
        update(&input, cx, |input, cx| input.set_suggestions(Some(suggestions(0)), cx));
        cx.simulate_keystrokes("ctrl-enter");
        assert_eq!(take(&events), [PromptInputEvent::Submit("- a".into())], "with suggestions showing");
        update(&input, cx, |input, cx| input.set_suggestions(None, cx));
        let area = input.read_with(cx, |input, _| input.area().clone());
        cx.update(|window, cx| {
            area.update(cx, |area, cx| area.replace_and_mark_text_in_range(None, "e", None, window, cx));
        });
        cx.simulate_keystrokes("ctrl-enter");
        assert!(take(&events).is_empty(), "composing");
        assert_eq!(text_and_selection(&input, cx).0, "- ae");
    }

    /// The spec's "Items" (OpenSpec change `agents-ui-reference-gaps`): the
    /// items show in the bottom addon after the add button, before the
    /// submit, each reading its label muted, then its value; a press asks
    /// the owner with the item's key, and none is a stop.
    #[test]
    fn footer_items_ask_the_owner_and_are_no_stops() {
        let (_, input, events, cx) = host();
        let stops = input.read_with(cx, |input, _| (input.row_stops(), input.action_stops()));
        let item = |key: &'static str, label: &'static str, value: &'static str| FooterItem::Select {
            key: key.into(),
            label: label.into(),
            value: value.into(),
            choices: Vec::new(),
            pending: false,
            tone: FooterTone::Default,
        };
        update(&input, cx, |input, cx| {
            input.set_footer(vec![item("mode", "Mode", "Auto"), item("model", "Model", "Opus"), item("effort", "Effort", "Medium")], cx)
        });
        let footer = bounds("prompt-footer", cx).expect("the footer shows");
        let area = bounds("prompt-area", cx).expect("drawn");
        assert!(footer.top() >= area.bottom(), "{footer:?} under {area:?}");
        let (add, submit) = (bounds("prompt-add", cx).expect("the add button"), bounds("prompt-submit", cx).unwrap());
        assert!(add.right() <= footer.left() && footer.right() <= submit.left(), "{add:?} {footer:?} {submit:?}");
        let (lead, button) = (bounds("button-lead Model", cx).expect("the muted label"), bounds("prompt-footer-1", cx).unwrap());
        assert!(button.left() <= lead.left() && lead.right() <= button.right(), "{lead:?} in {button:?}");
        assert!(bounds("button-lead Effort", cx).is_some());
        click("prompt-footer-2", cx);
        assert_eq!(take(&events), [PromptInputEvent::Footer("effort".into())]);
        click("prompt-footer-1", cx);
        assert_eq!(take(&events), [PromptInputEvent::Footer("model".into())]);
        let focused = cx.update(|window, cx| input.read(cx).focused(window, cx));
        assert_eq!(focused, Some(PromptFocus::Text), "the press takes no focus");
        assert_eq!(input.read_with(cx, |input, _| (input.row_stops(), input.action_stops())), stops, "no new stops");
        assert_eq!(input.read_with(cx, |input, _| input.footer().len()), 3);
        update(&input, cx, |input, cx| input.set_footer(Vec::new(), cx));
        assert!(input.read_with(cx, |input, _| input.footer().is_empty()));
    }

    /// The spec's "Prompt input select": a select's button opens its
    /// dropdown of grouped choices, the current one checked; a choice asks
    /// the owner with the item's and the choice's keys, and the button
    /// follows the item's label. No stop is added.
    #[test]
    fn a_selects_button_opens_its_choices() {
        let (_, input, events, cx) = host();
        let stops = input.read_with(cx, |input, _| (input.row_stops(), input.action_stops()));
        let choices = vec![
            MenuEntry::Item(MenuItem::new("Auto").key("auto").checked(false)),
            MenuEntry::Label("Anthropic".into()),
            MenuEntry::Item(MenuItem::new("Opus").key("opus").checked(true)),
        ];
        let select = |value: &'static str| FooterItem::Select {
            key: "model".into(),
            label: "Model".into(),
            value: value.into(),
            choices: choices.clone(),
            pending: false,
            tone: FooterTone::Default,
        };
        update(&input, cx, |input, cx| input.set_footer(vec![select("Opus")], cx));
        let menu = input.read_with(cx, |input, _| input.footer_menu("model").cloned()).expect("a dropdown");
        click("prompt-footer-0", cx);
        assert!(menu.read_with(cx, |menu, _| menu.is_open()), "the press opens the menu");
        assert!(take(&events).is_empty(), "the press is the menu's");
        assert!(bounds("ui-menu-label", cx).is_some(), "the group's label shows");
        assert!(bounds("ui-menu-check", cx).is_some(), "the current choice is checked");
        cx.simulate_keystrokes("down down enter");
        assert_eq!(
            take(&events),
            [PromptInputEvent::FooterChoice { item: "model".into(), choice: "opus".into() }],
            "the label is skipped, the choice asks the owner"
        );
        update(&input, cx, |input, cx| input.set_footer(vec![select("Auto")], cx));
        let same = input.read_with(cx, |input, _| input.footer_menu("model").cloned()).expect("kept");
        assert_eq!(same.entity_id(), menu.entity_id(), "kept by key");
        assert_eq!(input.read_with(cx, |input, _| (input.row_stops(), input.action_stops())), stops, "no new stops");
        // Headed by the item's name (`DropdownMenuLabel`).
        let entries = menu.read_with(cx, |menu, _| menu.entries().to_vec());
        assert_eq!(entries.first(), Some(&MenuEntry::Label("Model".into())));
    }

    /// OpenSpec change `agents-remote-control` (G48): a status item reads
    /// its word alone, with the dot while on and muted while not, its menu
    /// headed by its own words; while it changes a press does nothing, and
    /// it is no stop in any state.
    #[test]
    fn a_status_item_shows_its_state_and_opens_its_menu() {
        let (_, input, events, cx) = host();
        let status = |mark, heading: &'static str, choices: Vec<MenuEntry>| FooterItem::Status {
            key: "remote".into(),
            label: "Remote".into(),
            name: "Remote Control".into(),
            heading: heading.into(),
            mark,
            choices,
        };
        let row = |label: &'static str, key: &'static str| MenuEntry::Item(MenuItem::new(label).key(key));
        let stops = input.read_with(cx, |input, _| (input.row_stops(), input.action_stops()));
        let on = status(FooterMark::On, "Remote Control connected", vec![row("Copy", "copy"), row("Turn Off", "off")]);
        update(&input, cx, |input, cx| input.set_footer(vec![on], cx));
        let (dot, button) = (bounds("button-dot", cx).expect("the dot"), bounds("prompt-footer-0", cx).expect("shown"));
        assert!(dot.left() >= button.left() && dot.right() <= button.right(), "{dot:?} in {button:?}");
        assert!(bounds("button-label-muted", cx).is_none() && bounds("button-lead Remote", cx).is_none());
        click("prompt-footer-0", cx);
        let menu = input.read_with(cx, |input, _| input.footer_menu("remote").cloned()).expect("a menu");
        assert!(menu.read_with(cx, |menu, _| menu.is_open()));
        let entries = menu.read_with(cx, |menu, _| menu.entries().to_vec());
        assert_eq!(entries.first(), Some(&MenuEntry::Label("Remote Control connected".into())));
        cx.simulate_keystrokes("down enter");
        assert_eq!(take(&events), [PromptInputEvent::FooterChoice { item: "remote".into(), choice: "copy".into() }]);

        update(&input, cx, |input, cx| input.set_footer(vec![status(FooterMark::Busy, "Remote Control", Vec::new())], cx));
        assert!(bounds("button-dot", cx).is_none() && bounds("button-label-muted", cx).is_some());
        assert!(input.read_with(cx, |input, _| input.footer_menu("remote").is_none()));
        click("prompt-footer-0", cx);
        assert!(take(&events).is_empty(), "nothing to open");

        let off = status(FooterMark::Off, "Remote Control", vec![row("Turn On", "on")]);
        update(&input, cx, |input, cx| input.set_footer(vec![off], cx));
        assert!(bounds("button-dot", cx).is_none() && bounds("button-label-muted", cx).is_some());
        assert_eq!(input.read_with(cx, |input, _| (input.row_stops(), input.action_stops())), stops, "no stops");
    }

    /// A status says by its name what its word doesn't, and while it changes
    /// draws the spinner beside the word: as much wider than the word alone
    /// as the icon and its gap.
    #[test]
    fn a_status_items_button_has_its_name_and_its_spinner() {
        let (_, input, _, cx) = host();
        let status = |mark| FooterItem::Status {
            key: "remote".into(),
            label: "Remote".into(),
            name: "Remote Control, as its owner says".into(),
            heading: "Remote Control".into(),
            mark,
            choices: Vec::new(),
        };
        let mut width = |mark| {
            let item = status(mark);
            assert_eq!(item.button("b".into()).semantics().name.as_deref(), Some("Remote Control, as its owner says"));
            update(&input, cx, |input, cx| input.set_footer(vec![item], cx));
            let mut at = |name| bounds(name, cx).expect("drawn");
            (at("prompt-footer-0").size.width, at("button-label-muted").left() - at("prompt-footer-0").left())
        };
        let ((off, off_word), (busy, busy_word)) = (width(FooterMark::Off), width(FooterMark::Busy));
        assert!(busy > off + px(12.), "the spinner is drawn: {busy} and {off}");
        assert!(busy_word > off_word + px(12.), "before the word: {busy_word} and {off_word}");
    }

    /// A dropdown open when its item loses its choices, or goes, closes and
    /// gives the focus back.
    #[test]
    fn a_footer_menu_that_goes_while_open_gives_the_focus_back() {
        let (_, input, events, cx) = host();
        let status = |choices: Vec<MenuEntry>| FooterItem::Status {
            key: "remote".into(),
            label: "Remote".into(),
            name: "Remote".into(),
            heading: "Remote".into(),
            mark: FooterMark::Off,
            choices,
        };
        let row = || vec![MenuEntry::Item(MenuItem::new("Turn On").key("on"))];
        for gone in [vec![status(Vec::new())], Vec::new()] {
            update(&input, cx, |input, cx| input.set_footer(vec![status(row())], cx));
            click("prompt-footer-0", cx);
            let focused = |cx: &mut VisualTestContext| {
                cx.update(|window, cx| input.read(cx).focus_handle(cx).is_focused(window))
            };
            assert!(!focused(cx), "the open menu has the focus");
            update(&input, cx, |input, cx| input.set_footer(gone, cx));
            assert!(focused(cx), "back in the text area");
            cx.simulate_input("x");
            assert!(bounds("ui-menu", cx).is_none());
        }
        assert_eq!(input.read_with(cx, |input, cx| input.text(cx).to_string()), "xx");
        take(&events);
    }

    /// The spec's "A recommended choice" (G21): the marked item's menu row
    /// draws its muted mark after the label and before the check.
    #[test]
    fn a_select_menu_marks_the_recommended_choice() {
        let (_, input, _, cx) = host();
        let model = FooterItem::Select {
            key: "model".into(),
            label: "Model".into(),
            value: "Opus".into(),
            choices: vec![MenuEntry::Item(MenuItem::new("Opus").key("opus").checked(true).mark("Recommended"))],
            pending: false,
            tone: FooterTone::Default,
        };
        update(&input, cx, |input, cx| input.set_footer(vec![model], cx));
        click("prompt-footer-0", cx);
        let mark = bounds("ui-menu-mark", cx).expect("the mark shows");
        let check = bounds("ui-menu-check", cx).expect("the check shows");
        assert!(mark.right() <= check.left(), "{mark:?} before {check:?}");
    }

    /// The spec's "A select's value tone" (G22): with the destructive tone
    /// the value is drawn in the destructive colour, inside the button and
    /// after its muted label; the default tone draws none, with or without
    /// choices.
    #[test]
    fn a_destructive_selects_value_reads_in_the_destructive_colour() {
        let mode = |tone, choices: Vec<MenuEntry>| FooterItem::Select {
            key: "mode".into(),
            label: "Mode".into(),
            value: "Full access".into(),
            choices,
            pending: false,
            tone,
        };
        let choices = vec![MenuEntry::Item(MenuItem::new("Full access").key("full").checked(true))];
        let (_, input, _, cx) = host();
        update(&input, cx, |input, cx| input.set_footer(vec![mode(FooterTone::Default, choices.clone())], cx));
        assert!(bounds("button-label-destructive", cx).is_none(), "the default tone");
        assert_eq!(mode(FooterTone::Destructive, Vec::new()).tone(), FooterTone::Destructive);
        for choices in [choices, Vec::new()] {
            let (_, input, _, cx) = host();
            update(&input, cx, |input, cx| input.set_footer(vec![mode(FooterTone::Destructive, choices)], cx));
            let value = bounds("button-label-destructive", cx).expect("the value in the destructive colour");
            let (lead, button) = (bounds("button-lead Mode", cx).expect("the label"), bounds("prompt-footer-0", cx).unwrap());
            assert!(lead.right() <= value.left() && value.right() <= button.right(), "{lead:?} {value:?} in {button:?}");
        }
    }

    /// The spec's "An on/off item" (OpenSpec change
    /// `agents-ui-reference-gaps`, G19): `Ultracode On` with a chevron; a
    /// press opens its menu of `On` and `Off` under its name, `On` checked;
    /// choosing `Off` asks the owner with the item's key and `off`.
    #[test]
    fn an_on_off_item_reads_on_or_off_and_opens_a_menu_of_the_two() {
        let (_, input, events, cx) = host();
        let ultracode = |on| FooterItem::OnOff { key: "ultra".into(), label: "Ultracode".into(), on, pending: false };
        update(&input, cx, |input, cx| input.set_footer(vec![ultracode(true)], cx));
        assert!(bounds("button-lead Ultracode", cx).is_some(), "its name, muted");
        assert_eq!(ultracode(true).value(), SharedString::from("On"));
        assert_eq!(ultracode(false).value(), SharedString::from("Off"));
        let menu = input.read_with(cx, |input, _| input.footer_menu("ultra").cloned()).expect("a dropdown");
        click("prompt-footer-0", cx);
        assert!(menu.read_with(cx, |menu, _| menu.is_open()));
        assert!(take(&events).is_empty(), "the press is the menu's");
        let entries = menu.read_with(cx, |menu, _| menu.entries().to_vec());
        assert_eq!(
            entries,
            [
                MenuEntry::Label("Ultracode".into()),
                MenuEntry::Item(MenuItem::new("On").key(FOOTER_ON).checked(true)),
                MenuEntry::Item(MenuItem::new("Off").key(FOOTER_OFF).checked(false)),
            ]
        );
        cx.simulate_keystrokes("down down enter");
        assert_eq!(take(&events), [PromptInputEvent::FooterChoice { item: "ultra".into(), choice: FOOTER_OFF.into() }]);
        // A pending one: disabled, no menu.
        update(&input, cx, |input, cx| {
            input.set_footer(vec![FooterItem::OnOff { key: "ultra".into(), label: "Ultracode".into(), on: false, pending: true }], cx)
        });
        assert!(input.read_with(cx, |input, _| input.footer_menu("ultra").is_none()));
    }

    fn context() -> ContextValues {
        ContextValues {
            trigger: "7% context".into(),
            warning: false,
            counts: Some("29.8k / 400k".into()),
            share: Some(0.07),
            cost: None,
            limits: Vec::new(),
        }
    }

    /// The spec's "Context usage" in the prompt input: the trigger before
    /// the submit, no stop, the card opening once the pointer has been
    /// over it the open delay and closing after the close delay.
    #[test]
    fn the_context_opens_after_its_delay_and_is_no_stop() {
        let (_, input, events, cx) = host();
        let stops = input.read_with(cx, |input, _| (input.row_stops(), input.action_stops()));
        update(&input, cx, |input, cx| input.set_context(Some(context()), cx));
        let (trigger, submit) = (bounds("context-trigger", cx).expect("the trigger"), bounds("prompt-submit", cx).unwrap());
        assert!(trigger.right() <= submit.left(), "{trigger:?} before {submit:?}");
        click("context-trigger", cx);
        assert!(take(&events).is_empty(), "a press asks nothing");
        let focused = cx.update(|window, cx| input.read(cx).focused(window, cx));
        assert_eq!(focused, Some(PromptFocus::Text), "the press takes no focus");
        assert_eq!(input.read_with(cx, |input, _| (input.row_stops(), input.action_stops())), stops, "no new stops");
        // Over it since the open delay ago: the timer opens it. gpui 0.3
        // hovers the trigger from the press's position, so the pointer
        // leaves it first and comes back as of then.
        update(&input, cx, |input, cx| input.hover_context(false, Instant::now(), cx));
        update(&input, cx, |input, cx| input.hover_context(true, Instant::now() - HOVER_OPEN_DELAY, cx));
        cx.executor().advance_clock(Duration::from_millis(1));
        cx.run_until_parked();
        assert!(input.read_with(cx, |input, _| input.context_open()));
        assert!(bounds("ui-hover-card", cx).is_some(), "the card shows");
        update(&input, cx, |input, cx| input.hover_context(false, Instant::now() - HOVER_CLOSE_DELAY, cx));
        cx.executor().advance_clock(Duration::from_millis(1));
        cx.run_until_parked();
        assert!(!input.read_with(cx, |input, _| input.context_open()));
        update(&input, cx, |input, cx| input.set_context(None, cx));
        assert!(input.read_with(cx, |input, _| input.context().is_none()));
    }

    /// Submitted draws the spinner, and a set text replaces the draft.
    #[test]
    fn submitted_spins_and_the_owner_sets_the_text() {
        let (_, input, _, cx) = host();
        update(&input, cx, |input, cx| {
            input.set_text("again", cx);
            input.set_status(PromptStatus::Submitted, cx);
            input.set_reason(Some("a prompt is already queued".into()), cx);
        });
        assert!(bounds("prompt-submit", cx).is_some());
        assert_eq!(input.read_with(cx, |input, cx| input.text(cx).to_string()), "again");
        assert_eq!(input.read_with(cx, |input, _| input.reason().cloned()), Some("a prompt is already queued".into()));
    }

    /// A window drawing an input, its owner clearing the records.
    struct Recorded {
        input: Entity<PromptInput>,
    }

    impl Render for Recorded {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            crate::primitives::hit_targets::clear_hit_targets(window, cx);
            div().w(px(600.)).p(px(10.)).child(self.input.clone())
        }
    }

    /// The owner's word for each part.
    fn target_name(target: PromptTarget) -> SharedString {
        match target {
            PromptTarget::Text => "prompt".into(),
            PromptTarget::Add => "prompt-add".into(),
            PromptTarget::Submit => "submit".into(),
            PromptTarget::Stop => "stop".into(),
            PromptTarget::Option(key) => format!("option:{key}").into(),
            PromptTarget::SendNow => "queued:send-now".into(),
            PromptTarget::Remove => "queued:remove".into(),
            PromptTarget::SendAgain => "queued:send-again".into(),
            PromptTarget::Discard => "queued:discard".into(),
            PromptTarget::Action(key) => format!("action:{key}").into(),
        }
    }

    /// An input, named or not, with recording on: a footer select with no
    /// choices, an on/off item and an action.
    fn recorded(named: bool) -> (Entity<PromptInput>, Events, &'static mut VisualTestContext) {
        let app: &'static mut gpui::TestAppContext = Box::leak(Box::new(test_support::app()));
        app.update(crate::primitives::hit_targets::enable_hit_targets);
        let events = Events::default();
        let sink = events.clone();
        let input = app.new(|cx| {
            let input = PromptInput::new(cx);
            let mut input = if named { input.hit_targets(target_name) } else { input };
            let model = FooterItem::Select {
                key: "model".into(),
                label: "Model".into(),
                value: "Sonnet".into(),
                choices: Vec::new(),
                pending: false,
                tone: FooterTone::Default,
            };
            let ultra = FooterItem::OnOff { key: "ultra".into(), label: "Ultracode".into(), on: false, pending: false };
            input.set_footer(vec![model, ultra], cx);
            input.set_actions(vec![PromptAction { key: "continue".into(), label: "Continue".into() }], cx);
            input.set_queued(Some(Queued::waiting("next")), cx);
            input
        });
        app.update(|cx| cx.subscribe(&input, move |_, event: &PromptInputEvent, _| sink.borrow_mut().push(event.clone())).detach());
        let held = input.clone();
        let (_, cx) = app.add_window_view(move |_, _| Recorded { input: held });
        cx.run_until_parked();
        (input, events, cx)
    }

    /// OpenSpec change `agents-chat-selection`: a selection made in the text
    /// area tells the owner once, as it becomes non-empty; the owner's
    /// collapse clears it, the cursor kept, and tells nothing.
    #[test]
    fn a_selection_in_the_text_area_tells_the_owner_once() {
        let (input, events, cx) = recorded(false);
        let selected = |events: &Events| events.borrow().iter().filter(|event| matches!(event, PromptInputEvent::Selected)).count();
        cx.update(|_, cx| input.update(cx, |input, cx| input.set_text("draft", cx)));
        cx.run_until_parked();
        assert_eq!(selected(&events), 0);
        let area = input.read_with(cx, |input, _| input.area().clone());
        cx.update(|_, cx| area.update(cx, |area, cx| area.select(0..3, cx)));
        cx.run_until_parked();
        cx.update(|_, cx| area.update(cx, |area, cx| area.select(0..5, cx)));
        cx.run_until_parked();
        assert_eq!(selected(&events), 1, "once, as it became non-empty");
        cx.update(|_, cx| input.update(cx, |input, cx| input.collapse_selection(cx)));
        cx.run_until_parked();
        assert_eq!(area.read_with(cx, |area, _| (area.selection(), area.cursor())), (5..5, 5));
        cx.update(|_, cx| area.update(cx, |area, cx| area.select(1..2, cx)));
        cx.run_until_parked();
        assert_eq!(selected(&events), 2, "again after a collapse");
    }

    fn records(cx: &mut VisualTestContext) -> Vec<crate::primitives::hit_targets::HitRecord> {
        cx.update(|window, cx| crate::primitives::hit_targets::hit_targets(window, cx))
    }

    fn names(cx: &mut VisualTestContext) -> Vec<String> {
        let mut names: Vec<String> = records(cx).iter().map(|r| r.name.to_string()).collect();
        names.sort_unstable();
        names
    }

    /// The text area and each button drawn are recorded under the owner's
    /// names, where they are drawn (the submit button as `Stop` while a
    /// turn runs), and a press at a record reaches its button.
    #[test]
    fn the_owner_names_the_text_area_and_the_buttons() {
        let (input, events, cx) = recorded(true);
        assert_eq!(
            names(cx),
            ["action:continue", "option:model", "option:ultra", "prompt", "prompt-add", "queued:remove", "submit"]
        );
        let all = records(cx);
        let at = |name: &str| all.iter().find(|r| r.name.as_ref() == name).expect("recorded").bounds;
        for (name, selector) in [
            ("prompt", "prompt-area"),
            ("submit", "prompt-submit"),
            ("queued:remove", "prompt-queue-remove"),
            ("action:continue", "prompt-action"),
            ("option:model", "prompt-footer-0"),
            ("option:ultra", "prompt-footer-1"),
        ] {
            assert_eq!(Some(at(name)), bounds(selector, cx), "{name}");
        }
        let add = bounds("prompt-add", cx).expect("drawn");
        assert!(at("prompt-add").contains(&add.center()), "{add:?}");
        cx.simulate_click(at("option:model").center(), Modifiers::none());
        cx.simulate_click(at("action:continue").center(), Modifiers::none());
        cx.run_until_parked();
        assert_eq!(
            take(&events),
            [PromptInputEvent::Footer("model".into()), PromptInputEvent::Action("continue".into())]
        );
        // While a turn runs with a held text: stop, send again and discard.
        update(&input, cx, |input, cx| {
            input.set_status(PromptStatus::Streaming, cx);
            let held = Queued::Held { text: "next".into(), why: HeldWhy::NotSent("stopped".into()), resend: Resend::Available };
            input.set_queued(Some(held), cx);
        });
        let names = names(cx);
        for name in ["stop", "queued:send-again", "queued:discard"] {
            assert!(names.iter().any(|n| n == name), "{name} in {names:?}");
        }
        assert!(!names.iter().any(|n| n == "submit" || n == "queued:remove"), "{names:?}");
        let all = records(cx);
        let stop = all.iter().find(|r| r.name.as_ref() == "stop").expect("recorded").bounds.center();
        cx.simulate_click(stop, Modifiers::none());
        cx.run_until_parked();
        assert_eq!(take(&events), [PromptInputEvent::Stop]);
    }

    /// The spec's "Unnamed parts", for the prompt input.
    #[test]
    fn an_unnamed_input_records_nothing() {
        let (_, _, cx) = recorded(false);
        assert!(records(cx).is_empty());
    }
}
