//! The pointer debug steps (`--hover`, `--click`, `--right-click`,
//! `--double-click`, `--press`, `--release`), as data: what a step's
//! position names, where it resolves in the last drawn frame, and the input
//! events it is dispatched as (`debug-pointer-hook`'s design, decisions 2 to
//! 4 and 6).
//!
//! A position is a terminal cell, `[MODS-]COL,ROW`, pressed at the cell's
//! centre in the active terminal, or a window element, `[MODS-]@NAME[+FX,FY]`,
//! pressed at fractions of the bounds the element was painted at. Both go
//! through the window's own input dispatch. The names ([`HitName`]) are a
//! closed set, worded and numbered as the dump words and numbers things.
//!
//! Everything here is pure: the shell records the painted targets, reads
//! the active zone and its grid, draws a frame before each event and
//! dispatches what [`plan`] and [`input`] give it.

use std::fmt;
use std::str::FromStr;

use gpui::{
    Bounds, Capslock, Modifiers, ModifiersChangedEvent, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    PlatformInput, Point, point,
};

use crate::ids::ZoneId;

/// What a pointer step does at its position.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerAction {
    /// `--hover`: move over the position.
    Hover,
    /// `--click` and `--right-click`: press and release a button.
    Click(PointerButton),
    /// `--double-click`: two left clicks, the second with a click count of
    /// 2.
    DoubleClick,
    /// `--press`: press the left button and hold it, so a `--hover` drags
    /// until a `--release`.
    Press,
    /// `--release`: move to the position with the left button held, and
    /// release it there.
    Release,
}

impl PointerAction {
    /// The option that gives a step this action.
    pub fn option(self) -> &'static str {
        match self {
            PointerAction::Hover => "--hover",
            PointerAction::Click(PointerButton::Left) => "--click",
            PointerAction::Click(PointerButton::Right) => "--right-click",
            PointerAction::DoubleClick => "--double-click",
            PointerAction::Press => "--press",
            PointerAction::Release => "--release",
        }
    }
}

/// The button of a clicking pointer step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerButton {
    Left,
    Right,
}

impl PointerButton {
    pub fn gpui(self) -> gpui::MouseButton {
        match self {
            PointerButton::Left => gpui::MouseButton::Left,
            PointerButton::Right => gpui::MouseButton::Right,
        }
    }
}

/// Fractions of an element's bounds, each from 0 to 1 (`+FX,FY`; the centre
/// by default). Built only by [`At::parse`] and [`At::CENTRE`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct At {
    x: f32,
    y: f32,
}

impl At {
    pub const CENTRE: At = At { x: 0.5, y: 0.5 };

    /// `FX,FY`, two numbers from 0 to 1.
    pub fn parse(text: &str) -> Result<At, String> {
        let (x, y) = text.split_once(',').ok_or_else(|| format!("expected FX,FY after + in {text:?}"))?;
        let fraction = |s: &str| match s.trim().parse::<f32>() {
            Ok(f) if (0.0..=1.0).contains(&f) => Ok(f),
            Ok(_) | Err(_) => Err(format!("{s:?} in {text:?} isn't a fraction from 0 to 1")),
        };
        Ok(At { x: fraction(x)?, y: fraction(y)? })
    }

    /// The point at these fractions of `bounds`.
    pub fn of(self, bounds: Bounds<Pixels>) -> Point<Pixels> {
        point(bounds.origin.x + bounds.size.width * self.x, bounds.origin.y + bounds.size.height * self.y)
    }
}

/// The K-th item of one kind in part P of entry N (`N.P.K`): a code block,
/// a link or a citation, counted as the dump's `--- block`, `--- link` and
/// `--- citation` lines count them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PartItem {
    pub entry: u64,
    pub part: usize,
    pub index: usize,
}

impl fmt::Display for PartItem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.entry, self.part, self.index)
    }
}

impl FromStr for PartItem {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let mut numbers = text.split('.');
        let (Some(entry), Some(part), Some(index), None) =
            (numbers.next(), numbers.next(), numbers.next(), numbers.next())
        else {
            return Err(format!("expected N.P.K, not {text:?}"));
        };
        Ok(PartItem { entry: number(entry)?, part: number(part)?, index: number(index)? })
    }
}

/// A failure alert's action, as the focus line words it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FailureWord {
    Retry,
    NewConversation,
}

impl FailureWord {
    pub fn word(self) -> &'static str {
        match self {
            FailureWord::Retry => "retry",
            FailureWord::NewConversation => "new_conversation",
        }
    }
}

/// A part of the image view, as the focus line and the pointer steps word it
/// (OpenSpec change `agents-sent-files`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ImagePart {
    Previous,
    Next,
    Show,
    Close,
}

impl ImagePart {
    pub fn word(self) -> &'static str {
        match self {
            ImagePart::Previous => "previous",
            ImagePart::Next => "next",
            ImagePart::Show => "show",
            ImagePart::Close => "close",
        }
    }
}

/// An agent zone's focus stop, worded as the dump's `--- focus agent stop=`
/// prints it. [`AgentView::focused_stop`](crate::agent::view) builds its
/// words from these, so the focus line and the names share one vocabulary.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AgentStop {
    /// `prompt`: the prompt input's text.
    Prompt,
    /// `continue`, `conversations`, `new`: the reason line's choices.
    Continue,
    Conversations,
    New,
    /// `queued:send-now`, `queued:remove`, `queued:send-again`,
    /// `queued:discard`: the queue row's buttons.
    QueuedSendNow,
    QueuedRemove,
    QueuedSendAgain,
    QueuedDiscard,
    /// `login:ID`: a login method's row.
    Login(String),
    /// `login:group`: the login methods' group, with no method chosen.
    LoginGroup,
    /// `login:submit`: Log in.
    LoginSubmit,
    /// `login:cancel`: Cancel login.
    LoginCancel,
    /// `permission:N:OPTION`: entry N's pending permission's option.
    Permission(u64, String),
    /// `ask:T:N:OPTION`: subagent T's entry N's pending permission's option,
    /// as the main conversation draws it (`agents-breadcrumb-menus`).
    Ask(u32, u64, String),
    /// `permission-input:N:K`: the box of entry N's pending permission's raw
    /// input while it scrolls, K 0 for the one it asked with and 1 for the
    /// one its call has now (OpenSpec change
    /// `agents-permission-input-scroll`).
    PermissionInput(u64, usize),
    /// `ask-input:T:N:K`: the same of subagent T's, as the main conversation
    /// draws it.
    AskInput(u32, u64, usize),
    /// `failure:N:ACTION`: entry N's failure alert's action.
    Failure(u64, FailureWord),
    /// `breadcrumb-conversation`: the dock line's conversation button, which
    /// opens the conversation menu (OpenSpec change
    /// `agents-breadcrumb-menus`).
    ConversationMenu,
    /// `breadcrumb-tasks`: the line's tasks button.
    TasksMenu,
    /// `git`: the git badges at the end of the dock's line (OpenSpec change
    /// `agents-git-status`).
    Git,
    /// `sheet`: the open sheet's panel.
    Sheet,
    /// `sheet:close`: the sheet's close button.
    SheetClose,
    /// `image-view` (the panel), `image-view:previous`, `image-view:next`,
    /// `image-view:show`, `image-view:close`: the image view's parts.
    ImageView(Option<ImagePart>),
    /// `sheet:stop`: a background task's Stop in the sheet's footer
    /// (OpenSpec change `agents-air-background-work`).
    SheetStop,
    /// `sheet:copy`: a user message's sheet's Copy, in its footer (OpenSpec
    /// change `agents-user-bubble-one-part`).
    SheetCopy,
    /// `conversation`: the shown subagent's conversation, in the prompt
    /// input's place.
    Conversation,
    /// `attachment:N:I`: entry N's I-th attachment row.
    Attachment(u64, usize),
    /// `show-message:N`: user entry N's `Show whole message` button, on a
    /// message its bubble trims (OpenSpec change
    /// `agents-user-bubble-one-part`).
    ShowMessage(u64),
    /// `question:N:PART`: a control of entry N's waiting question's card
    /// (OpenSpec change `agents-form-elicitation`).
    Question(u64, QuestionPart),
    /// `stop`: the prompt input's stop button.
    Stop,
}

/// A control of a question's card, by its field's key: `cancel` (the
/// decline), `back`, `next`, `submit`, `tab:KEY` (a field's step tab) and
/// `review` (the review step's tab, which no field's key can take, since a
/// field's parts carry a prefix), `row:KEY` (a review row), `field:KEY` (a text, number or
/// boolean field, or a select's group with no option focused),
/// `option:KEY=VALUE` (a select's option; the key ends at the first `=`),
/// `other:KEY` (a select's `Other` input), `other-row:KEY` (its `Other`
/// row) and `note:KEY` (the note beside a single-select's pick).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum QuestionPart {
    Cancel,
    Back,
    Next,
    Submit,
    Tab(String),
    ReviewTab,
    Row(String),
    Field(String),
    Option(String, String),
    Other(String),
    OtherRow(String),
    Note(String),
}

