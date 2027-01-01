use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::Output;
use crate::background::{Ask, BackgroundTask, Child, Goal, ThreadId};
use crate::remote::RemoteControl;
use crate::rules::{ByHand, RuleDecision, RuledBy, RulesState};
use crate::billing::{Login, SpentCost};
use crate::quota::QuotaSnapshot;
use crate::sent::{SentFile, SentFiles};

/// The most text one event carries in a field that grows ([`Event::Added`]'s
/// text and [`Event::Appended`]): longer text is split, at a character
/// boundary, into more `Appended`s.
pub const TEXT_CHUNK: usize = 64 * 1024;

/// The most one event of protocol 4 encodes to ([`Event::encoded_len`];
/// OpenSpec change `agents-event-bounds`, design decision 1): a frame's
/// megabyte less room for any frame's envelope. It is the event's own
/// contract, so it lives here; the producer (the core's reducer) keeps every
/// event within it, and `brindle-remote-agent`'s `acp::limits` derives
/// that from the bounds and asserts it fits a frame with its envelope.
pub const MAX_EVENT: usize = 1024 * 1024 - 1024;

/// The most a path keeps, in bytes, cut at a character boundary: a
/// location's, a file change's and its source's, and an output's
/// directory.
pub const MAX_PATH: usize = 4 * 1024;

/// What one kept diff line adds to its text on the wire: its sign, two
/// quotes and a comma ([`ToolItem::wire_len`]).
pub const LINE_FRAMING: usize = 4;

/// What one hunk adds on the wire beside its lines:
/// `{"old_start":4294967295,"new_start":4294967295,"lines":[]},` is 59.
pub const HUNK_FRAMING: usize = 64;

/// The most an output's exit signal name keeps, and what an output's
/// measure keeps for its exit.
pub const SIGNAL_RESERVE: usize = 64;

/// What the log's measure counts for each entry beside its own encoding
/// ([`Transcript::encoded_len`]): the most a replay and a checkpoint's
/// tools map add around a small entry, so a stored log is at most twice
/// its measure (design decision 2).
pub const ENTRY_FRAMING: usize = 64;

/// An entry's id: per session, from 1, never reused (`types R3`). Never an
/// index: entries before the first kept one may have been trimmed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct EntryId(pub u64);

impl EntryId {
    /// The first id of a session.
    pub const FIRST: Self = Self(1);

    pub(crate) fn next(self) -> Self {
        Self(self.0.saturating_add(1))
    }
}

impl fmt::Display for EntryId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// The longest prompt text the server takes, in bytes of UTF-8 once cleaned
/// ([`cleaned_len`]; `agents-sessions` decision 10). An attachment's place
/// in the text ([`Attachment::at`]) takes none of it. Shared, so Brindle
/// measures a paste and a launch's first prompt by the server's own bound
/// (OpenSpec change `agents-prompt-paste-attachment`, decision 9).
pub const MAX_PROMPT: usize = 256 * 1024;

/// The most attachments one prompt carries (OpenSpec change
/// `agents-prompt-context`, design decision 2).
pub const MAX_ATTACHMENTS: usize = 8;

/// The most one text attachment holds, in bytes (OpenSpec change
/// `agents-prompt-images`, design decision 4): it is sent in pieces, so
/// this is no frame's bound. Longer text is refused, never shortened.
pub const UPLOAD_LIMIT: usize = 5 * 1024 * 1024;

/// The most one image attachment holds, in bytes: a hard maximum of its own
/// (decision 4), checked when it is attached, when its upload starts and as
/// its pieces arrive. Nothing shrinks an image to fit.
pub const IMAGE_LIMIT: usize = 5 * 1024 * 1024;

/// The most a prompt's images hold together, in bytes (decision 4), so the
/// prompt's line to the agent stays under 13 MiB.
pub const PROMPT_IMAGES: usize = 8 * 1024 * 1024;

/// How many first bytes [`image_type`] looks at: WebP's `RIFF`, its
/// length and `WEBP`.
pub const IMAGE_HEAD: usize = 12;

/// The type of an image attachment (decision 1): closed, so a type outside
/// it can't be attached and nothing downstream handles "some other image".
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageType {
    Png,
    Jpeg,
    Gif,
    Webp,
}

impl ImageType {
    /// Every type, in the order they are named to a person.
    pub const ALL: [Self; 4] = [Self::Png, Self::Jpeg, Self::Gif, Self::Webp];

    /// Its name on the wire and in the dump: `png`, `jpeg`, `gif`, `webp`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpeg",
            Self::Gif => "gif",
            Self::Webp => "webp",
        }
    }

    /// Its name for a person: `PNG`, `JPEG`, `GIF`, `WebP`.
    pub fn label(self) -> &'static str {
        match self {
            Self::Png => "PNG",
            Self::Jpeg => "JPEG",
            Self::Gif => "GIF",
            Self::Webp => "WebP",
        }
    }

    /// Its MIME type, as ACP's image content names it.
    pub fn mime(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Gif => "image/gif",
            Self::Webp => "image/webp",
        }
    }

    /// The type named `name` ([`ImageType::name`]), if any.
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }
}

impl fmt::Display for ImageType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// The image type `head`, a file's first bytes (at least [`IMAGE_HEAD`]
/// of them when it has that many), says it is (decision 2): PNG's
/// eight-byte signature, JPEG's `FF D8 FF`, `GIF87a` or `GIF89a`, or
/// `RIFF`, four bytes and `WEBP`. Anything else, a truncated signature
/// included, is no type: a name or an extension never decides.
pub fn image_type(head: &[u8]) -> Option<ImageType> {
    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
    if head.starts_with(PNG) {
        Some(ImageType::Png)
    } else if head.starts_with(b"\xff\xd8\xff") {
        Some(ImageType::Jpeg)
    } else if head.starts_with(b"GIF87a") || head.starts_with(b"GIF89a") {
        Some(ImageType::Gif)
    } else if head.len() >= IMAGE_HEAD && head.starts_with(b"RIFF") && &head[8..12] == b"WEBP" {
        Some(ImageType::Webp)
    } else {
        None
    }
}

/// The most an attachment's name keeps, in bytes, cut at a character
/// boundary by the producer, as a title is.
pub const MAX_ATTACHMENT_NAME: usize = 256;

/// A kept text attachment's id: the server's, per session, from 1, never
/// reused (`types R3`). The text's file is named by it alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AttachmentId(pub u64);

impl fmt::Display for AttachmentId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// One attachment of a prompt (OpenSpec change `agents-prompt-context`,
/// design decision 1): a link to a file on the agent's host, by its path as
/// the client gave it, or a reference to text the server keeps beside the
/// log. The log, the slot and a checkpoint hold only this, never the text.
///
/// Each kind's `at` is its place in the prompt's text (OpenSpec change
/// `agents-prompt-paste-attachment`, decision 6): a byte offset into the
/// whole text the entry or the slot holds, which an entry's `Added` alone
/// may not have yet, since the rest follows in `Appended`s. One without a
/// place comes after the text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Attachment {
    /// A file the agent reads itself: at most [`MAX_PATH`] of its path and
    /// [`MAX_ATTACHMENT_NAME`] of its name.
    Link {
        path: String,
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<u64>,
    },
    /// Text the server keeps, by its id, its name and its size in bytes.
    Text {
        id: AttachmentId,
        name: String,
        bytes: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<u64>,
    },
    /// An image the server keeps (OpenSpec change `agents-prompt-images`,
    /// decision 1), by its id, its name, its type and its size in bytes;
    /// never its bytes, and no dimensions (knowing them would mean
    /// decoding).
    Image {
        id: AttachmentId,
        name: String,
        #[serde(rename = "type")]
        kind: ImageType,
        bytes: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<u64>,
    },
}

impl Attachment {
    /// Its place in the prompt's text, when it has one.
    pub fn at(&self) -> Option<u64> {
        match self {
            Self::Link { at, .. } | Self::Text { at, .. } | Self::Image { at, .. } => *at,
        }
    }

    /// The same attachment at `place`, or with none.
    pub fn placed(mut self, place: Option<u64>) -> Self {
        match &mut self {
            Self::Link { at, .. } | Self::Text { at, .. } | Self::Image { at, .. } => *at = place,
        }
        self
    }

    /// Its name.
    pub fn name(&self) -> &str {
        match self {
            Self::Link { name, .. } | Self::Text { name, .. } | Self::Image { name, .. } => name,
        }
    }

    /// The kept file's id, for a text or an image attachment.
    pub fn kept(&self) -> Option<AttachmentId> {
        match self {
            Self::Text { id, .. } | Self::Image { id, .. } => Some(*id),
            Self::Link { .. } => None,
        }
    }

    /// An image's size in bytes; 0 for any other kind.
    pub fn image_bytes(&self) -> u64 {
        match self {
            Self::Image { bytes, .. } => *bytes,
            Self::Link { .. } | Self::Text { .. } => 0,
        }
    }
}

/// The most citations one agent message keeps ([`Entry::Agent`]'s
/// `citations`; OpenSpec change `agents-ui-reference-gaps`, decision 3):
/// the reducer writes a later link's name into the text instead, and the
/// fold refuses a [`Event::Cited`] past it.
pub const MAX_CITATIONS: usize = 64;

/// A link the agent cited in its message (ACP's `resource_link`), placed
/// `at` a byte offset of the message's text: the text before it is what
/// the link supports. `name` is the link's name, `title` and `description`
/// what the agent said of it, when it did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Citation {
    pub at: u64,
    pub uri: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// The part of its turn an agent message is (AIR's message phase; OpenSpec
/// change `agents-air-codex`, decision 2): running commentary between the
/// turn's steps, or the turn's final answer. A phase Brindle doesn't know
/// is read as none.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MessagePhase {
    Commentary,
    FinalAnswer,
}

impl MessagePhase {
    /// Its name, as the encoding writes it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Commentary => "commentary",
            Self::FinalAnswer => "final_answer",
        }
    }
}

/// What a permission request asked, as it was when it was asked: updates
/// of its tool call never change it (OpenSpec change
/// `agents-permission-command`, decision 1).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asked {
    /// What it asks to run; left out when it runs nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<AskedRun>,
    /// Its raw input, else its call's, as a tool entry keeps one; left out
    /// when neither had any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<String>,
    /// Why no permission rule may allow it (OpenSpec change
    /// `agents-permission-rules`, decision 11); left out when one may.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by_hand: Option<ByHand>,
}

/// What a permission request asks to run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum AskedRun {
    Command(AskedCommand),
    /// Its raw input names a command in a form that can't be read as one
    /// text.
    Unread,
    /// It runs a command and names none.
    Missing,
    /// The tool call it carries can't be read, so what it asks isn't known;
    /// its `input` is that call as the agent sent it (OpenSpec change
    /// `agents-permission-row-order`, decision 3).
    Garbled,
}

/// The command a permission request asks to run, from a structured field
/// of the request or its tool call, never from prose.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskedCommand {
    pub text: String,
    /// The directory it runs in, when the agent gave one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<AskedDir>,
    /// The end of `text` was dropped at the producer's bound.
    #[serde(default, skip_serializing_if = "is_false")]
    pub cut: bool,
}

/// A directory a permission request's command runs in, as the agent wrote
/// it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskedDir {
    pub path: String,
    /// It is the session's own directory; left out when it isn't.
    #[serde(default, skip_serializing_if = "is_false")]
    pub session: bool,
}

/// One entry of the log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Entry {
    /// A prompt the user sent, with its attachments in the order they were
    /// added (left out when there are none, so a prompt without them
    /// encodes as before attachments existed), and the agent's point
    /// before it, while it has one (OpenSpec change
    /// `agents-air-session-management`, decision 3; left out when unset).
    ///
    /// `steered` when the agent took it into the turn it ran, so it began
    /// none and isn't its turn's prompt (OpenSpec change
    /// `agents-prompt-ghost-text-send-now`, decision 9); left out when
    /// false. [`Entry::began_turn`] reads it.
    User {
        text: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        attachments: Vec<Attachment>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        point: Option<Point>,
        #[serde(default, skip_serializing_if = "is_false")]
        steered: bool,
    },
    /// What the agent said, with the links it cited in it (OpenSpec
    /// change `agents-ui-reference-gaps`, decision 3), in the order they
    /// came; left out when there are none, so a message without them
    /// encodes as before citations existed.
    ///
    /// `phase` is the part of the turn the agent said the message is
    /// (AIR's message phase; OpenSpec change `agents-air-codex`, decision
    /// 3), fixed at the entry's `Added`; left out when unset.
    Agent {
        text: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        citations: Vec<Citation>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        phase: Option<MessagePhase>,
    },
    /// What the agent thought aloud.
    Thought { text: String },
    /// Text the agent sent on the user's side during a live turn (ACP's
    /// `user_message_chunk` while a prompt Brindle sent runs), such as what
    /// follows a rejected permission (`agents-ui-reference-gaps`, decision
    /// 1). A text entry, grown by [`Event::Appended`].
    Relayed { text: String },
    /// A tool call, by the agent's id for it, with its content (OpenSpec
    /// change `agents-tool-content`): the items in the agent's order, the
    /// count of items dropped past [`MAX_ITEMS`] or [`CALL_LIMIT`], the
    /// files it works on, and its raw input and result as text. Each is
    /// left out when unset, so a tool call without content encodes as
    /// before content existed.
    Tool {
        call: String,
        title: String,
        kind: ToolKind,
        status: ToolStatus,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        content: Vec<ToolItem>,
        #[serde(default, skip_serializing_if = "is_zero_u32")]
        more: u32,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        locations: Vec<Location>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        input: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        result: Option<String>,
        /// What the agent said of the call beyond its title (AIR's tool
        /// call hints; OpenSpec change `agents-air-extensions`, decision 9);
        /// left out when unset.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hint: Option<ToolHint>,
        /// The agent moved the call's command to the background (AIR's
        /// `asyncTasks.backgrounded`; OpenSpec change
        /// `agents-air-background-work`, decision 7); kept once set, and
        /// left out when false.
        #[serde(default, skip_serializing_if = "is_false")]
        backgrounded: bool,
    },
    /// A permission request and, once answered, its outcome. `call` is the
    /// tool call it asks about, when the agent named one. `description` is
    /// what the agent said of the request beside its title (AIR's
    /// permission presentation; `agents-air-extensions`, decision 6), left
    /// out when unset. `asks` is what it asked in structured fields
    /// (OpenSpec change `agents-permission-command`), left out when the
    /// agent gave none.
    Permission {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        call: Option<String>,
        title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        description: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        asks: Option<Asked>,
        #[serde(default)]
        options: Vec<PermissionOption>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        outcome: Option<PermissionOutcome>,
    },
    /// A question the agent asked the person (an ACP form elicitation;
    /// OpenSpec change `agents-form-elicitation`, decision 1): its message,
    /// its form, and once answered its outcome, left out while it waits.
    /// `call` is the tool entry it stands in for, set only when the log
    /// held that call when the question came; left out when unset.
    Question {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        call: Option<String>,
        message: String,
        form: Form,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        outcome: Option<QuestionOutcome>,
    },
    /// Something the server says about the session (a line that wasn't
    /// ACP, a stderr tail after a failed start, output lost in a restart).
    ///
    /// `weight` says whether it is about the conversation or about Brindle's
    /// own bookkeeping; it is left out of the encoding when `normal`, so a
    /// notice from an older core reads as `normal`.
    Notice {
        level: NoticeLevel,
        #[serde(default, skip_serializing_if = "NoticeWeight::is_normal")]
        weight: NoticeWeight,
        text: String,
    },
    /// A failure the agent reported (AIR's `sessionFailure`; OpenSpec
    /// change `agents-air-extensions`, decision 7): one incident, whose
    /// later revisions replace it in place ([`Event::Revised`]).
    Failure(Failure),
    /// A compaction of the conversation's context (ACP's
    /// `compaction_update`; `agents-air-extensions`, decision 11), by the
    /// agent's id for it: where it is, what the agent said of it, its error
    /// when it failed, and its summary, grown by [`Event::Appended`]. The
    /// facts and error are left out when unset.
    Compaction {
        compaction: String,
        status: CompactionStatus,
        #[serde(default, skip_serializing_if = "CompactionFacts::is_empty")]
        facts: CompactionFacts,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
        // Always encoded, as a text entry's text is, so an `Appended` grows
        // the log's measure by its escaped length alone.
        #[serde(default)]
        summary: String,
    },
    /// Files the agent sent to the user (OpenSpec change
    /// `agents-mcp-server`, decision 9), with what it said of them, left
    /// out when it said nothing. A live send is added once its files were
    /// looked at; a replayed one is completed by [`Event::SentLooked`].
    Sent {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        caption: Option<String>,
        files: SentFiles,
    },
    /// Where the agent started subagent `thread` (OpenSpec change
    /// `agents-subagent-spawn-line`, decision 2), in its parent's log. What
    /// is shown of it is its record's ([`Child`]), so this never changes.
    Subagent { thread: ThreadId },
    /// Where the agent resumed subagent `thread`, in its parent's log, when
    /// no call said so itself ([`ToolHint::Message`]; OpenSpec change
    /// `agents-messaged-line-from-call`, decision 3): the task that resume
    /// sent, which the record doesn't keep past the next one, left out when
    /// there is none.
    SubagentMessage {
        thread: ThreadId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        task: Option<String>,
    },
}

