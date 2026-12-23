//! A prompt's attachments in the zone (OpenSpec changes
//! `agents-prompt-context`, decisions 7, 8 and 9, and `agents-prompt-images`,
//! decisions 6 and 7): the draft the next prompt takes, a paste, files
//! dropped on the zone, what sending it sends and how far it got, and the
//! conversation's rows of a user message's kept texts and images.
//!
//! The draft is the zone's alone: nothing of it reaches the server until
//! the prompt is sent, and it isn't in the session state file.

use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;

use crate::agent::transcript::{
    Attachment, Entry, EntryId, IMAGE_LIMIT, ImageType, MAX_ATTACHMENTS, MessagePhase, PROMPT_IMAGES, UPLOAD_LIMIT, clean,
    image_type,
};
use brindle_remote_protocol::client::{PromptAttachment, UploadKind};

use super::sheet::{self, Direction, ZoneSheet};
use super::{ChatModel, RequestId, Which};

/// An attachment's bytes, shared between the draft, the send and an open
/// row without copying; its `Debug` says only how many there are.
#[derive(Clone, PartialEq, Eq)]
pub struct Bytes(pub Arc<[u8]>);

impl Bytes {
    pub fn new(bytes: Vec<u8>) -> Self {
        Self(bytes.into())
    }

    pub fn len(&self) -> u64 {
        self.0.len() as u64
    }
}

impl fmt::Debug for Bytes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} bytes", self.0.len())
    }
}

/// One attachment waiting in the draft: a link to a file on the agent's
/// host, or a text or an image Brindle holds until the prompt goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Draft {
    Link { path: String, name: String },
    Text { name: String, text: String },
    Image { name: String, kind: ImageType, bytes: Bytes },
}

impl Draft {
    /// A link to `path`, as typed, named by its last part.
    pub fn link(path: &str) -> Self {
        let path = clean(path);
        Self::Link { name: file_name(&path).to_string(), path }
    }

    /// `text`, named `name`. The name is cleaned as a prompt is; the text
    /// is kept exactly as given, since the server keeps it so and cleans
    /// it only where it is shown or embedded (`agents-prompt-images`,
    /// decision 3).
    pub fn text(name: &str, text: &str) -> Self {
        Self::Text { name: clean(name), text: text.to_string() }
    }

    /// `bytes`, named `name`, as the image its first bytes say it is; none
    /// for bytes of no type that can be attached (decision 2: a name never
    /// decides).
    pub fn image(name: &str, bytes: Vec<u8>) -> Option<Self> {
        let kind = image_type(&bytes)?;
        Some(Self::Image { name: clean(name), kind, bytes: Bytes::new(bytes) })
    }

    pub fn name(&self) -> &str {
        match self {
            Self::Link { name, .. } | Self::Text { name, .. } | Self::Image { name, .. } => name,
        }
    }

    /// What the prompt input's row says beside the name: a link's path, a
    /// text's size, an image's type and size.
    pub fn detail(&self) -> String {
        match self {
            Self::Link { path, .. } => path.clone(),
            Self::Text { text, .. } => size(text.len() as u64),
            Self::Image { kind, bytes, .. } => format!("{kind} · {}", size(bytes.len())),
        }
    }

    /// An image's bytes; 0 for any other kind.
    pub fn image_bytes(&self) -> u64 {
        match self {
            Self::Image { bytes, .. } => bytes.len(),
            Self::Link { .. } | Self::Text { .. } => 0,
        }
    }

    /// Whether `attachment`, from the server's log or slot, is this one
    /// (decision 13's `taken`): a link by its path and name, a kept text by
    /// its name and size, a kept image by its name, type and size, since
    /// its id is the server's.
    pub fn same(&self, attachment: &Attachment) -> bool {
        match (self, attachment) {
            (Self::Link { path, name }, Attachment::Link { path: kept, name: kept_name }) => {
                path == kept && name == kept_name
            }
            (Self::Text { name, text }, Attachment::Text { name: kept, bytes, .. }) => {
                name == kept && text.len() as u64 == *bytes
            }
            (Self::Image { name, kind, bytes }, Attachment::Image { name: kept, kind: kept_kind, bytes: kept_bytes, .. }) => {
                name == kept && kind == kept_kind && bytes.len() == *kept_bytes
            }
            (Self::Link { .. }, Attachment::Text { .. } | Attachment::Image { .. })
            | (Self::Text { .. }, Attachment::Link { .. } | Attachment::Image { .. })
            | (Self::Image { .. }, Attachment::Link { .. } | Attachment::Text { .. }) => false,
        }
    }
}

/// Whether what was `attached` are `attachments`, one for one in order.
pub fn same_attachments(attached: &[Attached], attachments: &[Attachment]) -> bool {
    attached.len() == attachments.len() && attached.iter().zip(attachments).all(|(attached, kept)| attached.draft.same(kept))
}

/// The last part of `path`, split at `/` and at `\` (a Windows host's
/// path), or the path itself when that is empty.
fn file_name(path: &str) -> &str {
    let trimmed = path.trim_end_matches(['/', '\\']);
    match trimmed.rsplit(['/', '\\']).next() {
        Some(name) if !name.is_empty() => name,
        Some(_) | None => path,
    }
}

/// `bytes` for a person: `412 bytes`, `2.1 KiB`, `1 MiB`.
/// The prompt input's line while a send is on its way (decision 11): how
/// much went of the whole, drawn when a piece is taken, on no clock.
pub fn sending_text(sent: u64, total: u64) -> String {
    format!("sending attachments: {} of {}", size(sent), size(total))
}

pub fn size(bytes: u64) -> String {
    const KIB: u64 = 1024;
    const MIB: u64 = 1024 * 1024;
    let scaled = |unit: u64, name: &str| {
        let tenths = (bytes * 10 + unit / 2) / unit;
        if tenths.is_multiple_of(10) { format!("{} {name}", tenths / 10) } else { format!("{}.{} {name}", tenths / 10, tenths % 10) }
    };
    if bytes < KIB {
        format!("{bytes} bytes")
    } else if bytes < MIB {
        scaled(KIB, "KiB")
    } else {
        scaled(MIB, "MiB")
    }
}

/// The types an image can be, for a person: `PNG, JPEG, GIF and WebP`.
fn image_types() -> String {
    let labels: Vec<&str> = ImageType::ALL.iter().map(|kind| kind.label()).collect();
    match labels.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        Some((last, _)) => last.to_string(),
        None => String::new(),
    }
}

/// Why an attachment wasn't added to the draft: said on the window's
/// notice line, the draft unchanged.
#[derive(Debug, Clone, PartialEq, Eq)]
// The names are the spec's tasks' (`agents-prompt-images` 4.2).
#[allow(clippy::enum_variant_names)]
pub enum AttachRefusal {
    /// The draft holds [`MAX_ATTACHMENTS`] already.
    TooMany,
    /// A text over [`UPLOAD_LIMIT`] or an image over [`IMAGE_LIMIT`],
    /// never shortened or shrunk.
    TooLong { bytes: u64, limit: u64 },
    /// The draft's images with this one would pass [`PROMPT_IMAGES`]:
    /// `bytes` is what they would be together.
    TooManyImageBytes { bytes: u64, limit: u64 },
}

impl AttachRefusal {
    /// The notice line's words, `what` naming the attachment (`the
    /// output`, a file's name).
    pub fn text(&self, what: &str) -> String {
        match self {
            Self::TooMany => format!("a prompt takes at most {MAX_ATTACHMENTS} attachments"),
            Self::TooLong { bytes, limit } => {
                format!("{what} is {}, and an attachment takes at most {}", size(*bytes), size(*limit))
            }
            Self::TooManyImageBytes { bytes, limit } => format!(
                "{what} would bring the prompt's images to {}, and a prompt takes at most {} of images",
                size(*bytes),
                size(*limit)
            ),
        }
    }
}

/// One upload of a send (decision 6): what `AGENT_UPLOAD_BEGIN` says, and
/// the bytes its pieces carry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Upload {
    pub kind: UploadKind,
    pub name: String,
    pub bytes: Bytes,
}

/// The upload kind of an image type.
pub fn upload_kind(kind: ImageType) -> UploadKind {
    match kind {
        ImageType::Png => UploadKind::Png,
        ImageType::Jpeg => UploadKind::Jpeg,
        ImageType::Gif => UploadKind::Gif,
        ImageType::Webp => UploadKind::Webp,
    }
}

/// What sending a prompt with its draft sends, in order (decision 6): an
/// upload per text and image, one at a time, then the `AGENT_PROMPT`
/// naming them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SendPlan {
    pub text: String,
    /// Each text and image to upload, in the draft's order.
    pub uploads: Vec<Upload>,
    /// The prompt's attachments, an upload by its place in `uploads`.
    pub parts: Vec<PlanPart>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanPart {
    Link { path: String, name: String },
    Upload(usize),
}

/// The plan for prompt `text` with `draft`.
pub fn send_plan(text: &str, draft: &[Draft]) -> SendPlan {
    let mut uploads = Vec::new();
    let mut upload = |upload: Upload| {
        uploads.push(upload);
        PlanPart::Upload(uploads.len() - 1)
    };
    let parts = draft
        .iter()
        .map(|item| match item {
            Draft::Link { path, name } => PlanPart::Link { path: path.clone(), name: name.clone() },
            Draft::Text { name, text } => {
                upload(Upload { kind: UploadKind::Text, name: name.clone(), bytes: Bytes::new(text.as_bytes().to_vec()) })
            }
            Draft::Image { name, kind, bytes } => {
                upload(Upload { kind: upload_kind(*kind), name: name.clone(), bytes: bytes.clone() })
            }
        })
        .collect();
    SendPlan { text: text.to_string(), uploads, parts }
}

impl SendPlan {
    /// The prompt's attachments, once each upload went as the number of
    /// the same place in `numbers` (its `AGENT_UPLOAD_BEGIN`'s request id).
    pub fn attachments(&self, numbers: &[RequestId]) -> Vec<PromptAttachment> {
        self.parts
            .iter()
            .filter_map(|part| match part {
                PlanPart::Link { path, name } => Some(PromptAttachment::Link { path: path.clone(), name: name.clone() }),
                PlanPart::Upload(index) => numbers.get(*index).map(|upload| PromptAttachment::Upload { upload: *upload }),
            })
            .collect()
    }

    /// The bytes of every upload together.
    pub fn total(&self) -> u64 {
        self.uploads.iter().map(|upload| upload.bytes.len()).sum()
    }
}

/// What the shell sends next in a send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendStep {
    /// The upload: its begin, pieces and end, answered once as one request
    /// whose id is its number.
    Upload(Upload),
    /// Every upload is kept: the prompt naming them.
    Prompt { text: String, attachments: Vec<PromptAttachment> },
}

/// A send in progress (decision 6): the uploads done, by number, the one
/// on its way, and the bytes sent of the total.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Sending {
    plan: SendPlan,
    numbers: Vec<RequestId>,
    current: Option<RequestId>,
    /// The bytes of the uploads done.
    done: u64,
    sent: u64,
    total: u64,
}

impl Sending {
    /// The step after the uploads in `numbers`: the next upload, or the
    /// prompt.
    fn next(&self) -> SendStep {
        match self.plan.uploads.get(self.numbers.len()) {
            Some(upload) => SendStep::Upload(upload.clone()),
            None => SendStep::Prompt { text: self.plan.text.clone(), attachments: self.plan.attachments(&self.numbers) },
        }
    }
}