impl fmt::Display for QuestionPart {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            QuestionPart::Cancel => f.write_str("cancel"),
            QuestionPart::Back => f.write_str("back"),
            QuestionPart::Next => f.write_str("next"),
            QuestionPart::Submit => f.write_str("submit"),
            QuestionPart::Tab(key) => write!(f, "tab:{key}"),
            QuestionPart::ReviewTab => f.write_str("review"),
            QuestionPart::Row(key) => write!(f, "row:{key}"),
            QuestionPart::Field(key) => write!(f, "field:{key}"),
            QuestionPart::Option(key, value) => write!(f, "option:{key}={value}"),
            QuestionPart::Other(key) => write!(f, "other:{key}"),
            QuestionPart::OtherRow(key) => write!(f, "other-row:{key}"),
            QuestionPart::Note(key) => write!(f, "note:{key}"),
        }
    }
}

impl FromStr for QuestionPart {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let (part, key) = match text.split_once(':') {
            Some((part, key)) => (part, Some(key).filter(|key| !key.is_empty())),
            None => (text, None),
        };
        let key = |part: &str| key.map(str::to_string).ok_or_else(|| format!("question:N:{part} needs a field's key"));
        match part {
            "cancel" if key("cancel").is_err() => Ok(QuestionPart::Cancel),
            "back" if key("back").is_err() => Ok(QuestionPart::Back),
            "next" if key("next").is_err() => Ok(QuestionPart::Next),
            "submit" if key("submit").is_err() => Ok(QuestionPart::Submit),
            "review" if key("review").is_err() => Ok(QuestionPart::ReviewTab),
            "tab" => Ok(QuestionPart::Tab(key(part)?)),
            "row" => Ok(QuestionPart::Row(key(part)?)),
            "field" => Ok(QuestionPart::Field(key(part)?)),
            "option" => match key(part)?.split_once('=') {
                Some((key, value)) if !key.is_empty() && !value.is_empty() => {
                    Ok(QuestionPart::Option(key.to_string(), value.to_string()))
                }
                Some(_) | None => Err("question:N:option needs KEY=VALUE".into()),
            },
            "other" => Ok(QuestionPart::Other(key(part)?)),
            "other-row" => Ok(QuestionPart::OtherRow(key(part)?)),
            "note" => Ok(QuestionPart::Note(key(part)?)),
            other => Err(format!(
                "question:N:{other} isn't cancel, back, next, submit, review, tab:KEY, row:KEY, field:KEY, \
                 option:KEY=VALUE, other:KEY, other-row:KEY or note:KEY"
            )),
        }
    }
}

impl fmt::Display for AgentStop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AgentStop::Prompt => f.write_str("prompt"),
            AgentStop::Continue => f.write_str("continue"),
            AgentStop::Conversations => f.write_str("conversations"),
            AgentStop::New => f.write_str("new"),
            AgentStop::QueuedSendNow => f.write_str("queued:send-now"),
            AgentStop::QueuedRemove => f.write_str("queued:remove"),
            AgentStop::QueuedSendAgain => f.write_str("queued:send-again"),
            AgentStop::QueuedDiscard => f.write_str("queued:discard"),
            AgentStop::Login(id) => write!(f, "login:{id}"),
            AgentStop::LoginGroup => f.write_str("login:group"),
            AgentStop::LoginSubmit => f.write_str("login:submit"),
            AgentStop::LoginCancel => f.write_str("login:cancel"),
            AgentStop::Permission(entry, option) => write!(f, "permission:{}:{option}", entry),
            AgentStop::Ask(thread, entry, option) => write!(f, "ask:{thread}:{entry}:{option}"),
            AgentStop::PermissionInput(entry, n) => write!(f, "permission-input:{entry}:{n}"),
            AgentStop::AskInput(thread, entry, n) => write!(f, "ask-input:{thread}:{entry}:{n}"),
            AgentStop::Failure(entry, action) => write!(f, "failure:{}:{}", entry, action.word()),
            AgentStop::ConversationMenu => f.write_str("breadcrumb-conversation"),
            AgentStop::TasksMenu => f.write_str("breadcrumb-tasks"),
            AgentStop::Git => f.write_str("git"),
            AgentStop::Sheet => f.write_str("sheet"),
            AgentStop::SheetClose => f.write_str("sheet:close"),
            AgentStop::ImageView(None) => f.write_str("image-view"),
            AgentStop::ImageView(Some(part)) => write!(f, "image-view:{}", part.word()),
            AgentStop::SheetStop => f.write_str("sheet:stop"),
            AgentStop::SheetCopy => f.write_str("sheet:copy"),
            AgentStop::Conversation => f.write_str("conversation"),
            AgentStop::Attachment(entry, index) => write!(f, "attachment:{}:{index}", entry),
            AgentStop::ShowMessage(entry) => write!(f, "show-message:{entry}"),
            AgentStop::Question(entry, part) => write!(f, "question:{entry}:{part}"),
            AgentStop::Stop => f.write_str("stop"),
        }
    }
}

/// A name an agent zone's elements are recorded under: its focus stops,
/// its entries and their parts' items, and its other buttons.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AgentHit {
    /// A focus stop, by its focus-line word.
    Stop(AgentStop),
    /// `entry:N`: entry N's element (hovering it shows its actions).
    Entry(u64),
    /// `copy-message:N`: entry N's copy button, in its last part's footer.
    CopyMessage(u64),
    /// `rewind:N`: user entry N's Rewind button, in its last part's footer
    /// (OpenSpec change `agents-air-session-management`).
    Rewind(u64),
    /// `fork:N`: user entry N's Fork button, beside its Rewind.
    Fork(u64),
    /// `thought:N`: thought N's trigger.
    Thought(u64),
    /// `tool:N`: tool call N's line, which opens the zone's sheet.
    Tool(u64),
    /// `subagent:N`: subagent start entry N's line, which shows the
    /// subagent's conversation (OpenSpec change
    /// `agents-subagent-spawn-line`).
    Subagent(u64),
    /// `subagent-message:N`: message entry N's line, which shows the
    /// subagent's conversation. A SendMessage call drawn as that line is
    /// `tool:CALL`.
    SubagentMessage(u64),
    /// `steps:N`: the summary of the step group keyed N.
    Steps(u64),
    /// `commentary:N`: commentary N's step line, which opens the zone's
    /// sheet (OpenSpec change `agents-air-codex`).
    Commentary(u64),
    /// `sent:N.I`: file I of sent-files entry N's row (OpenSpec change
    /// `agents-mcp-server`); a press on a file of this machine shows it in
    /// its folder.
    Sent(u64, usize),
    /// `copy-code:N.P.K`: a code block's copy button.
    CopyCode(PartItem),
    /// `copy-table-md:N.P.K`: a table's `Copy Markdown` button, K counting
    /// the tables with buttons in the part's group from 0 (OpenSpec change
    /// `agents-table-copy`).
    CopyTableMarkdown(PartItem),
    /// `copy-table-html:N.P.K`: the same table's `Copy HTML` button.
    CopyTableHtml(PartItem),
    /// `link:N.P.K`: a link's first character.
    Link(PartItem),
    /// `citation:N.P.K`: a citation chip.
    Citation(PartItem),
    /// `text:N.P.K`: a selectable text's whole bounds (OpenSpec change
    /// `agents-chat-selection`): a paragraph, heading, table cell or code
    /// block's code, counted on through a long table's or list's parts; a
    /// thought's as part 0, a user part's as its text 0.
    Text(PartItem),
    /// `scroll-to-bottom`: the conversation's scroll button.
    ScrollToBottom,
    /// `earlier`: the Earlier row.
    Earlier,
    /// `prompt-add`: the prompt input's `+`.
    PromptAdd,
    /// `submit`: the prompt input's submit button.
    Submit,
    /// `option:ID`: the prompt input's option button, ID as the
    /// `--- option id=` lines print it.
    Option(String),
    /// `breadcrumb-conversation-item:N`: the open conversation menu's
    /// entry N, labels and separators counted (OpenSpec change
    /// `agents-breadcrumb-menus`).
    ConversationItem(usize),
    /// `breadcrumb-tasks-item:N`: the open tasks menu's entry N.
    TasksItem(usize),
}

impl fmt::Display for AgentHit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AgentHit::Stop(stop) => write!(f, "{stop}"),
            AgentHit::Entry(n) => write!(f, "entry:{}", n),
            AgentHit::CopyMessage(n) => write!(f, "copy-message:{}", n),
            AgentHit::Rewind(n) => write!(f, "rewind:{}", n),
            AgentHit::Fork(n) => write!(f, "fork:{}", n),
            AgentHit::Thought(n) => write!(f, "thought:{}", n),
            AgentHit::Tool(n) => write!(f, "tool:{}", n),
            AgentHit::Subagent(n) => write!(f, "subagent:{}", n),
            AgentHit::SubagentMessage(n) => write!(f, "subagent-message:{}", n),
            AgentHit::Steps(n) => write!(f, "steps:{}", n),
            AgentHit::Commentary(n) => write!(f, "commentary:{}", n),
            AgentHit::Sent(entry, index) => write!(f, "sent:{entry}.{index}"),
            AgentHit::CopyCode(item) => write!(f, "copy-code:{item}"),
            AgentHit::CopyTableMarkdown(item) => write!(f, "copy-table-md:{item}"),
            AgentHit::CopyTableHtml(item) => write!(f, "copy-table-html:{item}"),
            AgentHit::Link(item) => write!(f, "link:{item}"),
            AgentHit::Citation(item) => write!(f, "citation:{item}"),
            AgentHit::Text(item) => write!(f, "text:{item}"),
            AgentHit::ScrollToBottom => f.write_str("scroll-to-bottom"),
            AgentHit::Earlier => f.write_str("earlier"),
            AgentHit::PromptAdd => f.write_str("prompt-add"),
            AgentHit::Submit => f.write_str("submit"),
            AgentHit::Option(id) => write!(f, "option:{id}"),
            AgentHit::ConversationItem(n) => write!(f, "breadcrumb-conversation-item:{n}"),
            AgentHit::TasksItem(n) => write!(f, "breadcrumb-tasks-item:{n}"),
        }
    }
}