/// A failure the agent reported (OpenSpec change `agents-air-extensions`,
/// decision 7): its incident (the agent's id for it) and revision (from 1),
/// what kind of failure it is and how bad, what is shown of it, the agent's
/// own reason (kept, not drawn), and the actions it offers that Brindle
/// knows, in the agent's order without repeats. The details, reason and
/// actions are left out when unset or empty.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Failure {
    pub incident: String,
    pub revision: u64,
    pub category: FailureCategory,
    pub severity: Severity,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<FailureAction>,
}

/// What kind of failure the agent reported; one Brindle doesn't know is
/// [`FailureCategory::Unknown`] (the reader maps it so).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FailureCategory {
    Service,
    Limit,
    Request,
    Connection,
    Unknown,
}

/// How bad a reported failure is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Warning,
    Error,
}

/// An action a failure offers: send the turn's prompt again, log in, or
/// start a new conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FailureAction {
    Retry,
    Login,
    NewSession,
}

/// Where a compaction is; a status Brindle doesn't know keeps its name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum CompactionStatus {
    InProgress,
    Completed,
    Failed,
    Cancelled,
    Other { name: String },
}

/// What started a compaction; a trigger Brindle doesn't know keeps its
/// name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "trigger", rename_all = "snake_case")]
pub enum CompactionTrigger {
    Manual,
    Automatic,
    Idle,
    Other { name: String },
}

/// What the agent said of a compaction (AIR's `contextCompaction`): its
/// trigger, the context's tokens before and after, and how long it took in
/// milliseconds, each left out when unknown.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompactionFacts {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger: Option<CompactionTrigger>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub took_ms: Option<u64>,
}

impl CompactionFacts {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// What the agent said a tool call is beyond its title (AIR's tool call
/// hints; OpenSpec change `agents-air-extensions`, decision 9): a command
/// with its description, an MCP server's tool, a skill, or a call that
/// starts a subagent (`agents-air-background-work`, decision 6). A call is
/// at most one of these.
///
/// `Message` is the server's own: the held subagent that the call sent a
/// message to, and its text (OpenSpec change
/// `agents-messaged-line-from-call`, decision 1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ToolHint {
    Command { description: String },
    Mcp { server: String, tool: String },
    Skill {
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        path: Option<String>,
    },
    Subagent,
    Message { thread: ThreadId, text: String },
}

/// A place in the conversation, right before a user message, that the
/// agent can rewind to or fork from: the agent's session cursor placed
/// there (OpenSpec change `agents-air-session-management`, decision 3).
/// The producer keeps `cursor` non-empty, within its bound and free of
/// control characters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Point {
    /// The agent's id for the cursor, sent back as is.
    pub cursor: String,
    pub uses: PointUse,
}

/// What a [`Point`] allows. A cursor that allows neither is no point.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PointUse {
    Fork,
    Rewind,
    ForkAndRewind,
}

impl PointUse {
    /// The use that allows what the flags say; `None` when they allow
    /// nothing.
    pub fn of(fork: bool, rewind: bool) -> Option<Self> {
        match (fork, rewind) {
            (true, true) => Some(Self::ForkAndRewind),
            (true, false) => Some(Self::Fork),
            (false, true) => Some(Self::Rewind),
            (false, false) => None,
        }
    }

    pub fn forks(self) -> bool {
        match self {
            Self::Fork | Self::ForkAndRewind => true,
            Self::Rewind => false,
        }
    }

    pub fn rewinds(self) -> bool {
        match self {
            Self::Rewind | Self::ForkAndRewind => true,
            Self::Fork => false,
        }
    }

    /// Its name, as the encoding writes it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Fork => "fork",
            Self::Rewind => "rewind",
            Self::ForkAndRewind => "fork_and_rewind",
        }
    }
}

impl Entry {
    /// A user entry with no attachments and no point.
    pub fn user(text: impl Into<String>) -> Self {
        Self::User {
            text: text.into(),
            attachments: Vec::new(),
            point: None,
            steered: false,
        }
    }

    /// A user entry the agent took into its running turn, with no
    /// attachments and no point.
    pub fn steered(text: impl Into<String>) -> Self {
        Self::User {
            text: text.into(),
            attachments: Vec::new(),
            point: None,
            steered: true,
        }
    }

    /// Whether the entry is a turn's prompt: a user message, but for one
    /// given to a turn already running. What reads a turn's prompt, or
    /// where a turn starts, asks this.
    pub fn began_turn(&self) -> bool {
        match self {
            Self::User { steered, .. } => !steered,
            Self::Agent { .. }
            | Self::Thought { .. }
            | Self::Relayed { .. }
            | Self::Tool { .. }
            | Self::Permission { .. }
            | Self::Question { .. }
            | Self::Notice { .. }
            | Self::Failure(_)
            | Self::Compaction { .. }
            | Self::Sent { .. }
            | Self::Subagent { .. }
            | Self::SubagentMessage { .. } => false,
        }
    }

    /// A user entry's point; none for any other kind.
    pub fn point(&self) -> Option<&Point> {
        match self {
            Self::User { point, .. } => point.as_ref(),
            Self::Agent { .. }
            | Self::Thought { .. }
            | Self::Relayed { .. }
            | Self::Tool { .. }
            | Self::Permission { .. }
            | Self::Question { .. }
            | Self::Notice { .. }
            | Self::Failure(_)
            | Self::Compaction { .. }
            | Self::Sent { .. }
            | Self::Subagent { .. }
            | Self::SubagentMessage { .. } => None,
        }
    }

    /// A user entry's attachments; none for any other kind.
    pub fn attachments(&self) -> &[Attachment] {
        match self {
            Self::User { attachments, .. } => attachments,
            Self::Agent { .. }
            | Self::Thought { .. }
            | Self::Relayed { .. }
            | Self::Tool { .. }
            | Self::Permission { .. }
            | Self::Question { .. }
            | Self::Notice { .. }
            | Self::Failure(_)
            | Self::Compaction { .. }
            | Self::Sent { .. }
            | Self::Subagent { .. }
            | Self::SubagentMessage { .. } => &[],
        }
    }

    /// An agent message with no citations and no phase.
    pub fn agent(text: impl Into<String>) -> Self {
        Self::Agent {
            text: text.into(),
            citations: Vec::new(),
            phase: None,
        }
    }

    /// An agent message with no citations, in `phase`.
    pub fn agent_in(text: impl Into<String>, phase: Option<MessagePhase>) -> Self {
        Self::Agent {
            text: text.into(),
            citations: Vec::new(),
            phase,
        }
    }

    /// An agent message's phase; none for any other kind.
    pub fn phase(&self) -> Option<MessagePhase> {
        match self {
            Self::Agent { phase, .. } => *phase,
            Self::User { .. }
            | Self::Thought { .. }
            | Self::Relayed { .. }
            | Self::Tool { .. }
            | Self::Permission { .. }
            | Self::Question { .. }
            | Self::Notice { .. }
            | Self::Failure(_)
            | Self::Compaction { .. }
            | Self::Sent { .. }
            | Self::Subagent { .. }
            | Self::SubagentMessage { .. } => None,
        }
    }

    /// An agent message's citations; none for any other kind.
    pub fn citations(&self) -> &[Citation] {
        match self {
            Self::Agent { citations, .. } => citations,
            Self::User { .. }
            | Self::Thought { .. }
            | Self::Relayed { .. }
            | Self::Tool { .. }
            | Self::Permission { .. }
            | Self::Question { .. }
            | Self::Notice { .. }
            | Self::Failure(_)
            | Self::Compaction { .. }
            | Self::Sent { .. }
            | Self::Subagent { .. }
            | Self::SubagentMessage { .. } => &[],
        }
    }

    /// A tool call entry with no content.
    pub fn tool(call: String, title: String, kind: ToolKind, status: ToolStatus) -> Self {
        Self::Tool {
            call,
            title,
            kind,
            status,
            content: Vec::new(),
            more: 0,
            locations: Vec::new(),
            input: None,
            result: None,
            hint: None,
            backgrounded: false,
        }
    }

    /// The text that [`Event::Appended`] grows, for the kinds that have one.
    pub(crate) fn text_mut(&mut self) -> Option<&mut String> {
        match self {
            Self::User { text, .. }
            | Self::Agent { text, .. }
            | Self::Thought { text }
            | Self::Relayed { text }
            | Self::Compaction { summary: text, .. } => Some(text),
            Self::Tool { .. }
            | Self::Permission { .. }
            | Self::Question { .. }
            | Self::Notice { .. }
            | Self::Failure(_)
            | Self::Sent { .. }
            | Self::Subagent { .. }
            | Self::SubagentMessage { .. } => None,
        }
    }

    /// The encoded length of the entry with its [`ENTRY_FRAMING`], as the
    /// log's bound counts it.
    pub(crate) fn measure(&self) -> usize {
        counted(self).saturating_add(ENTRY_FRAMING)
    }

    /// The entry's kind, as its encoding's `type` names it.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::User { .. } => "user",
            Self::Agent { .. } => "agent",
            Self::Thought { .. } => "thought",
            Self::Relayed { .. } => "relayed",
            Self::Tool { .. } => "tool",
            Self::Permission { .. } => "permission",
            Self::Question { .. } => "question",
            Self::Notice { .. } => "notice",
            Self::Failure(_) => "failure",
            Self::Compaction { .. } => "compaction",
            Self::Sent { .. } => "sent",
            Self::Subagent { .. } => "subagent",
            Self::SubagentMessage { .. } => "subagent_message",
        }
    }

    /// A tool entry's content, locations and raw values held to the tool
    /// content bounds (design decision 6): each item by [`ToolItem::bound`],
    /// the list by [`ContentBudget`] with what it drops added to `more`,
    /// at most [`MAX_LOCATIONS`] locations with paths of at most
    /// [`MAX_PATH`], and raw values of at most [`RAW_LIMIT`] ending with
    /// `…` when cut. The identity within the bounds, and idempotent; any
    /// other entry is left as it is.
    pub(crate) fn bound_tool(&mut self) {
        let Self::Tool {
            content,
            more,
            locations,
            input,
            result,
            ..
        } = self
        else {
            return;
        };
        let dropped = bound_content(content);
        *more = more.saturating_add(dropped);
        bound_locations(locations);
        bound_raw(input);
        bound_raw(result);
    }
}

/// `content` with each item bounded and the list kept within a
/// [`ContentBudget`]; returns how many items it dropped.
fn bound_content(content: &mut Vec<ToolItem>) -> u32 {
    let mut budget = ContentBudget::new();
    let mut kept = Vec::with_capacity(content.len().min(MAX_ITEMS));
    for mut item in content.drain(..) {
        item.bound();
        if budget.take(&item) {
            kept.push(item);
        }
    }
    *content = kept;
    budget.left_out()
}

fn bound_locations(locations: &mut Vec<Location>) {
    locations.truncate(MAX_LOCATIONS);
    for location in locations {
        cut_in_place(&mut location.path, MAX_PATH);
    }
}

/// A raw value past [`RAW_LIMIT`] cut to end with `…` within it, as the
/// reducer keeps one.
fn bound_raw(raw: &mut Option<String>) {
    if let Some(text) = raw
        && text.len() > RAW_LIMIT
    {
        cut_in_place(text, RAW_LIMIT - '…'.len_utf8());
        text.push('…');
    }
}

/// `text` cut to at most `limit` bytes at a character boundary; whether
/// it was cut.
fn cut_in_place(text: &mut String, limit: usize) -> bool {
    if text.len() <= limit {
        return false;
    }
    let mut cut = limit;
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    text.truncate(cut);
    true
}

/// How many bytes `value` encodes to, counted as serde_json writes them,
/// with nothing allocated; one that can't encode counts as `usize::MAX`.
pub(crate) fn counted<T: Serialize + ?Sized>(value: &T) -> usize {
    struct Counter(usize);
    impl std::io::Write for Counter {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 = self.0.saturating_add(bytes.len());
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut counter = Counter(0);
    match serde_json::to_writer(&mut counter, value) {
        Ok(()) => counter.0,
        Err(_) => usize::MAX,
    }
}

/// What a tool call does, as ACP names it; an agent's kind Brindle doesn't
/// know is [`ToolKind::Other`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolKind {
    Read,
    Edit,
    Delete,
    Move,
    Search,
    Execute,
    Think,
    Fetch,
    SwitchMode,
    Other,
}

/// Where a tool call is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolStatus {
    Pending,
    InProgress,
    Completed,
    Failed,
}

/// The most text one tool content item holds (a [`ToolItem::Text`]'s text,
/// a [`FileChange`]'s lines with their framing, an [`Output`]'s text;
/// OpenSpec change `agents-tool-content`, design decision 5). That one
/// event fits a frame however its items are grouped is not this bound's
/// doing but `acp::limits`' invariant I1 (`agents-event-bounds`).
pub const ITEM_LIMIT: usize = TEXT_CHUNK;

/// The most content items a tool call keeps; later ones are counted in its
/// `more`.
pub const MAX_ITEMS: usize = 32;

/// The most a tool call's items hold together, by [`ToolItem::wire_len`];
/// later items are counted in its `more` ([`ContentBudget`]).
pub const CALL_LIMIT: usize = 256 * 1024;

/// The most text each of a tool call's raw input and raw result keeps.
pub const RAW_LIMIT: usize = 16 * 1024;

/// The most locations a tool call keeps.
pub const MAX_LOCATIONS: usize = 32;

/// One item of a tool call's content, in Brindle's own form: no ACP
/// version is named in it (design decision 1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "item", rename_all = "snake_case")]
pub enum ToolItem {
    /// Markdown source; `cut` when its end was dropped at [`ITEM_LIMIT`].
    Text {
        text: String,
        #[serde(default, skip_serializing_if = "is_false")]
        cut: bool,
    },
    /// One file's change.
    Diff(FileChange),
    /// One command's output.
    Output(Output),
}

impl ToolItem {
    /// The item's text with its framing, as [`CALL_LIMIT`] counts it
    /// (`agents-event-bounds` decision 3): a text's bytes; a diff's paths,
    /// and each kept line's bytes with [`LINE_FRAMING`] and each hunk's
    /// [`HUNK_FRAMING`]; an output's [`ITEM_LIMIT`] (what its text may
    /// grow to, whatever it holds yet), its command and directory and
    /// [`SIGNAL_RESERVE`]. No `ToolOutput` changes it.
    pub fn wire_len(&self) -> usize {
        match self {
            Self::Text { text, .. } => text.len(),
            Self::Diff(change) => change.wire_len(),
            Self::Output(output) => ITEM_LIMIT
                .saturating_add(output.command.as_ref().map_or(0, String::len))
                .saturating_add(output.cwd.as_ref().map_or(0, String::len))
                .saturating_add(SIGNAL_RESERVE),
        }
    }

    /// The item held to its own bounds (design decision 6): a text cut at
    /// [`ITEM_LIMIT`] and marked `cut`; a diff's paths cut at [`MAX_PATH`]
    /// and its lines past [`ITEM_LIMIT`] (counted with their framing, as
    /// the reducer keeps them) dropped into `omitted`, a hunk left empty
    /// removed; an output's text kept to its suffix by its own rule, its
    /// directory cut at [`MAX_PATH`], its command at [`TEXT_CHUNK`] and its
    /// signal name at [`SIGNAL_RESERVE`]. The identity within the bounds,
    /// and idempotent.
    pub fn bound(&mut self) {
        match self {
            Self::Text { text, cut } => {
                if cut_in_place(text, ITEM_LIMIT) {
                    *cut = true;
                }
            }
            Self::Diff(change) => change.bound(),
            Self::Output(output) => {
                output.append("");
                if let Some(command) = &mut output.command {
                    cut_in_place(command, TEXT_CHUNK);
                }
                if let Some(cwd) = &mut output.cwd {
                    cut_in_place(cwd, MAX_PATH);
                }
                if let Some(exit) = &mut output.exit {
                    exit.bound();
                }
            }
        }
    }
}