/// How much of a long text a row fetches and shows (decision 7).
pub const TEXT_VIEW: u64 = 256 * 1024;

/// The line under a text shown in part: how long the whole is. None for a
/// text shown whole.
pub fn long_text_line(shown: u64, total: u64) -> Option<String> {
    (total > shown).then(|| format!("the first {} of {}", size(shown), size(total)))
}

/// The line an image row shows while its pieces arrive: how much came.
pub fn loading_text(got: u64, total: u64) -> String {
    format!("Loading… {} of {}", size(got), size(total))
}

/// The words of a row whose image's bytes can't be drawn.
pub const UNDRAWABLE: &str = "the image can't be drawn";

/// An image's width and height in pixels, from its header, so its row is
/// laid out before GPUI decodes it: a PNG's `IHDR`, a GIF's screen, a
/// WebP's `VP8 `, `VP8L` or `VP8X` chunk, a JPEG's first frame. None when
/// the header doesn't say.
pub fn image_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let be16 = |at: usize| Some(u16::from_be_bytes([*bytes.get(at)?, *bytes.get(at + 1)?]) as u32);
    let le16 = |at: usize| Some(u16::from_le_bytes([*bytes.get(at)?, *bytes.get(at + 1)?]) as u32);
    let le24 = |at: usize| Some(u32::from_le_bytes([*bytes.get(at)?, *bytes.get(at + 1)?, *bytes.get(at + 2)?, 0]));
    let byte = |at: usize| bytes.get(at).map(|b| *b as u32);
    let found = match image_type(bytes)? {
        ImageType::Png => {
            let word = |at: usize| Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
            (bytes.get(12..16)? == b"IHDR").then_some(())?;
            (word(16)?, word(20)?)
        }
        ImageType::Gif => (le16(6)?, le16(8)?),
        ImageType::Webp => match bytes.get(12..16)? {
            b"VP8 " => (le16(26)? & 0x3fff, le16(28)? & 0x3fff),
            b"VP8L" => {
                // After the chunk's size and its signature byte, 0x2f.
                let (b1, b2, b3, b4) = (byte(21)?, byte(22)?, byte(23)?, byte(24)?);
                (1 + (b1 | ((b2 & 0x3f) << 8)), 1 + ((b2 >> 6) | (b3 << 2) | ((b4 & 0x0f) << 10)))
            }
            b"VP8X" => (1 + le24(24)?, 1 + le24(27)?),
            _ => return None,
        },
        ImageType::Jpeg => {
            let mut at = 2;
            loop {
                if byte(at)? != 0xff {
                    return None;
                }
                let marker = byte(at + 1)?;
                match marker {
                    // A start of frame, but not a table or arithmetic
                    // coding's conditioning.
                    0xc0..=0xcf if !matches!(marker, 0xc4 | 0xc8 | 0xcc) => break (be16(at + 7)?, be16(at + 5)?),
                    // Fill bytes and markers without a length.
                    0xff => at += 1,
                    0x01 | 0xd0..=0xd7 => at += 2,
                    _ => at += 2 + be16(at + 2)? as usize,
                }
            }
        }
    };
    (found.0 > 0 && found.1 > 0).then_some(found)
}

/// A kept attachment's row in a user message (decisions 7 and 9): closed,
/// its bytes on their way, a text shown (at most [`TEXT_VIEW`] of a
/// `total`), an image shown, gone from the server saying why, or an image
/// whose bytes aren't the type it was kept as.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttachedState {
    Closed,
    Loading { got: u64, total: u64 },
    Text { text: String, total: u64 },
    Image(Bytes),
    Gone(String),
    Undrawable,
}

impl AttachedState {
    /// The dump's name for it.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Closed => "closed",
            Self::Loading { .. } => "loading",
            Self::Text { .. } | Self::Image(_) => "shown",
            Self::Gone(_) => "gone",
            Self::Undrawable => "undrawable",
        }
    }

    /// Whether the row is open: on its way or shown.
    pub fn open(&self) -> bool {
        match self {
            Self::Loading { .. } | Self::Text { .. } | Self::Image(_) | Self::Undrawable => true,
            Self::Closed | Self::Gone(_) => false,
        }
    }
}

/// The words a row says once the server can't read its attachment.
pub const NO_LONGER_KEPT: &str = "the attachment is no longer kept";

/// The words a row says when the server's answer doesn't match the
/// attachment it recorded: another size, a piece out of place or past the
/// end, an end before it, or a recorded size over what can be attached.
pub const UNREADABLE_ANSWER: &str = "the server's answer doesn't match the attachment";

/// The longest start of `bytes` that is whole UTF-8, as text: a view cut
/// at [`TEXT_VIEW`] may end inside a character, which is left out.
fn text_start(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_string(),
        Err(error) => String::from_utf8_lossy(&bytes[..error.valid_up_to()]).into_owned(),
    }
}

/// A path dropped on the zone, and whether it is a directory (which the
/// shell looked up).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dropped {
    pub path: PathBuf,
    pub dir: bool,
}

/// What to do with one dropped path ([`drop_plan`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DropStep {
    /// Read the file's first [`crate::agent::transcript::IMAGE_HEAD`]
    /// bytes on a background task and pass them to [`drop_read`].
    Read { path: PathBuf, name: String },
    /// Refused: the file's name and why.
    Refuse { name: String, why: DropRefusal },
}

/// Why a dropped file wasn't attached.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DropRefusal {
    Directory,
    /// Neither text nor an image, for an agent on another host.
    Neither,
    TooLong { bytes: u64, limit: u64 },
    Unreadable(String),
}

impl DropRefusal {
    /// The notice line's words for file `name`.
    pub fn text(&self, name: &str) -> String {
        match self {
            Self::Directory => format!("{name} is a directory, which can't be attached"),
            Self::Neither => format!("{name} is neither text nor an image that can be attached"),
            Self::TooLong { bytes, limit } => AttachRefusal::TooLong { bytes: *bytes, limit: *limit }.text(name),
            Self::Unreadable(why) => format!("{name} can't be read: {why}"),
        }
    }
}

/// What dropping `paths` does (decision 8, and `agents-prompt-images`'
/// decision 6): every file's first bytes are read, since an image is one
/// wherever the agent runs; a directory is refused.
pub fn drop_plan(paths: &[Dropped]) -> Vec<DropStep> {
    paths
        .iter()
        .map(|dropped| {
            let shown = dropped.path.to_string_lossy();
            let name = file_name(&shown).to_string();
            if dropped.dir {
                DropStep::Refuse { name, why: DropRefusal::Directory }
            } else {
                DropStep::Read { path: dropped.path.clone(), name }
            }
        })
        .collect()
}

/// What a dropped file's first bytes make it ([`drop_read`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadFor {
    /// An image of this type: read it whole, at most [`IMAGE_LIMIT`] + 1
    /// bytes.
    Image(ImageType),
    /// For an agent on another host: read it as text, at most
    /// [`UPLOAD_LIMIT`] + 1 bytes.
    Text,
    /// For an agent on this machine: a link to its path, read no further.
    Link,
}

impl ReadFor {
    /// How many bytes the shell reads of the file: one past the limit, so
    /// a longer file is told apart.
    pub fn read_limit(self) -> u64 {
        match self {
            Self::Image(_) => IMAGE_LIMIT as u64 + 1,
            Self::Text => UPLOAD_LIMIT as u64 + 1,
            Self::Link => 0,
        }
    }
}

/// What a dropped file is, from its first bytes `head` and whether the
/// agent runs on this machine (`local`): an image by its bytes, for every
/// host; else a link for a local agent, text for a remote one.
pub fn drop_read(head: &[u8], local: bool) -> ReadFor {
    match image_type(head) {
        Some(kind) => ReadFor::Image(kind),
        None if local => ReadFor::Link,
        None => ReadFor::Text,
    }
}

/// The attachment a dropped file's read makes: `read` its bytes (at most
/// [`ReadFor::read_limit`]) or why it couldn't be, `size` its length on
/// disk, `path` its path as shown. Refused when it is longer than an
/// attachment takes, or, read as text, isn't UTF-8.
pub fn dropped_file(name: &str, path: &str, read_for: ReadFor, size: u64, read: Result<Vec<u8>, String>) -> Result<Draft, DropRefusal> {
    let limit = match read_for {
        ReadFor::Link => return Ok(Draft::link(path)),
        ReadFor::Image(_) => IMAGE_LIMIT as u64,
        ReadFor::Text => UPLOAD_LIMIT as u64,
    };
    let bytes = read.map_err(DropRefusal::Unreadable)?;
    if size > limit || bytes.len() as u64 > limit {
        return Err(DropRefusal::TooLong { bytes: size.max(bytes.len() as u64), limit });
    }
    match read_for {
        ReadFor::Image(_) => Draft::image(name, bytes).ok_or(DropRefusal::Neither),
        ReadFor::Text | ReadFor::Link => match String::from_utf8(bytes) {
            Ok(text) => Ok(Draft::text(name, &text)),
            Err(_) => Err(DropRefusal::Neither),
        },
    }
}

/// What the clipboard holds, as the shell read it: its text and its first
/// image's bytes, each if any. GPUI's name for the image's format isn't
/// kept: the bytes decide (decision 2).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Clipboard {
    pub text: Option<String>,
    pub image: Option<Vec<u8>>,
}

/// What a paste does ([`paste_plan`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Paste {
    /// Insert this text in the prompt input, as before.
    Text(String),
    /// Attach this image.
    Image(Draft),
    /// Nothing to paste.
    Nothing,
    /// Said on the notice line, nothing attached.
    Refused(PasteRefusal),
}

/// Why Paste Image attached nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasteRefusal {
    NoImage,
    /// An image of a type that can't be attached.
    Unsupported,
}

impl PasteRefusal {
    pub fn text(self) -> String {
        match self {
            Self::NoImage => "the clipboard holds no image".into(),
            Self::Unsupported => format!("the clipboard's image can't be attached: {} images can", image_types()),
        }
    }
}

/// The name a pasted image is given.
pub const PASTED_IMAGE: &str = "pasted image";

/// What pasting `clipboard` does (decision 6): text pastes as text,
/// whatever else is there; an image alone is attached. `image_only` is
/// Paste Image, which attaches the image whatever else the clipboard holds
/// and says when there is none. An image's type comes from its bytes.
pub fn paste_plan(clipboard: Clipboard, image_only: bool) -> Paste {
    let Clipboard { text, image } = clipboard;
    if !image_only && let Some(text) = text.filter(|text| !text.is_empty()) {
        return Paste::Text(text);
    }
    match image {
        Some(bytes) => match Draft::image(PASTED_IMAGE, bytes) {
            Some(draft) => Paste::Image(draft),
            None => Paste::Refused(PasteRefusal::Unsupported),
        },
        None if image_only => Paste::Refused(PasteRefusal::NoImage),
        None => Paste::Nothing,
    }
}

/// What opening or closing a row asks of the shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowPress {
    /// Read the kept attachment `id` from `offset` (`AGENT_READ_ATTACHMENT`).
    Read { id: u64, offset: u64 },
    Nothing,
}

/// A draft attachment's identity in the zone (`types R3`): the prompt
/// input's remove mark names it, so a press removes the item it was drawn
/// for even after the list changed. Never reused while the zone lives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DraftKey(pub u64);