/// The name of a painted element a pointer step can press: `KIND[:ARGS]`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum HitName {
    /// `tab:N`: the tab face at place N, from 0.
    Tab(usize),
    /// `tab-close:N`: that tab's close button.
    TabClose(usize),
    /// `new-tab`: the strip's `+`.
    NewTab,
    /// `profile-menu`: the strip's `⌄`.
    ProfileMenu,
    /// `unlock-secrets`: the secrets warning's Unlock button (OpenSpec
    /// change `env-secrets`).
    UnlockSecrets,
    /// `unlock-waiting`: the Unlock or Check again button of a zone that
    /// waits for its secrets (OpenSpec change
    /// `secrets-editors-and-global-switch`), or the Check again button of
    /// one that waits for the Windows environment (`windows-env-from-registry`);
    /// apart from `unlock-secrets`, which the window's warning has at the
    /// same time.
    UnlockWaiting,
    /// `menu-item:N`: an open menu's entry N, from 0, separators counted.
    MenuItem(usize),
    /// `palette-row:N`: an open palette's row N, from 0.
    PaletteRow(usize),
    /// `zone:ID`: a zone's body.
    Zone(ZoneId),
    /// `zone-header:ID`.
    ZoneHeader(ZoneId),
    /// `zone-split-right:ID`.
    ZoneSplitRight(ZoneId),
    /// `zone-split-down:ID`.
    ZoneSplitDown(ZoneId),
    /// `zone-close:ID`.
    ZoneClose(ZoneId),
    /// An agent zone's element.
    Agent(AgentHit),
    /// `confirm:cancel`: a confirmation's Cancel.
    ConfirmCancel,
    /// `confirm:close`: the close confirmation's Close.
    ConfirmClose,
    /// `confirm:open`: the link confirmation's Open.
    ConfirmOpen,
    /// `backdrop`: the open modal's backdrop, the whole window.
    Backdrop,
    /// `settings-section:NAME`: a section of the settings dialog.
    SettingsSection(String),
    /// `settings-row:NAME`: a list's row, by its profile's or theme's name.
    SettingsRow(String),
    /// `settings-field:LABEL`: a control the dialog can focus, by the label
    /// its focus line prints.
    SettingsField(String),
}

impl HitName {
    /// Whether it is a name recorded in its zone's scope, which alone takes
    /// a `ZONE/`: an agent zone's, and the overlay of a zone that waits for
    /// its secrets (a terminal's too).
    pub fn agent(&self) -> bool {
        match self {
            HitName::Agent(_) | HitName::UnlockWaiting => true,
            HitName::Tab(_)
            | HitName::TabClose(_)
            | HitName::NewTab
            | HitName::ProfileMenu
            | HitName::UnlockSecrets
            | HitName::MenuItem(_)
            | HitName::PaletteRow(_)
            | HitName::Zone(_)
            | HitName::ZoneHeader(_)
            | HitName::ZoneSplitRight(_)
            | HitName::ZoneSplitDown(_)
            | HitName::ZoneClose(_)
            | HitName::ConfirmCancel
            | HitName::ConfirmClose
            | HitName::ConfirmOpen
            | HitName::Backdrop
            | HitName::SettingsSection(_)
            | HitName::SettingsRow(_)
            | HitName::SettingsField(_) => false,
        }
    }
}

impl From<AgentStop> for HitName {
    fn from(stop: AgentStop) -> HitName {
        HitName::Agent(AgentHit::Stop(stop))
    }
}

impl From<AgentHit> for HitName {
    fn from(hit: AgentHit) -> HitName {
        HitName::Agent(hit)
    }
}

impl fmt::Display for HitName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HitName::Tab(n) => write!(f, "tab:{n}"),
            HitName::TabClose(n) => write!(f, "tab-close:{n}"),
            HitName::NewTab => f.write_str("new-tab"),
            HitName::ProfileMenu => f.write_str("profile-menu"),
            HitName::UnlockSecrets => f.write_str("unlock-secrets"),
            HitName::UnlockWaiting => f.write_str("unlock-waiting"),
            HitName::MenuItem(n) => write!(f, "menu-item:{n}"),
            HitName::PaletteRow(n) => write!(f, "palette-row:{n}"),
            HitName::Zone(id) => write!(f, "zone:{}", id.0),
            HitName::ZoneHeader(id) => write!(f, "zone-header:{}", id.0),
            HitName::ZoneSplitRight(id) => write!(f, "zone-split-right:{}", id.0),
            HitName::ZoneSplitDown(id) => write!(f, "zone-split-down:{}", id.0),
            HitName::ZoneClose(id) => write!(f, "zone-close:{}", id.0),
            HitName::Agent(hit) => write!(f, "{hit}"),
            HitName::ConfirmCancel => f.write_str("confirm:cancel"),
            HitName::ConfirmClose => f.write_str("confirm:close"),
            HitName::ConfirmOpen => f.write_str("confirm:open"),
            HitName::Backdrop => f.write_str("backdrop"),
            HitName::SettingsSection(name) => write!(f, "settings-section:{name}"),
            HitName::SettingsRow(name) => write!(f, "settings-row:{name}"),
            HitName::SettingsField(label) => write!(f, "settings-field:{label}"),
        }
    }
}

/// A whole number in a name or a cell.
fn number<T: FromStr>(text: &str) -> Result<T, String> {
    text.parse::<T>().map_err(|_| format!("{text:?} isn't a number"))
}