/// The rule a tool call's items are kept by (`agents-event-bounds`
/// decision 3), which the reducer applies before it sends them and the fold
/// applies to what it is sent: at most [`MAX_ITEMS`] items whose
/// [`ToolItem::wire_len`]s add up to at most [`CALL_LIMIT`]. An item that
/// doesn't fit is left out and counted, and later ones are still tried.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ContentBudget {
    items: usize,
    len: usize,
    left_out: u32,
}

impl ContentBudget {
    pub fn new() -> Self {
        Self::default()
    }

    /// A budget that already holds `items`, each taken as it stands.
    pub fn holding<'a>(items: impl IntoIterator<Item = &'a ToolItem>) -> Self {
        let mut budget = Self::new();
        for item in items {
            budget.items += 1;
            budget.len = budget.len.saturating_add(item.wire_len());
        }
        budget
    }

    /// Whether `item` fits beside what is taken.
    pub fn fits(&self, item: &ToolItem) -> bool {
        self.items < MAX_ITEMS && self.len.saturating_add(item.wire_len()) <= CALL_LIMIT
    }

    /// Takes `item` when it fits, else counts it left out; whether it fit.
    pub fn take(&mut self, item: &ToolItem) -> bool {
        if self.fits(item) {
            self.items += 1;
            self.len = self.len.saturating_add(item.wire_len());
            true
        } else {
            self.left_out = self.left_out.saturating_add(1);
            false
        }
    }

    /// Counts one item left out without measuring it.
    pub fn leave_out(&mut self) {
        self.left_out = self.left_out.saturating_add(1);
    }

    /// How many items were left out.
    pub fn left_out(&self) -> u32 {
        self.left_out
    }
}

/// `items` in the pieces one `ToolItems` event each carries (design
/// decision 2): consecutive items whose [`ToolItem::wire_len`]s add up to
/// at most [`TEXT_CHUNK`], or one larger item alone. The reducer's live
/// split and a replay group by it, so both send the same pieces.
pub fn item_pieces(items: &[ToolItem]) -> Vec<&[ToolItem]> {
    let mut pieces = Vec::new();
    let mut start = 0;
    let mut len = 0usize;
    for (at, item) in items.iter().enumerate() {
        let item_len = item.wire_len();
        if at > start && len.saturating_add(item_len) > TEXT_CHUNK {
            pieces.extend(items.get(start..at));
            start = at;
            len = 0;
        }
        len = len.saturating_add(item_len);
    }
    if start < items.len() {
        pieces.extend(items.get(start..));
    }
    pieces
}

/// One file's change: its operation, its path and its changed lines as
/// hunks. A change with no hunks is valid (a binary file, a move with no
/// edit). `omitted` counts the lines not kept past [`ITEM_LIMIT`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileChange {
    #[serde(flatten)]
    pub op: FileOp,
    pub path: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hunks: Vec<Hunk>,
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub omitted: u32,
}

impl FileChange {
    /// The change's paths, its op's name, and its hunks' [`Hunk::wire_len`]
    /// together.
    pub fn wire_len(&self) -> usize {
        let op = match &self.op {
            FileOp::Move { from } | FileOp::Copy { from } => from.len(),
            FileOp::Other { name } => name.len(),
            FileOp::Add | FileOp::Delete | FileOp::Modify => 0,
        };
        self.hunks
            .iter()
            .map(Hunk::wire_len)
            .fold(self.path.len().saturating_add(op), usize::saturating_add)
    }

    /// The change held to its bounds (design decision 6): paths and the
    /// op's name cut at [`MAX_PATH`]; hunks kept, as the reducer's diff
    /// keeps them, until one more line (with its [`LINE_FRAMING`], and
    /// [`HUNK_FRAMING`] with a hunk's first) would pass [`ITEM_LIMIT`],
    /// the rest counted in `omitted`; a hunk left without lines removed.
    fn bound(&mut self) {
        cut_in_place(&mut self.path, MAX_PATH);
        match &mut self.op {
            FileOp::Move { from } | FileOp::Copy { from } => {
                cut_in_place(from, MAX_PATH);
            }
            FileOp::Other { name } => {
                cut_in_place(name, MAX_PATH);
            }
            FileOp::Add | FileOp::Delete | FileOp::Modify => {}
        }
        let mut len = 0usize;
        let mut full = false;
        let mut dropped = 0usize;
        self.hunks.retain_mut(|hunk| {
            if full {
                dropped = dropped.saturating_add(hunk.lines.len());
                return false;
            }
            if hunk.lines.is_empty() {
                // An empty hunk the reducer never makes: counted whole.
                if len.saturating_add(HUNK_FRAMING) > ITEM_LIMIT {
                    full = true;
                    return false;
                }
                len += HUNK_FRAMING;
                return true;
            }
            let mut keep = hunk.lines.len();
            for (at, line) in hunk.lines.iter().enumerate() {
                let framing = if at == 0 {
                    LINE_FRAMING + HUNK_FRAMING
                } else {
                    LINE_FRAMING
                };
                let grown = len.saturating_add(line.text().len()).saturating_add(framing);
                if grown > ITEM_LIMIT {
                    full = true;
                    keep = at;
                    break;
                }
                len = grown;
            }
            dropped = dropped.saturating_add(hunk.lines.len() - keep);
            hunk.lines.truncate(keep);
            !hunk.lines.is_empty()
        });
        let dropped = u32::try_from(dropped).unwrap_or(u32::MAX);
        self.omitted = self.omitted.saturating_add(dropped);
    }
}

/// What a file change does. Only a move or copy has a second path; an
/// operation a later ACP adds keeps its name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum FileOp {
    Add,
    Delete,
    Modify,
    Move { from: String },
    Copy { from: String },
    Other { name: String },
}

/// A run of changed lines with their context: where it starts in the old
/// and the new file (1-based), and its lines. One read from the wire starts
/// at 1 or later and numbers no line past `u32::MAX` on either side
/// (`agents-event-bounds` decision 7): any other is a [`DecodeError`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "HunkForm")]
pub struct Hunk {
    pub old_start: u32,
    pub new_start: u32,
    pub lines: Vec<DiffLine>,
}

impl Hunk {
    /// Its lines' bytes, each with [`LINE_FRAMING`], and its
    /// [`HUNK_FRAMING`].
    pub fn wire_len(&self) -> usize {
        self.lines
            .iter()
            .map(|line| line.text().len().saturating_add(LINE_FRAMING))
            .fold(HUNK_FRAMING, usize::saturating_add)
    }
}

/// A [`Hunk`] as the wire has it, before its numbers are checked.
#[derive(Deserialize)]
struct HunkForm {
    old_start: u32,
    new_start: u32,
    lines: Vec<DiffLine>,
}

impl TryFrom<HunkForm> for Hunk {
    type Error = String;

    fn try_from(form: HunkForm) -> Result<Self, String> {
        let old = form
            .lines
            .iter()
            .filter(|line| matches!(line, DiffLine::Context(_) | DiffLine::Removed(_)))
            .count();
        let new = form
            .lines
            .iter()
            .filter(|line| matches!(line, DiffLine::Context(_) | DiffLine::Added(_)))
            .count();
        for (side, start, count) in [("old", form.old_start, old), ("new", form.new_start, new)] {
            if start == 0 {
                return Err(format!("a hunk's {side} side starts at line 0; lines count from 1"));
            }
            // The last line this side numbers: `start + count - 1`.
            let last = u64::from(start).saturating_add(count as u64).saturating_sub(1);
            if last > u64::from(u32::MAX) {
                return Err(format!(
                    "a hunk's {side} side starts at line {start} and numbers {count} lines, past line {}",
                    u32::MAX
                ));
            }
        }
        Ok(Self {
            old_start: form.old_start,
            new_start: form.new_start,
            lines: form.lines,
        })
    }
}

/// One line of a hunk, without its line break. It encodes as one JSON
/// string whose first character is its sign: a space, `+` or `-`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiffLine {
    Context(String),
    Added(String),
    Removed(String),
}

impl DiffLine {
    /// The line's text, without its sign.
    pub fn text(&self) -> &str {
        match self {
            Self::Context(text) | Self::Added(text) | Self::Removed(text) => text,
        }
    }
}

impl Serialize for DiffLine {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let (sign, text) = match self {
            Self::Context(text) => (' ', text),
            Self::Added(text) => ('+', text),
            Self::Removed(text) => ('-', text),
        };
        let mut line = String::with_capacity(text.len() + 1);
        line.push(sign);
        line.push_str(text);
        serializer.serialize_str(&line)
    }
}

impl<'de> Deserialize<'de> for DiffLine {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let line = String::deserialize(deserializer)?;
        let mut chars = line.chars();
        let sign = chars.next();
        let text = chars.as_str().to_string();
        match sign {
            Some(' ') => Ok(Self::Context(text)),
            Some('+') => Ok(Self::Added(text)),
            Some('-') => Ok(Self::Removed(text)),
            Some(other) => Err(serde::de::Error::custom(format!(
                "a diff line starts with a space, + or -, not {other:?}"
            ))),
            None => Err(serde::de::Error::custom("a diff line can't be empty")),
        }
    }
}

/// How a command ended: an exit code, or a signal by name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "exit", rename_all = "snake_case")]
pub enum Exit {
    Code { code: i32 },
    Signal { name: String },
}

impl Exit {
    /// A signal's name cut at [`SIGNAL_RESERVE`].
    pub fn bound(&mut self) {
        match self {
            Self::Code { .. } => {}
            Self::Signal { name } => {
                cut_in_place(name, SIGNAL_RESERVE);
            }
        }
    }
}

/// A file a tool call works on, and its line when the agent gave one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Location {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
}

/// A field that a change event leaves out when unchanged, sends as `null`
/// when cleared and as its value when set.
mod change {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer, T: Serialize>(
        value: &Option<Option<T>>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        match value {
            Some(inner) => inner.serialize(serializer),
            None => serializer.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
        deserializer: D,
    ) -> Result<Option<Option<T>>, D::Error> {
        Option::<T>::deserialize(deserializer).map(Some)
    }
}

pub(crate) fn is_false(value: &bool) -> bool {
    !*value
}

fn is_zero_u32(value: &u32) -> bool {
    *value == 0
}

pub(crate) fn is_zero_u64(value: &u64) -> bool {
    *value == 0
}

/// How a notice reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoticeLevel {
    Info,
    Warning,
    Error,
}

/// What a notice is about: the conversation (`Normal`) or the server's own
/// bookkeeping, such as how many commands it kept (`Detail`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoticeWeight {
    #[default]
    Normal,
    Detail,
}

impl NoticeWeight {
    pub(crate) fn is_normal(&self) -> bool {
        matches!(self, Self::Normal)
    }
}

/// One answer a permission request offers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PermissionOption {
    /// The agent's id for it, which an answer names.
    pub id: String,
    /// What the user is shown.
    pub name: String,
    pub kind: PermissionKind,
    /// The end of `name` was dropped at the producer's bound (or by a cut
    /// of the entry), so nobody who reads it has read all of it.
    #[serde(default, skip_serializing_if = "is_false")]
    pub cut: bool,
}

/// What choosing an option does, as ACP names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionKind {
    AllowOnce,
    AllowAlways,
    RejectOnce,
    RejectAlways,
}

/// How a permission request was answered.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum PermissionOutcome {
    /// A client chose the option with this id.
    Selected { option: String },
    /// The turn was cancelled, or the agent withdrew the request.
    Cancelled,
    /// The server chose the option with this id itself, for a call of
    /// Brindle's own tool (OpenSpec change `agents-mcp-server`, decision
    /// 8). A variant and not a mark on [`PermissionOutcome::Selected`], so
    /// no reader can take it for a person's choice.
    AllowedByBrindle { option: String },
    /// A permission rule of the user's decided it as it came (OpenSpec
    /// change `agents-permission-rules`, decision 7), and the server sent the
    /// option with this id. No person chose it for this request either. Or
    /// several did, one for each part of a command (`agents-rules-joined-commands`,
    /// decision 9).
    Ruled {
        option: String,
        #[serde(flatten)]
        by: RuledBy,
    },
}

impl PermissionOutcome {
    /// Whether what was asked for, with `options` to choose from, may not
    /// run: the request was cancelled, a reject option was chosen, or a rule
    /// denied it, whatever its options say.
    pub fn refused(&self, options: &[PermissionOption]) -> bool {
        match self {
            Self::Cancelled => true,
            Self::AllowedByBrindle { .. } => false,
            Self::Ruled { by, .. } => match by.decision() {
                RuleDecision::Allow => false,
                RuleDecision::Deny => true,
            },
            Self::Selected { option } => options.iter().any(|own| {
                own.id == *option
                    && match own.kind {
                        PermissionKind::RejectOnce | PermissionKind::RejectAlways => true,
                        PermissionKind::AllowOnce | PermissionKind::AllowAlways => false,
                    }
            }),
        }
    }
}

/// A question's form (OpenSpec change `agents-form-elicitation`, decision
/// 1): Brindle's own, never ACP's schema, its fields in the agent's order.
/// The title and description are left out when unset.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Form {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default)]
    pub fields: Vec<Field>,
}

/// One field of a form, by the key its answer is sent under. Its kind's
/// tag and bounds sit beside the key in the encoding (`kind`); `required`
/// and `secret` are left out when false, the title and description when
/// unset.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Field {
    pub key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub required: bool,
    /// Marked secret by the agent (Codex's `isSecret`, decision 15): drawn
    /// masked, and its answer, with its "Other" answer, recorded
    /// [`FormValue::Hidden`].
    #[serde(default, skip_serializing_if = "is_false")]
    pub secret: bool,
    #[serde(flatten)]
    pub kind: FieldKind,
}

impl Field {
    /// What the person is shown for the field: its title, else its key.
    pub fn label(&self) -> &str {
        self.title.as_deref().unwrap_or(&self.key)
    }
}

/// What a field takes, with the bounds that kind has and no other: no
/// length on a boolean, no choices on a text field, an "Other" answer only
/// on a select (`types R1`). Each bound and default is left out when
/// unset; a multi-select's default when empty.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FieldKind {
    /// Text, with lengths in characters, as JSON Schema counts them, and a
    /// pattern matched as a search (`form::check`).
    Text {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        format: Option<TextFormat>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        min_length: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_length: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pattern: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        default: Option<String>,
    },
    /// A number, kept as the agent sent it, so it goes back unchanged.
    Number {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        minimum: Option<serde_json::Number>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        maximum: Option<serde_json::Number>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        default: Option<serde_json::Number>,
    },
    Integer {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        minimum: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        maximum: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        default: Option<i64>,
    },
    Boolean {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        default: Option<bool>,
    },
    /// One of the choices, or the "Other" answer typed instead.
    Single {
        choices: Vec<Choice>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        default: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        other: Option<OtherAnswer>,
    },
    /// Any of the choices, and the "Other" answer typed beside them.
    Multi {
        choices: Vec<Choice>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        min_items: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_items: Option<u32>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        default: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        other: Option<OtherAnswer>,
    },
}

/// One choice of a select: the value an answer sends, what the person is
/// shown, and the agent's description and preview of it (Claude's option
/// preview, Markdown text), each left out when unset.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    pub value: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
}

/// A select's "Other" answer (decision 4): text typed in place of a
/// choice, or beside a multi-select's, sent under its own `key` (the
/// custom-answer field the agent marked); its description left out when
/// unset.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OtherAnswer {
    pub key: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// A text field's format, as `form::check` checks it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextFormat {
    Email,
    Uri,
    Date,
    DateTime,
}

/// One value of an answer, by its field's kind: a select's choice and an
/// "Other" answer are text, a multi-select's choices are many. Encoded
/// tagged (`kind`, `value`), so a number and an integer stay apart.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum FormValue {
    Text(String),
    Number(serde_json::Number),
    Integer(i64),
    Boolean(bool),
    Many(Vec<String>),
    /// A secret field's answer (decision 15), recorded with no value: the
    /// value went to the agent and nowhere else.
    Hidden,
}