/// An attachment of the next prompt, with its key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attached {
    pub key: DraftKey,
    pub draft: Draft,
}

/// The next prompt's attachments and the send in progress (OpenSpec change
/// `agents-model-state-ownership`, decision 2): a key is never given
/// twice, and the attachments stay as they are while a send holds them.
#[derive(Debug, Clone, Default)]
pub(super) struct Outbox {
    /// The attachments the next prompt takes (OpenSpec change
    /// `agents-prompt-context`, decision 7).
    attached: Vec<Attached>,
    /// The last [`DraftKey`] given.
    next_draft: u64,
    /// The send in progress (OpenSpec change `agents-prompt-images`,
    /// decision 6): its uploads go one at a time before the prompt.
    sending: Option<Sending>,
    /// The attachments the last send took as it started: its prompt's,
    /// whatever was attached while they uploaded. The next send takes its
    /// own.
    carried: Vec<Attached>,
}

impl Outbox {
    /// The attachments, with their keys.
    pub(super) fn attachments(&self) -> &[Attached] {
        &self.attached
    }

    /// Adds `draft` under a new key.
    fn push(&mut self, draft: Draft) -> DraftKey {
        self.next_draft += 1;
        let key = DraftKey(self.next_draft);
        self.attached.push(Attached { key, draft });
        key
    }

    /// Removes the last attachment, unless a send holds them: whether one
    /// went.
    fn pop(&mut self) -> bool {
        self.sending.is_none() && self.attached.pop().is_some()
    }

    /// Removes the attachment keyed `key`, unless a send holds them.
    fn remove(&mut self, key: DraftKey) {
        if self.sending.is_none() {
            self.attached.retain(|attached| attached.key != key);
        }
    }

    /// Removes every attachment, unless a send holds them.
    fn clear(&mut self) {
        if self.sending.is_none() {
            self.attached.clear();
        }
    }

    /// The prompt that carried `sent` was taken: they go, and what was
    /// attached since stays (issue #337).
    pub(super) fn prompt_taken(&mut self, sent: &[Attached]) {
        self.attached.retain(|attached| !sent.iter().any(|sent| sent.key == attached.key));
    }

    /// The attachments of the prompt being sent.
    pub(super) fn carried(&self) -> &[Attached] {
        &self.carried
    }

    /// The send in progress.
    fn sending(&self) -> Option<&Sending> {
        self.sending.as_ref()
    }

    fn sending_mut(&mut self) -> Option<&mut Sending> {
        self.sending.as_mut()
    }

    /// A send starts: the attachments are held until it ends.
    fn begin(&mut self, sending: Sending) {
        self.sending = Some(sending);
    }

    /// The send ends, if one was in progress.
    pub(super) fn end_send(&mut self) -> Option<Sending> {
        self.sending.take()
    }
}

impl ChatModel {
    /// The attachments the next prompt takes, with their keys.
    pub fn attachments(&self) -> &[Attached] {
        self.outbox.attachments()
    }

    /// The attachments the next prompt takes.
    pub fn drafts(&self) -> Vec<Draft> {
        self.attachments().iter().map(|attached| attached.draft.clone()).collect()
    }

    /// Adds `draft` to the next prompt's attachments, or says why not.
    pub fn attach(&mut self, draft: Draft) -> Result<(), AttachRefusal> {
        if self.attachments().len() >= MAX_ATTACHMENTS {
            return Err(AttachRefusal::TooMany);
        }
        let (bytes, limit) = match &draft {
            Draft::Link { .. } => (0, u64::MAX),
            Draft::Text { text, .. } => (text.len() as u64, UPLOAD_LIMIT as u64),
            Draft::Image { bytes, .. } => (bytes.len(), IMAGE_LIMIT as u64),
        };
        if bytes > limit {
            return Err(AttachRefusal::TooLong { bytes, limit });
        }
        let images: u64 = self.attachments().iter().map(|attached| attached.draft.image_bytes()).sum::<u64>() + draft.image_bytes();
        if draft.image_bytes() > 0 && images > PROMPT_IMAGES as u64 {
            return Err(AttachRefusal::TooManyImageBytes { bytes: images, limit: PROMPT_IMAGES as u64 });
        }
        self.outbox.push(draft);
        Ok(())
    }

    /// Backspace in the prompt input: with the cursor `at_start` and
    /// nothing `selected` it removes the last attachment (true), else the
    /// input handles it. Not while the draft is being sent.
    pub fn backspace_at_start(&mut self, at_start: bool, selected: bool) -> bool {
        at_start && !selected && self.outbox.pop()
    }

    /// The remove mark of the attachment keyed `key`; nothing once it is
    /// gone, or while the draft is being sent.
    pub fn remove_attachment(&mut self, key: DraftKey) {
        self.outbox.remove(key);
    }

    /// Clear Attachments; not while the draft is being sent.
    pub fn clear_attachments(&mut self) {
        self.outbox.clear();
    }

    /// Starts sending prompt `text` with the draft (decision 6): its first
    /// upload, or the prompt when there is nothing to upload. A new
    /// sequence, whose refusals are its own.
    pub fn start_send(&mut self, text: &str) -> SendStep {
        self.outbox.carried = self.outbox.attached.clone();
        let plan = send_plan(text, &self.drafts());
        let total = plan.total();
        let sending = Sending { plan, numbers: Vec::new(), current: None, done: 0, sent: 0, total };
        let step = sending.next();
        if matches!(step, SendStep::Upload(_)) {
            self.outbox.begin(sending);
        }
        step
    }

    /// Upload `request` of the send went to the connection.
    pub fn uploading(&mut self, request: RequestId) {
        if let Some(sending) = self.outbox.sending_mut() {
            sending.current = Some(request);
        }
        self.ledger.sent(request, super::Sent::Upload);
    }

    /// The connection took `sent` bytes of upload `request`'s pieces.
    pub fn upload_progress(&mut self, request: RequestId, sent: u64) {
        if let Some(sending) = self.outbox.sending_mut()
            && sending.current == Some(request)
        {
            sending.sent = (sending.done + sent).min(sending.total);
        }
    }

    /// The upload on its way was kept (its end's `OK`): the next step,
    /// which ends the send when it is the prompt.
    pub(super) fn uploaded(&mut self) -> Option<SendStep> {
        let sending = self.outbox.sending_mut()?;
        let number = sending.current.take()?;
        let index = sending.numbers.len();
        sending.done += sending.plan.uploads.get(index).map_or(0, |upload| upload.bytes.len());
        sending.sent = sending.done;
        sending.numbers.push(number);
        let step = sending.next();
        if matches!(step, SendStep::Prompt { .. }) {
            self.outbox.end_send();
        }
        Some(step)
    }

    /// The upload on its way was refused, or couldn't go: the send ends,
    /// the text and the draft stay, and `why` shows beside the input.
    pub(super) fn upload_failed(&mut self, why: String) {
        self.outbox.end_send();
        self.handed_answered();
        self.refusal = Some(why);
    }

    /// Escape, or the stop button, during a send: it ends, the text and
    /// the draft staying, and the upload on its way is given to stop
    /// (which drops it on both sides).
    pub fn stop_send(&mut self) -> Option<RequestId> {
        let sending = self.outbox.end_send()?;
        self.handed_answered();
        if let Some(current) = sending.current {
            self.ledger.take(current);
        }
        sending.current
    }

    /// The bytes sent of the total while a send is in progress.
    pub fn sending(&self) -> Option<(u64, u64)> {
        self.outbox.sending().map(|sending| (sending.sent, sending.total))
    }

    /// The images the zone draws: the draft's and the shown rows'.
    pub fn drawn_images(&self) -> Vec<Bytes> {
        let drafts = self.attachments().iter().filter_map(|attached| match &attached.draft {
            Draft::Image { bytes, .. } => Some(bytes.clone()),
            Draft::Link { .. } | Draft::Text { .. } => None,
        });
        let rows = self.list.row_images().cloned();
        drafts.chain(rows).collect()
    }

    /// The row of user entry `entry`'s attachment `index`, as it is drawn.
    pub fn row_state(&self, entry: EntryId, index: usize) -> &AttachedState {
        self.list.row_state(entry, index)
    }

    /// A press on the row of user entry `entry`'s kept attachment `index`:
    /// a closed (or gone) row asks for its first piece and shows it
    /// loading; an open or loading one closes, dropping its bytes. One row
    /// is open in a zone at a time (OpenSpec change `agents-ui-ai-elements`,
    /// gap G15): opening one closes any other.
    pub fn press_row(&mut self, entry: EntryId, index: usize) -> RowPress {
        let Some((id, total)) = self.kept_id(entry, index) else {
            return RowPress::Nothing;
        };
        if self.row_state(entry, index).open() {
            self.list.close_row(entry, index);
            self.set_sheet(ZoneSheet::Closed);
            RowPress::Nothing
        } else {
            self.list.close_rows();
            self.list.set_row(entry, index, AttachedState::Loading { got: 0, total });
            self.set_sheet(ZoneSheet::Attachment { entry, index });
            RowPress::Read { id, offset: 0 }
        }
    }

    /// The row open in the zone, if any (gap G15: one at a time), drawn as
    /// the zone's attachment sheet.
    pub fn open_row(&self) -> Option<(EntryId, usize)> {
        match self.sheet {
            ZoneSheet::Attachment { entry, index } => Some((entry, index)),
            ZoneSheet::Closed
            | ZoneSheet::Tool { .. }
            | ZoneSheet::Relayed { .. }
            | ZoneSheet::Message { .. }
            | ZoneSheet::Commentary { .. }
            | ZoneSheet::Compaction { .. }
            | ZoneSheet::Task { .. } => None,
        }
    }

    /// The open attachment row (gap G15), its attachment and its state.
    pub fn open_attachment(&self) -> Option<(EntryId, usize, &Attachment, &AttachedState)> {
        let (entry, index) = self.open_row()?;
        let attachment = self.held(entry)?.attachments().get(index)?;
        Some((entry, index, attachment, self.row_state(entry, index)))
    }

    /// The zone's sheet (OpenSpec change `agents-ui-reference-gaps`).
    pub fn sheet(&self) -> ZoneSheet {
        self.sheet.clone()
    }

    /// Makes `sheet` the zone's. A selection in the sheet's text goes when
    /// the sheet changes: it belongs to the sheet it was made in (OpenSpec
    /// change `agents-user-bubble-one-part`, decision 6).
    pub(super) fn set_sheet(&mut self, sheet: ZoneSheet) {
        if sheet != self.sheet {
            // A message's sheet holds its text once, shared by the sheet,
            // a selection in it and its Copy (`sheet_message`).
            let message = match &sheet {
                ZoneSheet::Message { entry } => Some((*entry, self.shown_which())),
                ZoneSheet::Relayed { .. }
                | ZoneSheet::Commentary { .. }
                | ZoneSheet::Compaction { .. }
                | ZoneSheet::Tool { .. }
                | ZoneSheet::Task { .. }
                | ZoneSheet::Attachment { .. }
                | ZoneSheet::Closed => None,
            };
            for which in [Which::Main, Which::Subagent] {
                if let Some(list) = self.list_of_mut(which) {
                    list.clear_sheet_selection();
                    list.hold_whole(message.filter(|(_, shown)| *shown == which).map(|(entry, _)| entry));
                }
            }
        }
        self.sheet = sheet;
    }