impl FromStr for HitName {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let (kind, args) = match text.split_once(':') {
            Some((kind, args)) => (kind, Some(args)),
            None => (text, None),
        };
        let with = |what: &str| args.ok_or_else(|| format!("{kind} needs {what}: {kind}:{}", what.to_uppercase()));
        let text_arg = |what: &str| match with(what)? {
            "" => Err(format!("{kind} needs {what}")),
            arg => Ok(arg.to_string()),
        };
        let none = |name: HitName| match args {
            None => Ok(name),
            Some(_) => Err(format!("{kind} takes no arguments")),
        };
        // `N:REST`, REST not empty: a permission's option, a failure's
        // action, an attachment's index.
        let entry_and = |what: &str| -> Result<(u64, &str), String> {
            let (entry, rest) =
                with(what)?.split_once(':').ok_or_else(|| format!("{kind} needs {}", what.to_uppercase()))?;
            if rest.is_empty() {
                return Err(format!("{kind} needs something after {entry}:"));
            }
            Ok((number(entry)?, rest))
        };
        let zone = |what: &str| -> Result<ZoneId, String> { Ok(ZoneId(number(with(what)?)?)) };
        let entry = |what: &str| -> Result<u64, String> { number(with(what)?) };
        let stop = |stop: AgentStop| HitName::Agent(AgentHit::Stop(stop));
        let agent = HitName::Agent;
        match kind {
            "tab" => Ok(HitName::Tab(number(with("n")?)?)),
            "tab-close" => Ok(HitName::TabClose(number(with("n")?)?)),
            "new-tab" => none(HitName::NewTab),
            "profile-menu" => none(HitName::ProfileMenu),
            "unlock-secrets" => none(HitName::UnlockSecrets),
            "unlock-waiting" => none(HitName::UnlockWaiting),
            "menu-item" => Ok(HitName::MenuItem(number(with("n")?)?)),
            "palette-row" => Ok(HitName::PaletteRow(number(with("n")?)?)),
            "zone" => Ok(HitName::Zone(zone("id")?)),
            "zone-header" => Ok(HitName::ZoneHeader(zone("id")?)),
            "zone-split-right" => Ok(HitName::ZoneSplitRight(zone("id")?)),
            "zone-split-down" => Ok(HitName::ZoneSplitDown(zone("id")?)),
            "zone-close" => Ok(HitName::ZoneClose(zone("id")?)),
            "prompt" => none(stop(AgentStop::Prompt)),
            "continue" => none(stop(AgentStop::Continue)),
            "conversations" => none(stop(AgentStop::Conversations)),
            "new" => none(stop(AgentStop::New)),
            "queued" => match with("send-now, remove, send-again or discard")? {
                "send-now" => Ok(stop(AgentStop::QueuedSendNow)),
                "remove" => Ok(stop(AgentStop::QueuedRemove)),
                "send-again" => Ok(stop(AgentStop::QueuedSendAgain)),
                "discard" => Ok(stop(AgentStop::QueuedDiscard)),
                other => Err(format!("queued:{other} isn't send-now, remove, send-again or discard")),
            },
            "login" => match with("an id")? {
                "" => Err("login needs an id, submit or cancel".into()),
                "group" => Ok(stop(AgentStop::LoginGroup)),
                "submit" => Ok(stop(AgentStop::LoginSubmit)),
                "cancel" => Ok(stop(AgentStop::LoginCancel)),
                id => Ok(stop(AgentStop::Login(id.to_string()))),
            },
            "permission" => {
                let (entry, option) = entry_and("n:option")?;
                Ok(stop(AgentStop::Permission(entry, option.to_string())))
            }
            "permission-input" => {
                let (entry, n) = entry_and("n:k")?;
                Ok(stop(AgentStop::PermissionInput(entry, number(n)?)))
            }
            "ask-input" => match with("t:n:k")?.splitn(3, ':').collect::<Vec<_>>()[..] {
                [thread, entry, n] => Ok(stop(AgentStop::AskInput(number(thread)?, number(entry)?, number(n)?))),
                _ => Err("ask-input needs THREAD:N:K".to_string()),
            },
            "failure" => {
                let (entry, action) = entry_and("n:action")?;
                let action = match action {
                    "retry" => FailureWord::Retry,
                    "new_conversation" => FailureWord::NewConversation,
                    other => return Err(format!("failure:N:{other} isn't retry or new_conversation")),
                };
                Ok(stop(AgentStop::Failure(entry, action)))
            }
            "git" => none(stop(AgentStop::Git)),
            "sheet" => match args {
                None => Ok(stop(AgentStop::Sheet)),
                Some("close") => Ok(stop(AgentStop::SheetClose)),
                Some("stop") => Ok(stop(AgentStop::SheetStop)),
                Some("copy") => Ok(stop(AgentStop::SheetCopy)),
                Some(other) => Err(format!("sheet:{other} isn't sheet:close, sheet:stop or sheet:copy")),
            },
            "image-view" => match args {
                None => Ok(stop(AgentStop::ImageView(None))),
                Some("previous") => Ok(stop(AgentStop::ImageView(Some(ImagePart::Previous)))),
                Some("next") => Ok(stop(AgentStop::ImageView(Some(ImagePart::Next)))),
                Some("show") => Ok(stop(AgentStop::ImageView(Some(ImagePart::Show)))),
                Some("close") => Ok(stop(AgentStop::ImageView(Some(ImagePart::Close)))),
                Some(other) => Err(format!("image-view:{other} isn't image-view:previous, :next, :show or :close")),
            },
            "attachment" => {
                let (entry, index) = entry_and("n:i")?;
                Ok(stop(AgentStop::Attachment(entry, number(index)?)))
            }
            "show-message" => Ok(stop(AgentStop::ShowMessage(entry("n")?))),
            "question" => {
                let (entry, part) = entry_and("n:part")?;
                Ok(stop(AgentStop::Question(entry, part.parse()?)))
            }
            "stop" => none(stop(AgentStop::Stop)),
            "entry" => Ok(agent(AgentHit::Entry(entry("n")?))),
            "copy-message" => Ok(agent(AgentHit::CopyMessage(entry("n")?))),
            "rewind" => Ok(agent(AgentHit::Rewind(entry("n")?))),
            "fork" => Ok(agent(AgentHit::Fork(entry("n")?))),
            "thought" => Ok(agent(AgentHit::Thought(entry("n")?))),
            "tool" => Ok(agent(AgentHit::Tool(entry("n")?))),
            "subagent" => Ok(agent(AgentHit::Subagent(entry("n")?))),
            "subagent-message" => Ok(agent(AgentHit::SubagentMessage(entry("n")?))),
            "steps" => Ok(agent(AgentHit::Steps(entry("n")?))),
            "commentary" => Ok(agent(AgentHit::Commentary(entry("n")?))),
            "sent" => {
                let (entry, index) = with("n.i")?.split_once('.').ok_or("sent needs ENTRY.INDEX")?;
                Ok(agent(AgentHit::Sent(number(entry)?, number(index)?)))
            }
            "copy-code" => Ok(agent(AgentHit::CopyCode(with("n.p.k")?.parse()?))),
            "copy-table-md" => Ok(agent(AgentHit::CopyTableMarkdown(with("n.p.k")?.parse()?))),
            "copy-table-html" => Ok(agent(AgentHit::CopyTableHtml(with("n.p.k")?.parse()?))),
            "link" => Ok(agent(AgentHit::Link(with("n.p.k")?.parse()?))),
            "citation" => Ok(agent(AgentHit::Citation(with("n.p.k")?.parse()?))),
            "text" => Ok(agent(AgentHit::Text(with("n.p.k")?.parse()?))),
            "scroll-to-bottom" => none(agent(AgentHit::ScrollToBottom)),
            "earlier" => none(agent(AgentHit::Earlier)),
            "prompt-add" => none(agent(AgentHit::PromptAdd)),
            "submit" => none(agent(AgentHit::Submit)),
            "option" => Ok(agent(AgentHit::Option(text_arg("an id")?))),
            "conversation" => none(stop(AgentStop::Conversation)),
            "breadcrumb-conversation" => none(stop(AgentStop::ConversationMenu)),
            "breadcrumb-conversation-item" => Ok(agent(AgentHit::ConversationItem(number(with("n")?)?))),
            "breadcrumb-tasks" => none(stop(AgentStop::TasksMenu)),
            "breadcrumb-tasks-item" => Ok(agent(AgentHit::TasksItem(number(with("n")?)?))),
            "ask" => {
                let mut parts = with("t:n:option")?.splitn(3, ':');
                let (thread, entry, option) = (parts.next(), parts.next(), parts.next());
                match (thread, entry, option) {
                    (Some(thread), Some(entry), Some(option)) if !option.is_empty() => {
                        Ok(stop(AgentStop::Ask(number(thread)?, number(entry)?, option.to_string())))
                    }
                    (_, _, _) => Err("ask needs THREAD:N:OPTION".to_string()),
                }
            }
            "confirm" => match with("cancel, close or open")? {
                "cancel" => Ok(HitName::ConfirmCancel),
                "close" => Ok(HitName::ConfirmClose),
                "open" => Ok(HitName::ConfirmOpen),
                other => Err(format!("confirm:{other} isn't cancel, close or open")),
            },
            "backdrop" => none(HitName::Backdrop),
            "settings-section" => Ok(HitName::SettingsSection(text_arg("a name")?)),
            "settings-row" => Ok(HitName::SettingsRow(text_arg("a name")?)),
            "settings-field" => Ok(HitName::SettingsField(text_arg("a label")?)),
            "" => Err("an element name is needed after @".into()),
            other => Err(format!("no element kind is named {other:?}")),
        }
    }
}

/// A name with the agent zone it is in, `[ZONE/]NAME`, as a step names it
/// and as the registry records it (an agent zone's names are recorded
/// inside a scope of its zone id).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Qualified {
    pub zone: Option<ZoneId>,
    pub name: HitName,
}

impl FromStr for Qualified {
    type Err = String;

    /// Only an agent zone's names take a zone. A `/` after anything but a
    /// zone's number is part of the name (a profile's, say).
    fn from_str(text: &str) -> Result<Self, String> {
        let zoned = text
            .split_once('/')
            .filter(|(zone, _)| !zone.is_empty() && zone.bytes().all(|b| b.is_ascii_digit()));
        match zoned {
            Some((zone, name)) => {
                let name: HitName = name.parse()?;
                if !name.agent() {
                    return Err(format!("{name} is no agent zone's name, so it takes no ZONE/"));
                }
                Ok(Qualified { zone: Some(ZoneId(number(zone)?)), name })
            }
            None => Ok(Qualified { zone: None, name: text.parse()? }),
        }
    }
}

impl fmt::Display for Qualified {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.zone {
            Some(zone) => write!(f, "{}/{}", zone.0, self.name),
            None => write!(f, "{}", self.name),
        }
    }
}

/// Where a pointer step goes.
#[derive(Clone, Debug, PartialEq)]
pub enum PointerTarget {
    /// `COL,ROW`: a cell of the active terminal, at its centre.
    Cell { col: usize, row: usize },
    /// `@[ZONE/]NAME[+FX,FY]`: an element of the last drawn frame.
    Element { zone: Option<ZoneId>, name: HitName, at: At },
}

/// A pointer debug step: `[MODS-]COL,ROW` (zero-based cells of the active
/// terminal, e.g. `ctrl-3,0`) or `[MODS-]@NAME[+FX,FY]` (e.g.
/// `ctrl-@link:2.1.0`, `@backdrop+0.02,0.02`).
#[derive(Clone, Debug, PartialEq)]
pub struct PointerStep {
    /// The position as the option gave it, for the dump's miss line.
    pub pos: String,
    pub modifiers: Modifiers,
    pub target: PointerTarget,
    pub action: PointerAction,
}