impl FormValue {
    /// The value as the agent reads it: a plain JSON string, number,
    /// boolean or array of strings; `null` for a hidden one, which holds
    /// nothing to send (the core sends a secret answer before hiding it).
    pub fn to_json(&self) -> serde_json::Value {
        match self {
            Self::Text(text) => serde_json::Value::String(text.clone()),
            Self::Number(number) => serde_json::Value::Number(number.clone()),
            Self::Integer(integer) => serde_json::Value::from(*integer),
            Self::Boolean(boolean) => serde_json::Value::Bool(*boolean),
            Self::Many(values) => {
                serde_json::Value::Array(values.iter().cloned().map(serde_json::Value::String).collect())
            }
            Self::Hidden => serde_json::Value::Null,
        }
    }
}

/// How a question ended. Only an answer carries values, every one sent in
/// full, by key, but a secret field's, which is hidden (decision 15);
/// nothing but the outcome says a question was skipped,
/// cancelled (the turn's cancel, the cap, a trim, the agent's end or a
/// fault) or withdrawn by the agent (`$/cancel_request`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum QuestionOutcome {
    Answered { values: BTreeMap<String, FormValue> },
    Skipped,
    Cancelled,
    Withdrawn,
}

/// The session's one queue slot (design decision 10).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "slot", rename_all = "snake_case")]
pub enum Slot {
    #[default]
    Empty,
    /// Queued: sent when the running turn ends with `end_turn`, with its
    /// attachments (OpenSpec change `agents-prompt-context`; left out when
    /// there are none).
    Waiting {
        text: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        attachments: Vec<Attachment>,
    },
    /// Not sent, and not sent on its own: the user sends it again or
    /// discards it.
    Held {
        text: String,
        reason: HoldReason,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        attachments: Vec<Attachment>,
    },
    /// Being sent before the running turn ends, as a client asked, `how`
    /// saying by what (OpenSpec change `agents-prompt-ghost-text-send-now`,
    /// decision 4, amending protocol 4 in place). The slot is taken until
    /// it is settled: a further prompt is refused.
    Sending {
        text: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        attachments: Vec<Attachment>,
        how: SendingHow,
    },
}

/// How a prompt in the slot is being sent (`agents-prompt-ghost-text-send-now`,
/// decision 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SendingHow {
    /// Given to the agent for the turn it runs; the agent hasn't said
    /// whether it took it.
    Steering,
    /// The running turn is being stopped, and its end sends the prompt.
    Stopping,
}

impl Slot {
    /// A waiting prompt with no attachments.
    pub fn waiting(text: impl Into<String>) -> Self {
        Self::Waiting {
            text: text.into(),
            attachments: Vec::new(),
        }
    }

    /// A held prompt with no attachments.
    pub fn held(text: impl Into<String>, reason: HoldReason) -> Self {
        Self::Held {
            text: text.into(),
            reason,
            attachments: Vec::new(),
        }
    }

    /// A prompt being sent with no attachments.
    pub fn sending(text: impl Into<String>, how: SendingHow) -> Self {
        Self::Sending {
            text: text.into(),
            attachments: Vec::new(),
            how,
        }
    }

    /// The attachments of the prompt it holds; none when empty.
    pub fn attachments(&self) -> &[Attachment] {
        match self {
            Self::Empty => &[],
            Self::Waiting { attachments, .. } | Self::Held { attachments, .. } | Self::Sending { attachments, .. } => {
                attachments
            }
        }
    }
}

/// Why a prompt in the slot is held.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "hold", rename_all = "snake_case")]
pub enum HoldReason {
    /// The user cancelled the turn it waited for.
    Cancelled,
    /// The agent answered the turn's prompt with an error.
    Failed,
    /// The turn ended with a stop reason other than `end_turn` and
    /// `cancelled`.
    Stopped { stop: StopReason },
    /// The agent asked for a login.
    LoginRequired,
    /// The agent stopped being ready: ACP handling failed, or it exited.
    AgentStopped,
    /// A restart lost the end of the turn it waited for.
    OutputLost,
    /// It was given to the agent for its running turn, and the agent's
    /// answer couldn't be read or never comes (the agent stopped, or a
    /// restart lost it), so the agent may have it (OpenSpec change
    /// `agents-prompt-ghost-text-send-now`, decision 4, amending protocol 4
    /// in place).
    Unconfirmed,
}

/// Where the session's turn is.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "turn", rename_all = "snake_case")]
pub enum TurnState {
    /// No turn has run yet.
    #[default]
    Idle,
    Working,
    /// Waiting on a person: a permission request or a question.
    Blocked,
    /// A cancel was sent; the agent hasn't answered the prompt yet.
    Cancelling,
    Ended {
        stop: StopReason,
    },
    /// The agent answered the prompt with an error, or the turn was lost.
    /// `limit` is set when the agent refused the prompt at a usage limit
    /// (ACP's quota-exceeded error; OpenSpec change `agents-quota-status`,
    /// decision 5), left out otherwise, so every other failed turn encodes
    /// as before; `message` is then the agent's words.
    Failed {
        message: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        limit: Option<LimitHit>,
    },
}

impl TurnState {
    /// A failed turn with `message` and no limit named.
    pub fn failed(message: impl Into<String>) -> TurnState {
        TurnState::Failed { message: message.into(), limit: None }
    }
}

/// The limit a refused turn names (ACP's `QuotaExceededErrorData`), each
/// part absent when the agent didn't name it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LimitHit {
    /// The pool's id, as in the agent's quota.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pool: Option<String>,
    /// The meter's id within that pool.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meter: Option<String>,
    /// When the limit resets, in epoch seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<u64>,
}

/// The agent working on its own, with no prompt of Brindle's out (OpenSpec
/// change `agents-form-elicitation`, design decision 14): Codex's turn after
/// a late answer to its question, bounded by its thread status. Kept apart
/// from [`TurnState`], which is what Brindle's prompt is doing, so a turn
/// no one answers takes no stop reason. `Stopping` replaces `Running`, so
/// a stop has a turn to stop.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentTurn {
    #[default]
    Idle,
    Running,
    /// A stop was sent; the agent hasn't reported itself idle yet.
    Stopping,
}

impl AgentTurn {
    pub(crate) fn is_idle(&self) -> bool {
        matches!(self, Self::Idle)
    }
}

/// Why a turn ended, as the agent said; a reason Brindle doesn't know keeps
/// its name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "reason", rename_all = "snake_case")]
pub enum StopReason {
    EndTurn,
    MaxTokens,
    MaxTurnRequests,
    Refusal,
    Cancelled,
    Other { name: String },
}

/// Where the agent is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "agent", rename_all = "snake_case")]
pub enum AgentState {
    /// Started; `initialize` and `session/new` not answered yet. `stage`
    /// says which part of the start runs (OpenSpec change
    /// `agents-fast-start`, decision 3); launching encodes as
    /// `{"agent":"starting"}`, as before stages existed.
    Starting {
        #[serde(default, skip_serializing_if = "StartStage::is_launching")]
        stage: StartStage,
    },
    /// Takes prompts. The name and version are what the agent gave.
    /// `steering` says it takes a message into its running turn (OpenSpec
    /// change `agents-prompt-ghost-text-send-now`, decision 8); left out
    /// when it doesn't.
    Ready {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        version: Option<String>,
        #[serde(default, skip_serializing_if = "is_false")]
        steering: bool,
    },
    /// The agent needs a login: its message, and the login methods it
    /// advertised in `initialize`, in its order (none encodes as before
    /// methods existed).
    LoginRequired {
        message: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        methods: Vec<LoginMethod>,
    },
    /// A login the server runs for a client (ACP's `authenticate`) is out:
    /// the method's id and name, so a client attaching mid-login can say
    /// what runs.
    LoggingIn { method: String, name: String },
    /// The agent can't be used: it speaks another ACP version, or handling
    /// its messages failed.
    Failed { message: String },
    /// The agent's process ended. `code` is `None` when a signal ended it;
    /// `stderr` is the end of its standard error.
    Exited {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        code: Option<i32>,
        #[serde(default)]
        stderr: String,
    },
    /// The agent was lost with the holder that ran it, so neither its exit
    /// status nor its standard error is known; `message` says so.
    Lost { message: String },
    /// Initialized, with no conversation yet: the session waits for a
    /// client to choose one to continue, or a new one (OpenSpec change
    /// `agents-session-list`, decision 1). `message` is the agent's refusal
    /// of the last choice, when it refused one (flag 5); none encodes as
    /// `{"agent":"choosing"}`.
    Choosing {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        message: Option<String>,
    },
}

impl Default for AgentState {
    fn default() -> Self {
        AgentState::starting()
    }
}

impl AgentState {
    /// The agent's process is starting: the first stage of a start.
    pub fn starting() -> Self {
        AgentState::Starting { stage: StartStage::Launching }
    }

    /// The agent is in `stage` of its start.
    pub fn starting_in(stage: StartStage) -> Self {
        AgentState::Starting { stage }
    }
}

/// Which part of its start an agent is in (OpenSpec change
/// `agents-fast-start`, decision 3): its process starting, a conversation
/// being opened or continued, or the starting values being set.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StartStage {
    /// The process is starting and has not answered `initialize`.
    #[default]
    Launching,
    /// `session/new` is out.
    Opening,
    /// `session/resume` or `session/load` is out.
    Continuing,
    /// The starting or kept option values are being set.
    Applying,
}

impl StartStage {
    /// Whether this is the stage that encodes as nothing (`serde`'s
    /// `skip_serializing_if` wants a function).
    pub fn is_launching(&self) -> bool {
        matches!(self, StartStage::Launching)
    }
}

/// A login method an agent advertised (OpenSpec change `agents-login`,
/// design decision 2). On the wire it is `{id, name, description?, kind,
/// args?, env?}`; only a [`LoginKind::Terminal`] method has `args` and `env`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoginMethod {
    /// The agent's id for it, which a login names.
    pub id: String,
    /// What the user is shown.
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(flatten)]
    pub kind: LoginKind,
}

/// How a login method runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LoginKind {
    /// The agent logs in itself when asked (ACP's `authenticate`), which
    /// the server sends on a client's request.
    Agent,
    /// The client runs the agent's own program with `args` appended and
    /// `env` laid over its environment, and restarts the agent once it
    /// exits with status 0.
    Terminal {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        args: Vec<String>,
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        env: BTreeMap<String, String>,
    },
}

/// The agent's ACP session (its conversation), once the agent gave one:
/// its id, the absolute directory it works in, and how it can be taken up
/// again after the agent ends (OpenSpec change `agents-session-recovery`,
/// design decision 3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Conversation {
    /// The `sessionId` the agent gave.
    pub id: String,
    pub cwd: String,
    pub continuation: Continuation,
    /// The conversation's title, once the agent gave one (ACP's
    /// `session_info_update`; OpenSpec change `agents-session-title`).
    /// Never empty: no title is `None`. Left out when unset, so an
    /// untitled conversation encodes as before titles existed (protocol 4,
    /// amended in place while unreleased).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// How full its context window is, as the agent last said (ACP's
    /// `usage_update`; OpenSpec change `agents-session-info`, decision 1).
    /// `None` until the agent says; left out when unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<ContextUsage>,
    /// Whether the agent takes a title from Brindle (`initialize`'s
    /// `sessionCapabilities.title`, ACP's `session/set_title`; decision
    /// 8). Left out when false.
    #[serde(default, skip_serializing_if = "is_false")]
    pub retitle: bool,
    /// Whether the agent forks conversations (`initialize`'s
    /// `sessionCapabilities.fork`, ACP's `session/fork`; OpenSpec change
    /// `agents-air-session-management`, decision 2). Left out when false.
    #[serde(default, skip_serializing_if = "is_false")]
    pub fork: bool,
    /// Everything else the agent said of the session in its
    /// `session_info_update`s and `usage_update`s (OpenSpec change
    /// `agents-session-info`, decision 14). Left out when empty. Boxed, so
    /// a conversation stays small beside the states that carry one.
    #[serde(default, skip_serializing_if = "SessionDetails::is_empty")]
    pub details: Box<SessionDetails>,
}

/// What a conversation's agent said of it beyond its title and usage, each
/// field kept until the agent says it again (an update without it keeps
/// it). A known field is typed; every other key, the update's `_meta`
/// included, is kept as the agent sent it, merged (`agents-session-info`,
/// decision 14). The producer keeps each map within its bound and counts
/// what didn't fit in `omitted`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionDetails {
    /// `session_info_update`'s `updatedAt`, as sent (ISO 8601).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    /// `usage_update`'s `cost`: the session's cumulative cost.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost: Option<Cost>,
    /// `session_info_update`'s other keys, merged: a key the agent sends
    /// again replaces its value, except `_meta`, whose keys (each agent's
    /// namespace, such as `codex`) each replace their own.
    #[serde(default, skip_serializing_if = "serde_json::Map::is_empty")]
    pub info: serde_json::Map<String, serde_json::Value>,
    /// `usage_update`'s other keys, merged as `info`'s are.
    #[serde(default, skip_serializing_if = "serde_json::Map::is_empty")]
    pub usage: serde_json::Map<String, serde_json::Value>,
    /// What the server read of the session from the agent's own files
    /// beside it, by source (`codex`: `{"rate_limits": …, "timestamp": …}`
    /// from Codex's rollout), each source's entry replaced whole as read
    /// (`agents-usage-codex`, decision 6). Never what the agent said.
    #[serde(default, skip_serializing_if = "serde_json::Map::is_empty")]
    pub files: serde_json::Map<String, serde_json::Value>,
    /// How many keys the producer left out of `info`, `usage` and `files`, because
    /// they would have taken a map past its bound. Left out when 0.
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    pub omitted: u64,
    /// The agent's account limits, as its agent process last stated them
    /// over ACP's quota channel (OpenSpec change `agents-quota-status`,
    /// decision 3). Filled only by the server, never from a
    /// `session_info_update` key; left out when `None`, so a conversation
    /// without it encodes as before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quota: Option<QuotaSnapshot>,
    /// How the agent process's login is paid for, as it last reported it
    /// (OpenSpec change `agents-billing-plan`, decision 1): its kind, plan
    /// and label, never the account behind it. Filled only by the server,
    /// as `quota` is; left out when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub login: Option<Login>,
    /// The conversation's total cost as its host's usage ledger counts it,
    /// by how it was paid for and currency (decision 6): every agent
    /// process of the conversation, where `cost` is the current one's own
    /// figure. Left out when empty: no cost, or a host with no ledger.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spent: Vec<SpentCost>,
}

impl SessionDetails {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// A session's cumulative cost, as its agent last said: `amount` in
/// `currency`, an ISO 4217 code such as `USD` (ACP's `Cost`). The amount is
/// the JSON number the agent sent, kept exact.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cost {
    pub amount: serde_json::Number,
    pub currency: String,
}

/// How full a conversation's context window is, in tokens: `used` of
/// `size`. A `size` of 0 is the agent's, kept as sent (the zone then shows
/// no share).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextUsage {
    pub used: u64,
    pub size: u64,
}

/// Which of ACP's `session/resume` and `session/load` the agent offered in
/// `initialize`: one closed value, so "offers load" and "offers resume"
/// can't disagree (`types R1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Continuation {
    ResumeAndLoad,
    Resume,
    Load,
    Neither,
}

impl Continuation {
    /// From `initialize`'s `agentCapabilities.loadSession` and whether it
    /// gave `sessionCapabilities.resume`.
    pub fn from_offers(load: bool, resume: bool) -> Self {
        match (load, resume) {
            (true, true) => Self::ResumeAndLoad,
            (false, true) => Self::Resume,
            (true, false) => Self::Load,
            (false, false) => Self::Neither,
        }
    }

    pub fn offers_load(self) -> bool {
        match self {
            Self::ResumeAndLoad | Self::Load => true,
            Self::Resume | Self::Neither => false,
        }
    }

    pub fn offers_resume(self) -> bool {
        match self {
            Self::ResumeAndLoad | Self::Resume => true,
            Self::Load | Self::Neither => false,
        }
    }

    /// Whether a conversation can be taken up again at all.
    pub fn continuable(self) -> bool {
        match self {
            Self::ResumeAndLoad | Self::Resume | Self::Load => true,
            Self::Neither => false,
        }
    }
}

/// The most commands [`Event::Commands`] carries (OpenSpec change
/// `agents-commands`, design decision 2); the reducer keeps the first ones.
pub const MAX_COMMANDS: usize = 256;

/// The most options [`Event::Options`] carries.
pub const MAX_OPTIONS: usize = 32;

/// The most choices one option's [`OptionControl::Select`] holds.
pub const MAX_CHOICES: usize = 256;