    /// Opens tool call `entry`'s, relayed text `entry`'s or user message
    /// `entry`'s sheet in place of
    /// whichever was open; an attachment's open row closes. `false` for an
    /// entry the zone doesn't hold as that kind. A tool call is one of the
    /// shown conversation's (OpenSpec change `agents-air-background-work`,
    /// decision 13); a task's sheet is for a task the session holds.
    pub fn open_sheet(&mut self, sheet: ZoneSheet) -> bool {
        let fits = match &sheet {
            ZoneSheet::Tool { entry } => matches!(self.shown_held(*entry), Some(Entry::Tool { .. })),
            ZoneSheet::Task { id } => self.threads.task(id).is_some(),
            ZoneSheet::Relayed { entry } => matches!(self.held(*entry), Some(Entry::Relayed { .. })),
            // A user message of the conversation shown, trimmed in its
            // bubble (`agents-user-bubble-one-part`).
            ZoneSheet::Message { entry } => matches!(self.shown_held(*entry), Some(Entry::User { .. })),
            // A commentary message (`agents-air-codex`, decision 4).
            ZoneSheet::Commentary { entry } => {
                matches!(self.held(*entry), Some(Entry::Agent { phase: Some(MessagePhase::Commentary), .. }))
            }
            // A compaction with a summary (`agents-air-extensions`).
            ZoneSheet::Compaction { entry } => self.compaction_summary(*entry).is_some(),
            // An attachment opens through its row's press.
            ZoneSheet::Attachment { .. } | ZoneSheet::Closed => false,
        };
        if fits {
            self.list.close_rows();
            self.set_sheet(sheet);
        }
        fits
    }

    /// Closes the zone's sheet, whichever it is.
    pub fn close_sheet(&mut self) {
        self.list.close_rows();
        self.set_sheet(ZoneSheet::Closed);
    }

    /// Previous or Next Tool Call ([`sheet::step`]): opens the call it
    /// names; `false` when there is none.
    pub fn step_tool_sheet(&mut self, direction: Direction) -> bool {
        let entries = self.shown_entries().unwrap_or_default();
        match sheet::step(entries, &self.sheet, direction) {
            Some(entry) => self.open_sheet(ZoneSheet::Tool { entry }),
            None => false,
        }
    }

    /// The sheet after the entries or the tasks changed: closed with its
    /// entry or its task gone. A subagent shown whose watch's page hasn't
    /// come yet keeps it (a task's call opened in its conversation waits
    /// for it).
    pub(super) fn sheet_follows(&mut self) {
        if self.shown_entries().is_none() {
            return;
        }
        let kept = self.sheet.clone().kept(|id| self.shown_held(id).is_some(), |id| self.threads.task(id).is_some());
        if kept != self.sheet {
            self.close_sheet();
        }
    }

    /// A read that couldn't go: its row closes again.
    pub(super) fn row_closed(&mut self, entry: EntryId, index: usize) {
        self.list.close_row(entry, index);
        if self.sheet == (ZoneSheet::Attachment { entry, index }) {
            self.set_sheet(ZoneSheet::Closed);
        }
    }

    /// The kept attachment's id and size of user entry `entry`'s attachment
    /// `index`.
    fn kept_id(&self, entry: EntryId, index: usize) -> Option<(u64, u64)> {
        match self.held(entry)?.attachments().get(index)? {
            Attachment::Text { id, bytes, .. } | Attachment::Image { id, bytes, .. } => Some((id.0, *bytes)),
            Attachment::Link { .. } => None,
        }
    }

    /// A read's refusal for the row it was sent for: gone while the row
    /// still waits for it; dropped when the row was closed meanwhile.
    pub(super) fn row_refused(&mut self, entry: EntryId, index: usize) {
        self.list.drop_fetched(entry, index);
        if matches!(self.row_state(entry, index), AttachedState::Loading { .. }) {
            self.list.set_row(entry, index, AttachedState::Gone(NO_LONGER_KEPT.into()));
        }
    }

    /// Whether `request` is a read on its way.
    pub fn reads(&self, request: RequestId) -> bool {
        self.read_row(request).is_some()
    }

    /// The row read `request` is on its way for: its user entry and
    /// attachment index, which the next piece's read is recorded under.
    pub fn read_row(&self, request: RequestId) -> Option<(EntryId, usize)> {
        match self.ledger.get(request) {
            Some(super::Sent::Read { entry, index }) => Some((*entry, *index)),
            Some(_) | None => None,
        }
    }

    /// `ATTACHMENT` answering the read `request`: `data`, the piece of a
    /// kept file of `total` bytes from `offset`. The row grows while it
    /// waits for it, and is shown once whole (a text: once it has
    /// [`TEXT_VIEW`]); the next piece is asked for until then. An answer
    /// for a row closed meanwhile, or out of place, is dropped.
    pub fn attachment_piece(&mut self, request: RequestId, offset: u64, total: u64, data: &[u8]) -> RowPress {
        let Some(super::Sent::Read { entry, index }) = self.ledger.take(request) else {
            return RowPress::Nothing;
        };
        let Some((id, kept)) = self.kept_id(entry, index) else {
            return RowPress::Nothing;
        };
        let image = match self.held(entry).and_then(|held| held.attachments().get(index)) {
            Some(Attachment::Image { kind, .. }) => Some(*kind),
            Some(Attachment::Text { .. } | Attachment::Link { .. }) | None => None,
        };
        if !matches!(self.row_state(entry, index), AttachedState::Loading { .. }) {
            self.list.drop_fetched(entry, index);
            return RowPress::Nothing;
        }
        self.list.mark_changed(entry);
        // What the row takes, bounded by the attachment's recorded size and
        // the protocol's limit, never by what an answer claims: an image
        // whole, a text's first [`TEXT_VIEW`].
        let (cap, fits) = match image {
            Some(_) => (kept, kept <= IMAGE_LIMIT as u64),
            None => (kept.min(TEXT_VIEW), kept <= UPLOAD_LIMIT as u64),
        };
        let got = self.list.fetched_len(entry, index);
        let past_kept = got.saturating_add(data.len() as u64) > kept;
        let short = data.is_empty() && got < cap;
        if !fits || total != kept || offset != got || past_kept || short {
            // Out of step with what is kept: the row says so, and asks no
            // further.
            self.list.set_row(entry, index, AttachedState::Gone(UNREADABLE_ANSWER.into()));
            return RowPress::Nothing;
        }
        let take = data.len().min(cap.saturating_sub(got) as usize);
        let got = self.list.fetch(entry, index, &data[..take]);
        if got < cap {
            self.list.set_row(entry, index, AttachedState::Loading { got, total: kept });
            return RowPress::Read { id, offset: got };
        }
        let bytes = self.list.take_fetched(entry, index);
        let state = match image {
            Some(kind) if image_type(&bytes) == Some(kind) => AttachedState::Image(Bytes::new(bytes)),
            Some(_) => AttachedState::Undrawable,
            None => AttachedState::Text { text: text_start(&bytes), total: kept },
        };
        self.list.set_row(entry, index, state);
        RowPress::Nothing
    }
}

#[cfg(test)]
mod tests {
    use crate::agent::transcript::{AttachmentId, Event, ToolItem, ToolStatus};

    use super::super::harness::*;
    use super::super::list::blocks::AttachedRow;
    use super::super::{Block, BlockBody, Due, Replied, ReplyError, Sent, TurnState};
    use super::*;

    const MIB: usize = 1024 * 1024;

    fn keys(outbox: &Outbox) -> Vec<u64> {
        outbox.attachments().iter().map(|attached| attached.key.0).collect()
    }

    fn a_send(outbox: &Outbox) -> Sending {
        let drafts: Vec<Draft> = outbox.attachments().iter().map(|attached| attached.draft.clone()).collect();
        let plan = send_plan("hi", &drafts);
        let total = plan.total();
        Sending { plan, numbers: Vec::new(), current: None, done: 0, sent: 0, total }
    }

    #[test]
    fn a_draft_key_is_never_given_twice() {
        let mut outbox = Outbox::default();
        let first = outbox.push(Draft::link("a.rs"));
        outbox.push(Draft::link("b.rs"));
        outbox.remove(first);
        assert!(outbox.pop());
        outbox.push(Draft::link("c.rs"));
        assert_eq!(keys(&outbox), [3]);
        outbox.clear();
        outbox.push(Draft::link("d.rs"));
        let sent = outbox.attachments().to_vec();
        outbox.prompt_taken(&sent);
        outbox.push(Draft::link("e.rs"));
        assert_eq!(keys(&outbox), [5]);
    }

    #[test]
    fn a_send_in_progress_holds_the_attachments_until_it_ends() {
        let mut outbox = Outbox::default();
        let key = outbox.push(Draft::text("notes", "some text"));
        outbox.push(Draft::link("b.rs"));
        let sending = a_send(&outbox);
        outbox.begin(sending.clone());
        assert!(!outbox.pop());
        outbox.remove(key);
        outbox.clear();
        assert_eq!(keys(&outbox), [1, 2], "held while the send runs");
        assert_eq!(outbox.end_send(), Some(sending));
        assert_eq!(outbox.end_send(), None, "it ended once");
        outbox.remove(key);
        assert_eq!(keys(&outbox), [2]);
    }

    #[test]
    fn a_sent_prompt_takes_the_attachments_it_carried() {
        let mut outbox = Outbox::default();
        outbox.push(Draft::link("a.rs"));
        outbox.push(Draft::text("notes", "some text"));
        let sent = outbox.attachments().to_vec();
        // The same file attached again since is the next prompt's.
        outbox.push(Draft::link("a.rs"));
        outbox.prompt_taken(&sent);
        assert_eq!(keys(&outbox), [3]);
        assert!(outbox.sending().is_none());
    }