/// `ctrl`, `shift`, … joined by `-`, as `--key` names them.
fn modifiers(parts: &[&str], text: &str) -> Result<Modifiers, String> {
    let mut modifiers = Modifiers::default();
    for part in parts {
        match *part {
            "ctrl" | "control" => modifiers.control = true,
            "shift" => modifiers.shift = true,
            "alt" => modifiers.alt = true,
            "super" | "platform" => modifiers.platform = true,
            other => return Err(format!("unknown modifier {other:?} in {text:?}")),
        }
    }
    Ok(modifiers)
}

/// `NAME+FX,FY` split into the name and its fractions. The `+` is read from
/// the right, and only when what follows it is two numbers, so a name may
/// hold a `+` of its own (a settings label, say).
fn split_at(element: &str) -> Result<(&str, At), String> {
    match element.rsplit_once('+') {
        Some((name, at))
            if at.split_once(',').is_some_and(|(x, y)| x.trim().parse::<f32>().is_ok() && y.trim().parse::<f32>().is_ok()) =>
        {
            Ok((name, At::parse(at)?))
        }
        Some(_) | None => Ok((element, At::CENTRE)),
    }
}

impl PointerStep {
    pub fn parse(text: &str, action: PointerAction) -> Result<PointerStep, String> {
        if let Some((mods, element)) = text.split_once('@') {
            let parts: Vec<&str> = match mods {
                "" => Vec::new(),
                mods => match mods.strip_suffix('-') {
                    Some(mods) => mods.split('-').collect(),
                    None => return Err(format!("expected MODS- before @ in {text:?}")),
                },
            };
            let modifiers = modifiers(&parts, text)?;
            let (name, at) = split_at(element)?;
            let Qualified { zone, name } = name.parse().map_err(|why| format!("{why} in {text:?}"))?;
            let target = PointerTarget::Element { zone, name, at };
            return Ok(PointerStep { pos: text.to_string(), modifiers, target, action });
        }
        let mut parts: Vec<&str> = text.split('-').collect();
        let position = parts.pop().unwrap_or_default();
        let modifiers = modifiers(&parts, text)?;
        let (col, row) = position.split_once(',').ok_or_else(|| format!("expected COL,ROW or @NAME in {text:?}"))?;
        let cell = |s: &str| s.trim().parse::<usize>().map_err(|_| format!("bad cell {s:?} in {text:?}"));
        let target = PointerTarget::Cell { col: cell(col)?, row: cell(row)? };
        Ok(PointerStep { pos: text.to_string(), modifiers, target, action })
    }

    /// Whether it names a window element (`@NAME`).
    pub fn names_element(&self) -> bool {
        match self.target {
            PointerTarget::Element { .. } => true,
            PointerTarget::Cell { .. } => false,
        }
    }
}

/// A target the last drawn frame recorded: its name, the agent zone it was
/// drawn in, its bounds and whether its clip leaves nothing of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Recorded {
    pub zone: Option<ZoneId>,
    pub name: HitName,
    pub bounds: Bounds<Pixels>,
    pub hidden: bool,
}

impl Recorded {
    /// A registry record kept under `key` (`[ZONE/]NAME`), or `None` for a
    /// key that names nothing (the registry takes any string).
    pub fn new(key: &str, bounds: Bounds<Pixels>, hidden: bool) -> Option<Recorded> {
        let Qualified { zone, name } = key.parse().ok()?;
        Some(Recorded { zone, name, bounds, hidden })
    }
}

/// Why a pointer step pressed nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Miss {
    /// Nothing is painted under the name.
    Absent,
    /// Something is, but clipped to nothing (scrolled out of a list).
    Hidden,
    /// More than one is, and no zone chooses between them.
    Ambiguous,
    /// A cell step, with no terminal painted in the active zone.
    NoTerminal,
}

impl Miss {
    /// The dump's word for it.
    pub fn word(self) -> &'static str {
        match self {
            Miss::Absent => "absent",
            Miss::Hidden => "hidden",
            Miss::Ambiguous => "ambiguous",
            Miss::NoTerminal => "no-terminal",
        }
    }
}

/// The point a step presses. A cell is the point the shell read from the
/// active terminal's grid (`cell_point`), or [`Miss::NoTerminal`] without
/// one. A name is the one target recorded under it in the zone the step
/// names, else in `active_zone`, else the only one in the window, at the
/// step's fractions of its bounds.
pub fn resolve(
    records: &[Recorded],
    target: &PointerTarget,
    active_zone: Option<ZoneId>,
    cell_point: Option<Point<Pixels>>,
) -> Result<Point<Pixels>, Miss> {
    let (zone, name, at) = match target {
        PointerTarget::Cell { .. } => return cell_point.ok_or(Miss::NoTerminal),
        PointerTarget::Element { zone, name, at } => (*zone, name, *at),
    };
    let named = || records.iter().filter(|r| r.name == *name);
    let candidates: Vec<&Recorded> = match zone {
        Some(zone) => named().filter(|r| r.zone == Some(zone)).collect(),
        None => {
            let active: Vec<&Recorded> = named().filter(|r| active_zone.is_some() && r.zone == active_zone).collect();
            if active.is_empty() { named().collect() } else { active }
        }
    };
    if candidates.is_empty() {
        return Err(Miss::Absent);
    }
    let visible: Vec<&Recorded> = candidates.into_iter().filter(|r| !r.hidden).collect();
    match visible.as_slice() {
        [] => Err(Miss::Hidden),
        [only] => Ok(at.of(only.bounds)),
        [_, _, ..] => Err(Miss::Ambiguous),
    }
}

/// One input event of a step. The shell draws a frame before each.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HookEvent {
    /// The modifier keys change to these.
    Modifiers(Modifiers),
    /// The pointer moves to the step's point, with the held button held.
    Move,
    /// A button goes down, with this click count.
    Down(PointerButton, u8),
    /// A button comes up, with this click count.
    Up(PointerButton, u8),
}

/// What the hook holds between steps: the button a `--press` holds and the
/// modifier keys down. It follows the events dispatched ([`Held::apply`]).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Held {
    pub button: Option<PointerButton>,
    pub modifiers: Modifiers,
}

impl Held {
    pub fn apply(&mut self, event: &HookEvent) {
        match *event {
            HookEvent::Modifiers(modifiers) => self.modifiers = modifiers,
            HookEvent::Down(button, _) => self.button = Some(button),
            HookEvent::Up(..) => self.button = None,
            HookEvent::Move => {}
        }
    }
}

/// The events a step is dispatched as: its modifiers only when they differ
/// from the held ones; the move, then the presses and releases; and the
/// modifiers let go after a click, a double-click or a release (a hover and
/// a press keep them held).
pub fn plan(action: PointerAction, modifiers: Modifiers, held: &Held) -> Vec<HookEvent> {
    use HookEvent::{Down, Move, Up};
    let mut events = Vec::new();
    if modifiers != held.modifiers {
        events.push(HookEvent::Modifiers(modifiers));
    }
    events.push(Move);
    let left = PointerButton::Left;
    let ends = match action {
        PointerAction::Hover => false,
        PointerAction::Click(button) => {
            events.extend([Down(button, 1), Up(button, 1)]);
            true
        }
        PointerAction::DoubleClick => {
            events.extend([Down(left, 1), Up(left, 1), Down(left, 2), Up(left, 2)]);
            true
        }
        PointerAction::Press => {
            events.push(Down(left, 1));
            false
        }
        PointerAction::Release => {
            events.push(Up(left, 1));
            true
        }
    };
    if ends && modifiers != Modifiers::default() {
        events.push(HookEvent::Modifiers(Modifiers::default()));
    }
    events
}

/// The window input an event is dispatched as, at `position`, with what
/// `held` holds before it.
pub fn input(event: &HookEvent, position: Point<Pixels>, held: &Held) -> PlatformInput {
    let modifiers = held.modifiers;
    match *event {
        HookEvent::Modifiers(modifiers) => {
            PlatformInput::ModifiersChanged(ModifiersChangedEvent { modifiers, capslock: Capslock::default() })
        }
        HookEvent::Move => PlatformInput::MouseMove(MouseMoveEvent {
            position,
            pressed_button: held.button.map(PointerButton::gpui),
            modifiers,
        }),
        HookEvent::Down(button, click_count) => PlatformInput::MouseDown(MouseDownEvent {
            button: button.gpui(),
            position,
            modifiers,
            click_count: click_count.into(),
            first_mouse: false,
        }),
        HookEvent::Up(button, click_count) => PlatformInput::MouseUp(MouseUpEvent {
            button: button.gpui(),
            position,
            modifiers,
            click_count: click_count.into(),
        }),
    }
}

/// Checks that every `--release` releases a held `--press`, and that no
/// `--press` comes while one is held; the error names the step's option
/// and value.
pub fn check_holds(steps: &[PointerStep]) -> Result<(), String> {
    let mut held = false;
    for step in steps {
        let fault = match (step.action, held) {
            (PointerAction::Press, true) => Some("another --press is still held (--release it first)"),
            (PointerAction::Press, false) => {
                held = true;
                None
            }
            (PointerAction::Release, false) => Some("no --press is held before it"),
            (PointerAction::Release, true) => {
                held = false;
                None
            }
            (PointerAction::Hover | PointerAction::Click(_) | PointerAction::DoubleClick, _) => None,
        };
        if let Some(fault) = fault {
            return Err(format!("{} {}: {fault}", step.action.option(), step.pos));
        }
    }
    Ok(())
}