/// The most one list of commands or options takes, the sum of its pages'
/// encodings (OpenSpec change `agents-bounds-no-silent-loss`, decision 6):
/// what a checkpoint pays for each list.
pub const LIST_LIMIT: usize = 512 * 1024;

/// The most pages one list goes out in.
pub const MAX_LIST_PAGES: usize = 16;

/// Where a page of [`Event::Commands`] or [`Event::Options`] stands in a
/// list sent in several (OpenSpec change `agents-bounds-no-silent-loss`,
/// decision 5): its place from 0, and how many pages the list has, at
/// least 1 and at most [`MAX_LIST_PAGES`]. A whole list in one event is
/// `{ index: 0, count: 1 }`, which its encoding leaves out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListPage {
    pub index: u16,
    pub count: u16,
}

impl ListPage {
    /// A list of one page.
    pub const WHOLE: Self = Self { index: 0, count: 1 };

    /// Whether this is a list of one page.
    pub fn is_whole(&self) -> bool {
        *self == Self::WHOLE
    }

    /// Whether this is the list's last page.
    pub fn is_last(&self) -> bool {
        self.index.saturating_add(1) == self.count
    }
}

impl Default for ListPage {
    fn default() -> Self {
        Self::WHOLE
    }
}

/// The rest of the choices of a select option that began on the page
/// before, whose id is `option` (decision 5): they follow the choices it
/// already holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MoreChoices {
    pub option: String,
    pub choices: Vec<OptionChoice>,
}

/// A slash command the agent offers (ACP's `available_commands_update`):
/// typed as `/NAME` at the start of a prompt, and sent as one. `hint` says
/// what to type after it, when the command takes input.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlashCommand {
    pub name: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    /// Set when the command runs one of the agent's skills (AIR's command
    /// `kind`; OpenSpec change `agents-air-extensions`, decision 9); left
    /// out when unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skill: Option<SkillMark>,
    /// Set when the command stands for setting one of the session's
    /// options (AIR's `commandAction` of kind `setConfigOption`; OpenSpec
    /// change `agents-air-codex`, decision 5); left out when unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sets: Option<SetsOption>,
    /// Set when the command is the start of a prompt (AIR's
    /// `commandAction` of kind `prefixPrompt`, Codex's `/goal`; OpenSpec
    /// change `agents-air-background-work`, decision 12); left out when
    /// unset.
    #[serde(default, skip_serializing_if = "crate::event::is_false")]
    pub prefix: bool,
}

/// The option a slash command sets: the option's id, the choice it sets,
/// and the choice that turns it back when the option already holds
/// `value`, when the agent gave one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetsOption {
    pub option: String,
    pub value: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reset: Option<String>,
}

/// A slash command that is a skill, and the file the skill is kept in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillMark {
    pub path: String,
}

/// One of the session's options as the agent offers it (OpenSpec change
/// `agents-commands`, design decision 1): the mode, the model, a thinking
/// level or one of the agent's own. `id` is what a set names; ids are
/// unique within the list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionOption {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub category: OptionCategory,
    pub kind: OptionControl,
    /// Which choice stands for the agent's default and what it resolves
    /// to, when the agent says (OpenSpec change `agents-ui-reference-gaps`,
    /// decision 7); left out when unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<OptionDefault>,
    /// The choice the agent recommends (a choice's value), when it names
    /// one of the option's choices (AIR's `recommendedValue`; OpenSpec
    /// change `agents-air-extensions`, decision 4); left out when unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recommended: Option<String>,
}

/// A select option's `choice` that stands for the agent's default, which
/// is `resolves_to` (a choice's value).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OptionDefault {
    pub choice: String,
    pub resolves_to: String,
}

/// What an option is about; a category Brindle doesn't know keeps its name,
/// as [`StopReason::Other`] does.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "category", rename_all = "snake_case")]
pub enum OptionCategory {
    Mode,
    Model,
    ModelConfig,
    ThoughtLevel,
    Other { name: String },
}

/// How an option is set: one of a list of choices, or on and off. A
/// `Select`'s `current` may name no choice (an agent does that while a list
/// loads); it is kept as sent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "control", rename_all = "snake_case")]
pub enum OptionControl {
    Select {
        current: String,
        choices: Vec<OptionChoice>,
    },
    Toggle {
        on: bool,
    },
}

/// One choice of a [`OptionControl::Select`]: `value` is what a set sends,
/// `name` what the user is shown, `group` the name of the group the agent
/// put it in, if any.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OptionChoice {
    pub value: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// The efforts a model choice runs at (AIR's `reasoningEfforts`;
    /// OpenSpec change `agents-air-extensions`, decision 4); left out when
    /// unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub efforts: Option<ChoiceEfforts>,
    /// What kind of mode a mode choice is (AIR's mode `kind`; decision 9);
    /// left out when unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<ModeKind>,
}

/// A model choice's efforts: their values, at most [`MAX_CHOICES`], and the
/// one the agent recommends, which is one of them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChoiceEfforts {
    pub values: Vec<String>,
    pub recommended: String,
}

/// What a mode lets the agent do (AIR's mode `kind`): ask as usual, plan
/// only, review its own actions, or act without asking.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModeKind {
    Standard,
    Plan,
    AutoReview,
    FullAccess,
}

/// How many bytes of plans a session holds at most, counted as their
/// [`Event::Plan`]s encode, its dismissed plans' records included (OpenSpec
/// change `agents-plans`, design decision 3). The number of plans isn't
/// limited; a plan that would pass this isn't kept.
pub const PLANS_LIMIT: usize = 4 * 1024 * 1024;

/// The most items a checklist plan keeps; later ones are counted in
/// [`PlanBody::Items`]' `omitted`.
pub const MAX_PLAN_ITEMS: usize = 256;

/// The most bytes of one plan item's text.
pub const PLAN_ITEM_TEXT: usize = 1024;

/// The most bytes of a Markdown plan's text; its end is dropped past it,
/// and [`PlanBody::Markdown`]' `cut` set.
pub const PLAN_TEXT: usize = 64 * 1024;

/// One of the agent's plans (OpenSpec change `agents-plans`, design
/// decision 1): session state beside the log, not an entry. `id` is the
/// agent's plan id, or empty for ACP v1's one unnamed plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    pub id: String,
    pub body: PlanBody,
}

/// A plan is a checklist or a text, never both.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PlanBody {
    /// The items in the agent's order; `omitted` counts those past
    /// [`MAX_PLAN_ITEMS`] that weren't kept.
    Items {
        items: Vec<PlanItem>,
        #[serde(default, skip_serializing_if = "is_zero_u32")]
        omitted: u32,
    },
    /// The plan as Markdown, and the file it is kept in when the agent said;
    /// `cut` when its end was dropped past [`PLAN_TEXT`].
    Markdown {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        path: Option<String>,
        #[serde(default, skip_serializing_if = "is_false")]
        cut: bool,
    },
}

/// One step of a checklist plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanItem {
    pub text: String,
    pub status: ItemStatus,
    pub priority: Priority,
}

/// Where a plan item is; a status Brindle doesn't know keeps its name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum ItemStatus {
    Pending,
    InProgress,
    Completed,
    Cancelled,
    Other { name: String },
}

/// How much a plan item matters; a priority Brindle doesn't know keeps its
/// name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "priority", rename_all = "snake_case")]
pub enum Priority {
    High,
    Medium,
    Low,
    Other { name: String },
}

/// A transcript event: one change to the log, the slot, the turn or the
/// agent's state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    /// A new entry, with the next id.
    Added {
        id: EntryId,
        entry: Entry,
    },
    /// More text for a user, agent, thought or relayed entry.
    Appended {
        id: EntryId,
        text: String,
    },
    /// A link cited in an agent message, after the text it supports
    /// (OpenSpec change `agents-ui-reference-gaps`, decision 3).
    Cited { id: EntryId, citation: Citation },
    /// A tool call's fields that changed. `locations` replaces the list
    /// whole; `input` and `result` are left out when unchanged, `null` when
    /// cleared.
    ToolChanged {
        id: EntryId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        kind: Option<ToolKind>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        status: Option<ToolStatus>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        locations: Option<Vec<Location>>,
        #[serde(default, skip_serializing_if = "Option::is_none", with = "change")]
        input: Option<Option<String>>,
        #[serde(default, skip_serializing_if = "Option::is_none", with = "change")]
        result: Option<Option<String>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        more: Option<u32>,
        /// The call's hint, when the agent said it again; left out keeps
        /// the entry's (`agents-air-extensions`, decision 9).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hint: Option<ToolHint>,
        /// The call's command was moved to the background
        /// (`agents-air-background-work`, decision 7); left out when false,
        /// which keeps the entry's.
        #[serde(default, skip_serializing_if = "is_false")]
        backgrounded: bool,
    },
    /// A tool call's content from item `from` on is replaced by `items`: a
    /// replaced list is `from: 0`, an appended item `from` the length, and
    /// `from: 0` with no items clears it.
    ToolItems {
        id: EntryId,
        from: u32,
        #[serde(default)]
        items: Vec<ToolItem>,
    },
    /// More text for a tool call's output item, and how its command ended
    /// once it did. The fold keeps the text's longest suffix within
    /// [`ITEM_LIMIT`].
    ToolOutput {
        id: EntryId,
        item: u32,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        exit: Option<Exit>,
    },
    /// A permission request's outcome.
    Answered {
        id: EntryId,
        outcome: PermissionOutcome,
    },
    /// A question's outcome (OpenSpec change `agents-form-elicitation`).
    /// Only ever live: a replay and a page send a question with its
    /// outcome in its `Added`.
    Replied {
        id: EntryId,
        outcome: QuestionOutcome,
    },
    /// The whole queue slot, set as given.
    Queue {
        slot: Slot,
    },
    Turn {
        state: TurnState,
    },
    /// The agent's own turn (`agents-form-elicitation`, decision 14). A
    /// replay and a page send it only when it isn't idle.
    AgentTurn {
        state: AgentTurn,
    },
    Agent {
        state: AgentState,
    },
    /// The agent's conversation: sent when the agent gives or takes up an
    /// ACP session, before its `Ready`, and again when the agent retitles
    /// it. It stays through the agent's later states, and a later one
    /// replaces it.
    Conversation {
        conversation: Conversation,
    },
    /// The entries up to and including `through` were dropped; `dropped`
    /// counts them, or in a replay every entry dropped so far.
    Trimmed {
        through: EntryId,
        dropped: u64,
    },
    /// The entries up to and including `through` belonged to a
    /// conversation that was cleared (OpenSpec change `agents-clear-rename`,
    /// decision 2): they go, and so do the trimmed count, the plans, the
    /// queue slot, the predicted prompt and the turn's state (back to
    /// idle, the agent's own turn's too). The conversation, commands and options are left to the
    /// events that follow. A replay of a cleared log starts with it, so a
    /// fresh copy numbers the next entry as the log does. `listed`: the
    /// agent lists its conversations, so the one cleared is among them;
    /// left out when false, and false in a replay's.
    Cleared {
        through: EntryId,
        #[serde(default, skip_serializing_if = "is_false")]
        listed: bool,
    },
    /// The user entry `id`'s point is now `point`, or it has none (OpenSpec
    /// change `agents-air-session-management`, decision 3; `point` left out
    /// when there is none). Only ever live: a replay and a page carry the
    /// point in the entry's `Added`. The fold refuses it for an entry that
    /// isn't a user message.
    Pointed {
        id: EntryId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        point: Option<Point>,
    },
    /// The agent rewound the conversation to before entry `from` (decision
    /// 4): `from` and every later entry go, with their points, and the
    /// next entry takes `from`'s id. The conversation, options, commands,
    /// plans and usage stay; the predicted prompt goes, since it followed
    /// what was cut. Only ever live: a replay of the cut log needs no
    /// mark, since its next id follows its last entry.
    Rewound { from: EntryId },
    /// Only in a page ([`Transcript::page`]), after any `Trimmed` and
    /// before the first `Added`, never live: the entries from `from` on
    /// follow, and `earlier` kept entries before `from` exist on the server
    /// and can be fetched (OpenSpec change `agents-log-paging`, design
    /// decision 3). `Trimmed` still means gone.
    Window {
        from: EntryId,
        earlier: u64,
    },
    /// The agent's slash commands, the whole list, replacing the last
    /// (OpenSpec change `agents-commands`); an empty list clears them. A
    /// list that doesn't fit one event goes out in pages
    /// ([`crate::command_pages`]; OpenSpec change
    /// `agents-bounds-no-silent-loss`, decision 5), each saying its place
    /// in `page`, which is left out for a list of one page; the fold takes
    /// the list once its last page arrives.
    Commands {
        commands: Vec<SlashCommand>,
        #[serde(default, skip_serializing_if = "ListPage::is_whole")]
        page: ListPage,
    },
    /// The session's options, the whole list, replacing the last; an empty
    /// list clears them. Paged as [`Event::Commands`] is
    /// ([`crate::option_pages`]); `more` carries the rest of the choices
    /// of the previous page's last option, left out when the page starts
    /// with whole options.
    Options {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        more: Option<MoreChoices>,
        options: Vec<SessionOption>,
        #[serde(default, skip_serializing_if = "ListPage::is_whole")]
        page: ListPage,
    },
    /// The plan with this id, whole: added after the others, or replacing
    /// the one held in its place (OpenSpec change `agents-plans`).
    Plan { plan: Plan },
    /// More text at the end of the Markdown plan with this id (AIR's plan
    /// content delta; OpenSpec change `agents-air-codex`, decision 6), and
    /// with `cut` the plan's end dropped past [`PLAN_TEXT`] from here on;
    /// `cut` left out when false. Only ever live: a replay and a page send
    /// plans whole. The fold refuses it for a plan it doesn't hold or a
    /// checklist.
    PlanAppended {
        id: String,
        text: String,
        #[serde(default, skip_serializing_if = "is_false")]
        cut: bool,
    },
    /// The plan with this id is gone; nothing when none has it.
    PlanRemoved { id: String },
    /// A later revision of a failure entry's record, which replaces it in
    /// place (OpenSpec change `agents-air-extensions`, decision 7). The fold
    /// refuses it for an entry that isn't a failure, and for a revision not
    /// above the entry's.
    Revised { id: EntryId, failure: Failure },
    /// A compaction entry's status, facts and error as they now are, each
    /// replacing the last (`agents-air-extensions`, decision 11), and with
    /// `clear_summary` its summary emptied before the `Appended`s that
    /// replace it. The facts and error are left out when unset,
    /// `clear_summary` when false.
    Compacted {
        id: EntryId,
        status: CompactionStatus,
        #[serde(default, skip_serializing_if = "CompactionFacts::is_empty")]
        facts: CompactionFacts,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
        #[serde(default, skip_serializing_if = "is_false")]
        clear_summary: bool,
    },
    /// The session's predicted next prompt (`agents-air-extensions`,
    /// decision 8); left out, there is none.
    Suggested {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
    },
    /// The subagent with this thread, whole: added after the others, or
    /// replacing the one held with its thread (OpenSpec change
    /// `agents-air-background-work`, decision 4).
    Child { child: Child },
    /// The background task with this id, whole: added after the others, or
    /// replacing the one held with its id (decision 7).
    Task { task: BackgroundTask },
    /// A subagent's permission request that waits on a person, told to the
    /// main conversation (OpenSpec change `agents-breadcrumb-menus`,
    /// decision 4): added after the others, or replacing the one held with
    /// its thread and entry, as when its tool call changed. Only the core
    /// makes one, for a client: its own log holds none, so no checkpoint
    /// does. The fold refuses one whose `request` isn't a permission no one
    /// has answered, or whose `call` isn't a tool call.
    Asked(Box<Ask>),
    /// The request `entry` of `thread`'s log no longer waits: answered,
    /// cancelled or trimmed. Nothing when the copy holds no such ask, since
    /// one may be settled before anyone was told of it.
    AskSettled { thread: ThreadId, entry: EntryId },
    /// The entry `id` is now `entry`, a cut of what it was
    /// ([`Entry::cut_to`]; decision 5): a subagent's log keeps its newest
    /// entry, cut when it alone is too large. Only ever live: a replay and
    /// a page send the entry as it is. The fold refuses an entry of another
    /// kind, and one that would answer a request
    /// ([`Entry::is_cut_of`]).
    Cut { id: EntryId, entry: Entry },
    /// The files of sent-files entry `id` were looked at (OpenSpec change
    /// `agents-mcp-server`, decision 9). Only ever live: a replay and a page
    /// send the entry as it is. The fold refuses it for another kind of
    /// entry, for one whose files were looked at already, and for other
    /// files than the entry's.
    SentLooked { id: EntryId, files: Vec<SentFile> },
    /// The background task with this id is gone; nothing when none has it.
    TaskRemoved { id: String },
    /// The agent's goal (decision 12); left out, there is none.
    Goal {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        goal: Option<Goal>,
    },
    /// Whether Remote Control is on, as the agent last said (OpenSpec
    /// change `agents-remote-control`, decision 2); left out, nothing is
    /// known.
    RemoteControl {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        state: Option<RemoteControl>,
    },
    /// What a client shows of the session's permission rules (OpenSpec
    /// change `agents-permission-rules`, decision 8); left out, it has none.
    Rules {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        state: Option<RulesState>,
    },
}