    /// A PNG of `len` bytes: its signature, then zeros.
    pub(crate) fn png(len: usize) -> Vec<u8> {
        let mut bytes = vec![0; len.max(8)];
        bytes[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
        bytes
    }

    fn image(name: &str, len: usize) -> Draft {
        Draft::image(name, png(len)).expect("a PNG")
    }

    #[test]
    fn sizes_read_as_bytes_kib_and_mib() {
        assert_eq!(size(412), "412 bytes");
        assert_eq!(size(2150), "2.1 KiB");
        assert_eq!(size(12 * 1024), "12 KiB");
        assert_eq!(size(256 * 1024), "256 KiB");
        assert_eq!(size(1024 * 1024), "1 MiB");
    }

    /// The words of a send, a loading image and a long text, each from its
    /// numbers (decision 11: drawn when a piece goes or comes).
    #[test]
    fn progress_and_the_long_text_line_read_as_sizes() {
        assert_eq!(sending_text(MIB as u64, 5 * MIB as u64), "sending attachments: 1 MiB of 5 MiB");
        assert_eq!(loading_text(0, 2150), "Loading… 0 bytes of 2.1 KiB");
        assert_eq!(long_text_line(TEXT_VIEW, 3 * MIB as u64).as_deref(), Some("the first 256 KiB of 3 MiB"));
        assert_eq!(long_text_line(10, 10), None, "a text shown whole has none");
    }

    /// Each type's header gives its size before it is decoded; a header
    /// cut short, or a size of zero, gives none.
    #[test]
    fn an_images_size_comes_from_its_header() {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        png.extend_from_slice(&640u32.to_be_bytes());
        png.extend_from_slice(&480u32.to_be_bytes());
        assert_eq!(image_size(&png), Some((640, 480)));
        assert_eq!(image_size(&png[..20]), None, "cut short");
        let gif = b"GIF89a\x20\x03\x58\x02".to_vec();
        assert_eq!(image_size(&gif), Some((800, 600)));
        let riff = |chunk: &[u8], data: &[u8]| {
            let mut bytes = b"RIFF\0\0\0\0WEBP".to_vec();
            bytes.extend_from_slice(chunk);
            bytes.extend_from_slice(&[0; 4]);
            bytes.extend_from_slice(data);
            bytes
        };
        // Lossy: a frame tag, the start code, then 14-bit sizes.
        assert_eq!(image_size(&riff(b"VP8 ", b"\0\0\0\x9d\x01\x2a\x80\x02\xe0\x01")), Some((640, 480)));
        // Lossless: 0x2f, then width-1 and height-1 in 14 bits each:
        // 639 = 0x27f, 479 = 0x1df.
        let (w, h) = (639u32, 479u32);
        let bits = w | (h << 14);
        let lossless = [0x2f, bits as u8, (bits >> 8) as u8, (bits >> 16) as u8, (bits >> 24) as u8];
        assert_eq!(image_size(&riff(b"VP8L", &lossless)), Some((640, 480)));
        assert_eq!(image_size(&riff(b"VP8X", b"\0\0\0\0\x7f\x02\0\xdf\x01\0")), Some((640, 480)));
        assert_eq!(image_size(&riff(b"ALPH", b"\0\0\0\0\0\0")), None);
        // A JPEG: an APP0 segment skipped, then the frame (SOF0).
        let mut jpeg = b"\xff\xd8\xff\xe0\0\x04ab".to_vec();
        jpeg.extend_from_slice(b"\xff\xc0\0\x11\x08\x01\xe0\x02\x80");
        assert_eq!(image_size(&jpeg), Some((640, 480)));
        let mut tables = b"\xff\xd8\xff\xc4\0\x02".to_vec();
        tables.extend_from_slice(b"\xff\xc2\0\x11\x08\0\x10\0\x20");
        assert_eq!(image_size(&tables), Some((32, 16)), "a table isn't a frame");
        assert_eq!(image_size(b"\xff\xd8\xff\xe0\0\x10"), None, "no frame");
        assert_eq!(image_size(&png[..8]), None);
        let mut zero = png.clone();
        zero[16..20].copy_from_slice(&0u32.to_be_bytes());
        assert_eq!(image_size(&zero), None, "nothing to draw");
    }

    /// A text keeps its bytes as given, only its name cleaned
    /// (`agents-prompt-images`, decision 3).
    #[test]
    fn a_link_is_named_by_its_last_part_and_a_text_is_kept_as_given() {
        assert_eq!(Draft::link("src/main.rs"), Draft::Link { path: "src/main.rs".into(), name: "main.rs".into() });
        assert_eq!(Draft::link("C:\\w\\a.rs").name(), "a.rs");
        assert_eq!(Draft::link("docs/").name(), "docs");
        assert_eq!(Draft::link("/").name(), "/");
        assert_eq!(Draft::text("out\u{1b}", "a\u{7}b\n"), Draft::Text { name: "out\u{fffd}".into(), text: "a\u{7}b\n".into() });
    }

    /// Task 4.2: an image is one by its bytes, named and sized for its row.
    #[test]
    fn an_image_is_one_by_its_bytes() {
        let draft = image("shot.png", 2150);
        assert_eq!(draft.name(), "shot.png");
        assert_eq!(draft.detail(), "PNG · 2.1 KiB");
        assert_eq!(draft.image_bytes(), 2150);
        assert_eq!(Draft::image("notes.png", b"just text, honestly".to_vec()), None, "a name never decides");
        assert_eq!(format!("{:?}", Bytes::new(png(9))), "9 bytes");
    }

    /// Task 4.2: the count at its edge, the length at its edge for a text
    /// and an image (never shortened, both numbers said), the images'
    /// bound at its edge, and a refusal leaving the draft.
    #[test]
    fn attaching_refuses_a_ninth_one_too_long_and_too_many_image_bytes() {
        let mut zone = Zone::ready();
        for n in 0..MAX_ATTACHMENTS {
            assert_eq!(zone.model.attach(Draft::link(&format!("f{n}"))), Ok(()));
        }
        assert_eq!(zone.model.attach(Draft::link("f8")), Err(AttachRefusal::TooMany));
        assert_eq!(AttachRefusal::TooMany.text("f8"), "a prompt takes at most 8 attachments");
        assert_eq!(zone.model.attachments().len(), 8);

        let mut zone = Zone::ready();
        let whole = "x".repeat(UPLOAD_LIMIT);
        assert_eq!(zone.model.attach(Draft::text("whole", &whole)), Ok(()));
        let over = "x".repeat(UPLOAD_LIMIT + 1);
        let refused = zone.model.attach(Draft::text("over", &over));
        assert_eq!(refused, Err(AttachRefusal::TooLong { bytes: 5 * MIB as u64 + 1, limit: 5 * MIB as u64 }));
        let words = AttachRefusal::TooLong { bytes: 6 * MIB as u64, limit: UPLOAD_LIMIT as u64 }.text("the output");
        assert_eq!(words, "the output is 6 MiB, and an attachment takes at most 5 MiB");
        assert_eq!(zone.model.drafts(), [Draft::text("whole", &whole)]);

        let refused = zone.model.attach(image("big.png", IMAGE_LIMIT + 1));
        assert_eq!(refused, Err(AttachRefusal::TooLong { bytes: IMAGE_LIMIT as u64 + 1, limit: IMAGE_LIMIT as u64 }));

        // Two 3 MiB images, then a third would pass 8 MiB; exactly 8 MiB
        // is taken.
        let mut zone = Zone::ready();
        zone.model.attach(image("a.png", 3 * MIB)).unwrap();
        zone.model.attach(image("b.png", 3 * MIB)).unwrap();
        let refused = zone.model.attach(image("c.png", 3 * MIB));
        assert_eq!(refused, Err(AttachRefusal::TooManyImageBytes { bytes: 9 * MIB as u64, limit: 8 * MIB as u64 }));
        assert_eq!(
            refused.unwrap_err().text("pasted image"),
            "pasted image would bring the prompt's images to 9 MiB, and a prompt takes at most 8 MiB of images"
        );
        assert_eq!(zone.model.attach(Draft::text("notes", "n\n")), Ok(()), "a text isn't an image's bytes");
        assert_eq!(zone.model.attach(image("d.png", 2 * MIB)), Ok(()), "8 MiB exactly");
        assert_eq!(zone.model.attachments().len(), 4);
    }

    /// Task 4.2: backspace at the very start with nothing selected removes
    /// the last attachment; with a selection or mid-text it doesn't.
    #[test]
    fn backspace_at_the_start_removes_the_last_attachment() {
        let mut zone = Zone::ready();
        zone.model.attach(Draft::link("a")).unwrap();
        zone.model.attach(Draft::link("b")).unwrap();
        assert!(!zone.model.backspace_at_start(false, false), "mid-text");
        assert!(!zone.model.backspace_at_start(true, true), "a selection");
        assert_eq!(zone.model.attachments().len(), 2);
        assert!(zone.model.backspace_at_start(true, false));
        assert_eq!(zone.model.drafts(), [Draft::link("a")]);
        assert!(zone.model.backspace_at_start(true, false));
        assert!(!zone.model.backspace_at_start(true, false), "none left: the input's");
    }

    /// Task 6.1: a remove mark names its item by key, so a press removes
    /// the item it was drawn for even after the list changed, and a key
    /// once removed removes nothing.
    #[test]
    fn a_remove_mark_removes_its_own_item_by_key() {
        let mut zone = Zone::ready();
        for name in ["a", "b", "c"] {
            zone.model.attach(Draft::link(name)).unwrap();
        }
        let keys: Vec<DraftKey> = zone.model.attachments().iter().map(|attached| attached.key).collect();
        zone.model.backspace_at_start(true, false);
        zone.model.remove_attachment(keys[1]);
        assert_eq!(zone.model.drafts(), [Draft::link("a")]);
        zone.model.remove_attachment(keys[1]);
        zone.model.remove_attachment(keys[2]);
        assert_eq!(zone.model.drafts(), [Draft::link("a")]);
        zone.model.attach(Draft::link("d")).unwrap();
        assert!(!keys.contains(&zone.model.attachments()[1].key), "a new key");
        zone.model.attach(Draft::link("c")).unwrap();
        zone.model.clear_attachments();
        assert!(zone.model.attachments().is_empty());
    }

    /// Task 4.3: the plan uploads each text and image in the draft's
    /// order, then prompts with every attachment in its place.
    #[test]
    fn the_send_plan_uploads_each_text_and_image_then_prompts_naming_them() {
        let shot = image("shot.png", 100);
        let draft = [Draft::text("one", "1\n"), Draft::link("src/a.rs"), shot.clone()];
        let plan = send_plan("why?", &draft);
        let kinds: Vec<_> = plan.uploads.iter().map(|upload| (upload.kind, upload.name.as_str(), upload.bytes.len())).collect();
        assert_eq!(kinds, [(UploadKind::Text, "one", 2), (UploadKind::Png, "shot.png", 100)]);
        assert_eq!(plan.total(), 102);
        assert_eq!(
            plan.attachments(&[41, 42]),
            [
                PromptAttachment::Upload { upload: 41 },
                PromptAttachment::Link { path: "src/a.rs".into(), name: "a.rs".into() },
                PromptAttachment::Upload { upload: 42 },
            ]
        );
        assert_eq!(send_plan("hi", &[]).attachments(&[]), []);
        assert_eq!(upload_kind(ImageType::Webp), UploadKind::Webp);
    }

    /// Task 4.3: a send goes upload by upload, its progress the bytes taken
    /// of the total, then prompts naming the uploads by number; nothing to
    /// upload prompts at once.
    #[test]
    fn a_send_goes_upload_by_upload_with_its_progress_then_prompts() {
        let mut zone = Zone::ready();
        assert_eq!(zone.model.start_send("hi"), SendStep::Prompt { text: "hi".into(), attachments: Vec::new() });
        assert_eq!(zone.model.sending(), None);

        zone.model.attach(Draft::text("out", "ok\n")).unwrap();
        zone.model.attach(image("shot.png", 97)).unwrap();
        let SendStep::Upload(first) = zone.model.start_send("why?") else { panic!("an upload first") };
        assert_eq!((first.kind, first.bytes.len()), (UploadKind::Text, 3));
        assert_eq!(zone.model.sending(), Some((0, 100)));
        zone.model.uploading(7);
        zone.model.upload_progress(7, 3);
        assert_eq!(zone.model.sending(), Some((3, 100)));
        // Task 6.3: a send is no turn: no working row, so no motion clock
        // for it (the view wants one only for that row and the Earlier
        // row's loading).
        assert_eq!(zone.model.working_row(), None);
        assert_eq!(*zone.model.turn(), TurnState::Idle);
        let SendStep::Upload(second) = zone.model.uploaded().unwrap() else { panic!("the image next") };
        assert_eq!(second.kind, UploadKind::Png);
        zone.model.uploading(8);
        zone.model.upload_progress(6, 50);
        assert_eq!(zone.model.sending(), Some((3, 100)), "another upload's progress is no one's");
        zone.model.upload_progress(8, 50);
        assert_eq!(zone.model.sending(), Some((53, 100)));
        assert_eq!(
            zone.model.uploaded(),
            Some(SendStep::Prompt {
                text: "why?".into(),
                attachments: vec![PromptAttachment::Upload { upload: 7 }, PromptAttachment::Upload { upload: 8 }],
            })
        );
        assert_eq!(zone.model.sending(), None, "the send ends with its prompt");
        assert_eq!(zone.model.attachments().len(), 2, "the draft stays until the prompt is taken");
    }

    /// Task 4.3: a refusal at each step ends the send, the reason shown and
    /// the draft kept; the prompt's refusal that follows an upload's is
    /// never sent, since the send stopped.
    #[test]
    fn a_refusal_at_any_step_ends_the_send_and_keeps_the_draft() {
        for refused_at in 0..2 {
            let mut zone = Zone::ready();
            zone.model.attach(Draft::text("one", "1\n")).unwrap();
            zone.model.attach(image("shot.png", 50)).unwrap();
            zone.model.start_send("why?");
            zone.model.uploading(1);
            if refused_at == 1 {
                zone.model.replied(1, Ok(()));
                zone.model.uploading(2);
            }
            let request = refused_at + 1;
            let why = "session 4: upload 2's bytes are a JPEG image, not a PNG";
            assert_eq!(zone.model.replied(request, Err(ReplyError::Failed(why.into()))), Replied::Nothing);
            assert_eq!(zone.model.sending(), None, "{refused_at}");
            assert_eq!(zone.model.refusal(), Some(why));
            assert_eq!(zone.model.attachments().len(), 2);
        }
        // One that couldn't go.
        let mut zone = Zone::ready();
        zone.model.attach(Draft::text("one", "1\n")).unwrap();
        zone.model.start_send("why?");
        zone.model.not_sent(Sent::Upload, super::super::NotSent::Gone);
        assert_eq!(zone.model.sending(), None);
        assert_eq!(zone.model.attachments().len(), 1);
    }

    /// Task 4.3: a stop mid-piece ends the send, gives the upload on its
    /// way to stop, keeps the draft, and drops that upload's late answer.
    #[test]
    fn a_stop_mid_upload_ends_the_send_and_keeps_the_draft() {
        let mut zone = Zone::ready();
        zone.model.attach(image("shot.png", 5 * MIB)).unwrap();
        zone.model.start_send("look");
        zone.model.uploading(3);
        zone.model.upload_progress(3, MIB as u64);
        assert!(!zone.model.backspace_at_start(true, false), "the draft holds still while it goes");
        assert_eq!(zone.model.stop_send(), Some(3));
        assert_eq!(zone.model.sending(), None);
        assert_eq!(zone.model.attachments().len(), 1);
        assert_eq!(zone.model.refusal(), None);
        let late = zone.model.replied(3, Err(ReplyError::Failed("upload 3 is incomplete".into())));
        assert_eq!(late, Replied::Nothing);
        assert_eq!(zone.model.refusal(), None, "a stopped upload's answer is no one's");
        assert_eq!(zone.model.stop_send(), None, "once");
    }

    /// Task 4.2: an accepted prompt clears its text and draft.
    #[test]
    fn an_accepted_prompt_clears_the_draft() {
        let mut zone = Zone::ready();
        zone.model.attach(Draft::text("out", "ok\n")).unwrap();
        zone.model.start_send("why?");
        zone.model.uploading(3);
        zone.model.attach(Draft::link("late.rs")).unwrap();
        let Replied::Send(SendStep::Prompt { attachments, .. }) = zone.model.replied(3, Ok(())) else { panic!("the prompt") };
        assert_eq!(attachments.len(), 1);
        zone.model.sent(4, zone.model.sent_prompt("why?", false));
        assert_eq!(zone.model.replied(4, Ok(())), Replied::Taken);
        assert_eq!(zone.model.refusal(), None);
        assert_eq!(zone.model.drafts(), [Draft::link("late.rs")], "attached during the upload: the next prompt's");
    }

    /// Task 4.2: every file is read for its first bytes; a directory is
    /// refused.
    #[test]
    fn a_drop_reads_each_file_and_refuses_a_directory() {
        let dropped = [
            Dropped { path: PathBuf::from("/home/u/a.rs"), dir: false },
            Dropped { path: PathBuf::from("/home/u/src"), dir: true },
        ];
        assert_eq!(
            drop_plan(&dropped),
            [
                DropStep::Read { path: PathBuf::from("/home/u/a.rs"), name: "a.rs".into() },
                DropStep::Refuse { name: "src".into(), why: DropRefusal::Directory },
            ]
        );
        assert_eq!(DropRefusal::Directory.text("src"), "src is a directory, which can't be attached");
    }

    /// Task 4.2: an image is one by its first bytes for every host; else a
    /// link for a local agent and text for a remote one.
    #[test]
    fn a_dropped_files_first_bytes_decide_what_it_is() {
        assert_eq!(drop_read(&png(12), true), ReadFor::Image(ImageType::Png));
        assert_eq!(drop_read(&png(12), false), ReadFor::Image(ImageType::Png));
        assert_eq!(drop_read(b"fn main() {}", true), ReadFor::Link);
        assert_eq!(drop_read(b"fn main() {}", false), ReadFor::Text);
        assert_eq!(drop_read(b"", false), ReadFor::Text);
        assert_eq!(ReadFor::Link.read_limit(), 0);
        assert_eq!(ReadFor::Text.read_limit(), UPLOAD_LIMIT as u64 + 1);
    }

    /// Task 4.2: a read file is text when it is UTF-8 and within the limit,
    /// an image when its bytes are one; a name never decides; a file over
    /// the limit is refused with both sizes.
    #[test]
    fn a_dropped_file_is_text_an_image_or_refused() {
        let text = |name, bytes: &[u8]| dropped_file(name, name, ReadFor::Text, bytes.len() as u64, Ok(bytes.to_vec()));
        assert_eq!(text("notes.md", b"hi\n"), Ok(Draft::text("notes.md", "hi\n")));
        assert_eq!(text("notes.png", b"hi\n"), Ok(Draft::text("notes.png", "hi\n")), "a name that lies");
        assert_eq!(text("empty", b""), Ok(Draft::text("empty", "")));
        assert_eq!(text("archive.zip", b"PK\x03\x04\xff\xfe"), Err(DropRefusal::Neither));
        assert_eq!(
            DropRefusal::Neither.text("archive.zip"),
            "archive.zip is neither text nor an image that can be attached"
        );
        let shot = dropped_file("logo.png", "/home/u/logo.png", ReadFor::Image(ImageType::Png), 20, Ok(png(20)));
        assert_eq!(shot, Ok(image("logo.png", 20)));
        assert_eq!(dropped_file("a.rs", "/home/u/a.rs", ReadFor::Link, 3, Ok(Vec::new())), Ok(Draft::link("/home/u/a.rs")));

        let limit = UPLOAD_LIMIT as u64;
        let refused = dropped_file("big.log", "big.log", ReadFor::Text, 7 * MIB as u64, Ok(vec![b'x'; UPLOAD_LIMIT + 1]));
        assert_eq!(refused, Err(DropRefusal::TooLong { bytes: 7 * MIB as u64, limit }));
        assert_eq!(
            DropRefusal::TooLong { bytes: 7 * MIB as u64, limit }.text("big.log"),
            "big.log is 7 MiB, and an attachment takes at most 5 MiB"
        );
        let refused = dropped_file("big.png", "big.png", ReadFor::Image(ImageType::Png), 6 * MIB as u64, Ok(png(IMAGE_LIMIT + 1)));
        assert_eq!(refused, Err(DropRefusal::TooLong { bytes: 6 * MIB as u64, limit: IMAGE_LIMIT as u64 }));
        assert_eq!(
            dropped_file("gone", "gone", ReadFor::Text, 0, Err("permission denied".into())),
            Err(DropRefusal::Unreadable("permission denied".into()))
        );
    }

    /// Task 4.2: text pastes as text whatever else is there; an image alone
    /// attaches; Paste Image attaches the image whatever else, and says
    /// when there is none or it can't be attached; each format by its
    /// bytes.
    #[test]
    fn a_paste_is_text_an_image_nothing_or_refused() {
        let clip = |text: Option<&str>, image: Option<Vec<u8>>| Clipboard { text: text.map(str::to_string), image };
        let shot = || Some(png(64));
        assert_eq!(paste_plan(clip(Some("hi"), None), false), Paste::Text("hi".into()));
        assert_eq!(paste_plan(clip(None, shot()), false), Paste::Image(image(PASTED_IMAGE, 64)));
        assert_eq!(paste_plan(clip(Some("hi"), shot()), false), Paste::Text("hi".into()), "text wins a plain paste");
        assert_eq!(paste_plan(clip(Some("hi"), shot()), true), Paste::Image(image(PASTED_IMAGE, 64)), "Paste Image");
        assert_eq!(paste_plan(clip(None, None), false), Paste::Nothing);
        assert_eq!(paste_plan(clip(Some("hi"), None), true), Paste::Refused(PasteRefusal::NoImage));
        assert_eq!(PasteRefusal::NoImage.text(), "the clipboard holds no image");

        // Each of GPUI's clipboard formats, by its bytes.
        let heads: [(&str, &[u8], Option<ImageType>); 7] = [
            ("png", b"\x89PNG\r\n\x1a\n0000", Some(ImageType::Png)),
            ("jpeg", b"\xff\xd8\xff\xe00000", Some(ImageType::Jpeg)),
            ("gif", b"GIF89a000000", Some(ImageType::Gif)),
            ("webp", b"RIFF0000WEBP", Some(ImageType::Webp)),
            ("svg", b"<svg xmlns=", None),
            ("bmp", b"BM0000000000", None),
            ("tiff", b"II*\x00000000000", None),
        ];
        for (format, head, kind) in heads {
            let plan = paste_plan(clip(None, Some(head.to_vec())), true);
            match kind {
                Some(kind) => assert!(matches!(plan, Paste::Image(Draft::Image { kind: got, .. }) if got == kind), "{format:?}"),
                None => assert_eq!(plan, Paste::Refused(PasteRefusal::Unsupported), "{format:?}"),
            }
        }
        assert_eq!(
            PasteRefusal::Unsupported.text(),
            "the clipboard's image can't be attached: PNG, JPEG, GIF and WebP images can"
        );
    }

    fn kept(id: u64, name: &str, bytes: u64) -> Attachment {
        Attachment::Text { id: AttachmentId(id), name: name.into(), bytes }
    }

    fn kept_image(id: u64, name: &str, bytes: u64) -> Attachment {
        Attachment::Image { id: AttachmentId(id), name: name.into(), kind: ImageType::Png, bytes }
    }

    /// Task 4.2 (design decision 13, and `agents-prompt-images`' decision
    /// 11): a prompt lost with the link is taken only when its attachments
    /// match too, a link by path and name, a kept text by name and size, an
    /// image by name, type and size.
    #[test]
    fn a_lost_prompt_is_taken_only_with_the_same_attachments() {
        use super::super::ledger::{PromptSent, Taken, taken};
        use crate::agent::transcript::Slot;
        let mut outbox = Outbox::default();
        for draft in [Draft::text("cargo test", "ok\n"), Draft::link("src/a.rs"), image("shot.png", 40)] {
            outbox.push(draft);
        }
        let sent = PromptSent { text: "why?".into(), attachments: outbox.attachments().to_vec(), after: None };
        let link = Attachment::Link { path: "src/a.rs".into(), name: "a.rs".into() };
        let logged = |attachments: Vec<Attachment>| vec![(EntryId(1), user_with("why?", attachments))];
        let same = logged(vec![kept(1, "cargo test", 3), link.clone(), kept_image(2, "shot.png", 40)]);
        assert_eq!(taken(&sent, &same, None, &Slot::Empty), Taken::Yes);
        let fewer = logged(vec![kept(1, "cargo test", 3), link.clone()]);
        assert_eq!(taken(&sent, &fewer, None, &Slot::Empty), Taken::No, "one fewer");
        let other = logged(vec![kept(1, "cargo test", 3), link.clone(), kept_image(2, "shot.png", 41)]);
        assert_eq!(taken(&sent, &other, None, &Slot::Empty), Taken::No, "another size");
        let text = logged(vec![kept(1, "cargo test", 3), link.clone(), kept(2, "shot.png", 40)]);
        assert_eq!(taken(&sent, &text, None, &Slot::Empty), Taken::No, "a text, not an image");
        assert_eq!(taken(&sent, &logged(Vec::new()), None, &Slot::Empty), Taken::No, "the text alone");
        let waiting = Slot::Waiting { text: "why?".into(), attachments: vec![kept(1, "cargo test", 3), link, kept_image(2, "shot.png", 40)] };
        assert_eq!(taken(&sent, &[], None, &waiting), Taken::Yes);
    }

    /// What the zone draws of entry 1: one block (OpenSpec change
    /// `agents-user-bubble-one-part`), as its text and then each of its
    /// attachments' rows.
    fn drawn(zone: &Zone) -> Vec<String> {
        let blocks: Vec<&Block> = zone.model.blocks().iter().filter(|block| block.entry == EntryId(1)).collect();
        let [Block { part: 0, last: true, body: BlockBody::UserText { text, attached, .. }, .. }] = blocks.as_slice() else {
            panic!("one block: {blocks:?}")
        };
        std::iter::once(format!("text {text}"))
            .chain(attached.iter().map(|AttachedRow { index, attachment, state }| {
                format!("attached {index} {} {}", attachment.name(), state.name())
            }))
            .collect()
    }

    /// Tasks 4.1 and 4.4: a user message with attachments folds with its
    /// references and draws them in its one block under its text; an
    /// opened row is drawn again; a replay draws the same message again
    /// with its rows closed only when they were.
    #[test]
    fn a_user_message_draws_its_attachments_under_its_text() {
        let mut zone = Zone::ready();
        let link = Attachment::Link { path: "src/a.rs".into(), name: "a.rs".into() };
        let message = user_with("why?", vec![kept(5, "cargo test", 3), link, kept_image(6, "shot.png", 20)]);
        zone.feed(&[added(1, message.clone())]);
        let closed = ["text why?", "attached 0 cargo test closed", "attached 1 a.rs closed", "attached 2 shot.png closed"];
        assert_eq!(drawn(&zone), closed);

        assert_eq!(zone.model.press_row(EntryId(1), 0), RowPress::Read { id: 5, offset: 0 });
        zone.model.sent(3, Sent::Read { entry: EntryId(1), index: 0 });
        let splices = zone.model.draw(Due::All);
        assert!(!splices.is_empty(), "the row is drawn again");
        assert_eq!(drawn(&zone)[1], "attached 0 cargo test loading");
        assert_eq!(zone.model.attachment_piece(3, 0, 3, b"ok\n"), RowPress::Nothing);
        zone.model.draw(Due::All);
        assert_eq!(drawn(&zone)[1], "attached 0 cargo test shown");

        zone.replay(&[ready(), added(1, message)]);
        assert_eq!(drawn(&zone)[1], "attached 0 cargo test shown", "the same conversation: the row stays open");
        assert_eq!(drawn(&zone).len(), 4);
    }

    /// Task 4.4: a row opens loading and asks for its first piece, shows
    /// its text when it comes, says when it is gone, and drops it on
    /// closing; an answer after the row closed is dropped.
    #[test]
    fn a_rows_text_is_asked_for_shown_and_dropped_on_closing() {
        let mut zone = Zone::ready();
        let link = Attachment::Link { path: "src/a.rs".into(), name: "a.rs".into() };
        zone.feed(&[added(1, user_with("why?", vec![kept(5, "cargo test", 3), link]))]);
        let entry = EntryId(1);
        assert_eq!(*zone.model.row_state(entry, 0), AttachedState::Closed);
        assert_eq!(zone.model.press_row(entry, 1), RowPress::Nothing, "a link has no text to open");
        assert_eq!(zone.model.press_row(entry, 0), RowPress::Read { id: 5, offset: 0 });
        zone.model.sent(9, Sent::Read { entry, index: 0 });
        assert_eq!(*zone.model.row_state(entry, 0), AttachedState::Loading { got: 0, total: 3 });
        zone.model.attachment_piece(9, 0, 3, b"ok\n");
        assert_eq!(*zone.model.row_state(entry, 0), AttachedState::Text { text: "ok\n".into(), total: 3 });
        assert_eq!(zone.model.press_row(entry, 0), RowPress::Nothing);
        assert_eq!(*zone.model.row_state(entry, 0), AttachedState::Closed, "closed, its text dropped");

        // Closed before the answer: the answer is dropped.
        assert_eq!(zone.model.press_row(entry, 0), RowPress::Read { id: 5, offset: 0 });
        zone.model.sent(10, Sent::Read { entry, index: 0 });
        zone.model.press_row(entry, 0);
        assert_eq!(zone.model.attachment_piece(10, 0, 3, b"late\n"), RowPress::Nothing);
        assert_eq!(*zone.model.row_state(entry, 0), AttachedState::Closed);

        // Gone from the server.
        zone.model.press_row(entry, 0);
        zone.model.sent(11, Sent::Read { entry, index: 0 });
        zone.model.replied(11, Err(ReplyError::Failed("session 8: attachment 5 is no longer kept".into())));
        assert_eq!(*zone.model.row_state(entry, 0), AttachedState::Gone(NO_LONGER_KEPT.into()));
        assert_eq!(zone.model.press_row(entry, 0), RowPress::Read { id: 5, offset: 0 }, "a gone row asks again");
    }

    /// Gap G15 (task 2.6): one row is open in a zone; a press on another
    /// opens that one and closes the first, its bytes dropped; a press on
    /// the open one closes it.
    #[test]
    fn one_row_is_open_in_a_zone() {
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user_with("a", vec![kept(5, "one", 3)])), added(2, user_with("b", vec![kept(6, "two", 3)]))]);
        let (first, second) = (EntryId(1), EntryId(2));
        assert_eq!(zone.model.open_row(), None);
        zone.model.press_row(first, 0);
        zone.model.sent(1, Sent::Read { entry: first, index: 0 });
        zone.model.attachment_piece(1, 0, 3, b"ok\n");
        assert_eq!(zone.model.open_row(), Some((first, 0)));
        assert_eq!(zone.model.press_row(second, 0), RowPress::Read { id: 6, offset: 0 });
        assert_eq!(zone.model.open_row(), Some((second, 0)));
        assert_eq!(*zone.model.row_state(first, 0), AttachedState::Closed, "the first closed, its text dropped");
        assert_eq!(zone.model.press_row(second, 0), RowPress::Nothing);
        assert_eq!(zone.model.open_row(), None);
    }

    /// OpenSpec change `agents-ui-reference-gaps`, decision 5: one sheet in
    /// a zone; a tool sheet closes an open attachment row, a row's press
    /// replaces a tool sheet, Previous and Next step the calls, and a sheet
    /// whose entry is trimmed closes.
    #[test]
    fn one_sheet_is_open_in_a_zone() {
        let mut zone = Zone::ready();
        let item = || vec![ToolItem::Text { text: "x".into(), cut: false }];
        zone.feed(&[
            added(1, user_with("a", vec![kept(5, "one", 3)])),
            added(2, tool_entry("c1", ToolStatus::Completed, item())),
            added(3, Entry::Relayed { text: "also".into() }),
            added(4, tool_entry("c2", ToolStatus::Completed, item())),
        ]);
        let (user, first, relayed, second) = (EntryId(1), EntryId(2), EntryId(3), EntryId(4));
        zone.model.press_row(user, 0);
        assert_eq!(zone.model.sheet(), ZoneSheet::Attachment { entry: user, index: 0 });
        assert!(zone.model.open_sheet(ZoneSheet::Tool { entry: first }));
        assert_eq!(zone.model.open_row(), None, "the row closed");
        assert_eq!(*zone.model.row_state(user, 0), AttachedState::Closed);
        assert!(!zone.model.open_sheet(ZoneSheet::Tool { entry: relayed }), "not a tool call");
        assert!(zone.model.open_sheet(ZoneSheet::Relayed { entry: relayed }));
        assert!(zone.model.step_tool_sheet(Direction::Previous));
        assert_eq!(zone.model.sheet(), ZoneSheet::Tool { entry: second }, "the newest call");
        assert!(zone.model.step_tool_sheet(Direction::Previous));
        assert_eq!(zone.model.sheet(), ZoneSheet::Tool { entry: first });
        zone.model.press_row(user, 0);
        assert_eq!(zone.model.sheet(), ZoneSheet::Attachment { entry: user, index: 0 }, "a row replaces it");
        zone.model.close_sheet();
        assert_eq!((zone.model.sheet(), zone.model.open_row()), (ZoneSheet::Closed, None));
        zone.model.open_sheet(ZoneSheet::Tool { entry: first });
        zone.feed(&[Event::Trimmed { through: first, dropped: 2 }]);
        assert_eq!(zone.model.sheet(), ZoneSheet::Closed, "its entry left");
    }

    /// `agents-user-bubble-one-part` 1.5: a user message's sheet opens for a
    /// user entry only, closes an open row, holds a selection of its own
    /// that its closing drops, and copies from the whole text.
    #[test]
    fn a_messages_sheet_holds_its_own_selection() {
        use crate::agent::model::{ChatPoint, Place};
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user_with("the whole message", vec![kept(5, "one", 3)])), added(2, Entry::agent("reply"))]);
        let (message, reply) = (EntryId(1), EntryId(2));
        assert!(!zone.model.open_sheet(ZoneSheet::Message { entry: reply }), "not a user message");
        zone.model.press_row(message, 0);
        assert!(zone.model.open_sheet(ZoneSheet::Message { entry: message }));
        assert_eq!(zone.model.open_row(), None, "the row closed");
        let at = |offset| ChatPoint { place: Place::Sheet, entry: message, part: 0, text: 0, offset };
        zone.model.select_press(Which::Main, at(4), 1, false);
        zone.model.select_drag(Which::Main, at(9));
        zone.model.select_release(Which::Main);
        assert_eq!(zone.model.sheet_selection(Which::Main, message, 17), Some(4..9));
        assert_eq!(zone.model.selection_text(Which::Main).as_deref(), Some("whole"));
        zone.model.close_sheet();
        assert_eq!(zone.model.sheet_selection(Which::Main, message, 17), None, "it went with the sheet");
        assert_eq!(zone.model.selection_text(Which::Main), None);
    }

    /// `agents-user-bubble-one-part` (review S1): a message's sheet holds its
    /// text once, and a press, a drag, a copy and a refresh share that
    /// allocation, not copy a pasted megabyte; an appended chunk, a
    /// replacement and the sheet's closing take or drop it.
    #[test]
    fn a_messages_sheet_shares_one_copy_of_its_text() {
        use crate::agent::model::{ChatPoint, Place};
        let mut zone = Zone::ready();
        // Past 23 bytes, where a `SharedString` is one allocation, not inline.
        zone.feed(&[added(1, user("the whole message of a long paste")), added(2, Entry::agent("reply"))]);
        let message = EntryId(1);
        assert_eq!(zone.model.sheet_message(Which::Main, message), None, "nothing is held while the sheet is closed");
        assert!(zone.model.open_sheet(ZoneSheet::Message { entry: message }));
        let held = zone.model.sheet_message(Which::Main, message).expect("held");
        assert_eq!(&*held, "the whole message of a long paste");
        let same = |now: &Option<gpui::SharedString>| now.as_ref().is_some_and(|now| now.as_ptr() == held.as_ptr() && now.len() == held.len());
        // A press, a drag and a copy read it without taking another.
        let at = |offset| ChatPoint { place: Place::Sheet, entry: message, part: 0, text: 0, offset };
        zone.model.select_press(Which::Main, at(4), 1, false);
        zone.model.select_drag(Which::Main, at(9));
        zone.model.select_release(Which::Main);
        assert_eq!(zone.model.selection_text(Which::Main).as_deref(), Some("whole"));
assert!(same(&zone.model.sheet_message(Which::Main, message)), "the selection's steps copied nothing");
        // An unrelated entry's change leaves it alone.
        zone.feed(&[Event::Appended { id: EntryId(2), text: " more".into() }]);
        assert!(same(&zone.model.sheet_message(Which::Main, message)), "another entry's chunk left it");
        // Its own chunk takes the grown text, and the selection still reads it.
        zone.feed(&[Event::Appended { id: message, text: " and more".into() }]);
        assert_eq!(zone.model.sheet_message(Which::Main, message).as_deref(), Some("the whole message of a long paste and more"));
        assert_eq!(zone.model.selection_text(Which::Main).as_deref(), Some("whole"));
        // Another sheet, or none, drops it.
        zone.model.close_sheet();
        assert_eq!(zone.model.sheet_message(Which::Main, message), None);
    }

    /// Task 4.4: an image row fetches piece by piece, loading with what
    /// arrived, and is shown once whole; bytes that aren't its type are
    /// undrawable; a row closed while loading drops the next piece.
    #[test]
    fn an_image_row_loads_piece_by_piece_and_shows_once_whole() {
        let mut zone = Zone::ready();
        let shot = png(10);
        zone.feed(&[added(1, user_with("look", vec![kept_image(6, "shot.png", 10), kept_image(7, "lie.png", 4)]))]);
        let entry = EntryId(1);
        assert_eq!(zone.model.press_row(entry, 0), RowPress::Read { id: 6, offset: 0 });
        zone.model.sent(1, Sent::Read { entry, index: 0 });
        assert_eq!(zone.model.attachment_piece(1, 0, 10, &shot[..6]), RowPress::Read { id: 6, offset: 6 });
        assert_eq!(*zone.model.row_state(entry, 0), AttachedState::Loading { got: 6, total: 10 });
        zone.model.sent(2, Sent::Read { entry, index: 0 });
        assert_eq!(zone.model.attachment_piece(2, 6, 10, &shot[6..]), RowPress::Nothing);
        assert_eq!(*zone.model.row_state(entry, 0), AttachedState::Image(Bytes::new(shot.clone())));

        assert_eq!(zone.model.press_row(entry, 1), RowPress::Read { id: 7, offset: 0 });
        zone.model.sent(3, Sent::Read { entry, index: 1 });
        zone.model.attachment_piece(3, 0, 4, b"oops");
        assert_eq!(*zone.model.row_state(entry, 1), AttachedState::Undrawable);
        assert_eq!(AttachedState::Undrawable.name(), "undrawable");

        // Closed while loading: the next piece's answer is dropped. Opening
        // row 1 closed row 0 (one open row a zone).
        assert_eq!(*zone.model.row_state(entry, 0), AttachedState::Closed);
        assert_eq!(zone.model.press_row(entry, 0), RowPress::Read { id: 6, offset: 0 });
        zone.model.sent(4, Sent::Read { entry, index: 0 });
        assert_eq!(zone.model.attachment_piece(4, 0, 10, &shot[..6]), RowPress::Read { id: 6, offset: 6 });
        zone.model.sent(5, Sent::Read { entry, index: 0 });
        zone.model.press_row(entry, 0);
        assert_eq!(zone.model.attachment_piece(5, 6, 10, &shot[6..]), RowPress::Nothing);
        assert_eq!(*zone.model.row_state(entry, 0), AttachedState::Closed);
    }

    /// Task 4.4: a 3 MiB text shows its first 256 KiB, cut at a whole
    /// character, and says how long the whole is.
    #[test]
    fn a_long_texts_row_shows_its_first_256_kib() {
        let mut zone = Zone::ready();
        let total = 3 * MIB as u64;
        zone.feed(&[added(1, user_with("why?", vec![kept(5, "log", total)]))]);
        let entry = EntryId(1);
        zone.model.press_row(entry, 0);
        // A piece of 200 KiB, then one that passes the view, ending in a
        // character cut in two.
        let mut first = vec![b'a'; 200 * 1024];
        first[0] = b'#';
        zone.model.sent(1, Sent::Read { entry, index: 0 });
        assert_eq!(zone.model.attachment_piece(1, 0, total, &first), RowPress::Read { id: 5, offset: 200 * 1024 });
        let mut second = vec![b'b'; 56 * 1024 - 1];
        second.extend_from_slice("é".as_bytes());
        zone.model.sent(2, Sent::Read { entry, index: 0 });
        assert_eq!(zone.model.attachment_piece(2, 200 * 1024, total, &second), RowPress::Nothing);
        let AttachedState::Text { text, total: whole } = zone.model.row_state(entry, 0) else { panic!("shown") };
        assert_eq!(*whole, total);
        assert_eq!(text.len(), 256 * 1024 - 1, "the cut character is left out");
        assert!(text.starts_with('#') && text.ends_with('b'));
    }

    /// Task 4.4: an answer for no read is dropped; one out of place
    /// (another offset) ends the read with the row saying so, never left
    /// loading (`railway R6`).
    #[test]
    fn an_answer_out_of_place_is_dropped() {
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user_with("why?", vec![kept(5, "log", 6)]))]);
        let entry = EntryId(1);
        zone.model.press_row(entry, 0);
        zone.model.sent(1, Sent::Read { entry, index: 0 });
        assert_eq!(zone.model.attachment_piece(99, 0, 6, b"abc"), RowPress::Nothing);
        assert_eq!(*zone.model.row_state(entry, 0), AttachedState::Loading { got: 0, total: 6 });
        assert_eq!(zone.model.attachment_piece(1, 3, 6, b"abc"), RowPress::Nothing);
        assert_eq!(*zone.model.row_state(entry, 0), AttachedState::Gone(UNREADABLE_ANSWER.into()));
    }

    /// A security review: an answer claiming a total far above the
    /// attachment's recorded size, whose pieces keep coming, is stopped at
    /// once and buffers nothing; one whose pieces keep coming past the
    /// recorded size (the total matching) is stopped at that size, the
    /// row's buffer never larger than it; an empty piece before the end
    /// stops the read too. Each leaves the row saying so.
    #[test]
    fn an_answer_past_the_recorded_size_stops_at_its_cap() {
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user_with("look", vec![kept_image(6, "shot.png", 10), kept(7, "log", 3 * MIB as u64)]))]);
        let entry = EntryId(1);
        let gone = AttachedState::Gone(UNREADABLE_ANSWER.into());
        // A claimed total of 1 TiB: nothing is kept, nothing more asked.
        zone.model.press_row(entry, 0);
        zone.model.sent(1, Sent::Read { entry, index: 0 });
        assert_eq!(zone.model.attachment_piece(1, 0, 1 << 40, &png(6)), RowPress::Nothing);
        assert_eq!(*zone.model.row_state(entry, 0), gone);
        assert!(zone.model.list.nothing_fetched(), "nothing buffered");

        // The right total, but pieces past it: the read stops before
        // buffering past the recorded 10 bytes.
        zone.model.press_row(entry, 0);
        zone.model.sent(2, Sent::Read { entry, index: 0 });
        assert_eq!(zone.model.attachment_piece(2, 0, 10, &png(8)), RowPress::Read { id: 6, offset: 8 });
        zone.model.sent(3, Sent::Read { entry, index: 0 });
        assert_eq!(zone.model.attachment_piece(3, 8, 10, &[0; 1024]), RowPress::Nothing);
        assert_eq!(*zone.model.row_state(entry, 0), gone);
        assert!(zone.model.list.nothing_fetched(), "its buffer dropped");

        // An empty piece before the end: not left loading.
        zone.model.press_row(entry, 0);
        zone.model.sent(4, Sent::Read { entry, index: 0 });
        assert_eq!(zone.model.attachment_piece(4, 0, 10, &[]), RowPress::Nothing);
        assert_eq!(*zone.model.row_state(entry, 0), gone);

        // A text that keeps coming is taken only to its view: the buffer
        // holds 256 KiB however much a piece carries.
        zone.model.press_row(entry, 1);
        zone.model.sent(5, Sent::Read { entry, index: 1 });
        assert_eq!(zone.model.attachment_piece(5, 0, 3 * MIB as u64, &vec![b'x'; MIB]), RowPress::Nothing);
        let AttachedState::Text { text, total } = zone.model.row_state(entry, 1) else { panic!("shown") };
        assert_eq!((text.len() as u64, *total), (TEXT_VIEW, 3 * MIB as u64));
    }

    /// A security review: an answer whose total isn't the attachment's
    /// recorded size, smaller or larger, is refused at its first piece;
    /// an image whose recorded size passes what an image can be is
    /// refused too, its bytes never asked for past the first answer.
    #[test]
    fn an_answer_with_another_total_is_refused() {
        let mut zone = Zone::ready();
        let huge = (IMAGE_LIMIT as u64) * 4;
        zone.feed(&[added(1, user_with("look", vec![kept_image(6, "shot.png", 10), kept_image(8, "huge.png", huge)]))]);
        let entry = EntryId(1);
        let gone = AttachedState::Gone(UNREADABLE_ANSWER.into());
        for (request, total) in [(1, 9), (2, 11)] {
            zone.model.press_row(entry, 0);
            zone.model.sent(request, Sent::Read { entry, index: 0 });
            assert_eq!(zone.model.attachment_piece(request, 0, total, &png(4)), RowPress::Nothing, "total {total}");
            assert_eq!(*zone.model.row_state(entry, 0), gone, "total {total}");
        }
        zone.model.press_row(entry, 1);
        zone.model.sent(3, Sent::Read { entry, index: 1 });
        assert_eq!(zone.model.attachment_piece(3, 0, huge, &png(1024)), RowPress::Nothing);
        assert_eq!(*zone.model.row_state(entry, 1), gone);
        assert!(zone.model.list.nothing_fetched());
    }
}