/// The dump's line for a recorded target: `--- hit NAME rect=X,Y,W,H[ hidden]`,
/// in whole logical pixels.
pub fn hit_line(name: &str, bounds: Bounds<Pixels>, hidden: bool) -> String {
    let px = |p: Pixels| f32::from(p).round() as i64;
    format!(
        "--- hit {name} rect={},{},{},{}{}\n",
        px(bounds.origin.x),
        px(bounds.origin.y),
        px(bounds.size.width),
        px(bounds.size.height),
        if hidden { " hidden" } else { "" }
    )
}

/// The dump's `--- hit` lines for a frame's records, sorted by name.
pub fn hit_lines<'a>(records: impl IntoIterator<Item = (&'a str, Bounds<Pixels>, bool)>) -> String {
    let mut lines: Vec<(&str, String)> =
        records.into_iter().map(|(name, bounds, hidden)| (name, hit_line(name, bounds, hidden))).collect();
    lines.sort();
    lines.into_iter().map(|(_, line)| line).collect()
}

/// The dump's line for a step that pressed nothing:
/// `--- pointer-step missed "POS" reason=WORD`, POS escaped onto one line as
/// the wait lines escape their text.
pub fn miss_line(pos: &str, miss: Miss) -> String {
    format!("--- pointer-step missed {pos:?} reason={}\n", miss.word())
}

#[cfg(test)]
mod tests {
    use gpui::{px, size};

    use super::*;

    fn every_name() -> Vec<(HitName, &'static str)> {
        let item = PartItem { entry: 2, part: 1, index: 0 };
        let stop = |stop: AgentStop| HitName::Agent(AgentHit::Stop(stop));
        let agent = HitName::Agent;
        vec![
            (HitName::Tab(0), "tab:0"),
            (HitName::TabClose(1), "tab-close:1"),
            (HitName::NewTab, "new-tab"),
            (HitName::ProfileMenu, "profile-menu"),
            (HitName::UnlockSecrets, "unlock-secrets"),
            (HitName::UnlockWaiting, "unlock-waiting"),
            (HitName::MenuItem(3), "menu-item:3"),
            (HitName::PaletteRow(4), "palette-row:4"),
            (HitName::Zone(ZoneId(1)), "zone:1"),
            (HitName::ZoneHeader(ZoneId(2)), "zone-header:2"),
            (HitName::ZoneSplitRight(ZoneId(3)), "zone-split-right:3"),
            (HitName::ZoneSplitDown(ZoneId(4)), "zone-split-down:4"),
            (HitName::ZoneClose(ZoneId(5)), "zone-close:5"),
            (stop(AgentStop::Prompt), "prompt"),
            (stop(AgentStop::Continue), "continue"),
            (stop(AgentStop::Conversations), "conversations"),
            (stop(AgentStop::New), "new"),
            (stop(AgentStop::QueuedSendNow), "queued:send-now"),
            (stop(AgentStop::QueuedRemove), "queued:remove"),
            (stop(AgentStop::QueuedSendAgain), "queued:send-again"),
            (stop(AgentStop::QueuedDiscard), "queued:discard"),
            (stop(AgentStop::Login("api-key".into())), "login:api-key"),
            (stop(AgentStop::LoginGroup), "login:group"),
            (stop(AgentStop::LoginSubmit), "login:submit"),
            (stop(AgentStop::LoginCancel), "login:cancel"),
            (stop(AgentStop::Permission(4, "allow-once".into())), "permission:4:allow-once"),
            (stop(AgentStop::Failure(5, FailureWord::Retry)), "failure:5:retry"),
            (stop(AgentStop::Failure(5, FailureWord::NewConversation)), "failure:5:new_conversation"),
            (stop(AgentStop::Git), "git"),
            (stop(AgentStop::Sheet), "sheet"),
            (stop(AgentStop::SheetClose), "sheet:close"),
            (stop(AgentStop::ImageView(None)), "image-view"),
            (stop(AgentStop::ImageView(Some(ImagePart::Previous))), "image-view:previous"),
            (stop(AgentStop::ImageView(Some(ImagePart::Next))), "image-view:next"),
            (stop(AgentStop::ImageView(Some(ImagePart::Show))), "image-view:show"),
            (stop(AgentStop::ImageView(Some(ImagePart::Close))), "image-view:close"),
            (stop(AgentStop::Attachment(6, 1)), "attachment:6:1"),
            (stop(AgentStop::ShowMessage(6)), "show-message:6"),
            (stop(AgentStop::Question(3, QuestionPart::Cancel)), "question:3:cancel"),
            (stop(AgentStop::Question(3, QuestionPart::Back)), "question:3:back"),
            (stop(AgentStop::Question(3, QuestionPart::Next)), "question:3:next"),
            (stop(AgentStop::Question(3, QuestionPart::Submit)), "question:3:submit"),
            (stop(AgentStop::Question(3, QuestionPart::Tab("name".into()))), "question:3:tab:name"),
            (stop(AgentStop::Question(3, QuestionPart::ReviewTab)), "question:3:review"),
            // A field keyed `review` has its own tab, not the review step's.
            (stop(AgentStop::Question(3, QuestionPart::Tab("review".into()))), "question:3:tab:review"),
            (stop(AgentStop::Question(3, QuestionPart::Row("name".into()))), "question:3:row:name"),
            (stop(AgentStop::Question(3, QuestionPart::Field("name".into()))), "question:3:field:name"),
            (stop(AgentStop::Question(3, QuestionPart::Option("size".into(), "l".into()))), "question:3:option:size=l"),
            (stop(AgentStop::Question(3, QuestionPart::Other("db".into()))), "question:3:other:db"),
            (stop(AgentStop::Question(3, QuestionPart::OtherRow("db".into()))), "question:3:other-row:db"),
            (stop(AgentStop::Question(3, QuestionPart::Note("db".into()))), "question:3:note:db"),
            (stop(AgentStop::Stop), "stop"),
            (agent(AgentHit::Entry(2)), "entry:2"),
            (agent(AgentHit::CopyMessage(2)), "copy-message:2"),
            (agent(AgentHit::Rewind(3)), "rewind:3"),
            (agent(AgentHit::Fork(3)), "fork:3"),
            (agent(AgentHit::Thought(5)), "thought:5"),
            (agent(AgentHit::Tool(7)), "tool:7"),
            (agent(AgentHit::Subagent(6)), "subagent:6"),
            (agent(AgentHit::SubagentMessage(6)), "subagent-message:6"),
            (agent(AgentHit::Steps(8)), "steps:8"),
            (agent(AgentHit::Commentary(9)), "commentary:9"),
            (agent(AgentHit::Sent(4, 0)), "sent:4.0"),
            (agent(AgentHit::Sent(12, 19)), "sent:12.19"),
            (agent(AgentHit::CopyCode(item)), "copy-code:2.1.0"),
            (agent(AgentHit::CopyTableMarkdown(item)), "copy-table-md:2.1.0"),
            (agent(AgentHit::CopyTableHtml(item)), "copy-table-html:2.1.0"),
            (agent(AgentHit::Link(item)), "link:2.1.0"),
            (agent(AgentHit::Citation(item)), "citation:2.1.0"),
            (agent(AgentHit::Text(item)), "text:2.1.0"),
            (agent(AgentHit::ScrollToBottom), "scroll-to-bottom"),
            (agent(AgentHit::Earlier), "earlier"),
            (agent(AgentHit::PromptAdd), "prompt-add"),
            (agent(AgentHit::Submit), "submit"),
            (agent(AgentHit::Option("model".into())), "option:model"),
            (stop(AgentStop::SheetStop), "sheet:stop"),
            (stop(AgentStop::SheetCopy), "sheet:copy"),
            (stop(AgentStop::Conversation), "conversation"),
            (stop(AgentStop::ConversationMenu), "breadcrumb-conversation"),
            (agent(AgentHit::ConversationItem(3)), "breadcrumb-conversation-item:3"),
            (stop(AgentStop::TasksMenu), "breadcrumb-tasks"),
            (agent(AgentHit::TasksItem(2)), "breadcrumb-tasks-item:2"),
            (stop(AgentStop::Ask(2, 4, "allow-once".into())), "ask:2:4:allow-once"),
            (stop(AgentStop::PermissionInput(4, 1)), "permission-input:4:1"),
            (stop(AgentStop::AskInput(2, 4, 0)), "ask-input:2:4:0"),
            (HitName::ConfirmCancel, "confirm:cancel"),
            (HitName::ConfirmClose, "confirm:close"),
            (HitName::ConfirmOpen, "confirm:open"),
            (HitName::Backdrop, "backdrop"),
            (HitName::SettingsSection("Fonts".into()), "settings-section:Fonts"),
            (HitName::SettingsRow("my shell".into()), "settings-row:my shell"),
            (HitName::SettingsField("option 1 remove".into()), "settings-field:option 1 remove"),
        ]
    }

    #[test]
    fn every_name_round_trips() {
        for (name, word) in every_name() {
            assert_eq!(name.to_string(), word);
            assert_eq!(word.parse::<HitName>(), Ok(name), "{word}");
        }
    }