impl Event {
    /// The event as the JSON object client protocol 4 carries.
    pub fn to_value(&self) -> serde_json::Value {
        serde_json::to_value(self).unwrap_or_default()
    }

    /// How many bytes the event encodes to, as [`MAX_EVENT`] counts it:
    /// serde_json's encoding counted as it is written, with nothing
    /// allocated.
    pub fn encoded_len(&self) -> usize {
        counted(self)
    }

    /// A list of commands as one event, with no `page`: what a list that
    /// fits one page is, and what a test writes.
    pub fn commands(commands: Vec<SlashCommand>) -> Self {
        Self::Commands {
            commands,
            page: ListPage::WHOLE,
        }
    }

    /// A list of options as one event, as [`Event::commands`].
    pub fn options(options: Vec<SessionOption>) -> Self {
        Self::Options {
            more: None,
            options,
            page: ListPage::WHOLE,
        }
    }

    /// The event's kind, as its encoding's `event` names it.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Added { .. } => "added",
            Self::Appended { .. } => "appended",
            Self::Cited { .. } => "cited",
            Self::ToolChanged { .. } => "tool_changed",
            Self::ToolItems { .. } => "tool_items",
            Self::ToolOutput { .. } => "tool_output",
            Self::Answered { .. } => "answered",
            Self::Replied { .. } => "replied",
            Self::Queue { .. } => "queue",
            Self::Turn { .. } => "turn",
            Self::AgentTurn { .. } => "agent_turn",
            Self::Agent { .. } => "agent",
            Self::Conversation { .. } => "conversation",
            Self::Trimmed { .. } => "trimmed",
            Self::Cleared { .. } => "cleared",
            Self::Pointed { .. } => "pointed",
            Self::Rewound { .. } => "rewound",
            Self::Window { .. } => "window",
            Self::Commands { .. } => "commands",
            Self::Options { .. } => "options",
            Self::Plan { .. } => "plan",
            Self::PlanAppended { .. } => "plan_appended",
            Self::PlanRemoved { .. } => "plan_removed",
            Self::Revised { .. } => "revised",
            Self::Compacted { .. } => "compacted",
            Self::Suggested { .. } => "suggested",
            Self::Child { .. } => "child",
            Self::Asked(_) => "asked",
            Self::AskSettled { .. } => "ask_settled",
            Self::Cut { .. } => "cut",
            Self::SentLooked { .. } => "sent_looked",
            Self::Task { .. } => "task",
            Self::TaskRemoved { .. } => "task_removed",
            Self::Goal { .. } => "goal",
            Self::RemoteControl { .. } => "remote_control",
            Self::Rules { .. } => "rules",
        }
    }

    /// Reads an event a peer sent. Fields it doesn't know are ignored; a
    /// value that isn't an object, an unknown kind, an unknown value of one
    /// of the event's enums or a missing field is a [`DecodeError`].
    pub fn from_value(value: &serde_json::Value) -> Result<Self, DecodeError> {
        if !value.is_object() {
            return Err(DecodeError(format!(
                "a transcript event is a JSON object, not {}",
                json_kind(value)
            )));
        }
        Self::deserialize(value)
            .map_err(|error| DecodeError(format!("bad transcript event: {error}")))
    }
}

fn json_kind(value: &serde_json::Value) -> &'static str {
    match value {
        serde_json::Value::Null => "null",
        serde_json::Value::Bool(_) => "a boolean",
        serde_json::Value::Number(_) => "a number",
        serde_json::Value::String(_) => "a string",
        serde_json::Value::Array(_) => "an array",
        serde_json::Value::Object(_) => "an object",
    }
}

/// An event [`Event::from_value`] couldn't read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodeError(String);

impl DecodeError {
    pub(crate) fn new(message: String) -> DecodeError {
        DecodeError(message)
    }
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for DecodeError {}

/// `text` with every control character but `\n`, `\t` and a `\r` before
/// `\n` (or at the end, where a chunk may have cut a `\r\n`) replaced by
/// U+FFFD (`agents-acp` decision 8). The core stores a prompt cleaned so,
/// and a client compares a prompt it sent with the log by the same rule
/// (OpenSpec change `agents-client-state-fixes`, decision 5).
pub fn clean(text: &str) -> String {
    let mut cleaned = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        cleaned.push(if stays(c, chars.peek()) { c } else { '\u{FFFD}' });
    }
    cleaned
}

/// Whether [`clean`] leaves `c`, which `next` follows, as it is.
fn stays(c: char, next: Option<&char>) -> bool {
    match c {
        '\n' | '\t' => true,
        '\r' => next.is_none_or(|next| *next == '\n'),
        other => !other.is_control(),
    }
}

/// An attachment's place that is past its prompt's text or inside a
/// character (OpenSpec change `agents-prompt-paste-attachment`, decision 6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BadPlace {
    pub at: u64,
}

impl fmt::Display for BadPlace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "an attachment's place {} isn't in the prompt's text", self.at)
    }
}

impl std::error::Error for BadPlace {}

/// Whether `at` is a place in `text`: on a character's boundary, the end
/// included.
pub fn is_place(text: &str, at: u64) -> bool {
    usize::try_from(at).is_ok_and(|at| text.is_char_boundary(at))
}

/// [`clean`] of `text`, with each of `places` (byte offsets into `text`)
/// where it is in the cleaned text, in the order given. A place that isn't
/// one in `text` is refused. The whole text is cleaned at once, so a place
/// between a `\r` and its `\n` changes neither.
pub fn clean_placed(text: &str, places: &[u64]) -> Result<(String, Vec<u64>), BadPlace> {
    if let Some(at) = places.iter().find(|at| !is_place(text, **at)) {
        return Err(BadPlace { at: *at });
    }
    let mut cleaned = String::with_capacity(text.len());
    // One at the end is met by no character.
    let mut moved = vec![None; places.len()];
    let mut chars = text.char_indices().peekable();
    while let Some((from, c)) = chars.next() {
        for (moved, at) in moved.iter_mut().zip(places) {
            if *at == from as u64 {
                *moved = Some(cleaned.len() as u64);
            }
        }
        let next = chars.peek().map(|(_, next)| next);
        cleaned.push(if stays(c, next) { c } else { '\u{FFFD}' });
    }
    let end = cleaned.len() as u64;
    Ok((cleaned, moved.into_iter().map(|at| at.unwrap_or(end)).collect()))
}