    #[test]
    fn agent_names_take_a_zone_and_others_dont() {
        let stop = HitName::Agent(AgentHit::Stop(AgentStop::Stop));
        assert_eq!("2/stop".parse::<Qualified>(), Ok(Qualified { zone: Some(ZoneId(2)), name: stop.clone() }));
        assert_eq!("2/stop".parse::<Qualified>().map(|q| q.to_string()), Ok("2/stop".to_string()));
        assert_eq!("stop".parse::<Qualified>(), Ok(Qualified { zone: None, name: stop }));
        assert!("2/tab:0".parse::<Qualified>().is_err());
        // A `/` that follows no zone number is the name's own.
        assert_eq!(
            "settings-row:a/b".parse::<Qualified>(),
            Ok(Qualified { zone: None, name: HitName::SettingsRow("a/b".into()) })
        );
        assert!("x/stop".parse::<Qualified>().is_err());
        for (name, _) in every_name() {
            let qualified = format!("7/{name}");
            assert_eq!(qualified.parse::<Qualified>().is_ok(), name.agent(), "{qualified}");
        }
    }

    #[test]
    fn malformed_names_are_refused() {
        for bad in [
            "",
            "copy-mesage:1",
            "tab",
            "tab:",
            "tab:x",
            "tab:-1",
            "tab-close",
            "menu-item:1.5",
            "palette-row:x",
            "zone:one",
            "zone-close:",
            "copy-code:2.1",
            "copy-code:2.1.0.4",
            "copy-table-md:2.1",
            "copy-table-html:2.1.0.4",
            "copy-table:2.1.0",
            "link:a.b.c",
            "citation:1",
            "text:1.0",
            "text:",
            "permission:4",
            "permission:3:",
            "permission:x:allow",
            "failure:2:later",
            "failure:2",
            "attachment:2:x",
            "attachment:2",
            "question:2",
            "question:2:later",
            "question:3:skip",
            "question:2:cancel:x",
            "question:2:next:x",
            "question:2:tab",
            "question:2:tab:",
            "question:2:review:x",
            "question:2:row:",
            "question:2:field:",
            "question:2:option:size",
            "question:2:option:=l",
            "queued:later",
            "confirm:maybe",
            "sheet:open",
            "login:",
            "settings-row:",
            "settings-section",
            "settings-field:",
            "option:",
            "stop:1",
            "backdrop:2",
            "new-tab:1",
            "entry",
            "steps:a",
        ] {
            assert!(bad.parse::<HitName>().is_err(), "{bad:?} parsed");
        }
        let why = "copy-mesage:1".parse::<HitName>().unwrap_err();
        assert!(why.contains("copy-mesage"), "{why}");
    }

    fn element(text: &str) -> (Option<ZoneId>, HitName, At) {
        match PointerStep::parse(text, PointerAction::Click(PointerButton::Left)).map(|step| step.target) {
            Ok(PointerTarget::Element { zone, name, at }) => (zone, name, at),
            other => panic!("{text}: {other:?}"),
        }
    }

    #[test]
    fn fractions_default_to_the_centre_and_stay_within_0_and_1() {
        assert_eq!(element("@tab:0").2, At::CENTRE);
        let at = element("@backdrop+0,1").2;
        assert_eq!((at.x, at.y), (0., 1.));
        let at = element("@backdrop+0.02,0.25").2;
        assert_eq!((at.x, at.y), (0.02, 0.25));
        // Two numbers out of range are refused, naming the number.
        for (bad, number) in [("@tab:0+1.5,0", "1.5"), ("@tab:0+2,0", "2"), ("@tab:0+-0.1,0", "-0.1")] {
            let why = PointerStep::parse(bad, PointerAction::Hover).unwrap_err();
            assert!(why.contains(number), "{bad}: {why}");
        }
        // Anything else after a `+` is the name's, so a tab's is refused.
        for bad in ["@tab:0+0.5", "@tab:0+", "@tab:0+a,b"] {
            assert!(PointerStep::parse(bad, PointerAction::Hover).is_err(), "{bad}");
        }
        // And a label may hold one.
        assert_eq!(element("@settings-field:a+b").1, HitName::SettingsField("a+b".into()));
        assert_eq!(element("@settings-field:a+b+1,0").1, HitName::SettingsField("a+b".into()));
    }

    #[test]
    fn element_steps_take_modifiers_and_zones() {
        let step = PointerStep::parse("ctrl-@link:2.1.0+0.1,0.5", PointerAction::Click(PointerButton::Left)).unwrap();
        assert!(step.modifiers.control && !step.modifiers.shift);
        assert_eq!(step.pos, "ctrl-@link:2.1.0+0.1,0.5");
        assert!(step.names_element());
        let PointerTarget::Element { zone, name, at } = step.target else { panic!("{step:?}") };
        let item = PartItem { entry: 2, part: 1, index: 0 };
        assert_eq!((zone, name), (None, HitName::Agent(AgentHit::Link(item))));
        assert_eq!((at.x, at.y), (0.1, 0.5));
        let step = PointerStep::parse("ctrl-shift-@3/stop", PointerAction::Hover).unwrap();
        assert!(step.modifiers.control && step.modifiers.shift);
        let stop = HitName::Agent(AgentHit::Stop(AgentStop::Stop));
        assert_eq!(step.target, PointerTarget::Element { zone: Some(ZoneId(3)), name: stop, at: At::CENTRE });
        for (word, modifier) in [("ctrl", "control"), ("control", "control"), ("shift", "shift"), ("alt", "alt"), ("super", "platform"), ("platform", "platform")] {
            let step = PointerStep::parse(&format!("{word}-@tab:0"), PointerAction::Hover).unwrap();
            let m = step.modifiers;
            let on = match modifier {
                "control" => m.control,
                "shift" => m.shift,
                "alt" => m.alt,
                _ => m.platform,
            };
            assert!(on, "{word}");
        }
        assert_eq!(PointerStep::parse("@tab:1", PointerAction::Hover).unwrap().modifiers, Modifiers::default());
        for bad in ["hyper-@tab:0", "ctrl@tab:0", "@", "@copy-mesage:1", "@2/tab:0", "@/stop"] {
            assert!(PointerStep::parse(bad, PointerAction::Hover).is_err(), "{bad}");
        }
        let why = PointerStep::parse("hyper-@tab:0", PointerAction::DoubleClick).unwrap_err();
        assert!(why.contains("hyper"), "{why}");
    }

    /// The cell form, as before.
    #[test]
    fn cell_steps_parse_as_before() {
        let left = PointerAction::Click(PointerButton::Left);
        let right = PointerAction::Click(PointerButton::Right);
        let cell = |col, row| PointerTarget::Cell { col, row };
        let step = PointerStep::parse("ctrl-3,0", left).unwrap();
        assert_eq!((step.target.clone(), step.action, step.modifiers.control), (cell(3, 0), left, true));
        assert!(!step.names_element());
        assert!(!step.modifiers.shift && !step.modifiers.alt);
        let step = PointerStep::parse("ctrl-shift-10,2", PointerAction::Hover).unwrap();
        assert!(step.modifiers.control && step.modifiers.shift);
        assert_eq!((step.target, step.action), (cell(10, 2), PointerAction::Hover));
        assert_eq!(PointerStep::parse("4,5", PointerAction::Hover).unwrap().modifiers, Modifiers::default());
        // A right click keeps its modifiers.
        let step = PointerStep::parse("shift-5,2", right).unwrap();
        assert!(step.modifiers.shift && !step.modifiers.control);
        assert_eq!(PointerStep::parse("3,0", PointerAction::DoubleClick).unwrap().target, cell(3, 0));
        for action in [PointerAction::Hover, left, right, PointerAction::DoubleClick] {
            assert!(PointerStep::parse("hyper-1,1", action).is_err());
            assert!(PointerStep::parse("ctrl-1", action).is_err());
            assert!(PointerStep::parse("ctrl-a,1", action).is_err());
            assert!(PointerStep::parse("3", action).is_err());
            assert!(PointerStep::parse("", action).is_err());
        }
    }

    fn bounds(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
    }

    fn recorded(key: &str, at: Bounds<Pixels>, hidden: bool) -> Recorded {
        Recorded::new(key, at, hidden).expect(key)
    }

    fn at(text: &str) -> PointerTarget {
        PointerStep::parse(text, PointerAction::Hover).expect(text).target
    }

    #[test]
    fn a_name_resolves_in_its_zone_the_active_one_or_the_window() {
        let records = vec![
            recorded("tab:0", bounds(0., 0., 100., 20.), false),
            recorded("tab:1", bounds(100., 0., 100., 20.), false),
            recorded("1/stop", bounds(10., 100., 20., 20.), false),
            recorded("2/stop", bounds(300., 100., 20., 20.), false),
            recorded("2/prompt", bounds(300., 200., 100., 40.), false),
            recorded("1/entry:3", bounds(0., 500., 100., 40.), true),
            recorded("menu-item:0", bounds(0., 0., 10., 10.), false),
            recorded("menu-item:0", bounds(0., 20., 10., 10.), false),
        ];
        let resolve = |target: &str, active: Option<u64>| resolve(&records, &at(target), active.map(ZoneId), None);
        // The only one in the window, at its centre or at a fraction.
        assert_eq!(resolve("@tab:1", None), Ok(point(px(150.), px(10.))));
        assert_eq!(resolve("@tab:1+0,1", None), Ok(point(px(100.), px(20.))));
        assert_eq!(resolve("@tab:1+0.25,0.5", Some(1)), Ok(point(px(125.), px(10.))));
        // The active zone's over another zone's, a named zone's over the
        // active one's.
        assert_eq!(resolve("@stop", Some(1)), Ok(point(px(20.), px(110.))));
        assert_eq!(resolve("@stop", Some(2)), Ok(point(px(310.), px(110.))));
        assert_eq!(resolve("@2/stop", Some(1)), Ok(point(px(310.), px(110.))));
        // Not in the active zone: the only one elsewhere, else ambiguous.
        assert_eq!(resolve("@prompt", Some(1)), Ok(point(px(350.), px(220.))));
        assert_eq!(resolve("@stop", Some(5)), Err(Miss::Ambiguous));
        assert_eq!(resolve("@stop", None), Err(Miss::Ambiguous));
        assert_eq!(resolve("@menu-item:0", None), Err(Miss::Ambiguous));
        // Absent, hidden, or not in the zone named.
        assert_eq!(resolve("@backdrop", None), Err(Miss::Absent));
        assert_eq!(resolve("@entry:3", Some(1)), Err(Miss::Hidden));
        assert_eq!(resolve("@1/prompt", Some(1)), Err(Miss::Absent));
        // Keys that name nothing aren't records.
        assert_eq!(Recorded::new("nothing:1", bounds(0., 0., 1., 1.), false), None);
    }

    #[test]
    fn a_cell_resolves_to_the_grids_point_or_misses() {
        let cell = at("3,1");
        let point = point(px(40.), px(30.));
        assert_eq!(resolve(&[], &cell, Some(ZoneId(1)), Some(point)), Ok(point));
        assert_eq!(resolve(&[], &cell, Some(ZoneId(1)), None), Err(Miss::NoTerminal));
    }

    fn ctrl() -> Modifiers {
        Modifiers::control()
    }

    #[test]
    fn each_action_plans_its_events() {
        use HookEvent::{Down, Move, Up};
        let left = PointerButton::Left;
        let right = PointerButton::Right;
        let none = Modifiers::default();
        let idle = Held::default();
        assert_eq!(plan(PointerAction::Hover, none, &idle), vec![Move]);
        assert_eq!(plan(PointerAction::Click(right), none, &idle), vec![Move, Down(right, 1), Up(right, 1)]);
        // Modifiers go down first and come up after a gesture that ends.
        assert_eq!(
            plan(PointerAction::Click(left), ctrl(), &idle),
            vec![HookEvent::Modifiers(ctrl()), Move, Down(left, 1), Up(left, 1), HookEvent::Modifiers(none)]
        );
        assert_eq!(
            plan(PointerAction::DoubleClick, none, &idle),
            vec![Move, Down(left, 1), Up(left, 1), Down(left, 2), Up(left, 2)]
        );
        assert_eq!(
            plan(PointerAction::DoubleClick, ctrl(), &idle),
            vec![
                HookEvent::Modifiers(ctrl()),
                Move,
                Down(left, 1),
                Up(left, 1),
                Down(left, 2),
                Up(left, 2),
                HookEvent::Modifiers(none)
            ]
        );
        // A press holds the button and its modifiers.
        let press = plan(PointerAction::Press, ctrl(), &idle);
        assert_eq!(press, vec![HookEvent::Modifiers(ctrl()), Move, Down(left, 1)]);
        let mut held = Held::default();
        press.iter().for_each(|event| held.apply(event));
        assert_eq!(held, Held { button: Some(left), modifiers: ctrl() });
        // A hover while it is held drags, sending no modifiers again.
        assert_eq!(plan(PointerAction::Hover, ctrl(), &held), vec![Move]);
        // A release with other modifiers changes them first.
        assert_eq!(plan(PointerAction::Release, none, &held), vec![HookEvent::Modifiers(none), Move, Up(left, 1)]);
        let release = plan(PointerAction::Release, ctrl(), &held);
        assert_eq!(release, vec![Move, Up(left, 1), HookEvent::Modifiers(none)]);
        release.iter().for_each(|event| held.apply(event));
        assert_eq!(held, Held::default());
        // A hover keeps its modifiers held; they are sent only on a change.
        let hovered = Held { button: None, modifiers: ctrl() };
        assert_eq!(plan(PointerAction::Hover, ctrl(), &idle), vec![HookEvent::Modifiers(ctrl()), Move]);
        assert_eq!(plan(PointerAction::Hover, ctrl(), &hovered), vec![Move]);
        assert_eq!(plan(PointerAction::Hover, none, &hovered), vec![HookEvent::Modifiers(none), Move]);
    }

    #[test]
    fn events_become_window_input_with_the_held_state() {
        let at = point(px(5.), px(6.));
        let held = Held { button: Some(PointerButton::Left), modifiers: ctrl() };
        let PlatformInput::ModifiersChanged(changed) = input(&HookEvent::Modifiers(Modifiers::default()), at, &held)
        else {
            panic!("not a modifiers change")
        };
        assert_eq!(changed.modifiers, Modifiers::default());
        let PlatformInput::MouseMove(moved) = input(&HookEvent::Move, at, &held) else { panic!("not a move") };
        assert_eq!((moved.position, moved.pressed_button, moved.modifiers), (at, Some(gpui::MouseButton::Left), ctrl()));
        let PlatformInput::MouseMove(moved) = input(&HookEvent::Move, at, &Held::default()) else { panic!("not a move") };
        assert_eq!(moved.pressed_button, None);
        let PlatformInput::MouseDown(down) = input(&HookEvent::Down(PointerButton::Right, 2), at, &held) else {
            panic!("not a press")
        };
        assert_eq!((down.button, down.click_count, down.modifiers), (gpui::MouseButton::Right, 2, ctrl()));
        let PlatformInput::MouseDown(down) = input(&HookEvent::Down(PointerButton::Left, 1), at, &held) else {
            panic!("not a press")
        };
        assert_eq!((down.button, down.click_count, down.first_mouse), (gpui::MouseButton::Left, 1, false));
        let PlatformInput::MouseUp(up) = input(&HookEvent::Up(PointerButton::Left, 1), at, &held) else {
            panic!("not a release")
        };
        assert_eq!((up.button, up.click_count, up.position), (gpui::MouseButton::Left, 1, at));
    }

    fn step(text: &str, action: PointerAction) -> PointerStep {
        PointerStep::parse(text, action).expect(text)
    }

    #[test]
    fn presses_and_releases_pair_up() {
        use PointerAction::{Hover, Press, Release};
        let click = PointerAction::Click(PointerButton::Left);
        // A press and release of different forms are fine: one path.
        let fine = [step("0,0", Press), step("4,0", Hover), step("4,0", Release), step("@tab:0", Press), step("1,1", Release)];
        assert_eq!(check_holds(&fine), Ok(()));
        assert_eq!(check_holds(&[step("@tab:0", click)]), Ok(()));
        let why = check_holds(&[step("@tab:0", Release)]).unwrap_err();
        assert!(why.contains("--release @tab:0") && why.contains("no --press"), "{why}");
        let why = check_holds(&[step("0,0", Press), step("0,0", Release), step("0,0", Release)]).unwrap_err();
        assert!(why.contains("--release 0,0"), "{why}");
        let why = check_holds(&[step("0,0", Press), step("@tab:1", Press)]).unwrap_err();
        assert!(why.contains("--press @tab:1") && why.contains("still held"), "{why}");
    }

    #[test]
    fn dump_lines() {
        assert_eq!(hit_line("2/stop", bounds(10.4, 20.6, 30., 40.2), false), "--- hit 2/stop rect=10,21,30,40\n");
        assert_eq!(hit_line("entry:3", bounds(0., -5., 10., 0.), true), "--- hit entry:3 rect=0,-5,10,0 hidden\n");
        assert_eq!(
            hit_lines([
                ("tab:1", bounds(100., 0., 100., 20.), false),
                ("backdrop", bounds(0., 0., 800., 600.), false),
                ("tab:0", bounds(0., 0., 99.5, 20.), false),
            ]),
            "--- hit backdrop rect=0,0,800,600\n--- hit tab:0 rect=0,0,100,20\n--- hit tab:1 rect=100,0,100,20\n"
        );
        assert_eq!(miss_line("@menu-item:0", Miss::Absent), "--- pointer-step missed \"@menu-item:0\" reason=absent\n");
        assert_eq!(
            miss_line("ctrl-@settings-row:a \"b\"\nc", Miss::Ambiguous),
            "--- pointer-step missed \"ctrl-@settings-row:a \\\"b\\\"\\nc\" reason=ambiguous\n"
        );
        assert_eq!(miss_line("@2/entry:3", Miss::Hidden), "--- pointer-step missed \"@2/entry:3\" reason=hidden\n");
        assert_eq!(miss_line("3,1", Miss::NoTerminal), "--- pointer-step missed \"3,1\" reason=no-terminal\n");
    }
}