/// How many bytes [`clean`] would make of `text`, without building it: a
/// control character it replaces takes U+FFFD's three.
pub fn cleaned_len(text: &str) -> usize {
    let mut len = 0usize;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        len += if stays(c, chars.peek()) { c.len_utf8() } else { '\u{FFFD}'.len_utf8() };
    }
    len
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fuzz::XorShift;
    use crate::harness::*;
    use crate::*;

    /// OpenSpec change `agents-prompt-images`, task 1.1: each type's
    /// signature is recognised, with more bytes after it or none.
    #[test]
    fn each_image_types_signature_is_recognised() {
        let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";
        let jpeg = b"\xff\xd8\xff\xe0\0\x10JFIF\0";
        let webp = b"RIFF\x24\0\0\0WEBPVP8 ";
        assert_eq!(image_type(png), Some(ImageType::Png));
        assert_eq!(image_type(&png[..8]), Some(ImageType::Png));
        assert_eq!(image_type(jpeg), Some(ImageType::Jpeg));
        assert_eq!(image_type(&jpeg[..3]), Some(ImageType::Jpeg));
        assert_eq!(image_type(b"GIF87a\x01\0\x01\0"), Some(ImageType::Gif));
        assert_eq!(image_type(b"GIF89a"), Some(ImageType::Gif));
        assert_eq!(image_type(webp), Some(ImageType::Webp));
        assert_eq!(image_type(&webp[..IMAGE_HEAD]), Some(ImageType::Webp));
    }

    /// Task 1.1: a truncated head and the lookalikes are no type.
    #[test]
    fn truncated_heads_and_lookalikes_are_no_image_type() {
        let refused: [&[u8]; 14] = [
            b"",
            b"\x89PNG\r\n\x1a",
            b"\xff\xd8",
            b"GIF8",
            b"GIF88a",
            b"RIFF\x24\0\0\0WEB",
            b"RIFF\x24\0\0\0WAVEfmt ",
            b"RIFF\x24\0\0\0AVI LIST",
            b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>",
            b"<?xml version=\"1.0\"?><svg/>",
            b"BM\x36\0\0\0\0\0\0\0\x36\0",
            b"II*\0\x08\0\0\0",
            b"MM\0*\0\0\0\x08",
            b"#!/bin/sh\necho hi\n",
        ];
        for head in refused {
            assert_eq!(image_type(head), None, "{head:?}");
        }
    }

    /// Task 1.1: an image attachment round-trips by its type's name, which
    /// is a closed set; it is kept, by id, and counts its bytes as an
    /// image's.
    #[test]
    fn an_image_attachment_round_trips_and_names_its_type() {
        for kind in ImageType::ALL {
            let image = Attachment::Image {
                id: AttachmentId(7),
                name: "shot.png".into(),
                kind,
                bytes: 204_800,
                at: None,
            };
            let event = Event::Added {
                id: EntryId(1),
                entry: Entry::User {
                    text: "what is wrong here?".into(),
                    attachments: vec![image.clone()],
                    point: None,
                    steered: false,
                },
            };
            let value = event.to_value();
            assert_eq!(
                value["entry"]["attachments"][0],
                serde_json::json!({"kind": "image", "id": 7, "name": "shot.png", "type": kind.name(), "bytes": 204_800})
            );
            assert_eq!(Event::from_value(&value), Ok(event.clone()));
            assert_eq!(event.encoded_len(), serde_json::to_vec(&event).map_or(0, |bytes| bytes.len()));
            assert_eq!(ImageType::named(kind.name()), Some(kind));
            assert_eq!((image.kept(), image.image_bytes(), image.name()), (Some(AttachmentId(7)), 204_800, "shot.png"));
        }
        assert_eq!(ImageType::named("tiff"), None);
        assert_eq!(
            ImageType::ALL.map(|kind| (kind.label(), kind.mime())),
            [("PNG", "image/png"), ("JPEG", "image/jpeg"), ("GIF", "image/gif"), ("WebP", "image/webp")]
        );
        let mut unknown = Event::Added {
            id: EntryId(1),
            entry: Entry::User {
                text: "t".into(),
                attachments: vec![Attachment::Image {
                    id: AttachmentId(1),
                    name: "a".into(),
                    kind: ImageType::Png,
                    bytes: 1,
                    at: None,
                }],
                point: None,
                steered: false,
            },
        }
        .to_value();
        unknown["entry"]["attachments"][0]["type"] = "tiff".into();
        assert!(Event::from_value(&unknown).is_err());
        assert_eq!(Attachment::Link { path: "a".into(), name: "a".into(), at: None }.image_bytes(), 0);
    }

    /// OpenSpec change `agents-prompt-paste-attachment`, task 1.3: an
    /// attachment's place round-trips for each kind, is left out when there
    /// is none, and anything but a whole number from 0 is refused.
    #[test]
    fn an_attachments_place_round_trips_and_none_is_left_out() {
        let kinds = [
            Attachment::Link { path: "a.rs".into(), name: "a.rs".into(), at: None },
            Attachment::Text { id: AttachmentId(1), name: "pasted text".into(), bytes: 9, at: None },
            Attachment::Image { id: AttachmentId(2), name: "s.png".into(), kind: ImageType::Png, bytes: 9, at: None },
        ];
        for unplaced in kinds {
            let value = serde_json::to_value(&unplaced).expect("encodes");
            assert!(value.get("at").is_none(), "{value}");
            let placed = unplaced.clone().placed(Some(8));
            let mut value = serde_json::to_value(&placed).expect("encodes");
            assert_eq!(value["at"], 8);
            assert_eq!((placed.at(), unplaced.at()), (Some(8), None));
            assert_eq!(serde_json::from_value::<Attachment>(value.clone()).ok(), Some(placed.clone()));
            assert_eq!(placed.placed(None), unplaced);
            for bad in [serde_json::json!(-1), serde_json::json!("8"), serde_json::json!(1.5)] {
                value["at"] = bad;
                assert!(serde_json::from_value::<Attachment>(value.clone()).is_err(), "{value}");
            }
        }
    }

    /// The same change, decision 6: places move with the text as it is
    /// cleaned, and one that isn't in the text is refused.
    #[test]
    fn places_move_with_the_cleaned_text() {
        let placed = |text, places: &[u64]| clean_placed(text, places);
        // The start, the middle, the end, and two at one place.
        assert_eq!(placed("look at  now", &[0, 8, 12, 8]), Ok(("look at  now".into(), vec![0, 8, 12, 8])));
        assert_eq!(placed("", &[0]), Ok((String::new(), vec![0])));
        assert_eq!(placed("hi", &[]), Ok(("hi".into(), Vec::new())));
        // A control character before a place takes U+FFFD's three bytes.
        assert_eq!(placed("a\u{1}b ", &[4, 1, 2]), Ok(("a\u{fffd}b ".into(), vec![6, 1, 4])));
        // Places around and inside a `\r\n`, which stays; a lone `\r` goes.
        assert_eq!(placed("a\r\nb", &[1, 2, 3]), Ok(("a\r\nb".into(), vec![1, 2, 3])));
        assert_eq!(placed("a\rb", &[1, 2]), Ok(("a\u{fffd}b".into(), vec![1, 4])));
        // Past the end, and inside a character.
        assert_eq!(placed("hi", &[1, 9]), Err(BadPlace { at: 9 }));
        assert_eq!(placed("hi", &[u64::MAX]), Err(BadPlace { at: u64::MAX }));
        assert_eq!(placed("é", &[1]), Err(BadPlace { at: 1 }));
        assert_eq!(BadPlace { at: 9 }.to_string(), "an attachment's place 9 isn't in the prompt's text");
    }

    #[test]
    fn clean_replaces_control_characters_but_line_ends_and_tabs() {
        assert_eq!(clean("a\u{1b}b\u{7}c"), "a\u{fffd}b\u{fffd}c");
        assert_eq!(clean("tab\there\nend"), "tab\there\nend");
        assert_eq!(clean("crlf\r\nlone\rend\r"), "crlf\r\nlone\u{fffd}end\r");
        assert_eq!(clean("\u{0}\u{85}ünï 🦀"), "\u{fffd}\u{fffd}ünï 🦀");
        assert_eq!(clean(""), "");
    }

    #[test]
    fn continuation_follows_what_initialize_offered() {
        let rows = [
            (true, true, Continuation::ResumeAndLoad),
            (false, true, Continuation::Resume),
            (true, false, Continuation::Load),
            (false, false, Continuation::Neither),
        ];
        for (load, resume, continuation) in rows {
            assert_eq!(Continuation::from_offers(load, resume), continuation);
            assert_eq!(continuation.offers_load(), load, "{continuation:?}");
            assert_eq!(continuation.offers_resume(), resume, "{continuation:?}");
            assert_eq!(continuation.continuable(), load || resume, "{continuation:?}");
        }
    }

    #[test]
    fn events_encode_as_tagged_objects() {
        let event = Event::Added {
            id: EntryId(3),
            entry: Entry::tool(
                "call_1".into(),
                "Read".into(),
                ToolKind::SwitchMode,
                ToolStatus::InProgress,
            ),
        };
        assert_eq!(
            event.to_value(),
            serde_json::json!({
                "event": "added",
                "id": 3,
                "entry": {"type": "tool", "call": "call_1", "title": "Read", "kind": "switch_mode", "status": "in_progress"},
            })
        );
        assert_eq!(
            Event::Turn {
                state: ended(StopReason::Other {
                    name: "later".into()
                })
            }
            .to_value(),
            serde_json::json!({"event": "turn", "state": {"turn": "ended", "stop": {"reason": "other", "name": "later"}}})
        );
        // Unset optional fields are left out.
        assert_eq!(
            changed(1, None, None, None).to_value(),
            serde_json::json!({"event": "tool_changed", "id": 1})
        );
    }

    /// OpenSpec change `agents-prompt-ghost-text-send-now`, task 1.1: a
    /// prompt being sent names how, the agent's `steering` is left out when
    /// it has none, so a ready state encodes as before, and a value no
    /// release knows is an error.
    #[test]
    fn a_prompt_being_sent_and_steering_encode_as_named_and_unknown_ones_are_refused() {
        let queue = |slot| Event::Queue { slot }.to_value();
        assert_eq!(
            queue(Slot::sending("next", SendingHow::Steering)),
            serde_json::json!({"event": "queue", "slot": {"slot": "sending", "text": "next", "how": "steering"}})
        );
        assert_eq!(
            queue(Slot::sending("next", SendingHow::Stopping)),
            serde_json::json!({"event": "queue", "slot": {"slot": "sending", "text": "next", "how": "stopping"}})
        );
        assert_eq!(
            queue(Slot::held("next", HoldReason::Unconfirmed)),
            serde_json::json!({"event": "queue", "slot": {"slot": "held", "text": "next", "reason": {"hold": "unconfirmed"}}})
        );
        let ready = |steering| {
            let state = AgentState::Ready { name: Some("a".into()), version: None, steering };
            Event::Agent { state }.to_value()
        };
        assert_eq!(ready(false), serde_json::json!({"event": "agent", "state": {"agent": "ready", "name": "a"}}));
        assert_eq!(
            ready(true),
            serde_json::json!({"event": "agent", "state": {"agent": "ready", "name": "a", "steering": true}})
        );
        for bad in [
            serde_json::json!({"event": "queue", "slot": {"slot": "sending", "text": "next"}}),
            serde_json::json!({"event": "queue", "slot": {"slot": "sending", "text": "next", "how": "later"}}),
            serde_json::json!({"event": "queue", "slot": {"slot": "sending", "text": "next", "how": 3}}),
            serde_json::json!({"event": "queue", "slot": {"slot": "sending", "how": "steering"}}),
            serde_json::json!({"event": "queue", "slot": {"slot": "held", "text": "next", "reason": {"hold": "later"}}}),
            serde_json::json!({"event": "agent", "state": {"agent": "ready", "steering": "yes"}}),
        ] {
            assert!(Event::from_value(&bad).is_err(), "{bad}");
        }
    }

    /// OpenSpec change `agents-prompt-context`, task 1.2: a user entry and
    /// the slots that hold a prompt carry their attachments in order, each
    /// form round-trips, and none encodes as before they existed.
    #[test]
    fn attachments_round_trip_and_none_encode_as_before() {
        let attachments = vec![
            Attachment::Text {
                id: AttachmentId(5),
                name: "cargo test".into(),
                bytes: 3,
                at: None,
            },
            Attachment::Link {
                path: "src/main.rs".into(),
                name: "main.rs".into(),
                at: None,
            },
        ];
        let events = [
            Event::Added {
                id: EntryId(1),
                entry: Entry::User {
                    text: "why?".into(),
                    attachments: attachments.clone(),
                    point: None,
                    steered: false,
                },
            },
            Event::Queue {
                slot: Slot::Waiting {
                    text: "next".into(),
                    attachments: attachments.clone(),
                },
            },
            Event::Queue {
                slot: Slot::Held {
                    text: "next".into(),
                    reason: HoldReason::Failed,
                    attachments: attachments.clone(),
                },
            },
            Event::Queue {
                slot: Slot::Sending {
                    text: "next".into(),
                    attachments: attachments.clone(),
                    how: SendingHow::Steering,
                },
            },
        ];
        for event in &events {
            assert_eq!(Event::from_value(&event.to_value()).as_ref(), Ok(event));
        }
        assert_eq!(
            events[0].to_value()["entry"]["attachments"],
            serde_json::json!([
                {"kind": "text", "id": 5, "name": "cargo test", "bytes": 3},
                {"kind": "link", "path": "src/main.rs", "name": "main.rs"},
            ])
        );
        assert_eq!(
            Event::Added { id: EntryId(1), entry: Entry::user("why?") }.to_value(),
            serde_json::json!({"event": "added", "id": 1, "entry": {"type": "user", "text": "why?"}})
        );
        for slot in [Slot::held("next", HoldReason::Failed), Slot::waiting("next")] {
            assert!(Event::Queue { slot }.to_value()["slot"].get("attachments").is_none());
        }
        // An unknown kind of attachment is refused, as any unknown value.
        let mut unknown = events[0].to_value();
        unknown["entry"]["attachments"][0]["kind"] = "audio".into();
        assert!(Event::from_value(&unknown).is_err());
        assert_eq!(events[0].clone().to_value()["entry"]["type"], "user");
        let Event::Added { entry, .. } = &events[0] else { unreachable!() };
        assert_eq!(entry.attachments(), attachments.as_slice());
        assert_eq!(attachments[0].kept(), Some(AttachmentId(5)));
        assert_eq!(attachments[1].kept(), None);
        assert_eq!(attachments[1].name(), "main.rs");
    }

    #[test]
    fn a_login_demand_without_methods_encodes_as_before_methods_existed() {
        let state = AgentState::LoginRequired {
            message: "run agent login".into(),
            methods: Vec::new(),
        };
        assert_eq!(
            Event::Agent { state }.to_value(),
            serde_json::json!({"event": "agent", "state": {"agent": "login_required", "message": "run agent login"}})
        );
    }

    #[test]
    fn login_methods_encode_flat_with_their_kind_and_only_a_terminals_args_and_env() {
        let state = AgentState::LoginRequired {
            message: "m".into(),
            methods: vec![agent_method("chat-gpt", "ChatGPT"), terminal_method()],
        };
        let value = Event::Agent { state }.to_value();
        assert_eq!(
            value["state"]["methods"],
            serde_json::json!([
                {"id": "chat-gpt", "name": "ChatGPT", "kind": "agent"},
                {"id": "cli-login", "name": "Log in from the terminal", "description": "Paste a code",
                 "kind": "terminal", "args": ["login"], "env": {"LOGIN_MODE": "device"}},
            ])
        );
        // A terminal method with no args and no env leaves both out.
        let bare = LoginMethod {
            kind: LoginKind::Terminal {
                args: Vec::new(),
                env: BTreeMap::new(),
            },
            ..agent_method("t", "T")
        };
        assert_eq!(
            serde_json::to_value(&bare).unwrap(),
            serde_json::json!({"id": "t", "name": "T", "kind": "terminal"})
        );
        // An agent method's stray args and env are not its own: they're
        // ignored, as any unknown field is.
        let stray = serde_json::json!({"event": "agent", "state": {"agent": "login_required", "message": "m",
            "methods": [{"id": "a", "name": "A", "kind": "agent", "args": ["x"], "env": {"K": "v"}}]}});
        assert_eq!(
            Event::from_value(&stray),
            Ok(Event::Agent {
                state: AgentState::LoginRequired {
                    message: "m".into(),
                    methods: vec![agent_method("a", "A")],
                }
            })
        );
    }

    #[test]
    fn a_login_method_without_its_id_name_or_kind_or_of_an_unknown_kind_is_a_decode_error() {
        for method in [
            serde_json::json!({"name": "A", "kind": "agent"}),
            serde_json::json!({"id": "a", "kind": "agent"}),
            serde_json::json!({"id": "a", "name": "A"}),
            serde_json::json!({"id": "a", "name": "A", "kind": "env_var"}),
            serde_json::json!({"id": "a", "name": "A", "kind": "terminal", "args": "login"}),
            serde_json::json!({"id": "a", "name": "A", "kind": "terminal", "env": {"K": 1}}),
        ] {
            let value = serde_json::json!({"event": "agent", "state": {"agent": "login_required", "message": "m", "methods": [method]}});
            assert!(Event::from_value(&value).is_err(), "{value}");
        }
        for state in [
            serde_json::json!({"agent": "logging_in", "method": "a"}),
            serde_json::json!({"agent": "logging_in", "name": "A"}),
        ] {
            let value = serde_json::json!({"event": "agent", "state": state});
            assert!(Event::from_value(&value).is_err(), "{value}");
        }
    }

    #[test]
    fn decoding_refuses_what_isnt_an_event_and_ignores_unknown_fields() {
        for value in [
            serde_json::json!(null),
            serde_json::json!([{"event": "turn", "state": {"turn": "idle"}}]),
            serde_json::json!("turn"),
            serde_json::json!({}),
            serde_json::json!({"event": "teleported"}),
            serde_json::json!({"event": "turn", "state": {"turn": "sleeping"}}),
            serde_json::json!({"event": "turn"}),
            serde_json::json!({"event": "added", "id": -1, "entry": {"type": "user", "text": ""}}),
        ] {
            let error = Event::from_value(&value).unwrap_err();
            assert!(!error.to_string().is_empty(), "{value}");
        }
        assert_eq!(
            Event::from_value(&serde_json::json!({
                "event": "queue",
                "later": [1, {"x": null}],
                "slot": {"slot": "waiting", "text": "next", "later": true},
            })),
            Ok(Event::Queue {
                slot: Slot::waiting("next")
            })
        );
    }

    #[test]
    fn each_tool_content_form_round_trips() {
        let entry = Entry::Tool {
            call: "c1".into(),
            title: "Edit main.rs".into(),
            kind: ToolKind::Edit,
            status: ToolStatus::Completed,
            content: vec![
                text_item("done"),
                ToolItem::Text {
                    text: "cut".into(),
                    cut: true,
                },
                diff_item(),
                ToolItem::Diff(FileChange {
                    op: FileOp::Move { from: "/p/a".into() },
                    path: "/p/b".into(),
                    hunks: Vec::new(),
                    omitted: 3,
                }),
                ToolItem::Diff(FileChange {
                    op: FileOp::Other { name: "chmod".into() },
                    path: "/p/c".into(),
                    hunks: Vec::new(),
                    omitted: 0,
                }),
                ToolItem::Output(Output {
                    command: Some("cargo test".into()),
                    cwd: Some("/p".into()),
                    text: "ok\n".into(),
                    omitted: 12,
                    partial: true,
                    exit: Some(Exit::Code { code: 0 }),
                }),
                ToolItem::Output(Output {
                    exit: Some(Exit::Signal { name: "KILL".into() }),
                    ..Output::default()
                }),
            ],
            more: 2,
            locations: vec![Location {
                path: "/p/main.rs".into(),
                line: Some(10),
            }],
            input: Some("{\"path\":\"/p\"}".into()),
            result: Some("ok".into()),
            hint: None,
            backgrounded: false,
        };
        let events = [
            added(1, entry),
            items(1, 0, vec![diff_item()]),
            output(1, 2, "more\n", Some(Exit::Code { code: 1 })),
            Event::ToolChanged {
                id: EntryId(1),
                title: None,
                kind: None,
                status: None,
                locations: Some(Vec::new()),
                input: Some(None),
                result: Some(Some("r".into())),
                more: Some(0),
                hint: None,
                backgrounded: true,
            },
        ];
        for event in events {
            let value = event.to_value();
            assert_eq!(Event::from_value(&value), Ok(event.clone()), "{value}");
        }
    }

    #[test]
    fn a_diff_line_is_one_string_with_its_sign_first() {
        let value = serde_json::to_value(diff_item()).unwrap();
        assert_eq!(
            value["lines"],
            serde_json::Value::Null,
            "the lines are in the hunks"
        );
        assert_eq!(
            value["hunks"][0]["lines"],
            serde_json::json!([" fn main() {", "-    old();", "+    new();"])
        );
        assert_eq!(value["item"], "diff");
        assert_eq!(value["op"], "modify");
        for bad in ["x", "", "*a"] {
            let event = serde_json::json!({
                "event": "tool_items", "id": 1, "from": 0,
                "items": [{"item": "diff", "op": "add", "path": "/p",
                           "hunks": [{"old_start": 1, "new_start": 1, "lines": [bad]}]}],
            });
            let error = Event::from_value(&event).unwrap_err();
            assert!(error.to_string().contains("diff line"), "{bad:?}: {error}");
        }
        // A sign alone is an empty line.
        let line: DiffLine = serde_json::from_value(serde_json::json!("+")).unwrap();
        assert_eq!(line, DiffLine::Added(String::new()));
    }

    #[test]
    fn a_tool_call_without_content_encodes_as_before_content_existed() {
        let value = added(4, tool("call_1")).to_value();
        assert_eq!(
            value,
            serde_json::json!({"event": "added", "id": 4, "entry": {
                "type": "tool", "call": "call_1", "title": "Read notes.md",
                "kind": "read", "status": "pending"}})
        );
        assert_eq!(
            changed(4, None, None, Some(ToolStatus::Completed)).to_value(),
            serde_json::json!({"event": "tool_changed", "id": 4, "status": "completed"})
        );
    }

    #[test]
    fn decoding_refuses_bad_tool_content_and_ignores_unknown_fields_in_it() {
        for value in [
            serde_json::json!({"event": "tool_items", "id": 1, "from": 0,
                               "items": [{"item": "picture"}]}),
            serde_json::json!({"event": "tool_items", "id": 1, "from": -1, "items": []}),
            serde_json::json!({"event": "tool_items", "id": 1, "from": 0,
                               "items": [{"item": "diff", "op": "teleport", "path": "/p"}]}),
            serde_json::json!({"event": "tool_items", "id": 1, "from": 0,
                               "items": [{"item": "diff", "op": "move", "path": "/p"}]}),
            serde_json::json!({"event": "tool_output", "id": 1, "item": 0}),
            serde_json::json!({"event": "tool_output", "id": 1, "item": 0, "text": "",
                               "exit": {"exit": "eaten"}}),
            serde_json::json!({"event": "tool_changed", "id": 1, "locations": [{"line": 3}]}),
        ] {
            let error = Event::from_value(&value).unwrap_err();
            assert!(!error.to_string().is_empty(), "{value}");
        }
        assert_eq!(
            Event::from_value(&serde_json::json!({
                "event": "tool_output", "id": 1, "item": 0, "text": "a", "later": 1,
                "exit": {"exit": "code", "code": 2, "later": true},
            })),
            Ok(output(1, 0, "a", Some(Exit::Code { code: 2 })))
        );
    }

    #[test]
    fn commands_and_options_encode_tagged_and_round_trip() {
        let commands = Event::commands(vec![compact()]);
        assert_eq!(
            commands.to_value(),
            serde_json::json!({"event": "commands", "commands": [
                {"name": "compact", "description": "Free up context", "hint": "<instructions>"}
            ]})
        );
        let options = Event::options(vec![mode_option("ask"), fast_option()]);
        assert_eq!(
            options.to_value(),
            serde_json::json!({"event": "options", "options": [
                {"id": "mode", "name": "Mode", "category": {"category": "mode"},
                 "kind": {"control": "select", "current": "ask", "choices": [
                     {"value": "ask", "name": "Ask", "description": "Asks first"},
                     {"value": "code", "name": "Code", "group": "Edits"}
                 ]}},
                {"id": "fast", "name": "Fast mode", "description": "Speed",
                 "category": {"category": "other", "name": "speed"},
                 "kind": {"control": "toggle", "on": false}}
            ]})
        );
        for event in [
            commands,
            options,
            Event::commands(vec![]),
            Event::options(vec![]),
            // A page and a continued option (OpenSpec change
            // `agents-bounds-no-silent-loss`, decision 5).
            Event::Commands {
                commands: vec![compact()],
                page: ListPage { index: 1, count: 3 },
            },
            Event::Options {
                more: Some(MoreChoices {
                    option: "mode".into(),
                    choices: vec![],
                }),
                options: vec![fast_option()],
                page: ListPage { index: 2, count: 3 },
            },
        ] {
            assert_eq!(Event::from_value(&event.to_value()), Ok(event));
        }
        // A page's fields are its own, and left out for a whole list.
        assert_eq!(
            Event::Options {
                more: Some(MoreChoices { option: "mode".into(), choices: vec![] }),
                options: vec![],
                page: ListPage { index: 1, count: 2 },
            }
            .to_value(),
            serde_json::json!({"event": "options", "more": {"option": "mode", "choices": []},
                               "options": [], "page": {"index": 1, "count": 2}})
        );
        // A missing list is a decode error, as any missing field is.
        assert!(Event::from_value(&serde_json::json!({"event": "options"})).is_err());
        assert!(
            Event::from_value(&serde_json::json!({"event": "options", "options": [
                {"id": "x", "name": "X", "category": {"category": "later"},
                 "kind": {"control": "toggle", "on": true}}
            ]}))
            .is_err()
        );
    }

    #[test]
    fn plans_encode_tagged_and_round_trip() {
        let mut plan = checklist(
            "",
            &[("Read the test", ItemStatus::Completed), ("Fix it", ItemStatus::InProgress)],
        );
        if let PlanBody::Items { items, .. } = &mut plan.body {
            items[1].priority = Priority::Other { name: "urgent".into() };
        }
        let event = Event::Plan { plan };
        assert_eq!(
            event.to_value(),
            serde_json::json!({"event": "plan", "plan": {"id": "", "body": {"type": "items", "items": [
                {"text": "Read the test", "status": {"status": "completed"}, "priority": {"priority": "medium"}},
                {"text": "Fix it", "status": {"status": "in_progress"},
                 "priority": {"priority": "other", "name": "urgent"}}
            ]}}})
        );
        let markdown = Event::Plan {
            plan: markdown_plan("design", "# Migration", Some("/p/PLAN.md")),
        };
        assert_eq!(
            markdown.to_value(),
            serde_json::json!({"event": "plan", "plan": {"id": "design", "body":
                {"type": "markdown", "text": "# Migration", "path": "/p/PLAN.md"}}})
        );
        // `omitted` and `cut` are left out unless set.
        let counted = Event::Plan {
            plan: Plan {
                id: "a".into(),
                body: PlanBody::Items { items: vec![], omitted: 3 },
            },
        };
        assert_eq!(counted.to_value()["plan"]["body"]["omitted"], 3);
        let cut = Event::Plan {
            plan: Plan {
                id: "m".into(),
                body: PlanBody::Markdown { text: "x".into(), path: None, cut: true },
            },
        };
        assert_eq!(cut.to_value()["plan"]["body"]["cut"], true);
        let removed = Event::PlanRemoved { id: "design".into() };
        assert_eq!(
            removed.to_value(),
            serde_json::json!({"event": "plan_removed", "id": "design"})
        );
        for event in [event, markdown, counted, cut, removed] {
            assert_eq!(Event::from_value(&event.to_value()), Ok(event.clone()), "{event:?}");
            assert_eq!(event.encoded_len(), serde_json::to_vec(&event).unwrap().len());
        }
        // An unknown status or body type is a decode error.
        for bad in [
            serde_json::json!({"event": "plan", "plan": {"id": "", "body": {"type": "graph"}}}),
            serde_json::json!({"event": "plan", "plan": {"id": "", "body": {"type": "items", "items": [
                {"text": "x", "status": {"status": "later"}, "priority": {"priority": "low"}}]}}}),
            serde_json::json!({"event": "plan_removed"}),
        ] {
            assert!(Event::from_value(&bad).is_err(), "{bad}");
        }
    }

    /// `Event::encoded_len` equals `serde_json::to_vec(event).len()` for
    /// random events from `fuzz.rs`'s generator (the fixtures' are
    /// `tests/events.rs`'s).
    #[test]
    fn the_encoded_length_of_a_random_event_is_its_encodings() {
        let mut rng = XorShift::new(0xeb_0001);
        for _ in 0..2000 {
            let event = crate::fuzz::any_event(&mut rng);
            assert_eq!(event.encoded_len(), serde_json::to_vec(&event).unwrap().len());
        }
    }

    /// `escaped_len` of a cleaned string is at most twice its bytes, and
    /// `cleaned_len(t)` is `clean(t).len()`, for random strings with
    /// controls.
    #[test]
    fn cleaned_text_escapes_to_at_most_twice_its_bytes_and_cleaned_len_is_cleans() {
        let mut rng = XorShift::new(0xeb_0002);
        let chars = ['a', '"', '\\', '\n', '\t', '\r', '\u{0}', '\u{1b}', '\u{7f}', '\u{85}', 'é', '🦀'];
        for _ in 0..5000 {
            let text: String = (0..rng.below(40)).map(|_| chars[rng.below(chars.len())]).collect();
            let cleaned = clean(&text);
            assert_eq!(cleaned_len(&text), cleaned.len(), "{text:?}");
            assert!(escaped_len(&cleaned) <= 2 * cleaned.len(), "{cleaned:?}");
            assert_eq!(escaped_len(&cleaned) + 2, serde_json::to_vec(&cleaned).unwrap().len());
        }
    }

    /// `wire_len` of a diff counts 4 bytes a line and 64 a hunk, beside its
    /// paths.
    #[test]
    fn the_wire_length_of_a_diff_counts_its_lines_and_hunks_framing() {
        assert_eq!(lines_diff(&[], 0).wire_len(), "/b/c".len() + "/a".len());
        assert_eq!(lines_diff(&["", "", ""], 1).wire_len(), 6 + 3 * LINE_FRAMING + HUNK_FRAMING);
        assert_eq!(
            lines_diff(&["ab", "c"], 2).wire_len(),
            6 + 2 * (3 + 2 * LINE_FRAMING + HUNK_FRAMING)
        );
        // The framing is no less than what the encoding adds.
        let item = lines_diff(&["", ""], 3);
        let ToolItem::Diff(change) = &item else { unreachable!() };
        let bare = serde_json::to_vec(&FileChange { hunks: Vec::new(), ..change.clone() }).unwrap().len();
        assert!(serde_json::to_vec(change).unwrap().len() - bare <= item.wire_len() - 6);
    }

    /// `wire_len` of an output counts `ITEM_LIMIT`, its command and its
    /// directory, whatever its text holds.
    #[test]
    fn the_wire_length_of_an_output_is_its_limit_command_and_directory() {
        let empty = ToolItem::Output(Output::default());
        assert_eq!(empty.wire_len(), ITEM_LIMIT + SIGNAL_RESERVE);
        let full = ToolItem::Output(Output {
            command: Some("cargo test".into()),
            cwd: Some("/p".into()),
            text: "x".repeat(ITEM_LIMIT).into(),
            omitted: 9,
            partial: true,
            exit: Some(Exit::Signal { name: "KILL".into() }),
        });
        assert_eq!(full.wire_len(), ITEM_LIMIT + 10 + 2 + SIGNAL_RESERVE);
    }

    /// `ContentBudget` keeps at most 32 items whose `wire_len`s add up to at
    /// most `CALL_LIMIT`, trying later items after one that doesn't fit,
    /// and counts the rest.
    #[test]
    fn a_content_budget_keeps_what_fits_and_counts_the_rest() {
        let mut budget = ContentBudget::new();
        let small = text_item("s");
        for _ in 0..MAX_ITEMS {
            assert!(budget.take(&small));
        }
        assert!(!budget.take(&small));
        assert_eq!(budget.left_out(), 1);
        // Three outputs fill most of it; a fourth doesn't fit, a small text
        // after it still does.
        let mut budget = ContentBudget::new();
        let output = ToolItem::Output(Output::default());
        assert!(budget.take(&output) && budget.take(&output) && budget.take(&output));
        assert!(!budget.take(&output));
        assert!(budget.take(&small));
        assert!(!budget.take(&text_item(&"t".repeat(CALL_LIMIT))));
        assert_eq!(budget.left_out(), 2);
        assert!(ContentBudget::holding(&[output.clone(), output.clone(), output.clone()]).fits(&small));
        assert!(!ContentBudget::holding(&[output.clone(), output.clone(), output.clone()]).fits(&output));
    }

    /// A hunk value that starts at 0, or whose lines would be numbered past
    /// `u32::MAX`, is a decode error; the last line number itself decodes.
    #[test]
    fn a_hunk_numbered_from_0_or_past_the_last_line_is_a_decode_error() {
        let hunk = |old: u64, new: u64, lines: &[&str]| {
            serde_json::json!({"event": "tool_items", "id": 1, "from": 0, "items": [
                {"item": "diff", "op": "modify", "path": "/p",
                 "hunks": [{"old_start": old, "new_start": new, "lines": lines}]}]})
        };
        let max = u64::from(u32::MAX);
        for value in [
            hunk(0, 1, &[" a"]),
            hunk(1, 0, &["+a"]),
            hunk(max, max, &[" a", " b"]),
            hunk(max - 1, 1, &["-a", "-b", "-c"]),
            hunk(1, max, &["+a", "+b"]),
        ] {
            let error = Event::from_value(&value).expect_err("a bad hunk");
            assert!(error.to_string().contains("hunk"), "{error}");
        }
        for value in [
            hunk(max, max, &[" a"]),
            hunk(max, 1, &["+a", "+b"]),
            hunk(1, max, &["-a", "-b"]),
        ] {
            assert!(Event::from_value(&value).is_ok(), "{value}");
        }
    }

    /// `files` (`agents-usage-codex`, decision 6) is optional both ways: a
    /// conversation encoded without it decodes to an empty map, one with
    /// it keeps it, an empty one is left out, and a details key this build
    /// doesn't know still decodes.
    #[test]
    fn a_conversations_files_are_optional_and_unknown_details_keys_decode() {
        let without = serde_json::json!({"event": "conversation", "conversation": {
            "id": "s", "cwd": "/w", "continuation": "resume",
            "details": {"usage": {"a": 1}}}});
        let Ok(Event::Conversation { conversation }) = Event::from_value(&without) else {
            panic!("a conversation without files decodes");
        };
        assert!(conversation.details.files.is_empty());
        let with = serde_json::json!({"event": "conversation", "conversation": {
            "id": "s", "cwd": "/w", "continuation": "resume",
            "details": {"files": {"codex": {"rate_limits": {"plan_type": "free"}}}, "later": [1]}}});
        let Ok(Event::Conversation { conversation }) = Event::from_value(&with) else {
            panic!("a conversation with files and an unknown key decodes");
        };
        assert_eq!(conversation.details.files["codex"]["rate_limits"]["plan_type"], "free");
        let empty = Event::Conversation {
            conversation: Conversation {
                details: Box::new(SessionDetails { usage: conversation.details.usage.clone(), ..SessionDetails::default() }),
                ..conversation
            },
        };
        assert!(empty.to_value()["conversation"].get("details").is_none());
    }

    /// OpenSpec change `agents-form-elicitation`, task 1.2: a question of
    /// every kind round-trips waiting and with each outcome, and so does
    /// each outcome's `Replied`; the encoded length is the encoding's.
    #[test]
    fn each_form_and_each_outcome_round_trips() {
        let outcomes = [
            None,
            Some(answered()),
            Some(QuestionOutcome::Skipped),
            Some(QuestionOutcome::Cancelled),
            Some(QuestionOutcome::Withdrawn),
        ];
        for outcome in outcomes {
            let Entry::Question { call, message, form, .. } = question(Some("call_1")) else {
                unreachable!()
            };
            let added = Event::Added {
                id: EntryId(4),
                entry: Entry::Question { call, message, form, outcome: outcome.clone() },
            };
            let mut events = vec![added];
            if let Some(outcome) = outcome {
                events.push(Event::Replied { id: EntryId(4), outcome });
            }
            for event in events {
                let value = event.to_value();
                assert_eq!(Event::from_value(&value), Ok(event.clone()), "{value}");
                assert_eq!(event.encoded_len(), serde_json::to_vec(&event).map_or(0, |bytes| bytes.len()));
            }
        }
        assert_eq!(question(None).kind(), "question");
        assert_eq!(Event::Replied { id: EntryId(1), outcome: QuestionOutcome::Skipped }.kind(), "replied");
    }

    /// Task 1.2: the encoding's shape: a field's kind and bounds beside its
    /// key, a value tagged by its kind, unset bounds and a waiting
    /// question's outcome left out.
    #[test]
    fn a_question_encodes_flat_fields_and_tagged_values() {
        let entry = Entry::Question {
            call: None,
            message: "Name?".into(),
            form: Form {
                title: None,
                description: None,
                fields: vec![Field {
                    key: "name".into(),
                    title: None,
                    description: None,
                    required: true,
                    secret: false,
                    kind: FieldKind::Text {
                        format: Some(TextFormat::DateTime),
                        min_length: None,
                        max_length: Some(8),
                        pattern: None,
                        default: None,
                    },
                }],
            },
            outcome: None,
        };
        let value = Event::Added { id: EntryId(2), entry }.to_value();
        assert_eq!(
            value,
            serde_json::json!({"event": "added", "id": 2, "entry": {"type": "question", "message": "Name?",
                "form": {"fields": [{"key": "name", "required": true, "kind": "text", "format": "date_time",
                    "max_length": 8}]}}})
        );
        let replied = Event::Replied {
            id: EntryId(2),
            outcome: QuestionOutcome::Answered {
                values: BTreeMap::from([
                    ("n".into(), FormValue::Integer(3)),
                    ("x".into(), FormValue::Number(serde_json::Number::from(3))),
                    ("m".into(), FormValue::Many(Vec::new())),
                ]),
            },
        };
        assert_eq!(
            replied.to_value(),
            serde_json::json!({"event": "replied", "id": 2, "outcome": {"outcome": "answered", "values": {
                "m": {"kind": "many", "value": []}, "n": {"kind": "integer", "value": 3},
                "x": {"kind": "number", "value": 3}}}})
        );
        // An integer and a number of the same value stay apart.
        assert_eq!(Event::from_value(&replied.to_value()), Ok(replied));
        assert_eq!(
            Event::Replied { id: EntryId(2), outcome: QuestionOutcome::Withdrawn }.to_value(),
            serde_json::json!({"event": "replied", "id": 2, "outcome": {"outcome": "withdrawn"}})
        );
    }

    /// Task 1.2: numbers come back as sent: an integer as an integer, past
    /// `i64` too, a float as that float.
    #[test]
    fn numbers_in_a_form_come_back_as_sent() {
        let numbers = [
            serde_json::json!(0),
            serde_json::json!(-7),
            serde_json::json!(u64::MAX),
            serde_json::json!(i64::MIN),
            serde_json::json!(0.1),
            serde_json::json!(-2.5e-8),
            serde_json::json!(1.7976931348623157e308),
        ];
        for number in numbers {
            let serde_json::Value::Number(number) = number else { unreachable!() };
            let event = Event::Added {
                id: EntryId(1),
                entry: Entry::Question {
                    call: None,
                    message: "m".into(),
                    form: Form {
                        fields: vec![Field {
                            key: "x".into(),
                            title: None,
                            description: None,
                            required: false,
                            secret: false,
                            kind: FieldKind::Number {
                                minimum: Some(number.clone()),
                                maximum: Some(number.clone()),
                                default: Some(number.clone()),
                            },
                        }],
                        ..Form::default()
                    },
                    outcome: Some(QuestionOutcome::Answered {
                        values: BTreeMap::from([("x".into(), FormValue::Number(number.clone()))]),
                    }),
                },
            };
            let text = serde_json::to_string(&event).unwrap();
            let back = Event::from_value(&serde_json::from_str(&text).unwrap()).unwrap();
            assert_eq!(back, event, "{number}");
            assert_eq!(serde_json::to_string(&back).unwrap(), text);
        }
    }

    /// Task 1.2: a value goes to the agent as plain JSON.
    #[test]
    fn a_form_value_is_plain_json_to_the_agent() {
        let rows = [
            (FormValue::Text("a".into()), serde_json::json!("a")),
            (FormValue::Number(serde_json::Number::from_f64(0.5).unwrap()), serde_json::json!(0.5)),
            (FormValue::Integer(-3), serde_json::json!(-3)),
            (FormValue::Boolean(true), serde_json::json!(true)),
            (FormValue::Many(vec!["a".into(), "b".into()]), serde_json::json!(["a", "b"])),
        ];
        for (value, json) in rows {
            assert_eq!(value.to_json(), json);
        }
    }

    /// Task 1.2: a field of an unknown kind or format, and an unknown
    /// outcome, are decode errors.
    #[test]
    fn an_unknown_field_kind_format_or_outcome_is_refused() {
        let good = Event::Added { id: EntryId(1), entry: question(None) }.to_value();
        let mut kind = good.clone();
        kind["entry"]["form"]["fields"][0]["kind"] = "color".into();
        let mut format = good.clone();
        format["entry"]["form"]["fields"][0]["format"] = "date-time".into();
        let mut outcome = good;
        outcome["entry"]["outcome"] = serde_json::json!({"outcome": "declined"});
        for bad in [kind, format, outcome] {
            assert!(Event::from_value(&bad).is_err(), "{bad}");
        }
    }
}
